// SPDX-License-Identifier: AGPL-3.0-or-later

//! Front end URLs an extension answers (the SDK's `rewrite`): its hooks
//! fired where PHP fires them, and its answer sent as PHP sends it.

use std::collections::{BTreeMap, HashMap, HashSet};

use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use hyscribe_ext::Answer;
use hyscribe_render::site::Agent;

use crate::uploads::download::{Served, download};
use crate::{Site, redirect, rewrite};

/// The query vars the active extensions added (`query_vars`), and those
/// of their post types and taxonomies.
pub(crate) fn query_vars(site: &Site) -> HashSet<String> {
    let running = site.running.as_ref();
    running
        .into_iter()
        .flat_map(|running| running.request.query_vars())
        .chain(site.rewriter.type_query_vars().cloned())
        .collect()
}

/// `wp_is_json_request()` and `$is_IE` of a request's headers; the browser as
/// `wp-includes/vars.php` tells it, in its order.
pub(crate) fn agent(headers: &HeaderMap) -> Agent {
    let agent = headers.get(header::USER_AGENT).map(HeaderValue::as_bytes);
    let agent = String::from_utf8_lossy(agent.unwrap_or_default());
    let has = |name: &str| agent.contains(name);
    let lower = agent.to_ascii_lowercase();
    let other = ["Lynx", "Edg", "Opera", "OPR/"].into_iter().any(has);
    let ie = if other {
        false
    } else if lower.contains("chrome") {
        lower.contains("chromeframe")
    } else {
        let windows = (has("MSIE") || has("Trident")) && has("Win");
        !lower.contains("safari") && (windows || (has("MSIE") && has("Mac")))
    };
    Agent {
        json: crate::preview_nonce::json_request(headers),
        ie,
    }
}

/// Gives `get_query_var()` the request's query vars, as `WP::parse_request()`
/// fills the main query's before any hook of the page fires.
pub(crate) fn set_query_vars(
    site: &Site,
    query: &HashMap<String, String>,
    added: &HashSet<String>,
) {
    let Some(running) = site.running.as_ref() else {
        return;
    };
    let vars: BTreeMap<String, String> = query
        .iter()
        .filter(|(name, _)| rewrite::is_query_var(name) || added.contains(name.as_str()))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    running.request.set_query_vars(vars);
}

/// Fires the extensions' callbacks on `hook` in `priorities`; what they
/// answered.
pub(crate) fn fire(site: &Site, hook: &str, priorities: (i32, i32)) -> Option<Answer> {
    let running = site.running.as_ref().filter(|r| r.request.attached(hook))?;
    tokio::task::block_in_place(|| running.request.action_between(hook, &[], priorities));
    running.request.answer()
}

/// The response that ends the request on `hook`, fired in every priority,
/// when an extension's callback ended it there.
pub(crate) fn ended(site: &Site, hook: &str, headers: &HeaderMap) -> Option<Response> {
    ended_between(site, hook, (i32::MIN, i32::MAX), headers)
}

/// The same for the callbacks of `priorities` only.
pub(crate) fn ended_between(
    site: &Site,
    hook: &str,
    priorities: (i32, i32),
    headers: &HeaderMap,
) -> Option<Response> {
    let answer = fire(site, hook, priorities)?;
    response(site, answer, Vec::new(), headers).map(crate::sending::answered)
}

/// Whether an extension may send header `name`: those of a REST answer
/// but the location, which a redirect sends, and the type and `Pragma`.
fn sendable(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    matches!(name.as_str(), "content-type" | "pragma")
        || (name != "location" && hyscribe_rest::settable(&name))
}

/// An ending answer's response, its headers replacing core's `sent` of
/// their name as `header()` does; None for the 404 page.
pub(crate) fn response(
    site: &Site,
    answer: Answer,
    sent: Vec<(HeaderName, String)>,
    headers: &HeaderMap,
) -> Option<Response> {
    let (status, own, body): (u16, Vec<(String, String)>, Vec<u8>) = match answer {
        // Sent as WooCommerce sends a download, on `init`, before core's headers.
        Answer::File(path, filename, kind, inline, opened) => {
            let served = Served {
                path: &path,
                filename: &filename,
                kind: kind.as_deref(),
                inline,
            };
            let unfiltered = site.running.as_ref().is_some_and(|running| {
                tokio::task::block_in_place(|| running.viewer.allows(site, "unfiltered_html"))
            });
            let range = crate::extensions::sent_headers(headers)
                .into_iter()
                .find(|(name, _)| name == "range")
                .and_then(|(_, value)| String::from_utf8(value).ok());
            return Some(download(
                &served,
                Some(opened),
                range.as_deref(),
                unfiltered,
            ));
        }
        Answer::Sent(status, own, body) => {
            let own = own.into_iter().filter(|(name, _)| sendable(name));
            (status, own.collect(), body)
        }
        Answer::Redirect(location, status, by, approved) => {
            let fallback = format!("{}/hs-admin/", site.option("siteurl"));
            let location = match approved {
                true => {
                    String::from_utf8_lossy(&redirect::wp_sanitize_redirect(location.as_bytes()))
                        .into_owned()
                }
                false => redirect::wp_safe_redirect(site, location.as_bytes(), &fallback),
            };
            match location.is_empty() {
                true => (200, Vec::new(), Vec::new()),
                false => {
                    let own = vec![("X-Redirect-By".into(), by), ("Location".into(), location)];
                    (status, own, Vec::new())
                }
            }
        }
        Answer::NotFound | Answer::Died(..) => return None,
    };
    let html = (header::CONTENT_TYPE, "text/html; charset=UTF-8".to_string());
    let core = std::iter::once(html).chain(sent);
    let core = core.map(|(name, value)| (name.as_str().to_string(), value));
    let mut headers = HeaderMap::new();
    for (name, value) in core.chain(own) {
        let name = HeaderName::try_from(name);
        if let (Ok(name), Ok(value)) = (name, HeaderValue::try_from(value)) {
            headers.insert(name, value);
        }
    }
    let status = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
    Some((status, headers, body).into_response())
}

#[cfg(test)]
mod tests;
