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

/// Applies caching headers, leaving a feed's `Last-Modified` as
/// `WP::send_headers()` leaves it.
pub(crate) fn apply(headers: &mut HeaderMap, list: Vec<(HeaderName, String)>) {
    // Every value is ASCII text, so none is the empty stand-in.
    for (name, value) in list {
        let value = HeaderValue::try_from(value).unwrap_or(HeaderValue::from_static(""));
        headers.insert(name, value);
    }
}

/// The headers `nocache_headers()` sends, over `headers`, a feed's
/// `Last-Modified` left as `WP::send_headers()` leaves it.
pub(crate) fn close(headers: &mut HeaderMap) {
    apply(headers, login::nocache());
}

/// The headers of an extension's own answer, sent after `send_headers`'s,
/// so they stand.
#[derive(Clone, Default)]
struct Own(Vec<HeaderName>);

/// `response`, an extension's own answer, its headers marked [`Own`].
pub(crate) fn answered(mut response: Response) -> Response {
    let own = Own(response.headers().keys().cloned().collect());
    response.extensions_mut().insert(own);
    response
}

/// `response` with the cookies and headers the request's extensions send;
/// `identified` when a cookie of WordPress's came with the request.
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
    let session = running.viewer.cookies();
    // A sign in or out is kept by no one, whatever the extension sent.
    let signed = !session.is_empty();
    for cookie in session {
        // A cookie's value is encoded and its path from the site's address.
        let cookie = HeaderValue::try_from(cookie).unwrap_or(HeaderValue::from_static(""));
        headers.append(header::SET_COOKIE, cookie);
    }
    if signed {
        nocache(headers);
    } else if sending.personal && !kept(headers) {
        match age(headers).filter(|_| !identified) {
            // A browser keeps its visitor's own copy; a shared cache none.
            Some(age) => {
                let own = HeaderValue::try_from(format!("private, max-age={age}"));
                let own = own.unwrap_or(HeaderValue::from_static("private"));
                headers.insert(header::CACHE_CONTROL, own);
                headers.remove(header::EXPIRES);
                headers.remove(header::LAST_MODIFIED);
            }
            None => nocache(headers),
        }
    }
    response
}

/// The seconds a `Cache-Control` of `max-age` alone lets an answer be kept.
fn age(headers: &HeaderMap) -> Option<u64> {
    let mut said = headers.get_all(header::CACHE_CONTROL).iter();
    let value = said.next().filter(|_| said.next().is_none())?;
    let value = value.to_str().ok()?.trim().to_ascii_lowercase();
    value.strip_prefix("max-age=")?.parse().ok()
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
/// for a page, then `do_action( 'send_headers' )` unless the answer `ends`
/// there, as `WP::send_headers()` fires them. A header the filter sets goes
/// out by the grants of the extension that set it; one taken away stays.
pub(crate) fn fire(running: &Running, core: Vec<(&str, Value)>, ends: bool) {
    let given = core
        .into_iter()
        .map(|(name, value)| (Key::String(name.as_bytes().to_vec()), value));
    let given = Value::Array(given.collect());
    for header in running.request.credited("wp_headers", given) {
        if let (Some(name), Some(by)) = (header.name, header.by) {
            let (name, value) = (
                String::from_utf8_lossy(&name),
                String::from_utf8_lossy(&header.value),
            );
            running.request.send_filtered(by, &name, &value);
        }
    }
    if !ends {
        running.request.action("send_headers", &[]);
    }
}

/// The bytes of names the extensions add to a CORS header.
const MAX_NAMES: usize = 1024;

/// The names the filter `hook` answers over `core`, which WordPress lists
/// in a CORS header of a REST answer: core's, and those `granted` to the
/// extension that added them.
pub(crate) fn cors_names(
    running: &Running,
    hook: &str,
    core: &[&str],
    granted: &dyn Fn(&hyscribe_ext::Grants, &str) -> bool,
) -> Vec<String> {
    let named = (0..).map(Key::Int);
    let names = core
        .iter()
        .map(|name| Value::String(name.as_bytes().to_vec()));
    let given = Value::Array(named.zip(names).collect());
    let mut left = MAX_NAMES;
    let names = running.request.credited(hook, given).into_iter();
    names
        .filter_map(|entry| {
            // A name not UTF-8 is empty, which no grant names.
            let name = String::from_utf8(entry.value).unwrap_or_default();
            let grants = entry.by.and_then(|by| running.request.grants(by));
            let may = entry.by.is_none() || grants.is_some_and(|grants| granted(grants, &name));
            if entry.by.is_some() {
                left = left.checked_sub(name.len()).filter(|_| may)?;
            }
            Some(name)
        })
        .collect()
}

#[cfg(test)]
mod tests;
