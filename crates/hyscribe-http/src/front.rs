// SPDX-License-Identifier: AGPL-3.0-or-later

//! Front end URLs an extension answers (the SDK's `rewrite`): its query
//! vars among the request's, its callbacks on `parse_request` and
//! `template_redirect` fired where PHP fires them around core's work, and
//! the answer they give sent as PHP sends it.

use std::collections::{BTreeMap, HashMap};

use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use hyscribe_ext::Answer;

use crate::{Site, redirect, rewrite};

/// The query vars the active extensions added (`query_vars`).
pub(crate) fn query_vars(site: &Site) -> Vec<String> {
    let running = site.running.as_ref();
    running
        .map(|running| running.request.query_vars())
        .unwrap_or_default()
}

/// Fires the extensions' callbacks on `hook` whose priority is in
/// `priorities` over the request's query vars, which `get_query_var()`
/// answers: what they answered, if anything.
pub(crate) fn fire(
    site: &Site,
    hook: &str,
    query: &HashMap<String, String>,
    priorities: (i32, i32),
) -> Option<Answer> {
    let running = site.running.as_ref().filter(|r| r.request.attached(hook))?;
    let added = running.request.query_vars();
    let vars: BTreeMap<String, String> = query
        .iter()
        .filter(|(name, _)| rewrite::is_query_var(name) || added.contains(name))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    running.request.set_query_vars(vars);
    tokio::task::block_in_place(|| running.request.action_between(hook, &[], priorities));
    running.request.answer()
}

/// Whether an extension may send header `name`: those of a REST answer
/// but the location, which a redirect sends, and the type and `Pragma`.
fn sendable(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    matches!(name.as_str(), "content-type" | "pragma")
        || (name != "location" && hyscribe_rest::settable(&name))
}

/// The response of an answer that ends the request, over the headers
/// core `sent` before it: `respond`'s status, headers and body, each
/// header replacing one of its name, as `header()` does; or the redirect
/// of `wp_safe_redirect()`, kept on the site's host, which sends nothing
/// for a location that comes out empty. None for the 404 page.
pub(crate) fn response(
    site: &Site,
    answer: Answer,
    sent: Vec<(HeaderName, String)>,
) -> Option<Response> {
    let (status, own, body): (u16, Vec<(String, String)>, Vec<u8>) = match answer {
        Answer::Sent(status, own, body) => {
            let own = own.into_iter().filter(|(name, _)| sendable(name));
            (status, own.collect(), body)
        }
        Answer::Redirect(location, status, by) => {
            let fallback = format!("{}/hs-admin/", site.option("siteurl"));
            let location = redirect::wp_safe_redirect(site, location.as_bytes(), &fallback);
            match location.is_empty() {
                true => (200, Vec::new(), Vec::new()),
                false => {
                    let own = vec![("X-Redirect-By".into(), by), ("Location".into(), location)];
                    (status, own, Vec::new())
                }
            }
        }
        Answer::NotFound => return None,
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
