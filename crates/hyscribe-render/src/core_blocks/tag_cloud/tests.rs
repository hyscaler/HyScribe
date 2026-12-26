// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_model::{Post, PostQuery, Term};
use hyscribe_phpser::json_decode;
use hyscribe_testkit::unhex;

use super::tag_buttons;
use crate::blocks::parse_blocks;
use crate::core_blocks::render;
use crate::fixture::DefaultInstall;
use crate::site::{Request, Site};
use crate::template::Renderer;
use crate::theme::twentytwentyfive;

/// The default install with the terms a case gives `get_terms()`, also
/// for the tag cloud widget's golden.
pub(crate) struct Tagged {
    pub(crate) site: DefaultInstall,
    pub(crate) terms: Vec<Term>,
}

/// A golden's JSON terms: ID, name, slug and count.
pub(crate) fn golden_terms(json: &[u8]) -> Vec<Term> {
    json_decode(json)
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|(_, t)| {
            let field = |i: i64| t.get(&hyscribe_phpser::Key::Int(i)).unwrap();
            Term {
                id: field(0).to_int() as u64,
                name: field(1).to_php_string(),
                slug: field(2).to_php_string(),
                count: field(3).to_int() as u64,
                ..Term::default()
            }
        })
        .collect()
}

impl Site for Tagged {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.site.option(name)
    }

    fn home_url(&self) -> Vec<u8> {
        self.site.home_url()
    }

    fn post(&self, id: u64) -> Option<Post> {
        self.site.post(id)
    }

    fn post_terms(&self, post_id: u64, taxonomy: &str) -> Vec<Term> {
        self.site.post_terms(post_id, taxonomy)
    }

    fn post_meta(&self, post_id: u64, key: &str) -> Option<Vec<u8>> {
        self.site.post_meta(post_id, key)
    }

    fn query(&self, query: &PostQuery) -> Vec<Post> {
        self.site.query(query)
    }

    fn cloud_terms(&self, _: &str, limit: u64) -> Vec<Term> {
        let limit = usize::try_from(limit).unwrap();
        self.terms.iter().take(limit).cloned().collect()
    }

    /// The same terms for a category cloud: `terms_pre_query` skips the
    /// tree's handling, and the sets are already most used first.
    fn taxonomy_terms(&self, _: &str) -> Vec<Term> {
        self.terms.clone()
    }

    /// Under the salt the widget oracle fixes, `test-salt`.
    fn wp_hash(&self, data: &[u8]) -> Option<String> {
        Some(hyscribe_phpser::hash_hmac_md5(data, b"test-salt"))
    }
}

/// Every case of `reference/tag-cloud/golden.sh`, through the render
/// callback, as the oracle leaves out the elements support.
#[test]
fn matches_php() {
    let theme = twentytwentyfive();
    let request = Request::default();
    let golden = include_str!("../../../tests/golden/tag-cloud.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let (markup, terms, php) = (
            unhex(fields[0]),
            golden_terms(&unhex(fields[1])),
            unhex(fields[2]),
        );
        let site = Tagged {
            site: DefaultInstall {
                home: b"http://127.0.0.1:8081".to_vec(),
            },
            terms,
        };
        let context = Renderer::new(&theme, &site, &request).context;
        let block = &parse_blocks(&markup)[0];
        let attrs = block.attrs.as_deref().unwrap_or_default();
        let ours = render(&context, "core/tag-cloud", attrs, b"").unwrap();
        if ours != php {
            failures.push(format!(
                "{} {:?}\n  php:  {}\n  ours: {}",
                String::from_utf8_lossy(&markup),
                String::from_utf8_lossy(&unhex(fields[1])),
                String::from_utf8_lossy(&php),
                String::from_utf8_lossy(&ours)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(4)].join("\n")
    );
    assert_eq!(golden.lines().count(), 102);
}

/// The classic editor's most used tags are buttons, as the recorded
/// `get-tagcloud` answers have them, and nothing without a used one.
#[test]
fn the_most_used_tags_are_buttons() {
    let tagged = |terms| Tagged {
        site: DefaultInstall {
            home: b"http://127.0.0.1:8081".to_vec(),
        },
        terms,
    };
    let terms = golden_terms(br#"[[974,"Tall","tall",1],[975,"Blue &amp; green","blue",3]]"#);
    let buttons = tag_buttons(&tagged(terms), ("post_tag", false));
    let button = |id, at, size, count, name| {
        format!(
            "<li><a href=\"#\" role=\"button\" class=\"tag-cloud-link tag-link-{id} \
             tag-link-position-{at}\" style=\"font-size: {size}pt;\" \
             aria-label=\"{name} ({count})\">{name}</a></li>"
        )
    };
    assert_eq!(
        String::from_utf8(buttons).unwrap(),
        format!(
            "<ul class='wp-tag-cloud' role='list'>\n\t{}\n\t{}\n</ul>\n",
            button(975, 1, 22, "3 items", "Blue &amp; green"),
            button(974, 2, 8, "1 item", "Tall"),
        )
    );
    assert!(tag_buttons(&tagged(Vec::new()), ("post_tag", false)).is_empty());
}
