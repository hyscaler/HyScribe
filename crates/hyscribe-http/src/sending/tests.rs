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

/// An extension's own answer names its headers, which stand over those
/// its `send_headers` sent before.
#[test]
fn an_own_answer_names_its_headers() {
    let mut response = Response::new(axum::body::Body::empty());
    *response.headers_mut() = headers(&[("x-robots-tag", "noindex")]);
    let own: Own = answered(response).extensions_mut().remove().unwrap();
    assert_eq!(own.0, ["x-robots-tag"]);
}

/// A referrer policy as strict as the host's stands, and any other gives way
/// to the host's, as do two of which one is not.
#[tokio::test]
async fn a_strict_referrer_policy_stands() {
    let own = "strict-origin-when-cross-origin";
    for (sent, answered) in [
        (&[][..], own),
        (&["no-referrer"], "no-referrer"),
        (&["same-origin"], "same-origin"),
        (&["unsafe-url"], own),
        (&["no-referrer", "unsafe-url"], own),
        (&["\u{e9}"], own),
    ] {
        let mut response = Response::new(axum::body::Body::empty());
        for value in sent {
            let value = HeaderValue::from_bytes(value.as_bytes()).unwrap();
            let headers = response.headers_mut();
            headers.append(header::REFERRER_POLICY, value);
        }
        let response = crate::security_headers(response).await;
        let policies = response.headers().get_all(header::REFERRER_POLICY);
        let policies: Vec<_> = policies.iter().collect();
        assert_eq!(policies, [answered], "{sent:?}");
    }
}

/// A lone `max-age` alone is a visitor's own to keep.
#[test]
fn an_age_is_read_alone() {
    let age_of = |values: &[&str]| {
        let pairs: Vec<_> = values
            .iter()
            .map(|value| ("cache-control", *value))
            .collect();
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.append(name, HeaderValue::from_str(value).unwrap());
        }
        age(&map)
    };
    assert_eq!(age_of(&["max-age=300"]), Some(300));
    assert_eq!(age_of(&[" Max-Age=0 "]), Some(0));
    for other in [
        &[][..],
        &["max-age=300", "public"],
        &["public, max-age=300"],
        &["max-age=300, public"],
        &["max-age=-1"],
        &["max-age="],
        &["s-maxage=300"],
        &["no-store"],
    ] {
        assert_eq!(age_of(other), None, "{other:?}");
    }
    let bytes = HeaderValue::from_bytes(b"max-age=3\xff").unwrap();
    let map = HeaderMap::from_iter([(header::CACHE_CONTROL, bytes)]);
    assert_eq!(age(&map), None);
}
