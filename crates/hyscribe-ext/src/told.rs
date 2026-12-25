// SPDX-License-Identifier: AGPL-3.0-or-later

//! What an extension is told of a user by an action: only what its grants
//! let it read, so a hook gives no more than the calls do.

use std::borrow::Cow;

use hyscribe_phpser::{Key, Value};

use crate::Grants;

/// The actions handed a login first, `register_post` its address too and
/// `wp_login` its user.
const LOGIN_FIRST: [&str; 4] = [
    "register_post",
    "retreive_password",
    "retrieve_password",
    "wp_login",
];

/// The actions of a user's write, handed the user or the fields given.
const USER_WRITES: [&str; 4] = [
    "delete_user",
    "deleted_user",
    "profile_update",
    "user_register",
];

/// The hooks of a form's check that hand a user, whose `user_login` an
/// extension reads under `[users] logins` only.
const CHECKS: [&str; 3] = [
    "lostpassword_errors",
    "lostpassword_post",
    "lostpassword_user_data",
];

/// `args` of `hook` as the extension holding `grants` is given them: a login
/// under `[users] logins`, a profile's columns under `profiles`, and user
/// meta as `[users] meta` names it. None where it is not told at all: a
/// change of user meta it does not read.
pub(crate) fn told<'a>(grants: &Grants, hook: &str, args: &'a [Value]) -> Option<Cow<'a, [Value]>> {
    if let Some(name) = hyscribe_model::hooks::saved_option(hook, args) {
        grants.option_read(std::str::from_utf8(name).ok()?).ok()?;
        return Some(Cow::Borrowed(args));
    }
    if USER_WRITES.contains(&hook) {
        let args = args.iter().map(|arg| user(grants, arg.clone(), false));
        return Some(Cow::Owned(args.collect()));
    }
    if hook == "authenticate" {
        // The user core decided on, the username as typed and never the
        // password, whatever the host gave.
        let given = args.iter().zip(0_usize..).map(|(arg, at)| match (at, arg) {
            (0, Value::Object { .. }) => user(grants, arg.clone(), false),
            (2, _) => Value::String(Vec::new()),
            _ => arg.clone(),
        });
        return Some(Cow::Owned(given.collect()));
    }
    if CHECKS.contains(&hook) {
        let given = args.iter().map(|arg| match arg {
            Value::Object { .. } => user(grants, arg.clone(), false),
            _ => arg.clone(),
        });
        return Some(Cow::Owned(given.collect()));
    }
    if LOGIN_FIRST.contains(&hook) {
        // The login, then the address, which no grant reads.
        let given = args.iter().zip(0_usize..).map(|(arg, at)| match (at, arg) {
            (0, Value::String(_)) if grants.users(true).is_ok() => arg.clone(),
            (_, Value::String(_)) => Value::String(Vec::new()),
            (_, Value::Object { class, .. }) if class == b"WP_User" => {
                user(grants, arg.clone(), false)
            }
            _ => arg.clone(),
        });
        return Some(Cow::Owned(given.collect()));
    }
    if COMMENT_FILTERS.contains(&hook) && !grants.comment_client {
        return Some(Cow::Owned(args.iter().map(without_ip).collect()));
    }
    if hook.ends_with("_user_meta") {
        let key = args.get(2).and_then(Value::as_bytes).unwrap_or_default();
        grants.user_meta(&String::from_utf8_lossy(key)).ok()?;
    }
    Some(Cow::Borrowed(args))
}

/// The filters handed a new comment's data, whose `comment_author_IP` is the
/// commenter's address: given to an extension with `[comments] client` only.
const COMMENT_FILTERS: [&str; 2] = ["preprocess_comment", "pre_comment_approved"];

/// The commenter's address in a comment's data.
const ADDRESS: &str = "comment_author_IP";

/// `value` without the `comment_author_IP` of a comment's data.
fn without_ip(value: &Value) -> Value {
    match value {
        Value::Array(entries) => Value::Array(
            entries
                .iter()
                .filter(|(key, _)| *key != Key::String(ADDRESS.into()))
                .cloned()
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The filter whose answer says what type of comment is stored.
const PREPROCESS_COMMENT: &str = "preprocess_comment";

/// What the extension holding `grants` answered the filter `hook` handed
/// `given`: whole, but for a `preprocess_comment` that gives the comment
/// another type, which stays as it was unless `[comments] types` names the
/// new one, and for the commenter's address, which stays as it was unless
/// `[comments] client` shows it to the extension.
pub(crate) fn answered(grants: &Grants, hook: &str, given: &Value, mut answer: Value) -> Value {
    const KIND: &str = "comment_type";
    let Value::Array(entries) = &mut answer else {
        return answer;
    };
    if hook != PREPROCESS_COMMENT {
        return answer;
    }
    let before = given.get_str(KIND);
    let kinds = entries.iter_mut();
    for (_, kind) in kinds.filter(|(key, _)| *key == Key::String(KIND.into())) {
        let named = String::from_utf8_lossy(kind.as_bytes().unwrap_or_default());
        if Some(&*kind) != before && grants.comment_type(&named).is_err() {
            *kind = before.cloned().unwrap_or(Value::Null);
        }
    }
    if !grants.comment_client {
        let address = |(key, _): &(Key, Value)| *key == Key::String(ADDRESS.into());
        entries.retain(|entry| !address(entry));
        let given = given.as_array().unwrap_or_default();
        entries.extend(given.iter().find(|entry| address(entry)).cloned());
    }
    answer
}

/// A user, or the fields a user was given, without what `grants` do not
/// read; with `meta`, its `meta_input`, whose every name is a meta key.
fn user(grants: &Grants, value: Value, meta: bool) -> Value {
    let reads = |name: &str| match name {
        name if meta => grants.user_meta(name).is_ok(),
        "ID" | "data" | "filter" | "meta_input" | "user_status" => true,
        "user_login" => grants.users(true).is_ok(),
        "display_name" | "user_nicename" | "user_url" | "user_registered" => {
            grants.users(false).is_ok()
        }
        key => grants.user_meta(key).is_ok(),
    };
    let kept = |entries: Vec<(Key, Value)>| {
        let entries = entries.into_iter().filter_map(|(key, value)| {
            let name = match &key {
                Key::Int(n) => n.to_string(),
                Key::String(name) => String::from_utf8_lossy(name).into_owned(),
            };
            let value = match name.as_str() {
                "data" if !meta => user(grants, value, false),
                "meta_input" if !meta => user(grants, value, true),
                _ => value,
            };
            reads(&name).then_some((key, value))
        });
        entries.collect()
    };
    match value {
        Value::Object { class, properties } => Value::Object {
            class,
            properties: kept(properties),
        },
        Value::Array(entries) => Value::Array(kept(entries)),
        other => other,
    }
}

#[cfg(test)]
mod tests;
