// SPDX-License-Identifier: AGPL-3.0-or-later

//! The `TRUSTED_PROXIES` list never panics, stays within its bounds, and
//! every address it names is matched by the range made from it; `private`
//! holds an address exactly when the standard library calls it loopback,
//! private or unique local, or it is shared address space (ADR 0031).

#![no_main]

use hyscribe_config::proxies::{Cidr, MAX_PROXIES, is_private, parse_list};
use libfuzzer_sys::fuzz_target;
use std::net::IpAddr;

fn private_by_class(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            v4.is_loopback() || v4.is_private() || (a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local(),
    }
}

fuzz_target!(|text: &str| {
    if let Some(list) = parse_list(text) {
        assert!(list.len() <= MAX_PROXIES);
    }
    for entry in text.split(',').map(str::trim) {
        let address = entry.split('/').next().unwrap_or_default().parse();
        if let Ok(ip) = address {
            assert_eq!(is_private(ip), private_by_class(ip), "{ip}");
        }
        if let (Some(range), Ok(ip)) = (Cidr::parse(entry), address) {
            assert!(range.contains(ip));
        }
    }
});
