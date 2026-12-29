// SPDX-License-Identifier: AGPL-3.0-or-later

//! A changeset's values as the Customizer previews them: the manager adds a
//! filter for each setting it holds a value of, so what the page reads of the
//! site (an option, a theme mod, the Additional CSS post) is that value.

use std::collections::{HashMap, HashSet};

use hyscribe_admin::nav_menus::customize::Customized;
use hyscribe_ext::CustomizeKind;
use hyscribe_phpser::Value;
use hyscribe_write::posts::changeset::replaced;

use super::env::{self, Env, Fetched, Store};
use super::menus::Changes;
use crate::customize::menus::Menus;
use crate::customize::settings::{Attachment, Reads, split_id};
use crate::extensions::customize::Entry;

/// The values a changeset previews, by where they are read.
#[derive(Default)]
pub(super) struct Preview {
    pub(super) options: HashMap<String, Value>,
    pub(super) mods: HashMap<String, Value>,
    /// The values of settings kept inside an option or a mod, by the name of
    /// the one, in the changeset's order.
    pub(super) nested: Vec<(Store, String, Vec<String>, Value)>,
    pub(super) css: Option<Vec<u8>>,
    /// The ids of the settings the changeset holds a value of.
    pub(super) dirty: HashSet<String>,
    pub(super) widgets: Posted,
    pub(super) menus: Changes,
}

/// The Widgets panel's settings a changeset holds, in its order, each with
/// its value where that is valid.
pub(super) type Posted = Vec<(String, Option<Value>)>;

impl Preview {
    /// What a changeset's `values` preview, none where a setting it holds is not ported.
    pub(super) fn of(env: &dyn Env, values: &[(String, Value)]) -> Option<Preview> {
        let mut preview = Preview::default();
        preview.menus.values = values.to_vec();
        for (id, saved) in values {
            match env.posted(id, saved) {
                env::Posted::Missing => {}
                env::Posted::Unported => return None,
                env::Posted::Known { store, name, value } => {
                    preview.dirty.insert(id.clone());
                    if store == Store::Widget {
                        preview.widgets.push((name, value));
                        continue;
                    }
                    let settings = &mut preview.menus.settings;
                    match store {
                        Store::Menus(Menus::Menu(id)) => settings.push((name.clone(), id, true)),
                        Store::Menus(Menus::Item(id)) => settings.push((name.clone(), id, false)),
                        _ => {}
                    }
                    let Some(value) = value else {
                        continue;
                    };
                    let (base, keys) = split_id(&name);
                    match store {
                        Store::Option | Store::Mod if !keys.is_empty() => {
                            preview.nested.push((store, base, keys, value));
                            None
                        }
                        Store::Option => preview.options.insert(name, value),
                        Store::Mod => preview.mods.insert(name, value),
                        Store::Menus(menus) => {
                            preview.menus.lay((menus, &name), &value);
                            match menus {
                                Menus::Created => preview.options.insert(name, value),
                                _ => None,
                            }
                        }
                        Store::CustomCss | Store::Widget => {
                            preview.css = Some(value.to_php_string());
                            None
                        }
                    };
                }
            }
        }
        Some(preview)
    }

    /// `held`, what the site or the changeset has for `name`, with the values
    /// of the settings kept inside it.
    fn within(&self, store: Store, name: &str, held: Option<Value>) -> Option<Value> {
        let named =
            |entry: &&(Store, String, Vec<String>, Value)| entry.0 == store && entry.1 == name;
        let inside = self.nested.iter().filter(named);
        inside.fold(held, |held, (_, _, keys, value)| {
            Some(replaced(held.unwrap_or_default(), keys, value.clone()))
        })
    }
}

/// The site with a changeset's values in place of the stored ones.
pub(super) struct Previewed<'a> {
    pub(super) inner: &'a dyn Env,
    pub(super) preview: Preview,
}

impl Reads for Previewed<'_> {
    fn classic_theme(&self) -> bool {
        self.inner.classic_theme()
    }

    fn option(&self, name: &str) -> Value {
        let held = match self.preview.options.get(name) {
            Some(value) => value.clone(),
            None => self.inner.option(name),
        };
        let held = self.preview.within(Store::Option, name, Some(held));
        held.unwrap_or_default()
    }

    fn supports(&self, args: &[&str]) -> bool {
        self.inner.supports(args)
    }

    fn support(&self, feature: &str, key: &str) -> Value {
        self.inner.support(feature, key)
    }

    fn directory_uris(&self) -> (String, String) {
        self.inner.directory_uris()
    }

    fn attachment(&self, id: u64) -> Option<Attachment> {
        self.inner.attachment(id)
    }
}

impl Env for Previewed<'_> {
    fn can(&self, capability: &str) -> bool {
        self.inner.can(capability)
    }

    fn owns_option(&self, entry: &Entry) -> bool {
        self.inner.owns_option(entry)
    }

    fn stylesheet(&self) -> String {
        self.inner.stylesheet()
    }

    fn theme_name(&self) -> String {
        self.inner.theme_name()
    }

    fn nonce(&self, action: &str) -> String {
        self.inner.nonce(action)
    }

    fn theme_mod(&self, name: &str) -> Option<Value> {
        let held = match self.preview.mods.get(name) {
            Some(value) => Some(value.clone()),
            None => self.inner.theme_mod(name),
        };
        self.preview.within(Store::Mod, name, held)
    }

    fn dropdown_pages(&self, name: &str, selected: &str) -> String {
        self.inner.dropdown_pages(name, selected)
    }

    fn has_pages(&self) -> bool {
        self.inner.has_pages()
    }

    fn syntax_highlighting(&self) -> bool {
        self.inner.syntax_highlighting()
    }

    fn profile_url(&self) -> String {
        self.inner.profile_url()
    }

    fn admin_url(&self, path: &str) -> String {
        self.inner.admin_url(path)
    }

    fn home_url(&self) -> String {
        self.inner.home_url()
    }

    fn login_url(&self) -> String {
        self.inner.login_url()
    }

    fn uploaded_headers(&self) -> Vec<(u64, Value)> {
        self.inner.uploaded_headers()
    }

    fn registered(&self, kind: CustomizeKind) -> Vec<Entry> {
        self.inner.registered(kind)
    }

    fn changed(&self, kind: CustomizeKind) -> Vec<Entry> {
        self.inner.changed(kind)
    }

    fn call(&self, entry: &Entry, role: &str, args: &[Value]) -> Option<Value> {
        self.inner.call(entry, role, args)
    }

    fn support_args(&self, feature: &str) -> Value {
        self.inner.support_args(feature)
    }

    fn site_url(&self) -> String {
        self.inner.site_url()
    }

    fn custom_css(&self, stylesheet: &str) -> Option<Vec<u8>> {
        match &self.preview.css {
            Some(css) => Some(css.clone()),
            None => self.inner.custom_css(stylesheet),
        }
    }

    fn js_value(&self, entry: &Entry, value: Value) -> Value {
        self.inner.js_value(entry, value)
    }

    fn posted(&self, id: &str, value: &Value) -> env::Posted {
        self.inner.posted(id, value)
    }

    fn dirty(&self, id: &str) -> bool {
        self.preview.dirty.contains(id)
    }

    fn widgets(
        &self,
        posted: &[(String, Option<Value>)],
        shown: (&str, bool),
    ) -> Option<hyscribe_admin::widgets::Customized> {
        self.inner.widgets(posted, shown)
    }

    fn menus(&self, options: &HashMap<String, Value>, changes: &Changes) -> Customized {
        self.inner.menus(options, changes)
    }

    fn attachment_js(&self, value: &Value) -> Fetched {
        self.inner.attachment_js(value)
    }

    fn attachment_id(&self, url: &str) -> u64 {
        self.inner.attachment_id(url)
    }
}
