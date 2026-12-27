// SPDX-License-Identifier: AGPL-3.0-or-later

//! A feed of any bytes from another site, read by the RSS block and by the
//! RSS widget's save, never panics; the block's markup holds only its own
//! tags and no event handler, its links open web addresses or paths alone,
//! and the link a widget keeps holds nothing that ends an attribute.

#![no_main]

use std::sync::LazyLock;

use hyscribe_html::{Attribute, TagProcessor};
use hyscribe_kses::{ALLOWED_PROTOCOLS, wp_kses_bad_protocol};
use hyscribe_model::{Post, PostQuery, Term};
use hyscribe_render::feed_link;
use hyscribe_render::outbound::Get;
use hyscribe_render::site::{Request, Response, Site};
use hyscribe_render::template::render_content;
use hyscribe_render::theme::{Theme, twentytwentyfive};
use libfuzzer_sys::fuzz_target;

static THEME: LazyLock<Theme> = LazyLock::new(twentytwentyfive);

const URL: &str = "https://feeds.example/feed";
const BLOCK: &[u8] = br#"<!-- wp:rss {"feedURL":"https://feeds.example/feed","itemsToShow":0,"displayDate":true,"displayAuthor":true,"displayExcerpt":true,"openInNewTab":true} /-->"#;
const TAGS: [&[u8]; 7] = [b"UL", b"LI", b"DIV", b"A", b"TIME", b"SPAN", b"STRONG"];

/// A site whose one feed is the input.
struct Fuzzed<'a>(&'a [u8]);

impl Site for Fuzzed<'_> {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        let value = match name {
            "date_format" => "F j, Y",
            "gmt_offset" => "5.5",
            _ => return None,
        };
        Some(value.into())
    }
    fn home_url(&self) -> Vec<u8> {
        b"http://example.org".to_vec()
    }
    fn post(&self, _: u64) -> Option<Post> {
        None
    }
    fn post_terms(&self, _: u64, _: &str) -> Vec<Term> {
        Vec::new()
    }
    fn post_meta(&self, _: u64, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn query(&self, _: &PostQuery) -> Vec<Post> {
        Vec::new()
    }
    fn feed_allowed(&self, host: &[u8]) -> bool {
        host == b"feeds.example"
    }
    fn remote_get(&self, _: &[u8], _: &Get) -> Option<Result<Response, Vec<u8>>> {
        Some(Ok(Response {
            status: 200,
            headers: vec![("content-type".into(), b"text/xml".to_vec())],
            body: self.0.to_vec(),
        }))
    }
}

fuzz_target!(|data: &[u8]| {
    let site = Fuzzed(data);
    let html = render_content(&THEME, &site, &Request::default(), BLOCK);
    let mut page = TagProcessor::new(&html);
    while page.next_tag(None, None) {
        let tag = page.get_tag().unwrap_or_default();
        assert!(
            TAGS.contains(&&tag[..]),
            "{:?}",
            String::from_utf8_lossy(&html)
        );
        let handlers = page
            .get_attribute_names_with_prefix(b"on")
            .unwrap_or_default();
        assert!(handlers.is_empty(), "{:?}", String::from_utf8_lossy(&html));
        // `esc_url()` leaves a path as it is, colons and all.
        if let Some(Attribute::Value(href)) = page.get_attribute(b"href")
            && href.first() != Some(&b'/')
        {
            let clean = wp_kses_bad_protocol(&href, &ALLOWED_PROTOCOLS);
            assert_eq!(clean, href, "{:?}", String::from_utf8_lossy(&html));
        }
    }
    if let Ok(link) = feed_link(&site, URL.as_bytes(), 0) {
        assert!(!link.iter().any(|b| b"\"'<> ".contains(b)));
        assert!(link.is_empty() || link[..4].eq_ignore_ascii_case(b"http"));
    }
});
