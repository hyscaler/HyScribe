// SPDX-License-Identifier: AGPL-3.0-or-later

//! `WP_REST_Menu_Items_Controller::prepare_item_for_response()`: a classic
//! menu's item as `wp_setup_nav_menu_item()` sets it up.

use hyscribe_kses::strip_tags;
use hyscribe_model::{Post, TermQuery};
use hyscribe_phpser::{Key, Value, absint};
use hyscribe_render::formatting::{CORE_SHORTCODE_TAGS, wptexturize};
use hyscribe_render::link::item_route;
use hyscribe_render::post::{admin_title, sanitize_html_class, title_filters};
use hyscribe_render::wp_trim_words;

use super::prepare::{actions, links, properties};
use super::{Kind, meta};
use crate::Context;
use crate::fields::{Properties, fields_for_response, item_response, links_wanted};
use crate::request::Params;
use crate::response::{Response, int, list, text};

const ALL: &[&str] = &["view", "edit", "embed"];

/// The schema's properties and their contexts.
pub(super) const PROPERTIES: &Properties = &[
    ("title", ALL),
    ("id", ALL),
    ("type_label", ALL),
    ("type", ALL),
    ("status", ALL),
    ("parent", ALL),
    ("attr_title", ALL),
    ("classes", ALL),
    ("description", ALL),
    ("menu_order", ALL),
    ("object", ALL),
    ("object_id", ALL),
    ("target", ALL),
    ("url", ALL),
    ("xfn", ALL),
    ("invalid", ALL),
    ("menus", &["view", "edit"]),
    ("meta", &["view", "edit"]),
];

const TITLE: &Properties = &[("raw", &["edit"]), ("rendered", ALL)];

/// A menu item set up: what it links to and how it shows.
#[derive(Default)]
pub(super) struct Item {
    pub(super) kind: Vec<u8>,
    pub(super) object: Vec<u8>,
    pub(super) object_id: Vec<u8>,
    type_label: Vec<u8>,
    /// Empty where an archive's post type is not registered.
    pub(super) title: Option<Vec<u8>>,
    /// `false` where there is no link.
    pub(super) url: Option<Vec<u8>>,
    invalid: bool,
}

/// What a registered type's or taxonomy's labels give an item.
struct Labels {
    singular: Vec<u8>,
    archives: Vec<u8>,
}

impl Labels {
    fn of(labels: &Value) -> Labels {
        let label = |name| labels.get_str(name).map(Value::to_php_string);
        Labels {
            singular: label("singular_name").unwrap_or_default(),
            archives: label("archives").unwrap_or_default(),
        }
    }
}

/// The post types core registers and does not show in REST: their
/// `singular_name` and `archives` labels.
const HIDDEN_TYPES: &[(&str, &str, &str)] = &[
    ("revision", "Revision", "Revisions"),
    ("custom_css", "Custom CSS", "Custom CSS"),
    ("customize_changeset", "Changeset", "All Changesets"),
    ("oembed_cache", "oEmbed Response", "oEmbed Responses"),
    ("user_request", "User Request", "User Requests"),
];

/// The taxonomies core registers and does not show in REST: their
/// `singular_name`.
const HIDDEN_TAXONOMIES: &[(&str, &str)] = &[
    ("link_category", "Link Category"),
    ("post_format", "Format"),
    ("wp_theme", "Theme"),
    ("wp_template_part_area", "Template Part Area"),
];

/// `get_post_type_object( $name )->labels`, none for a type not registered.
fn type_labels(context: &Context, name: &str) -> Option<Labels> {
    let catalog = context.catalog();
    if let Some(fields) = catalog.post_type(name) {
        return fields.get_str("labels").map(Labels::of);
    }
    if let Some(labels) = catalog.hidden_type_labels(name) {
        return Some(Labels::of(&labels));
    }
    let core = HIDDEN_TYPES.iter().find(|(hidden, ..)| *hidden == name);
    core.map(|(_, singular, archives)| Labels {
        singular: singular.as_bytes().to_vec(),
        archives: archives.as_bytes().to_vec(),
    })
}

/// Whether `get_post_type_object( $name )` finds a type.
pub(super) fn type_exists(context: &Context, name: &str) -> bool {
    type_labels(context, name).is_some()
}

/// `get_taxonomy( $name )->labels->singular_name`, none for a taxonomy not
/// registered.
fn taxonomy_label(context: &Context, name: &str) -> Option<Vec<u8>> {
    let catalog = context.catalog();
    let shown = catalog.taxonomy(name);
    if let Some(fields) = shown {
        return fields
            .get_str("labels")
            .map(|labels| Labels::of(labels).singular);
    }
    if let Some(labels) = catalog.hidden_taxonomy_labels(name) {
        return Some(Labels::of(&labels).singular);
    }
    let core = HIDDEN_TAXONOMIES.iter().find(|(hidden, _)| *hidden == name);
    core.map(|(_, singular)| singular.as_bytes().to_vec())
}

/// A post meta value as text, `''` when not stored.
pub(super) fn stored(context: &Context, post: &Post, key: &str) -> Vec<u8> {
    context.site.post_meta(post.id, key).unwrap_or_default()
}

/// What the filters of an item's description and title attribute leave of
/// `text`.
pub(super) fn filtered(text: &[u8]) -> Vec<u8> {
    strip_tags(&wptexturize(text, &CORE_SHORTCODE_TAGS))
}

/// The item's `description`: its content trimmed and filtered.
pub(super) fn description(post: &Post) -> Vec<u8> {
    filtered(&wp_trim_words(&post.content, 200, b"&hellip;"))
}

/// `wp_setup_nav_menu_item()` of a `nav_menu_item` post, without the post
/// states only the admin loads.
pub(super) fn setup(context: &Context, post: &Post) -> Item {
    let mut item = Item {
        kind: stored(context, post, "_menu_item_type"),
        object: stored(context, post, "_menu_item_object"),
        object_id: stored(context, post, "_menu_item_object_id"),
        ..Item::default()
    };
    let object = String::from_utf8_lossy(&item.object).into_owned();
    let id = absint(&Value::String(item.object_id.clone()));
    let no_title = format!(
        "#{} (no title)",
        Value::String(item.object_id.clone()).to_int()
    );
    let original = match item.kind.as_slice() {
        b"post_type" => {
            match type_labels(context, &object) {
                Some(labels) => item.type_label = labels.singular,
                None => (item.type_label, item.invalid) = (item.object.clone(), true),
            }
            let found = context.site.post(id);
            item.invalid |= found.as_ref().is_none_or(|found| found.status == "trash");
            item.url = Some(Vec::new());
            found.map(|found| {
                item.url = Some(crate::posts::link(context, &found));
                admin_title(&found)
            })
        }
        b"taxonomy" => {
            match taxonomy_label(context, &object) {
                Some(label) => item.type_label = label,
                None => (item.type_label, item.invalid) = (item.object.clone(), true),
            }
            let query = TermQuery {
                taxonomy: object.clone(),
                include: vec![id],
                ..TermQuery::default()
            };
            let found = context.site.terms(&query).into_iter().next();
            item.invalid |= found.is_none();
            item.url = Some(Vec::new());
            found.map(|term| {
                item.url = Some(context.site.term_link(&object, &term).into_bytes());
                term.name
            })
        }
        b"post_type_archive" => {
            item.type_label = b"Post Type Archive".to_vec();
            item.url = hyscribe_render::post_type_archive_url(context.site.reads(), &object);
            // Where the type is gone `wp_setup_nav_menu_item()` leaves `title`
            // unset, which the post reads as the empty meta value `''`.
            item.title = Some(Vec::new());
            match type_labels(context, &object) {
                Some(labels) => {
                    let own = &post.title;
                    item.title = Some(if own.is_empty() {
                        labels.archives
                    } else {
                        own.clone()
                    });
                }
                None => item.invalid = true,
            }
            return item;
        }
        _ => {
            item.type_label = b"Custom Link".to_vec();
            item.url = Some(stored(context, post, "_menu_item_url"));
            item.title = Some(post.title.clone());
            return item;
        }
    };
    let original = original.filter(|title| !title.is_empty());
    item.title = Some(if post.title.is_empty() {
        original.unwrap_or_else(|| no_title.into_bytes())
    } else {
        post.title.clone()
    });
    item
}

/// `prepare_item_for_response()`.
pub(super) fn prepare(context: &Context, params: &Params, post: &Post) -> Response {
    let item = setup(context, post);
    // `get_the_terms()` is false for an item in no menu, which leaves the
    // field out.
    let menus = context.site.post_terms(post.id, "nav_menu");
    let mut wanted = fields_for_response(params, properties(Kind::MenuItem));
    wanted.retain(|field| !menus.is_empty() || field != b"menus");
    let shown = params.context();
    let title = || {
        let parts = [
            ("raw", item.title.clone().map_or(Value::Null, text)),
            (
                "rendered",
                text(title_filters(
                    item.title.as_deref().unwrap_or_default(),
                    post.id.cast_signed(),
                )),
            ),
        ];
        let parts = parts.into_iter().filter(|(name, _)| {
            let field = format!("title.{name}");
            crate::fields::is_field_included(&field, &wanted)
        });
        let parts = parts.map(|(name, value)| (Key::String(name.as_bytes().to_vec()), value));
        let parts = crate::fields::filter_by_context(parts.collect(), TITLE, &shown);
        Value::Array(parts)
    };
    let classes = || match meta(context, post.id, "_menu_item_classes") {
        Some(Value::Array(classes)) => Value::Array(classes),
        found => list(vec![found.unwrap_or_else(|| text(""))]),
    };
    let xfn = || {
        let xfn = stored(context, post, "_menu_item_xfn");
        let classes = xfn.split(|&b| b == b' ');
        list(
            classes
                .map(|class| text(sanitize_html_class(class, b"")))
                .collect(),
        )
    };
    let menu = || menus.first().map_or(Value::Int(0), |menu| int(menu.id));
    let parent = || Value::String(stored(context, post, "_menu_item_menu_item_parent")).to_int();
    let fields: [(&str, &dyn Fn() -> Value); 18] = [
        ("id", &|| int(post.id)),
        ("title", &title),
        ("status", &|| text(post.status.clone())),
        ("url", &|| item.url.clone().map_or(Value::Bool(false), text)),
        ("attr_title", &|| text(filtered(&post.excerpt))),
        ("description", &|| text(description(post))),
        ("type", &|| text(item.kind.clone())),
        ("type_label", &|| text(item.type_label.clone())),
        ("object", &|| text(item.object.clone())),
        ("object_id", &|| {
            int(absint(&Value::String(item.object_id.clone())))
        }),
        ("parent", &|| Value::Int(parent())),
        ("menu_order", &|| Value::Int(post.menu_order)),
        ("target", &|| {
            text(stored(context, post, "_menu_item_target"))
        }),
        ("classes", &classes),
        ("xfn", &xfn),
        ("invalid", &|| Value::Bool(item.invalid)),
        ("meta", &|| Value::Array(Vec::new())),
        ("menus", &menu),
    ];
    let mut response = item_response(&fields, &wanted, PROPERTIES, &shown);
    if links_wanted(&wanted) {
        links(context, Kind::MenuItem, post, &mut response);
        object_link(context, &item, &mut response);
        actions(context, params, Kind::MenuItem, post, &mut response);
    }
    response
}

/// The `https://api.w.org/menu-item-object` link to the post or term the
/// item links to, if shown in REST.
fn object_link(context: &Context, item: &Item, response: &mut Response) {
    let id = absint(&Value::String(item.object_id.clone()));
    let route = match item.kind.as_slice() {
        b"post_type" => context.site.post(id).and_then(|post| {
            let route = crate::types::items_route(&post.post_type)?;
            Some((route, post.post_type))
        }),
        // `get_term()` of the ID alone, in whichever taxonomy has it.
        b"taxonomy" => {
            let names = crate::taxonomies::taxonomies().iter();
            let mut names =
                names.map(|(name, _)| String::from_utf8_lossy(&name.to_php_string()).into_owned());
            let has = |name: &String| {
                let query = TermQuery {
                    taxonomy: name.clone(),
                    include: vec![id],
                    ..TermQuery::default()
                };
                !context.site.terms(&query).is_empty()
            };
            names
                .find(has)
                .filter(|name| crate::taxonomies::shown(name).is_some())
                .map(|name| (crate::terms::terms_route(&name), name))
        }
        _ => None,
    };
    let Some((route, ty)) = route.filter(|_| id != 0) else {
        return;
    };
    let kind = String::from_utf8_lossy(&item.kind).into_owned();
    let attributes = vec![(kind.as_str(), text(ty)), ("embeddable", Value::Bool(true))];
    let href = context.rest_url(&item_route(&route, id));
    response.add_link_with("https://api.w.org/menu-item-object", href, attributes);
}
