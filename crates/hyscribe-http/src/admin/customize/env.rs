// SPDX-License-Identifier: AGPL-3.0-or-later

//! What the Customizer's screen reads of the site.

use std::collections::HashMap;

use hyscribe_admin::admin_bar::BarSite;
use hyscribe_admin::assets::Urls;
use hyscribe_admin::menu::MenuUser;
use hyscribe_admin::nav_menus::customize as nav_menus;
use hyscribe_admin::page::PageSite;
use hyscribe_admin::posts::PostsSite;
use hyscribe_admin::widgets::{Customized, customized};
use hyscribe_auth::caps::post_type_cap;
use hyscribe_ext::CustomizeKind;
use hyscribe_kses::{parse_url, str_replace};
use hyscribe_phpser::{Key, Maybe, Value, maybe_unserialize};
use hyscribe_render::attachment::upload_baseurl;
use hyscribe_render::formatting::sanitize_title;
use hyscribe_render::site::Site as _;
use hyscribe_write::options;

use super::super::Admin;
use super::menus::{Changes, previewing};
use crate::customize::chain::{Lookup, Setting, Site};
use crate::customize::menus::Menus;
use crate::customize::settings::{Attachment, Reads, Sanitized};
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
    /// `$custom_image_header->get_uploaded_header_images()`: each image by
    /// its attachment's ID, as the header control lists it.
    fn uploaded_headers(&self) -> Vec<(u64, Value)>;
    /// What the theme registered of `kind` (ADR 0037, stage 2).
    fn registered(&self, kind: CustomizeKind) -> Vec<Entry>;
    /// What the theme changed of core's entries of `kind`, each with the
    /// properties it set.
    fn changed(&self, kind: CustomizeKind) -> Vec<Entry>;
    /// Whether the extension that registered `entry` owns the option named
    /// by its id, as its manifest lists it.
    fn owns_option(&self, entry: &Entry) -> bool;
    /// An entry's callback of `role`, run with `args`: its answer, none
    /// where it has none or did not answer.
    fn call(&self, entry: &Entry, role: &str, args: &[Value]) -> Option<Value>;
    /// `get_theme_support( $feature )[0]`, with the defaults
    /// `add_theme_support()` fills in; false where not supported.
    fn support_args(&self, feature: &str) -> Value;
    /// `site_url()`.
    fn site_url(&self) -> String;
    /// `$setting->js_value()` for a theme's setting holding `value`: what
    /// its `sanitize_js_callback` and the extensions' filters make of it.
    fn js_value(&self, entry: &Entry, value: Value) -> Value;
    /// What the setting `id` makes of a value a changeset holds for it.
    fn posted(&self, id: &str, value: &Value) -> Posted;
    /// Whether the changeset holds a value for the setting `id`, which the
    /// pane shows as dirty; none for a site that holds no changeset.
    fn dirty(&self, _id: &str) -> bool {
        false
    }
    /// `wp_get_custom_css_post( $stylesheet )`'s `post_content`, empty for
    /// none; none where the post is not ported.
    fn custom_css(&self, stylesheet: &str) -> Option<Vec<u8>>;
    /// `wp_prepare_attachment_for_js( $value )`.
    fn attachment_js(&self, value: &Value) -> Fetched;
    /// `attachment_url_to_postid( $url )`: 0 for none.
    fn attachment_id(&self, url: &str) -> u64;
    /// The Widgets panel with the values `posted` for its settings, on the
    /// screen at `uri`; none where the theme has none or it is not ported.
    fn widgets(
        &self,
        _posted: &[(String, Option<Value>)],
        _shown: (&str, bool),
    ) -> Option<Customized> {
        None
    }
    /// The Menus panel of the site with `options` and `changes` over it.
    fn menus(&self, options: &HashMap<String, Value>, changes: &Changes) -> nav_menus::Customized;
}

/// The changesets of the site, which the screen's own request opens.
pub(crate) trait Changesets {
    /// The `customize_changeset` post of `uuid` in any status, as the
    /// manager loads it.
    fn changeset(&self, uuid: &str) -> Option<Changeset>;
    /// The UUID of the latest unpublished changeset of any author, which
    /// `establish_loaded_changeset()` adopts where no UUID is given.
    fn adoptable_changeset(&self) -> Option<String>;
    /// The UUID of the user's latest auto-draft changeset not dismissed.
    fn restorable_changeset(&self) -> Option<String>;
}

/// A changeset the Customizer loads, as it holds and shows it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Changeset {
    pub(crate) id: u64,
    /// `post_status`.
    pub(crate) status: String,
    /// `get_the_time( 'Y-m-d H:i:s' )`.
    pub(crate) date: String,
    /// `get_post_time( 'G', true )`.
    pub(crate) time: i64,
    /// `unsanitized_post_values()` of its data: the setting ids as the
    /// pane keys them, each with the value saved.
    pub(crate) values: Vec<(String, Value)>,
    /// `current_user_can( 'edit_post', $id )`.
    pub(crate) editable: bool,
    /// `get_lock_user_data( wp_check_post_lock() )`.
    pub(crate) lock_user: Option<Value>,
    /// Whether the user has an autosave of it.
    pub(crate) autosaved: bool,
}

/// Where a setting keeps its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Store {
    Option,
    Mod,
    CustomCss,
    /// A setting of the Widgets panel.
    Widget,
    /// A setting of the Menus panel.
    Menus(Menus),
}

/// What `$wp_customize->post_value()` makes of a changeset's value.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Posted {
    /// No setting has the id.
    Missing,
    /// A setting that is not ported.
    Unported,
    /// A setting, with its sanitized post value where it has one.
    Known {
        store: Store,
        name: String,
        value: Option<Value>,
    },
}

/// `post_value()` of the setting `id` for `value`: none where it is invalid
/// or sanitizes to null.
pub(crate) fn post_value(
    reads: &dyn Reads,
    running: Option<&crate::extensions::Running>,
    stylesheet: &str,
    (id, value): (&str, &Value),
) -> Posted {
    let site = Site {
        reads,
        running,
        stylesheet,
    };
    let (found, store) = match site.find(id) {
        Lookup::Missing => return Posted::Missing,
        Lookup::Unported(_) => return Posted::Unported,
        Lookup::Known(found) => {
            let store = match (&found, found.kind().as_str()) {
                (Setting::Widget(_), _) => Store::Widget,
                (Setting::Menus(menus), _) => Store::Menus(*menus),
                (_, "theme_mod") => Store::Mod,
                (_, "custom_css") => Store::CustomCss,
                _ => Store::Option,
            };
            (found, store)
        }
    };
    let valid = found.validate(&site, id, value).is_empty();
    let sanitized = match found.post_value(&site, id, value) {
        Sanitized::Value(value) => valid.then_some(value),
        _ => None,
    };
    Posted::Known {
        store,
        name: id.to_string(),
        value: sanitized,
    }
}

/// What `wp_prepare_attachment_for_js()` gives for a stored value.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Fetched {
    /// The attachment model.
    Found(Value),
    /// Nothing, as PHP answers a value that is no attachment.
    Missing,
    /// An attachment whose model is not ported.
    Unported,
}

/// `unsanitized_post_values()` of a changeset's data: each setting that has
/// a `value`, a theme mod's only under the active theme's name, the latest
/// of an id kept where it first stood.
pub(super) fn saved_values(content: &[u8], stylesheet: &str) -> Vec<(String, Value)> {
    let Some(Value::Array(data)) = hyscribe_phpser::json_decode(content) else {
        return Vec::new();
    };
    let mut values: Vec<(String, Value)> = Vec::new();
    for (id, params) in &data {
        let Some(value) = params.get_str("value") else {
            continue;
        };
        let id = String::from_utf8_lossy(&id.to_php_string()).into_owned();
        let kind = params.get_str("type").map(Value::to_php_string);
        let id = if kind.as_deref() == Some(b"theme_mod") {
            // `/^(?P<stylesheet>.+?)::(?P<setting_id>.+)$/`.
            // The name has at least one character: the first "::" after it.
            let mut chars = id.chars();
            let split = chars.next().and_then(|first| {
                let (middle, rest) = chars.as_str().split_once("::")?;
                Some((format!("{first}{middle}"), rest.to_string()))
            });
            let Some((name, rest)) = split else {
                continue;
            };
            if name != stylesheet || rest.is_empty() {
                continue;
            }
            rest
        } else {
            id
        };
        match values.iter_mut().find(|(known, _)| *known == id) {
            Some((_, kept)) => *kept = value.clone(),
            None => values.push((id, value.clone())),
        }
    }
    values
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
        let stored = PostsSite::option(self, name);
        stored.map_or(Value::Bool(false), |raw| options::stored(&raw))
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

    fn classic_theme(&self) -> bool {
        let running = self.site.running.as_ref();
        running.is_some_and(|running| running.theme.is_classic())
    }

    fn wp_hash(&self, data: &[u8]) -> Option<String> {
        super::super::saves::Acting::wp_hash(self, data)
    }

    fn unfiltered_html(&self) -> bool {
        MenuUser::can(self, "unfiltered_html")
    }

    fn created_post(&self, id: u64) -> bool {
        let post = self.reads.reads.post(id);
        let post = post.filter(|post| matches!(post.status.as_str(), "auto-draft" | "draft"));
        post.is_some_and(|post| {
            let publish = post_type_cap(&post.post_type, "publish_posts");
            publish.is_some_and(|cap| MenuUser::can(self, &cap))
                && PostsSite::can_post(self, "edit_post", &post)
        })
    }

    fn image_sizes(&self) -> Vec<String> {
        let added = super::super::saves::Acting::added_image_names(self);
        let core = hyscribe_render::IMAGE_SIZES.map(String::from).into_iter();
        core.chain(added).collect()
    }
}

impl Env for Admin<'_> {
    fn widgets(
        &self,
        posted: &[(String, Option<Value>)],
        shown: (&str, bool),
    ) -> Option<Customized> {
        customized(self, posted, shown)
    }

    fn menus(&self, options: &HashMap<String, Value>, changes: &Changes) -> nav_menus::Customized {
        previewing(self, (options, changes), |admin| {
            nav_menus::customized(admin, &changes.settings)
        })
    }

    fn attachment_js(&self, value: &Value) -> Fetched {
        let id = match value {
            Value::Int(id) => *id,
            Value::String(text) => String::from_utf8_lossy(text).parse().unwrap_or(0),
            _ => 0,
        };
        let post = u64::try_from(id)
            .ok()
            .and_then(|id| self.reads.reads.post(id))
            .filter(|post| post.post_type == "attachment");
        match post {
            None => Fetched::Missing,
            Some(post) => super::super::media::prepare_for_js(self, &post)
                .map_or(Fetched::Unported, Fetched::Found),
        }
    }

    fn attachment_id(&self, url: &str) -> u64 {
        let reads = &self.reads.reads;
        let base = upload_baseurl(&|name| reads.option(name).unwrap_or_default());
        let scheme = |url: &[u8]| parse_url(url).and_then(|parts| parts.scheme);
        let mut path = url.as_bytes().to_vec();
        if let (Some(given), Some(own)) = (scheme(&path), scheme(&base))
            && given != own
        {
            path = str_replace(&path, &given, &own);
        }
        let prefix = [&base[..], b"/"].concat();
        if let Some(rest) = path.strip_prefix(&prefix[..]) {
            path = rest.to_vec();
        }
        let found = reads.wait(self.site.db.attached_files(&path));
        let exact = found.iter().find(|(_, file)| *file == path);
        exact.or(found.first()).map_or(0, |(id, _)| *id)
    }

    fn site_url(&self) -> String {
        Urls::site_url(self)
    }

    fn custom_css(&self, stylesheet: &str) -> Option<Vec<u8>> {
        let reads = &self.reads.reads;
        let kept = self.theme_mod("custom_css_post_id");
        let by_id = match kept {
            Some(Value::Int(id)) => u64::try_from(id).ok().and_then(|id| reads.post(id)),
            _ => None,
        };
        if let Some(post) = by_id {
            return Some(post.content);
        }
        if kept == Some(Value::Int(-1)) {
            return Some(Vec::new());
        }
        let name = sanitize_title(stylesheet.as_bytes());
        let name = String::from_utf8_lossy(&name).into_owned();
        let post = reads.wait(self.site.db.newest_by_name(&name, "custom_css"));
        // The lookup writes the finding of a published post, or of none.
        if post.as_ref().is_some_and(|post| post.status != "publish") {
            return None;
        }
        reads.custom_css_post_lookup(stylesheet);
        Some(post.map_or_else(Vec::new, |post| post.content))
    }

    fn js_value(&self, entry: &Entry, value: Value) -> Value {
        let running = self.site.running.as_ref();
        match running.and_then(|running| Some((running, running.theme.setting(&entry.id)?))) {
            Some((running, setting)) => {
                tokio::task::block_in_place(|| setting.for_js(&running.request, value))
            }
            None => value,
        }
    }

    fn posted(&self, id: &str, value: &Value) -> Posted {
        let running = self.site.running.as_ref();
        post_value(self, running, &PageSite::stylesheet(self), (id, value))
    }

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
        let name = hyscribe_kses::esc_attr(name.as_bytes());
        hyscribe_admin::settings::pages_dropdown(&name, &options)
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

    fn uploaded_headers(&self) -> Vec<(u64, Value)> {
        let reads = &self.reads.reads;
        let stylesheet = PageSite::stylesheet(self);
        let ids = reads.wait(self.site.db.custom_headers(&stylesheet));
        let text = |bytes: Vec<u8>| Value::String(bytes);
        let key = |name: &str| Key::String(name.as_bytes().to_vec());
        let mut found = Vec::new();
        // The query joins the posts, so each ID has its post.
        let posts = ids
            .into_iter()
            .filter_map(|id| reads.post(id).map(|post| (id, post)));
        for (id, post) in posts {
            let url = hyscribe_render::attachment::attachment_url(reads, id).unwrap_or_default();
            let url = text(hyscribe_kses::esc_url_raw(&url));
            let meta = hyscribe_render::attachment::metadata(reads, id);
            let given = |name: &str| {
                meta.as_ref()
                    .and_then(|meta| meta.get_str(name))
                    .filter(|value| **value != Value::Null)
            };
            let kept = |name: &str| PostsSite::meta(self, &post, name).unwrap_or_default();
            let mut data = vec![
                (key("attachment_id"), Value::Int(id.cast_signed())),
                (key("url"), url.clone()),
                (key("thumbnail_url"), url),
                (key("alt_text"), text(kept("_wp_attachment_image_alt"))),
                (
                    key("attachment_parent"),
                    given("attachment_parent")
                        .cloned()
                        .unwrap_or_else(|| text(Vec::new())),
                ),
            ];
            for name in ["width", "height"] {
                if let Some(size) = given(name) {
                    data.push((key(name), size.clone()));
                }
            }
            let used = format!("_wp_attachment_custom_header_last_used_{stylesheet}");
            data.push((key("timestamp"), text(kept(&used))));
            found.push((id, Value::Array(data)));
        }
        found
    }

    fn registered(&self, kind: CustomizeKind) -> Vec<Entry> {
        self.site
            .running
            .as_ref()
            .map_or_else(Vec::new, |running| running.theme.customize_entries(kind))
    }

    fn changed(&self, kind: CustomizeKind) -> Vec<Entry> {
        self.site
            .running
            .as_ref()
            .map_or_else(Vec::new, |running| running.theme.customize_changes(kind))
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

impl Changesets for Admin<'_> {
    fn changeset(&self, uuid: &str) -> Option<Changeset> {
        let reads = &self.reads.reads;
        let post = reads.wait(self.site.db.newest_by_name(uuid, "customize_changeset"))?;
        let stylesheet = PageSite::stylesheet(self);
        let autosave = format!("{}-autosave-v1", post.id);
        let saved = reads.wait(self.site.db.newest_by_name(&autosave, "revision"));
        let lock = hyscribe_admin::posts::lock_holder(self, &post).map(|holder| {
            let mut details = vec![
                (
                    Key::String(b"id".to_vec()),
                    Value::Int(holder.id.cast_signed()),
                ),
                (
                    Key::String(b"name".to_vec()),
                    Value::String(holder.display_name.clone()),
                ),
            ];
            if PostsSite::option(self, "show_avatars")
                .is_some_and(|shown| !Value::String(shown).is_empty())
            {
                let option = |name: &str| PostsSite::option(self, name);
                let url = hyscribe_render::user_avatar_url(&option, &holder, 128);
                details.push((Key::String(b"avatar".to_vec()), url));
            }
            Value::Array(details)
        });
        Some(Changeset {
            id: post.id,
            status: post.status.clone(),
            date: post.date.clone(),
            time: hyscribe_render::date::stored_unix(
                &post.date_gmt,
                hyscribe_render::date::Zone::Utc,
            ),
            values: saved_values(&post.content, &stylesheet),
            // `_wp_customize_changeset_post_meta_cap` maps `edit_post` to `customize`;
            // only the author opens it (ADR 0037), unlike PHP.
            editable: MenuUser::can(self, "customize") && post.author == self.user.id,
            lock_user: lock,
            autosaved: saved
                .is_some_and(|saved| saved.parent == post.id && saved.author == self.user.id),
        })
    }

    fn adoptable_changeset(&self) -> Option<String> {
        let found = self
            .reads
            .reads
            .wait(self.site.db.unpublished_changeset())?;
        if found.author != self.user.id {
            return None;
        }
        let name = String::from_utf8_lossy(&found.name).into_owned();
        super::is_uuid(&name).then_some(name)
    }

    fn restorable_changeset(&self) -> Option<String> {
        let found = self
            .reads
            .reads
            .wait(self.site.db.auto_draft_changeset(self.user.id))?;
        Some(String::from_utf8_lossy(&found.name).into_owned())
    }
}
