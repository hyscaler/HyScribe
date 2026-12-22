// SPDX-License-Identifier: AGPL-3.0-or-later

//! The comment actions extensions are given, with the comment as
//! `get_comment()` gives it.

use hyscribe_db::CommentFields;
use hyscribe_phpser::{Key, Value};

use super::NewComment;

/// `get_comment( $id )` of a row, as an action's argument: `WP_Comment`'s
/// public properties, every one a string as the database gives them.
pub fn wp_comment(id: u64, row: &CommentFields) -> Value {
    Value::Object {
        class: b"WP_Comment".to_vec(),
        properties: properties(id, row),
    }
}

/// `WP_Comment`'s public properties of a row, in their order.
fn properties(id: u64, row: &CommentFields) -> Vec<(Key, Value)> {
    let text = |text: &[u8]| Value::String(text.to_vec());
    let number = |n: String| Value::String(n.into_bytes());
    let properties = [
        ("comment_ID", number(id.to_string())),
        ("comment_post_ID", number(row.post_id.to_string())),
        ("comment_author", text(&row.author)),
        ("comment_author_email", text(&row.author_email)),
        ("comment_author_url", text(&row.author_url)),
        ("comment_author_IP", text(&row.author_ip)),
        ("comment_date", text(row.date.as_bytes())),
        ("comment_date_gmt", text(row.date_gmt.as_bytes())),
        ("comment_content", text(&row.content)),
        ("comment_karma", number(row.karma.to_string())),
        ("comment_approved", text(row.approved.as_bytes())),
        ("comment_agent", text(&row.agent)),
        ("comment_type", text(row.comment_type.as_bytes())),
        ("comment_parent", number(row.parent.to_string())),
        ("user_id", number(row.user_id.to_string())),
    ];
    let properties = properties.map(|(name, value)| (Key::String(name.into()), value));
    properties.into()
}

/// `wp_transition_comment_status()`'s name of a status it is given.
fn transition_name(status: &str) -> Value {
    let name = match status {
        "0" | "hold" => "unapproved",
        "1" | "approve" => "approved",
        other => other,
    };
    Value::String(name.as_bytes().to_vec())
}

/// `wp_transition_comment_status( $new, $old, $comment )`'s arguments to
/// `transition_comment_status`, of two different statuses.
pub(super) fn transition(new: &str, old: &str, comment: Value) -> Vec<Value> {
    vec![transition_name(new), transition_name(old), comment]
}

/// `wp_update_comment()`'s `$data`, as `edit_comment` is given it.
pub(super) fn edit_data(row: &CommentFields) -> Value {
    Value::Array(properties(0, row).into_iter().skip(1).collect())
}

/// `wp_new_comment()`'s `do_action( 'comment_post', $comment_id,
/// $commentdata['comment_approved'], $commentdata )`: the status as PHP
/// leaves it (`1` and `0` as numbers, `spam` and `trash` as text) and the
/// data as the request's comment form builds it, then the keys
/// `wp_new_comment()` adds: `user_ID`, the commenter's address and browser,
/// the dates, the status and the `filtered` mark `wp_filter_comment()` adds.
pub(super) fn comment_post(id: u64, comment: &NewComment) -> Vec<Value> {
    let text = |text: &[u8]| Value::String(text.to_vec());
    let number = |n: u64| Value::Int(n.cast_signed());
    let approved = comment.approved.clone().unwrap_or_default();
    let status = match approved.as_str() {
        "0" => Value::Int(0),
        "1" => Value::Int(1),
        other => Value::String(other.as_bytes().to_vec()),
    };
    let kind = match comment.comment_type.as_str() {
        "" | "0" => "comment",
        kind => kind,
    };
    let date = |date: &Option<String>| text(date.as_deref().unwrap_or_default().as_bytes());
    let data = [
        ("comment_post_ID", number(comment.post_id)),
        ("comment_author", text(&comment.author)),
        ("comment_author_email", text(&comment.author_email)),
        ("comment_author_url", text(&comment.author_url)),
        ("comment_content", text(&comment.content)),
        ("comment_type", text(kind.as_bytes())),
        ("comment_parent", number(comment.parent)),
        ("user_id", number(comment.user_id)),
        ("user_ID", number(comment.user_id)),
        ("comment_author_IP", text(&comment.author_ip)),
        ("comment_agent", text(&comment.agent)),
        ("comment_date", date(&comment.date)),
        ("comment_date_gmt", date(&comment.date_gmt)),
        ("comment_approved", status.clone()),
        ("filtered", Value::Bool(true)),
    ];
    let data = data.map(|(name, value)| (Key::String(name.into()), value));
    vec![number(id), status, Value::Array(data.into())]
}
