// SPDX-License-Identifier: AGPL-3.0-or-later

//! The classic image editor's `history` parameter is attacker-controlled
//! JSON: any bytes parse without a panic, a history over the bounds is
//! refused, and what parses has no more changes than bytes.

#![no_main]

use hyscribe_image::history::{MAX_HISTORY, parse};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    match parse(data) {
        Ok(changes) => {
            assert!(data.len() <= MAX_HISTORY);
            assert!(changes.len() <= data.len());
        }
        Err(_) => {}
    }
});
