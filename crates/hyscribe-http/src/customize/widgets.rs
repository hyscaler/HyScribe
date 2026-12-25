// SPDX-License-Identifier: AGPL-3.0-or-later

//! The settings `WP_Customize_Widgets` makes on demand (ADR 0037): the
//! widgets of a sidebar, `sidebars_widgets[<sidebar>]`, and one widget's
//! instance, `widget_<id_base>[<number>]`. An instance crosses the browser
//! serialized and signed with `wp_hash()`, and only what the site signed is
//! read back.

use hyscribe_model::hooks;
use hyscribe_phpser::{Key, Value, base64_decode, base64_encode, hash_equals, unserialize};
use hyscribe_render::core_widgets;
use hyscribe_render::formatting::sanitize_text_field;
use hyscribe_render::link::host;
use hyscribe_rest::{Updating, update_widget};

use super::settings::{Reads, Sanitized};

/// A setting of the Widgets panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Widget {
    /// The IDs of a sidebar's widgets.
    Sidebar,
    /// An instance of the widget class of this `id_base`.
    Instance(String),
}

/// The widget setting `id` names, or why it is left out; none for the id of
/// another kind of setting.
pub(crate) fn named(id: &str) -> Option<Result<Widget, &'static str>> {
    if let Some(rest) = id.strip_prefix("sidebars_widgets[") {
        let sidebar = rest.strip_suffix(']').filter(|name| !name.is_empty())?;
        let plain = !sidebar.contains(['[', ']', '\n']);
        return Some(plain.then_some(Widget::Sidebar).ok_or("a nested sidebar"));
    }
    let rest = id.strip_prefix("widget_").filter(|rest| !rest.is_empty())?;
    let class = rest.strip_suffix(']').and_then(|rest| {
        let (base, number) = rest.split_once('[')?;
        // A number PHP keeps as an integer key.
        let number = Key::from_php_string(number.as_bytes().to_vec());
        matches!(number, Key::Int(0..)).then_some(base)
    });
    Some(match class {
        Some(base) if is_core(base) || hooks::widget_type(base).is_some() => {
            Ok(Widget::Instance(base.to_string()))
        }
        _ => Err("a widget that is not numbered or whose class is not registered"),
    })
}

fn is_core(base: &str) -> bool {
    core_widgets().any(|known| known == base)
}

/// `! empty( $value[ $name ] )`, with the text it holds.
fn filled(value: &Value, name: &str) -> Option<Vec<u8>> {
    let held = value.get_str(name).filter(|held| !held.is_empty())?;
    Some(held.to_php_string())
}

impl Widget {
    /// The setting's sanitize callback.
    pub(crate) fn sanitize(&self, reads: &dyn Reads, value: &Value) -> Sanitized {
        match self {
            Widget::Sidebar => Sanitized::Value(sidebar(value)),
            Widget::Instance(base) => {
                instance(reads, base, value).map_or(Sanitized::Null, Sanitized::Value)
            }
        }
    }
}

/// `sanitize_sidebar_widgets( $widget_ids )`.
fn sidebar(value: &Value) -> Value {
    let one = [(Key::Int(0), value.clone())];
    let ids = value.as_array().unwrap_or(&one);
    let ids = ids.iter().map(|(_, id)| {
        let mut id = id.to_php_string();
        id.retain(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'));
        Value::String(id)
    });
    Value::Array((0..).map(Key::Int).zip(ids).collect())
}

/// `sanitize_widget_instance( $value, $id_base )`, null as none. What is
/// signed but no array is refused too, as no widget keeps it.
fn instance(reads: &dyn Reads, base: &str, value: &Value) -> Option<Value> {
    if *value == Value::Array(Vec::new()) {
        return Some(value.clone());
    }
    let raw = value
        .get_str("raw_instance")
        .filter(|raw| **raw != Value::Null);
    if let Some(raw) = raw
        && in_rest(reads, base)
    {
        return raw_instance(reads, base, raw);
    }
    filled(value, "is_widget_customizer_js_value")?;
    let hash = filled(value, "instance_hash_key")?;
    let encoded = filled(value, "encoded_serialized_instance")?;
    let decoded = base64_decode(&encoded);
    // Strict decoding: the text must be the one encoding of its bytes.
    if base64_encode(&decoded).as_bytes() != encoded {
        return None;
    }
    let signed = reads.wp_hash(&decoded)?;
    if !hash_equals(signed.as_bytes(), &hash) {
        return None;
    }
    unserialize(&decoded).filter(|instance| instance.as_array().is_some())
}

/// Whether the block editor edits the instances of `base` as they are:
/// `wp_use_widgets_block_editor()` and the class's `show_instance_in_rest`,
/// which each core class has.
fn in_rest(reads: &dyn Reads, base: &str) -> bool {
    is_core(base) && reads.supports(&["widgets-block-editor"])
}

/// An instance the block editor sent unsigned. PHP filters only the content
/// of a block, so whoever may edit widgets could store any markup in a Text
/// or Custom HTML widget; here an instance of a user who may not post
/// unfiltered HTML goes through its class's `update()`.
fn raw_instance(reads: &dyn Reads, base: &str, raw: &Value) -> Option<Value> {
    raw.as_array()?;
    if reads.unfiltered_html() {
        return Some(raw.clone());
    }
    let siteurl = reads.option("siteurl").to_php_string();
    let with = Updating {
        unfiltered_html: false,
        upload_host: &host(&siteurl),
        sizes: &reads.image_sizes(),
        // The feed was fetched when the editor made the instance.
        feed: Some(
            match raw.get_str("error").filter(|error| !error.is_empty()) {
                Some(error) => Err(sanitize_text_field(&error.to_php_string())),
                None => Ok(filled(raw, "link")
                    .map(|link| hyscribe_kses::esc_url_raw(&link))
                    .unwrap_or_default()),
            },
        ),
    };
    update_widget(base, raw, Vec::new(), &with).map(Value::Array)
}

#[cfg(test)]
mod tests;
