// SPDX-License-Identifier: AGPL-3.0-or-later

//! An extension's image edits (SDK 0.9), as `wp_get_image_editor()` and the
//! writes that follow it make them: the picture read from the uploads, its
//! steps made on the image pool, and the result written as a new file or as
//! a new attachment with its sizes.

use std::time::Instant;

use hyscribe_db::{DbError, Meta, Write};
use hyscribe_ext::{ImageEdit, ImageSource, ImageTarget, Unedited};
use hyscribe_image::steps::Stop;
use hyscribe_phpser::{Key, Value};
use hyscribe_write::caps::Caps as UserCaps;
use hyscribe_write::posts::PostArgs;

use super::{Live, Posting, failed, given};
use crate::Uploads;
use crate::uploads::attach::save;
use crate::uploads::picture::names_type_of;
use crate::uploads::{Handled, stays};

/// Whether a visitor sees an attachment of `status` below `parent`, by its
/// parent's status as `get_post_status()` reads it.
async fn seen(write: &mut Write<'_>, status: &str, parent: u64) -> Result<bool, DbError> {
    Ok(match (status, parent) {
        ("inherit", 0) => true,
        ("inherit", parent) => {
            let parent = write.post(parent).await?;
            parent.is_none_or(|parent| parent.status == "publish")
        }
        (status, _) => status == "publish",
    })
}

/// The file of `source` within the uploads folder, once `posting`'s user
/// may edit it: in a request (`asks`) one who uploads files, and an
/// attachment a visitor sees or the user may edit.
async fn allowed(
    write: &mut Write<'_>,
    posting: &Posting,
    (asks, source): (bool, ImageSource),
) -> Result<Result<String, Unedited>, DbError> {
    let (id, own) = match source {
        ImageSource::Attachment(id) => (Some(id), String::new()),
        ImageSource::File(file) => (None, file),
    };
    let caps = UserCaps::load(write, posting.user, id, posting.constants).await?;
    if asks && !caps.can("upload_files", &[]) {
        let why = "the user may not upload files";
        return Ok(Err(Unedited::Hidden(why.into())));
    }
    let Some(id) = id else {
        return Ok(Ok(own));
    };
    let post = write.post(id).await?;
    let Some(post) = post.filter(|post| post.post_type == "attachment") else {
        return Ok(Err(Unedited::Invalid(format!("{id} is no attachment"))));
    };
    let edits = caps.can("edit_post", &[Value::Int(id.cast_signed())]);
    if !edits && !seen(write, &post.status, post.parent).await? {
        let why = format!("the user does not see attachment {id}");
        return Ok(Err(Unedited::Hidden(why)));
    }
    let file = write
        .meta_value(Meta::Post, id, "_wp_attached_file")
        .await?;
    let file = file.and_then(|file| String::from_utf8(file).ok());
    Ok(file.ok_or(no_file()))
}

/// What PHP's editor answers for a file that is not there.
fn no_file() -> Unedited {
    Unedited::Error("error_loading_image".into())
}

/// `$name`'s base name without its extension.
fn stem(file: &str) -> &str {
    let name = file.rsplit('/').next().unwrap_or_default();
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

/// `generate_filename()` of the picture `file` at `size`.
fn sized_name(file: &str, (width, height): (u32, u32)) -> String {
    let ext = file.rsplit_once('.').map_or("", |(_, ext)| ext);
    let ext = ext.to_lowercase();
    format!("{}-{width}x{height}.{ext}", stem(file))
}

impl Live {
    /// Who edits: an action's user, or the user of the request being
    /// served, and whether it is a request.
    fn editor(&self) -> Result<(Posting, bool), Unedited> {
        if let Some(posting) = &self.6 {
            return Ok((posting.clone(), false));
        }
        let site = self.2.site();
        let site = site.ok_or(Unedited::Failed(super::UNSERVED.into()))?;
        let posting = Posting {
            user: self.current(),
            home: site.home.clone(),
            admin: format!("{}/hs-admin/", site.home),
            constants: site.constants,
            secret: None,
            shown: site.shown(),
            uploads: site.uploads.clone(),
        };
        Ok((posting, true))
    }

    /// `with` over the options of the request's site, else the action's.
    fn site_options<T>(
        &self,
        with: impl FnOnce(&dyn Fn(&str) -> Vec<u8>) -> T,
    ) -> Result<T, Unedited> {
        match self.2.site() {
            Some(site) => Ok(with(&|name| site.raw_option(name).to_vec())),
            None => self.read_options(with).map_err(Unedited::Failed),
        }
    }

    /// The edit made: `save()`'s array, or the new attachment's ID.
    pub(super) fn edited_image(&self, edit: &ImageEdit) -> Result<Value, Unedited> {
        let until = Instant::now() + edit.time;
        let (posting, asks) = self.editor()?;
        let uploads = posting.uploads.clone();
        let uploads = uploads.ok_or(Unedited::Failed("the site has no uploads folder".into()))?;
        let (who, source) = (posting.clone(), edit.source.clone());
        let own = matches!(source, ImageSource::File(_));
        let found = self.ask(Box::new(move |write| {
            Box::pin(async move { allowed(write, &who, (asks, source)).await })
        }));
        let file = found.map_err(Unedited::Failed)??;
        let bytes = uploads.picture(&file, own).ok_or_else(no_file)?;
        // The name a picture is saved after is of its own type, its source's too.
        let (name, plain) = match &edit.target {
            ImageTarget::File(target) => (target, false),
            ImageTarget::Attachment { name, .. } => match name {
                Some(name) => (name, true),
                None => (&file, false),
            },
        };
        if !names_type_of(name, &bytes) || (plain && !stays(name)) {
            let why = format!("{name} is not a name of the picture's own type");
            return Err(Unedited::Invalid(why));
        }
        let made =
            tokio::task::block_in_place(|| uploads.stepped(bytes, edit.steps.clone(), until));
        let (edited, size) = made.map_err(|stop| match stop {
            Stop::Error(code) => Unedited::Error(code.into()),
            Stop::Bounds => Unedited::Failed("the edit takes too many pixels or too long".into()),
        })?;
        match &edit.target {
            ImageTarget::File(target) => {
                match uploads.copy_new(target, &edited.bytes) {
                    Ok(true) => {}
                    Ok(false) => {
                        return Err(Unedited::Invalid(format!("there is a file {target}")));
                    }
                    Err(e) => return Err(Unedited::Failed(failed(e))),
                }
                let path = [&uploads.basedir()[..], b"/", target.as_bytes()].concat();
                let base = target.rsplit('/').next().unwrap_or_default();
                let saved = [
                    ("path", Value::String(path)),
                    ("file", Value::String(base.into())),
                    ("width", Value::Int(size.0.into())),
                    ("height", Value::Int(size.1.into())),
                    ("mime-type", Value::String(edited.mime.into())),
                    ("filesize", Value::Int(edited.bytes.len() as i64)),
                ];
                let saved = saved.map(|(key, value)| (Key::String(key.into()), value));
                Ok(Value::Array(saved.into()))
            }
            ImageTarget::Attachment { fields, name } => {
                let time = hyscribe_ext::Site::current_time(self, "mysql", false);
                let time = time.map_err(Unedited::Failed)?.to_php_string();
                let time = String::from_utf8_lossy(&time);
                let name = name.clone().unwrap_or_else(|| sized_name(&file, size));
                let written = self
                    .site_options(|option| uploads.write_picture(option, (&time, &name), edited))?;
                let handled = written.map_err(Unedited::Failed)?;
                let id = self.insert_picture(posting, &handled, fields);
                // Nothing names the file of an attachment not inserted.
                let id = id.inspect_err(|_| uploads.discard(&handled));
                let id = id.map_err(Unedited::Failed)?;
                self.size_picture(&uploads, &handled, id)?;
                Ok(Value::Int(id.cast_signed()))
            }
        }
    }

    /// `wp_insert_attachment()` of the picture `handled` with `fields`: its ID.
    fn insert_picture(
        &self,
        posting: Posting,
        handled: &Handled,
        fields: &Value,
    ) -> Result<u64, String> {
        let mut args = PostArgs {
            title: stem(&handled.file).into(),
            guid: handled.url.clone(),
            mime_type: handled.mime.clone(),
            ..PostArgs::default()
        };
        given(fields, &mut args);
        self.insert_file(posting, args, &handled.file)
    }

    /// `wp_generate_attachment_metadata()` of the attachment `id` of
    /// `handled`, with the site's sizes, saved.
    fn size_picture(&self, uploads: &Uploads, handled: &Handled, id: u64) -> Result<(), Unedited> {
        let added = match self.2.site() {
            Some(site) => site.added_image_sizes(),
            None => self.2.image_sizes(),
        };
        let sized = self.site_options(|option| crate::uploads::sized(option, &added))?;
        let generated = tokio::task::block_in_place(|| uploads.generate_with(sized, handled, id));
        let generated = generated.map_err(|why| Unedited::Failed(failed(why)))?;
        let saved = self.ask(Box::new(move |write| {
            Box::pin(async move { save(write, id, &generated).await })
        }));
        saved.map_err(Unedited::Failed)
    }
}

#[cfg(test)]
mod tests;
