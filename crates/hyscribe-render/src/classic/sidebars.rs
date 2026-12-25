// SPDX-License-Identifier: AGPL-3.0-or-later

//! The widget areas a classic theme registers, `is_active_sidebar()` and
//! `dynamic_sidebar()` over the stored `sidebars_widgets`. The hooks whose
//! arguments are arrays (`register_sidebar_defaults`, `register_sidebar`,
//! `dynamic_sidebar_params`, `dynamic_sidebar`, `widget_display_callback`)
//! cross to no extension yet.

use hyscribe_model::Post;
use hyscribe_model::hooks::{apply_filters, do_action};
use hyscribe_phpser::{Key, Value};

use super::{Classic, Scope, Unserved};
use crate::formatting::{sanitize_title, sprintf, within};
use crate::site::Site;
use crate::widgets::{Args, Placed, sidebars_widgets};

/// A sidebar `register_sidebar()` registered, its arguments as
/// `wp_parse_args()` leaves them over the defaults.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sidebar {
    /// `id`.
    pub id: Vec<u8>,
    /// `name`.
    pub name: Vec<u8>,
    /// `class`.
    pub class: Vec<u8>,
    /// `before_widget`, a `sprintf()` format of the widget's ID and class.
    pub before_widget: Vec<u8>,
    /// `after_widget`.
    pub after_widget: Vec<u8>,
    /// `before_title`.
    pub before_title: Vec<u8>,
    /// `after_title`.
    pub after_title: Vec<u8>,
    /// `before_sidebar`, a `sprintf()` format of the sidebar's ID and class.
    pub before_sidebar: Vec<u8>,
    /// `after_sidebar`.
    pub after_sidebar: Vec<u8>,
    /// Its arguments as `$wp_registered_sidebars` keeps them: the defaults
    /// in their order, each replaced by the one given, then the others
    /// given, as `array_merge()` leaves them.
    pub args: Vec<(Key, Value)>,
}

impl Sidebar {
    /// `register_sidebar( $args )` as the sidebar `number` registered,
    /// counted from 1; `None` for arguments that are not an array.
    pub fn registered(args: &Value, number: usize) -> Option<Sidebar> {
        let given = args.as_array()?;
        let text = |value: &str| Value::String(value.as_bytes().to_vec());
        let defaults = [
            ("name", text(&format!("Sidebar {number}"))),
            ("id", text(&format!("sidebar-{number}"))),
            ("description", text("")),
            ("class", text("")),
            (
                "before_widget",
                text("<li id=\"%1$s\" class=\"widget %2$s\">"),
            ),
            ("after_widget", text("</li>\n")),
            ("before_title", text("<h2 class=\"widgettitle\">")),
            ("after_title", text("</h2>\n")),
            ("before_sidebar", text("")),
            ("after_sidebar", text("")),
            ("show_in_rest", Value::Bool(false)),
        ];
        let mut merged: Vec<(Key, Value)> = defaults
            .into_iter()
            .map(|(name, value)| (Key::String(name.as_bytes().to_vec()), value))
            .collect();
        let mut next = 0;
        for (key, value) in given {
            match key {
                Key::Int(_) => {
                    merged.push((Key::Int(next), value.clone()));
                    next += 1;
                }
                Key::String(_) => match merged.iter_mut().find(|(known, _)| known == key) {
                    Some((_, old)) => *old = value.clone(),
                    None => merged.push((key.clone(), value.clone())),
                },
            }
        }
        let arg = |name: &str| {
            let key = Key::String(name.as_bytes().to_vec());
            let found = merged.iter().find(|(known, _)| *known == key);
            found
                .map(|(_, value)| value.to_php_string())
                .unwrap_or_default()
        };
        Some(Sidebar {
            id: arg("id"),
            name: arg("name"),
            class: arg("class"),
            before_widget: arg("before_widget"),
            after_widget: arg("after_widget"),
            before_title: arg("before_title"),
            after_title: arg("after_title"),
            before_sidebar: arg("before_sidebar"),
            after_sidebar: arg("after_sidebar"),
            args: merged,
        })
    }
}

/// A sidebar's index as the sidebar tags take it: `sidebar-<n>` for an
/// integer, else the sanitized title.
fn index_of(index: &Value) -> Vec<u8> {
    match index {
        Value::Int(n) => format!("sidebar-{n}").into_bytes(),
        _ => sanitize_title(&index.to_php_string()),
    }
}

/// What `sidebars_widgets` stores for the sidebar `index`.
fn stored(site: &dyn Site, index: &[u8]) -> Option<Value> {
    let key = Key::from_php_string(index.to_vec());
    let all = sidebars_widgets(site);
    all.into_iter()
        .find(|(name, _)| *name == key)
        .map(|(_, ids)| ids)
}

/// `is_active_sidebar( $index )`.
pub(super) fn is_active_sidebar(site: &dyn Site, index: &Value) -> bool {
    let index = index_of(index);
    let active = stored(site, &index).is_some_and(|ids| !ids.is_empty());
    apply_filters("is_active_sidebar", active, &[&index])
}

impl Classic {
    /// What `dynamic_sidebar( $index )` prints: the registered sidebar's
    /// widgets in its markup, nothing for one without widgets.
    pub(super) fn dynamic_sidebar(
        &mut self,
        scope: &Scope<'_>,
        given: &Value,
    ) -> Result<Vec<u8>, Unserved> {
        let mut index = index_of(given);
        let named = scope
            .sidebars
            .iter()
            .find(|s| sanitize_title(&s.name) == index);
        if let Some(sidebar) = named.filter(|_| !matches!(given, Value::Int(_))) {
            index = sidebar.id.clone();
        }
        let sidebar = scope.sidebars.iter().find(|sidebar| sidebar.id == index);
        let ids = stored(scope.site, &index);
        let ids = ids
            .as_ref()
            .and_then(Value::as_array)
            .filter(|ids| !ids.is_empty());
        let (Some(sidebar), Some(ids)) = (sidebar, ids) else {
            for action in ["dynamic_sidebar_before", "dynamic_sidebar_after"] {
                do_action(action, &[&index, &false]);
            }
            apply_filters("dynamic_sidebar_has_widgets", false, &[&index]);
            return Ok(Vec::new());
        };
        let before = sprintf(&sidebar.before_sidebar, &[&sidebar.id, &sidebar.class]);
        let mut out = before.ok_or(Unserved)?;
        do_action("dynamic_sidebar_before", &[&index, &true]);
        let args = Args {
            before_widget: sidebar.before_widget.clone(),
            after_widget: sidebar.after_widget.clone(),
            before_title: sidebar.before_title.clone(),
            after_title: sidebar.after_title.clone(),
        };
        let post = self
            .post(scope.request)
            .cloned()
            .unwrap_or_else(Post::default);
        let mut renderer = self.renderer(scope, &post);
        let mut did_one = false;
        for (_, id) in ids {
            match renderer.sidebar_widget(&id.to_php_string(), &args) {
                Placed::Unregistered => {}
                Placed::Shown(widget) => {
                    out.extend(widget);
                    did_one = true;
                    if !within(out.len(), 0) {
                        return Err(Unserved);
                    }
                }
                Placed::NotPorted => return Err(Unserved),
            }
        }
        self.kept(&renderer);
        out.extend_from_slice(&sidebar.after_sidebar);
        do_action("dynamic_sidebar_after", &[&index, &true]);
        apply_filters("dynamic_sidebar_has_widgets", did_one, &[&index]);
        Ok(out)
    }
}
