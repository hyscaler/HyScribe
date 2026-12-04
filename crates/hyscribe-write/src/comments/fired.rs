// SPDX-License-Identifier: AGPL-3.0-or-later

//! The comment actions extensions are given, with the comment as
//! `get_comment()` gives it.

use hyscribe_db::CommentFields;
use hyscribe_phpser::{Key, Value};

/// `get_comment( $id )` of a row, as an action's argument: `WP_Comment`'s
/// public properties, every one a string as the database gives them.
pub fn wp_comment(id: u64, row: &CommentFields) -> Value {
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
    Value::Object {
        class: b"WP_Comment".to_vec(),
        properties: properties.into(),
    }
}

/// `wp_get_comment_status()` of a stored status: false for any other.
pub(super) fn status_name(approved: &str) -> Value {
    match approved {
        "1" => Value::String(b"approved".to_vec()),
        "0" => Value::String(b"unapproved".to_vec()),
        "spam" | "trash" => Value::String(approved.as_bytes().to_vec()),
        _ => Value::Bool(false),
    }
}

/// `wp_transition_comment_status()`'s name of a status it is given.
fn transition_name(status: &Value) -> Value {
    match status {
        Value::Bool(false) => Value::String(b"unapproved".to_vec()),
        Value::String(status) if status == b"0" || status == b"hold" => {
            Value::String(b"unapproved".to_vec())
        }
        Value::String(status) if status == b"1" || status == b"approve" => {
            Value::String(b"approved".to_vec())
        }
        other => other.clone(),
    }
}

/// `wp_transition_comment_status( $new, $old, $comment )`'s arguments to
/// `transition_comment_status`: none when the two statuses are the same.
pub(super) fn transition_args(new: &Value, old: &Value, comment: Value) -> Option<Vec<Value>> {
    let (new, old) = (transition_name(new), transition_name(old));
    (new != old).then(|| vec![new, old, comment])
}

/// `wp_update_comment()`'s `$data`, as `edit_comment` is given it.
pub(super) fn edit_data(row: &CommentFields) -> Value {
    let Value::Object { properties, .. } = wp_comment(0, row) else {
        return Value::Null;
    };
    Value::Array(properties.into_iter().skip(1).collect())
}
