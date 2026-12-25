// SPDX-License-Identifier: AGPL-3.0-or-later

//! The rewriter of `hyscribe search-replace` against PHP's own
//! `unserialize()`, `serialize()` and `json_encode()`
//! (`reference/search-replace/golden.php`).

// Tests fail by panicking.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use hyscribe_phpser::{Replacer, Rewrite};
use hyscribe_testkit::unhex;

#[test]
fn every_value_is_rewritten_as_php_does() {
    let mut seen = 0;
    for line in include_str!("golden/search-replace.tsv").lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let old = String::from_utf8(unhex(f[1])).unwrap();
        let new = String::from_utf8(unhex(f[2])).unwrap();
        let stored = unhex(f[3]);
        let expected = unhex(f[5]);
        let replaced: u64 = f[6].parse().unwrap();
        let found = Replacer::new(&old, &new).unwrap().rewrite(&stored);
        let wanted = match f[4] {
            "unchanged" => Rewrite::Unchanged,
            "skipped" => Rewrite::Skipped,
            "changed" => Rewrite::Changed {
                value: expected,
                replaced,
            },
            other => panic!("{other}"),
        };
        assert_eq!(found, wanted, "{} {old} -> {new}", f[0]);
        seen += 1;
    }
    assert!(seen >= 60);
}
