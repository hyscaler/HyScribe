// SPDX-License-Identifier: AGPL-3.0-or-later

//! The files of the classic image editor: `wp_save_image()`'s new file and
//! sizes, and `wp_crop_image()`'s cropped file. Every file is written and
//! read through the uploads store, the folder walked below the uploads
//! folder without following a link, or the bucket.

use std::collections::HashSet;

use axum::body::Bytes;
use hyscribe_image::classic::{self, Done, Edit, Failure, Job};
use hyscribe_image::edit::Stopped;
use hyscribe_image::editor::Editor;
use hyscribe_image::subsizes::{Crop, SubSize};

use super::{Handled, Uploads, Who};

/// What `wp_save_image()` is asked to do, past what the rows say.
pub(crate) struct Save {
    /// The scale or the history.
    pub edit: Edit,
    /// Whether the attachment's metadata is an array.
    pub meta_ok: bool,
    /// `time() . rand( 100, 999 )`.
    pub suffix: i64,
    /// The sizes to make.
    pub sizes: Vec<SubSize>,
}

/// The rectangle of `wp_crop_image()`: `src_x`, `src_y`, `src_w` and
/// `src_h`, then `dst_w` and `dst_h`.
pub(crate) type Rectangle = [u32; 6];

/// `WP_Site_Icon::additional_sizes()` after `sizes`: each `site_icon-<n>`
/// is a centred crop of a height `n` whose width is a key PHP misspells
/// (`'width '`), so it is none.
pub(crate) fn with_site_icon_sizes(mut sizes: Vec<SubSize>) -> Vec<SubSize> {
    for side in [270, 192, 180, 64, 32] {
        sizes.push(SubSize {
            name: format!("site_icon-{side}"),
            width: 0,
            height: side,
            crop: Crop::centre(),
        });
    }
    sizes
}

impl Uploads {
    /// `wp_save_image()`'s files: the attachment's file at `file` edited,
    /// saved under its new name, and the `save.sizes` made from it and
    /// written beside it. A size that cannot be written is left out, as PHP
    /// leaves out a size it cannot save.
    pub(crate) fn saved_edit(&self, file: &str, save: Save) -> Result<Done, Failure> {
        let original = self.original(file).map_err(|stopped| match stopped {
            Stopped::Load => Failure::Message(classic::UNABLE),
            other => Failure::Stopped(other),
        })?;
        let subdir = file.rsplit_once('/').map_or("", |(subdir, _)| subdir);
        // A folder that cannot be listed cannot be written: the file put
        // below fails on the name too, and the answer is the same.
        let names = self.store.names(subdir).unwrap_or_default();
        let (taken, owned) = (names.into_iter().collect::<HashSet<_>>(), file.to_string());
        let made = self.worked(move |limits, hooks| {
            let job = Job {
                bytes: &original,
                file: &owned,
                edit: save.edit,
                meta_ok: save.meta_ok,
                taken: &taken,
                suffix: save.suffix,
                sizes: &save.sizes,
            };
            classic::save(&job, limits, hooks)
        });
        let mut done = made.unwrap_or(Err(Failure::Stopped(Stopped::Budget)))?;
        let (_, name) = done
            .full
            .path
            .rsplit_once('/')
            .unwrap_or(("", &done.full.path));
        self.store
            .put(subdir, name, &done.full.bytes, false)
            .map_err(|_| Failure::Message(classic::UNSAVED))?;
        done.sizes.retain(|(_, saved)| {
            let name = saved.path.rsplit('/').next().unwrap_or_default();
            self.store.put(subdir, name, &saved.bytes, true).is_ok()
        });
        Ok(done)
    }

    /// `wp_delete_file()` of a file `saved_edit()` or `cropped()` wrote.
    pub(crate) fn delete_written(&self, file: &str) {
        self.store.remove(file);
    }

    /// `wp_crop_image()`'s file: the attachment's file at `file` cropped
    /// and written beside it as `cropped-<name>`, numbered past the files
    /// there. `None` where PHP gives an error (an image no editor loads,
    /// a file that cannot be written), for a size over the image limits; `Err(Stopped)` for what is not
    /// ported, which includes a selection beside an image that is no
    /// JPEG or truecolor PNG.
    pub(crate) fn cropped(
        &self,
        option: &dyn Fn(&str) -> Vec<u8>,
        file: &str,
        rect: Rectangle,
    ) -> Result<Option<Handled>, Stopped> {
        let [x, y, width, height, dst_w, dst_h] = rect;
        // A selection with no width or height is not a crop Imagick reads as PHP does.
        let (dir, name) = file.rsplit_once('/').unwrap_or(("", file));
        if width == 0 || height == 0 {
            return Err(Stopped::Unported);
        }
        let original = self.original(file)?;
        let owned = file.to_string();
        let made = self.worked(move |limits, hooks| {
            let mut editor = Editor::load(&original, &owned, limits, hooks).ok()?;
            let from = editor.size();
            // Imagick crops a blank canvas of the size asked for where the
            // selection is beside the image, which only a size made says.
            let beside = x >= from.0 || y >= from.1;
            let side = |to: u32, own: u32| if to == 0 { own } else { to };
            if beside && (dst_w == 0 || dst_h == 0) {
                return Some(Err(Stopped::Unported));
            }
            // The request names the size made: it, and the picture between
            // the two passes that make it, are held to the image limits
            // before anything of them is allocated.
            let to = (side(dst_w, width), side(dst_h, height));
            let cut = match beside {
                true => to,
                false => (width.min(from.0 - x), height.min(from.1 - y)),
            };
            if (dst_w, dst_h) != (0, 0) && !limits.allows_scaled(to, cut, from) {
                return None;
            }
            if beside {
                if !editor.beside(to) {
                    return Some(Err(Stopped::Unported));
                }
            } else if (dst_w, dst_h) == (0, 0) {
                editor.trim(x, y, width, height);
            } else {
                editor.crop((x, y, width, height), to);
            }
            let mime = editor.mime();
            editor.encode().ok().map(|bytes| Ok((bytes, mime)))
        });
        let Some(Some(made)) = made else {
            return Ok(None);
        };
        let (bytes, mime) = made?;
        let nobody = Who {
            unfiltered_html: false,
            unfiltered_upload: false,
        };
        let name = format!("cropped-{name}");
        let written = self.write_file(option, ("", Some(dir)), name.as_bytes(), &bytes, nobody);
        Ok(written.ok().map(|(file, url)| Handled {
            file,
            url,
            mime: mime.into(),
            name: name.into_bytes(),
            bytes: Bytes::from(bytes),
        }))
    }
}

#[cfg(test)]
mod tests;
