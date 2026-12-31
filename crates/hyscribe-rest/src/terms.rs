// SPDX-License-Identifier: AGPL-3.0-or-later

//! `WP_REST_Terms_Controller` for categories, tags and the taxonomies
//! extensions register: `/wp/v2/categories`, `/wp/v2/tags`,
//! `/wp/v2/<rest_base>` and their items. Writes are planned in `write`.

use hyscribe_render::link::item_route;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use hyscribe_model::{Post, Term, TermOrder, TermQuery};
use hyscribe_phpser::{Key, Maybe, Pattern, Value, add_query_arg, encode, maybe_unserialize};
use hyscribe_render::formatting::{sanitize_title, sanitize_title_for_query};

use crate::fields::{Properties, fields_for_response, item_response, links_wanted};
use crate::filters::entry;
use crate::own_types::items_route;
use crate::request::{Arg, Params, collection_args, typed};
use crate::response::{Response, RestError, int, list, paginate_at, text};
use crate::schema::parse_list;
use crate::taxonomies::{field, shown};
use crate::types::{context_arg, items_route_of};
use crate::{Context, Endpoint};

pub(crate) mod write;

/// The schema's properties and their contexts; `parent` only for a
/// hierarchical taxonomy.
const PROPERTIES: &Properties = &[
    ("id", &["view", "embed", "edit"]),
    ("count", &["view", "edit"]),
    ("description", &["view", "edit"]),
    ("link", &["view", "embed", "edit"]),
    ("name", &["view", "embed", "edit"]),
    ("slug", &["view", "embed", "edit"]),
    ("taxonomy", &["view", "embed", "edit"]),
    ("parent", &["view", "edit"]),
    ("meta", &["view", "edit"]),
];

/// The taxonomies served and their REST bases.
const TAXONOMIES: [(&str, &str); 4] = [
    ("category", "categories"),
    ("post_tag", "tags"),
    ("wp_pattern_category", "wp_pattern_category"),
    ("nav_menu", "menus"),
];

/// A taxonomy an extension registered, as `/wp/v2/taxonomies` shows it. One
/// is made for each distinct registration and kept for the process, as the
/// routes of core's taxonomies are static, within the bounds of the post
/// types' ([`crate::posts::room`]).
#[derive(Debug)]
pub(crate) struct Own {
    name: String,
    /// The [`READ`] fields of the registration.
    fields: Value,
    /// The route of its terms and of one term.
    routes: (String, String),
}

/// The registered fields this controller reads. The rest, such as labels,
/// may differ from one request to the next.
const READ: [&str; 4] = [
    "capabilities",
    "hierarchical",
    "rest_base",
    "rest_namespace",
];

/// Every registration made so far, so each is leaked once.
static OWN: std::sync::Mutex<Vec<&'static Own>> = std::sync::Mutex::new(Vec::new());

thread_local! {
    /// The taxonomies of the request this thread serves.
    static CURRENT: RefCell<Vec<&'static Own>> = const { RefCell::new(Vec::new()) };
}

impl Own {
    /// The taxonomy `name` with the fields `/wp/v2/taxonomies` shows: none
    /// past the bounds of what is kept.
    pub(crate) fn of(name: &str, fields: &Value) -> Option<&'static Own> {
        let read = crate::posts::read_fields(fields, &READ);
        let mut known = OWN
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let found = known
            .iter()
            .find(|own| own.name == name && own.fields == read);
        if let Some(own) = found {
            return Some(own);
        }
        let of_name = known.iter().filter(|own| own.name == name).count();
        if !crate::posts::room((of_name, known.len()), encode(&read).len()) {
            return None;
        }
        let route = format!("/wp/v2/{}", field(&read, &["rest_base"]));
        let own: &'static Own = Box::leak(Box::new(Own {
            name: name.into(),
            fields: read,
            routes: (route.clone(), format!("{route}/(?P<id>[\\d]+)")),
        }));
        known.push(own);
        Some(own)
    }
}

/// Reads the taxonomies the request's extensions registered that this
/// controller serves: shown in REST under `wp/v2`, not core's, and under a
/// base no route registered before them has, as the first answers.
pub(crate) fn read_own(context: &Context) {
    let registered = context.catalog().taxonomies.iter();
    let own = registered.filter_map(|(name, fields)| {
        let name = String::from_utf8_lossy(&name.to_php_string()).into_owned();
        if crate::taxonomies::registered(&name) || field(fields, &["rest_namespace"]) != "wp/v2" {
            return None;
        }
        let taken = |route: &str| {
            crate::routes::methods_of(route).is_some() || crate::posts::own_route(route).is_some()
        };
        Own::of(&name, fields).filter(|own| !taken(&own.routes.0))
    });
    let own = own.collect();
    CURRENT.with_borrow_mut(|current| *current = own);
}

/// The extension's taxonomy whose route is `regex`, and whether it is the
/// route of one term.
fn own_route(regex: &str) -> Option<(&'static Own, bool)> {
    CURRENT.with_borrow(|known| {
        known.iter().find_map(|own| {
            let single = regex == own.routes.1;
            (single || regex == own.routes.0).then_some((*own, single))
        })
    })
}

/// The tags' route like the route `regex` of an extension's taxonomy, whose
/// controller they share.
pub(crate) fn like(regex: &str) -> Option<&'static str> {
    own_route(regex).map(|(_, single)| match single {
        true => "/wp/v2/tags/(?P<id>[\\d]+)",
        false => "/wp/v2/tags",
    })
}

/// The taxonomy an extension registered whose route is `regex`, with the
/// route of core's taxonomy as nested as it is.
pub(crate) fn own_like(regex: &str) -> Option<(&'static str, &'static str)> {
    let (own, single) = own_route(regex)?;
    let like = match (hierarchical(&own.name), single) {
        (true, true) => "/wp/v2/categories/(?P<id>[\\d]+)",
        (true, false) => "/wp/v2/categories",
        (false, true) => "/wp/v2/tags/(?P<id>[\\d]+)",
        (false, false) => "/wp/v2/tags",
    };
    Some((&own.name, like))
}

/// The route of an extension's taxonomy that `path` is and has an endpoint
/// for `method`.
pub(crate) fn own_match(method: &str, path: &[u8]) -> Option<crate::routes::Matched> {
    let own = CURRENT.with_borrow(Clone::clone);
    let routes = own.iter().flat_map(|own| [&own.routes.0, &own.routes.1]);
    // A base may be the start of another's, so a route that lacks the
    // method leaves the path to those after it.
    routes.into_iter().find_map(|regex| {
        let pattern = Pattern::caseless(&format!("^{regex}$"))?;
        let params = crate::routes::named(&pattern, path)?;
        let methods = like(regex).and_then(crate::routes::methods_of);
        let methods = methods.unwrap_or_default();
        let endpoint = crate::routes::serving(methods.iter(), method)?;
        Some(crate::routes::Matched {
            regex,
            methods,
            endpoint,
            params,
        })
    })
}

/// The taxonomy of the route.
fn taxonomy(params: &Params) -> &'static str {
    if let Some((own, _)) = own_route(params.route) {
        return &own.name;
    }
    let base = params.route.trim_start_matches("/wp/v2/").split('/').next();
    let found = TAXONOMIES.iter().find(|(_, known)| base == Some(*known));
    found.map_or("post_tag", |(taxonomy, _)| taxonomy)
}

/// A menu has no count, link or taxonomy, but its locations and whether
/// it takes new pages.
const MENU: &Properties = &[
    ("locations", &["view", "edit"]),
    ("auto_add", &["view", "edit"]),
];

/// The fields of a taxonomy shown in REST, core's or of the request's
/// registrations.
fn fields_of(taxonomy: &str) -> &'static Value {
    let own = || {
        CURRENT.with_borrow(|known| {
            let own = known.iter().find(|own| own.name == taxonomy);
            own.map(|own| &own.fields)
        })
    };
    shown(taxonomy).or_else(own).unwrap_or(&Value::Null)
}

/// `$taxonomy->object_type`, with the types extensions registered for it.
fn object_types(context: &Context, taxonomy: &str) -> Vec<String> {
    let known = context.catalog().taxonomies.iter();
    let mut found = known.filter(|(name, _)| name.to_php_string() == taxonomy.as_bytes());
    let types = found.next().and_then(|(_, fields)| fields.get_str("types"));
    let types = types.and_then(Value::as_array).unwrap_or_default().iter();
    types
        .map(|(_, ty)| String::from_utf8_lossy(&ty.to_php_string()).into_owned())
        .collect()
}

/// `current_user_can( $taxonomy->cap->$cap )`.
fn can(context: &Context, taxonomy: &str, cap: &str) -> bool {
    let cap = field(fields_of(taxonomy), &["capabilities", cap]);
    context.catalog().allows(context, &cap)
}

pub(crate) fn hierarchical(taxonomy: &str) -> bool {
    fields_of(taxonomy).get_str("hierarchical") == Some(&Value::Bool(true))
}

fn properties(taxonomy: &str) -> Vec<(&'static str, &'static [&'static str])> {
    let menu = taxonomy == "nav_menu";
    let dropped = |name: &str| menu && matches!(name, "count" | "link" | "taxonomy");
    let extra = if menu { MENU } else { &[] };
    PROPERTIES
        .iter()
        .filter(|(name, _)| *name != "parent" || hierarchical(taxonomy))
        .filter(|(name, _)| !dropped(name))
        .chain(extra)
        .copied()
        .collect()
}

/// The arguments of the collection of `taxonomy`.
fn items_args(taxonomy: &'static str) -> Vec<Arg> {
    let mut args = collection_args();
    let ids = r#"{"type":"array","items":{"type":"integer"},"default":[]}"#;
    args.push(typed("exclude", ids));
    args.push(typed("include", ids));
    if !hierarchical(taxonomy) {
        args.push(typed("offset", r#"{"type":"integer"}"#));
    }
    let order = r#"{"type":"string","default":"asc","enum":["asc","desc"]}"#;
    args.push(typed("order", order));
    let orderby = r#"{"type":"string","default":"name","enum":["id","include","name","slug","include_slugs","term_group","description","count"]}"#;
    args.push(typed("orderby", orderby));
    let hide = r#"{"type":"boolean","default":false}"#;
    args.push(typed("hide_empty", hide));
    if hierarchical(taxonomy) {
        args.push(typed("parent", r#"{"type":"integer"}"#));
    }
    args.push(typed("post", r#"{"type":"integer","default":null}"#));
    let slugs = r#"{"type":"array","items":{"type":"string"}}"#;
    args.push(typed("slug", slugs));
    args
}

/// The endpoints of the route `regex`, if ported.
pub(crate) fn endpoints(regex: &str) -> Option<Vec<Endpoint>> {
    let (taxonomy, single) = match regex {
        "/wp/v2/categories" => ("category", false),
        "/wp/v2/tags" => ("post_tag", false),
        "/wp/v2/categories/(?P<id>[\\d]+)" => ("category", true),
        "/wp/v2/tags/(?P<id>[\\d]+)" => ("post_tag", true),
        _ => own_route(regex).map(|(own, single)| (own.name.as_str(), single))?,
    };
    Some(taxonomy_endpoints(taxonomy, single))
}

/// The endpoints of a taxonomy's collection, or of its single terms; each
/// finds its taxonomy from the route.
pub(crate) fn taxonomy_endpoints(taxonomy: &'static str, single: bool) -> Vec<Endpoint> {
    if !single {
        return vec![
            Endpoint {
                args: items_args(taxonomy),
                permission: items_permission,
                callback: Some(items),
            },
            Endpoint {
                args: write::save_args(taxonomy, true),
                permission: create_permission,
                callback: None,
            },
        ];
    }
    let id = || typed("id", r#"{"type":"integer"}"#);
    let mut update = vec![id()];
    update.extend(write::save_args(taxonomy, false));
    let writer = |args, permission| Endpoint {
        args,
        permission,
        callback: None,
    };
    vec![
        Endpoint {
            args: vec![id(), context_arg()],
            permission: item_permission,
            callback: Some(item),
        },
        writer(update, update_permission),
        writer(write::delete_args(), delete_permission),
    ]
}

/// `get_items_permissions_check()`.
fn items_permission(context: &Context, params: &Params) -> Result<(), RestError> {
    let taxonomy = taxonomy(params);
    if params.context() == b"edit" && !can(context, taxonomy, "edit_terms") {
        let message = "Sorry, you are not allowed to edit terms in this taxonomy.";
        return Err(context.forbidden("rest_forbidden_context", message));
    }
    if let Some(id) = post_param(params) {
        let Some(post) = context.site.post(id) else {
            return Err(RestError::status(
                "rest_post_invalid_id",
                "Invalid post ID.",
                400,
            ));
        };
        if !may_read_terms(context, taxonomy, &post) {
            let message = "Sorry, you are not allowed to view terms for this post.";
            return Err(context.forbidden("rest_forbidden_context", message));
        }
    }
    menus_access(context, taxonomy)
}

/// The menus' `check_has_read_only_access()`, after the terms' checks.
fn menus_access(context: &Context, taxonomy: &str) -> Result<(), RestError> {
    if taxonomy != "nav_menu" || crate::posts::reads_menus(context) {
        return Ok(());
    }
    let message = "Sorry, you are not allowed to view menus.";
    Err(context.forbidden("rest_cannot_view", message))
}

/// `! empty( $request['post'] )`, as an ID.
fn post_param(params: &Params) -> Option<u64> {
    let post = params.get("post")?;
    (!post.is_empty()).then(|| u64::try_from(post.to_int()).unwrap_or_default())
}

/// `check_read_terms_permission_for_post()`.
fn may_read_terms(context: &Context, taxonomy: &str, post: &Post) -> bool {
    let in_taxonomy = object_types(context, taxonomy).contains(&post.post_type);
    // `is_post_publicly_viewable()`: of a viewable type, published.
    let own = context.site.reads().post_types().iter();
    let mut own = own.filter(|own| own.name == post.post_type);
    let viewable = crate::types::viewable(&post.post_type) || own.any(|own| own.viewable());
    let viewable = viewable && post.status == "publish";
    in_taxonomy && (viewable || context.can_for("read_post", post.id))
}

/// The ID asked for, `(int) $id`.
fn id_param(params: &Params) -> u64 {
    params
        .get("id")
        .map_or(0, |id| u64::try_from(id.to_int()).unwrap_or_default())
}

/// `get_term()` of the route's taxonomy.
fn get_term(context: &Context, params: &Params) -> Result<Term, RestError> {
    let id = id_param(params);
    let query = TermQuery {
        taxonomy: taxonomy(params).into(),
        include: vec![id],
        ..TermQuery::default()
    };
    // No term has the ID 0, which `(int) $id <= 0` refuses.
    let found = context.site.terms(&query).into_iter().next();
    found.ok_or_else(|| RestError::status("rest_term_invalid", "Term does not exist.", 404))
}

/// `create_item_permissions_check()`.
fn create_permission(context: &Context, params: &Params) -> Result<(), RestError> {
    let taxonomy = taxonomy(params);
    let cap = if hierarchical(taxonomy) {
        "edit_terms"
    } else {
        "assign_terms"
    };
    if can(context, taxonomy, cap) {
        return Ok(());
    }
    let message = "Sorry, you are not allowed to create terms in this taxonomy.";
    Err(context.forbidden("rest_cannot_create", message))
}

/// `update_item_permissions_check()`.
fn update_permission(context: &Context, params: &Params) -> Result<(), RestError> {
    let term = get_term(context, params)?;
    if context.can_for("edit_term", term.id) {
        return Ok(());
    }
    let message = "Sorry, you are not allowed to edit this term.";
    Err(context.forbidden("rest_cannot_update", message))
}

/// `delete_item_permissions_check()`.
fn delete_permission(context: &Context, params: &Params) -> Result<(), RestError> {
    let term = get_term(context, params)?;
    if context.can_for("delete_term", term.id) {
        return Ok(());
    }
    let message = "Sorry, you are not allowed to delete this term.";
    Err(context.forbidden("rest_cannot_delete", message))
}

/// `get_item_permissions_check()`.
fn item_permission(context: &Context, params: &Params) -> Result<(), RestError> {
    let term = get_term(context, params)?;
    if params.context() == b"edit" && !context.can_for("edit_term", term.id) {
        let message = "Sorry, you are not allowed to edit this term.";
        return Err(context.forbidden("rest_forbidden_context", message));
    }
    menus_access(context, taxonomy(params))
}

/// `get_item()`.
fn item(context: &Context, params: &Params) -> Result<Response, RestError> {
    get_term(context, params).map(|term| prepare(context, params, &term))
}

/// A parameter's integers, `wp_parse_id_list()`.
pub(crate) fn ids(params: &Params, name: &str) -> Vec<u64> {
    let value = params.get(name).cloned().unwrap_or_default();
    let list = parse_list(&value).into_iter();
    once(list.map(|(_, id)| id.to_int().unsigned_abs()))
}

/// `array_unique()` of `ids`.
pub(crate) fn once(ids: impl Iterator<Item = u64>) -> Vec<u64> {
    let mut seen = HashSet::new();
    ids.filter(|id| seen.insert(*id)).collect()
}

/// The query `get_items()` prepares, without its page.
fn prepared(params: &Params) -> TermQuery {
    let taxonomy = taxonomy(params);
    let slugs: Vec<Vec<u8>> = parse_list(&params.get("slug").cloned().unwrap_or_default())
        .iter()
        .map(|(_, slug)| slug.to_php_string())
        .collect();
    let include = ids(params, "include");
    let order = match params.text("orderby").as_slice() {
        b"id" => TermOrder::TermId,
        b"include" if !include.is_empty() => TermOrder::Include,
        b"include_slugs" if !slugs.is_empty() => TermOrder::Slugs,
        b"slug" => TermOrder::Slug,
        b"term_group" => TermOrder::TermGroup,
        b"description" => TermOrder::Description,
        b"count" => TermOrder::Count,
        _ => TermOrder::Name,
    };
    let objects: Vec<u64> = post_param(params).into_iter().collect();
    let search = params.text("search");
    let parent = params
        .get("parent")
        .filter(|_| hierarchical(taxonomy))
        .map(hyscribe_phpser::Value::to_int)
        .filter(|parent| *parent != 0 || params.get("parent") == Some(&Value::Int(0)));
    let descending = params.text("order") == b"desc";
    TermQuery {
        taxonomy: taxonomy.into(),
        exclude: if include.is_empty() {
            ids(params, "exclude")
        } else {
            Vec::new()
        },
        order: Some((order, descending)),
        search: (!Value::String(search.clone()).is_empty())
            .then(|| String::from_utf8_lossy(&search).into_owned()),
        nonempty: objects.is_empty() && params.get("hide_empty") == Some(&Value::Bool(true)),
        parent: parent.map(i64::unsigned_abs),
        slugs: slugs
            .iter()
            .map(|slug| {
                if order == TermOrder::Slugs {
                    sanitize_title_for_query(slug)
                } else {
                    sanitize_title(slug)
                }
            })
            .collect(),
        include,
        objects,
        ..TermQuery::default()
    }
}

/// The arguments `get_items()` hands `rest_{$taxonomy}_query`.
fn query_args(params: &Params, taxonomy: &str, offset: u64) -> Vec<(Key, Value)> {
    let mapped = [
        ("exclude", "exclude"),
        ("include", "include"),
        ("order", "order"),
        ("orderby", "orderby"),
        ("post", "post"),
        ("hide_empty", "hide_empty"),
        ("per_page", "number"),
        ("search", "search"),
        ("slug", "slug"),
    ];
    let given = |(name, var): &(&str, &str)| Some(entry(var, params.get(name)?.clone()));
    let mut args = vec![entry("taxonomy", text(taxonomy))];
    args.extend(mapped.iter().filter_map(given));
    if params.text("orderby") == b"include_slugs" {
        for (_, by) in args
            .iter_mut()
            .filter(|(key, _)| *key == Key::String(b"orderby".to_vec()))
        {
            *by = text("slug__in");
        }
    }
    args.push(entry("offset", int(offset)));
    let parent = params.get("parent").filter(|_| hierarchical(taxonomy));
    let parent = parent.filter(|parent| !parent.is_empty() || **parent == Value::Int(0));
    args.extend(parent.map(|parent| entry("parent", parent.clone())));
    args
}

/// Puts what `rest_{$taxonomy}_query` changed on `query`, and answers how
/// many terms to list from where; none for an argument that is not served.
fn changed(
    args: &crate::filters::Args,
    query: &mut TermQuery,
    (mut per_page, mut offset): (u64, u64),
) -> Option<(u64, u64)> {
    for name in args.changed() {
        match name {
            "include" => query.include = args.ids(name)?,
            "exclude" => query.exclude = args.ids(name)?,
            "hide_empty" => {
                let hides = args.get(name).is_none_or(|hides| !hides.is_empty());
                query.nonempty = query.objects.is_empty() && hides;
            }
            "parent" => query.parent = Some(args.number(name)?),
            "order" => {
                let descending = args.descending()?;
                query.order = query.order.map(|(by, _)| (by, descending));
            }
            "number" => per_page = args.per_page(name)?,
            "offset" => offset = args.number(name)?,
            _ => return None,
        }
    }
    // `get_terms()` reads `exclude` only without an `include`.
    if !query.include.is_empty() {
        query.exclude.clear();
    }
    Some((per_page, offset))
}

/// `get_items()`.
fn items(context: &Context, params: &Params) -> Result<Response, RestError> {
    let int = |name| {
        params
            .get(name)
            .map_or(0, |value| value.to_int().unsigned_abs())
    };
    let mut per_page = int("per_page").max(1);
    let mut query = prepared(params);
    let hierarchical = hierarchical(&query.taxonomy);
    // Only a flat taxonomy's collection registers `offset`.
    let (mut offset, mut cast) = match int("offset") {
        offset if offset > 0 && !hierarchical => {
            (offset, i64::try_from(offset).unwrap_or(i64::MAX))
        }
        _ => (
            crate::request::page_offset(int("page"), per_page),
            crate::request::page_offset_cast(int("page"), per_page),
        ),
    };
    let name = taxonomy(params);
    let args = || query_args(params, name, offset);
    if let Some(args) = crate::filters::query_args(context, params, name, args)? {
        (per_page, offset) = changed(&args, &mut query, (per_page, offset))
            .ok_or_else(|| crate::filters::refused(context, name))?;
        cast = i64::try_from(offset).unwrap_or(i64::MAX);
    }
    let tree = hierarchical && (query.nonempty || query.parent.is_some_and(|parent| parent > 0));
    let hierarchy = if tree {
        hierarchy(context, &query.taxonomy)?
    } else {
        Tree::new()
    };
    let childless = query
        .parent
        .is_some_and(|parent| parent > 0 && !hierarchy.contains_key(&parent));
    let total = if childless {
        0
    } else {
        context.site.count_terms(&query)
    };
    let found = if childless {
        Vec::new()
    } else if hierarchical {
        // A hierarchical taxonomy's terms are queried whole, as PHP queries
        // them, then paged; with `hide_empty`, empty terms with terms under
        // them that are not are kept.
        let all = context.site.terms(&TermQuery {
            nonempty: false,
            ..query.clone()
        });
        let every = context.site.terms(&TermQuery {
            taxonomy: query.taxonomy.clone(),
            ..TermQuery::default()
        });
        let above = above_counted(&every, &hierarchy);
        let kept = all
            .into_iter()
            .filter(|term| !query.nonempty || term.count > 0 || above.contains(&term.id));
        let skip = usize::try_from(offset).unwrap_or(usize::MAX);
        let take = usize::try_from(per_page).unwrap_or(usize::MAX);
        kept.skip(skip).take(take).collect()
    } else {
        context.site.terms(&TermQuery {
            limit: Some(per_page),
            offset,
            ..query.clone()
        })
    };
    let mut response = if context.head {
        Response::new(Value::Array(Vec::new()), 200)
    } else {
        let edit = params.context() == b"edit";
        let data = found
            .iter()
            .filter(|term| !edit || context.can_for("edit_term", term.id))
            .map(|term| prepare(context, params, term).into_data())
            .collect();
        Response::new(list(data), 200)
    };
    let pages = total.div_ceil(per_page);
    let page = crate::request::page_of_offset(cast, per_page);
    let route = terms_route(&query.taxonomy);
    paginate_at(
        &mut response,
        (total, pages, page),
        &params.get,
        &context.rest_url(&route),
    );
    Ok(response)
}

/// The terms directly under each term that has any.
pub(crate) type Tree = HashMap<u64, Vec<u64>>;

/// The most terms the filters of a request ask for with those under them,
/// and a hierarchy is read from where it is not stored, well under the
/// values one query binds.
pub(crate) const MAX_TERMS: usize = 5_000;

/// `_get_term_hierarchy()` of a hierarchical taxonomy: the stored
/// `{$taxonomy}_children`, each parent and its children, if an array; else
/// the one its terms make. PHP stores that one, which is left unwritten
/// here, as in every read that needs it.
pub(crate) fn hierarchy(context: &Context, taxonomy: &str) -> Result<Tree, RestError> {
    let stored = context.site.option(&format!("{taxonomy}_children"));
    let parents = match stored.as_deref().map(maybe_unserialize) {
        Some(Maybe::Value(Value::Array(parents))) => parents,
        _ => return unstored(context, taxonomy),
    };
    let ids = |children: &Value| {
        let children = children.as_array().unwrap_or_default();
        children
            .iter()
            .map(|(_, id)| id.to_int().unsigned_abs())
            .collect()
    };
    let mut tree = Tree::new();
    for (parent, children) in &parents {
        let parent = Value::String(parent.to_php_string()).to_int();
        tree.entry(parent.unsigned_abs())
            .or_insert_with(|| ids(children));
    }
    Ok(tree)
}

/// The hierarchy that `_get_term_hierarchy()` makes of the terms of
/// `taxonomy`, each parent's children in the order of their IDs.
fn unstored(context: &Context, taxonomy: &str) -> Result<Tree, RestError> {
    let every = TermQuery {
        taxonomy: taxonomy.into(),
        ..TermQuery::default()
    };
    if context.site.count_terms(&every) > MAX_TERMS as u64 {
        return Err(RestError::not_ported());
    }
    let mut terms = context.site.terms(&every);
    terms.sort_by_key(|term| term.id);
    let mut tree = Tree::new();
    for term in terms.iter().filter(|term| term.parent > 0) {
        tree.entry(term.parent).or_default().push(term.id);
    }
    Ok(tree)
}

/// The terms of `tree` with one of `terms` that has posts under them, at any
/// depth: each is found once, from the counted terms up.
fn above_counted(terms: &[Term], tree: &Tree) -> HashSet<u64> {
    let mut parents = Tree::new();
    for (parent, children) in tree {
        for child in children {
            parents.entry(*child).or_default().push(*parent);
        }
    }
    let counted = terms.iter().filter(|term| term.count > 0);
    let mut next: Vec<u64> = counted.map(|term| term.id).collect();
    let mut above = HashSet::new();
    while let Some(id) = next.pop() {
        for parent in parents.get(&id).into_iter().flatten() {
            if above.insert(*parent) {
                next.push(*parent);
            }
        }
    }
    above
}

/// `rest_get_route_for_taxonomy_items()`.
pub(crate) fn terms_route(taxonomy: &str) -> String {
    items_route(true, taxonomy, fields_of(taxonomy))
}

/// `prepare_item_for_response()`.
fn prepare(context: &Context, params: &Params, term: &Term) -> Response {
    let response = prepared_item(context, params, term);
    let taxonomy = taxonomy(params);
    let object = || hyscribe_render::term_template::wp_term(taxonomy, term);
    crate::filters::prepared(context, params, taxonomy, response, object)
}

/// [`prepare`] before its filter.
fn prepared_item(context: &Context, params: &Params, term: &Term) -> Response {
    if context.head {
        return Response::new(Value::Array(Vec::new()), 200);
    }
    let taxonomy = taxonomy(params);
    let properties = properties(taxonomy);
    let wanted = fields_for_response(params, &properties);
    let locations = || crate::navigation::menu_locations(context, term.id);
    let fields: [(&str, &dyn Fn() -> Value); 11] = [
        ("id", &|| int(term.id)),
        ("count", &|| int(term.count)),
        ("description", &|| text(term.description.clone())),
        ("link", &|| text(context.site.term_link(taxonomy, term))),
        ("name", &|| text(term.name.clone())),
        ("slug", &|| text(term.slug.clone())),
        ("taxonomy", &|| text(taxonomy)),
        ("parent", &|| int(term.parent)),
        ("meta", &|| Value::Array(Vec::new())),
        ("locations", &|| {
            list(locations().into_iter().map(text).collect())
        }),
        ("auto_add", &|| {
            Value::Bool(crate::navigation::auto_add(context, term.id))
        }),
    ];
    let mut response = item_response(&fields, &wanted, &properties, &params.context());
    if links_wanted(&wanted) {
        let route = terms_route(taxonomy);
        crate::self_link(context, &mut response, &item_route(&route, term.id));
        response.add_link("collection", context.rest_url(&route));
        let about = format!("/wp/v2/taxonomies/{taxonomy}");
        response.add_link("about", context.rest_url(&about));
        let parent = TermQuery {
            taxonomy: taxonomy.into(),
            include: vec![term.parent],
            ..TermQuery::default()
        };
        if !context.site.terms(&parent).is_empty() {
            let up = context.rest_url(&item_route(&route, term.parent));
            response.add_link_with("up", up, vec![("embeddable", Value::Bool(true))]);
        }
        let base = field(fields_of(taxonomy), &["rest_base"]);
        let id = term.id.to_string();
        let types = object_types(context, taxonomy);
        let routes = types.iter().filter_map(|ty| items_route_of(context, ty));
        // One without a route is left out.
        let routes = routes.filter(|route| !route.is_empty());
        for path in routes {
            let url = context.rest_url(&path);
            let href = add_query_arg(&[(base.as_bytes(), Some(id.as_bytes()))], url.as_bytes());
            let href = String::from_utf8_lossy(&href).into_owned();
            response.add_link("https://api.w.org/post_type", href);
        }
        let locations = if taxonomy == "nav_menu" {
            locations()
        } else {
            Vec::new()
        };
        for location in locations {
            let location = String::from_utf8_lossy(&location);
            let href = context.rest_url(&format!("/wp/v2/menu-locations/{location}"));
            let embeddable = vec![("embeddable", Value::Bool(true))];
            response.add_link_with("https://api.w.org/menu-location", href, embeddable);
        }
    }
    response
}

#[cfg(test)]
mod tests {
    use hyscribe_phpser::Key;

    use super::*;

    fn params(route: &'static str, get: &[(&str, Value)]) -> Params {
        let get = get
            .iter()
            .map(|(name, value)| (Key::String(name.as_bytes().to_vec()), value.clone()));
        Params {
            route,
            get: get.collect(),
            ..Params::default()
        }
    }

    #[test]
    fn the_term_filter_gets_slug_order_and_only_a_hierarchical_parent() {
        let slugs = list(vec![text("second"), text("first")]);
        for (taxonomy, parent, expected) in [
            ("category", int(0), Some(int(0))),
            ("category", int(3), Some(int(3))),
            ("category", text("0"), None),
            ("post_tag", int(3), None),
        ] {
            let get = [
                ("orderby", text("include_slugs")),
                ("slug", slugs.clone()),
                ("parent", parent),
            ];
            let args = query_args(&params("/wp/v2/categories", &get), taxonomy, 4);
            let mut wanted = vec![
                entry("taxonomy", text(taxonomy)),
                entry("orderby", text("slug__in")),
                entry("slug", slugs.clone()),
                entry("offset", int(4)),
            ];
            wanted.extend(expected.map(|value| entry("parent", value)));
            assert_eq!(args, wanted);
        }
    }

    #[test]
    fn a_filtered_term_list_keeps_its_order_key_and_takes_the_page_and_parent() {
        let mut query = prepared(&params("/wp/v2/categories", &[("orderby", text("count"))]));
        let excluded = entry("exclude", list(vec![int(2)]));
        let args = crate::filters::Args::of(vec![excluded], &["exclude"]);
        assert_eq!(changed(&args, &mut query, (10, 0)), Some((10, 0)));
        assert_eq!(query.exclude, [2]);
        let all = vec![
            entry("include", list(vec![int(2)])),
            entry("parent", int(0)),
            entry("order", text("desc")),
            entry("number", int(3)),
            entry("offset", int(6)),
        ];
        let names = ["include", "parent", "order", "number", "offset"];
        let args = crate::filters::Args::of(all, &names);
        assert_eq!(changed(&args, &mut query, (10, 0)), Some((3, 6)));
        assert_eq!(query.parent, Some(0));
        assert_eq!(query.order, Some((TermOrder::Count, true)));
        assert_eq!(query.include, [2]);
        assert!(query.exclude.is_empty());
        for name in [
            "include",
            "exclude",
            "parent",
            "order",
            "number",
            "offset",
            "childless",
        ] {
            let args = crate::filters::Args::of(vec![entry(name, text("x"))], &[name]);
            assert_eq!(changed(&args, &mut query, (10, 0)), None, "{name}");
        }
    }

    /// Empty terms are left out as asked, and by default when the argument
    /// is taken out, but never of a post's own terms.
    #[test]
    fn a_changed_hide_empty_is_the_query_s() {
        let hides = |given: Option<Value>, objects: Vec<u64>| {
            let given = given.map(|value| crate::filters::entry("hide_empty", value));
            let args = crate::filters::Args::of(given.into_iter().collect(), &["hide_empty"]);
            let mut query = TermQuery {
                objects,
                ..prepared(&params("/wp/v2/tags", &[]))
            };
            assert_eq!(changed(&args, &mut query, (10, 0)), Some((10, 0)));
            query.nonempty
        };
        assert!(hides(Some(Value::Bool(true)), Vec::new()));
        assert!(!hides(Some(Value::Bool(false)), Vec::new()));
        assert!(hides(None, Vec::new()));
        assert!(!hides(Some(Value::Bool(true)), vec![871]));
        assert!(!hides(Some(Value::Bool(false)), vec![871]));
    }

    /// `get_items()`'s orders: `include` and `include_slugs` only with the
    /// list they order by, else by name; the slugs ordered by are
    /// `sanitize_title_for_query()`'s, as `parse_orderby()` lists them.
    #[test]
    fn orders_are_prepared_as_php_prepares_them() {
        let text = |t: &str| Value::String(t.as_bytes().to_vec());
        let tags = "/wp/v2/tags";
        let order = |get: &[(&str, Value)]| prepared(&params(tags, get)).order;
        for (name, expected) in [
            ("id", TermOrder::TermId),
            ("slug", TermOrder::Slug),
            ("term_group", TermOrder::TermGroup),
            ("description", TermOrder::Description),
            ("count", TermOrder::Count),
            ("include", TermOrder::Name),
            ("include_slugs", TermOrder::Name),
        ] {
            assert_eq!(
                order(&[("orderby", text(name))]),
                Some((expected, false)),
                "{name}"
            );
        }
        let slugs = [
            ("orderby", text("include_slugs")),
            ("slug", text("a\u{a0}b")),
        ];
        let query = prepared(&params(tags, &slugs));
        assert_eq!(query.order, Some((TermOrder::Slugs, false)));
        assert_eq!(
            query.slugs,
            [sanitize_title_for_query("a\u{a0}b".as_bytes())]
        );
        let query = prepared(&params(tags, &[("slug", text("a\u{a0}b"))]));
        assert_eq!(query.slugs, [sanitize_title("a\u{a0}b".as_bytes())]);
        assert_ne!(
            sanitize_title("a\u{a0}b".as_bytes()),
            sanitize_title_for_query("a\u{a0}b".as_bytes())
        );
    }

    /// A term keeps its place in a list without empty terms where one under
    /// it has posts, however deep, in a stored hierarchy that runs in a
    /// circle too.
    #[test]
    fn a_counted_term_keeps_those_above_it() {
        let tree = Tree::from([(1, vec![2, 3]), (3, vec![4, 3]), (4, vec![5, 1])]);
        let term = |id, count| Term {
            id,
            count,
            ..Term::default()
        };
        let mut terms = vec![term(1, 0), term(2, 0), term(3, 0), term(4, 0), term(5, 1)];
        assert_eq!(above_counted(&terms, &tree), HashSet::from([1, 3, 4]));
        terms.pop();
        assert_eq!(above_counted(&terms, &tree), HashSet::new());
        // As deep as it is wide: neither a call nor a scan for each term.
        let last = 200_000;
        let chain: Tree = (1..last).map(|id| (id, vec![id + 1])).collect();
        let above = above_counted(&[term(last, 1)], &chain);
        assert_eq!(above.len(), usize::try_from(last).unwrap() - 1);
    }

    #[test]
    fn a_list_s_ids_are_each_read_once() {
        assert_eq!(once([3, 1, 3, 2, 1].into_iter()), [3, 1, 2]);
        assert_eq!(once((0..400_000).map(|id| id % 200_000)).len(), 200_000);
    }
}
