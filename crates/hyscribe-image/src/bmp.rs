// SPDX-License-Identifier: AGPL-3.0-or-later

//! BMP files, read as ImageMagick reads the layouts uploads come in and
//! written as it writes them (a version 5 header, 24 bits a pixel, or 32 with
//! an alpha mask). [`read`] takes the size from the headers and checks the
//! file holds the pixels they name before anything is allocated; the caller
//! holds the size to the image limits before [`Info::pixels`] allocates.

use crate::pixels::Pixels;

/// `BI_RGB`.
const RGB: u32 = 0;
/// `BI_RLE8`.
const RLE8: u32 = 1;
/// `BI_RLE4`.
const RLE4: u32 = 2;
/// `BI_BITFIELDS`.
const BITFIELDS: u32 = 3;
/// `BI_ALPHABITFIELDS`.
const ALPHA_BITFIELDS: u32 = 6;

/// Where the masks of `BI_BITFIELDS` and of the longer headers begin: after
/// the 40 bytes of the version 3 header.
const MASKS_AT: usize = 54;

/// The header size past which ImageMagick calls a file `BMP`; a version 3
/// header (40 bytes) or OS/2's (12) makes it `BMP3` or `BMP2`, for which
/// `WP_Image_Editor_Imagick` knows no MIME type, so its sizes are JPEG.
const VERSION_3: u32 = 40;

/// The MIME type of the sizes WordPress makes of the BMP `bytes`.
pub(crate) fn output_mime(bytes: &[u8]) -> &'static str {
    match le::<4>(bytes, 14) {
        Some(size) if size > VERSION_3 => "image/bmp",
        _ => "image/jpeg",
    }
}

/// The little endian number of `N` bytes (2 or 4) at `at`.
fn le<const N: usize>(bytes: &[u8], at: usize) -> Option<u32> {
    let chunk = bytes.get(at..)?.first_chunk::<N>()?;
    Some(chunk.iter().rev().fold(0, |n, &b| (n << 8) + u32::from(b)))
}

/// Where a pixel's alpha comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Alpha {
    /// It has none.
    No,
    /// Its mask names it, whatever its values.
    Mask,
    /// A 32 bit `BI_RGB` pixel's fourth byte: alpha only if any is not zero,
    /// as ImageMagick reads them.
    Fourth,
}

/// A mask's bits: where they start and how many there are.
type Field = (u32, u32);

/// What a BMP's headers say, checked against the file.
#[derive(Debug)]
pub(crate) struct Info {
    pub(crate) width: u32,
    pub(crate) height: u32,
    top_down: bool,
    bits: u32,
    compression: u32,
    offset: usize,
    /// The palette's entries, as red, green, blue.
    palette: Vec<[u8; 3]>,
    /// The red, green, blue and alpha fields of 16 and 32 bit pixels.
    fields: [Field; 4],
    alpha: Alpha,
}

/// The headers of the BMP `b`, or none for a layout not read: a header
/// other than OS/2's and the version 3 to 5 ones with the two between, a
/// pixel size or compression they do not go with, masks that are not whole
/// runs of bits, or a file shorter than what the headers say it holds.
pub(crate) fn read(b: &[u8]) -> Option<Info> {
    if !b.starts_with(b"BM") {
        return None;
    }
    let offset = usize::try_from(le::<4>(b, 10)?).ok()?;
    let dib = le::<4>(b, 14)?;
    let (width, height, planes, bits, compression, used) = match dib {
        12 => (
            le::<2>(b, 18)?,
            i64::from(le::<2>(b, 20)?),
            le::<2>(b, 22)?,
            le::<2>(b, 24)?,
            RGB,
            0,
        ),
        40 | 52 | 56 | 108 | 124 => (
            le::<4>(b, 18)?,
            i64::from(le::<4>(b, 22)?.cast_signed()),
            le::<2>(b, 26)?,
            le::<2>(b, 28)?,
            le::<4>(b, 30)?,
            le::<4>(b, 46)?,
        ),
        _ => return None,
    };
    let top_down = height.is_negative();
    let height = height.unsigned_abs() as u32;
    let kind_fits = match (bits, compression) {
        (1 | 4 | 8 | 24, RGB) | (16 | 32, RGB | BITFIELDS | ALPHA_BITFIELDS) => true,
        (4, RLE4) | (8, RLE8) => !top_down,
        _ => false,
    };
    // A width is a positive `i32`.
    let sized = width != 0 && width <= i32::MAX as u32 && height != 0;
    if planes != 1 || !sized || !kind_fits || offset > b.len() {
        return None;
    }
    let palette = match bits {
        1 | 4 | 8 => palette(b, 14 + dib as usize, (bits, used), dib == 12)?,
        _ => Vec::new(),
    };
    let mut masks = match bits {
        16 => [0x7c00, 0x03e0, 0x001f, 0],
        _ => [0xff_0000, 0xff00, 0xff, 0],
    };
    if matches!(compression, BITFIELDS | ALPHA_BITFIELDS) {
        // Three masks beside a version 3 header's `BI_BITFIELDS` and in the
        // 52 byte header, four after.
        let count = if dib == 52 || (dib == 40 && compression == BITFIELDS) {
            3
        } else {
            4
        };
        for (n, mask) in masks.iter_mut().enumerate() {
            *mask = match n < count {
                true => le::<4>(b, MASKS_AT + 4 * n)?,
                false => 0,
            };
        }
    }
    let alpha = match (bits, compression) {
        (16 | 32, BITFIELDS | ALPHA_BITFIELDS) if masks[3] != 0 => Alpha::Mask,
        (32, RGB) => Alpha::Fourth,
        _ => Alpha::No,
    };
    let [r, g, bl, a] = masks;
    let fields = [field(r)?, field(g)?, field(bl)?, field(a)?];
    let info = Info {
        width,
        height,
        top_down,
        bits,
        compression,
        offset,
        palette,
        fields,
        alpha,
    };
    let held = matches!(compression, RLE4 | RLE8) || {
        let rows = info.stride() * u64::from(height);
        u128::try_from(b.len() - offset).unwrap_or(u128::MAX) >= u128::from(rows)
    };
    held.then_some(info)
}

/// The palette of `count` entries (`used`, or all of `bits`) at `from`, of
/// three bytes an entry in OS/2's header and four after, as red, green and
/// blue.
fn palette(b: &[u8], from: usize, (bits, used): (u32, u32), os2: bool) -> Option<Vec<[u8; 3]>> {
    let count = if used == 0 { 1 << bits } else { used as usize };
    let entry = if os2 { 3 } else { 4 };
    if count > 1 << bits {
        return None;
    }
    let table = b.get(from..from + count * entry)?;
    let colours = table
        .chunks_exact(entry)
        .filter_map(|e| e.first_chunk::<3>());
    Some(colours.map(|&[b, g, r]| [r, g, b]).collect())
}

/// A mask as its field: where its bits start and how many; none unless they
/// are one run, and `(0, 0)` for no mask.
fn field(mask: u32) -> Option<Field> {
    let shift = mask.trailing_zeros().min(31);
    let width = if mask == 0 {
        0
    } else {
        (mask >> shift).trailing_ones()
    };
    (mask >> shift == mask_of(width)).then_some((shift, width))
}

/// The mask of the low `width` bits, 0 to 32 of them.
fn mask_of(width: u32) -> u32 {
    u32::MAX.checked_shr(32 - width).unwrap_or(0)
}

/// What ImageMagick 7.1 makes of a field of five bits and of six, as PHP's
/// image editor reads a 16 bit BMP (its own rounding, a level off the plain
/// scaling at some values).
const FIVE: [u8; 32] = [
    0, 8, 16, 25, 33, 41, 49, 58, 66, 74, 82, 90, 99, 107, 115, 123, 132, 140, 148, 156, 165, 173,
    181, 189, 198, 206, 214, 222, 231, 239, 247, 255,
];
const SIX: [u8; 64] = [
    0, 4, 8, 12, 16, 20, 24, 28, 32, 37, 40, 45, 49, 53, 57, 61, 65, 69, 73, 77, 81, 85, 89, 93,
    97, 102, 105, 110, 113, 117, 121, 125, 130, 134, 138, 142, 146, 150, 154, 158, 162, 166, 170,
    174, 178, 182, 186, 190, 195, 199, 203, 207, 211, 215, 219, 223, 227, 231, 235, 239, 243, 247,
    251, 255,
];

/// The `width` bits of `v` from `shift` as eight: ImageMagick's level for five
/// and six bits, otherwise the value scaled to 255 and rounded.
fn eight(v: u32, (shift, width): Field) -> u8 {
    let largest = u64::from(mask_of(width));
    let value = u64::from(v >> shift & mask_of(width));
    let index = usize::try_from(value).unwrap_or(0);
    let table: &[u8] = match width {
        5 => &FIVE,
        6 => &SIX,
        _ => &[],
    };
    table.get(index).copied().unwrap_or_else(|| {
        // A field of no bits is 0, and the quotient is at most 255.
        (value * 255 + largest / 2)
            .checked_div(largest)
            .map_or(0, |scaled| scaled as u8)
    })
}

impl Info {
    /// The bytes of a row: its bits, to a multiple of four bytes.
    fn stride(&self) -> u64 {
        (u64::from(self.width) * u64::from(self.bits)).div_ceil(32) * 4
    }

    /// The pixels as red, green and blue, with alpha when the file has it.
    /// The caller holds `width` and `height` to the image limits; `b` is the
    /// file [`read`] took the headers of.
    pub(crate) fn pixels(&self, b: &[u8]) -> Option<Pixels> {
        let (width, height) = (self.width as usize, self.height as usize);
        let data = b.get(self.offset..)?;
        let mut rows: Vec<Vec<[u8; 4]>> = Vec::with_capacity(height);
        match self.compression {
            RLE4 | RLE8 => {
                for indexes in self.run_lengths(data).chunks(width) {
                    rows.push(self.coloured(indexes.iter().copied())?);
                }
            }
            _ => {
                let stride = usize::try_from(self.stride()).unwrap_or(usize::MAX);
                for row in data.chunks_exact(stride).take(height) {
                    rows.push(self.row(row)?);
                }
                if !self.top_down {
                    rows.reverse();
                }
            }
        }
        if rows.len() != height {
            return None;
        }
        let rgba: Vec<u8> = rows.iter().flatten().flatten().copied().collect();
        let alpha = match self.alpha {
            Alpha::Fourth => rows.iter().flatten().any(|p| p[3] != 0),
            alpha => alpha == Alpha::Mask,
        };
        Some(finish(rgba, (self.width, self.height), alpha))
    }

    /// One row of `BI_RGB` and `BI_BITFIELDS` pixels.
    fn row(&self, row: &[u8]) -> Option<Vec<[u8; 4]>> {
        let width = self.width as usize;
        match self.bits {
            24 => {
                let pixels = row.as_chunks::<3>().0.iter().take(width);
                Some(pixels.map(|&[b, g, r]| [r, g, b, 255]).collect())
            }
            16 => {
                let pixels = row.as_chunks::<2>().0.iter().take(width);
                Some(
                    pixels
                        .map(|&p| self.masked(u32::from(u16::from_le_bytes(p))))
                        .collect(),
                )
            }
            32 => {
                let pixels = row.as_chunks::<4>().0.iter().take(width);
                Some(
                    pixels
                        .map(|&p| self.thirty_two(u32::from_le_bytes(p)))
                        .collect(),
                )
            }
            bits => {
                let mask = u8::MAX >> (8 - bits);
                let per = 8 / bits;
                let packed = row
                    .iter()
                    .flat_map(|&byte| (0..per).map(move |i| byte >> (8 - bits * (i + 1)) & mask));
                self.coloured(packed.take(width))
            }
        }
    }

    /// Palette indexes as colours, or none for an index past the palette.
    fn coloured(&self, indexes: impl Iterator<Item = u8>) -> Option<Vec<[u8; 4]>> {
        let colour = |i: u8| {
            let [r, g, b] = *self.palette.get(usize::from(i))?;
            Some([r, g, b, 255])
        };
        indexes.map(colour).collect()
    }

    /// A 32 bit pixel: by its masks, or a `BI_RGB` pixel's blue, green, red
    /// and fourth byte.
    fn thirty_two(&self, v: u32) -> [u8; 4] {
        match self.alpha {
            Alpha::Fourth => [(v >> 16) as u8, (v >> 8) as u8, v as u8, (v >> 24) as u8],
            _ => self.masked(v),
        }
    }

    /// A pixel's red, green, blue and alpha by the masks; opaque without an
    /// alpha mask.
    fn masked(&self, v: u32) -> [u8; 4] {
        let [red, green, blue, alpha] = self.fields;
        let a = match self.alpha {
            Alpha::Mask => eight(v, alpha),
            _ => 255,
        };
        [eight(v, red), eight(v, green), eight(v, blue), a]
    }

    /// The palette indexes of a run length encoded bitmap, one a pixel, in
    /// the order of the image's rows (the file's are from the bottom); what
    /// the runs skip is index 0. A run that ends the data early ends the
    /// bitmap.
    fn run_lengths(&self, data: &[u8]) -> Vec<u8> {
        let (width, height) = (self.width as usize, self.height as usize);
        let mut indexes = vec![0u8; width * height];
        let nibbles = self.compression == RLE4;
        let (mut x, mut file_row, mut at) = (0usize, 0usize, 0usize);
        let mut put = |x: usize, file_row: usize, index: u8| {
            let at = (height - 1 - file_row) * width + x;
            indexes
                .iter_mut()
                .skip(at)
                .take(1)
                .for_each(|to| *to = index);
        };
        // Only the pixels a run has in its row are made: two bytes of a file
        // may name 255 past the edge.
        let within = |n: usize, x: usize| n.min(width.saturating_sub(x));
        while let Some(&[count, value]) = data.get(at..).and_then(<[u8]>::first_chunk::<2>) {
            // Nothing after the last row is of the image.
            if file_row >= height {
                break;
            }
            at += 2;
            let n = usize::from(count);
            let literal = |run: &[u8], i: usize| match nibbles {
                true => run
                    .get(i / 2)
                    .map_or(0, |&byte| byte >> (4 * (1 - i % 2)) & 15),
                false => run.get(i).copied().unwrap_or(0),
            };
            match (count, value) {
                (0, 0) => (x, file_row) = (0, file_row + 1),
                (0, 1) => break,
                (0, 2) => {
                    let [dx, dy] = data
                        .get(at..)
                        .and_then(<[u8]>::first_chunk::<2>)
                        .copied()
                        .unwrap_or([0; 2]);
                    (x, file_row) = (x + usize::from(dx), file_row + usize::from(dy));
                    at += 2;
                }
                (0, absolute) => {
                    let n = usize::from(absolute);
                    let bytes = if nibbles { n.div_ceil(2) } else { n };
                    let run = data.get(at..).unwrap_or_default();
                    for i in 0..within(n, x) {
                        put(x + i, file_row, literal(run, i));
                    }
                    (x, at) = (x + n, at + bytes + bytes % 2);
                }
                _ => {
                    for i in 0..within(n, x) {
                        let index = match nibbles {
                            true => value >> (4 * (1 - i % 2)) & 15,
                            false => value,
                        };
                        put(x + i, file_row, index);
                    }
                    x += n;
                }
            }
        }
        indexes
    }
}

/// `rgba` as the image it is: its grey level where red, green and blue are
/// all equal (ImageMagick writes such a picture as a grey JPEG), else its red,
/// green and blue, and its alpha when the file has it.
fn finish(mut rgba: Vec<u8>, (width, height): (u32, u32), alpha: bool) -> Pixels {
    let grey = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .all(|&[r, g, b, _]| r == g && g == b);
    let keep: &[usize] = match (grey, alpha) {
        (true, false) => &[0],
        (true, true) => &[0, 3],
        (false, false) => &[0, 1, 2],
        (false, true) => &[0, 1, 2, 3],
    };
    let mut to = 0;
    for from in (0..rgba.len()).step_by(4) {
        for &channel in keep {
            rgba.copy_within(from + channel..=from + channel, to);
            to += 1;
        }
    }
    rgba.truncate(to);
    Pixels {
        width,
        height,
        channels: keep.len(),
        data: rgba,
    }
}

/// What ImageMagick writes in a version 5 header after the masks: the colour
/// space `sRGB` (`BGRs`), its CIE endpoints, no gamma, the intent
/// `LCS_GM_IMAGES` and no profile.
const COLOUR_SPACE: [u8; 68] =
    *b"BGRs\x8f\xc2\xf5\x28\x51\xb8\x1e\x15\x1e\x85\xeb\x01\x33\x33\x33\x13\
\x66\x66\x66\x26\x66\x66\x66\x06\x99\x99\x99\x09\x3d\x0a\xd7\x03\x28\x5c\x8f\x32\
\0\0\0\0\0\0\0\0\0\0\0\0\x04\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0";

/// `pixels` as ImageMagick writes a BMP: a 138 byte header (the file's, then
/// a version 5 one), rows from the bottom padded to four bytes, blue, green,
/// red, and alpha with `BI_BITFIELDS`' masks when the image has it. None
/// when the file would pass a 32 bit size.
pub(crate) fn encode(pixels: &Pixels) -> Option<Vec<u8>> {
    let alpha = pixels.has_alpha();
    let per = if alpha { 4 } else { 3 };
    let width = pixels.width as usize;
    let row_len = std::num::NonZeroUsize::new(width * pixels.channels)?;
    let stride = (width * per).div_ceil(4) * 4;
    let size = u32::try_from(stride.checked_mul(pixels.height as usize)?).ok()?;
    let total = size.checked_add(138)?;
    let mut out = Vec::with_capacity(total as usize);
    out.extend(b"BM");
    out.extend(total.to_le_bytes());
    out.extend([0; 4]);
    out.extend(138u32.to_le_bytes());
    out.extend(124u32.to_le_bytes());
    out.extend(pixels.width.to_le_bytes());
    out.extend(pixels.height.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend((per as u16 * 8).to_le_bytes());
    out.extend(if alpha { BITFIELDS } else { RGB }.to_le_bytes());
    out.extend(size.to_le_bytes());
    out.extend([0; 16]);
    for mask in [0xff_0000u32, 0xff00, 0xff, 0xff00_0000] {
        out.extend(mask.to_le_bytes());
    }
    out.extend(COLOUR_SPACE);
    let channels = pixels.channels;
    for row in pixels.data.chunks_exact(row_len.get()).rev() {
        for pixel in row.chunks_exact(channels) {
            let mut p = [0u8; 4];
            for (to, from) in p.iter_mut().zip(pixel) {
                *to = *from;
            }
            let [r, g, b] = if channels < 3 {
                [p[0]; 3]
            } else {
                [p[0], p[1], p[2]]
            };
            out.extend([b, g, r]);
            if alpha {
                out.push(if channels == 2 { p[1] } else { p[3] });
            }
        }
        out.resize(out.len() + stride - width * per, 0);
    }
    Some(out)
}

#[cfg(test)]
mod tests;
