// SPDX-License-Identifier: AGPL-3.0-or-later

//! The checks of an API client's key (WooCommerce's REST API keys) never
//! panic over any `Authorization` header, path, parameters or stored
//! nonces, and over plain HTTP, where only a signature opens a key, no
//! request that does not know the secret gets one.

#![no_main]

use hyscribe_auth::api_keys::{Asked, Row, Verdict, authenticate, records_access, uri_route};
use hyscribe_phpser::{Value, parse_str};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    let Some((https, bytes)) = bytes.split_first() else {
        return;
    };
    let mut parts = bytes.split(|b| *b == 0);
    let mut part = || parts.next().unwrap_or_default();
    let entries = |of: &[u8]| {
        let Value::Array(entries) = parse_str(of) else {
            return Vec::new();
        };
        entries
    };
    let (authorization, path) = (part(), part());
    let (get, post) = (entries(part()), entries(part()));
    let nonces = part();
    let https = https % 2 == 1;
    let home = "http://example.test/blog";
    let asked = Asked {
        https,
        method: "GET",
        path,
        home,
        get: &get,
        post: &post,
        authorization: Some(authorization),
        now: 1_000_000_000,
    };
    let mut lookup = |_: &[u8]| {
        let row = Row {
            consumer_secret: b"cs_known_to_the_shop_alone".to_vec(),
            nonces: nonces.to_vec(),
        };
        Some((row, ()))
    };
    let verdict = authenticate(&asked, &mut lookup);
    assert!(https || !matches!(verdict, Verdict::Key(..)));
    let route = uri_route(path, &get, home);
    let _ = records_access(path, home, &route);
});
