// SPDX-License-Identifier: AGPL-3.0-or-later

//! Switching themes as `switch_theme()` writes it from the admin, and what
//! `check_theme_switched()` does on the next load: the widgets and menu
//! locations of the theme left carried over to the sidebars and locations
//! the new theme registered, as `retrieve_widgets()` and
//! `_wp_menus_changed()` carry them. Each runs inside the caller's
//! [`Write`], which the caller commits.

use hyscribe_db::Write;
use hyscribe_model::hooks;
use hyscribe_phpser::{Key, Value};

use crate::actions::{do_action, do_action_between};
use crate::options::{Autoload, add_option, delete_option, get_option, stored, update_option};
use crate::{Error, now};

/// `$wp_theme_features`' counterpart for widgets: the base of each core
/// widget, in the order `wp_widgets_init()` registers them.
const WIDGET_BASES: [&str; 19] = [
    "pages",
    "calendar",
    "archives",
    "links",
    "media_audio",
    "media_image",
    "media_gallery",
    "media_video",
    "meta",
    "search",
    "text",
    "categories",
    "recent-posts",
    "recent-comments",
    "rss",
    "tag_cloud",
    "nav_menu",
    "custom_html",
    "block",
];

/// The option holding a theme's modifications.
pub(crate) fn mods_option(stylesheet: &str) -> String {
    format!("theme_mods_{stylesheet}")
}

pub(crate) fn key(name: &str) -> Key {
    Key::String(name.as_bytes().to_vec())
}

pub(crate) fn text(value: &[u8]) -> String {
    String::from_utf8_lossy(value).into_owned()
}

/// `get_theme_mods()` of the active theme `stylesheet` (named `name`): the
/// admin moves an old option after reading it. `None` protects a malformed
/// modern option from writes that would replace it with an empty array.
pub(crate) async fn theme_mods_lookup(
    write: &mut Write<'_>,
    stylesheet: &str,
    name: &str,
    admin: bool,
) -> Result<Option<Vec<(Key, Value)>>, Error> {
    match get_option(write, &mods_option(stylesheet)).await? {
        Value::Array(mods) => Ok(Some(mods)),
        Value::Bool(false) => {
            let current = get_option(write, "current_theme").await?;
            let current = match current {
                Value::Bool(false) => name.as_bytes().to_vec(),
                current => current.to_php_string(),
            };
            let legacy = format!("mods_{}", text(&current));
            let mods = get_option(write, &legacy).await?;
            if admin && mods != Value::Bool(false) {
                update_option(write, &mods_option(stylesheet), &mods, None).await?;
                delete_option(write, &legacy).await?;
            }
            Ok(Some(match mods {
                Value::Array(entries) => entries,
                _ => Vec::new(),
            }))
        }
        _ => Ok(None),
    }
}

/// `get_theme_mods()` in the admin, moving a named option when present.
pub async fn theme_mods(
    write: &mut Write<'_>,
    stylesheet: &str,
    name: &str,
) -> Result<Vec<(Key, Value)>, Error> {
    Ok(theme_mods_lookup(write, stylesheet, name, true)
        .await?
        .unwrap_or_default())
}

/// PHP's `(array)` cast keeps even a missing option's `false` at key 0.
fn array_cast(value: Value) -> Vec<(Key, Value)> {
    match value {
        Value::Array(entries)
        | Value::Object {
            properties: entries,
            ..
        } => entries,
        Value::Null => Vec::new(),
        value => vec![(Key::Int(0), value)],
    }
}

/// The value of `name` in `entries`.
fn entry<'a>(entries: &'a [(Key, Value)], name: &str) -> Option<&'a Value> {
    entries
        .iter()
        .find(|(known, _)| *known == key(name))
        .map(|(_, value)| value)
}

/// `get_theme_mod( $name )` of the active theme `stylesheet`: `false` when
/// it is not set.
pub async fn get_theme_mod(
    write: &mut Write<'_>,
    (stylesheet, theme_name): (&str, &str),
    name: &str,
) -> Result<Value, Error> {
    let mods = theme_mods(write, stylesheet, theme_name).await?;
    Ok(entry(&mods, name).cloned().unwrap_or(Value::Bool(false)))
}

/// `set_theme_mod( $name, $value )` of the active theme `stylesheet`.
pub async fn set_theme_mod(
    write: &mut Write<'_>,
    (stylesheet, theme_name): (&str, &str),
    name: &str,
    value: Value,
) -> Result<(), Error> {
    let mut mods = theme_mods(write, stylesheet, theme_name).await?;
    match mods.iter_mut().find(|(known, _)| *known == key(name)) {
        Some((_, old)) => *old = value,
        None => mods.push((key(name), value)),
    }
    update_option(write, &mods_option(stylesheet), &Value::Array(mods), None).await?;
    Ok(())
}

/// `remove_theme_mod( $name )` of the active theme `stylesheet`: nothing
/// where the mod is not set, the theme's option deleted where none is left.
pub async fn remove_theme_mod(
    write: &mut Write<'_>,
    (stylesheet, theme_name): (&str, &str),
    name: &str,
) -> Result<(), Error> {
    let mut mods = theme_mods(write, stylesheet, theme_name).await?;
    let set = entry(&mods, name).is_some_and(|value| *value != Value::Null);
    if !set {
        return Ok(());
    }
    mods.retain(|(known, _)| *known != key(name));
    write_theme_mods(write, (stylesheet, theme_name), &mods).await?;
    Ok(())
}

/// What `set_theme_mod()` and `remove_theme_mod()` write for the active
/// theme `stylesheet`, named `name`: `mods`, what `get_theme_mods()` gave
/// with the change made, or with none left, `remove_theme_mods()`'s
/// deletes. Whether the theme's option changed.
pub async fn write_theme_mods(
    write: &mut Write<'_>,
    (stylesheet, name): (&str, &str),
    mods: &[(Key, Value)],
) -> Result<bool, Error> {
    let option = mods_option(stylesheet);
    if mods.is_empty() {
        let deleted = delete_option(write, &option).await?;
        delete_option(write, &format!("mods_{name}")).await?;
        return Ok(deleted);
    }
    update_option(write, &option, &Value::Array(mods.to_vec()), None).await
}

/// `get_nav_menu_locations()` of the active theme, its stylesheet and name.
pub async fn nav_menu_locations(
    write: &mut Write<'_>,
    (stylesheet, name): (&str, &str),
) -> Result<Vec<(Key, Value)>, Error> {
    match get_theme_mod(write, (stylesheet, name), "nav_menu_locations").await? {
        Value::Array(locations) => Ok(locations),
        _ => Ok(Vec::new()),
    }
}

/// `set_theme_mod( 'nav_menu_locations', $locations )` of the active theme.
pub async fn set_nav_menu_locations(
    write: &mut Write<'_>,
    theme: (&str, &str),
    locations: Vec<(Key, Value)>,
) -> Result<(), Error> {
    set_theme_mod(write, theme, "nav_menu_locations", Value::Array(locations)).await
}

/// `wp_get_sidebars_widgets()` in the admin: the `sidebars_widgets` option
/// without its `array_version`.
pub(crate) async fn sidebars_widgets(write: &mut Write<'_>) -> Result<Vec<(Key, Value)>, Error> {
    match get_option(write, "sidebars_widgets").await? {
        Value::Array(mut sidebars) => {
            sidebars.retain(|(known, _)| *known != key("array_version"));
            Ok(sidebars)
        }
        Value::Bool(false) => Ok(Vec::new()),
        _ => Err(Error::Unported(
            "a sidebars_widgets option that is not an array",
        )),
    }
}

/// `wp_set_option_autoload_values()` of one option: its autoload turned `on`
/// or `off` when it is not already, a missing option left alone.
async fn set_autoload(write: &mut Write<'_>, name: &str, on: bool) -> Result<(), Error> {
    let wanted = if on { "on" } else { "off" };
    let current = write.option_autoload(name).await?.unwrap_or_default();
    if current != wanted {
        let value = write.option_value(name).await?.unwrap_or_default();
        write.update_option_autoload(name, &value, wanted).await?;
    }
    Ok(())
}

/// `WP_Theme::delete_pattern_cache()` of the themes `stylesheets`. The cache
/// is named after a hash of the theme's folder on the server PHP ran on,
/// which is not known here: a cache is the theme's whose patterns are named
/// after its stylesheet.
async fn delete_pattern_caches(write: &mut Write<'_>, stylesheets: &[&str]) -> Result<(), Error> {
    let prefix = "_site_transient_wp_theme_files_patterns-";
    for (option, value) in write.options_starting(prefix).await? {
        let patterns = stored(&value);
        let patterns = patterns.get_str("patterns").and_then(Value::as_array);
        let named = patterns.unwrap_or_default().iter().any(|(_, pattern)| {
            let slug = pattern.get_str("slug").map(Value::to_php_string);
            let slug = text(&slug.unwrap_or_default());
            stylesheets
                .iter()
                .any(|stylesheet| slug.starts_with(&format!("{stylesheet}/")))
        });
        if named {
            // `delete_site_transient()`: the option, and its timeout.
            let name = option.strip_prefix("_site_transient_").unwrap_or_default();
            delete_option(write, &option).await?;
            delete_option(write, &format!("_site_transient_timeout_{name}")).await?;
        }
    }
    Ok(())
}

/// `switch_theme( $stylesheet )` of the theme `stylesheet`, named `name`,
/// whose parent is `template` (itself for a theme that is no child), from
/// the admin, when the active theme is `old` (named `old_name`): what is
/// written at once. A block theme is given `classic_sidebars`, the
/// sidebars the theme left registered, `$wp_registered_sidebars`; a
/// classic one `None`. `theme_switched` is left for the next load,
/// [`after_switch_theme`].
pub async fn switch_theme(
    write: &mut Write<'_>,
    stylesheet: (&str, &str),
    template: &str,
    old: (&str, &str),
    classic_sidebars: Option<Value>,
) -> Result<(), Error> {
    let ((stylesheet, name), (old, old_name)) = (stylesheet, old);
    // `$sidebars_widgets`, which the admin has set.
    let sidebars = sidebars_widgets(write).await?;
    let kept = Value::Array(vec![
        (key("time"), Value::Int(now())),
        (key("data"), Value::Array(sidebars)),
    ]);
    set_theme_mod(write, (old, old_name), "sidebars_widgets", kept).await?;
    let locations = get_theme_mod(write, (old, old_name), "nav_menu_locations").await?;
    update_option(
        write,
        "theme_switch_menu_locations",
        &locations,
        Some(Autoload::On),
    )
    .await?;
    update_option(write, "template", &text_value(template), None).await?;
    update_option(write, "stylesheet", &text_value(stylesheet), None).await?;
    // A single themes folder: no roots are kept.
    delete_option(write, "template_root").await?;
    delete_option(write, "stylesheet_root").await?;
    update_option(write, "current_theme", &text_value(name), None).await?;
    // Migrates from the old `mods_{name}` option to `theme_mods_{slug}`.
    if get_option(write, &mods_option(stylesheet)).await? == Value::Bool(false) {
        let legacy = get_option(write, &format!("mods_{name}")).await?;
        let mut defaults = array_cast(legacy);
        let own = entry(&defaults, "nav_menu_locations");
        if !locations.is_empty() && own.is_none_or(Value::is_empty) {
            set(&mut defaults, key("nav_menu_locations"), locations);
        }
        let defaults = Value::Array(defaults);
        add_option(write, &mods_option(stylesheet), &defaults, None).await?;
    }
    // Stores classic sidebars for later use by block themes.
    if let Some(sidebars) = classic_sidebars {
        set_theme_mod(write, (stylesheet, name), "wp_classic_sidebars", sidebars).await?;
    }
    update_option(write, "theme_switched", &text_value(old), None).await?;
    delete_pattern_caches(write, &[stylesheet, old]).await?;
    set_autoload(write, &mods_option(old), false).await?;
    set_autoload(write, &mods_option(stylesheet), stylesheet != old).await?;
    // `do_action( 'switch_theme', $new_name, $new_theme, $old_theme )`.
    if hooks::has_action("switch_theme") {
        let args = vec![
            text_value(name),
            theme_value(stylesheet, name),
            theme_value(old, old_name),
        ];
        do_action(write, "switch_theme", args);
    } else {
        hooks::count_unattached("switch_theme", Vec::new);
    }
    Ok(())
}

/// A `WP_Theme` as an extension is handed one: its stylesheet and name.
fn theme_value(stylesheet: &str, name: &str) -> Value {
    Value::Array(vec![
        (key("stylesheet"), text_value(stylesheet)),
        (key("name"), text_value(name)),
    ])
}

fn text_value(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

/// A widget as `WP_Widget::_register()` registers it.
pub struct RegisteredWidget {
    /// `{id_base}-{number}`.
    pub id: Vec<u8>,
    /// Its class's `id_base`.
    pub base: String,
    /// Its instance's number, none for a class's template.
    pub number: Option<i64>,
}

/// The widgets of the class `base` that its option `settings` holds: each
/// numbered instance, or the one template.
fn instances(base: &str, settings: &Value) -> Vec<RegisteredWidget> {
    let numbers: Vec<i64> = settings
        .as_array()
        .unwrap_or_default()
        .iter()
        .filter_map(|(number, _)| match number {
            Key::Int(number) => Some(*number),
            Key::String(_) => None,
        })
        .collect();
    let widget = |number: Option<i64>| RegisteredWidget {
        id: format!("{base}-{}", number.unwrap_or(1)).into_bytes(),
        base: base.to_string(),
        number,
    };
    if numbers.is_empty() {
        return vec![widget(None)];
    }
    numbers
        .into_iter()
        .map(|number| widget(Some(number)))
        .collect()
}

/// The widget instances PHP has registered: each core widget's numbered
/// instances kept in its `widget_<base>` option, or its one template, then
/// those of the classes the extensions registered.
pub async fn registered_widgets(write: &mut Write<'_>) -> Result<Vec<RegisteredWidget>, Error> {
    let mut widgets = Vec::new();
    for base in WIDGET_BASES {
        if base == "links" && get_option(write, "link_manager_enabled").await?.is_empty() {
            continue;
        }
        let settings = get_option(write, &format!("widget_{base}")).await?;
        widgets.extend(instances(base, &settings));
    }
    for (name, _) in write.options_starting("widget_").await? {
        let base = name.strip_prefix("widget_").unwrap_or_default();
        if WIDGET_BASES.contains(&base) || hooks::widget_type(base).is_none() {
            continue;
        }
        let settings = get_option(write, &name).await?;
        widgets.extend(instances(base, &settings));
    }
    Ok(widgets)
}

/// A sidebar's widgets: their keys kept, as `array_intersect()` keeps them.
type Widgets = Vec<(Key, Value)>;

/// Sidebars and their widgets, in order.
type Sidebars = Vec<(Key, Widgets)>;

/// The sidebars of an option's array, each a list of widgets, else not
/// ported.
pub(crate) fn lists(entries: &[(Key, Value)]) -> Result<Sidebars, Error> {
    entries
        .iter()
        .map(|(sidebar, widgets)| match widgets {
            Value::Array(widgets) => Ok((sidebar.clone(), widgets.clone())),
            _ => Err(Error::Unported("a sidebar that is not a list of widgets")),
        })
        .collect()
}

/// `wp_map_sidebars_widgets()` casts inactive and orphaned widgets before
/// merging them. `retrieve_widgets()` clears other non-list values.
fn mapped_lists(
    entries: Vec<(Key, Value)>,
    registered: &[Key],
    previous: &mut Option<Value>,
) -> Sidebars {
    entries
        .into_iter()
        .map(|(sidebar, value)| {
            let widgets = match value {
                Value::Array(widgets) => widgets,
                value if sidebar == key("wp_inactive_widgets") || orphaned(&sidebar) => {
                    array_cast(value)
                }
                other => {
                    // The check for a mapped sidebar precedes the cleanup.
                    if !other.is_empty()
                        && registered.contains(&sidebar)
                        && let Some(Value::Array(old)) = previous
                    {
                        old.retain(|(id, _)| *id != sidebar);
                    }
                    Vec::new()
                }
            };
            (sidebar, widgets)
        })
        .collect()
}

/// `_wp_remove_unregistered_widgets()`.
fn remove_unregistered(mut sidebars: Vec<(Key, Value)>, allowed: &[Vec<u8>]) -> Vec<(Key, Value)> {
    for (_, widgets) in &mut sidebars {
        if let Value::Array(widgets) = widgets {
            widgets.retain(|(_, widget)| allowed.contains(&widget.to_php_string()));
        }
    }
    sidebars
}

/// `array_merge()` of numeric lists: values in order, renumbered.
fn merged(lists: &[&Widgets]) -> Widgets {
    let values = lists
        .iter()
        .flat_map(|list| list.iter().map(|(_, value)| value));
    values
        .cloned()
        .zip(0..)
        .map(|(value, at)| (Key::Int(at), value))
        .collect()
}

/// What a theme's setup registered, which a switch to it maps menus and
/// widgets over: `register_nav_menus()`' locations and the sidebars' ids,
/// each in order.
#[derive(Clone, Copy, Debug, Default)]
pub struct Registered<'a> {
    /// The menu locations.
    pub menus: &'a [String],
    /// The sidebars.
    pub sidebars: &'a [String],
    /// `wp_is_block_theme()`: the sidebars it keeps in `wp_classic_sidebars`
    /// are registered before these.
    pub block_theme: bool,
}

/// `_wp_block_theme_register_classic_sidebars()`: the sidebars the active
/// theme `stylesheet` (named `name`) keeps in `wp_classic_sidebars`, each
/// under its `id` in the order kept, a later one of the same `id` in the
/// place of the first. An entry that is no array, or whose `id` is neither
/// a string nor an integer, is left out.
async fn classic_sidebars(
    write: &mut Write<'_>,
    (stylesheet, name): (&str, &str),
) -> Result<Vec<(Key, Value)>, Error> {
    let mods = theme_mods_lookup(write, stylesheet, name, false).await?;
    let mods = mods.unwrap_or_default();
    let kept = entry(&mods, "wp_classic_sidebars");
    let kept = kept.and_then(Value::as_array).unwrap_or_default();
    let mut sidebars = Vec::new();
    for (_, sidebar) in kept {
        let id = match sidebar.as_array().and_then(|args| entry(args, "id")) {
            Some(Value::String(id)) => Key::from_php_string(id.clone()),
            Some(Value::Int(id)) => Key::Int(*id),
            _ => continue,
        };
        set(&mut sidebars, id, sidebar.clone());
    }
    Ok(sidebars)
}

/// `$wp_registered_sidebars` of the active block theme `theme`: the
/// sidebars it keeps, registered first, then `registered`, its own, one of
/// the same `id` in the place of the kept one.
pub async fn with_classic_sidebars(
    write: &mut Write<'_>,
    theme: (&str, &str),
    registered: Vec<(Key, Value)>,
) -> Result<Vec<(Key, Value)>, Error> {
    let mut sidebars = classic_sidebars(write, theme).await?;
    for (id, sidebar) in registered {
        set(&mut sidebars, id, sidebar);
    }
    Ok(sidebars)
}

/// An entry's place in an ordered map.
fn place<T>(map: &[(Key, T)], wanted: &Key) -> Option<usize> {
    map.iter().position(|(known, _)| known == wanted)
}

/// `$map[ $key ] = $value`: in place, or last.
pub(crate) fn set<T>(map: &mut Vec<(Key, T)>, wanted: Key, value: T) {
    match map.iter_mut().find(|(known, _)| *known == wanted) {
        Some(entry) => entry.1 = value,
        None => map.push((wanted, value)),
    }
}

/// `unset( $map[ $key ] )`, and what it held.
fn take<T>(map: &mut Vec<(Key, T)>, wanted: &Key) -> Option<T> {
    place(map, wanted).map(|at| map.remove(at).1)
}

/// A key as `stripos()` reads it.
fn key_text(known: &Key) -> Vec<u8> {
    match known {
        Key::Int(number) => number.to_string().into_bytes(),
        Key::String(text) => text.clone(),
    }
}

/// `false !== stripos( $a, $b ) || false !== stripos( $b, $a )`.
fn either_contains(a: &[u8], b: &[u8]) -> bool {
    let within = |haystack: &[u8], needle: &[u8]| {
        let (haystack, needle) = (haystack.to_ascii_lowercase(), needle.to_ascii_lowercase());
        needle.is_empty() || haystack.windows(needle.len()).any(|part| part == needle)
    };
    within(a, b) || within(b, a)
}

fn orphaned(sidebar: &Key) -> bool {
    matches!(sidebar, Key::String(name) if name.starts_with(b"orphaned_widgets"))
}

/// `wp_map_sidebars_widgets( $existing )` for a theme that registered the
/// sidebars `registered`, with `previous` the `sidebars_widgets` theme mod's
/// data from when the theme was last active.
fn map_sidebars_widgets(
    mut existing: Sidebars,
    registered: &[Key],
    previous: Option<&Value>,
    allowed: &[Vec<u8>],
) -> Sidebars {
    let inactive = key("wp_inactive_widgets");
    if existing.is_empty() {
        return vec![(inactive, Widgets::new())];
    }
    let mut moved = Widgets::new();
    existing.retain(|(sidebar, widgets)| {
        let gone = *sidebar == inactive || orphaned(sidebar);
        if gone {
            moved = merged(&[&moved, widgets]);
        }
        !gone
    });
    let mut new: Sidebars = vec![(inactive, moved)];
    // If old and new theme have just one sidebar, map it and we're done.
    if let ([(_, widgets)], [only]) = (existing.as_slice(), registered) {
        set(&mut new, only.clone(), widgets.clone());
        return new;
    }
    // Map locations with the same slug.
    for sidebar in registered {
        match take(&mut existing, sidebar) {
            Some(widgets) => set(&mut new, sidebar.clone(), widgets),
            None => {
                if place(&new, sidebar).is_none() {
                    new.push((sidebar.clone(), Widgets::new()));
                }
            }
        }
    }
    if !existing.is_empty() {
        map_by_groups(&mut existing, &mut new, registered);
    }
    // Move any left over widgets to inactive sidebar.
    for (_, widgets) in &existing {
        if let Some((_, first)) = new.first_mut().filter(|_| !widgets.is_empty()) {
            *first = merged(&[first, widgets]);
        }
    }
    if let Some(Value::Array(previous)) = previous {
        restore(&mut new, previous, allowed);
    }
    new
}

/// `wp_map_sidebars_widgets()`' guesses: sidebars whose ids share a phrase
/// of one group. As PHP's loops share `$slug`, the inner loop's last slug is
/// the one the next new sidebar is matched with.
fn map_by_groups(existing: &mut Sidebars, new: &mut Sidebars, registered: &[Key]) {
    const GROUPS: [&[&str]; 4] = [
        &["sidebar", "primary", "main", "right"],
        &["second", "left"],
        &["sidebar-2", "footer", "bottom"],
        &["header", "top"],
    ];
    for group in GROUPS {
        for &first in group {
            let mut slug = first;
            'new_sidebar: for new_sidebar in registered {
                if !either_contains(&key_text(new_sidebar), slug.as_bytes()) {
                    continue;
                }
                let snapshot: Vec<Key> = existing
                    .iter()
                    .map(|(sidebar, _)| sidebar.clone())
                    .collect();
                for sidebar in &snapshot {
                    for &other in group {
                        slug = other;
                        if !either_contains(&key_text(sidebar), other.as_bytes()) {
                            continue;
                        }
                        let live = existing
                            .iter()
                            .position(|(known, widgets)| known == sidebar && !widgets.is_empty());
                        if let Some(at) = live {
                            let (_, widgets) = existing.remove(at);
                            // Every registered sidebar has its place in `new` by now.
                            for (_, mapped) in
                                new.iter_mut().filter(|(known, _)| known == new_sidebar)
                            {
                                *mapped = merged(&[mapped, &widgets]);
                            }
                            continue 'new_sidebar;
                        }
                    }
                }
            }
        }
    }
}

/// The sidebars the theme had when it was last active, `previous`, brought
/// back over `new` as `wp_map_sidebars_widgets()` restores them.
fn restore(new: &mut Sidebars, previous: &[(Key, Value)], allowed: &[Vec<u8>]) {
    let inactive = key("wp_inactive_widgets");
    // Remove empty sidebars, and those mapped to already.
    let old: Vec<(Key, Value)> = previous
        .iter()
        .filter(|(_, widgets)| !widgets.is_empty())
        .filter(|(sidebar, _)| {
            new.iter()
                .find(|(known, _)| known == sidebar)
                .is_none_or(|(_, widgets)| widgets.is_empty())
        })
        .filter(|(sidebar, _)| !orphaned(sidebar))
        .cloned()
        .collect();
    let mut old: Sidebars = remove_unregistered(old, allowed)
        .into_iter()
        .map(|(id, value)| (id, value.as_array().unwrap_or_default().to_vec()))
        .collect();
    let snapshot = old.clone();
    for (old_sidebar, old_widgets) in &snapshot {
        let seen = new.clone();
        for (new_sidebar, new_widgets) in &seen {
            for (at, widget) in old_widgets {
                let Some((active, _)) = new_widgets.iter().find(|(_, listed)| listed == widget)
                else {
                    continue;
                };
                // The inactive widgets lead `new`, and `old` keeps each of its sidebars.
                if *new_sidebar == inactive {
                    for (_, first) in new.iter_mut().take(1) {
                        first.retain(|(known, _)| known != active);
                    }
                } else {
                    for (_, listed) in old.iter_mut().filter(|(known, _)| known == old_sidebar) {
                        listed.retain(|(known, _)| known != at);
                    }
                }
            }
        }
    }
    // `array_merge()`: what the theme had replaces, the rest follows.
    for (sidebar, widgets) in old {
        match sidebar {
            Key::String(_) => set(new, sidebar, widgets),
            Key::Int(_) => {
                let next = new
                    .iter()
                    .filter(|(known, _)| matches!(known, Key::Int(_)))
                    .count();
                new.push((Key::Int(i64::try_from(next).unwrap_or_default()), widgets));
            }
        }
    }
}

/// `wp_set_sidebars_widgets()`: the option, versioned where it is not.
pub async fn set_sidebars_widgets(
    write: &mut Write<'_>,
    mut sidebars: Vec<(Key, Value)>,
) -> Result<(), Error> {
    if entry(&sidebars, "array_version").is_none() {
        sidebars.push((key("array_version"), Value::Int(3)));
    }
    update_option(write, "sidebars_widgets", &Value::Array(sidebars), None).await?;
    Ok(())
}

/// `retrieve_widgets()` over `sidebars`, `$sidebars_widgets`, for the active
/// theme `stylesheet` (named `name`) with the sidebars `registered`: what it
/// leaves in `$sidebars_widgets`, stored unless the sidebars are unchanged.
pub(crate) async fn retrieve_widgets(
    write: &mut Write<'_>,
    (stylesheet, name): (&str, &str),
    registered: &[Key],
    sidebars: Vec<(Key, Value)>,
    admin: bool,
) -> Result<Vec<(Key, Value)>, Error> {
    let allowed = registered_widgets(write).await?;
    let allowed: Vec<Vec<u8>> = allowed.into_iter().map(|widget| widget.id).collect();
    let mods = theme_mods_lookup(write, stylesheet, name, admin)
        .await?
        .unwrap_or_default();
    let previous = entry(&mods, "sidebars_widgets").unwrap_or(&Value::Bool(false));
    let sidebars = remove_unregistered(sidebars, &allowed);
    if !matches!(previous, Value::Array(_)) {
        let same = sidebars.len() == registered.len()
            && sidebars
                .iter()
                .all(|(sidebar, _)| registered.contains(sidebar));
        // Unchanged sidebars are kept as they are, and not saved.
        if sidebars.is_empty() || same {
            return Ok(sidebars);
        }
    }
    let mut previous = previous.get_str("data").cloned();
    let sidebars = mapped_lists(sidebars, registered, &mut previous);
    let mapped = map_sidebars_widgets(sidebars, registered, previous.as_ref(), &allowed);
    let shown: Vec<Vec<u8>> = mapped
        .iter()
        .flat_map(|(_, widgets)| widgets.iter().map(|(_, widget)| widget.to_php_string()))
        .collect();
    // Lost multi widget instances: only the active and default ones are kept.
    let lost: Widgets = allowed
        .iter()
        .filter(|id| !shown.contains(id))
        .filter(|id| !is_template(id))
        .map(|id| Value::String(id.clone()))
        .zip(0..)
        .map(|(id, at)| (Key::Int(at), id))
        .collect();
    let sidebars = mapped.into_iter().map(|(sidebar, widgets)| {
        let widgets = if sidebar == key("wp_inactive_widgets") {
            merged(&[&lost, &widgets])
        } else {
            widgets
        };
        (sidebar, Value::Array(widgets))
    });
    let sidebars: Vec<(Key, Value)> = sidebars.collect();
    set_sidebars_widgets(write, sidebars.clone()).await?;
    Ok(sidebars)
}

/// Whether a widget's ID ends in a number below 2, the template of a widget
/// that has no instance.
fn is_template(id: &[u8]) -> bool {
    let id = String::from_utf8_lossy(id);
    let Some((head, number)) = id.rsplit_once('-') else {
        return false;
    };
    let digits = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
    digits && !head.is_empty() && number.parse::<u64>().is_ok_and(|number| number < 2)
}

/// `_wp_menus_changed()` for the active `theme`, its stylesheet and name,
/// which registered the menu locations `registered`.
async fn menus_changed(
    write: &mut Write<'_>,
    theme: (&str, &str),
    registered: &[Key],
) -> Result<(), Error> {
    let old = match get_option(write, "theme_switch_menu_locations").await? {
        Value::Array(old) => old,
        old if old.is_empty() => Vec::new(),
        _ => return Err(Error::Unported("menu locations that are not an array")),
    };
    let new = nav_menu_locations(write, theme).await?;
    let mapped = map_nav_menu_locations(new, old, registered);
    set_nav_menu_locations(write, theme, mapped).await?;
    delete_option(write, "theme_switch_menu_locations").await?;
    Ok(())
}

/// `wp_map_nav_menu_locations( $new, $old )` for a theme that registered
/// the locations `registered`. As PHP's loops share `$slug`, the inner
/// loop's last slug is the one the next location is matched with.
fn map_nav_menu_locations(
    new: Vec<(Key, Value)>,
    mut old: Vec<(Key, Value)>,
    registered: &[Key],
) -> Vec<(Key, Value)> {
    const GROUPS: [&[&str]; 3] = [
        &["primary", "menu-1", "main", "header", "navigation", "top"],
        &["secondary", "menu-2", "footer", "subsidiary", "bottom"],
        &["social"],
    ];
    let mut new: Vec<(Key, Value)> = new
        .into_iter()
        .filter(|(location, _)| registered.contains(location))
        .collect();
    if old.is_empty() {
        return new;
    }
    if let ([(_, menu)], [only]) = (old.as_slice(), registered) {
        set(&mut new, only.clone(), menu.clone());
        return new;
    }
    for location in registered {
        if let Some(menu) = take(&mut old, location) {
            set(&mut new, location.clone(), menu);
        }
    }
    if old.is_empty() {
        return new;
    }
    // A numeric location matches no slug.
    let matches = |location: &Key, slug: &str| matches!(location, Key::String(text) if either_contains(text, slug.as_bytes()));
    for group in GROUPS {
        for &first in group {
            let mut slug = first;
            'location: for new_location in registered {
                if !matches(new_location, slug) {
                    continue;
                }
                let snapshot: Vec<Key> = old.iter().map(|(location, _)| location.clone()).collect();
                for location in &snapshot {
                    for &other in group {
                        slug = other;
                        if !matches(location, other) {
                            continue;
                        }
                        let live = old
                            .iter()
                            .position(|(known, menu)| known == location && !menu.is_empty());
                        let Some(at) = live else {
                            continue;
                        };
                        let (_, menu) = old.remove(at);
                        set(&mut new, new_location.clone(), menu);
                        continue 'location;
                    }
                }
            }
        }
    }
    new
}

/// What `check_theme_switched()` does on the next load once a theme was
/// switched to the active theme `stylesheet` (named `name`), which
/// registered `registered`: `after_switch_theme`'s menus and widgets
/// carried over, around the extensions' callbacks on the action, handed the
/// old theme, whose name is `old_name` when the site has that theme. False
/// when no theme was switched; otherwise the caller flushes the rewrite
/// rules, then calls [`theme_switch_done`].
pub async fn after_switch_theme(
    write: &mut Write<'_>,
    stylesheet: &str,
    name: &str,
    registered: Registered<'_>,
    old_name: Option<&str>,
) -> Result<bool, Error> {
    let old = get_option(write, "theme_switched").await?;
    if old.is_empty() {
        return Ok(false);
    }
    let hook = "after_switch_theme";
    let args = || {
        let old = text(&old.to_php_string());
        let name = old_name.unwrap_or(&old);
        vec![text_value(name), theme_value(&old, name)]
    };
    // Core's `_wp_menus_changed()` and `_wp_sidebars_changed()` run at 10.
    if hooks::has_action(hook) {
        do_action_between(write, hook, args(), (i32::MIN, 9));
    } else {
        hooks::count_unattached(hook, Vec::new);
    }
    let keys = |ids: &[String]| -> Vec<Key> {
        ids.iter()
            .map(|id| Key::from_php_string(id.as_bytes().to_vec()))
            .collect()
    };
    // The Customizer carried menus and widgets over up front.
    if get_option(write, "theme_switched_via_customizer")
        .await?
        .is_empty()
    {
        menus_changed(write, (stylesheet, name), &keys(registered.menus)).await?;
        let mut ids = keys(registered.sidebars);
        if registered.block_theme {
            let own = ids.into_iter().map(|id| (id, Value::Null)).collect();
            let all = with_classic_sidebars(write, (stylesheet, name), own).await?;
            ids = all.into_iter().map(|(id, _)| id).collect();
        }
        let sidebars = sidebars_widgets(write).await?;
        retrieve_widgets(write, (stylesheet, name), &ids, sidebars, false).await?;
    } else {
        update_option(
            write,
            "theme_switched_via_customizer",
            &Value::Bool(false),
            None,
        )
        .await?;
    }
    if hooks::has_action(hook) {
        do_action_between(write, hook, args(), (10, i32::MAX));
    }
    Ok(true)
}

/// `update_option( 'theme_switched', false )`, the last of
/// `check_theme_switched()`.
pub async fn theme_switch_done(write: &mut Write<'_>) -> Result<(), Error> {
    update_option(write, "theme_switched", &Value::Bool(false), None).await?;
    Ok(())
}

#[cfg(test)]
mod tests;
