// SPDX-License-Identifier: AGPL-3.0-or-later

//! The themes installed in `hyscribe/themes/<slug>/` as `WP_Theme` reads
//! their `style.css` headers and `wp_prepare_themes_for_js()` shows them.

use hyscribe_render::theme::headers::Headers;
pub use hyscribe_render::theme::headers::{HEADER_BYTES, SCREENSHOTS, file_data};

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
    let headers = Headers::read(slug, style);
    let text = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).into_owned();
    Shown {
        name: text(headers.shown_name()),
        description: text(headers.shown_description()),
        author_and_uri: text(headers.shown_author()),
        tags: tags(&headers),
        author: text(headers.author),
        version: text(headers.version),
        template: headers.template,
    }
}

/// `display( 'Tags' )`: translated through the feature list only for a theme
/// with a text domain.
fn tags(headers: &Headers) -> String {
    let named = |tag: &str| {
        TAGS.iter()
            .find(|(key, _)| *key == tag)
            .map(|(_, name)| *name)
    };
    let shown = headers.tags.iter().map(|(_, tag)| {
        let renamed = TAG_MAP
            .iter()
            .find(|(old, _)| old == tag)
            .map(|(_, new)| *new);
        match named(tag).or_else(|| renamed.and_then(named)) {
            Some(name) if !headers.text_domain.is_empty() => name.to_string(),
            _ => tag.clone(),
        }
    });
    shown.collect::<Vec<String>>().join(", ")
}

#[cfg(test)]
mod tests;
