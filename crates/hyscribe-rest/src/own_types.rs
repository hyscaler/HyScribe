// SPDX-License-Identifier: AGPL-3.0-or-later

//! The post types and taxonomies extensions register in `init`, as
//! `WP_Post_Type`, `WP_Taxonomy` and their REST controllers expose them.

use hyscribe_phpser::{Key, Value, lookup};
use hyscribe_render::link;

use crate::response::{list, object, text};
use crate::{Context, Registered, Site};

/// Every registered object, core's first, then the active extensions' in
/// registration order. An object not shown in REST has `false` for fields.
pub(crate) struct Catalog {
    pub(crate) types: Vec<(Key, Value)>,
    pub(crate) taxonomies: Vec<(Key, Value)>,
    /// The capabilities extensions' post types map to `edit_post`,
    /// `read_post` and `delete_post` (`$post_type_meta_caps`), which need a
    /// post to be checked and so are refused without one.
    meta_caps: Vec<String>,
    /// The post meta keys extensions registered.
    pub(crate) metas: Vec<crate::RegisteredMeta>,
    /// The arguments of the types and taxonomies not shown in REST, whose
    /// fields are `false`: a menu item still names their labels.
    hidden_types: Vec<(String, Value)>,
    hidden_taxonomies: Vec<(String, Value)>,
}

struct Associated {
    name: Key,
    fields: Value,
    object_types: Vec<String>,
}

impl Catalog {
    pub(crate) fn over(site: &dyn Site) -> Catalog {
        let mut types = crate::types::post_types().to_vec();
        let mut meta_caps = Vec::new();
        let (mut hidden_types, mut hidden_taxonomies) = (Vec::new(), Vec::new());
        let mut taxonomies: Vec<Associated> = crate::taxonomies::taxonomies()
            .iter()
            .map(|(name, fields)| Associated {
                name: name.clone(),
                object_types: strings(fields.get_str("types")),
                fields: fields.clone(),
            })
            .collect();
        for (taxonomy, name) in site.core_links() {
            associate(&mut taxonomies, &taxonomy, &name);
        }
        for next in site.registered() {
            match next {
                Registered::PostType { name, args } => {
                    meta_caps.extend(meta_capabilities(&args));
                    let fields = post_type(&name, &args);
                    if matches!(fields, Value::Bool(false)) {
                        hidden_types.push((name.clone(), args.clone()));
                    }
                    put(&mut types, &name, fields);
                    for taxonomy in strings(args.get_str("taxonomies")) {
                        associate(&mut taxonomies, &taxonomy, &name);
                    }
                }
                Registered::Taxonomy {
                    name,
                    object_types,
                    args,
                } => {
                    let fields = taxonomy(&name, &args);
                    if matches!(fields, Value::Bool(false)) {
                        hidden_taxonomies.push((name.clone(), args));
                    }
                    let next = Associated {
                        name: Key::String(name.into_bytes()),
                        fields,
                        object_types: deduplicated(object_types),
                    };
                    register(&mut taxonomies, next);
                }
            }
        }
        for (name, fields) in &mut types {
            let Value::Array(entries) = fields else {
                continue;
            };
            let name = name.to_php_string();
            let names = taxonomies
                .iter()
                .filter(|t| matches!(t.fields, Value::Array(_)))
                .filter(|t| t.object_types.iter().any(|ty| ty.as_bytes() == name))
                .map(|t| text(t.name.to_php_string()))
                .collect();
            put(entries, "taxonomies", list(names));
        }
        let taxonomies = taxonomies
            .into_iter()
            .map(|mut taxonomy| {
                if let Value::Array(entries) = &mut taxonomy.fields {
                    let types = taxonomy
                        .object_types
                        .iter()
                        .map(|name| text(name.as_bytes()))
                        .collect();
                    put(entries, "types", list(types));
                }
                (taxonomy.name, taxonomy.fields)
            })
            .collect();
        Catalog {
            metas: site.registered_meta(),
            types,
            taxonomies,
            meta_caps,
            hidden_types,
            hidden_taxonomies,
        }
    }

    /// `get_post_type_object( $name )->labels` of a type an extension
    /// registered and does not show in REST.
    pub(crate) fn hidden_type_labels(&self, name: &str) -> Option<Value> {
        let hidden = self.hidden_types.iter().rev();
        let (_, args) = hidden.into_iter().find(|(hidden, _)| hidden == name)?;
        let hierarchical = !raw(args, "hierarchical", Value::Bool(false)).is_empty();
        Some(Value::Array(post_labels(name, args, hierarchical)))
    }

    /// `get_taxonomy( $name )->labels` of a taxonomy an extension registered
    /// and does not show in REST.
    pub(crate) fn hidden_taxonomy_labels(&self, name: &str) -> Option<Value> {
        let hidden = self.hidden_taxonomies.iter().rev();
        let (_, args) = hidden.into_iter().find(|(hidden, _)| hidden == name)?;
        let hierarchical = !raw(args, "hierarchical", Value::Bool(false)).is_empty();
        Some(Value::Array(taxonomy_labels(name, args, hierarchical)))
    }

    /// The taxonomies shown in REST of the post type `name`: their names and
    /// REST bases.
    pub(crate) fn rest_taxonomies(&self, name: &str) -> Vec<(String, String)> {
        let string = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).into_owned();
        let own = self.taxonomies.iter().filter(|(_, fields)| {
            let types = strings(fields.get_str("types"));
            types.iter().any(|shown| shown == name)
        });
        own.filter_map(|(taxonomy, fields)| {
            let base = fields.get_str("rest_base").map(Value::to_php_string);
            base.map(|base| (string(taxonomy.to_php_string()), string(base)))
        })
        .collect()
    }

    /// `current_user_can( $cap )` for a capability a type or taxonomy names.
    pub(crate) fn allows(&self, context: &Context, cap: &str) -> bool {
        !self.meta_caps.iter().any(|meta| meta == cap) && context.can(cap)
    }

    /// The fields of the post type `name`, if shown in REST.
    pub(crate) fn post_type(&self, name: &str) -> Option<&Value> {
        self.types
            .iter()
            .find(|(key, fields)| {
                key.to_php_string() == name.as_bytes() && matches!(fields, Value::Array(_))
            })
            .map(|(_, fields)| fields)
    }

    /// The fields of the taxonomy `name`, if shown in REST.
    pub(crate) fn taxonomy(&self, name: &str) -> Option<&Value> {
        self.taxonomies
            .iter()
            .find(|(key, fields)| {
                key.to_php_string() == name.as_bytes() && matches!(fields, Value::Array(_))
            })
            .map(|(_, fields)| fields)
    }
}

/// What `_post_type_meta_capabilities()` records of a post type's
/// arguments: its names for the meta capabilities, if it maps them.
fn meta_capabilities(args: &Value) -> Vec<String> {
    let (capabilities, mapped) = post_capabilities(args);
    if !mapped {
        return Vec::new();
    }
    ["edit_post", "read_post", "delete_post"]
        .iter()
        .filter_map(|name| capabilities.get_str(name))
        .map(|cap| String::from_utf8_lossy(&cap.to_php_string()).into_owned())
        .collect()
}

/// Adds the taxonomy `next`, in the place of one of its name.
fn register(taxonomies: &mut Vec<Associated>, next: Associated) {
    let found = taxonomies
        .iter_mut()
        .find(|old| old.name.to_php_string() == next.name.to_php_string());
    match found {
        Some(old) => *old = next,
        None => taxonomies.push(next),
    }
}

fn associate(taxonomies: &mut [Associated], taxonomy: &str, post_type: &str) {
    let Some(found) = taxonomies
        .iter_mut()
        .find(|old| old.name.to_php_string() == taxonomy.as_bytes())
    else {
        return;
    };
    if !found.object_types.iter().any(|old| old == post_type) {
        found.object_types.push(post_type.to_string());
    }
}

fn deduplicated(names: Vec<String>) -> Vec<String> {
    let mut kept = Vec::new();
    for name in names {
        if !kept.contains(&name) {
            kept.push(name);
        }
    }
    kept
}

fn key(name: &str) -> Key {
    Key::String(name.as_bytes().to_vec())
}

fn put(entries: &mut Vec<(Key, Value)>, name: &str, value: Value) {
    let found = entries
        .iter_mut()
        .find(|(key, _)| key.to_php_string() == name.as_bytes());
    match found {
        Some((_, old)) => *old = value,
        None => entries.push((key(name), value)),
    }
}

fn merge(mut defaults: Vec<(Key, Value)>, custom: Option<&[(Key, Value)]>) -> Vec<(Key, Value)> {
    for (name, value) in custom.unwrap_or_default() {
        put(
            &mut defaults,
            &String::from_utf8_lossy(&name.to_php_string()),
            value.clone(),
        );
    }
    defaults
}

fn raw(args: &Value, name: &str, default: Value) -> Value {
    args.get_str(name).cloned().unwrap_or(default)
}

fn present(entries: &[(Key, Value)], name: &str) -> Option<Value> {
    lookup(entries, name)
        .filter(|value| !matches!(value, Value::Null))
        .cloned()
}

fn inherited(args: &Value, name: &str, default: Value) -> Value {
    args.as_array()
        .and_then(|entries| present(entries, name))
        .unwrap_or(default)
}

fn isset(entries: &[(Key, Value)], name: &str) -> bool {
    present(entries, name).is_some()
}

fn strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .unwrap_or_default()
        .iter()
        .map(|(_, value)| String::from_utf8_lossy(&value.to_php_string()).into_owned())
        .collect()
}

/// The name of a type or taxonomy shown as `fields`.
pub(crate) fn fields_name(fields: &Value) -> String {
    let slug = fields.get_str("slug").map(Value::to_php_string);
    String::from_utf8_lossy(&slug.unwrap_or_default()).into_owned()
}

/// `rest_get_route_for_post_type_items()` and
/// `rest_get_route_for_taxonomy_items()` of `name`, registered as `fields`.
pub(crate) fn items_route(taxonomy: bool, name: &str, fields: &Value) -> String {
    let namespace = fields
        .get_str("rest_namespace")
        .filter(|value| !value.is_empty())
        .map(Value::to_php_string)
        .unwrap_or_else(|| b"wp/v2".to_vec());
    let base = fields
        .get_str("rest_base")
        .map(Value::to_php_string)
        .unwrap_or_default();
    let route = format!(
        "/{}/{}",
        String::from_utf8_lossy(&namespace),
        String::from_utf8_lossy(&base)
    );
    link::items_route(taxonomy, name, route)
}

fn post_type(name: &str, args: &Value) -> Value {
    if raw(args, "show_in_rest", Value::Bool(false)).is_empty() {
        return Value::Bool(false);
    }
    let public = raw(args, "public", Value::Bool(false));
    let hierarchical = raw(args, "hierarchical", Value::Bool(false));
    let labels = post_labels(name, args, !hierarchical.is_empty());
    let label = lookup(&labels, "name").cloned().unwrap_or_default();
    let base = raw(args, "rest_base", Value::Bool(false));
    let namespace = raw(args, "rest_namespace", Value::Bool(false));
    let lock = raw(args, "template_lock", Value::Bool(false));
    let flag = |name, fallback| Value::Bool(!inherited(args, name, fallback).is_empty());
    Value::Array(vec![
        (key("capabilities"), post_capabilities(args).0),
        (key("description"), raw(args, "description", text(""))),
        (key("hierarchical"), hierarchical),
        (
            key("has_archive"),
            raw(args, "has_archive", Value::Bool(false)),
        ),
        (
            key("visibility"),
            object([
                (
                    "show_in_nav_menus",
                    flag("show_in_nav_menus", public.clone()),
                ),
                ("show_ui", flag("show_ui", public.clone())),
            ]),
        ),
        (key("viewable"), flag("publicly_queryable", public)),
        (key("labels"), Value::Array(labels)),
        (key("name"), label),
        (key("slug"), text(name)),
        (key("icon"), raw(args, "menu_icon", Value::Null)),
        (key("supports"), post_supports(args.get_str("supports"))),
        (key("taxonomies"), Value::Array(Vec::new())),
        (
            key("rest_base"),
            if base.is_empty() { text(name) } else { base },
        ),
        (
            key("rest_namespace"),
            if namespace.is_empty() {
                text("wp/v2")
            } else {
                namespace
            },
        ),
        (
            key("template"),
            inherited(args, "template", Value::Array(Vec::new())),
        ),
        (
            key("template_lock"),
            if lock.is_empty() {
                Value::Bool(false)
            } else {
                lock
            },
        ),
    ])
}

/// The capabilities of a post type, and whether it maps its meta ones.
fn post_capabilities(args: &Value) -> (Value, bool) {
    let custom = args.get_str("capabilities");
    let capability_type = raw(args, "capability_type", text("post"));
    let special =
        matches!(&capability_type, Value::String(name) if name == b"post" || name == b"page");
    let map_meta_cap = match args.get_str("map_meta_cap") {
        None | Some(Value::Null) => custom.is_none_or(Value::is_empty) && special,
        Some(value) => !value.is_empty(),
    };
    let (singular, plural) = match &capability_type {
        Value::Array(_) => {
            let part = |i| {
                capability_type
                    .get(&Key::Int(i))
                    .map(Value::to_php_string)
                    .unwrap_or_default()
            };
            (part(0), part(1))
        }
        value => {
            let singular = value.to_php_string();
            let mut plural = singular.clone();
            plural.push(b's');
            (singular, plural)
        }
    };
    let singular = String::from_utf8_lossy(&singular).into_owned();
    let plural = String::from_utf8_lossy(&plural).into_owned();
    let mut capabilities = vec![
        (key("edit_post"), text(format!("edit_{singular}"))),
        (key("read_post"), text(format!("read_{singular}"))),
        (key("delete_post"), text(format!("delete_{singular}"))),
        (key("edit_posts"), text(format!("edit_{plural}"))),
        (
            key("edit_others_posts"),
            text(format!("edit_others_{plural}")),
        ),
        (key("delete_posts"), text(format!("delete_{plural}"))),
        (key("publish_posts"), text(format!("publish_{plural}"))),
        (
            key("read_private_posts"),
            text(format!("read_private_{plural}")),
        ),
    ];
    if map_meta_cap {
        capabilities.extend([
            (key("read"), text("read")),
            (
                key("delete_private_posts"),
                text(format!("delete_private_{plural}")),
            ),
            (
                key("delete_published_posts"),
                text(format!("delete_published_{plural}")),
            ),
            (
                key("delete_others_posts"),
                text(format!("delete_others_{plural}")),
            ),
            (
                key("edit_private_posts"),
                text(format!("edit_private_{plural}")),
            ),
            (
                key("edit_published_posts"),
                text(format!("edit_published_{plural}")),
            ),
        ]);
    }
    let mut capabilities = merge(capabilities, custom.and_then(Value::as_array));
    if !isset(&capabilities, "create_posts") {
        let edit = lookup(&capabilities, "edit_posts")
            .cloned()
            .unwrap_or_default();
        put(&mut capabilities, "create_posts", edit);
    }
    (Value::Array(capabilities), map_meta_cap)
}

fn post_supports(supports: Option<&Value>) -> Value {
    let mut features = Vec::new();
    match supports {
        Some(Value::Bool(false)) => return Value::Array(features),
        Some(Value::Array(entries)) if !entries.is_empty() => {
            for (feature, args) in entries {
                if matches!(args, Value::Array(_)) {
                    put(
                        &mut features,
                        &String::from_utf8_lossy(&feature.to_php_string()),
                        list(vec![args.clone()]),
                    );
                } else {
                    put(
                        &mut features,
                        &String::from_utf8_lossy(&args.to_php_string()),
                        Value::Bool(true),
                    );
                }
            }
        }
        Some(value) if !value.is_empty() => return Value::Array(features),
        _ => {
            for feature in ["title", "editor", "autosave"] {
                put(&mut features, feature, Value::Bool(true));
            }
        }
    }
    if isset(&features, "editor") && !isset(&features, "autosave") {
        put(&mut features, "autosave", Value::Bool(true));
    }
    Value::Array(features)
}

const POST_LABELS: &[(&str, Option<&str>, Option<&str>)] = &[
    ("name", Some("Posts"), Some("Pages")),
    ("singular_name", Some("Post"), Some("Page")),
    ("add_new", Some("Add"), Some("Add")),
    ("add_new_item", Some("Add Post"), Some("Add Page")),
    ("edit_item", Some("Edit Post"), Some("Edit Page")),
    ("new_item", Some("New Post"), Some("New Page")),
    ("view_item", Some("View Post"), Some("View Page")),
    ("view_items", Some("View Posts"), Some("View Pages")),
    ("search_items", Some("Search Posts"), Some("Search Pages")),
    (
        "not_found",
        Some("No posts found."),
        Some("No pages found."),
    ),
    (
        "not_found_in_trash",
        Some("No posts found in Trash."),
        Some("No pages found in Trash."),
    ),
    ("parent_item_colon", None, Some("Parent Page:")),
    ("all_items", Some("All Posts"), Some("All Pages")),
    ("archives", Some("Post Archives"), Some("Page Archives")),
    (
        "attributes",
        Some("Post Attributes"),
        Some("Page Attributes"),
    ),
    (
        "insert_into_item",
        Some("Insert into post"),
        Some("Insert into page"),
    ),
    (
        "uploaded_to_this_item",
        Some("Uploaded to this post"),
        Some("Uploaded to this page"),
    ),
    (
        "featured_image",
        Some("Featured image"),
        Some("Featured image"),
    ),
    (
        "set_featured_image",
        Some("Set featured image"),
        Some("Set featured image"),
    ),
    (
        "remove_featured_image",
        Some("Remove featured image"),
        Some("Remove featured image"),
    ),
    (
        "use_featured_image",
        Some("Use as featured image"),
        Some("Use as featured image"),
    ),
    (
        "filter_items_list",
        Some("Filter posts list"),
        Some("Filter pages list"),
    ),
    (
        "filter_by_date",
        Some("Filter by date"),
        Some("Filter by date"),
    ),
    (
        "items_list_navigation",
        Some("Posts list navigation"),
        Some("Pages list navigation"),
    ),
    ("items_list", Some("Posts list"), Some("Pages list")),
    (
        "item_published",
        Some("Post published."),
        Some("Page published."),
    ),
    (
        "item_published_privately",
        Some("Post published privately."),
        Some("Page published privately."),
    ),
    (
        "item_reverted_to_draft",
        Some("Post reverted to draft."),
        Some("Page reverted to draft."),
    ),
    ("item_trashed", Some("Post trashed."), Some("Page trashed.")),
    (
        "item_scheduled",
        Some("Post scheduled."),
        Some("Page scheduled."),
    ),
    ("item_updated", Some("Post updated."), Some("Page updated.")),
    ("item_link", Some("Post Link"), Some("Page Link")),
    (
        "item_link_description",
        Some("A link to a post."),
        Some("A link to a page."),
    ),
];

fn post_labels(name: &str, args: &Value, hierarchical: bool) -> Vec<(Key, Value)> {
    let mut defaults = label_defaults(POST_LABELS, hierarchical);
    let general = if hierarchical { "Pages" } else { "Posts" };
    defaults.push((key("menu_name"), text(general)));
    let mut custom = args
        .get_str("labels")
        .and_then(Value::as_array)
        .unwrap_or_default()
        .to_vec();
    derive_labels(name, args, &mut custom);
    let singular = (!isset(&custom, "template_name"))
        .then(|| present(&custom, "singular_name"))
        .flatten();
    let mut labels = merge(defaults, Some(&custom));
    if let Some(singular) = singular {
        let singular = singular.to_php_string();
        let singular = String::from_utf8_lossy(&singular);
        put(
            &mut labels,
            "template_name",
            text(format!("Single item: {singular}")),
        );
    }
    labels
}

fn derive_labels(name: &str, args: &Value, labels: &mut Vec<(Key, Value)>) {
    if lookup(labels, "name").is_none_or(Value::is_empty)
        && let Some(label) = args.as_array().and_then(|a| present(a, "label"))
    {
        put(labels, "name", label);
    }
    if !isset(labels, "singular_name")
        && let Some(label) = present(labels, "name")
    {
        put(labels, "singular_name", label);
    }
    if !isset(labels, "name_admin_bar") {
        let admin = present(labels, "singular_name").unwrap_or_else(|| text(name));
        put(labels, "name_admin_bar", admin);
    }
    if !isset(labels, "menu_name")
        && let Some(label) = present(labels, "name")
    {
        put(labels, "menu_name", label);
    }
    if !isset(labels, "all_items")
        && let Some(menu) = present(labels, "menu_name")
    {
        put(labels, "all_items", menu);
    }
    if !isset(labels, "archives")
        && let Some(all) = present(labels, "all_items")
    {
        put(labels, "archives", all);
    }
}

fn label_defaults(
    defaults: &[(&str, Option<&str>, Option<&str>)],
    hierarchical: bool,
) -> Vec<(Key, Value)> {
    defaults
        .iter()
        .map(|(name, plain, nested)| {
            let value = if hierarchical { nested } else { plain };
            let value = value.map_or(Value::Null, text);
            (key(name), value)
        })
        .collect()
}

fn taxonomy(name: &str, args: &Value) -> Value {
    if raw(args, "show_in_rest", Value::Bool(false)).is_empty() {
        return Value::Bool(false);
    }
    let public = raw(args, "public", Value::Bool(true));
    let show_ui = inherited(args, "show_ui", public.clone());
    let hierarchical = raw(args, "hierarchical", Value::Bool(false));
    let labels = taxonomy_labels(name, args, !hierarchical.is_empty());
    let label = lookup(&labels, "name").cloned().unwrap_or_default();
    let base = raw(args, "rest_base", Value::Bool(false));
    let mut namespace = raw(args, "rest_namespace", Value::Bool(false));
    if matches!(namespace, Value::Bool(false)) {
        namespace = text("wp/v2");
    }
    let flag = |name, fallback| Value::Bool(!inherited(args, name, fallback).is_empty());
    let admin_column = raw(args, "show_admin_column", Value::Bool(false));
    Value::Array(vec![
        (key("name"), label),
        (key("slug"), text(name)),
        (key("capabilities"), taxonomy_capabilities(args)),
        (key("description"), raw(args, "description", text(""))),
        (key("labels"), Value::Array(labels)),
        (key("types"), Value::Array(Vec::new())),
        (
            key("show_cloud"),
            inherited(args, "show_tagcloud", show_ui.clone()),
        ),
        (key("hierarchical"), hierarchical),
        (
            key("rest_base"),
            if base.is_empty() { text(name) } else { base },
        ),
        (key("rest_namespace"), namespace),
        (
            key("visibility"),
            object([
                ("public", Value::Bool(!public.is_empty())),
                (
                    "publicly_queryable",
                    flag("publicly_queryable", public.clone()),
                ),
                ("show_admin_column", Value::Bool(!admin_column.is_empty())),
                ("show_in_nav_menus", flag("show_in_nav_menus", public)),
                (
                    "show_in_quick_edit",
                    flag("show_in_quick_edit", show_ui.clone()),
                ),
                ("show_ui", Value::Bool(!show_ui.is_empty())),
            ]),
        ),
    ])
}

fn taxonomy_capabilities(args: &Value) -> Value {
    let defaults = vec![
        (key("manage_terms"), text("manage_categories")),
        (key("edit_terms"), text("manage_categories")),
        (key("delete_terms"), text("manage_categories")),
        (key("assign_terms"), text("edit_posts")),
    ];
    Value::Array(merge(
        defaults,
        args.get_str("capabilities").and_then(Value::as_array),
    ))
}

const NAME_DESC: &str = "The name is how it appears on your site.";
const SLUG_DESC: &str = "The &#8220;slug&#8221; is the URL-friendly version of the name. It is usually all lowercase and contains only letters, numbers, and hyphens.";
const PARENT_DESC: &str = "Assign a parent term to create a hierarchy. The term Jazz, for example, would be the parent of Bebop and Big Band.";
const FIELD_DESC: &str =
    "The description is not prominent by default; however, some themes may show it.";

const TAXONOMY_LABELS: &[(&str, Option<&str>, Option<&str>)] = &[
    ("name", Some("Tags"), Some("Categories")),
    ("singular_name", Some("Tag"), Some("Category")),
    (
        "search_items",
        Some("Search Tags"),
        Some("Search Categories"),
    ),
    ("popular_items", Some("Popular Tags"), None),
    ("all_items", Some("All Tags"), Some("All Categories")),
    ("parent_item", None, Some("Parent Category")),
    ("parent_item_colon", None, Some("Parent Category:")),
    ("name_field_description", Some(NAME_DESC), Some(NAME_DESC)),
    ("slug_field_description", Some(SLUG_DESC), Some(SLUG_DESC)),
    ("parent_field_description", None, Some(PARENT_DESC)),
    ("desc_field_description", Some(FIELD_DESC), Some(FIELD_DESC)),
    ("edit_item", Some("Edit Tag"), Some("Edit Category")),
    ("view_item", Some("View Tag"), Some("View Category")),
    ("update_item", Some("Update Tag"), Some("Update Category")),
    ("add_new_item", Some("Add Tag"), Some("Add Category")),
    (
        "new_item_name",
        Some("New Tag Name"),
        Some("New Category Name"),
    ),
    (
        "separate_items_with_commas",
        Some("Separate tags with commas"),
        None,
    ),
    ("add_or_remove_items", Some("Add or remove tags"), None),
    (
        "choose_from_most_used",
        Some("Choose from the most used tags"),
        None,
    ),
    (
        "not_found",
        Some("No tags found."),
        Some("No categories found."),
    ),
    ("no_terms", Some("No tags"), Some("No categories")),
    ("filter_by_item", None, Some("Filter by category")),
    (
        "items_list_navigation",
        Some("Tags list navigation"),
        Some("Categories list navigation"),
    ),
    ("items_list", Some("Tags list"), Some("Categories list")),
    ("most_used", Some("Most Used"), Some("Most Used")),
    (
        "back_to_items",
        Some("&larr; Go to Tags"),
        Some("&larr; Go to Categories"),
    ),
    ("item_link", Some("Tag Link"), Some("Category Link")),
    (
        "item_link_description",
        Some("A link to a tag."),
        Some("A link to a category."),
    ),
];

fn taxonomy_labels(name: &str, args: &Value, hierarchical: bool) -> Vec<(Key, Value)> {
    let mut defaults = label_defaults(TAXONOMY_LABELS, hierarchical);
    let general = if hierarchical { "Categories" } else { "Tags" };
    defaults.push((key("menu_name"), text(general)));
    let mut custom = args
        .get_str("labels")
        .and_then(Value::as_array)
        .unwrap_or_default()
        .to_vec();
    if lookup(&custom, "separate_items_with_commas").is_none_or(Value::is_empty)
        && let Some(helps) = args.as_array().and_then(|a| present(a, "helps"))
    {
        put(&mut custom, "separate_items_with_commas", helps);
    }
    if lookup(&custom, "not_found").is_none_or(Value::is_empty)
        && let Some(none) = args.as_array().and_then(|a| present(a, "no_tagcloud"))
    {
        put(&mut custom, "not_found", none);
    }
    derive_labels(name, args, &mut custom);
    let mut labels = merge(defaults, Some(&custom));
    if !isset(&custom, "template_name")
        && let Some(singular) = present(&labels, "singular_name")
    {
        let singular = singular.to_php_string();
        let singular = String::from_utf8_lossy(&singular);
        put(
            &mut labels,
            "template_name",
            text(format!("{singular} Archives")),
        );
    }
    labels
}
