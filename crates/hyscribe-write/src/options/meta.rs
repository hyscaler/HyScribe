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
    (object, key): (Value, &str),
    value: Value,
) {
    let args = vec![ids, object, Value::String(key.as_bytes().to_vec()), value];
    do_action(write, hook, args);
}

/// An object's ID as the actions of `add_metadata()` and its kin are given
/// it: an integer.
fn int(id: u64) -> Value {
    Value::Int(id.cast_signed())
}

/// `{$done}_{$meta_type}_meta` of each row `ids`, and for a post the older
/// `{$done}_postmeta` after it, whose value is the serialized one
/// (`values`). Nothing is built while no extension is on either.
fn each_row(
    write: &mut Write<'_>,
    (done, meta): (&str, Meta),
    ids: &[Value],
    (object, key): (&Value, &str),
    values: (&Value, &Value),
) {
    let hook = hook(done, meta);
    let old = matches!(meta, Meta::Post).then(|| format!("{done}_postmeta"));
    if !fired(&hook) && !old.as_deref().is_some_and(fired) {
        return;
    }
    for id in ids {
        let id = id.clone();
        let args = (object.clone(), key);
        meta_action(write, &hook, id.clone(), args.clone(), values.0.clone());
        if let Some(old) = &old {
            meta_action(write, old, id, args, values.1.clone());
        }
    }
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
    let adding = hook("add", meta);
    if fired(&adding) {
        let args = vec![
            int(object),
            Value::String(key.as_bytes().to_vec()),
            unslashed.clone(),
        ];
        do_action(write, &adding, args);
    }
    let id = write.add_meta(meta, object, &key, value.as_deref()).await?;
    let added = hook("added", meta);
    if fired(&added) {
        meta_action(write, &added, int(id), (int(object), &key), unslashed);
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
    let ids = write.meta_ids(meta, object, &name).await?;
    if ids.is_empty() {
        let added = add_metadata(write, meta, object, key, value, false).await?;
        return Ok(added.is_some());
    }
    let unslashed = new;
    let kept = maybe_serialize(&unslashed);
    let new = stored_value(&unslashed);
    let object_id = int(object);
    let rows = (&object_id, name.as_str());
    let row_ids: Vec<Value> = ids
        .iter()
        .map(|id| Value::String(id.to_string().into_bytes()))
        .collect();
    each_row(write, ("update", meta), &row_ids, rows, (&unslashed, &kept));
    let changed = if previous.is_empty() {
        write
            .update_meta(meta, object, &name, new.as_deref())
            .await?;
        old.iter().any(|old| stored_value(old) != new)
    } else {
        let previous = stored_bytes(previous);
        let matched = write
            .update_meta_from(meta, (object, &name), &previous, new.as_deref())
            .await?;
        matched > 0 && Some(previous) != new
    };
    if changed {
        each_row(
            write,
            ("updated", meta),
            &row_ids,
            rows,
            (&unslashed, &kept),
        );
    }
    Ok(changed)
}

/// The name of a row's older action in `delete_metadata_by_mid()` and
/// `deleted_...`: `{$done}_postmeta` or `{$done}_commentmeta`, for those
/// two types alone.
fn mid_old(done: &str, meta: Meta) -> Option<String> {
    match meta {
        Meta::Post => Some(format!("{done}_postmeta")),
        Meta::Comment => Some(format!("{done}_commentmeta")),
        _ => None,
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
    let watched = ["delete", "deleted"]
        .into_iter()
        .any(|done| fired(&hook(done, meta)) || mid_old(done, meta).as_deref().is_some_and(fired));
    if !watched {
        write.delete_meta(meta, &ids).await?;
        return Ok(());
    }
    for id in ids {
        delete_metadata_by_mid(write, meta, id).await?;
    }
    Ok(())
}

/// `delete_metadata_by_mid( $type, $id )`: whether the row was there. Its
/// actions are given the ID as an integer.
pub async fn delete_metadata_by_mid(
    write: &mut Write<'_>,
    meta: Meta,
    id: u64,
) -> Result<bool, DbError> {
    let Some((object, key, value)) = write.meta_row(meta, id).await? else {
        return Ok(false);
    };
    let ids = Value::Array(vec![(Key::Int(0), int(id))]);
    let key = String::from_utf8_lossy(&key).into_owned();
    let value = value.map_or(Value::Null, |raw| stored(&raw));
    let done = |write: &mut Write<'_>, done: &str| {
        meta_action(
            write,
            &hook(done, meta),
            ids.clone(),
            (int(object), &key),
            value.clone(),
        );
        if let Some(old) = mid_old(done, meta) {
            do_action(write, &old, vec![int(id)]);
        }
    };
    done(write, "delete");
    write.delete_meta(meta, &[id]).await?;
    done(write, "deleted");
    Ok(true)
}

/// `update_metadata_by_mid( $type, $id, $value, $key )`: whether a row
/// there is changed to `key` and `value`, neither unslashed, as PHP's
/// callers do it before. The row's object is the one it belongs to.
pub async fn update_metadata_by_mid(
    write: &mut Write<'_>,
    meta: Meta,
    id: u64,
    key: &str,
    value: Value,
) -> Result<bool, DbError> {
    let Some((object, original, was)) = write.meta_row(meta, id).await? else {
        return Ok(false);
    };
    let kept = maybe_serialize(&value);
    let stored = stored_value(&value);
    // `update_metadata_by_mid()` is handed the object's ID as the row gives it.
    let object_id = Value::String(object.to_string().into_bytes());
    let rows = (&object_id, key);
    let row_ids = [int(id)];
    each_row(write, ("update", meta), &row_ids, rows, (&value, &kept));
    write.set_meta_row(meta, id, key, stored.as_deref()).await?;
    let changed = original != key.as_bytes() || was != stored;
    if changed {
        each_row(write, ("updated", meta), &row_ids, rows, (&value, &kept));
    }
    Ok(changed)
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
    let rows = id_strings(&ids);
    let both = |write: &mut Write<'_>, done: &str| {
        let hook = hook(done, meta);
        if fired(&hook) {
            let args = (int(object), key.as_str());
            meta_action(write, &hook, rows.clone(), args, unslashed.clone());
        }
        let old = matches!(meta, Meta::Post).then(|| format!("{done}_postmeta"));
        if let Some(old) = old.filter(|old| fired(old)) {
            do_action(write, &old, vec![rows.clone()]);
        }
    };
    both(write, "delete");
    write.delete_meta(meta, &ids).await?;
    both(write, "deleted");
    Ok(true)
}
