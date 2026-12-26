// SPDX-License-Identifier: AGPL-3.0-or-later

//! WordPress's `is_serialized()` and `maybe_unserialize()`.

use std::collections::HashSet;

use crate::cast::absint;
use crate::{Error, Value, decode};

/// The result of [`maybe_unserialize`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Maybe<'a> {
    /// WordPress would not treat the data as serialized; use it as is.
    Plain(&'a [u8]),
    /// Serialized data, decoded.
    Value(Value),
    /// Looks serialized to WordPress but does not decode. WordPress returns
    /// `false` here; callers should keep the raw bytes and never rewrite them.
    Invalid(Error),
}

/// WordPress's `is_serialized( $data, $strict )`, byte for byte.
pub fn is_serialized(data: &[u8], strict: bool) -> bool {
    let data = php_trim(data);
    if data == b"N;" {
        return true;
    }
    let [token, b':', ..] = data else {
        return false;
    };
    if data.len() < 4 {
        return false;
    }
    if strict {
        if !matches!(data.last(), Some(b';' | b'}')) {
            return false;
        }
    } else {
        // WordPress also rejects a `;` before offset 3 or a `}` before
        // offset 4. Either one sits where the token checks below need a
        // digit, so those checks reject the same inputs.
        if !data.iter().any(|&b| b == b';' || b == b'}') {
            return false;
        }
    }
    let after_token = data.get(2..).unwrap_or_default();
    match token {
        b's' => {
            let quote_ok = if strict {
                data.len() >= 2 && data.get(data.len() - 2) == Some(&b'"')
            } else {
                data.contains(&b'"')
            };
            quote_ok && digits_then_colon(after_token)
        }
        b'a' | b'O' | b'E' => digits_then_colon(after_token),
        b'b' | b'i' | b'd' => {
            // `/^{$token}:[0-9.E+-]+;$end/`
            let len = after_token
                .iter()
                .take_while(|&&b| b.is_ascii_digit() || matches!(b, b'.' | b'E' | b'+' | b'-'))
                .count();
            match after_token.get(len..) {
                Some([b';', rest @ ..]) if len > 0 => !strict || rest.is_empty(),
                _ => false,
            }
        }
        _ => false,
    }
}

/// WordPress's `maybe_unserialize()`: decodes when `is_serialized()` is true.
pub fn maybe_unserialize(data: &[u8]) -> Maybe<'_> {
    if is_serialized(data, true) {
        match decode(php_trim(data)) {
            Ok(value) => Maybe::Value(value),
            Err(err) => Maybe::Invalid(err),
        }
    } else {
        Maybe::Plain(data)
    }
}

/// `/^[0-9]+:/`
fn digits_then_colon(bytes: &[u8]) -> bool {
    let len = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    len > 0 && bytes.get(len) == Some(&b':')
}

/// `wp_parse_id_list()`: an array's scalars, or the parts of anything else
/// read as a string between commas and PCRE white space, through
/// `absint()`, each once.
pub fn wp_parse_id_list(list: &Value) -> Vec<u64> {
    let items: Vec<Value> = match list {
        Value::Array(items) => items
            .iter()
            .filter(|(_, item)| {
                matches!(
                    item,
                    Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::String(_)
                )
            })
            .map(|(_, item)| item.clone())
            .collect(),
        other => other
            .to_php_string()
            .split(|&b| matches!(b, b',' | b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r'))
            .filter(|part| !part.is_empty())
            .map(|part| Value::String(part.to_vec()))
            .collect(),
    };
    let mut seen = HashSet::new();
    let ids = items.iter().map(absint);
    ids.filter(|&id| seen.insert(id)).collect()
}

/// PHP `trim()` with its default character set.
pub fn php_trim(data: &[u8]) -> &[u8] {
    let is_space = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\0' | b'\x0B');
    let start = data.iter().position(|b| !is_space(b)).unwrap_or(data.len());
    let end = data
        .iter()
        .rposition(|b| !is_space(b))
        .map_or(start, |i| i + 1);
    data.get(start..end).unwrap_or_default()
}

/// `wp_basename()`: the last part of `path`, `/` or `\\` before it.
pub fn wp_basename(path: &[u8]) -> Vec<u8> {
    let end = path
        .iter()
        .rposition(|b| !b"/\\".contains(b))
        .map_or(0, |i| i + 1);
    let path = path.get(..end).unwrap_or_default();
    let start = path
        .iter()
        .rposition(|b| b"/\\".contains(b))
        .map_or(0, |i| i + 1);
    path.get(start..).unwrap_or_default().to_vec()
}

/// `addslashes()`, which `wp_magic_quotes()` applies to the request.
pub fn addslashes(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for &b in text {
        match b {
            b'\'' | b'"' | b'\\' => out.extend([b'\\', b]),
            0 => out.extend(b"\\0"),
            _ => out.push(b),
        }
    }
    out
}

/// `wp_slash()`: `addslashes()` on every string, in arrays too.
pub fn wp_slash(value: Value) -> Value {
    match value {
        Value::String(text) => Value::String(addslashes(&text)),
        Value::Array(entries) => Value::Array(
            entries
                .into_iter()
                .map(|(key, value)| (key, wp_slash(value)))
                .collect(),
        ),
        other => other,
    }
}

/// PHP's `stripslashes()`: a backslash escapes the next byte, `\0` is NUL.
pub fn stripslashes(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.iter();
    while let Some(&b) = bytes.next() {
        match (b == b'\\').then(|| bytes.next()) {
            None => out.push(b),
            Some(Some(b'0')) => out.push(0),
            Some(Some(&next)) => out.push(next),
            Some(None) => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ErrorKind, Key};

    #[test]
    fn strict_matches_wordpress() {
        // Expected values from WordPress 7.1 `is_serialized()`.
        let cases: &[(&str, bool)] = &[
            ("N;", true),
            ("  N;\n", true),
            ("", false),
            ("N", false),
            ("i:", false),
            ("x;y;", false),
            ("i:1", false),
            ("i:1;", true),
            ("i:-1;", true),
            ("d:1.5E+3;", true),
            ("b:1;", true),
            ("b:;", false),
            ("i:1;x;", false),
            ("i:a;", false),
            ("s:1:\"a\";", true),
            ("s:1:a;", false),
            ("s:x:\"a\";", false),
            ("a:0:{}", true),
            ("a::{}", false),
            ("O:8:\"stdClass\":0:{}", true),
            ("E:7:\"Suit:Up\";", true),
            ("C:1:\"a\":0:{}", false),
            ("a:0:{}x", false),
        ];
        for &(input, expected) in cases {
            assert_eq!(is_serialized(input.as_bytes(), true), expected, "{input:?}");
        }
    }

    #[test]
    fn loose_matches_wordpress() {
        let cases: &[(&str, bool)] = &[
            ("i:1;x", true),
            ("i:1", false),
            ("a:{;", false),
            ("a:0}xx", false),
            ("a:0:{}x", true),
            ("s:1:\"a\";x", true),
            ("s:1:a;x", false),
            ("b:1;;", true),
            ("i:12", false),
            ("a:;xx", false),
            ("a:}1:", false),
            ("i:1}x", false),
            ("s:}\"x", false),
            ("a:1}:", false),
            ("i:;xx", false),
            ("a:1:xx", false),
            ("a:;1:x", false),
            ("b:;x}", false),
            ("s:1:}\"x", true),
        ];
        for &(input, expected) in cases {
            assert_eq!(
                is_serialized(input.as_bytes(), false),
                expected,
                "{input:?}"
            );
        }
    }

    #[test]
    fn maybe_unserialize_covers_three_outcomes() {
        assert_eq!(maybe_unserialize(b"hello"), Maybe::Plain(b"hello"));
        assert_eq!(maybe_unserialize(b" i:5; "), Maybe::Value(Value::Int(5)));
        assert_eq!(
            maybe_unserialize(b"s:9:\"short\";"),
            Maybe::Invalid(Error {
                offset: 5,
                kind: ErrorKind::UnexpectedEnd,
            })
        );
    }

    #[test]
    fn trims_like_php() {
        assert_eq!(php_trim(b"\0\x0B a \t\r\n"), b"a");
        assert_eq!(php_trim(b"   "), b"");
        assert_eq!(php_trim(b""), b"");
    }

    #[test]
    fn wp_basename_takes_the_last_part() {
        for (path, name) in [
            (&b"a/b\\c//"[..], &b"c"[..]),
            (b"a\\b.jpg", b"b.jpg"),
            (b"a/b//", b"b"),
            (b"plain", b"plain"),
            (b"//", b""),
        ] {
            assert_eq!(wp_basename(path), name);
        }
    }

    #[test]
    fn id_lists_read_as_php_reads_them() {
        let text = |text: &str| Value::String(text.as_bytes().to_vec());
        for (list, ids) in [
            (text("3,1 2\t3\n\r\x0b\x0c,x5,-4"), vec![3, 1, 2, 0, 4]),
            (text(" , "), vec![]),
            (Value::Int(7), vec![7]),
            (Value::Null, vec![]),
        ] {
            assert_eq!(wp_parse_id_list(&list), ids, "{list:?}");
        }
        let items = [text("2 3"), Value::Null, Value::Int(-9), Value::Bool(true)];
        let items = items.into_iter().map(|item| (Key::Int(0), item));
        assert_eq!(wp_parse_id_list(&Value::Array(items.collect())), [2, 9, 1]);
    }

    #[test]
    fn slashes_go_on_and_come_off() {
        assert_eq!(addslashes(b"a'b\"c\\d\0e"), b"a\\'b\\\"c\\\\d\\0e");
        assert_eq!(stripslashes(b"a\\'b\\0c\\"), b"a'b\0c");
        let nested = Value::Array(vec![
            (Key::Int(0), Value::String(b"it's".to_vec())),
            (Key::from_php_string(b"k'".to_vec()), Value::Int(1)),
            (
                Key::Int(1),
                Value::Array(vec![(Key::Int(0), Value::String(b"\\".to_vec()))]),
            ),
        ]);
        let slashed = Value::Array(vec![
            (Key::Int(0), Value::String(b"it\\'s".to_vec())),
            (Key::from_php_string(b"k'".to_vec()), Value::Int(1)),
            (
                Key::Int(1),
                Value::Array(vec![(Key::Int(0), Value::String(b"\\\\".to_vec()))]),
            ),
        ]);
        assert_eq!(wp_slash(nested), slashed);
    }
}
