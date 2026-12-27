// SPDX-License-Identifier: AGPL-3.0-or-later

//! The attachments controller's `edit_media_item()` past its checks: the
//! original image read from the uploads, edited on the image pool and
//! written beside the others as `<name>-edited`, then the new attachment,
//! its sizes and its metadata, which names the image it was made from.

use axum::body::Bytes;
use hyscribe_db::{Meta, Write, Writer};
use hyscribe_image::edit::Stopped;
use hyscribe_image::hooks::Hooks;
use hyscribe_phpser::{Key, Value, is_empty_string};
use hyscribe_render::formatting::sanitize_text_field;
use hyscribe_rest::Edit;
use hyscribe_write::options::update_metadata;
use hyscribe_write::posts::{Context, PostArgs};
use std::sync::Arc;
use tokio::runtime::Handle;

use super::attach::{Actions, Given, Prepared, save};
use super::{Handled, Refused, Uploads, Who};
use crate::Site;

/// What PHP's `edit_media_item()` answers where a step of the edit fails.
fn refused_by(stopped: Stopped) -> Refused {
    match stopped {
        Stopped::Unported => Refused::Unported,
        Stopped::Load => Refused::Error(
            "rest_unknown_image_file_type",
            "Unable to edit this image.",
            500,
        ),
        Stopped::Rotate => Refused::Error(
            "rest_image_rotation_failed",
            "Unable to rotate this image.",
            500,
        ),
        Stopped::Crop => {
            Refused::Error("rest_image_crop_failed", "Unable to crop this image.", 500)
        }
        // More than a request may ask of the pool: the modifiers are the parameter.
        Stopped::Budget => {
            Refused::Error("rest_invalid_param", "Invalid parameter(s): modifiers", 400)
        }
        Stopped::Save => Refused::Error("image_save_error", "Image Editor Save Failed", 500),
    }
}

/// The name an edit of the image `file` is saved as, before it is made
/// unique: `-edited` before the extension, the number a copy of an earlier
/// edit has left off.
fn edited_name(file: &str) -> String {
    let name = file.rsplit('/').next().unwrap_or_default();
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    let numbered = stem.rsplit_once('-').filter(|(head, number)| {
        head.ends_with("-edited")
            && !number.is_empty()
            && number.bytes().all(|digit| digit.is_ascii_digit())
    });
    let stem = match numbered {
        Some((head, _)) => head,
        None => stem,
    };
    match stem.ends_with("-edited") {
        true => format!("{stem}.{ext}"),
        false => format!("{stem}-edited.{ext}"),
    }
}

/// The modifiers of the plan as the editor takes them.
fn modifiers(edit: &Edit) -> Vec<hyscribe_image::modifiers::Modifier> {
    use hyscribe_image::modifiers::Modifier as Image;
    use hyscribe_rest::Modifier as Plan;
    let image = |modifier: &Plan| match *modifier {
        Plan::Flip {
            horizontal,
            vertical,
        } => Image::Flip {
            horizontal,
            vertical,
        },
        Plan::Rotate { angle } => Image::Rotate { angle },
        Plan::Crop {
            left,
            top,
            width,
            height,
        } => Image::Crop {
            left,
            top,
            width,
            height,
        },
    };
    edit.modifiers.iter().map(image).collect()
}

/// `entries` with `key` set to `value`, in its place or at the end.
fn put(entries: &mut Vec<(Key, Value)>, key: Key, value: Value) {
    match entries.iter_mut().find(|(found, _)| *found == key) {
        Some((_, slot)) => *slot = value,
        None => entries.push((key, value)),
    }
}

/// The metadata of the image an edit made: the original's `image_meta`
/// where the new image has none of a field, its orientation reset, and the
/// original named as its parent.
fn edited_meta(meta: &Value, edit: &Edit) -> Value {
    let name = |name: &str| Key::String(name.as_bytes().to_vec());
    fn fields(meta: &Value) -> Option<&[(Key, Value)]> {
        meta.get_str("image_meta").and_then(Value::as_array)
    }
    let mut entries = meta.as_array().unwrap_or_default().to_vec();
    if let Some(new) = fields(meta) {
        let mut new = new.to_vec();
        for (key, value) in fields(&edit.meta).unwrap_or_default() {
            let kept = new.iter().find(|(found, _)| found == key);
            if kept.is_none_or(|(_, kept)| kept.is_empty()) && !value.is_empty() {
                put(&mut new, key.clone(), value.clone());
            }
        }
        let turned = new
            .iter()
            .any(|(key, value)| *key == name("orientation") && !value.is_empty());
        if turned {
            put(&mut new, name("orientation"), Value::Int(1));
        }
        put(&mut entries, name("image_meta"), Value::Array(new));
    }
    let text = |text: &[u8]| Value::String(text.to_vec());
    let parent = Value::Array(vec![
        (name("attachment_id"), text(edit.id.to_string().as_bytes())),
        (name("file"), text(edit.file.as_bytes())),
    ]);
    put(&mut entries, name("parent_image"), parent);
    Value::Array(entries)
}

impl Uploads {
    /// The bytes of the original `file`, `_load_image_to_edit_path()`'s.
    pub(super) fn original(&self, file: &str) -> Result<Vec<u8>, Stopped> {
        // A file the uploads do not hold PHP reads by its URL, which is not ported.
        let read = self.store.read(file, self.limits.bytes.saturating_add(1));
        let original = read.ok_or(Stopped::Unported)?;
        // One byte past the limit is read to tell: that image is not loaded, as
        // an image over a limit is not, whatever its truncated header says.
        match original.len() as u64 > self.limits.bytes {
            true => Err(Stopped::Load),
            false => Ok(original),
        }
    }

    /// `job` run on the image pool with the limits and hooks of the
    /// uploads; none for a job the pool drops, an editor that cannot load
    /// the image.
    pub(super) fn worked<T: Send + 'static>(
        &self,
        job: impl FnOnce(&hyscribe_image::codec::Limits, &dyn Hooks) -> T + Send + 'static,
    ) -> Option<T> {
        let (limits, hooks) = (self.limits, Arc::clone(&self.hooks));
        self.pool.run(move || {
            let hooks: &dyn Hooks = &*hooks;
            job(&limits, hooks)
        })
    }

    /// `stream_preview_image()`: the image `file` with the `changes` of the
    /// editor's history made, as the preview the editor shows.
    pub(crate) fn previewed(
        &self,
        file: &str,
        changes: Vec<hyscribe_image::history::Change>,
    ) -> Result<hyscribe_image::edit::Edited, Stopped> {
        let original = self.original(file)?;
        self.worked(move |limits, hooks| {
            hyscribe_image::history::preview(&original, &changes, limits, hooks)
        })
        .unwrap_or(Err(Stopped::Load))
    }

    /// `edit_media_item()` up to the insert: the original read, edited and
    /// written as the new file, and the attachment's fields, the original's
    /// where the request gives none.
    pub(crate) fn edited(
        &self,
        site: &Site,
        edit: &Edit,
        (time, who): (&str, Who),
    ) -> Result<Prepared, Refused> {
        let original = self.original(&edit.file).map_err(refused_by)?;
        let modifiers = modifiers(edit);
        let edited = self
            .worked(move |limits, hooks| {
                hyscribe_image::edit::edit(&original, &modifiers, limits, hooks)
            })
            .unwrap_or(Err(Stopped::Load))
            .map_err(refused_by)?;
        let name = edited_name(&edit.file);
        let option = |name: &str| site.raw_option(name).to_vec();
        let written = self.write_file(&option, (time, None), name.as_bytes(), &edited.bytes, who);
        let (file, url) = written.map_err(|_| refused_by(Stopped::Save))?;
        let handled = Handled {
            file,
            url,
            mime: edited.mime.into(),
            name: name.into_bytes(),
            bytes: Bytes::from(edited.bytes),
        };
        let original = &edit.original;
        let args = PostArgs {
            title: edit.title.clone().unwrap_or_else(|| original.title.clone()),
            excerpt: edit
                .caption
                .clone()
                .unwrap_or_else(|| original.excerpt.clone()),
            content: edit
                .description
                .clone()
                .unwrap_or_else(|| original.content.clone()),
            // `wp_posts.post_parent` is unsigned; under WordPress's non-strict
            // SQL mode, MariaDB and MySQL clamp a negative `(int)` parent to 0.
            parent: u64::try_from(edit.post.unwrap_or(0)).unwrap_or(0),
            ..PostArgs::default()
        };
        // The request's alt text, else the original's, and none where it is empty.
        let alt = match &edit.alt_text {
            Some(alt) => sanitize_text_field(alt),
            None => edit.alt.clone(),
        };
        let alt = Some(alt).filter(|alt| !is_empty_string(alt));
        Ok(Prepared {
            handled,
            args,
            alt: alt.unwrap_or_default(),
            alt_text: None,
            after_hooks: false,
            given: Given::default(),
        })
    }

    /// The attachment of `prepared` inserted, its sizes made and its
    /// metadata saved, the image `edit` is of named in it: its ID. The file
    /// stays where the insert stops, as PHP leaves it.
    pub(crate) fn completed_edit(
        &self,
        site: &Site,
        writer: &Writer,
        ctx: &Context,
        (prepared, edit): (&Prepared, &Edit),
    ) -> Result<u64, Refused> {
        let actions = Actions::Pool(writer);
        let done = self.complete_edit(site, actions, ctx, (prepared, edit));
        Handle::current().block_on(done)
    }

    /// [`Uploads::completed_edit`] with its actions run by `actions`.
    pub(crate) async fn complete_edit(
        &self,
        site: &Site,
        mut actions: Actions<'_>,
        ctx: &Context,
        (prepared, edit): (&Prepared, &Edit),
    ) -> Result<u64, Refused> {
        let id = self
            .insert_keeping_file(&mut actions, ctx, prepared)
            .await?;
        let handled = &prepared.handled;
        let generated = self.made(site, &mut actions, handled, id).await?;
        let meta = edited_meta(&generated.meta, edit);
        let meta = self.hooks.wp_edited_image_metadata(meta, id, edit.id);
        let generated = hyscribe_image::subsizes::Generated { meta, ..generated };
        // The attachment this chain of edits started from, else the original.
        let root = if edit.root == 0 { edit.id } else { edit.root };
        saved(actions.begin().await, id, &generated, root).await?;
        Ok(id)
    }
}

/// What `generate()` made of the attachment `id` saved as one action, once
/// begun, then the root of its edits.
async fn saved(
    write: Result<Write<'_>, hyscribe_db::DbError>,
    id: u64,
    generated: &hyscribe_image::subsizes::Generated,
    root: u64,
) -> Result<(), hyscribe_write::Error> {
    let mut write = write?;
    save(&mut write, id, generated).await?;
    let any = Value::String(Vec::new());
    let root = Value::Int(root as i64);
    let key = "_wp_attachment_edit_root_id";
    update_metadata(&mut write, Meta::Post, id, key, &root, &any).await?;
    write.commit().await.map_err(Into::into)
}

#[cfg(test)]
mod tests;
