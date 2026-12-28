// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Widgets panel of the pane (ADR 0037): a section for each sidebar of a
//! classic theme, the controls of its widgets and the settings they change,
//! as `WP_Customize_Widgets::customize_register()` adds them before core's.

use hyscribe_admin::widgets::{Customized, Form, Shelf};
use hyscribe_kses::esc_attr;
use hyscribe_phpser::Value;

use super::env::Env;
use super::model::{int, object, s};
use super::own::{Item, Placed};
use super::preview::Posted;
use crate::customize::widgets::{Widget, is_core, js_instance};

const DESCRIPTION: &str = "Widgets are independent sections of content that can be placed into widgetized areas provided by your theme (commonly called sidebars).";

/// What the panel adds to the pane.
#[derive(Default)]
pub(super) struct Panel {
    pub(super) panels: Vec<Item>,
    pub(super) sections: Vec<Placed>,
    pub(super) controls: Vec<Item>,
    pub(super) settings: Vec<(String, Value)>,
}

/// The panel of `shown`, with the settings `posted` holds first.
pub(super) fn panel(env: &dyn Env, shown: &Customized, posted: &Posted) -> Panel {
    let mut panel = Panel {
        settings: settings(env, shown, posted),
        ..Panel::default()
    };
    panel.panels.push(Item {
        priority: 110,
        instance: 1,
        id: "widgets".into(),
        json: object(vec![
            ("id", s("widgets")),
            ("description", s(DESCRIPTION)),
            ("priority", int(110)),
            ("type", s("widgets")),
            ("title", s("Widgets")),
            ("content", s("")),
            ("active", Value::Bool(true)),
            ("instanceNumber", int(1)),
            ("autoExpandSoleSection", Value::Bool(true)),
        ]),
    });
    let mut controls = 0;
    for (at, shelf) in (0..).zip(&shown.sidebars) {
        let instance = at + 1;
        let section = format!("sidebar-widgets-{}", shelf.id);
        panel.sections.push(Placed {
            panel: "widgets".into(),
            item: Item {
                priority: at,
                instance,
                json: section_json(&section, shelf, (at, instance)),
                id: section.clone(),
            },
        });
        controls += 1;
        panel.controls.push(match shown.blocks {
            true => editor(&section, shelf, controls),
            false => area(&section, shelf, controls),
        });
        for form in &shelf.forms {
            controls += 1;
            panel.controls.push(widget(&section, shelf, form, controls));
        }
    }
    panel
}

/// Each setting's id and what the pane holds of it: the posted ones, each
/// registered widget's, then the inactive widgets' and each sidebar's.
fn settings(env: &dyn Env, shown: &Customized, posted: &Posted) -> Vec<(String, Value)> {
    let mut ids: Vec<String> = posted.iter().map(|(id, _)| id.clone()).collect();
    let instances = shown.instances.iter();
    let registered = instances.map(|(base, number, _)| format!("widget_{base}[{number}]"));
    let sidebars = shown.sidebars.iter().map(|shelf| shelf.id.as_str());
    let sidebars = std::iter::once("wp_inactive_widgets").chain(sidebars);
    let sidebars = sidebars.map(|id| format!("sidebars_widgets[{id}]"));
    for id in registered.chain(sidebars) {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    let refreshes = env.supports(&["customize-selective-refresh-widgets"]);
    let setting = |id: String| {
        let instance = shown.instances.iter().find(|(base, number, _)| {
            id.strip_prefix("widget_") == Some(&format!("{base}[{number}]"))
        });
        // Every core class can be refreshed by itself, and so can a sidebar.
        let alone = instance.is_none_or(|(base, _, _)| is_core(base));
        let transport = match refreshes && alone {
            true => "postMessage",
            false => "refresh",
        };
        let value = match instance {
            Some((base, _, value)) => js_instance(env, base, value.clone()),
            None => {
                let listed = shown.lists.iter().find(|(sidebar, _)| {
                    let sidebar = String::from_utf8_lossy(&sidebar.to_php_string()).into_owned();
                    id == format!("sidebars_widgets[{sidebar}]")
                });
                let listed = listed.map(|(_, ids)| ids.clone());
                Widget::Sidebar.for_js(env, &shown.registered, listed.unwrap_or_default())
            }
        };
        let json = object(vec![
            ("value", value),
            ("transport", s(transport)),
            (
                "dirty",
                Value::Bool(posted.iter().any(|(known, _)| *known == id)),
            ),
            ("type", s("option")),
        ]);
        (id, json)
    };
    ids.into_iter().map(setting).collect()
}

fn section_json(id: &str, shelf: &Shelf, (priority, instance): (i64, i64)) -> Value {
    object(vec![
        ("id", s(id)),
        ("description", s(&shelf.description)),
        ("priority", int(priority)),
        ("panel", s("widgets")),
        ("type", s("sidebar")),
        ("description_hidden", Value::Bool(false)),
        ("title", s(&super::own::decoded(&shelf.name))),
        ("content", s("")),
        // The preview tells which sidebars its page shows.
        ("active", Value::Bool(false)),
        ("instanceNumber", int(instance)),
        ("customizeAction", s("Customizing &#9656; Widgets")),
        ("sidebarId", s(&shelf.id)),
    ])
}

/// A control over the setting `id`, `inside` its element, with what its
/// class exports.
pub(super) fn control(
    (id, kind, section): (&str, &str, &str),
    (priority, instance): (i64, i64),
    (label, active, inside): (&str, bool, &str),
    exported: Vec<(&str, Value)>,
) -> Item {
    let element = id.replace('[', "-").replace(']', "");
    let content = format!(
        "<li id=\"customize-control-{}\" class=\"customize-control customize-control-{kind}\">{inside}</li>",
        esc_attr(element.as_bytes()),
    );
    let mut entries = vec![
        ("settings", object(vec![("default", s(id))])),
        ("type", s(kind)),
        ("priority", int(priority)),
        ("active", Value::Bool(active)),
        ("section", s(section)),
        ("content", s(&content)),
        ("label", s(label)),
        ("description", s("")),
        ("instanceNumber", int(instance)),
    ];
    entries.extend(exported);
    Item {
        priority,
        instance,
        id: id.to_string(),
        json: object(entries),
    }
}

/// `WP_Sidebar_Block_Editor_Control`: the place of a sidebar's block editor.
fn editor(section: &str, shelf: &Shelf, instance: i64) -> Item {
    control(
        (
            &format!("sidebars_widgets[{}]", shelf.id),
            "sidebar_block_editor",
            section,
        ),
        (10, instance),
        (&shelf.name, true, ""),
        Vec::new(),
    )
}

/// `WP_Widget_Area_Customize_Control`: the buttons after a sidebar's widgets.
fn area(section: &str, shelf: &Shelf, instance: i64) -> Item {
    let id = format!("sidebars_widgets[{}]", shelf.id);
    let describes = format!(
        "reorder-widgets-desc-{}",
        id.replace('[', "-").replace(']', "")
    );
    let describes = esc_attr(describes.as_bytes());
    let buttons = format!(
        "\t\t<div class=\"customize-control-widgets-buttons\">\n\t\t\t<button type=\"button\" class=\"button-link reorder-toggle\" aria-label=\"Reorder widgets\" aria-describedby=\"{describes}\">\n\t\t\t\t<span class=\"reorder\">Reorder</span>\n\t\t\t\t<span class=\"reorder-done\">Done</span>\n\t\t\t</button>\n\t\t\t<button type=\"button\" class=\"button add-new-widget\" aria-expanded=\"false\" aria-controls=\"available-widgets\">\n\t\t\t\tAdd a Widget\t\t\t</button>\n\t\t</div>\n\t\t<p class=\"screen-reader-text\" id=\"{describes}\">\n\t\t\tWhen in reorder mode, additional controls to reorder widgets will be available in the widgets list above.\t\t</p>\n\t\t"
    );
    control(
        (&id, "sidebar_widgets", section),
        (shelf.count.cast_signed() as i64, instance),
        ("", true, &buttons),
        vec![("sidebar_id", s(&shelf.id))],
    )
}

/// `WP_Widget_Form_Customize_Control`: a widget's form.
fn widget(section: &str, shelf: &Shelf, form: &Form, instance: i64) -> Item {
    let id = format!("widget_{}[{}]", form.base, form.number);
    let (width, height) = form.size;
    control(
        (&id, "widget_form", section),
        (form.priority, instance),
        (&form.name, false, ""),
        vec![
            ("widget_id", s(&form.id)),
            ("widget_id_base", s(&form.base)),
            ("sidebar_id", s(&shelf.id)),
            ("width", int(width)),
            ("height", int(height)),
            ("is_wide", Value::Bool(false)),
            ("widget_control", s(&form.control)),
            ("widget_content", s(&form.content)),
        ],
    )
}
