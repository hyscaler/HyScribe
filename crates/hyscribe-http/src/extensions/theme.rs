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
use std::time::{Duration, Instant};

use hyscribe_admin::assets::{Assets, without_tags};
use hyscribe_db::DbError;
use hyscribe_db::cache::Table;
use hyscribe_ext::{
    Asset, AssetCall, AssetKind, AttachmentCall, ContextCall, CustomizeKind, MAX_EXPANDED, Part,
    ScriptModule, Store, TemplateFile, ThemeCall, Unread, locate,
};
use hyscribe_model::hooks::do_action;
use hyscribe_model::image_sizes::{self, AddedSize};
use hyscribe_phpser::{Key, Value, wp_array_set};
use hyscribe_render::attachment::post_status;
use hyscribe_render::classic::{Classic, Mods, Scope, Sidebar, TEXT_TAGS, ThemeSource, Unserved};
use hyscribe_render::formatting::CORE_SHORTCODE_TAGS;
use hyscribe_render::global::{global, kept};
use hyscribe_render::head::classic::{ClassicPage, Enqueued, Link, hoist};
use hyscribe_render::head::{Context, DocumentTitle, PageModule, WidgetPreview};
use hyscribe_render::rest::{Rendering, ShortcodeBounds};
use hyscribe_render::shortcode::strip_shortcodes;
use hyscribe_render::site::Site as _;
use hyscribe_render::site::{ExtensionModules, Interactivity, Request};
use hyscribe_render::theme::{GlobalStyles, POST_FORMATS, PluginPatterns, Registers};
use hyscribe_render::{Derived, closure, merge_store};
use hyscribe_render::{avatar_url, nobody_avatar_url, the_excerpt, user_avatar_url};
use hyscribe_rest::{is_core_pattern, is_core_pattern_category};
use tokio::runtime::Handle;

use super::customize::{Entry, Registry, Setting, Type};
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

/// The path under `/wp-content/` of `src`, a file of the `public/` of the
/// package of the extension `slug`. A child theme's component holds its
/// parent's code, whose files are the parent's package's, so the child's
/// name serves the file only if the child has it.
fn asset_path(state: &State, slug: &str, src: &str) -> String {
    let (folder, slug) = asset_place(state, slug, src);
    format!("{folder}/{slug}/{src}")
}

/// The folder under `/wp-content/` and the slug whose package holds `src`,
/// for [`asset_path`].
fn asset_place<'a>(state: &'a State, slug: &'a str, src: &str) -> (&'static str, &'a str) {
    let [stylesheet, template] = &state.themes;
    let own = |folder: &std::path::Path| folder.join(slug).join("public").join(src).is_file();
    let parents = slug == stylesheet && stylesheet != template && !src.is_empty();
    let slug = match &state.folder {
        Some(folder) if parents && !own(folder) => template,
        _ => slug,
    };
    (folder(&state.themes, slug), slug)
}

/// The address of `src` for `asset_path()`, none for a handle without one.
fn asset_url(state: &State, slug: &str, src: &str) -> String {
    if src.is_empty() || src.starts_with("https://") {
        return src.into();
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
pub(super) const NO_PAGE: &str = "no page is being rendered";
/// The tags that read no query, answered on any request, also where no page
/// renders: escaping, formatting, the site, and a post or user named by ID.
/// [`TEXT_TAGS`] are answered there too.
const ANYWHERE: [&str; 61] = [
    "bloginfo",
    "esc_attr",
    "esc_html",
    "esc_url",
    "header_image",
    "header_textcolor",
    "language_attributes",
    "the_custom_logo",
    "the_privacy_policy_link",
    "wp_kses",
    "wp_kses_post",
    "wp_print_inline_script_tag",
    "wp_strip_all_tags",
    "display_header_text",
    "get_author_posts_url",
    "get_avatar",
    "get_bloginfo",
    "get_categories",
    "get_custom_header",
    "get_custom_logo",
    "get_day_link",
    "get_header_image",
    "get_header_textcolor",
    "get_locale",
    "get_month_link",
    "get_page_template_slug",
    "get_permalink",
    "get_post_format",
    "get_post_mime_type",
    "get_post_thumbnail_id",
    "get_rest_url",
    "get_template_directory_uri",
    "get_the_date",
    "get_the_permalink",
    "get_the_post_thumbnail",
    "get_the_post_thumbnail_url",
    "get_the_privacy_policy_link",
    "get_the_title",
    "get_year_link",
    "home_url",
    "make_clickable",
    "wp_get_archives",
    "wp_get_attachment_caption",
    "wp_get_attachment_metadata",
    "wp_get_list_item_separator",
    "wp_get_post_parent_id",
    "wp_login_url",
    "wp_registration_url",
    "$is_IE",
    "has_custom_logo",
    "has_header_image",
    "has_nav_menu",
    "has_post_thumbnail",
    "is_active_sidebar",
    "is_customize_preview",
    "is_multi_author",
    "is_nav_menu",
    "is_rtl",
    "is_user_logged_in",
    "post_type_supports",
    "wp_attachment_is_image",
];

/// Whether `name` is answered where no page renders.
fn anywhere(name: &str) -> bool {
    ANYWHERE.contains(&name) || TEXT_TAGS.contains(&name)
}

/// The tags of the global post alone, answered over the post a feed, a block
/// template, an embed or a REST request is rendering while a callback runs.
const OF_POST: [&str; 46] = [
    "the_author_meta",
    "the_author_posts_link",
    "the_category",
    "the_modified_date",
    "the_modified_time",
    "the_permalink",
    "the_post_thumbnail",
    "the_tags",
    "the_time",
    "the_title",
    "comments_number",
    "post_class",
    "get_comments_number",
    "get_comments_number_text",
    "get_page_template_slug",
    "get_permalink",
    "get_post_class",
    "get_post_field",
    "get_post_format",
    "get_post_mime_type",
    "get_post_thumbnail_id",
    "get_post_type",
    "get_the_ID",
    "get_the_author",
    "get_the_author_meta",
    "get_the_author_posts_link",
    "get_the_category_list",
    "get_the_content",
    "get_the_date",
    "get_the_modified_date",
    "get_the_modified_time",
    "get_the_permalink",
    "get_the_post_thumbnail",
    "get_the_post_thumbnail_caption",
    "get_the_post_thumbnail_url",
    "get_the_tag_list",
    "get_the_time",
    "get_the_title",
    "the_ID",
    "comments_open",
    "has_category",
    "has_excerpt",
    "has_post_thumbnail",
    "has_tag",
    "is_sticky",
    "post_password_required",
];

/// What `wp_enqueue_media()` answers off an hs-admin screen.
const NO_SCREEN: &str = "the media modal is enqueued on an hs-admin screen only";

/// The most script modules a request registers, and the most it enqueues.
const MODULES: usize = 512;

/// The most bytes of the Interactivity API's state and configuration a
/// request holds, as JSON.
const STORE_BYTES: usize = 256 << 10;

/// A closure's store and its path there.
type Place = (Vec<u8>, String);

/// The most derived states a page's stores hold.
const MAX_DERIVED: usize = 256;

/// The most times a page runs them: a long list names some at each item.
const MAX_DERIVATIONS: usize = 10_000;

/// What a read of the site answers where no request serves it: the
/// Plugins screen's actions.
const NO_SITE: &str = "the site is not read here";

/// The conditional tags and values an extension's `context` reads (SDK
/// 0.6), answered as a theme's tags are.
const CONDITIONALS: [&str; 31] = [
    "is_feed",
    "is_comment_feed",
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
    "is_robots",
    "is_favicon",
    "is_trackback",
    "is_preview",
    "is_privacy_policy",
    "is_tax",
    "is_page_template",
];
const VALUES: [&str; 8] = [
    "get_queried_object",
    "get_queried_object_id",
    "get_the_ID",
    "REQUEST_URI",
    "paginate_links",
    "get_pagenum_link",
    "max_num_pages",
    "found_posts",
];

/// The tags of a post that an extension's template prints (SDK 0.10),
/// for a post of a type it reads.
const POST_TAGS: [&str; 6] = [
    "post_password_required",
    "get_the_password_form",
    "comments_template",
    "wp_list_comments",
    "paginate_comments_links",
    "comment_form",
];
/// The main query's loop as an extension's template runs it (SDK 0.10).
const LOOP: [&str; 4] = [
    "have_posts",
    "the_post",
    "rewind_posts",
    "wp_reset_postdata",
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

/// `value` in `registry` under `name`, in the place of one of its name.
fn registered_in(
    registry: &mut Vec<(String, Value)>,
    name: &str,
    value: Value,
    what: &str,
) -> Result<Value, String> {
    if let Some((_, held)) = registry.iter_mut().find(|(known, _)| known == name) {
        *held = value;
    } else if registry.len() < MOST_PATTERNS {
        registry.push((name.into(), value));
    } else {
        return Err(format!(
            "a request registers at most {MOST_PATTERNS} {what}"
        ));
    }
    Ok(Value::Null)
}

/// `array_merge( $properties, array( 'name' => $name ) )`.
fn named_last(properties: &Value, name: &str) -> Value {
    let mut named = properties.clone();
    wp_array_set(&mut named, &["name"], text(name));
    named
}

fn text(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

impl State {
    /// Whether the extension `slug` is the active theme.
    fn is_theme(&self, slug: &str) -> bool {
        self.classic && self.themes.iter().any(|theme| theme == slug)
    }

    /// Refuses a plugin the pattern `name` where it is the theme's or another
    /// extension's: pages show those by name.
    fn free_pattern(&self, site: Option<&Site>, slug: &str, name: &str) -> Result<(), String> {
        let embedded = site.filter(|_| self.embedded.is_some());
        let theme = self.patterns.iter().any(|(held, _)| held == name)
            || embedded.is_some_and(|site| site.theme.pattern(name.as_bytes()).is_some());
        let owner = self.pattern_owners.get(name);
        match owner.filter(|owner| *owner != slug) {
            _ if theme => Err(format!("the block pattern {name} is the theme's")),
            Some(owner) => Err(format!("the block pattern {name} is {owner}'s")),
            None => Ok(()),
        }
    }

    /// Counts `value`, a registration, against [`REGISTERED_BYTES`]. What it
    /// replaces stays counted.
    fn count_registered(&mut self, value: &Value) -> Result<(), String> {
        let size = hyscribe_phpser::json_encode(value).map_or(0, |json| json.len());
        if size > REGISTERED_BYTES - self.registered_bytes {
            return Err("a request registers at most 4 MiB of patterns and block styles".into());
        }
        self.registered_bytes += size;
        Ok(())
    }

    /// The menu locations' names.
    fn locations(&self) -> Vec<String> {
        self.menus.iter().map(|(name, _)| name.clone()).collect()
    }

    /// A classic theme's answer from what its setup added. None where core
    /// decides by more: `theme.json`, or the defaults of a feature's arguments.
    fn classic_supports(&self, feature: &str, kind: Option<&str>) -> Option<bool> {
        let has = |name: &str| self.supports.iter().any(|known| known == name);
        // Core adds it on `setup_theme` for a theme with a `theme.json`.
        if feature == "block-templates" {
            let page = self.page.as_ref();
            let theme_json = page.and_then(|page| page.head.as_ref());
            return match (has(feature), theme_json) {
                (true, _) => Some(true),
                (false, Some((global, _))) => Some(!global.base_layout()),
                (false, None) => self.has_theme_json(),
            };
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
            // `isset( $args[0][ $kind ] ) && $args[0][ $kind ]`, over the
            // defaults core adds.
            "custom-header" => {
                let args = self.header_support().unwrap_or_default();
                Some(hyscribe_phpser::lookup(&args, kind).is_some_and(|value| !value.is_empty()))
            }
            "custom-background" => None,
            // `add_theme_support( 'html5' )` alone is these three.
            "html5" if bare => Some(listed || HTML5_DEFAULTS.contains(&kind)),
            "html5" | "custom-logo" => Some(listed),
            "post-formats" => Some(listed && POST_FORMATS.contains(&kind)),
            _ => Some(true),
        }
    }

    /// `wp_theme_has_theme_json()` of the active package or its parent; none
    /// where the packages' folder is not known.
    fn has_theme_json(&self) -> Option<bool> {
        let themes = self.folder.as_ref()?;
        let json = |slug: &String| themes.join(slug).join("public/theme.json").is_file();
        Some(self.themes.iter().any(json))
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

/// The most default headers a theme registers.
const MOST_DEFAULT_HEADERS: usize = 100;

/// The most block styles a request's extensions register.
const MOST_BLOCK_STYLES: usize = 256;

/// The properties of a block style that carry CSS, served under an extension
/// theme but for the last.
const STYLED: [&str; 3] = ["inline_style", "style_handle", "style_data"];

/// The most of the theme's editor styles the block editor is given, and
/// their most bytes together.
const EDITOR_STYLES: usize = 256;
const EDITOR_STYLE_BYTES: usize = 4 << 20;

/// The most patterns, and the most pattern categories, a request's theme
/// registers.
const MOST_PATTERNS: usize = 256;

/// The kinds of `add_theme_support( 'html5' )` without a list.
const HTML5_DEFAULTS: [&str; 3] = ["comment-list", "comment-form", "search-form"];

/// The most bytes of markup and CSS a request's theme registers in patterns
/// and block styles.
const REGISTERED_BYTES: usize = 4 << 20;

/// A classic theme's state in one request.
#[derive(Default)]
pub(crate) struct Theme(Mutex<State>);

#[derive(Default)]
struct State {
    /// The lists the extensions' `wp_kses()` calls named, parsed once.
    kses: Arc<hyscribe_render::kses::AllowedLists>,
    /// Whether the request is the admin's, where `is_admin()` is true.
    admin: bool,
    /// `add_theme_support()`'s features, in the order added.
    supports: Vec<String>,
    /// `$editor_styles`: the files `add_editor_style()` named, in order.
    editor_styles: Vec<String>,
    /// `WP_Block_Styles_Registry`: each style's block and properties, a
    /// block's styles together.
    block_styles: Vec<(String, Value)>,
    /// `WP_Block_Patterns_Registry`: the theme's, each name and properties.
    patterns: Vec<(String, Value)>,
    /// `WP_Block_Pattern_Categories_Registry`: the theme's, as `patterns`.
    pattern_categories: Vec<(String, Value)>,
    /// What the plugins add to the two and take out, and whose each of their
    /// patterns is.
    plugin_patterns: Arc<PluginPatterns>,
    pattern_owners: HashMap<String, String>,
    /// The bytes of what these hold, for [`REGISTERED_BYTES`].
    registered_bytes: usize,
    /// The active theme's stylesheet and template, whose packages are
    /// served under `themes/`.
    themes: [String; 2],
    /// The folder of the installed themes' packages.
    folder: Option<std::path::PathBuf>,
    /// The folder of the installed plugins' packages.
    plugins: Option<std::path::PathBuf>,
    /// `wp_style_add_data( 'path' )`: each style's file inside `public/`.
    style_paths: Vec<(String, String)>,
    /// Whether the extensions' callbacks on `enqueue_block_assets` run.
    block_assets: bool,
    /// Whether the site's language is English, `WPLANG` empty or `en_US`.
    english: bool,
    /// Whether the request is `wp-cron.php`'s.
    cron: bool,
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
    /// The callbacks of the closures in the state: a store and path, then
    /// the extension and its callback.
    derived: Vec<(Place, (String, u32))>,
    /// The closures the page ran.
    derivations: usize,
    /// `wp_add_inline_style()`'s code, by handle, in the order added.
    inline: Vec<(String, String)>,
    /// `$_wp_default_headers`, by name in the order registered.
    default_headers: Arc<Vec<(Key, Value)>>,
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
    /// The mods as stored and written, while a preview lays its values over
    /// the ones read: what a write starts from.
    stored_mods: Option<Mods>,
    /// The active theme when it is an embedded block theme.
    embedded: Option<Embedded>,
    /// Whether the active theme is an extension, whose setup adds its features.
    classic: bool,
    /// Whether [`super::after_setup_theme`]'s hooks run, the extensions
    /// still registering.
    starting: bool,
    /// Whether the request asks for the user's locale, `_locale=user`.
    user_locale: bool,
    /// Whether the request is for an hs-admin screen, not a form or Ajax.
    screen: bool,
    /// Whether the request is `admin-ajax.php`'s, `wp_doing_ajax()`.
    ajax: bool,
    /// The extensions' asset calls on an hs-admin screen, in order.
    admin_assets: Vec<AdminAsset>,
    /// How many of them the screen's styles and its scripts have taken.
    replayed: (usize, usize),
    /// The screen's styles and scripts as last shown, with the calls
    /// replayed by then.
    shown: Option<Assets>,
    /// `wp_enqueue_media()`'s post, once an extension called it on a screen.
    media: Option<Option<u64>>,
    /// What the theme's `customize_register` callbacks added (ADR 0037).
    customizer: Registry,
    /// `$content_width`, as the theme's setup set it.
    content_width: Option<u32>,
    /// `$wp_styles->queue`: the styles enqueued on a page or before it.
    style_queue: Vec<String>,
    /// `$queued_before_register`: the styles enqueued before their
    /// registration, which queues them.
    style_waiting: Vec<String>,
    /// The styles enqueued as a block theme's template renders that are not
    /// yet among the blocks'; none while no template renders.
    template_styles: Option<Vec<String>>,
    /// The styles dequeued on the page.
    style_gone: HashSet<String>,
    /// The styles `wp_style_add_data( 'conditional' )` marked with a value
    /// PHP counts true: none of them is printed.
    style_conditional: HashSet<String>,
}

/// An extension's asset call on an hs-admin screen (SDK 0.8), replayed
/// into the screen's own scripts and styles.
#[derive(Clone)]
pub(crate) enum AdminAsset {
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

/// What a screen queued, put by while the editor's canvas gathers its own.
pub(crate) struct CanvasPage {
    assets: Vec<AdminAsset>,
    replayed: (usize, usize),
    shown: Option<Assets>,
    media: Option<Option<u64>>,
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
    /// The global styles of the theme's `theme.json` and
    /// `wp_get_document_title()`, which its head prints; none without one.
    head: Option<(Arc<GlobalStyles>, DocumentTitle)>,
    enqueued: Mutex<Enqueued>,
    /// The styles enqueued on `enqueue_block_assets`, which print after the
    /// block library's.
    block_assets: Mutex<Vec<Link>>,
    /// The styles `wp_print_styles( $handles )` printed, which the head
    /// does not print again.
    printed: Mutex<Vec<String>>,
    /// Where the head leaves the global styles, unique to the page.
    hole: String,
    /// Whether a block theme's template is rendering.
    blocks: Mutex<bool>,
    viewer: Option<Arc<Viewer>>,
    /// Whether it is the request's alone, before a page renders: its
    /// `template_redirect`, or a REST request.
    request_only: bool,
    /// Whether PHP ran the main query, which it does not for the REST API.
    queried: bool,
    /// When the page is no longer waited for.
    until: Instant,
}

impl Page {
    /// What a call answers whose reads `failed`, as no value stands for one
    /// that was not read: the page fails with it, except the request's own,
    /// which only the call fails.
    fn fails(&self, progress: &mut Progress, failed: DbError) -> String {
        let why = failed.to_string();
        if !self.request_only {
            progress.error.get_or_insert(failed);
        }
        why
    }
}

struct Progress {
    classic: Classic,
    /// The first database error a tag's reads met, which fails the page.
    error: Option<DbError>,
}

/// A page of `site` that begins, without a theme's files or head.
fn opened(
    (site, request): (&Arc<Site>, &Request),
    handle: Handle,
    (viewer, request_only): (Option<Arc<Viewer>>, bool),
) -> Page {
    let theme = (site.option("template"), site.option("stylesheet"));
    let progress = Progress {
        classic: Classic::new((&theme.0, &theme.1)),
        error: None,
    };
    Page {
        site: site.clone(),
        request: request.clone(),
        files: Vec::new(),
        handle,
        progress: Mutex::new(progress),
        head: None,
        enqueued: Mutex::default(),
        block_assets: Mutex::default(),
        printed: Mutex::default(),
        hole: format!("<!-- {} -->", hyscribe_render::head::embed_secret()),
        blocks: Mutex::new(false),
        viewer,
        request_only,
        queried: true,
        until: site.deadline(),
    }
}

/// The global post of what is being rendered, if it has one, and whether in
/// the loop, for one of [`OF_POST`].
fn global_post(name: &str) -> Option<(Option<u64>, bool)> {
    let global = global().filter(|_| OF_POST.contains(&name))?;
    Some((global.post, global.in_the_loop))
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

/// `wp_hash( $data )` or `get_avatar_url( $who, $args )`, which need no page.
fn signed_or_pictured(reads: &Reads<'_>, name: &str, args: &[Value]) -> Result<Value, Unserved> {
    let answer = match (name, args) {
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
            let url = match who {
                Value::Int(id) => {
                    // `absint()`
                    let id = id.unsigned_abs();
                    match reads.user(id) {
                        Some(user) => user_avatar_url(&option, &user, size),
                        None => nobody_avatar_url(&option, id, size),
                    }
                }
                Value::String(email) => avatar_url(&option, email, b"", size),
                _ => return Err(Unserved),
            };
            url.to_php_string()
        }
        _ => return Err(Unserved),
    };
    Ok(Value::String(answer))
}

impl Theme {
    /// The state of a request, to the admin when `admin`.
    pub(crate) fn new(admin: bool) -> Theme {
        Theme(Mutex::new(State {
            admin,
            ..State::default()
        }))
    }

    /// The state of `wp-cron.php`'s request.
    pub(crate) fn scheduled() -> Theme {
        Theme(Mutex::new(State {
            cron: true,
            ..State::default()
        }))
    }

    /// The state of a request for `path`.
    pub(crate) fn at(path: &str) -> Theme {
        let admin = super::admin_request(path);
        let file = path.rsplit('/').next().unwrap_or_default();
        let file = file.strip_suffix(".php").unwrap_or(file);
        let ajax = admin && file == "admin-ajax";
        Theme(Mutex::new(State {
            admin,
            ajax,
            screen: admin && !ajax && file != "admin-post",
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

    /// The folders the plugins' and the themes' packages are installed in.
    pub(crate) fn in_folders(&self, plugins: &std::path::Path, themes: &std::path::Path) {
        let mut state = lock(&self.0);
        state.plugins = Some(plugins.to_path_buf());
        state.folder = Some(themes.to_path_buf());
    }

    /// `get_block_editor_theme_styles()` of the files `add_editor_style()`
    /// named, where the theme supports `editor-styles`: each file of the
    /// theme or its parent that exists, with its contents and its address
    /// under `site_url`. An address of another site is not fetched, so it
    /// adds none. The first that would take them past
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
            let (folder, slug) = asset_place(&state, &state.themes[0], style);
            let at = root.join(slug).join("public").join(style);
            let Ok(css) = hyscribe_ext::installed::read_at_most(&at, room as u64) else {
                continue;
            };
            let Some(left) = room.checked_sub(css.len()) else {
                break;
            };
            room = left;
            found.push((
                css,
                format!("{site_url}/wp-content/{folder}/{slug}/{style}"),
            ));
        }
        found
    }

    /// `register_block_style( $block, $properties )`: a style of a name
    /// registered before replaces it in its place, and one without a label
    /// is labelled by its name. PHP prints the block's name as it is inside
    /// a script, so only a block type's name is taken.
    fn register_block_style(&self, block: &str, properties: &Value) -> Result<Value, String> {
        let named = |b: u8| b.is_ascii_alphanumeric() || b"/-_".contains(&b);
        if !block.bytes().all(named) {
            return Err(format!("{block} is not a block type's name"));
        }
        let name = properties.get_str("name").and_then(Value::as_bytes);
        let Some(name) = name.filter(|name| !name.contains(&b' ')) else {
            return Err("a block style's name is a string without spaces".into());
        };
        let state = &mut *lock(&self.0);
        let served = if state.classic { 2 } else { 0 };
        let mut unserved = STYLED.iter().skip(served);
        if let Some(styled) = unserved.find(|key| properties.get_str(key).is_some()) {
            return Err(format!(
                "a block style's {styled} is not served by this host yet"
            ));
        }
        let mut style = properties.clone();
        if properties.get_str("label").is_none_or(Value::is_empty) {
            wp_array_set(&mut style, &["label"], Value::String(name.to_vec()));
        }
        state.count_registered(&style)?;
        let styles = &mut state.block_styles;
        let same = |(of, held): &(String, Value)| {
            of == block && held.get_str("name").and_then(Value::as_bytes) == Some(name)
        };
        if let Some((_, held)) = styles.iter_mut().find(|held| same(held)) {
            *held = style;
            return Ok(Value::Null);
        }
        if styles.len() >= MOST_BLOCK_STYLES {
            return Err("a request registers at most 256 block styles".into());
        }
        let last = styles.iter().rposition(|(of, _)| of == block);
        styles.insert(
            last.map_or(styles.len(), |at| at + 1),
            (block.into(), style),
        );
        Ok(Value::Null)
    }

    /// `register_block_pattern( $name, $properties )`: PHP registers none
    /// without a title and content that are strings.
    fn register_block_pattern(
        &self,
        slug: &str,
        name: &str,
        properties: &Value,
    ) -> Result<Value, String> {
        let string = |key: &str| matches!(properties.get_str(key), Some(Value::String(_)));
        if properties.get_str("filePath").is_some() {
            return Err("a pattern's filePath is not read: give its content".into());
        }
        if !string("title") || !string("content") {
            return Err("a pattern's title and content are strings".into());
        }
        let named = named_last(properties, name);
        let site = self.site();
        let state = &mut *lock(&self.0);
        if state.is_theme(slug) {
            state.count_registered(&named)?;
            return registered_in(&mut state.patterns, name, named, "block patterns");
        }
        state.free_pattern(site.as_deref(), slug, name)?;
        state.count_registered(&named)?;
        let plugins = Arc::make_mut(&mut state.plugin_patterns);
        registered_in(&mut plugins.patterns, name, named, "block patterns")?;
        state.pattern_owners.insert(name.into(), slug.into());
        Ok(Value::Null)
    }

    /// `unregister_block_pattern( $name )`, or a category's.
    fn unregister_pattern(&self, slug: &str, name: &str, category: bool) -> Result<Value, String> {
        let site = self.site();
        let state = &mut *lock(&self.0);
        if !category && !state.is_theme(slug) {
            state.free_pattern(site.as_deref(), slug, name)?;
        }
        let known = match category {
            true => is_core_pattern_category(name),
            false => is_core_pattern(name),
        };
        let plugins = Arc::make_mut(&mut state.plugin_patterns);
        let (theirs, themes, removed) = if category {
            let theirs = &mut plugins.categories;
            (
                theirs,
                &mut state.pattern_categories,
                &mut plugins.removed_categories,
            )
        } else {
            (
                &mut plugins.patterns,
                &mut state.patterns,
                &mut plugins.removed,
            )
        };
        let held = |list: &mut Vec<(String, Value)>| {
            let before = list.len();
            list.retain(|(held, _)| held != name);
            list.len() < before
        };
        let (theirs, themes) = (held(theirs), held(themes));
        let known = known && !removed.iter().any(|gone| gone == name);
        if known {
            removed.push(name.into());
        }
        if !category {
            state.pattern_owners.remove(name);
        }
        Ok(Value::Bool(theirs || themes || known))
    }

    /// The patterns the plugins add and take out.
    pub(crate) fn plugin_patterns(&self) -> Arc<PluginPatterns> {
        lock(&self.0).plugin_patterns.clone()
    }

    /// `register_block_pattern_category( $name, $properties )`.
    fn register_pattern_category(
        &self,
        slug: &str,
        name: &str,
        properties: &Value,
    ) -> Result<Value, String> {
        // `array_merge()`: a name among the properties replaces it.
        let own = properties.get_str("name").cloned();
        let name_key = Key::String(b"name".to_vec());
        let rest = properties.as_array().unwrap_or_default().iter();
        let rest = rest.filter(|(key, _)| *key != name_key).cloned();
        let first = (name_key.clone(), own.unwrap_or(text(name)));
        let named = Value::Array(std::iter::once(first).chain(rest).collect());
        let state = &mut *lock(&self.0);
        state.count_registered(&named)?;
        let categories = if state.is_theme(slug) {
            &mut state.pattern_categories
        } else {
            &mut Arc::make_mut(&mut state.plugin_patterns).categories
        };
        registered_in(categories, name, named, "pattern categories")
    }

    /// A pattern or a category registered or taken out by the extension
    /// `slug`; none for another call.
    pub(crate) fn pattern_call(
        &self,
        slug: &str,
        call: &ThemeCall,
    ) -> Option<Result<Value, String>> {
        Some(match call {
            ThemeCall::BlockPattern(name, properties) => {
                self.register_block_pattern(slug, name, properties)
            }
            ThemeCall::PatternCategory(name, properties) => {
                self.register_pattern_category(slug, name, properties)
            }
            ThemeCall::UnregisterPattern(name, category) => {
                self.unregister_pattern(slug, name, *category)
            }
            _ => return None,
        })
    }

    /// What the active classic theme registered for the editors.
    pub(crate) fn registers(&self) -> Registers {
        let state = lock(&self.0);
        Registers {
            block_styles: state.block_styles.clone(),
            patterns: state.patterns.clone(),
            categories: state.pattern_categories.clone(),
        }
    }

    /// The block styles the extensions registered, each block and style, and
    /// whether they stand for the built in theme's, as an extension theme's do.
    pub(crate) fn registered_block_styles(&self) -> (bool, Vec<(String, Value)>) {
        let state = lock(&self.0);
        (state.classic, state.block_styles.clone())
    }

    /// The `posts_per_page` option as the request's site stores it.
    pub(crate) fn posts_per_page(&self) -> Vec<u8> {
        lock(&self.0).posts_per_page.clone()
    }

    /// Whether the active theme is an extension, a classic theme.
    pub(crate) fn is_classic(&self) -> bool {
        lock(&self.0).classic
    }

    /// The active theme is an extension.
    pub(crate) fn classic(&self) {
        lock(&self.0).classic = true;
    }

    /// Whether the extensions' `after_setup_theme` to `init` still run.
    pub(crate) fn starting(&self) -> bool {
        lock(&self.0).starting
    }

    /// Marks the start of those hooks, or their end.
    pub(crate) fn start(&self, starting: bool) {
        lock(&self.0).starting = starting;
    }

    /// The `$content_width` the theme set, 0 for none.
    pub(crate) fn content_width(&self) -> i64 {
        lock(&self.0).content_width.map_or(0, i64::from)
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
    /// `current_theme_supports-{$feature}` filter fired as PHP fires it: for
    /// a supported feature asked with no arguments, or any but the features
    /// PHP answers by their arguments, handed the arguments and what the
    /// theme added the feature with.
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
        drop(state);
        let asked = kind
            .as_deref()
            .map(|kind| Value::String(kind.as_bytes().to_vec()));
        let answer = answer.map(|answer| {
            let by_arguments = ["post-thumbnails", "html5", "post-formats"]
                .into_iter()
                .chain(["custom-logo", "custom-header", "custom-background"])
                .any(|known| known == feature);
            let filtered = answer && (asked.is_none() || !by_arguments);
            if filtered {
                self.filtered_support(feature, asked.into_iter().collect())
            } else {
                answer
            }
        });
        answer.map(Value::Bool).ok_or(UNSERVED.into())
    }

    /// The answer of `current_theme_supports( $feature )` for a feature the
    /// theme supports: true, through the extensions'
    /// `current_theme_supports-{$feature}` filter handed the arguments asked
    /// and the feature as `add_theme_support()` stored it.
    fn filtered_support(&self, feature: &str, args: Vec<Value>) -> bool {
        let hook = format!("current_theme_supports-{feature}");
        if !hyscribe_model::hooks::has_filter(&hook) {
            return true;
        }
        let stored = self.theme_support(feature);
        let args = Value::Array(
            args.into_iter()
                .enumerate()
                .map(|(at, arg)| (Key::Int(at as i64), arg))
                .collect(),
        );
        let answer =
            hyscribe_model::hooks::apply_filters_taking_any(&hook, Value::Bool(true), || {
                vec![args, stored]
            });
        !answer.is_empty()
    }

    /// `current_theme_supports( $feature )`: what [`Theme::theme_support`]
    /// says, through the extensions' filter.
    pub(crate) fn current_theme_supports(&self, feature: &str) -> bool {
        self.theme_support(feature) != Value::Bool(false)
            && self.filtered_support(feature, Vec::new())
    }

    /// `current_theme_supports( $feature, $kind )`.
    pub(crate) fn supports_kind(&self, feature: &str, kind: &str) -> bool {
        let asked = [Value::String(feature.into()), Value::String(kind.into())];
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

    /// Whether the tags have a page to answer over.
    pub(super) fn paged(&self) -> bool {
        lock(&self.0).page.is_some()
    }

    /// Whether the page being rendered is no longer waited for.
    pub(super) fn page_expired(&self) -> bool {
        let page = lock(&self.0).page.clone();
        page.is_some_and(|page| !page.request_only && Instant::now() >= page.until)
    }

    /// When the request is no longer waited for: the page's time, else the
    /// site's limit from now.
    pub(super) fn waited_until(&self) -> Instant {
        let page = lock(&self.0).page.clone();
        page.map(|page| page.until)
            .or_else(|| self.site().map(|site| site.deadline()))
            .unwrap_or_else(|| Instant::now() + crate::DEFAULT_TIME_LIMIT)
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
            Ok(Some(self.render_more((site, reading), |rendering| {
                rendering.the_content(&post)
            })))
        })
    }

    /// What `render` prints for an extension's call, `$post` kept; on a
    /// classic theme's page it is one more of the page's contents.
    fn render_more<T>(
        &self,
        (site, reading): (&Site, &Reads<'_>),
        render: impl FnOnce(&mut Rendering<'_>) -> T,
    ) -> T {
        let page = lock(&self.0).page.clone();
        let of = page
            .as_deref()
            .and_then(|page| Some((page, page.head.as_ref()?)));
        let request = Request::default();
        let theme = crate::ThemeNow::new(site, reading);
        let mut rendering = Rendering::new(theme.theme(), reading, &request);
        if let Some((page, (global, _))) = of {
            lock(&page.progress).classic.resume(&mut rendering, global);
        }
        let printed = kept(|| render(&mut rendering));
        if let Some((page, _)) = of {
            lock(&page.progress).classic.keep(&rendering);
        }
        printed
    }

    /// `do_shortcode( $content )` as a REST request renders it, for a
    /// visitor: core's tags and the extensions', each of them in an instance
    /// of its own while it runs.
    fn do_shortcode(&self, content: &[u8], left: Duration) -> Result<Vec<u8>, Unread> {
        let bounds = ShortcodeBounds {
            room: MAX_EXPANDED,
            until: Instant::now() + left,
        };
        self.reading(|site, reading| {
            let expanded = self.render_more((site, reading), |rendering| {
                rendering.do_shortcode(content, bounds)
            });
            expanded.map_err(str::to_owned).map_err(Unread::Failed)
        })
    }

    /// `do_blocks( $content )` for a visitor, within the time `left`.
    fn do_blocks(&self, content: &[u8], left: Duration) -> Result<Vec<u8>, Unread> {
        let bounds = ShortcodeBounds {
            room: MAX_EXPANDED,
            until: Instant::now() + left,
        };
        self.reading(|site, reading| {
            let html = self.render_more((site, reading), |rendering| {
                rendering.do_blocks(content, bounds)
            });
            html.map_err(str::to_owned).map_err(Unread::Failed)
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
            let found = super::during_call(url_posts::url_to_postid(site, url));
            let named = reading.block_on(found).map_err(unread)?;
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

    /// Whether the request is `admin-ajax.php`'s and past the hooks that
    /// fire before its user is known.
    pub(crate) fn in_ajax(&self) -> bool {
        let state = lock(&self.0);
        state.ajax && state.page.is_some()
    }

    /// Whether the request is the admin's, where `is_admin()` is true.
    pub(crate) fn admin(&self) -> bool {
        lock(&self.0).admin
    }

    /// Whether the request is for an hs-admin screen: one of the admin's
    /// that is neither `admin-ajax.php`'s nor `admin-post.php`'s.
    pub(crate) fn screen(&self) -> bool {
        lock(&self.0).screen
    }

    /// Whether the request is `admin-ajax.php`'s, from its start.
    pub(crate) fn ajax(&self) -> bool {
        lock(&self.0).ajax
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
                        Some(value) if !value.is_empty() && value.as_array().is_none() => {}
                        Some(value) if !value.is_empty() => {
                            types.extend(listed(call).unwrap_or_default());
                        }
                        _ => {
                            types.extend(HTML5_DEFAULTS.map(text));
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
    /// menu locations and editor styles are taken as PHP takes them, adding
    /// the features PHP adds; what reads them (the Menus screen, the block
    /// editor) follows with its port. The content width narrows the larger
    /// image sizes.
    pub(crate) fn answer(&self, call: &ThemeCall) -> Result<Value, String> {
        let page = lock(&self.0).page.clone();
        let printing = match call {
            ThemeCall::Print(name, _) => !anywhere(name) && global_post(name).is_none(),
            call => matches!(call, ThemeCall::Part(..)),
        };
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
            ThemeCall::BlockStyle(block, properties) => {
                self.register_block_style(block, properties)
            }
            ThemeCall::ContentWidth(width) => {
                lock(&self.0).content_width = Some(*width);
                Ok(Value::Null)
            }
            ThemeCall::GetMod(name, default) => self.with_mods(&mut |mods, reads| {
                let default = default.clone().unwrap_or(Value::Bool(false));
                mods.get(reads, name, default)
            }),
            ThemeCall::Get(name, args) if name == "get_theme_mods" && args.is_empty() => {
                self.with_mods(&mut |mods, _| Ok(Value::Array(mods.entries().to_vec())))
            }
            ThemeCall::Get(name, args) if name == "register_default_headers" => match &args[..] {
                [headers] => self.register_default_headers(headers),
                _ => Err(UNSERVED.into()),
            },
            ThemeCall::Get(name, args) if name == "unregister_default_headers" => match &args[..] {
                [header] => Ok(self.unregister_default_headers(header)),
                _ => Err(UNSERVED.into()),
            },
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
            ThemeCall::InTheLoop => match self.looped("in_the_loop") {
                Some(Ok(looping)) => Ok(looping),
                _ => self.on_page(&|classic, _, _| Ok(Value::Bool(classic.in_the_loop()))),
            },
            ThemeCall::Conditional(name, args) => self.tag(name, &|classic, scope| {
                classic.is(scope, name, args).map(Value::Bool)
            }),
            ThemeCall::Print(name, args) if args.is_empty() && name == "wp_head" => {
                self.printed(true)
            }
            ThemeCall::Print(name, args) if args.is_empty() && name == "wp_footer" => {
                self.printed(false)
            }
            ThemeCall::Print(name, args) if name == "wp_print_styles" => self.print_styles(args),
            ThemeCall::Print(name, args) => self.tag(name, &|classic, scope| {
                classic.print(scope, (name, args)).map(Value::String)
            }),
            ThemeCall::Get(name, args) => {
                self.tag(name, &|classic, scope| classic.get(scope, name, args))
            }
            ThemeCall::Part(kind, slug, name, args) => {
                self.on_page(&|_, _, shared| Ok(part(&shared.files, (*kind, slug, name, args))))
            }
            _ => Err(UNSERVED.to_string()),
        }
    }

    /// The theme's mods over `site`, read once: what the request has
    /// written holds after. None on a database error. When `stored`, read
    /// without the preview. In a transaction that wrote the options they
    /// are read again and not kept, as it may be undone.
    fn held(&self, site: &Site, reads: &Reads<'_>, stored: bool) -> Option<Mods> {
        let kept = |state: &mut State, read: Option<Mods>| {
            let slot = if stored {
                &mut state.stored_mods
            } else {
                &mut state.mods
            };
            if slot.is_none() {
                *slot = read;
            }
            slot.clone()
        };
        let inside = hyscribe_db::reads_inside(Table::Options);
        let mods = kept(&mut lock(&self.0), None);
        if let Some(mods) = mods.filter(|_| !inside) {
            return Some(mods);
        }
        let theme = (site.option("template"), site.option("stylesheet"));
        let read = Mods::read(reads, (&theme.0, &theme.1));
        // A failed read looks like a theme with no mods.
        if reads.met_error() {
            return None;
        }
        if inside {
            return Some(read);
        }
        kept(&mut lock(&self.0), Some(read))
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
        self.mods_through(false, answer)
    }

    /// [`Theme::with_mods`] over the mods as stored when `stored`: what a
    /// write builds on never holds the values a preview lays over the page.
    fn mods_through<T>(
        &self,
        stored: bool,
        answer: &mut dyn FnMut(&Mods, &Reads<'_>) -> Result<T, Unserved>,
    ) -> Result<T, String> {
        let (site, handle, apart) = self.mods_apart(stored)?;
        tokio::task::block_in_place(|| {
            let mut reads = Reads::new(&site, handle);
            if self.admin() {
                reads.in_admin();
            }
            let answered = match self.held(&site, &reads, apart) {
                Some(mods) => answer(&mods, &reads),
                None => Err(Unserved),
            };
            reads.finish().map_err(super::failed)?;
            answered.map_err(|Unserved| UNSERVED.to_string())
        })
    }

    /// The site to read the mods with, and whether it leaves out a live
    /// preview, as it does for the mods as `stored`.
    fn mods_apart(&self, stored: bool) -> Result<(Arc<Site>, Handle, bool), String> {
        let (site, handle) = self.mods_site()?;
        Ok(match stored && site.previewed_live() {
            true => (Arc::new(site.without_preview()), handle, true),
            false => (site, handle, false),
        })
    }

    /// `$wp_customize->add_*()` of the theme `slug`.
    pub(crate) fn customize_add(
        &self,
        slug: &str,
        (kind, id, args, callbacks): (CustomizeKind, &str, &Value, &[(String, u32)]),
    ) -> Result<Value, String> {
        let mut state = lock(&self.0);
        let added = state.customizer.add(slug, (kind, id, args, callbacks));
        added.map(|()| Value::Null)
    }

    /// `$wp_customize->remove_*()`: whether an entry was kept.
    pub(crate) fn customize_remove(&self, kind: CustomizeKind, id: &str) -> bool {
        lock(&self.0).customizer.remove(kind, id)
    }

    /// `$wp_customize->get_*( $id )->$property = $value` of `args`.
    pub(crate) fn customize_change(
        &self,
        slug: &str,
        change: (CustomizeKind, &str, &Value),
    ) -> Result<Value, String> {
        let changed = lock(&self.0).customizer.change(slug, change);
        changed.map(|()| Value::Null)
    }

    /// `$wp_customize->register_*_type()`.
    pub(crate) fn customize_type(&self, added: Type) -> Result<Value, String> {
        let kept = lock(&self.0).customizer.register(added);
        kept.map(|()| Value::Null)
    }

    /// The JavaScript templates of the types registered of `kind`.
    pub(crate) fn customize_templates(&self, kind: CustomizeKind) -> String {
        lock(&self.0).customizer.templates(kind)
    }

    /// What was changed of core's entries of `kind`.
    pub(crate) fn customize_changes(&self, kind: CustomizeKind) -> Vec<Entry> {
        lock(&self.0).customizer.changes(kind)
    }

    /// The registered entries of `kind`.
    pub(crate) fn customized(&self, kind: CustomizeKind) -> Vec<Setting> {
        lock(&self.0).customizer.of(kind)
    }

    /// The value a Customizer preview lays over the option `name` for this
    /// request, as `get_option()` answers it.
    pub(crate) fn previewed_option(&self, name: &str) -> Option<Value> {
        let site = self.site()?;
        let laid = site.previewed(name)?;
        Some(match hyscribe_phpser::maybe_unserialize(laid) {
            hyscribe_phpser::Maybe::Value(value) => value,
            _ => Value::String(laid.to_vec()),
        })
    }

    /// What the theme registered of `kind`, in the order kept.
    pub(crate) fn customize_entries(&self, kind: CustomizeKind) -> Vec<Entry> {
        lock(&self.0).customizer.entries(kind)
    }

    /// `$wp_customize->get_setting( $id )`.
    pub(crate) fn setting(&self, id: &str) -> Option<Setting> {
        lock(&self.0).customizer.setting(id)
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
        let changed = self.mods_through(true, &mut |mods, reads| {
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
        let previewed = self.site().and_then(|site| site.previewed_mods(&entries));
        mods.written(entries);
        let mut state = lock(&self.0);
        match previewed {
            Some(shown) => {
                let mut view = mods.clone();
                view.written(shown);
                state.mods = Some(view);
                state.stored_mods = Some(mods);
            }
            None => state.mods = Some(mods),
        }
        drop(state);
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
        self.over(&page, tag)
    }

    fn over(
        &self,
        page: &Page,
        tag: &dyn Fn(&mut Classic, &Reads<'_>, &Page) -> Result<Value, Unserved>,
    ) -> Result<Value, String> {
        let mut classic = lock(&page.progress).classic.clone();
        let mut reads = Reads::new(&page.site, page.handle.clone());
        reads.wait_until(page.until);
        reads.read_page_as(page.viewer.clone());
        reads.with_theme(self);
        let answer = tag(&mut classic, &reads, page);
        let failed = reads.finish().err();
        let mut progress = lock(&page.progress);
        progress.classic = classic;
        if let Some(failed) = failed {
            return Err(page.fails(&mut progress, failed));
        }
        answer.map_err(|Unserved| UNSERVED.to_string())
    }

    /// The tag `name`, which prints or answers a value, over the page being
    /// rendered, or as [`Theme::beside`] has it.
    fn tag(
        &self,
        name: &str,
        tag: &dyn Fn(&mut Classic, &Scope<'_>) -> Result<Value, Unserved>,
    ) -> Result<Value, String> {
        let (supports, menus, sidebars, (defaults, header, default_headers)) = {
            let state = lock(&self.0);
            let registered = (state.locations(), state.sidebars.clone());
            let defaults =
                ["default-color", "default-image"].map(|key| state.background_default(key));
            (
                state.supports.clone(),
                registered.0,
                registered.1,
                (
                    defaults,
                    state.header_support(),
                    state.default_headers.clone(),
                ),
            )
        };
        let supported = |feature: &str| supports.iter().any(|s| s == feature);
        let over = |classic: &mut Classic, reads: &Reads<'_>, shared: &Page| {
            let has_template = |file: &str| shared.files.iter().any(|known| known.file == file);
            let background = || {
                if !supported("custom-background") {
                    return Ok(false);
                }
                let mods = self.held(&shared.site, reads, false).ok_or(Unserved)?;
                let [color, image] = defaults.clone();
                mods.custom_background(reads, (color, image))
            };
            let scope = Scope {
                theme: &crate::ThemeNow::new(&shared.site, reads),
                site: reads,
                request: &shared.request,
                supports: &supported,
                menus: &menus,
                sidebars: &sidebars,
                global: shared.head.as_ref().map(|(global, _)| &**global),
                has_template: &has_template,
                custom_background: &background,
                header: &|| header.clone(),
                default_headers: &default_headers,
                mods: &|name, default| {
                    let mods = self.held(&shared.site, reads, false).ok_or(Unserved)?;
                    mods.get(reads, name, default)
                },
            };
            let answer = tag(classic, &scope);
            for settings in classic.take_header_videos() {
                self.header_video(&settings);
            }
            answer
        };
        match self.beside(name)? {
            Some(page) => tokio::task::block_in_place(|| self.over(&page, &over)),
            None => self.on_page(&over),
        }
    }

    /// The page the tag `name` is answered over where no PHP template
    /// renders: of the post being rendered for one of [`OF_POST`], or of no
    /// post, without a page, for one that is answered [`anywhere`].
    fn beside(&self, name: &str) -> Result<Option<Page>, String> {
        let (page, viewer) = {
            let state = lock(&self.0);
            (state.page.clone(), state.viewer.clone())
        };
        if (page.as_ref()).is_some_and(|page| !page.request_only && !*lock(&page.blocks)) {
            return Ok(None);
        }
        let post = global_post(name);
        if post.is_none() && (page.is_some() || !anywhere(name)) {
            return Ok(None);
        }
        let (site, handle) = self.mods_site()?;
        let (mut request, viewer) = match page {
            Some(page) => (page.request.clone(), page.viewer.clone()),
            None => (Request::default(), viewer),
        };
        if let Some((id, _)) = post {
            request.posts.clear();
            if let Some(id) = id {
                let read = super::wait_read(&handle, site.db.post(id), super::failed)?;
                request.posts.extend(read);
            }
        }
        let page = opened((&site, &request), handle, (viewer, true));
        if let Some((_, in_the_loop)) = post {
            lock(&page.progress).classic.set_up_post(in_the_loop);
        }
        Ok(Some(page))
    }

    /// `wp_enqueue_script( 'wp-custom-header' )` and the `settings` of the
    /// header video as its data.
    fn header_video(&self, settings: &Value) {
        let settings = hyscribe_phpser::json_encode(settings).unwrap_or_default();
        let scripts = &mut lock(&self.0).scripts;
        scripts.enqueue_script("wp-custom-header");
        let name = "_wpCustomHeaderSettings";
        scripts.localize_script("wp-custom-header", name, &lossy(&settings));
    }

    /// `register_default_headers( $headers )`: added to those registered,
    /// a name registered again replaced.
    fn register_default_headers(&self, headers: &Value) -> Result<Value, String> {
        let given = headers.as_array().ok_or(UNSERVED)?.to_vec();
        let registered = &mut lock(&self.0).default_headers;
        let headers = hyscribe_phpser::array_merge(registered.to_vec(), given);
        if headers.len() > MOST_DEFAULT_HEADERS {
            return Err(format!(
                "a theme registers at most {MOST_DEFAULT_HEADERS} default headers"
            ));
        }
        *registered = Arc::new(headers);
        Ok(Value::Null)
    }

    /// `unregister_default_headers( $header )`: whether it was registered,
    /// nothing for a list of them.
    fn unregister_default_headers(&self, header: &Value) -> Value {
        if let Value::Array(names) = header {
            for (_, name) in names {
                self.unregister_default_headers(name);
            }
            return Value::Null;
        }
        let key = Key::from_php_string(header.to_php_string());
        let registered = &mut lock(&self.0).default_headers;
        let before = registered.len();
        Arc::make_mut(registered).retain(|(known, _)| *known != key);
        Value::Bool(registered.len() < before)
    }

    /// The custom background of a theme that supports one: whether it was
    /// changed from the theme's, and what `_custom_background_cb()` prints.
    /// A theme's own `wp-head-callback` is not run: its style prints nothing.
    fn background(&self, site: &Arc<Site>, reads: &Reads<'_>) -> Result<(bool, Vec<u8>), String> {
        let (defaults, own) = {
            let state = lock(&self.0);
            if !state.supports.iter().any(|s| s == "custom-background") {
                return Ok((false, Vec::new()));
            }
            let keys = [
                "default-color",
                "default-image",
                "default-position-x",
                "default-position-y",
                "default-size",
                "default-repeat",
                "default-attachment",
            ];
            let callback = state.background_default("wp-head-callback");
            let own = !matches!(&callback, Value::String(name) if name.is_empty() || name == b"_custom_background_cb");
            (keys.map(|key| state.background_default(key)), own)
        };
        let [color, image, ..] = defaults.clone();
        let mods = self.held(site, reads, false).ok_or(UNSERVED)?;
        let unserved = |Unserved| UNSERVED.to_string();
        let changed = mods
            .custom_background(reads, (color, image))
            .map_err(unserved)?;
        let style = match own {
            true => Vec::new(),
            false => mods.background_style(reads, defaults).map_err(unserved)?,
        };
        Ok((changed, style))
    }

    /// [`preview_page`] with the extensions' calls answering over a page of
    /// its own, without a main query, then over the request again. A read
    /// that fails is kept by `reads`.
    pub(crate) fn preview_widget(
        &self,
        (site, request, reads): (&Arc<Site>, &Request, &Reads<'_>),
        global: Option<Arc<GlobalStyles>>,
        widget: (&[u8], Option<&Value>),
    ) -> Result<Vec<u8>, String> {
        let before = lock(&self.0).page.clone();
        self.open((site, request), (&[], None), (reads.reader(), false, false));
        let supports = lock(&self.0).supports.clone();
        let preview = self.background(site, reads).map(|background| {
            let supported = Supported {
                supports,
                background,
            };
            preview_page((site, request, reads), global, &supported, widget)
        });
        let page = std::mem::replace(&mut lock(&self.0).page, before);
        let failed = page.and_then(|page| lock(&page.progress).error.take());
        failed.into_iter().for_each(|failed| reads.fail(failed));
        preview
    }

    /// `wp_head()` or `wp_footer()` of the page, for a theme with a
    /// `theme.json`; no lock is held while it runs.
    fn printed(&self, head: bool) -> Result<Value, String> {
        let page = lock(&self.0).page.clone().ok_or(NO_PAGE)?;
        let (global, title) = page.head.clone().ok_or(UNSERVED)?;
        let (supports, themes) = {
            let state = lock(&self.0);
            let themes = state.folder.clone().unwrap_or_default();
            (state.supports.clone(), themes)
        };
        let supported = |feature: &str| supports.iter().any(|s| s == feature);
        let mut reads = Reads::new(&page.site, page.handle.clone());
        reads.wait_until(page.until);
        reads.read_page_as(page.viewer.clone());
        reads.with_theme(self);
        let background = match head {
            false => Vec::new(),
            true => self.background(&page.site, &reads)?.1,
        };
        let stylesheet = page.site.option("stylesheet");
        let (content_styles, block_supports) = {
            let progress = lock(&page.progress);
            (
                progress.classic.block_styles().to_vec(),
                progress.classic.block_supports(),
            )
        };
        let classic = ClassicPage {
            theme: crate::active_theme(&page.site, &reads),
            global: &global,
            site: &reads,
            request: &page.request,
            title: &title,
            supports: &supported,
            stylesheet: &stylesheet,
            enqueued: &page.enqueued,
            hole: &page.hole,
            body_opened: lock(&page.progress).classic.body_opened(),
            content_styles: &content_styles,
            block_supports: &block_supports,
            background: &background,
            own_file: &|path| own_file(&themes, &stylesheet, path),
        };
        let printed = if head {
            classic.wp_head()
        } else {
            classic.wp_footer()
        };
        let failed = reads.finish().err();
        let mut progress = lock(&page.progress);
        match failed {
            Some(failed) => Err(page.fails(&mut progress, failed)),
            None => Ok(Value::String(printed)),
        }
    }

    /// [`Theme::register_asset`] of a file of another site, where the page
    /// being served is of the kind the manifest approved its host for.
    pub(crate) fn register_remote_asset(
        &self,
        slug: &str,
        asset: &Asset,
        front: bool,
        admin: bool,
    ) -> Result<(), String> {
        let approved = if lock(&self.0).admin { admin } else { front };
        if !approved {
            return Err("its host is not approved for this kind of page".into());
        }
        self.register_asset(slug, asset)
    }

    /// `wp_register_style()` of the extension `slug`, or
    /// `wp_register_script()` with `in_footer`.
    pub(crate) fn register_asset(&self, slug: &str, asset: &Asset) -> Result<(), String> {
        let mut state = lock(&self.0);
        if state.admin {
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
            let waiting = state.style_waiting.len();
            state.style_waiting.retain(|held| *held != asset.handle);
            let waited = state.style_waiting.len() < waiting;
            drop(state);
            return match waited {
                true => self.enqueue(AssetKind::Style, &asset.handle),
                false => Ok(()),
            };
        }
        let footer = match asset.placement.as_str() {
            "true" => true,
            "" | "false" => false,
            other => {
                return Err(format!(
                    "a script's placement {other:?} is {UNSERVED}: \"true\" (in the footer), \
                     \"false\" or empty (in the head) are taken"
                ));
            }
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
    /// one registered prints nothing until it is. Before the page that prints them
    /// begins (`template_redirect`, where themes and plugins enqueue too) a
    /// script is queued as it is on the page, a style is found when the page
    /// begins.
    pub(crate) fn enqueue(&self, kind: AssetKind, handle: &str) -> Result<(), String> {
        let mut state = lock(&self.0);
        if state.admin {
            state
                .admin_assets
                .push(AdminAsset::Enqueue(kind, handle.into()));
            return Ok(());
        }
        if kind == AssetKind::Script {
            state.scripts.enqueue_script(handle);
            return Ok(());
        }
        let chain = style_chain(&state.assets, handle)?;
        let registered = state.assets.iter().any(|(_, a)| a.handle == handle);
        let queue = match registered {
            true => &mut state.style_queue,
            false => &mut state.style_waiting,
        };
        if !queue.iter().any(|queued| queued == handle) {
            queue.push(handle.into());
        }
        state.style_gone.remove(handle);
        let page = state.page.clone().filter(|page| !page.request_only);
        let Some(page) = page else {
            return Ok(());
        };
        if let Some(rendered) = &mut state.template_styles {
            rendered.extend((!chain.is_empty()).then(|| handle.to_string()));
            return Ok(());
        }
        let mut links = chain_links(&state, &page, chain);
        let block_assets = state.block_assets;
        drop(state);
        links.retain(|link| !lock(&page.printed).contains(&link.handle));
        if block_assets {
            let mut held = lock(&page.block_assets);
            for link in links {
                if held.iter().all(|known| known.handle != link.handle) {
                    held.push(link);
                }
            }
            return Ok(());
        }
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
            // `WP_Styles::add_data()` drops the style's dependencies for any
            // value, and `do_item()` prints none that holds a true one (IE's
            // conditional comments, ignored since WordPress 6.9).
            (AssetKind::Style, "conditional") => {
                if !state.assets.iter().any(|(_, a)| a.handle == handle) {
                    return Ok(false);
                }
                let held = state.assets.iter_mut().filter(|(_, a)| a.handle == handle);
                held.for_each(|(_, asset)| asset.deps.clear());
                if matches!(value, "" | "0") {
                    state.style_conditional.remove(handle);
                } else {
                    state.style_conditional.insert(handle.into());
                }
                Ok(true)
            }
            (AssetKind::Style, "path") if !state.admin || state.block_assets => {
                if !hyscribe_ext::relative(value) {
                    return Err(format!("{value} is not a file inside public/"));
                }
                if state.admin {
                    // The block editor links every stylesheet, as its canvas does.
                    return Ok(state.admin_assets.iter().any(|call| {
                        matches!(
                            call,
                            AdminAsset::Register(_, asset)
                                if asset.kind == AssetKind::Style && asset.handle == handle
                        )
                    }));
                }
                if !state.assets.iter().any(|(_, a)| a.handle == handle) {
                    return Ok(false);
                }
                state.style_paths.retain(|(known, _)| known != handle);
                state.style_paths.push((handle.into(), value.into()));
                Ok(true)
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
        if !state.admin && state.page.is_none() {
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
        if state.page.is_none() {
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
        let merged = merge_store(mine.to_vec(), namespace, data);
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
            Store::State => state.stores.state = Arc::new(merged),
            Store::Config => state.stores.config = Arc::new(merged),
        }
        Ok(answer)
    }

    /// Puts a closure of an extension at `path` of the state of `namespace`.
    pub(crate) fn derive(
        &self,
        (slug, callback): (&str, u32),
        namespace: &str,
        path: &str,
    ) -> Result<(), String> {
        let place = (namespace.as_bytes().to_vec(), path.to_string());
        let known = |held: &[(Place, _)]| held.iter().any(|(at, _)| *at == place);
        {
            let state = lock(&self.0);
            if state.derived.len() >= MAX_DERIVED && !known(&state.derived) {
                return Err(format!("a page holds at most {MAX_DERIVED} derived states"));
            }
        }
        let nested = path.rsplit('.').fold(closure(), |inner, key| {
            let key = Key::from_php_string(key.as_bytes().to_vec());
            Value::Array(vec![(key, inner)])
        });
        self.seed(Store::State, namespace, Some(nested))?;
        let mut state = lock(&self.0);
        state.derived.retain(|(at, _)| *at != place);
        state.derived.push((place, (slug.to_string(), callback)));
        Ok(())
    }

    /// The callback that answers `asked`, within [`MAX_DERIVATIONS`] a page.
    pub(crate) fn derivation(&self, asked: &Derived<'_>) -> Option<(String, u32)> {
        let mut state = lock(&self.0);
        if state.derivations >= MAX_DERIVATIONS {
            return None;
        }
        state.derivations += 1;
        let mut held = state.derived.iter();
        let found = held.find(|((namespace, path), _)| {
            namespace == asked.namespace && path.as_bytes() == asked.path
        });
        found.map(|(_, callback)| callback.clone())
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
        // Printed from a copy, as a `script_loader_tag` callback may call back
        // here: what it registers, enqueues or localizes is kept, and the
        // copy only hands back what it printed.
        let mut scripts = {
            let mut state = lock(&self.0);
            state.scripts.filter_tags();
            state.scripts.set_current_user(user);
            state.scripts.scripts_done(printed);
            state.scripts.clone()
        };
        let tags = if footer {
            scripts.print_footer_scripts(&urls)
        } else {
            scripts.print_head_scripts(&urls)
        };
        lock(&self.0).scripts.adopt_printed(&scripts);
        tags
    }

    /// Starts the queue of the block editor's canvas, which has what the
    /// screen registered and nothing it enqueued: the screen's own, for
    /// [`Theme::close_canvas`].
    pub(crate) fn open_canvas(&self) -> CanvasPage {
        let mut state = lock(&self.0);
        let queued = |call: &AdminAsset| {
            matches!(
                call,
                AdminAsset::Enqueue(..) | AdminAsset::Helper(AssetCall::Dequeue(..))
            )
        };
        let registered = state.admin_assets.iter().filter(|call| !queued(call));
        let registered = registered.cloned().collect();
        CanvasPage {
            assets: std::mem::replace(&mut state.admin_assets, registered),
            replayed: std::mem::take(&mut state.replayed),
            shown: state.shown.replace(Assets::new()),
            media: state.media.take(),
        }
    }

    /// Puts the screen's queue back.
    pub(crate) fn close_canvas(&self, page: CanvasPage) {
        let mut state = lock(&self.0);
        state.admin_assets = page.assets;
        state.replayed = page.replayed;
        state.shown = page.shown;
        state.media = page.media;
    }

    /// The extensions' asset calls on an hs-admin screen since the last time,
    /// those of their `styles` or their scripts, made on `assets`: their
    /// files under `plugins/` or `themes/`.
    pub(crate) fn admin_assets(&self, assets: &mut Assets, styles: bool) {
        let mut state = lock(&self.0);
        let made = state.admin_assets.len();
        let taken = match styles {
            true => &mut state.replayed.0,
            false => &mut state.replayed.1,
        };
        let from = std::mem::replace(taken, made);
        replay(&state, assets, styles, from);
    }

    /// Keeps the screen's styles and scripts as they stand, which
    /// `wp_style_is()` and `wp_script_is()` answer from.
    pub(crate) fn show_assets(&self, assets: Assets) {
        lock(&self.0).shown = Some(assets);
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
    /// replay, `wp_*_is()` answered from what the screen has by then; on a
    /// page, the scripts' queue and the extensions' own styles.
    pub(crate) fn asset_call(&self, call: &AssetCall) -> Result<Value, String> {
        let mut state = lock(&self.0);
        match call {
            AssetCall::Is(..) if state.admin => helper(&mut standing(&state), call),
            call if state.admin => {
                state.admin_assets.push(AdminAsset::Helper(call.clone()));
                Ok(Value::Bool(true))
            }
            AssetCall::Localize(..)
            | AssetCall::Dequeue(AssetKind::Script, _)
            | AssetCall::Deregister(AssetKind::Script, _)
            | AssetCall::Is(AssetKind::Script, ..) => helper(&mut state.scripts, call),
            AssetCall::Dequeue(AssetKind::Style, handle) => {
                state.style_queue.retain(|queued| queued != handle);
                state.style_waiting.retain(|queued| queued != handle);
                state.style_gone.insert(handle.clone());
                if let Some(page) = &state.page {
                    let mut enqueued = lock(&page.enqueued);
                    // What only it needed goes with it, what is still needed stays.
                    let chain = style_chain(&state.assets, handle).unwrap_or_default();
                    let chain = chain.iter().map(|(_, asset)| &asset.handle);
                    for gone in chain.chain([handle]) {
                        if !is_queued(&state.assets, &state.style_queue, gone) {
                            enqueued.dequeue_style(gone);
                        }
                    }
                }
                Ok(Value::Null)
            }
            AssetCall::Deregister(AssetKind::Style, handle) => {
                let before = state.assets.len();
                state.assets.retain(|(_, asset)| asset.handle != *handle);
                state.style_conditional.remove(handle);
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
                    // Core's own styles are on the page alone.
                    let on_page = |page: &Arc<Page>| lock(&page.enqueued).is_enqueued(handle);
                    match registered() {
                        true => is_queued(&state.assets, &state.style_queue, handle),
                        false => state.page.as_ref().is_some_and(on_page),
                    }
                };
                match status.as_str() {
                    "registered" => Ok(Value::Bool(registered())),
                    "enqueued" | "queue" => Ok(Value::Bool(enqueued())),
                    _ => Err(UNSERVED.into()),
                }
            }
        }
    }

    /// `wp_print_styles( $handles )`: the tags of the extension styles it
    /// names and what they need, each once, printed where it is called and
    /// not again by the head. With no handles it is not served, as it
    /// would print the queue.
    fn print_styles(&self, args: &[Value]) -> Result<Value, String> {
        let handles: Vec<String> = match args {
            [Value::Array(list)] => list
                .iter()
                .filter_map(|(_, handle)| handle.as_bytes())
                .map(|handle| String::from_utf8_lossy(handle).into_owned())
                .collect(),
            [handle @ Value::String(_)] => {
                vec![String::from_utf8_lossy(&handle.to_php_string()).into_owned()]
            }
            _ => return Err(UNSERVED.into()),
        };
        let state = lock(&self.0);
        let page = state.page.clone().ok_or(NO_PAGE)?;
        let mut links = Vec::new();
        for handle in &handles {
            for link in style_links(&state, &page, handle).unwrap_or_default() {
                // A style the head printed is done, as `WP_Styles` keeps it.
                let new = !lock(&page.printed).contains(&link.handle)
                    && !lock(&page.enqueued).is_printed(&link.handle);
                if new {
                    lock(&page.printed).push(link.handle.clone());
                    links.push(link);
                }
            }
        }
        drop(state);
        let mut enqueued = lock(&page.enqueued);
        links
            .iter()
            .for_each(|link| enqueued.dequeue_style(&link.handle));
        Ok(Value::String(
            hyscribe_render::head::print_extension_styles(&links),
        ))
    }

    /// The stylesheets the extensions enqueued on `enqueue_block_assets`.
    pub(crate) fn block_styles(&self) -> Vec<Link> {
        let page = lock(&self.0).page.clone();
        page.map(|page| lock(&page.block_assets).clone())
            .unwrap_or_default()
    }

    /// Whether the callbacks on `enqueue_block_assets` are running.
    pub(crate) fn set_block_assets(&self, running: bool) {
        lock(&self.0).block_assets = running;
    }

    /// A block theme's template begins to render, or has.
    pub(crate) fn set_template(&self, running: bool) {
        lock(&self.0).template_styles = running.then(Vec::new);
    }

    /// The styles enqueued in the template since the last call, in order.
    pub(crate) fn rendered_styles(&self) -> Vec<String> {
        let mut state = lock(&self.0);
        let rendered = state.template_styles.as_mut().map(std::mem::take);
        rendered.unwrap_or_default()
    }

    /// `wp_dequeue_style()` of what a block that rendered nothing enqueued.
    pub(crate) fn dequeue_rendered(&self, handles: &[String]) {
        let mut state = lock(&self.0);
        state.style_queue.retain(|queued| !handles.contains(queued));
    }

    /// Whether the registered style `handle` was dequeued on the page, or
    /// `wp_print_styles( $handles )` printed it.
    pub(crate) fn style_gone(&self, handle: &str) -> bool {
        let state = lock(&self.0);
        let registered = || state.assets.iter().any(|(_, a)| a.handle == handle);
        let printed = |page: &Arc<Page>| lock(&page.printed).iter().any(|done| done == handle);
        let gone = state.style_gone.contains(handle) || state.page.as_ref().is_some_and(printed);
        gone && registered()
    }

    /// `enqueue_block_styles_assets()` in the editors: the registered block
    /// styles' `style_handle`s.
    pub(crate) fn enqueue_block_styles(&self) {
        let styles = lock(&self.0).block_styles.clone();
        for (_, style) in styles {
            let handle = style.get_str("style_handle").map(Value::to_php_string);
            if let Some(handle) = handle.filter(|handle| !handle.is_empty()) {
                drop(self.enqueue(AssetKind::Style, &String::from_utf8_lossy(&handle)));
            }
        }
    }

    /// The links of the style `handle` an extension registered and the
    /// styles it needs, none for any other.
    pub(crate) fn styles_of(&self, handle: &str) -> Vec<Link> {
        let state = lock(&self.0);
        let Some(page) = state.page.clone() else {
            return Vec::new();
        };
        let mut links = style_links(&state, &page, handle).unwrap_or_default();
        links.retain(|link| !lock(&page.printed).contains(&link.handle));
        links
    }

    /// `wp_enqueue_style()`, `wp_enqueue_script()` and
    /// `wp_enqueue_script_module()` of the assets of block types.
    pub(crate) fn enqueue_all(
        &self,
        (styles, scripts, modules): (&[String], &[String], &[String]),
    ) {
        for handle in styles {
            drop(self.enqueue(AssetKind::Style, handle));
        }
        for handle in scripts {
            drop(self.enqueue(AssetKind::Script, handle));
        }
        for id in modules {
            drop(self.enqueue_module(id));
        }
    }

    /// The stylesheets the extensions enqueued on the page, in order.
    pub(crate) fn styles(&self) -> Vec<Link> {
        let page = lock(&self.0).page.clone();
        page.map(|page| lock(&page.enqueued).links())
            .unwrap_or_default()
    }

    /// The other sites the scripts and styles in the queues come from, for
    /// the site at `home`.
    pub(crate) fn hosts(&self, home: &[u8]) -> Vec<Vec<u8>> {
        let state = lock(&self.0);
        let registered = registered_styles(&state.assets);
        let queued = state.style_queue.iter();
        let styles = queued.filter_map(|handle| registered.get(handle.as_str()));
        let styles = styles.map(|(_, asset)| asset.src.as_str());
        let scripts = state.scripts.queued_sources();
        let scripts = scripts.iter().map(String::as_str);
        hyscribe_render::head::hints::unique_hosts(scripts.chain(styles), home)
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
        if let ContextCall::Conditional(name, args) | ContextCall::Get(name, args) = call
            && args.is_empty()
            && LOOP.contains(&name.as_str())
        {
            return self.run_loop(name);
        }
        match call {
            ContextCall::StripShortcodes(content, tags) => {
                let own = tags.iter().map(String::as_bytes);
                let tags: Vec<&[u8]> = CORE_SHORTCODE_TAGS.iter().copied().chain(own).collect();
                Ok(Value::String(strip_shortcodes(content, &tags)))
            }
            ContextCall::DoShortcode(content, left) => self
                .do_shortcode(content, *left)
                .map(Value::String)
                .map_err(|(Unread::Failed(why) | Unread::Hidden(why))| why),
            ContextCall::DoBlocks(content, left) => self
                .do_blocks(content, *left)
                .map(Value::String)
                .map_err(|(Unread::Failed(why) | Unread::Hidden(why))| why),
            ContextCall::Conditional(name, args) if name == "current_theme_supports" => {
                self.supports(args)
            }
            ContextCall::Conditional(name, args) if args.is_empty() && name == "is_ssl" => {
                let site = self.site().ok_or(NO_SITE)?;
                Ok(Value::Bool(crate::login::is_ssl(&site)))
            }
            ContextCall::Conditional(name, args)
                if args.is_empty() && name == "is_admin_bar_showing" =>
            {
                Ok(Value::Bool(self.admin_bar_showing()))
            }
            ContextCall::Get(name, args)
                if args.is_empty() && name == "get_registered_nav_menus" =>
            {
                let menus = lock(&self.0).menus.clone();
                let location = |(slug, description): (String, String)| {
                    (
                        Key::from_php_string(slug.into_bytes()),
                        Value::String(description.into_bytes()),
                    )
                };
                Ok(Value::Array(menus.into_iter().map(location).collect()))
            }
            ContextCall::Get(name, args) if args.is_empty() && name == "content_width" => {
                let width = lock(&self.0).content_width;
                Ok(width.map_or(Value::Null, |width| Value::Int(width.into())))
            }
            ContextCall::Conditional(name, args)
                if args.is_empty() && REQUEST.contains(&name.as_str()) =>
            {
                let state = lock(&self.0);
                Ok(Value::Bool(match name.as_str() {
                    "is_admin" | "is_blog_admin" => state.admin,
                    "wp_doing_ajax" => state.ajax,
                    "wp_doing_cron" => state.cron,
                    // A single site has no network.
                    _ => false,
                }))
            }
            // The locale is loaded before any hook, and none served is read
            // from right to left.
            ContextCall::Conditional(name, args) if args.is_empty() && name == "is_rtl" => {
                Ok(Value::Bool(false))
            }
            ContextCall::Conditional(name, args) if CONDITIONALS.contains(&name.as_str()) => {
                self.answer(&ThemeCall::Conditional(name.clone(), args.clone()))
            }
            ContextCall::Conditional(name, args) | ContextCall::Get(name, args)
                if POST_TAGS.contains(&name.as_str()) =>
            {
                self.post_tag(call, (name, args), readable)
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
            ContextCall::Get(name, args) if name == "wp_get_typography_font_size_value" => {
                self.font_size(args).map_err(String::from)
            }
            ContextCall::Get(name, args) if helpers::NAMES.contains(&name.as_str()) => {
                let site = self.site().ok_or(NO_SITE)?;
                let lists = lock(&self.0).kses.clone();
                helpers::answer(&site, &lists, name, args).map_err(String::from)
            }
            ContextCall::Get(name, args) if urls::NAMES.contains(&name.as_str()) => {
                let site = self.site().ok_or(NO_SITE)?;
                urls::answer(&site, name, args).map_err(String::from)
            }
            ContextCall::Get(name, args) => self.site_value(name, args, readable),
            ContextCall::Conditional(..) | ContextCall::Hash(..) => Err(UNSERVED.into()),
        }
    }

    /// `wp_get_typography_font_size_value( $preset, $settings )` with the
    /// active theme's global settings; a `$settings` of true or false turns
    /// fluid typography on or off.
    fn font_size(&self, args: &[Value]) -> Result<Value, &'static str> {
        let (preset, settings) = match args {
            [preset @ Value::Array(_)] => (preset, Value::Array(Vec::new())),
            [preset @ Value::Array(_), settings @ Value::Array(_)] => (preset, settings.clone()),
            [preset @ Value::Array(_), fluid @ Value::Bool(_)] => {
                let entry = |name: &[u8], value| (Key::String(name.to_vec()), value);
                let fluid = Value::Array(vec![entry(b"fluid", fluid.clone())]);
                (preset, Value::Array(vec![entry(b"typography", fluid)]))
            }
            _ => return Err(UNSERVED),
        };
        let page = lock(&self.0).page.clone();
        let own = page.and_then(|page| page.head.as_ref().map(|(global, _)| global.clone()));
        let site = self.site().ok_or(NO_SITE)?;
        let global = own.as_deref().unwrap_or(site.theme.global_styles());
        let size = global.font_size_value_with(preset, &settings);
        Ok(size.unwrap_or(Value::Null))
    }

    /// One of [`POST_TAGS`] for an extension: of the global post, or of the
    /// post the password tags name, when its type is `readable`.
    fn post_tag(
        &self,
        call: &ContextCall,
        (name, args): (&str, &[Value]),
        readable: &(dyn Fn(&str) -> bool + Sync),
    ) -> Result<Value, String> {
        let named = name.contains("password");
        // The numbers name callbacks of the theme's, not the extension's.
        let own = |name: &str| ["callback", "end-callback", "walker"].contains(&name);
        let given = args.first().and_then(Value::as_array).unwrap_or_default();
        if given
            .iter()
            .any(|(key, _)| own(&lossy(&key.to_php_string())))
        {
            return Err(UNSERVED.into());
        }
        self.tag(name, &|classic, scope| {
            let kind = classic.type_of(scope, args.first().filter(|_| named));
            if !kind.is_some_and(|kind| readable(&kind)) {
                return Err(Unserved);
            }
            match (call, name, args) {
                (ContextCall::Conditional(..), "post_password_required", _) => {
                    classic.is(scope, name, args).map(Value::Bool)
                }
                (ContextCall::Conditional(..), ..) => Err(Unserved),
                (_, "comments_template", []) => Ok(Value::Bool(classic.set_up_comments(scope))),
                (_, "wp_list_comments" | "comment_form", _) => {
                    classic.print(scope, (name, args)).map(Value::String)
                }
                (_, "get_the_password_form", _) => classic.get(scope, name, args),
                // The links PHP would print are the answer, as an extension
                // prints nothing itself.
                (_, "paginate_comments_links", _) => match classic.get(scope, name, args)? {
                    Value::Null => classic.print(scope, (name, args)).map(Value::String),
                    links => Ok(links),
                },
                _ => Err(Unserved),
            }
        })
    }

    /// One of [`LOOP`] on a page a PHP template would print; a block
    /// template's loops are its blocks', and a request without a page has none.
    fn run_loop(&self, name: &str) -> Result<Value, String> {
        let page = lock(&self.0).page.clone().ok_or(NO_PAGE)?;
        match name {
            "the_post" => {}
            "have_posts" if !page.queried => return Ok(Value::Bool(false)),
            _ if !page.queried => return Ok(Value::Null),
            _ => {}
        }
        if page.request_only {
            return Err(NO_PAGE.into());
        }
        if *lock(&page.blocks) {
            return Err(IN_BLOCKS.into());
        }
        self.answer(&match name {
            "have_posts" => ThemeCall::HavePosts,
            "the_post" => ThemeCall::ThePost,
            "rewind_posts" => ThemeCall::RewindPosts,
            _ => ThemeCall::ResetPostdata,
        })
    }

    /// `is_admin_bar_showing()`: never in an Ajax request or an embed, always
    /// on an hs-admin screen, else when the page's viewer is logged in and
    /// shows the toolbar, through the `show_admin_bar` filter. A visitor
    /// never sees it.
    fn admin_bar_showing(&self) -> bool {
        let state = lock(&self.0);
        if state.ajax {
            return false;
        }
        let page = state.page.as_ref();
        if page.is_some_and(|page| page.request.embed) {
            return false;
        }
        state.admin
            || page
                .and_then(|page| page.viewer.as_ref())
                .is_some_and(|viewer| viewer.toolbar)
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
        let Some(global) = global() else {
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
        if ["wp_hash", "get_avatar_url"].contains(&name) && !self.paged() {
            let (site, handle) = self.site_handle()?;
            return tokio::task::block_in_place(|| {
                let mut reads = Reads::new(&site, handle);
                reads.with_theme(self);
                let answer = signed_or_pictured(&reads, name, args);
                reads.finish().map_err(super::failed)?;
                answer.map_err(|Unserved| UNSERVED.to_string())
            });
        }
        self.on_page(&|_, reads, page| {
            let answer = match (name, args) {
                ("get_the_excerpt", [id]) => {
                    let id = u64::try_from(id.to_int()).map_err(|_| Unserved)?;
                    let post = reads.post(id).filter(|post| readable(&post.post_type));
                    let post = post.ok_or(Unserved)?;
                    let theme = crate::active_theme(&page.site, reads);
                    kept(|| the_excerpt(theme, reads, &post))
                }
                _ => return signed_or_pictured(reads, name, args),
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
            let mut held = lock(&page.block_assets);
            for link in held.iter_mut().filter(|link| link.handle == handle) {
                link.after.push(css.clone());
            }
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
        (title, global): (&DocumentTitle, Option<Arc<GlobalStyles>>),
    ) {
        let viewer = lock(&self.0).viewer.clone();
        let head = global.map(|global| (global, title.clone()));
        self.open(page, (files, head), (viewer, false, true));
    }

    /// Starts the request's own page, before a page renders, as `viewer`:
    /// the extensions' calls on `template_redirect`, in a REST request or
    /// in Ajax answer over `request` until [`Theme::end_request`], as PHP's main
    /// query and globals answer there. Nothing enqueues on it, and a read
    /// that fails fails its call.
    pub(crate) fn begin_request(
        &self,
        (site, request): (&Arc<Site>, &Request),
        viewer: Option<Arc<Viewer>>,
    ) {
        self.open((site, request), (&[], None), (viewer, true, true));
    }

    /// [`Theme::begin_request`] for a REST request, whose main query is empty.
    pub(crate) fn begin_rest(&self, (site, request): (&Arc<Site>, &Request)) {
        self.open((site, request), (&[], None), (None, true, false));
    }

    fn open(
        &self,
        (site, request): (&Arc<Site>, &Request),
        (files, head): (&[TemplateFile], Option<(Arc<GlobalStyles>, DocumentTitle)>),
        (viewer, request_only, queried): (Option<Arc<Viewer>>, bool, bool),
    ) {
        let page = opened((site, request), Handle::current(), (viewer, request_only));
        let page = Arc::new(Page {
            files: files.to_vec(),
            head,
            queried,
            ..page
        });
        let mut state = lock(&self.0);
        state.page = Some(page.clone());
        // The styles enqueued before the page.
        if !request_only {
            let queued = state.style_queue.iter();
            let links = queued.filter_map(|handle| style_links(&state, &page, handle).ok());
            let mut enqueued = lock(&page.enqueued);
            links
                .flatten()
                .for_each(|link| enqueued.enqueue_style(link));
        }
    }

    /// Starts a block theme's page `request` of `site`, its template
    /// rendering until [`Theme::rendered`]: the extensions' `context` calls
    /// answer over it until [`Theme::finish`].
    pub(crate) fn begin_blocks(&self, (site, request): (&Arc<Site>, &Request)) {
        let viewer = lock(&self.0).viewer.clone();
        self.open((site, request), (&[], None), (viewer, false, true));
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

    /// A guard that calls [`Theme::end_request`] when it goes out of scope,
    /// even while the task unwinds from a panic. Make it before beginning
    /// the page, so a call that panics still ends the page it began.
    pub(crate) fn ended(&self) -> Ended<'_> {
        Ended(self)
    }

    /// Ends a block theme's page: the first database error the extensions'
    /// calls met, which fails the page.
    pub(crate) fn finish(&self) -> Result<(), DbError> {
        let page = lock(&self.0).page.take();
        let failed = page.and_then(|page| lock(&page.progress).error.take());
        failed.map_or(Ok(()), Err)
    }

    /// Ends the page with what the theme `rendered`, its late styles moved
    /// into its head; it fails with the first database error its tags met,
    /// or once its time is up.
    pub(crate) fn end(
        &self,
        rendered: Result<Vec<u8>, hyscribe_ext::Fault>,
    ) -> Result<Vec<u8>, Failed> {
        let page = lock(&self.0).page.take();
        let Some(page) = page else {
            return rendered.map_err(Failed::Theme);
        };
        let failed = lock(&page.progress).error.take();
        // The theme's fault is the page's own end where its time is up.
        let over = || (Instant::now() >= page.until).then(DbError::out_of_time);
        if let Some(failed) = failed.or_else(over) {
            return Err(Failed::Database(failed));
        }
        let rendered = rendered.map_err(Failed::Theme)?;
        Ok(hoist(&rendered, &page.enqueued, &page.hole))
    }
}

/// What the active classic theme supports, and its custom background as
/// [`Theme::background`] answers it.
#[derive(Default)]
pub(crate) struct Supported {
    supports: Vec<String>,
    background: (bool, Vec<u8>),
}

/// The page the REST API previews a widget of the class `base` with
/// `instance` in, under a classic theme with its `global` styles or the
/// active block theme.
pub(crate) fn preview_page(
    (site, request, reads): (&Site, &Request, &Reads<'_>),
    global: Option<Arc<GlobalStyles>>,
    supported: &Supported,
    (base, instance): (&[u8], Option<&Value>),
) -> Vec<u8> {
    let theme = crate::active_theme(site, reads);
    let title = DocumentTitle {
        title: String::new(),
        page: None,
        context: Context::Site(site.name()),
    };
    let preview = WidgetPreview {
        theme,
        classic: global.as_deref(),
        site: reads,
        request,
        title: &title,
        supports: &|feature| supported.supports.iter().any(|s| s == feature),
        active: (theme.template_slug(), theme.slug()),
        background: (supported.background.0, &supported.background.1),
    };
    preview.page(base, instance)
}

/// Ends the request's page when dropped, so a panic between a page's
/// beginning and its end does not leave the page holding the site, whose
/// running extensions hold the theme that holds the page. `end_request`
/// takes a poisoned lock as it stands, so dropping the guard never panics.
pub(crate) struct Ended<'a>(&'a Theme);

impl Drop for Ended<'_> {
    fn drop(&mut self) {
        self.0.end_request();
    }
}

/// The extensions' asset calls from the `from`th on, those of their `styles`
/// or their scripts, made on `assets`.
fn replay(state: &State, assets: &mut Assets, styles: bool, from: usize) {
    let wanted = if styles {
        AssetKind::Style
    } else {
        AssetKind::Script
    };
    for call in state
        .admin_assets
        .iter()
        .skip(from)
        .filter(|call| call.kind() == wanted)
    {
        match call {
            AdminAsset::Register(slug, asset) => {
                let src = asset_url(state, slug, &asset.src);
                let version = asset.version.as_deref().unwrap_or_default();
                if asset.kind == AssetKind::Style {
                    let file = (asset.handle.as_str(), src.as_str());
                    let needs = (&asset.deps[..], version);
                    assets.register_own_style(file, needs, &asset.placement);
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

/// An hs-admin screen's styles and scripts as they stand, or those of the
/// request before a screen begins: `admin.php` enqueues the first of them.
fn standing(state: &State) -> Assets {
    let mut assets = state.shown.clone().unwrap_or_else(|| {
        let mut first = Assets::new();
        if state.screen {
            first.enqueue_script("common");
            first.enqueue_script("admin-bar");
            first.enqueue_style("admin-bar");
        }
        first
    });
    replay(state, &mut assets, true, state.replayed.0);
    replay(state, &mut assets, false, state.replayed.1);
    assets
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
    // The actions of `get_header()` and the first of `get_template_part()`
    // are given the name as it was passed, null for none.
    let passed = name.as_deref();
    let given_name = passed.map_or(Value::Null, |name| Value::String(name.into()));
    let name = passed.filter(|name| !name.is_empty());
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
                &[&given, &given_name, &args],
            );
            let templates: Vec<String> = candidates.iter().map(|c| format!("{c}.php")).collect();
            // `$name = (string) $name`: the second action has an empty string.
            let named = Value::String(name.unwrap_or_default().into());
            do_action("get_template_part", &[&given, &named, &templates, &args]);
        }
        _ => do_action(action, &[&given_name, &args]),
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

/// The links of the style `handle` and the styles it needs, as `page`
/// prints them.
fn style_links(state: &State, page: &Page, handle: &str) -> Result<Vec<Link>, String> {
    style_chain(&state.assets, handle).map(|chain| chain_links(state, page, chain))
}

/// The links of the styles of `chain`, as `page` prints them.
fn chain_links(state: &State, page: &Page, chain: Vec<(String, Asset)>) -> Vec<Link> {
    let siteurl = page.site.option("siteurl");
    let link = |(slug, asset): (String, Asset)| {
        let after = state.inline.iter().filter(|(h, _)| *h == asset.handle);
        let place = asset_place(state, &slug, &asset.src);
        Link {
            css: style_css(state, place, &asset.handle),
            after: after.map(|(_, css)| css.clone()).collect(),
            // A style with no `src` is only its inline code.
            href: match (asset.src.is_empty(), asset.src.starts_with("https://")) {
                (true, _) => String::new(),
                (false, true) => asset.src.clone(),
                (false, false) => {
                    format!("{siteurl}/wp-content/{}/{}/{}", place.0, place.1, asset.src)
                }
            },
            handle: asset.handle,
            version: asset.version,
            // `wp_register_style()`'s default.
            media: Some(asset.placement)
                .filter(|m| !m.is_empty())
                .unwrap_or("all".into()),
        }
    };
    // `WP_Styles::do_item()` prints none that is conditional, though it
    // stays among what the others need.
    let printed = chain
        .into_iter()
        .filter(|(_, asset)| !state.style_conditional.contains(&asset.handle));
    printed.map(link).collect()
}

/// The contents of the file `wp_style_add_data( 'path' )` named for a
/// style, when it is small enough to be inlined, of the package the style's
/// [`asset_place`] names.
fn style_css(state: &State, (kind, slug): (&str, &str), handle: &str) -> Option<String> {
    let (_, file) = state
        .style_paths
        .iter()
        .find(|(known, _)| known == handle)?;
    let root = match kind {
        "themes" => &state.folder,
        _ => &state.plugins,
    };
    let root = root.as_ref()?;
    let at = root.join(slug).join("public").join(file);
    let limit = hyscribe_render::head::INLINE_LIMIT as u64;
    let bytes = hyscribe_ext::installed::read_at_most(&at, limit).ok()?;
    String::from_utf8(bytes)
        .ok()
        .filter(|css| css.len() as u64 <= limit)
}

/// The registered styles by handle, a handle registered twice as its first,
/// as `add()` keeps it.
fn registered_styles(assets: &[(String, Asset)]) -> HashMap<&str, &(String, Asset)> {
    let mut registered = HashMap::new();
    for entry in assets {
        registered.entry(entry.1.handle.as_str()).or_insert(entry);
    }
    registered
}

/// `WP_Dependencies::query( $handle, 'enqueued' )`: whether `handle` is in
/// the `queue` or a style there needs it, however far down.
fn is_queued(assets: &[(String, Asset)], queue: &[String], handle: &str) -> bool {
    let registered = registered_styles(assets);
    let mut seen: HashSet<&str> = HashSet::new();
    let mut open: Vec<&str> = queue.iter().map(String::as_str).collect();
    while let Some(next) = open.pop() {
        if next == handle {
            return true;
        }
        let needs = registered.get(next).filter(|_| seen.insert(next));
        open.extend(
            needs
                .iter()
                .flat_map(|(_, asset)| &asset.deps)
                .map(String::as_str),
        );
    }
    false
}

/// The styles `handle` brings to the queue, each with the slug of its
/// extension, as `WP_Dependencies::all_deps()` orders them: what a style
/// needs before it, depth first, each once, on a stack of its own so a long
/// chain cannot overflow the thread's. A style that needs a handle no
/// extension registered (core's included, which are not served) stops the
/// walk: it and what needs it are left out, but those already placed stay,
/// as in PHP. A handle no extension registered brings none, and a style that
/// needs itself is refused.
fn style_chain(assets: &[(String, Asset)], handle: &str) -> Result<Vec<(String, Asset)>, String> {
    let registered = registered_styles(assets);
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

/// Whether the package of the theme `slug` in `themes` serves a file of its
/// own at `path`, a plain path.
fn own_file(themes: &std::path::Path, slug: &str, path: &str) -> bool {
    let plain = path.split('/').all(|part| !matches!(part, "" | "." | ".."));
    plain && themes.join(slug).join("public").join(path).is_file()
}

#[cfg(test)]
pub(crate) mod tests;
