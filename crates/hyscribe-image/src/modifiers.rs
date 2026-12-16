// SPDX-License-Identifier: AGPL-3.0-or-later

//! The edit route's modifiers (ADR 0015): the list of rotates and crops
//! that `POST /wp/v2/media/<id>/edit` gets, with the image's size, gives
//! the operations in pixels, in the order `edit_media_item()` applies
//! them.

use crate::codec::{Error, Limits};
use crate::pixels::{Turn, plan_turn, turned_size};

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

/// `cropImage()`'s rectangle at `from` for `span` pixels of `size`, the
/// editor's trim: starting at a real pixel, and `None` for a start past
/// the last one. What is asked for is kept while it fits; past the edge
/// only what remains is, and a side of no pixels is all that remains
/// from the start, which is what a crop of no size gives (`crop to
/// nothing` of the edit goldens).
fn trimmed(from: i64, span: i64, size: u32) -> Option<u32> {
    if !(0..i64::from(size)).contains(&from) || span < 0 {
        return None;
    }
    let rest = i64::from(size) - from;
    Some(if span == 0 { rest } else { span.min(rest) } as u32)
}

/// `edit_media_item()`'s loop over `modifiers` for an image of `size`:
/// each answered in pixels, in order, with the size each leaves the next
/// to work from. The route's `0 - $args['angle']` into the
/// counter-clockwise editor turns a positive angle clockwise, an angle
/// of none is no operation as PHP leaves it, and a crop whose size is
/// the image's own changes nothing and is skipped, offsets and all. A
/// crop past the edge is trimmed to what remains; a start outside the
/// image is an error. Any other angle turns the image onto the canvas
/// Imagick makes for it, which must fit the `limits` before anything is
/// allocated, and no finite angle is an error.
pub fn resolve(
    modifiers: &[Modifier],
    size: (u32, u32),
    limits: &Limits,
) -> Result<Vec<Operation>, Error> {
    let mut size = size;
    let mut operations = Vec::new();
    for modifier in modifiers {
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
                let degrees = 360.0 + angle;
                match plan_turn(degrees)? {
                    Turn::Quarters(0) => {}
                    Turn::Quarters(quarters) => {
                        operations.push(Operation::Rotate { quarters });
                        if quarters % 2 == 1 {
                            size = (size.1, size.0);
                        }
                    }
                    Turn::Free => {
                        let turned = turned_size(size, degrees).ok_or(Error::Rotate)?;
                        if !limits.allows_turned(turned, size) {
                            return Err(Error::Rotate);
                        }
                        operations.push(Operation::Turn {
                            degrees,
                            size: turned,
                        });
                        size = turned;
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
                // A start before the first pixel, or a width of none that
                // is not a side, is no crop, as `cropImage()` refuses it.
                let (Some(width), Some(height)) =
                    (trimmed(x, width, size.0), trimmed(y, height, size.1))
                else {
                    return Err(Error::OutOfBounds);
                };
                // Trimmed within the size, so the start fits into a u32.
                let (x, y) = (x as u32, y as u32);
                operations.push(Operation::Crop {
                    x,
                    y,
                    width,
                    height,
                });
                size = (width, height);
            }
        }
    }
    Ok(operations)
}

#[cfg(test)]
mod tests;
