// SPDX-License-Identifier: AGPL-3.0-or-later

//! Selective refresh, `WP_Customize_Selective_Refresh`: the partials core
//! and the theme register, what the preview's frame is told of them, and
//! the request that renders some of them again with the unsaved values.
//!
//! Stricter than PHP: nothing renders without the nonce of the user's own
//! preview, nor for another author's changeset, and one request renders a
//! bounded number of partials into a bounded answer.

use std::sync::Arc;

use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use hyscribe_ext::{CustomizeKind, ThemeCall};
use hyscribe_model::hooks::{
    CoreFilter, apply_filters_among_untyped_with, apply_filters_taking_any, do_action,
};
use hyscribe_phpser::{
    Key, Value, hash_equals, json_decode, json_encode, json_encode_localized, wp_array_set,
};
use hyscribe_render::hash_nav_menu_args;
use hyscribe_render::site::Request;
use tokio::runtime::Handle;

use super::{Chrome, MAX_JSON, Overlay, mark, object, string_key, text, validities};
use crate::customize::widgets;
use crate::extensions::Running;
use crate::reads::Reads;
use crate::viewer::Viewer;
use crate::{DocumentTitle, Site};

/// What one request renders: the partials it names, their containers and
/// the bytes they print. A partial past the last answers `false`, for which
/// the frame reloads the page.
const MAX_PARTIALS: usize = 100;
const MAX_RENDERS: usize = 200;
const MAX_OUTPUT: usize = 4 << 20;

/// What a preview's form asks of selective refresh.
#[derive(Debug)]
pub(crate) struct Refresh {
    /// The `partials` field, the JSON of the partials and their containers.
    pub(super) partials: Option<Vec<u8>>,
    /// Whether the nonce is the user's and no other author's changeset is named.
    pub(super) trusted: bool,
}

/// What makes a partial's markup.
#[derive(Clone, Debug, PartialEq)]
enum Render {
    /// A tag of core's: `get_custom_logo()` or `the_custom_header_markup()`.
    Logo,
    Header,
    /// A callback of an extension, by its number.
    Callback(String, u32),
    /// `render_nav_menu_partial()` and `render_widget_partial()`.
    Menu,
    Widget(Vec<u8>),
    Nothing,
}

/// A `WP_Customize_Partial`.
#[derive(Clone, Debug)]
pub(crate) struct Partial {
    id: String,
    pub(super) settings: Vec<String>,
    primary: Value,
    selector: Value,
    kind: String,
    pub(super) capability: Option<String>,
    fallback_refresh: bool,
    container_inclusive: bool,
    render: Render,
}

fn list(items: &[String]) -> Value {
    let items = items.iter().zip(0..);
    Value::Array(items.map(|(item, at)| (Key::Int(at), text(item))).collect())
}

fn lossy(value: &Value) -> String {
    String::from_utf8_lossy(&value.to_php_string()).into_owned()
}

impl Partial {
    /// `new WP_Customize_Partial( $component, $id, $args )`.
    fn new(id: &str, args: &Value, render: Render) -> Partial {
        let set = |name: &str| args.get_str(name).filter(|value| **value != Value::Null);
        let settings = match set("settings") {
            None => vec![id.to_string()],
            Some(Value::Array(ids)) => ids.iter().map(|(_, id)| lossy(id)).collect(),
            Some(one) => vec![lossy(one)],
        };
        let primary = set("primary_setting").filter(|primary| !primary.is_empty());
        let first = || settings.first().map_or(Value::Bool(false), |id| text(id));
        let flag = |name: &str, default| set(name).map_or(default, |on| !on.is_empty());
        Partial {
            id: id.to_string(),
            primary: primary.cloned().unwrap_or_else(first),
            settings,
            selector: set("selector").cloned().unwrap_or(Value::Null),
            kind: set("type").map_or_else(|| "default".into(), lossy),
            capability: set("capability").filter(|name| !name.is_empty()).map(lossy),
            fallback_refresh: flag("fallback_refresh", true),
            container_inclusive: flag("container_inclusive", false),
            render,
        }
    }

    /// `$partial->json()`.
    fn exported(&self) -> Value {
        object(vec![
            ("settings", list(&self.settings)),
            ("primarySetting", self.primary.clone()),
            ("selector", self.selector.clone()),
            ("type", text(&self.kind)),
            ("fallbackRefresh", Value::Bool(self.fallback_refresh)),
            ("containerInclusive", Value::Bool(self.container_inclusive)),
        ])
    }

    /// The partial as its callbacks take it: the object's public properties.
    fn handed(&self) -> Value {
        object(vec![
            ("id", text(&self.id)),
            ("type", text(&self.kind)),
            ("selector", self.selector.clone()),
            ("settings", list(&self.settings)),
            ("primary_setting", self.primary.clone()),
            (
                "capability",
                self.capability.as_deref().map_or(Value::Null, text),
            ),
            ("container_inclusive", Value::Bool(self.container_inclusive)),
            ("fallback_refresh", Value::Bool(self.fallback_refresh)),
        ])
    }

    /// `$partial->render( $context )`: `false` without a callback or where
    /// it does not answer.
    fn render(&self, (site, running): (&Site, &Running), context: &Value) -> Value {
        let handed = self.handed();
        let rendered = match &self.render {
            Render::Logo => {
                let tag = ThemeCall::Get("get_custom_logo".into(), Vec::new());
                running.theme.answer(&tag).ok()
            }
            Render::Header => {
                let tag = ThemeCall::Print("the_custom_header_markup".into(), Vec::new());
                running.theme.answer(&tag).ok()
            }
            Render::Callback(slug, number) => {
                let args = [handed.clone(), context.clone()];
                let hook = "customize_partial_render_callback";
                let answer = running.request.callback(slug, *number, hook, &args);
                // One that answers nothing printed nothing.
                answer.map(|value| match value {
                    Value::Null => text(""),
                    other => other,
                })
            }
            Render::Menu => menu(site, running, context),
            Render::Widget(id) => widget(site, running, (id, context)),
            Render::Nothing => None,
        };
        let mut rendered = rendered.unwrap_or(Value::Bool(false));
        for hook in [
            "customize_partial_render".to_string(),
            format!("customize_partial_render_{}", self.id),
        ] {
            let args = || vec![handed.clone(), context.clone()];
            rendered = apply_filters_taking_any(&hook, rendered, args);
        }
        rendered
    }
}

/// The partials of the preview: core's logo and header, which a theme's own
/// of the same id replaces, then the theme's.
pub(super) fn registered(running: Option<&Running>) -> Vec<Partial> {
    let core = |id: &str, selector: &str, settings: &[&str], render| {
        let settings: Vec<String> = settings.iter().map(|id| (*id).to_string()).collect();
        let args = object(vec![
            ("settings", list(&settings)),
            ("selector", text(selector)),
            ("container_inclusive", Value::Bool(true)),
        ]);
        Partial::new(id, &args, render)
    };
    let header = ["header_video", "external_header_video", "header_image"];
    let mut partials = vec![
        core(
            "custom_logo",
            ".custom-logo-link",
            &["custom_logo"],
            Render::Logo,
        ),
        core(
            "custom_header",
            "#wp-custom-header",
            &header,
            Render::Header,
        ),
    ];
    let added = running.map(|running| running.theme.customize_entries(CustomizeKind::Partial));
    for entry in added.unwrap_or_default() {
        let render = entry.callback("render_callback");
        let render = render.map_or(Render::Nothing, |(slug, number)| {
            Render::Callback(slug.to_string(), number)
        });
        let partial = Partial::new(&entry.id, &entry.args, render);
        match partials.iter_mut().find(|held| held.id == partial.id) {
            Some(held) => *held = partial,
            None => partials.push(partial),
        }
    }
    partials
}

/// Whether each setting of `partial` is one the user may change, which are
/// the ones the frame is shown the values of.
pub(super) fn permitted(partial: &Partial, chrome: &Chrome) -> bool {
    let known = |id: &String| chrome.told.values.iter().any(|(shown, _)| shown == id);
    partial.settings.iter().all(known)
}

/// `export_preview_data()`: the partials the user may refresh.
pub(super) fn exports(chrome: &Chrome) -> String {
    let partials = chrome.partials.iter();
    let partials = partials.map(|partial| {
        (
            Key::from_php_string(partial.id.clone().into_bytes()),
            partial.exported(),
        )
    });
    let l10n = [
        ("shiftClickToEdit", "Shift-click to edit this element."),
        ("clickEditMenu", "Click to edit this menu."),
        ("clickEditWidget", "Click to edit this widget."),
        ("clickEditTitle", "Click to edit the site title."),
        ("clickEditMisc", "Click to edit this element."),
        ("badDocumentWrite", "document.write() is forbidden"),
    ];
    let data = object(vec![
        ("partials", Value::Array(partials.collect())),
        ("renderQueryVar", text("wp_customize_render_partials")),
        (
            "l10n",
            object(l10n.map(|(key, message)| (key, text(message))).to_vec()),
        ),
    ]);
    let json = json_encode_localized(&data).unwrap_or_default();
    format!(
        "<script>\nvar _customizePartialRefreshExports = {};\n//# sourceURL=WP_Customize_Selective_Refresh%3A%3Aexport_preview_data\n</script>\n",
        String::from_utf8_lossy(&json)
    )
}

fn refused(status: StatusCode, code: &str) -> (StatusCode, Value) {
    let data = vec![("success", Value::Bool(false)), ("data", text(code))];
    (status, object(data))
}

/// The answer to a preview's request for partials, `None` for one that asks
/// for its page.
pub(crate) fn answer(
    site: &Arc<Site>,
    page: (&Request, &DocumentTitle),
    viewer: &Arc<Viewer>,
) -> Option<Response> {
    let chrome = site.overlay.get().map(|overlay| &overlay.chrome);
    let (chrome, refresh) = chrome.and_then(|chrome| Some((chrome, chrome.refresh.as_ref()?)))?;
    let answered = tokio::task::block_in_place(|| handle(site, (chrome, refresh), page, viewer));
    let mut response = match answered {
        Ok((status, body)) => {
            let kind = [(header::CONTENT_TYPE, "application/json; charset=UTF-8")];
            (status, kind, json_encode(&body).unwrap_or_default()).into_response()
        }
        Err(failed) => crate::html(crate::database_error(site, &failed)),
    };
    mark(response.headers_mut());
    Some(response)
}

/// `handle_render_partials_request()`.
fn handle(
    site: &Arc<Site>,
    (chrome, refresh): (&Chrome, &Refresh),
    (request, title): (&Request, &DocumentTitle),
    viewer: &Arc<Viewer>,
) -> Result<(StatusCode, Value), hyscribe_db::DbError> {
    if !refresh.trusted {
        let code = "expected_customize_preview";
        return Ok(refused(StatusCode::FORBIDDEN, code));
    }
    let Some(json) = &refresh.partials else {
        return Ok(refused(StatusCode::BAD_REQUEST, "missing_partials"));
    };
    let Some(asked) = asked(json) else {
        return Ok(refused(StatusCode::OK, "malformed_partials"));
    };
    if asked
        .iter()
        .any(|(_, contexts)| contexts.as_array().is_none())
    {
        return Ok(refused(StatusCode::OK, "malformed_container_contexts"));
    }
    let running = site.running.as_ref();
    let begun = running.map_or(Ok(()), |running| {
        open(site, running, (request, title), viewer)
    });
    let partials = Value::Array(asked.clone());
    let may = |partial: &Partial| {
        let capability = partial.capability.as_deref();
        permitted(partial, chrome)
            && capability.is_none_or(|name| viewer.can_now(site, Handle::current(), name, 0))
    };
    let known: Vec<Option<Partial>> = asked
        .iter()
        .map(|(key, _)| {
            let id = string_key(key);
            let held = chrome.partials.iter().find(|partial| partial.id == id);
            held.cloned().or_else(|| dynamic(running, &id).filter(may))
        })
        .collect();
    do_action(
        "customize_render_partials_before",
        &[&Value::Null, &partials],
    );
    let mut contents = Vec::new();
    let mut printed = 0;
    for ((key, contexts), partial) in asked.iter().zip(known) {
        let rendered = match (running, partial) {
            (Some(running), Some(partial)) => {
                let mut render = |context: &Value| {
                    if printed > MAX_OUTPUT {
                        return Value::Bool(false);
                    }
                    let rendered = partial.render((site, running), context);
                    printed += rendered.to_php_string().len();
                    rendered
                };
                let contexts = contexts.as_array().unwrap_or_default();
                let rendered: Vec<Value> = match contexts {
                    [] => vec![render(&Value::Null)],
                    _ => contexts
                        .iter()
                        .map(|(_, context)| render(context))
                        .collect(),
                };
                let rendered = rendered.into_iter().zip(0..);
                Value::Array(rendered.map(|(html, at)| (Key::Int(at), html)).collect())
            }
            _ => Value::Null,
        };
        contents.push((key.clone(), rendered));
    }
    do_action(
        "customize_render_partials_after",
        &[&Value::Null, &partials],
    );
    let mut response = vec![
        ("contents", Value::Array(contents)),
        ("errors", Value::Array(Vec::new())),
        ("setting_validities", validities(chrome)),
    ];
    // `WP_Customize_Manager::export_header_video_settings()`.
    let video = partials.get_str("custom_header").and(running);
    if let Some(running) = video {
        let tag = ThemeCall::Get("get_header_video_settings".into(), Vec::new());
        let settings = running.theme.answer(&tag).ok();
        response.extend(settings.map(|settings| ("custom_header_settings", settings)));
    }
    let menus = site.overlay.get().and_then(|overlay| overlay.page());
    let menus = menus.map_or(Value::Null, super::page::Page::menus);
    // `WP_Customize_Nav_Menus` adds its filter only for who may edit theme options.
    let can_edit = viewer.can_now(site, Handle::current(), "edit_theme_options", 0);
    let response = filter_response(object(response), partials, can_edit.then_some(menus));
    let read = running.map_or(Ok(()), |running| running.theme.finish());
    read.and(begun)?;
    let data = vec![("success", Value::Bool(true)), ("data", response)];
    Ok((StatusCode::OK, object(data)))
}

/// `apply_filters( 'customize_render_partials_response', $response, $this, $partials )`
/// with `export_partial_rendered_nav_menu_instances()`, which core adds at 10
/// on `customize_preview_init`, after extensions' callbacks of 10 exist: so it
/// stands at 11 among core's, before extensions' of 11 and later.
fn filter_response(response: Value, partials: Value, menus: Option<Value>) -> Value {
    let core: Vec<CoreFilter<'_>> = menus
        .map(|menus| -> CoreFilter<'_> {
            (
                11,
                Box::new(move |mut response| {
                    wp_array_set(&mut response, &["nav_menu_instance_args"], menus);
                    response
                }),
            )
        })
        .into_iter()
        .collect();
    let args = || vec![Value::Null, partials];
    apply_filters_among_untyped_with("customize_render_partials_response", response, args, core)
}

/// The partials the JSON names and the containers of each, none for JSON
/// that is no array or asks for more than one request renders.
fn asked(json: &[u8]) -> Option<Vec<(Key, Value)>> {
    let json = Some(json).filter(|json| json.len() <= MAX_JSON)?;
    let Value::Array(asked) = json_decode(json)? else {
        return None;
    };
    let containers = asked.iter().map(|(_, contexts)| contexts.as_array());
    let renders: usize = containers.map(|list| list.map_or(0, <[_]>::len)).sum();
    (asked.len() <= MAX_PARTIALS && renders <= MAX_RENDERS).then_some(asked)
}

/// How many partials a request's JSON is read as asking for, for the fuzz target.
pub fn asked_partials(json: &[u8]) -> usize {
    asked(json).map_or(0, |asked| asked.len())
}

/// `add_dynamic_partials()` for the one `id`: core's of a menu or a widget,
/// or what the filter `customize_dynamic_partial_args` makes of another.
fn dynamic(running: Option<&Running>, id: &str) -> Option<Partial> {
    let core = |kind, settings: Vec<String>| {
        object(vec![
            ("type", text(kind)),
            ("container_inclusive", Value::Bool(true)),
            ("settings", list(&settings)),
            ("capability", text("edit_theme_options")),
        ])
    };
    let (args, render) = if is_menu(id) {
        (core("nav_menu_instance", Vec::new()), Render::Menu)
    } else if let Some(widget) = running.and_then(|running| widget_of(running, id)) {
        let setting = widgets::setting_id(widget);
        (
            core("widget", vec![setting]),
            Render::Widget(widget.as_bytes().to_vec()),
        )
    } else {
        (Value::Bool(false), Render::Nothing)
    };
    let hook = "customize_dynamic_partial_args";
    let args = apply_filters_taking_any(hook, args, || vec![text(id)]);
    let array = matches!(args, Value::Array(_));
    array.then(|| Partial::new(id, &args, render))
}

/// `/^nav_menu_instance\[(?P<hmac>[0-9a-f]{32})\]$/`.
fn is_menu(id: &str) -> bool {
    let hmac = id.strip_prefix("nav_menu_instance[");
    let hmac = hmac.and_then(|rest| rest.strip_suffix(']'));
    let hex = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
    hmac.is_some_and(|hmac| hmac.len() == 32 && hmac.bytes().all(hex))
}

/// The widget of `/^widget\[(?P<widget_id>.+)\]$/`, where the theme
/// refreshes its widgets by themselves.
fn widget_of<'a>(running: &Running, id: &'a str) -> Option<&'a str> {
    let widget = id.strip_prefix("widget[")?.strip_suffix(']')?;
    let supported = running
        .theme
        .current_theme_supports("customize-selective-refresh-widgets");
    (supported && !widget.is_empty()).then_some(widget)
}

/// `render_nav_menu_partial()`: the menu of the arguments the preview signed.
fn menu(site: &Site, running: &Running, context: &Value) -> Option<Value> {
    let mut args = context.as_array()?.to_vec();
    let hmac = Key::String(b"args_hmac".to_vec());
    let at = args.iter().position(|(name, _)| *name == hmac)?;
    let (_, hmac) = args.remove(at);
    args.sort_by_cached_key(|(name, _)| name.to_php_string());
    let reads = Reads::new(site, Handle::current());
    let signed = hash_nav_menu_args(&reads, &args);
    let (signed, hmac) = signed.as_deref().zip(hmac.as_bytes())?;
    if !hash_equals(signed.as_bytes(), hmac) {
        return None;
    }
    let tag = ThemeCall::Print("wp_nav_menu".into(), vec![Value::Array(args)]);
    running.theme.answer(&tag).ok()
}

/// `render_widget_partial()`: the widget `id` in the sidebar of its context.
fn widget(site: &Site, running: &Running, (id, context): (&[u8], &Value)) -> Option<Value> {
    let sidebar = context.get_str("sidebar_id")?.as_bytes()?.to_vec();
    let sidebars = running.theme.registered().1;
    let page = site.overlay.get().and_then(Overlay::page);
    let page = page.filter(|_| sidebars.iter().any(|known| known.id == sidebar))?;
    let number = context.get_str("sidebar_instance_number");
    page.refresh(Some((
        sidebar.clone(),
        id.to_vec(),
        number.map(Value::to_int),
    )));
    let tag = ThemeCall::Print("dynamic_sidebar".into(), vec![Value::String(sidebar)]);
    let printed = running.theme.answer(&tag).ok();
    page.refresh(None);
    printed
}

/// The page the callbacks and tags read, begun as when it renders; the
/// database error its global styles met, if any.
fn open(
    site: &Arc<Site>,
    running: &Running,
    (request, title): (&Request, &DocumentTitle),
    viewer: &Arc<Viewer>,
) -> Result<(), hyscribe_db::DbError> {
    let theme = &running.theme;
    let Some(files) = running.request.templates() else {
        theme.print_as(Some(viewer.clone()));
        theme.begin_blocks((site, request));
        return Ok(());
    };
    let mut reads = Reads::new(site, Handle::current());
    reads.read_as(Some(viewer.clone()));
    let global = crate::classic_global_styles(site, &reads, running);
    theme.view_as(Some(viewer.clone()));
    theme.begin((site, request), files, (title, Some(global)));
    reads.finish()
}

#[cfg(test)]
mod tests;
