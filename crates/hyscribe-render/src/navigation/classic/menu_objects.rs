// SPDX-License-Identifier: AGPL-3.0-or-later

//! `apply_filters( 'wp_nav_menu_objects', $sorted_menu_items, $args )`: the
//! items as `WP_Post` objects keyed by their menu order, and what the
//! callbacks answer read back into items for the walker.

use std::sync::LazyLock;

use hyscribe_model::Post;
use hyscribe_model::hooks::{apply_filters_among, has_filter};
use hyscribe_phpser::{Key, Value};

use super::nav_menu::item_object;
use crate::post::wp_post_fields;
use crate::site::NavMenuItem;

const HOOK: &str = "wp_nav_menu_objects";

/// The most items an answer adds to those it was handed.
const MAX_ADDED: usize = 4096;

/// `items` after `wp_nav_menu_objects`, which `args` (the arguments as
/// the hooks are handed them) go with. An answer that is not an array, or
/// that adds more than [`MAX_ADDED`] items, is not taken, and an element
/// that is no object is left out.
pub(super) fn filtered(items: Vec<NavMenuItem>, args: &Value) -> Vec<NavMenuItem> {
    if !has_filter(HOOK) {
        return items;
    }
    let keyed = items
        .iter()
        .map(|item| (Key::Int(item.post.menu_order), item_object(item)))
        .collect();
    let answer = apply_filters_among(HOOK, Value::Array(keyed), &[args], Vec::new());
    let answered = answer.as_array().unwrap_or_default();
    if answered.len() > items.len().saturating_add(MAX_ADDED) {
        return items;
    }
    answered
        .iter()
        .filter_map(|(_, value)| item_from(value, &items))
        .collect()
}

/// The names an item is read from; any other property is the callback's own.
fn known(name: &[u8]) -> bool {
    const SET: [&str; 19] = [
        "db_id",
        "menu_item_parent",
        "object_id",
        "object",
        "type",
        "type_label",
        "title",
        "url",
        "target",
        "attr_title",
        "description",
        "classes",
        "xfn",
        "current",
        "current_item_ancestor",
        "current_item_parent",
        "post_parent",
        "menu_order",
        "ID",
    ];
    static POST: LazyLock<Vec<Vec<u8>>> = LazyLock::new(|| {
        let fields = wp_post_fields(&Post::default());
        fields.iter().map(|(key, _)| key.to_php_string()).collect()
    });
    SET.iter().any(|set| set.as_bytes() == name) || POST.iter().any(|field| field == name)
}

/// An item from the object (or array) a callback answered; the `nav_menu_item`
/// post of one handed to it is kept, and a new one starts from its `ID`.
fn item_from(value: &Value, originals: &[NavMenuItem]) -> Option<NavMenuItem> {
    let properties = match value {
        Value::Object { properties, .. } => properties.as_slice(),
        Value::Array(properties) => properties.as_slice(),
        _ => return None,
    };
    let get = |name: &str| {
        let found = properties
            .iter()
            .find(|(key, _)| key.to_php_string() == name.as_bytes());
        found.map(|(_, value)| value)
    };
    let text = |name: &str| get(name).map(Value::to_php_string).unwrap_or_default();
    let flag = |name: &str| get(name).is_some_and(|value| !value.is_empty());
    let id = u64::try_from(get("ID").map_or(0, Value::to_int)).unwrap_or_default();
    let db_id = get("db_id").map_or(id, |db_id| {
        u64::try_from(db_id.to_int()).unwrap_or_default()
    });
    let menu_order = get("menu_order").map(Value::to_int);
    let mut post = match originals.iter().find(|item| item.id == id) {
        Some(item) => item.post.clone(),
        None => Post {
            id,
            post_type: "nav_menu_item".into(),
            ..Post::default()
        },
    };
    post.menu_order = menu_order.unwrap_or(post.menu_order);
    let classes = match get("classes") {
        Some(Value::Array(classes)) => classes
            .iter()
            .map(|(_, class)| class.to_php_string())
            .collect(),
        Some(class) if !class.is_empty() => vec![class.to_php_string()],
        _ => Vec::new(),
    };
    let url = match get("url") {
        None | Some(Value::Null | Value::Bool(false)) => None,
        Some(url) => Some(url.to_php_string()),
    };
    Some(NavMenuItem {
        id,
        db_id,
        menu_item_parent: text("menu_item_parent"),
        kind: text("type"),
        object: text("object"),
        object_id: text("object_id"),
        post_parent: u64::try_from(get("post_parent").map_or(0, Value::to_int)).unwrap_or_default(),
        title: text("title"),
        url,
        target: text("target"),
        attr_title: text("attr_title"),
        description: text("description"),
        classes,
        xfn: text("xfn"),
        current: flag("current"),
        current_item_ancestor: flag("current_item_ancestor"),
        current_item_parent: flag("current_item_parent"),
        type_label: text("type_label"),
        post,
        extra: properties
            .iter()
            .filter(|(key, _)| !known(&key.to_php_string()))
            .cloned()
            .collect(),
    })
}
