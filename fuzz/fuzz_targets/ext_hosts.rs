// SPDX-License-Identifier: AGPL-3.0-or-later

//! A host pattern and a redirect location never panic, a pattern covers one
//! label under a domain of two labels or more and nothing else, and a
//! location let through is `https://` and a printable ASCII address whose
//! host, read as a browser reads it, is an approved one; a source of another
//! site let through is the same, with no character that ends an attribute.

#![no_main]

use std::collections::BTreeSet;

use hyscribe_ext::Grants;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    if let Some(domain) = hyscribe_ext::host_pattern(text) {
        assert!(text.starts_with("*.") && !domain.contains('*'));
        assert!(domain.split('.').count() >= 2);
    }
    let grants = Grants {
        hosts: BTreeSet::from(["*.api.example.com".to_string()]),
        redirect_hosts: BTreeSet::from([
            "pay.example.com".to_string(),
            "*.auth.example.org".to_string(),
        ]),
        remote_hosts: BTreeSet::from([
            "cdn.example.com".to_string(),
            "*.widgets.example.org".to_string(),
        ]),
        ..Grants::default()
    };
    if grants.redirects_to(text) {
        assert!(text.starts_with("https://"));
        assert!(
            text.bytes()
                .all(|b| (0x21..0x7f).contains(&b) && b != b'\\')
        );
        let authority = text["https://".len()..]
            .split(['/', '?', '#'])
            .next()
            .unwrap();
        assert!(!authority.contains(['@', ':', '*', '%']));
        let host = authority.to_ascii_lowercase();
        let one = host.strip_suffix(".auth.example.org");
        assert!(
            host == "pay.example.com" || one.is_some_and(|l| !l.is_empty() && !l.contains('.'))
        );
    }
    if grants.loads_from(text, false) {
        assert!(text.starts_with("https://"));
        assert!(!grants.loads_from(text, true));
        assert!(text.bytes().all(|b| (0x21..0x7f).contains(&b)));
        assert!(!text.contains(['\\', '"', '\'', '<', '>', '`', '#']));
        let authority = text["https://".len()..].split(['/', '?']).next().unwrap();
        assert!(!authority.contains(['@', ':', '*', '%']));
        let host = authority.to_ascii_lowercase();
        let one = host.strip_suffix(".widgets.example.org");
        assert!(
            host == "cdn.example.com" || one.is_some_and(|l| !l.is_empty() && !l.contains('.'))
        );
    }
});
