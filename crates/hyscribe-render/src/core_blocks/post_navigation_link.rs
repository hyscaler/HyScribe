// SPDX-License-Identifier: AGPL-3.0-or-later

//! The post navigation link block's own background, border, dimensions,
//! shadow and spacing styles: the block skips their serialization, so an
//! empty wrapper, where there is no adjacent post, carries none of them.

use hyscribe_phpser::{Key, Value, isset};

use super::Block;
use crate::style::get_styles;

/// `block_core_post_navigation_link_get_support_styles()`: the class names
/// and the inline styles, from the style engine.
pub(super) fn support_styles(block: &Block<'_>) -> (String, Vec<u8>) {
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let array = |entries: Vec<(&str, Value)>| {
        Value::Array(entries.into_iter().map(|(k, v)| (key(k), v)).collect())
    };
    let style = |path: &[&str]| -> Value {
        let mut full = vec!["style"];
        full.extend_from_slice(path);
        block
            .attributes
            .get_path(&full)
            .cloned()
            .unwrap_or(Value::Null)
    };
    let border = |name: &str| style(&["border", name]);
    let side = |side: &str| {
        array(vec![
            ("width", style(&["border", side, "width"])),
            ("color", style(&["border", side, "color"])),
            ("style", style(&["border", side, "style"])),
        ])
    };
    // Border radius and width accept unitless numbers.
    let unit = |value: Value| {
        if value.is_numeric() {
            Value::String([&value.to_php_string()[..], b"px"].concat())
        } else {
            value
        }
    };
    let mut border_styles = Vec::new();
    for (name, value) in [
        ("radius", border("radius")),
        ("width", border("width")),
        ("style", border("style")),
    ] {
        if isset(Some(&value)) {
            let value = if name == "style" { value } else { unit(value) };
            border_styles.push((name, value));
        }
    }
    // A preset border colour has its own attribute.
    let color = match block
        .attributes
        .get_str("borderColor")
        .filter(|v| isset(Some(v)))
    {
        Some(preset) => {
            Value::String([&b"var:preset|color|"[..], &preset.to_php_string()].concat())
        }
        None => border("color"),
    };
    border_styles.push(("color", color));
    for name in ["top", "right", "bottom", "left"] {
        border_styles.push((name, side(name)));
    }
    let background = |name: &str| style(&["background", name]);
    let image = background("backgroundImage");
    let (size, position) = crate::background::defaults(
        &image,
        background("backgroundSize"),
        background("backgroundPosition"),
    );
    let styles = get_styles(
        &array(vec![
            (
                "background",
                array(vec![
                    ("backgroundImage", image.clone()),
                    ("backgroundSize", size),
                    ("backgroundPosition", position),
                    ("backgroundRepeat", background("backgroundRepeat")),
                    ("backgroundAttachment", background("backgroundAttachment")),
                    ("gradient", background("gradient")),
                ]),
            ),
            ("border", array(border_styles)),
            (
                "dimensions",
                array(vec![
                    ("minHeight", style(&["dimensions", "minHeight"])),
                    ("minWidth", style(&["dimensions", "minWidth"])),
                ]),
            ),
            ("shadow", style(&["shadow"])),
            (
                "spacing",
                array(vec![
                    ("margin", style(&["spacing", "margin"])),
                    ("padding", style(&["spacing", "padding"])),
                ]),
            ),
        ]),
        false,
    );
    let mut classnames = styles.classnames;
    // The style engine adds `has-background` for a gradient only.
    if !image.is_empty() && !classnames.split(' ').any(|class| class == "has-background") {
        classnames = format!("{classnames} has-background").trim().to_owned();
    }
    (classnames, styles.css)
}
