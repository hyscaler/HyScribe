// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_ajax_image_editor()` past its checks: `wp_restore_image()`, which
//! puts back the original file and sizes an edit kept in
//! `_wp_attachment_backup_sizes`. Its rows are written as one action; the
//! panel it answers with is printed once they are committed.

use hyscribe_admin::actions::Asked;
use hyscribe_db::{Meta, Write};
use hyscribe_image::classic::{Edit, Failure};
use hyscribe_image::edit::Stopped;
use hyscribe_image::history;
use hyscribe_image::subsizes::{Crop, SubSize, registered_image_subsizes};
use hyscribe_phpser::{Key, Value, absint, json_encode, stripslashes, wp_array_set};
use hyscribe_write::Error;
use hyscribe_write::options::{get_metadata, update_metadata};
use hyscribe_write::posts::PostArgs;

use super::{Acting, Ajax, Saving, Stop, read};
use crate::uploads::attach::{Prepared, attach, save as save_generated};
use crate::uploads::classic::{Save, with_site_icon_sizes};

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

/// The `image_meta` of the cropped file, which keeps the original's profiles
/// as Imagick keeps them: each field the new metadata has empty is the
/// original's.
fn inherit_image_meta(meta: &mut Value, original: &[(Key, Value)]) {
    let old = isset(original, "image_meta").and_then(Value::as_array);
    let old = old.unwrap_or_default();
    let merged = meta
        .get_str("image_meta")
        .and_then(Value::as_array)
        .map(|new| {
            let inherit = |(name, slot): &(Key, Value)| {
                let kept = old.iter().find(|(found, _)| found == name);
                let value = kept.map(|(_, value)| value).filter(|_| slot.is_empty());
                (name.clone(), value.unwrap_or(slot).clone())
            };
            new.iter().map(inherit).collect()
        });
    wp_array_set(
        meta,
        &["image_meta"],
        Value::Array(merged.unwrap_or_default()),
    );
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

/// What a save or a scale left, which the answer is made of once the rows
/// are committed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::admin) struct Saved {
    /// The attachment.
    pub id: u64,
    /// Whether `do` was `scale`, which answers with the panel too.
    pub scale: bool,
    /// The new full size, `fw` and `fh`.
    pub size: Option<(u32, u32)>,
    /// Whether the answer names the thumbnail: `Some(true)` for the edit
    /// attachment screen's context.
    pub thumbnail: Option<bool>,
}

/// `$_REQUEST[ $name ]` as `! empty()` then `(int)` read it.
fn requested_int(asked: &Asked<'_>, name: &str) -> i64 {
    asked
        .request(name)
        .filter(|value| !value.is_empty())
        .map_or(0, Value::to_int)
}

/// `preg_replace( '/[^a-z0-9_-]+/i', '', $target )` of the request's target.
fn requested_target(asked: &Asked<'_>) -> String {
    let target = asked.request("target").filter(|value| !value.is_empty());
    let target = target.map(Value::to_php_string).unwrap_or_default();
    let kept = target
        .into_iter()
        .filter(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'));
    String::from_utf8_lossy(&kept.collect::<Vec<_>>()).into_owned()
}

/// `time() . rand( 100, 999 )`, as the number it counts up from.
fn suffix_number(now: i64) -> i64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.subsec_nanos());
    suffix_of(now, nanos)
}

/// `$now` and a number from 100 to 999 made of `nanos`, as digits.
fn suffix_of(now: i64, nanos: u32) -> i64 {
    now.saturating_mul(1000) + i64::from(nanos % 900 + 100)
}

/// The attachment's `_wp_attached_file`, which stays in the uploads folder.
async fn attached(write: &mut Write<'_>, id: u64) -> Result<String, Error> {
    let file = get_metadata(write, Meta::Post, id, "_wp_attached_file").await?;
    let file = match file.first() {
        Some(Value::String(file)) => String::from_utf8(file.clone()).ok(),
        _ => None,
    };
    // A file outside the uploads folder, or none, is not ported.
    file.filter(|file| !file.is_empty() && !file.starts_with('/') && !file.contains(":\\"))
        .ok_or(Error::Unported("an attachment's file outside the uploads"))
}

/// The options the uploads and the image sizes read, as the action sees them.
const IMAGE_OPTIONS: [&str; 17] = [
    "siteurl",
    "upload_url_path",
    "upload_path",
    "uploads_use_yearmonth_folders",
    "thumbnail_size_w",
    "thumbnail_size_h",
    "thumbnail_crop",
    "medium_size_w",
    "medium_size_h",
    "medium_crop",
    "medium_large_size_w",
    "medium_large_size_h",
    "medium_large_crop",
    "large_size_w",
    "large_size_h",
    "large_crop",
    "home",
];

/// [`IMAGE_OPTIONS`] read in the action's transaction.
async fn image_options(
    write: &mut Write<'_>,
) -> Result<std::collections::HashMap<&'static str, Vec<u8>>, Error> {
    let mut options = std::collections::HashMap::new();
    for name in IMAGE_OPTIONS {
        let value = match write.configured(name) {
            Some(url) => url.as_bytes().to_vec(),
            None => write.option_value(name).await?.unwrap_or_default(),
        };
        options.insert(name, value);
    }
    Ok(options)
}

/// The JSON of `wp_send_json_error( $data )` or `wp_send_json_success( $data )`.
fn sent(success: bool, data: Value) -> Ajax {
    let json = crate::admin::object(vec![("success", Value::Bool(success)), ("data", data)]);
    Ajax::Json(String::from_utf8_lossy(&json_encode(&json).unwrap_or_default()).into_owned())
}

/// `wp_send_json_error( array( $name => $message ) )`.
fn error_of(name: &str, message: &str) -> Ajax {
    sent(false, crate::admin::object(vec![(name, text(message))]))
}

/// What a failed image makes of `wp_ajax_image_editor()`'s answer.
fn failed(failure: Failure, id: u64, scale: bool) -> Stop<Ajax> {
    match (failure, scale) {
        (Failure::Stopped(_), _) => Stop::Failed(Error::Unported("an image edit PHP makes")),
        (Failure::Message(message), true) => {
            Stop::Died(Ajax::ImageEditor(id, Message::Error(message)))
        }
        (Failure::Message(message), false) => Stop::Died(error_of("error", message)),
    }
}

/// The tag a size of the image, as it was before the edit, is kept under in
/// `_wp_attachment_backup_sizes`: its first backup, or a copy of another file.
fn backup_tag(
    backup: &[(Key, Value)],
    name: &str,
    current: &Value,
    suffix: &str,
) -> Option<String> {
    match isset(backup, &format!("{name}-orig")) {
        None => Some(format!("{name}-orig")),
        Some(kept) => {
            let file = |value: &Value| value.get_str("file").map(Value::to_php_string);
            (file(kept) != file(current)).then(|| format!("{name}-{suffix}"))
        }
    }
}

/// A size of the image made, as `multi_resize()` describes it.
fn made_size(saved: &hyscribe_image::editor::Saved) -> Value {
    let int = |number: usize| Value::Int(i64::try_from(number).unwrap_or(i64::MAX));
    Value::Array(vec![
        (key("file"), text(&saved.file)),
        (key("width"), Value::Int(i64::from(saved.width))),
        (key("height"), Value::Int(i64::from(saved.height))),
        (key("mime-type"), text(saved.mime)),
        (key("filesize"), int(saved.bytes.len())),
    ])
}

/// `wp_ajax_image_editor()`, past its checks: a restore, or a save or a
/// scale (`wp_save_image()`).
pub(super) fn image_editor<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a, Ajax> {
    Box::pin(async move {
        let id = asked.post("postid").map_or(0, Value::to_int).unsigned_abs();
        if asked.post("do").and_then(Value::as_bytes) == Some(b"restore") {
            let message = restore(write, id, asked.now, &site.added_image_names()).await?;
            return Ok(Ajax::ImageEditor(id, message));
        }
        save_image(write, asked, site, id).await
    })
}

/// `wp_save_image( $id )` past its checks.
fn save_image<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
    id: u64,
) -> Saving<'a, Ajax> {
    Box::pin(async move {
        let unported = |why| Stop::Failed(Error::Unported(why));
        let scale = asked.request("do").and_then(Value::as_bytes) == Some(b"scale");
        let uploads = site
            .uploads()
            .ok_or(unported("an image saved without uploads"))?;
        let options = image_options(write).await?;
        let option = |name: &str| options.get(name).cloned().unwrap_or_default();
        let file = attached(write, id).await?;
        let separately =
            hyscribe_model::hooks::apply_filters("image_edit_thumbnails_separately", false, &[]);
        let target = requested_target(asked);
        let (full_width, full_height) = (
            requested_int(asked, "fwidth"),
            requested_int(asked, "fheight"),
        );
        let edit = match asked
            .request("history")
            .filter(|history| !history.is_empty())
        {
            _ if scale => Edit::Scale {
                width: full_width,
                height: full_height,
            },
            None => Edit::Nothing,
            Some(Value::String(history)) => Edit::History(
                history::parse(history).map_err(|_| unported("a history this does not make"))?,
            ),
            // `json_decode()` of a list is a fatal error.
            Some(_) => return Err(unported("a history that is no text")),
        };
        let mut meta = stored(write, id, "_wp_attachment_metadata").await?;
        let mut backup = stored(write, id, "_wp_attachment_backup_sizes")
            .await?
            .unwrap_or_default();
        // The sizes this save makes: all of them, or the thumbnail alone.
        let registered = registered_image_subsizes(&option, &site.added_image_sizes());
        let names: Option<Vec<String>> = match (target.as_str(), separately) {
            ("all", _) | ("nothumb", false) => {
                Some(registered.iter().map(|size| size.name.clone()).collect())
            }
            ("nothumb", true) => Some(
                registered
                    .iter()
                    .filter(|size| size.name != "thumbnail")
                    .map(|size| size.name.clone())
                    .collect(),
            ),
            ("thumbnail", true) => Some(vec!["thumbnail".to_string()]),
            _ => None,
        };
        let nocrop = target == "thumbnail";
        let wanted: Vec<SubSize> = registered
            .into_iter()
            .filter(|size| {
                names
                    .as_ref()
                    .is_some_and(|names| names.contains(&size.name))
            })
            .map(|size| SubSize {
                crop: if nocrop { Crop::No } else { size.crop },
                ..size
            })
            .collect();
        // A thumbnail alone and a scale at once is not a save PHP's editor sends.
        if scale && separately && target == "thumbnail" {
            return Err(unported("a scale that edits the thumbnail alone"));
        }
        let request = Save {
            edit,
            meta_ok: meta.is_some(),
            suffix: suffix_number(asked.now),
            sizes: wanted,
        };
        let name = file.clone();
        let done = read(|| uploads.saved_edit(&name, request))
            .map_err(|failure| failed(failure, id, scale))?;
        let made: Vec<String> = std::iter::once(done.full.path.clone())
            .chain(done.sizes.iter().map(|(_, saved)| saved.path.clone()))
            .collect();
        site.written(made);
        let suffix = done.suffix.to_string();
        let full_branch = matches!(target.as_str(), "nothumb" | "all" | "full") || done.scaled;
        let thumbnail_only = separately && target == "thumbnail" && !full_branch;
        let mut meta = meta.take().unwrap_or_default();
        if isset(&meta, "sizes").is_none() {
            set(&mut meta, "sizes", Value::Array(Vec::new()));
        }
        let Some(Value::Array(mut sizes)) = isset(&meta, "sizes").cloned() else {
            return Err(unported("sizes that are no list"));
        };
        let basename = file.rsplit('/').next().unwrap_or(&file).to_string();
        let mut size = None;
        if full_branch {
            let tag = match isset(&backup, "full-orig") {
                None => Some("full-orig".to_string()),
                Some(kept) => {
                    let held = kept.get_str("file").map(Value::to_php_string);
                    (held.as_deref() != Some(basename.as_bytes())).then(|| format!("full-{suffix}"))
                }
            };
            if let Some(tag) = tag {
                let field = |name| isset(&meta, name).cloned().unwrap_or(Value::Null);
                let kept = vec![
                    (key("width"), field("width")),
                    (key("height"), field("height")),
                    (key("filesize"), field("filesize")),
                    (key("file"), text(&basename)),
                ];
                set(&mut backup, &tag, Value::Array(kept));
            }
            updated(write, id, "_wp_attached_file", text(&done.full.path)).await?;
            set(&mut meta, "file", text(&done.full.path));
            set(&mut meta, "width", Value::Int(i64::from(done.full.width)));
            set(&mut meta, "height", Value::Int(i64::from(done.full.height)));
            let bytes = i64::try_from(done.full.bytes.len()).unwrap_or(i64::MAX);
            set(&mut meta, "filesize", Value::Int(bytes));
            size = Some((done.full.width, done.full.height));
        }
        for name in names.iter().flatten() {
            let Some(current) = isset(&sizes, name).cloned() else {
                continue;
            };
            if let Some(tag) = backup_tag(&backup, name, &current, &suffix) {
                set(&mut backup, &tag, current);
            }
        }
        for (name, saved) in &done.sizes {
            set(&mut sizes, name, made_size(saved));
        }
        set(&mut meta, "sizes", Value::Array(sizes));
        let success = full_branch || thumbnail_only;
        if success {
            updated(write, id, "_wp_attachment_metadata", Value::Array(meta)).await?;
            updated(
                write,
                id,
                "_wp_attachment_backup_sizes",
                Value::Array(backup),
            )
            .await?;
        }
        if !success || thumbnail_only {
            uploads.delete_written(&done.full.path);
        }
        let thumbnail =
            (success && matches!(target.as_str(), "thumbnail" | "all" | "full")).then(|| {
                asked.request("context").and_then(Value::as_bytes) == Some(b"edit-attachment")
            });
        Ok(Ajax::ImageSaved(Saved {
            id,
            scale,
            size,
            thumbnail,
        }))
    })
}

/// `wp_ajax_crop_image()` past its checks: the image cropped, and the
/// attachment of the cropped file (`wp_crop_image()` and the attachment the
/// customizer's and the settings' croppers make).
pub(super) fn crop_image<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a, Ajax> {
    Box::pin(async move {
        let unported = |why| Stop::Failed(Error::Unported(why));
        let id = asked.post("id").map_or(0, absint);
        let context = asked.post("context").map(Value::to_php_string);
        let context = String::from_utf8_lossy(&context.unwrap_or_default()).replace('_', "-");
        // `array_map()` of what is no list is a fatal error.
        let Some(Value::Array(details)) = asked.post("cropDetails") else {
            return Err(unported("crop details that are no list"));
        };
        let detail = |name: &str| {
            let found = details.iter().find(|(key, _)| *key == self::key(name));
            let found = found.map(|(_, value)| absint(value));
            found.and_then(|value| u32::try_from(value).ok())
        };
        let names = ["x1", "y1", "width", "height", "dst_width", "dst_height"];
        let mut rect = [0; 6];
        for (slot, name) in rect.iter_mut().zip(names) {
            *slot = detail(name).ok_or(unported("crop details this does not read"))?;
        }
        let uploads = site.uploads().ok_or(unported("a crop without uploads"))?;
        let options = image_options(write).await?;
        let option = |name: &str| options.get(name).cloned().unwrap_or_default();
        let file = attached(write, id).await?;
        let cropped = match read(|| uploads.cropped(&option, &file, rect)) {
            Ok(Some(cropped)) => cropped,
            Ok(None) | Err(Stopped::Load) => {
                return Err(Stop::Died(error_of(
                    "message",
                    "Image could not be processed.",
                )));
            }
            Err(_) => return Err(unported("a crop this does not make")),
        };
        site.written(vec![cropped.file.clone()]);
        let kept = get_metadata(write, Meta::Post, id, "_wp_attachment_context").await?;
        let own = kept.first().map(Value::to_php_string);
        if context == "site-icon" && own.as_deref() == Some(b"site-icon".as_slice()) {
            // The attachment is a site icon already: the cropped file is not kept.
            uploads.delete_written(&cropped.file);
            return Ok(Ajax::SiteIcon(id));
        }
        // The checks found the post, so a title is there to read.
        let title = write.post(id).await?.map(|post| post.title);
        let title = title.unwrap_or_default();
        let ctx = super::media::attachments_context(write, asked, site).await?;
        let parent_name = file.rsplit('/').next().unwrap_or(&file);
        let base = cropped.file.rsplit('/').next().unwrap_or(&cropped.file);
        let sanitized = hyscribe_image::upload::sanitize_file_name(&title, false);
        let stem = parent_name
            .rsplit_once('.')
            .map_or(parent_name, |(stem, _)| stem);
        let own_title = !hyscribe_phpser::php_trim(&title).is_empty()
            && parent_name != sanitized
            && stem != sanitized;
        let title = if own_title {
            title
        } else {
            base.as_bytes().to_vec()
        };
        let args = PostArgs {
            title: stripslashes(&title),
            content: stripslashes(&cropped.url),
            context: context.clone().into_bytes(),
            parent: id,
            ..PostArgs::default()
        };
        let prepared = Prepared {
            handled: cropped,
            args,
            alt: Vec::new(),
            alt_text: None,
        };
        let new_id = attach(write, &ctx, &prepared).await?;
        let mut sizes = crate::uploads::sized(&option, &site.added_image_sizes());
        if context == "site-icon" {
            sizes.0 = with_site_icon_sizes(sizes.0);
        }
        let handled = &prepared.handled;
        let mut generated = read(|| uploads.generate_with(sizes, handled, new_id))
            .map_err(|_| unported("a cropped image whose sizes are not made"))?;
        // The sizes are written beside the cropped file, whose folder their paths lack.
        let folder = handled
            .file
            .rsplit_once('/')
            .map_or("", |(folder, _)| folder);
        site.written(
            generated
                .files
                .iter()
                .map(|saved| {
                    let name = saved.path.rsplit('/').next().unwrap_or_default();
                    match folder.is_empty() {
                        true => name.to_string(),
                        false => format!("{folder}/{name}"),
                    }
                })
                .collect(),
        );
        let original = stored(write, id, "_wp_attachment_metadata").await?;
        inherit_image_meta(&mut generated.meta, &original.unwrap_or_default());
        save_generated(write, new_id, &generated).await?;
        Ok(match context == "site-icon" {
            true => Ajax::SiteIcon(new_id),
            false => Ajax::Attachment(new_id),
        })
    })
}

#[cfg(test)]
mod tests;
