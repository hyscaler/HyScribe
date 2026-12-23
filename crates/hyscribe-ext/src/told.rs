// SPDX-License-Identifier: AGPL-3.0-or-later

//! What an extension is told of a user by an action: only what its grants
//! let it read, so a hook gives no more than the calls do.

use std::borrow::Cow;

use hyscribe_phpser::{Key, Value};

use crate::Grants;

/// The actions handed a login first, and `register_post` its address too.
const LOGIN_FIRST: [&str; 3] = ["register_post", "retreive_password", "retrieve_password"];

/// `args` of `hook` as the extension holding `grants` is given them: a login
/// under `[users] logins`, a profile's columns under `profiles`, and user
/// meta as `[users] meta` names it. None where it is not told at all: a
/// change of user meta it does not read.
pub(crate) fn told<'a>(grants: &Grants, hook: &str, args: &'a [Value]) -> Option<Cow<'a, [Value]>> {
    if let Some(name) = hyscribe_model::hooks::saved_option(hook, args) {
        grants.option_read(std::str::from_utf8(name).ok()?).ok()?;
        return Some(Cow::Borrowed(args));
    }
    if matches!(
        hook,
        "profile_update" | "user_register" | "delete_user" | "deleted_user"
    ) {
        let args = args.iter().map(|arg| user(grants, arg.clone(), false));
        return Some(Cow::Owned(args.collect()));
    }
    if LOGIN_FIRST.contains(&hook) {
        // The login, then the address, which no grant reads.
        let given = args.iter().zip(0_usize..).map(|(arg, at)| match (at, arg) {
            (0, Value::String(_)) if grants.users(true).is_ok() => arg.clone(),
            (_, Value::String(_)) => Value::String(Vec::new()),
            _ => arg.clone(),
        });
        return Some(Cow::Owned(given.collect()));
    }
    if hook.ends_with("_user_meta") {
        let key = args.get(2).and_then(Value::as_bytes).unwrap_or_default();
        grants.user_meta(&String::from_utf8_lossy(key)).ok()?;
    }
    Some(Cow::Borrowed(args))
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
