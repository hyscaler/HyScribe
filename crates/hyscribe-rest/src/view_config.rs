// SPDX-License-Identifier: AGPL-3.0-or-later

//! `WP_REST_View_Config_Controller`: `/wp/v2/view-config`, the default view
//! configuration of an entity as `wp_get_entity_view_config()` builds it
//! and core's `get_entity_view_config_{$kind}_{$name}` filters (priority 1)
//! shape it. Answered as core 7.2 answers, for the `view` and `edit`
//! contexts alike.

use hyscribe_model::{TermOrder, TermQuery};
use hyscribe_phpser::strnatcasecmp;
use hyscribe_phpser::{Key, Value, json_decode};
use hyscribe_render::template_types::named_areas;

use crate::editor::patterns::registered_categories;
use crate::entities::capability;
use crate::request::{Arg, Params, Sanitize, arg};
use crate::response::{Response, RestError, list, object, text};
use crate::templates::query::{Kind, Query, templates};
use crate::templates::{author_text, original_source};
use crate::{Context, Endpoint};

const ROUTE: &str = "/wp/v2/view-config";

/// `WP_View_Config_Data::LATEST_VERSION`.
const VERSION: i64 = 1;

const DEFAULT_VIEW: &str = r#"{"type":"table","filters":[],"sort":{"field":"title","direction":"asc"},"perPage":20,"fields":["author","status"],"titleField":"title"}"#;

const DEFAULT_LAYOUTS: &str = r#"{"table":{},"grid":{},"list":{}}"#;

/// `_wp_get_default_posttype_form()`.
const POST_TYPE_FORM: &str = r#"{"layout":{"type":"panel"},"fields":[{"id":"featured_media","layout":{"type":"regular","labelPosition":"none"}},{"id":"post-content-info","layout":{"type":"regular","labelPosition":"none"}},{"id":"excerpt","layout":{"type":"panel","labelPosition":"top","showPlaceholderIfEmpty":true}},{"id":"status","label":"Status","layout":{"type":"panel","summary":"status"},"children":[{"id":"status","layout":{"type":"regular","labelPosition":"none"}},"scheduled_date","password","sticky"]},{"id":"date","layout":{"type":"panel","summary":"publish_date"}},"slug",{"id":"author","layout":{"type":"panel","showPlaceholderIfEmpty":true}},"template",{"id":"discussion","label":"Discussion","layout":{"type":"panel","summary":"discussion"},"children":[{"id":"comment_status","layout":{"type":"regular","labelPosition":"none"}},"ping_status"]},"parent","format","revisions"]}"#;

const PAGE_VIEW: &str = r#"{"type":"list","filters":[],"perPage":20,"sort":{"field":"title","direction":"asc"},"showLevels":true,"titleField":"title","mediaField":"featured_media","fields":["author","status"]}"#;

const PAGE_LAYOUTS: &str =
    r#"{"table":{"layout":{"styles":{"author":{"align":"start"}}}},"grid":{},"list":{}}"#;

const BLOCK_VIEW: &str = r#"{"type":"grid","perPage":20,"titleField":"title","mediaField":"preview","fields":["sync-status"],"filters":[],"layout":{"badgeFields":["sync-status"]}}"#;

const BLOCK_LAYOUTS: &str = r#"{"table":{"layout":{"styles":{"author":{"width":"1%","align":"start"}}}},"grid":{"layout":{"badgeFields":["sync-status"]}}}"#;

const BLOCK_FORM: &str = r#"{"layout":{"type":"panel"},"fields":[{"id":"excerpt","layout":{"type":"panel","labelPosition":"top","showPlaceholderIfEmpty":true}},{"id":"post-content-info","layout":{"type":"regular","labelPosition":"none"}},"sync-status","revisions"]}"#;

const PART_VIEW: &str = r#"{"type":"grid","perPage":20,"titleField":"title","mediaField":"preview","fields":["author"],"filters":[],"layout":{}}"#;

const PART_LAYOUTS: &str =
    r#"{"table":{"layout":{"styles":{"author":{"width":"1%"}}}},"grid":{"layout":{}}}"#;

const PART_FORM: &str = r#"{"layout":{"type":"panel"},"fields":[{"id":"last_edited_date","layout":{"type":"panel","labelPosition":"none"}},"revisions"]}"#;

const TEMPLATE_VIEW: &str = r#"{"type":"grid","perPage":20,"sort":{"field":"title","direction":"asc"},"titleField":"title","descriptionField":"description","mediaField":"preview","fields":["author"],"filters":[],"showMedia":true}"#;

const TEMPLATE_LAYOUTS: &str =
    r#"{"table":{"showMedia":false},"grid":{"showMedia":true},"list":{"showMedia":false}}"#;

const TEMPLATE_FORM: &str = r#"{"layout":{"type":"panel"},"fields":[{"id":"description","layout":{"type":"panel","labelPosition":"top","showPlaceholderIfEmpty":true}},{"id":"description_readonly","layout":{"type":"regular","labelPosition":"none"}},{"id":"reading_settings","layout":{"type":"regular","labelPosition":"none"}},{"id":"last_edited_date","layout":{"type":"panel","labelPosition":"none"}},"revisions","posts_page_title","posts_per_page","default_comment_status"]}"#;

const ATTACHMENT_FORM: &str = r#"{"layout":{"type":"panel"},"fields":[{"id":"title","layout":{"type":"regular","labelPosition":"top"}},{"id":"alt_text","layout":{"type":"regular","labelPosition":"top"}},{"id":"caption","layout":{"type":"regular","labelPosition":"top"}},{"id":"description","layout":{"type":"regular","labelPosition":"top"}},"date",{"id":"author","layout":{"type":"panel","showPlaceholderIfEmpty":true}},"filename","mime_type","filesize","media_dimensions","attached_to"]}"#;

const SITE_FORM: &str = r#"{"layout":{"type":"regular","labelPosition":"top"},"fields":["title","description","site_logo","site_icon"]}"#;

/// The page's status views, after the view of all pages.
const PAGE_STATUSES: [(&str, &str, &str); 5] = [
    ("Published", "published", "publish"),
    ("Scheduled", "future", "future"),
    ("Drafts", "drafts", "draft"),
    ("Pending", "pending", "pending"),
    ("Private", "private", "private"),
];

/// The areas the view lists first, in this order.
const AREA_ORDER: [&[u8]; 5] = [
    b"header",
    b"footer",
    b"sidebar",
    b"navigation-overlay",
    b"uncategorized",
];

/// The endpoints of the route `regex`, if this one.
pub(crate) fn endpoints(regex: &str) -> Option<Vec<Endpoint>> {
    if regex != ROUTE {
        return None;
    }
    let required = |name| {
        arg(
            name,
            r#"{"type":"string","required":true}"#,
            true,
            Sanitize::Schema,
        )
    };
    let args: Vec<Arg> = vec![required("kind"), required("name")];
    Some(vec![Endpoint {
        args,
        permission,
        callback: Some(items),
    }])
}

fn permission(context: &Context, params: &Params) -> Result<(), RestError> {
    let Some(cap) = capability(context, &params.text("kind"), &params.text("name")) else {
        let message = "Invalid entity kind or name.";
        return Err(RestError::status(
            "rest_view_config_invalid_entity",
            message,
            404,
        ));
    };
    if context.can(&cap) {
        return Ok(());
    }
    Err(context.forbidden(
        "rest_cannot_read",
        "Sorry, you are not allowed to read view config.",
    ))
}

fn json(source: &str) -> Value {
    json_decode(source.as_bytes()).unwrap_or_default()
}

fn pair(key: &str, value: Value) -> (Key, Value) {
    (Key::String(key.as_bytes().to_vec()), value)
}

/// The `filters` of a view: one locked filter.
fn locked(field: &str, operator: &str, value: &str) -> Value {
    let filter = object([
        ("field", text(field)),
        ("operator", text(operator)),
        ("value", text(value)),
        ("isLocked", Value::Bool(true)),
    ]);
    list(vec![filter])
}

/// A view of locked filters alone.
fn locked_filter(field: &str, operator: &str, value: &str) -> Value {
    object([("filters", locked(field, operator, value))])
}

/// A `view_list` entry of `title`, `slug` and an optional `view`.
fn view(title: impl Into<Vec<u8>>, slug: impl Into<Vec<u8>>, view: Option<Value>) -> Value {
    entry(title.into(), slug.into(), view)
}

fn entry(title: Vec<u8>, slug: Vec<u8>, view: Option<Value>) -> Value {
    let mut entry = vec![pair("title", text(title)), pair("slug", text(slug))];
    entry.extend(view.map(|view| pair("view", view)));
    Value::Array(entry)
}

/// The four keys `WP_View_Config_Data` keeps.
struct Config {
    default_view: Value,
    default_layouts: Value,
    view_list: Vec<Value>,
    form: Value,
}

/// `wp_get_entity_view_config()`.
fn config(context: &Context, kind: &[u8], name: &str) -> Result<Config, RestError> {
    let label = (kind == b"postType")
        .then(|| {
            context
                .catalog()
                .post_type(name)
                .and_then(|fields| fields.get_path(&["labels", "all_items"]))
                .and_then(Value::as_bytes)
                .filter(|label| !label.is_empty())
        })
        .flatten();
    let all_items = label.map_or_else(
        || "All items".to_string(),
        |label| String::from_utf8_lossy(label).into_owned(),
    );
    let mut config = Config {
        default_view: json(DEFAULT_VIEW),
        default_layouts: json(DEFAULT_LAYOUTS),
        view_list: vec![view(all_items, "all", None)],
        form: if kind == b"postType" {
            json(POST_TYPE_FORM)
        } else {
            Value::Array(Vec::new())
        },
    };
    match (kind, name) {
        (b"postType", "page") => page(&mut config),
        (b"postType", "wp_block") => pattern(context, &mut config),
        (b"postType", "wp_template_part") => part(&mut config),
        (b"postType", "wp_template") => template(context, &mut config)?,
        (b"postType", "attachment") => config.form = json(ATTACHMENT_FORM),
        (b"root", "site") => config.form = json(SITE_FORM),
        _ => {}
    }
    Ok(config)
}

/// `_wp_get_entity_view_config_posttype_page()`.
fn page(config: &mut Config) {
    config.default_view = json(PAGE_VIEW);
    config.default_layouts = json(PAGE_LAYOUTS);
    for (title, slug, status) in PAGE_STATUSES {
        let filters = locked_filter("status", "isAny", status);
        config.view_list.push(view(title, slug, Some(filters)));
    }
    let trash = [
        pair("type", text("table")),
        pair("layout", json(r#"{"styles":{"author":{"align":"start"}}}"#)),
        pair("filters", locked("status", "isAny", "trash")),
    ];
    config
        .view_list
        .push(view("Trash", "trash", Some(Value::Array(trash.to_vec()))));
}

/// `_wp_get_entity_view_config_posttype_wp_block()`.
fn pattern(context: &Context, config: &mut Config) {
    config.default_view = json(BLOCK_VIEW);
    config.default_layouts = json(BLOCK_LAYOUTS);
    config.form = json(BLOCK_FORM);
    config.view_list = vec![
        view("All patterns", "all-patterns", None),
        view("Site patterns", "my-patterns", None),
    ];
    let mut categories: Vec<(Vec<u8>, Option<Vec<u8>>)> = Vec::new();
    // `$categories[ $name ] = $label`: a repeated name keeps its place.
    fn put(
        categories: &mut Vec<(Vec<u8>, Option<Vec<u8>>)>,
        slug: Vec<u8>,
        label: Option<Vec<u8>>,
    ) {
        match categories.iter_mut().find(|(known, _)| *known == slug) {
            Some(known) => known.1 = label,
            None => categories.push((slug, label)),
        }
    }
    for (slug, label) in registered_categories(context) {
        put(&mut categories, slug, label);
    }
    let mut labels = categories.iter();
    if !labels.any(|(slug, label)| slug == b"uncategorized" && label.is_some()) {
        let label = Some(b"Uncategorized".to_vec());
        put(&mut categories, b"uncategorized".to_vec(), label);
    }
    let user = TermQuery {
        taxonomy: "wp_pattern_category".into(),
        order: Some((TermOrder::Name, false)),
        ..TermQuery::default()
    };
    for term in context.site.terms(&user) {
        put(&mut categories, term.slug, Some(term.name));
    }
    let label = |category: &(_, Option<Vec<u8>>)| category.1.clone().unwrap_or_default();
    categories.sort_by(|a, b| strnatcasecmp(&label(a), &label(b)));
    config
        .view_list
        .extend(categories.into_iter().map(|(slug, label)| match label {
            Some(label) => view(label, slug, None),
            None => Value::Array(vec![pair("slug", text(slug))]),
        }));
}

/// `_wp_get_entity_view_config_posttype_wp_template_part()`.
fn part(config: &mut Config) {
    config.default_view = json(PART_VIEW);
    config.default_layouts = json(PART_LAYOUTS);
    config.form = json(PART_FORM);
    config.view_list = vec![view("All template parts", "all-parts", None)];
    let areas = named_areas();
    // The last of an area named twice, as PHP keeps it by its place.
    let first = AREA_ORDER.iter();
    let first = first.filter_map(|name| areas.iter().rfind(|known| known.area == *name));
    let others = areas.iter();
    let others = others.filter(|known| !AREA_ORDER.contains(&&known.area[..]));
    for known in first.chain(others) {
        let name = String::from_utf8_lossy(&known.area).into_owned();
        let locked = locked_filter("area", "is", &name);
        let shown = view(known.text("label"), known.area.clone(), Some(locked));
        config.view_list.push(shown);
    }
}

/// `_wp_get_entity_view_config_posttype_wp_template()`: a view for each
/// author of the templates, the registered sources before the users.
fn template(context: &Context, config: &mut Config) -> Result<(), RestError> {
    config.default_view = json(TEMPLATE_VIEW);
    config.default_layouts = json(TEMPLATE_LAYOUTS);
    config.form = json(TEMPLATE_FORM);
    config.view_list = vec![view("All templates", "all", None)];
    let found = templates(context, &Query::default(), Kind::Template)?;
    let mut seen: Vec<Vec<u8>> = Vec::new();
    let (mut registered, mut users) = (Vec::new(), Vec::new());
    for template in &found {
        let source = original_source(template);
        let author = author_text(context, template);
        if author.is_empty() || seen.contains(&author) {
            continue;
        }
        let shown = String::from_utf8_lossy(&author).into_owned();
        let entry = view(
            author.clone(),
            author.clone(),
            Some(locked_filter("author", "is", &shown)),
        );
        seen.push(author);
        if source == "user" {
            users.push(entry);
        } else {
            registered.push(entry);
        }
    }
    config.view_list.extend(registered);
    config.view_list.extend(users);
    Ok(())
}

/// Empty arrays the schema types as objects become objects: every one but
/// the lists `filters`, `fields`, `children`, `badgeFields` and
/// `view_list`, as `wp_prepare_json_value_for_client()` casts them.
fn objects(value: Value, key: &str) -> Value {
    const LISTS: [&str; 5] = ["filters", "fields", "children", "badgeFields", "view_list"];
    match value {
        Value::Array(entries) if entries.is_empty() && !LISTS.contains(&key) => Value::Object {
            class: b"stdClass".to_vec(),
            properties: Vec::new(),
        },
        Value::Array(entries) => Value::Array(
            entries
                .into_iter()
                .map(|(entry_key, entry)| {
                    // A list's members are not named by their own index.
                    let name = match &entry_key {
                        Key::Int(_) => String::new(),
                        named => String::from_utf8_lossy(&named.to_php_string()).into_owned(),
                    };
                    (entry_key, objects(entry, &name))
                })
                .collect(),
        ),
        value => value,
    }
}

/// `get_items()`.
fn items(context: &Context, params: &Params) -> Result<Response, RestError> {
    let (kind, name) = (params.text("kind"), params.text("name"));
    let found = config(context, &kind, &String::from_utf8_lossy(&name))?;
    let body = object([
        ("kind", text(kind)),
        ("name", text(name)),
        ("version", Value::Int(VERSION)),
        ("default_view", objects(found.default_view, "default_view")),
        (
            "default_layouts",
            objects(found.default_layouts, "default_layouts"),
        ),
        ("view_list", objects(list(found.view_list), "view_list")),
        ("form", objects(found.form, "form")),
    ]);
    Ok(Response::new(body, 200))
}
