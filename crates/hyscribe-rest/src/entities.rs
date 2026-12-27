// SPDX-License-Identifier: AGPL-3.0-or-later

//! `WP_REST_Entity_Actions_Controller` and `WP_REST_Entity_Fields_Controller`:
//! `/wp/v2/entity-actions` and `/wp/v2/entity-fields`, over the actions and
//! fields core registers (`wp-includes/build/scripts/core-actions` and
//! `core-fields`, exported to `entities.json`). The registries are rebuilt
//! as core builds them for a request: from each post type's supports, the
//! active theme and what the user can do.

use std::sync::OnceLock;

use hyscribe_phpser::{Key, Value, json_decode};

use crate::request::{Arg, Params, Sanitize, arg};
use crate::response::{Response, RestError, object, text};
use crate::templates::query::{Kind, Query, templates};
use crate::{Context, Endpoint};

const ENTITIES: &[u8] = include_bytes!("../../../wordpress/wp-includes/entities.json");

const ACTIONS_ROUTE: &str = "/wp/v2/entity-actions";
const FIELDS_ROUTE: &str = "/wp/v2/entity-fields";

fn data() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| json_decode(ENTITIES).unwrap_or(Value::Null))
}

fn list(value: &Value) -> &[(Key, Value)] {
    value.as_array().unwrap_or_default()
}

/// The endpoints of the route `regex`, if one of these.
pub(crate) fn endpoints(regex: &str) -> Option<Vec<Endpoint>> {
    let permission: crate::Permission = match regex {
        ACTIONS_ROUTE => actions_permission,
        FIELDS_ROUTE => fields_permission,
        _ => return None,
    };
    let required = |name| {
        let schema = r#"{"type":"string","minLength":1,"required":true}"#;
        arg(name, schema, true, Sanitize::Schema)
    };
    let args: Vec<Arg> = vec![required("kind"), required("name")];
    Some(vec![Endpoint {
        args,
        permission,
        callback: Some(if regex == ACTIONS_ROUTE {
            actions
        } else {
            fields
        }),
    }])
}

/// `get_required_capability()`: the capability reading an entity needs, or
/// `None` for an entity not registered or not shown in REST.
pub(crate) fn capability(context: &Context, kind: &[u8], name: &[u8]) -> Option<String> {
    let name = String::from_utf8_lossy(name);
    let cap = |fields: Option<&Value>, key: &str| {
        let cap = fields.and_then(|fields| fields.get_path(&["capabilities", key]));
        cap.and_then(Value::as_bytes)
            .map(|cap| String::from_utf8_lossy(cap).into_owned())
    };
    match kind {
        b"postType" => cap(context.catalog().post_type(&name), "edit_posts"),
        b"taxonomy" => cap(context.catalog().taxonomy(&name), "manage_terms"),
        b"root" => Some("manage_options".into()),
        _ => Some("edit_posts".into()),
    }
}

fn permission(
    context: &Context,
    params: &Params,
    (invalid, cannot): (&'static str, &str),
) -> Result<(), RestError> {
    let Some(cap) = capability(context, &params.text("kind"), &params.text("name")) else {
        let message = "Invalid entity kind or name.";
        return Err(RestError::status(invalid, message, 404));
    };
    if context.can(&cap) {
        Ok(())
    } else {
        Err(context.forbidden("rest_cannot_read", cannot))
    }
}

fn actions_permission(context: &Context, params: &Params) -> Result<(), RestError> {
    let cannot = "Sorry, you are not allowed to read the actions of this entity.";
    permission(
        context,
        params,
        ("rest_entity_actions_invalid_entity", cannot),
    )
}

fn fields_permission(context: &Context, params: &Params) -> Result<(), RestError> {
    let cannot = "Sorry, you are not allowed to read the fields of this entity.";
    permission(
        context,
        params,
        ("rest_entity_fields_invalid_entity", cannot),
    )
}

/// The registered ids, in order, of each script module of an entity.
type Modules = Vec<(String, Vec<String>)>;

fn add_to_module(modules: &mut Modules, module: &str, id: &str) {
    match modules.iter_mut().find(|(known, _)| known == module) {
        Some((_, ids)) => ids.push(id.into()),
        None => modules.push((module.into(), vec![id.into()])),
    }
}

fn modules_value(modules: Modules, ids: &str) -> Value {
    let item = |(module, found): (String, Vec<String>)| {
        let found = found.into_iter().map(text).collect::<Vec<_>>();
        object([("id", text(module)), (ids, crate::response::list(found))])
    };
    crate::response::list(modules.into_iter().map(item).collect())
}

fn supports(context: &Context, post_type: &str, feature: &str) -> bool {
    matches!(
        context
            .catalog()
            .post_type(post_type)
            .and_then(|fields| fields.get_path(&["supports", feature])),
        Some(value) if *value != Value::Bool(false)
    )
}

fn viewable(context: &Context, name: &str) -> bool {
    let fields = context
        .catalog()
        .post_type(name)
        .and_then(|fields| fields.get_str("viewable"));
    fields == Some(&Value::Bool(true))
}

/// `current_theme_supports( $feature )` of what the theme adds.
fn theme_supports(context: &Context, feature: &str) -> bool {
    let mut features = context.site.theme().registered("theme_features").iter();
    features.any(|(_, known)| known.as_bytes() == Some(feature.as_bytes()))
}

/// `get_post_format_strings()`.
const FORMATS: [(&str, &str); 10] = [
    ("standard", "Standard"),
    ("aside", "Aside"),
    ("chat", "Chat"),
    ("gallery", "Gallery"),
    ("link", "Link"),
    ("image", "Image"),
    ("quote", "Quote"),
    ("status", "Status"),
    ("video", "Video"),
    ("audio", "Audio"),
];

/// The `elements` of the `format` field: the formats the theme declares and
/// `standard`, by label.
fn format_elements(context: &Context) -> Value {
    let declared = context.site.theme().post_formats();
    // `standard` and the declared formats are all known, each once.
    let names = std::iter::once("standard").chain(declared.iter().copied());
    let mut formats: Vec<(&str, &str)> = names
        .filter_map(|name| FORMATS.iter().find(|(format, _)| *format == name).copied())
        .collect();
    formats.sort_by_key(|(_, label)| label.to_lowercase());
    formats.dedup();
    let element =
        |(value, label): (&str, &str)| object([("value", text(value)), ("label", text(label))]);
    crate::response::list(formats.into_iter().map(element).collect())
}

/// `wp_is_block_theme()`.
fn block_theme(context: &Context) -> bool {
    crate::editor::themes::served(context) && context.site.theme().is_block_theme()
}

/// An entity's name as the registries know it, for a post type shown in
/// REST.
fn post_type_names() -> Vec<String> {
    crate::types::shown_in_rest()
        .map(|(name, _)| String::from_utf8_lossy(&name.to_php_string()).into_owned())
        .collect()
}

/// `register_core_entity_actions()` for one post type.
fn core_actions(context: &Context, name: &str) -> Vec<(&'static str, String)> {
    let fields = context.catalog().post_type(name);
    let can_create = fields
        .and_then(|fields| fields.get_path(&["capabilities", "create_posts"]))
        .and_then(Value::as_bytes)
        .is_some_and(|cap| context.can(&String::from_utf8_lossy(cap)));
    let front_page = || {
        let query = Query {
            slug_in: vec![b"front-page".to_vec()],
            ..Query::default()
        };
        templates(context, &query, Kind::Template).is_ok_and(|found| !found.is_empty())
    };
    let can_set_homepage = name == "page" && context.can("manage_options") && !front_page();
    let has = |feature| supports(context, name, feature);
    let applies = [
        ("post_type_supports/view-post", viewable(context, name)),
        ("post_type_supports/view-post-revisions", has("revisions")),
        (
            "wp_template_part/duplicate-template-part",
            name == "wp_template_part" && can_create && block_theme(context),
        ),
        (
            "wp_block/duplicate-pattern",
            name == "wp_block" && can_create,
        ),
        ("post_type_supports/rename-post", has("title")),
        ("post_type_supports/order-pages", has("page-attributes")),
        ("wp_block/export-pattern", name == "wp_block"),
        ("post_type_supports/restore", true),
        ("post_type_supports/reset-post", true),
        ("post_type_supports/delete-post", true),
        ("post_type_supports/move-to-trash", true),
        ("post_type_supports/permanently-delete", true),
        ("page/set-as-homepage", can_set_homepage),
        ("page/set-as-posts-page", can_set_homepage),
    ];
    applies
        .into_iter()
        .filter(|(_, applies)| *applies)
        .map(|(key, _)| (key, key.to_string()))
        .collect()
}

fn with_origin(definition: &Value, origin: Value) -> Value {
    let mut entries = list(definition).to_vec();
    entries.push((Key::String(b"origin".to_vec()), origin));
    Value::Array(entries)
}

/// `get_items()` of the actions route.
fn actions(context: &Context, params: &Params) -> Result<Response, RestError> {
    if !crate::editor::themes::served(context) {
        return Err(RestError::not_ported());
    }
    let (kind, name) = (params.text("kind"), params.text("name"));
    let mut found = Vec::new();
    let mut modules = Modules::new();
    if kind == b"postType" {
        // The permission check has the post type registered and shown in REST.
        let name = String::from_utf8_lossy(&name).into_owned();
        for (key, _) in core_actions(context, &name) {
            let (module, id) = key.split_once('/').unwrap_or_default();
            let definition = data().get_path(&["actions", module, id]);
            let origin = object([("registeredBy", text("core"))]);
            found.extend(definition.map(|definition| with_origin(definition, origin)));
            add_to_module(&mut modules, module, id);
        }
    }
    let modules = modules
        .into_iter()
        .map(|(module, ids)| (format!("@wordpress/core-actions/{module}"), ids))
        .collect();
    let body = object([
        ("kind", text(kind)),
        ("name", text(name)),
        ("actions", crate::response::list(found)),
        ("script_modules", modules_value(modules, "actions")),
    ]);
    Ok(Response::new(body, 200))
}

/// The script modules of the actions and then the fields core registers
/// for every entity, each once, as `_wp_add_entity_modules_to_editor_script()`
/// lists them for the editors' script: the post types shown in REST in
/// registration order (the attachment last, which core registers again
/// after it takes its default fields away), then the site.
pub(crate) fn script_modules(context: &Context) -> Vec<String> {
    let names = post_type_names();
    let mut found: Vec<String> = Vec::new();
    let mut add = |module: String| {
        if !found.contains(&module) {
            found.push(module);
        }
    };
    for name in &names {
        for (key, _) in core_actions(context, name) {
            let module = key.split_once('/').map_or(key, |(module, _)| module);
            add(format!("@wordpress/core-actions/{module}"));
        }
    }
    let attachment = names.iter().filter(|name| *name == "attachment");
    for name in names
        .iter()
        .filter(|name| *name != "attachment")
        .chain(attachment)
    {
        for field in &post_type_registry(context, name).0 {
            add(format!("@wordpress/core-fields/{}", field.module));
        }
    }
    add("@wordpress/core-fields/root_site".into());
    found
}

fn field_definitions(collection: &str) -> &'static [(Key, Value)] {
    data()
        .get_path(&["fields", collection])
        .map(list)
        .unwrap_or_default()
}

fn id_of(definition: &Value) -> String {
    let id = definition.get_str("id").and_then(Value::as_bytes);
    String::from_utf8_lossy(id.unwrap_or_default()).into_owned()
}

/// One field of an entity's registry.
struct Field {
    module: &'static str,
    definition: Value,
    /// The keys `wp_update_entity_fields()` added, after the origin.
    updates: Vec<(Key, Value)>,
}

/// The registry of one entity, as `register`, `unregister` and `update`
/// leave it.
#[derive(Default)]
struct Registry(Vec<Field>);

impl Registry {
    fn register(&mut self, module: &'static str, collection: &str, only: Option<&[String]>) {
        for (_, definition) in field_definitions(collection) {
            let id = id_of(definition);
            if only.is_none_or(|only| only.contains(&id)) {
                self.0.push(Field {
                    module,
                    definition: definition.clone(),
                    updates: Vec::new(),
                });
            }
        }
    }

    fn unregister(&mut self, ids: Option<&[&str]>) {
        self.0.retain(|field| {
            ids.is_some_and(|ids| !ids.contains(&id_of(&field.definition).as_str()))
        });
    }

    fn update(&mut self, id: &str, key: &str, value: Value) {
        for field in self
            .0
            .iter_mut()
            .filter(|field| id_of(&field.definition) == id)
        {
            field
                .updates
                .push((Key::String(key.as_bytes().to_vec()), value.clone()));
        }
    }
}

/// The fields `wp_register_core_post_type_supports_fields()` gives a post
/// type.
fn default_fields(context: &Context, name: &str) -> Vec<String> {
    let fields = context.catalog().post_type(name);
    let editor = fields.and_then(|fields| fields.get_path(&["supports", "editor"]));
    let notes = crate::comments::supports_notes_in(editor);
    let hierarchical = fields.and_then(|fields| fields.get_str("hierarchical"));
    let hierarchical = hierarchical == Some(&Value::Bool(true));
    let formats = theme_supports(context, "post-formats");
    let has = |feature| supports(context, name, feature);
    let applies = [
        ("author", has("author")),
        ("comment_status", has("comments")),
        ("date", true),
        ("discussion", has("comments") || has("trackbacks")),
        ("excerpt", has("excerpt")),
        (
            "featured_media",
            has("thumbnail") && context.site.theme().thumbnails_for(name),
        ),
        ("format", has("post-formats") && formats),
        ("last_edited_date", true),
        ("notesCount", notes),
        ("parent", hierarchical && has("page-attributes")),
        ("password", true),
        ("ping_status", has("trackbacks")),
        ("post-content-info", has("editor")),
        ("publish_date", true),
        ("scheduled_date", true),
        ("slug", viewable(context, name)),
        ("status", true),
        ("sticky", name == "post"),
        ("template", true),
        ("title", has("title")),
    ];
    applies
        .into_iter()
        .filter(|(_, on)| *on)
        .map(|(id, _)| id.into())
        .collect()
}

/// The registry of a post type after `wp_register_core_field_collections()`.
fn post_type_registry(context: &Context, name: &str) -> Registry {
    const DESIGN: [&str; 3] = ["wp_block", "wp_template", "wp_template_part"];
    let mut registry = Registry::default();
    let defaults = default_fields(context, name);
    // `date`, `password`, `publish_date`, `scheduled_date`, `status` and
    // `template` are for every type but the design ones.
    let design_only = [
        "date",
        "password",
        "publish_date",
        "scheduled_date",
        "status",
        "template",
    ];
    let wanted: Vec<String> = defaults
        .into_iter()
        .filter(|id| !(DESIGN.contains(&name) && design_only.contains(&id.as_str())))
        .filter(|id| id != "slug" || !DESIGN.contains(&name))
        .collect();
    registry.register("post_type_supports", "post_type_supports", Some(&wanted));
    match name {
        "page" => {
            registry.unregister(Some(&["title"]));
            registry.register("page", "page", None);
        }
        "wp_template" | "wp_template_part" => {
            let drop = [
                "author",
                "date",
                "excerpt",
                "password",
                "post-content-info",
                "publish_date",
                "scheduled_date",
                "slug",
                "status",
                "template",
                "title",
            ];
            registry.unregister(Some(&drop));
            registry.register(
                if name == "wp_template" {
                    "wp_template"
                } else {
                    "wp_template_part"
                },
                name,
                None,
            );
        }
        "wp_block" => {
            let drop = [
                "date",
                "excerpt",
                "password",
                "publish_date",
                "scheduled_date",
                "slug",
                "status",
                "template",
                "title",
            ];
            registry.unregister(Some(&drop));
            registry.register("wp_block", "wp_block", None);
            registry.update("author", "enableSorting", Value::Bool(false));
        }
        "attachment" => {
            registry.unregister(None);
            registry.register("attachment", "attachment", None);
        }
        "wp_navigation" => {
            let drop = [
                "date",
                "password",
                "post-content-info",
                "publish_date",
                "scheduled_date",
                "slug",
                "status",
                "template",
            ];
            registry.unregister(Some(&drop));
        }
        _ => {}
    }
    for field in registry
        .0
        .iter_mut()
        .filter(|field| id_of(&field.definition) == "format")
    {
        let mut entries = list(&field.definition).to_vec();
        for (key, value) in &mut entries {
            if key.to_php_string() == b"elements" {
                *value = format_elements(context);
            }
        }
        field.definition = Value::Array(entries);
    }
    registry
}

/// `get_items()` of the fields route.
fn fields(context: &Context, params: &Params) -> Result<Response, RestError> {
    let (kind, name) = (params.text("kind"), params.text("name"));
    let mut registry = Registry::default();
    if kind == b"postType" {
        registry = post_type_registry(context, &String::from_utf8_lossy(&name));
    } else if kind == b"root" && name == b"site" {
        registry.register("root_site", "root_site", None);
    }
    let mut modules = Modules::new();
    let mut found = Vec::new();
    for field in &registry.0 {
        let updated = if field.updates.is_empty() {
            Vec::new()
        } else {
            vec![text("core")]
        };
        let origin = object([
            ("registeredBy", text("core")),
            ("updatedBy", crate::response::list(updated)),
        ]);
        let mut entries = list(&with_origin(&field.definition, origin)).to_vec();
        entries.extend(field.updates.iter().cloned());
        found.push(Value::Array(entries));
        add_to_module(&mut modules, field.module, &id_of(&field.definition));
    }
    let modules = modules
        .into_iter()
        .map(|(module, ids)| (format!("@wordpress/core-fields/{module}"), ids))
        .collect();
    let body = object([
        ("kind", text(kind)),
        ("name", text(name)),
        ("fields", crate::response::list(found)),
        ("script_modules", modules_value(modules, "fields")),
    ]);
    Ok(Response::new(body, 200))
}
