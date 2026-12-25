// SPDX-License-Identifier: AGPL-3.0-or-later

//! What a theme registers in `customize_register` (ADR 0037, stage 2) as the
//! pane prints it: its panels, sections, settings and controls, checked and
//! numbered as `WP_Customize_Manager` does, with the markup of the control
//! types `WP_Customize_Control::render_content()` knows and a control's own
//! `render_callback` for the rest. What does not print as PHP prints it
//! answers none, so the screen is not served rather than served differently.

use hyscribe_ext::CustomizeKind;
use hyscribe_kses::{esc_attr, esc_html};
use hyscribe_phpser::{Key, Value};
use hyscribe_render::formatting::html_entity_decode_quotes;

use super::controls::{self, Attrs, Field};
use super::env::Env;
use super::model::{int, object, s, text};
use crate::extensions::customize::Entry;

/// One entry of the pane, where `WP_Customize_Manager` sorts it.
pub(super) struct Item {
    pub(super) priority: i64,
    pub(super) instance: i64,
    pub(super) id: String,
    pub(super) json: Value,
}

/// A section, with the panel it belongs to (empty for none).
pub(super) struct Placed {
    pub(super) item: Item,
    pub(super) panel: String,
}

/// The theme's entries as the pane prints them.
#[derive(Default)]
pub(super) struct Own {
    pub(super) panels: Vec<Item>,
    pub(super) sections: Vec<Placed>,
    /// Each setting's id and its `{value, transport, dirty, type}`.
    pub(super) settings: Vec<(String, Value)>,
    pub(super) controls: Vec<Item>,
    pub(super) last: Last,
}

/// The number of the last panel, section and control made, those the pane
/// leaves out among them.
#[derive(Default)]
pub(super) struct Last {
    pub(super) panels: i64,
    pub(super) sections: i64,
    pub(super) controls: i64,
}

/// What core registered first: the highest instance numbers of each class,
/// and the ids a theme cannot take.
pub(super) struct Core<'a> {
    pub(super) panels: i64,
    pub(super) sections: i64,
    pub(super) controls: i64,
    pub(super) section_ids: Vec<&'a str>,
    pub(super) control_ids: Vec<&'a str>,
}

/// An argument that is given: `isset( $args[ $key ] )`.
fn given<'a>(entry: &'a Entry, key: &str) -> Option<&'a Value> {
    entry
        .args
        .get_str(key)
        .filter(|value| **value != Value::Null)
}

fn string(entry: &Entry, key: &str, default: &str) -> String {
    given(entry, key).map_or_else(
        || default.to_string(),
        |value| String::from_utf8_lossy(&value.to_php_string()).into_owned(),
    )
}

fn flag(entry: &Entry, key: &str) -> bool {
    given(entry, key).is_some_and(|value| !value.is_empty())
}

fn number(entry: &Entry, key: &str, default: i64) -> i64 {
    given(entry, key).map_or(default, Value::to_int)
}

/// `$capability` and `$theme_supports` of a panel, section or setting:
/// `check_capabilities()`.
fn allowed(env: &dyn Env, entry: &Entry, capability: &str) -> bool {
    let capability = string(entry, "capability", capability);
    if !capability.is_empty() && !env.can(&capability) {
        return false;
    }
    let supports: Vec<String> = match given(entry, "theme_supports") {
        None => Vec::new(),
        Some(Value::Array(list)) => list
            .iter()
            .map(|(_, value)| String::from_utf8_lossy(&value.to_php_string()).into_owned())
            .collect(),
        Some(value) => vec![String::from_utf8_lossy(&value.to_php_string()).into_owned()],
    };
    let args: Vec<&str> = supports.iter().map(String::as_str).collect();
    args.is_empty() || env.supports(&args)
}

/// `$this->active()`: the entry's `active_callback`, true where it has none.
fn active(env: &dyn Env, entry: &Entry) -> bool {
    if entry.callback("active_callback").is_none() {
        return true;
    }
    let id = [s(&entry.id)];
    env.call(entry, "active_callback", &id)
        .is_some_and(|answer| !answer.is_empty())
}

pub(super) fn decoded(title: &str) -> String {
    String::from_utf8_lossy(&html_entity_decode_quotes(title.as_bytes())).into_owned()
}

/// A setting as the pane holds it.
struct Setting {
    id: String,
    value: Value,
}

/// A setting's base and the keys between brackets of its id, as
/// `WP_Customize_Setting` takes them apart.
fn split_id(id: &str) -> (String, Vec<String>) {
    let flat = id.replace(']', "");
    let mut parts = flat.split('[').map(str::to_string);
    let base = parts.next().unwrap_or_default();
    (base, parts.collect())
}

/// `multidimensional_get()`: the value at `keys` of a stored array, none
/// where a step is not set.
fn nested(root: Option<Value>, keys: &[String]) -> Option<Value> {
    let mut node = root?;
    for key in keys {
        node = match &node {
            Value::Array(_) => node
                .get_str(key)
                .filter(|next| **next != Value::Null)?
                .clone(),
            _ => return None,
        };
    }
    Some(node)
}

/// `$wp_customize->settings()` of the theme that the user may change.
fn settings(env: &dyn Env, own: &mut Own) -> Option<(Vec<Setting>, Vec<String>)> {
    let mut held = Vec::new();
    let mut all = Vec::new();
    for entry in env.registered(CustomizeKind::Setting) {
        let id = entry.id.clone();
        let kind = string(&entry, "type", "theme_mod");
        if !matches!(kind.as_str(), "theme_mod" | "option")
            || crate::customize::settings::CORE
                .iter()
                .any(|known| known.id == id)
        {
            return None;
        }
        if kind == "option" && !env.owns_option(&entry) {
            return None;
        }
        all.push(id.clone());
        if !allowed(env, &entry, "edit_theme_options") {
            continue;
        }
        let default = given(&entry, "default")
            .cloned()
            .unwrap_or(Value::String(Vec::new()));
        // `WP_Customize_Setting` keeps the keys between brackets of its id
        // inside the value of its base.
        let (base, keys) = split_id(&id);
        let root = if kind == "option" {
            match env.option(&base) {
                Value::Bool(false) => None,
                stored => Some(stored),
            }
        } else {
            env.theme_mod(&base)
        };
        let value = if keys.is_empty() {
            root.unwrap_or(default)
        } else {
            nested(root, &keys).unwrap_or(default)
        };
        let shown = match env.js_value(&entry, value.clone()) {
            Value::String(bytes) => Value::String(html_entity_decode_quotes(&bytes)),
            other => other,
        };
        own.settings.push((
            id.clone(),
            object(vec![
                ("value", shown),
                ("transport", s(&string(&entry, "transport", "refresh"))),
                ("dirty", Value::Bool(env.dirty(&id))),
                ("type", s(&kind)),
            ]),
        ));
        held.push(Setting { id, value });
    }
    Some((held, all))
}

/// The controls' choices, in the order given.
fn choices(entry: &Entry) -> Vec<(String, String)> {
    let lossy = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).into_owned();
    given(entry, "choices")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .map(|(key, label)| {
                    let key = match key {
                        Key::Int(number) => number.to_string(),
                        Key::String(bytes) => lossy(bytes.clone()),
                    };
                    (key, lossy(label.to_php_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A control's settings as `(key, id)` and the id of its `default`, none
/// where they are not ported.
fn control_settings(entry: &Entry, known: &[String]) -> Option<(Vec<(String, String)>, String)> {
    let named: Vec<(String, String)> = match given(entry, "settings") {
        None => vec![("default".into(), entry.id.clone())],
        Some(Value::Array(list)) => list
            .iter()
            .map(|(key, value)| {
                let key = match key {
                    Key::Int(number) => number.to_string(),
                    Key::String(bytes) => String::from_utf8_lossy(bytes).into_owned(),
                };
                (
                    key,
                    String::from_utf8_lossy(&value.to_php_string()).into_owned(),
                )
            })
            .collect(),
        Some(value) => vec![(
            "default".into(),
            String::from_utf8_lossy(&value.to_php_string()).into_owned(),
        )],
    };
    let first = named.iter().find(|(key, _)| key == "default")?.1.clone();
    let ready = named.iter().all(|(_, id)| known.contains(id));
    ready.then_some((named, first))
}

/// A control's `input_attrs`, none where a name could break out of its tag
/// or a value is not text.
fn input_attrs(entry: &Entry) -> Option<Attrs> {
    let mut attrs = Attrs::default();
    let Some(given) = given(entry, "input_attrs") else {
        return Some(attrs);
    };
    let Value::Array(list) = given else {
        return None;
    };
    for (name, value) in list {
        let name = match name {
            Key::Int(number) => number.to_string(),
            Key::String(bytes) => String::from_utf8(bytes.clone()).ok()?,
        };
        let plain = |byte: char| byte.is_ascii_alphanumeric() || "_-:.".contains(byte);
        if name.is_empty() || !name.chars().all(plain) {
            return None;
        }
        let text = match value {
            Value::Array(_) => return None,
            other => String::from_utf8_lossy(&other.to_php_string()).into_owned(),
        };
        attrs.value_set |= name == "value" && *value != Value::Null;
        attrs.list.push((name, text));
    }
    Some(attrs)
}

fn control(
    env: &dyn Env,
    entry: &Entry,
    instance: i64,
    (current, named): (&Setting, &[(String, String)]),
) -> Option<Item> {
    let kind = string(entry, "type", "text");
    let first = &current.id;
    let shown = text(&current.value);
    let label = string(entry, "label", "");
    let description = string(entry, "description", "");
    let attrs = input_attrs(entry)?;
    let field = Field {
        id: &entry.id,
        kind: &kind,
        label: &label,
        description: &description,
        value: &shown,
        link: first,
        attrs: &attrs,
    };
    let options = choices(entry);
    let pairs: Vec<(&str, &str)> = options
        .iter()
        .map(|(value, label)| (value.as_str(), label.as_str()))
        .collect();
    let addition = flag(entry, "allow_addition");
    let content = if entry.callback("render_callback").is_some() {
        let args = [s(&entry.id), s(&shown), s(&label), s(&description)];
        let printed = env.call(entry, "render_callback", &args)?;
        let inside = String::from_utf8_lossy(&printed.to_php_string()).into_owned();
        format!(
            "<li id=\"customize-control-{}\" class=\"customize-control customize-control-{}\">{inside}</li>",
            esc_attr(entry.id.as_bytes()),
            esc_attr(kind.as_bytes()),
        )
        .trim()
        .to_string()
    } else {
        match kind.as_str() {
            "checkbox" => controls::checkbox(&field),
            "radio" => controls::radio(&field, &pairs),
            "select" if pairs.is_empty() => controls::empty(&field),
            "select" => controls::select(&field, &pairs),
            "textarea" => controls::textarea(&field),
            "dropdown-pages" => {
                let name = format!("_customize-dropdown-pages-{}", entry.id);
                let dropdown = env.dropdown_pages(&name, &shown);
                let button = addition && env.can("publish_pages") && env.can("edit_theme_options");
                controls::dropdown_pages(&field, &dropdown, button)
            }
            _ => controls::input(&field),
        }
    };
    let mut entries = vec![
        (
            "settings",
            object(
                named
                    .iter()
                    .map(|(key, id)| (key.as_str(), s(id)))
                    .collect(),
            ),
        ),
        ("type", s(&kind)),
        ("priority", int(number(entry, "priority", 10))),
        ("active", Value::Bool(active(env, entry))),
        ("section", s(&string(entry, "section", ""))),
        ("content", s(&content)),
        ("label", s(&label)),
        ("description", s(&description)),
        ("instanceNumber", int(instance)),
    ];
    if kind == "dropdown-pages" {
        entries.push(("allow_addition", Value::Bool(addition)));
    }
    Some(Item {
        priority: number(entry, "priority", 10),
        instance,
        id: entry.id.clone(),
        json: object(entries),
    })
}

/// The theme's registrations, none where something is not ported.
pub(super) fn collect(env: &dyn Env, core: &Core) -> Option<Own> {
    let panels = env.registered(CustomizeKind::Panel);
    let sections = env.registered(CustomizeKind::Section);
    let controls = env.registered(CustomizeKind::Control);
    let mut own = Own {
        last: Last {
            panels: core.panels + panels.len() as i64,
            sections: core.sections + sections.len() as i64,
            controls: core.controls + controls.len() as i64,
        },
        ..Own::default()
    };
    if panels.iter().any(|entry| entry.id == "themes")
        || sections
            .iter()
            .any(|entry| core.section_ids.contains(&entry.id.as_str()))
        || controls
            .iter()
            .any(|entry| core.control_ids.contains(&entry.id.as_str()))
    {
        return None;
    }
    let (held, known) = settings(env, &mut own)?;
    let mut shown_panels: Vec<(String, String)> = Vec::new();
    for (index, entry) in panels.iter().enumerate() {
        if !allowed(env, entry, "edit_theme_options") {
            continue;
        }
        let title = string(entry, "title", "");
        let instance = core.panels + index as i64 + 1;
        let priority = number(entry, "priority", 160);
        shown_panels.push((entry.id.clone(), title.clone()));
        own.panels.push(Item {
            priority,
            instance,
            id: entry.id.clone(),
            json: object(vec![
                ("id", s(&entry.id)),
                ("description", s(&string(entry, "description", ""))),
                ("priority", int(priority)),
                ("type", s(&string(entry, "type", "default"))),
                ("title", s(&decoded(&title))),
                ("content", s("")),
                ("active", Value::Bool(active(env, entry))),
                ("instanceNumber", int(instance)),
                (
                    "autoExpandSoleSection",
                    Value::Bool(flag(entry, "auto_expand_sole_section")),
                ),
            ]),
        });
    }
    for (index, entry) in sections.iter().enumerate() {
        let panel = string(entry, "panel", "");
        if matches!(panel.as_str(), "themes" | "nav_menus" | "widgets") {
            return None;
        }
        if !allowed(env, entry, "edit_theme_options") {
            continue;
        }
        let owner = shown_panels.iter().find(|(id, _)| *id == panel);
        if !panel.is_empty() && owner.is_none() {
            continue;
        }
        let action = match owner {
            None => "Customizing".to_string(),
            Some((_, title)) => format!("Customizing &#9656; {}", esc_html(title.as_bytes())),
        };
        let instance = core.sections + index as i64 + 1;
        let priority = number(entry, "priority", 160);
        own.sections.push(Placed {
            panel: panel.clone(),
            item: Item {
                priority,
                instance,
                id: entry.id.clone(),
                json: object(vec![
                    ("id", s(&entry.id)),
                    ("description", s(&string(entry, "description", ""))),
                    ("priority", int(priority)),
                    ("panel", s(&panel)),
                    ("type", s(&string(entry, "type", "default"))),
                    (
                        "description_hidden",
                        Value::Bool(flag(entry, "description_hidden")),
                    ),
                    ("title", s(&decoded(&string(entry, "title", "")))),
                    ("content", s("")),
                    ("active", Value::Bool(active(env, entry))),
                    ("instanceNumber", int(instance)),
                    ("customizeAction", s(&action)),
                ]),
            },
        });
    }
    let section_ids: Vec<&str> = core
        .section_ids
        .iter()
        .copied()
        .chain(sections.iter().map(|entry| entry.id.as_str()))
        .collect();
    for (index, entry) in controls.iter().enumerate() {
        let picked = control_settings(entry, &known)?;
        let instance = core.controls + index as i64 + 1;
        let section = string(entry, "section", "");
        let capable =
            string(entry, "capability", "").is_empty() || env.can(&string(entry, "capability", ""));
        let Some(current) = held.iter().find(|setting| setting.id == picked.1) else {
            continue;
        };
        let ready = picked
            .0
            .iter()
            .all(|(_, id)| held.iter().any(|setting| setting.id == *id));
        if !section_ids.contains(&section.as_str()) || !capable || !ready {
            continue;
        }
        own.controls
            .push(control(env, entry, instance, (current, &picked.0))?);
    }
    Some(own)
}
