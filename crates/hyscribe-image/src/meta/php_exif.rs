// SPDX-License-Identifier: AGPL-3.0-or-later

//! What PHP's `exif_read_data()` reads of a JPEG, for the fields
//! `wp_read_image_metadata()` uses: the marker scan, the EXIF block's
//! directories with PHP's aborts (fields read before an abort count), and
//! the values it makes of each type. Bounded: a directory is walked at most
//! [`STEPS`] entries in all, only the last entry of each wanted tag is kept
//! raw, and a value is made when asked for, within [`WORK_FACTOR`] times the
//! file.

use std::cell::{Cell, OnceCell};

/// Entries read in all, for hostile blocks whose directories point at each
/// other; PHP's own limit is the nesting alone.
const STEPS: u32 = 100_000;

/// A value as PHP's `exif_read_data()` gives it.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Pv {
    Null,
    Str(Vec<u8>),
    Int(i64),
    Float(f64),
    Arr(Vec<Pv>),
}

impl Pv {
    /// PHP's `empty()`.
    pub(super) fn is_empty(&self) -> bool {
        match self {
            Pv::Null => true,
            Pv::Str(s) => s.is_empty() || s == b"0",
            Pv::Int(n) => *n == 0,
            Pv::Float(f) => *f == 0.0,
            Pv::Arr(a) => a.is_empty(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Ifd0,
    Exif,
    Gps,
    Interop,
    Thumb,
}

/// The tags `wp_read_image_metadata()` reads, and the two Windows ones.
const WANTED: [u16; 13] = [
    0x010E, 0x013B, 0x8298, 0x0110, 0x9004, 0x9286, 0x829D, 0x920A, 0x829A, 0x8827, 0x0112, 0x9C9C,
    0x9C9D,
];

/// Tags PHP refuses with no components, in the main directories.
const NOT_EMPTY: [u16; 8] = [
    0x829D, 0x9201, 0x9202, 0x9205, 0x9206, 0xA002, 0xA20E, 0xA210,
];

/// Bytes of each TIFF format; a format out of range is a byte.
const SIZES: [u64; 14] = [1, 1, 1, 2, 4, 8, 1, 1, 2, 4, 8, 4, 8, 1];

/// The first `N` bytes of `bytes`, zeros past its end.
fn word<const N: usize>(bytes: &[u8]) -> [u8; N] {
    bytes
        .get(..N)
        .and_then(|head| head.try_into().ok())
        .unwrap_or([0; N])
}

/// Items of an array value that are made; the reader looks at whether it
/// is one and at its first items.
pub(super) const ITEMS: usize = 16;

/// Bytes of a file's values made in all, as a multiple of its length: each
/// wanted tag is made once, from a value that lies inside the file.
const WORK_FACTOR: usize = WANTED.len();

/// One wanted entry as read: the value stays raw until it is asked for.
struct Event<'a> {
    section: Section,
    tag: u16,
    format: u16,
    count: u32,
    little: bool,
    raw: &'a [u8],
    value: OnceCell<Pv>,
}

/// What was read, the last entry of each wanted tag in each place.
#[derive(Default)]
pub(super) struct Exif<'a> {
    events: Vec<Event<'a>>,
    file_len: usize,
    work: Cell<usize>,
}

impl Exif<'_> {
    fn event(&self, tag: u16) -> Option<&Event<'_>> {
        let find = |section| {
            self.events
                .iter()
                .rev()
                .find(|e| e.tag == tag && e.section == section)
        };
        if matches!(tag, 0x9286 | 0x9C9C | 0x9C9D) {
            self.events.iter().rev().find(|e| e.tag == tag)
        } else {
            find(Section::Exif).or_else(|| find(Section::Ifd0))
        }
    }

    /// `$exif[name]`: the EXIF directory's value over the main one's. The
    /// computed `UserComment` and the Windows tags are the last read. An
    /// array has its first [`ITEMS`] items.
    pub(super) fn get(&self, tag: u16) -> Option<&Pv> {
        let event = self.event(tag)?;
        Some(event.value.get_or_init(|| {
            let (value, touched) = decode(event);
            self.work.set(self.work.get() + touched);
            debug_assert!(self.work.get() <= WORK_FACTOR * self.file_len);
            value
        }))
    }

    /// How many items the tag's array has.
    pub(super) fn count(&self, tag: u16) -> u32 {
        self.event(tag).map_or(0, |e| e.count)
    }

    /// Bytes of values made so far, at most [`WORK_FACTOR`] times the file.
    #[cfg(test)]
    fn work(&self) -> (usize, usize) {
        (self.work.get(), self.file_len)
    }
}

struct Walk<'a> {
    file: &'a [u8],
    tiff: usize,
    avail: u64,
    little: bool,
    steps: u32,
    out: Exif<'a>,
}

/// `exif_read_data()` of the JPEG `b`: nothing where PHP gives `false`,
/// as a damaged marker scan does.
pub(super) fn read(b: &[u8]) -> Exif<'_> {
    scan(b).unwrap_or_default()
}

fn scan(b: &[u8]) -> Option<Exif<'_>> {
    if b.get(..2)? != [0xFF, 0xD8] {
        return None;
    }
    let mut at = 2;
    let mut exif = Exif {
        file_len: b.len(),
        ..Exif::default()
    };
    let mut found = false;
    let mut corrected = false;
    loop {
        let marker = loop {
            let byte = *b.get(at)?;
            at += 1;
            if byte != 0xFF {
                break byte;
            }
        };
        let length = usize::from(u16::from_be_bytes([*b.get(at)?, *b.get(at + 1)?]));
        let end = at + length;
        if length < 2 || end > b.len() {
            return None;
        }
        if matches!(marker, 0xDA | 0xD9) {
            return Some(exif);
        }
        let header = b.get(at + 2..at + 8);
        let room = length.checked_sub(8);
        if let (0xE1, false, Some(room), Some(b"Exif\0\0")) = (marker, found, room, header) {
            let mut walk = Walk {
                file: b,
                tiff: at + 8,
                avail: room as u64,
                little: false,
                steps: STEPS,
                out: exif,
            };
            found = walk.tiff_header();
            exif = walk.out;
        }
        at = end;
        // PHP skips up to two stray bytes after a comment, once.
        if marker == 0xFE && !corrected {
            let stray = b
                .get(at..)
                .unwrap_or_default()
                .iter()
                .take(2)
                .take_while(|&&byte| byte != 0xFF)
                .count();
            at += stray;
            corrected = stray > 0;
        }
    }
}

impl Walk<'_> {
    fn u16_at(&self, at: usize) -> Option<u16> {
        let bytes = [*self.file.get(at)?, *self.file.get(at + 1)?];
        Some(if self.little {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        })
    }

    fn u32_at(&self, at: usize) -> Option<u32> {
        let bytes: [u8; 4] = self.file.get(at..at + 4)?.try_into().ok()?;
        Some(if self.little {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        })
    }

    /// Validates the TIFF header as PHP does and walks the main directory;
    /// whether it was one PHP takes (a later EXIF segment is then ignored).
    fn tiff_header(&mut self) -> bool {
        if self.avail < 8 {
            return false;
        }
        self.little = match self.file.get(self.tiff..self.tiff + 2) {
            Some(b"II") => true,
            Some(b"MM") => false,
            _ => return false,
        };
        if self.u16_at(self.tiff + 2) != Some(0x2A) {
            return false;
        }
        let Some(offset) = self.u32_at(self.tiff + 4) else {
            return false;
        };
        if offset < 8 || u64::from(offset) > self.avail {
            return false;
        }
        self.ifd(offset, Section::Ifd0, 0);
        true
    }

    /// One directory; `false` where PHP aborts it, which ends its parents
    /// too.
    fn ifd(&mut self, offset: u32, section: Section, depth: u32) -> bool {
        let offset = u64::from(offset);
        let at = self.tiff + offset as usize;
        let Some(count) = self.u16_at(at) else {
            return false;
        };
        let after = offset + 2 + 12 * u64::from(count);
        // PHP meets its nesting limit at the first entry of a directory.
        if after > self.avail || depth > 10 && count > 0 {
            return false;
        }
        for n in 0..usize::from(count) {
            if self.steps == 0 {
                return false;
            }
            self.steps -= 1;
            if !self.entry(at + 2 + 12 * n, section, depth) {
                return false;
            }
        }
        // The next directory is read only where it is followed.
        if !matches!(section, Section::Ifd0 | Section::Interop) {
            return true;
        }
        // Without room for it there is no next directory.
        let next = if after + 4 > self.avail {
            0
        } else {
            self.u32_at(self.tiff + after as usize).unwrap_or(0)
        };
        if next == 0 {
            return true;
        }
        let followed = u64::from(next) <= self.avail && self.ifd(next, Section::Thumb, depth);
        followed || section == Section::Ifd0
    }

    fn entry(&mut self, at: usize, section: Section, depth: u32) -> bool {
        let (Some(tag), Some(format), Some(count)) =
            (self.u16_at(at), self.u16_at(at + 2), self.u32_at(at + 4))
        else {
            return false;
        };
        let size = SIZES
            .get(usize::from(format))
            .copied()
            .filter(|_| (1..=13).contains(&format))
            .unwrap_or(1);
        let bytes = u64::from(count) * size;
        if bytes >= 0x8000_0000 {
            return false;
        }
        let place = if bytes > 4 {
            let Some(offset) = self.u32_at(at + 8) else {
                return false;
            };
            self.tiff + offset as usize
        } else {
            at + 8
        };
        let main = matches!(section, Section::Ifd0 | Section::Exif);
        if place
            .checked_add(bytes as usize)
            .is_none_or(|end| end > self.file.len())
        {
            return false;
        }
        if count == 0
            && NOT_EMPTY.contains(&tag)
            && matches!(section, Section::Ifd0 | Section::Exif | Section::Thumb)
        {
            return false;
        }
        if main && matches!(tag, 0x8769 | 0x8825 | 0xA005) {
            let Some(pointer) = (count != 0).then(|| self.u32_at(place)).flatten() else {
                return false;
            };
            let inner = match tag {
                0x8769 => Section::Exif,
                0x8825 => Section::Gps,
                _ => Section::Interop,
            };
            return u64::from(pointer) <= self.avail && self.ifd(pointer, inner, depth + 1);
        }
        if main && WANTED.contains(&tag) {
            let Some(raw) = self.file.get(place..place + bytes as usize) else {
                return false;
            };
            let special = matches!(tag, 0x9286 | 0x9C9C | 0x9C9D);
            self.out
                .events
                .retain(|e| e.tag != tag || (!special && e.section != section));
            self.out.events.push(Event {
                section,
                tag,
                format,
                count,
                little: self.little,
                raw,
                value: OnceCell::new(),
            });
        }
        true
    }
}

/// The value of an entry and the bytes it took to make.
fn decode(event: &Event<'_>) -> (Pv, usize) {
    let Event {
        tag,
        format,
        count,
        little,
        raw,
        ..
    } = *event;
    match tag {
        0x9286 => return (Pv::Str(user_comment(raw, little)), raw.len()),
        0x9C9C | 0x9C9D => return (Pv::Str(until_nul(&ucs2_latin9(raw, little))), raw.len()),
        _ => {}
    }
    if count == 0 {
        return (Pv::Null, 0);
    }
    let each = |width: usize, make: &dyn Fn(&[u8]) -> Pv| {
        let mut items: Vec<Pv> = raw.chunks_exact(width).take(ITEMS).map(make).collect();
        let touched = items.len() * width;
        let value = if items.len() == 1 {
            items.remove(0)
        } else {
            Pv::Arr(items)
        };
        (value, touched)
    };
    let u16v = |c: &[u8]| {
        let pair = word::<2>(c);
        if little {
            u16::from_le_bytes(pair)
        } else {
            u16::from_be_bytes(pair)
        }
    };
    let u32v = |c: &[u8]| {
        let quad = word::<4>(c);
        if little {
            u32::from_le_bytes(quad)
        } else {
            u32::from_be_bytes(quad)
        }
    };
    let second = |c: &[u8]| u32v(c.get(4..).unwrap_or_default());
    match format {
        2 => (Pv::Str(until_nul(raw)), raw.len()),
        3 => each(2, &|c| Pv::Int(i64::from(u16v(c)))),
        8 => each(2, &|c| Pv::Int(i64::from(u16v(c) as i16))),
        4 | 9 => each(4, &|c| Pv::Int(i64::from(u32v(c) as i32))),
        5 => each(8, &|c| {
            Pv::Str(format!("{}/{}", u32v(c), second(c)).into_bytes())
        }),
        10 => each(8, &|c| {
            Pv::Str(format!("{}/{}", u32v(c) as i32, second(c) as i32).into_bytes())
        }),
        11 => each(4, &|c| {
            Pv::Float(f64::from(f32::from_le_bytes(word::<4>(c))))
        }),
        12 => each(8, &|c| Pv::Float(f64::from_le_bytes(word::<8>(c)))),
        _ => (Pv::Str(raw.to_vec()), raw.len()),
    }
}

/// `$exif['COMPUTED']['UserComment']`, by the 8 byte character code.
fn user_comment(raw: &[u8], little: bool) -> Vec<u8> {
    let Some((code, text)) = raw.split_at_checked(8) else {
        return until_nul(raw);
    };
    match code {
        b"ASCII\0\0\0" | [0, 0, 0, 0, 0, 0, 0, 0] => until_nul(text),
        b"UNICODE\0" => match text {
            [0xFE, 0xFF, rest @ ..] => ucs2_latin9(rest, false),
            [0xFF, 0xFE, rest @ ..] => ucs2_latin9(rest, true),
            _ => ucs2_latin9(text, little),
        },
        b"JIS\0\0\0\0\0" => text.to_vec(),
        _ => until_nul(raw),
    }
}

fn until_nul(bytes: &[u8]) -> Vec<u8> {
    bytes.split(|&b| b == 0).next().unwrap_or_default().to_vec()
}

/// PHP's conversion of UCS-2 to ISO-8859-15: what is not in it, and an odd
/// last byte, becomes `?`.
fn ucs2_latin9(raw: &[u8], little: bool) -> Vec<u8> {
    let mut out: Vec<u8> = raw
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&pair| {
            let unit = if little {
                u16::from_le_bytes(pair)
            } else {
                u16::from_be_bytes(pair)
            };
            match unit {
                0xA4 | 0xA6 | 0xA8 | 0xB4 | 0xB8 | 0xBC | 0xBD | 0xBE => b'?',
                0..=0xFF => unit as u8,
                0x20AC => 0xA4,
                0x0160 => 0xA6,
                0x0161 => 0xA8,
                0x017D => 0xB4,
                0x017E => 0xB8,
                0x0152 => 0xBC,
                0x0153 => 0xBD,
                0x0178 => 0xBE,
                _ => b'?',
            }
        })
        .collect();
    if raw.len() % 2 == 1 {
        out.push(b'?');
    }
    out
}

#[cfg(test)]
mod tests;
