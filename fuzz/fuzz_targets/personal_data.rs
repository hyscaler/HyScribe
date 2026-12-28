// SPDX-License-Identifier: AGPL-3.0-or-later

//! A personal data export's report of any text never panics, holds no tag
//! that runs or loads anything, no event handler and no `javascript:` link,
//! read again by the tag processor, and reads back as JSON; an anonymized
//! address stays as it is when it is anonymized again.

#![no_main]

use hyscribe_admin::tools::personal_data::{About, datum, grouped, list, pair, report};
use hyscribe_html::{Attribute, TagProcessor};
use hyscribe_phpser::{Value, json_decode};
use hyscribe_write::privacy::wp_privacy_anonymize_ip;
use libfuzzer_sys::fuzz_target;

/// What the report never holds, whoever wrote the data.
const NEVER: [&[u8]; 12] = [
    b"script",
    b"img",
    b"svg",
    b"math",
    b"iframe",
    b"object",
    b"embed",
    b"form",
    b"input",
    b"link",
    b"base",
    b"template",
];

fuzz_target!(|data: &[u8]| {
    let once = wp_privacy_anonymize_ip(data);
    assert_eq!(wp_privacy_anonymize_ip(&once), once);
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let value = |text: &str| Value::String(text.as_bytes().to_vec());
    let items = text.split('\n').map(|line| {
        let mut parts = line.splitn(4, '|');
        let mut next = || parts.next().unwrap_or_default();
        let (group, item, name) = (next(), next(), next());
        datum([group, name, item], item, vec![pair(name, value(next()))])
    });
    let about = About {
        email: b"a@example.test",
        name: text.as_bytes(),
        url: b"http://example.test",
        time: "2026-12-22 00:00:00",
    };
    let made = report(&about, &grouped(&list(items.collect()))).expect("text that is UTF-8");
    let mut page = TagProcessor::new(made.html.as_bytes());
    while page.next_tag(None, None) {
        let tag = page.get_tag().unwrap_or_default().to_ascii_lowercase();
        assert!(!NEVER.contains(&&tag[..]), "{tag:?} in {}", made.html);
        for handler in [&b"onclick"[..], b"onerror", b"onload", b"onfocus", b"style"] {
            assert!(page.get_attribute(handler).is_none(), "{}", made.html);
        }
        if let Some(Attribute::Value(href)) = page.get_attribute(b"href") {
            let href = href.trim_ascii().to_ascii_lowercase();
            assert!(!href.starts_with(b"javascript:"), "{}", made.html);
        }
    }
    assert!(json_decode(&made.json).is_some());
});
