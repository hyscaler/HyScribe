// SPDX-License-Identifier: AGPL-3.0-or-later

//! Options and meta: `add_option()`, `update_option()`, `delete_option()`,
//! the transients' database side without an object cache, and the meta
//! functions, and `sanitize_option()` for the Settings screens' options.
//! `update_option()` takes sanitized values.

use hyscribe_db::{Db, DbError, OptionPair, Write};
use hyscribe_model::hooks::option_default;
use hyscribe_phpser::{Maybe, Value, encode, is_empty_string, is_serialized, maybe_unserialize};

use crate::actions::{do_action, fired};
use crate::{Error, Read, now};

mod meta;
mod sanitize;

pub use hyscribe_db::Meta;
pub(crate) use meta::delete_object_meta;
pub use meta::{
    add_metadata, delete_metadata, delete_metadata_by_mid, get_metadata, unslash, update_metadata,
    update_metadata_by_mid,
};
pub use sanitize::{INVALID_ZONE, Sanitized, is_zone, sanitize_option, sanitize_update};

/// An `$autoload` argument other than `null`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Autoload {
    /// `true`, `'yes'` or `'on'`.
    On,
    /// `false`, `'no'` or `'off'`.
    Off,
    /// Any other value: WordPress decides by the value's size.
    Auto,
}

/// The autoload values `update_option()` evaluates again on each update.
const AUTOMATIC: [&str; 3] = ["auto-on", "auto-off", "auto"];

/// `maybe_serialize()`: arrays, objects and strings that look serialized
/// are serialized.
pub(crate) fn maybe_serialize(value: &Value) -> Value {
    match value {
        Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_) => value.clone(),
        Value::String(text) if !is_serialized(text, false) => value.clone(),
        _ => Value::String(encode(value)),
    }
}

/// A value as `wpdb` stores it after `maybe_serialize()`.
pub(crate) fn stored_bytes(value: &Value) -> Vec<u8> {
    maybe_serialize(value).to_php_string()
}

/// A stored value as `maybe_unserialize()` gives it: `false` for one that
/// looks serialized but does not decode.
pub fn stored(raw: &[u8]) -> Value {
    match maybe_unserialize(raw) {
        Maybe::Plain(text) => Value::String(text.to_vec()),
        Maybe::Value(value) => value,
        Maybe::Invalid(_) => Value::Bool(false),
    }
}

/// The trimmed option name, `None` for an empty one; the names of the
/// options cache are refused, as `wp_protect_special_option()` dies on them.
fn option_name(name: &str) -> Result<Option<&str>, Error> {
    let name = name.trim_matches([' ', '\t', '\n', '\r', '\0', '\x0B']);
    if ["alloptions", "notoptions"].contains(&name) {
        return Err(Error::Refused("protected option"));
    }
    Ok((!is_empty_string(name.as_bytes())).then_some(name))
}

/// `get_option( $name )`: for a missing option the default an extension
/// registered it with, else `false`. An empty `home` is
/// the site URL, the URL options lose their trailing slashes, and `home`
/// and `siteurl` are the configuration's when it sets them (`WP_HOME`).
pub async fn get_option(write: &mut Write<'_>, name: &str) -> Result<Value, DbError> {
    Read::Action(write).get_option(name).await
}

impl Read<'_, '_> {
    /// The option as WordPress returns it, including URL normalization.
    pub async fn get_option(&mut self, name: &str) -> Result<Value, DbError> {
        if let Some(url) = self.configured(name) {
            return Ok(Value::String(url.as_bytes().to_vec()));
        }
        let raw = match self.option_value(name).await? {
            Some(raw) if name == "home" && raw.is_empty() => self.option_value("siteurl").await?,
            raw => raw,
        };
        let Some(mut raw) = raw else {
            return Ok(option_default(name));
        };
        if [
            "siteurl",
            "home",
            "category_base",
            "tag_base",
            "wp_random_base",
        ]
        .contains(&name)
        {
            let end = raw
                .iter()
                .rposition(|b| !b"/\\".contains(b))
                .map_or(0, |i| i + 1);
            raw.truncate(end);
        }
        Ok(stored(&raw))
    }

    /// The site-specific user option, falling back to the global one.
    pub async fn get_user_option(&mut self, user: u64, option: &str) -> Result<Value, DbError> {
        if !self.user_exists(user).await? {
            return Ok(Value::Bool(false));
        }
        for key in [format!("{}{option}", self.prefix()), option.to_string()] {
            let values = self.get_metadata(Meta::User, user, &key).await?;
            if let Some(value) = values.into_iter().next() {
                return Ok(value);
            }
        }
        Ok(Value::Bool(false))
    }
}

/// `update_user_option( $user, $option, $value, $global )`: the meta under
/// the site's table prefix unless `global`.
pub async fn update_user_option(
    write: &mut Write<'_>,
    user: u64,
    (option, value): (&str, &Value),
    global: bool,
) -> Result<bool, DbError> {
    let key = match global {
        true => option.to_string(),
        false => format!("{}{option}", write.prefix()),
    };
    let any = Value::String(Vec::new());
    update_metadata(write, Meta::User, user, &key, value, &any).await
}

/// `wp_determine_option_autoload_value()` with the default filter, which
/// leaves values over 150000 bytes out of autoloading.
pub(crate) fn autoload_value(serialized: &[u8], autoload: Option<Autoload>) -> &'static str {
    match autoload {
        Some(Autoload::On) => "on",
        Some(Autoload::Off) => "off",
        _ if serialized.len() > 150_000 => "auto-off",
        _ => "auto",
    }
}

/// `add_option( $name, $value, '', $autoload )`: false when the option
/// exists, as `get_option()` sees it.
pub async fn add_option(
    write: &mut Write<'_>,
    name: &str,
    value: &Value,
    autoload: Option<Autoload>,
) -> Result<bool, Error> {
    let Some(name) = option_name(name)? else {
        return Ok(false);
    };
    Ok(add_named(write, name, value, autoload).await?)
}

/// An already checked name, also used by `clean_taxonomy_cache()`.
pub(crate) async fn add_named(
    write: &mut Write<'_>,
    name: &str,
    value: &Value,
    autoload: Option<Autoload>,
) -> Result<bool, DbError> {
    if get_option(write, name).await? != option_default(name) {
        return Ok(false);
    }
    let serialized = stored_bytes(value);
    let autoload = autoload_value(&serialized, autoload);
    let args = || vec![Value::String(name.as_bytes().to_vec()), value.clone()];
    if fired("add_option") {
        do_action(write, "add_option", args());
    }
    let row = write.option_for_update(name).await?;
    write.add_option(name, &serialized, autoload).await?;
    if row.is_some_and(|(key, raw, load)| key == name && raw == serialized && load == autoload) {
        return Ok(false);
    }
    for hook in [format!("add_option_{name}"), "added_option".into()] {
        if fired(&hook) {
            do_action(write, &hook, args());
        }
    }
    Ok(true)
}

/// `update_option( $name, $value, $autoload )`: nothing for a value equal
/// to the stored one, and `add_option()` for a missing option. Without
/// `autoload`, an automatic autoload is evaluated again. True when the row
/// changed, as PHP's count of changed rows says.
pub async fn update_option(
    write: &mut Write<'_>,
    name: &str,
    value: &Value,
    autoload: Option<Autoload>,
) -> Result<bool, Error> {
    let Some(name) = option_name(name)? else {
        return Ok(false);
    };
    let old = get_option(write, name).await?;
    // PHP compares the values too, which match exactly when these do.
    if maybe_serialize(value) == maybe_serialize(&old) {
        return Ok(false);
    }
    if old == option_default(name) {
        return add_option(write, name, value, autoload).await;
    }
    let serialized = stored_bytes(value);
    let option = || Value::String(name.as_bytes().to_vec());
    if fired("update_option") {
        do_action(
            write,
            "update_option",
            vec![option(), old.clone(), value.clone()],
        );
    }
    let (_, raw, current) = write.option_for_update(name).await?.unwrap_or_default();
    let new = match autoload {
        None if !AUTOMATIC.contains(&current.as_str()) => current.as_str(),
        _ => autoload_value(&serialized, autoload),
    };
    let matched = if new == current {
        write.update_option(name, &serialized).await?
    } else {
        write.update_option_autoload(name, &serialized, new).await?
    };
    if matched == 0 || raw == serialized && new == current {
        return Ok(false);
    }
    let hook = format!("update_option_{name}");
    if fired(&hook) {
        do_action(write, &hook, vec![old.clone(), value.clone(), option()]);
    }
    if fired("updated_option") {
        do_action(write, "updated_option", vec![option(), old, value.clone()]);
    }
    Ok(true)
}

/// `delete_option( $name )`: false for a missing option.
pub async fn delete_option(write: &mut Write<'_>, name: &str) -> Result<bool, Error> {
    let Some(name) = option_name(name)? else {
        return Ok(false);
    };
    Ok(delete_named(write, name).await?)
}

/// Deletes an already checked name, including a taxonomy's hierarchy.
pub(crate) async fn delete_named(write: &mut Write<'_>, name: &str) -> Result<bool, DbError> {
    if write.option_autoload(name).await?.is_none() {
        return Ok(false);
    }
    let args = || vec![Value::String(name.as_bytes().to_vec())];
    do_action(write, "delete_option", args());
    if write.delete_option(name).await? == 0 {
        return Ok(false);
    }
    do_action(write, &format!("delete_option_{name}"), args());
    do_action(write, "deleted_option", args());
    Ok(true)
}

/// `set_transient( $name, $value, $expiration )` without an object cache:
/// the `_transient_` option, and a `_transient_timeout_` one when it
/// expires, neither autoloaded then.
pub async fn set_transient(
    write: &mut Write<'_>,
    name: &str,
    value: &Value,
    expiration: i64,
) -> Result<bool, Error> {
    let result = set_transient_options(write, name, value, expiration).await?;
    if result {
        transient_set(write, ("set_transient", name), value, expiration);
    }
    Ok(result)
}

/// `set_transient_{$transient}` and `set_transient`, or the site transient's
/// two, once it is set: no extension on them, nothing is built.
fn transient_set(
    write: &mut Write<'_>,
    (hook, name): (&str, &str),
    value: &Value,
    expiration: i64,
) {
    let named = format!("{hook}_{name}");
    if !fired(&named) && !fired(hook) {
        return;
    }
    let text = Value::String(name.as_bytes().to_vec());
    let wait = Value::Int(expiration);
    do_action(
        write,
        &named,
        vec![value.clone(), wait.clone(), text.clone()],
    );
    do_action(write, hook, vec![text, value.clone(), wait]);
}

async fn set_transient_options(
    write: &mut Write<'_>,
    name: &str,
    value: &Value,
    expiration: i64,
) -> Result<bool, Error> {
    let (option, timeout) = transient_options(name, false);
    let expires = Value::Int(now() + expiration);
    if get_option(write, &option).await? == Value::Bool(false) {
        let mut autoload = Autoload::On;
        if expiration != 0 {
            autoload = Autoload::Off;
            add_option(write, &timeout, &expires, Some(Autoload::Off)).await?;
        }
        return add_option(write, &option, value, Some(autoload)).await;
    }
    if expiration != 0 {
        if get_option(write, &timeout).await? == Value::Bool(false) {
            delete_option(write, &option).await?;
            add_option(write, &timeout, &expires, Some(Autoload::Off)).await?;
            return add_option(write, &option, value, Some(Autoload::Off)).await;
        }
        update_option(write, &timeout, &expires, None).await?;
    }
    update_option(write, &option, value, None).await
}

/// What `get_settings_errors()` writes on the screen a save sends back
/// (`settings-updated`): an expired `settings_errors` transient is
/// deleted by `get_transient()` at `now`, one it shows by `delete_transient()`.
pub async fn settings_errors_shown(write: &mut Write<'_>, now: i64) -> Result<(), Error> {
    let timeout = get_option(write, "_transient_timeout_settings_errors").await?;
    if timeout != Value::Bool(false) && timeout.to_int() < now {
        delete_option(write, "_transient_settings_errors").await?;
        delete_option(write, "_transient_timeout_settings_errors").await?;
    } else if !get_option(write, "_transient_settings_errors")
        .await?
        .is_empty()
    {
        delete_transient(write, "settings_errors").await?;
    }
    Ok(())
}

/// `delete_transient( $name )` without an object cache: the option, and
/// its timeout when there was one.
pub async fn delete_transient(write: &mut Write<'_>, name: &str) -> Result<bool, Error> {
    delete_pair(write, name, false).await
}

/// `delete_site_transient( $name )` on a single site, as `delete_transient()`.
pub async fn delete_site_transient(write: &mut Write<'_>, name: &str) -> Result<bool, Error> {
    delete_pair(write, name, true).await
}

/// `delete_transient()`'s or `delete_site_transient()`'s `delete_..._{$name}`
/// before the options go, and `deleted_...` when the transient's did.
async fn delete_pair(write: &mut Write<'_>, name: &str, site: bool) -> Result<bool, Error> {
    let (option, timeout) = transient_options(name, site);
    let kind = if site { "site_transient" } else { "transient" };
    let args = || vec![Value::String(name.as_bytes().to_vec())];
    do_action(write, &format!("delete_{kind}_{name}"), args());
    let deleted = delete_option(write, &option).await?;
    if deleted {
        delete_option(write, &timeout).await?;
        do_action(write, &format!("deleted_{kind}"), args());
    }
    Ok(deleted)
}

/// The values of `autoload` that `wp_load_alloptions()` loads.
const AUTOLOADED: [&str; 4] = ["yes", "on", "auto-on", "auto"];

/// The site transients `get_site_transient()` never expires.
const NO_TIMEOUT: [&str; 3] = ["update_core", "update_plugins", "update_themes"];

/// A transient's option and its timeout's, or a site transient's.
fn transient_options(name: &str, site: bool) -> (String, String) {
    let kind = if site {
        "_site_transient_"
    } else {
        "_transient_"
    };
    (format!("{kind}{name}"), format!("{kind}timeout_{name}"))
}

/// Whether a timeout option holding `timeout` is a time already past; a
/// missing one, or one stored as `false`, never is.
fn lapsed(timeout: &Value) -> bool {
    *timeout != Value::Bool(false) && timeout.to_int() < now()
}

/// What `get_transient()` or `get_site_transient()` answers from the three
/// options it reads, `None` for a transient past its timeout, which the
/// getter deletes: `autoload` and `value` of the transient's option,
/// `timeout` of its timeout's.
fn unexpired((name, site): (&str, bool), (autoload, timeout, value): OptionPair) -> Option<Value> {
    let past = timeout.is_some_and(|timeout| lapsed(&stored(&timeout)));
    // A transient autoloaded has its timeout ignored, and a site transient
    // of WordPress's update checks has none.
    let ignored = match site {
        true => NO_TIMEOUT.contains(&name),
        false => autoload.is_some_and(|autoload| AUTOLOADED.contains(&autoload.as_str())),
    };
    (ignored || !past).then(|| value.map_or(Value::Bool(false), |raw| stored(&raw)))
}

/// [`unexpired`], `false` for a transient past its timeout, which stays in
/// place. Read by [`peek_transient`] and [`peek_transient_in`].
fn peeked(asked: (&str, bool), pair: OptionPair) -> Value {
    unexpired(asked, pair).unwrap_or(Value::Bool(false))
}

/// [`peeked`] over the options `write` reads: a read that writes nothing.
pub async fn peek_transient(write: &mut Write<'_>, name: &str, site: bool) -> Result<Value, Error> {
    let (option, timeout) = transient_options(name, site);
    let pair = write.option_pair(&option, &timeout).await?;
    Ok(peeked((name, site), pair))
}

/// [`peeked`] over the options a read session reads.
pub async fn peek_transient_in(db: &Db, name: &str, site: bool) -> Result<Value, Error> {
    let (option, timeout) = transient_options(name, site);
    let pair = db.option_pair(&option, &timeout).await?;
    Ok(peeked((name, site), pair))
}

/// `get_transient( $name )` or `get_site_transient( $name )` over the options
/// a read session reads; `None` for one past its timeout, which only a
/// writer's [`Read::transient`] deletes.
pub async fn unexpired_transient_in(
    db: &Db,
    name: &str,
    site: bool,
) -> Result<Option<Value>, Error> {
    let (option, timeout) = transient_options(name, site);
    let pair = db.option_pair(&option, &timeout).await?;
    Ok(unexpired((name, site), pair))
}

impl Read<'_, '_> {
    /// Both forms of transient expire on a read. Only a writer can remove the rows.
    pub async fn transient(&mut self, name: &str, site: bool) -> Result<Value, Error> {
        let (option, timeout) = transient_options(name, site);
        let permanent = if site {
            NO_TIMEOUT.contains(&name)
        } else {
            let autoload = match self {
                Self::Shadow(db) => db.option_autoload(&option).await?,
                Self::Action(write) => write.option_autoload(&option).await?,
            };
            autoload.is_some_and(|flag| AUTOLOADED.contains(&flag.as_str()))
        };
        if !permanent && lapsed(&self.get_option(&timeout).await?) {
            if let Self::Action(write) = self {
                delete_option(write, &option).await?;
                delete_option(write, &timeout).await?;
            }
            return Ok(Value::Bool(false));
        }
        Ok(self.get_option(&option).await?)
    }
}

/// `set_site_transient( $name, $value, $expiration )` on a single site
/// without an object cache: the `_site_transient_` option, and a
/// `_site_transient_timeout_` one when it expires, neither autoloaded.
pub async fn set_site_transient(
    write: &mut Write<'_>,
    name: &str,
    value: &Value,
    expiration: i64,
) -> Result<bool, Error> {
    let (option, timeout) = transient_options(name, true);
    let expires = Value::Int(now() + expiration);
    let off = Some(Autoload::Off);
    let result = if get_option(write, &option).await? == Value::Bool(false) {
        if expiration != 0 {
            add_option(write, &timeout, &expires, off).await?;
        }
        add_option(write, &option, value, off).await?
    } else {
        if expiration != 0 {
            update_option(write, &timeout, &expires, off).await?;
        }
        update_option(write, &option, value, off).await?
    };
    if result {
        transient_set(write, ("set_site_transient", name), value, expiration);
    }
    Ok(result)
}

/// What `get_site_transient( $name )` writes for a transient whose timeout
/// has passed: both options deleted.
pub async fn expire_site_transient(write: &mut Write<'_>, name: &str) -> Result<(), Error> {
    let (option, timeout) = transient_options(name, true);
    delete_option(write, &option).await?;
    delete_option(write, &timeout).await?;
    Ok(())
}

#[cfg(test)]
mod tests;
