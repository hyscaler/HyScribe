// SPDX-License-Identifier: AGPL-3.0-or-later

//! What the Customizer's screen reads of the site.

use hyscribe_admin::admin_bar::BarSite;
use hyscribe_admin::assets::Urls;
use hyscribe_admin::menu::MenuUser;
use hyscribe_admin::page::PageSite;
use hyscribe_admin::posts::PostsSite;
use hyscribe_ext::CustomizeKind;
use hyscribe_phpser::{Key, Maybe, Value, maybe_unserialize};

use super::super::Admin;
use crate::customize::settings::{Attachment, Reads};
use crate::extensions::customize::Entry;

/// The site as the screen sees it: the reads of core's settings and what
/// the sections and controls print.
pub(crate) trait Env: Reads {
    /// `current_user_can( $capability )`.
    fn can(&self, capability: &str) -> bool;
    /// `get_stylesheet()`.
    fn stylesheet(&self) -> String;
    /// `wp_get_theme()->display( 'Name' )`.
    fn theme_name(&self) -> String;
    /// `wp_create_nonce( $action )`.
    fn nonce(&self, action: &str) -> String;
    /// `get_theme_mod( $name )` as stored, none where it is not.
    fn theme_mod(&self, name: &str) -> Option<Value>;
    /// `wp_dropdown_pages()` of `name` with `selected` marked, empty without
    /// a published page.
    fn dropdown_pages(&self, name: &str, selected: &str) -> String;
    /// Whether a page is published, as `has_published_pages()` asks.
    fn has_pages(&self) -> bool;
    /// `wp_get_current_user()->syntax_highlighting !== 'false'`.
    fn syntax_highlighting(&self) -> bool;
    /// `get_edit_profile_url()`.
    fn profile_url(&self) -> String;
    /// `admin_url( $path )`.
    fn admin_url(&self, path: &str) -> String;
    /// `home_url( '/' )`.
    fn home_url(&self) -> String;
    /// `wp_login_url()`.
    fn login_url(&self) -> String;
    /// Whether `get_uploaded_header_images()` finds any.
    fn uploaded_headers(&self) -> bool;
    /// What the theme registered of `kind` (ADR 0037, stage 2).
    fn registered(&self, kind: CustomizeKind) -> Vec<Entry>;
    /// Whether the extension that registered `entry` owns the option named
    /// by its id, as its manifest lists it.
    fn owns_option(&self, entry: &Entry) -> bool;
    /// An entry's callback of `role`, run with `args`: its answer, none
    /// where it has none or did not answer.
    fn call(&self, entry: &Entry, role: &str, args: &[Value]) -> Option<Value>;
    /// `get_theme_support( $feature )[0]`, with the defaults
    /// `add_theme_support()` fills in; false where not supported.
    fn support_args(&self, feature: &str) -> Value;
}

/// `add_theme_support()`'s defaults of the custom features, in its order.
fn defaults(feature: &str) -> Vec<(&'static str, Value)> {
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    match feature {
        "custom-header" => vec![
            ("default-image", text("")),
            ("random-default", Value::Bool(false)),
            ("width", Value::Int(0)),
            ("height", Value::Int(0)),
            ("flex-height", Value::Bool(false)),
            ("flex-width", Value::Bool(false)),
            ("default-text-color", text("")),
            ("header-text", Value::Bool(true)),
            ("uploads", Value::Bool(true)),
            ("wp-head-callback", text("")),
            ("admin-head-callback", text("")),
            ("admin-preview-callback", text("")),
            ("video", Value::Bool(false)),
            ("video-active-callback", text("is_front_page")),
        ],
        "custom-background" => vec![
            ("default-image", text("")),
            ("default-preset", text("default")),
            ("default-position-x", text("left")),
            ("default-position-y", text("top")),
            ("default-size", text("auto")),
            ("default-repeat", text("repeat")),
            ("default-attachment", text("scroll")),
            ("default-color", text("")),
            ("wp-head-callback", text("_custom_background_cb")),
            ("admin-head-callback", text("")),
            ("admin-preview-callback", text("")),
        ],
        _ => vec![
            ("width", Value::Null),
            ("height", Value::Null),
            ("flex-width", Value::Bool(false)),
            ("flex-height", Value::Bool(false)),
            ("header-text", text("")),
            ("unlink-homepage-logo", Value::Bool(false)),
        ],
    }
}

/// The arguments `add_theme_support( $feature, $given )` keeps: the
/// defaults over the keys it knows, as `wp_parse_args()` merges them, and
/// the logo's flexible sizes where it gives neither width nor height.
pub(super) fn merged(feature: &str, given: Option<&Value>) -> Value {
    let table = defaults(feature);
    let mut out: Vec<(Key, Value)> = table
        .iter()
        .map(|(key, value)| {
            let chosen = given.and_then(|given| given.get_str(key)).unwrap_or(value);
            (Key::String(key.as_bytes().to_vec()), chosen.clone())
        })
        .collect();
    let set = |out: &mut Vec<(Key, Value)>, key: &str, value: Value| {
        out.iter_mut()
            .filter(|(k, _)| *k == Key::String(key.as_bytes().to_vec()))
            .for_each(|entry| entry.1 = value.clone());
    };
    let empty = |out: &[(Key, Value)], key: &str| {
        out.iter()
            .find(|(k, _)| *k == Key::String(key.as_bytes().to_vec()))
            .is_none_or(|(_, value)| value.is_empty())
    };
    match feature {
        "custom-logo" => {
            let sized = out.iter().any(|(key, value)| {
                matches!(key, Key::String(name) if name == b"width" || name == b"height")
                    && *value != Value::Null
            });
            if !sized {
                set(&mut out, "flex-width", Value::Bool(true));
                set(&mut out, "flex-height", Value::Bool(true));
            }
        }
        "custom-header" => {
            if empty(&out, "width") && empty(&out, "flex-width") {
                set(&mut out, "flex-width", Value::Bool(true));
            }
            if empty(&out, "height") && empty(&out, "flex-height") {
                set(&mut out, "flex-height", Value::Bool(true));
            }
        }
        _ => {}
    }
    Value::Array(out)
}

impl Reads for Admin<'_> {
    fn option(&self, name: &str) -> Value {
        PostsSite::option(self, name).map_or(Value::Bool(false), Value::String)
    }

    fn supports(&self, args: &[&str]) -> bool {
        supports_in(&|feature| Env::support_args(self, feature), args)
    }

    fn support(&self, feature: &str, key: &str) -> Value {
        support_in(&|feature| Env::support_args(self, feature), feature, key)
    }

    fn directory_uris(&self) -> (String, String) {
        let template = PageSite::template(self);
        let stylesheet = PageSite::stylesheet(self);
        directory_uris_of(&Urls::site_url(self), &template, &stylesheet)
    }

    fn attachment(&self, _id: u64) -> Option<Attachment> {
        None
    }
}

impl Env for Admin<'_> {
    fn can(&self, capability: &str) -> bool {
        MenuUser::can(self, capability)
    }

    fn stylesheet(&self) -> String {
        PageSite::stylesheet(self)
    }

    fn theme_name(&self) -> String {
        PageSite::active_theme(self).name()
    }

    fn nonce(&self, action: &str) -> String {
        PageSite::nonce(self, action)
    }

    fn theme_mod(&self, name: &str) -> Option<Value> {
        let key = format!("theme_mods_{}", PageSite::stylesheet(self));
        let stored = PostsSite::option(self, &key)?;
        match maybe_unserialize(&stored) {
            Maybe::Value(mods) => mods.get_str(name).cloned(),
            _ => None,
        }
    }

    fn dropdown_pages(&self, name: &str, selected: &str) -> String {
        let pages = hyscribe_admin::posts::published(self, &hyscribe_admin::posts::PAGE);
        if pages.is_empty() {
            return String::new();
        }
        let options = hyscribe_admin::posts::page_options(&pages, selected);
        hyscribe_admin::settings::pages_dropdown(name, &options)
    }

    fn has_pages(&self) -> bool {
        !hyscribe_admin::posts::published(self, &hyscribe_admin::posts::PAGE).is_empty()
    }

    fn syntax_highlighting(&self) -> bool {
        PageSite::user_option(self, "syntax_highlighting").as_deref() != Some(b"false")
    }

    fn profile_url(&self) -> String {
        Urls::admin_url(self, "profile.php")
    }

    fn admin_url(&self, path: &str) -> String {
        Urls::admin_url(self, path)
    }

    fn home_url(&self) -> String {
        format!("{}/", BarSite::home_url(self).trim_end_matches('/'))
    }

    fn login_url(&self) -> String {
        PageSite::login_url(self)
    }

    fn uploaded_headers(&self) -> bool {
        let stylesheet = PageSite::stylesheet(self);
        let found = self.site.db.custom_headers(&stylesheet);
        !self.reads.reads.wait(found).is_empty()
    }

    fn registered(&self, kind: CustomizeKind) -> Vec<Entry> {
        self.site
            .running
            .as_ref()
            .map_or_else(Vec::new, |running| running.theme.customize_entries(kind))
    }

    fn owns_option(&self, entry: &Entry) -> bool {
        let running = self.site.running.as_ref();
        let base = entry.id.split('[').next().unwrap_or_default();
        running.is_some_and(|running| running.request.owns_option(entry.slug(), base))
    }

    fn call(&self, entry: &Entry, role: &str, args: &[Value]) -> Option<Value> {
        let (slug, number) = entry.callback(role)?;
        let running = self.site.running.as_ref()?;
        tokio::task::block_in_place(|| running.request.callback(slug, number, role, args))
    }

    fn support_args(&self, feature: &str) -> Value {
        support_args_of(self.site.running.as_ref(), feature)
    }
}

/// `get_theme_support( $feature )[0]` of the running theme, with the
/// defaults `add_theme_support()` fills in; false where not supported.
pub(crate) fn support_args_of(
    running: Option<&crate::extensions::Running>,
    feature: &str,
) -> Value {
    let given = running.map_or(Value::Bool(false), |running| {
        running.theme.theme_support(feature)
    });
    if given == Value::Bool(false) {
        return given;
    }
    merged(feature, given.get(&Key::Int(0)))
}

/// `current_theme_supports( ...$args )` over the theme's support arguments.
pub(crate) fn supports_in(args_of: &dyn Fn(&str) -> Value, args: &[&str]) -> bool {
    args.split_first()
        .is_some_and(|(feature, keys)| match (args_of(feature), keys.first()) {
            (Value::Bool(false), _) => false,
            (_, None) => true,
            (support, Some(key)) => support.get_str(key).is_some_and(|value| !value.is_empty()),
        })
}

/// `get_theme_support( $feature, $key )`: false where not given.
pub(crate) fn support_in(args_of: &dyn Fn(&str) -> Value, feature: &str, key: &str) -> Value {
    args_of(feature)
        .get_str(key)
        .cloned()
        .unwrap_or(Value::Bool(false))
}

/// `get_template_directory_uri()` and `get_stylesheet_directory_uri()`.
pub(crate) fn directory_uris_of(
    siteurl: &str,
    template: &str,
    stylesheet: &str,
) -> (String, String) {
    let base = format!("{siteurl}/wp-content/themes");
    (format!("{base}/{template}"), format!("{base}/{stylesheet}"))
}
