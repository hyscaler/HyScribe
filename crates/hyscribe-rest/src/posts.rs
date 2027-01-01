// SPDX-License-Identifier: AGPL-3.0-or-later

//! `WP_REST_Posts_Controller` for posts and pages: `/wp/v2/posts`,
//! `/wp/v2/pages` and their single items, and for the types whose
//! controllers extend it. Writes are planned in `write`; those of a type not
//! ported answer 501, but their permission checks give `Allow` and
//! `targetHints`.

pub(crate) mod args;
mod menu_items;
pub(crate) mod menu_write;
pub(crate) mod meta;
pub(crate) mod prepare;
mod tax;
pub(crate) mod write;

use hyscribe_model::hooks::revisions_enabled;
use hyscribe_model::{
    Clause, Comparison, DateCheck, DateColumn, DateTest, FormatFilter, Group, OrderBy, Post,
    PostQuery, ProtectedPosts, StatusFilter,
};
use hyscribe_phpser::{Key, Value, decode, encode, hash_equals};
use hyscribe_render::formatting::sanitize_title_for_query;
use hyscribe_render::rest::{Passwords, Rendering};
use hyscribe_render::site::Request;
use hyscribe_render::{order_by, search_count, search_terms, sticky_posts};

use crate::filters::entry;
use crate::request::Params;
use crate::response::{Response, RestError, int, paginate, text};
use crate::statuses::STATUSES;
use crate::{Context, Endpoint};

/// A post type the controller serves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Post,
    Page,
    Block,
    Navigation,
    MenuItem,
    Attachment,
    /// A post type an extension registered with `show_in_rest`.
    Own(&'static Own),
}

const KINDS: [Kind; 6] = [
    Kind::Post,
    Kind::Page,
    Kind::Block,
    Kind::Navigation,
    Kind::MenuItem,
    Kind::Attachment,
];

/// A post type an extension registered, as this controller reads it. One is
/// made for each distinct registration and kept for the process, as the
/// routes of the other types are static, within [`MAX_KEPT`].
#[derive(Debug, PartialEq)]
pub(crate) struct Own {
    name: String,
    base: String,
    /// The route of its items and of one item.
    pub(crate) routes: (String, String),
    /// The routes of its revisions and autosaves, each with the posts' route
    /// like it.
    history: Vec<(&'static str, String)>,
    /// The [`READ`] fields of the registration.
    fields: Value,
    /// Each REST base of its taxonomies, with the argument leaving terms out.
    excludes: &'static [(&'static str, &'static str)],
    taxonomies: &'static [(&'static str, &'static str)],
    pub(crate) properties: &'static crate::fields::Properties,
}

impl Eq for Own {}

/// The registered fields this controller reads. The rest, such as labels,
/// may differ from one request to the next.
const READ: [&str; 5] = [
    "capabilities",
    "hierarchical",
    "rest_base",
    "supports",
    "viewable",
];

/// The most registrations kept for the process: of one type and of all.
const MAX_KEPT: (usize, usize) = (32, 1024);

/// The most bytes of a registration kept, as serialized.
const MAX_REGISTRATION: usize = 16 << 10;

/// Whether one more registration of `bytes` is kept beside `kept`: those of
/// its name and all of its kind.
pub(crate) fn room(kept: (usize, usize), bytes: usize) -> bool {
    kept.0 < MAX_KEPT.0 && kept.1 < MAX_KEPT.1 && bytes <= MAX_REGISTRATION
}

/// The `names` among the `fields` of a registration.
pub(crate) fn read_fields(fields: &Value, names: &[&str]) -> Value {
    let read = names.iter().filter_map(|name| {
        let value = fields.get_str(name)?;
        Some((Key::String(name.as_bytes().to_vec()), value.clone()))
    });
    Value::Array(read.collect())
}

/// Every registration made so far, so each is leaked once.
static OWN: std::sync::Mutex<Vec<&'static Own>> = std::sync::Mutex::new(Vec::new());

thread_local! {
    /// The types the request this thread serves reads: the route table of
    /// the other types is static, theirs is of the registrations at hand.
    static CURRENT: std::cell::RefCell<Vec<&'static Own>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The taxonomies extensions registered for posts or for pages, after core's:
/// kept for the process as [`Own`] is.
#[derive(Debug)]
struct Linked {
    kind: Kind,
    /// Core's taxonomies of the type, then the extensions'.
    taxonomies: &'static [(&'static str, &'static str)],
    excludes: &'static [(&'static str, &'static str)],
    properties: &'static crate::fields::Properties,
}

static LINKED: std::sync::Mutex<Vec<&'static Linked>> = std::sync::Mutex::new(Vec::new());

thread_local! {
    /// The [`Linked`] of the request this thread serves.
    static LINKS: std::cell::RefCell<Vec<&'static Linked>> = const { std::cell::RefCell::new(Vec::new()) };
}

impl Linked {
    /// The `taxonomies` of extensions beside `kind`'s own, as (name, REST
    /// base): none without any or past the bounds of what is kept.
    fn of(kind: Kind, mut taxonomies: Vec<(String, String)>) -> Option<&'static Linked> {
        // PHP says so of a base that is a field's already; the field stays here.
        let core = prepare::core_properties(kind);
        taxonomies.retain(|(name, base)| {
            !crate::taxonomies::registered(name) && !core.iter().any(|(field, _)| field == base)
        });
        if taxonomies.is_empty() {
            return None;
        }
        let mut known = LINKED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let same = |linked: &&&Linked| linked.kind == kind && linked.lists(&taxonomies);
        if let Some(linked) = known.iter().find(same) {
            return Some(linked);
        }
        let of_type = known.iter().filter(|linked| linked.kind == kind).count();
        let bytes = taxonomies
            .iter()
            .map(|(name, base)| name.len() + base.len());
        if !room((of_type, known.len()), bytes.sum()) {
            return None;
        }
        let shown: &'static [&'static str] = &["view", "edit"];
        let mut all = kind.core_taxonomies().to_vec();
        let mut properties = core.to_vec();
        let mut excludes = Vec::new();
        for (name, base) in &taxonomies {
            let base = kept(base);
            all.push((kept(name), base));
            properties.push((base, shown));
            excludes.push((base, kept(&format!("{base}_exclude"))));
        }
        let linked: &'static Linked = Box::leak(Box::new(Linked {
            kind,
            taxonomies: Box::leak(all.into_boxed_slice()),
            excludes: Box::leak(excludes.into_boxed_slice()),
            properties: Box::leak(properties.into_boxed_slice()),
        }));
        known.push(linked);
        Some(linked)
    }

    /// Whether `taxonomies` are the extensions', in order.
    fn lists(&self, taxonomies: &[(String, String)]) -> bool {
        let given = taxonomies
            .iter()
            .map(|(name, base)| (name.as_str(), base.as_str()));
        let core = self.kind.core_taxonomies().len();
        self.taxonomies.iter().skip(core).copied().eq(given)
    }
}

/// The [`Linked`] of `kind` in this request.
fn linked(kind: Kind) -> Option<&'static Linked> {
    LINKS.with_borrow(|links| links.iter().copied().find(|linked| linked.kind == kind))
}

/// The routes of a post type's revisions and autosaves, as the posts' are,
/// each with what the type supports to have it.
const HISTORY: [(&str, &str); 4] = [
    ("revisions", "/wp/v2/posts/(?P<parent>[\\d]+)/revisions"),
    (
        "revisions",
        "/wp/v2/posts/(?P<parent>[\\d]+)/revisions/(?P<id>[\\d]+)",
    ),
    ("autosave", "/wp/v2/posts/(?P<id>[\\d]+)/autosaves"),
    (
        "autosave",
        "/wp/v2/posts/(?P<parent>[\\d]+)/autosaves/(?P<id>[\\d]+)",
    ),
];

/// The leaked copy of `text`, for names that live as long as the process.
fn kept(text: &str) -> &'static str {
    Box::leak(text.to_string().into_boxed_str())
}

impl Own {
    /// The post type `name` with the fields `/wp/v2/types` shows, and its
    /// taxonomies shown in REST as (name, REST base): none past the bounds
    /// of what is kept.
    pub(crate) fn of(
        name: &str,
        fields: &Value,
        taxonomies: Vec<(String, String)>,
    ) -> Option<&'static Own> {
        let read = read_fields(fields, &READ);
        let mut known = OWN
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let found = known
            .iter()
            .find(|own| own.name == name && own.fields == read && own.lists(&taxonomies));
        if let Some(own) = found {
            return Some(own);
        }
        let of_type = known.iter().filter(|own| own.name == name).count();
        let listed = taxonomies
            .iter()
            .map(|(name, base)| name.len() + base.len());
        let bytes = encode(&read).len() + listed.sum::<usize>();
        if !room((of_type, known.len()), bytes) {
            return None;
        }
        let base = String::from_utf8_lossy(
            &fields
                .get_str("rest_base")
                .map(Value::to_php_string)
                .unwrap_or_default(),
        )
        .into_owned();
        let taxonomies: Vec<(&'static str, &'static str)> = taxonomies
            .iter()
            .map(|(name, base)| (kept(name), kept(base)))
            .collect();
        let supports =
            |feature: &str| fields.get_path(&["supports", feature]) == Some(&Value::Bool(true));
        let all: &'static [&'static str] = &["view", "edit", "embed"];
        let shown: &'static [&'static str] = &["view", "edit"];
        let mut properties: Vec<(&'static str, &'static [&'static str])> = vec![
            ("date", all),
            ("date_gmt", shown),
            ("guid", shown),
            ("id", all),
            ("link", all),
            ("modified", shown),
            ("modified_gmt", shown),
            ("slug", all),
            ("status", shown),
            ("type", all),
            ("password", &["edit"]),
            ("permalink_template", &["edit"]),
            ("generated_slug", &["edit"]),
        ];
        for (feature, property, contexts) in [
            ("title", "title", all),
            ("editor", "content", shown),
            ("author", "author", all),
            ("excerpt", "excerpt", all),
            ("thumbnail", "featured_media", all),
            ("comments", "comment_status", shown),
            ("comments", "ping_status", shown),
            ("post-formats", "format", shown),
            ("custom-fields", "meta", shown),
            ("page-attributes", "menu_order", all),
        ] {
            if supports(feature) {
                properties.push((property, contexts));
            }
        }
        if fields.get_str("hierarchical") == Some(&Value::Bool(true)) {
            properties.push(("parent", all));
        }
        properties.push(("template", shown));
        if fields.get_str("viewable") == Some(&Value::Bool(true)) {
            properties.push(("class_list", shown));
        }
        properties.extend(taxonomies.iter().map(|(_, base)| (*base, shown)));
        let excludes: Vec<(&'static str, &'static str)> = taxonomies
            .iter()
            .map(|(_, base)| (*base, kept(&format!("{base}_exclude"))))
            .collect();
        let history = HISTORY.iter().filter(|(feature, _)| supports(feature));
        let history = history
            .map(|(_, like)| (*like, like.replacen("/posts/", &format!("/{base}/"), 1)))
            .collect();
        let own: &'static Own = Box::leak(Box::new(Own {
            name: name.to_string(),
            history,
            excludes: Box::leak(excludes.into_boxed_slice()),
            routes: (
                format!("/wp/v2/{base}"),
                format!("/wp/v2/{base}/(?P<id>[\\d]+)"),
            ),
            base,
            fields: read,
            taxonomies: Box::leak(taxonomies.into_boxed_slice()),
            properties: Box::leak(properties.into_boxed_slice()),
        }));
        known.push(own);
        Some(own)
    }

    /// Whether `taxonomies` are the type's, in order.
    fn lists(&self, taxonomies: &[(String, String)]) -> bool {
        let given = taxonomies
            .iter()
            .map(|(name, base)| (name.as_str(), base.as_str()));
        self.taxonomies.iter().copied().eq(given)
    }
}

/// The post types extensions registered that this controller serves, each
/// shown in REST under `wp/v2` and not core's.
pub(crate) fn own_kinds(context: &Context) -> Vec<Kind> {
    own_types(context).into_iter().map(Kind::Own).collect()
}

/// The [`Own`] of each of [`own_kinds`].
fn own_types(context: &Context) -> Vec<&'static Own> {
    let catalog = context.catalog();
    let mut found = Vec::new();
    for (name, fields) in &catalog.types {
        let name = String::from_utf8_lossy(&name.to_php_string()).into_owned();
        let core = crate::types::registered(&name);
        let namespace = fields.get_str("rest_namespace");
        let plain = namespace.is_some_and(|namespace| namespace.to_php_string() == b"wp/v2");
        if core || !plain {
            continue;
        }
        // Core's routes come first in PHP, so a type under a core base has none.
        let base = fields.get_str("rest_base").map(Value::to_php_string);
        let taken = |kind: &Kind| base.as_deref() == Some(kind.base().as_bytes());
        if KINDS.iter().any(taken) {
            continue;
        }
        let taxonomies = catalog.rest_taxonomies(&name);
        let Some(own) = Own::of(&name, fields, taxonomies) else {
            continue;
        };
        // A route core serves is core's.
        if crate::routes::methods_of(&own.routes.0).is_some() {
            continue;
        }
        found.push(own);
    }
    CURRENT.with_borrow_mut(|current| current.clone_from(&found));
    let links = [Kind::Post, Kind::Page].into_iter();
    let links = links.filter_map(|kind| Linked::of(kind, catalog.rest_taxonomies(kind.name())));
    LINKS.with_borrow_mut(|current| *current = links.collect());
    found
}

/// Whether the post type `name` is shown in REST, core's or an extension's.
pub(crate) fn shown_in_rest(context: &Context, name: &str) -> bool {
    crate::types::post_type(name).is_some()
        || context.catalog().types.iter().any(|(key, fields)| {
            key.to_php_string() == name.as_bytes() && matches!(fields, Value::Array(_))
        })
}

impl Kind {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Kind::Post => "post",
            Kind::Page => "page",
            Kind::Block => "wp_block",
            Kind::Navigation => "wp_navigation",
            Kind::MenuItem => "nav_menu_item",
            Kind::Attachment => "attachment",
            Kind::Own(own) => &own.name,
        }
    }

    pub(crate) fn base(self) -> &'static str {
        match self {
            Kind::Post => "posts",
            Kind::Page => "pages",
            Kind::Block => "blocks",
            Kind::Navigation => "navigation",
            Kind::MenuItem => "menu-items",
            Kind::Attachment => "media",
            Kind::Own(own) => &own.base,
        }
    }

    /// The type of the route `route`, by its regex: an extension's type of
    /// the request's registrations, else core's by the base it is under. A
    /// route of neither is refused, never served as the posts'.
    pub(crate) fn of(route: &str) -> Result<Kind, RestError> {
        let own = own_route(route).map(|(own, _)| own);
        let base = route.trim_start_matches("/wp/v2/").split('/').next();
        let core = || KINDS.into_iter().find(|kind| base == Some(kind.base()));
        own.or_else(|| history_kind(route))
            .or_else(core)
            .ok_or_else(RestError::not_ported)
    }

    /// The extension's type named `name`, if it registered one.
    pub(crate) fn of_name(context: &Context, name: &str) -> Option<Kind> {
        own_kinds(context)
            .into_iter()
            .find(|kind| kind.name() == name)
    }

    fn field(self, path: &[&str]) -> Option<&'static Value> {
        match self {
            Kind::Own(own) => own.fields.get_path(path),
            _ => crate::types::post_type(self.name()).and_then(|fields| fields.get_path(path)),
        }
    }

    /// `$post_type->cap->$cap`.
    pub(crate) fn cap(self, cap: &str) -> String {
        let mapped = self.field(&["capabilities", cap]);
        String::from_utf8_lossy(&mapped.map(Value::to_php_string).unwrap_or_default()).into_owned()
    }

    /// `post_type_supports()`.
    pub(crate) fn supports(self, feature: &str) -> bool {
        self.field(&["supports", feature]) == Some(&Value::Bool(true))
    }

    /// `is_post_type_hierarchical()`.
    pub(crate) fn hierarchical(self) -> bool {
        self.field(&["hierarchical"]) == Some(&Value::Bool(true))
    }

    /// `is_post_type_viewable()`.
    pub(crate) fn viewable(self) -> bool {
        self.field(&["viewable"]) == Some(&Value::Bool(true))
    }

    /// Whether the type's creates, updates and deletes are ported: of an
    /// extension's type, those without a taxonomy of core's but the
    /// categories and the tags.
    pub(crate) fn writes(self) -> bool {
        match self {
            Kind::Post | Kind::Page | Kind::Navigation | Kind::Block | Kind::Attachment => true,
            Kind::MenuItem => false,
            Kind::Own(own) => !own.taxonomies.iter().any(|(name, _)| {
                crate::taxonomies::registered(name) && !["category", "post_tag"].contains(name)
            }),
        }
    }

    /// The argument leaving out the terms of the taxonomy `base`.
    fn exclude(self, base: &str) -> &'static str {
        match self {
            Kind::Own(own) => {
                let named = own.excludes.iter().find(|(of, _)| *of == base);
                named.map_or("", |(_, exclude)| exclude)
            }
            _ => {
                let own = linked(self).map_or(&[][..], |linked| linked.excludes);
                let named = own.iter().find(|(of, _)| *of == base);
                named.map_or_else(|| args::exclude_name(base), |(_, exclude)| exclude)
            }
        }
    }

    /// `rest_get_route_for_post_type_items()` of the type.
    pub(crate) fn items_route(self) -> String {
        let route = format!("/wp/v2/{}", self.base());
        hyscribe_render::link::items_route(false, self.name(), route)
    }

    /// The REST taxonomies of the type: their names and REST bases.
    pub(crate) fn taxonomies(self) -> &'static [(&'static str, &'static str)] {
        linked(self).map_or_else(|| self.core_taxonomies(), |linked| linked.taxonomies)
    }

    /// Those of [`Kind::taxonomies`] extensions registered.
    pub(crate) fn own_taxonomies(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Kind::Own(own) => own.taxonomies,
            _ => linked(self).map_or(&[], |linked| {
                let core = self.core_taxonomies().len();
                linked.taxonomies.get(core..).unwrap_or_default()
            }),
        }
    }

    /// The taxonomies the type has without the extensions of core's types.
    fn core_taxonomies(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Kind::Post => &[("category", "categories"), ("post_tag", "tags")],
            Kind::Block => &[("wp_pattern_category", "wp_pattern_category")],
            Kind::MenuItem => &[("nav_menu", "menus")],
            Kind::Page | Kind::Navigation | Kind::Attachment => &[],
            Kind::Own(own) => own.taxonomies,
        }
    }
}

/// The endpoints of the route `regex`, if one of these.
pub(crate) fn endpoints(regex: &str) -> Option<Vec<Endpoint>> {
    let (kind, single) = match regex {
        "/wp/v2/posts" => (Kind::Post, false),
        "/wp/v2/pages" => (Kind::Page, false),
        "/wp/v2/posts/(?P<id>[\\d]+)" => (Kind::Post, true),
        "/wp/v2/pages/(?P<id>[\\d]+)" => (Kind::Page, true),
        _ => {
            let (kind, single) = own_route(regex)?;
            return Some(type_endpoints(kind, single));
        }
    };
    Some(type_endpoints(kind, single))
}

/// The route of an extension's post type that `path` is and has an endpoint
/// for `method`, with the methods of the posts' routes, which every type's
/// controller shares.
pub(crate) fn own_match(
    context: &Context,
    method: &str,
    path: &[u8],
) -> Option<crate::routes::Matched> {
    own_types(context).into_iter().find_map(|own| {
        let items = [
            ("/wp/v2/posts", own.routes.0.as_str()),
            ("/wp/v2/posts/(?P<id>[\\d]+)", own.routes.1.as_str()),
        ];
        let history = own.history.iter().map(|(like, regex)| (*like, &**regex));
        let (like, regex, params) =
            items.into_iter().chain(history).find_map(|(like, regex)| {
                let pattern = hyscribe_phpser::Pattern::caseless(&format!("^{regex}$"))?;
                Some((like, regex, crate::routes::named(&pattern, path)?))
            })?;
        // Each is like a route of core's posts, whose methods the table holds.
        let methods = crate::routes::methods_of(like).unwrap_or_default();
        let endpoint = crate::routes::serving(methods.iter(), method)?;
        Some(crate::routes::Matched {
            regex,
            methods,
            endpoint,
            params,
        })
    })
}

/// The posts' route like the route `regex` of an extension's post type.
pub(crate) fn like(regex: &str) -> Option<&'static str> {
    if let Some((_, single)) = own_route(regex) {
        return Some(match single {
            true => "/wp/v2/posts/(?P<id>[\\d]+)",
            false => "/wp/v2/posts",
        });
    }
    CURRENT.with_borrow(|known| {
        let mut history = known.iter().flat_map(|own| &own.history);
        history
            .find(|(_, route)| route == regex)
            .map(|(like, _)| *like)
    })
}

/// The extension's post type whose revisions or autosaves are at the route
/// `regex`.
pub(crate) fn history_kind(regex: &str) -> Option<Kind> {
    CURRENT.with_borrow(|known| {
        let found = known
            .iter()
            .find(|own| own.history.iter().any(|(_, route)| route == regex));
        found.map(|own| Kind::Own(own))
    })
}

/// The extension's post type whose route is `regex`, and whether it is the
/// route of one item.
pub(crate) fn own_route(regex: &str) -> Option<(Kind, bool)> {
    CURRENT.with_borrow(|known| {
        known.iter().find_map(|own| {
            let single = regex == own.routes.1;
            (single || regex == own.routes.0).then_some((Kind::Own(own), single))
        })
    })
}

/// The endpoints of a type's collection, or of its single items; each
/// finds its type from the route.
pub(crate) fn type_endpoints(kind: Kind, single: bool) -> Vec<Endpoint> {
    // A menu item's save has arguments of its own, which differ for a create.
    let saves = |creating| match kind {
        Kind::MenuItem => menu_write::save_args(creating),
        _ => args::save(kind),
    };
    if !single {
        return vec![
            Endpoint {
                args: args::collection(kind),
                permission: |c, p| items_permission(c, p, Kind::of(p.route)?),
                callback: Some(|c, p| items(c, p, Kind::of(p.route)?)),
            },
            Endpoint {
                args: saves(true),
                permission: |c, p| create_permission(c, p, Kind::of(p.route)?),
                callback: None,
            },
        ];
    }
    let write = |args, permission| Endpoint {
        args,
        permission,
        callback: None,
    };
    let delete = if kind.writes() || kind == Kind::MenuItem {
        args::delete()
    } else {
        vec![args::id()]
    };
    vec![
        Endpoint {
            args: args::item(kind),
            permission: |c, p| item_permission(c, p, Kind::of(p.route)?),
            callback: Some(|c, p| item(c, p, Kind::of(p.route)?)),
        },
        write([vec![args::id()], saves(false)].concat(), |c, p| {
            update_permission(c, p, Kind::of(p.route)?)
        }),
        write(delete, |c, p| delete_permission(c, p, Kind::of(p.route)?)),
    ]
}

/// `get_items_permissions_check()`.
fn items_permission(context: &Context, params: &Params, kind: Kind) -> Result<(), RestError> {
    if params.context() == b"edit" && !context.can(&kind.cap("edit_posts")) {
        let message = "Sorry, you are not allowed to edit posts in this post type.";
        return Err(context.forbidden("rest_forbidden_context", message));
    }
    menu_item_access(context, kind)
}

/// The menu items' `check_has_read_only_access()`.
fn menu_item_access(context: &Context, kind: Kind) -> Result<(), RestError> {
    if kind != Kind::MenuItem || reads_menus(context) {
        return Ok(());
    }
    let message = "Sorry, you are not allowed to view menu items.";
    Err(context.forbidden("rest_cannot_view", message))
}

/// The menus controllers' `check_has_read_only_access()`: whoever can
/// edit the theme's options or posts of any type shown in REST.
pub(crate) fn reads_menus(context: &Context) -> bool {
    context.can("edit_theme_options") || crate::types::can_edit_any(context)
}

/// `! empty( $request[ $name ] )`.
fn set(params: &Params, name: &str) -> bool {
    params.get(name).is_some_and(|value| !value.is_empty())
}

/// `get_current_user_id() !== $request['author']`, of an `author` set:
/// only an integer can be the user's ID.
fn other_author(context: &Context, params: &Params) -> bool {
    set(params, "author") && params.get("author") != Some(&Value::Int(context.user.cast_signed()))
}

/// `check_assign_terms_permission()`: each term of the type's taxonomies
/// the request names, that exists, can be assigned. An empty value, of a
/// list or of a term query's fields, is `get_term()`'s error, checked as 0.
fn can_assign_terms(context: &Context, params: &Params, kind: Kind) -> bool {
    kind.taxonomies().iter().all(|(taxonomy, base)| {
        let values = match params.get(base) {
            Some(Value::Array(values)) => values.iter().map(|(_, v)| v.clone()).collect(),
            Some(value) => vec![value.clone()],
            None => Vec::new(),
        };
        values.into_iter().all(|value| {
            // No term has an ID below 1.
            let id = value.to_int();
            let found = u64::try_from(id)
                .ok()
                .and_then(|id| context.site.reads().term(id, taxonomy));
            !value.is_empty() && found.is_none()
                || context.can_for("assign_term", id.unsigned_abs())
        })
    })
}

/// `create_item_permissions_check()`.
fn create_permission(context: &Context, params: &Params, kind: Kind) -> Result<(), RestError> {
    if set(params, "id") {
        return Err(RestError::status(
            "rest_post_exists",
            "Cannot create existing post.",
            400,
        ));
    }
    let others = context.can(&kind.cap("edit_others_posts"));
    if other_author(context, params) && !others {
        let message = "Sorry, you are not allowed to create posts as this user.";
        return Err(context.forbidden("rest_cannot_edit_others", message));
    }
    if set(params, "sticky") && (!others || !context.can(&kind.cap("publish_posts"))) {
        let message = "Sorry, you are not allowed to make posts sticky.";
        return Err(context.forbidden("rest_cannot_assign_sticky", message));
    }
    if !context.can(&kind.cap("create_posts")) {
        let message = "Sorry, you are not allowed to create posts as this user.";
        return Err(context.forbidden("rest_cannot_create", message));
    }
    if !can_assign_terms(context, params, kind) {
        let message = "Sorry, you are not allowed to assign the provided terms.";
        return Err(context.forbidden("rest_cannot_assign_term", message));
    }
    if kind == Kind::Attachment {
        crate::media::create_permission(context, params)?;
    }
    if kind == Kind::MenuItem {
        menu_write::may_link(context, params, None)?;
    }
    Ok(())
}

/// `get_post()`: the post of the type with the request's `id`.
fn get_post(context: &Context, params: &Params, kind: Kind) -> Result<Post, RestError> {
    // The body or query can name any `id`; PHP refuses one of 0 or less.
    let id = u64::try_from(params.get("id").map_or(0, Value::to_int)).unwrap_or_default();
    let post = context.site.post(id);
    let post = post.filter(|post| post.post_type == kind.name());
    post.ok_or_else(|| RestError::status("rest_post_invalid_id", "Invalid post ID.", 404))
}

/// `check_update_permission()`.
fn can_update(context: &Context, post: &Post) -> bool {
    context.can_for("edit_post", post.id)
}

/// `check_read_permission()`: a post of a type shown in REST, published,
/// the only public status core registers, or readable by the user, or
/// inheriting a readable parent's status, or published without one; a
/// pattern only by those who may read it.
pub(crate) fn can_read(context: &Context, post: &Post) -> bool {
    let mut seen = Vec::new();
    let mut post = post.clone();
    loop {
        let readable = || context.can_for("read_post", post.id);
        let shown = shown_in_rest(context, &post.post_type);
        if !shown || post.post_type == "wp_block" && !readable() {
            return false;
        }
        if post.status == "publish" || readable() {
            return true;
        }
        if post.status != "inherit" {
            return false;
        }
        seen.push(post.id);
        let parent = (!seen.contains(&post.parent))
            .then(|| context.site.post(post.parent))
            .flatten();
        match parent {
            Some(parent) => post = parent,
            None => return true,
        }
    }
}

/// `get_item_permissions_check()`.
fn item_permission(context: &Context, params: &Params, kind: Kind) -> Result<(), RestError> {
    let post = get_post(context, params, kind)?;
    if params.context() == b"edit" && !can_update(context, &post) {
        let message = "Sorry, you are not allowed to edit this post.";
        return Err(context.forbidden("rest_forbidden_context", message));
    }
    // A deliberate difference (docs/COMPATIBILITY.md): whether the user may
    // read the post is decided before a password is compared, so a post
    // they may not read answers alike whatever password is sent.
    if !can_read(context, &post) {
        let message = "Sorry, you are not allowed to do that.";
        return Err(context.forbidden("rest_forbidden", message));
    }
    let password =
        hyscribe_phpser::lookup(&params.get, "password").filter(|password| !password.is_empty());
    let matches = |given: &Value| hash_equals(&post.password, &given.to_php_string());
    if password.is_some_and(|password| !matches(password)) {
        return Err(RestError::status(
            "rest_post_incorrect_password",
            "Incorrect post password.",
            403,
        ));
    }
    menu_item_access(context, kind)
}

/// `update_item_permissions_check()`.
pub(crate) fn update_permission(
    context: &Context,
    params: &Params,
    kind: Kind,
) -> Result<(), RestError> {
    let post = get_post(context, params, kind)?;
    if !can_update(context, &post) {
        let message = "Sorry, you are not allowed to edit this post.";
        return Err(context.forbidden("rest_cannot_edit", message));
    }
    let others = context.can(&kind.cap("edit_others_posts"));
    if other_author(context, params) && !others {
        let message = "Sorry, you are not allowed to update posts as this user.";
        return Err(context.forbidden("rest_cannot_edit_others", message));
    }
    let sticky = params.get("sticky").map(|sticky| !sticky.is_empty());
    let changes = sticky.is_some_and(|sticky| sticky != is_sticky(context, post.id));
    if changes && (!others || !context.can(&kind.cap("publish_posts"))) {
        let message = "Sorry, you are not allowed to make posts sticky.";
        return Err(context.forbidden("rest_cannot_assign_sticky", message));
    }
    if !can_assign_terms(context, params, kind) {
        let message = "Sorry, you are not allowed to assign the provided terms.";
        return Err(context.forbidden("rest_cannot_assign_term", message));
    }
    if kind == Kind::MenuItem {
        menu_write::may_link(context, params, Some(&post))?;
    }
    Ok(())
}

/// `delete_item_permissions_check()`.
fn delete_permission(context: &Context, params: &Params, kind: Kind) -> Result<(), RestError> {
    let post = get_post(context, params, kind)?;
    if context.can_for("delete_post", post.id) {
        return Ok(());
    }
    let message = "Sorry, you are not allowed to delete this post.";
    Err(context.forbidden("rest_cannot_delete", message))
}

/// The `sticky_posts` option.
fn sticky(context: &Context) -> Vec<u64> {
    sticky_posts(&context.site.option("sticky_posts").unwrap_or_default())
}

/// `is_sticky( $id )`.
pub(crate) fn is_sticky(context: &Context, id: u64) -> bool {
    sticky(context).contains(&id)
}

/// `get_permalink()`: an attachment's link, or the post's.
pub(crate) fn link(context: &Context, post: &Post) -> Vec<u8> {
    if post.post_type == "attachment" {
        return crate::media::attachment_link(context, post, false);
    }
    // `wp_force_plain_post_permalink()`: a private post keeps its pretty link
    // for a user who may read it.
    if post.status == "private" && context.can_for("read_post", post.id) {
        let shown = Post {
            status: "publish".into(),
            ..post.clone()
        };
        return hyscribe_render::permalinks::permalink(context.site.reads(), &shown);
    }
    hyscribe_render::permalinks::permalink(context.site.reads(), post)
}

/// The rendering of a read: in the `edit` context no post the user may edit
/// asks for its password.
fn rendering<'a>(context: &'a Context, params: &Params, request: &'a Request) -> Rendering<'a> {
    let mut rendering = Rendering::new(context.site.theme(), context.site.reads(), request);
    if params.context() == b"edit" {
        rendering.ask(Passwords::Editable);
    }
    rendering
}

/// `get_item()`.
fn item(context: &Context, params: &Params, kind: Kind) -> Result<Response, RestError> {
    // The permission check found the post.
    let post = get_post(context, params, kind).unwrap_or_default();
    let request = render_request(context);
    let mut rendering = rendering(context, params, &request);
    let mut response = prepare::post(context, params, kind, &post, &mut rendering)?;
    if kind.viewable() && !response.replaced() {
        let link = link(context, &post);
        let link = String::from_utf8_lossy(&link);
        response.header(
            "Link",
            &format!("<{link}>; rel=\"alternate\"; type=text/html"),
        );
    }
    Ok(response)
}

pub(crate) fn ids(params: &Params, name: &str) -> Vec<u64> {
    let list = params
        .get(name)
        .and_then(Value::as_array)
        .unwrap_or_default();
    list.iter()
        .map(|(_, id)| id.to_int().unsigned_abs())
        .collect()
}

fn strings(params: &Params, name: &str) -> Vec<Vec<u8>> {
    let list = params
        .get(name)
        .and_then(Value::as_array)
        .unwrap_or_default();
    list.iter().map(|(_, item)| item.to_php_string()).collect()
}

/// `WP_Query`'s `post_status` of the request's statuses: `any` is every
/// status not excluded from searches, those not internal for the posts and
/// pages any status of theirs is.
///
/// A deliberate difference from PHP (docs/COMPATIBILITY.md): a status that
/// is not public selects the user's own posts alone unless they may edit
/// others' posts of the type, or for `private` read its private ones, so
/// the total counts only what the user is shown.
fn statuses(context: &Context, params: &Params, kind: Kind) -> Vec<StatusFilter> {
    let asked = strings(params, "status");
    let others = context.can(&kind.cap("edit_others_posts"));
    let private = context.can(&kind.cap("read_private_posts"));
    let status = |name: &str| StatusFilter {
        status: name.into(),
        author: own_only(kind, name, (others, private)).then_some(context.user),
        post_type: None,
    };
    if asked.iter().any(|name| name == b"any") {
        return STATUSES
            .iter()
            .filter(|known| !known.internal || asked.contains(&known.name.as_bytes().to_vec()))
            .map(|known| status(known.name))
            .collect();
    }
    STATUSES
        .iter()
        .filter(|known| asked.contains(&known.name.as_bytes().to_vec()))
        .map(|known| status(known.name))
        .collect()
}

/// A collection date argument: its request name, `WP_Date_Query` key,
/// database column, PHP column name and comparison.
struct DateParam {
    param: &'static str,
    key: &'static str,
    column: DateColumn,
    column_name: &'static str,
    compare: Comparison,
}

/// The collection's date arguments, in the order `get_items()` adds them
/// to `date_query`.
const DATE_PARAMS: [DateParam; 4] = [
    DateParam {
        param: "before",
        key: "before",
        column: DateColumn::Date,
        column_name: "post_date",
        compare: Comparison::Less,
    },
    DateParam {
        param: "modified_before",
        key: "before",
        column: DateColumn::Modified,
        column_name: "post_modified",
        compare: Comparison::Less,
    },
    DateParam {
        param: "after",
        key: "after",
        column: DateColumn::Date,
        column_name: "post_date",
        compare: Comparison::More,
    },
    DateParam {
        param: "modified_after",
        key: "after",
        column: DateColumn::Modified,
        column_name: "post_modified",
        compare: Comparison::More,
    },
];

/// The `date_query` clauses `get_items()` builds from `before`,
/// `modified_before`, `after` and `modified_after`.
pub(crate) fn date_clauses(context: &Context, params: &Params) -> Option<Group<DateTest>> {
    let clauses: Vec<Clause<DateTest>> = DATE_PARAMS
        .iter()
        .filter_map(|date| {
            let given = params.get(date.param)?;
            let moment = crate::comments::local_time(context, &given.to_php_string());
            Some(Clause::One(DateTest {
                column: date.column,
                check: DateCheck::Moment(date.compare, moment),
            }))
        })
        .collect();
    (!clauses.is_empty()).then_some(Group {
        any: false,
        clauses,
    })
}

/// Whether a user who may edit others' posts of `kind` as `others`, and
/// read its private ones as `private`, is shown only their own posts of
/// `status`: any but `publish`, and an attachment's `inherit`.
pub(crate) fn own_only(kind: Kind, status: &str, (others, private): (bool, bool)) -> bool {
    match status {
        "publish" => false,
        "inherit" if kind == Kind::Attachment => false,
        "private" => !private,
        _ => !others,
    }
}

/// The password protected posts of `kinds` a logged in user's search
/// finds: their own, and all of a kind whose others' posts they may edit.
/// A deliberate difference from PHP (docs/COMPATIBILITY.md).
pub(crate) fn protected(context: &Context, kinds: &[Kind]) -> Option<ProtectedPosts> {
    (context.user != 0).then(|| ProtectedPosts {
        author: context.user,
        types: kinds
            .iter()
            .filter(|kind| context.can(&kind.cap("edit_others_posts")))
            .map(|kind| kind.name().to_string())
            .collect(),
    })
}

/// The `WP_Query` of `get_items()` and `prepare_items_query()`, and the
/// page it asks for.
fn query(
    context: &Context,
    params: &Params,
    kind: Kind,
) -> Result<(PostQuery, u64, u32), RestError> {
    order_errors(params)?;
    let orderby = params.text("orderby");
    let search = params
        .get("search")
        .map(Value::to_php_string)
        .filter(|s| !s.is_empty());
    let mut include = ids(params, "include");
    // Only the type's own arguments are read.
    let registered = args::collection(kind);
    let param = |name: &str| {
        let known = registered.iter().any(|arg| arg.name == name);
        params.get(name).filter(|_| known)
    };
    let listed = |name: &str| param(name).map_or_else(Vec::new, |_| ids(params, name));
    let mut exclude = ids(params, "exclude");
    if let Some(wanted) = param("sticky") {
        let sticky = sticky(context);
        if !wanted.is_empty() {
            include = if include.is_empty() {
                sticky
            } else {
                sticky
                    .into_iter()
                    .filter(|id| include.contains(id))
                    .collect()
            };
            if include.is_empty() {
                include = vec![0];
            }
        } else {
            exclude.extend(sticky);
        }
    }
    let per_page = params.get("per_page").map_or(10, Value::to_int).max(1);
    let page = params
        .get("page")
        .map_or(1, Value::to_int)
        .max(0)
        .unsigned_abs();
    let offset = params.get("offset").map_or(0, Value::to_int).unsigned_abs();
    let ascending = params
        .get("order")
        .is_some_and(|order| order.to_php_string() == b"asc");
    let names: Vec<String> = strings(params, "slug")
        .iter()
        .map(|slug| String::from_utf8_lossy(&sanitize_title_for_query(slug)).into_owned())
        .collect();
    let mut query = PostQuery {
        post_types: vec![kind.name().into()],
        statuses: statuses(context, params, kind),
        include: (!include.is_empty()).then_some(include),
        exclude,
        authors: listed("author"),
        excluded_authors: listed("author_exclude"),
        parents: listed("parent"),
        excluded_parents: listed("parent_exclude"),
        names,
        menu_order: param("menu_order").map(Value::to_int),
        search_columns: strings(params, "search_columns")
            .into_iter()
            .map(|column| String::from_utf8_lossy(&column).into_owned())
            .collect(),
        formats: param("format").map(|_| {
            let formats = strings(params, "format");
            FormatFilter {
                standard: formats.iter().any(|format| format == b"standard"),
                slugs: formats
                    .iter()
                    .filter(|format| *format != b"standard")
                    .map(|format| format!("post-format-{}", String::from_utf8_lossy(format)))
                    .collect(),
            }
        }),
        exact: params.get("search_semantics").is_some(),
        logged_in: context.user != 0,
        protected: protected(context, &[kind]),
        mime_types: crate::media::mime_types(params, kind),
        filenames: kind == Kind::Attachment,
        limit: u32::try_from(per_page).unwrap_or(u32::MAX),
        offset: u32::try_from(if offset > 0 {
            offset
        } else {
            page.saturating_sub(1)
                .saturating_mul(per_page.unsigned_abs())
        })
        .unwrap_or(u32::MAX),
        dates: date_clauses(context, params),
        ..PostQuery::default()
    };
    let by = match orderby.as_slice() {
        b"id" => &b"ID"[..],
        b"include" => b"post__in",
        b"slug" => b"post_name",
        b"include_slugs" => b"post_name__in",
        by => by,
    };
    query.order = order_by(&Value::String(by.to_vec()), ascending, &query);
    tax::filter(&mut query, context, params, kind)?;
    if let Some(search) = search {
        searched(&mut query, &search);
        if orderby == b"relevance" {
            query.order.insert(0, (OrderBy::Relevance, false));
        }
    }
    // A post list is a home list, which puts sticky posts first on its
    // first page, unless asked not to or limited to some posts.
    let ignore = params
        .get("ignore_sticky")
        .is_none_or(|ignore| !ignore.is_empty());
    let home = query.search.is_empty() && query.include.is_none();
    if kind == Kind::Post && !ignore && home && page <= 1 {
        query.sticky = sticky(context);
    }
    Ok((query, page, u32::try_from(per_page).unwrap_or(u32::MAX)))
}

/// The arguments `get_items()` hands `rest_{$post_type}_query`.
fn query_args(context: &Context, params: &Params, kind: Kind) -> Vec<(Key, Value)> {
    let registered = args::collection(kind);
    let param = |name: &str| {
        let known = registered.iter().any(|arg| arg.name == name);
        params.get(name).filter(|_| known)
    };
    let mapped = [
        ("author", "author__in"),
        ("author_exclude", "author__not_in"),
        ("exclude", "post__not_in"),
        ("include", "post__in"),
        ("ignore_sticky", "ignore_sticky_posts"),
        ("menu_order", "menu_order"),
        ("offset", "offset"),
        ("order", "order"),
        ("orderby", "orderby"),
        ("page", "paged"),
        ("parent", "post_parent__in"),
        ("parent_exclude", "post_parent__not_in"),
        ("search", "s"),
        ("search_columns", "search_columns"),
        ("slug", "post_name__in"),
        ("status", "post_status"),
    ];
    let mut args: Vec<(Key, Value)> = mapped
        .iter()
        .filter_map(|(name, var)| Some(entry(var, param(name)?.clone())))
        .collect();
    let dates: Vec<Value> = DATE_PARAMS
        .iter()
        .filter_map(|date| {
            let given = params.get(date.param)?;
            Some(Value::Array(vec![
                entry(date.key, given.clone()),
                entry("column", text(date.column_name)),
            ]))
        })
        .collect();
    args.push(entry("date_query", crate::response::list(dates)));
    args.push(entry(
        "posts_per_page",
        param("per_page").cloned().unwrap_or_default(),
    ));
    if let Some(wanted) = param("sticky") {
        let sticky = sticky(context);
        let (name, listed) = match wanted.is_empty() {
            true => {
                let mut left = ids(params, "exclude");
                left.extend(sticky);
                ("post__not_in", left)
            }
            false => {
                let include = ids(params, "include");
                let kept = sticky.into_iter();
                let mut kept: Vec<u64> = kept
                    .filter(|id| include.is_empty() || include.contains(id))
                    .collect();
                if kept.is_empty() {
                    kept.push(0);
                }
                ("post__in", kept)
            }
        };
        let listed = crate::response::list(listed.into_iter().map(int).collect());
        let known = Key::String(name.into());
        // Both are among the arguments always.
        for (_, held) in args.iter_mut().filter(|(key, _)| *key == known) {
            held.clone_from(&listed);
        }
    }
    let included =
        |(key, ids): &(Key, Value)| *key == Key::String(b"post__in".to_vec()) && !ids.is_empty();
    if args.iter().any(included) {
        args.retain(|(key, _)| *key != Key::String(b"ignore_sticky_posts".to_vec()));
    }
    if params.get("search_semantics").is_some() {
        args.push(entry("exact", Value::Bool(true)));
    }
    let tax = tax::args(params, kind, param("format"));
    args.extend(tax.map(|tax| entry("tax_query", Value::Array(tax))));
    args.push(entry("post_type", text(kind.name())));
    args
}

/// `WP_Query`'s search for `s`, not empty.
pub(crate) fn searched(query: &mut PostQuery, search: &[u8]) {
    let text = String::from_utf8_lossy(search).into_owned();
    query.search = search_terms(&text);
    query.sentence = text.replace(['\r', '\n'], "");
    query.search_count = search_count(&text);
}

/// The ordering errors `get_items()` checks: relevance without a search,
/// and the order of `include` without one.
pub(crate) fn order_errors(params: &Params) -> Result<(), RestError> {
    let orderby = params.text("orderby");
    if orderby == b"relevance" && !params.get("search").is_some_and(|s| !s.is_empty()) {
        let message = "You need to define a search term to order by relevance.";
        return Err(RestError::status(
            "rest_no_search_term_defined",
            message,
            400,
        ));
    }
    if orderby == b"include" && ids(params, "include").is_empty() {
        let message = "You need to define an include parameter to order by include.";
        return Err(RestError::status(
            "rest_orderby_include_missing_include",
            message,
            400,
        ));
    }
    Ok(())
}

/// `get_items()`.
fn items(context: &Context, params: &Params, kind: Kind) -> Result<Response, RestError> {
    let (mut query, mut page, mut per_page) = query(context, params, kind)?;
    let args = crate::filters::query_args(context, params, kind.name(), || {
        query_args(context, params, kind)
    })?;
    if let Some(args) = &args {
        let changed: Vec<&str> = args.changed().collect();
        if !context.site.change_posts(args.all(), &changed, &mut query) {
            return Err(crate::filters::refused(context, kind.name()));
        }
        per_page = query.limit;
        page = args.number("paged").unwrap_or(page);
    }
    let reads = context.site.reads();
    let posts = reads.query(&query);
    // An empty page leaves `found_posts` at zero. The recount drops
    // `paged` but keeps the explicit offset left by the filter.
    let total = if posts.is_empty() {
        let offset = match &args {
            Some(args) => args.get("offset").filter(|value| value.is_numeric()),
            None => params.get("offset"),
        };
        let offset = offset.map_or(0, hyscribe_phpser::absint);
        let recount = PostQuery {
            offset: u32::try_from(offset).unwrap_or(u32::MAX),
            ..query.clone()
        };
        let empty = reads.query(&recount).is_empty();
        if empty {
            0
        } else {
            reads.count_posts(&recount)
        }
    } else {
        reads.count_posts(&query)
    };
    let pages = total.div_ceil(u64::from(per_page));
    if page > pages && total > 0 {
        let message = "The page number requested is larger than the number of pages available.";
        return Err(RestError::status(
            "rest_post_invalid_page_number",
            message,
            400,
        ));
    }
    let edit = params.context() == b"edit";
    let shown = posts.iter().filter(|_| !context.head).filter(|post| {
        if edit {
            can_update(context, post)
        } else {
            can_read(context, post)
        }
    });
    let request = render_request(context);
    let mut rendering = rendering(context, params, &request);
    let mut prepared = |post| prepare::post(context, params, kind, post, &mut rendering);
    let data: Result<Vec<Value>, RestError> = shown
        .map(|post| prepared(post).map(Response::into_data))
        .collect();
    data.map(|data| {
        let mut response = Response::new(crate::response::list(data), 200);
        let collection = context.rest_url(&kind.items_route());
        paginate(
            &mut response,
            (total, pages, page),
            &params.get,
            &collection,
        );
        response
    })
}

/// The request as rendering reads it: its URI, which links keep, and no
/// main query, which `rest_api_loaded()` leaves unrun.
pub(crate) fn render_request(context: &Context) -> Request {
    Request {
        uri: context.uri.to_vec(),
        now: context.now,
        postpass: context.postpass.map(<[u8]>::to_vec),
        ..Request::default()
    }
}

/// `wp_revisions_enabled( $post )`, of a type with revisions where
/// `supported`.
pub(crate) fn keeps_revisions(post: &Post, supported: bool) -> bool {
    revisions_enabled(&post.post_type, supported, || without_password(post))
}

/// `post` as a hook is handed it: its password is not.
pub(crate) fn without_password(post: &Post) -> Value {
    hyscribe_render::post::wp_post(&Post {
        password: Vec::new(),
        ..post.clone()
    })
}

/// The revisions of a post: how many, and the newest.
pub(crate) fn revisions(context: &Context, post: &Post) -> (u64, Option<u64>) {
    if !keeps_revisions(post, true) {
        return (0, None);
    }
    match context.site.latest_revision(post.id) {
        Some((latest, count)) => (count, Some(latest)),
        None => (0, None),
    }
}

/// `get_post_meta( $id, $key, true )` unserialized.
pub(crate) fn meta(context: &Context, id: u64, key: &str) -> Option<Value> {
    let stored = context.site.post_meta(id, key)?;
    Some(decode(&stored).unwrap_or(Value::String(stored)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A taxonomy named as core's or by the name of a field links nothing, one
    /// registration is kept once, and one past the bounds not at all.
    #[test]
    fn linked_taxonomies_are_kept_once_within_bounds() {
        let named = |of: &[(&str, &str)]| -> Vec<(String, String)> {
            of.iter().map(|(a, b)| ((*a).into(), (*b).into())).collect()
        };
        let of = |own: &[(&str, &str)]| Linked::of(Kind::Page, named(own));
        assert!(of(&[]).is_none());
        assert!(of(&[("category", "categories"), ("ext_a", "title")]).is_none());
        let kept = of(&[("ext_a", "title"), ("ext_b", "shelves")]).unwrap();
        assert_eq!(kept.taxonomies, [("ext_b", "shelves")]);
        assert_eq!(kept.excludes, [("shelves", "shelves_exclude")]);
        assert!(std::ptr::eq(kept, of(&[("ext_b", "shelves")]).unwrap()));
        assert!(!std::ptr::eq(kept, of(&[("ext_b", "racks")]).unwrap()));
        let post = Linked::of(Kind::Post, named(&[("ext_b", "shelves")])).unwrap();
        assert_eq!(post.taxonomies.len(), 3);
        // The name and the base count together.
        let long = "x".repeat(MAX_REGISTRATION - 4);
        assert!(of(&[("ext_b", &long)]).is_none());
        assert!(of(&[("ext_b", &long.replacen('x', "", 1))]).is_some());
    }

    /// The bound of what is kept counts the registrations of one type.
    #[test]
    fn the_taxonomies_linked_to_a_type_are_bounded() {
        let of = |n: usize| {
            let base = format!("bound-{n}");
            Linked::of(Kind::Navigation, vec![("ext_bound".into(), base)])
        };
        assert!((0..MAX_KEPT.0).all(|n| of(n).is_some()));
        assert!(of(MAX_KEPT.0).is_none());
        assert!(of(0).is_some());
    }

    /// The taxonomies of an extension's own type are its own, each with the
    /// argument that leaves its terms out.
    #[test]
    fn the_taxonomies_of_an_own_type_are_its_own() {
        let taxonomies = vec![("ext_c".into(), "crates".into())];
        let own = Own::of("ext_crated", &Value::Array(Vec::new()), taxonomies).unwrap();
        let kind = Kind::Own(own);
        assert_eq!(kind.own_taxonomies(), [("ext_c", "crates")]);
        assert_eq!(kind.exclude("crates"), "crates_exclude");
        assert_eq!(kind.exclude("racks"), "");
    }
}
