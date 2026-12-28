// SPDX-License-Identifier: AGPL-3.0-or-later

//! Reading a fault record (`faults.txt`, ADR 0022), the faults of
//! visitors' requests (`visitor-faults.txt`) or a failed upgrade
//! (`upgrade-failed.txt`) never panics, and what it reads it writes back
//! to one that reads the same.

#![no_main]

use hyscribe_ext::faults::{Record, Visitors};
use hyscribe_ext::upgrades::Failed;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    if let Some(record) = Record::parse(bytes) {
        let text = record.text();
        assert!(text.len() <= 4 << 10);
        assert!(text.lines().count() <= 4);
        assert_eq!(Record::parse(text.as_bytes()), Some(record));
    }
    if let Some(visitors) = Visitors::parse(bytes) {
        let text = visitors.text();
        assert!(text.len() <= 4 << 10);
        assert_eq!(Visitors::parse(text.as_bytes()), Some(visitors));
    }
    if let Some(failed) = Failed::parse(bytes) {
        assert!(failed.due() > failed.at || failed.at == u64::MAX);
        assert_eq!(Failed::parse(failed.text().as_bytes()), Some(failed));
    }
});
