// SPDX-License-Identifier: AGPL-3.0-or-later

//! The comment actions extensions are given, with the comment as
//! `get_comment()` gives it.

use hyscribe_db::CommentFields;
use hyscribe_phpser::{Key, Value};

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
