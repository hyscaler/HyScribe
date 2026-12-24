// SPDX-License-Identifier: AGPL-3.0-or-later

//! The history the classic image editor sends (`image_edit_apply_changes()`
//! of `wp-admin/includes/image-edit.php`) and the preview it makes of it:
//! the turns, flips and crops of the editor's JSON, merged as PHP merges
//! them, then applied to the loaded image, which is scaled to fit 600 pixels.

use hyscribe_phpser::Value;

use crate::codec::Limits;
use crate::edit::{Edited, Stopped, loaded, saved};
use crate::editor::Editor;
use crate::hooks::Hooks;
use crate::subsizes::Crop;

/// One change of the editor's history.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// `r`: a turn by `angle` degrees, counter-clockwise.
    Rotate(i64),
    /// `f`: the axes flipped, 1 for upside down and 2 for left to right.
    Flip(i64),
    /// `c`: a selection of the image as the editor's preview shows it.
    Crop {
        /// `x`.
        x: f64,
        /// `y`.
        y: f64,
        /// `w`.
        w: f64,
        /// `h`.
        h: f64,
        /// `r`: the ratio of the image to its preview, where the editor sent it.
        r: Option<f64>,
    },
    /// A change with none of `r`, `f` and `c`, which does nothing.
    None,
}

/// A JSON number as a float.
fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Int(int) => Some(*int as f64),
        Value::Float(float) => Some(float.to_f64()).filter(|float| float.is_finite()),
        _ => None,
    }
}

/// A JSON number that is a whole number.
fn whole(value: &Value) -> Option<i64> {
    match value {
        Value::Int(int) => Some(*int),
        Value::Float(float) => {
            let float = float.to_f64();
            (float.fract() == 0.0 && float.abs() < 9.0e15).then_some(float as i64)
        }
        _ => None,
    }
}

/// The value of `key` in `change`, where it is set: `isset( $obj->$key )`.
fn set<'a>(change: &'a Value, key: &str) -> Option<&'a Value> {
    change
        .get_str(key)
        .filter(|value| !matches!(value, Value::Null))
}

/// The longest history the editor's `history` parameter may be, in bytes.
/// The editor's own is a few hundred; PHP has no bound but the request's.
pub const MAX_HISTORY: usize = 64 << 10;

/// The most changes a history may make once the turns and flips that follow
/// one another are combined: each is a pass over the image.
pub const MAX_CHANGES: usize = 32;

/// The changes of the `history` parameter as `json_decode( wp_unslash(
/// $_REQUEST['history'] ) )` and `image_edit_apply_changes()` read it: only a
/// JSON list is a list of changes (an object is not an array there), a text
/// that is no JSON gives none. `Stopped::Budget` for a history over
/// [`MAX_HISTORY`] bytes or [`MAX_CHANGES`] changes, `Stopped::Unported` for
/// what [`changes`] does not read.
pub fn parse(history: &[u8]) -> Result<Vec<Change>, Stopped> {
    if history.len() > MAX_HISTORY {
        return Err(Stopped::Budget);
    }
    let Some(value) = hyscribe_phpser::json_decode(history) else {
        return Ok(Vec::new());
    };
    let first = history.iter().find(|byte| !b" \t\r\n".contains(byte));
    if first != Some(&b'[') {
        return Ok(Vec::new());
    }
    let list = changes(&value)?;
    combined(&list).map(|_| list)
}

/// The changes of a decoded history; what is no list gives none, as PHP
/// leaves the image as it is. `Stopped::Unported` for a change PHP would
/// make that this does not: an angle that is no whole number, a selection
/// without numbers, or a change that is no object.
pub fn changes(history: &Value) -> Result<Vec<Change>, Stopped> {
    let Some(list) = history.as_array() else {
        return Ok(Vec::new());
    };
    let mut changes = Vec::new();
    for (_, change) in list {
        if change.as_array().is_none() {
            return Err(Stopped::Unported);
        }
        let parsed = if let Some(angle) = set(change, "r") {
            Change::Rotate(whole(angle).ok_or(Stopped::Unported)?)
        } else if let Some(axis) = set(change, "f") {
            Change::Flip(whole(axis).ok_or(Stopped::Unported)?)
        } else if let Some(sel) = set(change, "c") {
            let side = |key: &str| sel.get_str(key).and_then(number).ok_or(Stopped::Unported);
            let r = match set(sel, "r") {
                Some(ratio) => Some(number(ratio).ok_or(Stopped::Unported)?),
                None => None,
            };
            Change::Crop {
                x: side("x")?,
                y: side("y")?,
                w: side("w")?,
                h: side("h")?,
                r,
            }
        } else {
            Change::None
        };
        changes.push(parsed);
    }
    Ok(changes)
}

/// The changes with each turn and flip after another of its kind combined:
/// the angles added, the axes exclusive-or'd.
fn combined(changes: &[Change]) -> Result<Vec<Change>, Stopped> {
    let mut out: Vec<Change> = Vec::new();
    for change in changes {
        let merged = match (out.last_mut(), change) {
            (Some(Change::Rotate(sum)), Change::Rotate(angle)) => {
                *sum = sum.checked_add(*angle).ok_or(Stopped::Unported)?;
                true
            }
            (Some(Change::Flip(axes)), Change::Flip(axis)) => {
                *axes ^= axis;
                true
            }
            _ => false,
        };
        if !merged {
            out.push(*change);
        }
    }
    if out.len() > MAX_CHANGES {
        return Err(Stopped::Budget);
    }
    Ok(out)
}

/// `_image_get_preview_ratio()`.
fn preview_ratio(width: u32, height: u32) -> f64 {
    600.0 / f64::from(width.max(height)).max(600.0)
}

/// The size `stream_preview_image()` asks to resize a `width` by `height`
/// image to: `$w * $ratio`, at least 1.
fn scaled(width: u32, height: u32) -> (f64, f64) {
    let ratio = preview_ratio(width, height);
    (
        (f64::from(width) * ratio).max(1.0),
        (f64::from(height) * ratio).max(1.0),
    )
}

/// `(int) $value` of a float that fits.
fn truncated(value: f64) -> Option<u32> {
    (value > -1.0 && value < f64::from(u32::MAX)).then_some(value as u32)
}

/// `changes` applied to `editor` as `image_edit_apply_changes()` applies them.
pub fn apply(editor: &mut Editor<'_>, changes: &[Change]) -> Result<(), Stopped> {
    for change in combined(changes)? {
        match change {
            Change::Rotate(0) | Change::Flip(0) | Change::None => {}
            Change::Rotate(angle) => {
                let angle = angle.rem_euclid(360);
                // An angle that is no quarter turn is not ported.
                if angle % 90 != 0 {
                    return Err(Stopped::Unported);
                }
                editor.rotate(angle as u32);
            }
            Change::Flip(axis) => editor.flip(axis & 1 != 0, axis & 2 != 0),
            Change::Crop { x, y, w, h, r } => {
                let (width, height) = editor.size();
                let scale = r.unwrap_or_else(|| 1.0 / preview_ratio(width, height));
                let side = |value: f64| truncated(value * scale).ok_or(Stopped::Unported);
                let (x, y) = (side(x)?, side(y)?);
                let (w, h) = (side(w)?, side(h)?);
                // A side of 0 is no crop Imagick reads as PHP does.
                if w == 0 || h == 0 {
                    return Err(Stopped::Unported);
                }
                editor.trim(x, y, w, h);
            }
        }
    }
    Ok(())
}

/// `wp_constrain_dimensions()` of a size and a bounding box of floats.
fn constrained((width, height): (u32, u32), (max_w, max_h): (f64, f64)) -> (u32, u32) {
    let (current_w, current_h) = (f64::from(width), f64::from(height));
    let mut ratios = (1.0_f64, 1.0_f64);
    let (mut did_w, mut did_h) = (false, false);
    if max_w > 0.0 && current_w > max_w {
        ratios.0 = max_w / current_w;
        did_w = true;
    }
    if max_h > 0.0 && current_h > max_h {
        ratios.1 = max_h / current_h;
        did_h = true;
    }
    let (smaller, larger) = (ratios.0.min(ratios.1), ratios.0.max(ratios.1));
    let overflows = (current_w * larger).round() > max_w || (current_h * larger).round() > max_h;
    let ratio = if overflows { smaller } else { larger };
    let mut w = (current_w * ratio).round().max(1.0);
    let mut h = (current_h * ratio).round().max(1.0);
    if did_w && w == max_w.trunc() - 1.0 {
        w = max_w.trunc();
    }
    if did_h && h == max_h.trunc() - 1.0 {
        h = max_h.trunc();
    }
    (w as u32, h as u32)
}

/// `stream_preview_image()`: `bytes` with the `changes` of the history
/// applied, scaled to fit 600 pixels, as the file the editor shows.
pub fn preview(
    bytes: &[u8],
    changes: &[Change],
    limits: &Limits,
    hooks: &dyn Hooks,
) -> Result<Edited, Stopped> {
    let mut editor = loaded(bytes, limits, hooks)?;
    apply(&mut editor, changes)?;
    let (width, height) = editor.size();
    let (w, h) = constrained((width, height), scaled(width, height));
    // No size to scale to is a resize that fails.
    if !editor.resize(w, h, &Crop::No) {
        return Err(Stopped::Save);
    }
    saved(&editor)
}

#[cfg(test)]
mod tests;
