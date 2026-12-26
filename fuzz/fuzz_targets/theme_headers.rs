// SPDX-License-Identifier: AGPL-3.0-or-later

//! The headers of a theme's `style.css`, which an uploaded package brings,
//! never panic: a value is one trimmed line of the file's first 8 KiB that
//! holds no comment's end, and a line's own header reads back.

#![no_main]

use hyscribe_admin::appearance::{HEADER_BYTES, file_data};
use libfuzzer_sys::fuzz_target;

const NAMES: [&str; 6] = [
    "Theme Name",
    "Theme URI",
    "Description",
    "Version",
    "Tags",
    "Template",
];

fuzz_target!(|data: &[u8]| {
    for name in NAMES {
        let value = file_data(data, name);
        assert!(value.len() <= HEADER_BYTES && !value.contains(&b'\n'));
        assert!(!value.windows(2).any(|pair| pair == b"*/" || pair == b"?>"));
        assert_eq!(hyscribe_phpser::php_trim(&value), value);
        if !value.is_empty() {
            let head = [b"/*\n", name.as_bytes(), b": ", &value, b"\n*/"].concat();
            if head.len() <= HEADER_BYTES {
                assert_eq!(file_data(&head, name), value);
            }
        }
    }
});
