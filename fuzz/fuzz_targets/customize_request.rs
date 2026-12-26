// SPDX-License-Identifier: AGPL-3.0-or-later

//! The keys the Customizer's preview reads of a request's query and form (the
//! changeset, the messenger channel, the theme) never panic, and the
//! request's own address keeps its path and none of those keys.

#![no_main]

use std::collections::HashMap;

use hyscribe_http::fuzzing::{CustomizeAsked, own_url};
use hyscribe_phpser::{Value, parse_str};
use libfuzzer_sys::fuzz_target;

const KEYS: [&str; 4] = [
    "customize_theme",
    "customize_changeset_uuid",
    "customize_messenger_channel",
    "customize_autosaved",
];

// The address and the form are split at the first NUL.
fuzz_target!(|data: &[u8]| {
    let mut parts = data.splitn(2, |b| *b == 0);
    let address = parts.next().unwrap_or_default();
    let form = parse_str(parts.next().unwrap_or_default());
    let Ok(uri) = std::str::from_utf8(address)
        .unwrap_or_default()
        .parse::<http::Uri>()
    else {
        return;
    };
    let query = parse_str(uri.query().unwrap_or_default().as_bytes());
    let query: HashMap<String, String> = query
        .as_array()
        .unwrap_or_default()
        .iter()
        .filter(|(_, value)| matches!(value, Value::String(_)))
        .map(|(key, value)| (text(&key.to_php_string()), text(&value.to_php_string())))
        .collect();
    let given = |name: &str| {
        let posted = form.get_str(name).map(Value::to_php_string);
        posted.is_some_and(|v| !v.is_empty()) || query.get(name).is_some_and(|v| !v.is_empty())
    };
    let uuid = given("customize_changeset_uuid");
    for post in [false, true] {
        let asked = CustomizeAsked::of(&query, (&form, post), &uri);
        assert!(asked.is_none() || uuid);
    }
    let own = own_url(&uri);
    assert!(own.starts_with(uri.path()) && own.len() <= address.len() + 1);
    let (_, rest) = own.split_once('?').unwrap_or_default();
    let mut names = rest.split('&').filter_map(|pair| pair.split('=').next());
    assert!(!names.any(|name| KEYS.contains(&name)), "{own}");
});

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}
