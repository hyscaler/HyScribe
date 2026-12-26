// SPDX-License-Identifier: AGPL-3.0-or-later

//! What the classic Widgets screen stores: the instances of each widget
//! class in `widget_<id_base>`, as `WP_Widget` keeps them, and the widgets
//! of each sidebar in `sidebars_widgets`.

use hyscribe_db::Write;
use hyscribe_phpser::{Key, Value, array_merge};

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
