// SPDX-License-Identifier: AGPL-3.0-or-later

//! Search and replace inside stored values, as `wp search-replace` does it:
//! PHP serialized values are unpacked, replaced in every string and packed
//! again with the right lengths, so options and meta stay readable by PHP.
//! The address is also replaced in its JSON escaped form (`http:\/\/...`),
//! where themes and page builders keep it.
//!
//! Only the values of arrays and objects are searched, never their keys. A
//! serialized value that does not decode, or holds the old text where it
//! cannot be rewritten safely (a `Serializable` payload, or serialized
//! strings nested deeper than [`NESTING`]), is left as it is.

use crate::{Value, decode, encode, is_serialized};

/// How deep serialized strings inside serialized strings are followed.
pub const NESTING: usize = 8;

/// What a replacement made of one stored value.
#[derive(Debug, PartialEq, Eq)]
pub enum Rewrite {
    /// The old text is not in the value, or only where nothing is replaced
    /// (an array key).
    Unchanged,
    /// The value with every occurrence replaced.
    Changed {
        /// The new bytes of the value.
        value: Vec<u8>,
        /// How many occurrences were replaced.
        replaced: u64,
    },
    /// The old text is in a value that cannot be rewritten without
    /// breaking it: left as it is.
    Skipped,
}

/// The old and new text, as written plainly and as JSON escapes them.
#[derive(Debug)]
pub struct Replacer {
    plain: (String, String),
    /// The same escaped for JSON, searched for only when its old text
    /// differs from the plain one.
    json: (String, String),
}

/// A value that holds the old text where it cannot be replaced.
struct Opaque;

impl Replacer {
    /// A replacer of `old` by `new`; none when `old` is empty, which would
    /// match everywhere.
    pub fn new(old: &str, new: &str) -> Option<Replacer> {
        let plain = (old.to_string(), new.to_string());
        let json = (json_escaped(old), json_escaped(new));
        (!old.is_empty()).then_some(Replacer { plain, json })
    }

    /// The two forms of the old text a database search matches: the plain
    /// one and its JSON escaped one, which is the plain one again when
    /// JSON escapes nothing in it.
    pub fn searches(&self) -> (&str, &str) {
        (&self.plain.0, &self.json.0)
    }

    /// The pairs to replace: the plain one, then the JSON escaped one when
    /// its old text differs.
    fn pairs(&self) -> impl Iterator<Item = &(String, String)> {
        std::iter::once(&self.plain).chain((self.json.0 != self.plain.0).then_some(&self.json))
    }

    /// `stored` with the old text replaced, as a stored value.
    pub fn rewrite(&self, stored: &[u8]) -> Rewrite {
        match self.leaf(stored, 0) {
            Ok((_, 0)) => Rewrite::Unchanged,
            Ok((value, replaced)) => Rewrite::Changed { value, replaced },
            Err(Opaque) => Rewrite::Skipped,
        }
    }

    fn found_in(&self, haystack: &[u8]) -> bool {
        let found = |old: &String| find(haystack, old.as_bytes()).is_some();
        self.pairs().any(|(old, _)| found(old))
    }

    /// A string: replaced in, or unpacked first when it is serialized; one
    /// without the old text is never unpacked.
    fn leaf(&self, bytes: &[u8], depth: usize) -> Result<(Vec<u8>, u64), Opaque> {
        if !self.found_in(bytes) {
            return Ok((bytes.to_vec(), 0));
        }
        if !is_serialized(bytes, false) {
            return Ok(self.replace_bytes(bytes));
        }
        if depth >= NESTING {
            return Err(Opaque);
        }
        let mut inner = decode(bytes).map_err(|_| Opaque)?;
        let replaced = self.walk(&mut inner, depth + 1)?;
        let value = if replaced == 0 {
            bytes.to_vec()
        } else {
            encode(&inner)
        };
        Ok((value, replaced))
    }

    fn walk(&self, value: &mut Value, depth: usize) -> Result<u64, Opaque> {
        match value {
            Value::String(bytes) => {
                let (replaced, count) = self.leaf(bytes, depth)?;
                *bytes = replaced;
                Ok(count)
            }
            Value::Array(entries)
            | Value::Object {
                properties: entries,
                ..
            } => entries
                .iter_mut()
                .try_fold(0, |sum, (_, entry)| Ok(sum + self.walk(entry, depth)?)),
            Value::Custom { data, .. } if self.found_in(data) => Err(Opaque),
            _ => Ok(0),
        }
    }

    fn replace_bytes(&self, bytes: &[u8]) -> (Vec<u8>, u64) {
        let mut out = bytes.to_vec();
        let mut total = 0;
        for (old, new) in self.pairs() {
            let (replaced, count) = replace_all(&out, old.as_bytes(), new.as_bytes());
            out = replaced;
            total += count;
        }
        (out, total)
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// `str_replace()` of one needle, with the number of replacements.
fn replace_all(haystack: &[u8], old: &[u8], new: &[u8]) -> (Vec<u8>, u64) {
    let mut out = Vec::with_capacity(haystack.len());
    let mut count = 0;
    let mut rest = haystack;
    while let Some(at) = find(rest, old) {
        out.extend_from_slice(rest.get(..at).unwrap_or_default());
        out.extend_from_slice(new);
        rest = rest.get(at + old.len()..).unwrap_or_default();
        count += 1;
    }
    out.extend_from_slice(rest);
    (out, count)
}

/// `text` as the inside of a JSON string, as PHP's `json_encode()` writes it
/// by default: slashes and everything outside ASCII escaped.
fn json_escaped(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '/' => out.push_str("\\/"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ' '..='~' | '\u{7f}' => out.push(c),
            _ => {
                for unit in c.encode_utf16(&mut [0; 2]) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests;
