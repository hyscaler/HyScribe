// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Dashboard's Events and News widget over `admin-ajax.php`, as PHP
//! answers it with requests to other hosts blocked (`WP_HTTP_BLOCK_EXTERNAL`),
//! as HyScribe's are while `HTTP_OUTBOUND` is off. With it on, the requests
//! are not ported.

use axum::http::StatusCode;
use axum::response::Response;
use hyscribe_admin::actions::Asked;
use hyscribe_admin::dashboard::{DashboardSite as _, NEWS_LOCALE, blocked, news_cache};
use hyscribe_admin::menu::MenuUser;
use hyscribe_phpser::{Value, json_encode, lookup};

use super::{Admin, HTML, JSON, ajax_save, ajax_text, not_ported, object};

/// The answer to a checked Events or News request, `None` for any other.
pub(super) fn read(admin: &Admin, asked: &Asked) -> Option<Response> {
    let action = asked.request("action").and_then(Value::as_bytes);
    match action.unwrap_or_default() {
        b"get-community-events" => Some(community_events(admin, asked)),
        b"dashboard-widgets" => Some(dashboard_widgets(admin, asked)),
        _ => None,
    }
}

/// `wp_ajax_get_community_events()`: `WP_Community_Events::get_events()`
/// answers the request's error, but from its cache, which only a location
/// the user saved names when no location is searched.
fn community_events(admin: &Admin, asked: &Asked) -> Response {
    let search = asked
        .post("location")
        .is_some_and(|search| !search.is_empty());
    let saved = admin
        .reads
        .user_option(admin.user.id, "community-events-location");
    if admin.site.fetch.is_some() || (!search && saved.is_some()) {
        return not_ported();
    }
    let error = blocked("https://api.wordpress.org/events/1.0/");
    let data = object(vec![("error", Value::String(error.into_bytes()))]);
    let json = object(vec![("success", Value::Bool(false)), ("data", data)]);
    ajax_text(StatusCode::OK, JSON, json_encode(&json).unwrap_or_default())
}

/// `wp_ajax_dashboard_widgets()`: the news of `wp_dashboard_primary()` from
/// the cache of the user's locale, else written to it by `ajax_save` for
/// [`NEWS_LOCALE`] only; nothing for another widget.
fn dashboard_widgets(admin: &Admin, asked: &Asked) -> Response {
    let widget = lookup(asked.get, "widget").and_then(Value::as_bytes);
    if widget != Some(b"dashboard_primary") {
        return ajax_text(StatusCode::OK, HTML, Vec::new());
    }
    let locale = admin.user_locale();
    if let Some(news) = admin.transient(&news_cache(&locale)) {
        return ajax_text(StatusCode::OK, HTML, news);
    }
    if admin.site.fetch.is_some() || locale != NEWS_LOCALE {
        return not_ported();
    }
    ajax_save(admin, asked)
}

#[cfg(test)]
mod tests;
