// SPDX-License-Identifier: AGPL-3.0-or-later

//! The menus the Customizer's preview refreshes by themselves: what
//! `WP_Customize_Nav_Menus` makes of `wp_nav_menu()`'s arguments, which the
//! frame sends back signed, and the attributes it finds each menu by.

use hyscribe_kses::esc_attr;
use hyscribe_phpser::{Key, Value, encode, json_encode};

use crate::formatting::after_tag_name;
use crate::site::Site;

const EXPORTED: &str = "customize_preview_nav_menus_args";

fn key(name: &str) -> Key {
    Key::String(name.as_bytes().to_vec())
}

fn get<'a>(args: &'a [(Key, Value)], name: &str) -> Option<&'a Value> {
    let name = key(name);
    args.iter()
        .find(|(known, _)| *known == name)
        .map(|(_, value)| value)
}

fn set(args: &mut Vec<(Key, Value)>, name: &str, value: Value) {
    let name = key(name);
    match args.iter_mut().find(|(known, _)| *known == name) {
        Some((_, held)) => *held = value,
        None => args.push((name, value)),
    }
}

/// `hash_nav_menu_args()` of arguments sorted by name.
pub fn hash_nav_menu_args(site: &dyn Site, args: &[(Key, Value)]) -> Option<String> {
    let args = encode(&Value::Array(args.to_vec()));
    site.wp_hash(&[&b"customize_nav_menu_args|"[..], &args].concat())
}

/// `filter_wp_nav_menu_args()`: whether the menu can be refreshed, and its
/// arguments as the frame gets them.
pub(super) fn export(site: &dyn Site, args: &mut Vec<(Key, Value)>) {
    let empty = |name: &str| get(args, name).is_none_or(Value::is_empty);
    let text = |name: &str| matches!(get(args, name), Some(Value::String(_)));
    let wrapped = match get(args, "items_wrap") {
        Some(Value::String(wrap)) => wrap.starts_with(b"<"),
        _ => false,
    };
    let numbered = match get(args, "menu") {
        Some(menu) => menu.is_numeric() || matches!(menu, Value::Object { .. }),
        None => false,
    };
    let refreshed = !empty("echo")
        && (empty("fallback_cb") || text("fallback_cb"))
        && (empty("walker") || text("walker"))
        && (!empty("theme_location") || (!empty("menu") && numbered))
        && (!empty("container") || wrapped);
    set(args, "can_partial_refresh", Value::Bool(refreshed));
    let mut exported = args.clone();
    if !refreshed {
        set(&mut exported, "fallback_cb", Value::String(Vec::new()));
        set(&mut exported, "walker", Value::String(Vec::new()));
    }
    let term = match get(&exported, "menu") {
        Some(Value::Object { properties, .. }) => get(properties, "term_id").cloned(),
        _ => None,
    };
    if let Some(term) = term {
        set(&mut exported, "menu", term);
    }
    exported.sort_by_cached_key(|(name, _)| name.to_php_string());
    let (Some(page), Some(hmac)) = (site.previewing(), hash_nav_menu_args(site, &exported)) else {
        return;
    };
    set(
        &mut exported,
        "args_hmac",
        Value::String(hmac.clone().into()),
    );
    let exported = Value::Array(exported);
    page.menu(&hmac, &exported);
    set(args, EXPORTED, exported);
}

/// `filter_wp_nav_menu()`: `markup` with the attributes of its partial.
pub(super) fn marked(markup: Vec<u8>, args: &[(Key, Value)]) -> Vec<u8> {
    let exported = get(args, EXPORTED)
        .filter(|exported| exported.get_str("can_partial_refresh") == Some(&Value::Bool(true)));
    let hmac = exported.and_then(|exported| exported.get_str("args_hmac"));
    let (Some(exported), Some(hmac)) = (exported, hmac) else {
        return markup;
    };
    let id = [b"nav_menu_instance[", &hmac.to_php_string()[..], b"]"].concat();
    let context = json_encode(exported).unwrap_or_default();
    let attributes = format!(
        "  data-customize-partial-id=\"{}\" data-customize-partial-type=\"nav_menu_instance\" data-customize-partial-placement-context=\"{}\"",
        esc_attr(&id),
        esc_attr(&context)
    );
    after_tag_name(&markup, &attributes).unwrap_or(markup)
}

#[cfg(test)]
mod tests;
