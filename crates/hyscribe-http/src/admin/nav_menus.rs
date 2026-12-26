// SPDX-License-Identifier: AGPL-3.0-or-later

//! `nav-menus.php`: an action, once checked, runs before the screen, which
//! reads what it left; and the Ajax reads of its boxes.

use axum::http::StatusCode;
use axum::response::Response;
use hyscribe_admin::actions::{self, Asked};
use hyscribe_admin::admin_bar::{BarSite, Browser};
use hyscribe_admin::nav_menus::{Done, Shown, metabox, quick_search, refused as refusal, view};
use hyscribe_admin::page::{self, REMOVABLE};
use hyscribe_db::{DbError, Write};
use hyscribe_phpser::{
    Key, Value, json_encode, nav_menu_data_sets, remove_query_arg, wp_expand_nav_menu_post_data,
};
use hyscribe_write::Error;
use hyscribe_write::menus::delete_orphaned_menu_items;
use tokio::runtime::Handle;

use super::saves::nav_menus::{Outcome, handler};
use super::saves::screen::update_user_meta;
use super::saves::{self, dashboard::context};
use super::{
    Admin, HTML, JSON, LoginSite as _, READ_ONLY, ajax_text, denied, failed, refused,
    screen_headers, served, views,
};
use crate::Site;
use crate::login::LoginReads;

/// A request for the screen.
pub(super) struct Request<'a> {
    pub(super) asked: &'a Asked<'a>,
    /// `$_GET`.
    pub(super) get: &'a Value,
    pub(super) cookies: &'a [(Vec<u8>, Vec<u8>)],
    /// The scheme and host asked.
    pub(super) origin: &'a str,
    pub(super) host: &'a str,
    /// `$_SERVER['REQUEST_URI']`, slashed.
    pub(super) uri: &'a str,
    pub(super) query: &'a str,
    pub(super) browser: &'a Browser<'a>,
}

/// The screen, after the request's action.
pub(super) fn answer(admin: &Admin, request: &Request) -> Response {
    if let Some(refusal) = refusal(admin) {
        return served(admin, refusal);
    }
    let asked = request.asked;
    let action = asked.request("action").map(Value::to_php_string);
    let action = action.unwrap_or_default();
    let registered = saves::Acting::registered_menus(admin);
    if action == b"locations" && registered.is_empty() {
        let to = BarSite::admin_url(admin, "nav-menus.php");
        return super::redirect(screen_headers(), to.as_bytes());
    }
    let saves = nav_menu_data_sets(asked.post, "menu-locations");
    if let Err(refusal) = actions::nav_menus(admin, asked, &action, saves) {
        return refused(admin.reads.public(), refusal);
    }
    // The form is spread into `$_POST` only past the nonce; `$_REQUEST` keeps
    // what was sent.
    let form = wp_expand_nav_menu_post_data(asked.post);
    let posted = Asked {
        form: Some(&form),
        ..*asked
    };
    // An extension's callbacks read its own fields of the items from `$_POST`.
    let running = admin.site.running.iter();
    running.for_each(|running| running.superglobals.set_post(Value::Array(form.clone())));
    let Some(handler) = handler(&action, &posted) else {
        let selected = asked.request("menu").map_or(0, Value::to_int);
        let done = Done {
            selected,
            ..Done::default()
        };
        return shown(admin, admin.site, request, done);
    };
    let Some(writer) = &admin.site.writer else {
        return denied(admin, READ_ONLY);
    };
    let runtime = Handle::current();
    // `$_REQUEST['menu']` is the form's own, not `nav-menu-data`'s.
    let acted = async { saves::act(writer.begin().await, handler, &posted, admin).await };
    match runtime.block_on(acted) {
        Err(err) => failed(admin, err),
        Ok(Outcome::Redirect(to)) => super::redirect(screen_headers(), to.as_bytes()),
        Ok(Outcome::Screen(done)) => {
            // The callbacks of the response read the mods the save wrote.
            admin
                .site
                .running
                .iter()
                .for_each(|running| running.theme.forget_mods());
            let site = runtime.block_on(admin.site.reloaded());
            shown(admin, site.as_ref().unwrap_or(admin.site), request, done)
        }
    }
}

/// The screen over `site` as the action left it, for the user of `admin`,
/// with what its view keeps.
fn shown(admin: &Admin, site: &Site, request: &Request, done: Done) -> Response {
    let mut reads = LoginReads::new(site, Handle::current(), admin.reads.now);
    reads.act_as(admin.user.id, admin.reads.session_token().to_vec());
    let mut fresh = Admin::reading(&reads, site, admin.user.clone());
    fresh.settings.clone_from(&admin.settings);
    fresh.uri.clone_from(&admin.uri);
    fresh.shared.clone_from(&admin.shared);
    let view = match view(&fresh, request.asked, done) {
        Shown::Redirect(to) => return super::redirect(screen_headers(), to.as_bytes()),
        Shown::View(view) => view,
    };
    let url = format!("{}{}", request.origin, request.uri);
    let canonical = remove_query_arg(&REMOVABLE, url.as_bytes());
    let canonical = saves::text(&canonical);
    let frame = page::Request {
        canonical: &canonical,
        origin: request.origin,
        uri: request.uri,
        browser: request.browser,
    };
    let render = |admin: &Admin| served(admin, view.page(admin, request.asked, &frame));
    let answer = match &site.writer {
        None => render(&fresh),
        Some(writer) => {
            let meta = view.user_meta(&fresh);
            let kept = Handle::current()
                .block_on(async { keep(writer.begin().await, &fresh, &meta).await });
            if let Err(err) = kept {
                return failed(&fresh, err);
            }
            let asked = ("/hs-admin/nav-menus", request.query, request.host);
            let now = fresh.reads.now;
            let plan = views::plan(
                &mut fresh,
                request.cookies,
                asked,
                (request.get, request.browser),
                now,
            );
            views::viewed(&mut fresh, writer, plan, &render)
        }
    };
    match reads.reads.finish() {
        Ok(()) => answer,
        Err(err) => crate::html(crate::database_error(site, &err)),
    }
}

/// What a view of the screen writes, in `write` once begun: the user's
/// `meta`, and the items never saved to a menu deleted once old.
async fn keep(
    write: Result<Write<'_>, DbError>,
    admin: &Admin<'_>,
    meta: &[(&str, Value)],
) -> Result<(), Error> {
    let mut write = write?;
    let site = admin.site;
    let ctx = context(
        admin.user.id,
        &site.home,
        &site.option("siteurl"),
        site.constants,
    );
    for (key, value) in meta {
        update_user_meta(&mut write, admin.user.id, key, value).await?;
    }
    delete_orphaned_menu_items(&mut write, &ctx).await?;
    write.commit().await.map_err(Error::from)
}

/// The items the Customizer's panel adds to a menu, listed or searched for.
fn items(admin: &Admin, asked: &Asked, search: bool) -> Response {
    let Some(answer) = super::customize::menu_items(admin, asked, search) else {
        return ajax_text(StatusCode::NOT_IMPLEMENTED, HTML, Vec::new());
    };
    let (success, data) = match answer {
        Ok(data) => (true, data),
        Err(data) => (false, data),
    };
    let name = |name: &str| Key::String(name.as_bytes().to_vec());
    let body = Value::Array(vec![
        (name("success"), Value::Bool(success)),
        (name("data"), data),
    ]);
    let json = json_encode(&body).unwrap_or_default();
    ajax_text(StatusCode::OK, JSON, json)
}

/// The answer to an Ajax read of the screen's boxes, past its checks.
pub(super) fn read(admin: &Admin, asked: &Asked, action: &[u8]) -> Option<Response> {
    let body = match action {
        b"menu-get-metabox" => metabox(admin, asked),
        b"menu-quick-search" => quick_search(admin, asked).into_bytes(),
        b"load-available-menu-items-customizer" => return Some(items(admin, asked, false)),
        b"search-available-menu-items-customizer" => return Some(items(admin, asked, true)),
        _ => return None,
    };
    Some(ajax_text(StatusCode::OK, HTML, body))
}

#[cfg(test)]
mod tests;
