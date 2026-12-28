// SPDX-License-Identifier: AGPL-3.0-or-later

//! The custom CSS block support: `wp_render_custom_css_support_styles()`,
//! the `render_block_data` filter that gives a block with custom CSS (its
//! own, per pseudo-class and per viewport state) a class and an inline
//! stylesheet, and `wp_render_custom_css_class_name()`, the `render_block`
//! filter that puts the class on the block. Also
//! `wp_strip_custom_css_from_blocks()`, which takes that CSS out of what a
//! person without `edit_css` saves.

use hyscribe_html::TagProcessor;
use hyscribe_phpser::{Key, Value, php_trim};
use hyscribe_theme_json::{GlobalStyles, block_pseudo_selectors, process_blocks_custom_css};

use crate::blocks::{Block, Kind, next_delimiter, parsed_attributes, serialize_block_attributes};
use crate::layout::unique_id;
use crate::registry::BlockType;
use crate::template::Renderer;

const PREFIX: &str = "wp-custom-css-";

/// One piece of custom CSS: where it applies.
struct Entry<'a> {
    css: &'a [u8],
    pseudo: Option<&'a str>,
    media_query: Option<&'a str>,
}

/// `wp_custom_css_has_value()`: the `css` of a style node, when it is a
/// string with something in it.
fn css_of(node: Option<&Value>) -> Option<&[u8]> {
    match node?.get_str("css")? {
        Value::String(css) if !php_trim(css).is_empty() => Some(css),
        _ => None,
    }
}

/// `wp_get_custom_css_state_entries()`.
fn entries<'a>(
    style: &'a Value,
    pseudos: &'a [&'a str],
    queries: &'a [(String, String)],
) -> Vec<Entry<'a>> {
    let mut entries = Vec::new();
    let mut add = |node: Option<&'a Value>, pseudo, media_query| {
        if let Some(css) = css_of(node) {
            entries.push(Entry {
                css,
                pseudo,
                media_query,
            });
        }
    };
    add(Some(style), None, None);
    for pseudo in pseudos {
        add(style.get_str(pseudo), Some(*pseudo), None);
    }
    for (breakpoint, media_query) in queries {
        let Some(node @ Value::Array(_)) = style.get_str(breakpoint) else {
            continue;
        };
        add(Some(node), None, Some(media_query));
        for pseudo in pseudos {
            add(node.get_str(pseudo), Some(*pseudo), Some(media_query));
        }
    }
    entries
}

/// `preg_match( '#</?\w+#', $css )`: markup in the CSS.
fn has_tag(css: &[u8]) -> bool {
    css.iter().enumerate().any(|(at, byte)| {
        *byte == b'<' && {
            let rest = css.get(at + 1..).unwrap_or_default();
            let rest = rest.strip_prefix(b"/").unwrap_or(rest);
            rest.first()
                .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
        }
    })
}

/// `wp_process_custom_css_state_entries()`.
fn process(entries: &[Entry<'_>], selector: &str) -> String {
    let mut css = String::new();
    for entry in entries.iter().filter(|entry| !has_tag(entry.css)) {
        let selector = format!("{selector}{}", entry.pseudo.unwrap_or_default());
        let processed = process_blocks_custom_css(&String::from_utf8_lossy(entry.css), &selector);
        if processed.is_empty() || processed == "0" {
            continue;
        }
        match entry.media_query {
            Some(query) => css.push_str(&format!("{query}{{{processed}}}")),
            None => css.push_str(&processed),
        }
    }
    css
}

/// What `wp_generate_custom_css_class_name()` makes: the class and the CSS
/// for the inline style `wp-block-custom-css`.
pub(crate) struct Generated {
    pub(crate) class: String,
    pub(crate) css: String,
}

/// `wp_generate_custom_css_class_name( $parsed_block )`, without the
/// enqueueing: `None` for a block with no custom CSS to print.
pub(crate) fn generate(
    parsed: &Value,
    block_type: Option<&BlockType>,
    global: &GlobalStyles,
) -> Option<Generated> {
    let style = match parsed.get_path(&["attrs", "style"]) {
        Some(style @ Value::Array(entries)) if !entries.is_empty() => style,
        _ => return None,
    };
    // `block_has_support( $block_type, array( 'customCSS' ), true )`.
    let supported = block_type.is_none_or(|block_type| {
        matches!(
            block_type.supports.get_path(&["customCSS"]),
            None | Some(Value::Bool(true) | Value::Array(_))
        )
    });
    if !supported {
        return None;
    }
    let name = parsed
        .get_str("blockName")
        .map(|name| String::from_utf8_lossy(&name.to_php_string()).into_owned())
        .unwrap_or_default();
    let queries = global.viewport_media_queries();
    let entries = entries(style, block_pseudo_selectors(&name), &queries);
    if entries.is_empty() {
        return None;
    }
    let class = unique_id(parsed, PREFIX);
    let css = process(&entries, &format!(".{class}"));
    (!css.is_empty()).then_some(Generated { class, css })
}

/// `wp_render_custom_css_class_name()`: `has-custom-css` and the first
/// custom CSS class of the block's `className` on its first tag.
pub(crate) fn render_class(html: Vec<u8>, class: Option<&Value>) -> Vec<u8> {
    let found = match class {
        Some(Value::String(names))
            if names.windows(PREFIX.len()).any(|w| w == PREFIX.as_bytes()) =>
        {
            names
                .split(|b| b" \t\x0c\r\n".contains(b))
                .find(|token| token.starts_with(PREFIX.as_bytes()))
                .map(<[u8]>::to_vec)
        }
        _ => None,
    };
    let Some(class) = found else {
        return html;
    };
    let mut tags = TagProcessor::new(&html);
    if tags.next_tag(None, None) {
        tags.add_class(b"has-custom-css");
        tags.add_class(&class);
    }
    tags.get_updated_html().to_vec()
}

/// The block's `className` with the custom CSS class: after the classes
/// it has, or alone where it is no string.
fn add_class_name(attrs: &mut Vec<(Key, Value)>, class: &str) {
    let key = Key::String(b"className".to_vec());
    match attrs.iter_mut().find(|(k, _)| *k == key) {
        Some((_, Value::String(existing))) => {
            existing.push(b' ');
            existing.extend_from_slice(class.as_bytes());
        }
        Some((_, value)) => *value = Value::String(class.as_bytes().to_vec()),
        None => attrs.push((key, Value::String(class.as_bytes().to_vec()))),
    }
}

/// `wp_strip_custom_css_from_style_array()`: `style` without its `css` and
/// its states' (`:hover`, `@mobile`), a state left empty gone. Whether any was
/// there.
fn strip_style(style: &mut Vec<(Key, Value)>) -> bool {
    let before = style.len();
    style.retain(|(key, _)| *key != Key::String(b"css".to_vec()));
    let mut stripped = style.len() != before;
    style.retain_mut(|(key, value)| {
        let (Key::String(key), Value::Array(state)) = (key, value) else {
            return true;
        };
        if !matches!(key.first(), Some(b':' | b'@')) {
            return true;
        }
        stripped |= strip_style(state) || state.is_empty();
        !state.is_empty()
    });
    stripped
}

/// `wp_strip_custom_css_from_blocks()`: `content` with no custom CSS in any
/// block's attributes, the rest byte for byte. `None` when it has none. Reads
/// every delimiter the renderer does, also those `has_blocks()` misses.
pub fn wp_strip_custom_css_from_blocks(content: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut kept, mut at) = (0, 0);
    while let Some(delimiter) = next_delimiter(content, at) {
        at = delimiter.start + delimiter.length;
        let Some((json_at, length)) = delimiter.json.filter(|_| delimiter.kind != Kind::Closer)
        else {
            continue;
        };
        let Some(mut attrs) = parsed_attributes(content, &delimiter) else {
            continue;
        };
        let key = Key::String(b"style".to_vec());
        let Some(style) = attrs.iter().position(|(k, _)| *k == key) else {
            continue;
        };
        let Some((_, Value::Array(entries))) = attrs.get_mut(style) else {
            continue;
        };
        if !strip_style(entries) {
            continue;
        }
        if entries.is_empty() {
            attrs.remove(style);
        }
        out.extend_from_slice(content.get(kept..json_at).unwrap_or_default());
        kept = json_at + length;
        match attrs.is_empty() {
            // The space after the JSON goes with it.
            true => kept += 1,
            false => out.extend(serialize_block_attributes(&attrs)),
        }
    }
    if kept == 0 {
        return None;
    }
    out.extend_from_slice(content.get(kept..).unwrap_or_default());
    Some(out)
}

impl Renderer<'_> {
    /// The `parsed block` the render filters are handed.
    fn parsed(&self, block: &Block) -> Value {
        let mut parsed = block.to_php();
        if let (Value::Array(fields), Some(layout)) = (&mut parsed, &self.parent_layout) {
            fields.push((Key::String(b"parentLayout".to_vec()), layout.clone()));
        }
        parsed
    }

    /// `wp_render_custom_css_support_styles()`, the `render_block_data`
    /// filter: the block with its custom CSS class added to `className`.
    pub(crate) fn custom_css(&mut self, block: &Block) -> Option<Block> {
        let block_type = self.type_of(block);
        let generated = generate(
            &self.parsed(block),
            block_type.as_deref(),
            &self.context.theme.global,
        )?;
        if !self.assets.custom_css.contains(&generated.css) {
            self.assets.custom_css_first |= self.assets.variations.is_empty();
            self.assets.custom_css.push(generated.css);
        }
        let mut block = block.clone();
        add_class_name(block.attrs.get_or_insert_with(Vec::new), &generated.class);
        Some(block)
    }

    /// `wp_render_custom_css_class_name()` as a block's `render_block`
    /// filter.
    pub(crate) fn custom_css_class(&mut self, block: &Block, html: Vec<u8>) -> Vec<u8> {
        let class = block
            .attrs
            .as_deref()
            .and_then(|attrs| hyscribe_phpser::lookup(attrs, "className"));
        render_class(html, class)
    }
}

#[cfg(test)]
mod tests;
