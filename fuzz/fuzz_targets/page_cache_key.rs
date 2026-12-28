// SPDX-License-Identifier: AGPL-3.0-or-later

//! The page cache's key and entry files (ADR 0027): any request gives a
//! file name of two hex folders deep or none, and an entry file reads back
//! as written or not at all, never panicking.

#![no_main]

use hyscribe_http::fuzzing::{PageCacheEntry, page_cache_key};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Some(entry) = PageCacheEntry::decode(data) {
        assert_eq!(entry.encode(), data);
    }
    let mut lines = data.split(|&b| b == b'\n');
    let method = lines.next().unwrap_or_default();
    let target = lines.next().unwrap_or_default();
    let headers: Vec<(&[u8], &[u8])> = lines
        .filter_map(|line| {
            let colon = line.iter().position(|&b| b == b':')?;
            Some((line.get(..colon)?, line.get(colon + 1..)?))
        })
        .collect();
    if let Some(key) = page_cache_key(method, target, &headers) {
        let path = key.relative_path();
        let parts: Vec<_> = path.iter().collect();
        assert_eq!(parts.len(), 2);
        for part in parts {
            assert!(
                part.to_str()
                    .is_some_and(|p| p.bytes().all(|b| b.is_ascii_hexdigit()))
            );
        }
    }
});
