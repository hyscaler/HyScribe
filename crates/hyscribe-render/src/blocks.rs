// SPDX-License-Identifier: AGPL-3.0-or-later

//! `parse_blocks()`: a port of WordPress's `WP_Block_Parser`, including its
//! handling of malformed input, so that every document splits into exactly
//! the blocks PHP WordPress sees.
//!
//! Delimiters are found as WordPress 7.2's `WP_Block_Processor` finds them,
//! in linear time: a comment is read once, to the end an HTML parser gives it.

use hyscribe_phpser::{
    Key, Value, is_empty_string, json_decode_substituting, json_encode_unescaped,
};

use crate::formatting::find;

/// One block, as `parse_blocks()` returns it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Block {
    /// `namespace/name`, or `None` for HTML between blocks.
    pub name: Option<String>,
    /// The decoded attributes; `None` where their JSON is invalid (PHP's
    /// `null`). Empty when the delimiter has none.
    pub attrs: Option<Vec<(Key, Value)>>,
    /// `innerBlocks`: the blocks nested between the delimiters, in document order.
    pub inner_blocks: Vec<Block>,
    /// The block's own HTML, without its inner blocks.
    pub inner_html: Vec<u8>,
    /// HTML chunks, with `None` where an inner block goes.
    pub inner_content: Vec<Option<Vec<u8>>>,
}

impl Block {
    fn freeform(html: &[u8]) -> Block {
        Block {
            name: None,
            attrs: Some(Vec::new()),
            inner_blocks: Vec::new(),
            inner_html: html.to_vec(),
            inner_content: vec![Some(html.to_vec())],
        }
    }

    fn named(name: String, attrs: Option<Vec<(Key, Value)>>) -> Block {
        Block {
            name: Some(name),
            attrs,
            inner_blocks: Vec::new(),
            inner_html: Vec::new(),
            inner_content: Vec::new(),
        }
    }

    /// The block as PHP's `(array) $block`, for comparing with PHP.
    pub fn to_php(&self) -> Value {
        let key = |name: &str| Key::String(name.as_bytes().to_vec());
        let string = |bytes: &[u8]| Value::String(bytes.to_vec());
        Value::Array(vec![
            (
                key("blockName"),
                self.name
                    .as_ref()
                    .map_or(Value::Null, |n| string(n.as_bytes())),
            ),
            (
                key("attrs"),
                self.attrs.clone().map_or(Value::Null, Value::Array),
            ),
            (key("innerBlocks"), list(&self.inner_blocks)),
            (key("innerHTML"), string(&self.inner_html)),
            (
                key("innerContent"),
                Value::Array(
                    self.inner_content
                        .iter()
                        .zip(0..)
                        .map(|(chunk, i)| {
                            (Key::Int(i), chunk.as_deref().map_or(Value::Null, string))
                        })
                        .collect(),
                ),
            ),
        ])
    }
}

/// A list of blocks as the PHP array `parse_blocks()` returns.
pub fn list(blocks: &[Block]) -> Value {
    Value::Array(
        blocks
            .iter()
            .zip(0..)
            .map(|(block, i)| (Key::Int(i), block.to_php()))
            .collect(),
    )
}

/// The HTML of `blocks` with every inner block put back in its place: what
/// `do_blocks()` outputs for static blocks. Dynamic blocks come later.
pub fn render(blocks: &[Block]) -> Vec<u8> {
    let mut out = Vec::new();
    for block in blocks {
        render_into(block, &mut out);
    }
    out
}

fn render_into(block: &Block, out: &mut Vec<u8>) {
    if block.name.is_none() {
        out.extend_from_slice(&block.inner_html);
        return;
    }
    let mut inner = block.inner_blocks.iter();
    for chunk in &block.inner_content {
        match chunk {
            Some(html) => out.extend_from_slice(html),
            None => {
                if let Some(child) = inner.next() {
                    render_into(child, out);
                }
            }
        }
    }
}

/// `serialize_blocks()`: the block markup `parse_blocks()` reads back as
/// `blocks`.
pub fn serialize_blocks(blocks: &[Block]) -> Vec<u8> {
    let mut out = Vec::new();
    for block in blocks {
        serialize_into(block, &mut out);
    }
    out
}

/// `serialize_block()` and `get_comment_delimited_block_content()`.
fn serialize_into(block: &Block, out: &mut Vec<u8>) {
    let mut content = Vec::new();
    let mut inner = block.inner_blocks.iter();
    for chunk in &block.inner_content {
        match chunk {
            Some(html) => content.extend_from_slice(html),
            None => inner
                .next()
                .into_iter()
                .for_each(|child| serialize_into(child, &mut content)),
        }
    }
    let attrs = block.attrs.as_deref().unwrap_or_default();
    out.extend(delimited(block.name.as_deref(), attrs, &content));
}

/// `get_comment_delimited_block_content()`.
pub(crate) fn delimited(name: Option<&str>, attrs: &[(Key, Value)], content: &[u8]) -> Vec<u8> {
    let Some(name) = name else {
        return content.to_vec();
    };
    let name = name.strip_prefix("core/").unwrap_or(name).as_bytes();
    let mut out = b"<!-- wp:".to_vec();
    out.extend_from_slice(name);
    out.push(b' ');
    if !attrs.is_empty() {
        out.extend_from_slice(&serialize_block_attributes(attrs));
        out.push(b' ');
    }
    if is_empty_string(content) {
        out.extend_from_slice(b"/-->");
        return out;
    }
    out.extend_from_slice(b"-->");
    out.extend_from_slice(content);
    out.extend_from_slice(b"<!-- /wp:");
    out.extend_from_slice(name);
    out.extend_from_slice(b" -->");
    out
}

/// `serialize_block_attributes()`: JSON that cannot close the comment or
/// open a tag. Attributes JSON cannot encode (an infinite float) give `''`.
pub(crate) fn serialize_block_attributes(attrs: &[(Key, Value)]) -> Vec<u8> {
    let json = json_encode_unescaped(&Value::Array(attrs.to_vec())).unwrap_or_default();
    let mut out = Vec::with_capacity(json.len());
    let mut rest = json.as_slice();
    while let Some(&byte) = rest.first() {
        let (with, used): (&[u8], usize) = match (byte, rest.get(..2).unwrap_or_default()) {
            (_, b"\\\\") => (b"\\u005c", 2),
            (_, b"--") => (b"\\u002d\\u002d", 2),
            (_, b"\\\"") => (b"\\u0022", 2),
            (b'<', _) => (b"\\u003c", 1),
            (b'>', _) => (b"\\u003e", 1),
            (b'&', _) => (b"\\u0026", 1),
            _ => (rest.get(..1).unwrap_or_default(), 1),
        };
        out.extend_from_slice(with);
        rest = rest.get(used..).unwrap_or_default();
    }
    out
}

/// Blocks nested deeper give no blocks at all: rendering recurses once per
/// level, and no real post comes near this.
pub(crate) const MAX_BLOCK_DEPTH: usize = 128;

/// Splits `document` into blocks, as WordPress's `parse_blocks()` does,
/// within [`MAX_BLOCK_DEPTH`].
pub fn parse_blocks(document: &[u8]) -> Vec<Block> {
    let mut parser = Parser {
        doc: document,
        offset: 0,
        output: Vec::new(),
        stack: Vec::new(),
    };
    // Every round but the last consumes a delimiter; the bound only rules
    // out a hang.
    for _ in 0..=document.len() {
        if !parser.proceed() {
            break;
        }
    }
    parser.output
}

/// The decoded attributes of the JSON of `delimiter`, one of `doc`'s: none
/// when it has none, `None` when it is not valid (PHP's `null`).
pub(crate) fn parsed_attributes(doc: &[u8], delimiter: &Delimiter) -> Option<Vec<(Key, Value)>> {
    let Some((at, length)) = delimiter.json else {
        return Some(Vec::new());
    };
    match json_decode_substituting(doc.get(at..at + length).unwrap_or_default()) {
        Ok(Value::Array(entries)) => Some(entries),
        _ => None,
    }
}

struct Frame {
    block: Block,
    token_start: usize,
    token_length: usize,
    prev_offset: usize,
    leading_html_start: Option<usize>,
}

struct Parser<'a> {
    doc: &'a [u8],
    offset: usize,
    output: Vec<Block>,
    stack: Vec<Frame>,
}

impl Parser<'_> {
    fn slice(&self, from: usize, to: usize) -> &[u8] {
        self.doc.get(from..to).unwrap_or_default()
    }

    /// One step of `WP_Block_Parser::proceed()`; `false` when done.
    fn proceed(&mut self) -> bool {
        let depth = self.stack.len();
        let Some(delimiter) = next_delimiter(self.doc, self.offset) else {
            if depth == 0 {
                self.add_freeform();
            } else {
                self.implicitly_close_and_add_all_open_blocks();
            }
            return false;
        };
        let (start, length) = (delimiter.start, delimiter.length);
        let leading = (start > self.offset).then_some(self.offset);
        match delimiter.kind {
            Kind::Void => {
                let block = Block::named(
                    delimiter.name.clone(),
                    parsed_attributes(self.doc, &delimiter),
                );
                let doc = self.doc;
                match self.stack.last_mut() {
                    None => {
                        if let Some(from) = leading {
                            let html = doc.get(from..start).unwrap_or_default();
                            self.output.push(Block::freeform(html));
                        }
                        self.output.push(block);
                    }
                    Some(parent) => add_inner_block(doc, parent, block, (start, length), None),
                }
                self.offset = start + length;
                true
            }
            Kind::Opener if depth == MAX_BLOCK_DEPTH => self.give_up(),
            Kind::Opener => {
                let block = Block::named(
                    delimiter.name.clone(),
                    parsed_attributes(self.doc, &delimiter),
                );
                self.stack.push(Frame {
                    block,
                    token_start: start,
                    token_length: length,
                    prev_offset: start + length,
                    leading_html_start: leading,
                });
                self.offset = start + length;
                true
            }
            Kind::Closer => self.close(start, length),
        }
    }

    fn close(&mut self, start: usize, length: usize) -> bool {
        let end = start + length;
        let doc = self.doc;
        match self.stack.len() {
            // A closer with nothing open: the rest is one HTML chunk.
            0 => {
                self.add_freeform();
                return false;
            }
            // Each arm has a frame to pop, and the last has the parent below it.
            1 => {
                for top in self.stack.pop().into_iter() {
                    self.finish(top, Some(start));
                }
            }
            _ => {
                for mut top in self.stack.pop().into_iter() {
                    let html = doc.get(top.prev_offset..start).unwrap_or_default();
                    if !html.is_empty() {
                        top.block.inner_html.extend_from_slice(html);
                        top.block.inner_content.push(Some(html.to_vec()));
                    }
                    let span = (top.token_start, top.token_length);
                    for parent in self.stack.last_mut().into_iter() {
                        let block = std::mem::take(&mut top.block);
                        add_inner_block(doc, parent, block, span, Some(end));
                    }
                }
            }
        }
        self.offset = end;
        true
    }

    fn give_up(&mut self) -> bool {
        self.output.clear();
        false
    }

    fn add_freeform(&mut self) {
        let html = self.slice(self.offset, self.doc.len());
        if !html.is_empty() {
            let block = Block::freeform(html);
            self.output.push(block);
        }
    }

    /// Closes `top` at `end` into the output, after the HTML in front of it.
    fn finish(&mut self, mut top: Frame, end: Option<usize>) {
        let html = self
            .slice(top.prev_offset, end.unwrap_or(self.doc.len()))
            .to_vec();
        if !html.is_empty() {
            top.block.inner_html.extend_from_slice(&html);
            top.block.inner_content.push(Some(html));
        }
        if let Some(from) = top.leading_html_start {
            let leading = self.slice(from, top.token_start).to_vec();
            self.output.push(Block::freeform(&leading));
        }
        self.output.push(top.block);
    }

    /// `implicitly_close_and_add_all_open_blocks()`: the blocks the document
    /// ends inside close into one another, the last opened innermost.
    fn implicitly_close_and_add_all_open_blocks(&mut self) {
        let mut last_closed: Option<Block> = None;
        let mut last_opener_at = self.doc.len();
        let mut last_leading_html = None;
        while let Some(mut top) = self.stack.pop() {
            let html = self.slice(top.prev_offset, last_opener_at).to_vec();
            if !html.is_empty() {
                top.block.inner_html.extend_from_slice(&html);
                top.block.inner_content.push(Some(html));
            }
            if let Some(inner) = last_closed.take() {
                top.block.inner_content.push(None);
                top.block.inner_blocks.push(inner);
            }
            last_opener_at = top.token_start;
            last_leading_html = top.leading_html_start;
            last_closed = Some(top.block);
        }
        if let Some(from) = last_leading_html.filter(|&from| last_opener_at > from) {
            let html = self.slice(from, last_opener_at).to_vec();
            self.output.push(Block::freeform(&html));
        }
        self.output.extend(last_closed);
        self.offset = self.doc.len();
    }
}

/// Adds `block` to `parent`, with the HTML between them, as
/// `WP_Block_Parser::add_inner_block()` does; `last_offset` is where the
/// parent goes on from, after the block's own closer when it has one.
fn add_inner_block(
    doc: &[u8],
    parent: &mut Frame,
    block: Block,
    (token_start, token_length): (usize, usize),
    last_offset: Option<usize>,
) {
    let html = doc.get(parent.prev_offset..token_start).unwrap_or_default();
    parent.block.inner_blocks.push(block);
    if !html.is_empty() {
        parent.block.inner_html.extend_from_slice(html);
        parent.block.inner_content.push(Some(html.to_vec()));
    }
    parent.block.inner_content.push(None);
    parent.prev_offset = last_offset.unwrap_or(token_start + token_length);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Void,
    Closer,
    Opener,
}

/// A block delimiter, as `WP_Block_Processor` finds one.
pub(crate) struct Delimiter {
    pub(crate) kind: Kind,
    /// Where the comment starts and how long it is.
    pub(crate) start: usize,
    pub(crate) length: usize,
    /// `namespace/name`, the namespace `core` when it has none.
    pub(crate) name: String,
    /// Where the attributes' JSON starts and how long it is.
    pub(crate) json: Option<(usize, usize)>,
}

/// `[ \t\f\r\n]`.
fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | 0x0c | b'\r' | b'\n')
}

/// `[a-z0-9_-]`, after the first letter of a name.
fn is_name_byte(b: u8) -> bool {
    b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-'
}

/// `WP_Block_Processor::next_delimiter()` from `from`: the next comment that
/// reads as a block delimiter, `<!-- wp:name {"json"} -->` with whitespace
/// as WordPress counts it. A comment ends where an HTML parser ends it, at
/// the first `-->` or `--!>`, so one that holds either in its attributes is
/// not a delimiter. `None` at the end of the document, which includes a
/// delimiter cut short by it.
pub(crate) fn next_delimiter(doc: &[u8], from: usize) -> Option<Delimiter> {
    let end = doc.len();
    let at = |i: usize| doc.get(i).copied();
    let mut scan = from;
    while scan < end {
        let opening = find(doc, scan, b"<!--")?;
        let whitespace_at = opening + 4;
        if whitespace_at >= end {
            return None;
        }
        let whitespace = run(doc, whitespace_at, is_space);
        let mut prefix_at = whitespace_at + whitespace;
        if prefix_at >= end {
            return None;
        }
        // Whatever this is, it is an ordinary comment: skip it whole.
        let comment_end = || html_comment_end(doc, opening);
        if whitespace == 0 {
            scan = comment_end();
            continue;
        }
        let closer = at(prefix_at) == Some(b'/');
        prefix_at += usize::from(closer);
        if prefix_at < end && !doc.get(prefix_at..).unwrap_or_default().starts_with(b"wp:") {
            // A document cut off after `wp` or `w` may be a delimiter.
            if (prefix_at + 2 >= end && doc.ends_with(b"wp"))
                || (prefix_at + 1 >= end && doc.ends_with(b"w"))
            {
                return None;
            }
            scan = comment_end();
            continue;
        }
        let namespace_at = prefix_at + 3;
        if namespace_at >= end {
            return None;
        }
        if !at(namespace_at).is_some_and(|b| b.is_ascii_lowercase()) {
            scan = comment_end();
            continue;
        }
        let namespace_length = 1 + run(doc, namespace_at + 1, is_name_byte);
        let separator_at = namespace_at + namespace_length;
        if separator_at >= end {
            return None;
        }
        let (name_at, name_length) = if at(separator_at) == Some(b'/') {
            let name_at = separator_at + 1;
            if name_at >= end {
                return None;
            }
            if !at(name_at).is_some_and(|b| b.is_ascii_lowercase()) {
                scan = comment_end();
                continue;
            }
            (name_at, 1 + run(doc, name_at + 1, is_name_byte))
        } else {
            (namespace_at, namespace_length)
        };
        let after_name = name_at + name_length;
        if after_name >= end {
            return None;
        }
        let after_name_whitespace = run(doc, after_name, is_space);
        let json_at = after_name + after_name_whitespace;
        if json_at >= end {
            return None;
        }
        if after_name_whitespace == 0 {
            scan = comment_end();
            continue;
        }
        let after_comment = comment_end();
        if after_comment >= end && !doc.ends_with(b"-->") && !doc.ends_with(b"--!>") {
            return None;
        }
        // `--!>` ends a comment, but never a delimiter.
        if at(after_comment - 2) == Some(b'!') {
            scan = after_comment;
            continue;
        }
        let closing_at = after_comment - 3;
        let void = at(closing_at - 1) == Some(b'/');
        let tail = closing_at - usize::from(void);
        let mut json = None;
        if at(json_at) == Some(b'{') {
            // The attributes end at the last `}` before the closing, after
            // at least one space.
            let mut spaces = 0;
            let mut length = 0;
            for char_at in (json_at + 1..tail).rev() {
                match at(char_at) {
                    Some(b) if is_space(b) => spaces += 1,
                    Some(b'}') => {
                        length = char_at - json_at + 1;
                        break;
                    }
                    _ => break,
                }
            }
            if length == 0 || spaces == 0 {
                scan = after_comment;
                continue;
            }
            json = Some((json_at, length));
        } else if json_at != tail {
            scan = after_comment;
            continue;
        }
        let name = String::from_utf8_lossy(doc.get(namespace_at..after_name).unwrap_or_default());
        let name = if name.contains('/') {
            name.into_owned()
        } else {
            format!("core/{name}")
        };
        return Some(Delimiter {
            kind: if void {
                Kind::Void
            } else if closer {
                Kind::Closer
            } else {
                Kind::Opener
            },
            start: opening,
            length: after_comment - opening,
            name,
            json,
        });
    }
    None
}

/// `find_html_comment_end()`: where the comment that starts at `start`
/// ends, past its `-->` or `--!>`, or the end of the document.
fn html_comment_end(doc: &[u8], start: usize) -> usize {
    let end = doc.len();
    // `<!---->` and the like end right after their dashes.
    let dashes = run(doc, start + 2, |b| b == b'-');
    if doc.get(start + 2 + dashes) == Some(&b'>') {
        return start + 2 + dashes + 1;
    }
    let mut now_at = start + 4;
    while now_at < end {
        let Some(dashes_at) = find(doc, now_at, b"--") else {
            return end;
        };
        let mut closer_at = dashes_at + 2 + run(doc, dashes_at + 2, |b| b == b'-');
        if doc.get(closer_at) == Some(&b'!') {
            closer_at += 1;
        }
        if doc.get(closer_at) == Some(&b'>') {
            return closer_at + 1;
        }
        now_at = closer_at;
    }
    end
}

/// PCRE's `\s` without Unicode: space, tab, line feed, vertical tab, form
/// feed and carriage return.
pub(crate) fn is_pcre_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// How many bytes from `i` satisfy `keep`.
pub(crate) fn run(doc: &[u8], i: usize, keep: impl Fn(u8) -> bool) -> usize {
    doc.get(i..)
        .unwrap_or_default()
        .iter()
        .take_while(|&&b| keep(b))
        .count()
}

#[cfg(test)]
mod tests;
