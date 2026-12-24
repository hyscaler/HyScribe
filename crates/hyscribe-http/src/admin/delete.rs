// SPDX-License-Identifier: AGPL-3.0-or-later

//! Deleting plugins from the Plugins screen with `EXTENSION_BROWSER_INSTALL`
//! (ADR 0024's 2026-12-24 amendment): `plugins.php?action=delete-selected`
//! as PHP runs it, with the user's password asked at the confirmation and
//! the extension's `uninstall` run as `hyscribe plugin delete` runs it.

use std::net::IpAddr;

use axum::response::Response;
use hyscribe_admin::actions::{self, Asked};
use hyscribe_admin::admin_bar::BarSite;
use hyscribe_admin::page::Request;
use hyscribe_admin::plugin_delete::{Confirm, confirmation};
use hyscribe_admin::plugins::{Plugin, invalid_path, option_array};
use hyscribe_admin::posts::{Answer, PostsSite};
use hyscribe_kses::esc_html;
use hyscribe_phpser::{Value, urlencode};
use tokio::runtime::Handle;

use super::{Admin, install::password_matches, served};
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

/// Deleting the plugins checked: the confirmation first, then, on its form
/// with the user's password, each extension's `uninstall` and removal. The
/// plugins that are active, not installed or named by a path that climbs
/// are left out, as PHP leaves them out or sends the user back.
pub(super) fn plugins(
    admin: &Admin,
    install: &BrowserInstall,
    (asked, post): (&Asked, bool),
    request: &Request,
    client: Option<IpAddr>,
) -> Response {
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
    let (listing, _) = admin.site.installed_plugins(admin.reads.now);
    let present: Vec<(&Plugin, bool)> = files
        .iter()
        .filter_map(|file| {
            let plugin = listing.iter().find(|plugin| &plugin.file == file)?;
            let runtime = admin.site.extensions.as_deref()?;
            let found = hyscribe_ext::installed::find(runtime.plugins(), file)?;
            let data = hyscribe_ext::manifest::since(
                &found.manifest.sdk,
                hyscribe_ext::manifest::DATABASE,
            );
            Some((plugin, data))
        })
        .collect();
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
        return asking(Some(WRONG_PASSWORD));
    }
    for (plugin, _) in &present {
        let gone = Handle::current().block_on(delete_one(admin, install, &plugin.file));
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
async fn delete_one(admin: &Admin<'_>, install: &BrowserInstall, file: &str) -> Result<(), String> {
    let site = admin.site;
    let runtime = site
        .extensions
        .as_deref()
        .ok_or("no extension is running")?;
    let found =
        hyscribe_ext::installed::find(runtime.plugins(), file).ok_or("it is not installed")?;
    let id = found.manifest.id.clone();
    let folders = (install.home.join("plugins"), install.home.join("packages"));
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
async fn active_now(site: &crate::Site) -> Result<Vec<String>, String> {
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

/// Whether the request is `plugins.php`'s deletion, which the site answers
/// itself while the switch is on.
pub(super) fn is_deletion(asked: &Asked) -> bool {
    actions::deletes_plugins(asked)
}
