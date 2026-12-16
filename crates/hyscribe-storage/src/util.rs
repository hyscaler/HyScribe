// SPDX-License-Identifier: AGPL-3.0-or-later

//! Hex, base64, percent encoding and the dates of signatures.

use std::fmt::Write as _;

/// `bytes` as lower case hex.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// `bytes` as padded base64 (RFC 4648).
pub(crate) fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let at = |index: usize| u32::from(chunk.get(index).copied().unwrap_or(0));
        let group = (at(0) << 16) + (at(1) << 8) + at(2);
        for shift in [18, 12, 6, 0] {
            let sextet = usize::try_from((group >> shift) & 63).unwrap_or(0);
            out.push(char::from(ALPHABET.get(sextet).copied().unwrap_or(b'=')));
        }
        // A chunk of one byte keeps two characters, of two bytes three.
        let padding = 3 - chunk.len();
        out.truncate(out.len() - padding);
        out.push_str(&"=".repeat(padding));
    }
    out
}

/// The six bits `byte` stands for, `None` for a byte outside the alphabet.
fn sextet(byte: u8) -> Option<u32> {
    match byte {
        b'A'..=b'Z' => Some(u32::from(byte - b'A')),
        b'a'..=b'z' => Some(u32::from(byte - b'a') + 26),
        b'0'..=b'9' => Some(u32::from(byte - b'0') + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// The bytes of padded base64 `text`, `None` for anything else.
pub(crate) fn unbase64(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(4) {
        return None;
    }
    let body = text.trim_end_matches('=');
    if text.len() - body.len() > 2 {
        return None;
    }
    let mut out = Vec::with_capacity(body.len() / 4 * 3 + 2);
    for group in body.as_bytes().chunks(4) {
        let mut value = 0u32;
        for &byte in group {
            value = (value << 6) + sextet(byte)?;
        }
        let missing = 4 - group.len();
        let triple = (value << (6 * missing)).to_be_bytes();
        out.extend(triple.iter().skip(1).take(group.len().saturating_sub(1)));
    }
    Some(out)
}

/// `text` percent encoded as Signature Version 4 asks: every byte but the
/// unreserved ones (`A-Z a-z 0-9 - . _ ~`), and `/` too unless `slash`.
pub(crate) fn encode(text: &str, slash: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(char::from(byte));
            }
            b'/' if slash => out.push('/'),
            _ => {
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
    out
}

/// The civil date of `days` since 1970-01-01, in the proleptic Gregorian
/// calendar.
fn civil(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_part = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_part + 2) / 5 + 1;
    let month = if month_part < 10 {
        month_part + 3
    } else {
        month_part - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// Days since 1970-01-01 of a civil date, the inverse of `civil`.
fn days(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let month_part = (month + 9) % 12;
    let day_of_year = (153 * month_part + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The seconds since the epoch of `YYYY-MM-DDTHH:MM:SS`, with a `Z` or
/// fractional seconds after it as credential answers have, `None` for any
/// other shape or an impossible date.
pub(crate) fn iso_unix(text: &str) -> Option<i64> {
    let text = text.strip_suffix('Z')?;
    let (text, _) = text.split_once('.').unwrap_or((text, ""));
    let number = |part: Option<&str>, width: usize| {
        let part = part?;
        let digits = part.len() == width && part.bytes().all(|byte| byte.is_ascii_digit());
        digits.then(|| part.parse::<i64>().ok()).flatten()
    };
    let (date, time) = text.split_once('T')?;
    let mut date = date.split('-');
    let mut time = time.split(':');
    let (year, month, day) = (
        number(date.next(), 4)?,
        number(date.next(), 2)?,
        number(date.next(), 2)?,
    );
    let (hour, minute, second) = (
        number(time.next(), 2)?,
        number(time.next(), 2)?,
        number(time.next(), 2)?,
    );
    let valid = date.next().is_none() && time.next().is_none();
    let valid = valid && (1..=12).contains(&month) && (1..=31).contains(&day);
    let valid = valid && hour < 24 && minute < 60 && second < 61;
    let at = days(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second;
    // A day the month lacks comes back as another date.
    (valid && civil(days(year, month, day)) == (year, month, day)).then_some(at)
}

/// `unix` seconds as `YYYYMMDDTHHMMSSZ`, the date of a signature.
pub(crate) fn amz_date(unix: i64) -> String {
    let (year, month, day) = civil(unix.div_euclid(86_400));
    let seconds = unix.rem_euclid(86_400);
    let (hour, minute, second) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    format!("{year:04}{month:02}{day:02}T{hour:02}{minute:02}{second:02}Z")
}

#[cfg(test)]
mod tests;
