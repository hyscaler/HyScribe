// SPDX-License-Identifier: AGPL-3.0-or-later

//! The name of a file an extension keeps, and where it lies below its
//! folder, never panic. A name let through holds no path step, separator,
//! control character, hidden start or the folder's own files: it names one
//! plain file. A place let through is that name, or one sub folder of plain
//! ASCII above it, so it never leads two folders down or out.

#![no_main]

use libfuzzer_sys::fuzz_target;

/// What every name let through holds to.
fn plain(name: &str) {
    assert!((1..=128).contains(&name.len()));
    assert!(!name.starts_with(['.', ' ']) && !name.ends_with(['.', ' ']));
    assert!(!name.contains("..") && !name.contains(['/', '\\', ':']));
    assert!(!name.chars().any(char::is_control));
    assert!(!name.eq_ignore_ascii_case("index.html"));
    assert!(!name.eq_ignore_ascii_case(".htaccess"));
}

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    if hyscribe_ext::kept_name(text) {
        plain(text);
    }
    if hyscribe_ext::kept_sub(text) {
        assert!((1..=64).contains(&text.len()));
        let known = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-');
        assert!(text.bytes().all(known));
    }
    if let Some((sub, name)) = hyscribe_ext::kept_place(text) {
        plain(name);
        let rebuilt = match sub {
            Some(sub) => {
                assert!(hyscribe_ext::kept_sub(sub));
                format!("{sub}/{name}")
            }
            None => name.to_string(),
        };
        assert_eq!(rebuilt, text);
    }
});
