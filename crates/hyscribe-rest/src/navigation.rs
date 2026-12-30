// SPDX-License-Identifier: AGPL-3.0-or-later

//! The routes of synced patterns and navigation: `/wp/v2/blocks` and
//! `/wp/v2/wp_pattern_category`, `/wp/v2/navigation`, and the classic
//! menus' `/wp/v2/menus`, `/wp/v2/menu-items` and `/wp/v2/menu-locations`,
//! read only.

use std::num::NonZeroU64;

use hyscribe_model::TermQuery;
use hyscribe_phpser::{Key, Value};

mod fallback;

pub(crate) use fallback::writing;

use crate::fields::{Properties, fields_for_response, item_response, links_wanted};
use crate::posts::{Kind, type_endpoints};
use crate::request::{Params, typed};
use crate::response::{Response, RestError, text};
use crate::terms::taxonomy_endpoints;
use crate::types::context_arg;
use crate::{Context, Endpoint, unserialized};

/// The endpoints of the route `regex`, if one of these.
pub(crate) fn endpoints(regex: &str) -> Option<Vec<Endpoint>> {
    Some(match regex {
        "/wp/v2/blocks" => type_endpoints(Kind::Block, false),
        "/wp/v2/blocks/(?P<id>[\\d]+)" => type_endpoints(Kind::Block, true),
        "/wp/v2/navigation" => type_endpoints(Kind::Navigation, false),
        "/wp/v2/navigation/(?P<id>[\\d]+)" => type_endpoints(Kind::Navigation, true),
        "/wp/v2/menu-items" => type_endpoints(Kind::MenuItem, false),
        "/wp/v2/menu-items/(?P<id>[\\d]+)" => type_endpoints(Kind::MenuItem, true),
        "/wp/v2/wp_pattern_category" => taxonomy_endpoints("wp_pattern_category", false),
        "/wp/v2/wp_pattern_category/(?P<id>[\\d]+)" => {
            taxonomy_endpoints("wp_pattern_category", true)
        }
        "/wp/v2/menus" => taxonomy_endpoints("nav_menu", false),
        "/wp/v2/menus/(?P<id>[\\d]+)" => taxonomy_endpoints("nav_menu", true),
        "/wp/v2/menu-locations" => vec![Endpoint {
            args: vec![context_arg()],
            permission: locations_permission,
            callback: Some(locations),
        }],
        "/wp/v2/menu-locations/(?P<location>[\\w-]+)" => vec![Endpoint {
            args: vec![typed("location", r#"{"type":"string"}"#), context_arg()],
            permission: locations_permission,
            callback: Some(location),
        }],
        _ => return fallback::endpoints(regex),
    })
}

/// `WP_REST_Menu_Locations_Controller::check_has_read_only_access()`.
fn locations_permission(context: &Context, _: &Params) -> Result<(), RestError> {
    if context.can("edit_theme_options") {
        return Ok(());
    }
    let message = "Sorry, you are not allowed to view menu locations.";
    Err(context.forbidden("rest_cannot_view", message))
}

const EVERY: &[&str] = &["embed", "view", "edit"];

const LOCATION: &Properties = &[("name", EVERY), ("description", EVERY), ("menu", EVERY)];

/// `get_items()` of the locations the theme registers, by name.
fn locations(context: &Context, params: &Params) -> Result<Response, RestError> {
    if context.head {
        return Ok(Response::new(Value::Array(Vec::new()), 200));
    }
    let registered = context.site.nav_menus().into_iter();
    let items = registered.map(|(name, description)| {
        let item = prepared(context, params, &name, &description).into_data();
        (Key::String(name.into_bytes()), item)
    });
    Ok(Response::new(Value::Array(items.collect()), 200))
}

/// `get_item()`.
fn location(context: &Context, params: &Params) -> Result<Response, RestError> {
    let asked = params.text("location");
    let mut registered = context.site.nav_menus().into_iter();
    let found = registered.find(|(name, _)| name.as_bytes() == asked);
    let Some((name, description)) = found else {
        let message = "Invalid menu location.";
        return Err(RestError::status(
            "rest_menu_location_invalid",
            message,
            404,
        ));
    };
    Ok(prepared(context, params, &name, &description))
}

/// `prepare_item_for_response()` of the location `name`.
fn prepared(context: &Context, params: &Params, name: &str, description: &str) -> Response {
    let wanted = fields_for_response(params, LOCATION);
    let assigned = assigned_menus(context);
    let mut assigned = assigned.iter();
    let menu = assigned.find(|(location, _)| location.to_php_string() == name.as_bytes());
    let menu = menu.map_or(0, |(_, menu)| menu.to_int());
    let fields: [(&str, &dyn Fn() -> Value); 3] = [
        ("name", &|| text(name)),
        ("description", &|| text(description)),
        ("menu", &|| Value::Int(menu)),
    ];
    let mut response = item_response(&fields, &wanted, LOCATION, &params.context());
    if links_wanted(&wanted) {
        let route = "/wp/v2/menu-locations";
        crate::self_link(context, &mut response, &format!("{route}/{name}"));
        response.add_link("collection", context.rest_url(route));
        let assigned = u64::try_from(menu).ok().and_then(NonZeroU64::new);
        let term = assigned.map(NonZeroU64::get).filter(|menu| {
            let query = TermQuery {
                taxonomy: "nav_menu".into(),
                include: vec![*menu],
                ..TermQuery::default()
            };
            !context.site.terms(&query).is_empty()
        });
        if let Some(menu) = term {
            let href = context.rest_url(&format!("/wp/v2/menus/{menu}"));
            let embeddable = vec![("embeddable", Value::Bool(true))];
            response.add_link_with("https://api.w.org/menu", href, embeddable);
        }
    }
    response
}

/// The entry `name` of an array option, if both are set.
pub(crate) fn option_entry(context: &Context, option: &str, name: &str) -> Option<Value> {
    let stored = unserialized(&context.option(option)?);
    stored.get_str(name).cloned()
}

/// `get_nav_menu_locations()`, by the theme's mods.
fn assigned_menus(context: &Context) -> Vec<(Key, Value)> {
    let stylesheet = context.option("stylesheet").unwrap_or_default();
    let mods = format!("theme_mods_{}", String::from_utf8_lossy(&stylesheet));
    let locations = option_entry(context, &mods, "nav_menu_locations");
    let locations = locations.as_ref().and_then(Value::as_array);
    locations.unwrap_or_default().to_vec()
}

/// `get_menu_locations()`: the locations `get_nav_menu_locations()`
/// assigns the menu `id`, by the theme's mods.
pub(crate) fn menu_locations(context: &Context, id: u64) -> Vec<Vec<u8>> {
    let assigned = assigned_menus(context);
    let menu = Value::Int(id.cast_signed());
    assigned
        .iter()
        .filter(|(_, assigned)| *assigned == menu)
        .map(|(location, _)| location.to_php_string())
        .collect()
}

/// `get_menu_auto_add()`: whether the `nav_menu_options` option adds new
/// pages to the menu `id`.
pub(crate) fn auto_add(context: &Context, id: u64) -> bool {
    let menus = option_entry(context, "nav_menu_options", "auto_add");
    let menus = menus.as_ref().and_then(Value::as_array).unwrap_or_default();
    menus
        .iter()
        .any(|(_, menu)| *menu == Value::Int(id.cast_signed()))
}

#[cfg(test)]
mod tests;
