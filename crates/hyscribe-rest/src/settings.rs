// SPDX-License-Identifier: AGPL-3.0-or-later

//! `WP_REST_Settings_Controller`: `/wp/v2/settings`, over the settings
//! exported by `reference/wordpress/export.sh`. An update (MVP 4.3) gives
//! the plan `hyscribe-http` writes with `sanitize_option()`,
//! `update_option()` and `delete_option()`.

use std::sync::{Mutex, OnceLock, PoisonError};

use hyscribe_model::hooks;
use hyscribe_phpser::{Key, Value, json_decode};

use crate::posts::write::{Outcome, Plan, Write, Writing};
use crate::request::{Arg, Params, Sanitize};
use crate::response::{Response, RestError};
use crate::schema::{prepare_value, validate_value_from_schema};
use crate::taxonomies::forbidden;
use crate::{Context, Endpoint};

const SETTINGS: &[u8] = include_bytes!("../../../wordpress/wp-includes/rest-settings.json");

/// The most names of extensions' settings kept for the process.
const MAX_NAMES: usize = 4096;

/// A setting of the route: its name there, its option and its schema.
struct Shown {
    name: &'static str,
    option: String,
    schema: Value,
}

/// WordPress's settings.
fn core() -> &'static [Shown] {
    static DATA: OnceLock<Vec<Shown>> = OnceLock::new();
    DATA.get_or_init(|| {
        let settings = json_decode(SETTINGS).unwrap_or(Value::Null);
        let shown = settings.as_array().unwrap_or_default().iter();
        let shown = shown.filter_map(|(name, setting)| {
            let name = kept_name(&text(&name.to_php_string()));
            let option = setting.get_str("option");
            let schema = setting.get_str("schema");
            name.zip(option)
                .zip(schema)
                .map(|((name, option), schema)| Shown {
                    name,
                    option: text(&option.to_php_string()),
                    schema: schema.clone(),
                })
        });
        shown.collect()
    })
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// `name` for as long as the process runs, each kept once; none past
/// [`MAX_NAMES`].
fn kept_name(name: &str) -> Option<&'static str> {
    static NAMES: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut names = NAMES.lock().unwrap_or_else(PoisonError::into_inner);
    kept(&mut names, name, MAX_NAMES)
}

fn kept(names: &mut Vec<&'static str>, name: &str, most: usize) -> Option<&'static str> {
    if let Some(kept) = names.iter().find(|kept| **kept == name) {
        return Some(kept);
    }
    if names.len() >= most {
        return None;
    }
    let kept: &'static str = String::leak(name.to_string());
    names.push(kept);
    Some(kept)
}

/// `get_registered_options()`: those the extensions registered with
/// `show_in_rest` on `init`, then WordPress's, registered after them. A
/// later one of a name takes the place of the one before.
fn settings() -> Vec<Shown> {
    let own = hooks::settings().into_iter();
    let own = own.filter(|(option, _)| !core().iter().any(|core| core.option == *option));
    let own = own.filter_map(|(option, args)| shown(option, &args));
    let core = core().iter().map(|core| Shown {
        name: core.name,
        option: core.option.clone(),
        schema: core.schema.clone(),
    });
    let mut all: Vec<Shown> = Vec::new();
    for setting in own.chain(core) {
        match all.iter_mut().find(|shown| shown.name == setting.name) {
            Some(shown) => *shown = setting,
            None => all.push(setting),
        }
    }
    all
}

/// The setting `option` as its `args` show it in REST.
fn shown(option: String, args: &Value) -> Option<Shown> {
    let rest = args
        .get_str("show_in_rest")
        .filter(|rest| !rest.is_empty())?;
    let given = |key: &str| args.get_str(key).cloned();
    let string = |text: &str| Value::String(text.into());
    let mut schema = Vec::new();
    let title = given("label").unwrap_or_else(|| string(""));
    let description = given("description").unwrap_or_else(|| string(""));
    put(
        &mut schema,
        "type",
        given("type").unwrap_or_else(|| string("string")),
    );
    put(&mut schema, "title", title);
    put(&mut schema, "description", description);
    put(&mut schema, "default", given("default").unwrap_or_default());
    let own = rest.get_str("schema").and_then(Value::as_array);
    for (key, value) in own.unwrap_or_default() {
        put(&mut schema, &text(&key.to_php_string()), value.clone());
    }
    let schema = Value::Array(schema);
    let types = ["number", "integer", "string", "boolean", "array", "object"];
    let kind = schema.get_str("type").and_then(Value::as_bytes)?;
    if !types.iter().any(|known| known.as_bytes() == kind) {
        return None;
    }
    let named = rest.get_str("name").filter(|name| !name.is_empty());
    let name = named.map_or_else(|| option.clone(), |name| text(&name.to_php_string()));
    kept_name(&name).map(|name| Shown {
        name,
        option,
        schema: closed(schema),
    })
}

/// `$schema[ $key ] = $value`.
fn put(schema: &mut Vec<(Key, Value)>, key: &str, value: Value) {
    let key = Key::String(key.as_bytes().to_vec());
    match schema.iter_mut().find(|(known, _)| *known == key) {
        Some((_, held)) => *held = value,
        None => schema.push((key, value)),
    }
}

/// `rest_default_additional_properties_to_false()`.
fn closed(schema: Value) -> Value {
    let of = |name: &str| match schema.get_str("type") {
        Some(Value::String(kind)) => kind == name.as_bytes(),
        Some(kinds) => {
            let mut kinds = kinds.as_array().unwrap_or_default().iter();
            kinds.any(|(_, kind)| kind.as_bytes() == Some(name.as_bytes()))
        }
        None => false,
    };
    let mut entries = schema.as_array().unwrap_or_default().to_vec();
    if of("object") {
        for key in ["properties", "patternProperties"] {
            let Some(children) = schema.get_str(key).and_then(Value::as_array) else {
                continue;
            };
            let children = children.iter().cloned();
            let children = children
                .map(|(name, child)| (name, closed(child)))
                .collect();
            put(&mut entries, key, Value::Array(children));
        }
        if matches!(
            schema.get_str("additionalProperties"),
            None | Some(Value::Null)
        ) {
            put(&mut entries, "additionalProperties", Value::Bool(false));
        }
    }
    if of("array")
        && let Some(items) = schema.get_str("items").cloned()
    {
        put(&mut entries, "items", closed(items));
    }
    Value::Array(entries)
}

/// The endpoints of the route `regex`, if ported.
pub(crate) fn endpoints(regex: &str) -> Option<Vec<Endpoint>> {
    (regex == "/wp/v2/settings").then(|| {
        vec![
            Endpoint {
                args: Vec::new(),
                permission,
                callback: Some(item),
            },
            Endpoint {
                args: args(),
                permission,
                callback: None,
            },
        ]
    })
}

/// `get_endpoint_args_for_item_schema( WP_REST_Server::EDITABLE )`: each
/// setting by its schema, without its default; null is taken as given.
fn args() -> Vec<Arg> {
    let arg = |setting: Shown| {
        let entries = setting.schema.as_array().unwrap_or_default().iter();
        let kept = entries.filter(|(key, _)| key.to_php_string() != b"default");
        Arg {
            name: setting.name,
            schema: Value::Array(kept.cloned().collect()),
            validate: true,
            sanitize: Sanitize::Nullable,
        }
    };
    settings().into_iter().map(arg).collect()
}

/// A setting an update writes.
#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    /// The option.
    pub option: String,
    /// `update_option()` of the value, `delete_option()` for none.
    pub value: Option<Value>,
    /// The default `register_setting()` gave, which `get_option()` reads
    /// for the option when it is not stored.
    pub default: Option<Value>,
}

/// What an update writes: each setting, and the setting whose stored value
/// stopped it, if any.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SettingsSave {
    /// The settings, in the order they are registered.
    pub options: Vec<Setting>,
    /// The setting PHP refuses to reset, the options before it written.
    pub invalid: Option<String>,
}

/// The ported write of the route `regex`'s endpoint `index`, if any.
pub(crate) fn writing(regex: &str, index: usize) -> Option<Writing> {
    (regex == "/wp/v2/settings" && index == 1).then(|| Writing::plain(plan, finish))
}

/// `update_item()` up to its writes: each setting the request gives, in
/// the order they are registered, until one PHP refuses to reset.
fn plan(context: &Context, params: &Params) -> Result<Plan, RestError> {
    let mut save = SettingsSave::default();
    for Shown {
        name,
        option,
        schema,
    } in settings()
    {
        if !params.has(name) {
            continue;
        }
        // `rest_restrict_privacy_policy_page_setting_update()` (7.2): the
        // update is taken as handled for a user who may not manage privacy.
        if name == "page_for_privacy_policy" && !context.can("manage_privacy_options") {
            continue;
        }
        let value = params.get(name).cloned();
        if value.is_none() {
            // `get_option( $option, false )`.
            let stored = context.site.option(&option);
            let stored = stored.map_or(Value::Bool(false), |stored| crate::unserialized(&stored));
            if validate_value_from_schema(&stored, &schema, "").is_err() {
                save.invalid = Some(name.to_string());
                break;
            }
        }
        save.options.push(Setting {
            value,
            default: core_default(&option, &schema),
            option,
        });
    }
    Ok(Plan::new(
        context,
        Write::Settings(Box::new(save)),
        Value::Null,
    ))
}

/// The default core registered `option` with: the options of the extensions
/// have theirs from `get_option()`.
fn core_default(option: &str, schema: &Value) -> Option<Value> {
    let default = schema.get_str("default")?;
    let registered = core().iter().any(|core| core.option == option);
    (registered && *default != Value::Null).then(|| default.clone())
}

/// The answer once written: the settings as they are, or PHP's error for
/// a setting it refused to reset.
fn finish(
    context: &Context,
    params: &mut Params,
    plan: Plan,
    outcome: Outcome,
) -> Result<Response, RestError> {
    if let Write::Settings(save) = plan.write
        && let Some(name) = save.invalid
    {
        let message = format!(
            "The {name} property has an invalid stored value, and cannot be updated to null."
        );
        return Err(RestError {
            message,
            ..RestError::status("rest_invalid_stored_value", "", 500)
        });
    }
    match outcome {
        Outcome::Cached(cached) => cached_item(context, &cached),
        _ => item(context, params),
    }
}

/// `get_item_permissions_check()`.
fn permission(context: &Context, _: &Params) -> Result<(), RestError> {
    if context.can("manage_options") {
        Ok(())
    } else {
        Err(forbidden(context))
    }
}

/// `get_item()`: each option, or its default, as its schema takes it.
fn item(context: &Context, _: &Params) -> Result<Response, RestError> {
    cached_item(context, &[])
}

/// [`item`] with the values of `cached` for their options, as PHP's
/// options cache holds them once written.
fn cached_item(context: &Context, cached: &[(String, Value)]) -> Result<Response, RestError> {
    let data = settings().into_iter().map(|setting| {
        let Shown {
            name,
            option,
            schema,
        } = setting;
        let written = cached.iter().find(|(known, _)| *known == option);
        let stored = context.site.option(&option);
        let value = match (written, stored.as_deref()) {
            (Some((_, value)), _) => value.clone(),
            (None, Some(stored)) => crate::unserialized(stored),
            (None, None) => schema.get_str("default").cloned().unwrap_or_default(),
        };
        // `prepare_value()`: a value its schema does not take is null.
        let name_key = Key::String(name.as_bytes().to_vec());
        (name_key, prepare_value(&value, &schema, name))
    });
    Ok(Response::new(Value::Array(data.collect()), 200))
}

#[cfg(test)]
mod tests;
