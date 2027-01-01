// SPDX-License-Identifier: AGPL-3.0-or-later

//! The permissions screen of an installed plugin or theme (ADR 0032),
//! HyScribe's own: each permission its manifest asks for, grouped as the Plugins
//! screen groups them, approved or refused with a checkbox. Required ones
//! are shown checked and cannot be unchecked.

use hyscribe_kses::{esc_attr, esc_html, esc_url};
use hyscribe_phpser::urlencode;

use crate::admin_bar::BarSite;
use crate::list_table::wp_nonce_field;
use crate::menu::Screen;
use crate::page::{HelpTab, Page, Request, admin_page, wp_admin_notice};
use crate::posts::{Answer, PostsSite};
use crate::text;

const OVERVIEW: &str = "<p>A plugin runs with the permissions approved on this screen. A refused permission is withheld: the plugin&#8217;s calls that need it are refused, and what it would register with it is left out. Permissions not yet decided are withheld until they are.</p><p>A permission the plugin requires cannot be refused: it does not run without it. Approving a permission asks for your password.</p><p>Changes take effect from the next request. An update that asks for more, or adds hooks, leaves what is new undecided, and the plugin runs without it until it is approved.</p>";

const THEME_OVERVIEW: &str = "<p>A theme runs with the permissions approved on this screen. A refused permission is withheld: the theme&#8217;s calls that need it are refused, and what it would register with it is left out. Permissions not yet decided are withheld until they are.</p><p>A permission the theme requires cannot be refused: it does not run without it, and the site is served with Twenty Twenty-Five. Approving a permission asks for your password.</p><p>Changes take effect from the next request. An update that asks for more, or adds hooks, leaves what is new undecided, and the theme runs without it until it is approved.</p>";

/// Whose permissions the screen decides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Whose {
    /// The plugin of this file, as `active_plugins` names it.
    Plugin(String),
    /// The theme of this slug.
    Theme(String),
}

impl Whose {
    fn word(&self) -> &'static str {
        match self {
            Whose::Plugin(_) => "plugin",
            Whose::Theme(_) => "theme",
        }
    }
}

/// Where a permission stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// Approved.
    Approved,
    /// Refused.
    Refused,
    /// Not decided yet.
    Pending,
    /// Approved for a page, and the option now holds another: withheld
    /// until it is approved again.
    Changed,
}

/// A permission as the screen lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Permission {
    /// Its name, which the form posts: `http.hosts:api.example`.
    pub item: String,
    /// The group it is listed under.
    pub heading: &'static str,
    /// What it gives, in words.
    pub words: String,
    /// Whether the plugin requires it.
    pub required: bool,
    /// Where it stands.
    pub standing: Standing,
    /// Whether it is shown unchecked while undecided.
    pub cautious: bool,
    /// What it is warned of, a sentence each.
    pub warnings: Vec<String>,
    /// The ID of the page the option of a page permission holds now, `0`
    /// for none: what approving binds, and what the form posts back so a
    /// change between the screen and the save is refused.
    pub page: Option<u64>,
}

/// The plugin or theme the screen decides for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Permissions {
    /// Its name.
    pub name: String,
    /// `Version`.
    pub version: String,
    /// Which it is.
    pub whose: Whose,
    /// The SHA-256 of the manifest shown, which the save checks.
    pub sha256: String,
    /// Its permissions, each group's together.
    pub items: Vec<Permission>,
    /// Why it does not run with what is decided, if it does not.
    pub stopped: Option<String>,
    /// Whether the save activates it.
    pub activate: bool,
    /// Whether it lets the owner name hosts it sends requests to, which the
    /// form then takes (`[http] dynamic`).
    pub names_hosts: bool,
    /// The same of the hosts it sends visitors to (`redirect_dynamic`).
    pub names_redirects: bool,
    /// Whether the record of earlier decisions does not read, so a save
    /// decides everything anew.
    pub unread: bool,
    /// What it may do without a permission to decide, each said in the
    /// words of the permission a later SDK asks for: its scripts on admin
    /// screens, for an extension of an SDK before 0.10.
    pub notes: Vec<String>,
}

/// What the screen says above the form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said<'a> {
    /// Nothing.
    Nothing,
    /// The save went through.
    Saved,
    /// The save was refused, with why.
    Refused(&'a str),
}

/// The screen's URL for `whose`, with `activate=1` when the save activates.
pub fn url(site: &dyn PostsSite, whose: &Whose, activate: bool) -> String {
    let (Whose::Plugin(name) | Whose::Theme(name)) = whose;
    let name = text(&urlencode(name.as_bytes()));
    let activate = if activate { "&activate=1" } else { "" };
    let word = whose.word();
    BarSite::admin_url(
        site,
        &format!("{word}-permissions.php?{word}={name}{activate}"),
    )
}

/// The nonce action of the save for `whose`.
pub fn nonce_action(whose: &Whose) -> String {
    let (Whose::Plugin(name) | Whose::Theme(name)) = whose;
    format!("{}-permissions_{name}", whose.word())
}

/// The screen of `plugin`, with what the last save said.
pub fn plugin_permissions(
    site: &dyn PostsSite,
    request: &Request,
    plugin: &Permissions,
    said: Said,
) -> Answer {
    let word = plugin.whose.word();
    // Under Plugins, or under Appearance, in the menu.
    let (cap, parent, title, id, pagenow, overview) = match plugin.whose {
        Whose::Plugin(_) => (
            "activate_plugins",
            "plugins.php",
            "Plugin Permissions",
            "plugin-permissions",
            "plugin-permissions.php",
            OVERVIEW,
        ),
        Whose::Theme(_) => (
            "switch_themes",
            "themes.php",
            "Theme Permissions",
            "theme-permissions",
            "theme-permissions.php",
            THEME_OVERVIEW,
        ),
    };
    if !site.can(cap) {
        return Answer::from_page(None);
    }
    let name = esc_html(plugin.name.as_bytes());
    let mut content = format!("<div class=\"wrap\"><h1>Permissions for {name}</h1>\n");
    let notice = match said {
        Said::Nothing => String::new(),
        Said::Saved => wp_admin_notice(
            "<p>Permissions saved.</p>",
            "",
            "notice-success is-dismissible",
            false,
            "",
        ),
        Said::Refused(why) => wp_admin_notice(
            &format!("<p>Nothing was changed: {}.</p>", esc_html(why.as_bytes())),
            "",
            "notice-error",
            false,
            "",
        ),
    };
    content.push_str(&notice);
    if let Some(why) = &plugin.stopped {
        content.push_str(&wp_admin_notice(
            &format!(
                "<p><strong>This {word} does not run:</strong> {}.</p>",
                esc_html(why.as_bytes())
            ),
            "",
            "notice-warning inline",
            false,
            "",
        ));
    }
    for note in &plugin.notes {
        content.push_str(&wp_admin_notice(
            &format!(
                "<p><strong>Allowed without asking, as its SDK is older:</strong> {}</p>",
                esc_html(note.as_bytes())
            ),
            "",
            "notice-warning inline",
            false,
            "",
        ));
    }
    if plugin.unread && plugin.items.iter().any(|item| item.item == "hooks") {
        content.push_str(&wp_admin_notice(
            "<p>The record of earlier decisions does not read, so each permission is decided anew. Approving its hooks approves every hook and shortcode of this version, those refused or left undecided before among them.</p>",
            "",
            "notice-warning inline",
            false,
            "",
        ));
    }
    content.push_str(&format!(
        "<p>{name} {} asks for the permissions below. Check the ones you allow.</p>\n",
        esc_html(plugin.version.as_bytes())
    ));
    content.push_str(&form(site, request, plugin));
    content.push_str("</div>\n");
    let help = [HelpTab {
        id: "overview",
        title: "Overview",
        content: overview,
    }];
    let page = Page {
        screen: Screen {
            pagenow,
            typenow: "",
            taxonomy: "",
            parent_file: Some(parent),
            submenu_file: Some(parent),
            plugin_page: None,
        },
        id,
        title,
        help: &help,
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

/// The form: a row of checkboxes for each group, the password and the
/// button.
fn form(site: &dyn PostsSite, request: &Request, plugin: &Permissions) -> String {
    let action = url(site, &plugin.whose, plugin.activate);
    let word = plugin.whose.word();
    let mut rows = String::new();
    let mut at = 0;
    for group in plugin.items.chunk_by(|a, b| a.heading == b.heading) {
        let first = group.first().map_or("", |item| item.heading);
        let boxes: Vec<String> = group
            .iter()
            .enumerate()
            .map(|(n, item)| checkbox(item, at + n, word))
            .collect();
        let sensitive = match first {
            "Sensitive hooks" => {
                "<div class=\"notice notice-warning inline\"><p>They can change who is logged in, what they may do, or what is filtered.</p></div>"
            }
            "Files it keeps from requests of" => {
                "<div class=\"notice notice-warning inline\"><p>Visitors can then put files in the uploads folder, within the media library's checks.</p></div>"
            }
            _ => "",
        };
        let warned: String = group
            .iter()
            .flat_map(|item| &item.warnings)
            .map(|warning| {
                format!(
                    "<div class=\"notice notice-warning inline\"><p>{}</p></div>",
                    esc_html(warning.as_bytes())
                )
            })
            .collect();
        rows.push_str(&format!(
            "<tr>\n<th scope=\"row\">{0}</th>\n<td><fieldset><legend class=\"screen-reader-text\"><span>{0}</span></legend>{1}</fieldset>{sensitive}{warned}</td>\n</tr>\n",
            first,
            boxes.join("<br />\n"),
        ));
        at += group.len();
    }
    if plugin.names_hosts {
        rows.push_str(&format!("<tr>\n<th scope=\"row\"><label for=\"new-hosts\">Hosts to add</label></th>\n<td><textarea name=\"new_hosts\" id=\"new-hosts\" class=\"large-text code\" rows=\"3\" cols=\"50\" spellcheck=\"false\" aria-describedby=\"new-hosts-description\"></textarea>\n<p class=\"description\" id=\"new-hosts-description\">Hosts this {word} may send requests to, such as the address a webhook is delivered to, one on each line. Everything it sends to them, customer data included, leaves this site. Only public addresses are reached: private, loopback and reserved ones are refused whatever is listed here.</p></td>\n</tr>\n"));
    }
    if plugin.names_redirects {
        rows.push_str(&format!("<tr>\n<th scope=\"row\"><label for=\"new-redirect-hosts\">Hosts to send visitors to</label></th>\n<td><textarea name=\"new_redirect_hosts\" id=\"new-redirect-hosts\" class=\"large-text code\" rows=\"3\" cols=\"50\" spellcheck=\"false\" aria-describedby=\"new-redirect-hosts-description\"></textarea>\n<p class=\"description\" id=\"new-redirect-hosts-description\">Hosts this {word} may send your visitors to, such as the one your downloads are kept on, one on each line. A link on this site can then lead to any page there, so name only hosts you trust.</p></td>\n</tr>\n"));
    }
    let button = if plugin.activate {
        "Activate with these permissions"
    } else {
        "Save Changes"
    };
    let unread = if plugin.unread {
        "<input type=\"hidden\" name=\"unread\" value=\"1\" />\n"
    } else {
        ""
    };
    format!(
        "<form method=\"post\" action=\"{}\">\n{}<input type=\"hidden\" name=\"package\" value=\"{}\" />\n{unread}<table class=\"form-table\" role=\"presentation\">\n{rows}<tr>\n<th scope=\"row\"><label for=\"pass\">Your password</label></th>\n<td><input type=\"password\" name=\"pwd\" id=\"pass\" class=\"regular-text\" autocomplete=\"current-password\" spellcheck=\"false\" aria-describedby=\"pass-description\" />\n<p class=\"description\" id=\"pass-description\">Needed when you approve a permission.</p></td>\n</tr>\n</table>\n<p class=\"submit\"><input type=\"submit\" name=\"submit\" id=\"submit\" class=\"button button-primary\" value=\"{button}\" /></p></form>\n",
        text(&esc_url(action.as_bytes())),
        wp_nonce_field(site, &nonce_action(&plugin.whose), "_wpnonce", request.uri),
        esc_attr(plugin.sha256.as_bytes()),
    )
}

/// One permission's checkbox: checked when approved, and when undecided
/// unless it is a cautious one; a required one checked and disabled.
fn checkbox(item: &Permission, n: usize, word: &str) -> String {
    let checked = match item.standing {
        Standing::Approved => true,
        Standing::Refused | Standing::Changed => false,
        Standing::Pending => !item.cautious,
    };
    let checked = if checked || item.required {
        " checked='checked'"
    } else {
        ""
    };
    let disabled = if item.required {
        " disabled='disabled'"
    } else {
        ""
    };
    let note = match (item.required, item.standing) {
        (true, _) => &format!(" <span class=\"description\">Required by this {word}</span>"),
        (false, Standing::Pending) => " <span class=\"description\">Not yet decided</span>",
        (false, Standing::Changed) => {
            " <span class=\"description\">The page changed since you approved it: approve it again</span>"
        }
        (false, _) => "",
    };
    let page = item.page.map_or_else(String::new, |page| {
        format!(
            "<input type=\"hidden\" name=\"page[{}]\" value=\"{page}\" />",
            esc_attr(item.item.as_bytes())
        )
    });
    format!(
        "<label for=\"permission-{n}\"><input name=\"approve[]\" type=\"checkbox\" id=\"permission-{n}\" value=\"{}\"{checked}{disabled} /> {}</label>{page}{note}",
        esc_attr(item.item.as_bytes()),
        esc_html(item.words.as_bytes()),
    )
}

#[cfg(test)]
mod tests;
