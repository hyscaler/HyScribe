// SPDX-License-Identifier: AGPL-3.0-or-later

//! What a theme registers in `customize_register` (ADR 0037, stage 2) as the
//! pane prints it: its panels, sections, settings and controls, checked and
//! numbered as `WP_Customize_Manager` does, with the markup of the control
//! types `WP_Customize_Control::render_content()` knows and a control's own
//! `render_callback` for the rest, and what a type of the theme's own adds to
//! its data. An entry that cannot be shown is left out alone.

use hyscribe_admin::customize::Enqueue;
use hyscribe_ext::CustomizeKind;
use hyscribe_kses::esc_html;
use hyscribe_phpser::{Key, Value};
use hyscribe_render::formatting::html_entity_decode_quotes;

use super::controls::{self, Attrs, Field};
use super::env::Env;
use super::model::{self, int, lay, object, s, text};
use crate::customize::settings::{nested, split_id};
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
    /// The ids of the sections shown.
    pub(super) section_ids: Vec<String>,
    /// The panels shown, each with its title.
    pub(super) panel_titles: Vec<(String, String)>,
    pub(super) enqueues: Vec<Enqueue>,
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
    /// Core's panels, each with its title.
    pub(super) panel_titles: Vec<(&'a str, String)>,
    pub(super) section_ids: Vec<&'a str>,
    /// The ones of them the user and the theme let be.
    pub(super) shown_sections: Vec<&'a str>,
    pub(super) control_ids: Vec<&'a str>,
    /// The ids of core's settings, its widgets' and its menus' too.
    pub(super) setting_ids: Vec<String>,
    /// Core's settings the user may change.
    pub(super) settings: Vec<Setting>,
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
pub(super) struct Setting {
    pub(super) id: String,
    pub(super) value: Value,
    pub(super) default: Value,
}

/// `$panel->json()` or `$section->json()` with what the theme's own type
/// adds: the `json` it was given and what its `to_json` callback answers.
fn extended(env: &dyn Env, entry: &Entry, mut json: Value, args: &[Value]) -> Value {
    if let Some(extra) = given(entry, "json") {
        lay(&mut json, extra);
    }
    if entry.callback("to_json").is_some() {
        let answered = env.call(entry, "to_json", args);
        lay(&mut json, &answered.unwrap_or_default());
    }
    json
}

/// `$wp_customize->settings()` of the theme that the user may change.
fn settings(env: &dyn Env, core: &Core, own: &mut Own) -> Vec<Setting> {
    let mut held = Vec::new();
    for entry in env.registered(CustomizeKind::Setting) {
        let id = entry.id.clone();
        let kind = string(&entry, "type", "theme_mod");
        let taken = core.setting_ids.contains(&id);
        let owned = kind != "option" || env.owns_option(&entry);
        if taken || !owned || !allowed(env, &entry, "edit_theme_options") {
            continue;
        }
        let default = given(&entry, "default")
            .cloned()
            .unwrap_or(Value::String(Vec::new()));
        // `WP_Customize_Setting` keeps the keys between brackets of its id
        // inside the value of its base.
        let (base, keys) = split_id(&id);
        let root = match kind.as_str() {
            "option" => Some(env.option(&base)).filter(|stored| *stored != Value::Bool(false)),
            "theme_mod" => env.theme_mod(&base),
            _ => None,
        };
        let value = root.and_then(|root| nested(root, &keys));
        let value = value.unwrap_or_else(|| default.clone());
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
        held.push(Setting { id, value, default });
    }
    held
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

/// A control's settings, each key with the setting's id.
fn control_settings(entry: &Entry) -> Vec<(Key, String)> {
    let default = Key::String(b"default".to_vec());
    match given(entry, "settings") {
        None => vec![(default, entry.id.clone())],
        Some(Value::Array(list)) => {
            let named = list.iter();
            named.map(|(key, id)| (key.clone(), text(id))).collect()
        }
        Some(id) => vec![(default, text(id))],
    }
}

/// A control's `input_attrs`: a name that could break out of its tag and a
/// value that is a list are left out.
fn input_attrs(entry: &Entry) -> Attrs {
    let mut attrs = Attrs::default();
    let list = given(entry, "input_attrs").and_then(Value::as_array);
    for (name, value) in list.into_iter().flatten() {
        let name = String::from_utf8_lossy(&name.to_php_string()).into_owned();
        let plain = |byte: char| byte.is_ascii_alphanumeric() || "_-:.".contains(byte);
        if name.is_empty() || !name.chars().all(plain) || matches!(value, Value::Array(_)) {
            continue;
        }
        attrs.value_set |= name == "value" && *value != Value::Null;
        attrs.list.push((name, text(value)));
    }
    attrs
}

/// The class of core's a control is made of, which a theme's own may extend:
/// its type, and what it adds to the control's data and the page.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Plain,
    Color,
    Media,
    Upload,
    Image,
    Cropped,
}

impl Class {
    fn of(entry: &Entry) -> Class {
        match string(entry, "class", "").as_str() {
            "WP_Customize_Color_Control" => Class::Color,
            "WP_Customize_Media_Control" => Class::Media,
            "WP_Customize_Upload_Control" => Class::Upload,
            "WP_Customize_Image_Control" => Class::Image,
            "WP_Customize_Cropped_Image_Control" => Class::Cropped,
            _ => Class::Plain,
        }
    }

    fn kind(self) -> &'static str {
        match self {
            Class::Plain => "text",
            Class::Color => "color",
            Class::Media => "media",
            Class::Upload => "upload",
            Class::Image => "image",
            Class::Cropped => "cropped_image",
        }
    }

    fn enqueues(self) -> &'static [Enqueue] {
        match self {
            Class::Plain | Class::Color => &[],
            Class::Media | Class::Upload | Class::Image => &[Enqueue::Media],
            Class::Cropped => &[Enqueue::Script("customize-views"), Enqueue::Media],
        }
    }

    /// What the class's `to_json()` adds.
    fn json(
        self,
        env: &dyn Env,
        entry: &Entry,
        first: Option<&Setting>,
        entries: &mut Vec<(&'static str, Value)>,
    ) {
        match self {
            Class::Plain => return,
            Class::Color => {
                let default = first.map(|setting| setting.default.clone());
                entries.push(("statuses", object(vec![("", s("Default"))])));
                entries.push(("defaultValue", default.unwrap_or_default()));
                entries.push(("mode", s(&string(entry, "mode", "full"))));
                return;
            }
            _ => {}
        }
        let mime = match self {
            Class::Image | Class::Cropped => "image",
            _ => "",
        };
        let url = matches!(self, Class::Upload | Class::Image);
        let mime = string(entry, "mime_type", mime);
        model::media(env, entries, &mime, given(entry, "button_labels"));
        if let Some(first) = first {
            model::attached(env, entries, (&first.value, &first.default), url);
        }
        if self == Class::Cropped {
            for (key, default) in [
                ("width", 150),
                ("height", 150),
                ("flex_width", 0),
                ("flex_height", 0),
            ] {
                let size = number(entry, key, default).saturating_abs();
                entries.push((key, int(size)));
            }
        }
    }
}

fn control(env: &dyn Env, entry: &Entry, instance: i64, named: &[(Key, &Setting)]) -> Item {
    let class = Class::of(entry);
    let kind = string(entry, "type", class.kind());
    let default = Key::String(b"default".to_vec());
    let first = named.iter().find(|(key, _)| *key == default);
    let first = first.map(|(_, setting)| *setting);
    let shown = first
        .map(|setting| text(&setting.value))
        .unwrap_or_default();
    let label = string(entry, "label", "");
    let description = string(entry, "description", "");
    let attrs = input_attrs(entry);
    let field = Field {
        id: &entry.id,
        kind: &kind,
        label: &label,
        description: &description,
        value: &shown,
        link: first.map(|setting| setting.id.as_str()),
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
        let inside = env.call(entry, "render_callback", &args);
        controls::printed(&field, &inside.as_ref().map(text).unwrap_or_default())
    } else if class != Class::Plain || flag(entry, "templated") {
        controls::empty(&field)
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
    let ids = named.iter();
    let ids = ids.map(|(key, setting)| (key.clone(), s(&setting.id)));
    let mut entries = vec![
        ("settings", Value::Array(ids.collect())),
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
    class.json(env, entry, first, &mut entries);
    let settings = named.iter().map(|(key, setting)| {
        let setting = object(vec![
            ("id", s(&setting.id)),
            ("value", setting.value.clone()),
            ("default", setting.default.clone()),
        ]);
        (key.clone(), setting)
    });
    let args = [s(&entry.id), Value::Array(settings.collect())];
    Item {
        priority: number(entry, "priority", 10),
        instance,
        id: entry.id.clone(),
        json: extended(env, entry, object(entries), &args),
    }
}

/// The theme's registrations. What one has the id of core's of only presents
/// core's otherwise, which the model does.
pub(super) fn collect(env: &dyn Env, core: &Core) -> Own {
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
    let held = settings(env, core, &mut own);
    let titles = core.panel_titles.iter();
    own.panel_titles = titles
        .map(|(id, title)| (id.to_string(), title.clone()))
        .collect();
    for (index, entry) in panels.iter().enumerate() {
        let taken = core.panel_titles.iter().any(|(id, _)| *id == entry.id);
        if taken || !allowed(env, entry, "edit_theme_options") {
            continue;
        }
        let title = string(entry, "title", "");
        let instance = core.panels + index as i64 + 1;
        let priority = number(entry, "priority", 160);
        own.panel_titles.push((entry.id.clone(), title.clone()));
        own.panels.push(Item {
            priority,
            instance,
            id: entry.id.clone(),
            json: extended(
                env,
                entry,
                object(vec![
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
                &[s(&entry.id)],
            ),
        });
    }
    for (index, entry) in sections.iter().enumerate() {
        let panel = string(entry, "panel", "");
        if core.section_ids.contains(&entry.id.as_str())
            || !allowed(env, entry, "edit_theme_options")
        {
            continue;
        }
        own.section_ids.push(entry.id.clone());
        let owner = own.panel_titles.iter().find(|(id, _)| *id == panel);
        if !panel.is_empty() && owner.is_none() {
            continue;
        }
        let action = action(owner.map(|(_, title)| title.as_str()));
        let instance = core.sections + index as i64 + 1;
        let priority = number(entry, "priority", 160);
        own.sections.push(Placed {
            panel: panel.clone(),
            item: Item {
                priority,
                instance,
                id: entry.id.clone(),
                json: extended(
                    env,
                    entry,
                    object(vec![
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
                    &[s(&entry.id)],
                ),
            },
        });
    }
    let settings: Vec<&Setting> = core.settings.iter().chain(&held).collect();
    for (index, entry) in controls.iter().enumerate() {
        let named = control_settings(entry);
        let picked = named.into_iter().map(|(key, id)| {
            let held = settings.iter().find(|setting| setting.id == id);
            held.map(|setting| (key, *setting))
        });
        // A setting nothing has or the user may not change hides its control.
        let picked: Option<Vec<(Key, &Setting)>> = picked.collect();
        let section = string(entry, "section", "");
        let placed =
            core.shown_sections.contains(&section.as_str()) || own.section_ids.contains(&section);
        let capability = string(entry, "capability", "");
        let capable = capability.is_empty() || env.can(&capability);
        let taken = core.control_ids.contains(&entry.id.as_str());
        let Some(picked) = picked.filter(|_| placed && capable && !taken) else {
            continue;
        };
        for enqueue in Class::of(entry).enqueues() {
            if !own.enqueues.contains(enqueue) {
                own.enqueues.push(enqueue.clone());
            }
        }
        let instance = core.controls + index as i64 + 1;
        own.controls.push(control(env, entry, instance, &picked));
    }
    own
}

/// `customizeAction` of a section, in the panel titled `panel` or in none.
pub(super) fn action(panel: Option<&str>) -> String {
    match panel {
        None => "Customizing".to_string(),
        Some(title) => format!("Customizing &#9656; {}", esc_html(title.as_bytes())),
    }
}
