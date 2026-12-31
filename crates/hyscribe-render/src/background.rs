// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_render_background_support()`, the `render_block` filter that puts a
//! block's background image, gradient and clip on its first tag.

use hyscribe_html::{Attribute, TagProcessor};
use hyscribe_phpser::{Key, Value};

use crate::blocks::Block;
use crate::layout::has_support;
use crate::registry::BlockType;
use crate::style::get_styles;
use crate::supports::skips_serialization;

/// The size and position the background support gives an image that has
/// none: `cover`, and `50% 50%` for `contain` without a position.
pub(crate) fn defaults(image: &Value, size: Value, position: Value) -> (Value, Value) {
    if image.is_empty() {
        return (size, position);
    }
    let size = if size == Value::Null {
        Value::String(b"cover".to_vec())
    } else {
        size
    };
    let position = if size == Value::String(b"contain".to_vec()) && position.is_empty() {
        Value::String(b"50% 50%".to_vec())
    } else {
        position
    };
    (size, position)
}

fn key(name: &str) -> Key {
    Key::String(name.as_bytes().to_vec())
}

/// The block's first tag with its background styles and `has-background`.
pub(crate) fn render(html: Vec<u8>, block: &Block, block_type: &BlockType) -> Vec<u8> {
    let attrs = Value::Array(block.attrs.clone().unwrap_or_default());
    let image_support = has_support(block_type, &["background", "backgroundImage"]);
    let gradient_support = has_support(block_type, &["background", "gradient"]);
    let clip_support = has_support(block_type, &["background", "backgroundClip"]);
    let Some(background) = attrs
        .get_path(&["style", "background"])
        .filter(|background| **background != Value::Null)
    else {
        return html;
    };
    let skip = |supported: bool, feature: &str| {
        !supported || skips_serialization(block_type, "background", Some(feature))
    };
    let skip_image = skip(image_support, "backgroundImage");
    let skip_gradient = skip(gradient_support, "gradient");
    let skip_clip = skip(clip_support, "backgroundClip");
    if skip_image && skip_gradient && skip_clip {
        return html;
    }
    let get = |name: &str| {
        background
            .get_str(name)
            .filter(|value| **value != Value::Null)
            .cloned()
            .unwrap_or(Value::Null)
    };
    let mut styles = Vec::new();
    if !skip_image {
        let image = get("backgroundImage");
        let (size, position) = defaults(&image, get("backgroundSize"), get("backgroundPosition"));
        styles.push((key("backgroundImage"), image));
        styles.push((key("backgroundSize"), size));
        styles.push((key("backgroundPosition"), position));
        styles.push((key("backgroundRepeat"), get("backgroundRepeat")));
        styles.push((key("backgroundAttachment"), get("backgroundAttachment")));
    }
    if !skip_gradient {
        styles.push((key("gradient"), get("gradient")));
    }
    if !skip_clip {
        styles.push((key("backgroundClip"), get("backgroundClip")));
    }
    let styled = Value::Array(vec![(key("background"), Value::Array(styles.clone()))]);
    let css = get_styles(&styled, false).css;
    let mut tags = TagProcessor::new(&html);
    if css.is_empty() || !tags.next_tag(None, None) {
        return html;
    }
    let existing = match tags.get_attribute(b"style") {
        Some(Attribute::Value(style)) => style,
        _ => Vec::new(),
    };
    let separator: &[u8] = if existing.is_empty() || existing.ends_with(b";") {
        b""
    } else {
        b";"
    };
    tags.set_attribute(b"style", &[&existing[..], separator, &css].concat());
    let set = |name: &str| {
        styles
            .iter()
            .find(|(k, _)| *k == key(name))
            .map(|(_, v)| v.clone())
            .unwrap_or(Value::Null)
    };
    // A clip to the text paints the glyphs, not the block's box.
    let has_background = !set("backgroundImage").is_empty() || !set("gradient").is_empty();
    if has_background && set("backgroundClip") != Value::String(b"text".to_vec()) {
        tags.add_class(b"has-background");
    }
    tags.get_updated_html().to_vec()
}

#[cfg(test)]
mod tests {
    use hyscribe_phpser::json_decode;
    use hyscribe_testkit::unhex;

    use super::*;
    use crate::registry::block_type;

    fn run(name: &str, attrs: &[u8], content: &[u8]) -> Vec<u8> {
        let block = Block {
            name: Some(name.to_owned()),
            attrs: json_decode(attrs).and_then(|attrs| attrs.as_array().map(<[_]>::to_vec)),
            ..Block::default()
        };
        match block_type(name) {
            Some(block_type) => render(content.to_vec(), &block, block_type),
            None => content.to_vec(),
        }
    }

    /// Every case of `reference/background/golden.sh`.
    #[test]
    fn matches_php() {
        let golden = include_str!("../tests/golden/background.tsv");
        for line in golden.lines() {
            let mut fields = line.split('\t').map(unhex);
            let (name, attrs, content, php) = (
                fields.next().unwrap(),
                fields.next().unwrap(),
                fields.next().unwrap(),
                fields.next().unwrap(),
            );
            let name = String::from_utf8(name).unwrap();
            let ours = run(&name, &attrs, &content);
            let case = format!("{name} {}", String::from_utf8_lossy(&attrs));
            assert_eq!(
                String::from_utf8_lossy(&ours),
                String::from_utf8_lossy(&php),
                "{case}"
            );
        }
        assert!(golden.lines().count() > 200);
    }

    /// A type that supports the image alone gets no gradient and no clip.
    #[test]
    fn a_type_that_supports_the_image_alone_styles_only_it() {
        let supports = br#"{"background":{"backgroundImage":true}}"#;
        let own = BlockType {
            attributes: Vec::new(),
            supports: json_decode(supports).unwrap(),
            view_script_modules: Vec::new(),
            uses_context: Vec::new(),
            provides_context: Vec::new(),
            selectors: Value::Null,
        };
        let attrs = br#"{"style":{"background":{"backgroundImage":{"url":"https://x.test/a.jpg","source":"file"},"gradient":"red","backgroundClip":"text"}}}"#;
        let block = Block {
            name: Some("ext/own".to_owned()),
            attrs: json_decode(attrs).and_then(|attrs| attrs.as_array().map(<[_]>::to_vec)),
            ..Block::default()
        };
        let html = render(b"<div>x</div>".to_vec(), &block, &own);
        let html = String::from_utf8(html).unwrap();
        assert!(html.contains("background-image:url("), "{html}");
        assert!(html.contains("has-background"), "{html}");
        assert!(!html.contains("gradient"), "{html}");
        assert!(!html.contains("background-clip"), "{html}");
    }
}
