// SPDX-License-Identifier: AGPL-3.0-or-later

//! The constants an extension may read never panic, and none given has a
//! secret's name or a login in its value.

#![no_main]

use std::collections::HashMap;

use libfuzzer_sys::fuzz_target;

fuzz_target!(|input: (&str, &str)| {
    let (name, value) = input;
    let file: HashMap<String, String> = [(name.to_string(), value.to_string())]
        .into_iter()
        .collect();
    for (given, text) in hyscribe_config::extension_constants(&file) {
        assert!(hyscribe_config::constant_name(&given));
        assert!(!hyscribe_config::secret_constant(&given));
        assert!(!hyscribe_config::secret_value(&text));
    }
    // A URL with user info is a login wherever it stands, the password
    // holding `/`, `?` or `#` too.
    let plain = |text: &str| !text.contains('@');
    if plain(name) && plain(value) {
        assert!(hyscribe_config::secret_value(&format!(
            "scheme://{name}:{value}@host/"
        )));
    }
});
