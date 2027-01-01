// SPDX-License-Identifier: AGPL-3.0-or-later

//! PHP's `json_decode($json, true)`: JSON objects become PHP arrays, with
//! the same conversions PHP makes, so the result serializes exactly as
//! PHP's would.
//!
//! - Object keys that look like integers (`"7"`, `"-3"`, not `"07"` or
//!   `"-0"`) become integer keys; a repeated key keeps its first position
//!   and takes the last value
//! - Integers outside the `i64` range become floats
//! - Nesting past [`JSON_MAX_DEPTH`] is an error, as is anything
//!   PHP rejects: invalid UTF-8, unescaped control characters, lone
//!   surrogates, upper case literals, leading zeros

use std::collections::HashMap;

use crate::{Float, Key, Value};

/// PHP's default `json_decode` depth. It counts the innermost value as a
/// level too, so at most 511 arrays and objects can be nested.
pub const JSON_MAX_DEPTH: usize = 512;

/// Decodes `json` as `json_decode($json, true)` does. `None` where PHP
/// returns `null` because of an error; JSON `null` is `Some(Value::Null)`.
pub fn json_decode(json: &[u8]) -> Option<Value> {
    json_decode_checked(json).ok()
}

/// `json_last_error()` after a `json_decode()` that failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JsonError(pub u8);

impl JsonError {
    const DEPTH: JsonError = JsonError(1);
    const STATE_MISMATCH: JsonError = JsonError(2);
    const CTRL_CHAR: JsonError = JsonError(3);
    const SYNTAX: JsonError = JsonError(4);
    const UTF8: JsonError = JsonError(5);
    const INVALID_PROPERTY_NAME: JsonError = JsonError(9);
    const UTF16: JsonError = JsonError(10);
    /// No error of PHP's, and never given out: [`json_decode_bounded`].
    const TOO_MANY: JsonError = JsonError(u8::MAX);

    /// `json_last_error_msg()`.
    pub fn message(self) -> &'static str {
        match self.0 {
            1 => "Maximum stack depth exceeded",
            2 => "State mismatch (invalid or malformed JSON)",
            3 => "Control character error, possibly incorrectly encoded",
            5 => "Malformed UTF-8 characters, possibly incorrectly encoded",
            9 => "The decoded property name is invalid",
            10 => "Single unpaired UTF-16 surrogate in unicode escape",
            _ => "Syntax error",
        }
    }
}

/// How JSON objects are represented while decoding.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Objects {
    /// PHP associative arrays (`json_decode( $json, true )`).
    Array,
    /// `stdClass` objects, refusing property names that begin with a NUL byte
    /// (`json_decode( $json, false )`).
    StdClass,
    /// Objects keeping every key, used internally by [`json_localize`].
    AllKeys,
}

/// [`json_decode`], or the error PHP's scanner and parser stop at first.
pub fn json_decode_checked(json: &[u8]) -> Result<Value, JsonError> {
    decode_with(json, false, Objects::Array)
}

/// [`json_decode_checked`], or `None` past `most` values: each takes many
/// times the bytes it is written in.
pub fn json_decode_bounded(json: &[u8], most: usize) -> Option<Result<Value, JsonError>> {
    match decode_bounded(json, false, Objects::Array, most) {
        Err(JsonError::TOO_MANY) => None,
        decoded => Some(decoded),
    }
}

/// Decodes `json` as `json_decode($json, false)` does: JSON objects become
/// `stdClass` objects, refusing property names starting with a NUL byte.
pub fn json_decode_objects(json: &[u8]) -> Option<Value> {
    decode_with(json, false, Objects::StdClass).ok()
}

/// `json_decode( $json, null, 512, JSON_OBJECT_AS_ARRAY | JSON_INVALID_UTF8_SUBSTITUTE )`:
/// as [`json_decode_checked`], a byte of a string that is not part of a valid
/// UTF-8 sequence becoming U+FFFD, each byte on its own.
pub fn json_decode_substituting(json: &[u8]) -> Result<Value, JsonError> {
    decode_with(json, true, Objects::Array)
}

fn decode_with(json: &[u8], substitute: bool, objects: Objects) -> Result<Value, JsonError> {
    decode_bounded(json, substitute, objects, usize::MAX)
}

fn decode_bounded(
    json: &[u8],
    substitute: bool,
    objects: Objects,
    left: usize,
) -> Result<Value, JsonError> {
    let mut parser = Parser {
        src: json,
        pos: 0,
        substitute,
        objects,
        left,
    };
    parser.whitespace();
    let value = parser.value(0)?;
    parser.whitespace();
    if parser.pos == json.len() {
        Ok(value)
    } else {
        Err(parser.unexpected())
    }
}

/// What a parse step gives.
type Parsed<T> = Result<T, JsonError>;

struct Parser<'a> {
    src: &'a [u8],
    pos: usize,
    /// `JSON_INVALID_UTF8_SUBSTITUTE`.
    substitute: bool,
    objects: Objects,
    /// How many more values it reads.
    left: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn rest(&self) -> &[u8] {
        self.src.get(self.pos..).unwrap_or_default()
    }

    /// The error of a token the parser does not expect here, once PHP's
    /// scanner has read it: its own error first, a NUL byte before the end
    /// a control character, anything else bad syntax.
    fn unexpected(&mut self) -> JsonError {
        match self.peek() {
            Some(0) => JsonError::CTRL_CHAR,
            Some(b'"') => self.string().err().unwrap_or(JsonError::SYNTAX),
            _ => JsonError::SYNTAX,
        }
    }

    fn whitespace(&mut self) {
        let skip = self
            .rest()
            .iter()
            .take_while(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r'))
            .count();
        self.pos += skip;
    }

    fn eat(&mut self, byte: u8) -> bool {
        let found = self.peek() == Some(byte);
        self.pos += usize::from(found);
        found
    }

    fn literal(&mut self, word: &[u8], value: Value) -> Parsed<Value> {
        if !self.rest().starts_with(word) {
            return Err(JsonError::SYNTAX);
        }
        self.pos += word.len();
        Ok(value)
    }

    /// One value; `depth` counts the arrays and objects around it.
    fn value(&mut self, depth: usize) -> Parsed<Value> {
        self.left = self.left.checked_sub(1).ok_or(JsonError::TOO_MANY)?;
        match self.peek() {
            Some(b'{' | b'[') if depth + 1 >= JSON_MAX_DEPTH => Err(JsonError::DEPTH),
            Some(b'{') => {
                let properties = self.object(depth + 1)?;
                Ok(match self.objects {
                    Objects::Array => Value::Array(properties),
                    Objects::StdClass | Objects::AllKeys => Value::Object {
                        class: b"stdClass".to_vec(),
                        properties,
                    },
                })
            }
            Some(b'[') => self.array(depth + 1),
            Some(b'"') => self.string().map(Value::String),
            Some(b't') => self.literal(b"true", Value::Bool(true)),
            Some(b'f') => self.literal(b"false", Value::Bool(false)),
            Some(b'n') => self.literal(b"null", Value::Null),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => Err(self.unexpected()),
        }
    }

    /// Whether `close` ends the array or object next, else a `,` goes on;
    /// the other kind's closing bracket is PHP's state mismatch.
    fn closes(&mut self, close: u8, other: u8) -> Parsed<bool> {
        self.whitespace();
        match self.peek() {
            Some(b',') => {
                self.pos += 1;
                Ok(false)
            }
            Some(found) if found == close => {
                self.pos += 1;
                Ok(true)
            }
            Some(found) if found == other => Err(JsonError::STATE_MISMATCH),
            _ => Err(self.unexpected()),
        }
    }

    fn array(&mut self, depth: usize) -> Parsed<Value> {
        self.pos += 1;
        self.whitespace();
        let mut items = Vec::new();
        if self.peek() == Some(b']') || self.peek() == Some(b'}') {
            return self.closes(b']', b'}').map(|_| Value::Array(items));
        }
        // Every item consumes input; the bound only rules out a hang.
        for _ in 0..self.src.len() {
            self.whitespace();
            let index = i64::try_from(items.len()).unwrap_or(i64::MAX);
            items.push((Key::Int(index), self.value(depth)?));
            if self.closes(b']', b'}')? {
                break;
            }
        }
        // A short list would keep room for four entries of 72 bytes.
        items.shrink_to_fit();
        Ok(Value::Array(items))
    }

    fn object(&mut self, depth: usize) -> Parsed<Vec<(Key, Value)>> {
        self.pos += 1;
        self.whitespace();
        let mut entries: Vec<(Key, Value)> = Vec::new();
        // Where each key sits, so repeated keys stay linear.
        let mut index: HashMap<Key, usize> = HashMap::new();
        if self.peek() == Some(b'}') || self.peek() == Some(b']') {
            return self.closes(b'}', b']').map(|_| entries);
        }
        // Every entry consumes input; the bound only rules out a hang.
        for _ in 0..self.src.len() {
            self.whitespace();
            if self.peek() != Some(b'"') {
                return Err(self.unexpected());
            }
            let name = self.string()?;
            if self.objects == Objects::StdClass && name.first() == Some(&0) {
                return Err(JsonError::INVALID_PROPERTY_NAME);
            }
            let key = match self.objects {
                Objects::Array => Key::from_php_string(name),
                Objects::StdClass | Objects::AllKeys => Key::String(name),
            };
            self.whitespace();
            if !self.eat(b':') {
                return Err(self.unexpected());
            }
            self.whitespace();
            let value = self.value(depth)?;
            if let Some(entry) = index.get(&key).and_then(|&at| entries.get_mut(at)) {
                entry.1 = value
            } else {
                index.insert(key.clone(), entries.len());
                entries.push((key, value));
            }
            if self.closes(b'}', b']')? {
                break;
            }
        }
        entries.shrink_to_fit();
        Ok(entries)
    }

    /// `-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?`
    fn number(&mut self) -> Parsed<Value> {
        let start = self.pos;
        let digits = |p: &Parser<'_>| p.rest().iter().take_while(|b| b.is_ascii_digit()).count();
        self.eat(b'-');
        let int_len = digits(self);
        if int_len == 0 || (int_len > 1 && self.peek() == Some(b'0')) {
            return Err(JsonError::SYNTAX);
        }
        self.pos += int_len;
        let mut float = false;
        if self.eat(b'.') {
            let frac = digits(self);
            if frac == 0 {
                return Err(JsonError::SYNTAX);
            }
            self.pos += frac;
            float = true;
        }
        if self.eat(b'e') || self.eat(b'E') {
            let _ = self.eat(b'+') || self.eat(b'-');
            let exp = digits(self);
            if exp == 0 {
                return Err(JsonError::SYNTAX);
            }
            self.pos += exp;
            float = true;
        }
        // Only ASCII digits, signs, dots and exponents got this far.
        let text: String = self
            .src
            .get(start..self.pos)
            .unwrap_or_default()
            .iter()
            .map(|&b| char::from(b))
            .collect();
        if !float {
            // Integers that do not fit become floats, as in PHP.
            if let Ok(n) = text.parse::<i64>() {
                return Ok(Value::Int(n));
            }
        }
        // JSON's numbers always parse as floats, if only to infinity.
        let f = text.parse::<f64>().unwrap_or_default();
        Ok(Value::Float(Float::from_f64(f)))
    }

    /// A string after its opening quote is next, with escapes decoded and
    /// UTF-8 checked. The scan is driven by an iterator over the input, so
    /// it always ends; an unclosed one meets PHP's NUL terminator.
    fn string(&mut self) -> Parsed<Vec<u8>> {
        let rest = self.src.get(self.pos + 1..).unwrap_or_default();
        let mut out = Vec::new();
        let mut bytes = rest.iter().enumerate();
        while let Some((i, &b)) = bytes.next() {
            let after = rest.get(i + 1..).unwrap_or_default();
            let skip = match b {
                b'"' => {
                    self.pos += i + 2;
                    return Ok(out);
                }
                b'\\' => escape(after, &mut out)?,
                0x20..=0x7f => {
                    out.push(b);
                    0
                }
                ..0x20 => return Err(JsonError::CTRL_CHAR),
                _ => match utf8_sequence(rest.get(i..).unwrap_or_default()) {
                    Some(sequence) => {
                        out.extend_from_slice(sequence);
                        sequence.len() - 1
                    }
                    None if self.substitute => {
                        out.extend_from_slice("\u{fffd}".as_bytes());
                        0
                    }
                    None => return Err(JsonError::UTF8),
                },
            };
            for _ in 0..skip {
                bytes.next();
            }
        }
        Err(JsonError::CTRL_CHAR)
    }
}

/// Decodes the escape after a backslash (`after` starts right after it)
/// into `out`, and returns how many bytes of `after` it used.
fn escape(after: &[u8], out: &mut Vec<u8>) -> Parsed<usize> {
    let simple = match after.first() {
        Some(b'"') => b'"',
        Some(b'\\') => b'\\',
        Some(b'/') => b'/',
        Some(b'b') => 0x08,
        Some(b'f') => 0x0c,
        Some(b'n') => b'\n',
        Some(b'r') => b'\r',
        Some(b't') => b'\t',
        Some(b'u') => {
            let unit = hex4(after.get(1..).unwrap_or_default()).ok_or(JsonError::SYNTAX)?;
            let (code, used) = match unit {
                0xd800..=0xdbff => {
                    // A high surrogate needs a low one right after.
                    let low = after
                        .get(5..)
                        .and_then(|next| next.strip_prefix(b"\\u"))
                        .and_then(hex4)
                        .filter(|low| (0xdc00..=0xdfff).contains(low))
                        .ok_or(JsonError::UTF16)?;
                    (0x10000 + ((unit - 0xd800) << 10) + (low - 0xdc00), 11)
                }
                0xdc00..=0xdfff => return Err(JsonError::UTF16),
                unit => (unit, 5),
            };
            // Surrogates were combined above, so every code is a char.
            let c = char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER);
            let mut buf = [0; 4];
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            return Ok(used);
        }
        _ => return Err(JsonError::SYNTAX),
    };
    out.push(simple);
    Ok(1)
}

/// Four hex digits at the start of `text`.
fn hex4(text: &[u8]) -> Option<u32> {
    text.get(..4)?
        .iter()
        .try_fold(0, |n, &b| char::from(b).to_digit(16).map(|d| n * 16 + d))
}

/// The valid multi-byte UTF-8 sequence starting `bytes`, or `None`.
fn utf8_sequence(bytes: &[u8]) -> Option<&[u8]> {
    let len = match bytes {
        [0xc2..=0xdf, ..] => 2,
        [0xe0..=0xef, ..] => 3,
        [0xf0..=0xf4, ..] => 4,
        _ => return None,
    };
    // from_utf8 rejects overlong forms, surrogates and values past U+10FFFF.
    let sequence = bytes.get(..len)?;
    std::str::from_utf8(sequence).ok().map(|_| sequence)
}

/// Which of `json_encode()`'s escapes apply.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Flags {
    /// None of the flags.
    Default,
    /// `JSON_UNESCAPED_SLASHES` alone.
    Slashes,
    /// `JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE`.
    Unescaped,
    /// Those with `JSON_HEX_TAG | JSON_UNESCAPED_LINE_TERMINATORS`.
    ScriptData,
    /// `JSON_HEX_TAG | JSON_UNESCAPED_SLASHES`.
    Localized,
    /// `JSON_UNESCAPED_SLASHES | JSON_HEX_TAG | JSON_HEX_AMP`.
    HexAmp,
}

/// `json_encode( $value )` with no flags, as `wp_json_encode()` calls it:
/// lists as arrays and other arrays as objects, an object as its public
/// properties, `/` and every non-ASCII character escaped. `None` where PHP
/// fails: a string that is not UTF-8, an infinite or NaN float, or a
/// serialized payload.
pub fn json_encode(value: &Value) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    encode_value(value, Flags::Default, &mut out)?;
    Some(out)
}

/// `json_encode( $value, JSON_PRETTY_PRINT )`: [`json_encode`] with each
/// item on its own line, indented four spaces a level, and `": "` after keys.
pub fn json_encode_pretty(value: &Value) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    encode_indented(value, Flags::Default, Some(0), false, &mut out)?;
    Some(out)
}

/// `json_encode( $value, JSON_UNESCAPED_SLASHES | JSON_PRETTY_PRINT )`, as a
/// Customizer changeset is stored: [`json_encode_pretty`] with `/` as it is.
pub fn json_encode_pretty_slashes(value: &Value) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    encode_indented(value, Flags::Slashes, Some(0), false, &mut out)?;
    Some(out)
}

/// `json_encode( $value, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE )`,
/// as `serialize_block_attributes()` calls it. U+2028 and U+2029 stay
/// escaped, as PHP keeps them without `JSON_UNESCAPED_LINE_TERMINATORS`.
pub fn json_encode_unescaped(value: &Value) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    encode_value(value, Flags::Unescaped, &mut out)?;
    Some(out)
}

/// `json_encode()` with `JSON_HEX_TAG | JSON_UNESCAPED_SLASHES |
/// JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_LINE_TERMINATORS`, as
/// `print_script_module_data()` calls it: `<` and `>` escaped, nothing
/// else beyond JSON's own.
pub fn json_encode_script_data(value: &Value) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    encode_value(value, Flags::ScriptData, &mut out)?;
    Some(out)
}

/// `json_encode()` with `JSON_HEX_TAG | JSON_UNESCAPED_SLASHES`, as
/// `wp_localize_script()` calls it: non-ASCII characters stay escaped.
pub fn json_encode_localized(value: &Value) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    encode_value(value, Flags::Localized, &mut out)?;
    Some(out)
}

/// `json_encode()` with `JSON_UNESCAPED_SLASHES | JSON_HEX_TAG |
/// JSON_HEX_AMP`, as global styles posts are stored: `&` escaped too.
pub fn json_encode_hex_amp(value: &Value) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    encode_value(value, Flags::HexAmp, &mut out)?;
    Some(out)
}

/// Re-encodes a JSON object or array for `wp_localize_script()`
/// (`JSON_HEX_TAG | JSON_UNESCAPED_SLASHES`), running `decode` on each
/// top-level scalar's PHP string form. Keeps JSON objects as objects,
/// including `{}` and numeric or NUL-prefixed keys, and JSON arrays as
/// arrays. `None` for invalid JSON, a top-level scalar, or a non-finite
/// float.
pub fn json_localize(json: &[u8], decode: impl Fn(&[u8]) -> Vec<u8>) -> Option<Vec<u8>> {
    let mut value = decode_with(json, false, Objects::AllKeys).ok()?;
    let entries = match &mut value {
        Value::Array(entries) => entries,
        Value::Object { properties, .. } => properties,
        _ => return None,
    };
    for (_, item) in entries {
        if let Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::String(_) = item {
            *item = Value::String(decode(&item.to_php_string()));
        }
    }
    let mut out = Vec::new();
    encode_indented(&value, Flags::Localized, None, true, &mut out)?;
    Some(out)
}

fn encode_value(value: &Value, flags: Flags, out: &mut Vec<u8>) -> Option<()> {
    encode_indented(value, flags, None, false, out)
}

/// A new line and the indentation of `depth`, when pretty printing.
fn new_line(depth: Option<usize>, out: &mut Vec<u8>) {
    if let Some(depth) = depth {
        out.push(b'\n');
        out.extend(std::iter::repeat_n(b' ', depth * 4));
    }
}

/// [`encode_value`], pretty printed at `depth` when it is set.
fn encode_indented(
    value: &Value,
    flags: Flags,
    depth: Option<usize>,
    all_properties: bool,
    out: &mut Vec<u8>,
) -> Option<()> {
    let inner = depth.map(|depth| depth + 1);
    let colon: &[u8] = if depth.is_some() { b": " } else { b":" };
    match value {
        Value::Null => out.extend_from_slice(b"null"),
        Value::Bool(true) => out.extend_from_slice(b"true"),
        Value::Bool(false) => out.extend_from_slice(b"false"),
        Value::Int(n) => out.extend_from_slice(n.to_string().as_bytes()),
        Value::Float(f) => {
            let number = f.to_f64();
            if !number.is_finite() {
                return None;
            }
            out.extend_from_slice(
                crate::float::php_format(number)
                    .replace('E', "e")
                    .as_bytes(),
            );
        }
        Value::String(text) => encode_string(text, flags, out)?,
        Value::Array(entries) => {
            let list = entries
                .iter()
                .zip(0..)
                .all(|((key, _), i)| *key == Key::Int(i));
            out.push(if list { b'[' } else { b'{' });
            for (i, (key, item)) in entries.iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                new_line(inner, out);
                if !list {
                    let name = match key {
                        Key::Int(n) => n.to_string().into_bytes(),
                        Key::String(name) => name.clone(),
                    };
                    encode_string(&name, flags, out)?;
                    out.extend_from_slice(colon);
                }
                encode_indented(item, flags, inner, all_properties, out)?;
            }
            if !entries.is_empty() {
                new_line(depth, out);
            }
            out.push(if list { b']' } else { b'}' });
        }
        Value::Object { properties, .. } => {
            out.push(b'{');
            let public = properties.iter().filter(|(key, _)| {
                all_properties || !matches!(key, Key::String(name) if name.first() == Some(&0))
            });
            let mut any = false;
            for (i, (key, item)) in public.enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                new_line(inner, out);
                encode_string(&key.to_php_string(), flags, out)?;
                out.extend_from_slice(colon);
                encode_indented(item, flags, inner, all_properties, out)?;
                any = true;
            }
            if any {
                new_line(depth, out);
            }
            out.push(b'}');
        }
        _ => return None,
    }
    Some(())
}

fn encode_string(text: &[u8], flags: Flags, out: &mut Vec<u8>) -> Option<()> {
    let text = std::str::from_utf8(text).ok()?;
    out.push(b'"');
    // The characters from `copied` on go out as they are.
    let mut copied = 0;
    for (at, c) in text.char_indices() {
        // Plain printable characters no flag changes are copied in runs.
        if matches!(c, ' '..='~' | '\u{7f}') && !matches!(c, '"' | '\\' | '/' | '<' | '>' | '&') {
            continue;
        }
        out.extend_from_slice(text.get(copied..at).unwrap_or_default().as_bytes());
        copied = at + c.len_utf8();
        match c {
            '"' => out.extend_from_slice(b"\\\""),
            '\\' => out.extend_from_slice(b"\\\\"),
            '/' if flags == Flags::Default => out.extend_from_slice(b"\\/"),
            '<' if matches!(flags, Flags::ScriptData | Flags::Localized | Flags::HexAmp) => {
                out.extend_from_slice(b"\\u003C");
            }
            '>' if matches!(flags, Flags::ScriptData | Flags::Localized | Flags::HexAmp) => {
                out.extend_from_slice(b"\\u003E");
            }
            '&' if flags == Flags::HexAmp => out.extend_from_slice(b"\\u0026"),
            '\u{8}' => out.extend_from_slice(b"\\b"),
            '\u{c}' => out.extend_from_slice(b"\\f"),
            '\n' => out.extend_from_slice(b"\\n"),
            '\r' => out.extend_from_slice(b"\\r"),
            '\t' => out.extend_from_slice(b"\\t"),
            ' '..='~' | '\u{7f}' => out.push(c as u8),
            '\u{80}'..
                if flags == Flags::ScriptData
                    || flags == Flags::Unescaped && !matches!(c, '\u{2028}' | '\u{2029}') =>
            {
                out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
            }
            _ => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    out.extend_from_slice(format!("\\u{unit:04x}").as_bytes());
                }
            }
        }
    }
    out.extend_from_slice(text.get(copied..).unwrap_or_default().as_bytes());
    out.push(b'"');
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn object_decoding_preserves_numeric_properties_and_empty_objects() {
        let input = br#"[{},{"0":{"0":null},"1":[],"0":{"0":1}}]"#;
        let value = json_decode_objects(input).unwrap();
        let expected = br#"[{},{"0":{"0":1},"1":[]}]"#;
        assert_eq!(json_encode(&value).unwrap(), expected);
        assert_eq!(json_decode_objects(b"{"), None);
        assert_eq!(json_decode_objects(b"0"), Some(Value::Int(0)));
        // Property names starting with NUL are refused, as PHP's json_decode($json, false) does.
        for bad in [
            &br#"{"\u0000k":"v"}"#[..],
            br#"{"\u0000":"v"}"#,
            br#"{"a":{"\u0000k":"v"}}"#,
            br#"[{"\u0000k":"v"}]"#,
        ] {
            assert_eq!(json_decode_objects(bad), None, "{bad:?}");
            assert!(json_decode(bad).is_some(), "{bad:?}");
        }
        let allowed = br#"{"a\u0000b":"v","":"e"}"#;
        let decoded = json_decode_objects(allowed).unwrap();
        assert_eq!(json_encode(&decoded).unwrap(), allowed);
        assert_eq!(json_decode_objects(b"\"\xff\""), None);
        assert_eq!(
            JsonError::INVALID_PROPERTY_NAME.message(),
            "The decoded property name is invalid"
        );
    }

    #[test]
    fn json_localize_keeps_objects_and_nul_prefixed_keys() {
        let mark = |bytes: &[u8]| [b"[".as_slice(), bytes, b"]"].concat();
        let object = br#"{"\u0000k":"a","n":{"\u0000x":"b"},"0":{"0":null},"e":{},"l":[]}"#;
        assert_eq!(
            json_localize(object, mark).unwrap(),
            br#"{"\u0000k":"[a]","n":{"\u0000x":"b"},"0":{"0":null},"e":{},"l":[]}"#
        );
        let scalars = br#"{"t":true,"b":false,"i":2,"f":1.5,"z":null}"#;
        assert_eq!(
            json_localize(scalars, mark).unwrap(),
            br#"{"t":"[1]","b":"[]","i":"[2]","f":"[1.5]","z":null}"#
        );
        let list = br#"[true,2,1.5,"<a/b>",null,{"\u0000k":"v"}]"#;
        assert_eq!(
            json_localize(list, mark).unwrap(),
            br#"["[1]","[2]","[1.5]","[\u003Ca/b\u003E]",null,{"\u0000k":"v"}]"#
        );
        assert_eq!(json_localize(b"{", mark), None);
        assert_eq!(json_localize(b"1", mark), None);
        assert_eq!(json_localize(b"[\"\xff\"]", mark), None);
        assert_eq!(json_localize(br#"{"a":[1e400]}"#, mark), None);
    }

    fn decode(json: &str) -> Option<Value> {
        json_decode(json.as_bytes())
    }

    fn php(json: &str) -> String {
        decode(json).map_or("error".to_string(), |v| {
            String::from_utf8(crate::encode(&v)).unwrap()
        })
    }

    /// Runs of plain text around the characters a flag changes.
    #[test]
    fn plain_runs_around_escapes() {
        let text = Value::String("ab/cd<e>&f\"g\u{e9}h".as_bytes().to_vec());
        let encoded = |encode: fn(&Value) -> Option<Vec<u8>>| {
            String::from_utf8(encode(&text).unwrap()).unwrap()
        };
        assert_eq!(encoded(json_encode), r#""ab\/cd<e>&f\"g\u00e9h""#);
        assert_eq!(
            encoded(json_encode_hex_amp),
            r#""ab/cd\u003Ce\u003E\u0026f\"g\u00e9h""#
        );
        assert_eq!(
            encoded(json_encode_script_data),
            "\"ab/cd\\u003Ce\\u003E&f\\\"g\u{e9}h\""
        );
    }

    #[test]
    fn scalars() {
        assert_eq!(php("true"), "b:1;");
        assert_eq!(php("false"), "b:0;");
        assert_eq!(php("null"), "N;");
        assert_eq!(php(" \t\r\n7 \n"), "i:7;");
        for bad in ["", "TRUE", "nul", "nulll", "x", "1 2", " "] {
            assert_eq!(php(bad), "error", "{bad:?}");
        }
    }

    #[test]
    fn numbers() {
        assert_eq!(php("0"), "i:0;");
        assert_eq!(php("-0"), "i:0;");
        assert_eq!(php("-12"), "i:-12;");
        assert_eq!(php("9223372036854775807"), "i:9223372036854775807;");
        assert_eq!(php("-9223372036854775808"), "i:-9223372036854775808;");
        assert_eq!(php("9223372036854775808"), "d:9.223372036854776E+18;");
        assert_eq!(php("1.5"), "d:1.5;");
        assert_eq!(php("-0.0"), "d:-0;");
        assert_eq!(php("1e2"), "d:100;");
        assert_eq!(php("1E+2"), "d:100;");
        assert_eq!(php("1e-2"), "d:0.01;");
        assert_eq!(php("1e400"), "d:INF;");
        for bad in [
            "01", "-", "--1", "+1", ".5", "5.", "1e", "1e+", "1.e1", "-a",
        ] {
            assert_eq!(php(bad), "error", "{bad:?}");
        }
    }

    #[test]
    fn strings() {
        assert_eq!(
            php(r#""a\"\\\/\b\f\n\r\t""#),
            "s:9:\"a\"\\/\u{8}\u{c}\n\r\t\";"
        );
        assert_eq!(php(r#""\u00e9\u00E9""#), "s:4:\"\u{e9}\u{e9}\";");
        assert_eq!(php(r#""\ud83d\ude00""#), "s:4:\"\u{1F600}\";");
        assert_eq!(php(r#""\u0000""#), "s:1:\"\u{0}\";");
        assert_eq!(
            php("\"\u{e9}\u{20ac}\u{1F600}\u{7f}\""),
            "s:10:\"\u{e9}\u{20ac}\u{1F600}\u{7f}\";"
        );
        for bad in [
            r#""\ud83d""#,
            r#""\ude00""#,
            r#""\ud83d\u0041""#,
            r#""\ud83dx""#,
            r#""\ud83d\uzzzz""#,
            r#""\u12""#,
            r#""\uzzzz""#,
            r#""\x""#,
            "\"\\",
            "\"a",
            "\"\u{1}\"",
        ] {
            assert_eq!(php(bad), "error", "{bad:?}");
        }
        for bytes in [
            &b"\"\xff\""[..],
            b"\"\xc0\x80\"",
            b"\"\xed\xa0\x80\"",
            b"\"\xf4\x90\x80\x80\"",
            b"\"\xe2\x82\"",
            b"\"\xc3",
            b"\"\x80\"",
        ] {
            assert_eq!(json_decode(bytes), None, "{bytes:?}");
        }
    }

    #[test]
    fn values_are_counted_up_to_a_bound() {
        let json = br#"[1,{"a":[],"b":"x"}]"#;
        assert_eq!(
            json_decode_bounded(json, 5),
            Some(json_decode_checked(json))
        );
        assert_eq!(json_decode_bounded(json, 4), None);
        assert_eq!(json_decode_bounded(b"[1", 9), Some(Err(JsonError::SYNTAX)));
    }

    /// Arrays and objects keep no room they do not fill, whatever they hold.
    #[test]
    fn decoded_lists_take_no_spare_room() {
        fn spare(value: &Value) -> usize {
            let Value::Array(entries) = value else {
                return 0;
            };
            let inner = entries.iter().map(|(_, value)| spare(value));
            entries.capacity() - entries.len() + inner.sum::<usize>()
        }
        let value = json_decode(br#"[[0],[0],{"a":{"b":[1,2,3,4,5]}}]"#).unwrap();
        assert_eq!(spare(&value), 0);
    }

    #[test]
    fn arrays() {
        assert_eq!(php("[]"), "a:0:{}");
        assert_eq!(php(" [ 1 , \"b\" ] "), "a:2:{i:0;i:1;i:1;s:1:\"b\";}");
        assert_eq!(php("[[1]]"), "a:1:{i:0;a:1:{i:0;i:1;}}");
        for bad in ["[1,]", "[,1]", "[1 2]", "[1", "[", "]"] {
            assert_eq!(php(bad), "error", "{bad:?}");
        }
    }

    #[test]
    fn objects() {
        assert_eq!(php("{}"), "a:0:{}");
        assert_eq!(
            php(r#"{ "a" : 1 , "b" : [ ] }"#),
            "a:2:{s:1:\"a\";i:1;s:1:\"b\";a:0:{}}"
        );
        // A repeated key keeps its first place and takes the last value.
        assert_eq!(
            php(r#"{"a":1,"b":2,"a":3}"#),
            "a:2:{s:1:\"a\";i:3;s:1:\"b\";i:2;}"
        );
        assert_eq!(php(r#"{"1":"x","1":"y"}"#), "a:1:{i:1;s:1:\"y\";}");
        for bad in [
            "{\"a\":1,}",
            "{\"a\" 1}",
            "{1:2}",
            "{\"a\":1",
            "{\"a\":}",
            "{\"a",
            "{",
            "}",
            "{\"a\":1 \"b\":2}",
        ] {
            assert_eq!(php(bad), "error", "{bad:?}");
        }
    }

    #[test]
    fn integer_like_keys_become_integers() {
        let key = |text: &str| Key::from_php_string(text.as_bytes().to_vec());
        let string = |text: &str| Key::String(text.as_bytes().to_vec());
        assert_eq!(key("0"), Key::Int(0));
        assert_eq!(key("7"), Key::Int(7));
        assert_eq!(key("-5"), Key::Int(-5));
        assert_eq!(key("9223372036854775807"), Key::Int(i64::MAX));
        assert_eq!(key("-9223372036854775808"), Key::Int(i64::MIN));
        for text in [
            "",
            "-",
            "-0",
            "07",
            "-07",
            "00",
            "1a",
            " 1",
            "+1",
            "9223372036854775808",
            "-9223372036854775809",
            "\u{e9}",
        ] {
            assert_eq!(key(text), string(text), "{text:?}");
        }
    }

    #[test]
    fn nesting_stops_where_php_stops() {
        let nested = |depth: usize| format!("{}{}", "[".repeat(depth), "]".repeat(depth));
        assert!(decode(&nested(JSON_MAX_DEPTH - 1)).is_some());
        assert_eq!(decode(&nested(JSON_MAX_DEPTH)), None);
        let objects = |depth: usize| {
            format!(
                "{}{{}}{}",
                "{\"a\":".repeat(depth - 1),
                "}".repeat(depth - 1)
            )
        };
        assert!(decode(&objects(JSON_MAX_DEPTH - 1)).is_some());
        assert_eq!(decode(&objects(JSON_MAX_DEPTH)), None);
    }

    /// Every case of `reference/phpser/json-golden.php`.
    #[test]
    fn json_encode_matches_php() {
        let golden = include_str!("../tests/golden/json-encode.tsv");
        for line in golden.lines() {
            let mut fields = line.split('\t').map(hyscribe_testkit::unhex);
            let mut field = || fields.next().unwrap();
            let (value, php, unescaped, script) = (field(), field(), field(), field());
            let (pretty, localized, hex_amp) = (field(), field(), field());
            let value = crate::decode(&value).unwrap();
            assert_eq!(json_encode(&value), Some(php), "{value:?}");
            // Slashes as they are: the escape's backslash before one goes.
            let slashes = String::from_utf8(pretty.clone())
                .unwrap()
                .replace("\\/", "/");
            assert_eq!(
                json_encode_pretty_slashes(&value),
                Some(slashes.into_bytes()),
                "{value:?}"
            );
            assert_eq!(json_encode_pretty(&value), Some(pretty), "{value:?}");
            assert_eq!(json_encode_unescaped(&value), Some(unescaped), "{value:?}");
            assert_eq!(json_encode_script_data(&value), Some(script), "{value:?}");
            assert_eq!(json_encode_localized(&value), Some(localized), "{value:?}");
            assert_eq!(json_encode_hex_amp(&value), Some(hex_amp), "{value:?}");
        }
        assert!(golden.lines().count() > 30);
    }

    #[test]
    fn json_encode_fails_where_php_does() {
        assert_eq!(json_encode(&Value::String(vec![0xff])), None);
        assert_eq!(
            json_encode(&Value::Float(crate::Float::from_f64(f64::NAN))),
            None
        );
        assert_eq!(json_encode(&Value::Enum(b"Suit:Hearts".to_vec())), None);
        assert_eq!(json_encode_script_data(&Value::String(vec![0xff])), None);
        assert_eq!(json_encode_localized(&Value::String(vec![0xff])), None);
        assert_eq!(json_encode_hex_amp(&Value::String(vec![0xff])), None);
        assert_eq!(json_encode_pretty(&Value::String(vec![0xff])), None);
        assert_eq!(json_encode_pretty_slashes(&Value::String(vec![0xff])), None);
        for properties in [
            vec![(Key::String(vec![0xff]), Value::Null)],
            vec![(Key::Int(0), Value::String(vec![0xff]))],
        ] {
            let object = Value::Object {
                class: b"C".to_vec(),
                properties,
            };
            assert_eq!(json_encode(&object), None);
        }
        let nested = Value::Array(vec![(Key::String(vec![0xff]), Value::Null)]);
        assert_eq!(json_encode(&nested), None);
        assert_eq!(
            json_encode(&Value::Array(vec![(Key::Int(0), Value::Ref(1))])),
            None
        );
        // Form feeds and backspaces have short escapes.
        assert_eq!(
            json_encode(&Value::String(b"\x08\x0c".to_vec())),
            Some(br#""\b\f""#.to_vec())
        );
    }
}
