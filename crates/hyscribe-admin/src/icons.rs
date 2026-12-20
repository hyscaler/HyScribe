// SPDX-License-Identifier: AGPL-3.0-or-later

//! The admin's SVG icons: `wp_get_icon()` over the `core-admin` collection of
//! `WP_Icons_Registry` (WordPress 7.2), which the menu, the admin bar and the
//! dashboard print inline, and the Dashicons each one replaces.

use std::collections::HashMap;
use std::sync::OnceLock;

use hyscribe_html::TagProcessor;
use hyscribe_phpser::{Value, json_decode};

use crate::text;

/// The `core-admin` icons by name (their SVG as the library holds it, which
/// core does not sanitize) and `dashicons-*` by the icon replacing it,
/// exported by `reference/wordpress/export.sh`.
const ICONS: &[u8] = include_bytes!("../../../wordpress/wp-includes/admin-icons.json");

struct Registry {
    icons: HashMap<String, Vec<u8>>,
    dashicons: HashMap<String, String>,
}

fn registry() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let data = json_decode(ICONS).unwrap_or_default();
        let table = |name: &str| -> Vec<(String, Vec<u8>)> {
            data.get_str(name)
                .and_then(Value::as_array)
                .unwrap_or_default()
                .iter()
                .map(|(key, value)| (text(&key.to_php_string()), value.to_php_string()))
                .collect()
        };
        Registry {
            icons: table("icons").into_iter().collect(),
            dashicons: table("dashicons")
                .into_iter()
                .map(|(dashicon, icon)| (dashicon, text(&icon)))
                .collect(),
        }
    })
}

/// `wp_is_valid_icon_name()`: `collection/icon-name`, each part lowercase
/// letters and digits with inner `_` and `-`.
pub fn is_valid_icon_name(name: &str) -> bool {
    let part = |part: &str| {
        let bytes = part.as_bytes();
        let word = |b: &u8| b.is_ascii_lowercase() || b.is_ascii_digit();
        bytes.first().is_some_and(word)
            && bytes.last().is_some_and(word)
            && bytes.iter().all(|b| word(b) || matches!(b, b'_' | b'-'))
    };
    name.split_once('/')
        .is_some_and(|(collection, icon)| part(collection) && part(icon))
}

/// `WP_Icons_Registry::is_registered()`, for the core-admin icons.
fn is_registered(name: &str) -> bool {
    registry().icons.contains_key(name)
}

/// `get_admin_icon_name_for_dashicon()`: the `core-admin` icon replacing a
/// Dashicon, if there is one.
pub fn admin_icon_name_for_dashicon(dashicon: &str) -> Option<&'static str> {
    registry()
        .dashicons
        .get(dashicon)
        .map(String::as_str)
        .filter(|name| is_registered(name))
}

/// `wp_get_icon( $name, array( 'size' => $size, 'class' => $class, 'label'
/// => $label ) )`: the icon sized, with its classes, labelled for assistive
/// technology or hidden from it; empty for an icon not registered.
pub fn wp_get_icon(name: &str, size: u32, class: &str, label: &str) -> String {
    let Some(svg) = registry().icons.get(name) else {
        return String::new();
    };
    let mut tags = TagProcessor::new(svg);
    // Every registered icon is an `<svg>` element, so the tag is found.
    tags.next_tag(Some(b"SVG"), None);
    tags.set_attribute(b"width", size.to_string().as_bytes());
    tags.set_attribute(b"height", size.to_string().as_bytes());
    for class in class.split_ascii_whitespace() {
        tags.add_class(class.as_bytes());
    }
    if label.is_empty() {
        tags.set_attribute(b"aria-hidden", b"true");
        tags.set_attribute(b"focusable", b"false");
        tags.remove_attribute(b"role");
        tags.remove_attribute(b"aria-label");
    } else {
        tags.set_attribute(b"role", b"img");
        tags.set_attribute(b"aria-label", label.as_bytes());
        tags.remove_attribute(b"aria-hidden");
        tags.remove_attribute(b"focusable");
    }
    text(tags.get_updated_html())
}

#[cfg(test)]
mod tests;
