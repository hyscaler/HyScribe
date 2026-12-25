// SPDX-License-Identifier: AGPL-3.0-or-later

//! The settings of the Customizer's Menus panel (ADR 0037): the menu at each
//! location the theme registered, and the menus and their items, which
//! `WP_Customize_Nav_Menus` makes from their IDs
//! (`WP_Customize_Nav_Menu_Setting`, `WP_Customize_Nav_Menu_Item_Setting`).

use hyscribe_kses::{esc_html, esc_url_raw, sanitize_html_class, sanitize_key};
use hyscribe_phpser::{Key, Value, php_trim, wp_parse_id_list};
use hyscribe_render::formatting::sanitize_text_field;
use hyscribe_write::menus::save_pre;

use super::chain::Lookup;
use super::settings::{Reads, Sanitized};
use crate::extensions::Running;

/// The capability of each of the panel's settings.
pub(crate) const CAPABILITY: &str = "edit_theme_options";

/// A setting of the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Menus {
    /// `nav_menu_locations[{location}]`, a theme mod.
    Location,
    /// `nav_menu[{id}]`, a menu, new where the ID is below zero.
    Menu(i64),
    /// `nav_menu_item[{id}]`, a menu's item, new where the ID is below zero.
    Item(i64),
    /// `nav_menus_created_posts`, the posts made for the changeset's menus.
    Created,
}

/// The setting of the posts made for the changeset's menus.
pub(crate) const CREATED: &str = "nav_menus_created_posts";

/// The location `id` is the setting of.
pub(crate) fn location(id: &str) -> Option<&str> {
    id.strip_prefix("nav_menu_locations[")?.strip_suffix(']')
}

/// The setting `id` where it is the panel's.
pub(crate) fn find<'a>(id: &str, running: Option<&Running>) -> Option<Lookup<'a>> {
    if let Some(location) = location(id) {
        let locations = running.map(|running| running.theme.menus());
        let mut locations = locations.unwrap_or_default().into_iter();
        // PHP reads a bracket in a location's name as another key.
        let known = !location.contains('[') && locations.any(|(known, _)| known == location);
        return Some(match known {
            true => Menus::Location.found(),
            false => Lookup::Missing,
        });
    }
    if id == CREATED {
        return Some(Menus::Created.found());
    }
    let numbered = |name: &str| id.strip_prefix(name)?.strip_suffix(']');
    let (digits, menu) = match (numbered("nav_menu["), numbered("nav_menu_item[")) {
        (Some(digits), _) => (digits, true),
        (_, Some(digits)) => (digits, false),
        _ => return None,
    };
    let bare = digits.strip_prefix('-').unwrap_or(digits);
    if bare.is_empty() || !bare.bytes().all(|byte| byte.is_ascii_digit()) {
        return Some(Lookup::Missing);
    }
    Some(match digits.parse::<i64>() {
        Ok(number) if number != 0 && number.to_string() == digits => match menu {
            true => Menus::Menu(number).found(),
            false => Menus::Item(number).found(),
        },
        _ => Lookup::Unported("a menu setting whose ID is 0 or not written plainly"),
    })
}

/// `$value[ $name ]` of a sanitized value.
pub(crate) fn field(value: &Value, name: &str) -> Value {
    value.get_str(name).cloned().unwrap_or(Value::Null)
}

fn array(fields: Vec<(&str, Value)>) -> Sanitized {
    let named = |(name, value): (&str, Value)| (Key::String(name.as_bytes().to_vec()), value);
    Sanitized::Value(Value::Array(fields.into_iter().map(named).collect()))
}

impl Menus {
    fn found<'a>(self) -> Lookup<'a> {
        Lookup::Known(super::chain::Setting::Menus(self))
    }

    /// `$setting->type`.
    pub(crate) fn kind(self) -> &'static str {
        match self {
            Menus::Location => "theme_mod",
            Menus::Menu(_) => "nav_menu",
            Menus::Item(_) => "nav_menu_item",
            Menus::Created => "option",
        }
    }

    /// Whether the active theme supports what the setting needs.
    pub(crate) fn supported(self, reads: &dyn Reads) -> bool {
        self != Menus::Location || reads.supports(&["menus"])
    }

    /// `sanitize()` up to its filters, which see only what is an array for a
    /// menu or an item: any other answer is final.
    pub(crate) fn sanitize(self, reads: &dyn Reads, value: &Value) -> Sanitized {
        match (self, value) {
            (Menus::Location, Value::Null) => Sanitized::Null,
            (Menus::Location, _) => Sanitized::Value(value.clone()),
            (Menus::Created, Value::Null) => Sanitized::Null,
            (Menus::Created, _) => Sanitized::Value(value.clone()),
            // To be deleted.
            (_, Value::Bool(false)) => Sanitized::Value(Value::Bool(false)),
            (Menus::Menu(_), Value::Array(_)) => menu(value),
            (Menus::Item(_), Value::Array(_)) => item(reads, value),
            _ => Sanitized::Null,
        }
    }

    /// The setting's `sanitize_callback`: `intval_base10()` of a location's,
    /// `sanitize_nav_menus_created_posts()` of the created posts'.
    pub(crate) fn callback(self, reads: &dyn Reads, value: Value) -> Value {
        match self {
            Menus::Location => Value::Int(value.to_int()),
            Menus::Created => {
                let ids = wp_parse_id_list(&value).into_iter();
                let ids = ids.filter(|&id| id != 0 && reads.created_post(id));
                let ids = ids.map(|id| Value::Int(id.cast_signed()));
                Value::Array((0..).map(Key::Int).zip(ids).collect())
            }
            _ => value,
        }
    }
}

/// `WP_Customize_Nav_Menu_Setting::sanitize()`.
fn menu(value: &Value) -> Sanitized {
    let given = |name: &str| field(value, name);
    let name = esc_html(&given("name").to_php_string());
    let name = match php_trim(name.as_bytes()) {
        b"" => b"(unnamed)",
        name => name,
    };
    let description = sanitize_text_field(&given("description").to_php_string());
    array(vec![
        ("name", Value::String(name.to_vec())),
        ("description", Value::String(description)),
        ("parent", Value::Int(given("parent").to_int().max(0))),
        ("auto_add", Value::Bool(!given("auto_add").is_empty())),
    ])
}

/// `WP_Customize_Nav_Menu_Item_Setting::sanitize()`.
fn item(reads: &dyn Reads, value: &Value) -> Sanitized {
    let given = |name: &str| field(value, name);
    let text = |name: &str| given(name).to_php_string();
    let number = |name: &str| Value::Int(given(name).to_int());
    let key = |name: &str| Value::String(sanitize_key(&text(name)).into());
    let classes = |name: &str| {
        let classes: Vec<Vec<u8>> = match given(name) {
            Value::Array(list) => list.iter().map(|(_, one)| one.to_php_string()).collect(),
            one => one
                .to_php_string()
                .split(|&byte| byte == b' ')
                .map(<[u8]>::to_vec)
                .collect(),
        };
        let kept = classes.iter().map(|class| sanitize_html_class(class, b""));
        Value::String(kept.collect::<Vec<_>>().join(&b' '))
    };
    let kind = match value.get_str("type") {
        None | Some(Value::Null) => Value::String(b"custom".to_vec()),
        Some(_) => key("type"),
    };
    let url = text("url");
    let clean = esc_url_raw(&url);
    if clean.is_empty() && !url.is_empty() {
        return Sanitized::Invalid(vec![("invalid_url".into(), "Invalid URL.".into())]);
    }
    let texts = (text("title"), text("attr_title"), text("description"));
    let (title, attr_title, description) = save_pre(&reads.context(), texts);
    let status = match value.get_str("status") {
        None => "publish",
        Some(status) if status.as_bytes() == Some(b"publish") => "publish",
        Some(_) => "draft",
    };
    array(vec![
        ("object_id", number("object_id")),
        ("object", key("object")),
        ("menu_item_parent", number("menu_item_parent")),
        ("position", number("position")),
        ("type", kind),
        ("title", Value::String(title)),
        ("url", Value::String(clean)),
        ("target", key("target")),
        ("attr_title", Value::String(attr_title)),
        ("description", Value::String(description)),
        ("classes", classes("classes")),
        ("xfn", classes("xfn")),
        ("status", Value::String(status.into())),
        ("original_title", Value::String(text("original_title"))),
        ("nav_menu_term_id", number("nav_menu_term_id")),
        ("_invalid", Value::Bool(!given("_invalid").is_empty())),
    ])
}

#[cfg(test)]
mod tests;
