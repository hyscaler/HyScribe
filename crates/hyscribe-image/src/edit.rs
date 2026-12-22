// SPDX-License-Identifier: AGPL-3.0-or-later

//! The pixels of `edit_media_item()` (ADR 0015): the image loaded, its
//! EXIF orientation applied, each modifier in order, and the file saved.

use crate::codec::{Error, Limits};
use crate::editor::Editor;
use crate::hooks::Hooks;
use crate::meta::exif_orientation;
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
    /// The edit asks for more work than one request may.
    Budget,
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

/// `wp_get_image_editor()` over `bytes`: the editor, or why there is none.
pub(crate) fn loaded<'a>(
    bytes: &[u8],
    limits: &Limits,
    hooks: &'a dyn Hooks,
) -> Result<Editor<'a>, Stopped> {
    Editor::load(bytes, "", limits, hooks).map_err(|err| match err {
        Error::TooLarge(_) => Stopped::Load,
        _ => Stopped::Unported,
    })
}

/// `bytes` edited as `edit_media_item()` edits a file: the EXIF orientation
/// applied first, then `modifiers` in order.
pub fn edit(
    bytes: &[u8],
    modifiers: &[Modifier],
    limits: &Limits,
    hooks: &dyn Hooks,
) -> Result<Edited, Stopped> {
    let mut editor = loaded(bytes, limits, hooks)?;
    // The orientation alone, as `maybe_exif_rotate()` reads it: the rest of
    // the metadata does not stop the edit.
    let orientation = exif_orientation(bytes);
    editor.maybe_exif_rotate(orientation);
    let operations = resolve(modifiers, editor.size(), limits).map_err(|err| match err {
        Error::Rotate => Stopped::Rotate,
        Error::Budget => Stopped::Budget,
        _ => Stopped::Crop,
    })?;
    for operation in operations {
        apply(&mut editor, operation);
    }
    saved(&editor)
}

/// `operation` run on `editor`.
pub(crate) fn apply(editor: &mut Editor<'_>, operation: Operation) {
    match operation {
        Operation::Flip {
            horizontal,
            vertical,
        } => editor.flip(vertical, horizontal),
        Operation::Rotate { quarters } => editor.rotate((4 - u32::from(quarters)) * 90),
        Operation::Turn { degrees, size } => editor.turn(degrees, size),
        Operation::Blank => editor.blank(),
        Operation::Crop {
            x,
            y,
            width,
            height,
        } => editor.trim(x, y, width, height),
    }
}

/// `save()`: the editor's image as a file.
pub(crate) fn saved(editor: &Editor<'_>) -> Result<Edited, Stopped> {
    let bytes = editor.encode().map_err(|_| Stopped::Save)?;
    Ok(Edited {
        bytes,
        mime: editor.mime(),
    })
}

#[cfg(test)]
mod tests;
