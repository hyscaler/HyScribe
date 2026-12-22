// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Menus screen's actions (`nav-menus.php`), which the screen shows
//! again after, and `admin-ajax.php`'s of its boxes.

use hyscribe_admin::actions::Asked;
use hyscribe_admin::nav_menus::{Done, Message};
use hyscribe_admin::terms::shown_description;
use hyscribe_db::Write;
use hyscribe_kses::esc_html;
use hyscribe_phpser::{
    Key, Value, addslashes, array_merge, is_empty_string, json_decode, php_trim, wp_array_set,
};
use hyscribe_write::Error;
use hyscribe_write::caps::Caps;
use hyscribe_write::menus::{self, MenuError, Move, absint_locations, menu_object};
use hyscribe_write::options::get_option;
use hyscribe_write::posts::Context;
use hyscribe_write::terms::{Taxonomy, TermError};
use hyscribe_write::themes::{nav_menu_locations, set_nav_menu_locations};

use super::{Acting, Ajax, Handler, Mailed, Saving, posts, terms, text};

/// What an action of the screen leads to.
#[derive(Debug)]
pub(in crate::admin) enum Outcome {
    /// `wp_redirect()`.
    Redirect(String),
    /// The screen, with what the action left for it.
    Screen(Done),
}

impl Mailed for Outcome {
    fn mailed(self, _: usize, _: usize) -> Outcome {
        self
    }
}

type Locations = Vec<(Key, Value)>;

/// An action's writes, of the site's active theme.
struct Menus<'a, 'w> {
    write: &'a mut Write<'w>,
    ctx: Context,
    /// The active theme's stylesheet and name.
    theme: (String, String),
}

impl<'a, 'w> Menus<'a, 'w> {
    async fn new(
        write: &'a mut Write<'w>,
        asked: &Asked<'_>,
        site: &dyn Acting,
    ) -> Result<Menus<'a, 'w>, Error> {
        let caps = Caps::load(write, asked.user, None, site.constants()).await?;
        let ctx = posts::context(asked, site, (&caps, "nav_menu_item"));
        let stylesheet = text(&get_option(write, "stylesheet").await?.to_php_string());
        let theme = (stylesheet, site.theme_name());
        Ok(Menus { write, ctx, theme })
    }

    async fn locations(&mut self) -> Result<Locations, Error> {
        let theme = names(&self.theme);
        nav_menu_locations(self.write, theme).await
    }

    async fn set_locations(&mut self, locations: Locations) -> Result<(), Error> {
        let theme = names(&self.theme);
        set_nav_menu_locations(self.write, theme, locations).await
    }

    /// The menu's name.
    async fn name(&mut self, id: i64) -> Result<Vec<u8>, Error> {
        let menu = menu_object(self.write, id).await?;
        Ok(menu.map(|menu| menu.name).unwrap_or_default())
    }
}

fn names((stylesheet, name): &(String, String)) -> (&str, &str) {
    (stylesheet, name)
}

/// `$_POST` with the fields `nav-menu-data` holds as JSON, which get past
/// PHP's `max_input_vars` (`_wp_expand_nav_menu_post_data()`).
pub(in crate::admin) fn expanded(post: &[(Key, Value)]) -> Vec<(Key, Value)> {
    let mut form = Value::Array(post.to_vec());
    let data = form.get_str("nav-menu-data").and_then(Value::as_bytes);
    let data = data.and_then(json_decode).unwrap_or_default();
    for field in data.as_array().unwrap_or_default() {
        let (_, field) = field;
        let (Some(name), Some(value)) = (field.get_str("name"), field.get_str("value")) else {
            continue;
        };
        let name = text(&name.to_php_string());
        let (first, rest) = name.split_once('[').unwrap_or((&name, ""));
        let keys = rest.rsplit_once(']').map_or("", |(keys, _)| keys);
        let mut path = vec![first];
        if !keys.is_empty() {
            path.extend(keys.split("]["));
        }
        wp_array_set(&mut form, &path, value.clone());
    }
    form.as_array().unwrap_or_default().to_vec()
}

/// The handler of the screen's `action`, none for one that writes nothing.
pub(in crate::admin) fn handler(action: &[u8], asked: &Asked) -> Option<Handler<Outcome>> {
    match action {
        b"add-menu-item" => Some(add),
        b"move-up-menu-item" => Some(move_up),
        b"move-down-menu-item" => Some(move_down),
        b"delete-menu-item" => Some(delete_item),
        b"delete" => Some(delete),
        b"delete_menus" => Some(delete_menus),
        b"update" => Some(update),
        b"locations" if asked.post("menu-locations").is_some() => Some(save_locations),
        _ => None,
    }
}

/// `(int) $_REQUEST[ $name ]`.
fn int(asked: &Asked, name: &str) -> i64 {
    asked.request(name).map_or(0, Value::to_int)
}

/// The screen of the menu `selected` with one message.
fn screen(selected: i64, message: Option<Message>) -> Outcome {
    Outcome::Screen(Done {
        selected,
        title: Vec::new(),
        messages: message.into_iter().collect(),
    })
}

/// What a `WP_Error` says.
fn message(err: MenuError) -> Result<String, Error> {
    let said = match err {
        MenuError::NotAnItem => "The given object ID is not that of a menu item.".into(),
        MenuError::InvalidMenu => "Invalid menu ID.".into(),
        MenuError::Exists(name) => format!(
            "The menu name <strong>{}</strong> conflicts with another menu name. Please try another.",
            text(&name)
        ),
        MenuError::Term(err) => {
            let refused = terms::kept(Err::<(), TermError>(err), Taxonomy::NavMenu);
            let refused = refused.ok().and_then(Result::err);
            refused.map(|(_, said)| said).unwrap_or_default()
        }
        MenuError::Write(err) => return Err(err),
    };
    Ok(said)
}

fn add<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a, Outcome> {
    Box::pin(async move {
        let mut menus = Menus::new(write, asked, site).await?;
        let selected = int(asked, "menu");
        if asked.request("nav-menu-locations").is_some() {
            let locations = asked.request("menu-locations");
            let locations = locations.map(absint_locations).unwrap_or_default();
            menus.set_locations(locations).await?;
        } else if let Some(items) = asked.request("menu-item").and_then(Value::as_array) {
            menus::wp_save_nav_menu_items(menus.write, &menus.ctx, selected, items).await?;
        }
        Ok(screen(selected, None))
    })
}

fn move_up<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a, Outcome> {
    Box::pin(moved(write, asked, site, Move::Up))
}

fn move_down<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a, Outcome> {
    Box::pin(moved(write, asked, site, Move::Down))
}

async fn moved(
    write: &mut Write<'_>,
    asked: &Asked<'_>,
    site: &dyn Acting,
    way: Move,
) -> Result<Outcome, super::Stop<Outcome>> {
    let menus = Menus::new(write, asked, site).await?;
    let menu = asked.request("menu").map(Value::to_int);
    let item = (int(asked, "menu-item"), menu);
    menus::move_menu_item(menus.write, &menus.ctx, item, way).await?;
    Ok(screen(menu.unwrap_or_default(), None))
}

fn delete_item<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a, Outcome> {
    Box::pin(async move {
        let menus = Menus::new(write, asked, site).await?;
        let item = int(asked, "menu-item");
        let deleted = menus::delete_menu_item(menus.write, &menus.ctx, item).await?;
        let said = "The menu item has been successfully deleted.";
        let said = deleted.then(|| Message::Updated(said.into()));
        Ok(screen(int(asked, "menu"), said))
    })
}

fn delete<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a, Outcome> {
    Box::pin(async move {
        let menus = Menus::new(write, asked, site).await?;
        let selected = int(asked, "menu");
        let theme = names(&menus.theme);
        let deleted = menus::wp_delete_nav_menu(menus.write, &menus.ctx, theme, selected).await?;
        Ok(match deleted {
            true => {
                let said = "The menu has been successfully deleted.";
                screen(selected, Some(Message::Updated(said.into())))
            }
            false => screen(0, None),
        })
    })
}

fn delete_menus<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a, Outcome> {
    Box::pin(async move {
        let menus = Menus::new(write, asked, site).await?;
        let theme = names(&menus.theme);
        let ids = asked.request("delete_menus").and_then(Value::as_array);
        for (_, id) in ids.unwrap_or_default() {
            menus::wp_delete_nav_menu(menus.write, &menus.ctx, theme, id.to_int()).await?;
        }
        let said = "Selected menus have been successfully deleted.";
        Ok(screen(
            int(asked, "menu"),
            Some(Message::Updated(said.into())),
        ))
    })
}

fn save_locations<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a, Outcome> {
    Box::pin(async move {
        let mut menus = Menus::new(write, asked, site).await?;
        let new = asked.post("menu-locations").map(absint_locations);
        let locations = menus.locations().await?;
        let locations = array_merge(locations, new.unwrap_or_default());
        menus.set_locations(locations).await?;
        let said = Message::Updated("Menu locations updated.".into());
        Ok(screen(int(asked, "menu"), Some(said)))
    })
}

fn update<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a, Outcome> {
    Box::pin(async move {
        let menus = Menus::new(write, asked, site).await?;
        let name = asked.post("menu-name").map(Value::to_php_string);
        let name = esc_html(&addslashes(&name.unwrap_or_default()));
        let name = php_trim(name.as_bytes()).to_vec();
        let new = asked.post("menu-locations").map(absint_locations);
        let new = new.unwrap_or_default();
        let id = int(asked, "menu");
        let saved = match id {
            0 => created(menus, asked, site, &name, new).await?,
            id => updated(menus, asked, site, (id, name), new).await?,
        };
        Ok(match saved {
            Ok(id) => Outcome::Redirect(site.admin_url(&format!("nav-menus.php?menu={id}"))),
            Err(done) => Outcome::Screen(done),
        })
    })
}

const NO_NAME: &str = "Please enter a valid menu name.";

/// A new menu named `name`, slashed: its ID to go on to, or what the screen says.
async fn created(
    mut menus: Menus<'_, '_>,
    asked: &Asked<'_>,
    site: &dyn Acting,
    name: &[u8],
    new: Locations,
) -> Result<Result<u64, Done>, Error> {
    let refused = |said: String| {
        Ok(Err(Done {
            messages: vec![Message::Error(said)],
            ..Done::default()
        }))
    };
    if is_empty_string(name) {
        return refused(NO_NAME.into());
    }
    let id = match menus::wp_update_nav_menu_object(menus.write, 0, name).await {
        Ok(id) => id,
        Err(err) => return refused(message(err)?),
    };
    let menu = Value::Int(id.cast_signed());
    let first = asked.request("zero-menu-state").is_some();
    let adds = asked.post("auto-add-pages");
    if first || adds.is_some_and(|adds| !adds.is_empty()) {
        let ctx = &menus.ctx;
        // What its items' errors say is lost in the redirect.
        menus::update_menu_items(menus.write, ctx, id.cast_signed(), asked.post).await?;
    }
    if first || !new.is_empty() {
        let mut locations = menus.locations().await?;
        if first {
            if let Some((_, at)) = locations.first_mut() {
                *at = menu.clone();
            }
        } else {
            let new = new.into_iter().map(|(at, _)| (at, menu.clone()));
            locations = array_merge(locations, new.collect());
        }
        menus.set_locations(locations).await?;
    }
    if let Some(at) = asked.request("use-location") {
        let mut locations = menus.locations().await?;
        let at = text(&at.to_php_string());
        if site
            .registered_menus()
            .iter()
            .any(|(known, _)| *known == at)
        {
            let at = vec![(Key::from_php_string(at.into_bytes()), menu)];
            locations = array_merge(locations, at);
        }
        menus.set_locations(locations).await?;
    }
    Ok(Ok(id))
}

/// The menu `id` saved with its items, locations and `name`, slashed: the
/// ID of the menu made in its place when it was gone, else what the screen says.
async fn updated(
    mut menus: Menus<'_, '_>,
    asked: &Asked<'_>,
    site: &dyn Acting,
    (id, mut name): (i64, Vec<u8>),
    new: Locations,
) -> Result<Result<u64, Done>, Error> {
    let mut done = Done {
        selected: id,
        ..Done::default()
    };
    let posted: Vec<Key> = {
        let locations = asked.post("menu-locations").and_then(Value::as_array);
        let set = locations.unwrap_or_default().iter();
        set.filter(|(_, menu)| !menu.is_empty())
            .map(|(at, _)| at.clone())
            .collect()
    };
    let mut locations = array_merge(menus.locations().await?, new);
    // The theme's locations whose box was unchecked lose the menu.
    let registered = site.registered_menus();
    let registered: Vec<Key> = registered
        .into_iter()
        .map(|(at, _)| Key::from_php_string(at.into_bytes()))
        .collect();
    locations.retain(|(at, menu)| {
        *menu != Value::Int(id) || posted.contains(at) || !registered.contains(at)
    });
    menus.set_locations(locations).await?;
    if is_empty_string(&name) {
        done.messages.push(Message::Error(NO_NAME.into()));
        name = menus.name(id).await?;
    }
    let saved = match menus::wp_update_nav_menu_object(menus.write, id, &name).await {
        Ok(saved) => saved.cast_signed(),
        Err(err) => {
            done.messages.push(Message::Error(message(err)?));
            return Ok(Err(done));
        }
    };
    done.title = menus.name(saved).await?;
    let errors = menus::update_menu_items(menus.write, &menus.ctx, saved, asked.post).await?;
    // Every one is a `WP_Error`: what stops the write was returned.
    let errors = errors.into_iter().filter_map(|err| message(err).ok());
    done.messages.extend(errors.map(Message::ItemError));
    if saved != id {
        return Ok(Ok(saved.unsigned_abs()));
    }
    done.messages.push(Message::Updated(format!(
        "<strong>{}</strong> has been updated.",
        text(&done.title)
    )));
    Ok(Err(done))
}

/// `wp_ajax_add_menu_item()`: the items saved as drafts of no menu.
pub(super) fn ajax_add<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a, Ajax> {
    Box::pin(async move {
        let menus = Menus::new(write, asked, site).await?;
        let mut items = Vec::new();
        let posted = asked.post("menu-item").and_then(Value::as_array);
        for ((_, item), at) in posted.unwrap_or_default().iter().zip(0..) {
            let mut item = item.clone();
            let field = |name: &str| {
                let field = item.get_str(&format!("menu-item-{name}"));
                field.filter(|field| !field.is_empty())
            };
            // The boxes leave out a description, which only a term's gives.
            if let Some(id) = field("object-id")
                && let Some(kind) = field("type").filter(|kind| kind.as_bytes() != Some(b"custom"))
            {
                let mut description = Vec::new();
                if kind.as_bytes() == Some(b"taxonomy") {
                    let taxonomy = field("object").map(Value::to_php_string);
                    let taxonomy = text(&taxonomy.unwrap_or_default());
                    let id = id.to_int().unsigned_abs();
                    let term = menus.write.term_in(&taxonomy, id).await?;
                    let term = term.map(|term| term.description).unwrap_or_default();
                    description = shown_description(&term);
                }
                let description = Value::String(description);
                wp_array_set(&mut item, &["menu-item-description"], description);
            }
            items.push((Key::Int(at), item));
        }
        let ids = menus::wp_save_nav_menu_items(menus.write, &menus.ctx, 0, &items).await?;
        Ok(Ajax::MenuItems(ids))
    })
}

/// `wp_ajax_menu_locations_save()`.
pub(super) fn ajax_locations<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a, Ajax> {
    Box::pin(async move {
        let mut menus = Menus::new(write, asked, site).await?;
        let locations = asked.post("menu-locations").map(absint_locations);
        menus.set_locations(locations.unwrap_or_default()).await?;
        Ok(Ajax::Text("1".into()))
    })
}

#[cfg(test)]
mod tests;
