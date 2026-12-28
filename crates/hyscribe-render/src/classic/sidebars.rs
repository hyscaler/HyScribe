// SPDX-License-Identifier: AGPL-3.0-or-later

//! The widget areas a classic theme registers, `is_active_sidebar()` and
//! `dynamic_sidebar()` over the stored `sidebars_widgets`. The hooks whose
//! arguments are arrays (`register_sidebar_defaults`, `register_sidebar`,
//! `dynamic_sidebar_params`, `dynamic_sidebar`, `widget_display_callback`)
//! cross to no extension yet.

use hyscribe_kses::{esc_attr, esc_html};
use hyscribe_model::Post;
use hyscribe_model::hooks::{apply_filters, do_action};
use hyscribe_phpser::{Key, Value, json_encode};

use super::{Classic, Scope, Unserved};
use crate::formatting::{after_tag_name, sanitize_title, sprintf, within};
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

    /// The markup its widgets are wrapped in.
    pub(crate) fn wrappers(&self) -> Args {
        Args {
            before_widget: self.before_widget.clone(),
            after_widget: self.after_widget.clone(),
            before_title: self.before_title.clone(),
            after_title: self.after_title.clone(),
        }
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
    if let Some(id) = site.previewing().and_then(|page| page.only(index)) {
        return Some(Value::Array(vec![(Key::Int(0), Value::String(id))]));
    }
    let key = Key::from_php_string(index.to_vec());
    let all = sidebars_widgets(site);
    all.into_iter()
        .find(|(name, _)| *name == key)
        .map(|(_, ids)| ids)
}

/// `is_active_sidebar( $index )`.
pub(super) fn is_active_sidebar((site, sidebars): (&dyn Site, &[Sidebar]), index: &Value) -> bool {
    let index = index_of(index);
    tally(site, sidebars, &index);
    let active = stored(site, &index).is_some_and(|ids| !ids.is_empty());
    apply_filters("is_active_sidebar", active, &[&index])
}

/// Tells a preview of the sidebar `index`, where it is registered.
fn tally(site: &dyn Site, sidebars: &[Sidebar], index: &[u8]) {
    let known = sidebars.iter().any(|sidebar| sidebar.id == index);
    if let Some(page) = site.previewing().filter(|_| known) {
        page.sidebar(index);
    }
}

/// What the preview refreshes the widgets of one printing of a sidebar by:
/// `selective_refresh_init()` of `WP_Customize_Widgets`.
struct Refreshed<'a> {
    index: &'a [u8],
    /// `sidebar_instance_number`.
    number: i64,
    comments: bool,
}

impl<'a> Refreshed<'a> {
    fn new(scope: &Scope<'_>, index: &'a [u8]) -> Option<Refreshed<'a>> {
        let supported = (scope.supports)("customize-selective-refresh-widgets");
        let page = scope.site.previewing().filter(|_| supported)?;
        let (number, comments) = page.begins(index);
        Some(Refreshed {
            index,
            number,
            comments,
        })
    }

    /// The comment at one `end` of the sidebar.
    fn comment(&self, end: &str) -> String {
        if !self.comments {
            return String::new();
        }
        let (index, number) = (esc_html(self.index), self.number);
        format!("\n<!--dynamic_sidebar_{end}:{index}:{number}-->\n")
    }

    /// `filter_dynamic_sidebar_params()`: the format `before` with the
    /// attributes the widget `id` is found by.
    fn before(&self, before: &[u8], id: &[u8]) -> Option<Vec<u8>> {
        let text = |bytes: &[u8]| Value::String(bytes.to_vec());
        let context = [
            ("sidebar_id", text(self.index)),
            ("sidebar_instance_number", Value::Int(self.number)),
        ];
        let context = context.map(|(name, value)| (Key::String(name.into()), value));
        let context = json_encode(&Value::Array(context.into())).unwrap_or_default();
        let attributes = format!(
            "  data-customize-partial-id=\"{}\" data-customize-partial-type=\"widget\" data-customize-partial-placement-context=\"{}\" data-customize-widget-id=\"{}\"",
            esc_attr(&[b"widget[", id, b"]"].concat()),
            esc_attr(&context),
            esc_attr(id)
        );
        after_tag_name(before, &attributes.replace('%', "%%"))
    }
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
            do_action("dynamic_sidebar_before", &[&index, &false]);
            let refreshed = Refreshed::new(scope, &index);
            do_action("dynamic_sidebar_after", &[&index, &false]);
            tally(scope.site, scope.sidebars, &index);
            apply_filters("dynamic_sidebar_has_widgets", false, &[&index]);
            let ends = refreshed
                .map(|refreshed| refreshed.comment("before") + &refreshed.comment("after"));
            return Ok(ends.unwrap_or_default().into_bytes());
        };
        let before = sprintf(&sidebar.before_sidebar, &[&sidebar.id, &sidebar.class]);
        let mut out = before.ok_or(Unserved)?;
        do_action("dynamic_sidebar_before", &[&index, &true]);
        let refreshed = Refreshed::new(scope, &index);
        if let Some(refreshed) = &refreshed {
            out.extend(refreshed.comment("before").into_bytes());
        }
        let mut args = sidebar.wrappers();
        let post = self
            .post(scope.request)
            .cloned()
            .unwrap_or_else(Post::default);
        let mut renderer = self.renderer(scope, &post);
        let mut did_one = false;
        for (_, id) in ids {
            let id = id.to_php_string();
            let marked = refreshed.as_ref();
            let marked = marked.and_then(|page| page.before(&sidebar.before_widget, &id));
            if let Some(marked) = marked {
                args.before_widget = marked;
            }
            match renderer.sidebar_widget(&id, &args) {
                Placed::Unregistered => {}
                Placed::Shown(widget) => {
                    if let Some(page) = scope.site.previewing() {
                        page.widget(&id);
                    }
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
        if let Some(refreshed) = &refreshed {
            out.extend(refreshed.comment("after").into_bytes());
        }
        tally(scope.site, scope.sidebars, &index);
        apply_filters("dynamic_sidebar_has_widgets", did_one, &[&index]);
        Ok(out)
    }
}
