// SPDX-License-Identifier: AGPL-3.0-or-later

//! The themes installed in `hyscribe/themes/<slug>/` as `WP_Theme` reads
//! their `style.css` headers and `wp_prepare_themes_for_js()` shows them.

use hyscribe_kses::{esc_html, esc_url, esc_url_raw, strip_tags};
use hyscribe_render::formatting::{CORE_SHORTCODE_TAGS, wptexturize};
use hyscribe_render::kses::wp_kses_plugin_data;

use crate::plugins::Plugin;

/// A theme installed in `hyscribe/themes/<slug>/`.
pub struct InstalledTheme {
    /// Its folder's name, the stylesheet.
    pub slug: String,
    /// Its `public/style.css`, or as much as `get_file_data()` reads.
    pub style: Vec<u8>,
    /// The extension of its `public/screenshot.*`.
    pub screenshot: Option<&'static str>,
    /// Its package: what it asks for, and whether that was approved.
    pub package: Plugin,
}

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

/// `translate_header()`'s tags: the deprecated ones, then
/// `get_theme_feature_list( false )`'s.
const TAGS: [(&str, &str); 56] = [
    ("black", "Black"),
    ("blue", "Blue"),
    ("brown", "Brown"),
    ("gray", "Gray"),
    ("green", "Green"),
    ("orange", "Orange"),
    ("pink", "Pink"),
    ("purple", "Purple"),
    ("red", "Red"),
    ("silver", "Silver"),
    ("tan", "Tan"),
    ("white", "White"),
    ("yellow", "Yellow"),
    ("dark", "Dark"),
    ("light", "Light"),
    ("fixed-layout", "Fixed Layout"),
    ("fluid-layout", "Fluid Layout"),
    ("responsive-layout", "Responsive Layout"),
    ("blavatar", "Blavatar"),
    ("photoblogging", "Photoblogging"),
    ("seasonal", "Seasonal"),
    ("blog", "Blog"),
    ("e-commerce", "E-Commerce"),
    ("education", "Education"),
    ("entertainment", "Entertainment"),
    ("food-and-drink", "Food & Drink"),
    ("holiday", "Holiday"),
    ("news", "News"),
    ("photography", "Photography"),
    ("portfolio", "Portfolio"),
    ("accessibility-ready", "Accessibility Ready"),
    ("block-patterns", "Block Editor Patterns"),
    ("block-styles", "Block Editor Styles"),
    ("custom-background", "Custom Background"),
    ("custom-colors", "Custom Colors"),
    ("custom-header", "Custom Header"),
    ("custom-logo", "Custom Logo"),
    ("editor-style", "Editor Style"),
    ("featured-image-header", "Featured Image Header"),
    ("featured-images", "Featured Images"),
    ("footer-widgets", "Footer Widgets"),
    ("full-site-editing", "Site Editor"),
    ("full-width-template", "Full Width Template"),
    ("post-formats", "Post Formats"),
    ("sticky-post", "Sticky Post"),
    ("style-variations", "Style Variations"),
    ("template-editing", "Template Editing"),
    ("theme-options", "Theme Options"),
    ("grid-layout", "Grid Layout"),
    ("one-column", "One Column"),
    ("two-columns", "Two Columns"),
    ("three-columns", "Three Columns"),
    ("four-columns", "Four Columns"),
    ("left-sidebar", "Left Sidebar"),
    ("right-sidebar", "Right Sidebar"),
    ("wide-blocks", "Wide Blocks"),
];

/// `WP_Theme::$tag_map`: renamed tags.
const TAG_MAP: [(&str, &str); 2] = [
    ("fixed-width", "fixed-layout"),
    ("flexible-width", "fluid-layout"),
];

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
    let start = line.iter().position(|b| !matches!(b, b' ' | b'\t'))?;
    let rest = line.get(start..)?;
    let (open, after) = rest.split_at_checked(5)?;
    open.eq_ignore_ascii_case(b"<?php").then_some(after)
}

/// What follows `[ \t\/*#@]*<name>:` at the start of `line`.
fn value_after<'a>(line: &'a [u8], name: &str) -> Option<&'a [u8]> {
    let start = line
        .iter()
        .position(|b| !matches!(b, b' ' | b'\t' | b'/' | b'*' | b'#' | b'@'))
        .unwrap_or(line.len());
    let rest = line.get(start..)?;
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

/// A theme's headers as the Themes screen shows them, each as
/// `WP_Theme::display()` gives it.
pub(super) struct Shown {
    /// `display( 'Name' )`.
    pub name: String,
    /// `display( 'Description' )`.
    pub description: String,
    /// `display( 'Author', false, true )`.
    pub author: String,
    /// `display( 'Author' )`.
    pub author_and_uri: String,
    /// `display( 'Tags' )`.
    pub tags: String,
    /// `get( 'Version' )`.
    pub version: String,
    /// `get( 'Template' )`: the parent's folder, or its own.
    pub template: String,
}

/// `style` read as `WP_Theme` reads the theme `slug`'s headers.
pub(super) fn shown(slug: &str, style: &[u8]) -> Shown {
    let header = |name: &str| file_data(style, name);
    let text = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).into_owned();
    let mut raw_name = header("Theme Name");
    let pretender = DEFAULT_THEMES
        .iter()
        .any(|(folder, name)| raw_name == name.as_bytes() && *folder != slug);
    if pretender {
        raw_name.extend_from_slice(format!("/{slug}").as_bytes());
    }
    let name = wp_kses_plugin_data(&raw_name, false);
    let name = if name.is_empty() {
        esc_html(slug.as_bytes())
    } else {
        text(name)
    };
    let author = text(wp_kses_plugin_data(&header("Author"), true));
    let author_uri = esc_url_raw(&header("Author URI"));
    let author_and_uri = if !author_uri.is_empty() {
        format!("<a href=\"{}\">{author}</a>", text(esc_url(&author_uri)))
    } else if author.is_empty() || author == "0" {
        "Anonymous".into()
    } else {
        author.clone()
    };
    let description = wp_kses_plugin_data(&header("Description"), true);
    let template = text(header("Template"));
    Shown {
        name,
        description: text(wptexturize(&description, &CORE_SHORTCODE_TAGS)),
        author,
        author_and_uri,
        tags: tags(&header("Tags"), !header("Text Domain").is_empty()),
        version: text(strip_tags(&header("Version"))),
        template: if template.is_empty() {
            slug.to_string()
        } else {
            template
        },
    }
}

/// The `Tags` header as `display( 'Tags' )` gives it: translated through
/// the feature list only for a theme with a text domain.
fn tags(header: &[u8], translate: bool) -> String {
    let stripped = strip_tags(header);
    let listed = stripped.split(|&byte| byte == b',').filter_map(|tag| {
        let tag = String::from_utf8_lossy(php_trim(tag)).into_owned();
        (!tag.is_empty() && tag != "0").then_some(tag)
    });
    let named = |tag: &str| {
        TAGS.iter()
            .find(|(key, _)| *key == tag)
            .map(|(_, name)| *name)
    };
    let shown: Vec<String> = listed
        .map(|tag| {
            let renamed = TAG_MAP
                .iter()
                .find(|(old, _)| *old == tag)
                .map(|(_, new)| *new);
            let translated = named(&tag).or_else(|| renamed.and_then(named));
            match translated {
                Some(name) if translate => name.to_string(),
                _ => tag,
            }
        })
        .collect();
    shown.join(", ")
}

#[cfg(test)]
mod tests;
