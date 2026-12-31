// SPDX-License-Identifier: AGPL-3.0-or-later

//! The comments' writes (MVP 4.3): `create_item()`, `update_item()` and
//! `delete_item()` of `WP_REST_Comments_Controller`. A request whose checks
//! pass gives the [`Plan`] `hyscribe-http` writes with
//! `wp_allow_comment()` and `wp_insert_comment()`, `wp_update_comment()`,
//! the status functions, `wp_trash_comment()` or `wp_delete_comment()`.
//! A note is approved without `wp_allow_comment()`. A visitor's create is
//! refused, as `rest_allow_anonymous_comments` refuses it by default.

use hyscribe_model::hooks::{apply_filters, checked, has_filter};
use hyscribe_model::{CommentOrder, CommentQuery, CommentRow};
use hyscribe_phpser::{Key, Value, lookup, php_trim};

use super::{ROUTE, find, get_comment, prepare};
use crate::Context;
use crate::hooks::{pre_insert, preprocess_comment};
use crate::posts::write::{Outcome, Plan, Write, Writing, date_with_gmt, invalid};
use crate::request::{Arg, Params, Sanitize, arg, force_arg, typed};
use crate::response::{Response, RestError, text};
use crate::schema::validate_value_from_schema;

/// What a create or update writes, unslashed: `$prepared_comment` where the
/// request gives it, and the status to give the comment after.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CommentSave {
    /// The comment to update, 0 to create one.
    pub id: u64,
    /// `comment_post_ID`.
    pub post_id: Option<u64>,
    /// `comment_parent`.
    pub parent: Option<u64>,
    /// `user_id`.
    pub user_id: Option<u64>,
    /// `comment_author`.
    pub author: Option<Vec<u8>>,
    /// `comment_author_email`.
    pub author_email: Option<Vec<u8>>,
    /// `comment_author_url`.
    pub author_url: Option<Vec<u8>>,
    /// `comment_author_IP`: the request's address.
    pub author_ip: Vec<u8>,
    /// `comment_agent`.
    pub agent: Option<Vec<u8>>,
    /// `comment_content`, trimmed.
    pub content: Option<Vec<u8>>,
    /// `comment_date` and `comment_date_gmt`; a new comment's are now
    /// where none is given.
    pub date: Option<(String, String)>,
    /// `handle_status_param()` of this status after the write.
    pub status: Option<Vec<u8>>,
    /// Whether the comment's user has `moderate_comments`, which approves
    /// a new comment.
    pub moderate_comments: bool,
    /// Whether the current user may moderate or manage options, which
    /// skips the flood check.
    pub skip_flood: bool,
    /// Whether `wp_update_comment()` filters the content through kses.
    pub kses: bool,
    /// A note, which is approved without `wp_allow_comment()`.
    pub note: bool,
    /// A reaction (7.2), approved the same way, its content the emoji's key.
    pub reaction: bool,
    /// What the comment's `meta` writes after its status, `null` to delete
    /// it: `_wp_note_status`.
    pub meta: Vec<(&'static str, Value)>,
}

/// `wp_get_comment_fields_max_lengths()` of the core tables.
const MAX_LENGTHS: [(&str, usize); 4] = [
    ("comment_author_column_length", 245),
    ("comment_author_email_column_length", 100),
    ("comment_author_url_column_length", 200),
    ("comment_content_column_length", 65525),
];

/// The ported write of the route `regex`'s endpoint `index`, if any.
pub(crate) fn writing(regex: &str, index: usize) -> Option<Writing> {
    let item = "/wp/v2/comments/(?P<id>[\\d]+)";
    let plan: fn(&Context, &Params) -> Result<Plan, RestError> = match (regex, index) {
        (ROUTE, 1) => plan_create,
        (_, 1) if regex == item => plan_update,
        (_, 2) if regex == item => plan_delete,
        _ => return None,
    };
    Some(Writing::plain(plan, finish))
}

/// The schema of a comment's `meta`: the registered note status.
const NOTE_META: &str = r#"{"type":"object","properties":{"_wp_note_status":{"type":"string","enum":["resolved","reopen"]}}}"#;

/// `get_endpoint_args_for_item_schema()` of a create (with defaults) or an
/// update.
pub(super) fn save_args(create: bool) -> Vec<Arg> {
    let string = r#"{"type":"string"}"#;
    let date = r#"{"type":"string","format":"date-time"}"#;
    let id = if create {
        r#"{"type":"integer","minimum":0,"default":0}"#
    } else {
        r#"{"type":"integer","minimum":0}"#
    };
    let value = |name, schema| arg(name, schema, true, Sanitize::Value);
    vec![
        value("author", r#"{"type":"integer"}"#),
        arg("author_email", string, false, Sanitize::Site(author_email)),
        value("author_ip", r#"{"type":"string","format":"ip"}"#),
        arg("author_name", string, true, Sanitize::TextField),
        value("author_url", r#"{"type":"string","format":"uri"}"#),
        arg("author_user_agent", string, true, Sanitize::TextField),
        arg("content", r#"{"type":"object"}"#, false, Sanitize::Endpoint),
        value("date", date),
        value("date_gmt", date),
        value("parent", id),
        value("post", id),
        arg("status", string, true, Sanitize::Key),
        arg("meta", NOTE_META, true, Sanitize::IsArray),
    ]
}

/// A comment's delete: `force`, false unless given, and the post's
/// password.
pub(super) fn delete_args() -> Vec<Arg> {
    vec![
        typed("id", r#"{"type":"integer"}"#),
        force_arg(),
        typed("password", r#"{"type":"string"}"#),
    ]
}

/// `check_comment_author_email()`: an empty address as given, any other
/// checked as an email address.
fn author_email(_: &Context, email: &Value) -> crate::schema::Checked<Value> {
    let email = text(email.to_php_string());
    if !email.is_empty() {
        let schema = hyscribe_phpser::json_decode(br#"{"type":"string","format":"email"}"#);
        validate_value_from_schema(&email, &schema.unwrap_or_default(), "author_email")?;
    }
    Ok(email)
}

/// `prepare_item_for_database()`, with the request's address and user
/// agent.
fn prepared(context: &Context, params: &Params) -> Result<CommentSave, RestError> {
    let content = match params.get("content") {
        Some(Value::String(content)) => Some(content),
        Some(Value::Array(parts)) => match lookup(parts, "raw") {
            Some(Value::String(raw)) => Some(raw),
            _ => None,
        },
        _ => None,
    };
    let id = |name| params.get(name).map(|id| id.to_int().unsigned_abs());
    let given = |name| params.get(name).map(Value::to_php_string);
    let filled = |name| given(name).filter(|text| !Value::String(text.clone()).is_empty());
    let user = match params.get("author") {
        Some(author) => {
            let user = u64::try_from(author.to_int()).ok();
            let user = user.and_then(|id| context.site.user(id));
            let message = "Invalid comment author ID.";
            Some(user.ok_or_else(|| invalid("rest_comment_author_invalid", message))?)
        }
        None => None,
    };
    // `rest_is_ip_address()` of `$_SERVER['REMOTE_ADDR']`.
    let address = std::str::from_utf8(context.remote_addr).ok();
    let valid = address.is_some_and(|address| address.parse::<std::net::IpAddr>().is_ok());
    let header = context.user_agent.map(<[u8]>::to_vec);
    let header = header.filter(|agent| !Value::String(agent.clone()).is_empty());
    let zone = context.zone();
    Ok(CommentSave {
        content: content.map(|content| php_trim(content).to_vec()),
        post_id: id("post"),
        parent: id("parent"),
        user_id: user.as_ref().map(|user| user.id),
        author: given("author_name").or_else(|| user.as_ref().map(|u| u.display_name.clone())),
        author_email: given("author_email").or_else(|| user.as_ref().map(|u| u.email.clone())),
        author_url: given("author_url").or_else(|| user.as_ref().map(|u| u.url.clone())),
        author_ip: match (given("author_ip"), valid) {
            (Some(ip), _) if context.can("moderate_comments") => ip,
            (_, true) => context.remote_addr.to_vec(),
            (_, false) => b"127.0.0.1".to_vec(),
        },
        agent: filled("author_user_agent").or(header),
        date: match (filled("date"), filled("date_gmt")) {
            (Some(date), _) => Some(date_with_gmt(&date, false, zone)),
            (None, Some(date)) => Some(date_with_gmt(&date, true, zone)),
            (None, None) => None,
        },
        status: given("status"),
        ..CommentSave::default()
    })
}

/// The kinds of a note's `_wp_note_status`.
const NOTE_STATUSES: [&[u8]; 2] = [b"resolved", b"reopen"];

/// The `_wp_note_status` of the request's `meta`, as given.
fn note_status(params: &Params) -> Option<&Value> {
    let meta = params.get("meta").and_then(Value::as_array);
    meta.and_then(|meta| lookup(meta, "_wp_note_status"))
}

/// A `_wp_note_status` that resolves or reopens a note.
fn resolves(params: &Params) -> bool {
    let status = note_status(params);
    matches!(status, Some(Value::String(kind)) if NOTE_STATUSES.contains(&kind.as_slice()))
}

/// `update_value()` of a comment's `meta`: the `_wp_note_status` it allows,
/// or `null` to delete one `stored` that its schema takes, for a user who
/// may edit the comment on `post`. PHP checks it once the comment is
/// written, so what it refuses is not ported.
fn meta_updates(
    context: &Context,
    params: &Params,
    (post, stored): (u64, &[u8]),
) -> Result<Vec<(&'static str, Value)>, RestError> {
    let status = match note_status(params) {
        None => return Ok(Vec::new()),
        Some(Value::Null) if NOTE_STATUSES.contains(&stored) => Value::Null,
        Some(status) if resolves(params) => status.clone(),
        Some(_) => return Err(RestError::not_ported()),
    };
    // The field's `auth_callback` is `edit_comment`, which `edit_post` of the
    // comment's post gives.
    if !context.can_for("edit_post", post) {
        return Err(RestError::not_ported());
    }
    Ok(vec![("_wp_note_status", status)])
}

/// What `create_item()` adds to the comment it checks.
struct Creation<'a> {
    /// The request's `type`, empty for its default, `comment`.
    kind: &'a [u8],
    params: &'a Params,
    /// Whether the request gave the content, which then leads the data.
    given: bool,
}

/// The `$check` of `check_is_comment_content_allowed()`: the prepared
/// comment in PHP's order, then what `wp_parse_args()` defaults. The
/// commenter's email and IP address, which are personal, are left out, as
/// where the front end asks.
fn content_check(save: &CommentSave, create: Option<&Creation>) -> Value {
    let id = |id: u64| Value::Int(id.cast_signed());
    let text = |text: &[u8]| Value::String(text.to_vec());
    let field = |field: &Option<Vec<u8>>| field.as_deref().map(text);
    let content = text(save.content.as_deref().unwrap_or_default());
    let (date, gmt) = match &save.date {
        Some((date, gmt)) => (Some(text(date.as_bytes())), Some(text(gmt.as_bytes()))),
        None => (None, None),
    };
    let mut data: Vec<(&str, Value)> = Vec::new();
    if create.is_none_or(|create| create.given) {
        data.push(("comment_content", content.clone()));
    }
    let fields = [
        ("comment_post_ID", save.post_id.map(id)),
        ("comment_parent", save.parent.map(id)),
        ("user_id", save.user_id.map(id)),
        ("comment_author", field(&save.author)),
        ("comment_author_url", field(&save.author_url)),
        ("comment_agent", field(&save.agent)),
        ("comment_date", date),
        ("comment_date_gmt", gmt),
    ];
    for (key, value) in fields {
        if let Some(value) = value {
            data.push((key, value));
        }
    }
    if let Some(create) = create {
        let kind = if create.kind.is_empty() {
            b"comment".as_slice()
        } else {
            create.kind
        };
        data.push(("comment_type", Value::String(kind.to_vec())));
        if !create.given {
            data.push(("comment_content", content));
        }
        if let Some(status) = note_status(create.params)
            && !matches!(status, Value::Null)
        {
            let meta = vec![(Key::String(b"_wp_note_status".to_vec()), status.clone())];
            data.push(("meta", Value::Array(meta)));
        }
    }
    let defaults = [
        ("comment_post_ID", Value::Int(0)),
        ("comment_author", Value::Null),
        ("comment_author_url", Value::Null),
        ("comment_parent", Value::Int(0)),
        ("user_id", Value::Int(0)),
    ];
    for (key, value) in defaults {
        if !data.iter().any(|(name, _)| *name == key) {
            data.push((key, value));
        }
    }
    let data = data.into_iter();
    let data = data.map(|(key, value)| (Key::String(key.into()), value));
    Value::Array(data.collect())
}

/// `check_is_comment_content_allowed()`: content, where given, is not
/// empty once trimmed, unless an extension's `allow_empty_comment` allows
/// it, or the comment is a note that resolves or reopens. A callback that
/// did not run to its end allows nothing.
fn content_allowed(save: &CommentSave, create: Option<Creation>) -> Result<(), RestError> {
    let Some(content) = save.content.as_deref() else {
        return Ok(());
    };
    let hook = "allow_empty_comment";
    if has_filter(hook) {
        let check = content_check(save, create.as_ref());
        let fire = || apply_filters(hook, Value::Bool(false), &[&check]);
        if let (Value::Bool(true), Ok(())) = checked(hook, fire) {
            return Ok(());
        }
    }
    let resolves = create.is_some_and(|create| create.kind == b"note" && resolves(create.params));
    if content.is_empty() && !resolves {
        return Err(invalid(
            "rest_comment_content_invalid",
            "Invalid comment content.",
        ));
    }
    Ok(())
}

/// `wp_check_comment_data_max_lengths()`, by bytes.
fn max_lengths(save: &CommentSave) -> Result<(), RestError> {
    let fields = [
        &save.author,
        &save.author_email,
        &save.author_url,
        &save.content,
    ];
    for ((code, max), value) in MAX_LENGTHS.into_iter().zip(fields) {
        if value.as_ref().is_some_and(|value| value.len() > max) {
            return Err(invalid(
                code,
                "Comment field exceeds maximum length allowed.",
            ));
        }
    }
    Ok(())
}

/// The hex keys of the emoji a reaction accepts.
const REACTION_KEYS: [&[u8]; 7] = [
    b"1f44d", b"2795", b"2764", b"1f389", b"1f604", b"1f440", b"1f680",
];

fn parent_error(message: &str) -> RestError {
    invalid("rest_comment_invalid_parent", message)
}

/// `check_note_parent()`: a note on the same post, `post` 0 being any.
pub(super) fn note_parent(context: &Context, parent: u64, post: u64) -> Result<(), RestError> {
    match find(context, parent) {
        Some(row)
            if row.comment.comment_type == b"note"
                && (post == 0 || post == row.comment.post_id) =>
        {
            Ok(())
        }
        _ => Err(parent_error(
            "A note reply must be attached to a note on the same post.",
        )),
    }
}

/// `is_thread_resolved()`: whether the root of the note's thread is
/// approved, which resolving a thread does.
pub(super) fn thread_resolved(context: &Context, note: CommentRow) -> bool {
    let mut visited = vec![note.comment.id];
    let mut root = note;
    while root.comment.parent != 0 {
        match find(context, root.comment.parent) {
            Some(ancestor) if !visited.contains(&ancestor.comment.id) => {
                visited.push(ancestor.comment.id);
                root = ancestor;
            }
            _ => break,
        }
    }
    root.approved == "1"
}

/// A reaction's content as `create_item()` reads it: a string, or the
/// `raw` of an object.
fn raw_content(params: &Params) -> Vec<u8> {
    match params.get("content") {
        Some(Value::String(content)) => content.clone(),
        Some(Value::Array(parts)) => match lookup(parts, "raw") {
            Some(Value::String(raw)) => raw.clone(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// `create_item()`'s checks of a reaction, in PHP's order: the emoji's key
/// it is stored as.
fn reaction_key(context: &Context, params: &Params) -> Result<Vec<u8>, RestError> {
    let id = |name| params.get(name).map_or(0, |id| id.to_int().unsigned_abs());
    let (parent, post) = (id("parent"), id("post"));
    if parent == 0 {
        return Err(parent_error("A reaction must have a parent note."));
    }
    let Some(note) = find(context, parent).filter(|row| row.comment.comment_type == b"note") else {
        return Err(parent_error("A reaction must be attached to a note."));
    };
    if post != 0 && post != note.comment.post_id {
        return Err(parent_error(
            "A reaction must be attached to a note on the same post.",
        ));
    }
    if matches!(note.approved.as_str(), "trash" | "spam") {
        return Err(parent_error(
            "A reaction cannot be added to a trashed or spam note.",
        ));
    }
    if thread_resolved(context, note) {
        return Err(parent_error(
            "A reaction cannot be added to a resolved note.",
        ));
    }
    let content = hyscribe_kses::wp_strip_all_tags(&raw_content(params), false);
    let key = php_trim(&content).to_vec();
    if !REACTION_KEYS.contains(&key.as_slice()) {
        return Err(invalid(
            "rest_comment_invalid_reaction",
            "Invalid reaction emoji.",
        ));
    }
    let status = params.get("status").map(Value::to_php_string);
    if status.is_some_and(|status| !matches!(status.as_slice(), b"approve" | b"approved" | b"1")) {
        let message = "A reaction cannot be created with that status.";
        return Err(invalid("rest_comment_invalid_status", message));
    }
    let existing = CommentQuery {
        approved: Some(vec!["1".into()]),
        types: vec!["reaction".into()],
        parents: vec![parent],
        posts: vec![post],
        authors: vec![context.user],
        order: vec![(CommentOrder::Id, false)],
        ..CommentQuery::default()
    };
    let duplicate = context.site.comments(&existing).into_iter().any(|row| {
        php_trim(&hyscribe_kses::wp_strip_all_tags(
            &row.comment.content,
            false,
        )) == key.as_slice()
    });
    if duplicate {
        let message = "You have already reacted with this emoji.";
        return Err(RestError::status(
            "rest_comment_duplicate_reaction",
            message,
            409,
        ));
    }
    Ok(key)
}

/// `create_item()` up to `wp_allow_comment()`, which is written with it.
fn plan_create(context: &Context, params: &Params) -> Result<Plan, RestError> {
    if params.get("id").is_some_and(|id| !id.is_empty()) {
        return Err(invalid(
            "rest_comment_exists",
            "Cannot create existing comment.",
        ));
    }
    let kind = params.text("type");
    let known = matches!(kind.as_slice(), b"comment" | b"note" | b"reaction");
    if !Value::String(kind.clone()).is_empty() && !known {
        let message = "Cannot create a comment with that type.";
        return Err(invalid("rest_invalid_comment_type", message));
    }
    if kind == b"note" {
        let id = |name| params.get(name).map_or(0, |id| id.to_int().unsigned_abs());
        if id("parent") != 0 {
            note_parent(context, id("parent"), id("post"))?;
        }
    }
    let reaction = (kind == b"reaction")
        .then(|| reaction_key(context, params))
        .transpose()?;
    // Its type, none or `comment`, is stored as `comment`.
    let mut save = prepared(context, params)?;
    save.note = kind == b"note";
    let given = save.content.is_some();
    let reacting = reaction.is_some();
    if let Some(key) = reaction {
        save.reaction = true;
        save.content = Some(key);
        save.status = None;
    }
    save.content = Some(save.content.unwrap_or_default());
    let creation = Creation {
        kind: &kind,
        params,
        given,
    };
    content_allowed(&save, Some(creation))?;
    let empty = |field: &Option<Vec<u8>>| {
        field
            .as_ref()
            .is_none_or(|field| Value::String(field.clone()).is_empty())
    };
    // `user_id` is set only for an author who exists, never 0.
    let missing = save.user_id.is_none()
        && empty(&save.author)
        && empty(&save.author_email)
        && empty(&save.author_url);
    if missing && let Some(user) = context.site.user(context.user) {
        save.user_id = Some(user.id);
        save.author = Some(user.display_name);
        save.author_email = Some(user.email);
        save.author_url = Some(user.url);
    }
    if reacting {
        // Pinned to the current user, whatever the request carried.
        let user = context.site.user(context.user).unwrap_or_default();
        save.user_id = Some(user.id);
        save.author = Some(user.display_name);
        save.author_email = Some(user.email);
        save.author_url = Some(user.url);
    }
    let required = context.option("require_name_email").unwrap_or_default();
    if !Value::String(required).is_empty() && (empty(&save.author) || empty(&save.author_email)) {
        let message = "Creating a comment requires valid author name and email values.";
        return Err(invalid("rest_comment_author_data_required", message));
    }
    max_lengths(&save)?;
    let user = save.user_id.unwrap_or_default();
    save.moderate_comments = user != 0 && context.site.can(user, "moderate_comments", &[]);
    save.skip_flood = context.can("manage_options") || context.can("moderate_comments");
    let post = save.post_id.unwrap_or_default();
    save.meta = meta_updates(context, params, (post, b""))?;
    let save = pre_insert(context, "comment", save, params)?;
    preprocess_comment(context)?;
    Ok(Plan::new(
        context,
        Write::Comment(Box::new(save)),
        Value::Null,
    ))
}

/// `update_item()` up to `wp_update_comment()`.
fn plan_update(context: &Context, params: &Params) -> Result<Plan, RestError> {
    // The permission check found it.
    let row = get_comment(context, params).unwrap_or_default();
    let comment = &row.comment;
    let kind = match comment.comment_type.as_slice() {
        b"" => b"comment".to_vec(),
        kind => kind.to_vec(),
    };
    if params
        .get("type")
        .is_some_and(|given| given.to_php_string() != kind)
    {
        let message = "Sorry, you are not allowed to change the comment type.";
        return Err(RestError::status("rest_comment_invalid_type", message, 404));
    }
    if comment.comment_type == b"note" {
        super::note_move(context, params, comment)?;
    }
    // Re-sending the current author changes nothing: the author's details
    // are not refreshed from their account (WordPress 7.2).
    let mut params = params.clone();
    let current = i64::try_from(comment.user_id).ok();
    if params.get("author").map(Value::to_int) == current {
        let author = Key::String(b"author".to_vec());
        for source in params.sources_mut() {
            source.retain(|(key, _)| *key != author);
        }
    }
    let params = &params;
    let mut save = prepared(context, params)?;
    save.id = comment.id;
    content_allowed(&save, None)?;
    max_lengths(&save)?;
    // `wp_update_comment()` filters the content unless the user and the
    // comment's author may post unfiltered HTML.
    let author = save.user_id.unwrap_or(comment.user_id);
    let unfiltered = [
        context.can("unfiltered_html"),
        context.site.can(author, "unfiltered_html", &[]),
    ];
    save.kses = unfiltered.contains(&false);
    save.meta = meta_updates(context, params, (comment.post_id, &row.note_status))?;
    preprocess_comment(context)?;
    Ok(Plan::new(
        context,
        Write::Comment(Box::new(save)),
        Value::Null,
    ))
}

/// `delete_item()` up to its write: deleted with `force`, else to the
/// trash, which keeps it for `EMPTY_TRASH_DAYS`.
fn plan_delete(context: &Context, params: &Params) -> Result<Plan, RestError> {
    // The permission check found it.
    let row = get_comment(context, params).unwrap_or_default();
    let mut edit = params.clone();
    edit.set("context", text("edit"));
    if params.get("force").is_some_and(|force| !force.is_empty()) {
        let previous = prepare(context, &edit, &row).data;
        return Ok(Plan::new(
            context,
            Write::DeleteComment(row.comment.id),
            previous,
        ));
    }
    if !context.site.uses_trash() {
        let message = "The comment does not support trashing. Set 'force=true' to delete.";
        return Err(RestError::status("rest_trash_not_supported", message, 501));
    }
    if row.approved == "trash" {
        let message = "The comment has already been trashed.";
        return Err(RestError::status("rest_already_trashed", message, 410));
    }
    Ok(Plan::new(
        context,
        Write::TrashComment(row.comment.id),
        Value::Null,
    ))
}

/// The answer once written: the comment, a new one with `201`; a deleted
/// comment's answer as it was; or PHP's error where it refused.
fn finish(
    context: &Context,
    params: &mut Params,
    plan: Plan,
    outcome: Outcome,
) -> Result<Response, RestError> {
    let id = match outcome {
        Outcome::Written(id) => id,
        Outcome::Failed(code, message, status) => {
            return Err(RestError::status(code, &message, status));
        }
        Outcome::Refused("comment_duplicate") => {
            let message =
                "Duplicate comment detected; it looks as though you&#8217;ve already said that!";
            return Err(RestError::status("comment_duplicate", message, 409));
        }
        Outcome::Refused("comment_flood") => {
            let message = "You are posting comments too quickly. Slow down.";
            return Err(invalid("comment_flood", message));
        }
        Outcome::Refused("rest_comment_failed_edit") => {
            let message = "Updating comment failed.";
            return Err(RestError::status("rest_comment_failed_edit", message, 500));
        }
        _ => {
            let message = "The comment cannot be deleted.";
            return Err(RestError::status("rest_cannot_delete", message, 500));
        }
    };
    if let Write::DeleteComment(_) = plan.write {
        return Ok(plan.deleted());
    }
    let created = matches!(&plan.write, Write::Comment(save) if save.id == 0);
    let edit = !created || context.can("moderate_comments");
    params.set("context", text(if edit { "edit" } else { "view" }));
    let found = super::find(context, id).unwrap_or_default();
    let mut response = prepare(context, params, &found);
    if created {
        response.status = 201;
        response.header("Location", &context.rest_url(&format!("{ROUTE}/{id}")));
    }
    Ok(response)
}
