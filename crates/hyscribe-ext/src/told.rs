// SPDX-License-Identifier: AGPL-3.0-or-later

//! What an extension is told of a user by an action: only what its grants
//! let it read, so a hook gives no more than the calls do.

use std::borrow::Cow;

use hyscribe_phpser::{Key, Value};

use crate::Grants;
use crate::request::USER_HAS_CAP;
use crate::resolved::registration_filter;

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
const CHECKS: [&str; 5] = [
    "login_redirect",
    "lostpassword_errors",
    "lostpassword_post",
    "lostpassword_user_data",
    "resetpass_form",
];

/// The filter deciding whether `retrieve_password()` creates a key and sends
/// mail: `$send`, `$user_login` (under `[users] logins`) and `$user_data`.
const SEND_RESET_EMAIL: &str = "send_retrieve_password_email";

/// A failed sign in's hook: the username as typed, which a password typed
/// in the wrong field is, then the errors, whose messages repeat it.
const LOGIN_FAILED: &str = "wp_login_failed";

/// The REST API's filter of a user, whose names and address it hands.
const REST_USER: &str = "rest_prepare_user";

/// The fields of an author a page shows anyone, by any name PHP reads them
/// under, and the two filters of a link that take the same prefix.
const AUTHOR_SHOWN: [&str; 15] = [
    "ID",
    "description",
    "display_name",
    "first_name",
    "last_name",
    "link",
    "nicename",
    "nickname",
    "posts_link",
    "url",
    "user_description",
    "user_firstname",
    "user_lastname",
    "user_nicename",
    "user_url",
];

/// Whether the filter `hook` of an author's field may be told its value:
/// a sign in name and a registration date under `[users] logins`, meta as
/// `[users] meta` names it, an address, a password, its key and a status
/// never.
fn tells_author(grants: &Grants, hook: &str) -> bool {
    let field = hook.strip_prefix("get_").unwrap_or(hook);
    match field.strip_prefix("the_author_") {
        None => true,
        Some("login" | "registered" | "user_login" | "user_registered") => {
            grants.users(true).is_ok()
        }
        Some(
            "activation_key"
            | "email"
            | "pass"
            | "status"
            | "user_activation_key"
            | "user_email"
            | "user_pass"
            | "user_status",
        ) => false,
        Some(field) => AUTHOR_SHOWN.contains(&field) || grants.user_meta(field).is_ok(),
    }
}

/// `args` of `hook` as the extension holding `grants` is given them: a login
/// under `[users] logins`, a profile's columns and a user of the REST API under
/// `profiles`, and user
/// meta as `[users] meta` names it. None where it is not told at all: a
/// change of user meta it does not read, an author's private field, what a
/// type or taxonomy it may not register is registered with. A post's password goes under
/// `[database] personal` alone, on any hook.
pub(crate) fn told<'a>(grants: &Grants, hook: &str, args: &'a [Value]) -> Option<Cow<'a, [Value]>> {
    // A registration is told to those that may register the name themselves.
    if let Some(post_type) = registration_filter(hook) {
        let name = args.get(1)?.to_php_string();
        let name = String::from_utf8_lossy(&name);
        let granted = if post_type {
            grants.post_type(&name)
        } else {
            grants.taxonomy(&name)
        };
        granted.ok()?;
    }
    let told = told_of_users(grants, hook, args)?;
    if grants.database.personal || !told.iter().any(holds_password) {
        return Some(told);
    }
    Some(Cow::Owned(told.iter().map(without_password).collect()))
}

/// The column of a post's password.
const PASSWORD: &[u8] = b"post_password";

fn names_password(key: &Key) -> bool {
    matches!(key, Key::String(name) if name == PASSWORD)
}

/// The entries of an array or an object.
fn entries_of(value: &Value) -> &[(Key, Value)] {
    match value {
        Value::Array(entries) => entries,
        Value::Object { properties, .. } => properties,
        _ => &[],
    }
}

/// Whether `value` holds a post's password, at any depth.
fn holds_password(value: &Value) -> bool {
    let entries = entries_of(value).iter();
    entries
        .into_iter()
        .any(|(key, value)| names_password(key) || holds_password(value))
}

/// `value` without the posts' passwords, at any depth.
fn without_password(value: &Value) -> Value {
    let kept = |entries: &[(Key, Value)]| {
        let entries = entries.iter().filter(|(key, _)| !names_password(key));
        entries
            .map(|(key, value)| (key.clone(), without_password(value)))
            .collect()
    };
    match value {
        Value::Array(entries) => Value::Array(kept(entries)),
        Value::Object { class, properties } => Value::Object {
            class: class.clone(),
            properties: kept(properties),
        },
        other => other.clone(),
    }
}

/// `answer` with the password of `given` where it was, unless the answer
/// sets one: `wp_insert_post_data` answers the whole row it was handed.
fn with_password(given: &Value, answer: &mut Value) {
    let mut held = entries_of(given).iter().enumerate();
    let held = held.find(|(_, (key, _))| names_password(key));
    if let (Some((at, password)), Value::Array(entries)) = (held, answer)
        && !entries.iter().any(|(key, _)| names_password(key))
    {
        entries.insert(at.min(entries.len()), password.clone());
    }
}

/// Which argument of a check of a sign in is the password.
fn password_at(hook: &str) -> Option<usize> {
    match hook {
        "authenticate" => Some(2),
        "wp_authenticate_user" => Some(1),
        _ => None,
    }
}

/// `value` with every text in it empty: a `WP_Error` keeps its codes.
fn without_texts(value: &Value) -> Value {
    match value {
        Value::Array(entries) => {
            let kept = entries
                .iter()
                .map(|(key, value)| (key.clone(), without_texts(value)));
            Value::Array(kept.collect())
        }
        Value::String(_) => Value::String(Vec::new()),
        other => other.clone(),
    }
}

/// The filter `update_option()` hands the value, the option and the old
/// value, and the prefix of the one named for the option, handed the value,
/// the old value and the option.
const BEFORE_UPDATE: &str = "pre_update_option";

/// Of a filter before an option's update, the option it is for, none where
/// it names none; of any other hook, nothing. `rest` is what it is handed
/// after the value.
pub(crate) fn updated_option<'a>(hook: &'a str, rest: &'a [Value]) -> Option<Option<&'a str>> {
    let name = match hook.strip_prefix(BEFORE_UPDATE)? {
        "" => rest.first().and_then(Value::as_bytes),
        named => Some(named.strip_prefix('_')?.as_bytes()),
    };
    Some(name.and_then(|name| std::str::from_utf8(name).ok()))
}

/// Whether the extension holding `grants` hears a filter before the update
/// of `option`: one it may read, never a secret one.
pub(crate) fn hears_update(grants: &Grants, option: Option<&str>) -> bool {
    option.is_some_and(|name| {
        !name.is_empty()
            && !hyscribe_sqlcheck::secret_option(name)
            && grants.option_read(name).is_ok()
    })
}

/// Whether the answer of the extension holding `grants` to a filter before
/// the update of `option` is stored: where it may write the option.
pub(crate) fn writes_update(grants: &Grants, option: Option<&str>) -> bool {
    hears_update(grants, option) && option.is_some_and(|name| grants.option(name).is_ok())
}

/// What the grants of users and comments leave of `args`.
fn told_of_users<'a>(grants: &Grants, hook: &str, args: &'a [Value]) -> Option<Cow<'a, [Value]>> {
    if let Some(option) = updated_option(hook, args.get(1..).unwrap_or_default()) {
        return hears_update(grants, option).then_some(Cow::Borrowed(args));
    }
    if let Some(name) = hyscribe_model::hooks::saved_option(hook, args) {
        grants.option_read(std::str::from_utf8(name).ok()?).ok()?;
        return Some(Cow::Borrowed(args));
    }
    if !tells_author(grants, hook) || hook == REST_USER && grants.users(false).is_err() {
        return None;
    }
    if USER_WRITES.contains(&hook) {
        let args = args.iter().map(|arg| user(grants, arg.clone(), false));
        return Some(Cow::Owned(args.collect()));
    }
    if let Some(password) = password_at(hook) {
        // The user core decided on, the username as typed and never the
        // password, whatever the host gave.
        let given = args.iter().zip(0_usize..).map(|(arg, at)| match (at, arg) {
            (0, Value::Object { .. }) => user(grants, arg.clone(), false),
            (at, _) if at == password => Value::String(Vec::new()),
            _ => arg.clone(),
        });
        return Some(Cow::Owned(given.collect()));
    }
    if hook == "set_comment_cookies" {
        let mut given = args.to_vec();
        if let Some(account) = given.get_mut(1) {
            *account = user(grants, std::mem::take(account), false);
        }
        return Some(Cow::Owned(given));
    }
    if CHECKS.contains(&hook) {
        let given = args.iter().map(|arg| match arg {
            Value::Object { .. } => user(grants, arg.clone(), false),
            Value::Array(_) if hook == "login_redirect" && grants.users(true).is_err() => {
                without_texts(arg)
            }
            _ => arg.clone(),
        });
        return Some(Cow::Owned(given.collect()));
    }
    if hook == LOGIN_FAILED && grants.users(true).is_err() {
        return Some(Cow::Owned(args.iter().map(without_texts).collect()));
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
    if hook == SEND_RESET_EMAIL {
        let given = args.iter().zip(0_usize..).map(|(arg, at)| match (at, arg) {
            (1, Value::String(_)) if grants.users(true).is_err() => Value::String(Vec::new()),
            (2, Value::Object { .. }) => user(grants, arg.clone(), false),
            _ => arg.clone(),
        });
        return Some(Cow::Owned(given.collect()));
    }
    if !grants.comment_client && matches!(hook, "check_comment_flood" | "wp_is_comment_flood") {
        let mut given = args.to_vec();
        let ip = usize::from(hook == "wp_is_comment_flood");
        if let Some(address) = given.get_mut(ip) {
            *address = Value::String(Vec::new());
        }
        return Some(Cow::Owned(given));
    }
    if COMMENT_FILTERS.contains(&hook) && !grants.comment_client {
        return Some(Cow::Owned(args.iter().map(without_ip).collect()));
    }
    if hook.ends_with("_user_meta") {
        // `add_user_meta` is handed the user and the key; the others the row first.
        let at = if hook.starts_with("add_") { 1 } else { 2 };
        let key = args.get(at).and_then(Value::as_bytes).unwrap_or_default();
        grants.user_meta(&String::from_utf8_lossy(key)).ok()?;
    }
    Some(Cow::Borrowed(args))
}

/// The filters handed a new comment's data, whose `comment_author_IP` is the
/// commenter's address: given to an extension with `[comments] client` only.
const COMMENT_FILTERS: [&str; 3] = [
    "preprocess_comment",
    "duplicate_comment_id",
    "pre_comment_approved",
];

/// The commenter's address in a comment's data.
const ADDRESS: &str = "comment_author_IP";

fn is_address((key, _): &(Key, Value)) -> bool {
    *key == Key::String(ADDRESS.into())
}

/// `value` without the `comment_author_IP` of a comment's data.
fn without_ip(value: &Value) -> Value {
    match value {
        Value::Array(entries) => Value::Array(
            entries
                .iter()
                .filter(|entry| !is_address(entry))
                .cloned()
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The filter whose answer says what type of comment is stored.
const PREPROCESS_COMMENT: &str = "preprocess_comment";

/// The capabilities `given` with those of the extension's own as `answer`
/// has them, or none of them where it is no array: WordPress's and every
/// other stay as they were.
fn own_caps(grants: &Grants, given: &Value, answer: &Value) -> Value {
    let own = |key: &Key| grants.own_capability(&String::from_utf8_lossy(&key.to_php_string()));
    let (given, answer) = (entries_of(given), entries_of(answer));
    let mut caps: Vec<_> = given.iter().filter(|(key, _)| !own(key)).cloned().collect();
    caps.extend(answer.iter().filter(|(key, _)| own(key)).cloned());
    Value::Array(caps)
}

/// What the extension holding `grants` answered the filter `hook` handed
/// `given`: whole, but for a `preprocess_comment` that gives the comment
/// another type, which stays as it was unless `[comments] types` names the
/// new one, for the commenter's address, which stays as it was unless
/// `[comments] client` shows it to the extension, and for a post's password
/// it was not handed, put back. An answer to `user_has_cap` gives and takes
/// the extension's own capabilities alone.
pub(crate) fn answered(grants: &Grants, hook: &str, given: &Value, mut answer: Value) -> Value {
    if hook == USER_HAS_CAP {
        return own_caps(grants, given, &answer);
    }
    if !grants.database.personal {
        with_password(given, &mut answer);
    }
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
        entries.retain(|entry| !is_address(entry));
        let given = given.as_array().unwrap_or_default();
        entries.extend(given.iter().find(|entry| is_address(entry)).cloned());
    }
    answer
}

/// A user, or the fields a user was given, without what `grants` do not
/// read; with `meta`, its `meta_input`, whose every name is a meta key.
fn user(grants: &Grants, value: Value, meta: bool) -> Value {
    let reads = |name: &str| match name {
        name if meta => grants.user_meta(name).is_ok(),
        "ID" | "data" | "filter" | "meta_input" | "user_status" => true,
        "user_login" | "user_registered" => grants.users(true).is_ok(),
        "display_name" | "user_nicename" | "user_url" => grants.users(false).is_ok(),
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
