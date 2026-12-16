// SPDX-License-Identifier: AGPL-3.0-or-later

//! The edit route's modifiers (ADR 0015): the list of rotates and crops
//! that `POST /wp/v2/media/<id>/edit` gets, with the image's size, gives
//! the operations in pixels, in the order `edit_media_item()` applies
//! them. Flip asks for no pixels and stays the route's own.

use crate::codec::Error;
use crate::pixels::quarter_turns;

/// One modifier of the route's `modifiers` parameter, the kinds whose
/// arguments are an angle and percentages of the image's size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Modifier {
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    /// `rotate()`: clockwise quarter turns, none of 0.
    Rotate {
        /// The quarters, 1, 2 or 3.
        quarters: u8,
    },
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
    // Negatives cast and are refused by `within`, which compares before
    // it adds, so the two sides below it can never overflow an int.
    if pixels < 1e18 {
        Ok(pixels as i64)
    } else {
        Err(Error::OutOfBounds)
    }
}

/// Whether `from` for `span` pixels is a rectangle `cropImage()` takes:
/// starting at a real pixel, at least one wide, ending within `size`.
fn within(from: i64, span: i64, size: u32) -> bool {
    from >= 0 && span >= 1 && from + span <= i64::from(size)
}

/// `edit_media_item()`'s loop over `modifiers` for an image of `size`:
/// each answered in pixels, in order, with the size each leaves the next
/// to work from. The route's `0 - $args['angle']` into the
/// counter-clockwise editor turns a positive angle clockwise, an angle
/// of none is no operation as PHP leaves it, and a crop whose size is
/// the image's own changes nothing and is skipped, offsets and all. A
/// crop outside the image and an angle that is not a quarter turn are
/// errors.
pub fn resolve(modifiers: &[Modifier], size: (u32, u32)) -> Result<Vec<Operation>, Error> {
    let mut size = size;
    let mut operations = Vec::new();
    for modifier in modifiers {
        match *modifier {
            Modifier::Rotate { angle } => {
                let quarters = quarter_turns(angle)?;
                if quarters != 0 {
                    operations.push(Operation::Rotate { quarters });
                    if quarters % 2 == 1 {
                        size = (size.1, size.0);
                    }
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
                if !within(x, width, size.0) || !within(y, height, size.1) {
                    return Err(Error::OutOfBounds);
                }
                // Within the size, so each fits back into a u32.
                operations.push(Operation::Crop {
                    x: x as u32,
                    y: y as u32,
                    width: width as u32,
                    height: height as u32,
                });
                size = (width as u32, height as u32);
            }
        }
    }
    Ok(operations)
}

#[cfg(test)]
mod tests;
