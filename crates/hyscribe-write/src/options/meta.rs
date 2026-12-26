// SPDX-License-Identifier: AGPL-3.0-or-later

//! The meta functions of every meta type: `add_metadata()`,
//! `update_metadata()` and `delete_metadata()`. As in PHP, keys and values
//! arrive slashed and are unslashed here, but a previous value is not.
//! `sanitize_meta()` and the `*_metadata` filters are not ported.

use hyscribe_db::{DbError, Meta, Write};
use hyscribe_phpser::{Key, Value, is_empty_string, stripslashes};

use super::{maybe_serialize, stored, stored_bytes};
use crate::actions::{do_action, fired};

/// `"{$done}_{$meta_type}_meta"`, as the meta functions name their actions.
fn hook(done: &str, meta: Meta) -> String {
    let kind = match meta {
        Meta::Post => "post",
        Meta::User => "user",
        Meta::Term => "term",
        Meta::Comment => "comment",
    };
    format!("{done}_{kind}_meta")
}

/// `do_action( $hook, $meta_id, $object_id, $meta_key, $_meta_value )`.
fn meta_action(
    write: &mut Write<'_>,
    hook: &str,
    ids: Value,
    (object, key): (u64, &str),
    value: Value,
) {
    let args = vec![
        ids,
        Value::Int(object.cast_signed()),
        Value::String(key.as_bytes().to_vec()),
        value,
    ];
    do_action(write, hook, args);
}

/// IDs as `$wpdb->get_col()` gives them: strings.
fn id_strings(ids: &[u64]) -> Value {
    let ids = ids
        .iter()
        .zip(0..)
        .map(|(id, n)| (Key::Int(n), Value::String(id.to_string().into_bytes())));
    Value::Array(ids.collect())
}

/// `wp_unslash()`: `stripslashes()` on every string, in arrays and in an
/// object's public properties too.
pub fn unslash(value: &Value) -> Value {
    let entries = |entries: &[(Key, Value)]| {
        let entries = entries.iter().map(|(key, value)| {
            let private = matches!(key, Key::String(name) if name.first() == Some(&0));
            (
                key.clone(),
                if private {
                    value.clone()
                } else {
                    unslash(value)
                },
            )
        });
        entries.collect()
    };
    match value {
        Value::String(text) => Value::String(stripslashes(text)),
        Value::Array(items) => Value::Array(entries(items)),
        Value::Object { class, properties } => Value::Object {
            class: class.clone(),
            properties: entries(properties),
        },
        _ => value.clone(),
    }
}

fn unslash_key(key: &str) -> String {
    String::from_utf8_lossy(&stripslashes(key.as_bytes())).into_owned()
}

/// A meta value as `wpdb` stores it after `maybe_serialize()`: `None`, a
/// NULL, for PHP's `null`.
fn stored_value(value: &Value) -> Option<Vec<u8>> {
    match maybe_serialize(value) {
        Value::Null => None,
        value => Some(value.to_php_string()),
    }
}

/// `get_metadata_raw( $type, $object, $key )`: every value of `key`, in ID
/// order, unserialized. Keys match exactly, as in PHP's meta cache.
pub async fn get_metadata(
    write: &mut Write<'_>,
    meta: Meta,
    object: u64,
    key: &str,
) -> Result<Vec<Value>, DbError> {
    crate::Read::Action(write)
        .get_metadata(meta, object, key)
        .await
}

impl crate::Read<'_, '_> {
    /// All values of the exact key in row order, as in the PHP meta cache.
    pub async fn get_metadata(
        &mut self,
        meta: Meta,
        object: u64,
        key: &str,
    ) -> Result<Vec<Value>, DbError> {
        let values: Vec<Option<Vec<u8>>> = match self {
            Self::Shadow(db) => db.meta_values(meta, object, key).await?,
            Self::Action(write) => {
                let rows = write.object_meta(meta, object).await?.into_iter();
                let rows = rows.filter(|(name, _)| name == key.as_bytes());
                rows.map(|(_, value)| value).collect()
            }
        };
        let values = values.into_iter();
        Ok(values
            .map(|value| value.map_or(Value::Null, |raw| stored(&raw)))
            .collect())
    }
}

/// `add_metadata( $type, $object, $key, $value, $unique )`: the new row's
/// ID, or `None` where PHP returns false (no key or object, or a unique
/// key the object has).
pub async fn add_metadata(
    write: &mut Write<'_>,
    meta: Meta,
    object: u64,
    key: &str,
    value: &Value,
    unique: bool,
) -> Result<Option<u64>, DbError> {
    if is_empty_string(key.as_bytes()) || object == 0 {
        return Ok(None);
    }
    let key = unslash_key(key);
    if unique && !write.meta_ids(meta, object, &key).await?.is_empty() {
        return Ok(None);
    }
    let unslashed = unslash(value);
    let value = stored_value(&unslashed);
    let id = write.add_meta(meta, object, &key, value.as_deref()).await?;
    let added = hook("added", meta);
    if fired(&added) {
        let id = Value::Int(id.cast_signed());
        meta_action(write, &added, id, (object, &key), unslashed);
    }
    Ok(Some(id))
}

/// `update_metadata( $type, $object, $key, $value, $previous )`: the rows
/// of `key` (those holding `previous` unless it is empty) take `value`, or
/// it is added when the object has no such row. Nothing is written when
/// the only row holds `value` already. True when a row was added or
/// changed, as PHP's count of changed rows says.
pub async fn update_metadata(
    write: &mut Write<'_>,
    meta: Meta,
    object: u64,
    key: &str,
    value: &Value,
    previous: &Value,
) -> Result<bool, DbError> {
    if is_empty_string(key.as_bytes()) || object == 0 {
        return Ok(false);
    }
    let name = unslash_key(key);
    let new = unslash(value);
    let old = get_metadata(write, meta, object, &name).await?;
    if previous.is_empty() && old.as_slice() == [new.clone()] {
        return Ok(false);
    }
    if write.meta_ids(meta, object, &name).await?.is_empty() {
        let added = add_metadata(write, meta, object, key, value, false).await?;
        return Ok(added.is_some());
    }
    let updated = hook("updated", meta);
    let unslashed = new;
    let new = stored_value(&unslashed);
    if previous.is_empty() {
        let ids = match fired(&updated) {
            true => write.meta_ids(meta, object, &name).await?,
            false => Vec::new(),
        };
        write
            .update_meta(meta, object, &name, new.as_deref())
            .await?;
        updated_each(write, (&updated, &ids), (object, &name), &unslashed);
        return Ok(old.iter().any(|old| stored_value(old) != new));
    }
    let previous = stored_bytes(previous);
    let ids = match fired(&updated) {
        true => {
            write
                .meta_ids_valued(meta, (object, &name), &previous)
                .await?
        }
        false => Vec::new(),
    };
    let matched = write
        .update_meta_from(meta, (object, &name), &previous, new.as_deref())
        .await?;
    updated_each(write, (&updated, &ids), (object, &name), &unslashed);
    Ok(matched > 0 && Some(previous) != new)
}

/// `updated_{$meta_type}_meta` of each row an update found, its ID a string.
fn updated_each(
    write: &mut Write<'_>,
    (hook, ids): (&str, &[u64]),
    (object, key): (u64, &str),
    value: &Value,
) {
    for id in ids {
        let id = Value::String(id.to_string().into_bytes());
        meta_action(write, hook, id, (object, key), value.clone());
    }
}

/// Every meta row of `object`, deleted by ID as `wp_delete_post()` and the
/// other functions deleting an object delete its meta.
pub(crate) async fn delete_object_meta(
    write: &mut Write<'_>,
    meta: Meta,
    object: u64,
) -> Result<(), DbError> {
    let ids = write.object_meta_ids(meta, object).await?;
    let deleted = hook("deleted", meta);
    if !fired(&deleted) {
        write.delete_meta(meta, &ids).await?;
        return Ok(());
    }
    for id in ids {
        delete_metadata_by_mid(write, meta, id).await?;
    }
    Ok(())
}

/// `delete_metadata_by_mid( $type, $id )`: whether the row was there. Its
/// action is given the ID as an integer.
pub async fn delete_metadata_by_mid(
    write: &mut Write<'_>,
    meta: Meta,
    id: u64,
) -> Result<bool, DbError> {
    let Some((object, key, value)) = write.meta_row(meta, id).await? else {
        return Ok(false);
    };
    write.delete_meta(meta, &[id]).await?;
    let ids = Value::Array(vec![(Key::Int(0), Value::Int(id.cast_signed()))]);
    let key = String::from_utf8_lossy(&key).into_owned();
    let value = value.map_or(Value::Null, |raw| stored(&raw));
    meta_action(write, &hook("deleted", meta), ids, (object, &key), value);
    Ok(true)
}

/// `update_metadata_by_mid( $type, $id, $value, $key )` of a row there is,
/// of `object`: neither is unslashed, as PHP's callers do it before.
pub async fn update_metadata_by_mid(
    write: &mut Write<'_>,
    meta: Meta,
    (id, object): (u64, u64),
    key: &str,
    value: Value,
) -> Result<(), DbError> {
    let stored = stored_value(&value);
    write.set_meta_row(meta, id, key, stored.as_deref()).await?;
    let done = Value::Int(id.cast_signed());
    meta_action(write, &hook("updated", meta), done, (object, key), value);
    Ok(())
}

/// `delete_metadata( $type, $object, $key, $value, $delete_all )`: the rows
/// of `key` of `object`, or of every object with `delete_all`, those
/// holding `value` unless it is `''`, `null` or `false`.
pub async fn delete_metadata(
    write: &mut Write<'_>,
    meta: Meta,
    object: u64,
    key: &str,
    value: &Value,
    delete_all: bool,
) -> Result<bool, DbError> {
    if is_empty_string(key.as_bytes()) || object == 0 && !delete_all {
        return Ok(false);
    }
    let key = unslash_key(key);
    let unslashed = unslash(value);
    let value = maybe_serialize(&unslashed);
    let any =
        matches!(value, Value::Null | Value::Bool(false)) || value == Value::String(Vec::new());
    let value = value.to_php_string();
    let ids = match (delete_all, any) {
        (true, true) => write.meta_ids_of_key(meta, &key).await?,
        (true, false) => write.meta_ids_of_key_valued(meta, &key, &value).await?,
        (false, true) => write.meta_ids(meta, object, &key).await?,
        (false, false) => write.meta_ids_valued(meta, (object, &key), &value).await?,
    };
    if ids.is_empty() {
        return Ok(false);
    }
    write.delete_meta(meta, &ids).await?;
    let deleted = hook("deleted", meta);
    if fired(&deleted) {
        meta_action(write, &deleted, id_strings(&ids), (object, &key), unslashed);
    }
    Ok(true)
}
