// SPDX-License-Identifier: AGPL-3.0-or-later

//! A JSON value checked and sanitized by a JSON schema, both of any shape, as
//! an extension's REST arguments, its settings and the widgets' forms are:
//! never a panic, a value that passes sanitizes to its schema's type, and
//! sanitizing that again changes nothing.

#![no_main]

use hyscribe_phpser::{Value, json_decode};
use hyscribe_rest::fuzzing::{sanitize_value_from_schema, validate_value_from_schema};
use libfuzzer_sys::fuzz_target;

// The schema and the value are split at the first NUL.
fuzz_target!(|data: &[u8]| {
    let mut parts = data.splitn(2, |b| *b == 0);
    let schema = json_decode(parts.next().unwrap_or_default()).unwrap_or_default();
    let given = parts.next().unwrap_or_default();
    let value = json_decode(given).unwrap_or_else(|| Value::String(given.to_vec()));
    let valid = validate_value_from_schema(&value, &schema, "fuzz").is_ok();
    let Ok(kept) = sanitize_value_from_schema(&value, &schema, "fuzz") else {
        return;
    };
    let plain = |name: &str| schema.get_str(name).is_none();
    if !valid || !plain("anyOf") || !plain("oneOf") {
        return;
    }
    let typed = match schema.get_str("type").and_then(Value::as_bytes) {
        Some(b"array" | b"object") => matches!(kept, Value::Array(_)),
        Some(b"string") => matches!(kept, Value::String(_)),
        Some(b"integer") => matches!(kept, Value::Int(_)),
        Some(b"number") => matches!(kept, Value::Float(_)),
        Some(b"boolean") => matches!(kept, Value::Bool(_)),
        Some(b"null") => kept == Value::Null,
        _ => return,
    };
    assert!(typed, "{kept:?}");
    let scalar = !matches!(kept, Value::Array(_) | Value::Float(_));
    if scalar && plain("format") {
        let again = sanitize_value_from_schema(&kept, &schema, "fuzz");
        assert_eq!(again, Ok(kept));
    }
});
