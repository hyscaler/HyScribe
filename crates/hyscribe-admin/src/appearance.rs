// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Themes and Plugins screens, `themes.php` and `plugins.php`, with the
//! themes and plugins a HyScribe installation has: the embedded block
//! themes, and no PHP plugin.

use hyscribe_kses::{esc_attr, esc_html, esc_url, esc_url_raw, parse_url};
use hyscribe_phpser::{
    Key, Maybe, Value, add_query_arg, maybe_unserialize, stripslashes, strnatcasecmp, urlencode,
};
use hyscribe_render::date::human_time_diff;
use hyscribe_render::theme;

use crate::admin_bar::BarSite;
use crate::list_table::fill;
use crate::menu::{Screen, link};
use crate::page::{HelpTab, Page, Request, admin_page, json, text};
use crate::plugins::Plugin;
use crate::posts::{Answer, PostsSite};
use crate::tools::NOTICES;

const THEMES: &str = include_str!("appearance/themes.html");
const SETTINGS: &str = include_str!("appearance/settings.json");
const THEME_JSON: &str = include_str!("appearance/theme.json");
const THEME_BLOCK: &str = include_str!("appearance/theme.html");
/// The update rows' templates `updates` prints on the Themes and Plugins screens.
pub(crate) const UPDATE_ROWS: &str = include_str!("appearance/update-rows.html");

const THEMES_OVERVIEW: &str = "<p>This screen is used for managing your installed themes. Aside from the default theme(s) included with your HyScribe installation, themes are designed and developed by third parties.</p><p>From this screen you can:</p><ul><li>Hover or tap to see Activate and Live Preview buttons.</li><li>Click Customize for the active theme or Live Preview for any other theme to see a live preview.</li><li>Click on a theme to open the Theme Details dialog and see the theme name, version, author, description, tags, and the Delete link.</li><li>Use the buttons at the top of the dialog, or <code>alt</code>/<code>option</code> plus the left or right arrow keys on your keyboard, to navigate between themes quickly.</li></ul><p>The active theme is displayed highlighted as the first theme.</p><p>The search for installed themes will search for terms in their name, description, author, or tag. <span id=\"live-search-desc\">The search results will be updated as you type.</span></p>";

const THEMES_CUSTOMIZE: &str = "<p>Tap or hover on any theme then click the Live Preview button to see a live preview of that theme and change theme options in a separate, full-screen view. You can also find a Live Preview button at the bottom of the theme details screen. Any installed theme can be previewed and customized in this way.</p><p>The theme being previewed is fully interactive &mdash; navigate to different pages to see how the theme handles posts, archives, and other page templates. The settings may differ depending on what theme features the theme being previewed supports. To accept the new settings and activate the theme all in one step, click the Activate &amp; Publish button above the menu.</p><p>When previewing on smaller monitors, you can use the collapse icon at the bottom of the left-hand pane. This will hide the pane, giving you more room to preview your site in the new theme. To bring the pane back, click on the collapse icon again.</p>";

const THEMES_SIDEBAR: &str = "<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/work-with-themes/\">Documentation on Using Themes</a></p><p><a href=\"https://wordpress.org/documentation/article/appearance-themes-screen/\">Documentation on Managing Themes</a></p><p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>";

/// `wp_get_auto_update_message()` at `now`, from the `cron` option.
pub fn auto_update_message(cron: &[u8], now: i64) -> String {
    // `wp_next_scheduled( 'wp_version_check' )`: the first event without
    // arguments, `md5( serialize( array() ) )`.
    let next = match maybe_unserialize(cron) {
        Maybe::Value(Value::Array(events)) => events.into_iter().find_map(|(time, hooks)| {
            hooks
                .get_str("wp_version_check")?
                .get_str("40cd750bba9870f18aada2478b24840a")?;
            Some(match time {
                Key::Int(time) => time,
                Key::String(time) => Value::String(time).to_int(),
            })
        }),
        _ => None,
    };
    match next {
        None => "Automatic update not scheduled. There may be a problem with WP-Cron.".into(),
        Some(next) if now > next => format!(
            "Automatic update overdue by {}. There may be a problem with WP-Cron.",
            human_time_diff(next, now)
        ),
        Some(next) => format!(
            "Automatic update scheduled in {}.",
            human_time_diff(next, now)
        ),
    }
}

/// A theme as the Themes screen lists it.
pub(crate) struct Listed<'a> {
    pub(crate) slug: String,
    pub(crate) name: String,
    pub(crate) version: String,
    description: String,
    author: String,
    pub(crate) author_and_uri: String,
    tags: String,
    /// The name of the theme this one is a child of.
    parent: Option<String>,
    /// Its screenshot file's extension.
    screenshot: Option<&'static str>,
    /// Whether it is a block theme: an embedded one.
    block: bool,
    /// Its package, for an installed theme.
    package: Option<&'a Plugin>,
}

impl<'a> Listed<'a> {
    fn of(slug: &'static str) -> Listed<'a> {
        let rest = theme::screen_entry(slug).unwrap_or_default();
        let field = |name: &str| {
            let text = rest.get_str(name).map(Value::to_php_string);
            String::from_utf8_lossy(&text.unwrap_or_default()).into_owned()
        };
        Listed {
            slug: slug.into(),
            name: field("name"),
            version: field("version"),
            description: field("description"),
            author: field("author"),
            author_and_uri: field("authorAndUri"),
            tags: field("tags"),
            parent: theme::parent_name(slug),
            // `WP_Theme::get_screenshot()` takes the first of these a theme has.
            screenshot: Some(
                installed::SCREENSHOTS
                    .into_iter()
                    .find(|extension| {
                        theme::theme_file(slug, &format!("screenshot.{extension}")).is_some()
                    })
                    .unwrap_or("png"),
            ),
            block: true,
            package: None,
        }
    }

    /// The installed `theme`, whose parent is named `parent`.
    fn installed(theme: &'a InstalledTheme, parent: Option<String>) -> Listed<'a> {
        let shown = installed::shown(&theme.slug, &theme.style);
        Listed {
            slug: theme.slug.clone(),
            name: shown.name,
            version: shown.version,
            description: shown.description,
            author: shown.author,
            author_and_uri: shown.author_and_uri,
            tags: shown.tags,
            parent,
            screenshot: theme.screenshot,
            block: false,
            package: Some(&theme.package),
        }
    }
}

/// The notice `themes.php`'s arguments ask for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Notice {
    /// None.
    #[default]
    None,
    /// `broken`: the active theme is broken.
    Broken,
    /// `activated`: a theme was activated.
    Activated,
    /// `activated` and `previewed`: a theme was activated from its preview.
    Previewed,
    /// `deleted`: a theme was deleted.
    Deleted,
    /// `delete-active-child`: the theme to delete is the active one or its parent.
    ActiveChild,
}

/// What each theme's entry on the Themes screen depends on.
struct Grid<'a> {
    site: &'a dyn PostsSite,
    stylesheet: &'a [u8],
    template: &'a [u8],
    /// Whether the active theme is installed.
    active: bool,
    /// Whether the user may edit theme options, and switch themes.
    options: bool,
    switch: bool,
    /// The screen's URL, encoded for the site editor's way back.
    back: &'a [u8],
    /// `auto_update_themes`.
    enabled: &'a [(Key, Value)],
    /// Whether the user may delete themes, which only an installed one is.
    delete: bool,
}

/// The argument of an activation that approves the package too, as the
/// screen shows it: its manifest's hash, so another one is not approved.
fn shown_package(package: &crate::plugins::Plugin) -> String {
    match package.decided {
        true => String::new(),
        false => format!("&package={}", package.sha256),
    }
}

/// `esc_url()` as a string.
fn escaped(url: &[u8]) -> String {
    String::from_utf8_lossy(&esc_url(url)).into_owned()
}

/// An address rejected by esc_url() leaves no action in the grid or its JSON.
fn customize_link(url: &[u8]) -> Option<Vec<u8>> {
    let url = esc_url(url);
    (!url.is_empty()).then_some(url)
}

impl Grid<'_> {
    /// The theme's `_wpThemeSettings` entry and its block in the grid.
    fn theme(&self, theme: &Listed) -> (String, String) {
        let site = self.site;
        let (stylesheet, template) = (self.stylesheet, self.template);
        let slug = theme.slug.as_str();
        let is_active = self.active && slug.as_bytes() == stylesheet;
        let screenshot = theme.screenshot.map(|extension| {
            format!(
                "{}/wp-content/themes/{slug}/screenshot.{extension}",
                crate::assets::Urls::site_url(site)
            )
        });
        // The Customizer answers 501 for a theme that is not active, so a
        // classic one has no Live Preview.
        let customize = if self.options && (theme.block || is_active) {
            let back = (&b"return"[..], Some(self.back));
            let (file, args) = if theme.block {
                let preview = (!is_active).then_some(slug.as_bytes());
                (
                    "site-editor.php",
                    [(&b"wp_theme_preview"[..], preview), back],
                )
            } else {
                let theme = Some(slug.as_bytes());
                ("customize.php", [(&b"theme"[..], theme), back])
            };
            let url = BarSite::admin_url(site, file);
            customize_link(&add_query_arg(&args, url.as_bytes()))
        } else {
            None
        };
        let activate = self.switch.then(|| {
            // `wp_nonce_url()` escapes with `esc_html()`.
            let url = BarSite::admin_url(
                site,
                &format!(
                    "themes.php?action=activate&stylesheet={slug}&_wpnonce={}{}",
                    site.nonce(&format!("switch-theme_{slug}")),
                    theme.package.map(shown_package).unwrap_or_default()
                ),
            );
            esc_html(url.as_bytes()).into_bytes()
        });
        let buttons = buttons(theme, is_active, customize.as_deref(), activate.as_deref());
        let auto_update = self
            .enabled
            .iter()
            .any(|(_, value)| value.as_bytes() == Some(slug.as_bytes()));
        let string =
            |value: Option<Vec<u8>>| value.map_or("null".into(), |v| json(&Value::String(v)));
        let text = |value: &str| json(&Value::String(value.as_bytes().to_vec()));
        let entry = fill(
            THEME_JSON,
            &[
                ("id", text(slug)),
                ("name", text(&theme.name)),
                (
                    "screenshot",
                    screenshot.as_ref().map_or("false".into(), |url| text(url)),
                ),
                ("description", text(&theme.description)),
                ("author", text(&theme.author)),
                ("author_and_uri", text(&theme.author_and_uri)),
                ("tags", text(&theme.tags)),
                ("version", text(&theme.version)),
                (
                    "parent",
                    theme.parent.as_deref().map_or("false".into(), text),
                ),
                ("activate", string(activate)),
                ("customize", string(customize)),
                // The parent of the active theme cannot be deleted.
                (
                    "delete",
                    if self.active && stylesheet != template && slug.as_bytes() == template {
                        String::new()
                    } else if self.delete && theme.package.is_some() {
                        // `wp_nonce_url()` escapes with `esc_html()`.
                        let url = BarSite::admin_url(
                            site,
                            &format!(
                                "themes.php?action=delete&stylesheet={}&_wpnonce={}",
                                String::from_utf8_lossy(&urlencode(slug.as_bytes())),
                                site.nonce(&format!("delete-theme_{slug}"))
                            ),
                        );
                        format!("\"delete\":{},", text(&esc_html(url.as_bytes())))
                    } else {
                        "\"delete\":null,".into()
                    },
                ),
                ("enabled", auto_update.to_string()),
                ("active", is_active.to_string()),
                ("block", theme.block.to_string()),
            ],
        );
        let name = if is_active {
            format!("\n\t\t\t\t<span>Active:</span> {}\t\t\t", theme.name)
        } else {
            theme.name.clone()
        };
        let screenshot = screenshot.map_or(
            "\t\t<div class=\"theme-screenshot blank\"></div>\n\t".into(),
            |url| {
                format!(
                    "\t\t<div class=\"theme-screenshot\">\n\t\t\t<img src=\"{}\" alt=\"\" />\n\t\t</div>\n\t",
                    escaped(format!("{url}?ver={}", theme.version).as_bytes())
                )
            },
        );
        let block = fill(
            THEME_BLOCK,
            &[
                ("class", if is_active { " active" } else { "" }.into()),
                ("screenshot", screenshot),
                ("slug", slug.into()),
                ("title", esc_attr(theme.name.as_bytes())),
                ("author", theme.author.clone()),
                ("name", name),
                ("actions", buttons),
            ],
        );
        (entry, block)
    }
}

/// A theme's buttons: Customize for the active one, Activate and Live
/// Preview for another; `customize` maps to `edit_theme_options`.
fn buttons(
    theme: &Listed,
    is_active: bool,
    customize: Option<&[u8]>,
    activate: Option<&[u8]>,
) -> String {
    if is_active {
        let button = customize.map_or(String::new(), |url| {
            format!(
                "\t\t<a class=\"button button-compact button-primary customize load-customize hide-if-no-customize\"\n\t\t\t\t\thref=\"{}\"\n\t\t\t\t\taria-label=\"Customize {}\"\n\t\t\t\t>Customize</a>\n\t\t\t\t\t",
                escaped(url),
                esc_attr(theme.name.as_bytes())
            )
        });
        return format!("\t\t\t\t\t\t\t{button}\n");
    }
    let preview = customize.map_or(String::new(), |url| {
        format!(
            "\t\t\t\t\t\t\t<a class=\"button button-compact button-primary load-customize hide-if-no-customize\"\n\t\t\t\t\thref=\"{}\"\n\t\t\t\t\taria-label=\"Live Preview {{{{ data.name }}}}\"\n\t\t\t\t>Live Preview</a>\n",
            escaped(url)
        )
    });
    // Only a user who may switch themes is shown an inactive one.
    format!(
        "\t\t\t\t\t\t\t\t<a class=\"button button-compact activate\"\n\t\t\t\thref=\"{}\"\n\t\t\t\taria-label=\"Activate {{{{ data.name }}}}\"\n\t\t\t>Activate</a>\n\n{preview}\t\t\t\t\t\n",
        escaped(activate.unwrap_or_default())
    )
}

/// `wp_get_theme()->display( 'Name' )` of the installed `theme`.
pub fn theme_name(theme: &InstalledTheme) -> String {
    installed::shown(&theme.slug, &theme.style).name
}

/// The embedded and installed themes shared by Themes and Site Health.
pub(crate) fn listed_themes(installed: &[InstalledTheme]) -> Vec<Listed<'_>> {
    let mut themes: Vec<Listed> = theme::slugs().map(Listed::of).collect();
    themes.extend(listed_installed(installed));
    themes
}

/// The installed themes the screen lists: each one whose parent is
/// installed too, named by its parent's name.
fn listed_installed(installed: &[InstalledTheme]) -> Vec<Listed<'_>> {
    let parent_of = |theme: &InstalledTheme| installed::shown(&theme.slug, &theme.style).template;
    installed
        .iter()
        .filter_map(|theme| {
            let template = parent_of(theme);
            if template == theme.slug {
                return Some(Listed::installed(theme, None));
            }
            if let Some(slug) = theme::slugs().find(|slug| *slug == template) {
                let mut child = Listed::installed(theme, Some(Listed::of(slug).name));
                child.block = true;
                return Some(child);
            }
            let parent = installed.iter().find(|other| other.slug == template)?;
            let name = installed::shown(&parent.slug, &parent.style).name;
            Some(Listed::installed(theme, Some(name)))
        })
        .collect()
}

/// The notice of an active installed theme: that it does not run, for want
/// of approval or after its faults, or its permissions once decided.
fn waiting(site: &dyn PostsSite, theme: &Listed) -> String {
    let Some(package) = theme
        .package
        .filter(|package| !package.approved || package.disabled || package.decided)
    else {
        return String::new();
    };
    let again = site.can("switch_themes").then(|| {
        let url = BarSite::admin_url(
            site,
            &format!(
                "themes.php?action=activate&stylesheet={}&_wpnonce={}{}",
                theme.slug,
                site.nonce(&format!("switch-theme_{}", theme.slug)),
                shown_package(package)
            ),
        );
        esc_html(url.as_bytes())
    });
    let permissions = site
        .can("switch_themes")
        .then(|| permissions_url(site, &theme.slug));
    crate::plugins::theme_grants(
        &theme.name,
        package,
        again.as_deref(),
        permissions.as_deref(),
    )
}

/// The permissions screen's URL of the installed theme `slug`, for an attribute.
fn permissions_url(site: &dyn PostsSite, slug: &str) -> String {
    let whose = crate::plugin_permissions::Whose::Theme(slug.into());
    esc_html(crate::plugin_permissions::url(site, &whose, false).as_bytes())
}

/// The notice of `asked`, or of an active theme or parent the site lacks.
fn themes_notice(site: &dyn PostsSite, asked: Notice, installed: bool) -> String {
    let visit = || {
        let home = String::from_utf8_lossy(&site.option("home").unwrap_or_default()).into_owned();
        let url = esc_url(format!("{}/", home.trim_end_matches('/')).as_bytes());
        String::from_utf8_lossy(&url).into_owned()
    };
    if asked == Notice::Broken || !installed {
        "<div class=\"notice is-dismissible updated\" id=\"message1\"><p>The active theme is broken. Reverting to the default theme.</p></div>".to_string()
    } else if asked == Notice::Previewed {
        format!(
            "<div class=\"notice is-dismissible updated\" id=\"message2\"><p>Settings saved and theme activated. <a href=\"{}\">Visit site</a></p></div>",
            visit()
        )
    } else if asked == Notice::Activated {
        format!(
            "<div class=\"notice is-dismissible updated\" id=\"message2\"><p>New theme activated. <a href=\"{}\">Visit site</a></p></div>",
            visit()
        )
    } else if asked == Notice::Deleted {
        "<div class=\"notice is-dismissible updated\" id=\"message3\"><p>Theme deleted.</p></div>"
            .to_string()
    } else if asked == Notice::ActiveChild {
        "<div class=\"notice error\" id=\"message4\"><p>You cannot delete a theme while it has an active child theme.</p></div>"
            .to_string()
    } else {
        String::new()
    }
}

/// `themes.php` for `request` with the notice its arguments ask for. An active theme or parent the site does not have is shown as PHP
/// shows it, without `switch_theme()`'s write.
pub fn themes(site: &dyn PostsSite, request: &Request, asked: Notice) -> Answer {
    let stylesheet = site.option("stylesheet").unwrap_or_default();
    let template = site.option("template").unwrap_or_default();
    let installed = site.installed_themes();
    let mut themes = listed_themes(&installed);
    // The Themes screen sorts by name, with the active theme first.
    themes.sort_by(|a, b| strnatcasecmp(a.name.as_bytes(), b.name.as_bytes()));
    let current = themes.iter().position(|t| t.slug.as_bytes() == stylesheet);
    let active = current.is_some();
    let parent = themes.iter().any(|t| t.slug.as_bytes() == template);
    let waiting = current
        .and_then(|at| themes.get(at))
        .map_or(String::new(), |theme| waiting(site, theme));
    // An installed theme with permissions to decide says so, or what
    // activating it allows, to a user who may activate it.
    let pending: String = themes
        .iter()
        .filter(|theme| site.can("switch_themes") && theme.slug.as_bytes() != stylesheet)
        .filter_map(|theme| {
            Some((
                theme,
                theme
                    .package
                    .filter(|package| !package.approved || package.pending > 0)?,
            ))
        })
        .map(|(theme, package)| {
            let permissions = permissions_url(site, &theme.slug);
            crate::plugins::theme_pending(&theme.name, package, &permissions)
        })
        .collect();
    if let Some(at) = current {
        let first = themes.remove(at);
        themes.insert(0, first);
    }
    let options = site.can("edit_theme_options");
    let switch = site.can("switch_themes");
    // A user who may not switch themes is shown the active theme alone,
    // which a missing one leaves out.
    let shown: Vec<&Listed> = themes
        .iter()
        .filter(|t| switch || (active && t.slug.as_bytes() == stylesheet))
        .collect();
    // `$_SERVER['REQUEST_URI']` without `wp_removable_query_args()`.
    let uri = request
        .canonical
        .strip_prefix(request.origin)
        .unwrap_or_default();
    let back = urlencode(&esc_url_raw(&stripslashes(uri.as_bytes())));
    let enabled = match maybe_unserialize(&site.option("auto_update_themes").unwrap_or_default()) {
        Maybe::Value(Value::Array(items)) => items,
        _ => Vec::new(),
    };
    let grid = Grid {
        site,
        stylesheet: &stylesheet,
        template: &template,
        active,
        options,
        switch,
        back: &back,
        enabled: &enabled,
        delete: site.can("delete_themes"),
    };
    let (entries, blocks): (Vec<String>, Vec<String>) =
        shown.iter().map(|theme| grid.theme(theme)).unzip();
    let admin_path = parse_url(BarSite::admin_url(site, "").as_bytes())
        .and_then(|parts| parts.path)
        .unwrap_or_default();
    let settings = fill(
        SETTINGS,
        &[
            ("theme", entries.join(",")),
            ("admin_path", json(&Value::String(admin_path))),
        ],
    );
    let look = crate::page::look(site);
    let actions = crate::menu::theme_actions(site, look).into_iter();
    let actions = actions.map(|(title, file)| {
        format!(
            "<a class='button button-compact' href='{}'>{title}</a>",
            link(&file)
        )
    });
    let actions = actions.collect::<Vec<_>>().join(" ");
    let cron = site.option("cron").unwrap_or_default();
    let content = fill(
        THEMES,
        &[
            ("count", shown.len().to_string()),
            ("update", update_link(site, &shown)),
            (
                "notice",
                themes_notice(site, asked, active && parent) + &waiting + &pending,
            ),
            (
                "theme",
                if shown.is_empty() {
                    String::new()
                } else {
                    format!("\n{}", blocks.join("\n"))
                },
            ),
            ("actions", actions),
            ("auto_update", auto_update_message(&cron, site.clock().1)),
        ],
    ) + NOTICES
        + UPDATE_ROWS;
    Answer::from_page(themes_page(site, request, &content, &settings))
}

/// HyScribe's link to the form that updates an installed theme from its
/// package, where PHP links to Add Themes; none without one or the right to.
fn update_link(site: &dyn PostsSite, shown: &[&Listed]) -> String {
    let installed = shown.iter().any(|theme| theme.package.is_some());
    if !installed || !site.can("update_extension_themes") {
        return String::new();
    }
    let nonce = site.nonce("upgrade-theme");
    let url = BarSite::admin_url(
        site,
        &format!("update.php?action=upgrade-theme&_wpnonce={nonce}"),
    );
    format!(
        "\t<a href=\"{}\" class=\"page-title-action\">Update Theme</a>\n",
        escaped(url.as_bytes())
    )
}

/// The admin page of the Themes screen around `content`, the theme
/// script given `settings`.
fn themes_page(
    site: &dyn PostsSite,
    request: &Request<'_>,
    content: &str,
    settings: &str,
) -> Option<String> {
    let mut help = Vec::new();
    if site.can("switch_themes") {
        help.push(HelpTab {
            id: "overview",
            title: "Overview",
            content: THEMES_OVERVIEW,
        });
    }
    if site.can("edit_theme_options") {
        help.push(HelpTab {
            id: "customize-preview-themes",
            title: "Previewing and Customizing",
            content: THEMES_CUSTOMIZE,
        });
    }
    let page = Page {
        screen: Screen {
            pagenow: "themes.php",
            typenow: "",
            taxonomy: "",
            parent_file: Some("themes.php"),
            submenu_file: None,
            plugin_page: None,
        },
        id: "themes",
        title: "Themes",
        help: &help,
        sidebar: THEMES_SIDEBAR,
        screen_options: "",
        styles: &["thickbox"],
        scripts: &["thickbox", "theme", "updates"],
        late_scripts: &[],
        script_data: &[
            ("theme", format!("var _wpThemeSettings = {settings};")),
            ("updates", updates_settings(site, Some(""))),
        ],
        script_after: &[],
        late_styles: &[],
        admin_head: "",
        admin_footer: "",
        footer_scripts: "",
        content,
        canonical: request.canonical,
        origin: request.origin,
        view: None,
    };
    admin_page(site, &page, request.browser)
}

/// `_wpUpdatesSettings`, which `updates` gets, then the screen's
/// `_wpUpdatesItemCounts`, if any, with `items` and no update.
pub(crate) fn updates_settings(site: &dyn PostsSite, items: Option<&str>) -> String {
    let settings = format!(
        "var _wpUpdatesSettings = {{\"ajax_nonce\":{}}};",
        json(&text(&site.nonce("updates")))
    );
    match items {
        Some(items) => format!(
            "{settings}\nvar _wpUpdatesItemCounts = {{{items}\"totals\":{{\"counts\":{{\"plugins\":0,\"themes\":0,\"wordpress\":0,\"translations\":0,\"total\":0}},\"title\":\"\"}}}};"
        ),
        None => settings,
    }
}

mod installed;
pub use installed::{HEADER_BYTES, InstalledTheme, SCREENSHOTS, file_data};

#[cfg(test)]
pub(crate) mod tests;
