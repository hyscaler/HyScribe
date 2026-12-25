// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_get_image_editor()` for an extension (ADR 0015 and 0022): the image
//! loaded, each call it asks for made in order as
//! `WP_Image_Editor_Imagick` makes it, and the file saved, within bounds
//! on the pixels made in all and on the time taken.

use std::time::Instant;

pub use hyscribe_model::image_steps::Step;

use crate::codec::{Error, Limits, WORKING};
use crate::edit::{Edited, apply, saved};
use crate::editor::Editor;
use crate::header::{ImageType, image_type};
use crate::hooks::Hooks;
use crate::meta::{exif_orientation, metadata_segments, reset_orientation};
use crate::modifiers::{MAX_PASSES, Operation, Planned, cropped, turned};
use crate::subsizes::{Crop, crop_of};

/// Why nothing is saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// The `WP_Error` PHP answers: its code.
    Error(&'static str),
    /// More pixels or time than one call may take.
    Bounds,
}

/// The pixels an image of `size` has.
fn area((width, height): (u32, u32)) -> u64 {
    u64::from(width) * u64::from(height)
}

/// `bytes` with `steps` made on it in order and saved as its own type, none
/// begun once it is `until`. A step's pixels are counted, and its canvas
/// held to `limits`, before it is made.
pub fn run(
    bytes: &[u8],
    steps: &[Step],
    limits: &Limits,
    hooks: &dyn Hooks,
    until: Instant,
) -> Result<(Edited, (u32, u32)), Stop> {
    use ImageType::{Gif, Jpeg, Png, Webp};
    let kind = image_type(bytes).ok_or(Stop::Error("invalid_image"))?;
    if !matches!(kind, Jpeg | Png | Gif | Webp) {
        return Err(Stop::Error("image_no_editor"));
    }
    if Instant::now() >= until {
        return Err(Stop::Bounds);
    }
    let loaded = Editor::load(bytes, "", limits, hooks);
    let mut editor = loaded.map_err(|_| Stop::Error("invalid_image"))?;
    let orientation = match kind {
        Jpeg => exif_orientation(bytes),
        _ => None,
    };
    // Whether a step reset the orientation of the EXIF block kept.
    let mut upright = false;
    // What the memory limit lets one image have, a few times over.
    let mut left = limits.area.min(limits.memory / WORKING) * MAX_PASSES;
    for step in steps {
        let size = editor.size();
        let work = plan(step, size, limits)?;
        let made = match &work {
            Work::Scaled(_, to) => area(*to),
            Work::Done(Some((_, to))) => area(*to),
            _ => 0,
        };
        let spent = area(size).max(made);
        if spent > left || Instant::now() >= until {
            return Err(Stop::Bounds);
        }
        left -= spent;
        match work {
            Work::Resize(width, height, crop) => {
                if !editor.resize(width, height, &crop) {
                    return Err(Stop::Error("error_getting_dimensions"));
                }
            }
            Work::Scaled(operation, to) => {
                apply(&mut editor, operation);
                editor.thumbnail(to, size);
            }
            Work::Done(operation) => {
                if let Some((operation, _)) = operation {
                    apply(&mut editor, operation);
                }
                // `rotate()` and `flip()` reset the orientation, whatever the angle.
                if matches!(step, Step::Rotate(_) | Step::Flip(..)) {
                    upright = true;
                }
            }
            Work::Quality(quality) => {
                if !editor.give_quality(quality) {
                    return Err(Stop::Error("invalid_image_quality"));
                }
            }
            Work::Upright => {
                // Read from the file again, whatever was made before.
                upright |= editor.maybe_exif_rotate(orientation);
            }
        }
    }
    let size = editor.size();
    let mut edited = saved(&editor).map_err(|_| Stop::Error("image_save_error"))?;
    if kind == Jpeg {
        // After the two bytes that begin every JPEG.
        edited.bytes.splice(2..2, metadata_segments(bytes));
        if upright {
            reset_orientation(&mut edited.bytes);
        }
    }
    Ok((edited, size))
}

/// A step's work on an image of a size, checked before it is made.
enum Work {
    Resize(u32, u32, Crop),
    /// A crop scaled to a destination size.
    Scaled(Operation, (u32, u32)),
    /// An operation, none for a whole turn.
    Done(Option<Planned>),
    Quality(i32),
    Upright,
}

/// The size `crop()` scales what it cut, of size `cut`, to: a side of no
/// destination is the source's `span` as asked, and where that is none
/// either, the one Imagick gives it in proportion. `None` for no size.
fn destination(cut: (u32, u32), span: (i32, i32), to: (u32, u32)) -> Option<(u32, u32)> {
    let side = |to: u32, span: i32| match to {
        0 => u32::try_from(span).unwrap_or(0),
        to => to,
    };
    let along = |to: u32, from: u32, side: u32| {
        (f64::from(to) / f64::from(from) * f64::from(side)).round() as u32
    };
    let to = match (side(to.0, span.0), side(to.1, span.1)) {
        (0, height) => (along(height, cut.1, cut.0), height),
        (width, 0) => (width, along(width, cut.0, cut.1)),
        to => to,
    };
    (to.0 > 0 && to.1 > 0).then_some(to)
}

fn plan(step: &Step, size: (u32, u32), limits: &Limits) -> Result<Work, Stop> {
    Ok(match *step {
        Step::Resize {
            width,
            height,
            ref crop,
        } => Work::Resize(width, height, crop_of(crop)),
        Step::Crop {
            from,
            size: span,
            to,
        } => {
            let wide = |(a, b): (i32, i32)| (i64::from(a), i64::from(b));
            let cropped = cropped(size, wide(from), wide(span));
            let (operation, left) = cropped.map_err(|_| Stop::Error("image_crop_error"))?;
            if to == (0, 0) {
                return Ok(Work::Done(Some((operation, left))));
            }
            let to = destination(left, span, to);
            let to = to.filter(|&to| limits.allows_scaled(to, left, size));
            let to = to.ok_or(Stop::Error("image_resize_error"))?;
            Work::Scaled(operation, to)
        }
        Step::Rotate(angle) => {
            let turned = turned(size, 360.0 - angle, limits);
            Work::Done(turned.map_err(|_: Error| Stop::Error("image_rotate_error"))?)
        }
        Step::Flip(horz, vert) => {
            let flip = Operation::Flip {
                horizontal: vert,
                vertical: horz,
            };
            Work::Done(Some((flip, size)))
        }
        Step::Quality(quality) => Work::Quality(quality),
        Step::ExifRotate => Work::Upright,
    })
}

#[cfg(test)]
mod tests;
