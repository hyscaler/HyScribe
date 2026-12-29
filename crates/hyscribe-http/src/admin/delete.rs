// SPDX-License-Identifier: AGPL-3.0-or-later

//! Deleting plugins from the Plugins screen with `EXTENSION_BROWSER_INSTALL`
//! (ADR 0024's 2026-12-24 amendment): `plugins.php?action=delete-selected`
//! as PHP runs it, with the user's password asked at the confirmation and
//! the extension's `uninstall` run as `hyscribe plugin delete` runs it.

use std::net::IpAddr;

use axum::http::StatusCode;
use axum::response::Response;
use hyscribe_admin::actions::{self, Asked};
use hyscribe_admin::admin_bar::BarSite;
use hyscribe_admin::login::Site as LoginSite;
use hyscribe_admin::menu::MenuUser;
use hyscribe_admin::page::{PageSite, Request};
use hyscribe_admin::plugin_delete::{Confirm, ThemeConfirm, confirmation, theme_confirmation};
use hyscribe_admin::plugins::{Plugin, invalid_path, option_array};
use hyscribe_admin::posts::{Answer, PostsSite};
use hyscribe_kses::esc_html;
use hyscribe_phpser::{Key, Value, json_encode, urlencode};
use tokio::runtime::Handle;

use super::{Admin, JSON, ajax_text, died, install::password_matches, refused, served};
use crate::BrowserInstall;

/// The views `plugins.php` lets a request name.
const STATUSES: [&str; 10] = [
    "active",
    "inactive",
    "recently_activated",
    "upgrade",
    "mustuse",
    "dropins",
    "search",
    "paused",
    "auto-update-enabled",
    "auto-update-disabled",
];

/// What the page says when the password is not the user's.
const WRONG_PASSWORD: &str = "The password is not yours. Nothing was deleted.";

/// The arguments `plugins.php` puts in its redirects: the view, the page
/// and the search, as `$status`, `$page` and `$s` hold them.
fn listed(asked: &Asked) -> String {
    let field = |name| asked.request(name).map(Value::to_php_string);
    let status = field("plugin_status").unwrap_or_default();
    let status = STATUSES
        .iter()
        .find(|known| known.as_bytes() == status)
        .unwrap_or(&"all");
    let page = field("paged").map_or(1, |page| Value::String(page).to_int().unsigned_abs().max(1));
    let s = String::from_utf8_lossy(&urlencode(&field("s").unwrap_or_default())).into_owned();
    format!("plugin_status={status}&paged={page}&s={s}")
}

/// The plugin files `checked` names, as a list of strings.
fn checked(asked: &Asked) -> Vec<String> {
    let names = asked.request("checked");
    let entries = names.and_then(Value::as_array).unwrap_or_default();
    let name =
        |(_, entry): &(_, Value)| String::from_utf8_lossy(&entry.to_php_string()).into_owned();
    entries.iter().map(name).collect()
}

/// `wp_get_referer()` as the "No" button goes back to it: a path of the
/// site or an address under its own origin, never another site's.
fn referer(asked: &Asked, header: Option<&str>, origin: &str) -> Option<String> {
    let given = asked.request("_wp_http_referer").map(Value::to_php_string);
    let given = given.map(|given| String::from_utf8_lossy(&given).into_owned());
    let own = |url: &String| {
        (url.starts_with('/') && !url.starts_with("//")) || url.starts_with(&format!("{origin}/"))
    };
    given.or_else(|| header.map(String::from)).filter(own)
}

/// A deletion the site answers itself while the switch is on.
#[derive(Clone, Copy)]
pub(super) enum Deletion {
    Plugins,
    Theme,
}

/// The deletion the request asks the screen `name` for, if it is one. A user
/// who may not switch themes is shown the Themes screen, whatever the action.
pub(super) fn asked_for(admin: &Admin, name: &str, asked: &Asked) -> Option<Deletion> {
    match name {
        "plugins" if actions::deletes_plugins(asked) => Some(Deletion::Plugins),
        "themes" if actions::deletes_theme(asked) && admin.can("switch_themes") => {
            Some(Deletion::Theme)
        }
        _ => None,
    }
}

/// Deleting the plugins checked. Nothing before checks the user's right to it
/// or the list's nonce, so both are checked here, then the confirmation comes
/// first and, on its form with the user's password, each extension's
/// `uninstall` and removal. The plugins that are active, not installed or named
/// by a path that climbs are left out, as PHP leaves them out or sends the user
/// back.
pub(super) fn plugins(
    admin: &Admin,
    install: &BrowserInstall,
    (asked, post): (&Asked, bool),
    request: &Request,
    client: Option<IpAddr>,
) -> Response {
    if let Err(refusal) = actions::plugins_deletion(admin, asked) {
        return refused(admin.reads.public(), refusal);
    }
    let back = |query: &str| {
        let listed = listed(asked);
        let url = admin.admin_url(&format!("plugins.php?{query}{listed}"));
        served(admin, Answer::Redirect(url))
    };
    let files = checked(asked);
    if files.is_empty() {
        return back("");
    }
    let stored = PostsSite::option(admin, "active_plugins");
    let active: Vec<String> = option_array(stored.as_deref())
        .unwrap_or_default()
        .into_iter()
        .map(|(_, file)| String::from_utf8_lossy(&file.to_php_string()).into_owned())
        .collect();
    let files: Vec<String> = files
        .into_iter()
        .filter(|file| !active.contains(file))
        .collect();
    if files.is_empty() {
        return back("error=true&main=true&");
    }
    if files.iter().any(|file| invalid_path(file)) {
        return back("");
    }
    let Some(runtime) = admin.site.extensions.as_deref() else {
        return back("");
    };
    let (listing, _) = admin.site.installed_plugins(admin.reads.now);
    let mut present: Vec<(&Plugin, bool)> = Vec::new();
    for file in &files {
        let plugin = listing.iter().find(|plugin| &plugin.file == file);
        let found = hyscribe_ext::installed::find(runtime.plugins(), file);
        // The listing is the runtime's own: a plugin in it is found.
        if let Some((plugin, found)) = plugin.zip(found) {
            let sdk = &found.manifest.sdk;
            let data = hyscribe_ext::manifest::since(sdk, hyscribe_ext::manifest::DATABASE);
            present.push((plugin, data));
        }
    }
    if present.is_empty() {
        return back("");
    }
    let header = admin.referer.as_deref();
    let referer = referer(asked, header, request.origin);
    let asking = |error: Option<&str>| {
        let page = Confirm {
            plugins: &present,
            referer: referer.as_deref(),
            error,
        };
        served(admin, confirmation(admin, request, &page))
    };
    if asked.request("verify-delete").is_none() {
        return asking(None);
    }
    let password = asked.post("pwd").map(Value::to_php_string);
    if !post || !password_matches(admin, &password.unwrap_or_default(), client) {
        return asking(post.then_some(WRONG_PASSWORD));
    }
    for (plugin, _) in &present {
        let gone = Handle::current().block_on(delete_one(admin, install, runtime, &plugin.file));
        if let Err(why) = gone {
            let why = esc_html(why.as_bytes());
            return asking(Some(&format!(
                "Plugin could not be deleted due to an error: {why}"
            )));
        }
    }
    let count = present.len();
    back(&format!("deleted={count}&"))
}

/// The extension that stands in for `file` uninstalled, as the command does
/// it, and removed with its kept packages.
async fn delete_one(
    admin: &Admin<'_>,
    install: &BrowserInstall,
    runtime: &hyscribe_ext::Runtime,
    file: &str,
) -> Result<(), String> {
    let site = admin.site;
    // Found again: a file named twice, or deleted since the listing, is gone.
    let found =
        hyscribe_ext::installed::find(runtime.plugins(), file).ok_or("it is not installed")?;
    let id = found.manifest.id.clone();
    let folders = (install.home.join("plugins"), install.home.join("packages"));
    // No activation comes between this look, the uninstall and the removal.
    let _held = hyscribe_ext::installed::lock_activation(&folders.0)?;
    // Read now, not when the request began: an activation since then counts.
    let active = active_now(site).await?;
    if hyscribe_ext::installed::names_plugin(&folders.0, &id, &active) {
        return Err(format!("{id} is active: deactivate it first"));
    }
    if hyscribe_ext::manifest::since(&found.manifest.sdk, hyscribe_ext::manifest::DATABASE) {
        let writer = site.writer.as_deref();
        let writer = writer.ok_or("shadow mode writes nothing, so its uninstall cannot run")?;
        crate::uninstall(writer, runtime, &found, &active, site.constants)
            .await
            .map_err(|why| format!("cannot run its uninstall: {why}"))?;
        if let Some(accounts) = site.accounts.as_deref() {
            // Best effort: a start drops one left behind.
            let _ = accounts.remove(&id).await;
        }
    }
    let named = || tokio::task::block_in_place(|| Handle::current().block_on(active_now(site)));
    hyscribe_ext::installed::delete((&folders.0, &folders.1), &id, &named)?;
    Ok(())
}

/// The files `active_plugins` names, read from the database now, as the
/// command reads them; a value that is no list stops the deletion, as no
/// plugin can then be told inactive.
pub(super) async fn active_now(site: &crate::Site) -> Result<Vec<String>, String> {
    let stored = site.db.option("active_plugins").await;
    let stored = stored.map_err(|err| format!("cannot read active_plugins: {err}"))?;
    let Some(stored) = stored else {
        return Ok(Vec::new());
    };
    match hyscribe_phpser::maybe_unserialize(&stored) {
        hyscribe_phpser::Maybe::Value(Value::Array(listed)) => Ok(listed
            .iter()
            .filter_map(|(_, entry)| match entry {
                Value::String(file) => Some(String::from_utf8_lossy(file).into()),
                _ => None,
            })
            .collect()),
        _ => Err("active_plugins is not a list, so no plugin can be told inactive".into()),
    }
}

/// What `themes.php?action=delete` answers where PHP would delete at once.
/// Nothing before checks the theme's nonce or the user's right to it, so both
/// are checked here, then the confirmation comes and, on its form with the
/// user's password, the removal of the installed theme, never the active one or
/// its parent.
pub(super) fn theme(
    admin: &Admin,
    install: &BrowserInstall,
    (asked, post): (&Asked, bool),
    request: &Request,
    client: Option<IpAddr>,
) -> Response {
    if let Err(refusal) = actions::theme_deletion(admin, asked) {
        return refused(admin.reads.public(), refusal);
    }
    let slug = asked.get("stylesheet").map(Value::to_php_string);
    let slug = String::from_utf8_lossy(&slug.unwrap_or_default()).into_owned();
    let themes = admin.site.installed_themes();
    let found = themes.iter().find(|theme| theme.slug == slug);
    let Some(found) = found.filter(|_| hyscribe_ext::manifest::slug(&slug)) else {
        return died(admin, StatusCode::FORBIDDEN, MISSING_THEME);
    };
    let back = |query: &str| {
        let url = admin.admin_url(&format!("themes.php?{query}"));
        served(admin, Answer::Redirect(url))
    };
    let asking = |error: Option<&str>| {
        let name = hyscribe_admin::appearance::theme_name(found);
        let page = ThemeConfirm {
            name: &name,
            slug: &slug,
            error,
        };
        served(admin, theme_confirmation(admin, request, &page))
    };
    // PHP's redirect for the active theme and its parent, read now.
    let active = Handle::current().block_on(active_theme(admin.site));
    match &active {
        Ok((stylesheet, template)) if *stylesheet == slug || *template == slug => {
            return back("delete-active-child=true");
        }
        Err(why) => return died(admin, StatusCode::INTERNAL_SERVER_ERROR, why),
        Ok(_) => {}
    }
    let password = asked.post("pwd").map(Value::to_php_string);
    if !post || !password_matches(admin, &password.unwrap_or_default(), client) {
        return asking(post.then_some(WRONG_PASSWORD));
    }
    let folders = (install.home.join("themes"), install.home.join("packages"));
    let site = admin.site;
    let named = || tokio::task::block_in_place(|| Handle::current().block_on(active_theme(site)));
    match hyscribe_ext::installed::delete_theme((&folders.0, &folders.1), &slug, &named) {
        Ok(_) => back("deleted=true"),
        Err(why) => asking(Some(&format!(
            "Theme could not be deleted due to an error: {}",
            esc_html(why.as_bytes())
        ))),
    }
}

/// What `wp_die()` says of a theme the site cannot delete.
const MISSING_THEME: &str = "<h1>An error occurred while deleting the theme.</h1><p>The requested theme does not exist.</p>";

/// The options `stylesheet` and `template`, read from the database now, as
/// the command reads them.
async fn active_theme(site: &crate::Site) -> Result<(String, String), String> {
    let read = |name: &'static str| async move {
        let stored = site.db.option(name).await;
        let stored = stored.map_err(|err| format!("cannot read {name}: {err}"))?;
        Ok::<_, String>(String::from_utf8_lossy(&stored.unwrap_or_default()).into_owned())
    };
    let stylesheet = read("stylesheet").await?;
    read("template")
        .await
        .map(|template| (stylesheet, template))
}

/// `wp_ajax_delete_theme()` where the site deletes with a password: the
/// JavaScript has none to send, so it is told where the confirmation is.
pub(super) fn theme_ajax(admin: &Admin, asked: &Asked) -> Response {
    let slug = asked.post("slug").map(Value::to_php_string);
    let slug: String = String::from_utf8_lossy(&slug.unwrap_or_default())
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        .collect();
    let message = if slug.is_empty() {
        "No theme specified.".to_string()
    } else if !admin.can("delete_themes") {
        "Sorry, you are not allowed to delete themes on this site.".to_string()
    } else {
        let nonce = PageSite::nonce(admin, &format!("delete-theme_{slug}"));
        let url = admin.admin_url(&format!(
            "themes.php?action=delete&stylesheet={slug}&_wpnonce={nonce}"
        ));
        format!(
            "Deleting a theme asks for your password again: <a href=\"{}\">continue to the confirmation</a>.",
            esc_html(url.as_bytes())
        )
    };
    let text = |value: &str| Value::String(value.as_bytes().to_vec());
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let data = Value::Array(vec![
        (key("delete"), text("theme")),
        (key("slug"), text(&slug)),
        (key("errorMessage"), text(&message)),
    ]);
    let body = Value::Array(vec![
        (key("success"), Value::Bool(false)),
        (key("data"), data),
    ]);
    ajax_text(StatusCode::OK, JSON, json_encode(&body).unwrap_or_default())
}
