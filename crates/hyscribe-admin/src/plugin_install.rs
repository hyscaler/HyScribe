// SPDX-License-Identifier: AGPL-3.0-or-later

//! Add Plugins over the kept registry index and `update.php`'s install pages,
//! with `EXTENSION_BROWSER_INSTALL` (ADR 0024's 2026-12-09 amendment).

use hyscribe_kses::{esc_attr, esc_html, esc_url};
use hyscribe_phpser::{Key, Maybe, Value, add_query_arg, maybe_unserialize, urlencode};

use crate::admin_bar::BarSite;
use crate::list_table::{pagination, wp_nonce_field, wp_referer_field};
use crate::menu::Screen;
use crate::page::{HelpTab, Page, Request, admin_page, json, query_strings};
use crate::posts::{Answer, PostsSite};
use crate::text;
use crate::tools::NOTICES;

/// The registry's plugins one page lists, as PHP's tabs ask for.
const PER_PAGE: usize = 36;

const OVERVIEW: &str = "<p>Plugins hook into HyScribe to extend its functionality with custom features. HyScribe installs a plugin as a signed extension package, which runs only with what its activation approves.</p><p>You can find new plugins to install by searching or browsing the plugin registry right here in your own Plugins section. <span id=\"live-search-desc\" class=\"hide-if-no-js\">The search results will be updated as you type.</span></p>";

const ADDING: &str = "<p>If you know what you are looking for, Search is your best bet: it finds the plugins of the registry whose names contain the words you type. The Registry tab lists every plugin the registry offers for this version of HyScribe.</p><p>If you have a plugin package, click the Upload Plugin button above the plugins list and choose the package (.hyx) and its signature (.hyx.minisig). A package installs only when the plugin registry or a key this site trusts signed it.</p><p>Before a plugin installs, the screen shows what it asks for, and your password confirms the install. It runs once you activate it from the Plugins screen, which approves what it asks for.</p>";

const SIDEBAR: &str = "<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/plugins-add-new-screen/\">Documentation on Installing Plugins</a></p><p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>";

const VIEWS: &str = "<p>Plugins extend and expand the functionality of HyScribe. You may install plugins from the plugin registry right on this page, or upload a signed plugin package by clicking the button above.</p>";

/// Why the registry cannot be listed: its keys are not built in.
pub const NO_KEYS: &str = "Installing from the plugin registry is not available yet: this HyScribe has no registry keys to check it with. You can still upload a signed plugin package.";

/// The Add Plugins tab asked for, its search and its page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Args {
    /// `tab`.
    pub tab: String,
    /// `s`, as `install_search_form()` shows it.
    pub term: String,
    /// `type`: `term`, `author` or `tag`.
    pub by: Option<String>,
    /// `paged`.
    pub paged: Option<String>,
}

impl Args {
    /// The arguments of `query`; none with another argument.
    pub fn parse(query: &str) -> Option<Args> {
        let mut args = Args::default();
        for (key, value) in query_strings(query)? {
            match key.as_str() {
                "tab" => args.tab = value,
                "s" => args.term = value,
                "type" => args.by = Some(value),
                "paged" => args.paged = Some(value),
                _ => return None,
            }
        }
        Some(args)
    }
}

/// A plugin of the kept index, as a card shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    /// Its id, which is its name.
    pub id: String,
    /// The version the index offers for the SDK.
    pub version: String,
    /// The newest SDK this binary links that the index has it for.
    pub sdk: String,
    /// Installed: the plugin file it stands in for, and whether it is active.
    pub installed: Option<(String, bool)>,
}

/// `plugin-install.php` for `listing`, the kept index's plugins or why it
/// cannot be read; refused, as PHP refuses, without `install_plugins`.
pub fn plugin_install(
    site: &dyn PostsSite,
    request: &Request,
    args: &Args,
    listing: Result<&[Card], &str>,
) -> Option<Answer> {
    if !site.can("install_plugins") {
        return Some(Answer::from_page(None));
    }
    let tab = match args.tab.as_str() {
        "search" | "upload" => args.tab.as_str(),
        _ => "registry",
    };
    let upload_url = match tab {
        "upload" => BarSite::admin_url(site, "plugin-install.php"),
        _ => BarSite::admin_url(site, "plugin-install.php?tab=upload"),
    };
    let form = upload_form(site, request.uri);
    let stored = site.option("_site_transient_update_plugins");
    let counts = match (tab, listing) {
        ("upload", _) | (_, Err(_)) => None,
        _ => known_plugins(stored.as_deref()),
    };
    let body = match tab {
        "upload" => format!("{form}\t\t"),
        _ => {
            let listed = listed(site, request, args, tab, listing)?;
            format!(
                "\t<div class=\"upload-plugin-wrap\">\n\t\t{form}\t\t\t</div>\n\t{}{listed}\t",
                views(site, tab, &args.term, args.by.as_deref())
            )
        }
    };
    let content = format!(
        "<div class=\"wrap plugin-install-tab-{tab}\">\n<h1 class=\"wp-heading-inline\">\nAdd Plugins</h1>\n\n <a href=\"{}\" class=\"upload-view-toggle page-title-action\"><span class=\"upload\">Upload Plugin</span><span class=\"browse\">Browse Plugins</span></a>\n<hr class=\"wp-header-end\">\n\n{body}\n\t<span class=\"spinner\"></span>\n</div>\n\n{NOTICES}",
        text(&esc_url(upload_url.as_bytes())),
    );
    let help = [
        HelpTab {
            id: "overview",
            title: "Overview",
            content: OVERVIEW,
        },
        HelpTab {
            id: "adding-plugins",
            title: "Adding Plugins",
            content: ADDING,
        },
    ];
    let page = Page {
        screen: screen("plugin-install.php"),
        id: "plugin-install",
        title: "Add Plugins",
        help: &help,
        sidebar: SIDEBAR,
        screen_options: "",
        styles: &["thickbox"],
        scripts: &["plugin-install", "thickbox", "updates"],
        late_scripts: &[],
        script_data: &[(
            "updates",
            crate::appearance::updates_settings(site, counts.as_deref()),
        )],
        script_after: &[],
        late_styles: &[],
        admin_head: "",
        admin_footer: "",
        footer_scripts: "",
        content: &content,
        canonical: request.canonical,
        origin: request.origin,
        view: None,
    };
    Some(Answer::from_page(admin_page(site, &page, request.browser)))
}

/// The menu's place of Add Plugins and of `update.php`'s pages.
fn screen(pagenow: &str) -> Screen<'_> {
    Screen {
        pagenow,
        typenow: "",
        taxonomy: "",
        parent_file: Some("plugins.php"),
        submenu_file: Some("plugin-install.php"),
        plugin_page: None,
    }
}

/// The upload form: the package and its signature.
fn upload_form(site: &dyn PostsSite, uri: &str) -> String {
    let action = BarSite::admin_url(site, "update.php?action=upload-plugin");
    format!(
        "<div class=\"upload-plugin\">\n\t<p class=\"install-help\">If you have a plugin package (.hyx) and its signature (.hyx.minisig), you may install it by uploading both here. The package must be signed by the plugin registry or by a key this site trusts.</p>\n\t<form method=\"post\" enctype=\"multipart/form-data\" class=\"wp-upload-form\" action=\"{}\">\n\t\t{}\t\t<label class=\"screen-reader-text\" for=\"pluginzip\">Plugin package</label>\n\t\t<input type=\"file\" id=\"pluginzip\" name=\"pluginzip\" accept=\".hyx\" />\n\t\t<label class=\"screen-reader-text\" for=\"pluginsig\">Plugin package signature</label>\n\t\t<input type=\"file\" id=\"pluginsig\" name=\"pluginsig\" accept=\".minisig\" />\n\t\t<input type=\"submit\" name=\"install-plugin-submit\" id=\"install-plugin-submit\" class=\"button\" value=\"Install Now\"  />\t</form>\n</div>\n",
        text(&esc_url(action.as_bytes())),
        wp_nonce_field(site, "plugin-upload", "_wpnonce", uri),
    )
}

/// `views()` of the list: its tabs, then `install_search_form()`.
fn views(site: &dyn PostsSite, tab: &str, term: &str, by: Option<&str>) -> String {
    let mut links = Vec::new();
    let mut view = |class: &str, label: &str| {
        let url = BarSite::admin_url(site, &format!("plugin-install.php?tab={class}"));
        let current = match class == tab {
            true => " class=\"current\" aria-current=\"page\"",
            false => "",
        };
        links.push(format!(
            "\t<li class='plugin-install-{class}'><a href=\"{}\"{current}>{label}</a>",
            text(&esc_url(url.as_bytes()))
        ));
    };
    if tab == "search" {
        view("search", "Search Results");
    }
    view("registry", "Registry");
    let selected = |value: &str| match by.unwrap_or("term") == value {
        true => " selected='selected'",
        false => "",
    };
    format!(
        "<h2 class='screen-reader-text'>Filter plugins list</h2>{VIEWS}<div class=\"wp-filter\">\n\t<ul class=\"filter-links\">\n\t\t{}</li>\n\t</ul>\n\n\t\t\t<form class=\"search-form search-plugins\" method=\"get\">\n\t\t<input type=\"hidden\" name=\"tab\" value=\"search\" />\n\t\t<label for=\"search-plugins\">Search Plugins</label>\n\t\t<input type=\"search\" name=\"s\" id=\"search-plugins\" value=\"{}\" class=\"wp-filter-search\" />\n\t\t<label class=\"screen-reader-text\" for=\"typeselector\">\n\t\t\tSearch plugins by:\t\t</label>\n\t\t<select name=\"type\" id=\"typeselector\">\n\t\t\t<option value=\"term\"{}>Keyword</option>\n\t\t\t<option value=\"author\"{}>Author</option>\n\t\t\t<option value=\"tag\"{}>Tag</option>\n\t\t</select>\n\t\t<input type=\"submit\" id=\"search-submit\" class=\"button hide-if-js\" value=\"Search Plugins\"  />\t</form>\n\t</div>\n",
        links.join(" </li>\n"),
        esc_attr(&hyscribe_phpser::urldecode(term.as_bytes())),
        selected("term"),
        selected("author"),
        selected("tag"),
    )
}

/// `_wpUpdatesItemCounts`'s plugins, as `get_installed_plugins()` reads the
/// stored `update_plugins` transient; none when it lists none.
fn known_plugins(stored: Option<&[u8]>) -> Option<String> {
    let Maybe::Value(transient) = maybe_unserialize(stored?) else {
        return None;
    };
    let mut known: Vec<(&[u8], &Value, bool)> = Vec::new();
    for (list, upgrade) in [("no_update", false), ("response", true)] {
        let Some(Value::Array(plugins)) = property(&transient, list) else {
            continue;
        };
        for (_, plugin) in plugins {
            let Some(slug) = property(plugin, "slug").and_then(Value::as_bytes) else {
                continue;
            };
            match known.iter_mut().find(|(seen, ..)| *seen == slug) {
                Some(seen) => *seen = (slug, plugin, upgrade),
                None => known.push((slug, plugin, upgrade)),
            }
        }
    }
    if known.is_empty() {
        return None;
    }
    let files = |upgrade: bool| {
        let files = known.iter().filter(|(.., up)| !upgrade || *up);
        let files = files.filter_map(|(_, plugin, _)| property(plugin, "plugin").cloned());
        json(&Value::Array((0..).map(Key::Int).zip(files).collect()))
    };
    let upgrade = match known.iter().any(|(.., up)| *up) {
        true => format!(",\"upgrade\":{}", files(true)),
        false => String::new(),
    };
    Some(format!(
        "\"plugins\":{{\"all\":{},\"search\":[],\"active\":[],\"inactive\":[],\"recently_activated\":[],\"mustuse\":[],\"dropins\":[]{upgrade}}},",
        files(false)
    ))
}

/// `$object->$name`, if `value` is an object that has it.
fn property<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    let Value::Object { properties, .. } = value else {
        return None;
    };
    let found = properties
        .iter()
        .rev()
        .find(|(key, _)| key.to_php_string() == name.as_bytes());
    found.map(|(_, value)| value)
}

/// The list's form: the cards of `tab` on the page asked, or why there are
/// none; none for a page past the last.
fn listed(
    site: &dyn PostsSite,
    request: &Request,
    args: &Args,
    tab: &str,
    listing: Result<&[Card], &str>,
) -> Option<String> {
    let heading = "<h2 class='screen-reader-text'>Plugins list</h2>";
    let at = (request.origin, request.uri);
    let (_, shown) = display(site, at, (args, tab), listing, heading)?;
    Some(format!(
        "\t\t\t<form id=\"plugin-filter\" method=\"post\">\n\t\t{shown}\t</form>\n"
    ))
}

/// What the list's `display()` prints, from the referer field to the bottom
/// navigation, and the number of plugins found: those of `tab` on the page
/// asked, or why there are none; none for a page past the last.
fn display(
    site: &dyn PostsSite,
    (origin, uri): (&str, &str),
    (args, tab): (&Args, &str),
    listing: Result<&[Card], &str>,
    heading: &str,
) -> Option<(usize, String)> {
    let found: Vec<&Card> = match (listing, tab, args.by.as_deref()) {
        (Err(_), ..) => Vec::new(),
        // The index has no authors or tags.
        (Ok(_), "search", Some("author" | "tag")) => Vec::new(),
        (Ok(cards), "search", Some("term") | None) => {
            let term = args.term.to_lowercase();
            let named = |card: &&Card| card.id.to_lowercase().contains(&term);
            cards.iter().filter(named).collect()
        }
        (Ok(cards), ..) => cards.iter().collect(),
    };
    let total = found.len();
    let pages = total.div_ceil(PER_PAGE).max(1);
    let page = match &args.paged {
        None => 1,
        Some(paged) => paged
            .parse::<usize>()
            .ok()
            .filter(|p| (1..=pages).contains(p))?,
    };
    let shown = found.iter().skip((page - 1) * PER_PAGE).take(PER_PAGE);
    let rows = match (listing, total) {
        (Err(message), _) => format!(
            "<tr class=\"no-items\"><td class=\"colspanchange\" colspan=\"0\"><div class=\"notice inline error\"><p>{}</p><p class=\"hide-if-no-js\"><button class=\"button try-again\">Try Again</button></p></div>\t\t</td></tr>",
            esc_html(message.as_bytes())
        ),
        (_, 0) => "<tr class=\"no-items\"><td class=\"colspanchange\" colspan=\"0\">\t\t\t<div class=\"no-plugin-results\">No plugins found. Try a different search.</div>\n\t\t\t</td></tr>".into(),
        _ => shown.map(|card| self::card(site, card)).collect::<String>(),
    };
    let url = format!("{origin}{uri}");
    let (count, pages, page) = (total as u64, pages as u64, page as u64);
    let nav = |which| pagination(which, "Plugins list navigation", count, pages, page, &url);
    let html = format!(
        "{}\t\t\t<div class=\"tablenav top\">\n\t\t\t\t<div class=\"alignleft actions\">\n\t\t\t\t\t\t\t\t\t</div>\n\t\t\t\t{}\t\t\t\t<br class=\"clear\" />\n\t\t\t</div>\n\t\t<div class=\"wp-list-table widefat plugin-install\">\n\t\t{heading}\t<div id=\"the-list\">\n\t\t{rows}\t</div>\n</div>\n\t\t\t\t\t<div class=\"tablenav bottom\">\n\t\t\t\t{}\t\t\t\t<br class=\"clear\" />\n\t\t\t</div>\n\t\t\t",
        wp_referer_field(uri),
        nav("top"),
        nav("bottom"),
    );
    Some((total, html))
}

/// `wp_ajax_search_install_plugins()`, whose live search Add Plugins fires
/// as the user types: the list `display()` prints and the number found as
/// `wp_send_json_success()` sends them, or `wp_send_json_error()`'s refusal
/// for who may not install plugins, whose list is never read. `at` is the
/// origin and the request the list pages from; none for a page past the
/// last.
pub fn search_install_plugins(
    site: &dyn PostsSite,
    at: (&str, &str),
    args: &Args,
    cards: impl FnOnce() -> Result<Vec<Card>, String>,
) -> Option<Vec<u8>> {
    let object = |entries: Vec<(&str, Value)>| {
        let entries = entries
            .into_iter()
            .map(|(key, value)| (Key::String(key.into()), value));
        Value::Array(entries.collect())
    };
    let sent = match site.can("install_plugins") {
        false => {
            let message = "Sorry, you are not allowed to manage plugins for this site.";
            let data = object(vec![("errorMessage", Value::String(message.into()))]);
            object(vec![("success", Value::Bool(false)), ("data", data)])
        }
        true => {
            let listing = cards();
            let listing = listing.as_deref().map_err(String::as_str);
            let (count, items) = display(site, at, (args, "search"), listing, "")?;
            let data = object(vec![
                (
                    "count",
                    Value::Int(i64::try_from(count).unwrap_or(i64::MAX)),
                ),
                ("items", Value::String(items.into_bytes())),
            ]);
            object(vec![("success", Value::Bool(true)), ("data", data)])
        }
    };
    hyscribe_phpser::json_encode(&sent)
}

/// A plugin's card, without the ratings, dates and counts the index does
/// not hold, and without More Details.
fn card(site: &dyn PostsSite, card: &Card) -> String {
    let Card {
        id, version, sdk, ..
    } = card;
    let name = format!("{id} {version}");
    let attr = |text: &str| esc_attr(text.as_bytes());
    let button = match &card.installed {
        None => {
            let url = BarSite::admin_url(site, &format!(
                "update.php?action=install-plugin&plugin={}",
                text(&urlencode(id.as_bytes()))
            ));
            let nonce = site.nonce(&format!("install-plugin_{id}"));
            let url = add_query_arg(&[(b"_wpnonce", Some(nonce.as_bytes()))], url.as_bytes());
            format!(
                "<a class=\"button button-compact\" data-slug=\"{}\" href=\"{}\" aria-label=\"Install {} now\" data-name=\"{}\" role=\"button\">Install Now</a>",
                attr(id),
                text(&esc_url(&url)),
                attr(&name),
                attr(&name)
            )
        }
        Some((_, true)) => "<button type=\"button\" class=\"button button-compact button-disabled\" disabled=\"disabled\">Active</button>".into(),
        Some((file, false)) => {
            let nonce = site.nonce(&format!("activate-plugin_{file}"));
            let url = add_query_arg(
                &[
                    (b"_wpnonce", Some(nonce.as_bytes())),
                    (b"action", Some(b"activate")),
                    (b"plugin", Some(file.as_bytes())),
                ],
                BarSite::admin_url(site, "plugins.php").as_bytes(),
            );
            format!(
                "<a href=\"{}\" data-name=\"{}\" data-slug=\"{}\" data-plugin=\"{}\" class=\"button button-compact button-primary activate-now\" aria-label=\"Activate {}\" role=\"button\">Activate</a>",
                text(&esc_url(&url)),
                attr(&name),
                attr(id),
                attr(file),
                attr(&name)
            )
        }
    };
    let details = BarSite::admin_url(
        site,
        &format!(
            "plugin-install.php?tab=plugin-information&plugin={id}&TB_iframe=true&width=600&height=550"
        ),
    );
    // The index holds no icons, so a card shows HyScribe's mark, which the
    // admin serves.
    let icon = BarSite::admin_url(site, "images/hyscribe-mark.svg");
    format!(
        "\t\t<div class=\"plugin-card plugin-card-{}\">\n\t\t\t\t\t\t<div class=\"plugin-card-top\">\n\t\t\t\t<div class=\"name column-name\">\n\t\t\t\t\t<h3>\n\t\t\t\t\t\t<a href=\"{}\" class=\"thickbox open-plugin-details-modal\">\n\t\t\t\t\t\t{}\t\t\t\t\t\t<img src=\"{}\" class=\"plugin-icon\" alt=\"\" />\n\t\t\t\t\t\t</a>\n\t\t\t\t\t</h3>\n\t\t\t\t</div>\n\t\t\t\t<div class=\"action-links\">\n\t\t\t\t\t<ul class=\"plugin-action-buttons\"><li>{button}</li></ul>\t\t\t\t</div>\n\t\t\t\t<div class=\"desc column-description\">\n\t\t\t\t\t<p>Version {}, for HyScribe SDK {}.</p>\n\t\t\t\t\t<p class=\"authors\"></p>\n\t\t\t\t</div>\n\t\t\t</div>\n\t\t</div>\n\t\t\t",
        esc_attr(id.as_bytes()),
        text(&esc_url(details.as_bytes())),
        esc_html(id.as_bytes()),
        text(&esc_url(icon.as_bytes())),
        esc_html(version.as_bytes()),
        esc_html(sdk.as_bytes()),
    )
}

/// A package verified and kept aside, as the confirmation shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    /// `<id> <version>`.
    pub name: String,
    /// Where it came from and who signed it, as a sentence.
    pub signed: String,
    /// What it asks for, as lines.
    pub asks: Vec<String>,
    /// Its SHA-256, which the confirmation names.
    pub sha256: String,
}

/// An extension as `do_overwrite()` compares two: the name, the version and
/// the author, empty where its headers have none.
pub type Compared = [String; 3];

/// A package waiting to replace the installed extension.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replacing {
    /// The package, as its confirmation shows it.
    pub waiting: Waiting,
    /// The installed extension and the uploaded one.
    pub versions: (Compared, Compared),
}

/// Which `update.php` page: the upload's, of the file uploaded, or a
/// registry plugin's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Came<'a> {
    /// `upload-plugin`, with the name of the file sent.
    Upload(&'a str),
    /// `install-plugin`.
    Registry,
    /// `upgrade-plugin`.
    Update,
    /// `upload-theme`, with the name of the file sent.
    UploadTheme(&'a str),
    /// `upgrade-theme`.
    UpdateTheme,
}

impl Came<'_> {
    /// `theme` or `plugin`, as the page's strings and addresses name it.
    fn kind(self) -> &'static str {
        match self {
            Came::UploadTheme(_) | Came::UpdateTheme => "theme",
            _ => "plugin",
        }
    }
}

/// A registry update offered, as the page that asks for the password shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asking {
    /// The plugin's name.
    pub name: String,
    /// The version installed and the one the registry offers.
    pub versions: (String, String),
    /// The plugin file it stands in for.
    pub file: String,
}

/// What `update.php` says of the package: the confirmation of one waiting,
/// its install, or why it stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said<'a> {
    /// Verified and waiting for the password.
    Waiting(&'a Waiting),
    /// Installed as `<id>/<id>.php`.
    Installed(&'a str),
    /// Refused, with why.
    Stopped(&'a str),
    /// An update offered, waiting for the password.
    Asking(&'a Asking),
    /// Updated, with what the command says of it.
    Updated(&'a str),
    /// Verified, waiting for the password to replace what is installed.
    Replacing(&'a Replacing),
    /// The form that takes a theme's package.
    Choose,
}

/// An `update.php` page around what it says, as PHP's installer skin prints
/// its steps; `heading` names the package, or the file uploaded.
pub fn update(
    site: &dyn PostsSite,
    request: &Request,
    (came, heading): (Came, &str),
    said: &Said,
) -> Answer {
    let (title, h1) = match came {
        Came::Upload(file) => (
            "Upload Plugin",
            format!(
                "Installing plugin from uploaded file: {}",
                esc_html(file.as_bytes())
            ),
        ),
        Came::Registry if heading.is_empty() => {
            ("Plugin Installation", "Plugin Installation".into())
        }
        Came::Registry => (
            "Plugin Installation",
            format!("Installing Plugin: {}", esc_html(heading.as_bytes())),
        ),
        Came::Update if heading.is_empty() => ("Update Plugin", "Update Plugin".into()),
        Came::Update => (
            "Update Plugin",
            format!("Updating Plugin: {}", esc_html(heading.as_bytes())),
        ),
        Came::UploadTheme(file) => (
            "Upload Theme",
            format!(
                "Installing theme from uploaded file: {}",
                esc_html(file.as_bytes())
            ),
        ),
        Came::UpdateTheme if heading.is_empty() => ("Update Theme", "Update Theme".into()),
        Came::UpdateTheme => (
            "Update Theme",
            format!("Updating Theme: {}", esc_html(heading.as_bytes())),
        ),
    };
    let kind = came.kind();
    let (named, list) = match kind {
        "theme" => ("Theme", BarSite::admin_url(site, "themes.php")),
        _ => ("Plugin", BarSite::admin_url(site, "plugins.php")),
    };
    let list = text(&esc_url(list.as_bytes()));
    let back = BarSite::admin_url(site, "plugin-install.php");
    let back = format!(
        "<a href=\"{}\">Go to Plugin Installer</a>",
        text(&esc_url(back.as_bytes()))
    );
    let body = match said {
        Said::Waiting(waiting) => confirmation(site, waiting),
        Said::Installed(file) => {
            let nonce = site.nonce(&format!("activate-plugin_{file}"));
            format!(
                "<p>Unpacking the package&#8230;</p>\n<p>Installing the plugin&#8230;</p>\n<p>Plugin installed successfully.</p>\n<p><a class=\"button button-primary\" href=\"plugins.php?action=activate&amp;plugin={}&amp;_wpnonce={nonce}\" target=\"_parent\">Activate Plugin</a> {back}</p>\n",
                text(&urlencode(file.as_bytes())),
            )
        }
        Said::Stopped(why) if came == Came::Update || kind == "theme" => format!(
            "<p>{}</p>\n<p>{named} update failed.</p>\n<p><a href=\"{list}\">Go to {named}s page</a></p>\n",
            esc_html(why.as_bytes()),
        ),
        Said::Stopped(why) => format!(
            "<p>{}</p>\n<p>Plugin installation failed.</p>\n<p>{back}</p>\n",
            esc_html(why.as_bytes())
        ),
        Said::Asking(asking) => asking_form(site, asking),
        Said::Updated(lines) => {
            let lines: String = lines
                .lines()
                .map(|line| format!("<p>{}</p>\n", esc_html(line.as_bytes())))
                .collect();
            format!(
                "{lines}<p>{named} updated successfully.</p>\n<p><a href=\"{list}\" target=\"_parent\">Go to {named}s page</a></p>\n",
            )
        }
        Said::Replacing(replacing) => replacement(site, kind, replacing),
        Said::Choose => theme_form(site, request.uri),
    };
    let content = format!("<div class=\"wrap\"><h1>{h1}</h1>{body}</div>");
    let page = Page {
        screen: match kind {
            "theme" => Screen {
                parent_file: Some("themes.php"),
                submenu_file: Some("themes.php"),
                ..screen("update.php")
            },
            _ => screen("update.php"),
        },
        id: "update",
        title,
        help: &[],
        sidebar: "",
        screen_options: "",
        styles: &[],
        scripts: &[],
        late_scripts: &[],
        script_data: &[],
        script_after: &[],
        late_styles: &[],
        admin_head: "",
        admin_footer: "",
        footer_scripts: "",
        content: &content,
        canonical: request.canonical,
        origin: request.origin,
        view: None,
    };
    Answer::from_page(admin_page(site, &page, request.browser))
}

/// HyScribe's step before an update: what is offered and the form that
/// updates with the user's password.
fn asking_form(site: &dyn PostsSite, asking: &Asking) -> String {
    let nonce = site.nonce(&format!("upgrade-plugin_{}", asking.file));
    let action = BarSite::admin_url(
        site,
        &format!(
            "update.php?action=upgrade-plugin&plugin={}",
            text(&urlencode(asking.file.as_bytes()))
        ),
    );
    let cancel = BarSite::admin_url(site, "plugins.php");
    format!(
        "<p>{} {} is installed; {} is available from the plugin registry.</p>\n<p>The package is fetched and checked against the registry&#8217;s keys as an install checks it, and never replaces a newer version. A permission it asks for that is not approved stays withheld until it is decided on the plugin&#8217;s Permissions screen; an update that would stop the plugin for want of a new required one is refused here and stays on the command line.</p>\n<form method=\"post\" action=\"{}\">\n<input type=\"hidden\" id=\"_wpnonce\" name=\"_wpnonce\" value=\"{nonce}\" />\n{PASSWORD}<p><input type=\"submit\" name=\"upgrade-plugin-submit\" id=\"upgrade-plugin-submit\" class=\"button button-primary\" value=\"Update Now\" /> <a href=\"{}\" class=\"button\">Cancel</a></p>\n</form>\n",
        esc_html(asking.name.as_bytes()),
        esc_html(asking.versions.0.as_bytes()),
        esc_html(asking.versions.1.as_bytes()),
        text(&esc_url(action.as_bytes())),
        text(&esc_url(cancel.as_bytes())),
    )
}

/// The form that takes a theme's package and its signature.
fn theme_form(site: &dyn PostsSite, uri: &str) -> String {
    let action = BarSite::admin_url(site, "update.php?action=upload-theme");
    format!(
        "<p class=\"install-help\">If you have a newer package (.hyx) of an installed theme and its signature (.hyx.minisig), you may update the theme by uploading both here. The package must be signed by who signed the installed one: the plugin registry, or the same key this site trusts.</p>\n<form method=\"post\" enctype=\"multipart/form-data\" class=\"wp-upload-form\" action=\"{}\">\n{}<label class=\"screen-reader-text\" for=\"themezip\">Theme package</label>\n<input type=\"file\" id=\"themezip\" name=\"themezip\" accept=\".hyx\" />\n<label class=\"screen-reader-text\" for=\"themesig\">Theme package signature</label>\n<input type=\"file\" id=\"themesig\" name=\"themesig\" accept=\".minisig\" />\n<input type=\"submit\" name=\"install-theme-submit\" id=\"install-theme-submit\" class=\"button\" value=\"Upload\" />\n</form>\n",
        text(&esc_url(action.as_bytes())),
        wp_nonce_field(site, "theme-upload", "_wpnonce", uri),
    )
}

/// The skins' `do_overwrite()`: the installed extension beside the uploaded
/// one, then, for PHP's link, the form that replaces it with the password.
fn replacement(site: &dyn PostsSite, kind: &str, replacing: &Replacing) -> String {
    let (named, installed) = match kind {
        "theme" => ("Theme", "Installed"),
        _ => ("Plugin", "Current"),
    };
    let (old, new) = &replacing.versions;
    let labels = [&format!("{named} name"), "Version", "Author"];
    let shown = |value: &str| match value {
        "" => "-".to_string(),
        value => esc_html(value.as_bytes()),
    };
    let rows: String = labels
        .iter()
        .zip(old.iter().zip(new))
        .map(|(label, (old, new))| {
            let class = match *label != "Version" && old != new {
                true => " class=\"warning\"",
                false => "",
            };
            format!(
                "<tr><td class=\"name-label\">{label}</td><td>{}</td><td{class}>{}</td></tr>",
                shown(old),
                shown(new)
            )
        })
        .collect();
    let url = |action: String| text(&esc_url(BarSite::admin_url(site, &action).as_bytes()));
    let waiting = &replacing.waiting;
    format!(
        "<h2 class=\"update-from-upload-heading\">This {kind} is already installed.</h2><table class=\"update-from-upload-comparison\"><tbody><tr><th></th><th>{installed}</th><th>Uploaded</th></tr>{rows}</tbody></table><p class=\"update-from-upload-notice\">You are updating a {kind}. Be sure to <a href=\"https://developer.wordpress.org/advanced-administration/security/backup/\">back up your database and files</a> first.</p>\n<p>{} {}.</p>\n{}<form method=\"post\" action=\"{}\">\n<input type=\"hidden\" id=\"_wpnonce\" name=\"_wpnonce\" value=\"{}\" /><input type=\"hidden\" name=\"package\" value=\"{}\" />\n{PASSWORD}<p class=\"update-from-upload-actions\"><input type=\"submit\" name=\"overwrite-{kind}-submit\" id=\"overwrite-{kind}-submit\" class=\"button button-primary\" value=\"Replace {} with uploaded\" /> <a class=\"button\" href=\"{}\">Cancel and go back</a></p>\n</form>\n",
        esc_html(waiting.name.as_bytes()),
        esc_html(waiting.signed.as_bytes()),
        asked_for(waiting),
        url(format!("update.php?action=overwrite-{kind}")),
        site.nonce(&format!("overwrite-{kind}")),
        esc_attr(waiting.sha256.as_bytes()),
        installed.to_lowercase(),
        url(format!(
            "update.php?action=upload-{kind}-cancel-overwrite&_wpnonce={}",
            site.nonce(&format!("{kind}-upload-cancel-overwrite"))
        )),
    )
}

/// The field a confirmation takes the user's password in.
const PASSWORD: &str = "<p><label for=\"pass\">Confirm with your password</label><br />\n<input type=\"password\" name=\"pwd\" id=\"pass\" class=\"regular-text\" autocomplete=\"current-password\" spellcheck=\"false\" required=\"required\" /></p>\n";

/// What a waiting package asks for, never empty: at least its limits.
fn asked_for(waiting: &Waiting) -> String {
    let lines = waiting.asks.iter();
    let lines = lines.map(|line| format!("<li>{}</li>\n", esc_html(line.as_bytes())));
    format!(
        "<p>It asks for:</p>\n<ul class=\"ul-disc\">\n{}</ul>\n",
        lines.collect::<String>()
    )
}

/// HyScribe's step before the install: what the package is and asks for,
/// and the form that installs it with the user's password.
fn confirmation(site: &dyn PostsSite, waiting: &Waiting) -> String {
    let asks = asked_for(waiting);
    let action = BarSite::admin_url(site, "update.php?action=install-confirm");
    let cancel = BarSite::admin_url(site, "update.php?action=install-cancel");
    let nonce = site.nonce("install-cancel");
    let cancel = add_query_arg(&[(b"_wpnonce", Some(nonce.as_bytes()))], cancel.as_bytes());
    format!(
        "<p>{} {}.</p>\n{asks}<p>Activating it on the Plugins screen approves what it asks for; until then it does not run.</p>\n<form method=\"post\" action=\"{}\">\n<input type=\"hidden\" id=\"_wpnonce\" name=\"_wpnonce\" value=\"{}\" /><input type=\"hidden\" name=\"package\" value=\"{}\" />\n{PASSWORD}<p><input type=\"submit\" name=\"install-plugin-submit\" id=\"install-plugin-submit\" class=\"button button-primary\" value=\"Install Now\" /> <a href=\"{}\" class=\"button\">Cancel</a></p>\n</form>\n",
        esc_html(waiting.name.as_bytes()),
        esc_html(waiting.signed.as_bytes()),
        text(&esc_url(action.as_bytes())),
        site.nonce("install-confirm"),
        esc_attr(waiting.sha256.as_bytes()),
        text(&esc_url(&cancel)),
    )
}

#[cfg(test)]
pub(crate) mod tests;
