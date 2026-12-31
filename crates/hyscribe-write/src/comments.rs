// SPDX-License-Identifier: AGPL-3.0-or-later

//! Comments, from WordPress 7.2's `wp-includes/comment.php`:
//! `wp_insert_comment()`, `wp_new_comment()` without its request,
//! `wp_update_comment()`, the status changes (`wp_set_comment_status()`,
//! trash, spam and their undoing), `wp_delete_comment()` and comment counts.
//! Each writes through the action's [`Write`]; what PHP reads from the
//! request or the clock is an argument. Comments go to the trash before
//! they are deleted while `EMPTY_TRASH_DAYS` is not 0.

mod allow;
mod filter;
mod fired;
mod text;

pub use fired::{public_comment, wp_comment};

use hyscribe_db::{CommentFields, DbError, Meta, Write};
use hyscribe_model::hooks::Unrun;
use hyscribe_phpser::{Key, Value, is_empty_string, unserialize};
use hyscribe_render::date::{Zone, format_unix, stored_unix};

use crate::actions::{check_filters, fire, fired};
use crate::options::{add_metadata, delete_metadata, delete_object_meta};
use crate::posts::fired::{count_stored, counted_post};
use crate::steps::{Steps, step};
use crate::{MYSQL, wp_timezone};

use allow::Source;
pub use allow::{DUPLICATE, FLOOD, Refused};
pub use filter::{CommentCookie, sanitize_comment_cookie};

/// What the comment functions take from outside the database.
#[derive(Clone, Copy, Debug)]
pub struct Context<'a> {
    /// The time of the request, in Unix seconds.
    pub now: i64,
    /// `home_url()`, whose host makes a link internal.
    pub home: &'a [u8],
    /// `EMPTY_TRASH_DAYS`: comments are deleted without the trash at 0.
    pub empty_trash_days: u32,
}

/// The capabilities of the user who writes a comment, who is also its
/// `user_id` (or a visitor, `user_id` 0).
#[derive(Clone, Copy, Debug, Default)]
pub struct Commenter {
    /// `moderate_comments`: approved at once and never throttled.
    pub moderate_comments: bool,
    /// `manage_options`: never throttled.
    pub manage_options: bool,
    /// `unfiltered_html`: content saved without kses.
    pub unfiltered_html: bool,
}

/// A comment to insert, unslashed: `wp_insert_comment()`'s `$commentdata`.
#[derive(Clone, Debug, Default)]
pub struct NewComment {
    /// `comment_post_ID`.
    pub post_id: u64,
    /// `comment_author`.
    pub author: Vec<u8>,
    /// `comment_author_email`.
    pub author_email: Vec<u8>,
    /// `comment_author_url`.
    pub author_url: Vec<u8>,
    /// `comment_author_IP`, from the request.
    pub author_ip: Vec<u8>,
    /// `comment_date`; the site's time now when unset.
    pub date: Option<String>,
    /// `comment_date_gmt`; from `comment_date` when unset.
    pub date_gmt: Option<String>,
    /// `comment_content`.
    pub content: Vec<u8>,
    /// `comment_karma`, a legacy integer column, 0 by default.
    pub karma: i64,
    /// `comment_approved`, `1` when unset; `wp_new_comment()` sets its own.
    pub approved: Option<String>,
    /// `comment_agent`, the request's user agent.
    pub agent: Vec<u8>,
    /// `comment_type`, `comment` when empty.
    pub comment_type: String,
    /// `comment_parent`.
    pub parent: u64,
    /// `user_id`.
    pub user_id: u64,
}

/// `wp_update_comment()`'s `$commentarr`, unslashed: the fields to change.
/// `comment_date_gmt` always follows `comment_date`.
#[derive(Clone, Debug, Default)]
pub struct CommentEdit {
    /// `comment_ID`.
    pub id: u64,
    /// `comment_post_ID`.
    pub post_id: Option<u64>,
    /// `comment_author`.
    pub author: Option<Vec<u8>>,
    /// `comment_author_email`.
    pub author_email: Option<Vec<u8>>,
    /// `comment_author_url`.
    pub author_url: Option<Vec<u8>>,
    /// `comment_author_IP`.
    pub author_ip: Option<Vec<u8>>,
    /// `comment_date`.
    pub date: Option<String>,
    /// `comment_content`.
    pub content: Option<Vec<u8>>,
    /// `comment_karma`, a legacy integer column, 0 by default.
    pub karma: Option<i64>,
    /// `comment_approved`, with `hold` and `approve` for `0` and `1`.
    pub approved: Option<String>,
    /// `comment_agent`.
    pub agent: Option<Vec<u8>>,
    /// `comment_type`.
    pub comment_type: Option<String>,
    /// `comment_parent`.
    pub parent: Option<u64>,
    /// `user_id`.
    pub user_id: Option<u64>,
}

const TRASH_STATUS: &str = "_wp_trash_meta_status";
const TRASH_TIME: &str = "_wp_trash_meta_time";
const TRASH_CHILDREN: &str = "_wp_trash_meta_children";

/// `get_option( $name )`, empty when it is not set.
async fn option(steps: &mut Steps<'_, '_, DbError>, name: &str) -> Vec<u8> {
    step!(steps, option_value(name)).unwrap_or_default()
}

/// `wp_timezone()`.
async fn zone(steps: &mut Steps<'_, '_, DbError>) -> Zone {
    let zone = steps.run(async |w| wp_timezone(w).await.map(Some));
    // Read as UTC once a statement failed, and never written.
    zone.await.unwrap_or(Zone::Utc)
}

/// `get_gmt_from_date()` of a stored date in the site's `zone`.
fn gmt_from_date(date: &str, zone: Zone) -> String {
    format_unix(MYSQL, stored_unix(date, zone), Zone::Utc)
}

/// Whether `use_balanceTags` asks `balanceTags()` to balance.
async fn balance_tags(steps: &mut Steps<'_, '_, DbError>) -> bool {
    Value::String(option(steps, "use_balanceTags").await).to_int() == 1
}

/// `wp_insert_comment()`: the new comment's ID. An approved comment
/// recounts its post's comments, and extensions are given
/// `wp_insert_comment`.
pub async fn insert_comment(
    write: &mut Write<'_>,
    context: Context<'_>,
    comment: &NewComment,
) -> Result<u64, DbError> {
    let mut steps = Steps::new(write);
    let id = insert(&mut steps, context, comment).await;
    steps.finish(Ok(id))
}

async fn insert(
    steps: &mut Steps<'_, '_, DbError>,
    context: Context<'_>,
    comment: &NewComment,
) -> u64 {
    let zone = zone(steps).await;
    let date = (comment.date.clone()).unwrap_or_else(|| format_unix(MYSQL, context.now, zone));
    let date_gmt = (comment.date_gmt.clone()).unwrap_or_else(|| gmt_from_date(&date, zone));
    let comment_type = match comment.comment_type.as_str() {
        "" | "0" => "comment",
        kind => kind,
    };
    let fields = CommentFields {
        post_id: comment.post_id,
        author: comment.author.clone(),
        author_email: comment.author_email.clone(),
        author_url: comment.author_url.clone(),
        author_ip: comment.author_ip.clone(),
        date,
        date_gmt,
        content: comment.content.clone(),
        karma: comment.karma,
        approved: comment.approved.clone().unwrap_or_else(|| "1".into()),
        agent: comment.agent.clone(),
        comment_type: comment_type.into(),
        parent: comment.parent,
        user_id: comment.user_id,
    };
    let id = step!(steps, insert_comment(&fields));
    if Value::String(fields.approved.clone().into_bytes()).to_int() == 1 {
        update_count(steps, fields.post_id).await;
    }
    if fired("wp_insert_comment") {
        let args = vec![Value::Int(id.cast_signed()), wp_comment(id, &fields)];
        fire(steps, "wp_insert_comment", args).await;
    }
    id
}

/// `apply_filters( 'preprocess_comment', $commentdata )`, the commenter's
/// address and IP left out of what the callbacks are handed. Refused where
/// one of them did not run to its end.
async fn preprocess(
    steps: &mut Steps<'_, '_, DbError>,
    comment: &mut NewComment,
) -> Result<(), Refused> {
    const HOOK: &str = "preprocess_comment";
    if !fired(HOOK) {
        return Ok(());
    }
    let data = fired::given(comment, Vec::new());
    let filter =
        async |w: &mut Write<'_>| Ok::<_, DbError>(check_filters(w, HOOK, data, Vec::new()));
    let (answer, unrun) = steps.run(filter).await;
    fired::preprocessed(comment, &answer);
    unrun.map_or(Ok(()), |Unrun| Err(Refused::Unchecked))
}

/// `apply_filters( 'pre_comment_approved', $approved, $commentdata )`, the
/// end of `wp_check_comment_data()`: `approved` as PHP hands it, `0` and `1`
/// as numbers, and the comment's data with the commenter's IP address but
/// not its email address, and with `first`, the approval before the fields
/// were filtered, on the second call. An answer that is none of the statuses
/// [`fired::status`] reads leaves the status as it was; a `WP_Error` does
/// not cross to an extension, so none refuses the comment. Where a callback
/// did not run to its end the comment is held, unless it is spam or trash.
async fn pre_approved(
    steps: &mut Steps<'_, '_, DbError>,
    comment: &NewComment,
    approved: String,
    first: Option<&str>,
) -> String {
    const HOOK: &str = "pre_comment_approved";
    if !fired(HOOK) {
        return approved;
    }
    let status = fired::status_value(&approved);
    let data = fired::given(comment, fired::added(comment, first));
    let filter =
        async |w: &mut Write<'_>| Ok::<_, DbError>(check_filters(w, HOOK, status, vec![data]));
    let (answer, unrun) = steps.run(filter).await;
    let approved = fired::status(&answer).map_or(approved, str::to_owned);
    if unrun.is_some() && approved == "1" {
        return "0".into();
    }
    approved
}

/// `wp_new_comment()` with `$wp_error`, from the point where the request's
/// IP address and user agent are in `comment`: `preprocess_comment` run
/// before any of its checks, the parent kept only if it
/// is approved or held, the approval decided, the fields filtered, the
/// approval decided again unless it is trash or spam, then inserted. A text
/// the database would not take is stripped, filtered and allowed once more.
/// A duplicate, a flood or a comment a check could not run on is refused and
/// writes nothing.
pub async fn new_comment(
    write: &mut Write<'_>,
    context: Context<'_>,
    comment: NewComment,
    commenter: Commenter,
) -> Result<Result<u64, Refused>, DbError> {
    new(write, context, comment, commenter, Source::Post).await
}

/// The reply box calls wp_new_comment() without the WP_Error flag.
pub async fn reply_comment(
    write: &mut Write<'_>,
    context: Context<'_>,
    comment: NewComment,
    commenter: Commenter,
) -> Result<Result<u64, Refused>, DbError> {
    new(write, context, comment, commenter, Source::Reply).await
}

async fn new(
    write: &mut Write<'_>,
    context: Context<'_>,
    mut comment: NewComment,
    commenter: Commenter,
    source: Source,
) -> Result<Result<u64, Refused>, DbError> {
    let mut steps = Steps::new(write);
    if let Err(refused) = preprocess(&mut steps, &mut comment).await {
        return steps.finish(Ok(Err(refused)));
    }
    let parent = match comment.parent {
        0 => None,
        parent => step!(steps, comment(parent)),
    };
    if !parent.is_some_and(|parent| matches!(parent.approved.as_str(), "0" | "1")) {
        comment.parent = 0;
    }
    comment
        .author_ip
        .retain(|b| b.is_ascii_hexdigit() || b":., ".contains(b));
    comment.agent.truncate(254);
    let zone = zone(&mut steps).await;
    let set = |date: Option<String>| date.filter(|date| !is_empty_string(date.as_bytes()));
    let date = set(comment.date.take()).unwrap_or_else(|| format_unix(MYSQL, context.now, zone));
    let date_gmt =
        set(comment.date_gmt.take()).unwrap_or_else(|| format_unix(MYSQL, context.now, Zone::Utc));
    comment.date = Some(date);
    comment.date_gmt = Some(date_gmt);
    // An empty `comment_type` is `comment` from here on in PHP, which only
    // trackbacks and pingbacks tell apart; `insert()` names it.
    let approved = allow::allow_comment(&mut steps, context, &comment, commenter, source, None);
    let approved = approved.await;
    let approved = match approved {
        Ok(approved) => approved,
        Err(refused) => return steps.finish(Ok(Err(refused))),
    };
    let balance = balance_tags(&mut steps).await;
    filter::Fields {
        author: &mut comment.author,
        email: &mut comment.author_email,
        url: &mut comment.author_url,
        content: &mut comment.content,
    }
    .filter(!commenter.unfiltered_html, context.home, balance);
    let approved = match approved.as_str() {
        "trash" | "spam" => approved,
        _ => {
            let first = Some(approved.as_str());
            allow::check_comment_data(&mut steps, context, &comment, commenter, first).await
        }
    };
    comment.approved = Some(approved);
    if !text::stored_whole(&comment) {
        text::strip(&mut comment);
        filter::Fields {
            author: &mut comment.author,
            email: &mut comment.author_email,
            url: &mut comment.author_url,
            content: &mut comment.content,
        }
        .filter(!commenter.unfiltered_html, context.home, balance);
        let first = comment.approved.take();
        let first = first.as_deref();
        let retry = allow::allow_comment(&mut steps, context, &comment, commenter, source, first);
        match retry.await {
            Ok(approved) => comment.approved = Some(approved),
            Err(refused) => return steps.finish(Ok(Err(refused))),
        }
        if !text::stored_whole(&comment) {
            return steps.finish(Ok(Err(Refused::Unsaved)));
        }
    }
    let id = insert(&mut steps, context, &comment).await;
    if fired("comment_post") {
        let args = fired::comment_post(id, &comment);
        fire(&mut steps, "comment_post", args).await;
    }
    steps.finish(Ok(Ok(id)))
}

/// The REST API's create: `wp_allow_comment()`, then `wp_insert_comment(
/// wp_filter_comment() )`, without `wp_new_comment()`'s other checks.
pub async fn allow_and_insert_comment(
    write: &mut Write<'_>,
    context: Context<'_>,
    mut comment: NewComment,
    commenter: Commenter,
) -> Result<Result<u64, Refused>, DbError> {
    let mut steps = Steps::new(write);
    let approved =
        allow::allow_comment(&mut steps, context, &comment, commenter, Source::Rest, None).await;
    let approved = match approved {
        Ok(approved) => approved,
        Err(refused) => return steps.finish(Ok(Err(refused))),
    };
    comment.approved = Some(approved);
    let id = filtered_insert(&mut steps, context, comment, commenter.unfiltered_html).await;
    steps.finish(Ok(Ok(id)))
}

/// The REST API's create of a note or reaction: approved with no `wp_allow_comment()`,
/// then `wp_insert_comment( wp_filter_comment() )`.
pub async fn insert_note(
    write: &mut Write<'_>,
    context: Context<'_>,
    mut comment: NewComment,
    unfiltered_html: bool,
    reaction: bool,
) -> Result<u64, DbError> {
    let mut steps = Steps::new(write);
    comment.comment_type = if reaction { "reaction" } else { "note" }.into();
    comment.approved = Some("1".into());
    let id = filtered_insert(&mut steps, context, comment, unfiltered_html).await;
    steps.finish(Ok(id))
}

/// `wp_insert_comment( wp_filter_comment( $comment ) )`.
async fn filtered_insert(
    steps: &mut Steps<'_, '_, DbError>,
    context: Context<'_>,
    mut comment: NewComment,
    unfiltered_html: bool,
) -> u64 {
    let balance = balance_tags(steps).await;
    filter::Fields {
        author: &mut comment.author,
        email: &mut comment.author_email,
        url: &mut comment.author_url,
        content: &mut comment.content,
    }
    .filter(!unfiltered_html, context.home, balance);
    insert(steps, context, &comment).await
}

/// `wp_update_comment()`: `None` when there is no such comment or no such
/// new post, else whether the row changed. Every field is filtered again,
/// through kses when `kses` (the current user or the comment's author may
/// not post unfiltered HTML).
pub async fn update_comment(
    write: &mut Write<'_>,
    context: Context<'_>,
    edit: &CommentEdit,
    kses: bool,
) -> Result<Option<bool>, DbError> {
    let mut steps = Steps::new(write);
    let changed = update(&mut steps, context, edit, kses).await;
    steps.finish(Ok(changed))
}

async fn update(
    steps: &mut Steps<'_, '_, DbError>,
    context: Context<'_>,
    edit: &CommentEdit,
    kses: bool,
) -> Option<bool> {
    let old = step!(steps, comment_for_update(edit.id))?;
    let post = edit.post_id.filter(|&post| post != 0);
    if let Some(post) = post
        && step!(steps, post_author(post)).is_none()
    {
        return None;
    }
    let mut fields = old.clone();
    for (new, old) in [
        (&edit.author, &mut fields.author),
        (&edit.author_email, &mut fields.author_email),
        (&edit.author_url, &mut fields.author_url),
        (&edit.author_ip, &mut fields.author_ip),
        (&edit.content, &mut fields.content),
        (&edit.agent, &mut fields.agent),
    ] {
        if let Some(new) = new {
            old.clone_from(new);
        }
    }
    fields.post_id = edit.post_id.unwrap_or(fields.post_id);
    fields.karma = edit.karma.unwrap_or(fields.karma);
    fields.parent = edit.parent.unwrap_or(fields.parent);
    fields.user_id = edit.user_id.unwrap_or(fields.user_id);
    fields.date = edit.date.clone().unwrap_or(fields.date);
    fields.comment_type = edit.comment_type.clone().unwrap_or(fields.comment_type);
    fields.approved = match edit.approved.as_deref() {
        Some("hold") => "0".into(),
        Some("approve") => "1".into(),
        status => status.map_or(fields.approved, Into::into),
    };
    let balance = balance_tags(steps).await;
    filter::Fields {
        author: &mut fields.author,
        email: &mut fields.author_email,
        url: &mut fields.author_url,
        content: &mut fields.content,
    }
    .filter(kses, context.home, balance);
    // `comment_save_pre`.
    let content = crate::convert_invalid_entities(&fields.content);
    fields.content = filter::balance_tags(&content, balance);
    fields.date_gmt = gmt_from_date(&fields.date, zone(steps).await);
    step!(steps, update_comment(edit.id, &fields));
    update_count(steps, fields.post_id).await;
    if fired("edit_comment") {
        let id = Value::Int(edit.id.cast_signed());
        fire(steps, "edit_comment", vec![id, fired::edit_data(&fields)]).await;
    }
    // The stored statuses differ just where their names do.
    if fields.approved != old.approved && fired("transition_comment_status") {
        let comment = wp_comment(edit.id, &fields);
        let args = fired::transition(&fields.approved, &old.approved, comment);
        fire(steps, "transition_comment_status", args).await;
    }
    Some(fields != old)
}

/// `wp_set_comment_status()` to `hold`, `approve`, `spam` or `trash` (or
/// `0` and `1`): false for any other status, a missing comment, or one
/// already in that status, which PHP's database reports as unchanged.
pub async fn set_comment_status(
    write: &mut Write<'_>,
    id: u64,
    status: &str,
) -> Result<bool, DbError> {
    moderate(write, id, Moderation::Status(status), no_notice).await
}

/// The comment changes that can approve a comment, including restoring
/// the status kept before it went to spam or the trash.
pub enum Moderation<'a> {
    /// `wp_set_comment_status()` with the caller's status word.
    Status(&'a str),
    /// `wp_unspam_comment()`.
    Unspam,
    /// `wp_untrash_comment()`.
    Untrash,
}

/// Runs `notify` where PHP added `wp_new_comment_notify_postauthor` to
/// `wp_set_comment_status`, including for a restored status of `1`.
pub async fn moderate(
    write: &mut Write<'_>,
    id: u64,
    change: Moderation<'_>,
    notify: impl AsyncFn(&mut Write<'_>, u64) -> Result<(), DbError>,
) -> Result<bool, DbError> {
    let mut steps = Steps::new(write);
    let changed = match change {
        Moderation::Status(word) => set_status(&mut steps, id, word, &notify).await,
        Moderation::Unspam => restore(&mut steps, id, false, &notify).await.is_some(),
        Moderation::Untrash => untrash(&mut steps, id, &notify).await,
    };
    steps.finish(Ok(changed))
}

async fn no_notice(_: &mut Write<'_>, _: u64) -> Result<(), DbError> {
    Ok(())
}

/// Status actions take the string ID from `WP_Comment` and the caller's
/// status word, even when several words mean the same stored status.
async fn status_action(
    steps: &mut Steps<'_, '_, DbError>,
    id: u64,
    word: &str,
    notify: &impl AsyncFn(&mut Write<'_>, u64) -> Result<(), DbError>,
) {
    const HOOK: &str = "wp_set_comment_status";
    let number = Value::String(id.to_string().into_bytes());
    let args = vec![number, Value::String(word.as_bytes().to_vec())];
    if matches!(word, "approve" | "1") {
        // The callback was added after the extensions already at priority 10.
        steps
            .run(async |write| {
                crate::actions::do_action_between(write, HOOK, args.clone(), (i32::MIN, 10));
                notify(write, id).await?;
                crate::actions::do_action_between(write, HOOK, args, (11, i32::MAX));
                Ok::<(), DbError>(())
            })
            .await;
    } else {
        fire(steps, HOOK, args).await;
    }
}

async fn comment_action(
    steps: &mut Steps<'_, '_, DbError>,
    hook: &str,
    id: u64,
    comment: &CommentFields,
) {
    if fired(hook) {
        let args = vec![
            Value::String(id.to_string().into_bytes()),
            wp_comment(id, comment),
        ];
        fire(steps, hook, args).await;
    }
}

async fn set_status(
    steps: &mut Steps<'_, '_, DbError>,
    id: u64,
    word: &str,
    notify: &impl AsyncFn(&mut Write<'_>, u64) -> Result<(), DbError>,
) -> bool {
    let status = match word {
        "hold" | "0" => "0",
        "approve" | "1" => "1",
        "spam" | "trash" => word,
        _ => return false,
    };
    let Some(comment) = step!(steps, comment_for_update(id)) else {
        return false;
    };
    if comment.approved == status {
        return false;
    }
    step!(steps, set_comment_status(id, status));
    status_action(steps, id, word, notify).await;
    if fired("transition_comment_status") {
        let changed = CommentFields {
            approved: status.into(),
            ..comment.clone()
        };
        let args = fired::transition(status, &comment.approved, wp_comment(id, &changed));
        fire(steps, "transition_comment_status", args).await;
    }
    update_count(steps, comment.post_id).await;
    true
}

/// `wp_trash_comment()`: the comment to the trash with its status and time
/// kept in meta; a note takes its approved reactions with it, and a top
/// level note its approved and held replying notes, which it records to
/// restore with it.
pub async fn trash_comment(
    write: &mut Write<'_>,
    context: Context<'_>,
    id: u64,
) -> Result<bool, DbError> {
    let mut steps = Steps::new(write);
    let trashed = trash(&mut steps, context, id).await;
    steps.finish(Ok(trashed))
}

async fn trash(steps: &mut Steps<'_, '_, DbError>, context: Context<'_>, id: u64) -> bool {
    // Without the Trash it deletes; a note's replies are moved up first, so
    // its query for them after finds none.
    if context.empty_trash_days == 0 {
        return Box::pin(delete(steps, context, id, (true, true))).await;
    }
    let Some(comment) = put_away(steps, context, id, "trash").await else {
        return false;
    };
    if comment.comment_type != "note" {
        return true;
    }
    for reaction in step!(steps, reaction_ids(id, true)) {
        Box::pin(trash(steps, context, reaction)).await;
    }
    if comment.parent != 0 {
        return true;
    }
    // The replies are approved or held, so each goes to the trash.
    let children = step!(steps, child_note_ids(id));
    delete_meta(steps, id, TRASH_CHILDREN).await;
    let list = (!children.is_empty()).then(|| {
        let list = (0..).zip(&children).map(|(n, child)| {
            (
                Key::Int(n),
                Value::Int(i64::try_from(*child).unwrap_or(i64::MAX)),
            )
        });
        Value::Array(list.collect())
    });
    for list in list.into_iter() {
        let add = async |w: &mut Write<'_>| {
            add_metadata(w, Meta::Comment, id, TRASH_CHILDREN, &list, false).await
        };
        steps.run(add).await;
    }
    // A child listed here is neither trashed nor missing, so its trash cannot fail.
    for child in children {
        Box::pin(trash(steps, context, child)).await;
    }
    true
}

/// `wp_spam_comment()`: the comment marked as spam, its status and time
/// kept in meta.
pub async fn spam_comment(
    write: &mut Write<'_>,
    context: Context<'_>,
    id: u64,
) -> Result<bool, DbError> {
    let mut steps = Steps::new(write);
    let spammed = put_away(&mut steps, context, id, "spam").await.is_some();
    steps.finish(Ok(spammed))
}

/// The comment `id` given `status`, the status it had and the time kept in
/// `_wp_trash_meta_*`: the comment as it was, if it changed.
async fn put_away(
    steps: &mut Steps<'_, '_, DbError>,
    context: Context<'_>,
    id: u64,
    status: &str,
) -> Option<CommentFields> {
    let comment = step!(steps, comment(id))?;
    let (before, after) = match status {
        "spam" => ("spam_comment", "spammed_comment"),
        _ => ("trash_comment", "trashed_comment"),
    };
    comment_action(steps, before, id, &comment).await;
    if !set_status(steps, id, status, &no_notice).await {
        return None;
    }
    delete_meta(steps, id, TRASH_STATUS).await;
    delete_meta(steps, id, TRASH_TIME).await;
    let old = Value::String(comment.approved.as_bytes().to_vec());
    let now = Value::Int(context.now);
    for (key, value) in [(TRASH_STATUS, &old), (TRASH_TIME, &now)] {
        let add =
            async |w: &mut Write<'_>| add_metadata(w, Meta::Comment, id, key, value, false).await;
        steps.run(add).await;
    }
    comment_action(steps, after, id, &comment).await;
    Some(comment)
}

/// `wp_unspam_comment()`: the status kept in meta back, held if none, and
/// the meta deleted.
pub async fn restore_comment(write: &mut Write<'_>, id: u64) -> Result<bool, DbError> {
    moderate(write, id, Moderation::Unspam, no_notice).await
}

/// `wp_untrash_comment()`: as [`restore_comment`], then a top level note's
/// replying notes trashed with it come back too.
pub async fn untrash_comment(write: &mut Write<'_>, id: u64) -> Result<bool, DbError> {
    moderate(write, id, Moderation::Untrash, no_notice).await
}

async fn restore(
    steps: &mut Steps<'_, '_, DbError>,
    id: u64,
    trash: bool,
    notify: &impl AsyncFn(&mut Write<'_>, u64) -> Result<(), DbError>,
) -> Option<CommentFields> {
    let comment = step!(steps, comment(id))?;
    let (before, after, keys) = if trash {
        (
            "untrash_comment",
            "untrashed_comment",
            [TRASH_TIME, TRASH_STATUS],
        )
    } else {
        (
            "unspam_comment",
            "unspammed_comment",
            [TRASH_STATUS, TRASH_TIME],
        )
    };
    comment_action(steps, before, id, &comment).await;
    let kept = step!(steps, meta_value(Meta::Comment, id, TRASH_STATUS));
    let status = kept.filter(|status| !is_empty_string(status));
    let status = String::from_utf8_lossy(status.as_deref().unwrap_or(b"0")).into_owned();
    if !set_status(steps, id, &status, notify).await {
        return None;
    }
    for key in keys {
        delete_meta(steps, id, key).await;
    }
    comment_action(steps, after, id, &comment).await;
    Some(comment)
}

async fn untrash(
    steps: &mut Steps<'_, '_, DbError>,
    id: u64,
    notify: &impl AsyncFn(&mut Write<'_>, u64) -> Result<(), DbError>,
) -> bool {
    let Some(comment) = restore(steps, id, true, notify).await else {
        return false;
    };
    if comment.comment_type != "note" || comment.parent != 0 {
        return true;
    }
    let recorded = step!(steps, meta_value(Meta::Comment, id, TRASH_CHILDREN));
    delete_meta(steps, id, TRASH_CHILDREN).await;
    let Some(Value::Array(children)) = recorded.as_deref().and_then(unserialize) else {
        return true;
    };
    let mut success = true;
    for (_, child) in children {
        let child = u64::try_from(child.to_int()).unwrap_or(0);
        // A child deleted, moved or restored in the meantime is skipped.
        let kept = step!(steps, comment(child));
        let kept = kept.is_some_and(|kept| {
            kept.comment_type == "note" && kept.parent == id && kept.approved == "trash"
        });
        if kept {
            success &= Box::pin(untrash(steps, child, notify)).await;
        }
    }
    success
}

/// `delete_comment_meta( $id, $key )`.
async fn delete_meta(steps: &mut Steps<'_, '_, DbError>, id: u64, key: &str) {
    let any = &Value::String(Vec::new());
    let deleted =
        async |w: &mut Write<'_>| delete_metadata(w, Meta::Comment, id, key, any, false).await;
    steps.run(deleted).await;
}

/// `wp_delete_comment()`: a comment not in the trash or spam goes to the
/// trash unless `force`; else a note's reactions are deleted, its replies
/// move up to its parent, its meta and the comment are deleted, and an
/// approved one recounts its post.
pub async fn delete_comment(
    write: &mut Write<'_>,
    context: Context<'_>,
    id: u64,
    force: bool,
) -> Result<bool, DbError> {
    let mut steps = Steps::new(write);
    let deleted = delete(&mut steps, context, id, (force, true)).await;
    steps.finish(Ok(deleted))
}

/// `wp_delete_comment( $id, true )` while `wp_delete_post()` defers the
/// counting: whether the post's count is to be updated once its comments
/// are gone.
pub(crate) async fn delete_comment_deferred(
    write: &mut Write<'_>,
    context: Context<'_>,
    id: u64,
) -> Result<bool, DbError> {
    let mut steps = Steps::new(write);
    let approved = step!(steps, comment(id)).is_some_and(|comment| comment.approved == "1");
    let deleted = delete(&mut steps, context, id, (true, false)).await;
    steps.finish(Ok(deleted && approved))
}

/// `wp_delete_comment( $id, $force )`, the post's count updated at once
/// unless `counted` is false.
async fn delete(
    steps: &mut Steps<'_, '_, DbError>,
    context: Context<'_>,
    id: u64,
    (force, counted): (bool, bool),
) -> bool {
    let Some(comment) = step!(steps, comment(id)) else {
        return false;
    };
    let to_trash = !force && context.empty_trash_days != 0;
    if to_trash && !matches!(comment.approved.as_str(), "trash" | "spam") {
        return trash(steps, context, id).await;
    }
    comment_action(steps, "delete_comment", id, &comment).await;
    // A note's reactions go with it, whatever their status, not up a level.
    if comment.comment_type == "note" {
        for reaction in step!(steps, reaction_ids(id, false)) {
            Box::pin(delete(steps, context, reaction, (true, counted))).await;
        }
    }
    step!(steps, reparent_comments(id, comment.parent));
    steps
        .run(async |w| delete_object_meta(w, Meta::Comment, id).await)
        .await;
    step!(steps, delete_comment(id));
    comment_action(steps, "deleted_comment", id, &comment).await;
    if comment.approved == "1" && counted {
        update_count(steps, comment.post_id).await;
    }
    status_action(steps, id, "delete", &no_notice).await;
    if fired("transition_comment_status") {
        let args = fired::transition("delete", &comment.approved, wp_comment(id, &comment));
        fire(steps, "transition_comment_status", args).await;
    }
    true
}

/// `wp_update_comment_count_now()`: the post's `comment_count` set to its
/// approved comments, notes and reactions left out, counted again (ADR 0012), then its
/// actions given the post as it was read. Nothing for post 0 or a missing post.
async fn update_count(steps: &mut Steps<'_, '_, DbError>, post: u64) {
    let read = steps.run(async |w| counted_post(w, post).await).await;
    let count = step!(steps, approved_comment_count(post));
    step!(steps, set_comment_count(post, count));
    steps
        .run(async |w| {
            count_stored(w, post, read);
            Ok::<(), DbError>(())
        })
        .await;
}

/// [`update_count`] as an action of its own, for a deferred count.
pub(crate) async fn update_comment_count(write: &mut Write<'_>, post: u64) -> Result<(), DbError> {
    let mut steps = Steps::new(write);
    update_count(&mut steps, post).await;
    steps.finish(Ok(()))
}

#[cfg(test)]
mod tests;
