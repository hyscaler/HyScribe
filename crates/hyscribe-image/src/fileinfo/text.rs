// SPDX-License-Identifier: AGPL-3.0-or-later

//! Text libmagic calls `text/plain`, or `text/csv` where its comma
//! counting does. libmagic has a type for source code, markup, mail and
//! configuration files; text with a marker of any of them is not decided
//! here, but for the two kinds an administrator may upload where
//! `DISALLOW_UNFILTERED_HTML` is false: an HTML document (`text/html`)
//! and a script that names Node.js on its first line
//! (`application/javascript`).

use super::LIMIT;

/// The words a line may not start with, as libmagic has a type for text
/// that does (calendar entries, diffs, Python).
const KEYWORDS: &[&str] = &["begin", "end", "diff", "def"];

/// The headers that start a message or a patch libmagic names, with their
/// colon.
const HEADERS: &[&str] = &[
    "from",
    "to",
    "cc",
    "subject",
    "date",
    "received",
    "return-path",
    "message-id",
    "mime-version",
    "reply-to",
    "delivered-to",
    "index",
    "path",
    "newsgroups",
    "xref",
];

/// What a line may not start with: the markers of comments, markup,
/// headers, sections, scripts, diffs and rules.
const MARKERS: &[&str] = &[
    "#", "[", "{", "<", ";", "@", "%", "\\", "!", "$", "`", "|", "/", "=", "+", "--",
];

/// libmagic's `csv_parse()`: every one of the first ten lines holds as
/// many commas as the first, which holds one at least, outside quotes.
fn csv(bytes: &[u8]) -> bool {
    let (mut fields, mut total, mut lines) = (0usize, 0usize, 0usize);
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        at += 1;
        match byte {
            b'"' => {
                while let Some(&inner) = bytes.get(at) {
                    at += 1;
                    if inner != b'"' {
                        continue;
                    }
                    if bytes.get(at) == Some(&b'"') {
                        at += 1;
                        continue;
                    }
                    break;
                }
            }
            b',' => fields += 1,
            b'\n' => {
                lines += 1;
                if lines == 10 {
                    return total != 0 && total == fields;
                }
                if total == 0 {
                    if fields == 0 {
                        return false;
                    }
                    total = fields;
                } else if total != fields {
                    return false;
                }
                fields = 0;
            }
            _ => {}
        }
    }
    total != 0 && lines >= 2
}

/// Whether a line starts with one of the keywords as a whole word, or
/// with the name of a header and a colon.
fn keyword(line: &str) -> bool {
    let word = line
        .split(|c: char| !(c.is_ascii_alphabetic() || c == '-'))
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let header = line
        .get(word.len()..)
        .is_some_and(|rest| rest.starts_with(':'));
    KEYWORDS.contains(&word.as_str()) || (header && HEADERS.contains(&word.as_str()))
}

/// Whether `text` holds no control character but the tab and the line
/// ends.
fn clean(text: &str) -> bool {
    text.chars()
        .all(|c| !c.is_control() || matches!(c, '\t' | '\n' | '\r'))
}

/// Whether libmagic sees `bytes` as text at all: UTF-8 that is [`clean`].
pub(super) fn is_text(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes).is_ok_and(clean)
}

/// Whether a line holds a tag, other than an address in angle brackets.
fn tagged(line: &str) -> bool {
    line.match_indices('<').any(|(at, _)| {
        let after = line.get(at + 1..).unwrap_or_default();
        let named = after.starts_with(|c: char| c.is_ascii_alphabetic() || "!?/".contains(c));
        named && !after.split('>').next().unwrap_or_default().contains('@')
    })
}

/// What libmagic's JavaScript tests find at the start of a line.
const SCRIPT_STARTS: &[&str] = &["import ", "export ", "\"use strict", "'use strict"];

/// What libmagic's JavaScript tests find in a line.
const SCRIPT_PARTS: &[&str] = &["require(", "module.exports", "jQuery("];

/// Whether a line is one libmagic may take for source, markup, a header
/// or a configuration file.
fn marked(line: &str) -> bool {
    let line = line.trim_start();
    MARKERS.iter().any(|marker| line.starts_with(marker))
        || SCRIPT_STARTS.iter().any(|start| line.starts_with(start))
        || SCRIPT_PARTS.iter().any(|part| line.contains(part))
        || tagged(line)
        || line.contains(['\\', '{', '}'])
        || keyword(line)
}

/// The blanks libmagic's HTML tests skip before an opener.
const BLANKS: &[u8] = b" \t\r\n";

/// How far from the start libmagic searches for an HTML opener, and the
/// longest opener.
const WINDOW: usize = 4096;
const LONGEST_OPENER: usize = 16;

/// The tags libmagic takes for HTML where a blank or `>` follows.
const TAGS: &[&[u8]] = &[b"head", b"title", b"html", b"script", b"style", b"table"];

/// What other tests of libmagic, which run before the HTML ones, find in a
/// file that starts as HTML and give another type: SVG, PDF, a script
/// line, a JavaScript statement.
const NOT_HTML: &[&str] = &[
    "svg",
    "%pdf",
    "#!",
    "require(",
    "module.exports",
    "jquery(",
    "$(document)",
];

/// `rest` after `word`, matched in any case.
fn after_word<'a>(rest: &'a [u8], word: &[u8]) -> Option<&'a [u8]> {
    let head = rest.get(..word.len())?;
    head.eq_ignore_ascii_case(word)
        .then(|| rest.get(word.len()..).unwrap_or_default())
}

/// The number of bytes of `rest` that are in `set`, from its start.
fn run(rest: &[u8], set: &[u8]) -> usize {
    rest.iter().take_while(|b| set.contains(b)).count()
}

/// Whether `rest`, which follows a `<`, is one of the openers of libmagic's
/// HTML tests: `!doctype`, blanks and `html`; `a`, any blanks and `href=`;
/// or a tag of [`TAGS`] and a blank or `>`.
fn opener(rest: &[u8]) -> bool {
    if let Some(after) = after_word(rest, b"!doctype") {
        let blanks = run(after, BLANKS);
        let named = after_word(after.get(blanks..).unwrap_or_default(), b"html");
        return blanks > 0 && named.is_some();
    }
    if let Some(after) = after_word(rest, b"a") {
        let blanks = run(after, b" \t\n");
        return after_word(after.get(blanks..).unwrap_or_default(), b"href=").is_some();
    }
    TAGS.iter().any(|tag| {
        after_word(rest, tag)
            .and_then(<[u8]>::first)
            .is_some_and(|next| BLANKS.contains(next) || *next == b'>')
    })
}

/// Whether `bytes` start, after a byte order mark and blanks, with an
/// opener of libmagic's HTML tests. They run before its PDF test for some
/// openers, so a `%PDF-` after one is not decided by the PDF test.
pub(super) fn opens_html(bytes: &[u8]) -> bool {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let blanks = run(bytes, BLANKS);
    let rest = bytes.get(blanks..).unwrap_or_default();
    blanks + LONGEST_OPENER <= WINDOW && rest.strip_prefix(b"<").is_some_and(opener)
}

/// Whether libmagic calls `bytes`, clean text, HTML: it opens as HTML and
/// holds nothing that an earlier test of libmagic takes for another type.
fn html(bytes: &[u8], text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    opens_html(bytes)
        && !NOT_HTML.iter().any(|part| lower.contains(part))
        && !lower.lines().any(|line| {
            let line = line.trim_start();
            SCRIPT_STARTS.iter().any(|start| line.starts_with(start))
        })
}

/// The first lines libmagic takes for a Node.js script.
const NODE: &[&[u8]] = &[
    b"#!/usr/bin/env node\n",
    b"#!/usr/bin/node\n",
    b"#!/usr/bin/nodejs\n",
    b"#!/usr/bin/env nodejs\n",
];

/// The types libmagic gives `bytes` as plain text; `None` for text this
/// does not decide, or a file that is not text.
pub(super) fn text(bytes: &[u8]) -> Option<Vec<&'static str>> {
    if bytes.len() > LIMIT {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok().filter(|text| clean(text))?;
    if NODE.iter().any(|first| bytes.starts_with(first)) {
        return Some(vec!["application/javascript"]);
    }
    if html(bytes, text) {
        return Some(vec!["text/html"]);
    }
    if text.trim().is_empty() || text.split(['\n', '\r']).any(marked) {
        return None;
    }
    Some(vec![if csv(bytes) { "text/csv" } else { "text/plain" }])
}
