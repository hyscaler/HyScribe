// SPDX-License-Identifier: AGPL-3.0-or-later

//! A setting an extension gives TinyMCE or Quicktags never ends the script
//! that holds it, nor its own string.

#![no_main]

use hyscribe_admin::wp_editor::settings::print;
use hyscribe_phpser::{Key, Value};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let value = Value::String(data.to_vec());
    let set = Value::Array(vec![(Key::String("a".into()), value)]);
    let printed = print(&set, &Value::Null);
    assert!(!printed.contains('<'));
    let Some(value) = printed
        .strip_prefix("{a:")
        .and_then(|p| p.strip_suffix('}'))
    else {
        assert_eq!(printed, "{}");
        return;
    };
    // What is printed reads as the same data again.
    if value.starts_with(['{', '[']) {
        let again = Value::Array(vec![(
            Key::String("a".into()),
            Value::String(value.as_bytes().to_vec()),
        )]);
        assert_eq!(print(&again, &Value::Null), printed);
        return;
    }
    let inner = value.strip_prefix('"').and_then(|v| v.strip_suffix('"'));
    let mut escaped = false;
    for c in inner.unwrap().chars() {
        assert!(escaped || c != '"');
        assert!(!c.is_control());
        escaped = c == '\\' && !escaped;
    }
    assert!(!escaped);
});
