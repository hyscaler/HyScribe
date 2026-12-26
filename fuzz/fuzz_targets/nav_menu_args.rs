// SPDX-License-Identifier: AGPL-3.0-or-later

//! The arguments a theme hands `wp_nav_menu()`, JSON of any shape, with the
//! format of its wrapper, over a menu whose stored item is the input's too:
//! never a panic, and markup of a bounded size.

#![no_main]

use hyscribe_model::{Post, PostQuery, Term};
use hyscribe_phpser::json_decode;
use hyscribe_render::site::{Request, Site};
use hyscribe_render::{NavMenu, NavMenuArgs, Printed, wp_nav_menu};
use libfuzzer_sys::fuzz_target;

/// A site of one menu with one item, whose stored values are the input.
struct Fuzzed<'a>(&'a [u8]);

impl Fuzzed<'_> {
    fn menu(&self) -> Term {
        Term {
            id: 2,
            name: b"Main".to_vec(),
            slug: b"main".to_vec(),
            count: 1,
            ..Term::default()
        }
    }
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
    fn post_meta(&self, _: u64, key: &str) -> Option<Vec<u8>> {
        Some(match key {
            "_menu_item_type" | "_menu_item_object" => b"custom".to_vec(),
            "_menu_item_menu_item_parent" => b"0".to_vec(),
            _ => self.0.to_vec(),
        })
    }
    fn term(&self, _: u64, _: &str) -> Option<Term> {
        Some(self.menu())
    }
    fn taxonomy_terms(&self, _: &str) -> Vec<Term> {
        vec![self.menu()]
    }
    fn query(&self, _: &PostQuery) -> Vec<Post> {
        vec![Post {
            id: 5,
            title: self.0.to_vec(),
            content: self.0.to_vec(),
            excerpt: self.0.to_vec(),
            status: "publish".into(),
            post_type: "nav_menu_item".into(),
            ..Post::default()
        }]
    }
}

// The arguments and the item's stored values are split at the first NUL.
fuzz_target!(|data: &[u8]| {
    let mut parts = data.splitn(2, |b| *b == 0);
    let given = json_decode(parts.next().unwrap_or_default()).unwrap_or_default();
    let site = Fuzzed(parts.next().unwrap_or(b"Item"));
    let args = NavMenuArgs::parse(&site, &given);
    let mut printed = Printed::default();
    for _ in 0..2 {
        let menu = wp_nav_menu(&site, &Request::default(), &args, &mut printed);
        if let NavMenu::Printed(markup) = menu {
            assert!(markup.len() <= 16 << 20, "{} bytes", markup.len());
        }
    }
});
