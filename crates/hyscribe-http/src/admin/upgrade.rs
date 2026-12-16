// SPDX-License-Identifier: AGPL-3.0-or-later

//! The database upgrade in hs-admin (OQ-98, ADR 0003's 2026-12-11
//! amendment): what `wp-admin/admin.php` does on a site whose `db_version`
//! is not 7.2's (the redirect to `upgrade`, or after an upgrade the
//! `db_upgraded` flush), and `wp-admin/upgrade.php`'s page and its steps.
//! The page runs for anyone, as PHP's does: the upgrade it runs is the same
//! one for every caller and changes nothing a request chooses.

use axum::http::StatusCode;
use axum::response::Response;
use hyscribe_admin::assets::{Assets, Urls};
use hyscribe_db::{DB_VERSION, Write};
use hyscribe_kses::{esc_url, esc_url_raw};
use hyscribe_phpser::{Key, Value, lookup, stripslashes, urlencode};
use hyscribe_write::Error;
use hyscribe_write::options::{delete_site_transient, get_option, update_option};
use hyscribe_write::upgrade::upgrade;
use tokio::runtime::Handle;

use super::saves::options::flush_rewrite_rules;
use super::{Asking, HTML, not_ported, redirect};
use crate::Site;
use crate::login::{LoginReads, nocache, response};

/// The screen's path.
pub(super) const PATH: &str = "/hs-admin/upgrade";

/// Whether `site`'s database is not at 7.2's version (`$wp_db_version`).
pub(super) fn needed(site: &Site) -> bool {
    site.options
        .get("db_version")
        .and_then(|version| std::str::from_utf8(version).ok())
        .and_then(|version| version.trim().parse::<u64>().ok())
        != Some(DB_VERSION)
}

/// Whether the `db_upgraded` option is set: the next admin page flushes.
pub(crate) fn upgraded(site: &Site) -> bool {
    site.options
        .get("db_upgraded")
        .is_some_and(|value| !hyscribe_phpser::is_empty_string(value))
}

/// `wp-admin/admin.php`'s redirect of a request that posts nothing, to the
/// upgrade screen with the request's own address as `_wp_http_referer`.
pub(super) fn gate(site: &Site, asking: &Asking) -> Option<Response> {
    let posted = asking
        .form
        .and_then(Value::as_array)
        .is_some_and(|form| !form.is_empty());
    if asking.post && posted || !needed(site) {
        return None;
    }
    let address = urlencode(asking.request_uri.as_bytes());
    let to = format!(
        "{}{PATH}?_wp_http_referer={}",
        site.option("siteurl"),
        String::from_utf8_lossy(&address)
    );
    Some(redirect(nocache(), to.as_bytes()))
}

/// What `admin.php` does on the first admin page after an upgrade, in one
/// action: the rewrite rules flushed and `db_upgraded` set to an empty string,
/// autoloaded. The site is as it was when the write cannot be made.
pub(crate) async fn next_load(site: Site) -> Site {
    let Some(writer) = site.writer.as_ref().filter(|_| upgraded(&site)) else {
        return site;
    };
    let ran = async {
        let Ok(mut write) = writer.begin().await else {
            return false;
        };
        let done = flushed(&mut write).await.is_ok();
        done && write.commit().await.is_ok()
    };
    match ran.await {
        true => site.reloaded().await.unwrap_or(site),
        false => site,
    }
}

async fn flushed(write: &mut Write<'_>) -> Result<(), Error> {
    flush_rewrite_rules(write).await?;
    let empty = Value::String(Vec::new());
    update_option(
        write,
        "db_upgraded",
        &empty,
        Some(hyscribe_write::options::Autoload::On),
    )
    .await?;
    hyscribe_write::actions::do_action(write, "after_db_upgrade", Vec::new());
    Ok(())
}

/// `wp-admin/upgrade.php`.
pub(super) fn screen(
    site: &Site,
    reads: &LoginReads<'_>,
    asking: &Asking,
    get: &[(Key, Value)],
) -> Response {
    let step = lookup(get, "step").map(Value::to_php_string);
    let step = step.unwrap_or_else(|| b"0".to_vec());
    let Some(writer) = site.writer.as_ref() else {
        return not_ported();
    };
    let run = async |doing: bool| -> Result<(), Error> {
        let mut write = writer.begin().await?;
        view(&mut write, doing).await?;
        write.commit().await.map_err(Error::from)
    };
    let steps = step.as_slice();
    let number = Value::String(step.clone()).to_int();
    let was_current = !needed(site);
    // `step=upgrade_db` and step 1 upgrade; `wp_upgrade()` does nothing for
    // a site that is current.
    let doing = steps == b"upgrade_db" || number == 1;
    let done = Handle::current().block_on(run(doing));
    if let Err(err) = done {
        return crate::html(crate::database_error(site, &format!("{err:?}")));
    }
    let mut headers = nocache();
    headers.push((axum::http::header::CONTENT_TYPE, HTML.to_string()));
    if steps == b"upgrade_db" {
        return response(StatusCode::OK, headers, b"0".to_vec());
    }
    let content = if was_current {
        no_update(site)
    } else if number == 1 {
        complete(site, get)
    } else if number == 0 {
        required(site, asking, get)
    } else {
        String::new()
    };
    response(StatusCode::OK, headers, page(reads, &content).into_bytes())
}

/// What a view of the screen writes: `delete_site_transient( 'update_core' )`
/// every time, and the upgrade when `doing` and the site is not current.
async fn view(write: &mut Write<'_>, doing: bool) -> Result<(), Error> {
    delete_site_transient(write, "update_core").await?;
    let version = get_option(write, "db_version").await?.to_int();
    if doing && version != i64::try_from(DB_VERSION).unwrap_or_default() {
        upgrade(write, crate::now()).await?;
    }
    Ok(())
}

/// The page around a step's `content`.
fn page(reads: &LoginReads<'_>, content: &str) -> String {
    let mut assets = Assets::new();
    assets.enqueue_style("install");
    let mut styles =
        String::from_utf8_lossy(&assets.print_admin_styles(reads as &dyn Urls)).into_owned();
    styles.push_str(&hyscribe_admin::admin_bar::install_style(&|path| {
        reads.admin_url(path)
    }));
    format!(
        "<!DOCTYPE html>\n<html lang=\"en-US\">\n<head>\n\t<meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\" />\n\t<meta http-equiv=\"Content-Type\" content=\"text/html; charset=UTF-8\" />\n\t<meta name=\"robots\" content=\"noindex,nofollow\" />\n\t<title>HyScribe &rsaquo; Update</title>\n\t{styles}</head>\n<body class=\"wp-core-ui admin-color-hyscribe\">\n<p id=\"logo\">HyScribe</p>\n\n{content}</body>\n</html>\n"
    )
}

/// "No Update Required".
fn no_update(site: &Site) -> String {
    let home = String::from_utf8_lossy(&esc_url(site.option("home").as_bytes())).into_owned();
    format!(
        "\n<h1>No Update Required</h1>\n<p>Your HyScribe database is already up to date!</p>\n<p class=\"step\"><a class=\"button button-large\" href=\"{home}/\">Continue</a></p>\n\n\t"
    )
}

/// Step 0, "Database Update Required", with the way back.
fn required(site: &Site, asking: &Asking, get: &[(Key, Value)]) -> String {
    let back = referer(site, asking, get)
        .map(|url| urlencode(&esc_url_raw(&url)))
        .unwrap_or_default();
    format!(
        "\t<h1>Database Update Required</h1>\n<p>HyScribe has been updated! Next and final step is to update your database to the newest version.</p>\n<p>The database update process may take a little while, so please be patient.</p>\n<p class=\"step\"><a class=\"button button-large button-primary\" href=\"upgrade?step=1&amp;backto={}\">Update HyScribe Database</a></p>\n\t\t\t",
        String::from_utf8_lossy(&back)
    )
}

/// Step 1, "Update Complete", with `backto` made safe.
fn complete(site: &Site, get: &[(Key, Value)]) -> String {
    let home = site.option("home");
    let fallback = format!("{home}/");
    let backto = lookup(get, "backto").map(Value::to_php_string);
    let backto = match backto.filter(|backto| !backto.is_empty()) {
        Some(backto) => {
            let decoded = hyscribe_phpser::urldecode(&backto);
            stripslashes(&decoded)
        }
        None => fallback.clone().into_bytes(),
    };
    let backto = esc_url(&backto);
    let host = hyscribe_kses::url_host(home.as_bytes()).unwrap_or_default();
    let backto = crate::redirect::wp_validate_redirect(&backto, &host, fallback.as_bytes(), "");
    let backto = esc_url(&backto);
    format!(
        "\t<h1>Update Complete</h1>\n\t<p>Your HyScribe database has been successfully updated!</p>\n\t<p class=\"step\"><a class=\"button button-large\" href=\"{}\">Continue</a></p>\n\t\t\t",
        String::from_utf8_lossy(&backto)
    )
}

/// `wp_get_referer()`: `_wp_http_referer`, else the `Referer` header, when it
/// is not this request's address and passes `wp_validate_redirect()`.
fn referer(site: &Site, asking: &Asking, get: &[(Key, Value)]) -> Option<Vec<u8>> {
    let sent = lookup(get, "_wp_http_referer")
        .map(Value::to_php_string)
        .or_else(|| {
            asking
                .headers
                .get(axum::http::header::REFERER)
                .map(|value| value.as_bytes().to_vec())
        })
        .filter(|sent| !sent.is_empty())?;
    let home = site.home.trim_end_matches('/');
    let here = format!("{home}{}", asking.request_uri);
    if sent == asking.request_uri.as_bytes() || sent == here.as_bytes() {
        return None;
    }
    let host = hyscribe_kses::url_host(site.home.as_bytes()).unwrap_or_default();
    let valid = crate::redirect::wp_validate_redirect(&sent, &host, b"", "");
    (!valid.is_empty()).then_some(valid)
}

/// Whether `path` is the upgrade screen.
pub(super) fn is(path: &str) -> bool {
    path == PATH
}

#[cfg(test)]
mod tests;
