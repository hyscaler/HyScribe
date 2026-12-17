// SPDX-License-Identifier: AGPL-3.0-or-later

//! What the extensions send with a request's answer (the SDK's `headers`):
//! their cookies and headers, over core's. An answer made for one visitor
//! leaves here `private, no-store`, so neither the page cache (ADR 0027)
//! nor a cache in front keeps it.

use axum::http::{HeaderMap, HeaderName, HeaderValue, header};
use axum::response::Response;
use hyscribe_ext::{Cookie, Header};
use hyscribe_phpser::{Key, Value};

use crate::extensions::Running;
use crate::{Site, login};

/// The headers that say how long caches keep an answer.
pub(crate) const CACHING: [HeaderName; 3] =
    [header::CACHE_CONTROL, header::EXPIRES, header::PRAGMA];

/// Whether `headers` keep the answer to its visitor: `private` or
/// `no-store`, whole directives, and nothing for shared caches beside them.
fn kept(headers: &HeaderMap) -> bool {
    let mut own = false;
    for value in headers.get_all(header::CACHE_CONTROL) {
        let value = value.to_str().unwrap_or("public").to_ascii_lowercase();
        for directive in value.split(',').map(str::trim) {
            if directive == "public" || directive.starts_with("s-maxage") {
                return false;
            }
            own |= directive == "private" || directive == "no-store";
        }
    }
    own
}

/// `nocache_headers()` over `headers`.
fn nocache(headers: &mut HeaderMap) {
    headers.remove(header::LAST_MODIFIED);
    close(headers);
}

/// The headers `nocache_headers()` sends, over `headers`, a feed's
/// `Last-Modified` left as `WP::send_headers()` leaves it.
pub(crate) fn close(headers: &mut HeaderMap) {
    for (name, value) in login::nocache() {
        if let Ok(value) = HeaderValue::try_from(value) {
            headers.insert(name, value);
        }
    }
}

/// The headers of an extension's own answer, sent after `send_headers`'s,
/// so they stand.
#[derive(Clone, Default)]
struct Own(Vec<HeaderName>);

/// `response`, an extension's own answer, not cached when the request is
/// `identified` by a cookie of WordPress's, unless it says so itself.
pub(crate) fn answered(mut response: Response, identified: bool) -> Response {
    if identified && !kept(response.headers()) {
        nocache(response.headers_mut());
    }
    let own = Own(response.headers().keys().cloned().collect());
    response.extensions_mut().insert(own);
    response
}

/// `response` with the cookies and headers the request's extensions send;
/// `identified` as [`answered`] takes it.
pub(crate) fn finished(
    site: &Site,
    running: &Running,
    identified: bool,
    mut response: Response,
) -> Response {
    let sending = running.request.sending();
    let own = response.extensions_mut().remove().unwrap_or(Own::default());
    let headers = response.headers_mut();
    for header in sending.headers {
        match header {
            Header::Nocache => nocache(headers),
            Header::Named(name, _) if own.0.iter().any(|known| known == name.as_str()) => {}
            Header::Named(name, value) => put(headers, (&name, value), identified),
        }
    }
    let cookies = sending.cookies.iter().map(|cookie| set(site, cookie));
    for cookie in cookies.filter_map(|cookie| HeaderValue::try_from(cookie).ok()) {
        headers.append(header::SET_COOKIE, cookie);
    }
    if sending.personal && !kept(headers) {
        nocache(headers);
    }
    response
}

/// `header( "$name: $value" )`, but a caching header never opens an answer
/// that is one visitor's, and `Vary` adds to what core's says.
fn put(headers: &mut HeaderMap, (name, value): (&str, String), identified: bool) {
    let parsed = HeaderName::try_from(name).ok();
    let Some((name, value)) = parsed.zip(HeaderValue::try_from(value).ok()) else {
        return;
    };
    if name == header::VARY {
        headers.append(name, value);
        return;
    }
    let own = identified || kept(headers);
    let alone = HeaderMap::from_iter([(name.clone(), value.clone())]);
    if !(own && CACHING.contains(&name)) || kept(&alone) {
        headers.insert(name, value);
    }
}

/// `setcookie()` of an extension's cookie: on the site's path, `Secure` on
/// an HTTPS site, and `HttpOnly` unless its manifest lets scripts read it.
fn set(site: &Site, cookie: &Cookie) -> String {
    // PHP clears a cookie this way for an empty value.
    let (value, expires) = match cookie.value.is_empty() {
        true => (&b"deleted"[..], 1),
        false => (&cookie.value[..], cookie.expires),
    };
    let path = login::Names::new(site).path;
    let when = (expires, crate::now());
    let secure = login::is_ssl(site);
    if cookie.scripts {
        login::php_cookie(&cookie.name, value, when, &path, secure) + "; SameSite=Lax"
    } else {
        login::set_cookie(&cookie.name, value, when, &path, secure)
    }
}

/// `apply_filters( 'wp_headers', $headers )` over the headers `core` sends
/// for a page, then `do_action( 'send_headers' )`, as `WP::send_headers()`
/// fires them. A header the filter adds or changes is sent when an
/// extension on it may send it; one it takes away stays.
pub(crate) fn fire(running: &Running, core: Vec<(&str, Value)>) {
    const FILTER: &str = "wp_headers";
    if running.request.attached(FILTER) {
        let given = core
            .into_iter()
            .map(|(name, value)| (Key::String(name.as_bytes().to_vec()), value));
        let given: Vec<(Key, Value)> = given.collect();
        let answer = running
            .request
            .filter(FILTER, Value::Array(given.clone()), &[]);
        for header in answer.as_array().unwrap_or_default() {
            if let (false, (Key::String(name), Value::String(_) | Value::Int(_))) =
                (given.contains(header), header)
            {
                let (name, value) = (String::from_utf8_lossy(name), header.1.to_php_string());
                let value = String::from_utf8_lossy(&value);
                running.request.send_filtered(FILTER, &name, &value);
            }
        }
    }
    running.request.action("send_headers", &[]);
}

/// The names the filter `hook` answers over `core`, which WordPress lists
/// in a CORS header of a REST answer: core's, and those `granted`.
pub(crate) fn cors_names(
    running: &Running,
    hook: &str,
    core: &[&str],
    granted: &dyn Fn(&hyscribe_ext::Grants, &str) -> bool,
) -> Vec<String> {
    let named = (0..).map(Key::Int);
    let given = named.zip(
        core.iter()
            .map(|name| Value::String(name.as_bytes().to_vec())),
    );
    let answer = running
        .request
        .filter(hook, Value::Array(given.collect()), &[]);
    let names = answer.as_array().unwrap_or_default().iter();
    let names = names.filter_map(|(_, name)| match name {
        Value::String(name) => String::from_utf8(name.clone()).ok(),
        _ => None,
    });
    names
        .filter(|name| {
            let may = |grants: &hyscribe_ext::Grants| granted(grants, name);
            core.contains(&name.as_str()) || running.request.granted(hook, &may)
        })
        .collect()
}

#[cfg(test)]
mod tests;
