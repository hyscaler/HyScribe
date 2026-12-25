// SPDX-License-Identifier: AGPL-3.0-or-later

//! Decoded pixels and what the editor does to them, as ImageMagick does it
//! for WordPress's Imagick editor: point sampling (`sampleImage()`), the
//! triangle filter of `resizeImage()`, `cropImage()`, quarter turns and
//! mirrors. Eight bits a channel, interleaved;
//! the filters work on floats in the image's own colour space, colour
//! weighted by alpha.

use crate::codec::Error;

/// An image: its size, its channels (1 grey, 2 grey and alpha, 3 RGB,
/// 4 RGBA) and its samples, row by row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pixels {
    /// The width in pixels.
    pub width: u32,
    /// The height in pixels.
    pub height: u32,
    /// Samples per pixel, from 1 to 4.
    pub channels: usize,
    /// `width * height * channels` bytes, 8 bits per sample.
    pub data: Vec<u8>,
}

/// Whether ImageMagick filters across first: unless the image shrinks to
/// 0.265 of its area or less.
fn horizontal_first(from: (u32, u32), to: (u32, u32)) -> bool {
    f64::from(to.0) / f64::from(from.0) * (f64::from(to.1) / f64::from(from.1)) > 0.265
}

/// The size of the picture between the two passes of [`Pixels::resize`],
/// larger than both ends where one side grows as the other shrinks.
pub(crate) fn between(from: (u32, u32), to: (u32, u32)) -> (u32, u32) {
    match horizontal_first(from, to) {
        true => (to.0, from.1),
        false => (from.0, to.1),
    }
}

/// One output sample's source samples and their weights.
struct Contribution {
    start: usize,
    weights: Vec<f32>,
}

/// The triangle filter, `max( 0, 1 - |x| )`.
fn triangle(x: f64) -> f64 {
    (1.0 - x.abs()).max(0.0)
}

/// `MagickEpsilon` of ImageMagick 7: a shear this small is no shear.
const EPSILON: f64 = 1e-12;

/// `DegreesToRadians()`.
fn radians(degrees: f64) -> f64 {
    std::f64::consts::PI * degrees / 180.0
}

/// How `RotateImage()` turns an image, for the `degrees` the editor hands
/// Imagick (`360 - $angle` of `rotate()`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Turn {
    /// A multiple of a quarter turn, as far as the shears tell: this many
    /// clockwise quarters, none of 0.
    Quarters(u8),
    /// Any other angle: the image is distorted onto a canvas that holds it.
    Free,
}

/// `RotateImage()`'s choice for `degrees`: the angle held to a single
/// turn, taken to within 45 degrees of upright, and a turn whose shears
/// are both under [`EPSILON`] a whole number of quarters. No finite angle
/// has no answer, as Imagick fails to allocate a canvas for it.
pub(crate) fn plan_turn(degrees: f64) -> Result<Turn, Error> {
    let mut angle = degrees % 360.0;
    if angle.is_nan() {
        return Err(Error::Rotate);
    }
    if angle < -45.0 {
        angle += 360.0;
    }
    let mut quarters = 0u8;
    while angle > 45.0 {
        angle -= 90.0;
        quarters += 1;
    }
    let shear_x = -(radians(angle) / 2.0).tan();
    let shear_y = radians(angle).sin();
    if shear_x.abs() < EPSILON && shear_y.abs() < EPSILON {
        Ok(Turn::Quarters(quarters % 4))
    } else {
        Ok(Turn::Free)
    }
}

/// The canvas a free turn by `degrees` makes of an image `size`, what
/// `DistortImage()` takes as the best fit: the four corners turned about
/// the centre, their span from the pixel below the least to the pixel at
/// the most, `None` for a canvas no size can hold.
pub(crate) fn turned_size((width, height): (u32, u32), degrees: f64) -> Option<(u32, u32)> {
    let (sin, cos) = radians(degrees).sin_cos();
    let (cx, cy) = (f64::from(width) / 2.0, f64::from(height) / 2.0);
    let corners = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].map(|(x, y)| {
        let (dx, dy) = (x * f64::from(width) - cx, y * f64::from(height) - cy);
        (cx + cos * dx - sin * dy, cy + sin * dx + cos * dy)
    });
    let span = |axis: fn(&(f64, f64)) -> f64| {
        let least = corners.iter().map(axis).fold(f64::INFINITY, f64::min);
        let most = corners.iter().map(axis).fold(f64::NEG_INFINITY, f64::max);
        let pixels = (most + 0.5).floor() - (least - 0.5).floor() + 1.0;
        // At least 2 whatever the angle; not a number past what a size holds.
        (0.0..=f64::from(u32::MAX))
            .contains(&pixels)
            .then_some(pixels as u32)
    };
    Some((span(|c| c.0)?, span(|c| c.1)?))
}

/// The samples ImageMagick weighs about `bisect`. A wider window adds
/// only weights of 0, so mutants that widen it are excluded (`.cargo/mutants.toml`).
fn window(bisect: f64, scale: f64, from: usize) -> (usize, usize) {
    let start = (bisect - scale + 0.5).max(0.0) as usize;
    (start, ((bisect + scale + 0.5) as usize).min(from))
}

/// Each output position's contributions along a side of `from` samples
/// resized to `to`.
fn contributions(from: usize, to: usize) -> Vec<Contribution> {
    let factor = to as f64 / from as f64;
    // filter:support 2.0 widens the window, not the triangle: the weights
    // past its own support, the scale, are 0.
    let scale = (1.0 / factor).max(1.0);
    (0..to)
        .map(|x| {
            // ImageMagick adds 1e-12, which moves only weights of 0.
            let bisect = (x as f64 + 0.5) / factor;
            let (start, stop) = window(bisect, scale, from);
            let weights: Vec<f64> = (start..stop)
                .map(|n| triangle((n as f64 - bisect + 0.5) / scale))
                .collect();
            let density: f64 = weights.iter().sum();
            let weights = weights.iter().map(|w| (w / density) as f32).collect();
            Contribution { start, weights }
        })
        .collect()
}

impl Pixels {
    /// Whether the last channel is alpha.
    pub fn has_alpha(&self) -> bool {
        self.channels.is_multiple_of(2)
    }

    fn row_len(&self) -> usize {
        self.width as usize * self.channels
    }

    /// `sampleImage( $width, $height )`: each output pixel the source pixel
    /// under its centre.
    pub fn sample(&self, width: u32, height: u32) -> Pixels {
        let pick = |x: u32, from: u32, to: u32| {
            ((f64::from(x) + 0.5) * f64::from(from) / f64::from(to)) as usize
        };
        let columns: Vec<usize> = (0..width).map(|x| pick(x, self.width, width)).collect();
        let mut data = Vec::with_capacity(width as usize * height as usize * self.channels);
        for y in 0..height {
            let row = self
                .data
                .chunks(self.row_len())
                .nth(pick(y, self.height, height))
                .unwrap_or_default();
            for &x in &columns {
                data.extend(row.chunks(self.channels).nth(x).unwrap_or_default());
            }
        }
        Pixels {
            width,
            height,
            channels: self.channels,
            data,
        }
    }

    /// `resizeImage( $width, $height, Imagick::FILTER_TRIANGLE, 1 )` with
    /// `filter:support` 2.0: the two passes in ImageMagick's order, the
    /// horizontal first unless the image shrinks to under 0.265 of its area.
    pub fn resize(&self, width: u32, height: u32) -> Pixels {
        let floats = if horizontal_first((self.width, self.height), (width, height)) {
            vertical(&horizontal(self, width), height)
        } else {
            horizontal(&vertical(self, height), width)
        };
        floats.into_pixels()
    }

    /// `cropImage( $width, $height, $x, $y )`, within the image.
    pub fn crop(&self, x: u32, y: u32, width: u32, height: u32) -> Pixels {
        let x = x.min(self.width);
        let y = y.min(self.height);
        let width = width.min(self.width - x);
        let height = height.min(self.height - y);
        let mut data = Vec::with_capacity(width as usize * height as usize * self.channels);
        for row in self
            .data
            .chunks(self.row_len())
            .skip(y as usize)
            .take(height as usize)
        {
            let from = x as usize * self.channels;
            data.extend(
                row.get(from..from + width as usize * self.channels)
                    .unwrap_or_default(),
            );
        }
        Pixels {
            width,
            height,
            channels: self.channels,
            data,
        }
    }

    /// The image with each pixel moved: the pixel at output `(x, y)` is the
    /// source's at `source(x, y)`, on an output `width` by `height`.
    fn moved(&self, width: u32, height: u32, source: impl Fn(u32, u32) -> (u32, u32)) -> Pixels {
        let mut data = Vec::with_capacity(self.data.len());
        for y in 0..height {
            for x in 0..width {
                let (sx, sy) = source(x, y);
                let at = (sy as usize * self.width as usize + sx as usize) * self.channels;
                data.extend(self.data.get(at..at + self.channels).unwrap_or_default());
            }
        }
        Pixels {
            width,
            height,
            channels: self.channels,
            data,
        }
    }

    /// `rotateImage( 'none', $degrees )` clockwise for a quarter, half or
    /// three quarter turn.
    pub fn rotate(&self, quarters: u8) -> Pixels {
        let (w, h) = (self.width, self.height);
        match quarters % 4 {
            1 => self.moved(h, w, |x, y| (y, h - 1 - x)),
            2 => self.moved(w, h, |x, y| (w - 1 - x, h - 1 - y)),
            3 => self.moved(h, w, |x, y| (w - 1 - y, x)),
            _ => self.clone(),
        }
    }

    /// `flipImage()`: upside down.
    pub fn flip(&self) -> Pixels {
        self.moved(self.width, self.height, |x, y| (x, self.height - 1 - y))
    }

    /// `flopImage()`: left to right.
    pub fn flop(&self) -> Pixels {
        self.moved(self.width, self.height, |x, y| (self.width - 1 - x, y))
    }

    /// `rotateImage( 'none', $degrees )` clockwise by an angle that is no
    /// quarter turn, onto a canvas of `size` ([`turned_size`], checked
    /// against the limits by the caller): each pixel of the canvas the
    /// bilinear mix, weighed by alpha, of the four pixels about the one it
    /// comes from, the transparent black of `none` outside the image. The
    /// result has an alpha channel. Imagick's elliptical filter blurs a
    /// little more, so the pixels are close and not equal.
    pub fn turn(&self, degrees: f64, size: (u32, u32)) -> Pixels {
        let (sin, cos) = radians(degrees).sin_cos();
        let channels = if self.has_alpha() {
            self.channels
        } else {
            self.channels + 1
        };
        let colours = channels - 1;
        let centre = |side: u32| (f64::from(side) - 1.0) / 2.0;
        let (from_x, from_y) = (centre(self.width), centre(self.height));
        let (to_x, to_y) = (centre(size.0), centre(size.1));
        let mut data = Vec::with_capacity(size.0 as usize * size.1 as usize * channels);
        for y in 0..size.1 {
            for x in 0..size.0 {
                let (dx, dy) = (f64::from(x) - to_x, f64::from(y) - to_y);
                let at = (from_x + cos * dx + sin * dy, from_y - sin * dx + cos * dy);
                let mut sum = [0.0f64; 4];
                let mut covered = 0.0;
                let (left, top) = (at.0.floor(), at.1.floor());
                for (nx, ny) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                    let weight = (1.0 - (at.0 - left - nx).abs()) * (1.0 - (at.1 - top - ny).abs());
                    let Some(pixel) = self.pixel(left + nx, top + ny) else {
                        continue;
                    };
                    // The sample past the colours is alpha where the source has one.
                    let alpha = pixel
                        .get(colours)
                        .map_or(1.0, |&alpha| f64::from(alpha) / 255.0);
                    covered += weight * alpha;
                    for (total, &value) in sum.iter_mut().zip(pixel.iter().take(colours)) {
                        *total += weight * alpha * f64::from(value);
                    }
                }
                for total in sum.iter().take(colours) {
                    let value = if covered > 1e-9 { total / covered } else { 0.0 };
                    data.push(value.round().clamp(0.0, 255.0) as u8);
                }
                data.push((covered * 255.0).round().clamp(0.0, 255.0) as u8);
            }
        }
        Pixels {
            width: size.0,
            height: size.1,
            channels,
            data,
        }
    }

    /// The samples of the pixel at `(x, y)`, none outside the image.
    fn pixel(&self, x: f64, y: f64) -> Option<&[u8]> {
        let inside = |at: f64, side: u32| at >= 0.0 && at < f64::from(side);
        if !inside(x, self.width) || !inside(y, self.height) {
            return None;
        }
        let from = (y as usize * self.width as usize + x as usize) * self.channels;
        self.data.get(from..from + self.channels)
    }
}

/// Samples as floats, colour premultiplied by alpha.
struct Floats {
    width: usize,
    height: usize,
    channels: usize,
    data: Vec<f32>,
}

/// Samples the filter passes read, colour premultiplied by alpha.
trait Plane {
    /// Width, height and channels.
    fn shape(&self) -> (usize, usize, usize);
    /// The sample at `i`.
    fn at(&self, i: usize) -> f32;
}

impl Plane for Pixels {
    fn shape(&self) -> (usize, usize, usize) {
        (self.width as usize, self.height as usize, self.channels)
    }

    fn at(&self, i: usize) -> f32 {
        let value = f32::from(self.data.get(i).copied().unwrap_or(0));
        let channel = i % self.channels;
        if !self.has_alpha() || channel + 1 == self.channels {
            return value;
        }
        let alpha = self
            .data
            .get(i - channel + self.channels - 1)
            .copied()
            .unwrap_or(0);
        value * f32::from(alpha) / 255.0
    }
}

impl Plane for Floats {
    fn shape(&self) -> (usize, usize, usize) {
        (self.width, self.height, self.channels)
    }

    fn at(&self, i: usize) -> f32 {
        self.data.get(i).copied().unwrap_or(0.0)
    }
}

/// The horizontal pass to `width`.
fn horizontal(source: &impl Plane, width: u32) -> Floats {
    let (from, height, channels) = source.shape();
    let plan = contributions(from, width as usize);
    let mut data = Vec::with_capacity(width as usize * height * channels);
    for y in 0..height {
        for c in &plan {
            for channel in 0..channels {
                let at = |n: usize| source.at((y * from + c.start + n) * channels + channel);
                data.push(c.weights.iter().enumerate().map(|(n, w)| w * at(n)).sum());
            }
        }
    }
    Floats {
        width: width as usize,
        height,
        channels,
        data,
    }
}

/// The vertical pass to `height`.
fn vertical(source: &impl Plane, height: u32) -> Floats {
    let (width, from, channels) = source.shape();
    let plan = contributions(from, height as usize);
    let line = width * channels;
    let mut data = Vec::with_capacity(height as usize * line);
    for c in &plan {
        for i in 0..line {
            let at = |n: usize| source.at((c.start + n) * line + i);
            data.push(c.weights.iter().enumerate().map(|(n, w)| w * at(n)).sum());
        }
    }
    Floats {
        width,
        height: height as usize,
        channels,
        data,
    }
}

impl Floats {
    fn into_pixels(self) -> Pixels {
        let alpha = self.channels.is_multiple_of(2);
        let mut data = Vec::with_capacity(self.data.len());
        for pixel in self.data.chunks(self.channels) {
            let a = if alpha {
                pixel.last().copied().unwrap_or(0.0)
            } else {
                255.0
            };
            for (i, &v) in pixel.iter().enumerate() {
                // Fully transparent: 0 / 0, which the cast to u8 makes 0.
                let v = if alpha && i + 1 < self.channels {
                    v * 255.0 / a
                } else {
                    v
                };
                data.push(v.round().clamp(0.0, 255.0) as u8);
            }
        }
        Pixels {
            width: self.width as u32,
            height: self.height as u32,
            channels: self.channels,
            data,
        }
    }
}

#[cfg(test)]
mod tests;
