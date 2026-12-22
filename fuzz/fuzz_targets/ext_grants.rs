// SPDX-License-Identifier: AGPL-3.0-or-later

//! Reading the decisions on a plugin's permissions (`grants.txt`, ADR 0032)
//! never panics, and what it reads it writes back to a file that reads the
//! same.

#![no_main]

use hyscribe_ext::decisions::Decisions;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    if let Some(decisions) = Decisions::parse(bytes) {
        let text = decisions.text();
        assert_eq!(Decisions::parse(text.as_bytes()), Some(decisions));
    }
});
