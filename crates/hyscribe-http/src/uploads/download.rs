// SPDX-License-Identifier: AGPL-3.0-or-later

//! A file an extension answers with (the SDK's `files::serve`), as
//! WooCommerce's download handler sends its downloadable files: the headers
//! of `download_headers()`, its reading of one `Range` and its answers to a
//! range it cannot give, the body streamed from the open file. The file is
//! opened inside the uploads folder as an upload is, never through a link,
//! and never from a bucket: protected folders are kept on this machine. An
//! admin page's download (SDK 0.9) is sent the same way, saved and never
//! shown.

use axum::body::Body;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse as _, Response};
use hyscribe_image::upload::wp_check_filetype;

use super::serve::{Source, Streamed, ascii};

/// What an extension asked `files::serve` to send.
pub(crate) struct Served<'a> {
    /// The file's path within the uploads folder.
    pub(crate) path: &'a str,
    /// The name it is saved under.
    pub(crate) filename: &'a str,
    /// Its type, or none for the one its name gives.
    pub(crate) kind: Option<&'a str>,
    /// Whether the browser shows it, as `woocommerce_downloads_deliver_inline`.
    pub(crate) inline: bool,
}

/// What a `Range` header asks of a file, as `get_download_range()` reads it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// No range, or an empty file: the whole file, a 200.
    Whole,
    /// The bytes from the first, this many: a 206.
    Part(u64, u64),
    /// A range it does not give: a 416.
    Invalid,
}

/// A number as PHP's `is_numeric()` accepts it and `(int)` reads it, within
/// spaces: digits with a sign, a fraction or an exponent, cut to its whole
/// part; past what a file holds the number saturates. `None` for anything
/// else; a minus sign is meaningful only in an exponent here.
fn number(text: &str) -> Option<u64> {
    let text = text.trim_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
    let text = text.strip_prefix('+').unwrap_or(text);
    if text.bytes().all(|byte| byte.is_ascii_digit())
        && let Ok(value) = text.parse()
    {
        return Some(value);
    }
    let shaped = text.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '.' | '-'))
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-'));
    let value: f64 = text.parse().ok().filter(|_| shaped)?;
    // PHP casts an infinity to 0, and a number past the integers to the largest.
    Some(if value.is_finite() { value as u64 } else { 0 })
}

/// What `header`, a request's `Range`, asks of a file of `size` bytes, as
/// `get_download_range()` reads it (WooCommerce 11.3): the part after the
/// first `=` whatever the unit, more than one range and a part past the
/// end invalid, a last byte past the end cut to it. A suffix longer than
/// the file is the whole file, where PHP computes a start before the file.
pub(crate) fn parse(header: Option<&str>, size: u64) -> Asked {
    let (Some(header), true) = (header, size > 0) else {
        return Asked::Whole;
    };
    let range = header.split_once('=').map_or("", |(_, range)| range);
    if range.contains(',') {
        return Asked::Invalid;
    }
    let end = size - 1;
    let (start, last) = match range.strip_prefix('-') {
        // The last `n` bytes; no number is a type error in PHP.
        Some(last) => match number(last) {
            Some(n) => (size.saturating_sub(n), end),
            None => return Asked::Invalid,
        },
        None => {
            let mut parts = range.split('-');
            let start = parts.next().and_then(number).unwrap_or(0);
            (start, parts.next().and_then(number).unwrap_or(size))
        }
    };
    let last = last.min(end);
    // `-0` starts past the end, as no last bytes do.
    if start > last {
        return Asked::Invalid;
    }
    Asked::Part(start, last - start + 1)
}

/// Reads `data` as a file's size followed by a `Range` header, and checks
/// that no part it gives reaches past the file.
pub fn fuzz(data: &[u8]) {
    let (size, header) = data.split_at(data.len().min(8));
    let size = size
        .iter()
        .fold(0u64, |size, &byte| (size << 8) | u64::from(byte));
    let header = std::str::from_utf8(header).ok();
    if let Asked::Part(first, length) = parse(header, size) {
        assert!(length > 0 && first + length <= size);
    }
}

/// The types a browser shows as a page or runs scripts of: such a file is
/// only ever downloaded, whatever the extension asked.
const SHOWN_AS_PAGES: [&str; 5] = [
    "text/html",
    "application/xhtml+xml",
    "image/svg+xml",
    "text/xml",
    "application/xml",
];

/// The `Content-Type` of the file `path`: the extension's, else the one the
/// viewer's allowed types give its extension, else
/// `application/force-download`.
fn content_type(served: &Served<'_>, unfiltered_html: bool) -> String {
    let name = served.path.rsplit('/').next().unwrap_or_default();
    let kind = served.kind.map(str::to_owned);
    let named = || wp_check_filetype(name, unfiltered_html).map(|(_, kind)| kind.to_owned());
    let kind = kind
        .or_else(named)
        .unwrap_or_else(|| "application/force-download".into());
    charset(kind)
}

/// `kind` as PHP sends it: a `text/` type without a charset gains the
/// default one, written with no space, as `header( 'Content-Type: ...' )`
/// does.
fn charset(kind: String) -> String {
    let lower = kind.to_ascii_lowercase();
    if lower.starts_with("text/") && !lower.contains("charset=") {
        format!("{kind};charset=UTF-8")
    } else {
        kind
    }
}

/// `download_headers()`'s headers, `kind` and `disposition` as they were
/// settled, without those of the part sent.
fn headers(served: &Served<'_>, kind: &str, disposition: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    crate::sending::close(&mut headers);
    // A name's quote or backslash would end the quoted name early.
    let name = served.filename.replace(['"', '\\'], "_");
    let value = |text: String| HeaderValue::from_bytes(text.as_bytes()).ok();
    let fixed = |name: &'static str, text: &'static str| {
        (
            HeaderName::from_static(name),
            HeaderValue::from_static(text),
        )
    };
    let own = [
        fixed("x-robots-tag", "noindex, nofollow"),
        fixed("content-description", "File Transfer"),
        fixed("content-transfer-encoding", "binary"),
    ];
    let sent = [
        (header::CONTENT_TYPE, value(kind.to_owned())),
        (
            header::CONTENT_DISPOSITION,
            value(format!("{disposition}; filename=\"{name}\";")),
        ),
    ];
    headers.extend(own);
    // The extension's type and name hold no byte a header cannot, which
    // `files::serve` checked; a stand-in keeps the answer well formed.
    headers.extend(sent.map(|(name, value)| (name, value.unwrap_or(HeaderValue::from_static("")))));
    headers
}

/// The answer for a file the uploads do not give, as `download_error( 'File
/// not found', '', 404 )` ends a download with `wp_die()` and its no-cache
/// headers.
fn missing() -> Response {
    let body = hyscribe_admin::die::page(true, "HyScribe &rsaquo; Error", "File not found");
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=UTF-8"),
    );
    crate::sending::close(&mut headers);
    (StatusCode::NOT_FOUND, headers, body).into_response()
}

/// The open file `served` names, as WooCommerce sends a download: its
/// headers, then `range`'s part or all of it, streamed. Its automatic type
/// follows the viewer's `unfiltered_html` capability, as
/// `wp_check_filetype()` does.
pub(crate) fn download(
    served: &Served<'_>,
    opened: Option<hyscribe_ext::Opened>,
    range: Option<&str>,
    unfiltered_html: bool,
) -> Response {
    let Some(opened) = opened else {
        return missing();
    };
    let kind = content_type(served, unfiltered_html);
    let base = kind.split(';').next().unwrap_or_default().trim();
    let page = SHOWN_AS_PAGES
        .iter()
        .any(|shown| base.eq_ignore_ascii_case(shown));
    let disposition = if served.inline && !page {
        "inline"
    } else {
        "attachment"
    };
    let mut headers = headers(served, &kind, disposition);
    let size = opened.size;
    let sent = match parse(range, size) {
        Asked::Whole => {
            // PHP sends none for a file with no bytes, and Apache's `0`.
            headers.insert(header::CONTENT_LENGTH, HeaderValue::from(size));
            (StatusCode::OK, Some((0, size)))
        }
        Asked::Invalid => {
            let all = format!("bytes 0-{}/{size}", size - 1);
            headers.insert(header::CONTENT_RANGE, ascii(all));
            headers.insert(header::CONTENT_LENGTH, HeaderValue::from(0u64));
            (StatusCode::RANGE_NOT_SATISFIABLE, None)
        }
        Asked::Part(first, length) => {
            headers.insert(header::ACCEPT_RANGES, ascii(format!("0-{size}")));
            let part = format!("bytes {first}-{}/{size}", first + length - 1);
            headers.insert(header::CONTENT_RANGE, ascii(part));
            headers.insert(header::CONTENT_LENGTH, HeaderValue::from(length));
            (StatusCode::PARTIAL_CONTENT, Some((first, length)))
        }
    };
    let (status, part) = sent;
    let mut response = (status, headers).into_response();
    if let Some((first, length)) = part.filter(|(_, length)| *length > 0) {
        *response.body_mut() = Body::new(Streamed::new(Source::File(opened.file), first, length));
    }
    response
}

#[cfg(test)]
mod tests;
