// SPDX-License-Identifier: AGPL-3.0-or-later

//! What a previewed page printed of the menus and widgets, and what its
//! frame is told of them: `export_preview_data()` of
//! `WP_Customize_Nav_Menus` and `WP_Customize_Widgets`.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use hyscribe_admin::widgets::registered;
use hyscribe_db::DbError;
use hyscribe_phpser::{Key, Value, json_encode_localized};
use hyscribe_render::site::Previewing;
use tokio::runtime::Handle;

use super::{Overlay, Told, js_value, name, object, put, text};
use crate::admin::Admin;
use crate::admin::customize::menus::listed;
use crate::customize::chain::{Lookup, Setting};
use crate::customize::menus::{Menus, find};
use crate::login::LoginReads;
use crate::viewer::Viewer;
use crate::{Site, now};

/// A sidebar, the one widget to print of it and the number its context
/// gives that printing.
type Only = (Vec<u8>, Vec<u8>, Option<i64>);

#[derive(Debug, Default)]
struct Printed {
    /// The arguments of each menu, by their hash.
    menus: Vec<(Key, Value)>,
    sidebars: Vec<Vec<u8>>,
    widgets: Vec<Vec<u8>>,
    /// How often each sidebar was printed.
    counts: HashMap<Vec<u8>, i64>,
    only: Option<Only>,
}

/// What the page printed so far.
#[derive(Debug)]
pub(crate) struct Page {
    /// Whether partials are asked for in place of the page.
    partials: bool,
    printed: Mutex<Printed>,
}

impl Page {
    pub(super) fn new(partials: bool) -> Page {
        Page {
            partials,
            printed: Mutex::default(),
        }
    }

    fn printed(&self) -> MutexGuard<'_, Printed> {
        self.printed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `preview_nav_menu_instance_args`.
    pub(super) fn menus(&self) -> Value {
        Value::Array(self.printed().menus.clone())
    }

    /// Prints one widget of a sidebar alone, until told otherwise.
    pub(super) fn refresh(&self, only: Option<Only>) {
        self.printed().only = only;
    }
}

fn add(ids: &mut Vec<Vec<u8>>, id: &[u8]) {
    if !ids.iter().any(|known| known == id) {
        ids.push(id.to_vec());
    }
}

impl Previewing for Page {
    fn menu(&self, hmac: &str, args: &Value) {
        let key = Key::from_php_string(hmac.as_bytes().to_vec());
        let menus = &mut self.printed().menus;
        if !menus.iter().any(|(known, _)| *known == key) {
            menus.push((key, args.clone()));
        }
    }

    fn sidebar(&self, index: &[u8]) {
        add(&mut self.printed().sidebars, index);
    }

    fn widget(&self, id: &[u8]) {
        add(&mut self.printed().widgets, id);
    }

    fn begins(&self, index: &[u8]) -> (i64, bool) {
        let mut printed = self.printed();
        let count = printed.counts.entry(index.to_vec()).or_default();
        *count += 1;
        let count = *count;
        let number = printed.only.as_ref().and_then(|(_, _, number)| *number);
        (number.unwrap_or(count), !self.partials)
    }

    fn only(&self, index: &[u8]) -> Option<Vec<u8>> {
        let printed = self.printed();
        let only = printed.only.as_ref();
        only.filter(|(sidebar, ..)| sidebar == index)
            .map(|(_, widget, _)| widget.clone())
    }
}

/// `wp_print_inline_script_tag()` of the data `value` for the frame.
fn script((variable, class): (&str, &str), value: &Value) -> String {
    let json = json_encode_localized(value).unwrap_or_default();
    let json = String::from_utf8_lossy(&json);
    format!(
        "<script>\nvar {variable} = {json};\n//# sourceURL={class}%3A%3Aexport_preview_data\n</script>\n"
    )
}

/// The menus printed, with the arguments each is refreshed by.
pub(super) fn menus_script(overlay: &Overlay) -> String {
    let menus = overlay.page().map_or(Value::Null, Page::menus);
    let exports = object(vec![("navMenuInstanceArgs", menus)]);
    let names = (
        "_wpCustomizePreviewNavMenusExports",
        "WP_Customize_Nav_Menus",
    );
    script(names, &exports)
}

/// Adds the Menus and Widgets panels, their sections, controls and settings
/// to what the frame is told, and answers the script of the widgets printed.
pub(super) fn panels(site: &Site, viewer: &Viewer, told: &mut Told) -> Result<String, DbError> {
    let mut reads = LoginReads::new(site, Handle::current(), now());
    reads.act_as(viewer.seen.user, viewer.token.clone());
    let user = reads.reads.wait(site.db.user(viewer.seen.user));
    let admin = Admin::reading(&reads, site, user.unwrap_or_default());
    let changed = told.values.iter();
    let changed = changed.filter_map(|(id, _)| match find(id, None)? {
        Lookup::Known(Setting::Menus(Menus::Menu(number))) => Some((id.clone(), number, true)),
        Lookup::Known(Setting::Menus(Menus::Item(number))) => Some((id.clone(), number, false)),
        _ => None,
    });
    let changed: Vec<_> = changed.collect();
    let menus = listed(&admin, &changed);
    name(&mut told.panels, "nav_menus", menus.active);
    for id in &menus.sections {
        name(&mut told.sections, id, true);
    }
    for id in &menus.controls {
        name(&mut told.controls, id, true);
    }
    for (id, value) in menus.values {
        put(&mut told.values, (id, js_value(value)));
    }
    let script = widgets_script(site, &admin, told);
    drop(admin);
    reads.reads.finish().map(|()| script)
}

/// `_wpWidgetCustomizerPreviewSettings`, nothing for a theme without widgets.
fn widgets_script(site: &Site, admin: &Admin, told: &mut Told) -> String {
    let page = site.overlay.get().and_then(Overlay::page);
    eprintln!(
        "DBG page {} supports {} reg {}",
        page.is_some(),
        hyscribe_admin::widgets::WidgetsSite::supports(admin, "widgets"),
        registered(admin).is_some()
    );
    let (Some(page), Some(widgets)) = (page, registered(admin)) else {
        return String::new();
    };
    let (sidebars, shown) = {
        let printed = page.printed();
        (printed.sidebars.clone(), printed.widgets.clone())
    };
    name(&mut told.panels, "widgets", true);
    for (sidebar, placed) in &widgets.placed {
        let active = sidebars.iter().any(|id| id == sidebar.as_bytes());
        name(
            &mut told.sections,
            &format!("sidebar-widgets-{sidebar}"),
            active,
        );
        name(
            &mut told.controls,
            &format!("sidebars_widgets[{sidebar}]"),
            true,
        );
        for (id, setting) in placed {
            name(&mut told.controls, setting, shown.contains(id));
        }
    }
    let rendered = |ids: Vec<Vec<u8>>| {
        let ids = ids.into_iter();
        let ids = ids.map(|id| (Key::from_php_string(id), Value::Bool(true)));
        Value::Array(ids.collect())
    };
    let l10n = [("widgetTooltip", text("Shift-click to edit this widget."))];
    let settings = object(vec![
        ("renderedSidebars", rendered(sidebars)),
        ("renderedWidgets", rendered(shown)),
        ("registeredSidebars", widgets.sidebars),
        ("registeredWidgets", widgets.widgets),
        ("l10n", object(l10n.into())),
        ("selectiveRefreshableWidgets", widgets.refreshed),
    ]);
    let names = ("_wpWidgetCustomizerPreviewSettings", "WP_Customize_Widgets");
    script(names, &settings)
}
