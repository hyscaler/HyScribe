// SPDX-License-Identifier: AGPL-3.0-or-later

//! `add_post_type_support()` and `remove_post_type_support()` of an
//! extension's own post type (SDK 0.10): the features of the `supports`
//! argument it registered the type with, changed as PHP's global of features
//! changes. The consumers read the argument as `WP_Post_Type::add_supports()`
//! does, so a change is written back as an argument they read the same.

use hyscribe_phpser::{Key, Value, lookup};

use crate::calls::SdkError;

/// A feature and what it was given: `true`, or its arguments.
type Feature = (Vec<u8>, Value);

/// What a call does to a feature.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Change {
    Add,
    Remove,
}

/// The longest name of a feature, in characters.
pub(crate) const MOST: usize = 40;

/// Sets `name` as `$_wp_post_type_features[ $type ][ $name ] = $given`.
fn put(features: &mut Vec<Feature>, name: Vec<u8>, given: Value) {
    match features.iter_mut().find(|(kept, _)| *kept == name) {
        Some(kept) => kept.1 = given,
        None => features.push((name, given)),
    }
}

fn has(features: &[Feature], name: &[u8]) -> bool {
    features.iter().any(|(kept, _)| kept == name)
}

/// The features `args` leave a type with: its `supports`, which only `false`
/// empties, or `title`, `editor` and `autosave` for none; `editor` implies
/// `autosave`.
fn features(args: &[(Key, Value)]) -> Vec<Feature> {
    let mut features = Vec::new();
    match lookup(args, "supports") {
        Some(Value::Bool(false)) => return features,
        Some(Value::Array(entries)) if !entries.is_empty() => {
            for (key, given) in entries {
                match given {
                    Value::Array(_) => put(&mut features, key.to_php_string(), given.clone()),
                    given => put(&mut features, given.to_php_string(), Value::Bool(true)),
                }
            }
        }
        Some(given) if !given.is_empty() => return features,
        _ => {
            for name in ["title", "editor", "autosave"] {
                put(&mut features, name.into(), Value::Bool(true));
            }
        }
    }
    if has(&features, b"editor") && !has(&features, b"autosave") {
        put(&mut features, b"autosave".to_vec(), Value::Bool(true));
    }
    features
}

/// `args` of a post type with `feature` added or removed. A change the
/// argument cannot hold is refused: `editor` implies `autosave` wherever
/// it is read, so `editor` is added only where `autosave` is supported,
/// and `autosave` removed only where `editor` is not.
pub(crate) fn changed(args: &Value, feature: &str, change: Change) -> Result<Value, SdkError> {
    let mut entries = args.as_array().unwrap_or_default().to_vec();
    let mut kept = features(&entries);
    let name = feature.as_bytes().to_vec();
    match change {
        Change::Add if name == b"editor" && !has(&kept, b"autosave") => {
            return Err(SdkError::Invalid(
                "editor is added only to a type that supports autosave".into(),
            ));
        }
        Change::Add => put(&mut kept, name, Value::Bool(true)),
        Change::Remove if name == b"autosave" && has(&kept, b"editor") => {
            return Err(SdkError::Invalid(
                "autosave is removed only from a type that does not support editor".into(),
            ));
        }
        Change::Remove => kept.retain(|(held, _)| *held != name),
    }
    written(&mut entries, kept);
    Ok(Value::Array(entries))
}

/// `later` with the features `earlier` left the type with and its own: the
/// features are the type's name's, which registering it again keeps.
pub(crate) fn united(earlier: &Value, later: &Value) -> Value {
    let mut kept = features(earlier.as_array().unwrap_or_default());
    let mut entries = later.as_array().unwrap_or_default().to_vec();
    let own = features(&entries);
    for (name, given) in &own {
        put(&mut kept, name.clone(), given.clone());
    }
    if kept == own {
        return later.clone();
    }
    written(&mut entries, kept);
    Value::Array(entries)
}

/// Sets the `supports` argument of `entries` to `kept`.
fn written(entries: &mut Vec<(Key, Value)>, kept: Vec<Feature>) {
    let supports = if kept.is_empty() {
        Value::Bool(false)
    } else {
        let listed = (0_i64..).zip(kept).map(|(at, (name, given))| match given {
            Value::Array(_) => (Key::String(name), given),
            _ => (Key::Int(at), Value::String(name)),
        });
        Value::Array(listed.collect())
    };
    let key = Key::String(b"supports".to_vec());
    match entries.iter_mut().find(|(held, _)| *held == key) {
        Some(held) => held.1 = supports,
        None => entries.push((key, supports)),
    }
}

#[cfg(test)]
mod tests;
