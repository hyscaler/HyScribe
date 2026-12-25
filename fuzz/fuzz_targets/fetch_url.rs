// SPDX-License-Identifier: AGPL-3.0-or-later

//! The address of an outbound request, given by a user, another site or a
//! redirect, never panics; one let through names a host that is no private
//! address, a safe port, and a request line with nothing to split it, and a
//! redirect's relative address ends as quickly.

#![no_main]

use std::net::Ipv4Addr;

use hyscribe_fetch::{is_public, make_absolute_url, validate_url};
use libfuzzer_sys::fuzz_target;

const HOME: &[u8] = b"https://home.example:4443";

fn check(url: &[u8]) {
    let Some(target) = validate_url(url, HOME) else {
        return;
    };
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._".contains(&b);
    assert!(!target.host.is_empty() && target.host.bytes().all(plain));
    let literal = target.host.trim_matches('.').parse::<Ipv4Addr>();
    assert!(literal.is_ok_and(|ip| is_public(ip.into())) || literal.is_err());
    let own = target.port == 4443 && target.host.eq_ignore_ascii_case("home.example");
    assert!(own || matches!(target.port, 80 | 443 | 8080), "{target:?}");
    // The request line's parts are private, and `Debug` escapes what breaks one.
    let shown = format!("{target:?}");
    assert!(shown.is_ascii() && !shown.contains('\\'), "{shown}");
}

// The address and the page it was found on are split at the first NUL.
fuzz_target!(|data: &[u8]| {
    let mut parts = data.splitn(2, |b| *b == 0);
    let url = parts.next().unwrap_or_default();
    let base = parts.next().unwrap_or(b"https://pages.example/a/b/c?d#e");
    check(url);
    let absolute = make_absolute_url(url, base);
    assert!(absolute.len() <= url.len() + base.len() + 16);
    check(&absolute);
});
