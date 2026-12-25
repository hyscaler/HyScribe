// SPDX-License-Identifier: AGPL-3.0-or-later

//! The address of an object store never panics; one taken is a plain host and
//! port, over TLS unless it is this machine's or a private network's, and
//! reads back the same. A key made of any upload path stays under its prefix
//! with no step out of it.

#![no_main]

use std::net::IpAddr;

use hyscribe_fetch::is_public;
use hyscribe_storage::http::Endpoint;
use hyscribe_storage::{Key, Prefix};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    for plain in [false, true] {
        let Ok(endpoint) = Endpoint::parse(&text, plain) else {
            continue;
        };
        let host = &endpoint.host;
        assert!(!host.is_empty() && endpoint.port != 0);
        assert!(
            host.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-:".contains(&b))
        );
        let private = match host.parse::<IpAddr>() {
            Ok(ip) => !is_public(ip),
            Err(_) => host.eq_ignore_ascii_case("localhost"),
        };
        assert!(endpoint.tls || (plain && private), "{endpoint:?}");
        let scheme = if endpoint.tls { "https" } else { "http" };
        let again = format!("{scheme}://{}", endpoint.authority());
        assert_eq!(Endpoint::parse(&again, plain), Ok(endpoint));
    }
    let (prefix, path) = text.split_once('\0').unwrap_or(("uploads", &text));
    if let Some(prefix) = Prefix::new(prefix)
        && let Some(key) = Key::new(&prefix, path)
    {
        assert!(key.as_str().starts_with(prefix.as_str()));
        assert!(
            !key.as_str()
                .split('/')
                .any(|step| step == ".." || step == ".")
        );
        assert!(!key.as_str().contains('\0'));
    }
});
