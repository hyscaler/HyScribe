// SPDX-License-Identifier: AGPL-3.0-or-later

//! The XML of a store's list and error bodies. The reader is made for those
//! two shapes and nothing else: no DTD, so no entity beyond the five of the
//! language and numeric ones, bounded depth, names and text, and no
//! recursion. Every input gives events or an error, never a panic.

/// The most bytes of XML read.
pub const MAX_BYTES: usize = 8 << 20;

/// The deepest nesting read.
const MAX_DEPTH: usize = 16;

/// The longest element name read.
const MAX_NAME: usize = 64;

/// The longest text node read.
const MAX_TEXT: usize = 64 << 10;

/// Why a body is not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Not well formed.
    Syntax,
    /// A DTD or an entity declaration, which a store never sends.
    Doctype,
    /// Over a limit.
    TooLarge,
}

/// What a reader finds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// An element opens, its name without a namespace prefix.
    Start(String),
    /// An element closes.
    End(String),
    /// Text, entities decoded; never only white space.
    Text(String),
}

/// `name` without its namespace prefix, `None` when it is not a name.
fn local(name: &str) -> Option<&str> {
    let local = name.rsplit(':').next().unwrap_or_default();
    let valid = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ':');
    (!local.is_empty() && name.len() <= MAX_NAME && name.chars().all(valid)).then_some(local)
}

/// `text` with its entities decoded.
fn decode(text: &str) -> Result<String, Error> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(rest.get(..at).unwrap_or_default());
        let after = rest.get(at + 1..).unwrap_or_default();
        let end = after.find(';').ok_or(Error::Syntax)?;
        let entity = after.get(..end).unwrap_or_default();
        let number = |digits: &str, radix| u32::from_str_radix(digits, radix).ok();
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => match entity.strip_prefix('#') {
                Some(hex) if hex.starts_with(['x', 'X']) => {
                    number(hex.get(1..).unwrap_or_default(), 16).and_then(char::from_u32)
                }
                Some(digits) => number(digits, 10).and_then(char::from_u32),
                None => None,
            },
        };
        out.push(decoded.ok_or(Error::Syntax)?);
        rest = after.get(end + 1..).unwrap_or_default();
    }
    out.push_str(rest);
    Ok(out)
}

/// The text of `text` as an event, none when it is only white space.
fn text_event(events: &mut Vec<Event>, text: &str, raw: bool) -> Result<(), Error> {
    if text.len() > MAX_TEXT {
        return Err(Error::TooLarge);
    }
    if text.trim().is_empty() {
        return Ok(());
    }
    let text = if raw { text.to_string() } else { decode(text)? };
    events.push(Event::Text(text));
    Ok(())
}

/// The end of the tag that starts at `tag`, the text after `<`: its
/// content and what follows `>`. A `>` inside a quoted attribute value is
/// not the end.
fn tag_end(tag: &str) -> Result<(&str, &str), Error> {
    let mut quote = None;
    for (at, c) in tag.char_indices() {
        match (quote, c) {
            (None, '>') => {
                let (content, rest) = tag.split_at(at);
                return Ok((content, rest.get(1..).unwrap_or_default()));
            }
            (None, '"' | '\'') => quote = Some(c),
            (Some(open), _) if open == c => quote = None,
            _ => {}
        }
    }
    Err(Error::Syntax)
}

/// The events of `input`.
pub fn parse(input: &[u8]) -> Result<Vec<Event>, Error> {
    if input.len() > MAX_BYTES {
        return Err(Error::TooLarge);
    }
    let mut rest = std::str::from_utf8(input).map_err(|_| Error::Syntax)?;
    let mut events = Vec::new();
    let mut open: Vec<&str> = Vec::new();
    while !rest.is_empty() {
        let Some(at) = rest.find('<') else {
            // Text after the last tag is only white space in a document.
            return match rest.trim().is_empty() && open.is_empty() {
                true => Ok(events),
                false => Err(Error::Syntax),
            };
        };
        text_event(&mut events, rest.get(..at).unwrap_or_default(), false)?;
        let tag = rest.get(at + 1..).unwrap_or_default();
        if let Some(body) = tag.strip_prefix("![CDATA[") {
            let end = body.find("]]>").ok_or(Error::Syntax)?;
            text_event(&mut events, body.get(..end).unwrap_or_default(), true)?;
            rest = body.get(end + 3..).unwrap_or_default();
        } else if let Some(body) = tag.strip_prefix("!--") {
            let end = body.find("-->").ok_or(Error::Syntax)?;
            rest = body.get(end + 3..).unwrap_or_default();
        } else if tag.starts_with('!') {
            return Err(Error::Doctype);
        } else if let Some(body) = tag.strip_prefix('?') {
            let end = body.find("?>").ok_or(Error::Syntax)?;
            rest = body.get(end + 2..).unwrap_or_default();
        } else if let Some(body) = tag.strip_prefix('/') {
            let (content, after) = tag_end(body)?;
            let name = local(content.trim_end()).ok_or(Error::Syntax)?;
            match open.pop() {
                Some(top) if top == name => events.push(Event::End(name.to_string())),
                _ => return Err(Error::Syntax),
            }
            rest = after;
        } else {
            let (content, after) = tag_end(tag)?;
            let (content, closed) = match content.strip_suffix('/') {
                Some(content) => (content, true),
                None => (content, false),
            };
            let name = content.split_whitespace().next().unwrap_or_default();
            let name = local(name).ok_or(Error::Syntax)?;
            events.push(Event::Start(name.to_string()));
            if closed {
                events.push(Event::End(name.to_string()));
            } else {
                if open.len() >= MAX_DEPTH {
                    return Err(Error::TooLarge);
                }
                open.push(name);
            }
            rest = after;
        }
    }
    match open.is_empty() {
        true => Ok(events),
        false => Err(Error::Syntax),
    }
}

/// One object of a listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The object's key.
    pub key: String,
    /// Its size in bytes.
    pub size: u64,
}

/// A page of `ListObjectsV2`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    /// The objects of the page.
    pub objects: Vec<Entry>,
    /// Whether there are more pages.
    pub truncated: bool,
    /// Where the next page starts.
    pub next: Option<String>,
}

/// `text` percent decoded, as `encoding-type=url` encodes a key: a `+` is a
/// space, and a plus in a key is `%2B`.
pub fn percent_decode(text: &str) -> Option<String> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        match byte {
            b'+' => out.push(b' '),
            b'%' => {
                let pair = [bytes.next()?, bytes.next()?];
                let pair = std::str::from_utf8(&pair).ok()?;
                out.push(u8::from_str_radix(pair, 16).ok()?);
            }
            other => out.push(other),
        }
    }
    String::from_utf8(out).ok()
}

/// The page of objects in the body of a `ListObjectsV2` answer, asked with
/// `encoding-type=url`.
pub fn listing(input: &[u8]) -> Result<Listing, Error> {
    let mut page = Listing::default();
    let mut path: Vec<String> = Vec::new();
    let (mut key, mut size) = (None, None);
    for event in parse(input)? {
        match event {
            Event::Start(name) => path.push(name),
            Event::End(name) => {
                if name == "Contents" {
                    let (key, size) = (key.take(), size.take());
                    page.objects.push(Entry {
                        key: key.ok_or(Error::Syntax)?,
                        size: size.ok_or(Error::Syntax)?,
                    });
                }
                path.pop();
            }
            Event::Text(text) => {
                let names: Vec<&str> = path.iter().map(String::as_str).collect();
                match names.as_slice() {
                    ["ListBucketResult", "IsTruncated"] => page.truncated = text == "true",
                    ["ListBucketResult", "NextContinuationToken"] => page.next = Some(text),
                    ["ListBucketResult", "Contents", "Key"] => {
                        key = Some(percent_decode(&text).ok_or(Error::Syntax)?);
                    }
                    ["ListBucketResult", "Contents", "Size"] => {
                        size = Some(text.parse().map_err(|_| Error::Syntax)?);
                    }
                    _ => {}
                }
            }
        }
    }
    Ok(page)
}

/// The page of blobs in the body of a `List Blobs` answer: `NextMarker` is
/// where the next page starts, not there on the last.
pub fn azure_listing(input: &[u8]) -> Result<Listing, Error> {
    let mut page = Listing::default();
    let mut path: Vec<String> = Vec::new();
    let (mut name, mut size) = (None, None);
    for event in parse(input)? {
        match event {
            Event::Start(element) => path.push(element),
            Event::End(element) => {
                if element == "Blob" {
                    let (key, size) = (name.take(), size.take());
                    page.objects.push(Entry {
                        key: key.ok_or(Error::Syntax)?,
                        size: size.ok_or(Error::Syntax)?,
                    });
                }
                path.pop();
            }
            Event::Text(text) => {
                let names: Vec<&str> = path.iter().map(String::as_str).collect();
                match names.as_slice() {
                    ["EnumerationResults", "NextMarker"] => {
                        page.truncated = true;
                        page.next = Some(text);
                    }
                    ["EnumerationResults", "Blobs", "Blob", "Name"] => name = Some(text),
                    [
                        "EnumerationResults",
                        "Blobs",
                        "Blob",
                        "Properties",
                        "Content-Length",
                    ] => {
                        size = Some(text.parse().map_err(|_| Error::Syntax)?);
                    }
                    _ => {}
                }
            }
        }
    }
    Ok(page)
}

/// What a store's error body says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Failure {
    /// The machine's name for it: `NoSuchKey`, `SignatureDoesNotMatch`.
    pub code: String,
    /// The store's sentence.
    pub message: String,
}

/// The `Code` and `Message` of an `<Error>` body: empty ones for any other.
pub fn failure(input: &[u8]) -> Failure {
    let mut found = Failure::default();
    let mut path: Vec<String> = Vec::new();
    for event in parse(input).unwrap_or_default() {
        match event {
            Event::Start(name) => path.push(name),
            Event::End(_) => {
                path.pop();
            }
            Event::Text(text) => match path
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .as_slice()
            {
                ["Error", "Code"] => found.code = text,
                ["Error", "Message"] => found.message = text,
                _ => {}
            },
        }
    }
    found
}

#[cfg(test)]
mod tests;
