// SPDX-License-Identifier: AGPL-3.0-or-later

//! The pixels of `edit_media_item()` (ADR 0015): the image loaded, its
//! EXIF orientation applied, each modifier in order, and the file saved.

use hyscribe_phpser::Key;

use crate::codec::{Error, Limits};
use crate::editor::Editor;
use crate::header::getimagesize;
use crate::hooks::Hooks;
use crate::meta::wp_read_image_metadata;
use crate::modifiers::{Modifier, Operation, resolve};

/// Why an edit stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stopped {
    /// What PHP does and this crate does not: a type no codec here reads,
    /// metadata not read as PHP reads it.
    Unported,
    /// `wp_get_image_editor()` fails: the image is over a limit.
    Load,
    /// `rotate()` fails: no finite angle, or a canvas over a limit.
    Rotate,
    /// `crop()` fails.
    Crop,
    /// `save()` fails.
    Save,
}

/// An edited image's file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edited {
    /// The file's bytes.
    pub bytes: Vec<u8>,
    /// Its MIME type, the original's.
    pub mime: &'static str,
}

/// `bytes` edited as `edit_media_item()` edits a file: the EXIF orientation
/// applied first, then `modifiers` in order, `upload_host` the uploads URL's
/// host for reading the metadata.
pub fn edit(
    bytes: &[u8],
    modifiers: &[Modifier],
    limits: &Limits,
    hooks: &dyn Hooks,
    upload_host: &[u8],
) -> Result<Edited, Stopped> {
    let mut editor = Editor::load(bytes, "", limits, hooks).map_err(|err| match err {
        Error::TooLarge => Stopped::Load,
        _ => Stopped::Unported,
    })?;
    let read = getimagesize(bytes).map(|size| wp_read_image_metadata(bytes, &size, upload_host));
    let read = read.transpose().map_err(|_| Stopped::Unported)?;
    // The orientation as `generate()` reads it, stored as text.
    let orientation = read.as_deref().and_then(orientation);
    editor.maybe_exif_rotate(orientation);
    let operations = resolve(modifiers, editor.size(), limits).map_err(|err| match err {
        Error::Rotate => Stopped::Rotate,
        _ => Stopped::Crop,
    })?;
    for operation in operations {
        match operation {
            Operation::Flip {
                horizontal,
                vertical,
            } => editor.flip(vertical, horizontal),
            Operation::Rotate { quarters } => editor.rotate((4 - u32::from(quarters)) * 90),
            Operation::Turn { degrees, size } => editor.turn(degrees, size),
            Operation::Crop {
                x,
                y,
                width,
                height,
            } => editor.trim(x, y, width, height),
        }
    }
    saved(&editor)
}

/// `save()`: the editor's image as a file.
fn saved(editor: &Editor<'_>) -> Result<Edited, Stopped> {
    let bytes = editor.encode().map_err(|_| Stopped::Save)?;
    Ok(Edited {
        bytes,
        mime: editor.mime(),
    })
}

/// The orientation the image metadata `meta` holds, a number kept as text.
fn orientation(meta: &[(Key, hyscribe_phpser::Value)]) -> Option<u32> {
    let (_, value) = meta
        .iter()
        .find(|(key, _)| *key == Key::String(b"orientation".to_vec()))?;
    String::from_utf8_lossy(value.as_bytes()?).parse().ok()
}

#[cfg(test)]
mod tests;
