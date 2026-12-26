// SPDX-License-Identifier: AGPL-3.0-or-later

//! A script's `.asset.php` read as data never panics, and what it names
//! is never empty.

#![no_main]

use hyscribe_ext::asset_file::asset_file;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|file: &[u8]| {
    let Some(read) = asset_file(file) else {
        return;
    };
    assert!(file.starts_with(b"<?php"));
    assert!(read.handle.is_none_or(|handle| !handle.is_empty()));
    assert!(read.dependencies.iter().all(|(name, _)| !name.is_empty()));
});
