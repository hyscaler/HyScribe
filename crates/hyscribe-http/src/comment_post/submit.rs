// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_handle_comment_submission()` over the action's `Write`, in two parts
//! around the post's status and `read_post`, worked out on the blocking thread.

use hyscribe_db::{DbError, PostFields, Write};
use hyscribe_kses::strip_tags;
use hyscribe_model::hooks::{checked, died, do_action, has_action, has_filter};
use hyscribe_phpser::{Key, Value, absint, is_empty_string, php_trim};
use hyscribe_render::formatting::is_email;
use hyscribe_render::kses::wp_kses_data;
use hyscribe_render::post::password_required;
use hyscribe_render::{Closing, Discussed};
use hyscribe_write::comments::{Commenter, Context, NewComment, Refused, new_comment};

/// Why a comment is not saved: `wp_die()` with a status and message, or a
/// plain `exit` for an error without a status.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Failure {
    Silent,
    Died(u16, String),
    /// An extension's `wp_die()` on `pre_comment_on_post`: a status of 400
    /// or more and a message that passed `wp_kses_data()`.
    Refused(u16, String),
}

/// The fields of `wp_unslash( $_POST )` the submission reads.
pub(super) struct Fields {
    /// `comment_post_ID`, as `(int)` casts it.
    pub(super) post_id: i64,
    author: Vec<u8>,
    email: Vec<u8>,
    url: Vec<u8>,
    content: Vec<u8>,
    /// `comment_parent`, if set, as `absint()` casts it.
    parent: Option<u64>,
}

impl Fields {
    pub(super) fn read(form: &Value) -> Fields {
        let text = |name| match form.get_str(name) {
            Some(Value::String(text)) => php_trim(text).to_vec(),
            _ => Vec::new(),
        };
        let author = text("author");
        Fields {
            post_id: form.get_str("comment_post_ID").map_or(0, Value::to_int),
            author: php_trim(&strip_tags(&author)).to_vec(),
            email: text("email"),
            url: text("url"),
            content: text("comment"),
            parent: form.get_str("comment_parent").map(absint),
        }
    }
}

const REPLY: &str = "Sorry, replies to unapproved comments are not allowed.";

/// The post commented on, after the reply check: `None` for none, which
/// includes a post without a `comment_status`.
pub(super) async fn post(
    write: &mut Write<'_>,
    fields: &Fields,
) -> Result<Result<Option<PostFields>, Failure>, DbError> {
    if let Some(parent) = fields.parent.filter(|&parent| parent != 0) {
        let comment = write.comment(parent).await?;
        let held = |approved: String| Value::String(approved.into_bytes()).to_int() == 0;
        if comment.is_none_or(|comment| held(comment.approved)) {
            let hook = "comment_reply_to_unapproved_comment";
            if has_action(hook) {
                do_action(hook, &[&fields.post_id, &parent]);
            }
            return Ok(Err(Failure::Died(403, REPLY.into())));
        }
    }
    let post = match u64::try_from(fields.post_id) {
        Ok(id) => write.post(id).await?,
        Err(_) => None,
    };
    let post = post.filter(|post| !is_empty_string(post.comment_status.as_bytes()));
    if post.is_none() && has_action("comment_id_not_found") {
        do_action("comment_id_not_found", &[&fields.post_id]);
    }
    Ok(Ok(post))
}

/// Who comments and from where.
pub(super) struct Poster<'a> {
    /// The current user, 0 for a visitor.
    pub(super) user: u64,
    pub(super) commenter: Commenter,
    /// `current_user_can( 'read_post', $comment_post_id )`.
    pub(super) read_post: bool,
    /// `get_post_status()` of the post.
    pub(super) status: &'a str,
    /// The post as the `post_password_required` filter is handed it.
    pub(super) post: &'a hyscribe_model::Post,
    /// The `wp-postpass_` cookie, if sent.
    pub(super) postpass: Option<&'a [u8]>,
    /// `$_SERVER['REMOTE_ADDR']`.
    pub(super) ip: &'a [u8],
    /// `$_SERVER['HTTP_USER_AGENT']`.
    pub(super) agent: &'a [u8],
    pub(super) context: Context<'a>,
}

/// `wp_check_comment_data_max_lengths()`, over the core schema's columns.
const MAX_LENGTHS: [(usize, &str); 4] = [
    (245, "<strong>Error:</strong> Your name is too long."),
    (
        100,
        "<strong>Error:</strong> Your email address is too long.",
    ),
    (200, "<strong>Error:</strong> Your URL is too long."),
    (65525, "<strong>Error:</strong> Your comment is too long."),
];

/// The rest of the submission on `post`, which exists: the new comment's
/// ID, or why there is none.
pub(super) async fn submit(
    write: &mut Write<'_>,
    mut fields: Fields,
    post: &PostFields,
    poster: &Poster<'_>,
) -> Result<Result<u64, Failure>, DbError> {
    let status = poster.status;
    if status == "private" && !poster.read_post {
        return Ok(Err(Failure::Silent));
    }
    let names = ["close_comments_for_old_posts", "close_comments_days_old"];
    let [close, days_old] = options(write, names).await?;
    let closing = Closing {
        old_posts: &close,
        days_old: &days_old,
        now: poster.context.now,
    };
    let discussed = Discussed {
        id: fields.post_id.unsigned_abs(),
        comments: &post.comment_status,
        pings: &post.ping_status,
        post_type: &post.post_type,
        date_gmt: &post.date_gmt,
    };
    let fire = |hook| {
        if has_action(hook) {
            do_action(hook, &[&fields.post_id]);
        }
    };
    if !closing.comments_open(discussed) {
        fire("comment_closed");
        return Ok(Err(Failure::Died(
            403,
            "Sorry, comments are closed for this item.".into(),
        )));
    }
    if status == "trash" {
        fire("comment_on_trash");
        return Ok(Err(Failure::Silent));
    }
    if status != "publish" && status != "private" {
        fire("comment_on_draft");
        return Ok(Err(if poster.read_post {
            Failure::Died(403, "Sorry, comments are not allowed for this item.".into())
        } else {
            Failure::Silent
        }));
    }
    let required = hyscribe_auth::postpass::post_password_required(&post.password, poster.postpass);
    if password_required(poster.post, required, None) {
        fire("comment_on_password_protected");
        return Ok(Err(Failure::Silent));
    }
    // `do_action( 'pre_comment_on_post', $comment_post_id )`, where an
    // extension's check may refuse before the form's other fields are read.
    let hook = "pre_comment_on_post";
    let ((), ran) = checked(hook, || do_action(hook, &[&fields.post_id]));
    if let Some((message, _title, status)) = died() {
        let message = String::from_utf8_lossy(&wp_kses_data(message.as_bytes())).into_owned();
        return Ok(Err(Failure::Refused(status, message)));
    }
    if ran.is_err() {
        let (status, message) = refusal(Refused::Unchecked);
        return Ok(Err(Failure::Died(status, message)));
    }
    let set = async |write: &mut Write<'_>, name| {
        let value = write.option_value(name).await?;
        Ok::<_, DbError>(!is_empty_string(&value.unwrap_or_default()))
    };
    let user = match poster.user {
        0 => None,
        id => write.user(id).await?,
    };
    let user_id = match user {
        Some((login, user)) => {
            fields.author = if is_empty_string(&user.display_name) {
                login
            } else {
                user.display_name
            };
            fields.email = user.email;
            fields.url = user.url;
            poster.user
        }
        None if set(write, "comment_registration").await? => {
            let message = "Sorry, you must be logged in to comment.";
            return Ok(Err(Failure::Died(403, message.into())));
        }
        None => 0,
    };
    if user_id == 0 && set(write, "require_name_email").await? {
        if fields.email.is_empty() || fields.author.is_empty() {
            let message = "<strong>Error:</strong> Please fill the required fields.";
            return Ok(Err(Failure::Died(200, message.into())));
        }
        if !is_email(&fields.email) {
            let message = "<strong>Error:</strong> Please enter a valid email address.";
            return Ok(Err(Failure::Died(200, message.into())));
        }
    }
    let hook = "allow_empty_comment";
    let allow_empty = has_filter(hook) && {
        let data = [
            ("comment_post_ID", Value::Int(fields.post_id)),
            ("comment_author", Value::String(fields.author.clone())),
            ("comment_author_url", Value::String(fields.url.clone())),
            ("comment_content", Value::String(fields.content.clone())),
            ("comment_type", Value::String(b"comment".to_vec())),
            (
                "comment_parent",
                Value::Int(fields.parent.unwrap_or_default().cast_signed()),
            ),
            ("user_id", Value::Int(user_id.cast_signed())),
        ];
        let data = data.map(|(key, value)| (Key::String(key.into()), value));
        let args = vec![Value::Array(data.into())];
        let answer = hyscribe_write::actions::check_filters(write, hook, Value::Bool(false), args);
        matches!(answer, (Value::Bool(true), None))
    };
    if fields.content.is_empty() && !allow_empty {
        let message = "<strong>Error:</strong> Please type your comment text.";
        return Ok(Err(Failure::Died(200, message.into())));
    }
    let lengths = [&fields.author, &fields.email, &fields.url, &fields.content];
    if let Some((_, message)) =
        (lengths.iter().zip(MAX_LENGTHS)).find(|(f, (max, _))| f.len() > *max)
    {
        return Ok(Err(Failure::Died(200, message.1.into())));
    }
    let comment = NewComment {
        post_id: u64::try_from(fields.post_id).unwrap_or_default(),
        author: fields.author,
        author_email: fields.email,
        author_url: fields.url,
        author_ip: poster.ip.to_vec(),
        content: fields.content,
        agent: poster.agent.to_vec(),
        parent: fields.parent.unwrap_or_default(),
        user_id,
        ..NewComment::default()
    };
    let saved = new_comment(write, poster.context, comment, poster.commenter).await?;
    Ok(saved.map_err(|refused| {
        let (status, message) = refusal(refused);
        Failure::Died(status, message)
    }))
}

/// `wp_allow_comment()`'s `WP_Error` for `refused`: its status and message.
pub(crate) fn refusal(refused: Refused) -> (u16, String) {
    let clean = |text: String| String::from_utf8_lossy(&wp_kses_data(text.as_bytes())).into_owned();
    match refused {
        Refused::Duplicate => (409, hyscribe_write::comments::DUPLICATE.into()),
        Refused::DuplicateMessage(text) => (409, clean(text)),
        Refused::Flood => (429, hyscribe_write::comments::FLOOD.into()),
        Refused::FloodMessage(text) => (429, clean(text)),
        Refused::Unsaved => (
            500,
            "<strong>Error:</strong> The comment could not be saved. Please try again later."
                .into(),
        ),
        Refused::Unchecked => (
            403,
            "<strong>Error:</strong> The comment could not be checked. Please try again later."
                .into(),
        ),
    }
}

/// `get_option()` of each of `names`, read in the action: empty for a
/// missing option.
pub(super) async fn options<const N: usize>(
    write: &mut Write<'_>,
    names: [&str; N],
) -> Result<[Vec<u8>; N], DbError> {
    let mut values = [const { Vec::new() }; N];
    for (value, name) in values.iter_mut().zip(names) {
        *value = write.option_value(name).await?.unwrap_or_default();
    }
    Ok(values)
}

#[cfg(test)]
mod tests;
