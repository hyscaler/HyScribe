// SPDX-License-Identifier: AGPL-3.0-or-later

//! What publishing a changeset does with the settings of the Menus panel:
//! `WP_Customize_Nav_Menu_Setting::update()`,
//! `WP_Customize_Nav_Menu_Item_Setting::update()` and the menu locations,
//! with the `nav_menu_updates` and `nav_menu_item_updates` of the answer,
//! which give the controls the IDs of what was new.

use hyscribe_db::Write;
use hyscribe_phpser::{Key, Value, addslashes};
use hyscribe_write::Error;
use hyscribe_write::actions::do_action;
use hyscribe_write::menus::{
    MenuError, MenuItem, customized_menu, delete_menu_item, save_menu, set_auto_add,
    wp_delete_nav_menu, wp_update_nav_menu_item,
};
use hyscribe_write::posts::Context;
use hyscribe_write::themes::{nav_menu_locations, set_nav_menu_locations};

use super::super::{Acting, read, terms};
use super::{Entries, Saved, key_of, object, put, sanitized, value_of};
use crate::customize::chain::Site;
use crate::customize::menus::{field, location};

/// How a menu's or item's update went, as the answer gives it.
struct Update {
    /// Whether it is an item's.
    item: bool,
    /// The ID its setting is named by.
    named: i64,
    /// The ID it has: its own once inserted.
    id: i64,
    status: &'static str,
    error: Option<&'static str>,
}

impl Update {
    /// The placeholder ID of what was inserted.
    fn previous(&self) -> Option<i64> {
        (self.status == "inserted").then_some(self.named)
    }

    fn fail(&mut self, code: &'static str) {
        self.status = "error";
        self.error = Some(code);
    }

    /// Notes what `made` saved: the ID of a new one, or what is wrong.
    fn saved(&mut self, made: Result<u64, MenuError>) -> Result<(), Error> {
        match made {
            Ok(id) if self.named < 0 => {
                self.id = id.cast_signed();
                self.status = "inserted";
            }
            Ok(_) => self.status = "updated",
            Err(err) => self.fail(code(err)?),
        }
        Ok(())
    }
}

/// The code of a `WP_Error`.
pub(super) fn code(err: MenuError) -> Result<&'static str, Error> {
    match err {
        MenuError::NotAnItem => Ok("update_nav_menu_item_failed"),
        MenuError::InvalidMenu => Ok("invalid_menu_id"),
        MenuError::Exists(_) => Ok("menu_exists"),
        MenuError::Term(err) => {
            let refused = terms::kept(Err::<(), _>(err), false)?;
            Ok(refused.err().map_or("", |(code, _)| code))
        }
        MenuError::Write(err) => Err(err),
    }
}

/// A publish's settings as its saves change them, and its menus' updates in
/// the order they began.
pub(super) struct Publishing<'a> {
    pub(super) site: &'a dyn Acting,
    pub(super) chain: &'a Site<'a>,
    /// The active theme's stylesheet and name.
    pub(super) theme: (&'a str, &'a str),
    pub(super) settings: Vec<Saved>,
    /// The locations as the manager read them, before any save.
    locations: Entries,
    updates: Vec<Update>,
}

impl<'a> Publishing<'a> {
    pub(super) async fn new(
        write: &mut Write<'_>,
        (site, chain): (&'a dyn Acting, &'a Site<'a>),
        theme: (&'a str, &'a str),
        settings: Vec<Saved>,
    ) -> Result<Publishing<'a>, Error> {
        Ok(Publishing {
            site,
            chain,
            theme,
            settings,
            locations: nav_menu_locations(write, theme).await?,
            updates: Vec::new(),
        })
    }

    /// `WP_Customize_Setting::update()` of the location's setting `id`.
    pub(super) async fn store_location(
        &mut self,
        write: &mut Write<'_>,
        id: &str,
        menu: Value,
    ) -> Result<(), Error> {
        let name = location(id).unwrap_or_default().as_bytes().to_vec();
        put(&mut self.locations, Key::from_php_string(name), menu);
        set_nav_menu_locations(write, self.theme, self.locations.clone()).await
    }

    /// The update of the menu or item named `named`, once begun.
    fn update(&self, item: bool, named: i64) -> Option<&Update> {
        let mut updates = self.updates.iter();
        updates.find(|update| update.item == item && update.named == named)
    }

    fn begun(item: bool, named: i64) -> Update {
        Update {
            item,
            named,
            id: named,
            status: "deleted",
            error: None,
        }
    }

    /// `$setting->save()` up to its update, of a setting another one needs:
    /// its value, or the code of the error, `missing` or `refused`.
    fn needed(
        &self,
        write: &mut Write<'_>,
        ctx: &Context,
        (id, base): (&str, &str),
        (missing, refused): (&'static str, &'static str),
    ) -> Result<Value, &'static str> {
        let Some(saved) = self.settings.iter().find(|saved| saved.id == id) else {
            return Err(missing);
        };
        let setting = self.chain.find(id).known();
        let value = read(|| {
            let found = setting.as_ref();
            found.and_then(|found| sanitized(self.site, self.chain, found, (saved, ctx.user)))
        });
        let value = value.ok_or(refused)?;
        do_action(write, &format!("customize_save_{base}"), vec![Value::Null]);
        Ok(value)
    }

    /// `update()` of the menu `named`, which happens once.
    pub(super) async fn menu(
        &mut self,
        write: &mut Write<'_>,
        ctx: &Context,
        (named, value): (i64, &Value),
    ) -> Result<(), Error> {
        if self.update(false, named).is_some() {
            return Ok(());
        }
        let mut update = Self::begun(false, named);
        if *value == Value::Bool(false) {
            if named > 0 {
                wp_delete_nav_menu(write, ctx, self.theme, named).await?;
                set_auto_add(write, named, false).await?;
            }
        } else {
            let text = |name: &str| addslashes(&field(value, name).to_php_string());
            let description = text("description");
            let about = Some((&*description, field(value, "parent").to_int()));
            let original = text("name");
            let mut name = original.clone();
            let mut copies = 1;
            let made = loop {
                match save_menu(write, named.max(0), &name, about).await {
                    Err(MenuError::Exists(_)) => {
                        copies += 1;
                        name = [&*original, format!(" ({copies})").as_bytes()].concat();
                    }
                    made => break made,
                }
            };
            update.saved(made)?;
            if update.error.is_none() {
                let auto_add = !field(value, "auto_add").is_empty();
                set_auto_add(write, update.id, auto_add).await?;
            }
        }
        let inserted = update.previous().map(|named| (named, update.id));
        self.updates.push(update);
        if let Some(ids) = inserted {
            self.place(write, ctx, ids).await?;
        }
        Ok(())
    }

    /// Puts the menu just inserted for the placeholder `named` at each
    /// location a setting gives it.
    async fn place(
        &mut self,
        write: &mut Write<'_>,
        ctx: &Context,
        (named, id): (i64, i64),
    ) -> Result<(), Error> {
        for (name, _) in self.site.registered_menus() {
            let setting = format!("nav_menu_locations[{name}]");
            let mut settings = self.settings.iter_mut();
            let given = |saved: &&mut Saved| saved.id == setting && saved.value.to_int() == named;
            let Some(saved) = settings.find(given) else {
                continue;
            };
            let menu = Value::Int(id);
            saved.value = menu.clone();
            let args = vec![menu.clone(), Value::Null];
            do_action(write, &format!("customize_post_value_set_{setting}"), args);
            let args = vec![value_of(&setting), menu, Value::Null];
            do_action(write, "customize_post_value_set", args);
            let names = (&*setting, "nav_menu_locations");
            if let Ok(menu) = self.needed(write, ctx, names, ("", "")) {
                self.store_location(write, &setting, menu).await?;
            }
        }
        Ok(())
    }

    /// `update()` of the item `named`, which happens once, after that of the
    /// new item it is under, and so on up.
    pub(super) async fn item(
        &mut self,
        write: &mut Write<'_>,
        ctx: &Context,
        named: i64,
        value: Value,
    ) -> Result<(), Error> {
        let mut under = Vec::new();
        let mut next = Some((named, value));
        while let Some((named, value)) = next.take() {
            if self.update(true, named).is_some() {
                break;
            }
            let at = self.updates.len();
            self.updates.push(Self::begun(true, named));
            if value == Value::Bool(false) {
                if named > 0 && !self.delete_item(write, ctx, named).await? {
                    self.fail(at, "delete_failure");
                }
                break;
            }
            let menu = field(&value, "nav_menu_term_id").to_int();
            let menu = match self.menu_of(write, ctx, menu).await? {
                Ok(menu) => menu,
                Err(code) => {
                    self.fail(at, code);
                    break;
                }
            };
            let parent = field(&value, "menu_item_parent").to_int();
            if parent < 0 {
                let id = format!("nav_menu_item[{parent}]");
                let codes = (
                    "unexpected_nav_menu_item_setting",
                    "nav_menu_item_setting_failure",
                );
                match self.needed(write, ctx, (&id, "nav_menu_item"), codes) {
                    Ok(value) => next = Some((parent, value)),
                    Err(code) => {
                        self.fail(at, code);
                        break;
                    }
                }
            }
            under.push(((at, named), menu, parent, value));
        }
        while let Some(((at, named), menu, parent, value)) = under.pop() {
            let parent = match parent {
                0.. => Some(parent),
                _ => {
                    let above = self.update(true, parent);
                    let above = above.filter(|update| update.previous().is_some());
                    above.map(|update| update.id)
                }
            };
            let Some(parent) = parent else {
                self.fail(at, "unexpected_previous_post_id");
                continue;
            };
            let item = menu_item(&value, parent);
            let made = wp_update_nav_menu_item(write, ctx, (menu, named.max(0)), &item).await;
            let update = self.updates.get_mut(at);
            update.map(|update| update.saved(made)).transpose()?;
        }
        Ok(())
    }

    fn fail(&mut self, at: usize, code: &'static str) {
        self.updates
            .get_mut(at)
            .into_iter()
            .for_each(|update| update.fail(code));
    }

    /// The ID of the menu an item is in: a new one's own, once saved.
    async fn menu_of(
        &mut self,
        write: &mut Write<'_>,
        ctx: &Context,
        menu: i64,
    ) -> Result<Result<i64, &'static str>, Error> {
        if menu >= 0 {
            return Ok(Ok(menu));
        }
        let id = format!("nav_menu[{menu}]");
        let codes = ("unexpected_nav_menu_setting", "nav_menu_setting_failure");
        let value = match self.needed(write, ctx, (&id, "nav_menu"), codes) {
            Ok(value) => value,
            Err(code) => return Ok(Err(code)),
        };
        self.menu(write, ctx, (menu, &value)).await?;
        let made = self.update(false, menu);
        let made = made.filter(|update| update.previous().is_some());
        Ok(made
            .map(|update| update.id)
            .ok_or("unexpected_previous_term_id"))
    }

    /// Whether the item `id` is gone. PHP deletes any post an item's setting
    /// is named by, whoever asks; here only a menu item goes.
    async fn delete_item(
        &self,
        write: &mut Write<'_>,
        ctx: &Context,
        id: i64,
    ) -> Result<bool, Error> {
        if write.post(id.unsigned_abs()).await?.is_none() {
            return Ok(true);
        }
        delete_menu_item(write, ctx, id).await
    }

    /// `amend_customize_save_response()` of each menu's and item's setting.
    pub(super) async fn amend(
        &self,
        write: &mut Write<'_>,
        response: &mut Entries,
    ) -> Result<(), Error> {
        let (mut items, mut menus) = (Entries::new(), Entries::new());
        for update in &self.updates {
            let (list, id, previous) = match update.item {
                true => (&mut items, "post_id", "previous_post_id"),
                false => (&mut menus, "term_id", "previous_term_id"),
            };
            let mut row = object(vec![
                (id, Value::Int(update.id)),
                (previous, update.previous().map_or(Value::Null, Value::Int)),
                ("error", update.error.map_or(Value::Null, value_of)),
                ("status", value_of(update.status)),
            ]);
            if !update.item {
                let saved = match update.status {
                    "deleted" => Value::Null,
                    _ => customized_menu(write, update.id).await?,
                };
                row.push((key_of(b"saved_value"), saved));
            }
            let next = i64::try_from(list.len()).unwrap_or(i64::MAX);
            list.push((Key::Int(next), Value::Array(row)));
        }
        let listed = |rows: &Entries| !rows.is_empty();
        let items = Some(items).filter(listed);
        let items = items.map(|rows| ("nav_menu_item_updates", rows));
        // The widgets that show a new menu, none of which are saved yet.
        let menus = Some(menus).filter(listed).into_iter().flat_map(|rows| {
            [
                ("nav_menu_updates", rows),
                ("widget_nav_menu_updates", Entries::new()),
            ]
        });
        // The list of what was updated first comes first.
        let lists: Vec<(&str, Entries)> = match self.updates.first() {
            Some(first) if first.item => items.into_iter().chain(menus).collect(),
            _ => menus.chain(items).collect(),
        };
        let lists = lists
            .into_iter()
            .map(|(name, rows)| (name, Value::Array(rows)));
        response.extend(object(lists.collect()));
        Ok(())
    }
}

/// `$menu_item_data` of an item's value, under `parent`.
fn menu_item(value: &Value, parent: i64) -> MenuItem {
    let status = field(value, "status");
    MenuItem {
        publish: status.as_bytes() == Some(b"publish"),
        draft: status.as_bytes() == Some(b"draft"),
        ..MenuItem::read(&|name| match name {
            "db-id" => Value::Int(0),
            "parent-id" => Value::Int(parent),
            name => field(value, &name.replace('-', "_")),
        })
    }
}
