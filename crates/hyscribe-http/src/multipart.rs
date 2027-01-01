// SPDX-License-Identifier: AGPL-3.0-or-later

//! `multipart/form-data` bodies as PHP's RFC 1867 reader takes them into
//! `$_POST` and `$_FILES`: the boundary of the `Content-Type`, each part's
//! `Content-Disposition` name and file name (its base name), and its
//! `Content-Type`. It reads untrusted input, so the fuzz target
//! `multipart_form` covers it; a body it cannot read is `None`.

use std::borrow::Cow;

use axum::http::{HeaderMap, header};
use hyscribe_phpser::{Key, MAX_INPUT_VARS, Value, is_empty_string, php_trim, register_pairs};

/// `max_file_uploads`: files past this many are dropped.
const MAX_FILES: usize = 20;

/// `max_multipart_body_parts` as PHP derives it: what follows this many
/// parts is not read.
const MAX_PARTS: usize = MAX_INPUT_VARS + MAX_FILES;

/// The most bytes a form's fields and names take, PHP's default
/// `post_max_size`. They are copied, where a file's bytes never are.
pub(crate) const MAX_FORM: usize = 8 << 20;

/// A form's fields and files.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Form<'a> {
    /// The fields, by name, in order.
    pub fields: Vec<(&'a [u8], &'a [u8])>,
    /// The files.
    pub files: Vec<File<'a>>,
}

/// A file of a form, as `$_FILES` describes it.
#[derive(Debug, PartialEq, Eq)]
pub struct File<'a> {
    /// The field's name.
    pub field: Cow<'a, [u8]>,
    /// `name`: the file name sent, its base name.
    pub name: &'a [u8],
    /// `full_path`: the file name as sent.
    pub path: &'a [u8],
    /// `type`: the type sent.
    pub kind: &'a [u8],
    /// The file's bytes.
    pub bytes: &'a [u8],
}

impl Form<'_> {
    /// `$_POST`.
    pub fn post(&self) -> Value {
        let fields = self.fields.iter();
        register_pairs(fields.map(|(name, value)| (name, value.to_vec())))
    }

    /// `$_FILES` with `max` as `upload_max_filesize`, and the bytes of the
    /// files that arrived, each named by [`tmp_name`] as none is written.
    pub fn files(&self, max: u64) -> (Value, Vec<&[u8]>) {
        let mut arrived = Vec::new();
        let pairs = self.files.iter().flat_map(|file| {
            let error = match (file.name.is_empty(), file.bytes.len() as u64 > max) {
                (true, _) => 4,
                (false, true) => 1,
                (false, false) => 0,
            };
            let (kind, tmp, size) = match error {
                0 => {
                    arrived.push(file.bytes);
                    let tmp = tmp_name(arrived.len()).into_bytes();
                    (file.kind.to_vec(), tmp, file.bytes.len())
                }
                _ => (Vec::new(), Vec::new(), 0),
            };
            let at = file.field.iter().position(|&b| b == b'[');
            let (base, rest) = file.field.split_at(at.unwrap_or(file.field.len()));
            let entries: [(&str, Vec<u8>); 6] = [
                ("name", file.name.to_vec()),
                ("full_path", file.path.to_vec()),
                ("type", kind),
                ("tmp_name", tmp),
                ("error", error.to_string().into_bytes()),
                ("size", size.to_string().into_bytes()),
            ];
            entries.into_iter().map(move |(attr, value)| {
                let name = [base, b"[", attr.as_bytes(), b"]", rest].concat();
                (name, value)
            })
        });
        let mut files = register_pairs(pairs);
        numbers(&mut files, 0, false);
        (files, arrived)
    }
}

/// The `tmp_name` of the `n`th file that arrived, counted from 1.
pub fn tmp_name(n: usize) -> String {
    format!("hyscribe-upload-{n}")
}

/// Each file's `error` and `size` in `$_FILES` at `depth`, which PHP
/// registers as integers: the values under those keys of a file.
fn numbers(value: &mut Value, depth: usize, numeric: bool) {
    match value {
        Value::Array(entries) => {
            for (key, value) in entries.iter_mut() {
                let attr = matches!(key, Key::String(name) if name == b"error" || name == b"size");
                numbers(value, depth + 1, numeric || (depth == 1 && attr));
            }
        }
        text if numeric => *text = Value::Int(text.to_int()),
        _ => {}
    }
}

/// Whether PHP registers a file under `field`: each `]` closes a `[` and
/// is followed by another `[` or nothing, and every `[` is closed.
fn balanced(field: &[u8]) -> bool {
    let mut open = 0usize;
    for (at, &b) in field.iter().enumerate() {
        if b == b'[' {
            open += 1;
        } else if b == b']' {
            let next = field.get(at + 1);
            if open == 0 || next.is_some_and(|&next| next != b'[') {
                return false;
            }
            open -= 1;
        }
    }
    open == 0
}

/// The form of a `multipart/form-data` request, if it sent one that can be read.
pub(crate) fn sent<'a>(headers: &HeaderMap, body: &'a [u8]) -> Option<Form<'a>> {
    let kind = headers.get(header::CONTENT_TYPE)?;
    read(body, boundary(kind.as_bytes())?)
}

/// The boundary of a `multipart/form-data` `Content-Type`, quoted or not.
pub fn boundary(content_type: &[u8]) -> Option<&[u8]> {
    let kind = content_type
        .split(|&b| b == b';')
        .next()
        .unwrap_or_default();
    let kind = kind.trim_ascii();
    if !kind.eq_ignore_ascii_case(b"multipart/form-data") {
        return None;
    }
    let (_, value) =
        params(content_type).find(|(name, _)| name.eq_ignore_ascii_case(b"boundary"))?;
    (!value.is_empty() && value.len() <= 70).then_some(value)
}

/// What comes before and after the first `needle` in `haystack`, if there.
fn split<'a>(haystack: &'a [u8], needle: &[u8]) -> Option<(&'a [u8], &'a [u8])> {
    let at = haystack.windows(needle.len()).position(|w| w == needle)?;
    let (before, after) = haystack.split_at(at);
    Some((before, after.get(needle.len()..).unwrap_or_default()))
}

/// The `name=value` parameters after a header value's first `;`, each
/// value quoted or not.
fn params(value: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    let mut rest = value;
    std::iter::from_fn(move || {
        let (_, after) = split(rest, b";")?;
        let (key, after) = split(after, b"=")?;
        let after = after.trim_ascii_start();
        let (value, next) = match after.strip_prefix(b"\"") {
            Some(quoted) => split(quoted, b"\"").unwrap_or((quoted, b"")),
            None => {
                let end = after.iter().position(|&b| b == b';').unwrap_or(after.len());
                let (value, next) = after.split_at_checked(end).unwrap_or((after, b""));
                (value.trim_ascii_end(), next)
            }
        };
        rest = next;
        Some((key.trim_ascii(), value))
    })
}

/// `php_ap_basename()`: the part after the last `/` or `\`.
fn basename(name: &[u8]) -> &[u8] {
    let mut parts = name.rsplit(|&b| b == b'/' || b == b'\\');
    parts.next().unwrap_or(name)
}

/// A part's field name, file name as sent, type and body.
type Part<'a> = (Option<&'a [u8]>, Option<&'a [u8]>, &'a [u8], &'a [u8]);

/// One part, its headers read: `Some(None)` for a part with no
/// `Content-Disposition`, which PHP skips.
fn part(raw: &[u8]) -> Option<Option<Part<'_>>> {
    let (head, body) = split(raw, b"\r\n\r\n")?;
    Some(headers(head, body))
}

/// The part of `head` and `body`, `None` without a `Content-Disposition`.
fn headers<'a>(head: &'a [u8], body: &'a [u8]) -> Option<Part<'a>> {
    let (mut name, mut file, mut kind) = (None, None, &b""[..]);
    let mut disposed = false;
    for line in head.split(|&b| b == b'\n') {
        // PHP holds a header line as a C string, which a NUL ends.
        let line = line.split(|&b| b == 0).next().unwrap_or(line);
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let Some((header, value)) = split(line, b":") else {
            continue;
        };
        let (header, value) = (header.trim_ascii(), value.trim_ascii());
        if header.eq_ignore_ascii_case(b"content-disposition") {
            disposed = true;
            for (key, value) in params(value) {
                if key.eq_ignore_ascii_case(b"name") {
                    name = Some(value);
                } else if key.eq_ignore_ascii_case(b"filename") {
                    file = Some(value);
                }
            }
        } else if header.eq_ignore_ascii_case(b"content-type") {
            kind = value;
        }
    }
    disposed.then_some((name, file, kind, body))
}

/// PHP accepts LF as well as CRLF and keeps ordinary fields up to EOF.
/// Only the comment form uses this fallback. Uploads still need complete files.
/// Its parts, fields and their bytes are bounded as [`read`] bounds them.
pub fn comment_form(body: &[u8], boundary: &[u8]) -> Option<Value> {
    let marker = [b"--", boundary].concat();
    let separator = [b"\n", &marker[..]].concat();
    let mut rest = body;
    let mut form = Form::default();
    let mut read = false;
    let (mut copied, mut parts) = (0usize, 0usize);
    while let Some((line, after)) = split(rest, b"\n") {
        if parts == MAX_PARTS {
            break;
        }
        rest = after;
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line == marker {
            let head = rest;
            while let Some((line, after)) = split(rest, b"\n") {
                rest = after;
                if line.is_empty() || line == b"\r" {
                    // `rest` ends `head` and begins with the part's bytes:
                    // both slices are in bounds.
                    let head = head.get(..head.len() - rest.len()).unwrap_or_default();
                    let bytes = match split(rest, &separator) {
                        Some((bytes, _)) => {
                            // The separator's newline is then an empty line, passed over.
                            rest = rest.get(bytes.len()..).unwrap_or_default();
                            bytes.strip_suffix(b"\r").unwrap_or(bytes)
                        }
                        None => std::mem::take(&mut rest),
                    };
                    read = true;
                    let part = headers(head, bytes);
                    parts += usize::from(part.is_some());
                    match part {
                        Some((Some(name), None, ..)) if form.fields.len() < MAX_INPUT_VARS => {
                            copied += name.len() + bytes.len();
                            if copied > MAX_FORM {
                                return None;
                            }
                            form.fields.push((name, bytes));
                        }
                        Some((None, None, ..)) => return Some(form.post()),
                        _ => {}
                    }
                    break;
                }
            }
        } else if line.strip_prefix(&marker[..]) == Some(b"--") {
            break;
        }
    }
    read.then(|| form.post())
}

/// `get_filename_from_disposition()` of one `Content-Disposition` value:
/// its `filename` parameter, trimmed and unquoted, `None` for none or one
/// PHP takes as empty before or after unquoting.
pub fn disposition_filename(value: &[u8]) -> Option<Vec<u8>> {
    let (_, attributes) = split(php_trim(value), b";")?;
    // A later `filename` wins.
    let found = attributes
        .split(|&b| b == b';')
        .filter_map(|part| {
            let (key, value) = split(part, b"=")?;
            (php_trim(key) == b"filename").then(|| php_trim(value))
        })
        .next_back()?;
    let unquoted = found
        .strip_prefix(b"\"")
        .and_then(|inner| inner.strip_suffix(b"\""))
        .unwrap_or(found);
    // An unquoted value is the value itself, so one empty check covers both.
    (!is_empty_string(unquoted)).then(|| unquoted.to_vec())
}

/// The form a body with `boundary` sends, as PHP reads it: once a file is
/// dropped (a bad name, past the limit) every later file is too. `None`
/// too for fields and names past [`MAX_FORM`], which PHP leaves unread.
pub fn read<'a>(body: &'a [u8], boundary: &[u8]) -> Option<Form<'a>> {
    let (_, mut rest) = split(body, &[b"--", boundary].concat())?;
    let separator = [b"\r\n--", boundary].concat();
    let mut form = Form::default();
    let (mut counted, mut anonymous, mut skipping) = (0, 0usize, false);
    let (mut copied, mut parts) = (0usize, 0usize);
    while parts < MAX_PARTS {
        if rest.starts_with(b"--") {
            break;
        }
        let (raw, after) = split(rest.strip_prefix(b"\r\n")?, &separator)?;
        rest = after;
        // A part without a `Content-Disposition` is skipped, not counted.
        let Some(read) = part(raw)? else {
            continue;
        };
        parts += 1;
        match read {
            (None, None, ..) => break,
            (Some(name), None, _, bytes) => {
                if form.fields.len() == MAX_INPUT_VARS {
                    continue;
                }
                copied += name.len() + bytes.len();
                form.fields.push((name, bytes));
            }
            (name, Some(path), kind, bytes) => {
                let field = name.map(Cow::Borrowed).unwrap_or_else(|| {
                    anonymous += 1;
                    Cow::Owned((anonymous - 1).to_string().into_bytes())
                });
                skipping = skipping || counted == MAX_FILES || !balanced(&field);
                if skipping {
                    continue;
                }
                counted += usize::from(!path.is_empty());
                copied += field.len() + 2 * path.len() + kind.len();
                form.files.push(File {
                    field,
                    name: basename(path),
                    path,
                    kind,
                    bytes,
                });
            }
        }
        if copied > MAX_FORM {
            return None;
        }
    }
    Some(form)
}

#[cfg(test)]
mod tests;
