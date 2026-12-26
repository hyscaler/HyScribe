// SPDX-License-Identifier: AGPL-3.0-or-later

//! `WP_REST_Meta_Fields::update_value()` of a post's `meta`: the keys core
//! registers for the types whose writes are ported. Posts and pages have
//! `footnotes`, as an extension's types that support the editor, custom fields
//! and revisions do; synced patterns have it and `wp_pattern_sync_status`. PHP
//! checks and writes the meta after the post is written, so a value it
//! refuses is not ported: nothing is written and the answer is 501. The meta
//! an extension registers is written as PHP writes it: each key it takes,
//! with the post, and the refusal of the others answered.

use hyscribe_kses::sanitize_key;
use hyscribe_model::Post;
use hyscribe_phpser::{Key, Value, json_decode, json_encode, lookup};

use super::prepare::{meta_schema, shown_meta, single};
use super::write::as_stored;
use super::{Kind, write::Save};
use crate::request::Params;
use crate::response::{Response, RestError, list, object, text};
use crate::schema::{Refusal, sanitize_value_from_schema, validate_value_from_schema};
use crate::{Context, RegisteredMeta};

/// What a save writes of one key an extension registered.
#[derive(Clone, Debug, PartialEq)]
pub enum MetaWrite {
    /// `update_metadata()` of a single value.
    Set(Value),
    /// `delete_metadata()` of the key.
    Delete,
    /// The rows of a list `delete_metadata()` takes off, then those
    /// `add_metadata()` adds.
    Rows {
        /// Each value once, as stored.
        remove: Vec<Value>,
        /// Each value given and not kept.
        add: Vec<Value>,
    },
}

/// What the `meta` of a save writes, in the order PHP's registered fields
/// come: a key and its value, `null` to delete it.
pub(super) fn updates(
    context: &Context,
    params: &Params,
    kind: Kind,
) -> Result<Vec<(&'static str, Value)>, RestError> {
    let Some(meta) = params.get("meta").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    if matches!(kind, Kind::Own(_)) && !super::prepare::footnotes(kind) {
        return Ok(Vec::new());
    }
    let mut updates = Vec::new();
    if kind == Kind::Block {
        match lookup(meta, "wp_pattern_sync_status") {
            None => {}
            Some(status @ Value::String(text)) if text == b"partial" || text == b"unsynced" => {
                updates.push(("wp_pattern_sync_status", status.clone()));
            }
            Some(_) => return Err(RestError::not_ported()),
        }
    }
    match lookup(meta, "footnotes") {
        None => {}
        Some(Value::Null) => updates.push(("footnotes", Value::Null)),
        Some(Value::String(footnotes)) => {
            updates.push(("footnotes", text(filtered(context, footnotes)?)));
        }
        Some(_) => return Err(RestError::not_ported()),
    }
    Ok(updates)
}

/// `_wp_filter_post_meta_footnotes()`, which `sanitize_meta()` applies to
/// the footnotes of a user without `unfiltered_html`: each footnote with a
/// content and an ID kept, its ID a key and its content as kses leaves it,
/// as JSON.
fn filtered(context: &Context, footnotes: &[u8]) -> Result<Vec<u8>, RestError> {
    if context.can("unfiltered_html") {
        return Ok(footnotes.to_vec());
    }
    let Some(Value::Array(decoded)) = json_decode(footnotes) else {
        return Ok(Vec::new());
    };
    let mut kept = Vec::new();
    for (_, footnote) in &decoded {
        let Value::Array(parts) = footnote else {
            continue;
        };
        let given = |name| lookup(parts, name).filter(|value| !value.is_empty());
        let (Some(content), Some(id)) = (given("content"), given("id")) else {
            continue;
        };
        // What PHP would not take as text is not ported.
        let (Value::String(content), Value::String(_) | Value::Int(_)) = (content, id) else {
            return Err(RestError::not_ported());
        };
        let (content, _) = as_stored(context, false, content.clone(), b"");
        let id = sanitize_key(&id.to_php_string());
        kept.push(object([("id", text(id)), ("content", text(content))]));
    }
    // Valid UTF-8 all through, as the footnotes decoded.
    Ok(json_encode(&list(kept)).unwrap_or_default())
}

/// The errors `update_value()` gathers, by code as `WP_Error` keeps them:
/// each with its messages and every data it was given.
#[derive(Default)]
struct Errors(Vec<(&'static str, Vec<String>, Vec<Value>)>);

impl Errors {
    fn add(&mut self, code: &'static str, message: String, data: Vec<Value>) {
        match self.0.iter_mut().find(|(known, ..)| *known == code) {
            Some((_, messages, all)) => {
                messages.push(message);
                all.extend(data);
            }
            None => self.0.push((code, vec![message], data)),
        }
    }

    /// `rest_convert_error_to_response()`, where there is an error.
    fn into_response(self) -> Option<Response> {
        let first = self.0.first().map(|(.., data)| &data[..]);
        let statuses = first.unwrap_or_default().iter();
        let status = statuses
            .filter_map(|data| data.get_str("status"))
            .next_back();
        let status = status.map_or(500, |status| u16::try_from(status.to_int()).unwrap_or(500));
        let mut errors = self.0.into_iter().flat_map(|(code, messages, mut data)| {
            let last = data.pop().unwrap_or_default();
            messages.into_iter().map(move |message| {
                let mut error = vec![
                    (key("code"), text(code)),
                    (key("message"), text(message)),
                    (key("data"), last.clone()),
                ];
                if !data.is_empty() {
                    error.push((key("additional_data"), list(data.clone())));
                }
                error
            })
        });
        errors.next().map(|mut answer| {
            let others: Vec<Value> = errors.map(Value::Array).collect();
            if !others.is_empty() {
                answer.push((key("additional_errors"), list(others)));
            }
            Response::new(Value::Array(answer), status)
        })
    }
}

fn key(name: &str) -> Key {
    Key::String(name.as_bytes().to_vec())
}

/// `update_value()` of the meta extensions registered for `kind`: what it
/// writes for the post `existing` and `save` make, and the error it answers
/// once written.
pub(super) fn registered(
    context: &Context,
    params: &Params,
    (kind, existing, save): (Kind, Option<&Post>, &Save),
) -> (Vec<(String, MetaWrite)>, Option<Response>) {
    let (mut writes, mut errors) = (Vec::new(), Errors::default());
    let given = params.get("meta").and_then(Value::as_array);
    for (meta, of) in shown_meta(context, kind.name()) {
        let Some(value) = given.and_then(|given| lookup(given, &meta.key)) else {
            continue;
        };
        let name = &meta.key;
        let stored = || match save.id {
            0 => Vec::new(),
            id => context.site.post_meta_all(id, name),
        };
        let mut refused = |code, message, data| errors.add(code, message, vec![data]);
        let allowed = || may_write(context, (kind, existing, save), meta);
        let mut forbid = |code| {
            let data = [
                ("key", text(name.as_str())),
                ("status", unauthorized(context)),
            ];
            let message = format!("Sorry, you are not allowed to edit the {name} custom field.");
            refused(code, message, object(data));
        };
        let (single, item) = (single(meta), meta_schema(meta, of));
        let elements = value.as_array().filter(|_| !single);
        if *value == Value::Null || elements.is_some_and(<[_]>::is_empty) {
            let rows = stored();
            let current = rows.first().and_then(Option::as_ref);
            let current = current.map(|row| text(row.as_slice()));
            let default = || meta.args.get_str("default").cloned();
            let current = current.or_else(default).unwrap_or_else(|| text(""));
            if single && validate_value_from_schema(&current, &item, "").is_err() {
                refused("rest_invalid_stored_value", not_null(name), status(500));
            } else if !allowed() {
                forbid("rest_cannot_delete");
            } else if !rows.is_empty() {
                writes.push((name.clone(), MetaWrite::Delete));
            }
            continue;
        }
        if elements.is_some_and(|list| list.iter().any(|(_, value)| *value == Value::Null)) {
            refused("rest_invalid_stored_value", not_null(name), status(500));
            continue;
        }
        let schema = match single {
            true => item,
            false => object([("type", text("array")), ("items", item)]),
        };
        let param = format!("meta.{name}");
        let checked = validate_value_from_schema(value, &schema, &param)
            .and_then(|()| sanitize_value_from_schema(value, &schema, ""));
        let value = match checked {
            Ok(value) => value,
            Err(Refusal(error)) => {
                let error = error.unwrap_or_else(RestError::not_ported);
                errors.add(error.code, error.message, vec![error.data, status(400)]);
                continue;
            }
        };
        // Scalars are stored, and so compared, as text.
        let rows = stored();
        if single {
            let value = value.to_php_string();
            if matches!(&rows[..], [Some(row)] if *row == value) {
                continue;
            }
            match allowed() {
                true => writes.push((name.clone(), MetaWrite::Set(text(value)))),
                false => forbid("rest_cannot_update"),
            }
        } else if allowed() {
            let items = value.as_array().unwrap_or_default().iter();
            let items = items.map(|(_, item)| item.to_php_string()).collect();
            let (rows, done) = rows_of(&rows, items);
            writes.extend(rows.map(|rows| (name.clone(), rows)));
            if !done {
                let data = [("key", text(name.as_str())), ("status", Value::Int(500))];
                let message = format!("Could not update the meta value of {name} in database.");
                errors.add("rest_meta_database_error", message, vec![object(data)]);
            }
        } else {
            forbid("rest_cannot_update");
        }
    }
    (writes, errors.into_response())
}

/// `update_multi_meta_value()`: the rows of `stored` to take off and those
/// of `given` to add, none where nothing changes. A value stored more than
/// once is written again. Taking off an empty value takes every row off, so
/// the next one to take off is not found: PHP then stops, which `false` tells.
fn rows_of(stored: &[Option<Vec<u8>>], mut given: Vec<Vec<u8>>) -> (Option<MetaWrite>, bool) {
    let mut remove: Vec<&Option<Vec<u8>>> = stored.iter().collect();
    given.retain(|value| {
        let same = |row: &Option<Vec<u8>>| row.as_ref() == Some(value);
        let once = stored.iter().filter(|row| same(row)).count() == 1;
        if once {
            remove.retain(|row| !same(row));
        }
        !once
    });
    let every = |value: &Value| value.to_php_string().is_empty();
    let mut unique: Vec<Value> = Vec::new();
    for row in remove {
        let row = row.as_deref().map_or(Value::Null, crate::unserialized);
        if !unique
            .iter()
            .any(|known| *known == row || every(known) && every(&row))
        {
            unique.push(row);
        }
    }
    let last = unique.iter().position(every);
    let done = last.is_none_or(|last| last + 1 == unique.len());
    if let Some(last) = last.filter(|_| !done) {
        unique.truncate(last + 1);
        given.clear();
    }
    let changes = !unique.is_empty() || !given.is_empty();
    let rows = changes.then(|| MetaWrite::Rows {
        remove: unique,
        add: given.into_iter().map(text).collect(),
    });
    (rows, done)
}

fn status(status: i64) -> Value {
    object([("status", Value::Int(status))])
}

/// `rest_authorization_required_code()`.
pub(crate) fn unauthorized(context: &Context) -> Value {
    Value::Int(if context.user == 0 { 401 } else { 403 })
}

fn not_null(name: &str) -> String {
    format!("The {name} property has an invalid stored value, and cannot be updated to null.")
}

/// `current_user_can( 'edit_post_meta', $id, $key )` of the post once
/// `save` is written, which PHP asks then: its author and status may be new.
/// An `auth_callback` the host cannot call refuses the key.
pub(crate) fn may_write(
    context: &Context,
    (kind, existing, save): (Kind, Option<&Post>, &Save),
    meta: &RegisteredMeta,
) -> bool {
    let open = |asked: &Value| asked.is_empty() || asked.as_bytes() == Some(b"__return_true");
    let closed = meta
        .args
        .get_str("auth_callback")
        .is_some_and(|asked| !open(asked));
    if closed || hyscribe_auth::caps::is_protected_meta(meta.key.as_bytes()) {
        return false;
    }
    // Without `map_meta_cap` the type's own capability is asked alone.
    if kind.cap("edit_published_posts").is_empty() {
        return context.can(&kind.cap("edit_post"));
    }
    let author = save.author.or(existing.map(|post| post.author));
    let status = save.status.as_deref();
    let status = status.or(existing.map(|post| post.status.as_str()));
    let others = author.is_some_and(|author| author != context.user);
    let mut caps = vec![if others {
        "edit_others_posts"
    } else {
        "edit_posts"
    }];
    match status {
        Some("publish" | "future") => caps.push("edit_published_posts"),
        Some("private") if others => caps.push("edit_private_posts"),
        _ => {}
    }
    caps.iter().all(|cap| context.can(&kind.cap(cap)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a list's rows come to, as `reference/rest/own-meta.list` recorded
    /// PHP's answers: a NULL or an empty value taken off takes every row off.
    #[test]
    fn the_rows_of_a_list_end_where_php_stops() {
        let of = |stored: &[Option<&str>], given: &[&str]| {
            let stored: Vec<_> = stored.iter().map(|row| row.map(Vec::from)).collect();
            rows_of(&stored, given.iter().map(|row| Vec::from(*row)).collect())
        };
        let rows = |remove: &[Value], add: &[&str]| {
            Some(MetaWrite::Rows {
                remove: remove.to_vec(),
                add: add.iter().map(|value| text(*value)).collect(),
            })
        };
        let (a, b) = (Some("a"), Some("b"));
        assert_eq!(of(&[a, b], &["a", "b"]), (None, true));
        assert_eq!(of(&[], &["a"]), (rows(&[], &["a"]), true));
        assert_eq!(of(&[a, b], &["b"]), (rows(&[text("a")], &[]), true));
        let twice = [a, a, b];
        assert_eq!(of(&twice, &["a", "b"]), (rows(&[text("a")], &["a"]), true));
        let mixed = [a, b, None, Some("")];
        let removed = [text("b"), Value::Null];
        assert_eq!(of(&mixed, &["a", "c"]), (rows(&removed, &["c"]), true));
        assert_eq!(of(&[None, a], &["a"]), (rows(&[Value::Null], &[]), true));
        assert_eq!(of(&[None, a], &["b"]), (rows(&[Value::Null], &[]), false));
        assert_eq!(of(&[b, None, a], &["c"]), (rows(&removed, &[]), false));
    }
}
