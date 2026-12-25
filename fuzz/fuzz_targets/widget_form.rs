// SPDX-License-Identifier: AGPL-3.0-or-later

//! The fields a widget's form sends, parsed as `$_POST` or as JSON, never
//! panic any core widget's `update()`: without `unfiltered_html` the title
//! and the text it stores hold no script and no event handler, and a feed's
//! address nothing that ends an attribute.

#![no_main]

use hyscribe_html::TagProcessor;
use hyscribe_phpser::{Key, Value, json_decode, lookup, parse_str};
use hyscribe_rest::{Updating, update_widget, widget_feed_url};
use libfuzzer_sys::fuzz_target;

const WIDGETS: [&str; 18] = [
    "archives",
    "block",
    "calendar",
    "categories",
    "custom_html",
    "links",
    "media_audio",
    "media_gallery",
    "media_image",
    "media_video",
    "meta",
    "nav_menu",
    "pages",
    "recent-comments",
    "recent-posts",
    "rss",
    "tag_cloud",
    "text",
];

// The first byte picks the widget; the new fields and the stored ones are
// split at the first NUL.
fuzz_target!(|data: &[u8]| {
    let Some((&pick, rest)) = data.split_first() else {
        return;
    };
    let base = WIDGETS[usize::from(pick) % WIDGETS.len()];
    let mut parts = rest.splitn(2, |b| *b == 0);
    let mut fields = || {
        let part = parts.next().unwrap_or_default();
        json_decode(part).unwrap_or_else(|| parse_str(part))
    };
    let (new, old) = (fields(), fields());
    let url = widget_feed_url(new.get_str("url"));
    assert!(!url.is_some_and(|url| url.iter().any(|b| b"\"<> ".contains(b))));
    let with = Updating {
        unfiltered_html: false,
        upload_host: b"example.org",
        sizes: &["thumbnail".into(), "large".into()],
        feed: None,
    };
    let old = old.as_array().unwrap_or_default().to_vec();
    let kept_before = |name: &str| lookup(&old, name).cloned();
    let Some(stored) = update_widget(base, &new, old.clone(), &with) else {
        return;
    };
    for (key, value) in &stored {
        let (Key::String(name), Value::String(text)) = (key, value) else {
            continue;
        };
        let name = String::from_utf8_lossy(name);
        let written = matches!(&*name, "title" | "text" | "content");
        // What a site stored before is its own.
        if !written || kept_before(&name).as_ref() == Some(value) {
            continue;
        }
        let mut found = TagProcessor::new(text);
        while found.next_tag(None, None) {
            let tag = found.get_tag().unwrap_or_default();
            assert!(
                tag != b"SCRIPT" && tag != b"IFRAME",
                "{base} {name}: {text:?}"
            );
            let handlers = found
                .get_attribute_names_with_prefix(b"on")
                .unwrap_or_default();
            assert!(handlers.is_empty(), "{base} {name}: {text:?}");
        }
    }
});
