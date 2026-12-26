// SPDX-License-Identifier: AGPL-3.0-or-later

//! A page of another site and its oEmbed answer, JSON or XML, any bytes,
//! never panic; what a site outside WordPress's list of providers gets into
//! the content is a link, a picture, a quote and a sandboxed frame, with no
//! event handler, and every address in it one kses lets through.

#![no_main]

use std::sync::LazyLock;

use hyscribe_html::{Attribute, TagProcessor};
use hyscribe_kses::{ALLOWED_PROTOCOLS, wp_kses_bad_protocol};
use hyscribe_model::{Post, PostQuery, Term};
use hyscribe_render::outbound::{EmbedHosts, Get};
use hyscribe_render::rest::Rendering;
use hyscribe_render::site::{Request, Response, Site};
use hyscribe_render::theme::{Theme, twentytwentyfive};
use libfuzzer_sys::fuzz_target;

static THEME: LazyLock<Theme> = LazyLock::new(twentytwentyfive);

static HOSTS: LazyLock<EmbedHosts> = LazyLock::new(|| EmbedHosts {
    providers: false,
    hosts: vec![b"pages.example".to_vec()],
});

const URL: &[u8] = b"https://pages.example/one";
const TAGS: [&[u8]; 6] = [b"P", b"BR", b"A", b"IMG", b"BLOCKQUOTE", b"IFRAME"];

/// A site beside one that answers `page` at the address and `answer` at any
/// other.
struct Fuzzed<'a> {
    page: &'a [u8],
    answer: &'a [u8],
}

impl Site for Fuzzed<'_> {
    fn option(&self, _: &str) -> Option<Vec<u8>> {
        None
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
    fn embed_hosts(&self) -> &EmbedHosts {
        &HOSTS
    }
    fn remote_get(&self, url: &[u8], _: &Get) -> Option<Result<Response, Vec<u8>>> {
        let body = if url == URL { self.page } else { self.answer };
        Some(Ok(Response {
            status: 200,
            headers: Vec::new(),
            body: body.to_vec(),
        }))
    }
}

fn check(page: &[u8], answer: &[u8]) {
    let site = Fuzzed { page, answer };
    let post = Post {
        id: 1,
        content: URL.to_vec(),
        ..Post::default()
    };
    let request = Request::default();
    let html = Rendering::new(&THEME, &site, &request).the_content(&post);
    let shown = || String::from_utf8_lossy(&html).into_owned();
    let mut found = TagProcessor::new(&html);
    while found.next_tag(None, None) {
        let tag = found.get_tag().unwrap_or_default();
        assert!(TAGS.contains(&&tag[..]), "{:?}", shown());
        let handlers = found
            .get_attribute_names_with_prefix(b"on")
            .unwrap_or_default();
        assert!(handlers.is_empty(), "{:?}", shown());
        for name in [&b"href"[..], b"src"] {
            if let Some(Attribute::Value(url)) = found.get_attribute(name) {
                let clean = wp_kses_bad_protocol(&url, &ALLOWED_PROTOCOLS);
                assert_eq!(clean, url, "{:?}", shown());
            }
        }
        if tag == b"IFRAME" {
            let sandbox = found.get_attribute(b"sandbox");
            let scripts = Attribute::Value(b"allow-scripts".to_vec());
            assert_eq!(sandbox, Some(scripts), "{:?}", shown());
        }
    }
}

// The page and the answer are split at the first 0xFF. The answer is read
// again through pages that link it, so it needs no such page of its own.
fuzz_target!(|data: &[u8]| {
    let mut parts = data.splitn(2, |b| *b == 0xFF);
    let page = parts.next().unwrap_or_default();
    let answer = parts.next().unwrap_or(page);
    check(page, answer);
    check(
        b"<link type='application/json+oembed' href='https://pages.example/json'>",
        answer,
    );
    check(
        b"<link type='text/xml+oembed' href='https://pages.example/xml'>",
        answer,
    );
});
