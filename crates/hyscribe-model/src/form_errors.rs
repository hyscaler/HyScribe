// SPDX-License-Identifier: AGPL-3.0-or-later

//! A `WP_Error` and a `WP_User` as the hooks of the login, lost password and
//! comment checks cross to extensions, and the refusal an extension's
//! answer carries back. An answer refuses by being an error: an array or
//! object whose `errors` holds messages, as `wp_json_encode( $wp_error )`
//! writes it. Anything else, a user among it, says nothing.

use hyscribe_phpser::{Key, Value};

/// The most messages an answer refuses with.
pub const MOST_MESSAGES: usize = 8;

/// The most bytes of one message; a longer one is cut.
pub const MOST_BYTES: usize = 2048;

fn named(name: &str, value: Value) -> (Key, Value) {
    (Key::String(name.as_bytes().to_vec()), value)
}

fn text(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

/// The error `errors` hold, each a code and a message, as a `WP_Error`
/// crosses: `errors` by code, in order, `error_data` empty.
pub fn wp_error(errors: &[(&str, &str)]) -> Value {
    let mut codes: Vec<(Key, Value)> = Vec::new();
    for (code, message) in errors {
        let key = Key::String(code.as_bytes().to_vec());
        match codes.iter_mut().find(|(known, _)| *known == key) {
            Some((_, Value::Array(messages))) => {
                messages.push((Key::Int(messages.len() as i64), text(message)));
            }
            _ => codes.push((key, Value::Array(vec![(Key::Int(0), text(message))]))),
        }
    }
    Value::Array(vec![
        named("errors", Value::Array(codes)),
        named("error_data", Value::Array(Vec::new())),
    ])
}

/// A `WP_User` as the check hooks give it: the ID and, when known,
/// `user_login`, never a hash, an address or a role.
pub fn wp_user(id: u64, login: Option<&[u8]>) -> Value {
    let id = i64::try_from(id).unwrap_or_default();
    let mut fields = vec![named("ID", Value::Int(id))];
    fields.extend(login.map(|login| named("user_login", Value::String(login.to_vec()))));
    let data = Value::Object {
        class: b"stdClass".to_vec(),
        properties: fields,
    };
    Value::Object {
        class: b"WP_User".to_vec(),
        properties: vec![named("ID", Value::Int(id)), named("data", data)],
    }
}

/// The entries of an array or an object's properties.
fn entries(value: &Value) -> Option<&[(Key, Value)]> {
    match value {
        Value::Array(entries) => Some(entries),
        Value::Object { properties, .. } => Some(properties),
        _ => None,
    }
}

/// `message` cut to [`MOST_BYTES`] at a character.
fn cut(message: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(message);
    let mut end = text.len().min(MOST_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.as_bytes().get(..end).unwrap_or_default().to_vec()
}

/// The messages an answer refuses with, when it is an error: those of its
/// `errors`, by code in order, at most [`MOST_MESSAGES`] and each cut. Empty
/// for anything else, and for an error with no message.
pub fn refusals(answer: &Value) -> Vec<Vec<u8>> {
    let errors = entries(answer)
        .and_then(|entries| {
            let key = Key::String(b"errors".to_vec());
            entries.iter().find(|(name, _)| *name == key)
        })
        .and_then(|(_, errors)| entries(errors));
    let mut found = Vec::new();
    for (_, messages) in errors.unwrap_or_default() {
        let list = match messages {
            Value::String(message) => vec![message.as_slice()],
            other => entries(other)
                .unwrap_or_default()
                .iter()
                .filter_map(|(_, m)| m.as_bytes())
                .collect(),
        };
        found.extend(list.into_iter().filter(|m| !m.is_empty()).map(cut));
    }
    found.truncate(MOST_MESSAGES);
    found
}

#[cfg(test)]
mod tests;
