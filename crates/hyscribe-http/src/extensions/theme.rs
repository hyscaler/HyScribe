// SPDX-License-Identifier: AGPL-3.0-or-later

//! What a classic theme's calls reach in a request (ADR 0023): the features
//! it adds, request state as PHP's globals are, and the page it renders,
//! whose template tags `hyscribe_render::classic` answers, with its head
//! and footer, the styles the extensions enqueue among them. No lock is held
//! while a tag runs, so the hooks it fires may call back: such a call sees
//! the page as it was before the tag. A block theme's page is kept too,
//! for the extensions' `context` calls (SDK 0.6).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, Weak};
use std::time::Instant;

use hyscribe_admin::assets::{Assets, without_tags};
use hyscribe_db::DbError;
use hyscribe_ext::{
    Asset, AssetCall, AssetKind, AttachmentCall, ContextCall, Part, ScriptModule, Store,
    TemplateFile, ThemeCall, Unread, locate,
};
use hyscribe_model::hooks::do_action;
use hyscribe_model::image_sizes::{self, AddedSize};
use hyscribe_phpser::{Key, Value};
use hyscribe_render::attachment::post_status;
use hyscribe_render::classic::{Classic, Mods, Scope, Sidebar, Unserved};
use hyscribe_render::formatting::CORE_SHORTCODE_TAGS;
use hyscribe_render::head::classic::{ClassicPage, Enqueued, Link, hoist};
use hyscribe_render::head::{DocumentTitle, PageModule};
use hyscribe_render::merge_store;
use hyscribe_render::rest::Rendering;
use hyscribe_render::shortcode::strip_shortcodes;
use hyscribe_render::site::Site as _;
use hyscribe_render::site::{ExtensionModules, Interactivity, Request};
use hyscribe_render::theme::{POST_FORMATS, Theme as BlockTheme};
use hyscribe_render::{avatar_url, the_excerpt, user_avatar_url};
use tokio::runtime::Handle;

use super::url_posts::{self, Named};
use super::{UNSERVED, attachments, helpers, lock, reads, site_info, urls};
use crate::Site;
use crate::login::LoginReads;
use crate::reads::Reads;
use crate::viewer::Viewer;

/// Where the package of the extension `slug` is served: `themes/` for the
/// active theme, `plugins/` for the rest.
fn folder(themes: &[String; 2], slug: &str) -> &'static str {
    if themes.iter().any(|theme| theme == slug) {
        "themes"
    } else {
        "plugins"
    }
}

/// The package that serves `src`, a file of the `public/` of the extension
/// `slug`. A child theme's component holds its parent's code, whose files are
/// the parent's package's, so the child's name serves the file only if the
/// child has it.
fn asset_package<'a>(state: &'a State, slug: &'a str, src: &str) -> &'a str {
    let [stylesheet, template] = &state.themes;
    let own = |folder: &std::path::Path| folder.join(slug).join("public").join(src).is_file();
    let parents = slug == stylesheet && stylesheet != template && !src.is_empty();
    match &state.folder {
        Some(folder) if parents && !own(folder) => template,
        _ => slug,
    }
}

/// The path under `/wp-content/` of `src`, a file of the `public/` of the
/// package of the extension `slug`.
fn asset_path(state: &State, slug: &str, src: &str) -> String {
    let slug = asset_package(state, slug, src);
    format!("{}/{slug}/{src}", folder(&state.themes, slug))
}

/// The address of `src` for `asset_path()`, none for a handle without one.
fn asset_url(state: &State, slug: &str, src: &str) -> String {
    if src.is_empty() {
        return String::new();
    }
    format!("/wp-content/{}", asset_path(state, slug, src))
}

/// The conditionals of the request rather than its page (SDK 0.8),
/// answered anywhere in it.
const REQUEST: [&str; 6] = [
    "is_admin",
    "is_blog_admin",
    "wp_doing_ajax",
    "wp_doing_cron",
    "is_multisite",
    "is_network_admin",
];
/// `$wp_registered_sidebars`: each sidebar by its ID, with its arguments.
fn registered_sidebars(sidebars: &[Sidebar]) -> Value {
    let sidebar = |sidebar: &Sidebar| {
        let fields = [
            ("name", &sidebar.name),
            ("id", &sidebar.id),
            ("class", &sidebar.class),
            ("before_widget", &sidebar.before_widget),
            ("after_widget", &sidebar.after_widget),
            ("before_title", &sidebar.before_title),
            ("after_title", &sidebar.after_title),
            ("before_sidebar", &sidebar.before_sidebar),
            ("after_sidebar", &sidebar.after_sidebar),
        ];
        let fields =
            fields.map(|(key, value)| (Key::String(key.into()), Value::String(value.clone())));
        (
            Key::from_php_string(sidebar.id.clone()),
            Value::Array(fields.into()),
        )
    };
    Value::Array(sidebars.iter().map(sidebar).collect())
}

/// A read that failed.
fn unread(why: impl std::fmt::Display) -> Unread {
    Unread::Failed(why.to_string())
}

/// What a template tag answers outside a page's rendering, and an
/// enqueue before it.
const NO_PAGE: &str = "no page is being rendered";
/// What `wp_enqueue_media()` answers off an hs-admin screen.
const NO_SCREEN: &str = "the media modal is enqueued on an hs-admin screen only";

/// The most of the theme's editor styles the block editor is given, and
/// their most bytes together.
const EDITOR_STYLES: usize = 256;
const EDITOR_STYLE_BYTES: usize = 4 << 20;

/// The most script modules a request registers, and the most it enqueues.
const MODULES: usize = 512;

/// The most bytes of the Interactivity API's state and configuration a
/// request holds, as JSON.
const STORE_BYTES: usize = 256 << 10;

/// What a read of the site answers where no request serves it: the
/// Plugins screen's actions.
const NO_SITE: &str = "the site is not read here";

/// The conditional tags and values an extension's `context` reads (SDK
/// 0.6), answered as a theme's tags are.
const CONDITIONALS: [&str; 27] = [
    "is_feed",
    "is_post_type_archive",
    "is_front_page",
    "is_home",
    "is_singular",
    "is_single",
    "is_page",
    "is_archive",
    "is_category",
    "is_tag",
    "is_author",
    "is_search",
    "is_404",
    "is_paged",
    "is_rtl",
    "in_the_loop",
    "is_attachment",
    "is_date",
    "is_day",
    "is_month",
    "is_year",
    "is_time",
    "is_embed",
    "is_preview",
    "is_privacy_policy",
    "is_tax",
    "is_page_template",
];
const VALUES: [&str; 4] = [
    "get_queried_object",
    "get_queried_object_id",
    "get_the_ID",
    "REQUEST_URI",
];

/// What `get_the_ID()` and `in_the_loop()` answer while a block template
/// or a feed renders, whose loops move PHP's global post.
const IN_BLOCKS: &str = "the global post inside a block template is not ported";

/// The features core adds for every theme: `core-block-patterns` as it
/// loads, `widgets-block-editor` on `after_setup_theme`.
const CORE_SUPPORTS: [&str; 2] = ["core-block-patterns", "widgets-block-editor"];

/// What `current_theme_supports()` reads of an embedded block theme:
/// `$_wp_theme_features`' keys and its post formats, as exported.
struct Embedded {
    features: Vec<String>,
    /// The types its `html5` support lists, which `functions.php` may add to.
    html5: Vec<String>,
    formats: Vec<&'static str>,
}

impl Embedded {
    fn of(theme: &hyscribe_render::theme::Theme) -> Embedded {
        let features = theme.registered("theme_features").iter();
        let features = features.map(|(_, feature)| lossy(&feature.to_php_string()));
        let html5 = theme.registered("html5").iter();
        Embedded {
            features: features.collect(),
            html5: html5
                .map(|(_, kind)| lossy(&kind.to_php_string()))
                .collect(),
            formats: theme.post_formats().to_vec(),
        }
    }

    /// None for an argument of a custom logo, header or background, whose
    /// arguments are not exported.
    fn supports(&self, feature: &str, kind: Option<&str>) -> Option<bool> {
        if !self.features.iter().any(|known| known == feature) {
            return Some(false);
        }
        match (feature, kind) {
            ("html5", Some(kind)) => Some(self.html5.iter().any(|listed| listed == kind)),
            ("post-formats", Some(format)) => Some(self.formats.contains(&format)),
            ("custom-logo" | "custom-header" | "custom-background", Some(_)) => None,
            _ => Some(true),
        }
    }
}

impl State {
    /// The menu locations' names.
    fn locations(&self) -> Vec<String> {
        self.menus.iter().map(|(name, _)| name.clone()).collect()
    }

    /// A classic theme's answer from what its setup added. None where core
    /// decides by more: `theme.json`, or the defaults of a feature's arguments.
    fn classic_supports(&self, feature: &str, kind: Option<&str>) -> Option<bool> {
        let has = |name: &str| self.supports.iter().any(|known| known == name);
        if feature == "block-templates" {
            return None;
        }
        if !has(feature) {
            return Some(self.core_support(feature));
        }
        let Some(kind) = kind else {
            return Some(true);
        };
        let listed = has(&format!("{feature}/{kind}"));
        let mut added = self
            .support_args
            .iter()
            .filter(|(known, _)| known == feature);
        let bare = added.any(|(_, args)| args.is_empty());
        match feature {
            "post-thumbnails" => Some(bare || listed),
            "custom-header" | "custom-background" => None,
            "html5" if bare => None,
            "html5" | "custom-logo" => Some(listed),
            "post-formats" => Some(listed && POST_FORMATS.contains(&kind)),
            _ => Some(true),
        }
    }

    /// Sets in `args` what the theme's calls give `feature`: the first
    /// value a theme gave an argument wins.
    fn merged_support(&self, feature: &str, args: &mut Vec<(Key, Value)>) {
        let added = self.support_args.iter();
        let added = added.filter(|(known, _)| known == feature);
        for (_, given) in added.rev() {
            for (name, value) in given.first().and_then(Value::as_array).unwrap_or_default() {
                match args.iter_mut().find(|(known, _)| known == name) {
                    Some((_, kept)) => *kept = value.clone(),
                    None => args.push((name.clone(), value.clone())),
                }
            }
        }
    }

    /// `get_theme_support( 'custom-header' )`'s first array, once core's
    /// `_custom_header_background_just_in_time()` has added the defaults:
    /// the first value a theme gave an argument wins. None for a theme
    /// that has no custom header.
    fn header_support(&self) -> Option<Vec<(Key, Value)>> {
        if !self.supports.iter().any(|known| known == "custom-header") {
            return None;
        }
        let key = |name: &str| Key::from_php_string(name.as_bytes().to_vec());
        let text = |text: &str| Value::String(text.as_bytes().to_vec());
        let defaults = [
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
        ];
        let defaults = defaults.into_iter();
        let mut args: Vec<(Key, Value)> =
            defaults.map(|(name, value)| (key(name), value)).collect();
        self.merged_support("custom-header", &mut args);
        args.retain(|(name, _)| *name != key("__jit"));
        let set = |args: &mut [(Key, Value)], name: &str, value: Value| {
            let known = args.iter_mut().filter(|(known, _)| *known == key(name));
            known.for_each(|(_, held)| *held = value.clone());
        };
        let empty = |args: &[(Key, Value)], name: &str| {
            hyscribe_phpser::lookup(args, name).is_none_or(Value::is_empty)
        };
        if !empty(&args, "default-image") {
            set(&mut args, "random-default", Value::Bool(false));
        }
        if empty(&args, "width") && empty(&args, "flex-width") {
            set(&mut args, "flex-width", Value::Bool(true));
        }
        if empty(&args, "height") && empty(&args, "flex-height") {
            set(&mut args, "flex-height", Value::Bool(true));
        }
        Some(args)
    }

    /// `get_theme_support( 'custom-background', $key )`: the first value
    /// the theme gave the argument, `''` for one not given, as the defaults
    /// core adds after the theme's setup leave it.
    fn background_default(&self, key: &str) -> Value {
        let added = self
            .support_args
            .iter()
            .filter(|(feature, _)| feature == "custom-background");
        let mut given = added.filter_map(|(_, args)| args.first()?.get_str(key));
        given.next().cloned().unwrap_or(Value::String(Vec::new()))
    }

    /// `get_theme_support( 'custom-background' )`'s first array, once core's
    /// `_custom_header_background_just_in_time()` has added the defaults:
    /// the first value a theme gave an argument wins.
    fn background_support(&self) -> Vec<(Key, Value)> {
        let defaults = BACKGROUND_DEFAULTS.iter();
        let defaults = defaults.map(|(name, value)| {
            let value = Value::String(value.as_bytes().to_vec());
            (Key::String(name.as_bytes().to_vec()), value)
        });
        let mut args: Vec<(Key, Value)> = defaults.collect();
        self.merged_support("custom-background", &mut args);
        args
    }

    /// Whether core's own support of `feature` stands: not taken off
    /// since core added it.
    fn core_support(&self, feature: &str) -> bool {
        CORE_SUPPORTS.contains(&feature) && !self.removed.iter().any(|known| known == feature)
    }
}

fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The defaults `add_theme_support()` gives a custom background.
const BACKGROUND_DEFAULTS: [(&str, &str); 11] = [
    ("default-image", ""),
    ("default-preset", "default"),
    ("default-position-x", "left"),
    ("default-position-y", "top"),
    ("default-size", "auto"),
    ("default-repeat", "repeat"),
    ("default-attachment", "scroll"),
    ("default-color", ""),
    ("wp-head-callback", "_custom_background_cb"),
    ("admin-head-callback", ""),
    ("admin-preview-callback", ""),
];

/// A classic theme's state in one request.
#[derive(Default)]
pub(crate) struct Theme(Mutex<State>);

#[derive(Default)]
struct State {
    /// Whether the request is the admin's, where `is_admin()` is true.
    admin: bool,
    /// Whether the admin's request is `admin-ajax.php`'s or `admin-post.php`'s.
    form: bool,
    /// `add_theme_support()`'s features, in the order added.
    supports: Vec<String>,
    /// `$editor_styles`: the files `add_editor_style()` named, in order.
    editor_styles: Vec<String>,
    /// The active theme's stylesheet and template, whose packages are
    /// served under `themes/`.
    themes: [String; 2],
    /// The folder of the installed themes' packages.
    folder: Option<std::path::PathBuf>,
    /// Whether the site's language is English, `WPLANG` empty or `en_US`.
    english: bool,
    /// The `posts_per_page` option as stored, which a main query's page
    /// size is read against.
    posts_per_page: Vec<u8>,
    /// The arguments of each `add_theme_support()`, in the order added.
    support_args: Vec<(String, Vec<Value>)>,
    /// The features of [`CORE_SUPPORTS`] `remove_theme_support()` took off.
    removed: Vec<String>,
    /// The styles registered, and by which extension.
    assets: Vec<(String, Asset)>,
    /// `wp_scripts()`: the scripts registered and enqueued.
    scripts: Assets,
    /// The script modules registered, in order.
    modules: Vec<ScriptModule>,
    /// The script modules enqueued, in order.
    module_queue: Vec<String>,
    /// The Interactivity API's state and configuration the extensions seeded.
    stores: Interactivity,
    /// `wp_add_inline_style()`'s code, by handle, in the order added.
    inline: Vec<(String, String)>,
    /// `register_nav_menus()`' locations and their descriptions, in the
    /// order first registered.
    menus: Vec<(String, String)>,
    /// `register_sidebar()`'s sidebars, by ID in the order first registered.
    sidebars: Vec<Sidebar>,
    /// `add_image_size()` and `set_post_thumbnail_size()`'s sizes.
    image_sizes: Vec<AddedSize>,
    /// Who views the page, whose capabilities the tags check.
    viewer: Option<Arc<Viewer>>,
    /// Whose nonce and user core's script data carries: the page's viewer,
    /// a block theme's page included.
    printed_for: Option<Arc<Viewer>>,
    page: Option<Arc<Page>>,
    /// The site the request's links and reads come from, which holds this
    /// state itself.
    site: Option<(Weak<Site>, Handle)>,
    /// The theme's mods as `get_theme_mods()` read them, once read, and as
    /// the request has changed them.
    mods: Option<Mods>,
    /// The active theme when it is an embedded block theme.
    embedded: Option<Embedded>,
    /// Whether the active theme is an extension, whose setup adds its features.
    classic: bool,
    /// Whether the request asks for the user's locale, `_locale=user`.
    user_locale: bool,
    /// Whether the request is `admin-ajax.php`'s, `wp_doing_ajax()`.
    ajax: bool,
    /// The extensions' asset calls on an hs-admin screen, in order.
    admin_assets: Vec<AdminAsset>,
    /// `wp_enqueue_media()`'s post, once an extension called it on a screen.
    media: Option<Option<u64>>,
}

/// An extension's asset call on an hs-admin screen (SDK 0.8), replayed
/// into the screen's own scripts and styles.
#[derive(Clone)]
enum AdminAsset {
    Helper(AssetCall),
    Register(String, Asset),
    Enqueue(AssetKind, String),
    Inline(AssetKind, String, String, bool),
    Data(String, String, String),
}

impl AdminAsset {
    fn kind(&self) -> AssetKind {
        match self {
            AdminAsset::Register(_, asset) => asset.kind,
            AdminAsset::Helper(AssetCall::Dequeue(kind, _) | AssetCall::Deregister(kind, _)) => {
                *kind
            }
            AdminAsset::Helper(_) => AssetKind::Script,
            AdminAsset::Enqueue(kind, _) | AdminAsset::Inline(kind, ..) => *kind,
            AdminAsset::Data(..) => AssetKind::Script,
        }
    }
}

/// Writes a theme's mods: given the stylesheet, the theme's name and the
/// mods, whether the option changed.
pub(crate) type ModsWriter<'a> = &'a dyn Fn(&str, &str, &[(Key, Value)]) -> Result<bool, String>;

/// The page a classic theme renders: what its template tags read, and
/// where its loop is.
struct Page {
    site: Arc<Site>,
    request: Request,
    files: Vec<TemplateFile>,
    handle: Handle,
    progress: Mutex<Progress>,
    /// The block theme loaded, with the global styles of the classic one, and
    /// `wp_get_document_title()`, which its head prints; none on a page
    /// that is no classic theme's.
    head: Option<(Arc<BlockTheme>, DocumentTitle)>,
    enqueued: Mutex<Enqueued>,
    /// Where the head leaves the global styles, unique to the page.
    hole: String,
    /// Whether a block theme's template is rendering.
    blocks: Mutex<bool>,
    viewer: Option<Arc<Viewer>>,
    /// Whether it is the request's alone, before a page renders: its
    /// `template_redirect`, or a REST request.
    request_only: bool,
    /// When the page is no longer waited for.
    until: Instant,
}

impl Page {
    /// The theme the page's content renders over.
    fn theme(&self) -> &BlockTheme {
        match &self.head {
            Some((theme, _)) => theme,
            None => &self.site.theme,
        }
    }
}

struct Progress {
    classic: Classic,
    /// The first database error a tag's reads met, which fails the page.
    error: Option<DbError>,
}

/// Why a classic theme's page failed.
#[derive(Debug)]
pub(crate) enum Failed {
    /// A read of a template tag.
    Database(DbError),
    /// The theme's `render`.
    Theme(hyscribe_ext::Fault),
}

impl std::fmt::Display for Failed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failed::Database(failed) => failed.fmt(f),
            Failed::Theme(fault) => write!(f, "the theme failed: {fault:?}"),
        }
    }
}

/// How a script module imports a dependency, as the import map names it.
fn import_kind(dynamic: bool) -> &'static str {
    if dynamic { "dynamic" } else { "static" }
}

impl Theme {
    /// The state of a request, to the admin when `admin`.
    pub(crate) fn new(admin: bool) -> Theme {
        Theme(Mutex::new(State {
            admin,
            ..State::default()
        }))
    }

    /// What the request's calls read of `site`: its theme and language.
    pub(crate) fn for_site(&self, site: &Site) {
        let mut state = lock(&self.0);
        state.themes = [site.option("stylesheet"), site.option("template")];
        state.english = ["", "en_US"].contains(&site.option("WPLANG").as_str());
        state.posts_per_page = site.raw_option("posts_per_page").to_vec();
        let embedded = state.themes[0] == site.theme.slug();
        state.embedded = embedded.then(|| Embedded::of(&site.theme));
    }

    /// The mods are read again by the next call, as after a request's
    /// action that wrote them outside the calls.
    pub(crate) fn forget_mods(&self) {
        lock(&self.0).mods = None;
    }

    /// The folder the themes' packages are installed in.
    pub(crate) fn in_folder(&self, folder: &std::path::Path) {
        lock(&self.0).folder = Some(folder.to_path_buf());
    }

    /// `get_block_editor_theme_styles()` of the files `add_editor_style()`
    /// named, where the theme supports `editor-styles`: each file of the
    /// theme or its parent that exists, with its contents and its address
    /// under `site_url`. The first that would take them past
    /// [`EDITOR_STYLE_BYTES`] and those after it are left out.
    pub(crate) fn editor_styles(&self, site_url: &str) -> Vec<(Vec<u8>, String)> {
        let state = lock(&self.0);
        let Some(root) = state.folder.as_ref() else {
            return Vec::new();
        };
        let supported = state.supports.iter().any(|known| known == "editor-styles");
        let styles = state.editor_styles.iter().filter(|_| supported);
        let mut room = EDITOR_STYLE_BYTES;
        let mut found = Vec::new();
        for style in styles {
            let slug = asset_package(&state, &state.themes[0], style);
            let at = root.join(slug).join("public").join(style);
            let Ok(css) = hyscribe_ext::installed::read_at_most(&at, room as u64) else {
                continue;
            };
            let Some(left) = room.checked_sub(css.len()) else {
                break;
            };
            room = left;
            found.push((css, format!("{site_url}/wp-content/themes/{slug}/{style}")));
        }
        found
    }

    /// The `posts_per_page` option as the request's site stores it.
    pub(crate) fn posts_per_page(&self) -> Vec<u8> {
        lock(&self.0).posts_per_page.clone()
    }

    /// The active theme is an extension.
    pub(crate) fn classic(&self) {
        lock(&self.0).classic = true;
    }

    /// The request's query has `_locale=user`.
    pub(crate) fn ask_user_locale(&self) {
        lock(&self.0).user_locale = true;
    }

    /// Whether `determine_locale()` reads the user's locale for the query.
    pub(crate) fn user_locale(&self) -> bool {
        lock(&self.0).user_locale
    }

    /// `current_theme_supports( $feature, ...$args )`, its
    /// `current_theme_supports-{$feature}` filter not fired.
    fn supports(&self, args: &[Value]) -> Result<Value, String> {
        let (feature, kind) = match args {
            [feature] => (lossy(&feature.to_php_string()), None),
            [feature, Value::String(kind), ..] => (lossy(&feature.to_php_string()), Some(kind)),
            _ => return Err(UNSERVED.into()),
        };
        let (feature, kind) = match feature.as_str() {
            "custom-header-uploads" => ("custom-header", Some(&b"uploads"[..])),
            feature => (feature, kind.map(Vec::as_slice)),
        };
        let kind = kind.map(String::from_utf8_lossy);
        let state = lock(&self.0);
        let answer = match (&state.embedded, state.classic) {
            (Some(theme), _) => theme.supports(feature, kind.as_deref()),
            (None, true) => state.classic_supports(feature, kind.as_deref()),
            (None, false) => None,
        };
        answer.map(Value::Bool).ok_or(UNSERVED.into())
    }

    /// `current_theme_supports( 'html5', $kind )`.
    pub(crate) fn html5_supports(&self, kind: &str) -> bool {
        let asked = [Value::String(b"html5".to_vec()), Value::String(kind.into())];
        self.supports(&asked) == Ok(Value::Bool(true))
    }

    /// The request's links and reads (SDK 0.6) come from `site`.
    pub(crate) fn read_from(&self, site: &Arc<Site>) {
        lock(&self.0).site = Some((Arc::downgrade(site), Handle::current()));
    }

    /// The request's site, none in the Plugins screen's actions.
    pub(crate) fn site(&self) -> Option<Arc<Site>> {
        let site = lock(&self.0).site.clone();
        site.and_then(|(site, _)| site.upgrade())
    }

    /// Whether the page being rendered is no longer waited for.
    pub(super) fn page_expired(&self) -> bool {
        let page = lock(&self.0).page.clone();
        page.is_some_and(|page| !page.request_only && Instant::now() >= page.until)
    }

    /// The request's site, where one is read.
    pub(super) fn site_handle(&self) -> Result<(Arc<Site>, Handle), &'static str> {
        let site = lock(&self.0).site.clone();
        let (site, handle) = site.ok_or(NO_SITE)?;
        Ok((site.upgrade().ok_or(NO_SITE)?, handle))
    }

    /// `apply_filters( 'the_content', $post->post_content )` of post `id` as
    /// a REST request renders it, for a visitor: published, no password.
    pub(crate) fn the_content(&self, id: u64) -> Result<Option<Vec<u8>>, Unread> {
        self.reading(|site, reading| {
            let Some(post) = reading.post(id) else {
                return Ok(None);
            };
            if post_status(reading, &post) != "publish" || !post.password.is_empty() {
                return Err(Unread::Hidden(format!("a visitor does not see post {id}")));
            }
            let request = Request::default();
            // On a classic theme's page the content is one more of the page's.
            let page = lock(&self.0).page.clone();
            let of = page
                .as_deref()
                .and_then(|page| Some((page, page.head.as_ref()?)));
            let theme = match of {
                Some((_, (theme, _))) => theme.clone(),
                None => crate::content_theme(site, reading),
            };
            let mut rendering = Rendering::new(&theme, reading, &request);
            if let Some((page, _)) = of {
                lock(&page.progress).classic.resume(&mut rendering);
            }
            let rendered = hyscribe_render::global::kept(|| rendering.the_content(&post));
            if let Some((page, _)) = of {
                lock(&page.progress).classic.keep(&rendering);
            }
            Ok(Some(rendered))
        })
    }

    /// An `attachments` call (SDK 0.8) for a visitor.
    pub(crate) fn attachment(&self, call: &AttachmentCall) -> Result<Value, Unread> {
        self.reading(|site, reading| attachments::answer((site, reading), call))
    }

    /// `url_to_postid( $url )` for a visitor: 0 for no post, or for one
    /// found through the rules that a visitor does not see.
    pub(crate) fn url_to_postid(&self, url: &str) -> Result<u64, String> {
        let found = self.reading(|site, reading| {
            let named = reading
                .block_on(url_posts::url_to_postid(site, url))
                .map_err(unread)?;
            Ok(match named {
                Some(Named::Id(id)) => id,
                Some(Named::Post(post)) if post_status(reading, &post) == "publish" => post.id,
                _ => 0,
            })
        });
        found.map_err(|(Unread::Failed(why) | Unread::Hidden(why))| why)
    }

    /// `read` over the request's site as a visitor, whose first database
    /// error fails it.
    fn reading<T>(
        &self,
        read: impl FnOnce(&Arc<Site>, &Reads<'_>) -> Result<T, Unread>,
    ) -> Result<T, Unread> {
        let (site, handle) = self.site_handle().map_err(unread)?;
        tokio::task::block_in_place(|| {
            let reading = Reads::new(&site, handle);
            let answer = read(&site, &reading);
            reading.finish().map_err(unread)?;
            answer
        })
    }

    /// A link or a read of [`reads::NAMES`], as the page's viewer when one
    /// is rendering, else as a visitor.
    fn read(
        &self,
        name: &str,
        args: &[Value],
        readable: &(dyn Fn(&str) -> bool + Sync),
    ) -> Result<Value, String> {
        let viewer = lock(&self.0).viewer.clone();
        let (site, handle) = self.site_handle()?;
        tokio::task::block_in_place(|| {
            let mut reading = Reads::new(&site, handle);
            reading.read_as(viewer);
            let answer = match site_info::NAMES.contains(&name) {
                true => site_info::answer((&site, &reading), name, args),
                false => reads::answer((&site, &reading), name, args, readable),
            };
            reading.finish().map_err(super::failed)?;
            answer.map_err(String::from)
        })
    }

    /// The request is `admin-ajax.php`'s: `wp_doing_ajax()` is true.
    pub(crate) fn doing_ajax(&self) {
        lock(&self.0).ajax = true;
    }

    /// Whether the request is the admin's, where `is_admin()` is true.
    pub(crate) fn admin(&self) -> bool {
        lock(&self.0).admin
    }

    /// The admin's request shows no screen.
    pub(crate) fn takes_a_form(&self) {
        lock(&self.0).form = true;
    }

    /// Whether the request is for one of hs-admin's screens.
    pub(crate) fn screen(&self) -> bool {
        let state = lock(&self.0);
        state.admin && !state.form
    }

    /// The page's tags check `viewer`'s capabilities.
    pub(crate) fn view_as(&self, viewer: Option<Arc<Viewer>>) {
        lock(&self.0).viewer = viewer;
    }

    /// The scripts print core's data for `viewer`, the nonce and user of
    /// the logged in user, as on a block theme's page, whose reads stay a
    /// visitor's.
    pub(crate) fn print_as(&self, viewer: Option<Arc<Viewer>>) {
        lock(&self.0).printed_for = viewer;
    }

    /// `register_nav_menus( $locations )`: a location registered again keeps
    /// its place and takes the new description, as `array_merge()` does.
    fn nav_menus(&self, locations: &[(String, String)]) -> Result<Value, String> {
        {
            let menus = &mut lock(&self.0).menus;
            for (location, name) in locations {
                match menus.iter_mut().find(|(known, _)| known == location) {
                    Some((_, held)) => held.clone_from(name),
                    None => menus.push((location.clone(), name.clone())),
                }
            }
        }
        self.support("menus");
        Ok(Value::Null)
    }

    /// `register_sidebar( $args )`: its ID; a sidebar of an ID registered
    /// before replaces it in its place. It adds `widgets`.
    fn sidebar(&self, args: &Value) -> Result<Value, String> {
        let id = {
            let sidebars = &mut lock(&self.0).sidebars;
            let sidebar = Sidebar::registered(args, sidebars.len() + 1).ok_or(UNSERVED)?;
            let id = sidebar.id.clone();
            match sidebars.iter_mut().find(|known| known.id == id) {
                Some(known) => *known = sidebar,
                None => sidebars.push(sidebar),
            }
            id
        };
        self.support("widgets");
        Ok(Value::String(id))
    }

    /// `add_image_size( $name, $width, $height, $crop )`, which
    /// `set_post_thumbnail_size()` calls with `post-thumbnail`.
    fn image_size(
        &self,
        name: &str,
        (width, height): (u32, u32),
        crop: &Value,
    ) -> Result<Value, String> {
        let size = AddedSize {
            name: name.into(),
            width,
            height,
            crop: crop.clone(),
        };
        image_sizes::add(&mut lock(&self.0).image_sizes, size)
            .map_err(|why| why.why().to_string())?;
        Ok(Value::Null)
    }

    /// The sizes the theme added, in the order added.
    pub(crate) fn image_sizes(&self) -> Vec<AddedSize> {
        lock(&self.0).image_sizes.clone()
    }

    /// `add_theme_support( $feature )`, once.
    fn support(&self, feature: &str) {
        let supports = &mut lock(&self.0).supports;
        if !supports.iter().any(|known| known == feature) {
            supports.push(feature.into());
        }
    }

    /// `add_theme_support( $feature, $args )`: each key of `$args` that is
    /// set is supported too, as `feature/key`, and each value of a list, as
    /// `current_theme_supports( $feature, $value )` answers.
    fn support_with(&self, feature: &str, args: &[Value]) -> Result<Value, String> {
        self.support(feature);
        let given = args.first().and_then(Value::as_array).unwrap_or_default();
        for (key, value) in given.iter().filter(|(_, value)| !value.is_empty()) {
            let key = match key {
                Key::Int(_) => value.to_php_string(),
                Key::String(key) => key.clone(),
            };
            self.support(&format!("{feature}/{}", String::from_utf8_lossy(&key)));
        }
        lock(&self.0)
            .support_args
            .push((feature.into(), args.to_vec()));
        Ok(Value::Null)
    }

    /// `remove_theme_support( $feature )` of a classic theme: whether it was
    /// supported. Core keeps `editor-style`, `widgets` and `menus`; the
    /// custom header and background run more of core, not ported.
    fn remove_support(&self, feature: &str) -> Result<Value, String> {
        let mut state = lock(&self.0);
        let header = [
            "custom-header-uploads",
            "custom-header",
            "custom-background",
        ];
        if state.embedded.is_some() || header.contains(&feature) {
            return Err(UNSERVED.into());
        }
        let added = state.supports.iter().any(|known| known == feature);
        let kept = ["editor-style", "widgets", "menus"].contains(&feature);
        if kept || !(added || state.core_support(feature)) {
            return Ok(Value::Bool(false));
        }
        let within = format!("{feature}/");
        state
            .supports
            .retain(|known| known != feature && !known.starts_with(&within));
        state.support_args.retain(|(known, _)| known != feature);
        if CORE_SUPPORTS.contains(&feature) {
            state.removed.push(feature.into());
        }
        Ok(Value::Bool(true))
    }

    /// `wp_setup_widgets_block_editor()`, core's `after_setup_theme`
    /// callback at priority 1: the block widgets editor supported again.
    pub(crate) fn setup_widgets_block_editor(&self) {
        lock(&self.0)
            .removed
            .retain(|known| known != "widgets-block-editor");
    }

    /// `get_theme_support( $feature )`: false for a feature not supported,
    /// true for one added without arguments, else its last arguments.
    pub(crate) fn theme_support(&self, feature: &str) -> Value {
        let state = lock(&self.0);
        if !state.supports.iter().any(|known| known == feature) {
            return Value::Bool(state.classic && state.core_support(feature));
        }
        let added = state
            .support_args
            .iter()
            .rev()
            .find(|(known, _)| known == feature);
        match added {
            Some((_, args)) if !args.is_empty() => {
                let list = args.iter().enumerate();
                Value::Array(
                    list.map(|(at, arg)| (Key::Int(at as i64), arg.clone()))
                        .collect(),
                )
            }
            _ => Value::Bool(true),
        }
    }

    /// `$_wp_theme_features` once the site is loaded: each feature the theme
    /// and core support, with what `get_theme_support()` answers for it.
    /// `theme_json` is whether the theme has one, for which core adds
    /// `block-templates`.
    pub(crate) fn features(&self, theme_json: bool) -> Vec<(String, Value)> {
        let own = {
            let state = lock(&self.0);
            let core = CORE_SUPPORTS.into_iter();
            let core = core.filter(|feature| state.core_support(feature));
            let mut own: Vec<String> = core.map(String::from).collect();
            // `feature/value` names what the arguments of a feature list.
            let added = state.supports.iter().filter(|name| !name.contains('/'));
            for name in added {
                if !own.contains(name) {
                    own.push(name.clone());
                }
            }
            if theme_json && !own.iter().any(|name| name == "block-templates") {
                own.push("block-templates".into());
            }
            own
        };
        let answered = own.into_iter().filter_map(|name| {
            let value = self.feature(&name)?;
            Some((name, value))
        });
        answered.collect()
    }

    /// `get_theme_support( $feature )` of a supported `feature`, its calls
    /// merged and core's defaults added as `add_theme_support()` does; none
    /// where it refuses the arguments.
    fn feature(&self, feature: &str) -> Option<Value> {
        let given = {
            let state = lock(&self.0);
            let of = |(known, args): &(String, Vec<Value>)| {
                (known == feature).then(|| args.first().cloned())
            };
            state.support_args.iter().filter_map(of).collect::<Vec<_>>()
        };
        let listed = |value: &Option<Value>| {
            let items = value.as_ref().and_then(Value::as_array);
            items.map(|items| {
                items
                    .iter()
                    .map(|(_, item)| item.clone())
                    .collect::<Vec<_>>()
            })
        };
        let first = |entries: Vec<(Key, Value)>| {
            Some(Value::Array(vec![(Key::Int(0), Value::Array(entries))]))
        };
        let list = |items: Vec<Value>| first((0..).map(Key::Int).zip(items).collect());
        let text = |text: &str| Value::String(text.as_bytes().to_vec());
        match feature {
            "post-thumbnails" if given.iter().all(Option::is_some) && !given.is_empty() => {
                let mut types: Vec<Value> = Vec::new();
                for item in given.iter().filter_map(listed).flatten() {
                    if !types.contains(&item) {
                        types.push(item);
                    }
                }
                list(types)
            }
            "post-thumbnails" => Some(Value::Bool(true)),
            "post-formats" => {
                let declared = given.iter().rev().find_map(listed)?.into_iter();
                let known = |format: &Value| {
                    let format = lossy(&format.to_php_string());
                    format != "standard" && POST_FORMATS.contains(&format.as_str())
                };
                list(declared.filter(known).collect())
            }
            "html5" => {
                let mut types = Vec::new();
                for call in &given {
                    match call {
                        Some(value) if !value.is_empty() => {
                            types.extend(listed(call).unwrap_or_default());
                        }
                        _ => {
                            types.extend(["comment-list", "comment-form", "search-form"].map(text))
                        }
                    }
                }
                (!types.is_empty()).then(|| list(types))?
            }
            "custom-logo" => {
                let args = given.last().cloned().flatten();
                let args = args.unwrap_or_else(|| Value::Array(Vec::new()));
                let own = |name: &str| args.get_str(name).cloned();
                let sized = [own("width"), own("height")];
                let flexible = sized
                    .iter()
                    .all(|size| size.as_ref().is_none_or(|size| *size == Value::Null));
                let [width, height] = sized.map(Option::unwrap_or_default);
                let flex = |name: &str| {
                    let given = own(name).filter(|_| !flexible);
                    given.unwrap_or(Value::Bool(flexible))
                };
                let unlink = own("unlink-homepage-logo").unwrap_or(Value::Bool(false));
                let named = |(name, value): (&str, Value)| (Key::String(name.into()), value);
                let args = [
                    ("width", width),
                    ("height", height),
                    ("flex-width", flex("flex-width")),
                    ("flex-height", flex("flex-height")),
                    (
                        "header-text",
                        own("header-text").unwrap_or_else(|| text("")),
                    ),
                    ("unlink-homepage-logo", unlink),
                ];
                first(args.map(named).to_vec())
            }
            "custom-header" => first(lock(&self.0).header_support()?),
            "custom-background" => first(lock(&self.0).background_support()),
            _ => Some(self.theme_support(feature)),
        }
    }

    /// The active theme's `call`, answered from the request's state. The
    /// menu locations, editor styles and content width are taken as PHP
    /// takes them, adding the features PHP adds; what reads the content
    /// width (embeds) follows with its port.
    pub(crate) fn answer(&self, call: &ThemeCall) -> Result<Value, String> {
        let page = lock(&self.0).page.clone();
        let printing = matches!(call, ThemeCall::Print(..) | ThemeCall::Part(..));
        // The request's own page prints nothing: no template renders on it.
        if printing && page.is_some_and(|page| page.request_only) {
            return Err(NO_PAGE.into());
        }
        match call {
            ThemeCall::AddSupport(feature, args) => self.support_with(feature, args),
            ThemeCall::RemoveSupport(feature) => self.remove_support(feature),
            ThemeCall::NavMenus(locations) => self.nav_menus(locations),
            ThemeCall::Sidebar(args) => self.sidebar(args),
            ThemeCall::ImageSize(name, width, height, crop) => {
                self.image_size(name, (*width, *height), crop)
            }
            ThemeCall::ThumbnailSize(width, height, crop) => {
                self.image_size("post-thumbnail", (*width, *height), crop)
            }
            ThemeCall::EditorStyle(files) => {
                self.support("editor-style");
                let named = &mut lock(&self.0).editor_styles;
                let room = EDITOR_STYLES.saturating_sub(named.len());
                named.extend(files.iter().take(room).cloned());
                Ok(Value::Null)
            }
            ThemeCall::ContentWidth(_) => Ok(Value::Null),
            ThemeCall::GetMod(name, default) => self.with_mods(&mut |mods, reads| {
                let default = default.clone().unwrap_or(Value::Bool(false));
                mods.get(reads, name, default)
            }),
            ThemeCall::Get(name, args) if name == "get_theme_mods" && args.is_empty() => {
                self.with_mods(&mut |mods, _| Ok(Value::Array(mods.entries().to_vec())))
            }
            ThemeCall::Conditional(name, args) if name == "is_admin" && args.is_empty() => {
                Ok(Value::Bool(self.admin()))
            }
            ThemeCall::Get(name, args) if name == "wp_registered_sidebars" && args.is_empty() => {
                Ok(registered_sidebars(&lock(&self.0).sidebars))
            }
            ThemeCall::HavePosts => self.on_page(&|classic, _, shared| {
                Ok(Value::Bool(classic.have_posts(&shared.request)))
            }),
            ThemeCall::ThePost => self.on_page(&|classic, _, _| {
                classic.the_post();
                Ok(Value::Null)
            }),
            ThemeCall::RewindPosts => self.on_page(&|classic, _, _| {
                classic.rewind_posts();
                Ok(Value::Null)
            }),
            ThemeCall::ResetPostdata => self.on_page(&|classic, _, shared| {
                classic.reset_postdata(&shared.request);
                Ok(Value::Null)
            }),
            ThemeCall::InTheLoop => {
                self.on_page(&|classic, _, _| Ok(Value::Bool(classic.in_the_loop())))
            }
            ThemeCall::Conditional(name, args) => {
                self.tag(&|classic, scope| classic.is(scope, name, args).map(Value::Bool))
            }
            ThemeCall::Print(name, args) if args.is_empty() && name == "wp_head" => {
                self.printed(true)
            }
            ThemeCall::Print(name, args) if args.is_empty() && name == "wp_footer" => {
                self.printed(false)
            }
            ThemeCall::Print(name, args) => {
                self.tag(&|classic, scope| classic.print(scope, (name, args)).map(Value::String))
            }
            ThemeCall::Get(name, args) => {
                self.tag(&|classic, scope| classic.get(scope, name, args))
            }
            ThemeCall::Part(kind, slug, name, args) => {
                self.on_page(&|_, _, shared| Ok(part(&shared.files, (*kind, slug, name, args))))
            }
            _ => Err(UNSERVED.to_string()),
        }
    }

    /// The theme's mods over `site`, read once: what the request has
    /// written holds after. None for mods that cannot be read, as those kept
    /// under the theme's name.
    fn held(&self, site: &Site, reads: &Reads<'_>) -> Option<Mods> {
        if let Some(mods) = lock(&self.0).mods.clone() {
            return Some(mods);
        }
        let theme = (site.option("template"), site.option("stylesheet"));
        let read = Mods::read(reads, (&theme.0, &theme.1)).ok()?;
        Some(lock(&self.0).mods.get_or_insert(read).clone())
    }

    /// The site the mods are read from: the page's, else the request's.
    fn mods_site(&self) -> Result<(Arc<Site>, Handle), &'static str> {
        let page = lock(&self.0).page.clone();
        match page {
            Some(page) => Ok((page.site.clone(), page.handle.clone())),
            None => self.site_handle(),
        }
    }

    /// `answer` over the theme's mods, read with the site; no lock is held
    /// while it runs, as the filters it fires may call back.
    fn with_mods<T>(
        &self,
        answer: &mut dyn FnMut(&Mods, &Reads<'_>) -> Result<T, Unserved>,
    ) -> Result<T, String> {
        let (site, handle) = self.mods_site()?;
        tokio::task::block_in_place(|| {
            let reads = Reads::new(&site, handle);
            let answered = match self.held(&site, &reads) {
                Some(mods) => answer(&mods, &reads),
                None => Err(Unserved),
            };
            reads.finish().map_err(super::failed)?;
            answered.map_err(|Unserved| UNSERVED.to_string())
        })
    }

    /// `set_theme_mod()` or `remove_theme_mod()` of `call`, `write` writing
    /// the mods PHP writes; the request's mods are what was written.
    pub(crate) fn write_mod(
        &self,
        call: &ThemeCall,
        write: ModsWriter<'_>,
    ) -> Result<Value, String> {
        let logo = lock(&self.0)
            .supports
            .iter()
            .any(|known| known == "custom-logo");
        let changed = self.with_mods(&mut |mods, reads| {
            let entries = match call {
                ThemeCall::SetMod(name, value) => Some(mods.set(name, value.clone())?),
                ThemeCall::RemoveMod(name) => mods.remove(name, logo)?,
                _ => return Err(Unserved),
            };
            let Some(entries) = entries else {
                return Ok(None);
            };
            // Removing the last, PHP names the theme by `current_theme`,
            // without it from its headers, which are not read.
            let name = match entries.is_empty() {
                true => reads.option("current_theme").ok_or(Unserved)?,
                false => Vec::new(),
            };
            let stylesheet = reads.option("stylesheet").unwrap_or_default();
            Ok(Some((mods.clone(), entries, name, stylesheet)))
        })?;
        let Some((mut mods, entries, name, stylesheet)) = changed else {
            return Ok(Value::Bool(false));
        };
        let (stylesheet, name) = (lossy(&stylesheet), lossy(&name));
        let written = write(&stylesheet, &name, &entries)?;
        mods.written(entries);
        lock(&self.0).mods = Some(mods);
        Ok(Value::Bool(
            written || matches!(call, ThemeCall::RemoveMod(_)),
        ))
    }

    /// `tag` over the page being rendered, its loop's place kept after;
    /// one instance, so the coverage of its paths is counted together.
    fn on_page(
        &self,
        tag: &dyn Fn(&mut Classic, &Reads<'_>, &Page) -> Result<Value, Unserved>,
    ) -> Result<Value, String> {
        let page = lock(&self.0).page.clone().ok_or(NO_PAGE)?;
        let mut classic = lock(&page.progress).classic.clone();
        let mut reads = Reads::new(&page.site, page.handle.clone());
        reads.wait_until(page.until);
        reads.read_page_as(page.viewer.clone());
        reads.with_theme(self);
        let answer = tag(&mut classic, &reads, &page);
        let failed = reads.finish().err();
        let mut progress = lock(&page.progress);
        progress.classic = classic;
        match failed {
            // The request's own page fails nothing: the call fails instead.
            Some(failed) if page.request_only => return Err(failed.to_string()),
            Some(failed) => {
                progress.error.get_or_insert(failed);
            }
            None => {}
        }
        answer.map_err(|Unserved| UNSERVED.to_string())
    }

    /// A tag that prints or answers a value, over the page being rendered.
    fn tag(
        &self,
        tag: &dyn Fn(&mut Classic, &Scope<'_>) -> Result<Value, Unserved>,
    ) -> Result<Value, String> {
        let (supports, menus, sidebars, defaults) = {
            let state = lock(&self.0);
            let registered = (state.locations(), state.sidebars.clone());
            let defaults =
                ["default-color", "default-image"].map(|key| state.background_default(key));
            (state.supports.clone(), registered.0, registered.1, defaults)
        };
        let supported = |feature: &str| supports.iter().any(|s| s == feature);
        self.on_page(&|classic, reads, shared| {
            let has_template = |file: &str| shared.files.iter().any(|known| known.file == file);
            let background = || {
                if !supported("custom-background") {
                    return Ok(false);
                }
                let mods = self.held(&shared.site, reads).ok_or(Unserved)?;
                let [color, image] = defaults.clone();
                mods.custom_background(reads, (color, image))
            };
            let scope = Scope {
                theme: shared.theme(),
                site: reads,
                request: &shared.request,
                supports: &supported,
                menus: &menus,
                sidebars: &sidebars,
                has_template: &has_template,
                custom_background: &background,
            };
            tag(classic, &scope)
        })
    }

    /// `wp_head()` or `wp_footer()` of the page, for a theme with a
    /// `theme.json`; no lock is held while it runs.
    fn printed(&self, head: bool) -> Result<Value, String> {
        let page = lock(&self.0).page.clone().ok_or(NO_PAGE)?;
        let (theme, title) = page.head.as_ref().ok_or(UNSERVED)?;
        let supports = lock(&self.0).supports.clone();
        let supported = |feature: &str| supports.iter().any(|s| s == feature);
        let mut reads = Reads::new(&page.site, page.handle.clone());
        reads.wait_until(page.until);
        reads.read_page_as(page.viewer.clone());
        reads.with_theme(self);
        let stylesheet = page.site.option("stylesheet");
        let (content_styles, block_supports) = {
            let classic = &lock(&page.progress).classic;
            (classic.block_styles().to_vec(), classic.block_supports())
        };
        let classic = ClassicPage {
            theme,
            global: theme.global_styles(),
            site: &reads,
            request: &page.request,
            title,
            supports: &supported,
            stylesheet: &stylesheet,
            enqueued: &page.enqueued,
            hole: &page.hole,
            body_opened: lock(&page.progress).classic.body_opened(),
            content_styles: &content_styles,
            block_supports: &block_supports,
        };
        let printed = if head {
            classic.wp_head()
        } else {
            classic.wp_footer()
        };
        let failed = reads.finish().err();
        let mut progress = lock(&page.progress);
        progress.error = progress.error.take().or(failed);
        drop(progress);
        Ok(Value::String(printed))
    }

    /// `wp_register_style()` of the extension `slug`, or
    /// `wp_register_script()` with `in_footer`.
    pub(crate) fn register_asset(&self, slug: &str, asset: &Asset) -> Result<(), String> {
        let mut state = lock(&self.0);
        if state.admin {
            if asset.kind == AssetKind::Style && !asset.deps.is_empty() {
                return Err(UNSERVED.into());
            }
            let call = AdminAsset::Register(slug.into(), asset.clone());
            state.admin_assets.push(call);
            return Ok(());
        }
        if asset.kind == AssetKind::Style {
            // `wp_register_style()` of a handle already registered keeps the
            // first and answers false, which the SDK call cannot say.
            if !state.assets.iter().any(|(_, a)| a.handle == asset.handle) {
                state.assets.push((slug.into(), asset.clone()));
            }
            return Ok(());
        }
        let footer = match asset.placement.as_str() {
            "true" => true,
            "" | "false" => false,
            _ => return Err(UNSERVED.into()),
        };
        if state.scripts.needs_itself(&asset.handle, &asset.deps) {
            return Err(format!("{} would need itself", asset.handle));
        }
        let src = asset_url(&state, slug, &asset.src);
        let version = asset.version.as_deref().unwrap_or_default();
        let scripts = &mut state.scripts;
        scripts.register_script(&asset.handle, &src, &asset.deps, version);
        // `_wp_scripts_add_args_data()`, for a handle registered before too.
        if footer {
            scripts.add_script_data(&asset.handle, "group", "1");
        }
        Ok(())
    }

    /// `wp_enqueue_style()` of a style an extension registered, the styles
    /// it needs before it, or `wp_enqueue_script()`; as in PHP, a handle no
    /// one registered prints nothing.
    pub(crate) fn enqueue(&self, kind: AssetKind, handle: &str) -> Result<(), String> {
        let mut state = lock(&self.0);
        if state.admin {
            state
                .admin_assets
                .push(AdminAsset::Enqueue(kind, handle.into()));
            return Ok(());
        }
        let page = state.page.clone().filter(|page| !page.request_only);
        let page = page.ok_or(NO_PAGE)?;
        if kind == AssetKind::Script {
            state.scripts.enqueue_script(handle);
            return Ok(());
        }
        let chain = style_chain(&state.assets, handle)?;
        let siteurl = page.site.option("siteurl");
        let links: Vec<Link> = chain
            .into_iter()
            .map(|(slug, asset)| {
                let after = state.inline.iter().filter(|(h, _)| *h == asset.handle);
                // A style with no `src` is only its inline code.
                let href = match asset.src.is_empty() {
                    true => String::new(),
                    false => format!("{siteurl}{}", asset_url(&state, &slug, &asset.src)),
                };
                Link {
                    after: after.map(|(_, css)| css.clone()).collect(),
                    href,
                    handle: asset.handle,
                    version: asset.version,
                    // `wp_register_style()`'s default.
                    media: Some(asset.placement)
                        .filter(|m| !m.is_empty())
                        .unwrap_or("all".into()),
                }
            })
            .collect();
        drop(state);
        let mut enqueued = lock(&page.enqueued);
        links
            .into_iter()
            .for_each(|link| enqueued.enqueue_style(link));
        Ok(())
    }

    /// `wp_script_add_data()` of an extension's `strategy` or
    /// `fetchpriority`, or `wp_style_add_data()` of a style's `rtl` or
    /// `suffix`, which change nothing on a left to right site.
    pub(crate) fn add_data(
        &self,
        kind: AssetKind,
        handle: &str,
        (key, value): (&str, &str),
    ) -> Result<bool, String> {
        let mut state = lock(&self.0);
        match (kind, key) {
            (AssetKind::Script, "strategy" | "fetchpriority") if state.admin => {
                let call = AdminAsset::Data(handle.into(), key.into(), value.into());
                state.admin_assets.push(call);
                Ok(true)
            }
            (AssetKind::Script, "strategy" | "fetchpriority") => {
                Ok(state.scripts.add_script_data(handle, key, value))
            }
            (AssetKind::Script, "module_dependencies") => {
                let list = hyscribe_phpser::json_decode(value.as_bytes());
                let list = list.ok_or_else(|| "module_dependencies is a JSON list".to_string())?;
                if state.admin {
                    let call = AdminAsset::Data(handle.into(), key.into(), value.into());
                    state.admin_assets.push(call);
                    return Ok(list.as_array().is_some());
                }
                Ok(state.scripts.set_module_dependencies(handle, &list))
            }
            (AssetKind::Style, "rtl" | "suffix") => {
                Ok(state.assets.iter().any(|(_, a)| a.handle == handle))
            }
            _ => Err(UNSERVED.into()),
        }
    }

    /// `wp_register_script_module()` of the extension `slug`: the first
    /// registration of an id stays, as in PHP, and a request registers at
    /// most [`MODULES`].
    pub(crate) fn register_module(&self, slug: &str, module: &ScriptModule) -> Result<(), String> {
        let mut state = lock(&self.0);
        if state.modules.iter().any(|known| known.id == module.id) {
            return Ok(());
        }
        if state.modules.len() >= MODULES {
            return Err(format!("at most {MODULES} script modules are registered"));
        }
        let folder = folder(&state.themes, slug);
        let src = match module.src.as_str() {
            "" => String::new(),
            src => format!("/wp-content/{folder}/{slug}/{src}"),
        };
        state.modules.push(ScriptModule {
            src,
            ..module.clone()
        });
        Ok(())
    }

    /// `wp_enqueue_script_module( $id )`, of a module registered or not (an
    /// unregistered one prints nothing, as in PHP).
    pub(crate) fn enqueue_module(&self, id: &str) -> Result<(), String> {
        let mut state = lock(&self.0);
        if !state.admin && state.page.as_ref().is_none_or(|page| page.request_only) {
            return Err(NO_PAGE.into());
        }
        if !state.module_queue.iter().any(|queued| queued == id) {
            if state.module_queue.len() >= MODULES {
                return Err(format!("at most {MODULES} script modules are enqueued"));
            }
            state.module_queue.push(id.into());
        }
        Ok(())
    }

    /// What the extensions did with script modules, for the page's head and
    /// footer.
    pub(crate) fn modules(&self) -> ExtensionModules {
        let state = lock(&self.0);
        let registered = state.modules.iter().map(|module| {
            let version = match &module.version {
                None => Value::Bool(false),
                Some(version) if version.is_empty() => Value::Null,
                Some(version) => Value::String(version.clone().into_bytes()),
            };
            hyscribe_render::site::ScriptModule {
                id: module.id.clone(),
                src: module.src.clone(),
                version,
                dependencies: (module.deps.iter())
                    .map(|(id, dynamic)| (id.clone(), import_kind(*dynamic).into()))
                    .collect(),
                in_footer: module.in_footer,
                fetchpriority: module.fetchpriority.clone(),
            }
        });
        ExtensionModules {
            registered: registered.collect(),
            queue: state.module_queue.clone(),
            imports: state.scripts.module_dependencies(),
        }
    }

    /// The script modules the extensions registered and enqueued on an
    /// hs-admin screen, which prints them in its footer: the modules, and
    /// the ids queued.
    pub(crate) fn admin_modules(&self) -> (Vec<PageModule>, Vec<String>) {
        let state = lock(&self.0);
        let own = state.modules.iter().map(|module| PageModule {
            id: module.id.clone(),
            src: module.src.clone(),
            version: module.version.clone(),
            dependencies: (module.deps.iter())
                .map(|(id, dynamic)| (id.clone(), import_kind(*dynamic).into()))
                .collect(),
            data: None,
            fetchpriority: module.fetchpriority.clone(),
        });
        (own.collect(), state.module_queue.clone())
    }

    /// `wp_interactivity_state()` or `wp_interactivity_config()` of a store
    /// of an extension: `data` merged into it as `array_replace_recursive()`
    /// merges it, the store after. A page that renders holds at most
    /// [`STORE_BYTES`] of both.
    pub(crate) fn seed(
        &self,
        store: Store,
        namespace: &str,
        data: Option<Value>,
    ) -> Result<Value, String> {
        let mut state = lock(&self.0);
        if state.admin {
            return Err(UNSERVED.into());
        }
        if state.page.as_ref().is_none_or(|page| page.request_only) {
            return Err(NO_PAGE.into());
        }
        let key = Key::from_php_string(namespace.as_bytes().to_vec());
        let (mine, other) = match store {
            Store::State => (&state.stores.state, &state.stores.config),
            Store::Config => (&state.stores.config, &state.stores.state),
        };
        let held = |entries: &[(Key, Value)]| {
            let found = entries.iter().find(|(name, _)| *name == key);
            found.map_or_else(|| Value::Array(Vec::new()), |(_, held)| held.clone())
        };
        let Some(Value::Array(data)) = data else {
            return Ok(held(mine));
        };
        let merged = merge_store(mine.clone(), namespace, data);
        let size = |entries: &[(Key, Value)]| {
            let json = hyscribe_phpser::json_encode(&Value::Array(entries.to_vec()));
            json.map_or(usize::MAX, |json| json.len())
        };
        if size(&merged).saturating_add(size(other)) > STORE_BYTES {
            return Err(format!(
                "a page holds at most {STORE_BYTES} bytes of interactivity state and configuration"
            ));
        }
        let answer = held(&merged);
        match store {
            Store::State => state.stores.state = merged,
            Store::Config => state.stores.config = merged,
        }
        Ok(answer)
    }

    /// What the extensions seeded the Interactivity API with, for the
    /// page's directives and its data.
    pub(crate) fn seeded(&self) -> Interactivity {
        lock(&self.0).stores.clone()
    }

    /// `wp_set_script_translations()` of a script an extension registered,
    /// on an English site, where PHP loads no translation file either.
    pub(crate) fn set_script_translations(&self, handle: &str) -> Result<bool, String> {
        let mut state = lock(&self.0);
        let translated = state
            .english
            .then(|| state.scripts.set_script_translations(handle));
        translated.flatten().ok_or(UNSERVED.into())
    }

    /// `wp_print_head_scripts()` or `wp_print_footer_scripts()` of the
    /// extensions' scripts, after the core scripts the page printed.
    pub(crate) fn print_scripts(&self, footer: bool, printed: &[String]) -> Vec<u8> {
        let Some(page) = lock(&self.0).page.clone() else {
            return Vec::new();
        };
        // The viewer's own nonce and user in core's script data, as PHP
        // prints them for the current user: a visitor's are user 0's.
        let mut urls = LoginReads::new(&page.site, page.handle.clone(), crate::now());
        let viewer = page
            .viewer
            .clone()
            .or_else(|| lock(&self.0).printed_for.clone());
        let user = viewer.as_ref().map_or(0, |viewer| viewer.seen.user);
        if let Some(viewer) = &viewer {
            urls.act_as(user, viewer.token.clone());
        }
        let mut state = lock(&self.0);
        let scripts = &mut state.scripts;
        scripts.set_current_user(user);
        scripts.scripts_done(printed);
        if footer {
            scripts.print_footer_scripts(&urls)
        } else {
            scripts.print_head_scripts(&urls)
        }
    }

    /// The extensions' asset calls on an hs-admin screen, those of their
    /// `styles` or their scripts, made on `assets`: their files under
    /// `plugins/` or `themes/`.
    pub(crate) fn admin_assets(&self, assets: &mut Assets, styles: bool) {
        let state = lock(&self.0);
        let wanted = if styles {
            AssetKind::Style
        } else {
            AssetKind::Script
        };
        for call in state
            .admin_assets
            .iter()
            .filter(|call| call.kind() == wanted)
        {
            match call {
                AdminAsset::Register(slug, asset) => {
                    let src = asset_url(&state, slug, &asset.src);
                    let version = asset.version.as_deref().unwrap_or_default();
                    if asset.kind == AssetKind::Style {
                        assets.register_style(&asset.handle, &src, version);
                        continue;
                    }
                    assets.register_script(&asset.handle, &src, &asset.deps, version);
                    if asset.placement == "true" {
                        assets.add_script_data(&asset.handle, "group", "1");
                    }
                }
                AdminAsset::Enqueue(AssetKind::Style, handle) => assets.enqueue_style(handle),
                AdminAsset::Enqueue(AssetKind::Script, handle) => assets.enqueue_script(handle),
                AdminAsset::Inline(AssetKind::Script, handle, data, before) => {
                    let position = if *before { "before" } else { "after" };
                    assets.add_inline_script(handle, position, data);
                }
                AdminAsset::Inline(AssetKind::Style, handle, data, _) => {
                    let css = Value::String(without_tags(data, "style").into_bytes());
                    let after = Value::Array(vec![(Key::Int(0), css)]);
                    assets.set_style_data(handle, "after", after);
                }
                AdminAsset::Data(handle, key, value) if key == "module_dependencies" => {
                    let list = hyscribe_phpser::json_decode(value.as_bytes());
                    assets.set_module_dependencies(handle, &list.unwrap_or(Value::Null));
                }
                AdminAsset::Data(handle, key, value) => {
                    assets.add_script_data(handle, key, value);
                }
                AdminAsset::Helper(call) => drop(helper(assets, call)),
            }
        }
    }

    /// `wp_enqueue_media()` of an extension on an hs-admin screen (SDK 0.9):
    /// the styles and scripts it enqueues, in its order among the extension's
    /// own, and the post it was given for the screen to print the settings;
    /// once a request, as PHP's `did_action()` guard.
    pub(crate) fn enqueue_media(&self, post: Option<u64>) -> Result<(), String> {
        let mut state = lock(&self.0);
        if !state.admin {
            return Err(NO_SCREEN.into());
        }
        if state.media.is_some() {
            return Ok(());
        }
        state.media = Some(post);
        let styles = hyscribe_admin::media::MEDIA_STYLES
            .iter()
            .map(|handle| AdminAsset::Enqueue(AssetKind::Style, (*handle).into()));
        let scripts = hyscribe_admin::media::MEDIA_SCRIPTS
            .iter()
            .map(|handle| AdminAsset::Enqueue(AssetKind::Script, (*handle).into()));
        state.admin_assets.extend(styles.chain(scripts));
        Ok(())
    }

    /// The post the extensions' `wp_enqueue_media()` was given: none when
    /// no extension called it.
    pub(crate) fn media(&self) -> Option<Option<u64>> {
        lock(&self.0).media
    }

    /// An extension's asset helper (SDK 0.8): on an hs-admin screen kept to
    /// replay, where `wp_*_is()` is not served; on a page, the scripts'
    /// queue and the extensions' own styles.
    pub(crate) fn asset_call(&self, call: &AssetCall) -> Result<Value, String> {
        let mut state = lock(&self.0);
        match call {
            AssetCall::Is(..) if state.admin => Err(UNSERVED.into()),
            call if state.admin => {
                state.admin_assets.push(AdminAsset::Helper(call.clone()));
                Ok(Value::Bool(true))
            }
            AssetCall::Localize(..)
            | AssetCall::Dequeue(AssetKind::Script, _)
            | AssetCall::Deregister(AssetKind::Script, _)
            | AssetCall::Is(AssetKind::Script, ..) => helper(&mut state.scripts, call),
            AssetCall::Dequeue(AssetKind::Style, handle) => {
                if let Some(page) = &state.page {
                    lock(&page.enqueued).dequeue_style(handle);
                }
                Ok(Value::Null)
            }
            AssetCall::Deregister(AssetKind::Style, handle) => {
                let before = state.assets.len();
                state.assets.retain(|(_, asset)| asset.handle != *handle);
                match state.assets.len() < before {
                    true => Ok(Value::Null),
                    false => Err(UNSERVED.into()),
                }
            }
            AssetCall::Is(AssetKind::Style, handle, status) => {
                let registered = || {
                    state
                        .assets
                        .iter()
                        .any(|(_, asset)| asset.handle == *handle)
                };
                let enqueued = || {
                    state
                        .page
                        .as_ref()
                        .is_some_and(|page| lock(&page.enqueued).is_enqueued(handle))
                };
                match status.as_str() {
                    "registered" => Ok(Value::Bool(registered())),
                    "enqueued" | "queue" => Ok(Value::Bool(enqueued())),
                    _ => Err(UNSERVED.into()),
                }
            }
        }
    }

    /// The stylesheets the extensions enqueued on the page, in order.
    pub(crate) fn styles(&self) -> Vec<Link> {
        let page = lock(&self.0).page.clone();
        page.map(|page| lock(&page.enqueued).links())
            .unwrap_or_default()
    }

    /// An extension's `context` call (SDK 0.6) on the page being rendered,
    /// a post read only of a type `readable` accepts: the conditional tags
    /// and values as the theme's tags answer them, and the functions that
    /// read the site; `strip_shortcodes()` on any page.
    pub(crate) fn context(
        &self,
        call: &ContextCall,
        readable: &(dyn Fn(&str) -> bool + Sync),
    ) -> Result<Value, String> {
        let looping = |name: &str| ["in_the_loop", "get_the_ID"].contains(&name);
        let looped = match call {
            ContextCall::Conditional(name, _) | ContextCall::Get(name, _) if looping(name) => {
                self.looped(name)
            }
            _ => None,
        };
        if let Some(looped) = looped {
            return looped;
        }
        match call {
            ContextCall::StripShortcodes(content, tags) => {
                let own = tags.iter().map(String::as_bytes);
                let tags: Vec<&[u8]> = CORE_SHORTCODE_TAGS.iter().copied().chain(own).collect();
                Ok(Value::String(strip_shortcodes(content, &tags)))
            }
            ContextCall::Conditional(name, args) if name == "current_theme_supports" => {
                self.supports(args)
            }
            ContextCall::Conditional(name, args) if args.is_empty() && name == "is_ssl" => {
                let site = self.site().ok_or(NO_SITE)?;
                Ok(Value::Bool(crate::login::is_ssl(&site)))
            }
            ContextCall::Conditional(name, args)
                if args.is_empty() && REQUEST.contains(&name.as_str()) =>
            {
                let state = lock(&self.0);
                Ok(Value::Bool(match name.as_str() {
                    "is_admin" | "is_blog_admin" => state.admin,
                    "wp_doing_ajax" => state.ajax,
                    // Cron runs no extension's events, a single site has no network.
                    _ => false,
                }))
            }
            ContextCall::Conditional(name, args) if CONDITIONALS.contains(&name.as_str()) => {
                self.answer(&ThemeCall::Conditional(name.clone(), args.clone()))
            }
            ContextCall::Get(name, args) if VALUES.contains(&name.as_str()) => {
                self.answer(&ThemeCall::Get(name.clone(), args.clone()))
            }
            ContextCall::Get(name, args)
                if reads::NAMES.contains(&name.as_str())
                    || site_info::NAMES.contains(&name.as_str()) =>
            {
                self.read(name, args, readable)
            }
            ContextCall::Get(name, args) if helpers::NAMES.contains(&name.as_str()) => {
                let site = self.site().ok_or(NO_SITE)?;
                helpers::answer(&site, name, args).map_err(String::from)
            }
            ContextCall::Get(name, args) if urls::NAMES.contains(&name.as_str()) => {
                let site = self.site().ok_or(NO_SITE)?;
                urls::answer(&site, name, args).map_err(String::from)
            }
            ContextCall::Get(name, args) => self.site_value(name, args, readable),
            ContextCall::Conditional(..) | ContextCall::Hash(..) => Err(UNSERVED.into()),
        }
    }

    /// `in_the_loop()` or `get_the_ID()` where a rendering has the global
    /// post rather than the page: a block template or a feed rendering,
    /// or a REST request's content. None where the page answers.
    fn looped(&self, name: &str) -> Option<Result<Value, String>> {
        let page = lock(&self.0).page.clone();
        let blocks = page.as_ref().is_some_and(|page| *lock(&page.blocks));
        if page.is_some_and(|page| !page.request_only) && !blocks {
            return None;
        }
        let Some(global) = hyscribe_render::global::global() else {
            return blocks.then(|| Err(IN_BLOCKS.into()));
        };
        Some(Ok(match name {
            "in_the_loop" => Value::Bool(global.in_the_loop),
            _ => global
                .post
                .map_or(Value::Bool(false), |id| Value::Int(id as i64)),
        }))
    }

    /// `get_the_excerpt( $post )`, `wp_hash( $data )` and `get_avatar_url()`
    /// on the page being rendered, read only.
    fn site_value(
        &self,
        name: &str,
        args: &[Value],
        readable: &(dyn Fn(&str) -> bool + Sync),
    ) -> Result<Value, String> {
        self.on_page(&|_, reads, page| {
            let answer = match (name, args) {
                ("get_the_excerpt", [id]) => {
                    let id = u64::try_from(id.to_int()).map_err(|_| Unserved)?;
                    let post = reads.post(id).filter(|post| readable(&post.post_type));
                    the_excerpt(&page.site.theme, reads, &post.ok_or(Unserved)?)
                }
                // The `auth` scheme only: those of the login cookies and
                // nonces are never an extension's (ADR 0022).
                ("wp_hash", [data] | [data, Value::String(_)])
                    if args.get(1).is_none_or(|s| s.to_php_string() == b"auth") =>
                {
                    let hash = reads.wp_hash(&data.to_php_string()).ok_or(Unserved)?;
                    hash.into_bytes()
                }
                ("get_avatar_url", [who] | [who, Value::Array(_)]) => {
                    let entries = match args.get(1) {
                        Some(Value::Array(entries)) => entries.as_slice(),
                        _ => &[],
                    };
                    let size = avatar_size(entries)?;
                    let option = |name: &str| reads.option(name);
                    match who {
                        Value::Int(id) => {
                            let user = u64::try_from(*id).ok().and_then(|id| reads.user(id));
                            let user = user.ok_or(Unserved)?;
                            user_avatar_url(&option, &user, size)
                        }
                        Value::String(email) => avatar_url(&option, email, b"", size),
                        _ => return Err(Unserved),
                    }
                }
                _ => return Err(Unserved),
            };
            Ok(Value::String(answer))
        })
    }

    /// `wp_add_inline_script()` `before` or after a script, or
    /// `wp_add_inline_style()` of a style an extension registered: printed
    /// after it, from the next time it prints. Inline styles on core's
    /// handles are not served.
    pub(crate) fn add_inline(
        &self,
        kind: AssetKind,
        handle: &str,
        (data, before): (&str, bool),
    ) -> Result<(), String> {
        let page = {
            let mut state = lock(&self.0);
            if state.admin {
                let call = AdminAsset::Inline(kind, handle.into(), data.into(), before);
                state.admin_assets.push(call);
                return Ok(());
            }
            if kind == AssetKind::Script {
                let position = if before { "before" } else { "after" };
                state.scripts.add_inline_script(handle, position, data);
                return Ok(());
            }
            if !state.assets.iter().any(|(_, a)| a.handle == handle) {
                return Err(UNSERVED.into());
            }
            let css = without_tags(data, "style");
            // `WP_Styles::add_inline_style()` takes no empty code.
            if css.is_empty() || css == "0" {
                return Ok(());
            }
            state.inline.push((handle.into(), css.clone()));
            state.page.clone().map(|page| (page, css))
        };
        if let Some((page, css)) = page {
            lock(&page.enqueued).add_inline_style(handle, &css);
        }
        Ok(())
    }

    /// Starts the page `request` of `site`, whose theme lists `files`, its
    /// document `title` and `global` styles: the theme's calls answer over
    /// it until [`Theme::end`].
    pub(crate) fn begin(
        &self,
        page: (&Arc<Site>, &Request),
        files: &[TemplateFile],
        (title, theme): (&DocumentTitle, Option<Arc<BlockTheme>>),
    ) {
        let viewer = lock(&self.0).viewer.clone();
        let head = theme.map(|theme| (theme, title.clone()));
        self.open(page, (files, head), (viewer, false));
    }

    /// Starts the request's own page, before a page renders, as `viewer`:
    /// the extensions' calls on `template_redirect` or in a REST request
    /// answer over `request` until [`Theme::end_request`], as PHP's main
    /// query and globals answer there. Nothing enqueues on it, and a read
    /// that fails fails its call.
    pub(crate) fn begin_request(
        &self,
        (site, request): (&Arc<Site>, &Request),
        viewer: Option<Arc<Viewer>>,
    ) {
        self.open((site, request), (&[], None), (viewer, true));
    }

    fn open(
        &self,
        (site, request): (&Arc<Site>, &Request),
        (files, head): (&[TemplateFile], Option<(Arc<BlockTheme>, DocumentTitle)>),
        (viewer, request_only): (Option<Arc<Viewer>>, bool),
    ) {
        let theme = (site.option("template"), site.option("stylesheet"));
        let progress = Progress {
            classic: Classic::new((&theme.0, &theme.1)),
            error: None,
        };
        let mut state = lock(&self.0);
        state.page = Some(Arc::new(Page {
            site: site.clone(),
            request: request.clone(),
            files: files.to_vec(),
            handle: Handle::current(),
            progress: Mutex::new(progress),
            head,
            enqueued: Mutex::default(),
            hole: format!("<!-- {} -->", hyscribe_render::head::embed_secret()),
            blocks: Mutex::new(false),
            viewer,
            request_only,
            until: site.deadline(),
        }));
    }

    /// Starts a block theme's page `request` of `site`, its template
    /// rendering until [`Theme::rendered`]: the extensions' `context` calls
    /// answer over it until [`Theme::finish`].
    pub(crate) fn begin_blocks(&self, (site, request): (&Arc<Site>, &Request)) {
        let viewer = lock(&self.0).viewer.clone();
        self.open((site, request), (&[], None), (viewer, false));
        self.set_blocks(true);
    }

    /// The block template is rendered: the head, the body class and the
    /// footer follow, as PHP prints them once its loop is over.
    pub(crate) fn rendered(&self) {
        self.set_blocks(false);
    }

    fn set_blocks(&self, rendering: bool) {
        if let Some(page) = lock(&self.0).page.clone() {
            *lock(&page.blocks) = rendering;
        }
    }

    /// Ends the request's own page.
    pub(crate) fn end_request(&self) {
        lock(&self.0).page = None;
    }

    /// Ends a block theme's page: the first database error the extensions'
    /// calls met, which fails the page.
    pub(crate) fn finish(&self) -> Result<(), DbError> {
        let page = lock(&self.0).page.take();
        let failed = page.and_then(|page| lock(&page.progress).error.take());
        failed.map_or(Ok(()), Err)
    }

    /// Ends the page with what the theme `rendered`, its late styles moved
    /// into its head; it fails with the first database error its tags met.
    pub(crate) fn end(
        &self,
        rendered: Result<Vec<u8>, hyscribe_ext::Fault>,
    ) -> Result<Vec<u8>, Failed> {
        let page = lock(&self.0).page.take();
        let Some(page) = page else {
            return rendered.map_err(Failed::Theme);
        };
        if let Some(failed) = lock(&page.progress).error.take() {
            return Err(Failed::Database(failed));
        }
        let rendered = rendered.map_err(Failed::Theme)?;
        Ok(hoist(&rendered, &page.enqueued, &page.hole))
    }
}

/// A script helper of SDK 0.8, or a style's on an hs-admin screen, on
/// `assets`.
fn helper(assets: &mut Assets, call: &AssetCall) -> Result<Value, String> {
    let script = |kind: &AssetKind| *kind == AssetKind::Script;
    match call {
        AssetCall::Localize(handle, name, l10n) => {
            Ok(Value::Bool(assets.localize_script(handle, name, l10n)))
        }
        AssetCall::Dequeue(kind, handle) => {
            assets.dequeue(script(kind), handle);
            Ok(Value::Null)
        }
        AssetCall::Deregister(kind, handle) => match assets.deregister(script(kind), handle) {
            true => Ok(Value::Null),
            false => Err(UNSERVED.into()),
        },
        AssetCall::Is(kind, handle, status) => {
            let is = assets.is(script(kind), handle, status);
            is.map(Value::Bool).ok_or(UNSERVED.into())
        }
    }
}

/// `get_avatar_url()`'s `size`, the one argument ported, 96 by default.
fn avatar_size(entries: &[(Key, Value)]) -> Result<i64, Unserved> {
    match entries {
        [] => Ok(96),
        [(Key::String(key), size)] if key == b"size" => Ok(size.to_int()),
        _ => Err(Unserved),
    }
}

/// `get_header()`, `get_footer()`, `get_sidebar()` and `get_template_part()`:
/// their actions fired, the file of the theme's `files` to render, if any.
fn part(
    files: &[TemplateFile],
    (kind, slug, name, args): (Part, &str, &Option<String>, &[Value]),
) -> Value {
    let name = name.as_deref().filter(|name| !name.is_empty());
    let named = name.map_or(Value::Null, |name| Value::String(name.into()));
    let list = args
        .iter()
        .enumerate()
        .map(|(at, arg)| (Key::Int(at as i64), arg.clone()));
    let args = Value::Array(list.collect());
    let (slug, action) = match kind {
        Part::Header => ("header", "get_header"),
        Part::Footer => ("footer", "get_footer"),
        Part::Sidebar => ("sidebar", "get_sidebar"),
        Part::TemplatePart => (slug, ""),
    };
    let mut candidates: Vec<String> = name
        .map(|name| format!("{slug}-{name}"))
        .into_iter()
        .collect();
    candidates.push(slug.to_string());
    match kind {
        Part::TemplatePart => {
            let given = Value::String(slug.into());
            do_action(
                &format!("get_template_part_{slug}"),
                &[&given, &named, &args],
            );
            let templates: Vec<String> = candidates.iter().map(|c| format!("{c}.php")).collect();
            do_action("get_template_part", &[&given, &named, &templates, &args]);
        }
        _ => do_action(action, &[&named, &args]),
    }
    let found = locate(&candidates, files);
    found.map_or(Value::Null, |file| Value::String(file.into()))
}

impl Theme {
    /// What the active theme's setup registered, which a theme switch maps
    /// over: `register_nav_menus()`' locations and the sidebars.
    pub(crate) fn registered(&self) -> (Vec<String>, Vec<Sidebar>) {
        let state = lock(&self.0);
        (state.locations(), state.sidebars.clone())
    }

    /// `get_registered_nav_menus()`.
    pub(crate) fn menus(&self) -> Vec<(String, String)> {
        lock(&self.0).menus.clone()
    }
}

/// The styles `handle` brings to the queue, each with the slug of its
/// extension, as `WP_Dependencies::all_deps()` orders them: what a style
/// needs before it, depth first, each once, on a stack of its own so a long
/// chain cannot overflow the thread's. A style that needs a handle no
/// extension registered (core's included, which are not served) stops the
/// walk: it and what needs it are left out, but those already placed stay,
/// as in PHP. A handle registered twice is its first, as `add()` keeps it. A
/// handle no extension registered brings none, and a style that needs itself
/// is refused.
fn style_chain(assets: &[(String, Asset)], handle: &str) -> Result<Vec<(String, Asset)>, String> {
    let mut registered: HashMap<&str, &(String, Asset)> = HashMap::new();
    for entry in assets {
        registered.entry(&entry.1.handle).or_insert(entry);
    }
    let complete = |entry: &(String, Asset)| {
        entry
            .1
            .deps
            .iter()
            .all(|dep| registered.contains_key(dep.as_str()))
    };
    let mut chain: Vec<(String, Asset)> = Vec::new();
    let Some(first) = registered.get(handle).filter(|entry| complete(entry)) else {
        return Ok(chain);
    };
    let mut done: HashSet<&str> = HashSet::new();
    let mut open: HashSet<&str> = HashSet::from([handle]);
    let mut stack = vec![(*first, 0)];
    while let Some((entry, next)) = stack.last_mut() {
        let entry = *entry;
        let Some(dep) = entry.1.deps.get(*next) else {
            let (slug, asset) = entry;
            done.insert(&asset.handle);
            open.remove(asset.handle.as_str());
            chain.push((slug.clone(), asset.clone()));
            stack.pop();
            continue;
        };
        *next += 1;
        if done.contains(dep.as_str()) {
            continue;
        }
        if open.contains(dep.as_str()) {
            return Err(format!("{dep} would need itself"));
        }
        // A style on the stack has every dependency registered, by `complete`.
        let Some(needed) = registered.get(dep.as_str()).filter(|n| complete(n)) else {
            break;
        };
        open.insert(dep);
        stack.push((*needed, 0));
    }
    Ok(chain)
}

#[cfg(test)]
pub(super) mod tests;
