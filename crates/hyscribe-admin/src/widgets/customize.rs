// SPDX-License-Identifier: AGPL-3.0-or-later

//! What the Customizer shows of the widgets of a classic theme, as
//! `WP_Customize_Widgets` prints it: the forms of the widgets in each sidebar
//! where the block editor does not edit it, the widgets to add and the data its scripts
//! read, and what the preview's frame is told of them.

use hyscribe_phpser::{encode, json_decode, wp_array_set};
use hyscribe_render::head::json_hex_tag;

use super::*;

#[cfg(test)]
mod tests;

/// `output_widget_control_templates()`, its list of widgets left out.
const TEMPLATES: &str = include_str!("customize/templates.html");
/// The strings of `_wpCustomizeWidgetsSettings` that no site changes.
const L10N: &str = include_str!("customize/l10n.json");
/// Its markup templates.
const TPL: &str = include_str!("customize/tpl.json");

/// The markup around a widget's form: `get_widget_control()`'s arguments.
pub(super) const WRAP: [&str; 4] = [
    "<div class=\"form\">",
    "\t<div class=\"widget-content\">",
    "\t</div><!-- .widget-content -->",
    "</div><!-- .form -->",
];

/// The widgets as the Customizer shows them.
#[derive(Clone, Debug, PartialEq)]
pub struct Customized {
    /// `_wpCustomizeWidgetsSettings`, as JSON.
    pub settings: String,
    /// The markup of the widgets to add.
    pub templates: String,
    /// The instances of the widgets registered: class, number and value.
    pub instances: Vec<(String, i64, Value)>,
    /// The IDs of the widgets registered.
    pub registered: Vec<Vec<u8>>,
    /// `$sidebars_widgets`: each sidebar's widgets.
    pub lists: Vec<(Key, Value)>,
    /// The theme's sidebars.
    pub sidebars: Vec<Shelf>,
    /// `wp_use_widgets_block_editor()`: each sidebar is one block editor.
    pub blocks: bool,
}

/// A sidebar with the widgets whose forms it shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Shelf {
    /// `id`.
    pub id: String,
    /// `name`.
    pub name: String,
    /// `description`.
    pub description: String,
    /// How many widgets it lists.
    pub count: usize,
    /// The registered ones.
    pub forms: Vec<Form>,
}

/// `WP_Widget_Form_Customize_Control` of one widget.
#[derive(Clone, Debug, PartialEq)]
pub struct Form {
    /// The widget's ID.
    pub id: String,
    /// Its class.
    pub base: String,
    /// The number in the ID.
    pub number: i64,
    /// Its class's name.
    pub name: String,
    /// Its place in the sidebar.
    pub priority: i64,
    /// The width and height of its form.
    pub size: (i64, i64),
    /// `widget_control`.
    pub control: String,
    /// `widget_content`.
    pub content: String,
}

/// The form of a widget of the class `base` as the Customizer shows it: the
/// Navigation Menu widget leads to the menus panel there.
pub fn form_in_customizer(
    site: &dyn WidgetsSite,
    base: &str,
    instance: &Value,
    form: String,
) -> String {
    if base != "nav_menu" {
        return form;
    }
    let screen = crate::admin_bar::BarSite::admin_url(site, "nav-menus.php");
    let screen = format!("href=\"{}\"", esc_attr(screen.as_bytes()));
    let panel = "href=\"javascript: wp.customize.panel( &quot;nav_menus&quot; ).focus();\"";
    let chosen = field(instance, "nav_menu").is_some_and(|menu| !menu.is_empty());
    let hidden = if chosen { "" } else { "display: none;" };
    let end = "\t\t\t\t\t</div>";
    let edit = format!(
        "\t\t\t\t\t\t\t<p class=\"edit-selected-nav-menu\" style=\"{hidden}\">\n\t\t\t\t\t<button type=\"button\" class=\"button\">Edit Menu</button>\n\t\t\t\t</p>\n{end}"
    );
    form.replace(&screen, panel).replace(end, &edit)
}

/// The option `name` with the values `posted` for its entries: an entry
/// without a valid one is previewed as none where nothing is stored.
fn previewed(
    site: &dyn WidgetsSite,
    name: &str,
    posted: &[(String, Option<Value>)],
) -> Option<Vec<u8>> {
    let stored = site.option(name);
    let entries = posted.iter().filter_map(|(id, value)| {
        let key = id.strip_prefix(name)?.strip_prefix('[')?;
        Some((key.strip_suffix(']')?, value))
    });
    let entries: Vec<(&str, &Option<Value>)> = entries.collect();
    if entries.is_empty() {
        return stored;
    }
    let mut value = match stored.as_deref().map(maybe_unserialize) {
        Some(Maybe::Value(value @ Value::Array(_))) => value,
        _ => Value::Array(Vec::new()),
    };
    for (key, new) in entries {
        let new = match new {
            Some(new) => new.clone(),
            None if value.get_str(key).is_some() => continue,
            None => Value::Array(Vec::new()),
        };
        wp_array_set(&mut value, &[key], new);
    }
    Some(encode(&value))
}

/// A widget's ID and its setting's.
pub type PlacedWidget = (Vec<u8>, String);

/// What the preview's frame is told of the widgets registered.
#[derive(Clone, Debug, PartialEq)]
pub struct Registered {
    /// `registeredSidebars`.
    pub sidebars: Value,
    /// `registeredWidgets`.
    pub widgets: Value,
    /// `selectiveRefreshableWidgets`.
    pub refreshed: Value,
    /// The registered widgets each sidebar lists, by the sidebar's ID.
    pub placed: Vec<(String, Vec<PlacedWidget>)>,
}

/// The widgets a page of `site` previews, `None` where its theme has none.
pub fn registered(site: &dyn WidgetsSite) -> Option<Registered> {
    if !site.supports("widgets") {
        return None;
    }
    let option = |name: &str| site.option(name);
    let registered = registered_widgets(&option)?;
    let stored = sidebars_widgets(option("sidebars_widgets"))?;
    let areas = site.sidebars();
    let placed = areas.iter().map(|sidebar| {
        let shown = area(sidebar.clone());
        let ids = listed(list(&stored, &shown.id)).into_iter();
        let known = ids.filter_map(|(_, id)| {
            let widget = registered.iter().find(|widget| widget.id == id)?;
            let setting = format!("widget_{}[{}]", widget.base, setting_number(widget));
            Some((id, setting))
        });
        (text(&sidebar.id), known.collect())
    });
    let placed = placed.collect();
    Some(Registered {
        sidebars: registered_sidebars(&areas),
        widgets: registered_json(&registered),
        refreshed: refreshed(site, &registered),
        placed,
    })
}

/// `get_selective_refreshable_widgets()`: every core class, where the theme
/// supports it, and no extension's, which registers without the option.
fn refreshed(site: &dyn WidgetsSite, widgets: &[RegisteredWidget]) -> Value {
    if !site.supports("customize-selective-refresh-widgets") {
        return Value::Array(Vec::new());
    }
    let mut bases: Vec<&str> = widgets.iter().map(|widget| widget.base.as_str()).collect();
    bases.dedup();
    let core = |base: &str| core_widgets().any(|known| known == base);
    let bases = bases
        .into_iter()
        .map(|base| (base, Value::Bool(core(base))));
    crate::page::object(bases.collect())
}

fn registered_sidebars(areas: &[Sidebar]) -> Value {
    items(
        areas
            .iter()
            .map(|sidebar| Value::Array(sidebar.args.clone())),
    )
}

fn registered_json(widgets: &[RegisteredWidget]) -> Value {
    let widgets = widgets.iter().map(|widget| {
        let id = Key::String(widget.id.clone());
        (id, Value::Array(registration(widget)))
    });
    Value::Array(widgets.collect())
}

/// The widgets of `site` with the values `posted` for their settings, on the
/// screen at `uri`; `None` where the theme has no classic widgets, or for a
/// form that is not ported.
pub fn customized(
    site: &dyn WidgetsSite,
    posted: &[(String, Option<Value>)],
    (uri, rich): (&str, bool),
) -> Option<Customized> {
    if !site.supports("widgets") {
        return None;
    }
    let blocks = block_editor(site);
    let option = |name: &str| previewed(site, name, posted);
    let registered = registered_widgets(&option)?;
    let stored = sidebars_widgets(option("sidebars_widgets"))?;
    let widgets = Widgets {
        registered,
        areas: Vec::new(),
        retrieved: stored.clone(),
        stored,
    };
    let controls = Controls {
        site,
        widgets: &widgets,
        uri,
        forms: Forms::of(site, rich),
        wrap: WRAP,
    };
    let mut counter = 0;
    let available = controls.available(&mut counter);
    let areas = site.sidebars();
    let mut sidebars: Vec<Shelf> = Vec::new();
    let mut placed = Vec::new();
    for (at, sidebar) in areas.iter().enumerate() {
        let shown = area(sidebar.clone());
        let listed_ids = list(&widgets.stored, &shown.id);
        let forms = listed(listed_ids).into_iter().filter(|_| !blocks);
        for (priority, (_, id)) in (0..).zip(forms) {
            if let Some(widget) = widgets.widget(&id) {
                placed.push((priority, at, widget));
            }
        }
        sidebars.push(Shelf {
            id: text(&sidebar.id),
            name: text(&shown.name),
            description: match blocks {
                true => String::new(),
                false => text(&shown.description),
            },
            count: listed(listed_ids).len(),
            forms: Vec::new(),
        });
    }
    // The controls are printed by priority, which numbers their markup.
    placed.sort_by_key(|(priority, at, _)| (*priority, *at));
    for (priority, at, widget) in placed {
        let markup = controls.control(widget, &Shown::Customized, &mut counter)?;
        let (before, rest) = markup.split_once(WRAP[1]).unwrap_or_default();
        let (content, after) = rest.rsplit_once(WRAP[2]).unwrap_or_default();
        let form = Form {
            id: text(&widget.id),
            base: widget.base.clone(),
            number: setting_number(widget),
            name: Kind::of(&widget.base).map_or_else(String::new, |kind| kind.name),
            priority,
            size: size_of(&widget.base),
            control: [before, WRAP[1], WRAP[2].trim_start(), after].concat(),
            content: content.trim().to_string(),
        };
        let shelf = sidebars.get_mut(at).into_iter();
        shelf.for_each(|shelf| shelf.forms.push(form.clone()));
    }
    let templates = available.iter().map(|(widget, control)| {
        let id = text(&esc_attr(&widget.id).into_bytes());
        format!("\t\t\t\t<div id=\"widget-tpl-{id}\" data-widget-id=\"{id}\" class=\"widget-tpl {id}\" tabindex=\"0\">\n\t\t\t\t\t{control}\t\t\t\t</div>\n\t\t\t")
    });
    let templates = TEMPLATES.replace("%widgets%", &templates.collect::<String>());
    let shown = available.iter().map(|(widget, _)| {
        let next = controls.next_number(&widget.base);
        available_widget(widget, Value::String(next.into()).to_int())
    });
    let empty = Value::Array(Vec::new());
    let settings = crate::page::object(vec![
        ("registeredSidebars", registered_sidebars(&areas)),
        ("registeredWidgets", registered_json(&widgets.registered)),
        ("availableWidgets", items(shown)),
        ("l10n", l10n(areas.len())),
        ("tpl", json_decode(TPL.as_bytes()).unwrap_or_default()),
        (
            "selectiveRefreshableWidgets",
            refreshed(site, &widgets.registered),
        ),
    ]);
    let instances = widgets.registered.iter().map(|widget| {
        let instance = widget.instance.clone().unwrap_or(empty.clone());
        (widget.base.clone(), setting_number(widget), instance)
    });
    Some(Customized {
        settings: text(&json_hex_tag(&settings)),
        templates,
        instances: instances.collect(),
        registered: widgets.registered.iter().map(|w| w.id.clone()).collect(),
        lists: widgets.stored.clone(),
        sidebars,
        blocks,
    })
}

/// The number `parse_widget_id()` reads in the ID of `widget`.
fn setting_number(widget: &RegisteredWidget) -> i64 {
    Value::String(widget.number.clone()).to_int()
}

fn size_of(base: &str) -> (i64, i64) {
    let (width, height) = Kind::of(base).map(|kind| kind.size).unwrap_or_default();
    let int = |text: &str| Value::String(text.into()).to_int();
    (int(width), int(height))
}

fn items(values: impl Iterator<Item = Value>) -> Value {
    Value::Array((0..).map(Key::Int).zip(values).collect())
}

/// `$wp_registered_widgets[ $id ]` without its callback.
fn registration(widget: &RegisteredWidget) -> Vec<(Key, Value)> {
    let word = |text: &str| Value::String(text.as_bytes().to_vec());
    let base = widget.base.as_str();
    let kind = Kind::of(base);
    let (name, description) = kind
        .map(|kind| (kind.name, kind.description))
        .unwrap_or_default();
    let number = Value::String(instance_number(widget).into_bytes()).to_int();
    let params = crate::page::object(vec![("number", Value::Int(number))]);
    let mut fields = vec![
        ("name", word(&name)),
        ("id", Value::String(widget.id.clone())),
        ("params", items(std::iter::once(params))),
    ];
    let own = hooks::widget_type(base).filter(|_| core_widgets().all(|core| core != base));
    if let Some(own) = own {
        fields.extend([
            ("classname", word(&own.class_name)),
            ("customize_selective_refresh", Value::Bool(false)),
            ("description", word(&own.description)),
        ]);
    } else {
        let class = match base {
            "archives" => "archive",
            "recent-posts" => "recent_entries",
            "recent-comments" => "recent_comments",
            base => base,
        };
        fields.extend([
            ("classname", word(&format!("widget_{class}"))),
            ("customize_selective_refresh", Value::Bool(true)),
            ("description", word(&description)),
            ("show_instance_in_rest", Value::Bool(true)),
        ]);
    }
    if let Some(media) = base.strip_prefix("media_") {
        let media = if media == "gallery" { "image" } else { media };
        fields.push(("mime_type", word(media)));
    }
    let fields = fields.into_iter();
    fields
        .map(|(name, value)| (Key::String(name.as_bytes().to_vec()), value))
        .collect()
}

/// The widget's entry in `availableWidgets`, numbered `next` when added.
fn available_widget(widget: &RegisteredWidget, next: i64) -> Value {
    let word = |text: &str| Value::String(text.as_bytes().to_vec());
    let (width, height) = size_of(&widget.base);
    let mut fields = registration(widget);
    let model = [
        ("temp_id", word(&format!("{}-__i__", widget.base))),
        ("is_multi", Value::Bool(true)),
        ("multi_number", Value::Int(next)),
        ("is_disabled", Value::Bool(false)),
        ("id_base", word(&widget.base)),
        ("transport", word("refresh")),
        ("width", Value::Int(width)),
        ("height", Value::Int(height)),
        ("is_wide", Value::Bool(false)),
    ];
    fields.extend(model.map(|(name, value)| (Key::String(name.as_bytes().to_vec()), value)));
    Value::Array(fields)
}

/// The strings for a theme of `sidebars` sidebars.
fn l10n(sidebars: usize) -> Value {
    let word = |text: String| Value::String(text.into_bytes());
    let some = (1..sidebars.max(2)).map(|others| {
        let text = match others {
            1 => "Your theme has 1 other widget area, but this particular page does not display it.".to_string(),
            n => format!("Your theme has {n} other widget areas, but this particular page does not display them."),
        };
        (Key::Int(others.cast_signed() as i64), word(text))
    });
    let none = match sidebars {
        1 => "Your theme has 1 widget area, but this particular page does not display it."
            .to_string(),
        n => format!(
            "Your theme has {n} widget areas, but this particular page does not display them."
        ),
    };
    let mut strings = json_decode(L10N.as_bytes()).unwrap_or_default();
    wp_array_set(
        &mut strings,
        &["someAreasShown"],
        Value::Array(some.collect()),
    );
    wp_array_set(&mut strings, &["noAreasShown"], word(none));
    strings
}
