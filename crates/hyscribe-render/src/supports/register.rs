// SPDX-License-Identifier: AGPL-3.0-or-later

//! Attribute registration in the order of the block supports in `wp-settings.php`.

use hyscribe_phpser::{Key, Value, isset, lookup, wp_array_set};

use super::{BlockType, TYPOGRAPHY, array, has_color, has_support, string, truthy};

/// Core's metadata filters for the old typography and duotone flags.
fn migrate(supports: &mut Value) {
    for name in [
        "__experimentalFontFamily",
        "__experimentalFontStyle",
        "__experimentalFontWeight",
        "__experimentalLetterSpacing",
        "__experimentalTextDecoration",
        "__experimentalTextTransform",
        "fontSize",
        "lineHeight",
    ] {
        if let Some(value) = supports.get_str(name).filter(|v| **v != Value::Null) {
            let value = value.clone();
            let others = supports.as_array().unwrap_or_default().iter();
            let others = others.filter(|(key, _)| key.to_php_string() != name.as_bytes());
            *supports = Value::Array(others.cloned().collect());
            wp_array_set(supports, &["typography", name], value);
        }
    }
    let old = supports.get_path(&["color", "__experimentalDuotone"]);
    let path = ["filter", "duotone"];
    if isset(old) && !isset(supports.get_path(&path)) {
        let on = truthy(old);
        wp_array_set(supports, &path, Value::Bool(on));
    }
}

/// `WP_Block_Type::set_props()`, then `WP_Block_Supports::register_attributes()`.
/// A declared schema keeps its place and wins over any support's.
pub(crate) fn registered_type(metadata: &Value) -> BlockType {
    let mut block = BlockType::from_metadata(metadata);
    migrate(&mut block.supports);
    let supports = &block.supports;
    let attrs = &mut block.attributes;
    if truthy(supports.get_str("autoRegister")) {
        for (_, attr) in attrs.iter_mut() {
            let ty = attr.get_str("type").and_then(Value::as_bytes);
            let local = attr.get_str("role").and_then(Value::as_bytes) == Some(b"local");
            if !local
                && !truthy(attr.get_str("source"))
                && matches!(ty, Some(b"string" | b"number" | b"integer" | b"boolean"))
            {
                wp_array_set(attr, &["autoGenerateControl"], Value::Bool(true));
            }
        }
    }
    let mut add = |name: &str, kind: &str| {
        if lookup(attrs, name).is_some() {
            return;
        }
        let mut schema = array([("type", string(kind))]);
        if name == "align" {
            let choices = ["left", "center", "right", "wide", "full", ""];
            let items = (0..).map(Key::Int).zip(choices.map(string));
            wp_array_set(&mut schema, &["enum"], Value::Array(items.collect()));
        }
        attrs.push((Key::String(name.as_bytes().to_vec()), schema));
    };
    let has = |name| has_support(supports, &[name], false);
    add("lock", "object");
    add("metadata", "object");
    if has("align") {
        add("align", "string");
    }
    if has_support(supports, &["customClassName"], true) {
        add("className", "string");
    }
    let color = supports.get_str("color").unwrap_or(&Value::Null);
    let background = has_color(color, "background");
    let text = has_color(color, "text");
    let gradient = truthy(color.get_str("gradients"));
    let elements = ["link", "button", "heading"];
    if background || text || gradient || elements.iter().any(|name| truthy(color.get_str(name))) {
        add("style", "object");
    }
    if background {
        add("backgroundColor", "string");
    }
    if text {
        add("textColor", "string");
    }
    if gradient {
        add("gradient", "string");
    }
    let font = |flag| truthy(supports.get_path(&["typography", flag]));
    if font("textAlign") || TYPOGRAPHY.iter().any(|(flag, ..)| font(flag)) {
        add("style", "object");
    }
    for (flag, name) in [
        ("fontSize", "fontSize"),
        ("__experimentalFontFamily", "fontFamily"),
        ("textShadow", "textShadow"),
    ] {
        if font(flag) {
            add("style", "object");
            add(name, "string");
        }
    }
    let border = "__experimentalBorder";
    if has(border) {
        add("style", "object");
    }
    if supports.get_str(border) == Some(&Value::Bool(true))
        || has_support(supports, &[border, "color"], false)
    {
        add("borderColor", "string");
    }
    if has("layout") || has("__experimentalLayout") {
        add("layout", "object");
    }
    if ["position", "spacing", "dimensions"].into_iter().any(has)
        || has_support(supports, &["filter", "duotone"], false)
    {
        add("style", "object");
    }
    if has("shadow") {
        add("style", "object");
        add("shadow", "string");
    }
    if has("background") {
        add("style", "object");
    }
    for name in ["ariaLabel", "anchor"] {
        if has(name) {
            add(name, "string");
        }
    }
    if has_support(supports, &["customCSS"], true) {
        add("style", "object");
    }
    block
}
