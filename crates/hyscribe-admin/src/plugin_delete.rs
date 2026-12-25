// SPDX-License-Identifier: AGPL-3.0-or-later

//! The page `plugins.php?action=delete-selected` shows before it deletes
//! plugins, as PHP prints it, with HyScribe's own field for the user's
//! password: deleting from hs-admin needs `EXTENSION_BROWSER_INSTALL` (ADR
//! 0024's 2026-12-24 amendment).

use hyscribe_kses::{esc_attr, esc_html, esc_url};
use hyscribe_render::kses::wp_kses_plugin_data;

use crate::admin_bar::BarSite;
use crate::list_table::wp_nonce_field;
use crate::menu::Screen;
use crate::page::{Page, Request, admin_page, wp_admin_notice};
use crate::plugins::Plugin;
use crate::posts::{Answer, PostsSite};
use crate::text;

/// The plugins a page asks to delete and what it says around them.
pub struct Confirm<'a> {
    /// Each plugin, with whether deleting it also deletes its data.
    pub plugins: &'a [(&'a Plugin, bool)],
    /// `wp_get_referer()`, where the second form goes back to.
    pub referer: Option<&'a str>,
    /// An error to show above the question, as the wrong password.
    pub error: Option<&'a str>,
}

/// The confirmation, the first answer of a `delete-selected` request that
/// has not been confirmed.
pub fn confirmation(site: &dyn PostsSite, request: &Request, page: &Confirm) -> Answer {
    let many = page.plugins.len() != 1;
    let (title, asked) = if many {
        (
            "Delete Plugins",
            "You are about to remove the following plugins:",
        )
    } else {
        (
            "Delete Plugin",
            "You are about to remove the following plugin:",
        )
    };
    let mut items = String::new();
    let mut data = false;
    for (plugin, own) in page.plugins {
        let name = text(&wp_kses_plugin_data(plugin.name.as_bytes(), false));
        let author = text(&wp_kses_plugin_data(plugin.author.as_bytes(), true));
        let tail = if *own {
            " (will also <strong>delete its data</strong>)"
        } else {
            ""
        };
        items.push_str(&format!(
            "<li><strong>{name}</strong> by <em>{author}</em>{tail}</li>\n"
        ));
        data |= own;
    }
    let (question, yes) = if data {
        (
            "Are you sure you want to delete these files and data?",
            "Yes, delete these files and data",
        )
    } else {
        (
            "Are you sure you want to delete these files?",
            "Yes, delete these files",
        )
    };
    let hidden: String = page
        .plugins
        .iter()
        .map(|(plugin, _)| {
            format!(
                "<input type=\"hidden\" name=\"checked[]\" value=\"{}\" />",
                esc_attr(plugin.file.as_bytes())
            )
        })
        .collect();
    let uri = request.uri;
    let error = page.error.map_or_else(String::new, |error| {
        wp_admin_notice(error, "", "error", false, "")
    });
    let referer = page
        .referer
        .map_or_else(String::new, |referer| text(&esc_url(referer.as_bytes())));
    let content = format!(
        "<div class=\"wrap\">\n{error}<h1>{title}</h1>\n<p>{asked}</p>\n<ul class=\"ul-disc\">\n{items}</ul>\n<p>{question}</p>\n<form method=\"post\" action=\"{}\" style=\"display:inline;\">\n<input type=\"hidden\" name=\"verify-delete\" value=\"1\" />\n<input type=\"hidden\" name=\"action\" value=\"delete-selected\" />\n{hidden}\n{}\n<p><label for=\"pass\">Confirm with your password</label><br />\n<input type=\"password\" name=\"pwd\" id=\"pass\" class=\"regular-text\" autocomplete=\"current-password\" spellcheck=\"false\" required=\"required\" /></p>\n<input type=\"submit\" name=\"submit\" id=\"submit\" class=\"button\" value=\"{yes}\"  />\n</form>\n<form method=\"post\" action=\"{referer}\" style=\"display:inline;\">\n<input type=\"submit\" name=\"submit\" id=\"submit\" class=\"button\" value=\"No, return me to the plugin list\"  />\n</form>\n</div>\n",
        text(&esc_url(uri.as_bytes())),
        wp_nonce_field(site, "bulk-plugins", "_wpnonce", uri),
    );
    let screen = Screen {
        pagenow: "plugins.php",
        typenow: "",
        taxonomy: "",
        parent_file: Some("plugins.php"),
        submenu_file: None,
        plugin_page: None,
    };
    let page = Page {
        screen,
        id: "plugins",
        title: "Plugins",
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

/// The theme a page asks to delete.
pub struct ThemeConfirm<'a> {
    /// Its name, as the Themes screen shows it.
    pub name: &'a str,
    /// Its folder's name, which `stylesheet` carries.
    pub slug: &'a str,
    /// An error to show above the question, as the wrong password.
    pub error: Option<&'a str>,
}

/// The confirmation of `themes.php?action=delete`, which PHP carries out at
/// once: HyScribe asks for the user's password first.
pub fn theme_confirmation(site: &dyn PostsSite, request: &Request, page: &ThemeConfirm) -> Answer {
    let uri = request.uri;
    let error = page.error.map_or_else(String::new, |error| {
        wp_admin_notice(error, "", "error", false, "")
    });
    let back = BarSite::admin_url(site, "themes.php");
    let content = format!(
        "<div class=\"wrap\">\n{error}<h1>Delete Theme</h1>\n<p>You are about to remove the following theme:</p>\n<ul class=\"ul-disc\">\n<li><strong>{}</strong></li>\n</ul>\n<p>Are you sure you want to delete these files?</p>\n<form method=\"post\" action=\"{}\" style=\"display:inline;\">\n{}\n<p><label for=\"pass\">Confirm with your password</label><br />\n<input type=\"password\" name=\"pwd\" id=\"pass\" class=\"regular-text\" autocomplete=\"current-password\" spellcheck=\"false\" required=\"required\" /></p>\n<input type=\"submit\" name=\"submit\" id=\"submit\" class=\"button\" value=\"Yes, delete these files\"  />\n</form>\n<form method=\"get\" action=\"{}\" style=\"display:inline;\">\n<input type=\"submit\" class=\"button\" value=\"No, return me to the theme list\"  />\n</form>\n</div>\n",
        esc_html(page.name.as_bytes()),
        text(&esc_url(uri.as_bytes())),
        wp_nonce_field(
            site,
            &format!("delete-theme_{}", page.slug),
            "_wpnonce",
            uri
        ),
        text(&esc_url(back.as_bytes())),
    );
    let screen = Screen {
        pagenow: "themes.php",
        typenow: "",
        taxonomy: "",
        parent_file: Some("themes.php"),
        submenu_file: None,
        plugin_page: None,
    };
    let page = Page {
        screen,
        id: "themes",
        title: "Themes",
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

#[cfg(test)]
mod tests;
