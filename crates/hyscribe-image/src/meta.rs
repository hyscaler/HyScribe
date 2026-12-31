// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_read_image_metadata()`: the `image_meta` WordPress stores, from the
//! IPTC (HyScribe's reader), EXIF (`php_exif.rs`, which reads as PHP's
//! `exif_read_data()` does, for JPEG) and XMP of an upload, each value a
//! string after `wp_kses_post_deep()`. A damaged EXIF block gives the
//! fields read before the damage. What would end in a PHP `TypeError` (a
//! text field of several values) is [`Unported`]. XMP alternative text is
//! read by `xmp.rs`.

use exif::{In, Reader, Value as Exif};
use hyscribe_phpser::{Key, Value, float_to_string, php_trim};
use hyscribe_render::date::strtotime;
use hyscribe_render::kses::wp_kses_post;

use crate::header::{ImageSize, ImageType};
use crate::iptc::iptcparse;

mod php_exif;
mod xmp;
use php_exif::Pv;

/// What HyScribe does not read as PHP reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unported;

/// PHP's `empty()` of a string.
fn empty(text: &[u8]) -> bool {
    text.is_empty() || text == b"0"
}

/// The first JPEG `APP1` segment holding EXIF, without its `Exif` header.
fn exif_segment(b: &[u8]) -> Option<&[u8]> {
    exif_range(b).and_then(|range| b.get(range))
}

/// Where [`exif_segment`] is.
fn exif_range(b: &[u8]) -> Option<std::ops::Range<usize>> {
    let mut at = 2;
    loop {
        let (0xFF, marker) = (*b.get(at)?, *b.get(at + 1)?) else {
            return None;
        };
        if matches!(marker, 0xD9 | 0xDA) {
            return None;
        }
        let length = usize::from(u16::from_be_bytes([*b.get(at + 2)?, *b.get(at + 3)?]));
        // The TIFF block within its segment, as PHP reads it.
        let end = at + 2 + length;
        let segment = b.get(at + 4..end)?;
        if marker == 0xE1 && segment.starts_with(b"Exif\0\0") {
            return Some(at + 10..end);
        }
        at = end;
    }
}

fn unsigned(value: &Exif) -> Result<u32, Unported> {
    match value {
        Exif::Short(v) => match v.as_slice() {
            [v] => Ok(u32::from(*v)),
            _ => Err(Unported),
        },
        _ => Err(Unported),
    }
}

/// What `exif_read_data()` gives as the `Orientation` of the JPEG `b`: the
/// primary IFD's one short number, none where it is 0, missing or not a
/// short, or where the EXIF block cannot be read. Nothing else in the block
/// matters to it, so a field `read_exif` does not port does not stop it.
pub(crate) fn exif_orientation(b: &[u8]) -> Option<u32> {
    let exif = Reader::new().read_raw(exif_segment(b)?.to_vec()).ok()?;
    let field = exif
        .fields()
        .find(|field| field.ifd_num == In::PRIMARY && field.tag.number() == 0x0112)?;
    unsigned(&field.value).ok().filter(|&n| n != 0)
}

/// The JPEG `b`'s `APP1` and `APP13` segments, whole: its EXIF, XMP and
/// IPTC, which the editor's `strip_meta()` keeps.
pub(crate) fn metadata_segments(b: &[u8]) -> Vec<u8> {
    let mut kept = Vec::new();
    let mut at = 2;
    while let Some(&[0xFF, marker, high, low]) = b.get(at..at + 4) {
        let length = usize::from(u16::from_be_bytes([high, low]));
        // The scan ends the headers, and a segment holds its own length.
        if marker == 0xDA || length < 2 {
            break;
        }
        let Some(segment) = b.get(at..at + 2 + length) else {
            break;
        };
        if matches!(marker, 0xE1 | 0xED) {
            kept.extend_from_slice(segment);
        }
        at += segment.len();
    }
    kept
}

/// Sets the orientation of the JPEG `b`'s EXIF block to upright, where its
/// first directory has one: the entry's two byte number.
pub(crate) fn reset_orientation(b: &mut [u8]) {
    if let Some((at, little)) = orientation_at(b)
        && let Some(value) = b.get_mut(at..at + 2)
    {
        value.copy_from_slice(if little { &[1, 0] } else { &[0, 1] });
    }
}

/// Where the JPEG `b`'s EXIF orientation is, and whether its numbers are
/// little endian.
fn orientation_at(b: &[u8]) -> Option<(usize, bool)> {
    let range = exif_range(b)?;
    let start = range.start;
    let tiff = b.get(range).unwrap_or_default();
    let little = tiff.starts_with(b"II");
    let number = |at: usize, bytes: usize| {
        let field = tiff.get(at..at.saturating_add(bytes))?;
        let digit = |n: usize, &b: &u8| n * 256 + usize::from(b);
        Some(match little {
            true => field.iter().rev().fold(0, digit),
            false => field.iter().fold(0, digit),
        })
    };
    let directory = number(4, 4)?;
    let entries = number(directory, 2)?;
    let entry = (0..entries)
        .map(|n| directory + 2 + 12 * n)
        .find(|&at| number(at, 2) == Some(0x0112))?;
    // The number lies in the block whole, or it is not one of its own.
    number(entry + 8, 2)?;
    Some((start + entry + 8, little))
}

/// `strtotime()` of IPTC's `CCYYMMDD HHMMSS` and EXIF's
/// `YYYY-MM-DD HH:MM:SS`, `None` for `false`.
fn timestamp(text: &[u8]) -> Result<Option<i64>, Unported> {
    let iso = match *text {
        // Any other text in this shape fails strtotime() both ways.
        [y1, y2, y3, y4, m1, m2, d1, d2, b' ', h1, h2, i1, i2, s1, s2] => {
            vec![
                y1, y2, y3, y4, b'-', m1, m2, b'-', d1, d2, b' ', h1, h2, b':', i1, i2, b':', s1,
                s2,
            ]
        }
        // The time zone IPTC writes after the time.
        [
            y1,
            y2,
            y3,
            y4,
            m1,
            m2,
            d1,
            d2,
            b' ',
            h1,
            h2,
            i1,
            i2,
            s1,
            s2,
            sign @ (b'+' | b'-'),
            z1,
            z2,
            z3,
            z4,
        ] => vec![
            y1, y2, y3, y4, b'-', m1, m2, b'-', d1, d2, b' ', h1, h2, b':', i1, i2, b':', s1, s2,
            sign, z1, z2, b':', z3, z4,
        ],
        _ => text.to_vec(),
    };
    let iso = String::from_utf8(iso).map_err(|_| Unported)?;
    strtotime(&iso).map(Some).ok_or(Unported)
}

/// `utf8_encode()` where the text is not valid UTF-8.
fn utf8(text: Vec<u8>) -> Vec<u8> {
    match String::from_utf8(text) {
        Ok(text) => text.into_bytes(),
        Err(err) => err
            .into_bytes()
            .iter()
            .map(|&b| char::from(b))
            .collect::<String>()
            .into_bytes(),
    }
}

/// `(string) $value` of a scalar, `None` for the array of several values.
fn scalar_text(value: &Pv) -> Option<Vec<u8>> {
    match value {
        Pv::Str(text) => Some(text.clone()),
        Pv::Int(n) => Some(n.to_string().into_bytes()),
        Pv::Float(f) => Some(float_to_string(*f).into_bytes()),
        Pv::Arr(_) => None,
    }
}

/// `trim( $value )` of a value PHP reads: a number is its text, and the
/// array of several values is the `TypeError` WordPress dies of.
fn trimmed(value: &Pv) -> Result<Vec<u8>, Unported> {
    let text = scalar_text(value).ok_or(Unported)?;
    Ok(php_trim(&text).to_vec())
}

/// `(string) $value` of a scalar; an array is read as empty.
fn plain(value: &Pv) -> Vec<u8> {
    scalar_text(value).unwrap_or_default()
}

/// `trim( $exif[ tag ] )` where the field is not empty.
fn exif_text(exif: &php_exif::Exif<'_>, tag: u16) -> Result<Option<Vec<u8>>, Unported> {
    exif.get(tag)
        .filter(|value| !value.is_empty())
        .map(trimmed)
        .transpose()
}

/// [`exif_text`] of a tag that is always one text: the user comment and the
/// Windows comment and author.
fn exif_string(exif: &php_exif::Exif<'_>, tag: u16) -> Option<Vec<u8>> {
    let value = exif.get(tag).filter(|value| !value.is_empty())?;
    Some(php_trim(&plain(value)).to_vec())
}

/// `wp_exif_frac2dec()` of a scalar.
fn frac2dec(value: &Pv) -> f64 {
    let number = |text: &[u8]| {
        let value = Value::String(text.to_vec());
        value.is_numeric().then(|| value.to_float())
    };
    match value {
        Pv::Int(n) => *n as f64,
        Pv::Float(f) => *f,
        Pv::Str(text) if text.iter().filter(|&&b| b == b'/').count() != 1 => {
            number(text).unwrap_or(0.0)
        }
        Pv::Str(text) => {
            let mut parts = text.split(|&b| b == b'/');
            match (parts.next().and_then(number), parts.next().and_then(number)) {
                (Some(num), Some(denom)) if denom != 0.0 => num / denom,
                _ => 0.0,
            }
        }
        _ => 0.0,
    }
}

/// `(string) $exif[ tag ]`, as `wp_exif_frac2dec()` makes of a scalar, for
/// the focal length and the exposure time; `Array` for several values.
fn fraction_text(value: &Pv) -> String {
    match value {
        Pv::Arr(_) => "Array".into(),
        value => float_to_string(frac2dec(value)),
    }
}

/// PHP 8.4's `round( $n, 2 )`, of the shortest decimal the number prints as.
fn round2(n: f64) -> f64 {
    if !n.is_finite() || n.abs() >= 1e15 {
        return n;
    }
    let text = format!("{}", n.abs());
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let mut digits: Vec<u8> = whole.bytes().chain(fraction.bytes().take(2)).collect();
    let fraction_digits = fraction.len().min(2);
    digits.extend(std::iter::repeat_n(b'0', 2 - fraction_digits));
    let up = fraction.as_bytes().get(2).is_some_and(|&d| d >= b'5');
    let cents: u64 = String::from_utf8_lossy(&digits).parse().unwrap_or(0) + u64::from(up);
    let rounded = cents as f64 / 100.0;
    if n < 0.0 { -rounded } else { rounded }
}

/// `strtotime( "$y-$m-$d $time" )` of the parts of an EXIF date, `None`
/// for `false`, [`Unported`] for a shape not checked against PHP.
fn exif_timestamp(text: &[u8]) -> Result<Option<i64>, Unported> {
    let text = php_trim(text);
    let mut parts = text.split(|&b| b == b' ');
    let (date, time) = (
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
    );
    let mut ymd = date.split(|&b| b == b':');
    let mut part = || ymd.next().unwrap_or_default();
    let (y, m, d) = (part(), part(), part());
    let digits = |p: &[u8]| p.iter().all(u8::is_ascii_digit);
    let number = |p: &[u8]| p.iter().fold(0i64, |n, &b| n * 10 + i64::from(b - b'0'));
    // A date with dashes, slashes or dots has no colon to split on, so the
    // string PHP reads is `"2024-05-06-- 07:08:09"`, which is no date.
    if m.is_empty() && d.is_empty() && separated(y) {
        return Ok(None);
    }
    if ![y, m, d].into_iter().all(|p| digits(p) && p.len() <= 4) {
        return Err(Unported);
    }
    if y.is_empty() && m.is_empty() || !y.is_empty() && d.is_empty() {
        return Ok(None);
    }
    if y.is_empty() || m.is_empty() || y.len() == 3 || m.len() > 2 || d.len() > 2 {
        return Err(Unported);
    }
    let (mut year, month, day) = (number(y), number(m), number(d));
    if matches!(y.len(), 1 | 2) {
        year += if year < 70 { 2000 } else { 1900 };
    }
    if month > 12 || day > 31 {
        return Ok(None);
    }
    let seconds = match time_of_day(time)? {
        Some(seconds) => seconds,
        None => return Ok(None),
    };
    let months = year * 12 + month - 1;
    let days = days_from_civil(months.div_euclid(12), months.rem_euclid(12) + 1, 1) + day - 1;
    Ok(Some(days * 86_400 + seconds))
}

/// Three numbers of up to four digits with the same `-`, `/` or `.` between.
fn separated(text: &[u8]) -> bool {
    let Some(&sep) = text.iter().find(|b| matches!(b, b'-' | b'/' | b'.')) else {
        return false;
    };
    let groups: Vec<&[u8]> = text.split(|&b| b == sep).collect();
    groups.len() == 3
        && groups
            .iter()
            .all(|g| (1..=4).contains(&g.len()) && g.iter().all(u8::is_ascii_digit))
}

/// The seconds of `H:M:S` or `H:M` as PHP reads them, `None` for a time
/// it refuses, midnight for none.
fn time_of_day(time: &[u8]) -> Result<Option<i64>, Unported> {
    if time.is_empty() {
        return Ok(Some(0));
    }
    if !time.iter().all(|&b| b.is_ascii_digit() || b == b':') {
        return Err(Unported);
    }
    let fields: Vec<&[u8]> = time.split(|&b| b == b':').collect();
    let ok = (2..=3).contains(&fields.len()) && fields.iter().all(|f| (1..=2).contains(&f.len()));
    if !ok {
        let refused = fields.len() != 1 || time.len() <= 2;
        return if refused { Ok(None) } else { Err(Unported) };
    }
    let n = |f: Option<&&[u8]>| {
        f.map_or(0, |f| {
            f.iter().fold(0i64, |n, &b| n * 10 + i64::from(b - b'0'))
        })
    };
    let (h, i, s) = (n(fields.first()), n(fields.get(1)), n(fields.get(2)));
    Ok((h <= 24 && i <= 59 && s <= 60).then_some(h * 3600 + i * 60 + s))
}

/// Days from 1970-01-01 to the proleptic Gregorian date.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// What the site gives the metadata reader: the host of the uploads URL,
/// which `wp_kses_post()` checks embedded PDFs against, and `get_locale()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteText {
    /// The uploads URL's host.
    pub upload_host: Vec<u8>,
    /// The site's locale.
    pub locale: Vec<u8>,
}

impl Default for SiteText {
    fn default() -> SiteText {
        SiteText {
            upload_host: Vec::new(),
            locale: b"en_US".to_vec(),
        }
    }
}

/// `wp_read_image_metadata( $file )` of the upload `b`, whose size and
/// type `wp_getimagesize()` gave.
pub fn wp_read_image_metadata(
    b: &[u8],
    size: &ImageSize<'_>,
    site: &SiteText,
) -> Result<Vec<(Key, Value)>, Unported> {
    let upload_host = &site.upload_host[..];
    let mut title = Vec::new();
    let mut caption = Vec::new();
    let mut credit = Vec::new();
    let mut copyright = Vec::new();
    let mut created: Option<i64> = Some(0);
    let mut keywords: Vec<Vec<u8>> = Vec::new();
    if let Some(iptc) = size.app13.and_then(iptcparse) {
        let first = |key: &str| {
            iptc.iter()
                .find(|(k, _)| k == key)
                .and_then(|(_, values)| values.first().copied())
                .unwrap_or_default()
        };
        if !empty(first("2#105")) {
            title = php_trim(first("2#105")).to_vec();
        } else if !empty(first("2#005")) {
            title = php_trim(first("2#005")).to_vec();
        }
        if !empty(first("2#120")) {
            caption = php_trim(first("2#120")).to_vec();
            if empty(&title) && caption.len() < 80 {
                title.clone_from(&caption);
            }
        }
        if !empty(first("2#110")) {
            credit = php_trim(first("2#110")).to_vec();
        } else if !empty(first("2#080")) {
            credit = php_trim(first("2#080")).to_vec();
        }
        if !empty(first("2#055")) && !empty(first("2#060")) {
            created = timestamp(&[first("2#055"), b" ", first("2#060")].concat())?;
        }
        if !empty(first("2#116")) {
            copyright = php_trim(first("2#116")).to_vec();
        }
        if let Some((_, values)) = iptc
            .iter()
            .find(|(k, values)| k == "2#025" && !empty(values.first().copied().unwrap_or_default()))
        {
            keywords = values.iter().map(|v| v.to_vec()).collect();
        }
    }
    let alt = xmp::alt_text(b, &site.locale)?;
    let (mut aperture, mut camera, mut focal, mut iso, mut shutter) = (
        "0".to_string(),
        Vec::new(),
        "0".to_string(),
        b"0".to_vec(),
        "0".to_string(),
    );
    let mut orientation = Value::String(b"0".to_vec());
    if size.kind == ImageType::Jpeg {
        let exif = php_exif::read(b);
        let description = exif_text(&exif, 0x010E)?.unwrap_or_default();
        let mut comment = exif_string(&exif, 0x9286).unwrap_or_default();
        // PHP gives a comment shorter than its code as the bare code.
        if matches!(&comment[..], b"ASCII" | b"UNICODE" | b"JIS") {
            comment.clear();
        }
        if !empty(&description) {
            if empty(&title) && description.len() < 80 {
                title.clone_from(&description);
            }
            if empty(&caption) && !empty(&comment) {
                caption = if !empty(&title) && description == title {
                    comment.clone()
                } else if description == comment {
                    description.clone()
                } else {
                    php_trim(&[&description[..], b" ", &comment].concat()).to_vec()
                };
            }
            if empty(&caption) {
                caption.clone_from(&description);
            }
        } else if empty(&caption) && !empty(&comment) {
            caption.clone_from(&comment);
            if empty(&title) && comment.len() < 80 {
                title.clone_from(&comment);
            }
        } else if empty(&caption)
            && let Some(comments) = exif_string(&exif, 0x9C9C)
        {
            caption = comments;
        }
        if empty(&credit) {
            if let Some(artist) = exif_text(&exif, 0x013B)? {
                credit = artist;
            } else if let Some(author) = exif_string(&exif, 0x9C9D) {
                credit = author;
            }
        }
        if empty(&copyright)
            && let Some(text) = exif_text(&exif, 0x8298)?
        {
            copyright = text;
        }
        // An empty or several values read as 0, which is the default.
        if let Some(f) = exif.get(0x829D) {
            aperture = float_to_string(round2(frac2dec(f)));
        }
        if let Some(model) = exif_text(&exif, 0x0110)? {
            camera = model;
        }
        if matches!(created, Some(0) | None)
            && let Some(digitized) = exif_text(&exif, 0x9004)?
        {
            created = exif_timestamp(&digitized)?;
        }
        if let Some(n) = exif.get(0x920A).filter(|n| !n.is_empty()) {
            focal = fraction_text(n);
        }
        if let Some(n) = exif.get(0x8827).filter(|n| !n.is_empty()) {
            // Several values are the first, and what PHP reads of one is a
            // scalar.
            let first = match n {
                Pv::Arr(all) => all.first().map(plain),
                one => Some(plain(one)),
            };
            iso = php_trim(&first.unwrap_or_default()).to_vec();
        }
        if let Some(n) = exif.get(0x829A).filter(|n| !n.is_empty()) {
            shutter = fraction_text(n);
        }
        if let Some(n) = exif.get(0x0112).filter(|n| !n.is_empty()) {
            if exif.count(0x0112) as usize > php_exif::ITEMS {
                return Err(Unported);
            }
            orientation = match n {
                Pv::Arr(all) => Value::Array(
                    all.iter()
                        .enumerate()
                        .map(|(i, v)| {
                            (
                                Key::Int(i as i64),
                                Value::String(wp_kses_post(&plain(v), upload_host)),
                            )
                        })
                        .collect(),
                ),
                one => Value::String(wp_kses_post(&plain(one), upload_host)),
            };
        }
    }
    let kses = |text: Vec<u8>| Value::String(wp_kses_post(&utf8(text), upload_host));
    let text = |text: String| kses(text.into_bytes());
    let created = created.map_or(String::new(), |t| t.to_string());
    let keywords = keywords
        .into_iter()
        .enumerate()
        .map(|(i, k)| (Key::Int(i as i64), kses(k)))
        .collect();
    let fields = [
        ("aperture", text(aperture)),
        ("credit", kses(credit)),
        ("camera", kses(camera)),
        ("caption", kses(caption)),
        ("created_timestamp", text(created)),
        ("copyright", kses(copyright)),
        ("focal_length", text(focal)),
        ("iso", kses(iso)),
        ("shutter_speed", text(shutter)),
        ("title", kses(title)),
        ("orientation", orientation),
        ("keywords", Value::Array(keywords)),
        ("alt", kses(alt)),
    ];
    Ok(fields
        .into_iter()
        .map(|(k, v)| (Key::String(k.into()), v))
        .collect())
}

#[cfg(test)]
mod tests;
