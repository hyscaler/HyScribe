// SPDX-License-Identifier: AGPL-3.0-or-later

//! `WP_REST_Sidebars_Controller`, `WP_REST_Widgets_Controller` and
//! `WP_REST_Widget_Types_Controller`: the sidebars the active theme
//! registered and the inactive one, their widgets and the widget types.
//! Reading the sidebars or widgets runs `retrieve_widgets()`, which stores
//! what the theme changed; a site that stores nothing, or whose widget
//! settings `WP_Widget::get_settings()` would store, is answered 501 on
//! those routes to a user who passes the permission check; one who does not
//! gets PHP's 401 or 403, without PHP's store. A HEAD request is answered as a GET,
//! whose body is not sent.

use std::sync::OnceLock;

use hyscribe_model::hooks;
use hyscribe_phpser::{Key, Value, add_query_arg, base64_encode, encode, json_decode};
use hyscribe_render::classic::Sidebar;
use hyscribe_render::formatting::html_entity_decode_quotes;
use hyscribe_render::kses::wp_kses_data;
use hyscribe_render::rest::Rendering;
use hyscribe_render::{RegisteredWidget as Registered, core_widgets};

use crate::fields::{
    Properties, fields_for_response, filter_by_context, is_field_included, links_wanted,
};
use crate::posts::render_request;
use crate::request::{Params, force_arg, typed};
use crate::response::{Response, RestError, list, object, text};
use crate::types::context_arg;
use crate::{Context, Endpoint, self_link, unserialized};

pub(crate) mod update;
pub(crate) mod write;

const SIDEBARS: &str = "/wp/v2/sidebars";
const SIDEBAR: &str = "/wp/v2/sidebars/(?P<id>[\\w-]+)";
const WIDGETS: &str = "/wp/v2/widgets";
const WIDGET: &str = "/wp/v2/widgets/(?P<id>[\\w\\-]+)";
const TYPES: &str = "/wp/v2/widget-types";
const TYPE: &str = "/wp/v2/widget-types/(?P<id>[a-zA-Z0-9_-]+)";

const ENCODE: &str = "/wp/v2/widget-types/(?P<id>[a-zA-Z0-9_-]+)/encode";

const RENDER: &str = "/wp/v2/widget-types/(?P<id>[a-zA-Z0-9_-]+)/render";

/// The most bytes a widget's preview may hold, which PHP bounds with its memory.
const MOST_PREVIEW: usize = 8 << 20;

/// The inactive sidebar, which no theme registers.
const INACTIVE: &str = "wp_inactive_widgets";

const SIDEBAR_PROPERTIES: &Properties = &[
    ("id", &["embed", "view", "edit"]),
    ("name", &["embed", "view", "edit"]),
    ("description", &["embed", "view", "edit"]),
    ("class", &["embed", "view", "edit"]),
    ("before_widget", &["embed", "view", "edit"]),
    ("after_widget", &["embed", "view", "edit"]),
    ("before_title", &["embed", "view", "edit"]),
    ("after_title", &["embed", "view", "edit"]),
    ("status", &["embed", "view", "edit"]),
    ("widgets", &["embed", "view", "edit"]),
];

const WIDGET_PROPERTIES: &Properties = &[
    ("id", &["view", "edit", "embed"]),
    ("id_base", &["view", "edit", "embed"]),
    ("sidebar", &["view", "edit", "embed"]),
    ("rendered", &["view", "edit", "embed"]),
    ("rendered_form", &["edit"]),
    ("instance", &["edit"]),
    ("form_data", &[]),
];

const TYPE_PROPERTIES: &Properties = &[
    ("id", &["embed", "view", "edit"]),
    ("name", &["embed", "view", "edit"]),
    ("description", &["view", "edit", "embed"]),
    ("is_multi", &["view", "edit", "embed"]),
    ("classname", &["embed", "view", "edit"]),
];

pub(crate) fn endpoints(regex: &str) -> Option<Vec<Endpoint>> {
    let read = |args, callback| Endpoint {
        args,
        permission: can_manage,
        callback: Some(callback),
    };
    // Planned by the `write` module.
    let write = |args| Endpoint {
        args,
        permission: can_manage,
        callback: None,
    };
    let id = || typed("id", r#"{"type":"string"}"#);
    match regex {
        SIDEBARS => Some(vec![Endpoint {
            permission: can_read,
            ..read(vec![context_arg()], sidebars)
        }]),
        SIDEBAR => {
            let widgets = typed(
                "widgets",
                r#"{"type":"array","items":{"type":["object","string"]}}"#,
            );
            Some(vec![
                Endpoint {
                    permission: can_read_sidebar,
                    ..read(vec![id(), context_arg()], sidebar)
                },
                write(vec![widgets]),
            ])
        }
        WIDGETS => {
            let sidebar = typed("sidebar", r#"{"type":"string"}"#);
            Some(vec![
                Endpoint {
                    permission: can_read_widgets,
                    ..read(vec![context_arg(), sidebar], widgets)
                },
                write(write::args(true)),
            ])
        }
        WIDGET => Some(vec![
            Endpoint {
                permission: can_read_widget,
                ..read(vec![context_arg()], widget)
            },
            write(write::args(false)),
            write(vec![force_arg()]),
        ]),
        TYPES => Some(vec![read(vec![context_arg()], widget_types)]),
        TYPE => Some(vec![Endpoint {
            args: vec![id(), context_arg()],
            permission: type_permission,
            callback: Some(widget_type),
        }]),
        ENCODE => Some(vec![Endpoint {
            permission: type_permission,
            ..write(write::encode_args())
        }]),
        RENDER => Some(vec![Endpoint {
            args: vec![
                typed("id", r#"{"type":"string","required":true}"#),
                typed("instance", r#"{"type":"object"}"#),
            ],
            permission: type_permission,
            callback: Some(render),
        }]),
        _ => None,
    }
}

/// `render()`: the page the block widgets editor shows a widget in.
fn render(context: &Context, params: &Params) -> Result<Response, RestError> {
    let request = render_request(context);
    let widget = (&params.text("id")[..], params.get("instance"));
    let preview = context.site.widget_preview(&request, widget);
    previewed(preview.ok_or_else(RestError::not_ported)?)
}

/// The answer that carries `preview`, refused past [`MOST_PREVIEW`].
fn previewed(preview: Vec<u8>) -> Result<Response, RestError> {
    if preview.len() > MOST_PREVIEW {
        let message = "The widget's preview is too large.";
        return Err(RestError::status("rest_widget_preview_large", message, 500));
    }
    Ok(Response::new(object([("preview", text(preview))]), 200))
}

/// `do_permissions_check()` and `permissions_check()`.
fn can_manage(context: &Context, _: &Params) -> Result<(), RestError> {
    if context.can("edit_theme_options") {
        return Ok(());
    }
    let message = "Sorry, you are not allowed to manage widgets on this site.";
    Err(context.forbidden("rest_cannot_manage_widgets", message))
}

/// `check_read_permission()`: a sidebar registered with `show_in_rest`.
fn shown(sidebar: &Sidebar) -> bool {
    let key = Key::String(b"show_in_rest".to_vec());
    let arg = sidebar.args.iter().find(|(name, _)| *name == key);
    arg.is_some_and(|(_, shown)| !shown.is_empty())
}

/// The theme's sidebar `id`.
fn of_theme(context: &Context, id: &[u8]) -> Option<Sidebar> {
    let sidebars = context.site.sidebars().into_iter();
    let mut sidebars = sidebars.filter(|sidebar| sidebar.id == id);
    sidebars.next()
}

/// `context=edit` on the widgets' routes exposes each widget's form and raw
/// instance, so it needs `edit_theme_options` even for a sidebar shown in REST
/// (a deliberate difference from PHP; `docs/COMPATIBILITY.md`).
fn cannot_edit_context(context: &Context) -> RestError {
    let message = "Sorry, you are not allowed to edit widgets.";
    context.forbidden("rest_forbidden_context", message)
}

/// `get_items_permissions_check()`: anyone reads the sidebars shown in REST,
/// all of which `retrieve_widgets()` lists.
fn can_read(context: &Context, params: &Params) -> Result<(), RestError> {
    match context.site.sidebars().iter().any(shown) {
        true => Ok(()),
        false => can_manage(context, params),
    }
}

/// `get_items_permissions_check()` of the widgets.
fn can_read_widgets(context: &Context, params: &Params) -> Result<(), RestError> {
    can_read(context, params)?;
    if params.context() == b"edit" && !context.can("edit_theme_options") {
        return Err(cannot_edit_context(context));
    }
    Ok(())
}

/// `get_item_permissions_check()` of a sidebar.
fn can_read_sidebar(context: &Context, params: &Params) -> Result<(), RestError> {
    match of_theme(context, &params.text("id")).is_some_and(|sidebar| shown(&sidebar)) {
        true => Ok(()),
        false => can_manage(context, params),
    }
}

/// `get_item_permissions_check()` of a widget: one in a sidebar shown,
/// with `context=edit` needing `edit_theme_options`.
fn can_read_widget(context: &Context, params: &Params) -> Result<(), RestError> {
    if context.can("edit_theme_options") || can_read(context, params).is_err() {
        return can_manage(context, params);
    }
    let sidebar = sidebar_of(&sidebars_widgets(context), &params.text("id"));
    let sidebar = sidebar.and_then(|sidebar| of_theme(context, &sidebar));
    if sidebar.is_some_and(|sidebar| shown(&sidebar)) {
        if params.context() == b"edit" {
            return Err(cannot_edit_context(context));
        }
        return Ok(());
    }
    can_manage(context, params)
}

/// Whether a request to the route `regex` needs widgets that PHP would
/// store and this site does not: the sidebars' and widgets' permission
/// checks all run `retrieve_widgets()`, for the `Allow` header too. Dispatch
/// answers a refusal before this, without PHP's store, and only a request
/// that passes is answered 501 by it. Only one who may read widgets is,
/// as a request that cannot is answered the same whatever the stored form.
pub(crate) fn would_write(context: &Context, regex: &str) -> bool {
    [SIDEBARS, SIDEBAR, WIDGETS, WIDGET].contains(&regex)
        && can_read(context, &Params::default()).is_ok()
        && retrieved(context).is_none()
}

/// `$wp_registered_widgets`, from the site's options.
fn registered(context: &Context) -> Option<Vec<Registered>> {
    hyscribe_render::registered_widgets(&|name| context.option(name))
}

/// The sidebars' widgets `retrieve_widgets()` leaves, as
/// `wp_get_sidebars_widgets()` then reads them: `None` where it would store
/// them and the site does not.
fn retrieved(context: &Context) -> Option<Vec<(Key, Value)>> {
    let registered = registered(context)?;
    let kept = context.site.sidebars().is_empty().then_some(registered);
    let kept = kept.and_then(|registered| kept_inactive(context, &registered));
    kept.or_else(|| context.site.retrieve_widgets())
}

/// The sidebars' widgets of a theme without sidebars that
/// `retrieve_widgets()` leaves as they are: it maps every sidebar's
/// registered widgets to the inactive one and adds the widgets numbered
/// from 2 that no sidebar lists, so it stores nothing only where they are
/// stored that way already.
fn kept_inactive(context: &Context, registered: &[Registered]) -> Option<Vec<(Key, Value)>> {
    let stylesheet = context.option("stylesheet").unwrap_or_default();
    let mods = format!("theme_mods_{}", String::from_utf8_lossy(&stylesheet));
    let old = crate::navigation::option_entry(context, &mods, "sidebars_widgets");
    if old.is_some_and(|old| matches!(old, Value::Array(_))) {
        return None;
    }
    let stored = context
        .option("sidebars_widgets")
        .map_or(Value::Array(Vec::new()), |stored| unserialized(&stored));
    let Value::Array(sidebars) = &stored else {
        return stored.is_empty().then(Vec::new);
    };
    let version = Key::String(b"array_version".to_vec());
    let listed: Vec<&(Key, Value)> = sidebars.iter().filter(|(key, _)| *key != version).collect();
    let [(sidebar, ids)] = listed.as_slice() else {
        return listed.is_empty().then(Vec::new);
    };
    let ids = ids.as_array().unwrap_or_default();
    let id_of = |widget: &Registered| Value::String(widget.id.clone());
    let all_registered = ids
        .iter()
        .all(|(_, id)| registered.iter().any(|w| id_of(w) == *id));
    let lost = registered.iter().any(|widget| {
        let numbered = Value::String(widget.number.clone()).to_int() >= 2;
        numbered && !ids.iter().any(|(_, id)| *id == id_of(widget))
    });
    let retrieved = vec![(
        sidebar.clone(),
        list(ids.iter().map(|(_, id)| id.clone()).collect()),
    )];
    let mut written = retrieved.clone();
    written.push((version, Value::Int(3)));
    let unchanged = encode(&Value::Array(written)) == encode(&stored);
    let inactive = *sidebar == Key::String(INACTIVE.as_bytes().to_vec());
    (inactive && all_registered && !lost && unchanged).then_some(retrieved)
}

/// The widgets the retrieved sidebars list: [`would_write`] answered 501
/// before any callback where there are none.
fn sidebars_widgets(context: &Context) -> Vec<(Key, Value)> {
    retrieved(context).unwrap_or_default()
}

/// `wp_find_widgets_sidebar()`.
fn sidebar_of(sidebars: &[(Key, Value)], id: &[u8]) -> Option<Vec<u8>> {
    sidebars.iter().find_map(|(sidebar, ids)| {
        let ids = ids.as_array().unwrap_or_default();
        ids.iter()
            .any(|(_, known)| known.to_php_string() == id)
            .then(|| sidebar.to_php_string())
    })
}

/// Whether the user reads the sidebar `id` in a list of them.
fn reads(context: &Context, id: &[u8]) -> bool {
    context.can("edit_theme_options") || of_theme(context, id).is_some_and(|known| shown(&known))
}

/// `get_items()` of the sidebars.
fn sidebars(context: &Context, params: &Params) -> Result<Response, RestError> {
    let mut data = Vec::new();
    for (id, widgets) in sidebars_widgets(context) {
        let id = id.to_php_string();
        let found = found(context, &id).filter(|_| reads(context, &id));
        data.extend(found.map(|sidebar| {
            let sidebar = sidebar.as_ref();
            prepare_sidebar(context, params, sidebar, &widgets).into_data()
        }));
    }
    Ok(Response::new(list(data), 200))
}

/// `wp_get_sidebar()`: the theme's sidebar `id`, or the inactive one.
fn found(context: &Context, id: &[u8]) -> Option<Option<Sidebar>> {
    let sidebar = of_theme(context, id);
    (sidebar.is_some() || id == INACTIVE.as_bytes()).then_some(sidebar)
}

/// `get_item()` of a sidebar.
fn sidebar(context: &Context, params: &Params) -> Result<Response, RestError> {
    let id = params.text("id");
    let Some(sidebar) = found(context, &id) else {
        let message = "No sidebar exists with that id.";
        return Err(RestError::status("rest_sidebar_not_found", message, 404));
    };
    let sidebars = sidebars_widgets(context);
    let widgets = sidebars
        .iter()
        .find(|(known, _)| known.to_php_string() == id);
    let widgets = widgets.map_or(Value::Array(Vec::new()), |(_, widgets)| widgets.clone());
    Ok(prepare_sidebar(context, params, sidebar.as_ref(), &widgets))
}

/// `prepare_item_for_response()` of `sidebar`, or the inactive one, listing
/// `widgets`.
fn prepare_sidebar(
    context: &Context,
    params: &Params,
    sidebar: Option<&Sidebar>,
    widgets: &Value,
) -> Response {
    let fields = fields_for_response(params, SIDEBAR_PROPERTIES);
    let registered = registered(context).unwrap_or_default();
    let known = |id: &Value| {
        let id = id.to_php_string();
        registered.iter().any(|widget| widget.id == id)
    };
    // Where they are not asked for, `_fields` leaves them out.
    let widgets = widgets.as_array().unwrap_or_default().iter();
    let widgets = widgets.map(|(_, id)| id.clone()).filter(known);
    let widgets = list(widgets.collect());
    let given = |of: fn(&Sidebar) -> &Vec<u8>| text(sidebar.map(of).cloned().unwrap_or_default());
    let id = sidebar.map_or(INACTIVE.as_bytes(), |sidebar| &sidebar.id);
    let name = sidebar.map_or(&b"Inactive widgets"[..], |sidebar| &sidebar.name);
    let described = Key::String(b"description".to_vec());
    let description = sidebar
        .and_then(|sidebar| sidebar.args.iter().find(|(name, _)| *name == described))
        .map(|(_, description)| wp_kses_data(&description.to_php_string()));
    let status = match sidebar {
        Some(_) if !context.site.theme().is_block_theme() => "active",
        _ => "inactive",
    };
    let data = object([
        ("id", text(id)),
        ("name", text(name)),
        ("description", text(description.unwrap_or_default())),
        ("class", given(|sidebar| &sidebar.class)),
        ("before_widget", given(|sidebar| &sidebar.before_widget)),
        ("after_widget", given(|sidebar| &sidebar.after_widget)),
        ("before_title", given(|sidebar| &sidebar.before_title)),
        ("after_title", given(|sidebar| &sidebar.after_title)),
        ("status", text(status)),
        ("widgets", widgets),
    ]);
    let mut response = Response::new(data, 200);
    if links_wanted(&fields) {
        response.add_link("collection", context.rest_url(SIDEBARS));
        let shown = String::from_utf8_lossy(id);
        self_link(context, &mut response, &format!("{SIDEBARS}/{shown}"));
        let widgets = context.rest_url(WIDGETS);
        let href = add_query_arg(&[(b"sidebar", Some(id))], widgets.as_bytes());
        let href = String::from_utf8_lossy(&href).into_owned();
        let embeddable = vec![("embeddable", Value::Bool(true))];
        response.add_link_with("https://api.w.org/widget", href, embeddable);
    }
    response
}

/// `get_items()` of the widgets: those of every sidebar the user reads, or of
/// the one asked for.
fn widgets(context: &Context, params: &Params) -> Result<Response, RestError> {
    let registered = registered(context).unwrap_or_default();
    let request = render_request(context);
    let mut rendering = Rendering::new(context.site.theme(), context.site.reads(), &request);
    let mut data = Vec::new();
    for (sidebar, ids) in &sidebars_widgets(context) {
        let sidebar = sidebar.to_php_string();
        let asked = params.get("sidebar").map(Value::to_php_string);
        if asked.is_some_and(|asked| asked != sidebar) || !reads(context, &sidebar) {
            continue;
        }
        for (_, id) in ids.as_array().unwrap_or_default() {
            let id = id.to_php_string();
            // `prepare_item_for_response()` fails for one not registered.
            for widget in registered.iter().filter(|widget| widget.id == id) {
                let of = (widget, &sidebar[..]);
                data.push(prepare_widget(context, params, of, &mut rendering)?.into_data());
            }
        }
    }
    Ok(Response::new(list(data), 200))
}

/// `get_item()` of a widget: one in a sidebar.
fn widget(context: &Context, params: &Params) -> Result<Response, RestError> {
    let id = params.text("id");
    let sidebar = sidebar_of(&sidebars_widgets(context), &id).ok_or_else(not_found)?;
    prepared(context, params, (&id, &sidebar))
}

fn not_found() -> RestError {
    let message = "No widget was found with that id.";
    RestError::status("rest_widget_not_found", message, 404)
}

/// `prepare_item_for_response()` of the widget `id` in `sidebar`.
fn prepared(
    context: &Context,
    params: &Params,
    (id, sidebar): (&[u8], &[u8]),
) -> Result<Response, RestError> {
    let registered = registered(context).unwrap_or_default();
    let Some(widget) = registered.iter().find(|widget| widget.id == id) else {
        let message = "The requested widget is invalid.";
        return Err(RestError::status("rest_invalid_widget", message, 500));
    };
    let request = render_request(context);
    let mut rendering = Rendering::new(context.site.theme(), context.site.reads(), &request);
    prepare_widget(context, params, (widget, sidebar), &mut rendering)
}

/// `prepare_item_for_response()` of `widget` in `sidebar`, rendered with
/// `rendering`.
fn prepare_widget(
    context: &Context,
    params: &Params,
    (widget, sidebar): (&Registered, &[u8]),
    rendering: &mut Rendering<'_>,
) -> Result<Response, RestError> {
    let fields = fields_for_response(params, WIDGET_PROPERTIES);
    let wanted = |field| is_field_included(field, &fields);
    let edits = params.context() == b"edit";
    // An inactive widget renders nothing.
    let theirs = of_theme(context, sidebar).filter(|_| wanted("rendered"));
    let rendered = theirs.map_or(Some(Vec::new()), |theirs| {
        rendering.sidebar_widget(&widget.id, &theirs)
    });
    let rendered = rendered.ok_or_else(RestError::not_ported)?;
    let mut data = vec![
        ("id", Value::String(widget.id.clone())),
        ("id_base", text(widget.base.as_bytes())),
        ("sidebar", Value::String(sidebar.to_vec())),
        ("rendered", text(trimmed(&rendered))),
    ];
    // Left out of any other context, whatever is asked for.
    if edits && wanted("rendered_form") {
        let number = String::from_utf8_lossy(&widget.number);
        let instance = widget.instance.clone().unwrap_or(Value::Array(Vec::new()));
        data.push((
            "rendered_form",
            form(context, (&widget.base, &number), &instance)?,
        ));
    }
    if edits && wanted("instance") {
        let instance = widget.instance.clone().unwrap_or_default();
        data.push(("instance", encoded(context, &widget.base, instance)?));
    }
    let data = data
        .into_iter()
        .map(|(name, value)| (Key::String(name.as_bytes().to_vec()), value))
        .collect();
    let data = filter_by_context(data, WIDGET_PROPERTIES, &params.context());
    let mut response = Response::new(Value::Array(data), 200);
    if links_wanted(&fields) {
        link_widget(context, &mut response, (&widget.id, &widget.base), sidebar);
    }
    Ok(response)
}

/// `prepare_links()` of the widget `id` of the class `base` in `sidebar`.
fn link_widget(
    context: &Context,
    response: &mut Response,
    (id, base): (&[u8], &str),
    sidebar: &[u8],
) {
    let id = String::from_utf8_lossy(id);
    self_link(context, response, &format!("{WIDGETS}/{id}"));
    response.add_link("collection", context.rest_url(WIDGETS));
    let about = context.rest_url(&format!("{TYPES}/{base}"));
    response.add_link_with("about", about, vec![("embeddable", Value::Bool(true))]);
    let sidebar = String::from_utf8_lossy(sidebar);
    let rel = "https://api.w.org/sidebar";
    response.add_link(rel, context.rest_url(&format!("{SIDEBARS}/{sidebar}/")));
}

/// `trim()`.
fn trimmed(text: &[u8]) -> &[u8] {
    let space = |byte: &u8| b" \t\n\r\0\x0b".contains(byte);
    let from = text.iter().position(|byte| !space(byte));
    let to = text.iter().rposition(|byte| !space(byte));
    from.zip(to)
        .and_then(|(from, to)| text.get(from..=to))
        .unwrap_or_default()
}

/// The form of the widget `base` numbered `number` with `instance`, trimmed;
/// 501 for one the site does not print.
fn form(
    context: &Context,
    (base, number): (&str, &str),
    instance: &Value,
) -> Result<Value, RestError> {
    let agent = context.user_agent.unwrap_or_default();
    let form = context.site.widget_form(base, (number, instance), agent);
    let form = form.ok_or_else(RestError::not_ported)?;
    Ok(text(trimmed(form.as_bytes())))
}

/// `$prepared['instance']`: `instance` of the class `base` encoded and
/// hashed, with a core class's, all of which are shown in REST, as it is;
/// 501 without the salts it is signed with.
fn encoded(context: &Context, base: &str, instance: Value) -> Result<Value, RestError> {
    let serialized = encode(&instance);
    let hash = context.site.wp_hash(&serialized);
    let hash = hash.ok_or_else(RestError::not_ported)?;
    let mut data = vec![
        ("encoded", text(base64_encode(&serialized))),
        ("hash", text(hash)),
    ];
    if core_widgets().any(|core| core == base) {
        let raw = match instance.is_empty() {
            true => Value::Object {
                class: b"stdClass".to_vec(),
                properties: Vec::new(),
            },
            false => instance,
        };
        data.push(("raw", raw));
    }
    let data = data.into_iter();
    Ok(Value::Array(
        data.map(|(name, value)| (Key::String(name.into()), value))
            .collect(),
    ))
}

/// The widget types, exported by `reference/wordpress/export.sh` in the
/// widget types route's order.
fn types() -> &'static [(Key, Value)] {
    static TYPES: OnceLock<Value> = OnceLock::new();
    const DATA: &[u8] = include_bytes!("../../../wordpress/wp-includes/rest-widget-types.json");
    let data = TYPES.get_or_init(|| json_decode(DATA).unwrap_or_default());
    data.as_array().unwrap_or_default()
}

/// `get_widgets()`: the exported types and those the extensions registered
/// with a form, by their IDs.
fn all_types() -> Vec<(Vec<u8>, Value)> {
    let id = |widget: &Value| widget.get_str("id").map(Value::to_php_string);
    let core = types().iter();
    let mut all: Vec<(Vec<u8>, Value)> = core
        .map(|(_, widget)| (id(widget).unwrap_or_default(), widget.clone()))
        .collect();
    for own in hooks::widget_forms() {
        let id = own.id_base.into_bytes();
        let decoded = |field: &str| text(html_entity_decode_quotes(field.as_bytes()));
        let widget = object([
            ("id", text(id.clone())),
            ("name", decoded(&own.name)),
            ("description", decoded(&own.description)),
            ("is_multi", Value::Bool(true)),
            ("classname", text(own.class_name)),
        ]);
        all.retain(|(known, _)| *known != id);
        all.push((id, widget));
    }
    all.sort_by(|(a, _), (b, _)| a.cmp(b));
    all
}

/// `get_items()` of the widget types.
fn widget_types(context: &Context, params: &Params) -> Result<Response, RestError> {
    let types = all_types().into_iter();
    let data = types.map(|(_, widget)| prepare_type(context, params, &widget).into_data());
    Ok(Response::new(list(data.collect()), 200))
}

/// The widget type `params` asks for.
fn requested_type(params: &Params) -> Option<Value> {
    let id = params.text("id");
    let mut types = all_types().into_iter();
    let found = types.find(|(known, _)| *known == id);
    found.map(|(_, widget)| widget)
}

/// `get_item_permissions_check()` of a widget type: one there.
fn type_permission(context: &Context, params: &Params) -> Result<(), RestError> {
    can_manage(context, params)?;
    requested_type(params)
        .map(|_| ())
        .ok_or_else(|| RestError::status("rest_widget_type_invalid", "Invalid widget type.", 404))
}

/// `get_item()` of a widget type, which its permission check found.
fn widget_type(context: &Context, params: &Params) -> Result<Response, RestError> {
    let widget = requested_type(params).unwrap_or_default();
    Ok(prepare_type(context, params, &widget))
}

/// `prepare_item_for_response()` of a widget type.
fn prepare_type(context: &Context, params: &Params, widget: &Value) -> Response {
    let fields = fields_for_response(params, TYPE_PROPERTIES);
    let entries = widget
        .as_array()
        .unwrap_or_default()
        .iter()
        .filter(|(key, _)| {
            let key = String::from_utf8_lossy(&key.to_php_string()).into_owned();
            // PHP keeps the ID whatever is asked for, and `_fields` takes it out.
            is_field_included(&key, &fields)
        });
    let data = filter_by_context(
        entries.cloned().collect(),
        TYPE_PROPERTIES,
        &params.context(),
    );
    let mut response = Response::new(Value::Array(data), 200);
    if links_wanted(&fields) {
        let id = widget
            .get_str("id")
            .map(Value::to_php_string)
            .unwrap_or_default();
        response.add_link("collection", context.rest_url(TYPES));
        self_link(
            context,
            &mut response,
            &format!("{TYPES}/{}", String::from_utf8_lossy(&id)),
        );
    }
    response
}

#[cfg(test)]
mod tests;
