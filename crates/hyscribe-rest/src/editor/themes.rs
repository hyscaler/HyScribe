// SPDX-License-Identifier: AGPL-3.0-or-later

//! `WP_REST_Themes_Controller`: `/wp/v2/themes`, which lists the embedded
//! themes (the installed ones), and `/wp/v2/themes/<stylesheet>`, served for
//! the active theme, one of the embedded ones, as
//! `reference/rest/registered.php` exports it. The active theme's links name
//! its `wp_global_styles` post, which reading them creates when there is
//! none, as a write plan the answer is made after; an inactive theme's link
//! names the post it has, and it has no theme supports, template types or
//! part areas. The item route of an inactive theme is not ported.

use hyscribe_phpser::{Key, Value, strnatcasecmp};
use hyscribe_render::theme;

use crate::fields::{is_field_included, links_wanted, narrowed};
use crate::posts::write::{Outcome, Plan, Write, Writing};
use crate::request::{Arg, Params, Sanitize};
use crate::response::{Response, RestError, list, object, text};
use crate::types::can_edit_any;
use crate::{Context, Endpoint, placed, self_link};

pub(super) fn endpoints(regex: &str) -> Option<Vec<Endpoint>> {
    match regex {
        "/wp/v2/themes" => Some(vec![Endpoint {
            args: vec![Arg {
                name: "status",
                schema: object([
                    ("type", text("array")),
                    (
                        "items",
                        object([
                            ("enum", list(vec![text("active"), text("inactive")])),
                            ("type", text("string")),
                        ]),
                    ),
                ]),
                validate: false,
                sanitize: Sanitize::Schema,
            }],
            permission: items_permission,
            callback: None,
        }]),
        ITEM_ROUTE => Some(vec![Endpoint {
            args: vec![Arg {
                name: "stylesheet",
                schema: object([("type", text("string"))]),
                validate: false,
                sanitize: Sanitize::Urldecode,
            }],
            permission: item_permission,
            callback: None,
        }]),
        _ => None,
    }
}

/// The route of a single theme.
const ITEM_ROUTE: &str =
    "/wp/v2/themes/(?P<stylesheet>[^\\/:<>\\*\\?\"\\|]+(?:\\/[^\\/:<>\\*\\?\"\\|]+)?)";

/// The reads of themes, which write the active theme's global styles post
/// when their links need one: [`endpoints`] leaves their answers to it.
pub(crate) fn writing(regex: &str, _: usize) -> Option<Writing> {
    (regex == "/wp/v2/themes" || regex == ITEM_ROUTE).then_some(Writing::plain(plan, finish))
}

/// The plan of a read: the post it creates, for the bundled active theme
/// when its links are wanted and the site has none, else nothing.
fn plan(context: &Context, params: &Params) -> Result<Plan, RestError> {
    let asked = if params.route == ITEM_ROUTE {
        params.text("stylesheet") == context.site.theme().slug().as_bytes()
    } else {
        statuses(params).is_none_or(|listed| listed.iter().any(|status| status == b"active"))
    };
    let creates = asked
        && bundled(context)
        && !context.site.theme_fallback()
        && links_wanted(&narrowed(params, Vec::new()))
        && styles_post(context, context.site.theme().slug()).is_none();
    let write = Write::StylesPost(creates.then(|| context.site.theme().slug().to_string()));
    Ok(Plan::new(context, write, Value::Null))
}

/// The answer once the post is there: [`items`] or [`item`], as the
/// callbacks of other reads give it.
fn finish(
    context: &Context,
    params: &mut Params,
    _: Plan,
    _: Outcome,
) -> Result<Response, RestError> {
    if params.route == ITEM_ROUTE {
        item(context, params)
    } else {
        items(context, params)
    }
}

fn cannot_view(context: &Context) -> RestError {
    let message = "Sorry, you are not allowed to view themes.";
    context.forbidden("rest_cannot_view_themes", message)
}

fn manages_themes(context: &Context) -> bool {
    context.can("switch_themes") || context.can("manage_network_themes")
}

/// `check_read_active_theme_permission()`.
fn read_active_theme(context: &Context) -> Result<(), RestError> {
    if can_edit_any(context) {
        return Ok(());
    }
    let message = "Sorry, you are not allowed to view the active theme.";
    Err(context.forbidden("rest_cannot_view_active_theme", message))
}

/// `get_items_permissions_check()`.
fn items_permission(context: &Context, params: &Params) -> Result<(), RestError> {
    if manages_themes(context) {
        return Ok(());
    }
    let active = [(Key::Int(0), text("active"))];
    if params.get("status") == Some(&Value::Array(active.to_vec())) {
        return read_active_theme(context);
    }
    Err(cannot_view(context))
}

/// `get_item_permissions_check()`: the active theme is the one its
/// stylesheet names.
fn item_permission(context: &Context, params: &Params) -> Result<(), RestError> {
    if manages_themes(context) {
        return Ok(());
    }
    let stylesheet = params.get("stylesheet").map(Value::to_php_string);
    if stylesheet == context.option("stylesheet") {
        return read_active_theme(context);
    }
    Err(cannot_view(context))
}

/// Whether the site's theme is an embedded one.
pub(crate) fn bundled(context: &Context) -> bool {
    context.option("stylesheet").as_deref() == Some(context.site.theme().slug().as_bytes())
}

/// The `status` argument as the strings it lists, none when it is not given.
fn statuses(params: &Params) -> Option<Vec<Vec<u8>>> {
    let Some(Value::Array(listed)) = params.get("status") else {
        return None;
    };
    Some(
        listed
            .iter()
            .map(|(_, status)| status.to_php_string())
            .collect(),
    )
}

/// `get_items()`: the embedded themes by name, those whose status
/// (`active` or `inactive`) `status` lists, or all when it is not given.
fn items(context: &Context, params: &Params) -> Result<Response, RestError> {
    let active = context.site.theme().slug();
    let mut slugs: Vec<(&str, Vec<u8>)> = theme::slugs().map(|slug| (slug, name(slug))).collect();
    slugs.sort_by(|a, b| strnatcasecmp(&a.1, &b.1));
    let listed = statuses(params);
    let mut themes = Vec::new();
    for (slug, _) in slugs {
        let status: &[u8] = if slug == active {
            b"active"
        } else {
            b"inactive"
        };
        if listed
            .as_ref()
            .is_some_and(|listed| !listed.iter().any(|one| one == status))
        {
            continue;
        }
        themes.push(prepared(context, params, slug)?.into_data());
    }
    let total = themes.len().to_string();
    let mut response = Response::new(list(themes), 200);
    response.header("X-WP-Total", &total);
    response.header("X-WP-TotalPages", "1");
    Ok(response)
}

/// The `Name` header of the embedded theme `slug`, as `WP_Theme::_name_sort()` reads it.
fn name(slug: &str) -> Vec<u8> {
    let entry = theme::rest_entry(slug).unwrap_or_default();
    let name = entry.iter().find(|(key, _)| key.to_php_string() == b"name");
    let raw = name.and_then(|(_, name)| name.get_str("raw"));
    raw.map(Value::to_php_string).unwrap_or_default()
}

/// `get_item()`.
fn item(context: &Context, params: &Params) -> Result<Response, RestError> {
    if params.text("stylesheet") != context.site.theme().slug().as_bytes() {
        return Err(RestError::not_ported());
    }
    prepared(context, params, context.site.theme().slug())
}

/// The fields given part by part: the headers' `raw` and `rendered`, and
/// each theme support.
const PARTED: [&str; 7] = [
    "author",
    "author_uri",
    "description",
    "name",
    "tags",
    "theme_uri",
    "theme_supports",
];

/// The fields only the active theme has.
const ACTIVE_ONLY: [&[u8]; 3] = [
    b"theme_supports",
    b"default_template_types",
    b"default_template_part_areas",
];

/// `prepare_item_for_response()` of the embedded theme `slug`: the fields
/// wanted, and of those given part by part, the parts wanted.
fn prepared(context: &Context, params: &Params, slug: &str) -> Result<Response, RestError> {
    if !bundled(context) {
        return Err(RestError::not_ported());
    }
    let active = slug == context.site.theme().slug();
    let theme = if active {
        context.site.theme().registered("rest").to_vec()
    } else {
        theme::rest_entry(slug).unwrap_or_default()
    };
    let fields = narrowed(
        params,
        theme.iter().map(|(key, _)| key.to_php_string()).collect(),
    );
    let siteurl = context.option("siteurl").unwrap_or_default();
    let siteurl = String::from_utf8_lossy(&siteurl);
    let kept = theme
        .iter()
        .filter(|(key, _)| active || !ACTIVE_ONLY.contains(&key.to_php_string().as_slice()));
    let data = kept.filter_map(|(key, value)| {
        let name = String::from_utf8_lossy(&key.to_php_string()).into_owned();
        let value = if PARTED.contains(&name.as_str()) {
            let parts = value.as_array().unwrap_or_default().iter();
            let wanted = parts.filter(|(part, _)| {
                let part = String::from_utf8_lossy(&part.to_php_string()).into_owned();
                is_field_included(&format!("{name}.{part}"), &fields)
            });
            Some(Value::Array(wanted.cloned().collect())).filter(|parts| !parts.is_empty())
        } else if name == "status" && !active {
            is_field_included(&name, &fields).then(|| text("inactive"))
        } else {
            is_field_included(&name, &fields).then(|| value.clone())
        }?;
        let value = placed(value, b"%siteurl%", &|path| format!("{siteurl}{path}"));
        Some((key.clone(), value))
    });
    let mut response = Response::new(Value::Array(data.collect()), 200);
    if links_wanted(&fields) {
        let route = format!("/wp/v2/themes/{slug}");
        self_link(context, &mut response, &route);
        response.add_link("collection", context.rest_url("/wp/v2/themes"));
        // The active theme's post is there once the plan has run.
        let post = styles_post(context, slug);
        if let Some(id) = post.or(active.then_some(0)) {
            let styles = context.rest_url(&format!("/wp/v2/global-styles/{id}"));
            response.add_link("https://api.w.org/user-global-styles", styles);
        }
        if active {
            let allow = if context.can("export") {
                vec![text("GET")]
            } else {
                Vec::new()
            };
            response.add_link_with(
                "https://api.w.org/export-theme",
                context.rest_url("/wp-block-editor/v1/export"),
                vec![("targetHints", object([("allow", list(allow))]))],
            );
        }
    }
    Ok(response)
}

/// `get_user_global_styles_post_id()` without the post it creates: the
/// newest published `wp_global_styles` post of the theme `slug`'s `wp_theme` term.
fn styles_post(context: &Context, slug: &str) -> Option<u64> {
    let posts = context.site.posts_of_type("wp_global_styles").into_iter();
    let mut published = posts.filter(|post| post.status == "publish");
    let found = published.find(|post| {
        let terms = context.site.post_terms(post.id, "wp_theme");
        hyscribe_render::site_templates::names_term(&terms, slug.as_bytes())
    });
    found.map(|post| post.id)
}
