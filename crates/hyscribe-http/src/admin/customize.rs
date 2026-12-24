// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Customizer's screen (`customize.php`, ADR 0037): who is let in, which
//! arguments end the request before the page is built, and the page.

mod controls;
mod env;
mod model;
mod own;

use hyscribe_admin::admin_bar::{BarSite, Browser};
use hyscribe_admin::customize::{Frame, page};
use hyscribe_admin::menu::MenuUser;
use hyscribe_admin::page::{PageSite, REMOVABLE, Request};
use hyscribe_admin::posts::{Answer, PostsSite};
use hyscribe_phpser::{Value, parse_str, remove_query_arg};
use hyscribe_render::date::format_unix;

use self::env::Env;
use self::model::Inputs;
use super::Admin;

/// `wp_die()`'s message for a user without `customize`.
const REFUSED: &str = "<h1>You need a higher level of permission.</h1><p>Sorry, you are not allowed to customize this site.</p>";

/// The screen's answer: a refusal for a user who cannot customize, then for
/// a `changeset_uuid` that is none, else the page; none where it shows
/// something that is not ported.
pub(super) fn customize(admin: &Admin, query: &str, request: &Request) -> Option<Answer> {
    if !MenuUser::can(admin, "customize") {
        return Some(Answer::Denied(REFUSED));
    }
    let get = parse_str(query.as_bytes());
    let uuid = match get.get_str("changeset_uuid") {
        None => None,
        Some(Value::String(bytes)) => Some(hyscribe_kses::sanitize_key(bytes)),
        Some(_) => Some(String::new()),
    };
    if uuid.as_deref().is_some_and(|uuid| !is_uuid(uuid)) {
        return Some(Answer::Died("Invalid changeset UUID"));
    }
    // A theme to preview and an existing changeset are not ported.
    if get.get_str("theme").is_some() {
        return None;
    }
    // Where PHP's manager fires it, on the screen's own request.
    if let Some(running) = &admin.site.running {
        tokio::task::block_in_place(|| running.request.action("customize_register", &[]));
    }
    let env: &dyn Env = admin;
    let home = env.home_url();
    let preview = match get.get_str("url") {
        None => home.clone(),
        Some(Value::String(url)) => validated(admin, &sanitized(url), &home),
        Some(_) => return None,
    };
    let returned = match get.get_str("return") {
        Some(Value::String(url)) if !url.is_empty() => {
            let clean = remove_query_arg(&REMOVABLE, url);
            validated(admin, &sanitized(&clean), "")
        }
        _ => String::new(),
    };
    let return_url = if !returned.is_empty() {
        returned
    } else {
        let referer = hyscribe_admin::comments::CommentEditSite::referer(admin)
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
        match referer {
            Some(referer) if !excluded(&referer) => referer,
            _ => preview.clone(),
        }
    };
    let (zone, now) = PostsSite::clock(admin);
    let browser: &Browser = request.browser;
    let ios = browser.is_mobile() && {
        let agent = String::from_utf8_lossy(browser.user_agent);
        ["iPad", "iPod", "iPhone"]
            .iter()
            .any(|device| agent.contains(device))
    };
    let inputs = Inputs {
        uuid: uuid.unwrap_or_else(|| hyscribe_auth::wp_generate_uuid4().unwrap_or_default()),
        preview_url: preview,
        return_url,
        autofocus: autofocus(&get),
        date: format_unix("Y-m-d H:i:s", now, zone),
        millis: now * 1000,
        mobile: browser.is_mobile(),
        ios,
    };
    let pane = model::pane(env, &inputs)?;
    let frame = Frame {
        return_url: &inputs.return_url,
        blogname: &BarSite::blogname(admin),
        block_theme: hyscribe_admin::page::has_block_theme(admin),
        embed_responsive: true,
        ios,
        theme_active: true,
        title_template: "Customize: %s",
        enqueues: &pane.enqueues,
        header_templates: pane.header_templates,
        pane: &pane.script,
    };
    let _ = PageSite::stylesheet(admin);
    Some(Answer::Page(page(admin, browser, &frame)))
}

/// `wp_validate_redirect( sanitize_url( $url ), $fallback )`.
fn validated(admin: &Admin, url: &[u8], fallback: &str) -> String {
    let valid = hyscribe_admin::profile::ProfileSite::validate_redirect(admin, url, fallback);
    String::from_utf8_lossy(&valid).into_owned()
}

fn sanitized(url: &[u8]) -> Vec<u8> {
    hyscribe_kses::esc_url_raw(url)
}

/// Whether the page that sent the user is the Customizer's own or the
/// login: it is not a place to return to.
fn excluded(referer: &str) -> bool {
    let path = referer.split(['?', '#']).next().unwrap_or_default();
    let base = path.rsplit('/').next().unwrap_or_default();
    matches!(
        base,
        "customize.php" | "customize" | "wp-login.php" | "hs-login"
    )
}

/// `$_GET['autofocus']`: what it holds for `panel`, `section` and
/// `control`, a value that is no string as an empty one.
fn autofocus(get: &Value) -> Vec<(&'static str, String)> {
    let Some(focus) = get.get_str("autofocus") else {
        return Vec::new();
    };
    ["panel", "section", "control"]
        .into_iter()
        .filter_map(|key| {
            let value = focus.get_str(key)?;
            Some((
                key,
                String::from_utf8_lossy(value.as_bytes().unwrap_or_default()).into_owned(),
            ))
        })
        .collect()
}

/// `wp_is_uuid( $uuid )`: 8, 4, 4, 4 and 12 hexadecimal digits joined by `-`.
fn is_uuid(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(group, len)| group.len() == len && group.bytes().all(|b| b.is_ascii_hexdigit()))
}

#[cfg(test)]
mod tests;
