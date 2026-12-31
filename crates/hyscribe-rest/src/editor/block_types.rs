// SPDX-License-Identifier: AGPL-3.0-or-later

//! `WP_REST_Block_Types_Controller`: `/wp/v2/block-types`, by namespace
//! and by name.

use std::borrow::Cow;

use hyscribe_phpser::{Key, Value, add_query_arg, is_empty_string};
use hyscribe_render::registry::{RegisteredBlock, registered_blocks};
use hyscribe_render::theme::Theme;

use crate::fields::{Properties, fields_for_response, is_field_included, links_wanted};
use crate::request::{Params, string_arg};
use crate::response::{Response, RestError, list};
use crate::schema::sanitize_value_from_schema;
use crate::types::{can_edit_any, context_arg};
use crate::{Context, Endpoint};

const EVERY: &[&str] = &["embed", "view", "edit"];

/// The schema's properties, each in every context.
const PROPERTIES: &Properties = &[
    ("api_version", EVERY),
    ("title", EVERY),
    ("name", EVERY),
    ("description", EVERY),
    ("icon", EVERY),
    ("attributes", EVERY),
    ("provides_context", EVERY),
    ("uses_context", EVERY),
    ("selectors", EVERY),
    ("supports", EVERY),
    ("category", EVERY),
    ("is_dynamic", EVERY),
    ("editor_script_handles", EVERY),
    ("script_handles", EVERY),
    ("view_script_handles", EVERY),
    ("view_script_module_ids", EVERY),
    ("editor_style_handles", EVERY),
    ("style_handles", EVERY),
    ("view_style_handles", EVERY),
    ("styles", EVERY),
    ("variations", EVERY),
    ("textdomain", EVERY),
    ("parent", EVERY),
    ("ancestor", EVERY),
    ("allowed_blocks", EVERY),
    ("keywords", EVERY),
    ("example", EVERY),
    ("block_hooks", EVERY),
    ("editor_script", EVERY),
    ("script", EVERY),
    ("view_script", EVERY),
    ("editor_style", EVERY),
    ("style", EVERY),
];

/// The block whose variations' callback reads the theme's data, which
/// registers its style partials as block styles.
const READS_THEME_DATA: &[u8] = b"core/template-part";

/// An argument typed `string`, sanitized by its schema.
pub(super) fn endpoints(regex: &str) -> Option<Vec<Endpoint>> {
    let collection = || Endpoint {
        args: vec![context_arg(), string_arg("namespace")],
        permission: |context, _| read_permission(context),
        callback: Some(items),
    };
    match regex {
        "/wp/v2/block-types" | "/wp/v2/block-types/(?P<namespace>[a-zA-Z0-9_-]+)" => {
            Some(vec![collection()])
        }
        "/wp/v2/block-types/(?P<namespace>[a-zA-Z0-9_-]+)/(?P<name>[a-zA-Z0-9_-]+)" => {
            Some(vec![Endpoint {
                args: vec![string_arg("name"), string_arg("namespace"), context_arg()],
                permission: item_permission,
                callback: Some(item),
            }])
        }
        _ => None,
    }
}

/// `check_read_permission()`.
fn read_permission(context: &Context) -> Result<(), RestError> {
    if can_edit_any(context) {
        return Ok(());
    }
    let message = "Sorry, you are not allowed to manage block types.";
    Err(context.forbidden("rest_block_type_cannot_view", message))
}

fn field<'a>(block: &'a Value, name: &str) -> &'a [u8] {
    block
        .get_str(name)
        .and_then(Value::as_bytes)
        .unwrap_or_default()
}

/// `get_block()`: the registered block type named by the request.
fn block(params: &Params) -> Result<RegisteredBlock, RestError> {
    let name = [params.text("namespace"), params.text("name")].join(&b'/');
    registered_blocks(Some(&name))
        .next()
        .ok_or_else(|| RestError::status("rest_block_type_invalid", "Invalid block type.", 404))
}

/// `get_item_permissions_check()`.
fn item_permission(context: &Context, params: &Params) -> Result<(), RestError> {
    read_permission(context).and_then(|()| block(params).map(|_| ()))
}

/// `get_items()`: a namespace's block types, or all.
fn items(context: &Context, params: &Params) -> Result<Response, RestError> {
    if context.head {
        return Ok(Response::new(Value::Array(Vec::new()), 200));
    }
    let namespace = params.text("namespace");
    let mut partials = false;
    let mut data = Vec::new();
    for registered in registered_blocks(None) {
        let name = registered.name();
        let prefix = name.split(|&b| b == b'/').next().unwrap_or_default();
        if !is_empty_string(&namespace) && prefix != namespace {
            continue;
        }
        let (response, read) = prepare(context, params, registered, partials);
        partials |= read;
        data.push(response.into_data());
    }
    Ok(Response::new(list(data), 200))
}

/// `get_item()`.
fn item(context: &Context, params: &Params) -> Result<Response, RestError> {
    block(params).map(|registered| prepare(context, params, registered, false).0)
}

/// Core's export already went through the controller's schema. Apply the
/// same defaults and sanitizers to the extra fields of an extension.
fn response_fields(registered: RegisteredBlock) -> Cow<'static, Value> {
    let mut fields = registered.fields();
    if let Cow::Owned(Value::Array(entries)) = &mut fields {
        let path = ["/wp/v2/block-types", "schema", "properties"];
        let properties = crate::descriptions().get_path(&path);
        for (key, value) in entries {
            if matches!(
                key.to_php_string().as_slice(),
                b"attributes" | b"is_dynamic"
            ) {
                continue;
            }
            let schema = properties.and_then(|p| p.get(key)).unwrap_or(&Value::Null);
            if *value == Value::Null {
                *value = schema.get_str("default").cloned().unwrap_or_default();
            }
            if let Ok(clean) = sanitize_value_from_schema(value, schema, "") {
                *value = clean;
            }
        }
    }
    fields
}

/// The block styles registered for `name`: the theme's, then its partials'
/// once they are.
fn registered_styles<'a>(
    theme: &'a Theme,
    name: &'a [u8],
    partials: bool,
) -> impl Iterator<Item = Value> + 'a {
    let partial = theme
        .registered("partial_styles")
        .iter()
        .filter(move |_| partials);
    theme
        .registered("block_styles")
        .iter()
        .chain(partial)
        .filter(move |(_, entry)| entry.get(&Key::Int(0)).and_then(Value::as_bytes) == Some(name))
        .filter_map(|(_, entry)| entry.get(&Key::Int(1)).cloned())
}

/// `prepare_item_for_response()`, and whether it read the theme's data
/// with `partials` not yet registered.
fn prepare(
    context: &Context,
    params: &Params,
    registered: RegisteredBlock,
    partials: bool,
) -> (Response, bool) {
    if context.head {
        return (Response::new(Value::Array(Vec::new()), 200), false);
    }
    let fields = response_fields(registered);
    let block = fields.as_ref();
    let wanted = fields_for_response(params, PROPERTIES);
    let name = field(block, "name");
    let included = |field: &[u8]| is_field_included(&String::from_utf8_lossy(field), &wanted);
    let data: Vec<(Key, Value)> = block
        .as_array()
        .unwrap_or_default()
        .iter()
        .filter(|(key, _)| included(&key.to_php_string()))
        .map(|(key, value)| {
            if key.to_php_string() == b"variations" {
                let core = context.site.theme().block_variations(name, value);
                let added = context.site.extension_variations(name);
                if added.is_empty() {
                    return (key.clone(), core);
                }
                let core = core.as_array().unwrap_or_default().iter();
                let core = core.map(|(_, variation)| variation.clone());
                return (key.clone(), list(core.chain(added).collect()));
            }
            if matches!(key.to_php_string().as_slice(), b"attributes" | b"supports") {
                let changed = context.site.theme().registered("block_types");
                let own = changed
                    .iter()
                    .find(|(block, _)| block.to_php_string() == name);
                let own = own.and_then(|(_, fields)| fields.get(key));
                return (key.clone(), own.unwrap_or(value).clone());
            }
            if key.to_php_string() != b"styles" {
                return (key.clone(), value.clone());
            }
            let own = value.as_array().unwrap_or_default().iter();
            let own = own.map(|(_, style)| style.clone());
            let (replaced, added) = context.site.extension_block_styles();
            let themed = registered_styles(context.site.theme(), name, partials);
            let themed = themed.filter(|_| !replaced);
            let added = added.into_iter();
            let added = added
                .filter(|(block, _)| block.as_bytes() == name)
                .map(|(_, style)| style);
            let styles = own.chain(themed).chain(added);
            let styles = (0..)
                .map(Key::Int)
                .zip(styles)
                .filter(|(_, s)| !s.is_empty());
            (key.clone(), Value::Array(styles.collect()))
        })
        .collect();
    let block_theme = context.site.theme().is_block_theme();
    let reads = block_theme && name == READS_THEME_DATA && included(b"variations");
    let mut response = Response::new(Value::Array(data), 200);
    if links_wanted(&wanted) {
        let name = String::from_utf8_lossy(name);
        let namespace = name.split('/').next().unwrap_or_default();
        response.add_link("collection", context.rest_url("/wp/v2/block-types"));
        crate::self_link(
            context,
            &mut response,
            &format!("/wp/v2/block-types/{name}"),
        );
        response.add_link(
            "up",
            context.rest_url(&format!("/wp/v2/block-types/{namespace}")),
        );
        if block.get_str("is_dynamic") == Some(&Value::Bool(true)) {
            let renderer = context.rest_url(&format!("/wp/v2/block-renderer/{name}"));
            let href = add_query_arg(&[(b"context", Some(b"edit"))], renderer.as_bytes());
            let href = String::from_utf8_lossy(&href).into_owned();
            response.add_link("https://api.w.org/render-block", href);
        }
    }
    (response, reads)
}
