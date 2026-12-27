// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Menus panel of the pane (ADR 0037): the theme's menu locations, a
//! section for each menu with a control for each item, and the settings they
//! change, as `WP_Customize_Nav_Menus::customize_register()` adds them after
//! core's and the theme's.

use std::collections::HashMap;

pub(super) use hyscribe_admin::nav_menus::customize::Customized;
use hyscribe_admin::posts::PostsSite;
use hyscribe_kses::{esc_attr, esc_html};
use hyscribe_phpser::{Key, Maybe, Value, encode, maybe_unserialize, wp_array_set};
use tokio::runtime::Handle;

use super::super::Admin;
use super::env::Env;
use super::model::{int, object, s, text};
use super::own::{Item, Last, Placed, decoded};
use super::widgets::{Panel, control};
use crate::customize::chain::Site as Chain;
use crate::customize::menus::{CREATED, Menus, location};
use crate::customize_preview::{Overlay, menus::Previewed};
use crate::login::LoginReads;

const DESCRIPTION: &str = "<p>This panel is used for managing navigation menus for content you have already published on your site. You can create menus and add items for existing content such as pages, posts, categories, tags, formats, or custom links.</p>";
const IN_AREAS: &str = "<p>Menus can be displayed in locations defined by your theme or in <a href=\"javascript:wp.customize.panel( 'widgets' ).focus();\">widget areas</a> by adding a &#8220;Navigation Menu&#8221; widget.</p>";
const IN_LOCATIONS: &str = "<p>Menus can be displayed in locations defined by your theme.</p>";
const AREAS: &str = "<p>If your theme has widget areas, you can also add menus there. Visit the <a href=\"javascript:wp.customize.panel( 'widgets' ).focus();\">Widgets panel</a> and add a &#8220;Navigation Menu widget&#8221; to display a menu in a sidebar or footer.</p>";
const PANEL: &str = "nav_menus";

/// What a request changes of what the menus are read from.
#[derive(Default)]
pub(crate) struct Changes {
    /// Each menu's or item's setting: its ID and whether it is a menu.
    pub(crate) settings: Vec<(String, i64, bool)>,
    /// The values given for the settings, as they were posted.
    pub(crate) values: Vec<(String, Value)>,
    /// The menu at each location changed.
    pub(crate) locations: Vec<(String, Value)>,
    /// `nav_menus_created_posts`.
    pub(crate) created: Vec<u64>,
}

impl Changes {
    /// Lays the value of a location or of the created posts; a menu's and
    /// an item's are read again as they were posted.
    pub(crate) fn lay(&mut self, (menus, id): (Menus, &str), value: &Value) {
        match menus {
            Menus::Location => {
                let location = location(id).unwrap_or_default();
                self.locations.push((location.into(), value.clone()));
            }
            Menus::Created => {
                let ids = value.as_array().unwrap_or_default().iter();
                self.created = ids.map(|(_, id)| id.to_int().cast_unsigned()).collect();
            }
            _ => {}
        }
    }
}

/// What `run` answers for the site with `options` and `changes` laid over
/// what it stores, for the user of `admin`.
pub(crate) fn previewing<T>(
    admin: &Admin,
    laid: (&HashMap<String, Value>, &Changes),
    run: impl FnOnce(&Admin) -> T,
) -> T {
    let site = previewed(admin, laid);
    let mut reads = LoginReads::new(&site, Handle::current(), admin.reads.now);
    reads.act_as(admin.user.id, admin.reads.session_token().to_vec());
    let answer = run(&Admin::reading(&reads, &site, admin.user.clone()));
    if let Err(err) = reads.reads.finish() {
        admin.reads.reads.fail(err);
    }
    answer
}

/// The site of `admin` with `options` and `changes` laid over it.
fn previewed(
    admin: &Admin,
    (options, changes): (&HashMap<String, Value>, &Changes),
) -> crate::Site {
    let stylesheet = Env::stylesheet(admin);
    let chain = Chain {
        reads: admin,
        running: admin.site.running.as_ref(),
        stylesheet: &stylesheet,
    };
    let menus = Previewed::new(&chain, &changes.values, admin.user.id);
    let options = options
        .iter()
        .map(|(name, value)| (name.clone(), value.to_php_string()));
    let mut options: HashMap<String, Vec<u8>> = options.collect();
    if !changes.locations.is_empty() {
        let name = format!("theme_mods_{stylesheet}");
        let stored = PostsSite::option(admin, &name);
        let mut mods = match stored.as_deref().map(maybe_unserialize) {
            Some(Maybe::Value(mods @ Value::Array(_))) => mods,
            _ => Value::Array(Vec::new()),
        };
        for (location, menu) in &changes.locations {
            wp_array_set(&mut mods, &["nav_menu_locations", location], menu.clone());
        }
        options.insert(name, encode(&mods));
    }
    let site = admin.site.without_preview();
    let overlay = Overlay::over(options, menus);
    overlay.go_live();
    // The copy's cell is its own and empty.
    let _ = site.overlay.set(overlay);
    site
}

/// The panel of `shown` after the numbers of `last`.
pub(super) fn panel(env: &dyn Env, shown: &Customized, last: &Last) -> Panel {
    let widgets = env.supports(&["widgets"]);
    let mut panel = Panel {
        settings: settings(env, shown),
        ..Panel::default()
    };
    let instance = last.panels + 1;
    let places = if widgets { IN_AREAS } else { IN_LOCATIONS };
    panel.panels.push(Item {
        priority: 100,
        instance,
        id: PANEL.into(),
        json: object(vec![
            ("id", s(PANEL)),
            ("description", s(&format!("{DESCRIPTION}{places}"))),
            ("priority", int(100)),
            ("type", s(PANEL)),
            ("title", s("Menus")),
            ("content", s("")),
            (
                "active",
                Value::Bool(env.classic_theme() || env.supports(&["menus"]) || widgets),
            ),
            ("instanceNumber", int(instance)),
            ("autoExpandSoleSection", Value::Bool(false)),
        ]),
    });
    let mut section = |id: &str, kind: &str, priority, (title, description): (&str, &str), menu| {
        let instance = last.sections + 1 + panel.sections.len().cast_signed() as i64;
        let mut json = vec![
            ("id", s(id)),
            ("description", s(description)),
            ("priority", int(priority)),
            ("panel", s(PANEL)),
            ("type", s(kind)),
            ("description_hidden", Value::Bool(false)),
            ("title", s(&decoded(title))),
            ("content", s("")),
            ("active", Value::Bool(true)),
            ("instanceNumber", int(instance)),
            ("customizeAction", s("Customizing &#9656; Menus")),
        ];
        json.extend(menu);
        panel.sections.push(Placed {
            panel: PANEL.into(),
            item: Item {
                priority,
                instance,
                id: id.into(),
                json: object(json),
            },
        });
    };
    let count = shown.registered.len();
    let (title, description) = match count {
        1 => (
            "View Location",
            "Your theme can display menus in one location. Select which menu you would like to use."
                .to_string(),
        ),
        _ => (
            "View All Locations",
            format!(
                "Your theme can display menus in {count} locations. Select which menu appears in each location."
            ),
        ),
    };
    let areas = if widgets { AREAS } else { "" };
    let described = format!("<p>{description}</p>{areas}");
    section("menu_locations", "default", 30, (title, &described), None);
    for menu in &shown.menus {
        let id = format!("nav_menu[{}]", menu.id);
        let named = String::from_utf8_lossy(&menu.name);
        let menu = Some(("menu_id", int(menu.id)));
        section(&id, "nav_menu", 10, (&named, ""), menu);
    }
    section("add_menu", "new_menu", 20, ("New Menu", ""), None);
    panel.controls = controls(shown, last.controls);
    panel
}

/// What the preview's frame is told of the panel.
pub(crate) struct Listed {
    pub(crate) active: bool,
    pub(crate) sections: Vec<String>,
    pub(crate) controls: Vec<String>,
    /// Each setting's value.
    pub(crate) values: Vec<(String, Value)>,
}

/// The panel of the site `admin` reads, whose preview holds a value of the
/// settings `changed`.
pub(crate) fn listed(admin: &Admin, changed: &[(String, i64, bool)]) -> Listed {
    let shown = hyscribe_admin::nav_menus::customize::customized(admin, changed);
    let panel = panel(admin, &shown, &Last::default());
    let active = |item: &Item| item.json.get_str("active") == Some(&Value::Bool(true));
    let value = |json: &Value| json.get_str("value").cloned().unwrap_or(Value::Null);
    let settings = panel.settings.iter();
    Listed {
        active: panel.panels.iter().any(active),
        sections: panel
            .sections
            .into_iter()
            .map(|placed| placed.item.id)
            .collect(),
        controls: panel.controls.into_iter().map(|item| item.id).collect(),
        values: settings
            .map(|(id, json)| (id.clone(), value(json)))
            .collect(),
    }
}

fn controls(shown: &Customized, last: i64) -> Vec<Item> {
    let mut controls = Vec::new();
    let mut instance = last;
    for (location, label) in &shown.registered {
        instance += 1;
        let id = format!("nav_menu_locations[{location}]");
        let inside = location_markup(shown, (&id, location, label));
        controls.push(control(
            (&id, "nav_menu_location", "menu_locations"),
            (10, instance),
            (label, true, &inside),
            vec![("locationId", s(location))],
        ));
    }
    for menu in &shown.menus {
        let section = format!("nav_menu[{}]", menu.id);
        for (item, at) in menu.items.iter().zip(10..) {
            instance += 1;
            controls.push(control(
                (
                    &format!("nav_menu_item[{}]", item.id),
                    "nav_menu_item",
                    &section,
                ),
                (at, instance),
                (&String::from_utf8_lossy(&item.label), true, ""),
                vec![("menu_item_id", int(item.id))],
            ));
        }
    }
    controls
}

/// The menu at `location`, 0 for none.
fn assigned(shown: &Customized, location: &str) -> Value {
    let key = Key::from_php_string(location.as_bytes().to_vec());
    let mut locations = shown.locations.iter();
    let found = locations.find(|(known, _)| *known == key);
    found.map_or(Value::Int(0), |(_, menu)| menu.clone())
}

/// `WP_Customize_Nav_Menu_Location_Control::render_content()`.
fn location_markup(shown: &Customized, (id, location, label): (&str, &str, &str)) -> String {
    let current = assigned(shown, location);
    let chosen = text(&current);
    let choice = |value: &str, label: &str| {
        let mark = if value == chosen {
            " selected='selected'"
        } else {
            ""
        };
        format!("<option value=\"{value}\"{mark}>{label}</option>")
    };
    let menus = shown.menus.iter();
    let menus = menus.map(|menu| choice(&menu.id.to_string(), &menu.choice));
    let options = choice("0", "&mdash; Select &mdash;") + &menus.collect::<String>();
    let title = match label {
        "" => String::new(),
        label => format!(
            "\t\t\t<span class=\"customize-control-title\">{}</span>\n\t\t\t",
            esc_html(label.as_bytes())
        ),
    };
    let (create, edit) = match current.is_empty() {
        true => ("", " hidden"),
        false => (" hidden", ""),
    };
    let link = esc_attr(id.as_bytes());
    let location = esc_attr(location.as_bytes());
    format!(
        "\t\t<label>\n\t\t\t{title}\n\t\t\t\n\t\t\t<select data-customize-setting-link=\"{link}\">\n\t\t\t\t{options}\t\t\t</select>\n\t\t</label>\n\t\t<button type=\"button\" class=\"button-link create-menu{create}\" data-location-id=\"{location}\" aria-label=\"Create a menu for this location\">+ Create New Menu</button>\n\t\t<button type=\"button\" class=\"button-link edit-menu{edit}\" aria-label=\"Edit selected menu\">Edit Menu</button>\n\t\t"
    )
}

/// Each setting's id and what the pane holds of it: the changeset's, the
/// locations', each menu's with its items' and the created posts'.
fn settings(env: &dyn Env, shown: &Customized) -> Vec<(String, Value)> {
    let mut settings: Vec<(String, Value)> = Vec::new();
    let mut add = |id: String, value: Value, kind: &str| {
        if settings.iter().any(|(known, _)| *known == id) {
            return;
        }
        let json = object(vec![
            ("value", value),
            ("transport", s("postMessage")),
            ("dirty", Value::Bool(env.dirty(&id))),
            ("type", s(kind)),
        ]);
        settings.push((id, json));
    };
    for (id, value) in &shown.changed {
        let kind = id.split('[').next().unwrap_or_default();
        add(id.clone(), value.clone(), kind);
    }
    for (location, _) in &shown.registered {
        let id = format!("nav_menu_locations[{location}]");
        add(id, assigned(shown, location), "theme_mod");
    }
    for menu in &shown.menus {
        add(
            format!("nav_menu[{}]", menu.id),
            menu.value.clone(),
            "nav_menu",
        );
        for item in &menu.items {
            let id = format!("nav_menu_item[{}]", item.id);
            add(id, item.value.clone(), "nav_menu_item");
        }
    }
    let created = env.option(CREATED);
    let created = match created {
        Value::Array(_) => created,
        _ => Value::Array(Vec::new()),
    };
    add(CREATED.into(), created, "option");
    settings
}
