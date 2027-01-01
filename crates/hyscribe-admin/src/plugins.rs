// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Plugins screen, `plugins.php`, with the extensions HyScribe has
//! installed, each listed as the plugin it stands in for, on a site whose
//! files never change from the browser (`DISALLOW_FILE_MODS`, so no
//! delete, update or auto-update links). Before activation each row says
//! what the extension asks for: HyScribe's own part of the screen (MVP 11.3).

use hyscribe_kses::{esc_attr, esc_html, esc_url, sanitize_key};
use hyscribe_phpser::{
    Key, Maybe, Value, add_query_arg, maybe_unserialize, md5, remove_query_arg, urlencode,
};
use hyscribe_render::date::{self, Zone};
use hyscribe_render::formatting::sanitize_title;
use hyscribe_render::kses::wp_kses_plugin_data;

use crate::appearance::{UPDATE_ROWS, updates_settings};
use crate::list_table::{
    Column, Order, View, bulk_actions, column_headers, fill, pagination, row_actions,
    screen_options, views, wp_referer_field,
};
use crate::menu::{Screen, link};
use crate::page::{HelpTab, Page, Request, admin_page, json, query_strings, wp_admin_notice};
use crate::posts::{Answer, PostsSite, hidden_columns, per_page};
use crate::text;
use crate::tools::NOTICES;

const PAGE: &str = include_str!("plugins/page.html");

const OVERVIEW: &str = "<p>Plugins extend and expand the functionality of HyScribe. Once a plugin is installed, you may activate it or deactivate it here.</p><p>The search for installed plugins will search for terms in their name, description, or author. <span id=\"live-search-desc\" class=\"hide-if-no-js\">The search results will be updated as you type.</span></p><p>If you would like to see more plugins to choose from, click on the &#8220;Add Plugin&#8221; button and you will be able to browse or search for additional plugins from the <a href=\"https://wordpress.org/plugins/\">Plugin Directory</a>. Plugins in the Plugin Directory are designed and developed by third parties, and are compatible with the license HyScribe uses. Oh, and they are free!</p>";

/// The Dependencies help, for those who may install plugins.
const DEPENDENCIES: &str = "<p>Plugin Dependencies aims to make the process of installing and activating add-ons (dependents) and the plugins they rely on (dependencies) consistent and easy.</p><p>If a required plugin is deleted, a notice will be displayed on the Plugin administration screen informing the user that there is some missing dependencies to install and/or activate. Additionally, each plugin whose dependencies are not met will have an error notice on their plugin row.</p><p>If a dependent plugin is missing some dependencies, its activation button will be disabled until the required dependencies are activated.</p>";

const SIDEBAR: &str = "<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/manage-plugins/\">Documentation on Managing Plugins</a></p><p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>";

/// Where the Troubleshooting help names the plugins folder: relative to the
/// HyScribe folder, in place of PHP's `WP_PLUGIN_DIR`.
const PLUGIN_DIR: &str = "hyscribe/plugins/";

/// The empty list's message: PHP's, then where extensions come from, as
/// the screen has no Add Plugin button (they are installed on the server).
pub const NONE_INSTALLED: &str = "No plugins are currently available. Extensions are installed on the server with <code>hyscribe plugin install</code>; see <a href=\"https://github.com/hyscaler/HyScribe/blob/main/docs/operators/service.md\">HyScribe&#8217;s commands</a>.";

/// `WEEK_IN_SECONDS`, how long a plugin stays recently active.
const WEEK: i64 = 604_800;

/// The arguments `plugins.php` takes out of the request URI before it
/// shows it.
const TEMPORARY: [&[u8]; 13] = [
    b"error",
    b"deleted",
    b"activate",
    b"activate-multi",
    b"deactivate",
    b"deactivate-multi",
    b"enabled-auto-update",
    b"disabled-auto-update",
    b"enabled-auto-update-multi",
    b"disabled-auto-update-multi",
    b"_error_nonce",
    b"reason",
    b"_reason_nonce",
];

/// Where an extension's package came from, as its row tells it (ADR 0024):
/// nothing for one the registry signed or one installed before signing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Origin {
    /// Nothing to tell.
    #[default]
    Unremarked,
    /// Signed by a key in `EXTENSION_TRUSTED_KEYS`.
    Trusted,
    /// Installed with `--unsigned`.
    Unsigned,
}

/// What the registry says of an installed extension, in an update row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Update {
    /// The kept index offers this version.
    Offer(String),
    /// The installed version is revoked, for this reason.
    Revoked(String),
}

/// An installed extension, as the screen lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plugin {
    /// The extension's id, which the commands name.
    pub id: String,
    /// The SHA-256 of its manifest, which an approval is given for.
    pub sha256: String,
    /// The plugin file it stands in for, as `active_plugins` names it.
    pub file: String,
    /// `Plugin Name`.
    pub name: String,
    /// `Description`.
    pub description: String,
    /// `Version`.
    pub version: String,
    /// `Author`.
    pub author: String,
    /// `Author URI`.
    pub author_uri: String,
    /// `Plugin URI`.
    pub plugin_uri: String,
    /// What it asks for: each grant's label and names.
    pub grants: Vec<(&'static str, Vec<String>)>,
    /// The security sensitive hooks it asks for.
    pub sensitive: Vec<String>,
    /// Its limits, when it asks for more than the defaults: a call's and a
    /// request's milliseconds, and an instance's MiB.
    pub limits: Option<(u64, u64, u64)>,
    /// Whether it runs with the permissions decided for it (ADR 0032).
    pub approved: bool,
    /// Whether any were decided: activating a theme with none approves what
    /// it asks for.
    pub decided: bool,
    /// How many of its permissions are not decided yet.
    pub pending: usize,
    /// How many of its permissions are refused.
    pub refused: usize,
    /// Whether HyScribe stopped running it after its faults.
    pub disabled: bool,
    /// Its faults in the requests of those who may not manage plugins.
    pub visitor_faults: Option<VisitorFaults>,
    /// Its last failed upgrade to this version.
    pub failed_upgrade: Option<FailedUpgrade>,
    /// Where its package came from.
    pub origin: Origin,
    /// What the registry says of it.
    pub update: Option<Update>,
}

/// The faults of an extension in the requests of those who may not manage
/// plugins, which stop it for the request and never disable it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisitorFaults {
    /// How many.
    pub count: u64,
    /// When the last came, a Unix time.
    pub at: i64,
    /// Its kind: `trap`, `timeout` or `memory`.
    pub kind: &'static str,
    /// The hook or route it came in.
    pub hook: String,
}

/// The last of an extension's failed attempts to upgrade to its version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailedUpgrade {
    /// How many failed in a row.
    pub times: u64,
    /// When the last did, a Unix time.
    pub at: i64,
    /// When the next is due, a Unix time.
    pub due: i64,
    /// Why, in the extension's own words where it gave any.
    pub reason: String,
}

/// What the active plugins no installed extension stands in for are listed
/// after.
const UNPORTED: &str = "HyScribe does not run these active plugins, as no installed extension stands in for them. They stay active for WordPress:";

/// What the screen says when the kept index cannot offer updates.
const STALE: &str = "The update information from the plugin registry is out of date, so no updates are shown. The service fetches it again when <code>EXTENSION_UPDATE_CHECK</code> is on, as <code>hyscribe plugin update --check</code> does.";

/// The notice of an activation that ended in a fatal error. The frame PHP
/// adds to show the error is taken out again by the notice's kses, so it
/// never shows, nor does its `error_scrape` action run.
const FATAL: &str =
    "Plugin could not be activated because it triggered a <strong>fatal error</strong>.";

/// The notice of a deletion refused because every plugin asked for is active.
const NOT_WHILE_ACTIVE: &str = "You cannot delete a plugin while it is active on the main site.";

/// The notices of a deletion that was done, for one plugin and for more.
const DELETED: &str = "The selected plugin has been deleted.";
const DELETED_MANY: &str = "The selected plugins have been deleted.";

/// What a view of the screen asks for: the status shown and the notice
/// an action sent back, with its classes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Args {
    /// The `plugin_status` view, sanitized as `sanitize_key()`.
    pub status: String,
    notice: Option<(&'static str, &'static str)>,
    /// The plugin an activation error names, and the reason its redirect
    /// gave with the nonce that vouches for it.
    failure: Option<Failure>,
}

/// What an activation error's redirect says of the plugin and why it failed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Failure {
    plugin: String,
    reason: String,
    nonce: String,
}

impl Args {
    /// These arguments with the reason of an activation error kept only when
    /// `verify` (`wp_verify_nonce()`) vouches for it.
    #[must_use]
    pub fn vouched(mut self, verify: impl Fn(&[u8], &str) -> bool) -> Args {
        self.failure = self.failure.filter(|failure| {
            let action = reason_action(&failure.plugin, &failure.reason);
            verify(failure.nonce.as_bytes(), &action)
        });
        self
    }
}

/// The nonce action that vouches for `reason` as the reason `file` could
/// not be activated, so that no link a visitor is handed can put words in
/// the notice.
pub fn reason_action(file: &str, reason: &str) -> String {
    format!("plugin-activation-reason_{file}_{reason}")
}

impl Args {
    /// `$_GET` of `query`; `None` for an argument the port does not take:
    /// a search, a sort, a later page, another action's notice.
    pub fn parse(query: &str) -> Option<Args> {
        let (mut status, mut activate, mut deactivate) = ("all".to_string(), false, false);
        let (mut error, mut main, mut deleted) = (false, false, None);
        let mut failure = Failure::default();
        for (name, value) in query_strings(query)? {
            match (name.as_str(), value.as_str()) {
                ("plugin_status", given) => status = sanitize_key(given.as_bytes()),
                ("paged", "" | "1") | ("s", "") | ("_error_nonce", _) => {}
                ("plugin", given) => failure.plugin = given.into(),
                ("reason", given) => failure.reason = given.into(),
                ("_reason_nonce", given) => failure.nonce = given.into(),
                ("activate", _) => activate = true,
                ("deactivate", _) => deactivate = true,
                ("error", given) if given != "resuming" => error = true,
                ("main", _) => main = true,
                ("deleted", given) => deleted = Some(given.parse::<i64>().unwrap_or_default()),
                _ => return None,
            }
        }
        // `plugins.php` shows the first notice asked for, in this order.
        let done = |message| (message, "is-dismissible updated");
        let notice = if error && main {
            Some((NOT_WHILE_ACTIVE, "error"))
        } else if error {
            Some((FATAL, "error"))
        } else if let Some(count) = deleted {
            Some(done(if count == 1 { DELETED } else { DELETED_MANY }))
        } else if activate {
            Some(done("Plugin activated."))
        } else {
            deactivate.then_some(done("Plugin deactivated."))
        };
        let failure = (error && !main && !failure.reason.is_empty()).then_some(failure);
        Some(Args {
            status,
            notice,
            failure,
        })
    }
}

/// `validate_file()`: a path that climbs out of its folder or names a drive.
pub fn invalid_path(file: &str) -> bool {
    let file = file.replace('\\', "/");
    let climbs = file.matches("../").count();
    climbs > 1
        || file == "../"
        || (climbs == 1 && !file.ends_with("../"))
        || file.as_bytes().get(1) == Some(&b':')
}

/// An array option as PHP walks it: empty where the option is missing,
/// `None` where it is stored as anything but an array.
pub fn option_array(stored: Option<&[u8]>) -> Option<Vec<(Key, Value)>> {
    let Some(stored) = stored else {
        return Some(Vec::new());
    };
    match maybe_unserialize(stored) {
        Maybe::Value(Value::Array(listed)) => Some(listed),
        _ => None,
    }
}

/// The plugin files `active_plugins` names, each once; `None` where PHP
/// would write the option back.
pub(crate) fn active_plugins(stored: Option<Vec<u8>>) -> Option<Vec<String>> {
    let listed = option_array(stored.as_deref())?;
    let mut files: Vec<String> = Vec::new();
    for (_, plugin) in &listed {
        let Value::String(bytes) = plugin else {
            return None;
        };
        if bytes.is_empty() {
            return None;
        }
        let file = text(bytes);
        if !files.contains(&file) {
            files.push(file);
        }
    }
    Some(files)
}

/// The plugin files `is_plugin_active()` finds in `active_plugins`, an
/// `in_array( $plugin, (array) get_option( 'active_plugins', array() ), true )`:
/// the strings of the option cast to an array. It writes nothing back, so
/// an entry that is empty or not a string only matches no file.
pub(crate) fn plugins_listed_active(stored: Option<Vec<u8>>) -> Vec<String> {
    let Some(stored) = stored else {
        return Vec::new();
    };
    let listed = match maybe_unserialize(&stored) {
        Maybe::Value(Value::Array(listed)) => listed,
        Maybe::Value(value) => vec![(Key::Int(0), value)],
        Maybe::Plain(plain) => vec![(Key::Int(0), Value::String(plain.to_vec()))],
        // `maybe_unserialize()` answers false, `array( false )`.
        Maybe::Invalid(_) => Vec::new(),
    };
    let strings = listed.into_iter().filter_map(|(_, plugin)| match plugin {
        Value::String(bytes) => Some(text(&bytes)),
        _ => None,
    });
    strings.collect()
}

/// The notices of the `active` plugins that are not `installed`, without
/// the write that deactivates one: `validate_active_plugins()`'s for an
/// invalid path, and HyScribe's own for those no extension stands in for.
/// Their files may well be there for PHP, so they stay active.
fn missing_plugins(active: &[String], installed: &[Plugin]) -> String {
    let missing = active
        .iter()
        .filter(|file| !installed.iter().any(|plugin| &&plugin.file == file));
    let (invalid, unported): (Vec<&String>, Vec<&String>) =
        missing.partition(|file| invalid_path(file));
    let mut notices = String::new();
    for file in invalid {
        let message = format!(
            "The plugin <code>{}</code> has been deactivated due to an error: Invalid plugin path.",
            esc_html(file.as_bytes())
        );
        notices.push_str(&wp_admin_notice(&message, "message", "error", true, ""));
    }
    if !unported.is_empty() {
        let files = unported
            .iter()
            .map(|file| format!("<code>{}</code>", esc_html(file.as_bytes())));
        let files = files.collect::<Vec<_>>().join(", ");
        let message = format!("{UNPORTED} {files}");
        notices.push_str(&wp_admin_notice(&message, "", "notice-warning", true, ""));
    }
    notices
}

/// `recently_activated` as `prepare_items()` keeps it at `now`: the plugins
/// deactivated within a week, by file; `None` when it is not an array.
pub fn recently_activated(stored: Option<&[u8]>, now: i64) -> Option<Vec<(Key, Value)>> {
    let recent = option_array(stored)?;
    let kept = recent
        .into_iter()
        .filter(|(_, time)| matches!(time, Value::Int(time) if time.saturating_add(WEEK) >= now));
    Some(kept.collect())
}

/// The views of the plugins list and the plugins each holds, in
/// `get_views()`'s order.
type Lists<'a> = [(&'static str, Vec<&'a Plugin>); 9];

/// `prepare_items()`'s views of `installed`, sorted by name: the `active`
/// plugins, the others, and those `recent`ly deactivated.
fn status_lists<'a>(
    installed: &'a [Plugin],
    active: &[String],
    recent: &[(Key, Value)],
) -> Lists<'a> {
    let is_active = |plugin: &&Plugin| active.contains(&plugin.file);
    let is_recent = |plugin: &&Plugin| {
        recent
            .iter()
            .any(|(file, _)| file.to_php_string() == plugin.file.as_bytes())
    };
    let mut sorted: Vec<&Plugin> = installed.iter().collect();
    sorted.sort_by_key(|plugin| plugin.name.to_lowercase());
    [
        ("all", sorted.clone()),
        ("search", Vec::new()),
        ("active", sorted.iter().copied().filter(is_active).collect()),
        (
            "inactive",
            sorted.iter().copied().filter(|p| !is_active(p)).collect(),
        ),
        (
            "recently_activated",
            sorted
                .iter()
                .copied()
                .filter(|p| !is_active(p) && is_recent(p))
                .collect(),
        ),
        ("upgrade", Vec::new()),
        ("mustuse", Vec::new()),
        ("dropins", Vec::new()),
        ("paused", Vec::new()),
    ]
}

/// `get_views()`: a link to each view with plugins, `status` current.
fn view_links(lists: &Lists<'_>, status: &str) -> Vec<View> {
    lists
        .iter()
        .filter(|(_, items)| !items.is_empty())
        .map(|(name, items)| {
            let label = match *name {
                "all" => "All",
                "active" => "Active",
                "inactive" => "Inactive",
                _ => "Recently Active",
            };
            View {
                class: (*name).to_string(),
                url: format!("plugins.php?plugin_status={name}"),
                label: format!("{label} <span class=\"count\">({})</span>", items.len()),
                current: *name == status,
            }
        })
        .collect()
}

/// The `plugins` entry of the updates script's settings: each view's
/// plugin files.
fn plugin_counts(lists: &Lists<'_>) -> String {
    let counts = lists
        .iter()
        .map(|(name, items)| {
            let files = items
                .iter()
                .map(|plugin| Value::String(plugin.file.clone().into_bytes()));
            let files = (0..).map(Key::Int).zip(files);
            format!("\"{name}\":{}", json(&Value::Array(files.collect())))
        })
        .collect::<Vec<_>>()
        .join(",");
    format!("\"plugins\":{{{counts}}},")
}

/// `get_columns()`.
fn plugin_columns() -> [Column; 3] {
    [
        Column {
            key: "cb".into(),
            label: String::new(),
            sort: None,
            primary: false,
        },
        Column {
            key: "name".into(),
            label: "Plugin".into(),
            sort: None,
            primary: true,
        },
        Column {
            key: "description".into(),
            label: "Description".into(),
            sort: None,
            primary: false,
        },
    ]
}

/// The plugins list in one view.
struct Listing<'a> {
    site: &'a dyn PostsSite,
    /// `$status`, the view listed.
    status: &'a str,
    items: &'a [&'a Plugin],
    active: &'a [String],
    hidden: &'a [&'a str],
    /// The request without its temporary arguments.
    canonical: &'a str,
}

impl Listing<'_> {
    /// Add Plugin beside the title, for those who may install plugins.
    fn add_link(&self) -> String {
        if !self.site.can("install_plugins") {
            return String::new();
        }
        let url = crate::admin_bar::BarSite::admin_url(self.site, "plugin-install.php");
        format!(
            "\t<a href=\"{}\" class=\"page-title-action\">Add Plugin</a>\n\t",
            text(&esc_url(url.as_bytes()))
        )
    }

    /// `display_rows_or_placeholder()` with `shown` columns; `none_installed`
    /// says so in the placeholder.
    fn rows(&self, none_installed: bool, shown: usize) -> String {
        if self.items.is_empty() {
            let message = if none_installed {
                NONE_INSTALLED
            } else {
                "No plugins found."
            };
            return format!(
                "<tr class=\"no-items\"><td class=\"colspanchange\" colspan=\"{shown}\">{message}</td></tr>"
            );
        }
        let mut ids = Vec::new();
        let row = |plugin: &&Plugin| {
            single_row(
                self.site,
                plugin,
                (self.status, self.active.contains(&plugin.file)),
                (self.hidden, shown),
                &mut ids,
            )
        };
        self.items.iter().map(row).collect()
    }

    /// The views, the search box and the list's form, coming back to `uri`.
    fn form(&self, lists: &Lists<'_>, none_installed: bool, uri: &str) -> String {
        let (status, empty) = (self.status, self.items.is_empty());
        let columns = plugin_columns();
        let headers = |counter, with_id| {
            column_headers(
                &columns,
                self.hidden,
                &Order::default(),
                self.canonical,
                counter,
                with_id,
            )
        };
        let shown = columns
            .iter()
            .filter(|c| !self.hidden.contains(&c.key.as_str()))
            .count();
        let total = u64::try_from(self.items.len()).unwrap_or_default();
        let mut actions = Vec::new();
        if status != "active" {
            actions.push(("activate-selected", "Activate"));
        }
        if status != "inactive" {
            actions.push(("deactivate-selected", "Deactivate"));
        }
        if self.site.can("delete_plugins") && status != "active" {
            actions.push(("delete-selected", "Delete"));
        }
        let extra = if status == "recently_activated" {
            "<div class=\"alignleft actions\"><input type=\"submit\" name=\"clear-recent-list\" id=\"clear-recent-list\" class=\"button\" value=\"Clear List\"  /></div>"
        } else {
            ""
        };
        let pages = |which| {
            pagination(
                which,
                "Plugins list navigation",
                total,
                1,
                1,
                self.canonical,
            )
        };
        let rows = self.rows(none_installed, shown);
        let search = if empty {
            String::new()
        } else {
            "\t\t<p class=\"search-box\">\n\t\t\t<label for=\"plugin-search-input\">Search installed plugins</label>\n\t\t\t<input type=\"search\" id=\"plugin-search-input\" class=\"wp-filter-search\" name=\"s\" value=\"\" />\n\t\t\t<input type=\"submit\" id=\"search-submit\" class=\"button hide-if-js\" value=\"Search installed plugins\"  />\t\t</p>\n\t\t".to_string()
        };
        let bottom = if empty {
            String::new()
        } else {
            format!(
                "\t\t\t<div class=\"tablenav bottom\">\n\n\t\t\t\t<div class=\"alignleft actions bulkactions\">\n\t\t\t{}\t\t</div>\n\t\t{}{}\n\t\t<br class=\"clear\" />\n\t</div>\n",
                bulk_actions("bottom", &actions),
                extra,
                pages("bottom")
            )
        };
        fill(
            PAGE,
            &[
                (
                    "views",
                    if none_installed {
                        String::new()
                    } else {
                        views("Filter plugins list", &view_links(lists, status))
                    },
                ),
                ("add", self.add_link()),
                ("search", search),
                ("status", status.to_string()),
                ("nonce", self.site.nonce("bulk-plugins")),
                ("referer", wp_referer_field(uri)),
                (
                    "hidden",
                    if empty {
                        " hidden".into()
                    } else {
                        String::new()
                    },
                ),
                ("bulk_top", bulk_actions("top", &actions)),
                ("extra_top", extra.to_string()),
                ("pages_top", pages("top")),
                ("head", headers(1, true)),
                ("rows", rows),
                ("foot", headers(2, false)),
                ("bottom", bottom),
            ],
        )
    }
}

/// `plugins.php` for `request`, listing `installed` as `args` ask; `stale`
/// when the kept registry index is out of date.
pub fn plugins(
    site: &dyn PostsSite,
    request: &Request,
    (installed, stale): (&[Plugin], bool),
    args: &Args,
) -> Option<Answer> {
    // Refused as PHP refuses, before anything is read.
    if !site.can("activate_plugins") {
        return Some(Answer::from_page(None));
    }
    let active = active_plugins(site.option("active_plugins"))?;
    let now = site.clock().1;
    let recent = recently_activated(site.option("recently_activated").as_deref(), now)?;
    let missing = missing_plugins(&active, installed);
    let lists = status_lists(installed, &active, &recent);
    let listed = |status: &str| lists.iter().find(|(name, _)| *name == status);
    let status = match listed(&args.status) {
        Some((name, items)) if !items.is_empty() || *name == "search" => *name,
        _ => "all",
    };
    let items = listed(status)
        .map(|(_, items)| items.as_slice())
        .unwrap_or_default();
    let uri = text(&remove_query_arg(&TEMPORARY, request.uri.as_bytes()));
    let canonical = text(&remove_query_arg(&TEMPORARY, request.canonical.as_bytes()));
    let hidden = hidden_columns(site, "plugins");
    let hidden: Vec<&str> = hidden.iter().map(String::as_str).collect();
    let listing = Listing {
        site,
        status,
        items,
        active: &active,
        hidden: &hidden,
        canonical: &canonical,
    };
    let notice = args.notice.map_or_else(String::new, |(notice, classes)| {
        // The reason the redirect gave, once `Args::vouched` kept it.
        let message = args.failure.as_ref().map_or_else(
            || notice.to_string(),
            |failure| {
                let reason = esc_html(failure.reason.as_bytes());
                format!("{notice} Reason: {reason}")
            },
        );
        wp_admin_notice(&message, "message", classes, true, "")
    });
    let stale = if stale {
        wp_admin_notice(STALE, "", "notice-warning", true, "")
    } else {
        String::new()
    };
    let content = missing
        + &notice
        + &stale
        + &listing.form(&lists, installed.is_empty(), &uri)
        + NOTICES
        + UPDATE_ROWS;
    let options = screen_options(
        &plugin_columns(),
        &hidden.iter().map(|h| (*h).to_string()).collect::<Vec<_>>(),
        "plugins_per_page",
        per_page(site, "plugins_per_page", 999),
        "",
        site.nonce("screen-options-nonce"),
    );
    let counts = plugin_counts(&lists);
    let page = plugins_page(site, request, &canonical, &content, &options, &counts);
    Some(Answer::from_page(page))
}

/// The admin page of the plugins list around `content`, the updates
/// script given each view's plugin `counts`.
fn plugins_page(
    site: &dyn PostsSite,
    request: &Request<'_>,
    canonical: &str,
    content: &str,
    screen_options: &str,
    counts: &str,
) -> Option<String> {
    let troubleshooting = format!(
        "<p>Most of the time, plugins play nicely with the core of HyScribe and with other plugins. Sometimes, though, a plugin&#8217;s code will get in the way of another plugin, causing compatibility issues. If your site starts doing strange things, this may be the problem. Try deactivating all your plugins and re-activating them in various combinations until you isolate which one(s) caused the issue.</p><p>If something goes wrong with a plugin and you cannot use HyScribe, delete or rename that file in the <code>{PLUGIN_DIR}</code> directory and it will be automatically deactivated.</p>"
    );
    let help = [
        HelpTab {
            id: "overview",
            title: "Overview",
            content: OVERVIEW,
        },
        HelpTab {
            id: "compatibility-problems",
            title: "Troubleshooting",
            content: &troubleshooting,
        },
        HelpTab {
            id: "plugins-dependencies",
            title: "Dependencies",
            content: DEPENDENCIES,
        },
    ];
    let help = match site.can("install_plugins") {
        true => &help[..],
        false => &help[..2],
    };
    let page = Page {
        screen: Screen {
            pagenow: "plugins.php",
            typenow: "",
            taxonomy: "",
            parent_file: Some("plugins.php"),
            submenu_file: None,
            plugin_page: None,
        },
        id: "plugins",
        title: "Plugins",
        help,
        sidebar: SIDEBAR,
        screen_options,
        styles: &["thickbox"],
        scripts: &["updates", "plugin-install", "thickbox"],
        late_scripts: &[],
        script_data: &[("updates", updates_settings(site, Some(counts)))],
        script_after: &[],
        late_styles: &[],
        admin_head: "",
        admin_footer: "",
        footer_scripts: "",
        content,
        canonical,
        origin: request.origin,
        view: None,
    };
    admin_page(site, &page, request.browser)
}

/// `wp_nonce_url( $url, $action )` of a relative `wp-admin` URL, as its
/// hs-admin link.
fn nonce_link(site: &dyn PostsSite, url: &str, action: &str) -> String {
    let nonce = site.nonce(action);
    let url = add_query_arg(
        &[(b"_wpnonce", Some(nonce.as_bytes()))],
        url.replace("&amp;", "&").as_bytes(),
    );
    link(&esc_html(&url))
}

/// The link of the row's Delete, which the bulk action's nonce vouches for.
fn url_delete(status: &str, file: &str) -> String {
    format!(
        "plugins.php?action=delete-selected&amp;checked[]={}&amp;plugin_status={status}&amp;paged=1&amp;s=",
        text(&urlencode(file.as_bytes()))
    )
}

/// `single_row()` of `plugin` in the list of `status`, active or not, of
/// `shown` columns, its row actions' ids kept unique across the rows in
/// `ids`; with its update row after it.
fn single_row(
    site: &dyn PostsSite,
    plugin: &Plugin,
    (status, active): (&str, bool),
    (hidden, shown): (&[&str], usize),
    ids: &mut Vec<String>,
) -> String {
    let name = text(&wp_kses_plugin_data(plugin.name.as_bytes(), false));
    let kept = |field: &str| text(&wp_kses_plugin_data(field.as_bytes(), true));
    let (description, version, author) = (
        kept(&plugin.description),
        kept(&plugin.version),
        kept(&plugin.author),
    );
    let author_uri = text(&esc_url(plugin.author_uri.as_bytes()));
    let plugin_uri = text(&esc_url(plugin.plugin_uri.as_bytes()));
    let slug = text(&sanitize_title(name.as_bytes()));
    let mut id = slug.clone();
    let mut suffix = 2;
    while ids.contains(&id) {
        id = format!("{slug}-{suffix}");
        suffix += 1;
    }
    ids.push(id.clone());
    let url = |action: &str| {
        format!(
            "plugins.php?action={action}&amp;plugin={}&amp;plugin_status={status}&amp;paged=1&amp;s=",
            text(&urlencode(plugin.file.as_bytes()))
        )
    };
    // `activate_plugin` and `deactivate_plugin` both map to `activate_plugins`,
    // which the screen asked for already.
    let (action, label, edit) = if active {
        ("deactivate", "Deactivate", "")
    } else {
        ("activate", "Activate", " class=\"edit\"")
    };
    let href = nonce_link(
        site,
        &url(action),
        &format!("{action}-plugin_{}", plugin.file),
    );
    let aria = esc_attr(format!("{label} {name}").as_bytes());
    let link = format!(
        "<a href=\"{href}\" id=\"{action}-{}\"{edit} aria-label=\"{aria}\">{label}</a>",
        esc_attr(id.as_bytes())
    );
    let data = plugin_data(plugin);
    let filter_args: [&dyn std::any::Any; 3] = [
        &plugin.file.clone().into_bytes(),
        &data,
        &status.as_bytes().to_vec(),
    ];
    let mut row_links = vec![(action, link)];
    if !active && site.can("delete_plugins") {
        let delete = nonce_link(site, &url_delete(status, &plugin.file), "bulk-plugins");
        let label = esc_attr(format!("Delete {name}").as_bytes());
        let delete = format!(
            "<a href=\"{delete}\" id=\"delete-{}\" class=\"delete\" aria-label=\"{label}\">Delete</a>",
            esc_attr(id.as_bytes())
        );
        row_links.push(("delete", delete));
    }
    let actions = keyed(&row_links);
    let actions =
        hyscribe_model::hooks::apply_filters("plugin_action_links", actions, &filter_args);
    let hook = format!("plugin_action_links_{}", plugin.file);
    let actions = listed(&hyscribe_model::hooks::apply_filters(
        &hook,
        actions,
        &filter_args,
    ));
    let actions: Vec<(&str, String)> = actions
        .iter()
        .map(|(k, v)| (k.as_str(), v.clone()))
        .collect();
    let class = if active { "active" } else { "inactive" };
    let update = if plugin.update.is_some() {
        " update"
    } else {
        ""
    };
    let checkbox = format!(
        "<label class=\"label-covers-full-cell\" for=\"checkbox_{0}\"><span class=\"screen-reader-text\">Select {name}</span></label><input type=\"checkbox\" name=\"checked[]\" value=\"{1}\" id=\"checkbox_{0}\" />",
        md5(plugin.file.as_bytes()),
        esc_attr(plugin.file.as_bytes())
    );
    let description = if description.is_empty() {
        "&nbsp;".to_string()
    } else {
        description
    };
    let mut meta = Vec::new();
    if !version.is_empty() {
        meta.push(format!("Version {version}"));
    }
    if !author.is_empty() {
        let author = if author_uri.is_empty() {
            author
        } else {
            format!("<a href=\"{author_uri}\">{author}</a>")
        };
        meta.push(format!("By {author}"));
    }
    if !plugin_uri.is_empty() {
        let label = esc_attr(format!("Visit plugin site for {name}").as_bytes());
        meta.push(format!(
            "<a href=\"{plugin_uri}\" aria-label=\"{label}\">Visit plugin site</a>"
        ));
    }
    let meta = listed(&hyscribe_model::hooks::apply_filters(
        "plugin_row_meta",
        keyed(
            &meta
                .iter()
                .map(|item| ("", item.clone()))
                .collect::<Vec<_>>(),
        ),
        &filter_args,
    ));
    let meta: Vec<String> = meta.into_iter().map(|(_, item)| item).collect();
    // HyScribe's own part never hides with the column.
    let own = grants(plugin, active);
    let (hidden_class, named, described) = match hidden.contains(&"description") {
        true => (" hidden", own, String::new()),
        false => ("", String::new(), own),
    };
    format!(
        "<tr class=\"{class}{update}\" data-slug=\"{}\" data-plugin=\"{}\"><td class='check-column'>{checkbox}</td><th scope='row' class='plugin-title column-primary' aria-label='{}'><strong>{name}</strong>{}{named}</th><td class='column-description desc{hidden_class}'>\n\t\t\t\t\t\t<div class='plugin-description'><p>{description}</p></div>\n\t\t\t\t\t\t<div class='{class} second plugin-version-author-uri'>{}</div>{described}</td></tr>",
        esc_attr(slug.as_bytes()),
        esc_attr(plugin.file.as_bytes()),
        esc_attr(name.as_bytes()),
        row_actions(&actions, true),
        meta.join(" | ")
    ) + &update_row(site, plugin, &name, active, shown)
}

/// `$plugin_data` as the row's filters are given it: the plugin's headers.
fn plugin_data(plugin: &Plugin) -> Value {
    let headers = [
        ("Name", &plugin.name),
        ("PluginURI", &plugin.plugin_uri),
        ("Version", &plugin.version),
        ("Description", &plugin.description),
        ("Author", &plugin.author),
        ("AuthorURI", &plugin.author_uri),
    ];
    let entries = headers.map(|(key, value)| {
        (
            Key::String(key.into()),
            Value::String(value.clone().into_bytes()),
        )
    });
    Value::Array(entries.to_vec())
}

/// Links as the filters take them: by key, or listed where a key is empty.
fn keyed(links: &[(&str, String)]) -> Value {
    let mut at = 0;
    let entries = links.iter().map(|(key, link)| {
        let key = match key.is_empty() {
            true => {
                at += 1;
                Key::Int(at - 1)
            }
            false => Key::String(key.as_bytes().to_vec()),
        };
        (key, Value::String(link.as_bytes().to_vec()))
    });
    Value::Array(entries.collect())
}

/// What a filter answered of `keyed` links: each key, empty for a listed
/// one, and its markup.
fn listed(links: &Value) -> Vec<(String, String)> {
    let entries = links.as_array().unwrap_or_default();
    let key = |key: &Key| match key {
        Key::String(key) => String::from_utf8_lossy(key).into_owned(),
        Key::Int(_) => String::new(),
    };
    entries
        .iter()
        .map(|(k, link)| {
            (
                key(k),
                String::from_utf8_lossy(&link.to_php_string()).into_owned(),
            )
        })
        .collect()
}

/// `wp_plugin_update_row()`'s markup for a user who may not update, the
/// details link opening the plugin's site in a new tab (ADR 0024), then
/// the command that updates it; for a revoked version, an error row.
fn update_row(
    site: &dyn PostsSite,
    plugin: &Plugin,
    name: &str,
    active: bool,
    shown: usize,
) -> String {
    let Some(update) = &plugin.update else {
        return String::new();
    };
    let id = esc_attr(plugin.id.as_bytes());
    let (notice, said, then) = match update {
        Update::Offer(version) => {
            let version = esc_attr(version.as_bytes());
            let label = esc_attr(format!("View {name} version {version} details").as_bytes());
            let details = format!(
                "There is a new version of {name} available. <a href=\"{}\" target=\"_blank\" rel=\"noopener noreferrer\" aria-label=\"{label}\">View version {version} details</a>",
                text(&esc_url(plugin.plugin_uri.as_bytes()))
            );
            // With the browser switch on, the update is made here, after the
            // password; else it is the command's.
            let (said, then) = if site.can("update_extensions") {
                let url = format!(
                    "update.php?action=upgrade-plugin&amp;plugin={}",
                    text(&urlencode(plugin.file.as_bytes()))
                );
                let nonce = format!("upgrade-plugin_{}", plugin.file);
                let url = nonce_link(site, &url, &nonce);
                let link = format!(
                    " or <a href=\"{url}\" class=\"update-link\" aria-label=\"Update {} now\">update now</a>.",
                    esc_attr(name.as_bytes())
                );
                (details + &link, String::new())
            } else {
                let then = format!(
                    " Install it on the server with <code>hyscribe plugin update {id}</code>."
                );
                (details + ".", then)
            };
            ("notice-warning", said, then)
        }
        Update::Revoked(reason) => {
            let said = format!(
                "The registry revoked version {} of {name}: <em>{}</em>.",
                esc_html(plugin.version.as_bytes()),
                esc_html(reason.as_bytes())
            );
            let then = format!(
                " It no longer runs: install a version that is not revoked with <code>hyscribe plugin update {id}</code>, or delete it with <code>hyscribe plugin delete {id}</code>."
            );
            ("notice-error", said, then)
        }
    };
    format!(
        "<tr class=\"plugin-update-tr{}\" id=\"{id}-update\" data-slug=\"{id}\" data-plugin=\"{}\"><td colspan=\"{shown}\" class=\"plugin-update colspanchange\"><div class=\"update-message notice inline {notice} notice-alt\"><p>{said}{then}</p></div></td></tr>",
        if active { " active" } else { "" },
        esc_attr(plugin.file.as_bytes())
    )
}

/// Where a package came from, when it is not the registry.
fn origin_line(origin: Origin) -> &'static str {
    match origin {
        Origin::Unremarked => "",
        Origin::Trusted => "<p>Signed by a key this site trusts.</p>",
        Origin::Unsigned => {
            "<p>Unsigned package, installed from a local file by the server&#8217;s operator.</p>"
        }
    }
}

/// HyScribe's own part of a row, where `after_plugin_row_meta` prints:
/// where an unsigned or operator-signed package came from, why HyScribe
/// stopped it, and where its permissions stand (ADR 0032), with the link
/// to its permissions screen.
pub fn grants(plugin: &Plugin, active: bool) -> String {
    let mut out = origin_line(plugin.origin).to_string();
    if plugin.disabled {
        out.push_str("<p><strong>HyScribe stopped running this plugin after repeated faults.</strong> Deactivate and activate it again to run it.</p>");
    }
    out.push_str(&failed_upgrade(plugin));
    out.push_str(&visitor_faults("plugin", plugin));
    let link = |label: &str| {
        let plugin = text(&urlencode(plugin.file.as_bytes()));
        format!("<a href=\"plugin-permissions.php?plugin={plugin}\">{label}</a>")
    };
    let warned = undecided("plugin", plugin, active, link);
    if !warned.is_empty() {
        out.push_str(&warned);
        return wrap(out);
    }
    wrap(out) + &decided("plugin", plugin, link)
}

/// What a listed plugin says of its upgrade that failed; nothing without one.
fn failed_upgrade(of: &Plugin) -> String {
    let Some(failed) = &of.failed_upgrade else {
        return String::new();
    };
    let times = match failed.times {
        1 => "once".to_string(),
        n => format!("{n} times"),
    };
    let time = |at| date::format_unix("Y-m-d H:i", at, Zone::Utc);
    format!(
        "<p><strong>Its upgrade to version {} failed {times}, the last at {} UTC.</strong> Reason: {}. A request after {} UTC tries it again.</p>",
        esc_html(of.version.as_bytes()),
        time(failed.at),
        esc_html(failed.reason.trim_end_matches('.').as_bytes()),
        time(failed.due)
    )
}

/// What a listed `word`, a plugin or theme, says of its faults in visitors'
/// requests; nothing without any.
fn visitor_faults(word: &str, of: &Plugin) -> String {
    let Some(faults) = &of.visitor_faults else {
        return String::new();
    };
    let requests = match faults.count {
        1 => "1 request".to_string(),
        n => format!("{n} requests"),
    };
    let at = date::format_unix("Y-m-d H:i", faults.at, Zone::Utc);
    let (kind, hook) = (faults.kind, esc_html(faults.hook.as_bytes()));
    format!(
        "<p>This {word} failed in {requests} from people who may not manage plugins, and did nothing more in each. It still runs. The last was at {at} UTC: {kind} in <code>{hook}</code>.</p>"
    )
}

/// The line of a listed `word`, a plugin or theme, whose permissions are all
/// decided: how many are refused, and the link to their screen.
fn decided(word: &str, of: &Plugin, link: impl Fn(&str) -> String) -> String {
    let refused = match of.refused {
        0 => String::new(),
        1 => "Runs with 1 permission refused. ".to_string(),
        n => format!("Runs with {n} permissions refused. "),
    };
    let link = link("Permissions");
    format!("<div class=\"hyscribe-grants {word}-permissions\"><p>{refused}{link}</p></div>")
}

/// What a listed `word`, a plugin or theme, says of its undecided
/// permissions, with `link` to its permissions screen under a label.
fn undecided(word: &str, of: &Plugin, active: bool, link: impl Fn(&str) -> String) -> String {
    let pending = match of.pending {
        1 => "1 permission is".to_string(),
        n => format!("{n} permissions are"),
    };
    match (active, of.approved, of.pending) {
        (true, false, _) => format!(
            "<p><strong>This {word} does not run until its permissions are decided.</strong> {}</p>",
            link("Decide its permissions")
        ),
        (_, _, 0) => String::new(),
        (true, true, _) => format!(
            "<p><strong>{pending} not decided yet, and withheld until decided.</strong> {}</p>",
            link("Decide its permissions")
        ),
        (false, _, _) => format!(
            "<p>{pending} not decided yet: activating it asks you to decide. {}</p>",
            link("Review its permissions")
        ),
    }
}

/// The notice of the active theme `name` (HTML): that its faults stopped it,
/// what it asks for while none of it was approved, with `again`, the link
/// that activates it again when the user may, or what is undecided since,
/// with `permissions`, its permissions screen when they may.
pub fn theme_grants(
    name: &str,
    package: &Plugin,
    again: Option<&str>,
    permissions: Option<&str>,
) -> String {
    let mut out = String::new();
    if package.disabled {
        out.push_str(&format!("<p><strong>HyScribe stopped running the theme {name} after repeated faults, and serves the site with Twenty Twenty-Five.</strong> Activate it again to run it.</p>"));
    }
    out.push_str(&visitor_faults("theme", package));
    if !package.approved && !package.decided {
        out.push_str(&format!("<p><strong>The theme {name} asks for more than was approved, and does not run until it is approved: the site is served with Twenty Twenty-Five.</strong> Activating it again approves it to:</p>"));
        out.push_str(&asked(package));
    }
    let mut settled = String::new();
    if package.decided {
        let warned = undecided("theme", package, true, linked(permissions));
        if warned.is_empty() {
            settled = decided("theme", package, linked(permissions));
        }
        out.push_str(&warned);
    }
    if let Some(url) = again.filter(|_| package.disabled || !package.decided) {
        out.push_str(&format!(
            "<p><a class=\"button\" href=\"{url}\">Activate {name} again</a></p>"
        ));
    }
    wrap(out) + &settled
}

/// A link to `url` under a label; nothing for a user who may not follow it.
fn linked(url: Option<&str>) -> impl Fn(&str) -> String {
    move |label| url.map_or_else(String::new, |url| format!("<a href=\"{url}\">{label}</a>"))
}

/// The notice of an installed theme `name` (HTML) that is not active and
/// has permissions to decide: where its package came from and what
/// activating it allows, as the Plugins screen says it of a plugin, or how
/// many of its permissions are undecided, with their screen's URL.
pub fn theme_pending(name: &str, package: &Plugin, permissions: &str) -> String {
    let mut out = origin_line(package.origin).to_string();
    if package.decided {
        out.push_str(&format!("<p><strong>The theme {name}:</strong></p>"));
        let link = linked(Some(permissions));
        out.push_str(&undecided("theme", package, false, link));
        return wrap(out);
    }
    out.push_str(&format!(
        "<p><strong>Activating the theme {name} allows it:</strong></p>"
    ));
    out.push_str(&asked(package));
    wrap(out)
}

/// What `plugin` asks for: its grants, security sensitive hooks and limits.
fn asked(plugin: &Plugin) -> String {
    let mut out = String::new();
    let items: Vec<String> = plugin
        .grants
        .iter()
        .map(|(label, names)| {
            let names: Vec<String> = names.iter().map(|name| esc_html(name.as_bytes())).collect();
            format!(
                "<li>{label}: <code>{}</code></li>",
                names.join("</code>, <code>")
            )
        })
        .collect();
    out.push_str(&if items.is_empty() {
        "<p>Nothing beyond its own code.</p>".to_string()
    } else {
        format!("<ul class=\"ul-disc\">{}</ul>", items.concat())
    });
    if !plugin.sensitive.is_empty() {
        let names: Vec<String> = plugin
            .sensitive
            .iter()
            .map(|name| esc_html(name.as_bytes()))
            .collect();
        out.push_str(&format!(
            "<p><strong>Security sensitive hooks:</strong> <code>{}</code>. They can change who is logged in, what they may do, or what is filtered.</p>",
            names.join("</code>, <code>")
        ));
    }
    if let Some((call, request, memory)) = plugin.limits {
        out.push_str(&format!(
            "<p>Limits: up to {call} ms a call, {request} ms a request and {memory} MiB of memory.</p>"
        ));
    }
    out
}

fn wrap(notice: String) -> String {
    if notice.is_empty() {
        notice
    } else {
        format!(
            "<div class=\"hyscribe-grants notice notice-warning notice-alt inline\">{notice}</div>"
        )
    }
}

#[cfg(test)]
pub(crate) mod tests;
