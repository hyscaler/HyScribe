// SPDX-License-Identifier: AGPL-3.0-or-later

//! The edit route's modifiers (ADR 0015): the list of rotates and crops
//! that `POST /wp/v2/media/<id>/edit` gets, with the image's size, gives
//! the operations in pixels, in the order `edit_media_item()` applies
//! them.

use crate::codec::{Error, Limits};
use crate::pixels::{Turn, plan_turn, turned_size};

/// The most modifiers one edit may hold. PHP runs as long as
/// `max_execution_time` lets it; an edit here holds a worker of the image
/// pool, which the uploads share, so what one request may ask is bounded
/// before any of it is run. The editor sends a few.
pub const MAX_MODIFIERS: usize = 32;

/// The passes over an image at the area limit that all the operations of
/// an edit may make, counting the pixels each one makes.
pub(crate) const MAX_PASSES: u64 = 16;

/// One modifier of the route's `modifiers` parameter: a flip, or an angle
/// or percentages of the image's size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Modifier {
    /// `type: flip`, each direction as the request gives it.
    Flip {
        /// `args.flip.horizontal`.
        horizontal: bool,
        /// `args.flip.vertical`.
        vertical: bool,
    },
    /// `type: rotate`, degrees clockwise.
    Rotate {
        /// `args.angle`.
        angle: f64,
    },
    /// `type: crop`, the percentages of the size the image has when the
    /// modifier is reached.
    Crop {
        /// `args.left`.
        left: f64,
        /// `args.top`.
        top: f64,
        /// `args.width`.
        width: f64,
        /// `args.height`.
        height: f64,
    },
}

/// A modifier answered in pixels, what the editor is asked to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Operation {
    /// `flip( $vertical, $horizontal )`: the route hands the editor its
    /// `vertical` flag as the one that turns the image upside down.
    Flip {
        /// Left to right.
        horizontal: bool,
        /// Upside down.
        vertical: bool,
    },
    /// `rotate()`: clockwise quarter turns, none of 0.
    Rotate {
        /// The quarters, 1, 2 or 3.
        quarters: u8,
    },
    /// `rotate()` by an angle that is no quarter turn.
    Turn {
        /// What Imagick's `rotateImage()` is given, `360` plus the
        /// angle, clockwise.
        degrees: f64,
        /// The canvas it makes.
        size: (u32, u32),
    },
    /// A crop of a rectangle wholly before the first pixel: Imagick leaves
    /// a canvas of one transparent white pixel.
    Blank,
    /// `crop()` with no destination size: the `crop_exact()` rectangle.
    Crop {
        /// The left edge in pixels.
        x: u32,
        /// The top edge in pixels.
        y: u32,
        /// The width in pixels.
        width: u32,
        /// The height in pixels.
        height: u32,
    },
}

/// `round( ( $size * $percent ) / 100.0 )` then `(int)`, PHP's `round()`
/// going away from zero; a product it could never cast, for no number
/// at all or an immeasurably large one, is the crop's error.
fn side(size: u32, percent: f64) -> Result<i64, Error> {
    let pixels = (f64::from(size) * percent / 100.0).round();
    // The `(int)` cast, refused where it has no number to cast: NaN and
    // infinity fail the bound, and a side of 1e18 pixels no image has.
    // Negatives cast; `cut` adds them to a span with no overflow, as
    // neither reaches 1e18.
    if pixels.abs() < 1e18 {
        Ok(pixels as i64)
    } else {
        Err(Error::OutOfBounds)
    }
}

/// An operation and the size it leaves.
pub(crate) type Planned = (Operation, (u32, u32));

/// `rotateImage()` of an image of `size` by `degrees` clockwise, and the
/// size it leaves; none for a whole turn. A canvas over the `limits` and no
/// finite angle are errors.
pub(crate) fn turned(
    size: (u32, u32),
    degrees: f64,
    limits: &Limits,
) -> Result<Option<Planned>, Error> {
    match plan_turn(degrees)? {
        Turn::Quarters(0) => Ok(None),
        Turn::Quarters(quarters) => {
            let turned = match quarters % 2 {
                1 => (size.1, size.0),
                _ => size,
            };
            Ok(Some((Operation::Rotate { quarters }, turned)))
        }
        Turn::Free => {
            let turned = turned_size(size, degrees).ok_or(Error::Rotate)?;
            if !limits.allows_turned(turned, size) {
                return Err(Error::Rotate);
            }
            let size = turned;
            Ok(Some((Operation::Turn { degrees, size }, turned)))
        }
    }
}

/// What `cropImage()` keeps of a side of `size` pixels, asked for `span`
/// pixels from `from`: the first and how many, none for a span wholly before
/// the first pixel or beyond the last. A span of none is the side's own
/// length and one below none, a huge number to Imagick, ends that far
/// before the start, with no pixels where that is before the first; what
/// lies outside is cut, not moved.
fn kept(from: i64, span: i64, size: u32) -> Option<(u32, u32)> {
    let size = i64::from(size);
    let end = from + if span == 0 { size } else { span };
    if from > size || (span >= 0 && end <= 0) {
        return None;
    }
    // Imagick's length is that of the end, as asked and within the side.
    let asked = if span > 0 { end.min(span) } else { end };
    let start = from.max(0);
    let length = asked.min(size - start).max(0);
    // Within the side, so the pixels fit into a u32.
    Some((start as u32, length as u32))
}

/// `cropImage()` of the rectangle of `span` pixels from `from` of an image
/// of `size`, and the size it leaves: a rectangle wholly outside leaves one
/// transparent pixel, and one that starts right past the last an error.
pub(crate) fn cropped(
    size: (u32, u32),
    from: (i64, i64),
    span: (i64, i64),
) -> Result<Planned, Error> {
    let across = kept(from.0, span.0, size.0);
    let down = kept(from.1, span.1, size.1);
    let (Some((x, width)), Some((y, height))) = (across, down) else {
        return Ok((Operation::Blank, (1, 1)));
    };
    if width == 0 || height == 0 {
        return Err(Error::OutOfBounds);
    }
    let crop = Operation::Crop {
        x,
        y,
        width,
        height,
    };
    Ok((crop, (width, height)))
}

/// `edit_media_item()`'s loop over `modifiers` for an image of `size`:
/// each answered in pixels, in order, with the size each leaves the next
/// to work from. The route's `0 - $args['angle']` into the
/// counter-clockwise editor turns a positive angle clockwise, an angle
/// of none is no operation as PHP leaves it, and a crop whose size is
/// the image's own changes nothing and is skipped, offsets and all. A
/// crop past the edge, or before the first pixel, is cut to what remains,
/// and one that ends before the first pixel leaves a pixel; a start right
/// past the last pixel is an error. At most [`MAX_MODIFIERS`] are
/// taken, and the pixels they make in all must stay within a few passes
/// over an image at the area limit. Any other angle turns the image onto the canvas
/// Imagick makes for it, which must fit the `limits` before anything is
/// allocated, and no finite angle is an error.
pub fn resolve(
    modifiers: &[Modifier],
    size: (u32, u32),
    limits: &Limits,
) -> Result<Vec<Operation>, Error> {
    if modifiers.len() > MAX_MODIFIERS {
        return Err(Error::Budget);
    }
    let area = |(width, height): (u32, u32)| u64::from(width) * u64::from(height);
    let (mut size, mut worked) = (size, 0_u64);
    let budget = limits.area.saturating_mul(MAX_PASSES);
    let mut operations = Vec::new();
    for modifier in modifiers {
        let before = operations.len();
        match *modifier {
            Modifier::Flip {
                horizontal,
                vertical,
            } => operations.push(Operation::Flip {
                horizontal,
                vertical,
            }),
            Modifier::Rotate { angle } => {
                // `0 - $angle` into `360 - $angle` of the editor.
                if let Some((operation, turned)) = turned(size, 360.0 + angle, limits)? {
                    operations.push(operation);
                    size = turned;
                }
            }
            Modifier::Crop {
                left,
                top,
                width,
                height,
            } => {
                let x = side(size.0, left)?;
                let y = side(size.1, top)?;
                let (width, height) = (side(size.0, width)?, side(size.1, height)?);
                if width == i64::from(size.0) && height == i64::from(size.1) {
                    continue;
                }
                if width < 0 || height < 0 {
                    return Err(Error::OutOfBounds);
                }
                let (operation, cropped) = cropped(size, (x, y), (width, height))?;
                operations.push(operation);
                size = cropped;
            }
        }
        // The pixels this one makes, counted with the rest before any is run.
        if operations.len() > before {
            worked = worked.saturating_add(area(size));
            if worked > budget {
                return Err(Error::Budget);
            }
        }
    }
    Ok(operations)
}

#[cfg(test)]
mod tests;
