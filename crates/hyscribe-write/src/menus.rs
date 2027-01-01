// SPDX-License-Identifier: AGPL-3.0-or-later

//! Classic menus: `wp_update_nav_menu_object()`, `wp_delete_nav_menu()`,
//! `wp_update_nav_menu_item()` and what the Menus screen makes of them. A
//! menu is a `nav_menu` term, an item a `nav_menu_item` post in it whose
//! `_menu_item_*` meta says what it links to. Texts are taken unslashed.

use hyscribe_db::{DbError, Meta, PostFields, TermRow, Write};
use hyscribe_kses::{esc_html, esc_url_raw, sanitize_html_class, sanitize_key};
use hyscribe_phpser::{Key, Value, absint, addslashes, lookup, php_trim, stripslashes, wp_slash};

use crate::Error;
use crate::actions::do_action;
use crate::options::{
    Autoload, delete_metadata, get_metadata, get_option, update_metadata, update_option,
};
use crate::posts::{
    Context, PostArgs, current_time, sanitize, wp_delete_post, wp_insert_post, wp_update_post,
};
use crate::terms::{
    Taxonomy, TermArgs, TermError, TermRef, wp_delete_term, wp_insert_term, wp_set_object_terms,
    wp_update_term,
};
use crate::themes::{nav_menu_locations, set, set_nav_menu_locations};

/// Why a menu or an item was not saved.
#[derive(Debug)]
pub enum MenuError {
    /// `update_nav_menu_item_failed`: the ID is not a menu item's.
    NotAnItem,
    /// `invalid_menu_id`.
    InvalidMenu,
    /// `menu_exists`: another menu has the name, slashed as PHP says it.
    Exists(Vec<u8>),
    /// The `WP_Error` of the menu's term.
    Term(TermError),
    /// The write failed, or needs what is not ported.
    Write(Error),
}

impl From<Error> for MenuError {
    fn from(err: Error) -> MenuError {
        MenuError::Write(err)
    }
}

impl From<DbError> for MenuError {
    fn from(err: DbError) -> MenuError {
        MenuError::Write(err.into())
    }
}

/// The write's own error; a menu's `WP_Error`, which an item's caller does
/// not answer, is not ported.
impl From<MenuError> for Error {
    fn from(err: MenuError) -> Error {
        match err {
            MenuError::Write(err) => err,
            _ => Error::Unported("an error of the menu's term"),
        }
    }
}

/// The error of a term function on a menu.
fn term_error(err: TermError) -> MenuError {
    match err {
        TermError::Db(_) | TermError::Unported(_) => MenuError::Write(err.into()),
        err => MenuError::Term(err),
    }
}

/// `wp_update_nav_menu_item()`'s `$menu_item_data`, each field `menu-item-*`.
#[derive(Clone, Debug)]
pub struct MenuItem {
    /// `db-id`, which only the item's actions are handed.
    pub db_id: Value,
    /// `object-id`.
    pub object_id: Value,
    /// `object`: a post type or a taxonomy.
    pub object: Vec<u8>,
    /// `parent-id`: the item it is under.
    pub parent_id: Value,
    /// `position`: 0 for the end of the menu.
    pub position: Value,
    /// `type`: `custom`, `post_type`, `taxonomy` or `post_type_archive`.
    pub kind: Vec<u8>,
    /// `title`.
    pub title: Vec<u8>,
    /// `url`, which only a custom link keeps.
    pub url: Vec<u8>,
    /// `description`.
    pub description: Vec<u8>,
    /// `attr-title`.
    pub attr_title: Vec<u8>,
    /// `target`.
    pub target: Vec<u8>,
    /// `classes`, separated by spaces.
    pub classes: Vec<u8>,
    /// `xfn`.
    pub xfn: Vec<u8>,
    /// Whether `status` is `publish`, which a new item otherwise is not.
    pub publish: bool,
    /// Whether `status` is `draft`, which an item saved again otherwise is
    /// not.
    pub draft: bool,
}

impl Default for MenuItem {
    /// The function's `$defaults`.
    fn default() -> MenuItem {
        let field = |name: &str| match name {
            "db-id" | "object-id" | "parent-id" | "position" => Value::Int(0),
            "type" => Value::String(b"custom".to_vec()),
            _ => Value::String(Vec::new()),
        };
        MenuItem::read(&field)
    }
}

impl MenuItem {
    /// The item whose field `menu-item-{name}` is `field( name )`.
    pub fn read(value: &dyn Fn(&str) -> Value) -> MenuItem {
        let field = |name: &str| value(name).to_php_string();
        MenuItem {
            db_id: value("db-id"),
            object_id: value("object-id"),
            object: field("object"),
            parent_id: value("parent-id"),
            position: value("position"),
            kind: field("type"),
            title: field("title"),
            url: field("url"),
            description: field("description"),
            attr_title: field("attr-title"),
            target: field("target"),
            classes: field("classes"),
            xfn: field("xfn"),
            publish: false,
            draft: false,
        }
    }

    /// `$args` as the item's actions are handed them, `classes` a list once
    /// they are saved.
    fn args(&self, classes: Option<Value>) -> Value {
        let text = |text: &[u8]| Value::String(addslashes(text));
        let status: &[u8] = match (self.publish, self.draft) {
            (true, _) => b"publish",
            (_, true) => b"draft",
            _ => b"",
        };
        let entries = [
            ("menu-item-db-id", wp_slash(self.db_id.clone())),
            ("menu-item-object-id", wp_slash(self.object_id.clone())),
            ("menu-item-object", text(&self.object)),
            ("menu-item-parent-id", wp_slash(self.parent_id.clone())),
            ("menu-item-position", wp_slash(self.position.clone())),
            ("menu-item-type", text(&self.kind)),
            ("menu-item-title", text(&self.title)),
            ("menu-item-url", text(&self.url)),
            ("menu-item-description", text(&self.description)),
            ("menu-item-attr-title", text(&self.attr_title)),
            ("menu-item-target", text(&self.target)),
            (
                "menu-item-classes",
                classes.unwrap_or_else(|| text(&self.classes)),
            ),
            ("menu-item-xfn", text(&self.xfn)),
            ("menu-item-status", text(status)),
            ("menu-item-post-date", text(b"")),
            ("menu-item-post-date-gmt", text(b"")),
        ];
        Value::Array(entries.map(|(name, value)| (key(name), value)).to_vec())
    }
}

fn key(name: &str) -> Key {
    Key::String(name.as_bytes().to_vec())
}

fn id_value(id: u64) -> Value {
    Value::Int(id.cast_signed())
}

/// `wp_get_nav_menu_object( $menu )` of an ID: the menu with it, else one
/// it is the slug or the name of.
pub async fn menu_object(write: &mut Write<'_>, id: i64) -> Result<Option<TermRow>, DbError> {
    selected_menu(write, &Value::Int(id)).await
}

/// Bulk deletion passes the original selection to is_nav_menu(). Only
/// the ID lookup casts it to an integer. The slug and name keep the text.
pub async fn selected_menu(
    write: &mut Write<'_>,
    selection: &Value,
) -> Result<Option<TermRow>, DbError> {
    if selection.is_empty() {
        return Ok(None);
    }
    if let Ok(id) = u64::try_from(selection.to_int())
        && id != 0
        && let Some(menu) = write.term_in("nav_menu", id).await?
    {
        return Ok(Some(menu));
    }
    let text = selection.to_php_string();
    let slug = hyscribe_render::formatting::sanitize_title(&text);
    let slug = String::from_utf8_lossy(&slug);
    if let Some(menu) = write.term_by_slug("nav_menu", Some(&slug)).await? {
        return Ok(Some(menu));
    }
    let name = crate::terms::sanitize_name(&text);
    write
        .term_by_name("nav_menu", &String::from_utf8_lossy(&name))
        .await
}

/// The post `id` if it is a menu item, as `is_nav_menu_item()` asks.
async fn menu_item(write: &mut Write<'_>, id: i64) -> Result<Option<(u64, PostFields)>, DbError> {
    let Some(id) = u64::try_from(id).ok().filter(|&id| id != 0) else {
        return Ok(None);
    };
    let post = write.post(id).await?;
    Ok(post
        .filter(|post| post.post_type == "nav_menu_item")
        .map(|post| (id, post)))
}

/// `wp_get_nav_menu_items()` of the menu, of the `statuses`: the items'
/// IDs in menu order.
async fn menu_items(
    write: &mut Write<'_>,
    menu: &TermRow,
    statuses: &[&str],
) -> Result<Vec<u64>, DbError> {
    let mut items = Vec::new();
    for id in write.term_object_ids(menu.term_taxonomy_id).await? {
        if let Some((id, post)) = menu_item(write, id.cast_signed()).await?
            && statuses.contains(&post.status.as_str())
        {
            items.push((post.menu_order, id));
        }
    }
    items.sort_unstable();
    Ok(items.into_iter().map(|(_, id)| id).collect())
}

const SAVED: [&str; 2] = ["publish", "draft"];

/// `wp_update_nav_menu_object( $menu_id, array( 'menu-name' => $name ) )`:
/// the ID of the menu, a new one where `id` names none. The name is
/// slashed.
pub async fn wp_update_nav_menu_object(
    write: &mut Write<'_>,
    id: i64,
    name: &[u8],
) -> Result<u64, MenuError> {
    save_menu(write, id, name, None).await
}

/// [`wp_update_nav_menu_object`] with the `about` the Customizer gives, the
/// menu's description, slashed, and parent.
pub async fn save_menu(
    write: &mut Write<'_>,
    id: i64,
    name: &[u8],
    about: Option<(&[u8], i64)>,
) -> Result<u64, MenuError> {
    let menu = menu_object(write, id).await?;
    let unslashed = stripslashes(name);
    let named = String::from_utf8_lossy(&unslashed).into_owned();
    let taken = write.term_by_name("nav_menu", &named).await?;
    if taken.is_some_and(|taken| taken.term_id.cast_signed() != id) {
        return Err(MenuError::Exists(esc_html(name).into_bytes()));
    }
    let args = TermArgs {
        name: Some(name),
        slug: Some(b""),
        description: Some(about.map_or(b"", |(description, _)| description)),
        parent: Some(about.map_or(0, |(_, parent)| parent)),
        ..TermArgs::default()
    };
    let about = about.map(|(description, parent)| {
        [
            (key("description"), Value::String(description.to_vec())),
            (key("parent"), Value::Int(parent)),
        ]
    });
    let mut data: Vec<(Key, Value)> = about.into_iter().flatten().collect();
    data.push((key("menu-name"), Value::String(name.to_vec())));
    let data = Value::Array(data);
    let menus = Taxonomy::NavMenu;
    let (id, hook) = match menu {
        None => {
            let made = wp_insert_term(write, menus, name, &args).await;
            (made.map_err(term_error)?.term_id, "wp_create_nav_menu")
        }
        Some(menu) => {
            let saved = wp_update_term(write, menus, menu.term_id, &args).await;
            (saved.map_err(term_error)?.term_id, "wp_update_nav_menu")
        }
    };
    do_action(write, hook, vec![id_value(id), data]);
    Ok(id)
}

/// `wp_delete_nav_menu( $menu )` with the active `theme`'s stylesheet and
/// name: whether there was such a menu. Its items go with it, and the
/// locations it was at are left without a menu.
pub async fn wp_delete_nav_menu(
    write: &mut Write<'_>,
    ctx: &Context,
    theme: (&str, &str),
    id: i64,
) -> Result<bool, Error> {
    let Some(menu) = menu_object(write, id).await? else {
        return Ok(false);
    };
    for item in write.term_object_ids(menu.term_taxonomy_id).await? {
        wp_delete_post(write, ctx, item, false).await?;
    }
    wp_delete_term(write, Taxonomy::NavMenu, menu.term_id).await?;
    let mut locations = nav_menu_locations(write, theme).await?;
    for (_, at) in &mut locations {
        if *at == id_value(menu.term_id) {
            *at = Value::Int(0);
        }
    }
    set_nav_menu_locations(write, theme, locations).await?;
    do_action(write, "wp_delete_nav_menu", vec![id_value(menu.term_id)]);
    Ok(true)
}

/// The parent and the title of what the item links to, where it is found.
async fn original(
    write: &mut Write<'_>,
    item: &MenuItem,
) -> Result<(Option<u64>, Option<Vec<u8>>), DbError> {
    let id = u64::try_from(item.object_id.to_int()).unwrap_or_default();
    let object = String::from_utf8_lossy(&item.object).into_owned();
    Ok(match item.kind.as_slice() {
        b"taxonomy" => {
            let term = write.term_in(&object, id).await?;
            term.map_or((None, None), |term| (Some(term.parent), Some(term.name)))
        }
        b"post_type" => {
            let post = write.post(id).await?;
            post.map_or((None, None), |post| (Some(post.parent), Some(post.title)))
        }
        b"post_type_archive" => {
            let label = hyscribe_render::post_type_label(&object, "archives");
            (None, label.flatten())
        }
        _ => (None, None),
    })
}

/// `wp_update_nav_menu_item( $menu_id, $menu_item_db_id, $menu_item_data )`:
/// the item's ID. The menu 0 keeps an orphaned draft until the menu it was
/// added to is saved, and the item 0 is a new one.
pub async fn wp_update_nav_menu_item(
    write: &mut Write<'_>,
    ctx: &Context,
    (menu_id, item_id): (i64, i64),
    item: &MenuItem,
) -> Result<u64, MenuError> {
    let existing = menu_item(write, item_id).await?;
    if item_id != 0 && existing.is_none() {
        return Err(MenuError::NotAnItem);
    }
    let menu = menu_object(write, menu_id).await?;
    if menu.is_none() && menu_id != 0 {
        return Err(MenuError::InvalidMenu);
    }
    let mut item = item.clone();
    match &menu {
        None => item.position = Value::Int(1),
        Some(menu) if item.position.to_int() == 0 => {
            // After the last item, but 0 for the first.
            let items = menu_items(write, menu, &SAVED).await?.len();
            let place = if items == 0 { 0 } else { items + 1 };
            item.position = Value::Int(i64::try_from(place).unwrap_or(i64::MAX));
        }
        Some(_) => {}
    }
    let position = item.position.to_int();
    let mut parent = existing.as_ref().map_or(0, |(_, post)| post.parent);
    let custom = item.kind == b"custom";
    if custom {
        item.url = php_trim(&item.url).to_vec();
    } else {
        item.url.clear();
        let (linked_parent, title) = original(write, &item).await?;
        parent = linked_parent.unwrap_or(parent);
        if item.title == title.unwrap_or_default() {
            item.title.clear();
        }
        if item.title.is_empty() && item.description.is_empty() {
            item.description = b" ".to_vec();
        }
    }
    let id = match &existing {
        Some((id, _)) => *id,
        None => {
            let status = if item.publish { "publish" } else { "draft" };
            let args = PostArgs {
                menu_order: position,
                content: item.description.clone(),
                excerpt: item.attr_title.clone(),
                parent,
                title: item.title.clone(),
                post_type: "nav_menu_item".into(),
                status: status.into(),
                ..PostArgs::default()
            };
            let id = wp_insert_post(write, ctx, args).await?;
            let args = vec![Value::Int(menu_id), id_value(id), item.args(None)];
            do_action(write, "wp_add_nav_menu_item", args);
            id
        }
    };
    if let Some(menu) = &menu
        && !write.has_relationship(id, menu.term_taxonomy_id).await?
    {
        let terms = [TermRef::Id(menu.term_id)];
        let set = wp_set_object_terms(write, id, &terms, Taxonomy::NavMenu, false).await;
        set.map_err(term_error)?;
    }
    if custom {
        item.object_id = id_value(id);
        item.object = b"custom".to_vec();
    }
    if item.parent_id.to_int() == id.cast_signed() {
        item.parent_id = Value::Int(0);
    }
    let classes = save_meta(write, id, &mut item).await?;
    if menu.is_none() {
        set_meta(write, id, "_menu_item_orphaned", ctx.now.to_string()).await?;
    } else {
        let any = Value::String(Vec::new());
        delete_metadata(write, Meta::Post, id, "_menu_item_orphaned", &any, false).await?;
    }
    if existing.is_some() {
        let now = current_time(write, ctx.now).await?;
        wp_update_post(write, ctx, id, &|args| {
            args.menu_order = position;
            args.ping_status.clear();
            args.content.clone_from(&item.description);
            args.excerpt.clone_from(&item.attr_title);
            args.parent = parent;
            args.title.clone_from(&item.title);
            args.date.clone_from(&now);
            args.status = if item.draft { "draft" } else { "publish" }.into();
        })
        .await?;
    }
    let args = vec![Value::Int(menu_id), id_value(id), item.args(Some(classes))];
    do_action(write, "wp_update_nav_menu_item", args);
    Ok(id)
}

/// `update_post_meta()` of an item's `key`.
async fn set_meta(
    write: &mut Write<'_>,
    id: u64,
    key: &str,
    value: impl Into<Vec<u8>>,
) -> Result<(), Error> {
    let value = Value::String(value.into());
    update_metadata(write, Meta::Post, id, key, &value, &Value::Null).await?;
    Ok(())
}

/// The item's `_menu_item_*` meta, its `xfn` left as saved: the classes as
/// saved, a list.
async fn save_meta(write: &mut Write<'_>, id: u64, item: &mut MenuItem) -> Result<Value, Error> {
    let classes = |text: &[u8]| -> Vec<Vec<u8>> {
        text.split(|&byte| byte == b' ')
            .map(|class| sanitize_html_class(class, b""))
            .collect()
    };
    let number = |value: &Value| value.to_int().to_string();
    let (parent, object) = (number(&item.parent_id), number(&item.object_id));
    set_meta(write, id, "_menu_item_type", sanitize_key(&item.kind)).await?;
    set_meta(write, id, "_menu_item_menu_item_parent", parent).await?;
    set_meta(write, id, "_menu_item_object_id", object).await?;
    set_meta(write, id, "_menu_item_object", sanitize_key(&item.object)).await?;
    set_meta(write, id, "_menu_item_target", sanitize_key(&item.target)).await?;
    let list = classes(&item.classes).into_iter().map(Value::String);
    let list = Value::Array((0..).map(Key::Int).zip(list).collect());
    let none = Value::Null;
    update_metadata(write, Meta::Post, id, "_menu_item_classes", &list, &none).await?;
    item.xfn = classes(&item.xfn).join(&b' ');
    set_meta(write, id, "_menu_item_xfn", item.xfn.clone()).await?;
    set_meta(write, id, "_menu_item_url", esc_url_raw(&item.url)).await?;
    Ok(list)
}

/// `_wp_auto_add_pages_to_menu()` of the top level page `page`, just
/// published: added to each menu of `nav_menu_options` without it.
pub(crate) async fn auto_add_page(
    write: &mut Write<'_>,
    ctx: &Context,
    page: u64,
) -> Result<(), Error> {
    let options = get_option(write, "nav_menu_options").await?;
    let menus = options.get_str("auto_add").and_then(Value::as_array);
    let item = MenuItem {
        object_id: id_value(page),
        object: b"page".to_vec(),
        kind: b"post_type".to_vec(),
        publish: true,
        ..MenuItem::default()
    };
    for (_, menu) in menus.unwrap_or_default() {
        let id = menu.to_int();
        let Some(found) = menu_object(write, id).await? else {
            continue;
        };
        let mut listed = false;
        for item in menu_items(write, &found, &SAVED).await? {
            let object = get_metadata(write, Meta::Post, item, "_menu_item_object_id").await?;
            listed |= object.first().map(Value::to_int) == Some(page.cast_signed());
        }
        if !listed {
            // PHP ignores the `WP_Error` of an item it could not add.
            let added = wp_update_nav_menu_item(write, ctx, (id, 0), &item).await;
            if let Err(MenuError::Write(err)) = added {
                return Err(err);
            }
        }
    }
    Ok(())
}

/// `empty( $data[ $name ] )`.
fn blank(data: &Value, name: &str) -> bool {
    data.get_str(name).is_none_or(Value::is_empty)
}

/// Whether `wp_save_nav_menu_items()` passes over `data`, whose box is not
/// checked: only a new custom link with a URL is saved without one.
fn unchecked(data: &Value) -> bool {
    let text = |name| data.get_str(name).map(Value::to_php_string);
    let url = text("menu-item-url");
    let default = url
        .is_some_and(|url| ["https://", "http://", ""].contains(&&*String::from_utf8_lossy(&url)));
    let custom = text("menu-item-type").is_some_and(|kind| kind == b"custom");
    let linked = custom && data.get_str("menu-item-db-id").is_none() && !default;
    blank(data, "menu-item-object-id") && !linked
}

/// `wp_save_nav_menu_items( $menu_id, $menu_data )`: the IDs of the items
/// saved.
pub async fn wp_save_nav_menu_items(
    write: &mut Write<'_>,
    ctx: &Context,
    menu: i64,
    items: &[(Key, Value)],
) -> Result<Vec<u64>, Error> {
    let mut saved = Vec::new();
    if menu != 0 && menu_object(write, menu).await?.is_none() {
        return Ok(saved);
    }
    for (at, data) in items {
        if unchecked(data) {
            continue;
        }
        let given = data.get_str("menu-item-db-id").map_or(0, Value::to_int);
        let id = match at {
            Key::Int(at) if *at == given => given.max(0),
            _ => 0,
        };
        let item = MenuItem::read(&|name| {
            let field = data.get_str(&format!("menu-item-{name}"));
            field.cloned().unwrap_or(Value::String(Vec::new()))
        });
        match wp_update_nav_menu_item(write, ctx, (menu, id), &item).await {
            Ok(id) => saved.push(id),
            Err(MenuError::Write(err)) => return Err(err),
            Err(_) => {}
        }
    }
    Ok(saved)
}

/// `wp_nav_menu_update_menu_items()` of the menu `id` with `$_POST`: the
/// items posted are saved, the others deleted, and new pages added to the
/// menu or not. The errors of the items it could not save.
pub async fn update_menu_items(
    write: &mut Write<'_>,
    ctx: &Context,
    id: i64,
    post: &[(Key, Value)],
) -> Result<Vec<MenuError>, Error> {
    let field = |name: &str| lookup(post, name);
    let menu = menu_object(write, id).await?;
    let mut left = match &menu {
        Some(menu) => menu_items(write, menu, &SAVED).await?,
        None => Vec::new(),
    };
    left.sort_unstable();
    let mut errors = Vec::new();
    let posted = field("menu-item-db-id").and_then(Value::as_array);
    for (at, given) in posted.unwrap_or_default() {
        let item = MenuItem::read(&|name| {
            let field = field(&format!("menu-item-{name}")).and_then(|all| all.get(at));
            field.cloned().unwrap_or(Value::String(Vec::new()))
        });
        if item.title.is_empty() {
            continue;
        }
        let item_id = match at {
            Key::Int(at) if *at == given.to_int() => *at,
            _ => 0,
        };
        match wp_update_nav_menu_item(write, ctx, (id, item_id), &item).await {
            Ok(saved) => left.retain(|&item| item != saved),
            Err(MenuError::Write(err)) => return Err(err),
            Err(err) => errors.push(err),
        }
    }
    for item in left {
        wp_delete_post(write, ctx, item, false).await?;
    }
    let auto_add = field("auto-add-pages").is_some_and(|value| !value.is_empty());
    save_auto_add(write, id, auto_add).await?;
    let args = vec![Value::Int(id), Value::Array(Vec::new())];
    do_action(write, "wp_update_nav_menu", args);
    Ok(errors)
}

/// The menu `id` put in or taken out of `nav_menu_options`' `auto_add`,
/// which loses the menus that are gone.
async fn save_auto_add(write: &mut Write<'_>, id: i64, on: bool) -> Result<(), Error> {
    let mut options = match get_option(write, "nav_menu_options").await? {
        Value::Array(options) => options,
        // PHP casts an option not set, `false`, to a list of it.
        other => vec![(Key::Int(0), other)],
    };
    let list = lookup(&options, "auto_add").and_then(Value::as_array);
    let mut list = list.unwrap_or_default().to_vec();
    let at = list.iter().position(|(_, menu)| *menu == Value::Int(id));
    match (at, on) {
        (None, true) => {
            let next = list.iter().filter_map(|(key, _)| match key {
                Key::Int(key) => Some(key + 1),
                Key::String(_) => None,
            });
            let next = next.max().unwrap_or_default();
            list.push((Key::Int(next), Value::Int(id)));
        }
        (Some(at), false) => {
            list.remove(at);
        }
        _ => {}
    }
    let menus = write.term_parents("nav_menu").await?;
    list.retain(|(_, menu)| {
        let menu = menu.to_php_string();
        menus
            .iter()
            .any(|(id, _)| id.to_string().as_bytes() == menu)
    });
    set(&mut options, key("auto_add"), Value::Array(list));
    let options = Value::Array(options);
    update_option(write, "nav_menu_options", &options, Some(Autoload::Off)).await?;
    Ok(())
}

/// The menu `id` put in or taken out of `nav_menu_options`' `auto_add` as
/// `WP_Customize_Nav_Menu_Setting::update()` does, which keeps the menus
/// that are gone.
pub async fn set_auto_add(write: &mut Write<'_>, id: i64, on: bool) -> Result<(), Error> {
    let mut options = match get_option(write, "nav_menu_options").await? {
        Value::Array(options) => options,
        Value::Bool(false) => Vec::new(),
        other => vec![(Key::Int(0), other)],
    };
    let mut menus: Vec<Value> = match lookup(&options, "auto_add") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(menus)) => menus.iter().map(|(_, menu)| menu.clone()).collect(),
        Some(_) => return Err(Error::Unported("menus to add pages to that are not a list")),
    };
    let at = menus.iter().position(|menu| *menu == Value::Int(id));
    match (at, on) {
        (None, true) => menus.push(Value::Int(id)),
        (Some(at), false) => {
            menus.remove(at);
        }
        _ if lookup(&options, "auto_add").is_some_and(|menus| *menus != Value::Null) => {
            return Ok(());
        }
        _ => {}
    }
    let menus = (0..).map(Key::Int).zip(menus).collect();
    set(&mut options, key("auto_add"), Value::Array(menus));
    update_option(write, "nav_menu_options", &Value::Array(options), None).await?;
    Ok(())
}

/// `WP_Customize_Nav_Menu_Setting::value()`: the menu's name, description
/// and parent, and whether new pages are added to it; the defaults for an ID
/// that names none.
pub async fn customized_menu(write: &mut Write<'_>, id: i64) -> Result<Value, Error> {
    let menu = match id {
        1.. => menu_object(write, id).await?,
        _ => None,
    };
    let options = get_option(write, "nav_menu_options").await?;
    let added = options.get_str("auto_add").and_then(Value::as_array);
    let added = menu.as_ref().is_some_and(|menu| {
        let mut added = added.unwrap_or_default().iter();
        added.any(|(_, added)| *added == id_value(menu.term_id))
    });
    let (name, description, parent) = menu.map_or_else(Default::default, |menu| {
        (menu.name, menu.description, menu.parent)
    });
    Ok(Value::Array(vec![
        (key("name"), Value::String(name)),
        (key("description"), Value::String(description)),
        (key("parent"), id_value(parent)),
        (key("auto_add"), Value::Bool(added)),
    ]))
}

/// What the filters `title_save_pre`, `excerpt_save_pre` and
/// `content_save_pre` leave of an item's title, title attribute and
/// description, unslashed.
pub fn save_pre(
    ctx: &Context,
    (title, attr_title, description): (Vec<u8>, Vec<u8>, Vec<u8>),
) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let args = PostArgs {
        title,
        excerpt: attr_title,
        content: description,
        ..PostArgs::default()
    };
    let args = sanitize(args, ctx);
    (args.title, args.excerpt, args.content)
}

/// Which way a no-JavaScript link moves an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    /// `move-up-menu-item`.
    Up,
    /// `move-down-menu-item`.
    Down,
}

/// `(int)` of the item's `_menu_item_menu_item_parent`.
async fn item_parent(write: &mut Write<'_>, id: u64) -> Result<u64, Error> {
    let meta = get_metadata(write, Meta::Post, id, "_menu_item_menu_item_parent").await?;
    let parent = meta.first().map_or(0, Value::to_int);
    Ok(u64::try_from(parent).unwrap_or_default())
}

async fn set_item_parent(write: &mut Write<'_>, id: u64, parent: u64) -> Result<(), Error> {
    // _wp_reset_invalid_menu_item_parent().
    let parent = if parent == id { 0 } else { parent };
    set_meta(write, id, "_menu_item_menu_item_parent", parent.to_string()).await
}

/// `wp_update_post()` of an item read with `get_post()`, moved by `by`: PHP
/// unslashes the texts it read, which were not slashed.
async fn reorder(write: &mut Write<'_>, ctx: &Context, id: u64, by: i64) -> Result<(), Error> {
    wp_update_post(write, ctx, id, &|args| {
        args.menu_order += by;
        args.title = stripslashes(&args.title);
        args.content = stripslashes(&args.content);
        args.excerpt = stripslashes(&args.excerpt);
    })
    .await?;
    Ok(())
}

/// The Menus screen's `move-up-menu-item` and `move-down-menu-item` of the
/// item in `menu`, or in its own menu when none is given.
pub async fn move_menu_item(
    write: &mut Write<'_>,
    ctx: &Context,
    (item, menu): (i64, Option<i64>),
    way: Move,
) -> Result<(), Error> {
    let Some((id, _)) = menu_item(write, item).await? else {
        return Ok(());
    };
    let menu = match menu {
        Some(menu) => menu,
        None => {
            let menus = write.object_terms(id, "nav_menu").await?;
            menus.first().map_or(0, |(menu, _)| menu.cast_signed())
        }
    };
    if menu == 0 {
        return Ok(());
    }
    let items = match menu_object(write, menu).await? {
        Some(menu) => menu_items(write, &menu, &["publish"]).await?,
        None => Vec::new(),
    };
    match way {
        Move::Up => move_up(write, ctx, id, &items).await,
        Move::Down => move_down(write, ctx, id, &items).await,
    }
}

async fn move_down(
    write: &mut Write<'_>,
    ctx: &Context,
    id: u64,
    items: &[u64],
) -> Result<(), Error> {
    let parent = item_parent(write, id).await?;
    // An item not published has no place, so the first one comes next.
    let place = items.iter().position(|&item| item == id);
    let next = items.get(place.map_or(0, |place| place + 1));
    let listed = parent != 0 && items.contains(&parent);
    let Some(&next) = next else {
        if listed {
            let above = item_parent(write, parent).await?;
            set_item_parent(write, id, above).await?;
        }
        return Ok(());
    };
    if parent != 0 && item_parent(write, next).await? != parent {
        let above = match listed {
            true => item_parent(write, parent).await?,
            false => 0,
        };
        return set_item_parent(write, id, above).await;
    }
    set_item_parent(write, id, next).await?;
    reorder(write, ctx, id, 1).await?;
    reorder(write, ctx, next, -1).await
}

async fn move_up(
    write: &mut Write<'_>,
    ctx: &Context,
    id: u64,
    items: &[u64],
) -> Result<(), Error> {
    let place = items.iter().position(|&item| item == id);
    let before = |place: Option<usize>| items.get(place?.checked_sub(1)?).copied();
    let Some(previous) = before(place) else {
        return Ok(());
    };
    if item_parent(write, id).await? != previous {
        set_item_parent(write, id, previous).await?;
        return reorder(write, ctx, id, 0).await;
    }
    // Before its parent, under what the parent is under, or beside the
    // item before the parent.
    let above = match before(items.iter().position(|&item| item == previous)) {
        None => 0,
        Some(first) => match item_parent(write, previous).await? {
            0 => {
                let beside = item_parent(write, first).await?;
                if items.contains(&beside) { beside } else { 0 }
            }
            above => above,
        },
    };
    set_meta(write, id, "_menu_item_menu_item_parent", above.to_string()).await?;
    reorder(write, ctx, id, -1).await?;
    reorder(write, ctx, previous, 1).await
}

/// `delete-menu-item`: whether the item was deleted.
pub async fn delete_menu_item(
    write: &mut Write<'_>,
    ctx: &Context,
    item: i64,
) -> Result<bool, Error> {
    match menu_item(write, item).await? {
        Some((id, _)) => wp_delete_post(write, ctx, id, true).await,
        None => Ok(false),
    }
}

/// `_wp_delete_orphaned_draft_menu_items()`, which the Menus screen's head
/// runs: the items never saved to a menu, once as old as the Trash keeps.
pub async fn delete_orphaned_menu_items(write: &mut Write<'_>, ctx: &Context) -> Result<(), Error> {
    let days = i64::from(ctx.constants.empty_trash_days);
    for id in write.orphaned_menu_items(ctx.now - days * 86_400).await? {
        wp_delete_post(write, ctx, id, true).await?;
    }
    Ok(())
}

/// `array_map( 'absint', $menu_locations )`.
pub fn absint_locations(locations: &Value) -> Vec<(Key, Value)> {
    let locations = locations.as_array().unwrap_or_default().iter();
    locations
        .map(|(location, menu)| (location.clone(), id_value(absint(menu))))
        .collect()
}

#[cfg(test)]
mod tests;
