// SPDX-License-Identifier: AGPL-3.0-or-later

//! The frame of every hs-admin screen, as `admin-header.php` and
//! `admin-footer.php` print it around the screen's own markup.

use hyscribe_kses::{esc_attr, esc_html, esc_url, parse_url};
use hyscribe_model::hooks::{
    Core, CoreFilter, apply_filters, apply_filters_among, do_action, do_action_printing,
};
use hyscribe_phpser::{
    Key, Maybe, Value, add_query_arg, is_empty_string, maybe_unserialize, parse_str,
    remove_query_arg, stripslashes, urlencode,
};
use hyscribe_render::head::{
    A11Y_REGIONS, PageModule, admin_script_modules, emoji_detection_script, hints, json_hex_tag,
    site_icon_tags,
};
use hyscribe_render::kses::wp_kses_post;
use hyscribe_render::post::sanitize_html_class;
use hyscribe_render::theme::Theme;

use crate::admin_bar::{BarSite, BarView, Browser, admin_bar};
use crate::assets::{Assets, Urls, cookie_path, inline_script};
use crate::look::{bar_style, editor_icon_style, mark_icon, porting_mailto, welcome_style};
use crate::menu::{Look, Screen, admin_menu, clean_links, commands};

/// What core's `wp_removable_query_args()` leaves out of the canonical admin
/// URL, before its filter.
pub const REMOVABLE: [&[u8]; 31] = [
    b"activate",
    b"activated",
    b"admin_email_remind_later",
    b"admin_email_updated",
    b"approved",
    b"core-major-auto-updates-saved",
    b"deactivate",
    b"delete_count",
    b"deleted",
    b"disabled",
    b"doing_wp_cron",
    b"enabled",
    b"error",
    b"hotkeys_highlight_first",
    b"hotkeys_highlight_last",
    b"ids",
    b"locked",
    b"message",
    b"network_admin_email_updated",
    b"same",
    b"saved",
    b"settings-updated",
    b"skipped",
    b"spammed",
    b"trashed",
    b"translation_updates",
    b"unspammed",
    b"untrashed",
    b"update",
    b"updated",
    b"wp-post-new-reload",
];

/// `wp_removable_query_args()`; in the media grid (`grid`) `upload.php`
/// leaves `error` alone, after the extensions' callbacks at 10 as it adds its
/// own once they are loaded.
pub fn removable_query_args(grid: bool) -> Vec<Vec<u8>> {
    let list = |args: &[&[u8]]| {
        let args = args.iter().zip(0..);
        Value::Array(
            args.map(|(arg, n)| (Key::Int(n), Value::String(arg.to_vec())))
                .collect(),
        )
    };
    let mut core: Vec<CoreFilter<'_>> = Vec::new();
    if grid {
        core.push((11, Box::new(|_| list(&[b"error"]))));
    }
    let args = apply_filters_among("removable_query_args", list(&REMOVABLE), &[], core);
    let args = args.as_array().unwrap_or_default().iter();
    args.map(|(_, arg)| arg.to_php_string()).collect()
}

/// `remove_query_arg( wp_removable_query_args(), $url )`.
pub fn without_removable(url: &[u8]) -> Vec<u8> {
    let args = removable_query_args(false);
    let args: Vec<&[u8]> = args.iter().map(Vec::as_slice).collect();
    remove_query_arg(&args, url)
}

/// `wp_get_admin_notice( $message )` with an `id` (none when empty), its
/// classes after `notice` (each once, as the tag processor adds them), and
/// the message in a paragraph when `wrap`. The tag processor inserts the
/// `id` right after the tag name, so it comes first.
pub(crate) fn admin_notice(message: &str, id: &str, classes: &str, wrap: bool) -> String {
    notice(message, id, classes, wrap, true)
}

fn notice(message: &str, id: &str, classes: &str, wrap: bool, id_first: bool) -> String {
    let mut names: Vec<&str> = vec!["notice"];
    for name in classes.split(' ').filter(|name| !name.is_empty()) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let class = names.join(" ");
    let id = if id.is_empty() {
        String::new()
    } else {
        format!(" id=\"{id}\"")
    };
    let (first, second) = if id_first {
        (id, format!(" class=\"{class}\""))
    } else {
        (format!(" class=\"{class}\""), id)
    };
    if wrap {
        format!("<div{first}{second}><p>{message}</p></div>")
    } else {
        format!("<div{first}{second}>{message}</div>")
    }
}

/// `wp_admin_notice()`: the notice through `wp_kses_post()`, which writes
/// the class before the `id`, then with `nonce` in the place of each
/// `_wpnonce` argument's `NONCE`.
pub(crate) fn wp_admin_notice(
    message: &str,
    id: &str,
    classes: &str,
    wrap: bool,
    nonce: &str,
) -> String {
    let notice = notice(message, id, classes, wrap, false);
    let notice = String::from_utf8_lossy(&wp_kses_post(notice.as_bytes(), b"")).into_owned();
    notice.replace(
        &format!(";_wpnonce={}", crate::list_table::NONCE),
        &format!(";_wpnonce={nonce}"),
    )
}

/// `$wp_version`.
pub(crate) const VERSION: &str = include_str!("../../../wordpress/VERSION");

const CUSTOMIZE: &str = include_str!("page/customize.html");
const AUTH_CHECK: &str = include_str!("page/auth-check.html");
const CANONICAL: &str = include_str!("page/canonical.html");
/// `addLoadEvent()`, which `admin-header.php` prints as an inline script.
const ADD_LOAD_EVENT: &str = "function addLoadEvent( func ) {\n\tif ( typeof jQuery !== 'undefined' ) {\n\t\tjQuery( function () {\n\t\t\tfunc();\n\t\t} );\n\t} else if ( typeof wpOnload !== 'function' ) {\n\t\twindow.wpOnload = func;\n\t} else {\n\t\tconst oldOnload = window.wpOnload;\n\t\twindow.wpOnload = function () {\n\t\t\toldOnload();\n\t\t\tfunc();\n\t\t};\n\t}\n}";
/// `wp_print_view_transitions_render_blocking_link()`.
const EXPECT_LINK: &str = "<link rel=\"expect\" href=\"#wpcontent\" blocking=\"render\" media=\"(prefers-reduced-motion: no-preference)\">\n";
const RELOAD: &str = "\t<script>\n\t\tif ( typeof performance !== 'undefined' && performance.navigation && performance.navigation.type === 2 ) {\n\t\t\tdocument.location.reload( true );\n\t\t}\n\t</script>\n\t";

/// The interim login form, which only a login page on the same domain gets.
const FORM: &str = "\t\t\t<div id=\"wp-auth-check-form\" class=\"loading\" data-src=\"%login_src%\"></div>\n\t\t\t<div class=\"wp-auth-fallback\">";

/// What the frame asks of the site and its logged-in user.
pub trait PageSite: BarSite + Urls {
    /// `get_user_option( $name )`, as stored.
    fn user_option(&self, name: &str) -> Option<Vec<u8>>;
    /// The settings cookie, `wp-settings-{$user_id}`, as sent.
    fn settings_cookie(&self) -> Option<String>;
    /// `get_current_user_id()`.
    fn user_id(&self) -> u64;
    /// `wp_create_nonce( $action )` for the user.
    fn nonce(&self, action: &str) -> String;
    /// `get_user_option( 'admin_color' )`, as stored.
    fn admin_color(&self) -> Option<Vec<u8>>;
    /// The user's `{prefix}persisted_preferences` meta, as stored.
    fn preferences(&self) -> Option<Vec<u8>>;
    /// `wp_login_url()`.
    fn login_url(&self) -> String;
    /// `get_template()`.
    fn template(&self) -> String;
    /// `get_stylesheet()`.
    fn stylesheet(&self) -> String;
    /// The embedded theme the site's stylesheet names, or the default
    /// one where it names a theme the site does not have.
    fn active_theme(&self) -> &Theme;
    /// The bundled theme's font faces as the admin prints them, those of
    /// its `theme.json` only `with_theme`, as its style variations' always.
    fn font_faces(&self, with_theme: bool) -> Vec<u8>;
    /// The capability to edit posts of `kind`, an extension's post type,
    /// and whether its editor is the block editor; none for another type.
    fn own_editor(&self, _kind: &str) -> Option<(String, bool)> {
        None
    }
    /// What the extensions registered and enqueued since the last call, in
    /// their `admin_enqueue_scripts` callbacks or later on the page, added to
    /// `assets`: their styles, or their scripts.
    fn extension_assets(&self, _assets: &mut Assets, _styles: bool) {}
    /// Shows the extensions the page's styles and scripts as they stand,
    /// for `wp_style_is()` and `wp_script_is()`.
    fn show_assets(&self, _assets: &dyn Fn() -> Assets) {}
    /// `wp_enqueue_registered_block_scripts_and_styles()` in a block editor:
    /// enqueues what the extensions' block types name for it.
    fn enqueue_block_types(&self) {}
    /// Marks the start and end of `enqueue_block_assets` on a block editor
    /// screen.
    fn block_assets_phase(&self, _running: bool) {}
    /// What the extensions' block types and their callbacks on
    /// `enqueue_block_assets` enqueue in the editor's canvas, added to
    /// `assets`; answers the block types' styles of the editor alone, which
    /// come after the theme's.
    fn canvas_assets(&self, _assets: &mut Assets) -> Vec<String> {
        Vec::new()
    }
    /// `wp_get_custom_css()`: the active theme's Additional CSS.
    fn additional_css(&self) -> Vec<u8>;
    /// The stylesheets an extension theme's `add_editor_style()` named that
    /// the block editor loads, each the CSS and the address it is served at.
    fn extension_editor_styles(&self) -> Vec<(Vec<u8>, String)> {
        Vec::new()
    }
    /// The block styles an extension's `register_block_style()` added, each
    /// its block and its properties, and whether they stand for the built in
    /// theme's.
    fn extension_block_styles(&self) -> (bool, Vec<(String, Value)>) {
        (false, Vec::new())
    }
    /// What an extension's `wp_enqueue_media()` (SDK 0.9) adds: the data of
    /// the media scripts it enqueued, set on `assets`, and the media
    /// templates the footer prints; empty when none called it.
    fn extension_media(&self, _assets: &mut Assets, _browser: &Browser) -> String {
        String::new()
    }

    /// The script modules the extensions registered and the ids they
    /// enqueued, which the footer prints with the screen's own.
    fn extension_modules(&self) -> (Vec<PageModule>, Vec<String>);
    /// The script modules of the entity actions and fields the user may use
    /// (`wp_get_all_registered_entity_action_modules()` and the fields'), in
    /// the order the editor script declares them.
    fn entity_modules(&self) -> Vec<String>;
    /// The plugin files (`akismet/akismet.php`) an installed extension
    /// stands in for.
    fn plugin_files(&self) -> Vec<String>;
    /// The themes installed in `hyscribe/themes/`, by folder name.
    fn installed_themes(&self) -> Vec<crate::appearance::InstalledTheme>;
}

/// `wp_is_meta_box_reordering_enabled()`: on unless the user turned it off.
pub(crate) fn meta_box_reordering(site: &dyn PageSite) -> bool {
    site.user_option("meta_box_reordering").as_deref() != Some(b"disabled")
}

/// Whether the site's active theme is one of the embedded block themes, and
/// not a package or one it does not have, which are classic.
pub fn has_block_theme(site: &dyn PageSite) -> bool {
    let theme = site.active_theme();
    theme.is_block_theme() && site.stylesheet() == theme.slug()
}

/// A help tab: ID, title and content.
pub struct HelpTab<'a> {
    /// The tab's ID, which its link and panel IDs carry.
    pub id: &'a str,
    /// Its title, as text.
    pub title: &'a str,
    /// Its content, as markup.
    pub content: &'a str,
}

/// A screen, as its file sets it up before `admin-header.php`.
pub struct Page<'a> {
    /// Which screen the menu highlights as current.
    pub screen: Screen<'a>,
    /// `$current_screen->id`.
    pub id: &'a str,
    /// `$title`.
    pub title: &'a str,
    /// The Help panel's tabs, in order.
    pub help: &'a [HelpTab<'a>],
    /// The help sidebar, as markup.
    pub sidebar: &'a str,
    /// `WP_Screen::render_screen_options()`'s markup, empty for none.
    pub screen_options: &'a str,
    /// Handles of the styles its file enqueues in `admin_enqueue_scripts`.
    pub styles: &'a [&'a str],
    /// Handles of the scripts its file enqueues in `admin_enqueue_scripts`.
    pub scripts: &'a [&'a str],
    /// The scripts the screen's markup enqueues as it prints.
    pub late_scripts: &'a [&'a str],
    /// The screen's localized script data: handle and its `var` statement.
    pub script_data: &'a [(&'a str, String)],
    /// The screen's inline scripts after a handle's: handle and script.
    pub script_after: &'a [(&'a str, String)],
    /// The styles the screen's markup enqueues as it prints.
    pub late_styles: &'a [&'a str],
    /// What the screen's `admin_head` hooks print.
    pub admin_head: &'a str,
    /// What the screen's `admin_footer` hooks print.
    pub admin_footer: &'a str,
    /// What the screen prints after the footer scripts.
    pub footer_scripts: &'a str,
    /// The screen's markup, between the header and the footer.
    pub content: &'a str,
    /// The requested URL without `wp_removable_query_args()`.
    pub canonical: &'a str,
    /// The scheme and host of the request.
    pub origin: &'a str,
    /// The admin bar's View link to what the screen is about.
    pub view: Option<BarView<'a>>,
}

/// The request a screen answers.
pub struct Request<'a> {
    /// The requested URL without `wp_removable_query_args()`.
    pub canonical: &'a str,
    /// `scheme://host[:port]`, the base for absolute URLs of the screen.
    pub origin: &'a str,
    /// `$_SERVER['REQUEST_URI']`, slashed.
    pub uri: &'a str,
    /// The browser that asks.
    pub browser: &'a Browser<'a>,
}

/// `$_GET` of `query`: each name and its string; `None` if one is not a
/// string or not text.
pub fn query_strings(query: &str) -> Option<Vec<(String, String)>> {
    let parsed = parse_str(query.as_bytes());
    let mut args = Vec::new();
    for (key, value) in parsed.as_array().unwrap_or_default() {
        let Value::String(value) = value else {
            return None;
        };
        let key = match key {
            Key::String(key) => String::from_utf8(key.clone()).ok()?,
            Key::Int(key) => key.to_string(),
        };
        args.push((key, String::from_utf8(value.clone()).ok()?));
    }
    Some(args)
}

/// A color scheme `register_admin_color_schemes()` adds.
pub(crate) struct Scheme {
    pub(crate) name: &'static str,
    /// Its name in the color picker.
    pub(crate) label: &'static str,
    pub(crate) stylesheet: bool,
    /// Base, focus and current icon colors.
    pub(crate) icons: [&'static str; 3],
    /// The colors the picker shows.
    pub(crate) palette: &'static [&'static str],
}

/// The schemes hs-admin offers, by name: `modern`, WordPress's near-black
/// "Default", is left out for [`HYSCRIBE`], built in the brand's colours
/// (ADR 0008, `reference/admin-colors`).
pub(crate) const SCHEMES: [Scheme; 9] = [
    Scheme {
        name: "blue",
        label: "Blue",
        stylesheet: true,
        icons: ["#e5f8ff", "#fff", "#fff"],
        palette: &["#183751", "#245278", "#437aa8", "#e1a948"],
    },
    Scheme {
        name: "coffee",
        label: "Coffee",
        stylesheet: true,
        icons: ["#f3f2f1", "#fff", "#fff"],
        palette: &["#382e27", "#5c4c40", "#916745", "#9ea476"],
    },
    Scheme {
        name: "ectoplasm",
        label: "Ectoplasm",
        stylesheet: true,
        icons: ["#ece6f6", "#fff", "#fff"],
        palette: &["#392751", "#4a3369", "#646c3e", "#d46f15"],
    },
    Scheme {
        name: "fresh",
        label: "Fresh",
        stylesheet: false,
        icons: ["#c3c4c7", "#72aee6", "#fff"],
        palette: &["#1d2327", "#2c3338", "#2271b1", "#72aee6"],
    },
    Scheme {
        name: "hyscribe",
        label: "HyScribe",
        stylesheet: true,
        icons: ["#f1f2f3", "#fff", "#fff"],
        palette: &["#131b26", "#003364", "#1a5fd0", "#c99a3a"],
    },
    Scheme {
        name: "light",
        label: "Light",
        stylesheet: true,
        icons: ["#999", "#ccc", "#ccc"],
        palette: &["#e5e5e5", "#6a6a6a", "#c64606", "#007cba"],
    },
    Scheme {
        name: "midnight",
        label: "Midnight",
        stylesheet: true,
        icons: ["#f1f2f3", "#fff", "#fff"],
        palette: &["#232a2e", "#333c42", "#69a8bb", "#cf4339"],
    },
    Scheme {
        name: "ocean",
        label: "Ocean",
        stylesheet: true,
        icons: ["#f2fcff", "#fff", "#fff"],
        palette: &["#2b3f44", "#39535a", "#567958", "#aa9d88"],
    },
    Scheme {
        name: "sunrise",
        label: "Sunrise",
        stylesheet: true,
        icons: ["#f3f1f1", "#fff", "#fff"],
        palette: &["#6f2724", "#8a312d", "#ad631e", "#ccaf0b"],
    },
];

/// The scheme of a user whose stored one is missing, `modern` or unknown.
const HYSCRIBE: usize = 4;

/// The scheme hs-admin shows for the stored `admin_color`.
pub(crate) fn scheme(color: &[u8]) -> &'static Scheme {
    SCHEMES
        .iter()
        .find(|scheme| scheme.name.as_bytes() == color)
        .unwrap_or(&SCHEMES[HYSCRIBE])
}

/// `esc_js()`: special characters as entities, backslashes stripped, then
/// quotes, backslashes and NULs slashed and line breaks as `\n`.
pub fn esc_js(text: &str) -> String {
    let safe = esc_attr(text.as_bytes());
    let mut stripped = String::new();
    let mut chars = safe.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('0') => stripped.push('\0'),
                Some(next) => stripped.push(next),
                None => break,
            },
            c => stripped.push(c),
        }
    }
    let mut out = String::new();
    for c in apostrophes(&stripped).chars() {
        match c {
            '\r' => {}
            '\n' => out.push_str("\\n"),
            '\0' => out.push_str("\\0"),
            '\\' | '\'' | '"' => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out
}

/// `preg_replace( '/&#(x)?0*(?(1)27|39);?/i', "'", $text )`.
fn apostrophes(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("&#") {
        let (head, tail) = rest.split_at(at);
        out.push_str(head);
        let after = tail.get(2..).unwrap_or_default();
        let (hex, digits) = match after.strip_prefix(['x', 'X']) {
            Some(digits) => (true, digits),
            None => (false, after),
        };
        let digits = digits.trim_start_matches('0');
        let code = if hex { "27" } else { "39" };
        if let Some(end) = digits.strip_prefix(code) {
            out.push('\'');
            rest = end.strip_prefix(';').unwrap_or(end);
        } else {
            out.push_str("&#");
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

pub(crate) fn text(value: &str) -> Value {
    Value::String(value.as_bytes().to_vec())
}

pub(crate) fn object(entries: Vec<(&str, Value)>) -> Value {
    Value::Array(
        entries
            .into_iter()
            .map(|(key, value)| (Key::String(key.as_bytes().to_vec()), value))
            .collect(),
    )
}

pub(crate) fn json(value: &Value) -> String {
    String::from_utf8_lossy(&json_hex_tag(value)).into_owned()
}

/// The page `site` shows its user, or `None` when
/// `user_can_access_admin_page()` turns them away.
pub fn admin_page(site: &dyn PageSite, page: &Page, browser: &Browser) -> Option<String> {
    admin_page_with(site, page, browser, &Extras::default())
}

/// What a screen adds to [`Page`]: the block editor's.
#[derive(Default)]
pub struct Extras<'a> {
    /// What the `admin_body_class` filter returns.
    pub body_class: &'a str,
    /// `$current_screen->is_block_editor()`.
    pub block_editor: bool,
    /// Handles of the script modules its file enqueues.
    pub modules: &'a [String],
    /// The script modules its file registers for itself.
    pub own_modules: &'a [PageModule],
    /// What the screen's own `admin_enqueue_scripts` callback registers and
    /// enqueues, before the emoji styles and the page's scripts.
    pub enqueued: Option<&'a dyn Fn(&mut Assets)>,
    /// The screen's inline scripts and styles, added to what is registered.
    pub assets: Option<&'a dyn Fn(&mut Assets)>,
    /// What the screen prints after the footer scripts, in place of the
    /// emoji detection script it removes.
    pub footer: Option<&'a str>,
    /// The screen's options and markup, made after the header's hooks have
    /// run, as the screen's own file builds them after `admin-header.php`,
    /// in place of the page's.
    pub late: Option<&'a dyn Fn() -> (String, String)>,
    /// `do_action( $page_hook )` of a plugin's page, run once the header and
    /// its notices are out: what it printed, after the page's content, and
    /// whether the page ends there, with a fatal error's message.
    pub callback: Option<&'a dyn Fn() -> (String, bool)>,
    /// Whether the page is the media grid, as [`removable_query_args`] asks.
    pub grid: bool,
}

/// [`admin_page`] with what `extras` adds.
pub fn admin_page_with(
    site: &dyn PageSite,
    page: &Page,
    browser: &Browser,
    extras: &Extras,
) -> Option<String> {
    let back = back(page.canonical, page.origin);
    let menu = page_menu(site, &page.screen, back)?;
    Some(page_with_menu(site, page, browser, extras, menu))
}

/// The menu that admitted this screen, kept so its hooks run only once.
pub(crate) struct PageMenu {
    look: Look,
    back: String,
    html: String,
}

/// The path and query of the page at `canonical` on `origin`, URL-encoded:
/// where the Customizer's links return to.
pub(crate) fn back(canonical: &str, origin: &str) -> String {
    let uri = canonical.strip_prefix(origin).unwrap_or_default();
    String::from_utf8_lossy(&urlencode(&stripslashes(uri.as_bytes()))).into_owned()
}

/// The Menus and Widgets screens' link to the Customizer, opened at `focus`,
/// for a user who may customize.
pub(crate) fn live_preview(site: &dyn PageSite, request: &Request, focus: &str) -> String {
    if !site.can("customize") {
        return String::new();
    }
    let back = back(request.canonical, request.origin);
    let url = BarSite::admin_url(site, "customize.php");
    let url = esc_url(format!("{url}?autofocus%5B{focus}&return={back}").as_bytes());
    format!(
        " <a class=\"page-title-action hide-if-no-customize\" href=\"{}\">Manage with Live Preview</a>",
        String::from_utf8_lossy(&url)
    )
}

/// The active theme as the Appearance menu shows it.
pub(crate) fn look(site: &dyn PageSite) -> Look {
    let theme = site.active_theme();
    // A missing child of an embedded theme has its parent's `theme.json`.
    let theme_json = if theme.is_block_theme() {
        site.template() == theme.slug()
    } else {
        theme.has_theme_json()
    };
    if has_block_theme(site) {
        Look::Block
    } else {
        Look::Classic(theme_json)
    }
}

pub(crate) fn page_menu(site: &dyn PageSite, screen: &Screen, back: String) -> Option<PageMenu> {
    let look = look(site);
    let html = admin_menu(site, screen, look, &back)?;
    Some(PageMenu { look, back, html })
}

pub(crate) fn page_with_menu(
    site: &dyn PageSite,
    page: &Page,
    browser: &Browser,
    extras: &Extras,
    PageMenu {
        look,
        back,
        html: menu,
    }: PageMenu,
) -> String {
    let urls: &dyn Urls = site;
    let scheme = scheme(&site.admin_color().unwrap_or_default());
    let mut assets = Assets::new();
    assets.filter_tags();
    // Only a theme without a `theme.json` gets the classic layout styles.
    let theme_json = !matches!(look, Look::Classic(false));
    crate::editor::assets::editor_dependencies(&mut assets, site.active_theme(), theme_json);
    enqueue(
        &mut assets,
        site,
        page,
        (scheme, browser),
        (look, &back, extras.block_editor),
        extras.enqueued,
    );
    for (handle, data) in page.script_data {
        assets.set_script_data(handle, "data", Value::String(data.as_bytes().to_vec()));
    }
    // A screen that enqueued the media library itself did so first, and
    // `wp_enqueue_media()` ignores a later call.
    let enqueued = page
        .script_data
        .iter()
        .any(|(handle, _)| *handle == "media-views");
    let media = if enqueued {
        String::new()
    } else {
        site.extension_media(&mut assets, browser)
    };
    let asked = enqueued || !media.is_empty();
    for (handle, script) in page.script_after {
        let after = Value::Array(vec![(Key::Int(0), text(script))]);
        assets.set_script_data(handle, "after", after);
    }
    if let Some(more) = extras.assets {
        more(&mut assets);
    }
    // `_wp_add_entity_modules_to_editor_script()`, on `admin_footer`.
    if assets.is(true, "wp-editor", "enqueued") == Some(true) {
        assets.add_module_dependencies("wp-editor", &site.entity_modules());
    }
    site.show_assets(&|| assets.clone());
    let suffix = hook_suffix(page);
    let mut out = head(site, page);
    // The suffixed hooks come before the plain ones, where core prints.
    out.extend(do_action_printing(
        &format!("admin_print_styles-{suffix}"),
        &[],
        Vec::new(),
    ));
    let sources = assets.queued_sources();
    let sources = sources.iter().map(String::as_str);
    let hosts = hints::unique_hosts(sources, urls.site_url().as_bytes());
    out.extend(hints::resource_hints(&hosts, ("admin_print_styles", 1)));
    out.extend(assets.print_admin_styles(urls));
    match look {
        Look::Block => out.extend(site.font_faces(true)),
        Look::Classic(true) => out.extend(site.font_faces(false)),
        Look::Classic(false) => {}
    }
    out.extend(do_action_printing(
        &format!("admin_print_scripts-{suffix}"),
        &[],
        Vec::new(),
    ));
    // `wp_page_reload_on_back_button_js()`, on the editors' screens.
    if matches!(page.screen.pagenow, "post.php" | "post-new.php") {
        out.extend(RELOAD.as_bytes());
    }
    out.extend(assets.print_head_scripts(urls));
    site.show_assets(&|| assets.clone());
    out.extend(do_action_printing(
        &format!("admin_head-{suffix}"),
        &[],
        Vec::new(),
    ));
    // `wp_print_view_transitions_render_blocking_link()`, as the style it
    // follows has printed.
    out.extend(EXPECT_LINK.as_bytes());
    // The look's `admin_head` (ADR 0008), before core's.
    if site.site_icon(512).is_none() {
        out.extend(mark_icon(&|path| urls.admin_url(path)).into_bytes());
    }
    // The extensions' callbacks come before core's, which load after them.
    out.extend(do_action_printing("admin_head", &[], Vec::new()));
    let [base, focus, current] = scheme.icons;
    let icons = object(vec![(
        "icons",
        object(vec![
            ("base", text(base)),
            ("focus", text(focus)),
            ("current", text(current)),
        ]),
    )]);
    out.extend(format!("<script>var _wpColorScheme = {};</script>\n", json(&icons)).into_bytes());
    if !removable_query_args(extras.grid).is_empty() {
        let canonical = esc_url(page.canonical.as_bytes());
        out.extend(
            CANONICAL
                .replace("%canonical%", &String::from_utf8_lossy(&canonical))
                .into_bytes(),
        );
    }
    out.push(b'\t');
    out.extend(site_icon_tags(&|size| site.site_icon(size), false).into_bytes());
    let mut html = String::from_utf8_lossy(&out).into_owned();
    let prefetch = admin_prefetch(site, page, &assets);
    html.push_str(&body(
        site,
        (page, extras),
        (scheme.name, &String::from_utf8_lossy(&prefetch)),
        browser,
    ));
    html.push_str(&menu);
    html.push_str("<div id=\"wpcontent\">\n\n\t\t");
    // `wp_admin_bar_render()` hooks `in_admin_header` at 0.
    let bar = || admin_bar(site, browser, page.view).into_bytes();
    let header = do_action_printing("in_admin_header", &[], vec![Core::at(0, bar)]);
    html.push_str(&String::from_utf8_lossy(&header));
    html.push_str("\n<div id=\"wpbody\" role=\"main\">\n\n<div id=\"wpbody-content\">\n");
    let late = extras.late.map(|late| late());
    let (options, content) = late
        .as_ref()
        .map_or((page.screen_options, page.content), |(options, content)| {
            (options.as_str(), content.as_str())
        });
    html.push_str(&screen_meta(page, options));
    if let Some(back) = site.switch_back() {
        html.push_str(&back.notice(&site.names().1));
    }
    for hook in ["admin_notices", "all_admin_notices"] {
        html.push_str(&String::from_utf8_lossy(&do_action_printing(
            hook,
            &[],
            Vec::new(),
        )));
    }
    html.push_str(content);
    if let Some(callback) = extras.callback {
        let (printed, ends) = callback();
        html.push_str(&printed);
        if ends {
            return clean_links(&html);
        }
    }
    // `wp_enqueue_media()` of a page's callback or of `admin_footer`'s.
    let media = |assets: &mut Assets| match asked {
        true => media.clone(),
        false => site.extension_media(assets, browser),
    };
    html.push_str(&footer(site, (page, extras), (&mut assets, &media)));
    clean_links(&html)
}

/// The styles `wp_prefetch_admin_assets()` fetches ahead for the block
/// editor, the next stop from the Dashboard and the post lists.
pub(crate) const EDITOR_PREFETCH_STYLES: [&str; 6] = [
    "wp-edit-post",
    "wp-block-directory",
    "wp-format-library",
    "editor-buttons",
    "media-views",
    "imgareaselect",
];

/// `wp_prefetch_admin_assets()` on an admin screen: only from the Dashboard
/// and the post lists, for users who edit posts of the type, which prefetch
/// the block editor's styles for `post-new.php`.
fn admin_prefetch(site: &dyn PageSite, page: &Page, assets: &Assets) -> Vec<u8> {
    // The screen of an extension's page has its own base, neither `edit` nor
    // `dashboard`.
    if page.screen.plugin_page.is_some() {
        return Vec::new();
    }
    let (post_type, cap) = match (page.screen.pagenow, page.screen.typenow) {
        ("index.php", _) => ("post", "edit_posts".to_string()),
        ("edit.php", "" | "post") => ("post", "edit_posts".to_string()),
        ("edit.php", "page") => ("page", "edit_pages".to_string()),
        // An extension's type has its own capability, and only a block
        // editor has styles to fetch.
        ("edit.php", kind) => match site.own_editor(kind) {
            Some((cap, true)) => (kind, cap),
            _ => return Vec::new(),
        },
        _ => return Vec::new(),
    };
    if !site.can(&cap) {
        return Vec::new();
    }
    let next = format!(
        "{}?post_type={post_type}",
        BarSite::admin_url(site, "post-new.php")
    );
    assets.prefetch(site, (&[], &EDITOR_PREFETCH_STYLES), &next)
}

/// The scripts core has enqueued when the extensions' callbacks run.
fn enqueue_scripts(assets: &mut Assets, page: &Page, checked: bool) {
    assets.enqueue_script("common");
    assets.enqueue_script("admin-bar");
    for script in page.scripts {
        assets.enqueue_script(script);
    }
    for script in [
        "utils",
        "svg-painter",
        "wp-auth-check",
        "wp-commands",
        "wp-core-commands",
    ] {
        if checked || script != "wp-auth-check" {
            assets.enqueue_script(script);
        }
    }
}

/// `wp_common_block_scripts_and_styles()` of a block editor's screen, on
/// `admin_enqueue_scripts`.
pub(crate) fn block_assets(assets: &mut Assets, site: &dyn PageSite) {
    site.enqueue_block_types();
    if site.active_theme().support("wp-block-styles").is_some() {
        assets.enqueue_style("wp-block-library-theme");
    }
    if !site.active_theme().has_theme_json() {
        assets.enqueue_style("classic-theme-styles");
    }
    site.block_assets_phase(true);
    do_action("enqueue_block_assets", &[]);
    site.block_assets_phase(false);
}

/// `admin_enqueue_scripts`: what every screen enqueues, with this
/// request's data.
fn enqueue(
    assets: &mut Assets,
    site: &dyn PageSite,
    page: &Page,
    (scheme, browser): (&Scheme, &Browser),
    (look, back, block_editor): (Look, &str, bool),
    enqueued: Option<&dyn Fn(&mut Assets)>,
) {
    // `admin.php` enqueues the admin bar's, the screen its own, then
    // `admin-header.php` and its hooks the rest.
    assets.enqueue_style("admin-bar");
    for style in page.styles {
        assets.enqueue_style(style);
    }
    let checked = auth_checked(page);
    for style in ["colors", "wp-view-transitions-admin", "wp-auth-check"] {
        if checked || style != "wp-auth-check" {
            assets.enqueue_style(style);
        }
    }
    // What core has queued where the extensions' callbacks run.
    let queued = |assets: &Assets| {
        let mut assets = assets.clone();
        enqueue_scripts(&mut assets, page, checked);
        assets
    };
    site.show_assets(&|| queued(assets));
    // `edit-form-blocks.php` and the site editor's file fire it before
    // `admin-header.php` does `admin_enqueue_scripts`.
    if block_editor {
        do_action("enqueue_block_editor_assets", &[]);
        block_assets(assets, site);
    }
    assets.enqueue_style("wp-commands");
    // The extensions' callbacks run after those of `default-filters.php`
    // and before those of `admin-filters.php`, which load after them.
    site.show_assets(&|| queued(assets));
    do_action("admin_enqueue_scripts", &[&hook_suffix(page).to_string()]);
    if let Some(enqueued) = enqueued {
        enqueued(assets);
    }
    site.extension_assets(assets, true);
    assets.enqueue_style("wp-emoji-styles");
    enqueue_scripts(assets, page, checked);
    site.extension_assets(assets, false);
    let list = |entries: Vec<String>| {
        Value::Array(
            entries
                .into_iter()
                .enumerate()
                .map(|(i, entry)| (Key::Int(i as i64), Value::String(entry.into_bytes())))
                .collect(),
        )
    };
    let mut bar = vec![
        "@media print { #wpadminbar { display:none; } }".into(),
        bar_style(&|path| Urls::admin_url(site, path)),
    ];
    // The look's `admin_enqueue_scripts` (ADR 0008), on the block editors.
    if block_editor {
        bar.push(editor_icon_style(&|path| Urls::admin_url(site, path)));
    }
    if page.id == "dashboard" {
        bar.push(welcome_style(&|path| Urls::admin_url(site, path)));
    }
    assets.set_style_data("admin-bar", "after", list(bar));
    assets.set_style_data("wp-emoji-styles", "after", list(vec![EMOJI_STYLES.into()]));
    if scheme.stylesheet {
        let url = BarSite::admin_url(site, &format!("css/colors/{}/colors.min.css", scheme.name));
        assets.set_color_scheme(Some(url));
    }
    let secure_site = Urls::site_url(site).starts_with("https://");
    let user_id = site.user_id();
    let secure = if secure_site { "1" } else { "" };
    let settings = object(vec![
        ("url", text(&cookie_path(&Urls::site_url(site)))),
        ("uid", text(&user_id.to_string())),
        ("time", text("%time%")),
        ("secure", text(secure)),
    ]);
    assets.set_script_data(
        "utils",
        "data",
        text(&format!("var userSettings = {};", json(&settings))),
    );
    let heartbeat = object(vec![("nonce", text(&site.nonce("heartbeat-nonce")))]);
    assets.set_script_data(
        "heartbeat",
        "data",
        text(&format!("var heartbeatSettings = {};", json(&heartbeat))),
    );
    editors_data(assets, site, (look, back), (page.origin, browser));
}

/// The data of the block editor's packages and the command palette, which an
/// admin screen adds to their scripts.
pub(crate) fn editors_data(
    assets: &mut Assets,
    site: &dyn PageSite,
    (look, back): (Look, &str),
    (origin, browser): (&str, &Browser),
) {
    let list = |entries: Vec<String>| {
        let entries = entries.into_iter().map(|entry| text(&entry));
        Value::Array((0..).map(Key::Int).zip(entries).collect())
    };
    let user_id = site.user_id();
    // `wp_set_client_side_media_processing_flag()`, `admin_init`'s: in a
    // secure context, and under isolation for Chromium 137 and later.
    if crate::isolation::client_side_media(origin.starts_with("https://"), origin) {
        let mut flags = vec!["window.__clientSideMediaProcessing = true;".to_string()];
        if crate::isolation::supported(browser.user_agent) {
            flags.push("window.__documentIsolationPolicy = true;".into());
        }
        assets.set_script_data("wp-block-editor", "before", list(flags));
    }
    assets.set_script_data(
        "wp-data",
        "after",
        list(vec![format!(
            "( function() {{\n\tvar userId = {user_id};\n\tvar storageKey = \"WP_DATA_USER_\" + userId;\n\twp.data\n\t\t.use( wp.data.plugins.persistence, {{ storageKey: storageKey }} );\n}} )();"
        )]),
    );
    let preferences = site
        .preferences()
        .map(|stored| match maybe_unserialize(&stored) {
            Maybe::Value(value) => value,
            Maybe::Plain(plain) => Value::String(plain.to_vec()),
            Maybe::Invalid(_) => Value::Bool(false),
        })
        .unwrap_or(text(""));
    assets.set_script_data(
        "wp-preferences",
        "after",
        list(vec![format!(
            "( function() {{\n\t\t\t\tvar serverData = {};\n\t\t\t\tvar userId = \"{user_id}\";\n\t\t\t\tvar persistenceLayer = wp.preferencesPersistence.__unstableCreatePersistenceLayer( serverData, userId );\n\t\t\t\tvar preferencesStore = wp.preferences.store;\n\t\t\t\twp.data.dispatch( preferencesStore ).setPersistenceLayer( persistenceLayer );\n\t\t\t}} ) ();",
            json(&preferences)
        )]),
    );
    let admin_url = |path: &str| BarSite::admin_url(site, path);
    let menu_commands = commands(site, look, back, &admin_url)
        .into_iter()
        .enumerate()
        .map(|(i, (label, url, name))| {
            (
                Key::Int(i as i64),
                object(vec![
                    ("label", text(&label)),
                    ("url", text(&url)),
                    ("name", text(&name)),
                ]),
            )
        })
        .collect();
    let palette = object(vec![
        ("is_network_admin", Value::Bool(false)),
        ("menu_commands", Value::Array(menu_commands)),
    ]);
    assets.set_script_data(
        "wp-core-commands",
        "after",
        list(vec![format!(
            "wp.coreCommands.initializeCommandPalette( {} );",
            json(&palette)
        )]),
    );
}

/// The host of `origin` is `localhost` or under it, a secure context.
pub(crate) fn localhost(origin: &str) -> bool {
    let host = origin.rsplit("//").next().unwrap_or_default();
    let host = host.to_ascii_lowercase();
    // `strtok( $host, ':' )` skips the separators before its token.
    let host = host.split(':').find(|part| !part.is_empty());
    let host = host.unwrap_or_default();
    host == "localhost" || host.ends_with(".localhost")
}

/// `wp_get_chromium_major_version()`: the digits after the first `Chrome/`
/// that has any, as PHP casts them (saturating).
pub fn chromium_version(user_agent: &[u8]) -> Option<i64> {
    let mut starts = user_agent.windows(7).enumerate();
    starts.find_map(|(at, window)| {
        let digits = user_agent.get(at + 7..).filter(|_| window == b"Chrome/")?;
        let digits = digits.iter().take_while(|byte| byte.is_ascii_digit());
        let version = digits.clone().fold(0i64, |version, digit| {
            version
                .saturating_mul(10)
                .saturating_add(i64::from(digit - b'0'))
        });
        (digits.count() > 0).then_some(version)
    })
}

/// The emoji styles `wp_enqueue_emoji_styles()` adds inline.
pub(crate) const EMOJI_STYLES: &str = "\n\timg.wp-smiley, img.emoji {\n\t\tdisplay: inline !important;\n\t\tborder: none !important;\n\t\tbox-shadow: none !important;\n\t\theight: 1em !important;\n\t\twidth: 1em !important;\n\t\tmargin: 0 0.07em !important;\n\t\tvertical-align: -0.1em !important;\n\t\tbackground: none !important;\n\t\tpadding: 0 !important;\n\t}";

/// From the doctype to the head's first script, as `_wp_admin_html_begin()`
/// and `admin-header.php` print them.
fn head(site: &dyn PageSite, page: &Page) -> Vec<u8> {
    let blogname = site.blogname();
    let title = if blogname == page.title {
        format!("{} &#8212; HyScribe", page.title)
    } else {
        format!("{} &lsaquo; {blogname} &#8212; HyScribe", page.title)
    };
    // `admin_url( 'admin-ajax.php', 'relative' )`.
    let ajaxurl = cookie_path(&BarSite::admin_url(site, "admin-ajax.php"));
    let ajaxurl = ajaxurl.strip_suffix('/').unwrap_or(&ajaxurl);
    let globals = object(vec![
        ("ajaxurl", text(ajaxurl)),
        ("pagenow", text(page.id)),
        ("typenow", text(page.screen.typenow)),
        ("adminpage", text(&admin_page_class(hook_suffix(page)))),
        ("thousandsSeparator", text(",")),
        ("decimalPoint", text(".")),
        ("isRtl", Value::Int(0)),
    ]);
    format!(
        "<!DOCTYPE html>\n<html class=\"wp-toolbar\"\n\tlang=\"en-US\">\n<head>\n<meta http-equiv=\"Content-Type\" content=\"text/html; charset=UTF-8\" />\n\t<title>{}</title>\n{}{}",
        esc_html(title.as_bytes()),
        inline_script(ADD_LOAD_EVENT),
        inline_script(&format!("Object.assign( window, {} );", json(&globals))),
    )
    .into_bytes()
}

/// `$hook_suffix`: an extension's page's hook, else the screen's file.
/// Whether `wp_auth_check_load()` loads the login check: not on `update.php`.
fn auth_checked(page: &Page) -> bool {
    page.id != "update"
}

fn hook_suffix<'a>(page: &Page<'a>) -> &'a str {
    match page.screen.plugin_page {
        Some(_) => page.id,
        None => page.screen.pagenow,
    }
}

/// `$hook_suffix` as a class: what is not a letter, digit, `_` or `-`
/// becomes `-`.
fn admin_page_class(hook_suffix: &str) -> String {
    let mut class = String::new();
    let mut run = false;
    for c in hook_suffix.chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            class.push(c);
            run = false;
        } else if !run {
            class.push('-');
            run = true;
        }
    }
    class
}

/// The `branch-` and `version-` classes: `(float)` of a version, and its
/// leading digits and dots, with dashes for dots.
fn version_classes(version: &str) -> (String, String) {
    let numeric = |dots: usize| {
        let mut seen = 0;
        version
            .chars()
            .take_while(|&c| {
                seen += usize::from(c == '.');
                c.is_ascii_digit() || (c == '.' && seen <= dots)
            })
            .collect::<String>()
    };
    let branch = numeric(1).parse::<f64>().unwrap_or_default().to_string();
    (
        branch.replace('.', "-"),
        numeric(usize::MAX).replace('.', "-"),
    )
}

/// From `</head>` to the menu.
fn body(
    site: &dyn PageSite,
    (page, extras): (&Page, &Extras),
    (color, prefetch): (&str, &str),
    browser: &Browser,
) -> String {
    let (branch, version) = version_classes(VERSION.trim());
    let cookie = site.settings_cookie();
    let setting = |name| user_setting(site, cookie.as_deref(), name);
    // The filter's classes come first: the screen's own, then what the
    // extensions' `admin_body_class` callbacks make of them.
    let filtered = apply_filters("admin_body_class", extras.body_class.to_string(), &[]);
    let mut classes = format!("{filtered} {}", admin_page_class(hook_suffix(page)));
    classes = classes.trim_start().to_string();
    // `WP_Site_Health::admin_body_class()` comes first, as a filter's class.
    if page.id == "site-health" {
        classes.insert_str(0, "site-health ");
    }
    if setting("mfold").as_deref() == Some("f") {
        classes.push_str(" folded");
    }
    if setting("unfold").is_none_or(|unfold| is_empty_string(unfold.as_bytes())) {
        classes.push_str(" auto-fold");
    }
    classes.push_str(" admin-bar");
    if !page.screen.typenow.is_empty() {
        classes.push_str(&format!(" post-type-{}", page.screen.typenow));
    }
    if !page.screen.taxonomy.is_empty() {
        classes.push_str(&format!(" taxonomy-{}", page.screen.taxonomy));
    }
    let template = site.template();
    let mobile = if browser.is_mobile() { " mobile" } else { "" };
    classes.push_str(&format!(
        " branch-{branch} version-{version} admin-color-{color} locale-en-us{mobile} no-customize-support svg{}{} wp-theme-{}",
        if extras.block_editor { " block-editor-page wp-embed-responsive" } else { "" },
        if meta_box_reordering(site) { "" } else { " meta-box-reordering-disabled" },
        String::from_utf8_lossy(&sanitize_html_class(template.as_bytes(), b""))
    ));
    let stylesheet = site.stylesheet();
    if stylesheet != template {
        classes.push_str(&format!(
            " wp-child-theme-{}",
            String::from_utf8_lossy(&sanitize_html_class(stylesheet.as_bytes(), b""))
        ));
    }
    let mut out = format!(
        "<meta name=\"viewport\" content=\"width=device-width,initial-scale=1.0\">{prefetch}{}</head>\n<body class=\"wp-admin wp-core-ui no-js {}\">\n{}",
        page.admin_head,
        esc_attr(classes.as_bytes()),
        inline_script(
            "document.body.className = document.body.className.replace( 'no-js', 'js' );"
        ),
    );
    if site.can("customize") {
        let host = |url: String| {
            parse_url(url.as_bytes())
                .and_then(|parts| parts.host)
                .map(|host| host.to_ascii_lowercase())
        };
        let request = if host(BarSite::admin_url(site, "")) == host(BarSite::home_url(site)) {
            "request = true;"
        } else {
            "request = (function(){ var xhr = new XMLHttpRequest(); return ('withCredentials' in xhr); })();"
        };
        out.push_str(&CUSTOMIZE.replace("request = true;", request));
    }
    out.push_str("\n<div id=\"wpwrap\">\n\n");
    out
}

/// `WP_Screen::render_screen_meta()`, with the screen's own options.
fn screen_meta(page: &Page, screen_options: &str) -> String {
    let mut out = format!(
        "\t\t<div id=\"screen-meta\" class=\"metabox-prefs\">\n\n\t\t\t<div id=\"contextual-help-wrap\" class=\"{}\" tabindex=\"-1\" aria-label=\"Contextual Help Tab\">\n\t\t\t\t<div id=\"contextual-help-back\"></div>\n\t\t\t\t<div id=\"contextual-help-columns\">\n\t\t\t\t\t<div class=\"contextual-help-tabs\">\n\t\t\t\t\t\t<ul>\n\t\t\t\t\t\t",
        if page.sidebar.is_empty() {
            "hidden no-sidebar"
        } else {
            "hidden"
        }
    );
    let mut class = " class=\"active\"";
    for tab in page.help {
        let link = esc_attr(format!("tab-link-{}", tab.id).as_bytes());
        let panel = format!("tab-panel-{}", tab.id);
        out.push_str(&format!(
            "\n\t\t\t\t\t\t\t<li id=\"{link}\"{class}>\n\t\t\t\t\t\t\t\t<a href=\"{}\" aria-controls=\"{}\">\n\t\t\t\t\t\t\t\t\t{}\t\t\t\t\t\t\t\t</a>\n\t\t\t\t\t\t\t</li>\n\t\t\t\t\t\t\t",
            String::from_utf8_lossy(&esc_url(format!("#{panel}").as_bytes())),
            esc_attr(panel.as_bytes()),
            esc_html(tab.title.as_bytes())
        ));
        class = "";
    }
    out.push_str("\t\t\t\t\t\t</ul>\n\t\t\t\t\t</div>\n\n\t\t\t\t\t");
    if !page.sidebar.is_empty() {
        out.push_str(&format!(
            "\t\t\t\t\t<div class=\"contextual-help-sidebar\">\n\t\t\t\t\t\t{}\t\t\t\t\t</div>\n\t\t\t\t\t",
            page.sidebar
        ));
    }
    out.push_str("\n\t\t\t\t\t<div class=\"contextual-help-tabs-wrap\">\n\t\t\t\t\t\t");
    let mut classes = "help-tab-content active";
    for tab in page.help {
        out.push_str(&format!(
            "\n\t\t\t\t\t\t\t<div id=\"{}\" class=\"{classes}\">\n\t\t\t\t\t\t\t\t{}\t\t\t\t\t\t\t</div>\n\t\t\t\t\t\t\t",
            esc_attr(format!("tab-panel-{}", tab.id).as_bytes()),
            tab.content
        ));
        classes = "help-tab-content";
    }
    out.push_str("\t\t\t\t\t</div>\n\t\t\t\t</div>\n\t\t\t</div>\n\t\t");
    out.push_str(screen_options);
    out.push_str("\t\t</div>\n\t\t");
    if page.help.is_empty() && screen_options.is_empty() {
        return out;
    }
    out.push_str("\t\t<div id=\"screen-meta-links\">\n\t\t");
    if !screen_options.is_empty() {
        out.push_str("\t\t\t<div id=\"screen-options-link-wrap\" class=\"hide-if-no-js screen-meta-toggle\">\n\t\t\t<button type=\"button\" id=\"show-settings-link\" class=\"button button-compact show-settings\" aria-controls=\"screen-options-wrap\" aria-expanded=\"false\">Screen Options</button>\n\t\t\t</div>\n\t\t\t");
    }
    if !page.help.is_empty() {
        out.push_str("\t\t\t<div id=\"contextual-help-link-wrap\" class=\"hide-if-no-js screen-meta-toggle\">\n\t\t\t<button type=\"button\" id=\"contextual-help-link\" class=\"button button-compact show-settings\" aria-controls=\"contextual-help-wrap\" aria-expanded=\"false\">Help</button>\n\t\t\t</div>\n\t\t");
    }
    out.push_str("\t\t</div>\n\t\t");
    out
}

/// From the end of the screen's markup to `</html>`; `update_footer` names
/// HyScribe's version (ADR 0008).
fn footer(
    site: &dyn PageSite,
    (page, extras): (&Page, &Extras),
    (assets, media): (&mut Assets, &dyn Fn(&mut Assets) -> String),
) -> String {
    let urls: &dyn Urls = site;
    let thanks = format!(
        "<span id=\"footer-thankyou\">Thank you for creating with HyScribe. HyScribe is developed and supported by <a href=\"https://hyscaler.com\">HyScaler</a>. Need help porting your site or plugins? <a href=\"{}\">Contact us</a>.</span>",
        porting_mailto(&BarSite::home_url(site), env!("CARGO_PKG_VERSION"))
    );
    let mut out = format!(
        "\n<div class=\"clear\"></div></div><!-- wpbody-content -->\n<div class=\"clear\"></div></div><!-- wpbody -->\n<div class=\"clear\"></div></div><!-- wpcontent -->\n\n<div id=\"wpfooter\" role=\"contentinfo\">\n\t\t<p id=\"footer-left\" class=\"alignleft\">\n\t\t{}\t</p>\n\t<p id=\"footer-upgrade\" class=\"alignright\">\n\t\t{}\t</p>\n\t<div class=\"clear\"></div>\n</div>\n",
        apply_filters("admin_footer_text", thanks, &[]),
        apply_filters(
            "update_footer",
            format!("HyScribe {}", env!("CARGO_PKG_VERSION")),
            &[]
        )
    );
    // The extensions' `admin_footer` callbacks come before core's.
    let footer = do_action_printing("admin_footer", &[&Vec::<u8>::new()], Vec::new());
    out.push_str(&String::from_utf8_lossy(&footer));
    out.push_str(page.admin_footer);
    out.push_str(&media(assets));
    let login = site.login_url();
    let same_domain = login.starts_with(page.origin);
    let src = String::from_utf8_lossy(&add_query_arg(
        &[(b"interim-login", Some(b"1")), (b"wp_lang", Some(b"en_US"))],
        login.as_bytes(),
    ))
    .into_owned();
    let mut check = AUTH_CHECK.to_string();
    if !same_domain {
        check = check
            .replace("class=\"hidden\"", "class=\"hidden fallback\"")
            .replace(FORM, "\t\t<div class=\"wp-auth-fallback\">");
    }
    let check = check
        .replace(
            "%login_src%",
            &String::from_utf8_lossy(&esc_url(src.as_bytes())),
        )
        .replace(
            "%login%",
            &String::from_utf8_lossy(&esc_url(login.as_bytes())),
        );
    // `admin_print_footer_scripts-{$hook_suffix}` comes before the plain
    // hook's callbacks, the auth check among them; `admin_footer-{$hook_suffix}`
    // after them.
    let suffix = hook_suffix(page);
    out.push_str(&String::from_utf8_lossy(&do_action_printing(
        &format!("admin_print_footer_scripts-{suffix}"),
        &[],
        Vec::new(),
    )));
    if auth_checked(page) {
        out.push_str(&check);
        out.push('\t');
    }
    let siteurl = urls.site_url();
    // What the extensions enqueued since the head printed.
    site.extension_assets(assets, true);
    site.extension_assets(assets, false);
    for script in page.late_scripts {
        assets.enqueue_script(script);
    }
    let imports = assets.module_dependencies();
    let (more_own, more_queue) = site.extension_modules();
    let own: Vec<PageModule> = extras.own_modules.iter().cloned().chain(more_own).collect();
    let mut queue = extras.modules.to_vec();
    for id in more_queue {
        if !queue.contains(&id) {
            queue.push(id);
        }
    }
    let (mut tail, a11y) = admin_script_modules(&siteurl, &imports, &queue, &own);
    for style in page.late_styles {
        assets.enqueue_style(style);
    }
    tail.extend(assets.print_admin_styles(urls));
    tail.extend(assets.print_footer_scripts(urls));
    site.show_assets(&|| assets.clone());
    // The emoji detection script comes before `print_a11y_script_module_html()`
    // at priority 20, and the editors' own footer scripts after it.
    if extras.footer.is_none() {
        tail.extend(emoji_detection_script(&siteurl));
    }
    if a11y {
        tail.extend(A11Y_REGIONS.as_bytes());
    }
    tail.extend(extras.footer.unwrap_or("").as_bytes());
    tail.extend(page.footer_scripts.as_bytes());
    tail.extend(do_action_printing(
        &format!("admin_footer-{suffix}"),
        &[],
        Vec::new(),
    ));
    out.push_str(&String::from_utf8_lossy(&tail));
    out.push_str("\n<div class=\"clear\"></div></div><!-- wpwrap -->\n");
    out.push_str(&inline_script(
        "if ( typeof wpOnload === 'function' ) {\n\twpOnload();\n}",
    ));
    out.push_str("</body>\n</html>\n");
    out
}

/// `get_user_setting( $name )`: from the settings cookie when sent, else
/// the stored `user-settings`; none when the cleaned cookie has no `=`.
pub(crate) fn user_setting(
    site: &dyn PageSite,
    cookie: Option<&str>,
    name: &str,
) -> Option<String> {
    let stored = match cookie {
        Some(cookie) => {
            let kept: String = cookie
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '=' | '&' | '_' | '-'))
                .collect();
            kept.find('=')
                .filter(|at| *at > 0)
                .map(|_| kept.into_bytes())
        }
        None => site.user_option("user-settings"),
    }?;
    let settings = hyscribe_phpser::parse_str(&stored);
    let setting = settings.get_str(name).and_then(Value::as_bytes)?;
    Some(String::from_utf8_lossy(setting).into_owned())
}

/// `WP_List_Table::get_table_classes()`'s class of the view, which the posts
/// list's setting names for every list table.
pub(crate) fn table_view(site: &dyn PageSite) -> String {
    let mode = user_setting(site, site.settings_cookie().as_deref(), "posts_list_mode");
    let mode = mode.unwrap_or_else(|| "list".into());
    esc_attr(format!("table-view-{mode}").as_bytes())
}

#[cfg(test)]
mod tests;
