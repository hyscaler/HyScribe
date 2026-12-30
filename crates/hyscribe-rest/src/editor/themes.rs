// SPDX-License-Identifier: AGPL-3.0-or-later

//! `WP_REST_Themes_Controller`: `/wp/v2/themes`, which lists the embedded
//! themes, as `reference/rest/registered.php` exports them, and the classic
//! themes installed as packages, read from their files; and
//! `/wp/v2/themes/<stylesheet>`. The active theme's links name its
//! `wp_global_styles` post, which reading them creates when there is none,
//! as a write plan the answer is made after; an inactive theme's link names
//! the post it has, and it has no theme supports, template types or part
//! areas.

use hyscribe_phpser::{Key, Value};
use hyscribe_render::template_types::part_areas;
use hyscribe_render::theme::headers::Headers;
use hyscribe_render::theme::{self, Theme};

use crate::fields::{is_field_included, links_wanted, narrowed};
use crate::posts::write::{Outcome, Plan, Write, Writing};
use crate::request::{Arg, Params, Sanitize};
use crate::response::{Response, RestError, list, object, text};
use crate::schema::sanitize_value_from_schema;
use crate::types::can_edit_any;
use crate::{Context, Endpoint, PackagedTheme, descriptions, placed, self_link};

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

/// The plan of a read: the post it creates, for the active theme served
/// when its links are wanted and the site has none, else nothing.
fn plan(context: &Context, params: &Params) -> Result<Plan, RestError> {
    let asked = if params.route == ITEM_ROUTE {
        params.text("stylesheet") == context.site.theme().slug().as_bytes()
    } else {
        statuses(params).is_none_or(|listed| listed.iter().any(|status| status == b"active"))
    };
    let creates = asked
        && served(context)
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

/// Whether the site's theme is the one read here, an embedded theme or the
/// active package, and not one the site does not have.
pub(crate) fn served(context: &Context) -> bool {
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

/// `get_items()`: the themes, those whose status (`active` or
/// `inactive`) `status` lists, or all when it is not given.
fn items(context: &Context, params: &Params) -> Result<Response, RestError> {
    let active = context.site.theme().slug();
    let listed = statuses(params);
    let mut themes = Vec::new();
    for theme in installed(context) {
        let status: &[u8] = if theme.slug() == active {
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
        themes.push(prepared(context, params, &theme)?.into_data());
    }
    let total = themes.len().to_string();
    let mut response = Response::new(list(themes), 200);
    response.header("X-WP-Total", &total);
    response.header("X-WP-TotalPages", "1");
    Ok(response)
}

/// An installed theme.
enum Installed {
    Embedded(&'static str),
    Packaged(PackagedTheme, Box<Headers>),
}

impl Installed {
    fn slug(&self) -> &str {
        match self {
            Installed::Embedded(slug) => slug,
            Installed::Packaged(theme, _) => &theme.slug,
        }
    }
}

/// `wp_get_themes()`, in the order of their `style.css`'s paths: the embedded
/// themes, and the packages but a child whose parent is not installed.
fn installed(context: &Context) -> Vec<Installed> {
    let packages = context.site.packaged_themes().into_iter();
    let packages: Vec<_> = packages
        .map(|theme| (Headers::read(&theme.slug, &theme.style), theme))
        .collect();
    let slugs: Vec<String> = packages
        .iter()
        .map(|(_, at)| at.slug.clone())
        .chain(theme::slugs().map(str::to_owned))
        .collect();
    let whole = packages
        .into_iter()
        .filter(|(headers, _)| slugs.contains(&headers.template));
    let whole = whole.map(|(headers, theme)| Installed::Packaged(theme, Box::new(headers)));
    let mut themes: Vec<Installed> = theme::slugs()
        .map(Installed::Embedded)
        .chain(whole)
        .collect();
    themes.sort_by_key(|theme| format!("{}/", theme.slug()));
    themes
}

/// `get_item()`.
fn item(context: &Context, params: &Params) -> Result<Response, RestError> {
    let asked = params.text("stylesheet");
    let mut themes = installed(context).into_iter();
    let found = themes.find(|theme| theme.slug().as_bytes() == asked);
    let theme =
        found.ok_or_else(|| RestError::status("rest_theme_not_found", "Theme not found.", 404))?;
    prepared(context, params, &theme)
}

/// The fields of the package `theme`, those of the active theme read from
/// `active`, its setup run.
fn packaged_entry(
    theme: &PackagedTheme,
    headers: &Headers,
    active: Option<&Theme>,
) -> Vec<(Key, Value)> {
    let marked = |raw: Value, rendered: Vec<u8>| {
        object([("raw", raw), ("rendered", Value::String(rendered))])
    };
    let string = |bytes: &[u8]| Value::String(bytes.to_vec());
    let folder = |slug: &str| format!("%siteurl%/wp-content/themes/{slug}");
    let screenshot = theme.screenshot.map_or_else(String::new, |extension| {
        format!("{}/screenshot.{extension}", folder(&theme.slug))
    });
    let uri = |uri: &[u8]| marked(string(uri), hyscribe_kses::esc_url(uri));
    let tags = headers.tags.iter();
    let tags = tags.map(|(at, tag)| (Key::Int(*at), text(tag.as_str())));
    let names: Vec<&str> = headers.tags.iter().map(|(_, tag)| tag.as_str()).collect();
    let mut fields = vec![
        ("stylesheet", text(theme.slug.as_str())),
        ("template", text(headers.template.as_str())),
        ("requires_php", string(&headers.requires_php)),
        ("requires_wp", string(&headers.requires_wp)),
        ("textdomain", string(&headers.text_domain)),
        ("version", string(&headers.version)),
        ("screenshot", text(screenshot)),
        (
            "author",
            marked(string(&headers.author), headers.shown_author()),
        ),
        ("author_uri", uri(&headers.author_uri)),
        (
            "description",
            marked(string(&headers.description), headers.shown_description()),
        ),
        ("name", marked(string(&headers.name), headers.shown_name())),
        (
            "tags",
            marked(Value::Array(tags.collect()), names.join(", ").into_bytes()),
        ),
        ("theme_uri", uri(&headers.theme_uri)),
        ("status", text("active")),
    ];
    fields.extend(active.map(|theme| ("theme_supports", theme_supports(theme))));
    fields.extend([
        (
            "is_block_theme",
            Value::Bool(theme::template_of(&headers.template).is_some()),
        ),
        ("stylesheet_uri", text(folder(&theme.slug))),
        ("template_uri", text(folder(&headers.template))),
    ]);
    if let Some(theme) = active {
        let rest = theme.registered("rest").iter();
        let types = rest.map(|(_, types)| ("default_template_types", types.clone()));
        fields.extend(types);
        fields.push(("default_template_part_areas", part_areas()));
    }
    let named = |(name, value): (&str, Value)| (Key::String(name.as_bytes().to_vec()), value);
    fields.into_iter().map(named).collect()
}

/// `theme_supports`: each feature registered for REST as its schema takes
/// what the theme declares, or its default.
fn theme_supports(theme: &Theme) -> Value {
    let path = [
        "/wp/v2/themes",
        "schema",
        "properties",
        "theme_supports",
        "properties",
    ];
    let features = descriptions().get_path(&path).and_then(Value::as_array);
    let features = features.unwrap_or_default().iter();
    let prepared = features.filter_map(|(name, schema)| {
        let formats = name.to_php_string() == b"formats";
        let feature = if formats {
            "post-formats".into()
        } else {
            String::from_utf8_lossy(&name.to_php_string()).into_owned()
        };
        let Some(support) = theme.support(&feature) else {
            let default = schema.get_str("default");
            return default.map(|default| (name.clone(), default.clone()));
        };
        let first = support.get(&Key::Int(0)).unwrap_or(support);
        let value = if formats {
            let declared = first.as_array().unwrap_or_default().iter();
            let declared = declared.map(|(_, format)| format.clone());
            let formats = std::iter::once(text("standard")).chain(declared);
            Some(list(formats.collect()))
        } else if schema.get_str("type").and_then(Value::as_bytes) == Some(b"boolean") {
            Some(Value::Bool(true))
        } else {
            // One the schema refuses is left out.
            sanitize_value_from_schema(first, schema, &feature).ok()
        };
        value.map(|value| (name.clone(), value))
    });
    Value::Array(prepared.collect())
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

/// `prepare_item_for_response()` of the theme `of`: the fields wanted, and
/// of those given part by part, the parts wanted.
fn prepared(context: &Context, params: &Params, of: &Installed) -> Result<Response, RestError> {
    if !served(context) {
        return Err(RestError::not_ported());
    }
    let slug = of.slug();
    let active = Some(context.site.theme()).filter(|theme| theme.slug() == slug);
    let theme = match (of, active) {
        (Installed::Packaged(theme, headers), active) => packaged_entry(theme, headers, active),
        (Installed::Embedded(_), Some(active)) => {
            let mut fields = active.registered("rest").to_vec();
            for (name, value) in &mut fields {
                // As exported but for the areas an extension adds.
                if name.to_php_string() == b"default_template_part_areas" {
                    *value = part_areas();
                }
            }
            fields
        }
        (Installed::Embedded(slug), None) => theme::rest_entry(slug).unwrap_or_default(),
    };
    let block_theme = active.is_some_and(Theme::is_block_theme);
    let active = active.is_some();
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
        if block_theme {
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
