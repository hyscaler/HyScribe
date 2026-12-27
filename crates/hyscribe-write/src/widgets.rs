// SPDX-License-Identifier: AGPL-3.0-or-later

//! What the classic Widgets screen stores: the instances of each widget
//! class in `widget_<id_base>`, as `WP_Widget` keeps them, and the widgets
//! of each sidebar in `sidebars_widgets`.

use hyscribe_db::Write;
use hyscribe_phpser::{Key, Value, array_merge, is_empty_string};

use crate::Error;
use crate::options::{get_option, update_option};
use crate::themes::{key, retrieve_widgets, set, sidebars_widgets, text};

pub use crate::themes::{RegisteredWidget, registered_widgets, set_sidebars_widgets};

const INACTIVE: &str = "wp_inactive_widgets";
const MULTIWIDGET: &str = "_multiwidget";

/// Keyed entries of an option's array, in order.
type Entries = Vec<(Key, Value)>;

/// `wp_get_sidebars_widgets()` in the admin.
pub async fn stored_sidebars(write: &mut Write<'_>) -> Result<Entries, Error> {
    sidebars_widgets(write).await
}

/// The sidebars once `widgets-form.php` registered its own beside those of
/// the theme `stylesheet`, `registered`, and ran `retrieve_widgets()`, which
/// stores them where a theme or plugin changed what is registered.
pub async fn retrieve(
    write: &mut Write<'_>,
    stylesheet: &str,
    mut registered: Vec<Key>,
) -> Result<Entries, Error> {
    let inactive = key(INACTIVE);
    let mut sidebars = sidebars_widgets(write).await?;
    if sidebars.is_empty() {
        let empty = |sidebar: &Key| (sidebar.clone(), Value::Array(Vec::new()));
        sidebars = registered.iter().map(empty).collect();
    }
    let mut orphans = Vec::new();
    sidebars.retain(|(sidebar, widgets)| {
        if *sidebar == inactive || registered.contains(sidebar) {
            return true;
        }
        if !widgets.is_empty() {
            orphans.push(sidebar.clone());
        }
        !widgets.is_empty()
    });
    registered.extend(orphans);
    registered.push(inactive);
    retrieve_widgets(write, (stylesheet, stylesheet), &registered, sidebars).await
}

/// `retrieve_widgets()` for the active `theme`, its stylesheet and name, with
/// the sidebars `registered`: what it leaves in the sidebars, stored where it
/// changes them.
pub async fn retrieve_registered(
    write: &mut Write<'_>,
    theme: (&str, &str),
    registered: &[Key],
) -> Result<Entries, Error> {
    let sidebars = sidebars_widgets(write).await?;
    retrieve_widgets(write, theme, registered, sidebars).await
}

/// `next_widget_id_number()` of the class `base`: the number after its
/// highest one.
pub async fn next_number(write: &mut Write<'_>, base: &str) -> Result<i64, Error> {
    let registered = registered_widgets(write).await?.into_iter();
    let numbers = registered
        .filter(|widget| widget.base == base)
        .filter_map(|widget| widget.number);
    // A class without an instance registers its template as number 1.
    let last = numbers.max().unwrap_or(1).max(1);
    last.checked_add(1)
        .ok_or(Error::Unported("a widget number past the integers"))
}

/// The key PHP gives the next value appended to `list`.
fn next_key(list: &[(Key, Value)]) -> Result<i64, Error> {
    let keys = list.iter().filter_map(|(key, _)| match key {
        Key::Int(key) => Some(*key),
        Key::String(_) => None,
    });
    let next = keys.max().map_or(Some(0), |last| last.checked_add(1));
    next.ok_or(Error::Unported("a sidebar's list past the integers"))
}

/// The widgets of each sidebar of `sidebars`, which PHP loops over.
fn listed(sidebars: &Entries) -> Result<Vec<(Key, Entries)>, Error> {
    let lists = sidebars.iter().map(|(sidebar, widgets)| match widgets {
        Value::Array(widgets) => Ok((sidebar.clone(), widgets.clone())),
        _ => Err(Error::Unported("a sidebar that is not a list of widgets")),
    });
    lists.collect()
}

/// `wp_set_sidebars_widgets()` of `lists`.
async fn set_lists(write: &mut Write<'_>, lists: Vec<(Key, Entries)>) -> Result<(), Error> {
    let sidebars = lists.into_iter();
    let sidebars = sidebars.map(|(sidebar, widgets)| (sidebar, Value::Array(widgets)));
    set_sidebars_widgets(write, sidebars.collect()).await
}

/// `lists` with `change` made to the list of `sidebar`, an empty one where
/// there is none.
fn change(lists: &mut Vec<(Key, Entries)>, sidebar: &Key, change: impl FnOnce(&mut Entries)) {
    let at = lists.iter().position(|(known, _)| known == sidebar);
    let (at, mut entry) = match at {
        Some(at) => (at, lists.remove(at)),
        None => (lists.len(), (sidebar.clone(), Vec::new())),
    };
    change(&mut entry.1);
    lists.insert(at, entry);
}

/// `wp_assign_widget_to_sidebar()`: the widget `id` taken out of the other
/// sidebars and added to the end of `sidebar`'s, or to none where it is empty.
pub async fn assign(write: &mut Write<'_>, id: &[u8], sidebar: &[u8]) -> Result<(), Error> {
    let mut lists = listed(&sidebars_widgets(write).await?)?;
    // An integer key is never the string PHP compares it with.
    let target = Key::String(sidebar.to_vec());
    let id = Value::String(id.to_vec());
    for (_, widgets) in lists.iter_mut().filter(|(known, _)| *known != target) {
        if let Some(at) = widgets.iter().position(|(_, widget)| *widget == id) {
            widgets.remove(at);
        }
    }
    if !is_empty_string(sidebar) {
        let sidebar = Key::from_php_string(sidebar.to_vec());
        let own = lists.iter().find(|(known, _)| *known == sidebar);
        let next = own.map_or(Ok(0), |(_, widgets)| next_key(widgets))?;
        change(&mut lists, &sidebar, |widgets| {
            widgets.push((Key::Int(next), id));
        });
    }
    set_lists(write, lists).await
}

/// `WP_REST_Sidebars_Controller::update_item()`: `sidebar` lists `widgets`,
/// which no other does, and those it listed before go to the inactive ones.
pub async fn set_sidebar(
    write: &mut Write<'_>,
    sidebar: &[u8],
    widgets: Vec<Value>,
) -> Result<(), Error> {
    let original = listed(&sidebars_widgets(write).await?)?;
    let mut lists = original.clone();
    let target = Key::String(sidebar.to_vec());
    let inactive = key(INACTIVE);
    let next = original.iter().find(|(known, _)| *known == inactive);
    let mut next = next.map_or(Ok(0), |(_, widgets)| next_key(widgets))?;
    for (known, listed) in &original {
        for (at, widget) in listed {
            let given = widgets.contains(widget);
            if *known != target && given {
                change(&mut lists, known, |kept| kept.retain(|(key, _)| key != at));
            }
            if *known == target && !given {
                let moved = (Key::Int(next), widget.clone());
                change(&mut lists, &inactive, |kept| kept.push(moved));
                next += 1;
            }
        }
    }
    let stored = Key::from_php_string(sidebar.to_vec());
    change(&mut lists, &stored, |list| {
        *list = (0..).map(Key::Int).zip(widgets).collect();
    });
    set_lists(write, lists).await
}

/// `WP_Widget::get_settings()` of the class `base`; the settings it would
/// make or convert from the form before 2.8 are not ported.
pub async fn get_settings(write: &mut Write<'_>, base: &str) -> Result<Entries, Error> {
    let mut settings = match get_option(write, &format!("widget_{base}")).await? {
        Value::Array(settings) => settings,
        Value::Bool(false) => return Err(Error::Unported("a widget without settings")),
        _ => Vec::new(),
    };
    let multi = key(MULTIWIDGET);
    if !settings.is_empty() && !settings.iter().any(|(known, _)| *known == multi) {
        return Err(Error::Unported("widget settings in the old form"));
    }
    settings.retain(|(known, _)| *known != multi && *known != key("__i__"));
    Ok(settings)
}

/// `WP_Widget::save_settings( $settings )` of the class `base`.
async fn save_settings(
    write: &mut Write<'_>,
    base: &str,
    mut settings: Entries,
) -> Result<(), Error> {
    set(&mut settings, key(MULTIWIDGET), Value::Int(1));
    let name = format!("widget_{base}");
    update_option(write, &name, &Value::Array(settings), None).await?;
    Ok(())
}

/// What `WP_Widget::get_settings()` stores for a class `base` registered for
/// the first time: settings without an instance.
pub async fn first_settings(write: &mut Write<'_>, base: &str) -> Result<(), Error> {
    match get_option(write, &format!("widget_{base}")).await? {
        Value::Bool(false) => save_settings(write, base, Vec::new()).await,
        _ => Ok(()),
    }
}

/// `WP_Widget::update_callback()` of the class `base` with the `instance`
/// its `update()` made, by number, if any.
pub async fn save_instance(
    write: &mut Write<'_>,
    base: &str,
    instance: Option<(Key, Value)>,
) -> Result<(), Error> {
    let mut settings = get_settings(write, base).await?;
    if let Some((number, instance)) = instance {
        set(&mut settings, number, instance);
    }
    save_settings(write, base, settings).await
}

/// `WP_Widget::update_callback()` of the class `base` deleting the widget
/// `id`: a class's template has no instance to delete.
pub async fn delete_instance(write: &mut Write<'_>, base: &str, id: &[u8]) -> Result<(), Error> {
    let mut settings = get_settings(write, base).await?;
    settings.retain(|(number, _)| {
        let named = [base.as_bytes(), b"-", &number.to_php_string()].concat();
        !matches!(number, Key::Int(_)) || named != id
    });
    save_settings(write, base, settings).await
}

/// Clear Inactive Widgets: the inactive widgets of `sidebars` deleted, each
/// with its instance, and the sidebars stored.
pub async fn clear_inactive(write: &mut Write<'_>, mut sidebars: Entries) -> Result<(), Error> {
    let inactive = key(INACTIVE);
    let mut cleared = Vec::new();
    for (_, widgets) in sidebars.iter_mut().filter(|(id, _)| *id == inactive) {
        if let Value::Array(widgets) = widgets {
            cleared.append(widgets);
        }
    }
    for (_, id) in cleared {
        let id = id.to_php_string();
        let mut pieces = id.rsplitn(2, |byte| *byte == b'-');
        let number = Key::from_php_string(pieces.next().unwrap_or_default().to_vec());
        let name = format!("widget_{}", text(pieces.next().unwrap_or_default()));
        match get_option(write, &name).await? {
            Value::Array(mut settings) => {
                settings.retain(|(known, _)| *known != number);
                update_option(write, &name, &Value::Array(settings), None).await?;
            }
            Value::Bool(false) => {}
            _ => return Err(Error::Unported("widget settings that are not an array")),
        }
    }
    set_sidebars_widgets(write, sidebars).await
}

/// `array_diff( $widgets, array( $id ) )`.
pub fn without(widgets: &mut Entries, id: &[u8]) {
    widgets.retain(|(_, widget)| widget.to_php_string() != id);
}

/// The widget `id` taken out of every sidebar and put in the list of
/// `sidebar` at `position`, from the end where it is negative, as
/// `array_splice()` puts it.
pub fn place(sidebars: &mut Entries, sidebar: &Key, position: i64, id: &[u8]) {
    for (known, widgets) in sidebars {
        let Value::Array(widgets) = widgets else {
            continue;
        };
        without(widgets, id);
        if known == sidebar {
            let count = widgets.len();
            let from = usize::try_from(position.unsigned_abs()).unwrap_or(usize::MAX);
            let at = match position < 0 {
                true => count.saturating_sub(from),
                false => count.min(from),
            };
            widgets.insert(at, (Key::Int(0), Value::String(id.to_vec())));
            *widgets = array_merge(std::mem::take(widgets), Vec::new());
        }
    }
}

#[cfg(test)]
mod tests;
