// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_ajax_image_editor()` past its checks: `wp_restore_image()`, which
//! puts back the original file and sizes an edit kept in
//! `_wp_attachment_backup_sizes`. Its rows are written as one action; the
//! panel it answers with is printed once they are committed.

use hyscribe_admin::actions::Asked;
use hyscribe_db::{Meta, Write};
use hyscribe_phpser::{Key, Value};
use hyscribe_write::Error;
use hyscribe_write::options::{get_metadata, update_metadata};

use super::{Acting, Ajax, Saving, Stop};

/// What `wp_restore_image()` answers: `$msg->msg` or `$msg->error`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::admin) enum Message {
    /// `$msg->msg`.
    Msg(&'static str),
    /// `$msg->error`.
    Error(&'static str),
}

/// The core sizes `get_intermediate_image_sizes()` names, and the two
/// WordPress adds.
const CORE_SIZES: [&str; 6] = [
    "thumbnail",
    "medium",
    "medium_large",
    "large",
    "1536x1536",
    "2048x2048",
];

fn key(name: &str) -> Key {
    Key::String(name.as_bytes().to_vec())
}

fn text(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

/// `$array[ $name ]` where it is set: `isset()`, which a null is not.
fn isset<'a>(entries: &'a [(Key, Value)], name: &str) -> Option<&'a Value> {
    let name = key(name);
    let found = entries.iter().find(|(entry, _)| *entry == name);
    found
        .map(|(_, value)| value)
        .filter(|value| !matches!(value, Value::Null))
}

/// `$array[ $name ] = $value`: in place, or at the end.
fn set(entries: &mut Vec<(Key, Value)>, name: &str, value: Value) {
    let name = key(name);
    match entries.iter_mut().find(|(entry, _)| *entry == name) {
        Some((_, slot)) => *slot = value,
        None => entries.push((name, value)),
    }
}

/// `get_post_meta( $id, $name, true )` as an array: none for any other value.
async fn stored(
    write: &mut Write<'_>,
    id: u64,
    name: &str,
) -> Result<Option<Vec<(Key, Value)>>, Error> {
    let values = get_metadata(write, Meta::Post, id, name).await?;
    Ok(match values.into_iter().next() {
        Some(Value::Array(entries)) => Some(entries),
        _ => None,
    })
}

/// `update_post_meta( $id, $name, $value )`: whether a row changed.
async fn updated(write: &mut Write<'_>, id: u64, name: &str, value: Value) -> Result<bool, Error> {
    let any = Value::String(Vec::new());
    Ok(update_metadata(write, Meta::Post, id, name, &value, &any).await?)
}

/// `time() . rand( 100, 999 )`.
fn suffix(now: i64) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.subsec_nanos());
    format!("{now}{}", nanos % 900 + 100)
}

/// `wp_restore_image( $id )`: the message, the rows written.
async fn restore(
    write: &mut Write<'_>,
    id: u64,
    now: i64,
    extra: &[String],
) -> Result<Message, Error> {
    let meta = stored(write, id, "_wp_attachment_metadata").await?;
    let file = get_metadata(write, Meta::Post, id, "_wp_attached_file").await?;
    let backup = stored(write, id, "_wp_attachment_backup_sizes").await?;
    let (Some(mut meta), Some(mut backup)) = (meta, backup) else {
        return Ok(Message::Error("Cannot load image metadata."));
    };
    let file = match file.first() {
        Some(Value::String(file)) => String::from_utf8(file.clone()).ok(),
        _ => None,
    };
    // A file outside the uploads folder, or none, is not ported.
    let file = file
        .filter(|file| !file.is_empty() && !file.starts_with('/') && !file.contains(":\\"))
        .ok_or(Error::Unported("an attachment's file outside the uploads"))?;
    let old_backup = backup.clone();
    if isset(&meta, "sizes").is_none() {
        set(&mut meta, "sizes", Value::Array(Vec::new()));
    }
    let Some(Value::Array(mut sizes)) = isset(&meta, "sizes").cloned() else {
        return Err(Error::Unported("sizes that are no list"));
    };
    let (dir, basename) = file.rsplit_once('/').unwrap_or(("", file.as_str()));
    let suffix = suffix(now);
    let mut restored = false;
    let original = isset(&backup, "full-orig").cloned();
    if let Some(Value::Array(data)) = original {
        let name = isset(&data, "file").map(Value::to_php_string);
        let name = name.and_then(|name| String::from_utf8(name).ok());
        let name = name.ok_or(Error::Unported("an original without a file"))?;
        if basename != name {
            let side = |side| isset(&meta, side).cloned();
            if let (Some(width), Some(height)) = (side("width"), side("height")) {
                let filesize = isset(&meta, "filesize").cloned().unwrap_or(Value::Null);
                let kept = vec![
                    (key("width"), width),
                    (key("height"), height),
                    (key("filesize"), filesize),
                    (key("file"), text(basename)),
                ];
                set(&mut backup, &format!("full-{suffix}"), Value::Array(kept));
            }
        }
        let path = match dir.is_empty() {
            true => name.clone(),
            false => format!("{dir}/{name}"),
        };
        if name.starts_with('/') {
            return Err(Error::Unported("an original outside the uploads"));
        }
        restored = updated(write, id, "_wp_attached_file", text(&path)).await?;
        set(&mut meta, "file", text(&path));
        for side in ["width", "height"] {
            set(
                &mut meta,
                side,
                isset(&data, side).cloned().unwrap_or(Value::Null),
            );
        }
        if let Some(filesize) = isset(&data, "filesize") {
            set(&mut meta, "filesize", filesize.clone());
        }
    }
    let names = CORE_SIZES.iter().map(|name| (*name).to_string());
    for name in names.chain(extra.iter().cloned()) {
        let orig = isset(&backup, &format!("{name}-orig")).cloned();
        let Some(orig) = orig else {
            sizes.retain(|(size, _)| *size != key(&name));
            continue;
        };
        let Value::Array(data) = &orig else {
            return Err(Error::Unported("a size backed up as no list"));
        };
        let wanted = isset(data, "file").map(Value::to_php_string);
        let current = isset(&sizes, &name).cloned();
        if let Some(current) = &current {
            let held = current.get_str("file").map(Value::to_php_string);
            if held.is_none() || held != wanted {
                set(&mut backup, &format!("{name}-{suffix}"), current.clone());
            }
        }
        set(&mut sizes, &name, orig);
    }
    set(&mut meta, "sizes", Value::Array(sizes));
    let saved = updated(write, id, "_wp_attachment_metadata", Value::Array(meta)).await?;
    let changed = old_backup != backup;
    if !saved
        || (changed
            && !updated(
                write,
                id,
                "_wp_attachment_backup_sizes",
                Value::Array(backup),
            )
            .await?)
    {
        return Ok(Message::Error("Cannot save image metadata."));
    }
    Ok(match restored {
        true => Message::Msg("Image restored successfully."),
        false => Message::Error("Image metadata is inconsistent."),
    })
}

/// `wp_ajax_image_editor()`, past its checks. Only `do=restore` is written
/// here: a save and a scale are not ported, nor is the editor's thumbnail
/// settings, which PHP's panel shows after the write.
pub(super) fn image_editor<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a, Ajax> {
    Box::pin(async move {
        let separately =
            hyscribe_model::hooks::apply_filters("image_edit_thumbnails_separately", false, &[]);
        let task = asked.post("do").and_then(Value::as_bytes);
        if separately || task != Some(b"restore") {
            return Err(Stop::Failed(Error::Unported("an image saved or scaled")));
        }
        let id = asked.post("postid").map_or(0, Value::to_int).unsigned_abs();
        let message = restore(write, id, asked.now, &site.added_image_names()).await?;
        Ok(Ajax::ImageEditor(id, message))
    })
}
