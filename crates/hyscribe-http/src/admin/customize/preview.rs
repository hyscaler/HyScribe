// SPDX-License-Identifier: AGPL-3.0-or-later

//! A changeset's values as the Customizer previews them: the manager adds a
//! filter for each setting it holds a value of, so what the page reads of the
//! site (an option, a theme mod, the Additional CSS post) is that value.

use std::collections::{HashMap, HashSet};

use hyscribe_ext::CustomizeKind;
use hyscribe_phpser::Value;

use super::env::{self, Changeset, Env, Fetched, Store};
use crate::customize::settings::{Attachment, Reads};
use crate::extensions::customize::Entry;

/// The values a changeset previews, by where they are read.
#[derive(Default)]
pub(super) struct Preview {
    pub(super) options: HashMap<String, Value>,
    pub(super) mods: HashMap<String, Value>,
    pub(super) css: Option<Vec<u8>>,
    /// The ids of the settings the changeset holds a value of.
    pub(super) dirty: HashSet<String>,
    pub(super) widgets: Posted,
}

/// The Widgets panel's settings a changeset holds, in its order, each with
/// its value where that is valid.
pub(super) type Posted = Vec<(String, Option<Value>)>;

impl Preview {
    /// What `changeset` previews, none where a setting it holds is not ported.
    pub(super) fn of(env: &dyn Env, changeset: &Changeset) -> Option<Preview> {
        let mut preview = Preview::default();
        for (id, saved) in &changeset.values {
            match env.posted(id, saved) {
                env::Posted::Missing => {}
                env::Posted::Unported => return None,
                env::Posted::Known { store, name, value } => {
                    preview.dirty.insert(id.clone());
                    if store == Store::Widget {
                        preview.widgets.push((name, value));
                        continue;
                    }
                    let Some(value) = value else {
                        continue;
                    };
                    match store {
                        Store::Option => preview.options.insert(name, value),
                        Store::Mod => preview.mods.insert(name, value),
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
}

/// The site with a changeset's values in place of the stored ones.
pub(super) struct Previewed<'a> {
    pub(super) inner: &'a dyn Env,
    pub(super) preview: Preview,
}

impl Reads for Previewed<'_> {
    fn option(&self, name: &str) -> Value {
        match self.preview.options.get(name) {
            Some(value) => value.clone(),
            None => self.inner.option(name),
        }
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
        match self.preview.mods.get(name) {
            Some(value) => Some(value.clone()),
            None => self.inner.theme_mod(name),
        }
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

    fn attachment_js(&self, value: &Value) -> Fetched {
        self.inner.attachment_js(value)
    }

    fn attachment_id(&self, url: &str) -> u64 {
        self.inner.attachment_id(url)
    }
}
