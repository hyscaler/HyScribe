// SPDX-License-Identifier: AGPL-3.0-or-later

//! The `$excluded_terms` a theme hands `get_adjacent_post()` and its kin is
//! any bytes: it splits into as many IDs as it has separators, and no input
//! makes it panic.

#![no_main]

use hyscribe_render::classic::split_term_ids;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let ids = split_term_ids(data);
    let separators = data.windows(1).filter(|byte| byte[0] == b',').count();
    let ands = data.windows(5).filter(|part| *part == b" and ").count();
    assert!(ids.len() <= separators.max(ands) + 1);
});
