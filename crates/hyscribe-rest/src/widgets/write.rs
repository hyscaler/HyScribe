// SPDX-License-Identifier: AGPL-3.0-or-later

//! The widgets' and sidebars' writes: a widget made, changed, moved or
//! deleted (`WP_REST_Widgets_Controller`), a sidebar's widgets
//! (`WP_REST_Sidebars_Controller::update_item()`) and an instance made of a
//! legacy widget's form without a store
//! (`WP_REST_Widget_Types_Controller::encode_form_data()`).

use hyscribe_model::hooks;
use hyscribe_phpser::{
    Key, Value, base64_decode, hash_equals, is_empty_string, parse_str, php_trim, unserialize,
};
use hyscribe_render::classic::Sidebar;
use hyscribe_render::core_widgets;
use hyscribe_render::rest::Rendering;

use super::{ENCODE, INACTIVE, SIDEBAR, WIDGET, WIDGET_PROPERTIES, WIDGETS};
use super::{encoded, form, found, link_widget, not_found, prepare_sidebar, prepared};
use crate::fields::{fields_for_response, links_wanted};
use crate::posts::render_request;
use crate::posts::write::{Outcome, Plan, Write, Writing};
use crate::request::{Arg, Params, Sanitize, arg, typed};
use crate::response::{Response, RestError, object, text};
use crate::{Context, unserialized};

/// What a request to the widgets' routes writes.
#[derive(Clone, Debug, PartialEq)]
pub enum WidgetWrite {
    /// `save_widget()`, then `wp_assign_widget_to_sidebar()`.
    Save(WidgetSave),
    /// The widget deleted, with its instance when forced, else moved to the
    /// inactive widgets.
    Delete {
        /// Its ID.
        id: Vec<u8>,
        /// Its class's `id_base`.
        base: String,
        /// The sidebar it is in.
        sidebar: Vec<u8>,
        /// Whether the request forces it.
        force: bool,
    },
    /// The widgets of the sidebar `id` replaced.
    Sidebar {
        /// Its ID.
        id: Vec<u8>,
        /// `$request['widgets']`.
        widgets: Vec<Value>,
    },
    /// `$widget_object->update( $new, $old )`, with nothing stored.
    Encode {
        /// The class's `id_base`.
        base: String,
        /// The new instance.
        new: Value,
        /// The old one.
        old: Value,
    },
}

/// A widget saved.
#[derive(Clone, Debug, PartialEq)]
pub struct WidgetSave {
    /// Its class's `id_base`.
    pub base: String,
    /// Its number, none for a new widget, which takes the next.
    pub number: Option<i64>,
    /// The new instance its class's `update()` is given, under the number
    /// its form gives, if it gives one; none leaves the settings.
    pub fields: Option<(Option<Key>, Value)>,
    /// The sidebar it is assigned to, none where it stays.
    pub sidebar: Option<Vec<u8>>,
}

/// `form_data`, which its `sanitize_callback` parses.
fn form_data() -> Arg {
    arg(
        "form_data",
        r#"{"type":"string"}"#,
        true,
        Sanitize::Site(|_, sent| Ok(parse_str(&sent.to_php_string()))),
    )
}

/// `get_endpoint_args_for_item_schema()` of a widget, for its creation when
/// `creates`.
pub(super) fn args(creates: bool) -> Vec<Arg> {
    let sidebar = match creates {
        true => r#"{"type":"string","default":"wp_inactive_widgets","required":true}"#,
        false => r#"{"type":"string"}"#,
    };
    let instance = r#"{"type":"object","properties":{"encoded":{"type":"string"},"hash":{"type":"string"},"raw":{"type":"object"}}}"#;
    vec![
        typed("id", r#"{"type":"string"}"#),
        typed("id_base", r#"{"type":"string"}"#),
        typed("sidebar", sidebar),
        typed("instance", instance),
        form_data(),
    ]
}

pub(super) fn encode_args() -> Vec<Arg> {
    vec![
        typed("id", r#"{"type":"string","required":true}"#),
        typed("instance", r#"{"type":"object"}"#),
        form_data(),
    ]
}

/// The ported write of the route `regex`'s endpoint `index`, if any.
pub(crate) fn writing(regex: &str, index: usize) -> Option<Writing> {
    match (regex, index) {
        (SIDEBAR, _) => Some(Writing::plain(plan_sidebar, finish_sidebar)),
        (WIDGETS, _) => Some(Writing::plain(plan_create, finish_save)),
        (WIDGET, 2) => Some(Writing::plain(plan_delete, finish_delete)),
        (WIDGET, _) => Some(Writing::plain(plan_update, finish_save)),
        (ENCODE, _) => Some(Writing::plain(plan_encode, finish_encode)),
        _ => None,
    }
}

fn invalid(message: &str) -> RestError {
    RestError::status("rest_invalid_widget", message, 400)
}

/// The plan of `write`, its answer made of `previous`.
fn plan(context: &Context, write: Option<WidgetWrite>, previous: Value) -> Plan {
    Plan::new(context, Write::Widget(write.map(Box::new)), previous)
}

/// `wp_parse_widget_id()`: the class and number of the widget `id`, or its
/// ID alone.
fn parsed(id: &[u8]) -> (String, Option<i64>) {
    let id = String::from_utf8_lossy(id).into_owned();
    let split = id.rsplit_once('-').and_then(|(base, number)| {
        let digits = !base.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit());
        let number = number.parse().ok().filter(|_| digits)?;
        Some((base.to_string(), Some(number)))
    });
    split.unwrap_or((id, None))
}

/// Whether `$wp_widget_factory` has the class `base`.
fn is_class(base: &str) -> bool {
    core_widgets().any(|core| core == base) || hooks::widget_type(base).is_some()
}

/// The instance `encoded` holds once its `hash` is checked; 501 without the
/// salts to check it with.
fn decoded(context: &Context, encoded: &Value, hash: &Value) -> Result<Value, RestError> {
    let serialized = base64_decode(&encoded.to_php_string());
    let signed = context.site.wp_hash(&serialized);
    let signed = signed.ok_or_else(RestError::not_ported)?;
    if !hash_equals(signed.as_bytes(), &hash.to_php_string()) {
        return Err(invalid("The provided instance is malformed."));
    }
    Ok(unserialize(&serialized).unwrap_or(Value::Bool(false)))
}

/// `$request['instance']['encoded']` and its `hash`, where both are set.
fn signed(instance: &Value) -> Option<(&Value, &Value)> {
    let set = |name| {
        instance
            .get_str(name)
            .filter(|value| **value != Value::Null)
    };
    set("encoded").zip(set("hash"))
}

/// The number and fields of the widget `base` that `form_data` holds.
fn sent(params: &Params, base: &str) -> Option<(Key, Value)> {
    let form = params.get("form_data")?;
    let fields = form.get_str(&format!("widget-{base}"))?;
    fields.as_array()?.first().cloned()
}

/// What `save_widget()` gives the class `base` to update: the instance or
/// the form sent, or its refusal.
fn fields(
    context: &Context,
    params: &Params,
    base: &str,
) -> Result<Option<(Option<Key>, Value)>, RestError> {
    if !is_class(base) {
        let message = "The provided widget type (id_base) cannot be updated.";
        return Err(invalid(message));
    }
    let Some(instance) = params.get("instance") else {
        let sent = sent(params, base);
        // A form that deletes, or that names its class instead of its
        // fields, is `update_callback()`'s alone.
        let other = |form: &Value| {
            let set = |name| form.get_str(name).is_some_and(|value| !value.is_empty());
            set("delete_widget") || sent.is_none() && set("id_base")
        };
        if params.get("form_data").is_some_and(other) {
            return Err(RestError::not_ported());
        }
        return Ok(sent.map(|(number, fields)| (Some(number), fields)));
    };
    let raw = instance.get_str("raw").filter(|raw| **raw != Value::Null);
    let instance = match (raw, signed(instance)) {
        (Some(_), _) if core_widgets().all(|core| core != base) => {
            return Err(invalid("Widget type does not support raw instances."));
        }
        (Some(raw), _) => raw.clone(),
        (None, Some((encoded, hash))) => decoded(context, encoded, hash)?,
        (None, None) => {
            let message = "The provided instance is invalid. Must contain raw OR encoded and hash.";
            return Err(invalid(message));
        }
    };
    Ok(Some((None, instance)))
}

/// Whether `widget_{base}` already stores an instance under `number`.
fn has_instance(context: &Context, base: &str, number: i64) -> bool {
    let Some(stored) = context.option(&format!("widget_{base}")) else {
        return false;
    };
    let stored = unserialized(&stored);
    stored
        .as_array()
        .is_some_and(|entries| entries.iter().any(|(key, _)| *key == Key::Int(number)))
}

/// `create_item()`.
fn plan_create(context: &Context, params: &Params) -> Result<Plan, RestError> {
    let (base, number) = match params.get("id") {
        Some(id) => {
            let id = id.to_php_string();
            let (base, number) = parsed(&id);
            let canonical = number.filter(|n| format!("{base}-{n}").as_bytes() == id);
            (base, Some(canonical))
        }
        None => {
            let base = params.text("id_base");
            if is_empty_string(&base) {
                return Err(invalid("Widget type (id_base) is required."));
            }
            (String::from_utf8_lossy(&base).into_owned(), None)
        }
    };
    let fields = fields(context, params, &base)?;
    let number = match number {
        Some(Some(number)) => {
            // Without fields, the widget must already have a stored instance.
            if fields.is_none() && !has_instance(context, &base, number) {
                return Err(RestError::not_ported());
            }
            Some(number)
        }
        Some(None) => return Err(RestError::not_ported()),
        None => {
            // PHP leaves a new widget without an instance unstored in its option.
            if fields.is_none() {
                return Err(RestError::not_ported());
            }
            None
        }
    };
    let sidebar = params.text("sidebar");
    let save = WidgetSave {
        base,
        number,
        fields,
        sidebar: Some(sidebar.clone()),
    };
    Ok(plan(context, Some(WidgetWrite::Save(save)), text(sidebar)))
}

/// The sidebar the widget `id` is in once `retrieve_widgets()` ran, if any.
fn held(context: &Context, id: &[u8]) -> Option<Vec<u8>> {
    super::sidebar_of(&super::sidebars_widgets(context), id)
}

/// `update_item()`; a widget that is in no sidebar and of no class is not
/// ported.
fn plan_update(context: &Context, params: &Params) -> Result<Plan, RestError> {
    let id = params.text("id");
    let held = held(context, &id);
    let (base, number) = parsed(&id);
    let Some(held) = held else {
        return Err(match is_class(&base) {
            true => not_found(),
            false => RestError::not_ported(),
        });
    };
    let saves = params.has("instance") || params.has("form_data");
    let fields = match saves {
        true => fields(context, params, &base)?,
        false => None,
    };
    let asked = params.has("sidebar").then(|| params.text("sidebar"));
    let moved = asked.filter(|asked| *asked != held);
    let changes = fields.is_some() || moved.is_some();
    let save = changes.then_some(WidgetWrite::Save(WidgetSave {
        base,
        number,
        fields,
        sidebar: moved,
    }));
    Ok(plan(context, save, text(held)))
}

/// The answer to a widget made or changed, in the sidebar it is in now.
fn finish_save(
    context: &Context,
    params: &mut Params,
    plan: Plan,
    outcome: Outcome,
) -> Result<Response, RestError> {
    let post = params.route == WIDGETS;
    let creates = post && params.get("id").is_none();
    let id = match outcome {
        Outcome::Written(number) if creates => {
            [&params.text("id_base"), format!("-{number}").as_bytes()].concat()
        }
        _ => params.text("id"),
    };
    let mut sidebar = plan.previous.to_php_string();
    if let Write::Widget(Some(write)) = plan.write
        && let WidgetWrite::Save(save) = *write
    {
        if post || save.fields.is_some() {
            let hook = "rest_after_save_widget";
            if hooks::has_action(hook) {
                let request = crate::filters::request(context, params);
                let args: [&dyn std::any::Any; 4] = [&id, &sidebar, &request, &creates];
                hooks::do_action(hook, &args);
            } else {
                hooks::count_unattached(hook, Vec::new);
            }
        }
        sidebar = save.sidebar.unwrap_or(sidebar);
    }
    params.set("context", text("edit"));
    let mut response = prepared(context, params, (&id, &sidebar))?;
    if post {
        response.status = 201;
    }
    Ok(response)
}

/// `delete_item()`, a forced one's answer made before it is deleted.
fn plan_delete(context: &Context, params: &Params) -> Result<Plan, RestError> {
    let id = params.text("id");
    let sidebar = held(context, &id).ok_or_else(not_found)?;
    let force = forced(params);
    let mut edited = params.clone();
    edited.set("context", text("edit"));
    let shown = prepared(context, &edited, (&id, &sidebar))?;
    let (base, _) = parsed(&id);
    let write = WidgetWrite::Delete {
        id,
        base,
        sidebar: sidebar.clone(),
        force,
    };
    Ok(plan(context, Some(write), shown.data))
}

/// Whether the request deletes for good.
fn forced(params: &Params) -> bool {
    params.get("force").is_some_and(|force| !force.is_empty())
}

fn finish_delete(
    context: &Context,
    params: &mut Params,
    plan: Plan,
    _: Outcome,
) -> Result<Response, RestError> {
    params.set("context", text("edit"));
    let id = params.text("id");
    let held = plan.previous.get_str("sidebar").map(Value::to_php_string);
    let held = held.unwrap_or_default();
    let forced = forced(params);
    let mut response = if forced {
        let mut response = plan.deleted();
        if links_wanted(&fields_for_response(params, WIDGET_PROPERTIES)) {
            let (base, _) = parsed(&id);
            link_widget(context, &mut response, (&id, &base), &held);
        }
        response
    } else {
        prepared(context, params, (&id, INACTIVE.as_bytes()))?
    };
    response.status = 200;
    let shown = response.as_object(response.data.clone());
    let request = crate::filters::request(context, params);
    let args: [&dyn std::any::Any; 4] = [&id, &held, &shown, &request];
    crate::hooks::do_action("rest_delete_widget", &args);
    Ok(response)
}

/// `update_item()` of a sidebar; one the theme does not register is not
/// ported.
fn plan_sidebar(context: &Context, params: &Params) -> Result<Plan, RestError> {
    let id = params.text("id");
    if found(context, &id).is_none() {
        return Err(RestError::not_ported());
    }
    let widgets = params.get("widgets").map(|widgets| {
        let widgets = widgets.as_array().unwrap_or_default().iter();
        WidgetWrite::Sidebar {
            id,
            widgets: widgets.map(|(_, widget)| widget.clone()).collect(),
        }
    });
    Ok(plan(context, widgets, Value::Null))
}

fn finish_sidebar(
    context: &Context,
    params: &mut Params,
    _: Plan,
    _: Outcome,
) -> Result<Response, RestError> {
    params.set("context", text("edit"));
    let id = params.text("id");
    let stored = context.option("sidebars_widgets");
    let stored = stored.map_or(Value::Null, |stored| unserialized(&stored));
    let listed = stored.as_array().unwrap_or_default().iter();
    let mut listed = listed.filter(|(known, _)| known.to_php_string() == id);
    let widgets = listed.next().map(|(_, widgets)| widgets.clone());
    let sidebar = found(context, &id).flatten();
    let request = crate::filters::request(context, params);
    let named = sidebar_args(sidebar.as_ref());
    crate::hooks::do_action("rest_save_sidebar", &[&named, &request]);
    let widgets = widgets.unwrap_or_default();
    Ok(prepare_sidebar(context, params, sidebar.as_ref(), &widgets))
}

/// `wp_get_sidebar()`'s answer for `sidebar`, or for the inactive widgets.
fn sidebar_args(sidebar: Option<&Sidebar>) -> Value {
    match sidebar {
        Some(sidebar) => Value::Array(sidebar.args.clone()),
        None => object([("id", text(INACTIVE)), ("name", text("Inactive widgets"))]),
    }
}

/// `encode_form_data()`; the permission check found the type.
fn plan_encode(context: &Context, params: &Params) -> Result<Plan, RestError> {
    let base = String::from_utf8_lossy(&params.text("id")).into_owned();
    let old = match params.get("instance").and_then(signed) {
        Some((encoded, hash)) => decoded(context, encoded, hash)?,
        None => Value::Array(Vec::new()),
    };
    let new = sent(params, &base).map(|(_, new)| new);
    let made = new.map(|new| WidgetWrite::Encode {
        base,
        new,
        old: old.clone(),
    });
    Ok(plan(context, made, old))
}

fn finish_encode(
    context: &Context,
    params: &mut Params,
    plan: Plan,
    outcome: Outcome,
) -> Result<Response, RestError> {
    let instance = match outcome {
        Outcome::Cached(made) => made.into_iter().next().map(|(_, instance)| instance),
        _ => None,
    };
    let instance = instance.unwrap_or(plan.previous);
    let base = String::from_utf8_lossy(&params.text("id")).into_owned();
    let number = params.get("number").filter(|number| number.is_numeric());
    let number = number.map_or(-1, Value::to_int).to_string();
    let printed = form(context, (&base, &number), &instance)?;
    let encoded = encoded(context, &base, instance)?;
    // The legacy widget block shows what `the_widget()` prints.
    let attributes = object([("idBase", text(base)), ("instance", encoded.clone())]);
    let attributes = attributes.as_array().unwrap_or_default().to_vec();
    let request = render_request(context);
    let mut rendering = Rendering::new(context.site.theme(), context.site.reads(), &request);
    let preview = rendering.render_block("core/legacy-widget", attributes, None);
    let data = object([
        ("form", printed),
        ("preview", text(php_trim(&preview))),
        ("instance", encoded),
    ]);
    Ok(Response::new(data, 200))
}

#[cfg(test)]
mod tests;
