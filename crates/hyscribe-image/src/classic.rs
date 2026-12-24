// SPDX-License-Identifier: AGPL-3.0-or-later

//! The image work of `wp_save_image()` (`wp-admin/includes/image-edit.php`),
//! which the classic image editor's save and scale run: the image loaded,
//! scaled or edited by the history, the new file named `-e<time><rand>` and
//! saved, and the sizes made from it, named after the new file. What
//! depends on the attachment's rows (the backups, the target, the answer)
//! is the host's.

use std::collections::HashSet;

use crate::codec::{Error, Limits};
use crate::edit::Stopped;
use crate::editor::{Editor, Saved};
use crate::history::{Change, apply};
use crate::hooks::Hooks;
use crate::subsizes::{Crop, SubSize};

/// What `wp_save_image()` answers where the image cannot be made.
pub const UNABLE: &str = "Unable to create new image.";
/// The error of a scale past the original.
pub const LARGER: &str = "Images cannot be scaled to a size larger than the original.";
/// The error of a scale that fails.
pub const SCALE_FAILED: &str =
    "Error while saving the scaled image. Please reload the page and try again.";
/// The error of a save with no history.
pub const NOTHING: &str = "Nothing to save, the image has not changed.";
/// The error of an attachment with no metadata.
pub const NO_DATA: &str = "Image data does not exist. Please re-upload the image.";
/// The error of a file that cannot be saved.
pub const UNSAVED: &str = "Unable to save the image.";

/// What the request asks of the image.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// `do=scale` with `fwidth` and `fheight`, `(int)` of the request's.
    Scale {
        /// `fwidth`.
        width: i64,
        /// `fheight`.
        height: i64,
    },
    /// The changes of `history`.
    History(Vec<Change>),
    /// No scale and no history.
    Nothing,
}

/// One `wp_save_image()`'s image work.
pub struct Job<'a> {
    /// The attachment's file, as `_load_image_to_edit_path()` reads it.
    pub bytes: &'a [u8],
    /// Its path within the uploads folder.
    pub file: &'a str,
    /// What to do to it.
    pub edit: Edit,
    /// Whether `wp_get_attachment_metadata()` is an array.
    pub meta_ok: bool,
    /// The names in the file's folder, which `file_exists()` finds.
    pub taken: &'a HashSet<String>,
    /// `time() . rand( 100, 999 )`.
    pub suffix: i64,
    /// The sizes to make, with the crop each has.
    pub sizes: &'a [SubSize],
}

/// Why nothing is saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The `error` PHP answers.
    Message(&'static str),
    /// What this does not do as PHP does.
    Stopped(Stopped),
}

/// What `wp_save_image()` made.
#[derive(Debug, PartialEq, Eq)]
pub struct Done {
    /// The new full-size file, its path within the uploads folder in `path`.
    pub full: Saved,
    /// The suffix of its name, which the backups of the sizes share.
    pub suffix: i64,
    /// Whether the image was scaled.
    pub scaled: bool,
    /// The sizes made, each with its name.
    pub sizes: Vec<(String, Saved)>,
}

/// The path of `file` with its name, extension apart, ending `-e<suffix>`,
/// the first not taken: the suffix goes up while a file is there.
fn named(file: &str, taken: &HashSet<String>, mut suffix: i64) -> (String, i64) {
    let (dir, name) = file.rsplit_once('/').unwrap_or(("", file));
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    // `preg_replace( '/-e([0-9]+)$/', '', $filename )`.
    let stem = match stem.rsplit_once("-e") {
        Some((head, digits))
            if !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            head
        }
        _ => stem,
    };
    loop {
        let name = format!("{stem}-e{suffix}.{ext}");
        if !taken.contains(&name) {
            let path = match dir.is_empty() {
                true => name,
                false => format!("{dir}/{name}"),
            };
            return (path, suffix);
        }
        suffix += 1;
    }
}

/// `wp_save_image()`'s image work: the changes made, the full-size file
/// saved under its new name and the sizes made from it.
pub fn save(job: &Job<'_>, limits: &Limits, hooks: &dyn Hooks) -> Result<Done, Failure> {
    let mut editor = Editor::load(job.bytes, job.file, limits, hooks).map_err(|err| match err {
        Error::TooLarge(_) => Failure::Message(UNABLE),
        _ => Failure::Stopped(Stopped::Unported),
    })?;
    let mut scaled = false;
    match &job.edit {
        Edit::Scale { width, height } => {
            let (original_w, original_h) = editor.size();
            if *width > i64::from(original_w) || *height > i64::from(original_h) {
                return Err(Failure::Message(LARGER));
            }
            if *width > 0 && *height > 0 {
                let ratio = |w: f64, h: f64| (w / h * 100.0).round() / 100.0;
                let diff = ratio(f64::from(original_w), f64::from(original_h))
                    - ratio(*width as f64, *height as f64);
                if -0.1 < diff && diff < 0.1 {
                    // Both are within the original, which is a `u32`.
                    scaled = editor.resize(*width as u32, *height as u32, &Crop::No);
                }
                if !scaled {
                    return Err(Failure::Message(SCALE_FAILED));
                }
            }
        }
        Edit::History(changes) => apply(&mut editor, changes).map_err(Failure::Stopped)?,
        Edit::Nothing => return Err(Failure::Message(NOTHING)),
    }
    if !job.meta_ok {
        return Err(Failure::Message(NO_DATA));
    }
    let (path, suffix) = named(job.file, job.taken, job.suffix);
    let full = editor
        .save(Some(path.clone()))
        .map_err(|_| Failure::Message(UNSAVED))?;
    editor.saved_as(&path);
    let mut sizes = Vec::new();
    for size in job.sizes {
        if let Some(Ok(saved)) = editor.make_subsize(size) {
            sizes.push((size.name.clone(), saved));
        }
    }
    Ok(Done {
        full,
        suffix,
        scaled,
        sizes,
    })
}

#[cfg(test)]
mod tests;
