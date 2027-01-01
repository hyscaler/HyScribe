// SPDX-License-Identifier: AGPL-3.0-or-later

//! `WP_REST_Menu_Items_Controller`'s writes: `prepare_item_for_database()`
//! makes the arguments of `wp_update_nav_menu_item()`, which the Menus
//! screen's saves are, from the item as it is stored and the request. A
//! request whose checks pass gives a [`MenuSave`]; the permission checks are
//! those of the posts' controller it extends.

use hyscribe_kses::esc_url_raw;
use hyscribe_model::{Post, TermQuery};
use hyscribe_phpser::{Value, absint, lookup};
use hyscribe_render::post::sanitize_html_class;

use super::menu_items::{description, filtered, setup, stored, type_exists};
use super::meta::Errors;
use super::write::{Plan, Save, Write};
use super::{Kind, get_post, meta, set};
use crate::request::{Arg, Params, Sanitize, arg, typed};
use crate::response::{Response, RestError, list, object, text};
use crate::{Context, hooks};

/// The collection's route; an item's has its `id`.
const COLLECTION: &str = "/wp/v2/menu-items";

/// What a create or update of a menu item gives `wp_update_nav_menu_item()`:
/// each of the `menu-item-*` fields, texts as the request gave them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuSave {
    /// `menu-id`: the menu the item is in, 0 for none.
    pub menu: i64,
    /// `menu-item-db-id`: the item to update, 0 to create one.
    pub id: u64,
    /// `menu-item-object-id`.
    pub object_id: i64,
    /// `menu-item-object`.
    pub object: Vec<u8>,
    /// `menu-item-parent-id`.
    pub parent: i64,
    /// `menu-item-position`.
    pub position: i64,
    /// `menu-item-type`.
    pub kind: Vec<u8>,
    /// `menu-item-title`.
    pub title: Vec<u8>,
    /// `menu-item-url`.
    pub url: Vec<u8>,
    /// `menu-item-description`.
    pub description: Vec<u8>,
    /// `menu-item-attr-title`.
    pub attr_title: Vec<u8>,
    /// `menu-item-target`.
    pub target: Vec<u8>,
    /// `menu-item-classes`, imploded with spaces.
    pub classes: Vec<u8>,
    /// `menu-item-xfn`, imploded with spaces.
    pub xfn: Vec<u8>,
    /// Whether `menu-item-status` is `publish`, else it is `draft`.
    pub publish: bool,
    /// The errors `prepare_item_for_database()` gives, which end the request
    /// before anything is written.
    pub refused: Option<Response>,
}

/// `wp_parse_list()` of a list of classes, each `sanitize_html_class()`ed.
fn class_list(_: &Context, value: &Value) -> Option<Value> {
    let parsed = crate::schema::parse_list(value).into_iter();
    let classes = parsed.map(|(_, class)| text(sanitize_html_class(&class.to_php_string(), b"")));
    Some(list(classes.collect()))
}

/// The `validate_callback` of `url`: empty, or something `sanitize_url()`
/// keeps.
fn check_url(_: &Context, _: &Params, url: &Value) -> Result<(), RestError> {
    let url = url.to_php_string();
    if url.is_empty() || !esc_url_raw(&url).is_empty() {
        return Ok(());
    }
    Err(RestError {
        code: "rest_invalid_url",
        message: "Invalid URL.".into(),
        data: Value::Null,
    })
}

/// The arguments of a create or update, in the order of the schema's
/// properties. Only a create has defaults.
pub(super) fn save_args(creating: bool) -> Vec<Arg> {
    let with = |schema: &str, default: &str| {
        let schema = schema.trim_end_matches('}');
        match creating {
            true => format!(r#"{schema},"default":{default}}}"#),
            false => format!("{schema}}}"),
        }
    };
    let string = r#"{"type":"string"}"#;
    let classes = r#"{"type":"array","items":{"type":"string"}}"#;
    let statuses = r#"{"type":"string","enum":["publish","future","draft","pending","private"]}"#;
    let types = r#"{"type":"string","enum":["taxonomy","post_type","post_type_archive","custom"]}"#;
    let title = r#"{"type":["string","object"],"properties":{"raw":{"type":"string"},"rendered":{"type":"string"}}}"#;
    vec![
        arg("title", title, true, Sanitize::Value),
        typed("type", &with(types, r#""custom""#)),
        typed("status", &with(statuses, r#""publish""#)),
        typed("parent", &with(r#"{"type":"integer","minimum":0}"#, "0")),
        arg("attr_title", string, true, Sanitize::TextField),
        arg("classes", classes, true, Sanitize::Callback(class_list)),
        arg("description", string, true, Sanitize::TextField),
        typed(
            "menu_order",
            &with(r#"{"type":"integer","minimum":1}"#, "1"),
        ),
        arg("object", string, true, Sanitize::Key),
        typed("object_id", &with(r#"{"type":"integer","minimum":0}"#, "0")),
        typed("target", r#"{"type":"string","enum":["_blank",""]}"#),
        arg(
            "url",
            r#"{"type":"string","format":"uri"}"#,
            false,
            Sanitize::Validated(check_url),
        ),
        arg("xfn", classes, true, Sanitize::Callback(class_list)),
        typed("menus", r#"{"type":"integer"}"#),
        arg(
            "meta",
            r#"{"type":"object","properties":{}}"#,
            true,
            Sanitize::IsArray,
        ),
    ]
}

/// The post type's capabilities the posts' controller checks leave out of
/// the object a menu item links to: a post the user may not read must not
/// be linked, whose title the item would show. Only a create, or an update
/// that changes what the item links to, is asked.
pub(super) fn may_link(
    context: &Context,
    params: &Params,
    existing: Option<&Post>,
) -> Result<(), RestError> {
    if existing.is_some() && !params.has("type") && !params.has("object_id") {
        return Ok(());
    }
    let kept = |key: &str| existing.map(|post| stored(context, post, key));
    let kind = match params.get("type") {
        Some(kind) => kind.to_php_string(),
        None => kept("_menu_item_type").unwrap_or_default(),
    };
    if kind != b"post_type" {
        return Ok(());
    }
    let object = match params.get("object_id") {
        Some(id) => absint(id),
        None => absint(&Value::String(
            kept("_menu_item_object_id").unwrap_or_default(),
        )),
    };
    let readable = |post: &Post| post.status == "publish" || context.can_for("read_post", post.id);
    match context.site.post(object) {
        Some(post) if !readable(&post) => {
            let message = "Sorry, you are not allowed to link to this item.";
            Err(context.forbidden("rest_cannot_read_object", message))
        }
        _ => Ok(()),
    }
}

/// `get_term( $id )` of no taxonomy: the one taxonomy that has the term, none
/// where none does or several do (`ambiguous_term_id`).
fn term_taxonomy(context: &Context, id: u64) -> Option<String> {
    if id == 0 {
        return None;
    }
    let own = context.catalog().taxonomies.iter();
    let core = crate::taxonomies::taxonomies().iter();
    let mut names: Vec<String> = core
        .chain(own)
        .map(|(name, _)| String::from_utf8_lossy(&name.to_php_string()).into_owned())
        .collect();
    names.sort();
    names.dedup();
    let has = |name: &String| {
        let query = TermQuery {
            taxonomy: name.clone(),
            include: vec![id],
            ..TermQuery::default()
        };
        !context.site.terms(&query).is_empty()
    };
    let mut found = names.into_iter().filter(has);
    found.next().filter(|_| found.next().is_none())
}

/// A string PHP takes as false: empty or `"0"`.
fn falsy(text: &[u8]) -> bool {
    text.is_empty() || text == b"0"
}

/// What `get_nav_menu_item()` and the item's fields give
/// `prepare_item_for_database()` of an item that is stored: its post.
fn stored_item(context: &Context, post: &Post) -> MenuSave {
    let item = setup(context, post);
    let number = |text: Vec<u8>| Value::String(text).to_int();
    let classes = match meta(context, post.id, "_menu_item_classes") {
        Some(Value::Array(classes)) => classes
            .iter()
            .map(|(_, class)| class.to_php_string())
            .collect::<Vec<_>>()
            .join(&b' '),
        other => other.map(|value| value.to_php_string()).unwrap_or_default(),
    };
    let menu = context.site.post_terms(post.id, "nav_menu");
    MenuSave {
        menu: menu
            .first()
            .map_or(0, |menu| i64::try_from(menu.id).unwrap_or_default()),
        id: post.id,
        object_id: number(item.object_id),
        object: item.object,
        parent: number(stored(context, post, "_menu_item_menu_item_parent")),
        // "Correct the menu position if this was the first item."
        position: if post.menu_order == 0 {
            1
        } else {
            post.menu_order
        },
        kind: item.kind,
        title: item.title.unwrap_or_default(),
        url: item.url.unwrap_or_default(),
        description: description(post),
        attr_title: filtered(&post.excerpt),
        target: stored(context, post, "_menu_item_target"),
        classes,
        xfn: stored(context, post, "_menu_item_xfn"),
        publish: post.status == "publish",
        refused: None,
    }
}

/// `$prepared_nav_item` with what the request gives over it, as the mapping
/// of `prepare_item_for_database()` and its `menus` and `title` do.
fn given(params: &Params, mut save: MenuSave) -> MenuSave {
    let int = |name| params.get(name).map(Value::to_int);
    let bytes = |name| params.get(name).map(Value::to_php_string);
    let joined = |name| {
        let list = params.get(name).and_then(Value::as_array)?;
        let items: Vec<Vec<u8>> = list.iter().map(|(_, item)| item.to_php_string()).collect();
        Some(items.join(&b' '))
    };
    if let Some(id) = int("id") {
        save.id = u64::try_from(id).unwrap_or_default();
    }
    save.object_id = int("object_id").unwrap_or(save.object_id);
    save.object = bytes("object").unwrap_or(save.object);
    save.parent = int("parent").unwrap_or(save.parent);
    save.position = int("menu_order").unwrap_or(save.position);
    save.kind = bytes("type").unwrap_or(save.kind);
    save.url = bytes("url").unwrap_or(save.url);
    save.description = bytes("description").unwrap_or(save.description);
    save.attr_title = bytes("attr_title").unwrap_or(save.attr_title);
    save.target = bytes("target").unwrap_or(save.target);
    save.classes = joined("classes").unwrap_or(save.classes);
    save.xfn = joined("xfn").unwrap_or(save.xfn);
    if let Some(status) = bytes("status") {
        save.publish = status == b"publish";
    }
    if set(params, "menus") {
        save.menu =
            i64::try_from(absint(params.get("menus").unwrap_or(&Value::Null))).unwrap_or_default();
    }
    match params.get("title") {
        Some(Value::String(title)) => save.title.clone_from(title),
        Some(Value::Array(parts)) => {
            if let Some(raw) = lookup(parts, "raw").filter(|raw| !raw.is_empty()) {
                save.title = raw.to_php_string();
            }
        }
        _ => {}
    }
    save
}

/// What `prepare_item_for_database()` refuses of `save`, and the object it
/// finds for an item that names none.
fn refusals(context: &Context, save: &mut MenuSave) -> Errors {
    let mut errors = Errors::default();
    let mut refuse = |code: &'static str, message: &str| {
        let status = object([("status", Value::Int(400))]);
        errors.add(code, message.to_string(), vec![status]);
    };
    // `absint()`.
    let object_id = save.object_id.unsigned_abs();
    if falsy(&save.object) {
        match save.kind.as_slice() {
            b"taxonomy" => match term_taxonomy(context, object_id) {
                Some(taxonomy) => save.object = taxonomy.into_bytes(),
                None => refuse("rest_term_invalid_id", "Invalid term ID."),
            },
            b"post_type" => match context.site.post(object_id) {
                Some(post) => save.object = post.post_type.into_bytes(),
                None => refuse("rest_post_invalid_id", "Invalid post ID."),
            },
            _ => {}
        }
    }
    if save.kind == b"post_type_archive" {
        let name = String::from_utf8_lossy(&save.object).into_owned();
        if falsy(&save.object) || !type_exists(context, &name) {
            refuse("rest_post_invalid_type", "Invalid post type.");
        }
    }
    if save.kind == b"custom" {
        if save.title.is_empty() {
            let message = "The title is required when using a custom menu item type.";
            refuse("rest_title_required", message);
        }
        if Value::String(save.url.clone()).is_empty() {
            let message = "The url is required when using a custom menu item type.";
            refuse("rest_url_required", message);
        }
    }
    errors
}

/// `create_item()` and `update_item()` up to their writes, with
/// `prepare_item_for_database()`. A request for the collection creates.
pub(super) fn plan(context: &Context, params: &Params) -> Result<Plan, RestError> {
    match params.route {
        COLLECTION => planned(context, params, None),
        _ => get_post(context, params, Kind::MenuItem)
            .and_then(|post| planned(context, params, Some(post))),
    }
}

/// [`plan`] of an update of the stored item `existing`, or of a create.
fn planned(context: &Context, params: &Params, existing: Option<Post>) -> Result<Plan, RestError> {
    // The meta an extension registered is not written.
    let nothing = Save::default();
    let of = (Kind::MenuItem, existing.as_ref(), &nothing);
    let (writes, error) = super::meta::registered(context, params, of);
    if !writes.is_empty() || error.is_some() {
        return Err(RestError::not_ported());
    }
    // A create has the schema's defaults among its arguments: a custom link
    // in the first position, published.
    let base = match &existing {
        Some(post) => stored_item(context, post),
        None => MenuSave::default(),
    };
    let mut save = given(params, base);
    // A create has no item to update, whatever `id` it was sent.
    if existing.is_none() {
        save.id = 0;
    }
    save.refused = refusals(context, &mut save).into_response();
    if save.refused.is_none() {
        save = hooks::pre_insert(context, "nav_menu_item", save, params)?;
    }
    let write = Write::MenuItem(Box::new(save));
    Ok(Plan::new(context, write, Value::Null))
}
