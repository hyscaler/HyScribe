// SPDX-License-Identifier: AGPL-3.0-or-later

//! `WP_Roles`: the site's roles in `{prefix}user_roles`, as `get_role()`
//! reads them and `add_role()`, `remove_role()`, `WP_Role::add_cap()` and
//! `WP_Role::remove_cap()` write them.

use hyscribe_db::Write;
use hyscribe_phpser::{Key, Value, is_empty_string, isset};

use crate::options::{get_option, update_option};
use crate::{Error, Read};

/// A role's capabilities, each granted or denied, in their stored order.
pub type Caps = Vec<(String, bool)>;

/// The roles as stored, and the option holding them.
async fn load(mut read: Read<'_, '_>) -> Result<(String, Vec<(Key, Value)>), Error> {
    let option = format!("{}user_roles", read.prefix());
    let roles = match read.get_option(&option).await? {
        Value::Array(roles) => roles,
        _ => Vec::new(),
    };
    Ok((option, roles))
}

fn key(name: &str) -> Key {
    Key::from_php_string(name.as_bytes().to_vec())
}

/// `isset( $roles[ $role ] )`'s entry.
fn find<'a>(roles: &'a mut [(Key, Value)], role: &str) -> Option<&'a mut Value> {
    let role = key(role);
    let found = roles
        .iter_mut()
        .find(|(name, value)| *name == role && isset(Some(value)));
    found.map(|(_, value)| value)
}

/// `$entries[ $name ] = $value`: in place, or added at the end.
fn set(entries: &mut Vec<(Key, Value)>, name: Key, value: Value) {
    match entries.iter_mut().find(|(held, _)| *held == name) {
        Some((_, held)) => *held = value,
        None => entries.push((name, value)),
    }
}

/// A role's `capabilities`, made an empty array when it is not one, as
/// PHP's assignment makes a missing one; none for a role not an array.
fn capabilities(role: &mut Value) -> Option<&mut Vec<(Key, Value)>> {
    let Value::Array(fields) = role else {
        return None;
    };
    let caps = key("capabilities");
    if !matches!(
        fields.iter().find(|(name, _)| *name == caps),
        Some((_, Value::Array(_)))
    ) {
        set(fields, caps.clone(), Value::Array(Vec::new()));
    }
    fields.iter_mut().find_map(|(name, value)| match value {
        Value::Array(held) if *name == caps => Some(held),
        _ => None,
    })
}

impl Read<'_, '_> {
    /// `get_role( $role )->capabilities`: none for no such role.
    pub async fn role(self, role: &str) -> Result<Option<Caps>, Error> {
        let (_, mut roles) = load(self).await?;
        let caps = find(&mut roles, role).map(|found| {
            let caps = found.get_str("capabilities").and_then(Value::as_array);
            let caps = caps.unwrap_or_default().iter();
            caps.map(|(cap, grant)| {
                let cap = String::from_utf8_lossy(&cap.to_php_string()).into_owned();
                (cap, !grant.is_empty())
            })
            .collect()
        });
        Ok(caps)
    }
}

/// `get_editable_roles()` without capabilities: each role's slug and display
/// name as stored in `{prefix}user_roles`, in the site's order. Entries
/// without a string `name` are left out.
pub async fn editable_roles(write: &mut Write<'_>) -> Result<Vec<(String, String)>, Error> {
    let (_, roles) = load(Read::Action(write)).await?;
    let listed = roles.into_iter().filter_map(|(slug, entry)| {
        let name = entry.get_str("name")?.as_bytes()?;
        let slug = String::from_utf8_lossy(&slug.to_php_string()).into_owned();
        let name = String::from_utf8_lossy(name).into_owned();
        Some((slug, name))
    });
    Ok(listed.collect())
}

/// `add_role( $role, $display_name, $capabilities )`: false, writing
/// nothing, for an empty name or a role that exists.
pub async fn add_role(
    write: &mut Write<'_>,
    role: &str,
    display_name: &str,
    caps: &[(String, bool)],
) -> Result<bool, Error> {
    let (option, mut roles) = load(Read::Action(write)).await?;
    if is_empty_string(role.as_bytes()) || find(&mut roles, role).is_some() {
        return Ok(false);
    }
    let mut granted = Vec::new();
    for (cap, grant) in caps {
        set(&mut granted, key(cap), Value::Bool(*grant));
    }
    let name = Value::String(display_name.as_bytes().to_vec());
    let entry = vec![
        (key("name"), name),
        (key("capabilities"), Value::Array(granted)),
    ];
    set(&mut roles, key(role), Value::Array(entry));
    update_option(write, &option, &Value::Array(roles), None).await?;
    Ok(true)
}

/// Whether each capability of `names` is one of `only`, when given.
fn within<'a>(mut names: impl Iterator<Item = &'a Key>, only: Option<&[String]>) -> bool {
    only.is_none_or(|only| names.all(|name| only.iter().any(|cap| key(cap) == *name)))
}

/// `add_role( $role, $display_name, get_role( $from )->capabilities )`: the
/// capabilities copied as stored; false, writing nothing, for an empty
/// name, a role that exists, no role `from`, or one holding a capability
/// not among `only` when it is given.
pub async fn add_role_from(
    write: &mut Write<'_>,
    role: &str,
    display_name: &str,
    from: &str,
    only: Option<&[String]>,
) -> Result<bool, Error> {
    let (option, mut roles) = load(Read::Action(write)).await?;
    let Some(copied) = find(&mut roles, from)
        .and_then(capabilities)
        .map(|caps| caps.clone())
    else {
        return Ok(false);
    };
    if !within(copied.iter().map(|(cap, _)| cap), only) {
        return Ok(false);
    }
    if is_empty_string(role.as_bytes()) || find(&mut roles, role).is_some() {
        return Ok(false);
    }
    let name = Value::String(display_name.as_bytes().to_vec());
    let entry = vec![
        (key("name"), name),
        (key("capabilities"), Value::Array(copied)),
    ];
    set(&mut roles, key(role), Value::Array(entry));
    update_option(write, &option, &Value::Array(roles), None).await?;
    Ok(true)
}

/// `$role->add_cap( $cap, $from->capabilities[ $cap ] )` for each
/// capability `role` holds that `from` holds too, as a plugin brings its
/// role in line with another; false, writing nothing, for either missing or
/// a capability it would change not among `only` when it is given.
pub async fn sync_role(
    write: &mut Write<'_>,
    role: &str,
    from: &str,
    only: Option<&[String]>,
) -> Result<bool, Error> {
    let (option, mut roles) = load(Read::Action(write)).await?;
    let Some(source) = find(&mut roles, from)
        .and_then(capabilities)
        .map(|caps| caps.clone())
    else {
        return Ok(false);
    };
    let Some(caps) = find(&mut roles, role).and_then(capabilities) else {
        return Ok(false);
    };
    let changed = caps.iter().filter(|(cap, grant)| {
        let value = source.iter().find(|(held, _)| held == cap);
        value.is_some_and(|(_, value)| value != grant)
    });
    if !within(changed.map(|(cap, _)| cap), only) {
        return Ok(false);
    }
    for (cap, grant) in caps.iter_mut() {
        if let Some((_, value)) = source.iter().find(|(held, _)| held == cap) {
            *grant = value.clone();
        }
    }
    update_option(write, &option, &Value::Array(roles), None).await?;
    Ok(true)
}

/// `remove_role( $role )`: the role gone, and `default_role` back to
/// `subscriber` when it named it; false for no such role.
pub async fn remove_role(write: &mut Write<'_>, role: &str) -> Result<bool, Error> {
    let (option, mut roles) = load(Read::Action(write)).await?;
    let name = key(role);
    let before = roles.len();
    roles.retain(|(held, _)| *held != name);
    if roles.len() == before {
        return Ok(false);
    }
    update_option(write, &option, &Value::Array(roles), None).await?;
    if get_option(write, "default_role").await?.as_bytes() == Some(role.as_bytes()) {
        let subscriber = Value::String(b"subscriber".to_vec());
        update_option(write, "default_role", &subscriber, None).await?;
    }
    Ok(true)
}

/// `WP_Role::add_cap( $cap, $grant )`, or `remove_cap( $cap )` without a
/// grant: false, writing nothing, for no such role.
pub async fn set_cap(
    write: &mut Write<'_>,
    role: &str,
    cap: &str,
    grant: Option<bool>,
) -> Result<bool, Error> {
    let (option, mut roles) = load(Read::Action(write)).await?;
    let Some(caps) = find(&mut roles, role).and_then(capabilities) else {
        return Ok(false);
    };
    match grant {
        Some(grant) => set(caps, key(cap), Value::Bool(grant)),
        None => caps.retain(|(held, _)| *held != key(cap)),
    }
    update_option(write, &option, &Value::Array(roles), None).await?;
    Ok(true)
}

#[cfg(test)]
mod tests;
