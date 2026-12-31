// SPDX-License-Identifier: AGPL-3.0-or-later

//! The comment actions extensions are given, with the comment as
//! `get_comment()` gives it.

use hyscribe_db::CommentFields;
use hyscribe_phpser::{Key, Value, absint, addslashes, stripslashes};

use super::NewComment;

/// `get_comment( $id )` of a row, as an action's argument: `WP_Comment`'s
/// public properties, every one a string as the database gives them.
pub fn wp_comment(id: u64, row: &CommentFields) -> Value {
    Value::Object {
        class: b"WP_Comment".to_vec(),
        properties: properties(id, row),
    }
}

/// The saved comment given to the cookie and redirect hooks.
pub fn public_comment(id: u64, row: &CommentFields) -> Value {
    crate::actions::withheld(wp_comment(id, row), false)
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

/// `wp_new_comment()`'s `$commentdata` as `preprocess_comment` takes it, its
/// texts slashed: what the request's comment form gives, then `user_ID` and
/// the commenter's address and browser.
pub(super) fn commentdata(comment: &NewComment) -> Vec<(Key, Value)> {
    let text = |text: &[u8]| Value::String(addslashes(text));
    let number = |n: u64| Value::Int(n.cast_signed());
    let kind = match comment.comment_type.as_str() {
        "" | "0" => "comment",
        kind => kind,
    };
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
    ];
    data.map(|(name, value)| (Key::String(name.into()), value))
        .into()
}

/// [`commentdata`] as a comment filter is handed it, `preprocess_comment`
/// and `pre_comment_approved`, then `added`: without the commenter's email
/// address, and with the IP address, which the host takes out again for each
/// extension that does not hold `[comments] client`.
pub(super) fn given(comment: &NewComment, added: Vec<(Key, Value)>) -> Value {
    let mut data = commentdata(comment);
    data.retain(|(key, _)| *key != Key::String(b"comment_author_email".to_vec()));
    data.extend(added);
    Value::Array(data)
}

/// The REST controller passes unslashed fields and adds no legacy user_ID.
pub(super) fn rest_data(comment: &NewComment) -> Value {
    let text = |bytes: &[u8]| Value::String(bytes.to_vec());
    let mut data = vec![
        ("comment_content", text(&comment.content)),
        ("comment_post_ID", Value::Int(comment.post_id.cast_signed())),
        ("comment_parent", Value::Int(comment.parent.cast_signed())),
        ("comment_author_IP", text(&comment.author_ip)),
        ("comment_agent", text(&comment.agent)),
    ];
    let gmt = comment.date_gmt.as_deref().unwrap_or_default();
    let gmt = ("comment_date_gmt", text(gmt.as_bytes()));
    let kind = ("comment_type", text(b"comment"));
    if let Some(date) = &comment.date {
        data.push(("comment_date", text(date.as_bytes())));
        data.extend([gmt, kind]);
    } else {
        data.extend([kind, gmt]);
    }
    if comment.user_id != 0 {
        data.push(("user_id", Value::Int(comment.user_id.cast_signed())));
    }
    data.push(("comment_author", text(&comment.author)));
    data.push(("comment_author_url", text(&comment.author_url)));
    let entries = data
        .into_iter()
        .map(|(key, value)| (Key::String(key.into()), value));
    Value::Array(entries.collect())
}

/// The keys `wp_new_comment()` adds to `$commentdata`: the dates, then,
/// once `wp_allow_comment()` has answered `approved`, the status and the
/// `filtered` mark of `wp_filter_comment()`.
pub(super) fn added(comment: &NewComment, approved: Option<&str>) -> Vec<(Key, Value)> {
    let date = |date: &Option<String>| {
        let date = date.as_deref().unwrap_or_default();
        Value::String(date.as_bytes().to_vec())
    };
    let mut added = vec![
        ("comment_date", date(&comment.date)),
        ("comment_date_gmt", date(&comment.date_gmt)),
    ];
    if let Some(approved) = approved {
        added.push(("comment_approved", status_value(approved)));
        added.push(("filtered", Value::Bool(true)));
    }
    let keyed = added.into_iter();
    keyed
        .map(|(name, value)| (Key::String(name.into()), value))
        .collect()
}

/// A status as `wp_check_comment_data()` answers it: `0` and `1` as
/// numbers, `spam` and `trash` as text.
pub(super) fn status_value(status: &str) -> Value {
    match status {
        "0" => Value::Int(0),
        "1" => Value::Int(1),
        other => Value::String(other.as_bytes().to_vec()),
    }
}

/// The status `pre_comment_approved` answered, as `wp_insert_comment()`
/// stores it: `0`, `1`, `spam` or `trash`, as a number or text, and the
/// words `hold` and `approve` it maps to `0` and `1`; none for any other
/// answer, which leaves the status as it was.
pub(super) fn status(answer: &Value) -> Option<&'static str> {
    match answer {
        Value::Int(0) => Some("0"),
        Value::Int(1) => Some("1"),
        Value::String(text) => match &text[..] {
            b"0" | b"hold" => Some("0"),
            b"1" | b"approve" => Some("1"),
            b"spam" => Some("spam"),
            b"trash" => Some("trash"),
            _ => None,
        },
        _ => None,
    }
}

/// The texts of `$commentdata` a `preprocess_comment` callback may change,
/// and the bytes each column holds.
const CHANGED_TEXTS: [(&str, usize); 4] = [
    ("comment_author", 245),
    ("comment_author_url", 200),
    ("comment_content", 65_525),
    ("comment_type", 20),
];

/// Takes what `preprocess_comment` answered into `comment`: the author's
/// name and URL, the text, the type and the parent, each checked after this
/// as the form's own are. A key left out, a value of another type or a text
/// over its column's width leaves the field as it was, and so does a change
/// of anything else: the post and the user were checked before the filter,
/// and the address, the IP and the browser are the request's.
pub(super) fn preprocessed(comment: &mut NewComment, answer: &Value) {
    for (name, most) in CHANGED_TEXTS {
        let given = answer.get_str(name).and_then(Value::as_bytes);
        let Some(text) = given.map(stripslashes).filter(|text| text.len() <= most) else {
            continue;
        };
        match name {
            "comment_author" => comment.author = text,
            "comment_author_url" => comment.author_url = text,
            "comment_content" => comment.content = text,
            _ => comment.comment_type = String::from_utf8_lossy(&text).into_owned(),
        }
    }
    if let Some(parent) = answer.get_str("comment_parent") {
        comment.parent = absint(parent);
    }
}

/// `wp_new_comment()`'s `do_action( 'comment_post', $comment_id,
/// $commentdata['comment_approved'], $commentdata )`: the status and
/// [`commentdata`] with the keys `wp_new_comment()` adds.
pub(super) fn comment_post(id: u64, comment: &NewComment) -> Vec<Value> {
    let approved = comment.approved.as_deref().unwrap_or_default();
    let mut data = commentdata(comment);
    data.extend(added(comment, Some(approved)));
    vec![
        Value::Int(id.cast_signed()),
        status_value(approved),
        Value::Array(data),
    ]
}
