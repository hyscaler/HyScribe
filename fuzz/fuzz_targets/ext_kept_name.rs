// SPDX-License-Identifier: AGPL-3.0-or-later

//! The name of a file an extension keeps never panics, and a name it lets
//! through holds no path step, separator, hidden start or the folder's own
//! page: it names one plain file of its folder.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(name) = std::str::from_utf8(data) else {
        return;
    };
    if hyscribe_ext::kept_name(name) {
        assert!(name.len() <= 128);
        assert!(!name.starts_with('.') && !name.contains(".."));
        assert!(!name.contains(['/', '\\', '\0']) && name != "index.html");
    }
});
