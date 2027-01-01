// SPDX-License-Identifier: AGPL-3.0-or-later

//! `WP_REST_Comments_Controller`: `/wp/v2/comments` and its items, read
//! only.

use hyscribe_kses::sanitize_key;
use hyscribe_model::{Comment, CommentOrder, CommentQuery, CommentReader, CommentRow, Post};
use hyscribe_phpser::{Key, Value, add_query_arg, hash_equals};
use hyscribe_render::date::{Zone, format_unix, stored_unix};
use hyscribe_render::link::item_route;
use hyscribe_render::{Closing, Discussed, comment_avatar_url, front_comment_text};

use crate::fields::{Properties, fields_for_response, item_response, links_wanted};
use crate::filters::entry;
use crate::request::{Arg, Params, Sanitize, arg, collection_args, string_arg, typed};
use crate::response::{Response, RestError, int, list, object, paginate, text};
use crate::schema::{Checked, parse_date, parse_list, prepare_value};
use crate::terms::ids;
use crate::types::context_arg;
use crate::users::{avatar_urls, rfc3339};
use crate::{Context, Endpoint};

pub(crate) mod write;

const ALL: &[&str] = &["view", "edit", "embed"];

/// The schema's properties and their contexts; `author_avatar_urls` only
/// while the site shows avatars.
const PROPERTIES: &Properties = &[
    ("id", ALL),
    ("author", ALL),
    ("author_email", &["edit"]),
    ("author_ip", &["edit"]),
    ("author_name", ALL),
    ("author_url", ALL),
    ("author_user_agent", &["edit"]),
    ("content", ALL),
    ("date", ALL),
    ("date_gmt", &["view", "edit"]),
    ("link", ALL),
    ("parent", ALL),
    ("post", &["view", "edit"]),
    ("status", &["view", "edit"]),
    ("type", ALL),
    ("author_avatar_urls", ALL),
    ("meta", &["view", "edit"]),
    ("reaction_summary", &["view", "edit"]),
];

const ROUTE: &str = "/wp/v2/comments";

fn properties(context: &Context) -> Vec<(&'static str, &'static [&'static str])> {
    let avatars = shows_avatars(context);
    PROPERTIES
        .iter()
        .filter(|(name, _)| *name != "author_avatar_urls" || avatars)
        .copied()
        .collect()
}

/// `get_option( 'show_avatars' )`.
pub(crate) fn shows_avatars(context: &Context) -> bool {
    !Value::String(context.option("show_avatars").unwrap_or_default()).is_empty()
}

/// The collection's arguments, `get_collection_params()`.
fn items_args() -> Vec<Arg> {
    let ints = r#"{"type":"array","items":{"type":"integer"}}"#;
    let ints_or_none = r#"{"type":"array","items":{"type":"integer"},"default":[]}"#;
    let natural_or_none = r#"{"type":"array","items":{"type":"integer","minimum":0},"default":[]}"#;
    let date = r#"{"type":"string","format":"date-time"}"#;
    let mut args = collection_args();
    args.extend([
        typed("after", date),
        typed("author", ints),
        typed("author_exclude", ints),
        typed("author_email", r#"{"default":null,"format":"email","type":"string"}"#),
        typed("before", date),
        typed("exclude", ints_or_none),
        typed("include", ints_or_none),
        typed("offset", r#"{"type":"integer"}"#),
        typed("order", r#"{"type":"string","default":"desc","enum":["asc","desc"]}"#),
        typed("orderby", r#"{"type":"string","default":"date_gmt","enum":["date","date_gmt","id","include","post","parent","type"]}"#),
        typed("parent", natural_or_none),
        typed("parent_exclude", ints_or_none),
        typed("post", ints_or_none),
        arg(
            "status",
            r#"{"default":["approve"],"type":"array","items":{"type":"string"}}"#,
            true,
            Sanitize::Site(comment_statuses),
        ),
        arg(
            "type",
            r#"{"default":"comment","type":"string"}"#,
            true,
            Sanitize::Key,
        ),
        string_arg("password"),
    ]);
    args
}

/// Whether a comment type is read as a note's: a note or, since 7.2, a
/// reaction to one.
fn is_note_type(kind: &[u8]) -> bool {
    matches!(kind, b"note" | b"reaction")
}

/// `sanitize_comment_statuses()` (7.2) after the schema's check: the
/// statuses as keys, each once, without an empty one.
fn comment_statuses(_: &Context, value: &Value) -> Checked<Value> {
    let mut keys: Vec<String> = Vec::new();
    for (_, status) in parse_list(value) {
        let key = sanitize_key(&status.to_php_string());
        if !key.is_empty() && !keys.contains(&key) {
            keys.push(key);
        }
    }
    Ok(list(keys.into_iter().map(text).collect()))
}

/// The request's `status`, as its sanitizer left it.
fn statuses(params: &Params) -> Vec<String> {
    let given = params.get("status").cloned().unwrap_or_default();
    parse_list(&given)
        .into_iter()
        .map(|(_, status)| String::from_utf8_lossy(&status.to_php_string()).into_owned())
        .collect()
}

/// The endpoints of the route `regex`, if ported.
pub(crate) fn endpoints(regex: &str) -> Option<Vec<Endpoint>> {
    let id = || typed("id", r#"{"type":"integer"}"#);
    match regex {
        ROUTE => Some(vec![
            Endpoint {
                args: items_args(),
                permission: items_permission,
                callback: Some(items),
            },
            Endpoint {
                args: write::save_args(true),
                permission: create_permission,
                callback: None,
            },
        ]),
        "/wp/v2/comments/(?P<id>[\\d]+)" => {
            let password = string_arg("password");
            let mut update = vec![id()];
            update.extend(write::save_args(false));
            Some(vec![
                Endpoint {
                    args: vec![id(), context_arg(), password],
                    permission: item_permission,
                    callback: Some(item),
                },
                Endpoint {
                    args: update,
                    permission: edit_permission,
                    callback: None,
                },
                Endpoint {
                    args: write::delete_args(),
                    permission: delete_permission,
                    callback: None,
                },
            ])
        }
        _ => None,
    }
}

fn post_ids(params: &Params) -> Vec<Value> {
    parse_list(&params.get("post").cloned().unwrap_or_default())
        .into_iter()
        .map(|(_, id)| id)
        .collect()
}

/// `get_items_permissions_check()`.
fn items_permission(context: &Context, params: &Params) -> Result<(), RestError> {
    let note = is_note_type(&params.text("type"));
    let edit = params.context() == b"edit";
    let posts = params.get("post").is_some_and(|post| !post.is_empty());
    let protected = ["author", "author_exclude", "author_email", "type", "status"];
    let forbidden = || -> Vec<&str> {
        protected
            .iter()
            .copied()
            .filter(|name| match *name {
                "status" => statuses(params) != ["approve"],
                "type" => params.text(name) != b"comment",
                name => params.get(name).is_some_and(|value| !value.is_empty()),
            })
            .collect()
    };
    let not_permitted = |names: Vec<&str>| {
        let message = format!("Query parameter not permitted: {}", names.join(", "));
        context.forbidden("rest_forbidden_param", &message)
    };
    if posts {
        for id in post_ids(params) {
            let post = context
                .site
                .post(u64::try_from(id.to_int()).unwrap_or_default());
            match &post {
                Some(post) if id.to_int() != 0 && !can_read_post(context, params, post) => {
                    let message = "Sorry, you are not allowed to read the post for this comment.";
                    return Err(context.forbidden("rest_cannot_read_post", message));
                }
                _ if id == Value::Int(0) && !context.can("moderate_comments") => {
                    let message = "Sorry, you are not allowed to read comments without a post.";
                    return Err(context.forbidden("rest_cannot_read", message));
                }
                _ => {}
            }
            if let Some(post) = post.filter(|post| note && !supports_notes(&post.post_type)) {
                if context.can_for("edit_post", post.id) {
                    let message = "Sorry, this post type does not support notes.";
                    return Err(RestError::status(
                        "rest_comment_not_supported_post_type",
                        message,
                        403,
                    ));
                }
                return Err(not_permitted(forbidden()));
            }
        }
    }
    if edit && note && posts {
        for id in post_ids(params) {
            let allowed =
                u64::try_from(id.to_int()).is_ok_and(|id| context.can_for("edit_post", id));
            if !allowed {
                let message = "Sorry, you are not allowed to edit comments.";
                return Err(context.forbidden("rest_forbidden_context", message));
            }
        }
    } else if edit && !context.can("moderate_comments") {
        let message = "Sorry, you are not allowed to edit comments.";
        return Err(context.forbidden("rest_forbidden_context", message));
    }
    let names = forbidden();
    if !context.can("edit_posts") && !names.is_empty() {
        return Err(not_permitted(names));
    }
    Ok(())
}

/// `check_post_type_supports_notes()`: the post type's `editor` support
/// with notes, which no post type shown in REST has on its own.
pub fn supports_notes(post_type: &str) -> bool {
    supports_notes_in(crate::types::supports(post_type, "editor"))
}

/// Whether a post type's `editor` support value enables notes.
pub(crate) fn supports_notes_in(editor: Option<&Value>) -> bool {
    editor.and_then(Value::as_array).is_some_and(|items| {
        items
            .iter()
            .any(|(_, item)| item.get_str("notes").is_some_and(|notes| !notes.is_empty()))
    })
}

/// `check_read_post_permission()`.
fn can_read_post(context: &Context, params: &Params, post: &Post) -> bool {
    if !crate::posts::shown_in_rest(context, &post.post_type) {
        return false;
    }
    let posts = post_ids(params);
    let requested = (params.get("post").is_some_and(|post| !post.is_empty())
        && (!matches!(params.get("post"), Some(Value::Array(_))) || posts.len() == 1))
        || params.get("id").is_some_and(|id| !id.is_empty());
    let unlocked = requested && can_access_password(context, params, post);
    if context.post_password_required(post, unlocked) {
        return context.can_for("edit_post", post.id);
    }
    // The post type's controller: the patterns' and global styles' own.
    match post.post_type.as_str() {
        "wp_global_styles" => context.can_for("read_post", post.id),
        "wp_block" => context.can_for("read_post", post.id) && readable(context, post),
        _ => readable(context, post),
    }
}

/// `WP_REST_Posts_Controller::can_access_password_content()`.
fn can_access_password(context: &Context, params: &Params, post: &Post) -> bool {
    if post.password.is_empty() {
        return false;
    }
    if params.context() == b"edit" && context.can_for("edit_post", post.id) {
        return true;
    }
    let password = params.text("password");
    !Value::String(password.clone()).is_empty() && hash_equals(&post.password, &password)
}

/// `WP_REST_Posts_Controller::check_read_permission()`.
fn readable(context: &Context, post: &Post) -> bool {
    if !crate::posts::shown_in_rest(context, &post.post_type) {
        return false;
    }
    // `publish` is the only public status.
    if post.status == "publish" || context.can_for("read_post", post.id) {
        return true;
    }
    // No post has the ID 0, a parent of none.
    let parent = (post.status == "inherit")
        .then(|| context.site.post(post.parent))
        .flatten();
    match parent {
        Some(parent) => readable(context, &parent),
        None => post.status == "inherit",
    }
}

/// The comment `id`.
fn find(context: &Context, id: u64) -> Option<CommentRow> {
    let query = CommentQuery {
        include: vec![id],
        by_id: true,
        ..CommentQuery::default()
    };
    context.site.comments(&query).into_iter().next()
}

/// `get_comment()`: the comment of the route's ID, and its post there.
fn get_comment(context: &Context, params: &Params) -> Result<CommentRow, RestError> {
    let invalid = || RestError::status("rest_comment_invalid_id", "Invalid comment ID.", 404);
    let id = params.get("id").map_or(0, Value::to_int);
    if id <= 0 {
        return Err(invalid());
    }
    let row = find(context, id.unsigned_abs()).ok_or_else(invalid)?;
    let post = row.comment.post_id;
    if post != 0 && context.site.post(post).is_none() {
        return Err(RestError::status(
            "rest_post_invalid_id",
            "Invalid post ID.",
            404,
        ));
    }
    Ok(row)
}

/// `check_read_permission()`.
fn can_read(context: &Context, params: &Params, row: &CommentRow) -> bool {
    let comment = &row.comment;
    let post = (!is_note_type(&comment.comment_type) && comment.post_id != 0)
        .then(|| context.site.post(comment.post_id))
        .flatten();
    if post.is_some_and(|post| can_read_post(context, params, &post) && row.approved == "1") {
        return true;
    }
    if context.user == 0 {
        return false;
    }
    if comment.post_id == 0 && !context.can("moderate_comments") {
        return false;
    }
    if comment.user_id != 0 && comment.user_id == context.user {
        return true;
    }
    context.can_for("edit_comment", comment.id)
}

/// `get_item_permissions_check()`.
fn item_permission(context: &Context, params: &Params) -> Result<(), RestError> {
    let row = get_comment(context, params)?;
    let comment = &row.comment;
    let may_edit = if is_note_type(&comment.comment_type) {
        context.can_for("edit_comment", comment.id)
    } else {
        context.can("moderate_comments")
    };
    if params.context() == b"edit" && !may_edit {
        let message = "Sorry, you are not allowed to edit comments.";
        return Err(context.forbidden("rest_forbidden_context", message));
    }
    if !can_read(context, params, &row) {
        let message = "Sorry, you are not allowed to read this comment.";
        return Err(context.forbidden("rest_cannot_read", message));
    }
    let post = context.site.post(comment.post_id);
    if post.is_some_and(|post| !can_read_post(context, params, &post)) {
        let message = "Sorry, you are not allowed to read the post for this comment.";
        return Err(context.forbidden("rest_cannot_read_post", message));
    }
    Ok(())
}

/// `get_item()`.
fn item(context: &Context, params: &Params) -> Result<Response, RestError> {
    get_comment(context, params).map(|row| prepare(context, params, &row))
}

/// `check_edit_permission()`.
fn can_edit(context: &Context, comment: &Comment) -> bool {
    // A note needs edit access to its post, as WordPress 7.2 has it.
    let note = comment.comment_type.eq_ignore_ascii_case(b"note")
        || comment.comment_type.eq_ignore_ascii_case(b"reaction");
    context.user != 0
        && ((!note && context.can("moderate_comments"))
            || context.can_for("edit_comment", comment.id))
}

/// `check_assign_author_permission()`.
fn may_assign(context: &Context, author: i64) -> bool {
    context.can("moderate_comments") && context.is_member(author)
}

fn invalid_author(context: &Context) -> RestError {
    let message = "Sorry, you are not allowed to edit 'author' for comments.";
    context.forbidden("rest_comment_invalid_author", message)
}

/// `update_item_permissions_check()`.
fn edit_permission(context: &Context, params: &Params) -> Result<(), RestError> {
    let row = get_comment(context, params)?;
    let comment = &row.comment;
    // Reactions are immutable (7.2): removing one is a delete.
    if comment.comment_type == b"reaction" {
        let message = "Reactions cannot be edited. Remove the reaction and add a new one instead.";
        return Err(context.forbidden("rest_comment_update_not_allowed", message));
    }
    if !can_edit(context, comment) {
        let message = "Sorry, you are not allowed to edit this comment.";
        return Err(context.forbidden("rest_cannot_edit", message));
    }
    // Reassigning copies the new author's email address onto the comment.
    let author = params.get("author").map(Value::to_int);
    let known = [comment.user_id, context.user].map(|id| i64::try_from(id).ok());
    if author.is_some_and(|author| !known.contains(&Some(author)) && !may_assign(context, author)) {
        return Err(invalid_author(context));
    }
    match params.get("post").map(Value::to_int) {
        Some(post) if post != i64::try_from(comment.post_id).unwrap_or(i64::MAX) => {
            target_permission(context, post, comment.comment_type == b"note")?;
        }
        _ => {}
    }
    Ok(())
}

/// An update of a note (7.2): a new parent is a note on the post, and a
/// note with replies or reactions stays on its post.
pub(super) fn note_move(
    context: &Context,
    params: &Params,
    comment: &Comment,
) -> Result<(), RestError> {
    let given = |name, current| params.get(name).map_or(current, hyscribe_phpser::absint);
    let post = given("post", comment.post_id);
    let parent = given("parent", comment.parent);
    let moving = post != comment.post_id;
    if parent != 0 && (moving || parent != comment.parent) {
        write::note_parent(context, parent, post)?;
    }
    if moving {
        let children = CommentQuery {
            parents: vec![comment.id],
            types: vec!["note".into(), "reaction".into()],
            ..CommentQuery::default()
        };
        if context.site.count_comments(&children) > 0 {
            let message = "A note with replies or reactions cannot be moved to another post.";
            return Err(RestError::status("rest_comment_has_children", message, 400));
        }
    }
    Ok(())
}

/// `delete_item_permissions_check()`.
fn delete_permission(context: &Context, params: &Params) -> Result<(), RestError> {
    let row = get_comment(context, params)?;
    if !can_edit(context, &row.comment) {
        let message = "Sorry, you are not allowed to delete this comment.";
        return Err(context.forbidden("rest_cannot_delete", message));
    }
    if row.comment.comment_type.eq_ignore_ascii_case(b"reaction") {
        // A reaction speaks for its author, and a resolved thread freezes it.
        if row.comment.user_id != context.user {
            let message = "Sorry, you can only remove your own reactions.";
            return Err(context.forbidden("rest_cannot_delete", message));
        }
        let note = find(context, row.comment.parent);
        if note.is_some_and(|note| write::thread_resolved(context, note)) {
            let message = "A reaction cannot be removed from a resolved note.";
            return Err(RestError::status("rest_cannot_delete", message, 403));
        }
    }
    Ok(())
}

fn no_post() -> RestError {
    let message = "Sorry, you are not allowed to create this comment without a post.";
    RestError::status("rest_comment_invalid_post_id", message, 403)
}

/// `check_target_post_permission()`.
fn target_permission(context: &Context, id: i64, note: bool) -> Result<(), RestError> {
    if id == 0 {
        return Err(no_post());
    }
    let id = u64::try_from(id).unwrap_or_default();
    let may = context.can_for("edit_post", id) || (!note && context.can("moderate_comments"));
    if !may && note {
        let message = "Sorry, you are not allowed to create notes for this post.";
        return Err(context.forbidden("rest_cannot_create_note", message));
    }
    if !may {
        let message = "Sorry, you are not allowed to edit this comment.";
        return Err(context.forbidden("rest_cannot_edit", message));
    }
    let post = context.site.post(id).ok_or_else(no_post)?;
    if !note {
        return Ok(());
    }
    if !supports_notes(&post.post_type) {
        let message = "Sorry, this post type does not support notes.";
        return Err(RestError::status(
            "rest_comment_not_supported_post_type",
            message,
            403,
        ));
    }
    if post.status == "trash" {
        let message = "Sorry, you are not allowed to create a comment on this post.";
        return Err(RestError::status("rest_comment_trash_post", message, 403));
    }
    // PHP checks the post can be read, which `edit_post` on a type with
    // notes grants.
    Ok(())
}

/// `create_item_permissions_check()`, for the `Allow` header.
fn create_permission(context: &Context, params: &Params) -> Result<(), RestError> {
    let note = is_note_type(&params.text("type"));
    let login = || {
        let message = "Sorry, you must be logged in to comment.";
        RestError::status("rest_comment_login_required", message, 401)
    };
    // Anonymous comments over REST are off without a filter.
    if context.user == 0 {
        return Err(login());
    }
    // The collection's `author` is a list, never the user's ID.
    let user = Value::Int(i64::try_from(context.user).unwrap_or_default());
    let author = params.get("author").filter(|author| **author != user);
    if author.is_some_and(|author| !may_assign(context, author.to_int())) {
        return Err(invalid_author(context));
    }
    // A reaction is always first-person (7.2).
    if params.text("type") == b"reaction" && params.get("author").is_some_and(|a| *a != user) {
        let message = "Sorry, you are not allowed to add a reaction on behalf of another user.";
        return Err(context.forbidden("rest_comment_invalid_author", message));
    }
    // Given, an address that is not the request's own.
    let foreign = params
        .get("author_ip")
        .is_some_and(|ip| ip.to_php_string() != context.remote_addr);
    if foreign && !context.can("moderate_comments") {
        let message = "Sorry, you are not allowed to edit 'author_ip' for comments.";
        return Err(context.forbidden("rest_comment_invalid_author_ip", message));
    }
    let post = params.get("post").map_or(0, Value::to_int);
    let has_post = params.get("post").is_some_and(|post| !post.is_empty());
    if note && has_post {
        target_permission(context, post, true)?;
    }
    if !has_post {
        return Err(no_post());
    }
    let may_set_status = if note {
        context.can_for("edit_post", post.unsigned_abs())
    } else {
        context.can("moderate_comments")
    };
    if params.get("status").is_some() && !may_set_status {
        let message = "Sorry, you are not allowed to edit 'status' for comments.";
        return Err(context.forbidden("rest_comment_invalid_status", message));
    }
    if note {
        return Ok(());
    }
    let post = context.site.post(post.unsigned_abs()).ok_or_else(no_post)?;
    let unwritable = match post.status.as_str() {
        "draft" => Some("rest_comment_draft_post"),
        "trash" => Some("rest_comment_trash_post"),
        _ => None,
    };
    if let Some(code) = unwritable {
        let message = "Sorry, you are not allowed to create a comment on this post.";
        return Err(RestError::status(code, message, 403));
    }
    if !can_read_post(context, params, &post) {
        let message = "Sorry, you are not allowed to read the post for this comment.";
        return Err(context.forbidden("rest_cannot_read_post", message));
    }
    let option = |name| context.option(name).unwrap_or_default();
    let closing = Closing {
        old_posts: &option("close_comments_for_old_posts"),
        days_old: &option("close_comments_days_old"),
        now: context.now,
    };
    if !closing.comments_open(Discussed::from(&post)) {
        let message = "Sorry, comments are closed for this item.";
        return Err(RestError::status("rest_comment_closed", message, 403));
    }
    Ok(())
}

/// A parameter's IDs, `wp_parse_id_list()`, if set.
fn id_list(params: &Params, name: &str) -> Vec<u64> {
    if params.get(name).is_some() {
        ids(params, name)
    } else {
        Vec::new()
    }
}

/// `build_mysql_datetime()`'s `date_create( $datetime, $wp_timezone )` of a
/// date in the forms the REST schema takes: read in `zone` unless it gives
/// its own, and written back in `zone` as `Y-m-d H:i:s`. None for text the
/// schema does not take.
pub fn site_time(zone: Zone, date: &[u8]) -> Option<String> {
    let unix = parse_date(date)?;
    let zone_given = |rest: &[u8]| rest.iter().any(|b| matches!(b, b'Z' | b'+' | b'-'));
    let zoned = date.get(19..).is_some_and(zone_given);
    let unix = if zoned {
        unix
    } else {
        stored_unix(&format_unix("Y-m-d H:i:s", unix, Zone::Utc), zone)
    };
    Some(format_unix("Y-m-d H:i:s", unix, zone))
}

/// `WP_Date_Query::build_mysql_datetime()` of a date the schema took, in
/// the site's time zone: read in it unless it gives its own.
pub(crate) fn local_time(context: &Context, date: &[u8]) -> String {
    // The schema took the date, so this parses.
    site_time(context.zone(), date).unwrap_or_default()
}

/// The query `get_items()` prepares, without its page.
fn prepared(context: &Context, params: &Params) -> CommentQuery {
    // `WP_Comment_Query`: `any` overrides the others, none is `all`.
    let mut statuses = statuses(params);
    if statuses.is_empty() {
        statuses.push("all".into());
    }
    let approved = (!statuses.iter().any(|status| status == "any")).then(|| {
        let mut approved: Vec<String> = Vec::new();
        for status in &statuses {
            let values = match status.as_str() {
                "hold" => vec!["0"],
                "approve" => vec!["1"],
                "all" => vec!["0", "1"],
                other => vec![other],
            };
            approved.extend(values.into_iter().map(String::from));
        }
        approved
    });
    let ty = String::from_utf8_lossy(&params.text("type")).into_owned();
    let types = match ty.as_str() {
        "" | "all" => Vec::new(),
        "comment" | "comments" => vec![String::new(), "comment".into()],
        "pings" => vec!["pingback".into(), "trackback".into()],
        other => vec![other.into()],
    };
    // `WP_Comment_Query` (7.2) leaves notes and reactions out unless all
    // types or that type are asked for.
    let excluded_types = ["note", "reaction"]
        .into_iter()
        .filter(|excluded| ty != "all" && ty != *excluded)
        .map(String::from)
        .collect();
    let order = match params.text("orderby").as_slice() {
        b"date" => CommentOrder::Date,
        b"id" => CommentOrder::Id,
        b"include" => CommentOrder::Include,
        b"post" => CommentOrder::Post,
        b"parent" => CommentOrder::Parent,
        b"type" => CommentOrder::Type,
        _ => CommentOrder::DateGmt,
    };
    let descending = params.text("order") != b"asc";
    let search = String::from_utf8_lossy(&params.text("search")).into_owned();
    // A deliberate difference (docs/COMPATIBILITY.md): a user who does not
    // moderate comments searches no email or address, and finds and counts
    // only the comments they may read.
    let moderates = context.can("moderate_comments");
    let reader = (!search.is_empty() && !moderates).then(|| CommentReader {
        user: context.user,
        edits_own: context.can("edit_posts"),
    });
    let email = params.text("author_email");
    let date = |name| {
        params
            .get(name)
            .map(|date| local_time(context, &date.to_php_string()))
    };
    CommentQuery {
        approved,
        types,
        excluded_types,
        include: id_list(params, "include"),
        exclude: id_list(params, "exclude"),
        parents: id_list(params, "parent"),
        excluded_parents: id_list(params, "parent_exclude"),
        posts: id_list(params, "post"),
        authors: id_list(params, "author"),
        excluded_authors: id_list(params, "author_exclude"),
        author_email: (!email.is_empty()).then_some(email),
        reader,
        search: (!search.is_empty()).then_some(search),
        after: date("after"),
        before: date("before"),
        order: ordered(order, descending),
        ..CommentQuery::default()
    }
}

/// The clauses of an order by `order`.
fn ordered(order: CommentOrder, descending: bool) -> Vec<(CommentOrder, bool)> {
    // A date's ties go by ID in its direction, other columns' by the
    // latest ID first: PHP looks for "ASC" in a clause the wrong way round.
    // An order by ID, or the IDs listed, has no ties to break.
    let tie = match order {
        CommentOrder::Date | CommentOrder::DateGmt => descending,
        _ => true,
    };
    // `FIELD()` is written without a direction.
    vec![
        (order, descending && order != CommentOrder::Include),
        (CommentOrder::Id, tie),
    ]
}

/// The arguments `get_items()` hands `rest_comment_query`.
fn query_args(params: &Params, (per_page, page): (u64, u64)) -> Vec<(Key, Value)> {
    let mapped = [
        ("author", "author__in"),
        ("author_exclude", "author__not_in"),
        ("author_email", "author_email"),
        ("exclude", "comment__not_in"),
        ("include", "comment__in"),
        ("offset", "offset"),
        ("order", "order"),
        ("parent", "parent__in"),
        ("parent_exclude", "parent__not_in"),
        ("per_page", "number"),
        ("post", "post__in"),
        ("search", "search"),
        ("status", "status"),
        ("type", "type"),
    ];
    let set = |name: &str| params.get(name).filter(|value| **value != Value::Null);
    let given = |(name, var): &(&str, &str)| Some(entry(var, set(name)?.clone()));
    let mut args: Vec<(Key, Value)> = mapped.iter().filter_map(given).collect();
    for name in ["author_email", "search"] {
        if set(name).is_none() {
            args.push(entry(name, text("")));
        }
    }
    let orderby = match params.text("orderby").as_slice() {
        b"id" => b"comment_ID".to_vec(),
        b"include" => b"comment__in".to_vec(),
        b"post" => b"comment_post_ID".to_vec(),
        b"parent" => b"comment_parent".to_vec(),
        b"type" => b"comment_type".to_vec(),
        by => [b"comment_", by].concat(),
    };
    args.push(entry("orderby", text(orderby)));
    args.push(entry("no_found_rows", Value::Bool(false)));
    args.push(entry("update_comment_post_cache", Value::Bool(true)));
    let dates = ["before", "after"].map(|name| Some(entry(name, params.get(name)?.clone())));
    let dates: Vec<(Key, Value)> = dates.into_iter().flatten().collect();
    let dates = (!dates.is_empty()).then_some(Value::Array(dates));
    args.push(entry("date_query", list(dates.into_iter().collect())));
    if params.get("offset").is_none_or(Value::is_empty) {
        args.retain(|(key, _)| *key != Key::String(b"offset".to_vec()));
        args.push(entry(
            "offset",
            int(crate::request::page_offset(page, per_page)),
        ));
    }
    args
}

/// Puts what `rest_comment_query` changed on `query`, and answers how many
/// comments to list from where; none for an argument that is not served.
fn changed(
    args: &crate::filters::Args,
    query: &mut CommentQuery,
    (mut per_page, mut offset): (u64, u64),
) -> Option<(u64, u64)> {
    for name in args.changed() {
        match name {
            "comment__in" => query.include = args.ids(name)?,
            "comment__not_in" => query.exclude = args.ids(name)?,
            "post__in" => query.posts = args.ids(name)?,
            "post__not_in" => query.excluded_posts = args.ids(name)?,
            "author__in" => query.authors = args.ids(name)?,
            "author__not_in" => query.excluded_authors = args.ids(name)?,
            "parent__in" => query.parents = args.ids(name)?,
            "parent__not_in" => query.excluded_parents = args.ids(name)?,
            "parent" if query.parents.is_empty() => query.parents = vec![args.number(name)?],
            "order" => {
                let by = query.order.first().map_or(CommentOrder::DateGmt, |by| by.0);
                query.order = ordered(by, args.descending()?);
            }
            "type__not_in" => query.excluded_types.extend(args.texts(name)?),
            "author_email" => {
                let email = args.get(name).and_then(Value::as_bytes)?;
                query.author_email = (!email.is_empty()).then(|| email.to_vec());
            }
            "search" => {
                let search = args.texts(name)?.concat();
                query.search = (!search.is_empty()).then_some(search);
            }
            "number" => per_page = args.per_page(name)?,
            "offset" => offset = args.number(name)?,
            _ => return None,
        }
    }
    Some((per_page, offset))
}

/// `get_items()`.
fn items(context: &Context, params: &Params) -> Result<Response, RestError> {
    let int = |name| params.get(name).map_or(0, Value::to_int);
    let mut per_page = int("per_page").unsigned_abs().max(1);
    let page = int("page").unsigned_abs();
    let mut offset = match params.get("offset") {
        Some(offset) if !offset.is_empty() => offset.to_int().unsigned_abs(),
        _ => crate::request::page_offset(page, per_page),
    };
    let mut query = prepared(context, params);
    let args = || query_args(params, (per_page, page));
    let args = crate::filters::query_args(context, params, "comment", args)?;
    if let Some(args) = args {
        (per_page, offset) = changed(&args, &mut query, (per_page, offset))
            .ok_or_else(|| crate::filters::refused(context, "comment"))?;
    }
    let total = context.site.count_comments(&query);
    let mut response = if context.head {
        Response::new(Value::Array(Vec::new()), 200)
    } else {
        // `FIELD()` of no IDs is not SQL: PHP's query finds nothing.
        let broken = query.include.is_empty()
            && query
                .order
                .first()
                .is_some_and(|(order, _)| *order == CommentOrder::Include);
        let rows = if broken {
            Vec::new()
        } else {
            context.site.listed_comments(&CommentQuery {
                limit: Some(per_page),
                offset,
                ..query
            })
        };
        let data = rows
            .iter()
            .filter(|row| can_read(context, params, row))
            .map(|row| prepare(context, params, row).into_data())
            .collect();
        Response::new(list(data), 200)
    };
    let pages = total.div_ceil(per_page);
    paginate(
        &mut response,
        (total, pages, page),
        &params.get,
        &context.rest_url(ROUTE),
    );
    response.totals_as_strings();
    Ok(response)
}

/// `rest_get_avatar_urls( $comment )`.
fn comment_avatars(context: &Context, comment: &Comment) -> Value {
    let user = (comment.user_id != 0)
        .then(|| context.site.user(comment.user_id))
        .flatten();
    avatar_urls(|size| {
        let option = |name: &str| context.option(name);
        comment_avatar_url(&option, (comment, user.as_ref()), size)
    })
}

/// The hex keys of the emoji a note reaction accepts.
const REACTION_KEYS: [&str; 7] = ["1f44d", "2795", "2764", "1f389", "1f604", "1f440", "1f680"];

/// `prefetch_reaction_summaries()` of one note: each curated emoji its
/// approved reactions on the note's post use, with their count and the
/// current user's reaction to it.
fn reaction_summary(context: &Context, note: &Comment) -> Value {
    let query = CommentQuery {
        approved: Some(vec!["1".into()]),
        types: vec!["reaction".into()],
        parents: vec![note.id],
        posts: vec![note.post_id],
        order: vec![(CommentOrder::Id, false)],
        ..CommentQuery::default()
    };
    // `GROUP BY` the content, which comes out in its order.
    let mut summary: Vec<(String, u64, u64)> = Vec::new();
    for row in context.site.comments(&query) {
        let reaction = row.comment;
        let content = hyscribe_kses::wp_strip_all_tags(&reaction.content, false);
        let key = String::from_utf8_lossy(&content).into_owned();
        if !REACTION_KEYS.contains(&key.as_str()) {
            continue;
        }
        let mine = if context.user != 0 && reaction.user_id == context.user {
            reaction.id
        } else {
            0
        };
        match summary.iter_mut().find(|(known, ..)| *known == key) {
            Some(entry) => {
                entry.1 += 1;
                if mine != 0 {
                    entry.2 = mine;
                }
            }
            None => summary.push((key, 1, mine)),
        }
    }
    summary.sort();
    let entries = summary.into_iter().map(|(key, count, mine)| {
        let counts = object([("count", int(count)), ("current_user_reaction", int(mine))]);
        (Key::String(key.into_bytes()), counts)
    });
    Value::Array(entries.collect())
}

/// `WP_REST_Meta_Fields::get_value()` of the note status: `null` unless a
/// status its schema takes.
fn meta(row: &CommentRow) -> Value {
    // Not stored, it is the schema's default, `''`, as an empty value reads.
    let value = crate::unserialized(&row.note_status);
    let schema = object([
        ("type", text("string")),
        ("enum", list(vec![text("resolved"), text("reopen")])),
    ]);
    object([("_wp_note_status", prepare_value(&value, &schema, ""))])
}

/// `prepare_status_response()`.
fn status(approved: &str) -> &str {
    match approved {
        "hold" | "0" => "hold",
        "approve" | "1" => "approved",
        other => other,
    }
}

/// `prepare_item_for_response()`.
fn prepare(context: &Context, params: &Params, row: &CommentRow) -> Response {
    let response = prepared_item(context, params, row);
    let object = || {
        let comment = &row.comment;
        let known = |n: u64| text(n.to_string());
        Value::Object {
            class: b"WP_Comment".to_vec(),
            properties: vec![
                entry("comment_ID", known(comment.id)),
                entry("comment_post_ID", known(comment.post_id)),
                entry("comment_author", text(comment.author.clone())),
                entry("comment_date", text(comment.date.as_str())),
                entry("comment_date_gmt", text(comment.date_gmt.as_str())),
                entry("comment_content", text(comment.content.clone())),
                entry("comment_approved", text(row.approved.as_str())),
                entry("comment_type", text(comment.comment_type.clone())),
                entry("comment_parent", known(comment.parent)),
                entry("user_id", known(comment.user_id)),
            ],
        }
    };
    crate::filters::prepared(context, params, "comment", response, object)
}

/// [`prepare`] before its filter.
fn prepared_item(context: &Context, params: &Params, row: &CommentRow) -> Response {
    if context.head {
        return Response::new(Value::Array(Vec::new()), 200);
    }
    let comment = &row.comment;
    let properties = properties(context);
    let wanted = fields_for_response(params, &properties);
    let edit = params.context() == b"edit";
    let content = || {
        let home = context.site.reads().home_url();
        let option = |name: &str| context.option(name);
        let rendered = front_comment_text(&option, &home, &comment.content);
        let mut content = vec![(Key::String(b"rendered".to_vec()), text(rendered))];
        if edit {
            content.push((Key::String(b"raw".to_vec()), text(comment.content.clone())));
        }
        Value::Array(content)
    };
    let ty = || {
        text(if comment.comment_type.is_empty() {
            b"comment".to_vec()
        } else {
            comment.comment_type.clone()
        })
    };
    let summary = || reaction_summary(context, comment);
    let fields: [(&str, &dyn Fn() -> Value); 18] = [
        ("id", &|| int(comment.id)),
        ("post", &|| int(comment.post_id)),
        ("parent", &|| int(comment.parent)),
        ("author", &|| int(comment.user_id)),
        ("author_name", &|| text(comment.author.clone())),
        ("author_email", &|| text(comment.author_email.clone())),
        ("author_url", &|| text(comment.author_url.clone())),
        ("author_ip", &|| text(comment.author_ip.clone())),
        ("author_user_agent", &|| text(row.agent.clone())),
        ("date", &|| text(rfc3339(&comment.date))),
        ("date_gmt", &|| text(rfc3339(&comment.date_gmt))),
        ("content", &content),
        ("link", &|| text(context.site.comment_link(comment))),
        ("status", &|| text(status(&row.approved))),
        ("type", &ty),
        ("author_avatar_urls", &|| comment_avatars(context, comment)),
        ("meta", &|| meta(row)),
        ("reaction_summary", &summary),
    ];
    // Only a note has one.
    let mut wanted = wanted;
    if comment.comment_type != b"note" {
        wanted.retain(|field| field != b"reaction_summary");
    }
    let mut response = item_response(&fields, &wanted, &properties, &params.context());
    if links_wanted(&wanted) {
        links(context, &mut response, comment);
        // `get_available_actions()` (7.2): the trash, in the edit context.
        if edit
            && row.approved != "trash"
            && can_edit(context, comment)
            && context.site.uses_trash()
        {
            let own = context.rest_url(&format!("{ROUTE}/{}", comment.id));
            response.add_link("https://api.w.org/action-trash", own);
        }
    }
    response
}

/// `prepare_links()`.
fn links(context: &Context, response: &mut Response, comment: &Comment) {
    let embeddable = || ("embeddable", Value::Bool(true));
    crate::self_link(context, response, &format!("{ROUTE}/{}", comment.id));
    response.add_link("collection", context.rest_url(ROUTE));
    if comment.user_id != 0 {
        let author = context.rest_url(&format!("/wp/v2/users/{}", comment.user_id));
        response.add_link_with("author", author, vec![embeddable()]);
    }
    let post = (comment.post_id != 0)
        .then(|| context.site.post(comment.post_id))
        .flatten();
    if let Some((post, route)) = post
        .and_then(|post| {
            Some((
                crate::types::items_route_of(context, &post.post_type)?,
                post,
            ))
        })
        .map(|(route, post)| (post, route))
    {
        let up = context.rest_url(&item_route(&route, post.id));
        let ty = ("post_type", text(post.post_type.clone()));
        response.add_link_with("up", up, vec![embeddable(), ty]);
    }
    if comment.parent != 0 {
        let parent = context.rest_url(&format!("{ROUTE}/{}", comment.parent));
        response.add_link_with("in-reply-to", parent, vec![embeddable()]);
    }
    // Reactions are summarized in `reaction_summary`, not linked as children.
    let children = CommentQuery {
        approved: Some(vec!["0".into(), "1".into()]),
        parents: vec![comment.id],
        excluded_types: vec!["reaction".into()],
        ..CommentQuery::default()
    };
    if context.site.count_comments(&children) > 0 {
        let id = comment.id.to_string();
        let mut args: Vec<(&[u8], Option<&[u8]>)> = vec![(b"parent", Some(id.as_bytes()))];
        if comment.comment_type == b"note" {
            args.extend([
                (&b"type"[..], Some(&b"note"[..])),
                (b"status", Some(b"all")),
            ]);
        }
        let href = add_query_arg(&args, context.rest_url(ROUTE).as_bytes());
        let href = String::from_utf8_lossy(&href).into_owned();
        response.add_link_with("children", href, vec![embeddable()]);
    }
}
