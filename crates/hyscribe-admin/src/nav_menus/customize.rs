// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Customizer's Menus panel (`WP_Customize_Nav_Menus`): the menus and
//! items it opens with, and the lists its items are added from.

use hyscribe_kses::sanitize_key;
use hyscribe_model::StatusFilter;
use hyscribe_model::hooks::apply_filters_among;
use hyscribe_render::formatting::{html_entity_decode_quotes, sanitize_text_field};

use super::*;
use crate::page::{json, object};

#[cfg(test)]
mod tests;

const L10N: &str = include_str!("customize-l10n.json");
const DEFAULTS: &str = r#"{"nav_menu":{"name":"","description":"","parent":0,"auto_add":false},"nav_menu_item":{"object_id":0,"object":"","menu_item_parent":0,"position":0,"type":"custom","title":"","url":"","target":"","attr_title":"","description":"","classes":"","xfn":"","status":"publish","nav_menu_term_id":0,"_invalid":false}}"#;
const LOCATIONS_LIST: &str = include_str!("customize-locations.html");
const LOCATION: &str = include_str!("customize-location.html");
const ITEMS: &str = include_str!("customize-items.html");
const NEW_ITEM: &str = include_str!("customize-new-item.html");
/// Posts of one list and of one page of a search, whose terms are as many.
const LISTED: u32 = 10;
const FOUND: u32 = 20;
/// Core's taxonomies with the labels of those the REST API does not show: a
/// search looks through each, as PHP's names none.
const TAXONOMIES: [(&str, &str); 8] = [
    ("category", ""),
    ("post_tag", ""),
    ("nav_menu", ""),
    ("link_category", "Link Category"),
    ("post_format", "Format"),
    ("wp_theme", "Theme"),
    ("wp_template_part_area", "Template Part Area"),
    ("wp_pattern_category", ""),
];

/// What the panel shows.
#[derive(Default)]
pub struct Customized {
    /// `get_registered_nav_menus()`.
    pub registered: Vec<(String, String)>,
    /// `get_nav_menu_locations()`.
    pub locations: Vec<(Key, Value)>,
    /// The menus, by name.
    pub menus: Vec<Menu>,
    /// The settings a changeset holds a value of, in its order, each with
    /// what the panel holds of it.
    pub changed: Vec<(String, Value)>,
    /// `_wpCustomizeNavMenusSettings`, as JSON.
    pub data: String,
    /// The values the page's templates are filled with.
    pub templates: Templates,
}

/// A menu's section.
pub struct Menu {
    /// Its term's ID, below zero where the preview makes it.
    pub id: i64,
    /// Its name.
    pub name: Vec<u8>,
    /// Its name in a location's list.
    pub choice: String,
    /// `nav_menu[{id}]`'s value.
    pub value: Value,
    /// Its items, in order.
    pub items: Vec<MenuItem>,
}

/// An item's control.
pub struct MenuItem {
    /// Its post's ID, below zero where the preview makes it.
    pub id: i64,
    /// `$item->title`.
    pub label: Vec<u8>,
    /// `nav_menu_item[{id}]`'s value.
    pub value: Value,
}

/// What the panel's JavaScript templates depend on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Templates {
    /// The boxes of the advanced fields.
    pub columns: String,
    /// The nonce that saves which of them are hidden.
    pub nonce: String,
    /// The boxes of a menu's locations.
    pub locations: String,
    /// The sections of the kinds of items to add.
    pub items: String,
}

fn string(bytes: &[u8]) -> Value {
    Value::String(bytes.to_vec())
}

fn id_of(id: u64) -> Value {
    Value::Int(id.cast_signed())
}

/// `html_entity_decode( $text, ENT_QUOTES )`.
fn decoded(text: &[u8]) -> Value {
    Value::String(html_entity_decode_quotes(text))
}

/// The panel, with the settings `ids` of the changeset it opens.
pub fn customized(site: &dyn MenusSite, ids: &[(String, i64, bool)]) -> Customized {
    let registered = site.registered_menus();
    let terms = menus(site);
    let shown = terms.iter().map(|term| Menu {
        id: term.id.cast_signed(),
        name: term.name.clone(),
        choice: esc_html(html_excerpt(&text(&term.name), 40, "&hellip;").as_bytes()),
        value: menu_value(site, Some(term)),
        items: menu_items(site, term, false)
            .iter()
            .map(|item| MenuItem {
                id: item.id.cast_signed(),
                label: item.title.clone(),
                value: item_value(item, term.id),
            })
            .collect(),
    });
    let shown = shown.collect();
    let changed = ids.iter().map(|(name, id, menu)| {
        let value = match (site.previewed_setting(name), menu) {
            (Some(value), true) => value,
            (Some(value), false) => previewed_value(site, value),
            (None, true) => {
                let term = u64::try_from(*id).ok().and_then(|id| term(site, id, MENU));
                menu_value(site, term.as_ref())
            }
            (None, false) => stored_item(site, *id),
        };
        (name.clone(), value)
    });
    let types = item_types(site);
    Customized {
        changed: changed.collect(),
        data: data(site, &terms, &registered, &types),
        templates: Templates {
            columns: columns(site),
            nonce: site.nonce("screen-options-nonce"),
            locations: locations_list(&registered),
            items: sections_of(site, &types),
        },
        locations: locations(site),
        menus: shown,
        registered,
    }
}

const MENU: &str = "nav_menu";

/// `WP_Customize_Nav_Menu_Setting::value()` of a menu, the defaults for none.
fn menu_value(site: &dyn MenusSite, menu: Option<&Term>) -> Value {
    let previewed = menu.and_then(|menu| {
        let id = menu.id.cast_signed();
        site.previewed_setting(&format!("nav_menu[{id}]"))
    });
    if let Some(value) = previewed {
        return value;
    }
    let none = Term::default();
    let kept = menu.unwrap_or(&none);
    object(vec![
        ("name", string(&kept.name)),
        ("description", string(&kept.description)),
        ("parent", id_of(kept.parent)),
        (
            "auto_add",
            Value::Bool(menu.is_some() && auto_adds(site, kept.id.cast_signed())),
        ),
    ])
}

/// `WP_Customize_Nav_Menu_Item_Setting::value()` of a stored item of `menu`.
fn item_value(item: &Item, menu: u64) -> Value {
    let number = |bytes: &[u8]| Value::Int(string(bytes).to_int());
    let title = match item.titled {
        true => string(&item.title),
        false => string(b""),
    };
    let url = string(&item.url);
    let mut entries = vec![
        ("menu_item_parent", number(&item.parent)),
        ("object_id", number(&item.object_id)),
        ("object", string(&item.object)),
        ("type", string(&item.kind)),
        (
            "type_label",
            Value::String(kind_label(&item.kind, &item.object)),
        ),
    ];
    match &item.kind[..] {
        b"post_type" | b"taxonomy" => entries.extend([("url", url), ("title", title)]),
        _ => entries.extend([("title", title), ("url", url)]),
    }
    let status = if item.draft { "draft" } else { "publish" };
    entries.extend([
        ("target", string(&item.target)),
        ("attr_title", string(&item.attr_title)),
        ("description", string(&item.description)),
        ("classes", Value::String(item.classes.join(&b' '))),
        ("xfn", string(&item.xfn)),
        ("nav_menu_term_id", id_of(menu)),
        ("position", Value::Int(item.order)),
        ("status", value(status)),
        ("_invalid", Value::Bool(item.invalid)),
        (
            "original_title",
            decoded(item.original.as_deref().unwrap_or_default()),
        ),
    ]);
    object(entries)
}

/// The value of an item no menu shows, or the defaults for one that is not.
fn stored_item(site: &dyn MenusSite, id: i64) -> Value {
    let post = u64::try_from(id).ok().and_then(|id| site.post(id));
    let Some(post) = post.filter(|post| post.post_type == "nav_menu_item") else {
        let mut defaults = json_decode(DEFAULTS.as_bytes())
            .and_then(|all| all.get_str("nav_menu_item").cloned())
            .unwrap_or(Value::Null);
        wp_array_set(&mut defaults, &["original_title"], value(""));
        wp_array_set(&mut defaults, &["type_label"], value("Custom Link"));
        return defaults;
    };
    let query = TermQuery {
        taxonomy: MENU.into(),
        objects: vec![post.id],
        order: Some((TermOrder::Name, false)),
        ..TermQuery::default()
    };
    let menu = site.list_terms(&query);
    let menu = menu.first().map_or(0, |menu| menu.id);
    item_value(&menu_item(site, &post), menu)
}

/// A previewed item's sanitized value with what the setting adds to it.
fn previewed_value(site: &dyn MenusSite, mut given: Value) -> Value {
    if given.as_array().is_none() {
        return given;
    }
    let bytes = |name: &str| given.get_str(name).map(Value::to_php_string);
    let kind = bytes("type").unwrap_or_default();
    let name = bytes("object").unwrap_or_default();
    let id = given.get_str("object_id").map_or(0, Value::to_int);
    let id = u64::try_from(id).ok().filter(|&id| id != 0);
    let title = match (&kind[..], id) {
        (b"post_type", Some(id)) => site.post(id).map(|post| match admin_title(&post) {
            title if title.is_empty() => untitled(id.cast_signed()),
            title => title,
        }),
        (b"taxonomy", Some(id)) => term(site, id, &text(&name)).map(|term| term.name),
        (b"post_type_archive", _) => post_type_label(&text(&name), "archives").flatten(),
        _ => None,
    };
    let title = decoded(&title.unwrap_or_default());
    wp_array_set(&mut given, &["original_title"], title);
    let label = Value::String(kind_label(&kind, &name));
    wp_array_set(&mut given, &["type_label"], label);
    given
}

/// `get_type_label()` of an item of `kind`.
fn kind_label(kind: &[u8], name: &[u8]) -> Vec<u8> {
    let object = text(name);
    match kind {
        b"post_type" => type_label(&object).unwrap_or_else(|| name.to_vec()),
        b"taxonomy" => taxonomy_name(&object).unwrap_or_else(|| name.to_vec()),
        b"post_type_archive" => b"Post Type Archive".to_vec(),
        _ => b"Custom Link".to_vec(),
    }
}

/// A core post type's singular name, none where it is not registered.
fn type_label(name: &str) -> Option<Vec<u8>> {
    post_type_label(name, "singular_name").map(Option::unwrap_or_default)
}

/// A core taxonomy's singular name.
fn taxonomy_name(name: &str) -> Option<Vec<u8>> {
    let (_, label) = TAXONOMIES.iter().find(|(known, _)| *known == name)?;
    match label.is_empty() {
        true => taxonomy_label(name, "singular_name").flatten(),
        false => Some(label.as_bytes().to_vec()),
    }
}

/// `available_item_types()`.
fn item_types(site: &dyn MenusSite) -> Vec<Value> {
    let types = ["post", "page"].map(|name| ("post_type", name, post_type_label(name, "name")));
    let taxonomies = ["category", "post_tag"];
    let taxonomies = taxonomies.map(|name| ("taxonomy", name, taxonomy_label(name, "name")));
    let mut all: Vec<_> = types.into_iter().chain(taxonomies).collect();
    if site.supports("post-formats") {
        all.push(("taxonomy", "post_format", Some(Some(b"Formats".to_vec()))));
    }
    let entries = all.into_iter().map(|(kind, name, title)| {
        object(vec![
            ("title", Value::String(title.flatten().unwrap_or_default())),
            (
                "type_label",
                Value::String(kind_label(kind.as_bytes(), name.as_bytes())),
            ),
            ("type", value(kind)),
            ("object", value(name)),
        ])
    });
    let types = list(entries.collect());
    let types = apply_filters_among(
        "customize_nav_menu_available_item_types",
        types,
        &[],
        Vec::new(),
    );
    let types = types.as_array().unwrap_or_default().iter();
    types.map(|(_, one)| one.clone()).collect()
}

fn list(entries: Vec<Value>) -> Value {
    Value::Array((0..).map(Key::Int).zip(entries).collect())
}

/// `_wpCustomizeNavMenusSettings`.
fn data(
    site: &dyn MenusSite,
    menus: &[Term],
    registered: &[(String, String)],
    types: &[Value],
) -> String {
    let count = registered.len();
    let description = match count {
        1 => "Your theme can display menus in one location.".to_string(),
        count => format!("Your theme can display menus in {count} locations."),
    };
    let title = if count == 1 {
        "Menu Location"
    } else {
        "Menu Locations"
    };
    let l10n = [("title", title.to_string()), ("description", description)];
    let l10n = json_decode(fill(L10N, &l10n).as_bytes()).unwrap_or(Value::Null);
    let slugs = registered
        .iter()
        .map(|(slug, name)| (Key::from_php_string(slug.clone().into_bytes()), value(name)));
    json(&object(vec![
        (
            "allMenus",
            list(menus.iter().map(|menu| term_object(site, menu)).collect()),
        ),
        ("itemTypes", list(types.to_vec())),
        ("l10n", l10n),
        ("settingTransport", value("postMessage")),
        ("phpIntMax", Value::Int(i64::MAX)),
        (
            "defaultSettingValues",
            json_decode(DEFAULTS.as_bytes()).unwrap_or(Value::Null),
        ),
        ("locationSlugMappedToName", Value::Array(slugs.collect())),
    ]))
}

/// A menu's `WP_Term`. Its `term_taxonomy_id`, which no script reads, is
/// given as the term's ID.
fn term_object(site: &dyn MenusSite, menu: &Term) -> Value {
    let id = id_of(menu.id);
    let setting = format!("nav_menu[{}]", menu.id.cast_signed());
    let named = [
        ("name", string(&menu.name)),
        ("description", string(&menu.description)),
        ("parent", id_of(menu.parent)),
    ];
    let [name, description, parent] = named;
    let zero = ("term_group", Value::Int(0));
    let slug = ("slug", string(&menu.slug));
    let count = ("count", id_of(menu.count));
    let taxonomy = ("taxonomy", value(MENU));
    let raw = ("filter", value("raw"));
    let ids = [("term_id", id.clone()), ("term_taxonomy_id", id)];
    let [term_id, taxonomy_id] = ids;
    object(match site.previewed_setting(&setting) {
        None => vec![
            term_id,
            name,
            slug,
            zero,
            taxonomy_id,
            taxonomy,
            description,
            parent,
            count,
            raw,
        ],
        Some(previewed) => {
            let auto = previewed.get_str("auto_add").cloned();
            let auto = ("auto_add", auto.unwrap_or(Value::Bool(false)));
            vec![
                term_id,
                taxonomy_id,
                slug,
                count,
                zero,
                taxonomy,
                raw,
                name,
                description,
                parent,
                auto,
            ]
        }
    })
}

/// The panel's screen options: a box for each advanced field.
fn columns(site: &dyn MenusSite) -> String {
    let hidden = hidden_columns(site, "nav-menus");
    let boxes = COLUMNS.map(|(key, label)| column_label(key, label, &hidden));
    boxes.concat()
}

/// `WP_Customize_Nav_Menu_Locations_Control::content_template()`, empty for
/// a theme without a menu location.
fn locations_list(registered: &[(String, String)]) -> String {
    if registered.is_empty() {
        return String::new();
    }
    let rows = registered.iter().map(|(location, name)| {
        let values = [
            ("location", esc_attr(location.as_bytes())),
            ("name", name.clone()),
        ];
        fill(LOCATION, &values)
    });
    fill(LOCATIONS_LIST, &[("locations", rows.collect())])
}

/// `print_post_type_container()` of each of `types`, the pages first.
fn sections_of(site: &dyn MenusSite, types: &[Value]) -> String {
    let of = |kind: &Value, name: &str| {
        let given = kind.get_str(name);
        text(&given.map(Value::to_php_string).unwrap_or_default())
    };
    let is_page = |kind: &&Value| of(kind, "object") == "page";
    // PHP keeps the last of the page's.
    let pages = types.iter().rfind(is_page);
    let others = types.iter().filter(|kind| !is_page(kind));
    let sections = pages.into_iter().chain(others).map(|entry| {
        let (kind, name) = (of(entry, "type"), of(entry, "object"));
        let label = post_type_label(&name, "add_new_item").flatten();
        let indent = match (kind.as_str(), label) {
            ("post_type", Some(label)) if may_create(site, &name) => {
                let values = [
                    ("object", esc_attr(name.as_bytes())),
                    ("label", esc_html(&label)),
                ];
                "\t".repeat(20) + &fill(NEW_ITEM, &values) + &"\t".repeat(13)
            }
            ("post_type", _) => "\t".repeat(22),
            _ => "\t".repeat(8),
        };
        let id = format!("available-menu-items-{kind}-{name}");
        let label = entry.get_str("type_label").map(Value::to_php_string);
        let label = label.unwrap_or_else(|| kind.clone().into_bytes());
        fill(
            ITEMS,
            &[
                ("id", esc_attr(id.as_bytes())),
                ("title", esc_html(of(entry, "title").as_bytes())),
                ("indent", indent),
                ("type_label", esc_attr(&label)),
                ("type", esc_attr(kind.as_bytes())),
                ("object", esc_attr(name.as_bytes())),
            ],
        )
    });
    sections.collect()
}

/// Whether the user may create and publish posts of a core type.
pub fn may_create(site: &dyn MenusSite, name: &str) -> bool {
    match name {
        "page" => site.can("edit_pages") && site.can("publish_pages"),
        "post" => site.can("edit_posts") && site.can("publish_posts"),
        _ => false,
    }
}

/// An entry of the lists of items to add.
fn entry(
    id: String,
    (title, original): (&[u8], bool),
    (kind, label, name): (&str, Vec<u8>, &str),
    (object_id, url): (u64, String),
) -> Value {
    let title = decoded(title);
    let mut entries = vec![("id", value(&id)), ("title", title.clone())];
    if original {
        entries.push(("original_title", title));
    }
    entries.extend([
        ("type", value(kind)),
        ("type_label", Value::String(label)),
        ("object", value(name)),
        ("object_id", id_of(object_id)),
        ("url", value(&url)),
    ]);
    object(entries)
}

/// The link to the home page, which stands for the front page.
fn home_entry(site: &dyn MenusSite) -> Value {
    object(vec![
        ("id", value("home")),
        ("title", value("Home")),
        ("type", value("custom")),
        ("type_label", value("Custom Link")),
        ("object", value("")),
        ("url", value(BarSite::home_url(site).trim_end_matches('/'))),
    ])
}

fn post_entry(site: &dyn MenusSite, post: &Post, original: bool) -> Value {
    let title = match post.title.is_empty() {
        true => untitled(post.id.cast_signed()),
        false => post.title.clone(),
    };
    let states = post_states(site, post, "");
    let label = match states.is_empty() {
        true => type_label(&post.post_type).unwrap_or_default(),
        false => states.join(",").into_bytes(),
    };
    entry(
        format!("post-{}", post.id),
        (&title, original),
        ("post_type", label, &post.post_type),
        (post.id, site.permalink(post)),
    )
}

fn term_entry(site: &dyn MenusSite, term: &Term, taxonomy: &str, original: bool) -> Value {
    let label = taxonomy_name(taxonomy).unwrap_or_default();
    entry(
        format!("term-{}", term.id),
        (&term.name, original),
        ("taxonomy", label, taxonomy),
        (term.id, site.term_link(term, taxonomy)),
    )
}

/// The page the option `name` sets, where the front page is a page.
fn fixed_page(site: &dyn MenusSite, name: &str) -> Option<Post> {
    let option = |name: &str| PostsSite::option(site, name).unwrap_or_default();
    if option("show_on_front") != b"page" {
        return None;
    }
    let id = Value::String(option(name)).to_int();
    u64::try_from(id).ok().and_then(|id| site.post(id))
}

/// `ajax_load_available_items()` past its checks: what `wp_send_json_success()`
/// gives, else what `wp_send_json_error()` does. `created` are the posts the
/// changeset made for its menus.
pub fn available(site: &dyn MenusSite, asked: &Asked, created: &[u64]) -> Result<Value, Value> {
    let missing = || value("nav_menus_missing_type_or_object_parameter");
    let post = |name: &str| asked.post(name).cloned();
    let types = match (post("item_types"), post("type"), post("object")) {
        (Some(Value::Array(types)), ..) => types.into_iter().map(|(_, one)| one).collect(),
        (_, Some(kind), Some(name)) => {
            let page = post("page").unwrap_or(Value::Null);
            vec![object(vec![
                ("type", kind),
                ("object", name),
                ("page", page),
            ])]
        }
        _ => return Err(missing()),
    };
    let mut all: Vec<(Key, Value)> = Vec::new();
    for asked in &types {
        let given = |name: &str| asked.get_str(name).filter(|value| !value.is_empty());
        let (Some(kind), Some(name)) = (given("type"), given("object")) else {
            return Err(missing());
        };
        let (kind, name) = (kind.to_php_string(), name.to_php_string());
        let page = given("page").map_or(0, absint);
        let page = u32::try_from(page).unwrap_or(u32::MAX);
        let items = load(
            site,
            (&sanitize_key(&kind), &sanitize_key(&name)),
            page,
            created,
        )?;
        let key = Key::String([&kind[..], b":", &name].concat());
        match all.iter_mut().find(|(known, _)| *known == key) {
            Some((_, known)) => *known = items,
            None => all.push((key, items)),
        }
    }
    Ok(object(vec![("items", Value::Array(all))]))
}

/// `load_available_items_query()`.
fn load(
    site: &dyn MenusSite,
    (kind, name): (&str, &str),
    page: u32,
    created: &[u64],
) -> Result<Value, Value> {
    let mut items = Vec::new();
    let offset = LISTED.saturating_mul(page);
    if kind == "post_type" {
        if post_type_label(name, "name").is_none() {
            return Err(value("nav_menus_invalid_post_type"));
        }
        let mut important = Vec::new();
        let mut posts = Vec::new();
        if page == 0 && name == "page" {
            match fixed_page(site, "page_on_front") {
                Some(front) => important.push(front),
                None => items.push(home_entry(site)),
            }
            important.extend(fixed_page(site, "page_for_posts"));
            let privacy = PostsSite::option(site, "wp_page_for_privacy_policy");
            let privacy = Value::String(privacy.unwrap_or_default()).to_int();
            let privacy = u64::try_from(privacy).ok().and_then(|id| site.post(id));
            important.extend(privacy.filter(|page| page.status == "publish"));
        }
        if page == 0 {
            let created = created.iter().filter_map(|&id| site.post(id));
            posts.extend(created.filter(|post| post.post_type == name));
        }
        let query = PostQuery {
            post_types: vec![name.into()],
            statuses: match name {
                "attachment" => status("inherit"),
                _ => Vec::new(),
            },
            exclude: important.iter().map(|post| post.id).collect(),
            order: vec![(OrderBy::Date, false)],
            limit: LISTED,
            offset,
            ..PostQuery::default()
        };
        posts.extend(important);
        posts.extend(site.list_posts(&query).0);
        items.extend(posts.iter().map(|post| post_entry(site, post, true)));
    }
    if kind == "taxonomy" {
        if taxonomy_label(name, "name").is_none() {
            return Err(value("invalid_taxonomy"));
        }
        let query = TermQuery {
            taxonomy: name.into(),
            order: Some((TermOrder::Count, true)),
            limit: Some(LISTED.into()),
            offset: offset.into(),
            ..TermQuery::default()
        };
        let terms = terms(site, &query);
        items.extend(terms.iter().map(|term| term_entry(site, term, name, true)));
    }
    let args: [&dyn std::any::Any; 3] = [&value(kind), &value(name), &Value::Int(page.into())];
    let hook = "customize_nav_menu_available_items";
    Ok(apply_filters_among(hook, list(items), &args, Vec::new()))
}

fn status(name: &str) -> Vec<StatusFilter> {
    vec![StatusFilter {
        status: name.into(),
        author: None,
        post_type: None,
    }]
}

/// `ajax_search_available_items()` past its checks, as [`available`].
pub fn found(site: &dyn MenusSite, asked: &Asked, created: &[u64]) -> Result<Value, Value> {
    let Some(wanted) = asked.post("search").filter(|wanted| !wanted.is_empty()) else {
        return Err(value("nav_menus_missing_search_parameter"));
    };
    let page = asked.post("page").map_or(0, absint).max(1);
    let page = u32::try_from(page).unwrap_or(u32::MAX);
    let wanted = sanitize_text_field(&wanted.to_php_string());
    let items = search_items(site, &wanted, page, created);
    if items.is_empty() {
        return Err(object(vec![("message", value("No results found."))]));
    }
    Ok(object(vec![("items", items)]))
}

/// `search_available_items_query()`.
fn search_items(site: &dyn MenusSite, wanted: &[u8], page: u32, created: &[u64]) -> Value {
    let searched = checklist::search(wanted);
    let order = match searched.search.is_empty() {
        true => vec![(OrderBy::Date, false)],
        false => vec![(OrderBy::Relevance, false), (OrderBy::Date, false)],
    };
    let query = PostQuery {
        post_types: vec!["post".into(), "page".into()],
        order,
        limit: FOUND,
        offset: FOUND.saturating_mul(page.saturating_sub(1)),
        ..searched
    };
    let mut posts = Vec::new();
    if page == 1 && !created.is_empty() {
        let stubs = PostQuery {
            statuses: status("auto-draft"),
            include: Some(created.to_vec()),
            limit: u32::MAX,
            ..query.clone()
        };
        posts.extend(site.list_posts(&stubs).0);
    }
    posts.extend(site.list_posts(&query).0);
    let posts = posts.iter().map(|post| post_entry(site, post, false));
    let mut items: Vec<Value> = posts.collect();
    items.extend(found_terms(site, wanted, query.offset));
    let home = text(wanted).to_lowercase();
    if "home".contains(&home) && fixed_page(site, "page_on_front").is_none() {
        items.push(home_entry(site));
    }
    let args = object(vec![
        ("pagenum", Value::Int(page.into())),
        ("s", string(wanted)),
    ]);
    apply_filters_among(
        "customize_nav_menu_searched_items",
        list(items),
        &[&args],
        Vec::new(),
    )
}

/// The terms of any taxonomy whose name holds `wanted`, by name.
fn found_terms(site: &dyn MenusSite, wanted: &[u8], offset: u32) -> Vec<Value> {
    let found = site.list_terms(&TermQuery {
        taxonomies: TAXONOMIES.map(|(name, _)| name.into()).into(),
        name_like: Some(text(wanted)),
        order: Some((TermOrder::Name, false)),
        limit: Some(FOUND.into()),
        offset: offset.into(),
        ..TermQuery::default()
    });
    if found.is_empty() {
        return Vec::new();
    }
    let of = TAXONOMIES.map(|(name, _)| {
        let query = TermQuery {
            taxonomy: name.into(),
            include: found.iter().map(|term| term.id).collect(),
            ..TermQuery::default()
        };
        (name, terms(site, &query))
    });
    let entries = found.iter().filter_map(|term| {
        of.iter().find_map(|(name, terms)| {
            let term = terms.iter().find(|known| known.id == term.id)?;
            Some(term_entry(site, term, name, false))
        })
    });
    entries.collect()
}
