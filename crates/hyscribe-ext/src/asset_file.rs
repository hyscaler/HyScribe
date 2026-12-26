// SPDX-License-Identifier: AGPL-3.0-or-later

//! The `.asset.php` file a build puts beside a script, read as data: one
//! `return` of an array of literals. Nothing in it runs, and a file with
//! anything else in it is not read at all.

use hyscribe_phpser::{Key, Value, lookup};

/// The largest file read, the deepest array and the most entries of all its
/// arrays together.
pub const MAX_BYTES: usize = 64 * 1024;
const MAX_DEPTH: usize = 4;
const MAX_ENTRIES: usize = 512;

/// What `register_block_script_handle()` and
/// `register_block_script_module_id()` take from the file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AssetFile {
    /// `handle`.
    pub handle: Option<String>,
    /// The handles or module ids among `dependencies`, and whether a module
    /// is a dynamic import.
    pub dependencies: Vec<(String, bool)>,
    /// `version`: the outer none leaves the block's own, the inner one is
    /// WordPress's.
    pub version: Option<Option<String>>,
}

/// The data of `file`; none for one that is more than data.
pub fn asset_file(file: &[u8]) -> Option<AssetFile> {
    let entries = returned(file)?;
    let text = |value: &Value| {
        let text = String::from_utf8(value.as_bytes()?.to_vec()).ok()?;
        Some(text).filter(|text| !text.is_empty())
    };
    let dependencies = lookup(&entries, "dependencies").and_then(Value::as_array);
    let dependency = |value: &Value| match value {
        Value::Array(entry) => {
            let dynamic = lookup(entry, "import").and_then(Value::as_bytes) == Some(b"dynamic");
            Some((text(lookup(entry, "id")?)?, dynamic))
        }
        value => Some((text(value)?, false)),
    };
    let version = lookup(&entries, "version").filter(|version| **version != Value::Null);
    Some(AssetFile {
        handle: lookup(&entries, "handle").and_then(text),
        dependencies: dependencies
            .unwrap_or_default()
            .iter()
            .filter_map(|(_, value)| dependency(value))
            .collect(),
        version: version.map(|version| match version {
            Value::Int(n) => Some(n.to_string()),
            version => text(version),
        }),
    })
}

/// The entries of the array the file returns.
fn returned(file: &[u8]) -> Option<Vec<(Key, Value)>> {
    if file.len() > MAX_BYTES {
        return None;
    }
    let mut reader = Reader {
        rest: file.strip_prefix(b"<?php")?,
        entries: 0,
    };
    // PHP's open tag ends with white space.
    reader
        .rest
        .first()
        .filter(|byte| byte.is_ascii_whitespace())?;
    reader.word("return")?;
    let Value::Array(entries) = reader.value(0)? else {
        return None;
    };
    reader.symbol(b";")?;
    reader.skip()?;
    let end = reader.rest.strip_prefix(b"?>").unwrap_or(reader.rest);
    end.iter().all(u8::is_ascii_whitespace).then_some(entries)
}

struct Reader<'a> {
    rest: &'a [u8],
    entries: usize,
}

impl Reader<'_> {
    /// Past white space and comments; none for a comment that never ends or
    /// one a closing tag ends.
    fn skip(&mut self) -> Option<()> {
        loop {
            self.rest = self.rest.trim_ascii_start();
            let line = self.rest.starts_with(b"//")
                || self.rest.starts_with(b"#") && !self.rest.starts_with(b"#[");
            if line {
                let end = self.rest.iter().position(|byte| *byte == b'\n');
                let (comment, rest) = self.rest.split_at(end.unwrap_or(self.rest.len()));
                if comment.windows(2).any(|two| two == b"?>") {
                    return None;
                }
                self.rest = rest;
            } else if let Some(comment) = self.rest.strip_prefix(b"/*") {
                let end = comment.windows(2).position(|two| two == b"*/")?;
                self.rest = comment.split_at(end + 2).1;
            } else {
                return Some(());
            }
        }
    }

    /// Past the next `symbol`.
    fn symbol(&mut self, symbol: &[u8]) -> Option<()> {
        self.skip()?;
        self.rest = self.rest.strip_prefix(symbol)?;
        Some(())
    }

    /// Past the next keyword, in any case.
    fn word(&mut self, word: &str) -> Option<()> {
        self.skip()?;
        let (found, rest) = self.rest.split_at_checked(word.len())?;
        let ends = !rest
            .first()
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_');
        if !ends || !found.eq_ignore_ascii_case(word.as_bytes()) {
            return None;
        }
        self.rest = rest;
        Some(())
    }

    fn value(&mut self, depth: usize) -> Option<Value> {
        for (word, value) in [
            ("null", Value::Null),
            ("true", Value::Bool(true)),
            ("false", Value::Bool(false)),
        ] {
            if self.word(word).is_some() {
                return Some(value);
            }
        }
        if self.word("array").is_some() {
            self.symbol(b"(")?;
            return self.array(b")", depth);
        }
        if self.symbol(b"[").is_some() {
            return self.array(b"]", depth);
        }
        let (&first, rest) = self.rest.split_first()?;
        match first {
            b'\'' | b'"' => {
                let (text, rest) = quoted(first, rest)?;
                self.rest = rest;
                Some(Value::String(text))
            }
            _ => self.number(),
        }
    }

    /// The entries up to `end`, a comma after the last allowed.
    fn array(&mut self, end: &[u8], depth: usize) -> Option<Value> {
        if depth >= MAX_DEPTH {
            return None;
        }
        let mut entries: Vec<(Key, Value)> = Vec::new();
        let mut next: i64 = 0;
        while self.symbol(end).is_none() {
            self.entries += 1;
            if self.entries > MAX_ENTRIES {
                return None;
            }
            let first = self.value(depth + 1)?;
            let (key, value) = if self.symbol(b"=>").is_some() {
                let key = match first {
                    Value::Int(n) => Key::Int(n),
                    Value::String(name) => Key::String(name),
                    _ => return None,
                };
                (key, self.value(depth + 1)?)
            } else {
                (Key::Int(next), first)
            };
            if let Key::Int(n) = key {
                next = next.max(n.checked_add(1)?);
            }
            match entries.iter_mut().find(|(known, _)| *known == key) {
                Some((_, known)) => *known = value,
                None => entries.push((key, value)),
            }
            if self.symbol(b",").is_none() {
                self.symbol(end)?;
                break;
            }
        }
        Some(Value::Array(entries))
    }

    /// A whole number of digits alone.
    fn number(&mut self) -> Option<Value> {
        let digits = self.rest.iter().take_while(|byte| byte.is_ascii_digit());
        let (digits, rest) = self.rest.split_at(digits.count());
        let plain = digits.len() == 1 || !digits.starts_with(b"0");
        let ends = !rest
            .first()
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_'));
        self.rest = rest;
        let number = std::str::from_utf8(digits).unwrap_or("").parse().ok()?;
        (plain && ends).then_some(Value::Int(number))
    }
}

/// A quoted string whose only escapes are of its quote and the backslash; in
/// double quotes, none with a `$`.
fn quoted(quote: u8, mut rest: &[u8]) -> Option<(Vec<u8>, &[u8])> {
    let mut text = Vec::new();
    loop {
        let (&byte, after) = rest.split_first()?;
        rest = after;
        if byte == quote {
            return Some((text, rest));
        }
        match (byte, rest.split_first()) {
            (b'\\', Some((&next, after))) if next == quote || next == b'\\' => {
                text.push(next);
                rest = after;
            }
            (b'\\' | b'$', _) if quote == b'"' => return None,
            _ => text.push(byte),
        }
    }
}

#[cfg(test)]
mod tests;
