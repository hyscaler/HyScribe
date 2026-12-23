// SPDX-License-Identifier: AGPL-3.0-or-later

//! `WP_Widget::update()` of each core widget class: the instance stored of
//! the fields a widget's form sends.

use hyscribe_kses::{esc_url_raw, sanitize_html_class, strip_tags};
use hyscribe_phpser::{
    Key, Value, absint, array_merge, is_empty_string, json_decode, lookup, php_trim, stripslashes,
};
use hyscribe_render::formatting::sanitize_text_field;
use hyscribe_render::kses::wp_kses_post;
use hyscribe_render::media_schema;

use crate::response::text;
use crate::schema::{sanitize_value_from_schema, validate_value_from_schema};

/// An instance's fields, in order.
type Fields = Vec<(Key, Value)>;

/// What `update()` reads besides the two instances.
pub struct Updating<'a> {
    /// `current_user_can( 'unfiltered_html' )`.
    pub unfiltered_html: bool,
    /// The host of the uploads, as `wp_kses_post()` takes it.
    pub upload_host: &'a [u8],
    /// `get_intermediate_image_sizes()`.
    pub sizes: &'a [String],
    /// The feed of an RSS widget whose URL changed: its link, or the error
    /// of its fetch.
    pub feed: Option<Result<Vec<u8>, Vec<u8>>>,
}

/// `update( $new, $old )` of the class `base`, `new` unslashed; `None`
/// where PHP throws a `TypeError`: fields that are no array, or an array
/// where the class reads text.
pub fn update_widget(base: &str, new: &Value, old: Fields, with: &Updating) -> Option<Fields> {
    let new = match new {
        Value::Array(new) => new.as_slice(),
        // These read a string's fields as missing.
        _ if matches!(base, "archives" | "search" | "nav_menu") => &[],
        _ => return None,
    };
    if base.starts_with("media_") {
        return Some(media(base, new, old, with));
    }
    let field = |name: &str| lookup(new, name).filter(|value| !matches!(value, Value::Null));
    // `sanitize_text_field()`, which makes an array the empty string.
    let cleaned = |name: &str| {
        let value = field(name).filter(|value| !matches!(value, Value::Array(_)));
        let value = value.map(Value::to_php_string).unwrap_or_default();
        Value::String(sanitize_text_field(&value))
    };
    let filled = |name: &str| field(name).is_some_and(|value| !value.is_empty());
    let on = |name: &str| Value::Int(i64::from(filled(name)));
    let int = |name: &str| field(name).map_or(0, Value::to_int);
    let html = |name: &str| match (with.unfiltered_html, field(name)) {
        (true, value) => Some(value.cloned().unwrap_or_default()),
        (false, Some(Value::Array(_))) => None,
        (false, value) => {
            let value = value.map(Value::to_php_string).unwrap_or_default();
            Some(Value::String(wp_kses_post(&value, with.upload_host)))
        }
    };
    let title = cleaned("title");
    let mut instance = old;
    match base {
        "archives" => set_all(
            &mut instance,
            [
                ("title", title),
                ("count", on("count")),
                ("dropdown", on("dropdown")),
            ],
        ),
        "categories" => set_all(
            &mut instance,
            [
                ("title", title),
                ("count", on("count")),
                ("hierarchical", on("hierarchical")),
                ("dropdown", on("dropdown")),
            ],
        ),
        "pages" => {
            let order = ["post_title", "menu_order", "ID"].map(text);
            let sortby = field("sortby").filter(|value| order.contains(value));
            let sortby = sortby.cloned().unwrap_or_else(|| text("menu_order"));
            let exclude = cleaned("exclude");
            set_all(
                &mut instance,
                [("title", title), ("sortby", sortby), ("exclude", exclude)],
            );
        }
        "recent-comments" => {
            let number = field("number").map_or(0, absint);
            let number = Value::Int(i64::try_from(number).unwrap_or(i64::MAX));
            set_all(&mut instance, [("title", title), ("number", number)]);
        }
        "recent-posts" => set_all(
            &mut instance,
            [
                ("title", title),
                ("number", Value::Int(int("number"))),
                ("show_date", Value::Bool(filled("show_date"))),
            ],
        ),
        "tag_cloud" => {
            let taxonomy = stripslashes(&string(field("taxonomy"))?);
            instance = Vec::new();
            set_all(
                &mut instance,
                [
                    ("title", title),
                    ("count", on("count")),
                    ("taxonomy", Value::String(taxonomy)),
                ],
            );
        }
        "nav_menu" => {
            instance = Vec::new();
            if filled("title") {
                set_all(&mut instance, [("title", title)]);
            }
            if filled("nav_menu") {
                set_all(&mut instance, [("nav_menu", Value::Int(int("nav_menu")))]);
            }
        }
        "block" => {
            instance = array_merge(vec![entry("content", text(""))], instance);
            set_all(&mut instance, [("content", html("content")?)]);
        }
        "custom_html" => {
            let defaults = vec![entry("title", text("")), entry("content", text(""))];
            instance = array_merge(defaults, instance);
            let content = html("content")?;
            set_all(&mut instance, [("title", title), ("content", content)]);
        }
        "text" => {
            let content = b"content".as_slice();
            let was_content = lookup(&instance, "filter").and_then(Value::as_bytes);
            let is_content = field("filter").and_then(Value::as_bytes);
            let upgraded = was_content == Some(content) || is_content == Some(content);
            let sent = lookup(new, "text").cloned().unwrap_or_else(|| text(""));
            let shown = match with.unfiltered_html {
                true => sent,
                false => html("text")?,
            };
            let filter = Value::Bool(filled("filter"));
            set_all(
                &mut instance,
                [("title", title), ("text", shown), ("filter", filter)],
            );
            if upgraded {
                set_all(&mut instance, [("visual", Value::Bool(true))]);
            }
            if field("visual").is_some() {
                set_all(&mut instance, [("visual", Value::Bool(filled("visual")))]);
            }
            if lookup(&instance, "visual").is_some_and(|visual| !visual.is_empty()) {
                set_all(&mut instance, [("filter", Value::Bool(true))]);
            }
        }
        "rss" => {
            let items = int("items");
            let items = if (1..=20).contains(&items) { items } else { 10 };
            let url = widget_feed_url(field("url"))?;
            let title = strip_tags(&string(field("title"))?);
            let (link, error) = match &with.feed {
                None => (Vec::new(), Value::Bool(false)),
                Some(Ok(link)) => (link.clone(), Value::Bool(false)),
                Some(Err(error)) => (Vec::new(), Value::String(error.clone())),
            };
            instance = Vec::new();
            set_all(
                &mut instance,
                [
                    ("title", Value::String(php_trim(&title).to_vec())),
                    ("url", Value::String(url)),
                    ("link", Value::String(link)),
                    ("items", Value::Int(items)),
                    ("error", error),
                    ("show_summary", Value::Int(int("show_summary"))),
                    ("show_author", Value::Int(int("show_author"))),
                    ("show_date", Value::Int(int("show_date"))),
                ],
            );
        }
        // Calendar, meta and search.
        _ => set_all(&mut instance, [("title", title)]),
    }
    Some(instance)
}

/// The address an RSS widget's `url` field is stored and fetched as; none
/// for an array, which PHP does not take.
pub fn widget_feed_url(url: Option<&Value>) -> Option<Vec<u8>> {
    Some(esc_url_raw(&strip_tags(&string(url)?)))
}

/// A field as a function that takes only text reads it: none for an array.
fn string(value: Option<&Value>) -> Option<Vec<u8>> {
    match value {
        Some(Value::Array(_)) => None,
        value => Some(value.map(Value::to_php_string).unwrap_or_default()),
    }
}

fn entry(name: &str, value: Value) -> (Key, Value) {
    (Key::String(name.as_bytes().to_vec()), value)
}

/// `$instance[ $name ] = $value` of each field.
fn set_all<const N: usize>(instance: &mut Fields, fields: [(&str, Value); N]) {
    for (name, value) in fields {
        let (key, value) = entry(name, value);
        match instance.iter_mut().find(|(known, _)| *known == key) {
            Some((_, held)) => *held = value,
            None => instance.push((key, value)),
        }
    }
}

/// `WP_Widget_Media::update()`: each field its schema takes, sanitized, the
/// others kept as they were.
fn media(base: &str, new: &[(Key, Value)], mut instance: Fields, with: &Updating) -> Fields {
    for (name, _) in media_schema(base) {
        let Some(value) = lookup(new, name) else {
            continue;
        };
        let schema = field_schema(base, name, with.sizes);
        let value = match (value, schema.get_str("type")) {
            (Value::String(empty), Some(kind)) if empty.is_empty() && *kind == text("boolean") => {
                Value::Bool(false)
            }
            (value, _) => value.clone(),
        };
        let checked = validate_value_from_schema(&value, &schema, name)
            .and_then(|()| sanitize_value_from_schema(&value, &schema, name));
        let Ok(value) = checked else {
            continue;
        };
        let value = sanitized(name, value, with.upload_host);
        set_all(&mut instance, [(name, value)]);
    }
    instance
}

/// `get_instance_schema()` of the media class `base`: the rules of `name`.
fn field_schema(base: &str, name: &str, sizes: &[String]) -> Value {
    let json = match name {
        "preload" => r#"{"type":"string","enum":["none","auto","metadata"]}"#,
        "loop" | "link_target_blank" | "orderby_random" => r#"{"type":"boolean"}"#,
        "attachment_id" | "width" | "height" => r#"{"type":"integer","minimum":0}"#,
        "columns" => r#"{"type":"integer","minimum":1,"maximum":9}"#,
        "ids" => r#"{"type":"array","items":{"type":"integer"}}"#,
        "link_type" if base == "media_gallery" => {
            r#"{"type":"string","enum":["post","file","none"]}"#
        }
        "link_type" => r#"{"type":"string","enum":["none","file","post","custom"]}"#,
        "size" => {
            let own = ["full", "custom"];
            let all = sizes.iter().map(String::as_str).chain(own).map(text);
            let all = (0..).map(Key::Int).zip(all).collect();
            return Value::Array(vec![
                entry("type", text("string")),
                entry("enum", Value::Array(all)),
            ]);
        }
        "title" | "alt" | "image_title" | "caption" | "content" | "image_classes"
        | "link_classes" | "link_rel" => r#"{"type":"string"}"#,
        _ => r#"{"type":"string","format":"uri"}"#,
    };
    json_decode(json.as_bytes()).unwrap_or_default()
}

/// The field `name` through its schema's `sanitize_callback`, if any.
fn sanitized(name: &str, value: Value, upload_host: &[u8]) -> Value {
    match (name, value) {
        ("title" | "alt" | "image_title", Value::String(value)) => {
            Value::String(sanitize_text_field(&value))
        }
        ("caption" | "content", Value::String(value)) => {
            Value::String(wp_kses_post(&value, upload_host))
        }
        ("image_classes" | "link_classes" | "link_rel", Value::String(value)) => {
            Value::String(token_list(&value))
        }
        // `wp_parse_id_list()`, whose `array_unique()` keeps the keys.
        ("ids", Value::Array(ids)) => {
            let mut kept: Fields = Vec::new();
            for (key, id) in ids {
                let id = Value::Int(i64::try_from(absint(&id)).unwrap_or(i64::MAX));
                if !kept.iter().any(|(_, known)| *known == id) {
                    kept.push((key, id));
                }
            }
            Value::Array(kept)
        }
        (_, value) => value,
    }
}

/// `WP_Widget_Media::sanitize_token_list()`.
fn token_list(tokens: &[u8]) -> Vec<u8> {
    let tokens = tokens.split(|byte| byte.is_ascii_whitespace() || *byte == 0x0b);
    let mut kept: Vec<Vec<u8>> = tokens
        .map(|token| sanitize_html_class(token, b""))
        .collect();
    kept.retain(|token| !is_empty_string(token));
    kept.join(&b' ')
}

#[cfg(test)]
mod tests;
