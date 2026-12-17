// SPDX-License-Identifier: AGPL-3.0-or-later

//! The rules a caching header is held to.

use super::*;

fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
    let mut map = HeaderMap::new();
    for (name, value) in pairs {
        let name = HeaderName::try_from(*name).unwrap();
        map.append(name, HeaderValue::try_from(*value).unwrap());
    }
    map
}

/// Only whole `private` and `no-store` directives keep an answer to its
/// visitor, and nothing said to shared caches beside them does.
#[test]
fn kept_answers_say_so_and_nothing_else() {
    for control in [
        "private",
        "no-store",
        "No-Store, max-age=0",
        "max-age=0,private",
    ] {
        assert!(kept(&headers(&[("cache-control", control)])), "{control}");
    }
    for control in [
        "public",
        "no-cache",
        "max-age=600",
        "private=\"x-ext\"",
        "private, public",
        "no-store, s-maxage=600",
        "",
    ] {
        assert!(!kept(&headers(&[("cache-control", control)])), "{control}");
    }
    assert!(!kept(&headers(&[])));
    let twice = [("cache-control", "private"), ("cache-control", "public")];
    assert!(!kept(&headers(&twice)));
    let mut odd = headers(&[("cache-control", "private")]);
    let value = HeaderValue::from_bytes(b"s-maxage=1\xff").unwrap();
    odd.append(header::CACHE_CONTROL, value);
    assert!(!kept(&odd), "bytes that are not text");
}

/// `nocache_headers()` replaces what was said and takes `Last-Modified`.
#[test]
fn nocache_replaces() {
    let mut map = headers(&[
        ("cache-control", "public"),
        ("last-modified", "Thu, 01 Jan 1970 00:00:01 GMT"),
        ("x-kept", "1"),
    ]);
    nocache(&mut map);
    assert!(kept(&map) && map.contains_key(header::EXPIRES));
    assert!(!map.contains_key(header::LAST_MODIFIED) && map.contains_key("x-kept"));
}

/// An extension's header replaces core's, `Vary` adds to it, and a caching
/// one leaves a visitor's own answer closed.
#[test]
fn headers_never_open_an_answer() {
    let put = |start: &[(&str, &str)], name: &str, value: &str, identified| {
        let mut map = headers(start);
        super::put(&mut map, (name, value.into()), identified);
        let lines = map.iter();
        let lines = lines.map(|(name, value)| format!("{name}: {}", value.to_str().unwrap()));
        lines.collect::<Vec<_>>().join("\n")
    };
    assert_eq!(put(&[("x-a", "1")], "X-A", "2", false), "x-a: 2");
    assert_eq!(put(&[("x-a", "1")], "X-A", "2", true), "x-a: 2");
    assert_eq!(put(&[], "bad name", "1", false), "");
    assert_eq!(put(&[], "x-a", "a\nb", false), "");
    let both = "vary: Origin\nvary: Cookie";
    assert_eq!(put(&[("vary", "Origin")], "Vary", "Cookie", true), both);
    let open = "cache-control: public, max-age=600";
    let said = "public, max-age=600";
    assert_eq!(put(&[], "Cache-Control", said, false), open);
    assert_eq!(put(&[], "Cache-Control", said, true), "");
    let own = [("cache-control", "private")];
    let closed = "cache-control: private";
    assert_eq!(put(&own, "Cache-Control", said, false), closed);
    let closer = "cache-control: no-store";
    assert_eq!(put(&own, "Cache-Control", "no-store", true), closer);
    let date = "Thu, 01 Jan 2037 00:00:00 GMT";
    assert_eq!(put(&own, "Expires", date, false), closed);
}

/// An extension's own answer to a request with a cookie of WordPress's is
/// kept to its visitor, unless it already is.
#[test]
fn an_own_answer_to_a_known_visitor_is_closed() {
    let answer = |control: &str| {
        let mut response = Response::new(axum::body::Body::empty());
        *response.headers_mut() = headers(&[("cache-control", control)]);
        response
    };
    let told = |response: &Response| {
        let control = response.headers().get(header::CACHE_CONTROL).unwrap();
        control.to_str().unwrap().to_string()
    };
    assert_eq!(told(&answered(answer("public"), false)), "public");
    assert!(kept(answered(answer("public"), true).headers()));
    assert_eq!(told(&answered(answer("private"), true)), "private");
    let own: Own = answered(answer("public"), false)
        .extensions_mut()
        .remove()
        .unwrap();
    assert_eq!(own.0, [header::CACHE_CONTROL]);
}
