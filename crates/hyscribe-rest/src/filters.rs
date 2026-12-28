// SPDX-License-Identifier: AGPL-3.0-or-later

//! The filters a plugin keeps a collection's items or an item's fields from
//! a visitor with (ADR 0013): `rest_{$type}_query` on the arguments a
//! collection queries by, and `rest_prepare_{$type}` on each response.
//!
//! What a callback decides holds or nothing is answered: an argument the
//! host does not serve, or a callback that did not run to its end, refuses
//! the request.

use hyscribe_model::hooks::{Unrun, apply_filters_taking_any, checked, has_filter, unserved};
use hyscribe_phpser::{Key, Value, absint};

use crate::response::{RestError, object, text};
use crate::taxonomies::forbidden;
use crate::{Context, Params, Response};

/// The most items a list of a query's arguments holds.
const MAX_LIST: usize = 1000;

/// What a request's parameters and a response hold of a person or a secret,
/// which no callback is handed.
const WITHHELD: [&str; 15] = [
    "password",
    "email",
    "author_email",
    "author_ip",
    "author_user_agent",
    "username",
    "first_name",
    "last_name",
    "registered_date",
    "capabilities",
    "extra_capabilities",
    "new_password",
    "nickname",
    "locale",
    "roles",
];

/// The arguments that say how PHP reads and caches, not what it finds.
const UNREAD: [&str; 6] = [
    "fields",
    "no_found_rows",
    "update_comment_meta_cache",
    "update_comment_post_cache",
    "update_post_meta_cache",
    "update_post_term_cache",
];

fn withheld(key: &Key) -> bool {
    matches!(key, Key::String(key) if WITHHELD.iter().any(|name| name.as_bytes() == key))
}

/// An entry of an array by its name.
pub(crate) fn entry(name: &str, value: Value) -> (Key, Value) {
    (Key::String(name.into()), value)
}

/// The `WP_REST_Request` of `params`, without what is withheld.
fn request(context: &Context, params: &Params) -> Value {
    let mut given = params.told(context);
    given.retain(|(key, _)| !withheld(key));
    Value::Object {
        class: b"WP_REST_Request".to_vec(),
        properties: vec![
            entry("method", text(params.method.as_str())),
            entry("route", text(params.path.as_slice())),
            entry("params", Value::Array(given)),
        ],
    }
}

/// The arguments of a collection's query as `rest_{$type}_query` leaves them.
pub(crate) struct Args {
    all: Vec<(Key, Value)>,
    changed: Vec<String>,
}

impl Args {
    /// `all` with the arguments named in `changed` changed.
    #[cfg(test)]
    pub(crate) fn of(all: Vec<(Key, Value)>, changed: &[&str]) -> Args {
        let changed = changed.iter().map(|name| name.to_string()).collect();
        Args { all, changed }
    }

    /// Every argument.
    pub(crate) fn all(&self) -> &[(Key, Value)] {
        &self.all
    }

    /// The names of those added, changed or taken out.
    pub(crate) fn changed(&self) -> impl Iterator<Item = &str> {
        self.changed.iter().map(String::as_str)
    }

    /// `$args[ $name ]`.
    pub(crate) fn get(&self, name: &str) -> Option<&Value> {
        hyscribe_phpser::lookup(&self.all, name)
    }

    /// `wp_parse_id_list( $args[ $name ] )`, none where it is not a list of
    /// numbers.
    pub(crate) fn ids(&self, name: &str) -> Option<Vec<u64>> {
        let Some(value) = self.get(name).filter(|value| !value.is_empty()) else {
            return Some(Vec::new());
        };
        let list = value.as_array().filter(|list| list.len() <= MAX_LIST)?;
        let id = |(_, id): &(Key, Value)| id.is_numeric().then(|| absint(id));
        list.iter().map(id).collect()
    }

    /// A list of strings, or one alone.
    pub(crate) fn texts(&self, name: &str) -> Option<Vec<String>> {
        let one = |value: &Value| {
            let text = value.as_bytes()?.to_vec();
            String::from_utf8(text).ok()
        };
        match self.get(name)? {
            Value::Array(list) if list.len() <= MAX_LIST => {
                list.iter().map(|(_, value)| one(value)).collect()
            }
            value => one(value).map(|text| vec![text]),
        }
    }

    /// A count or an offset, none where it is not one.
    pub(crate) fn number(&self, name: &str) -> Option<u64> {
        let value = self.get(name).filter(|value| value.is_numeric())?;
        u64::try_from(value.to_int()).ok()
    }

    /// Whether `order` is descending, none where it is no order.
    pub(crate) fn descending(&self) -> Option<bool> {
        match self.get("order").and_then(Value::as_bytes) {
            Some(order) if order.eq_ignore_ascii_case(b"desc") => Some(true),
            Some(order) if order.eq_ignore_ascii_case(b"asc") => Some(false),
            _ => None,
        }
    }

    /// The items of a page, 1 to 100.
    pub(crate) fn per_page(&self, name: &str) -> Option<u64> {
        self.number(name).filter(|n| (1..=100).contains(n))
    }
}

/// `apply_filters( "rest_{$name}_query", $args, $request )`: none where the
/// callbacks change nothing. Its caller refuses what it does not serve with
/// [`refused`].
pub(crate) fn query_args(
    context: &Context,
    params: &Params,
    name: &str,
    given: impl FnOnce() -> Vec<(Key, Value)>,
) -> Result<Option<Args>, RestError> {
    let hook = format!("rest_{name}_query");
    if !has_filter(&hook) {
        return Ok(None);
    }
    let given = given();
    let fire = || {
        let args = || vec![request(context, params)];
        apply_filters_taking_any(&hook, Value::Array(given.clone()), args)
    };
    let (answer, ran) = checked(&hook, fire);
    ran.map_err(|Unrun| forbidden(context))?;
    let Value::Array(all) = answer else {
        return Err(refused(context, name));
    };
    let args = Args {
        changed: changed(&given, &all),
        all,
    };
    Ok((!args.changed.is_empty()).then_some(args))
}

/// The names whose value is not the same in `given` and `all`.
fn changed(given: &[(Key, Value)], all: &[(Key, Value)]) -> Vec<String> {
    let differs = |entry: &&(Key, Value), other: &[(Key, Value)]| !other.contains(entry);
    let added = all.iter().filter(|entry| differs(entry, given));
    let taken = given.iter().filter(|entry| differs(entry, all));
    let mut names: Vec<String> = added
        .chain(taken)
        .map(|(key, _)| String::from_utf8_lossy(&key.to_php_string()).into_owned())
        .filter(|name| !UNREAD.contains(&name.as_str()))
        .collect();
    names.sort();
    names.dedup();
    names
}

/// The refusal of a collection whose filter asks for what is not served,
/// told to the extension's log.
pub(crate) fn refused(context: &Context, name: &str) -> RestError {
    let _ = unserved(&format!("rest_{name}_query"));
    forbidden(context)
}

/// `apply_filters( "rest_prepare_{$name}", $response, $item, $request )`. A
/// callback is not handed what is withheld, which stays in the item it
/// answers.
pub(crate) fn prepared(
    context: &Context,
    params: &Params,
    name: &str,
    response: Response,
    item: impl FnOnce() -> Value,
) -> Response {
    let hook = format!("rest_prepare_{name}");
    if !has_filter(&hook) {
        return response;
    }
    let (held, shown) = split(name, response.data.clone());
    let given = response.as_object(shown);
    let fire = || {
        let args = || vec![item(), request(context, params)];
        apply_filters_taking_any(&hook, given.clone(), args)
    };
    match checked(&hook, fire) {
        (_, Err(Unrun)) => {
            let refusal = forbidden(context).into_response();
            let data = refusal.data.clone();
            refusal.listed_as(data)
        }
        (answer, Ok(())) if answer == given || answer == crossed(&given) => response,
        (answer, Ok(())) => {
            let own = response.data.clone();
            response.answered(answer, |data| restored(data, &held, &own))
        }
    }
}

/// `value` as it comes back from a callback that leaves it as it was: its
/// objects are arrays.
fn crossed(value: &Value) -> Value {
    let json = hyscribe_phpser::json_encode(value);
    json.and_then(|json| hyscribe_phpser::json_decode(&json))
        .unwrap_or_default()
}

/// An entry of an item withheld, after the name of the one before it.
type Held = (Option<Key>, (Key, Value));

/// The withheld entries of an item of the filter `name`, a user's meta among
/// them, and the data without them.
fn split(name: &str, data: Value) -> (Vec<Held>, Value) {
    let Value::Array(entries) = data else {
        return (Vec::new(), data);
    };
    let (mut held, mut shown) = (Vec::new(), Vec::new());
    let mut before = None;
    for (key, value) in entries {
        let after = before.replace(key.clone());
        if withheld(&key) || name == "user" && key == Key::String(b"meta".to_vec()) {
            held.push((after, (key, value)));
        } else {
            shown.push((key, value));
        }
    }
    (held, Value::Array(shown))
}

/// The answered `data` with the objects of `own` it leaves as they were, and
/// what was withheld back in its place, but in data without an `id`, which
/// is not the item.
fn restored(data: Value, held: &[Held], own: &Value) -> Value {
    let Value::Array(mut entries) = data else {
        return data;
    };
    for (key, value) in own.as_array().unwrap_or_default() {
        let same = entries
            .iter_mut()
            .find(|(known, answered)| known == key && *answered == crossed(value));
        if let Some((_, answered)) = same {
            *answered = value.clone();
        }
    }
    if !entries
        .iter()
        .any(|(key, _)| *key == Key::String(b"id".to_vec()))
    {
        return Value::Array(entries);
    }
    for (before, (key, value)) in held {
        if entries.iter().any(|(known, _)| known == key) {
            continue;
        }
        let place = |before: &Key| entries.iter().position(|(known, _)| known == before);
        let at = before.as_ref().and_then(place).map_or(0, |at| at + 1);
        entries.insert(at, (key.clone(), value.clone()));
    }
    Value::Array(entries)
}

/// The error a `WP_Error` answered in a response's place is sent as, and
/// what a list shows for it: the object's own properties, as PHP encodes it.
pub(crate) fn error_of(properties: &[(Key, Value)]) -> (Response, Value) {
    let first = |name: &str, code: Option<&Key>| {
        let entries = hyscribe_phpser::lookup(properties, name).and_then(Value::as_array)?;
        let known = |(key, _): &&(Key, Value)| code.is_none_or(|code| code == key);
        entries.iter().find(known).cloned()
    };
    let (code, messages) = first("errors", None).unwrap_or((Key::String(Vec::new()), Value::Null));
    let messages = messages.as_array().unwrap_or_default();
    let message = messages
        .first()
        .map_or_else(|| text(""), |(_, message)| message.clone());
    let data = first("error_data", Some(&code)).map_or(Value::Null, |(_, data)| data);
    let status = data.get_str("status").filter(|status| status.is_numeric());
    let status = status.and_then(|status| u16::try_from(status.to_int()).ok());
    let body = object([
        ("code", text(code.to_php_string())),
        ("message", message),
        ("data", data),
    ]);
    let status = status.filter(|status| (400..=599).contains(status));
    let response = Response::new(body, status.unwrap_or(500));
    (response, Value::Array(properties.to_vec()))
}

#[cfg(test)]
mod tests;
