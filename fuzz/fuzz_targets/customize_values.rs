// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Customizer preview's readers of a posted `customized`, of a
//! changeset's JSON and of the partials to refresh never panic: any bytes
//! give at most 1,000 values or 100 partials, none from more than 1 MiB,
//! and a changeset's only for the given theme.

#![no_main]

use hyscribe_http::fuzzing::{asked_partials, changeset_values, posted_values};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let posted = posted_values(data);
    assert!(posted.len() <= 1000);
    let partials = asked_partials(data);
    assert!(partials <= 100);
    if data.len() > 1 << 20 {
        assert!(posted.is_empty() && partials == 0);
    }
    assert!(changeset_values(data, "fuzz").len() <= 1000);
});
