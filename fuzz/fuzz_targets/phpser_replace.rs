// SPDX-License-Identifier: AGPL-3.0-or-later

//! `hyscribe search-replace`'s rewriter never panics, and a serialized value
//! that decoded still decodes after a replacement.

#![no_main]

use hyscribe_phpser::{Replacer, Rewrite, decode, is_serialized};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some((&length, rest)) = data.split_first() else {
        return;
    };
    let (old, stored) = rest.split_at(usize::from(length).min(rest.len()));
    let Ok(old) = std::str::from_utf8(old) else {
        return;
    };
    let Some(replacer) = Replacer::new(old, "https://new.example/\u{e9}") else {
        return;
    };
    if let Rewrite::Changed { value, replaced } = replacer.rewrite(stored) {
        assert!(replaced > 0);
        if is_serialized(stored, false) && decode(stored).is_ok() {
            assert!(decode(&value).is_ok());
        }
    }
});
