// SPDX-License-Identifier: AGPL-3.0-or-later

//! A theme's `style.css` headers, as `WP_Theme` reads and marks them up.

use hyscribe_kses::{esc_html, esc_url, esc_url_raw, strip_tags};

use crate::formatting::{CORE_SHORTCODE_TAGS, wptexturize};
use crate::kses::wp_kses_plugin_data;

/// How much of a file `get_file_data()` reads.
pub const HEADER_BYTES: usize = 8 * 1024;

/// The screenshot files `WP_Theme::get_screenshot()` looks for, in order.
pub const SCREENSHOTS: [&str; 6] = ["png", "gif", "jpg", "jpeg", "webp", "avif"];

/// `WP_Theme::$default_themes`: a theme named as one of them in another
/// folder has its folder added to its name.
const DEFAULT_THEMES: [(&str, &str); 17] = [
    ("classic", "WordPress Classic"),
    ("default", "WordPress Default"),
    ("twentyten", "Twenty Ten"),
    ("twentyeleven", "Twenty Eleven"),
    ("twentytwelve", "Twenty Twelve"),
    ("twentythirteen", "Twenty Thirteen"),
    ("twentyfourteen", "Twenty Fourteen"),
    ("twentyfifteen", "Twenty Fifteen"),
    ("twentysixteen", "Twenty Sixteen"),
    ("twentyseventeen", "Twenty Seventeen"),
    ("twentynineteen", "Twenty Nineteen"),
    ("twentytwenty", "Twenty Twenty"),
    ("twentytwentyone", "Twenty Twenty-One"),
    ("twentytwentytwo", "Twenty Twenty-Two"),
    ("twentytwentythree", "Twenty Twenty-Three"),
    ("twentytwentyfour", "Twenty Twenty-Four"),
    ("twentytwentyfive", "Twenty Twenty-Five"),
];

/// A theme's headers, each as `WP_Theme::get()` gives it.
pub struct Headers {
    /// Its folder's name.
    slug: String,
    /// `Name`, with the folder after a default theme's name in another.
    pub name: Vec<u8>,
    /// `Description`.
    pub description: Vec<u8>,
    /// `Author`.
    pub author: Vec<u8>,
    /// `AuthorURI`.
    pub author_uri: Vec<u8>,
    /// `ThemeURI`.
    pub theme_uri: Vec<u8>,
    /// `Tags`, each by its place in the header.
    pub tags: Vec<(i64, String)>,
    /// `Version`.
    pub version: Vec<u8>,
    /// `RequiresWP`.
    pub requires_wp: Vec<u8>,
    /// `RequiresPHP`.
    pub requires_php: Vec<u8>,
    /// `TextDomain`.
    pub text_domain: Vec<u8>,
    /// `Template`, or its own folder.
    pub template: String,
}

impl Headers {
    /// `style` read as `WP_Theme` reads the theme `slug`'s `style.css`.
    pub fn read(slug: &str, style: &[u8]) -> Headers {
        let header = |name: &str| file_data(style, name);
        let mut name = header("Theme Name");
        let pretender = DEFAULT_THEMES
            .iter()
            .any(|(folder, known)| name == known.as_bytes() && *folder != slug);
        if pretender {
            name.extend_from_slice(format!("/{slug}").as_bytes());
        }
        let template = String::from_utf8_lossy(&header("Template")).into_owned();
        let tags = strip_tags(&header("Tags"));
        let tags = (0..).zip(tags.split(|&byte| byte == b','));
        let tags = tags.filter_map(|(index, tag)| {
            let tag = String::from_utf8_lossy(php_trim(tag)).into_owned();
            (!tag.is_empty() && tag != "0").then_some((index, tag))
        });
        Headers {
            slug: slug.into(),
            name: wp_kses_plugin_data(&name, false),
            description: wp_kses_plugin_data(&header("Description"), true),
            author: wp_kses_plugin_data(&header("Author"), true),
            author_uri: esc_url_raw(&header("Author URI")),
            theme_uri: esc_url_raw(&header("Theme URI")),
            tags: tags.collect(),
            version: strip_tags(&header("Version")),
            requires_wp: strip_tags(&header("Requires at least")),
            requires_php: strip_tags(&header("Requires PHP")),
            text_domain: header("Text Domain"),
            template: if template.is_empty() {
                slug.into()
            } else {
                template
            },
        }
    }

    /// `display( 'Name' )`.
    pub fn shown_name(&self) -> Vec<u8> {
        if self.name.is_empty() {
            return esc_html(self.slug.as_bytes()).into_bytes();
        }
        self.name.clone()
    }

    /// `display( 'Description' )`.
    pub fn shown_description(&self) -> Vec<u8> {
        wptexturize(&self.description, &CORE_SHORTCODE_TAGS)
    }

    /// `display( 'Author' )`.
    pub fn shown_author(&self) -> Vec<u8> {
        if self.author_uri.is_empty() {
            let named = !matches!(self.author.as_slice(), b"" | b"0");
            return if named {
                self.author.clone()
            } else {
                b"Anonymous".to_vec()
            };
        }
        let uri = esc_url(&self.author_uri);
        [b"<a href=\"", uri.as_slice(), b"\">", &self.author, b"</a>"].concat()
    }
}

/// `get_file_data()`'s value of the header `name` in `file`.
pub fn file_data(file: &[u8], name: &str) -> Vec<u8> {
    let file = file.get(..HEADER_BYTES).unwrap_or(file);
    let text: Vec<u8> = file
        .iter()
        .map(|&byte| if byte == b'\r' { b'\n' } else { byte })
        .collect();
    let found = text.split(|&byte| byte == b'\n').find_map(|line| {
        let php = strip_php_open(line);
        php.and_then(|rest| value_after(rest, name))
            .or_else(|| value_after(line, name))
    });
    match found {
        Some(value) if !value.is_empty() && value != b"0" => cleanup_header_comment(value),
        _ => Vec::new(),
    }
}

/// `line` after `[ \t]*<\?php`, matched without regard to case.
fn strip_php_open(line: &[u8]) -> Option<&[u8]> {
    let mut rest = line;
    while let [b' ' | b'\t', tail @ ..] = rest {
        rest = tail;
    }
    let (open, after) = rest.split_at_checked(5)?;
    open.eq_ignore_ascii_case(b"<?php").then_some(after)
}

/// What follows `[ \t\/*#@]*<name>:` at the start of `line`.
fn value_after<'a>(line: &'a [u8], name: &str) -> Option<&'a [u8]> {
    let mut rest = line;
    while let [b' ' | b'\t' | b'/' | b'*' | b'#' | b'@', tail @ ..] = rest {
        rest = tail;
    }
    let (key, after) = rest.split_at_checked(name.len())?;
    let value = after.strip_prefix(b":")?;
    key.eq_ignore_ascii_case(name.as_bytes()).then_some(value)
}

/// `_cleanup_header_comment()`: the value up to a comment's or PHP's close,
/// trimmed.
fn cleanup_header_comment(value: &[u8]) -> Vec<u8> {
    let close = value
        .windows(2)
        .position(|pair| pair == b"*/" || pair == b"?>");
    let value = match close {
        Some(at) => {
            let head = value.get(..at).unwrap_or_default();
            let kept = head
                .iter()
                .rposition(|b| !matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r'))
                .map_or(0, |last| last + 1);
            head.get(..kept).unwrap_or_default()
        }
        None => value,
    };
    php_trim(value).to_vec()
}

/// PHP's `trim()`.
fn php_trim(value: &[u8]) -> &[u8] {
    let space = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0b);
    let first = value.iter().position(|b| !space(b)).unwrap_or(value.len());
    let last = value
        .iter()
        .rposition(|b| !space(b))
        .map_or(first, |last| last + 1);
    value.get(first..last).unwrap_or_default()
}

#[cfg(test)]
mod tests;
