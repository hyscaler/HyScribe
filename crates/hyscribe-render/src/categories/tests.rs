// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_model::{Post, PostQuery, Term};
use hyscribe_phpser::{Key, Value, json_decode, parse_str};
use hyscribe_testkit::unhex;

use crate::fixture::{DefaultInstall, NoData};
use crate::site::{Archive, Request, Site, Taxonomy};
use crate::template::Renderer;
use crate::theme::twentytwentyfive;

/// The default install with the oracle's terms and term posts.
struct Categorized {
    site: DefaultInstall,
    state: Value,
}

impl Categorized {
    fn taxonomy(&self, taxonomy: &str, part: &str) -> Vec<Value> {
        self.state
            .get_path(&[taxonomy, part])
            .and_then(Value::as_array)
            .unwrap_or_default()
            .iter()
            .map(|(_, v)| v.clone())
            .collect()
    }
}

fn field(row: &Value, i: i64) -> &Value {
    row.get(&Key::Int(i)).unwrap()
}

fn term(row: &Value) -> Term {
    Term {
        id: field(row, 0).to_int() as u64,
        name: field(row, 1).to_php_string(),
        slug: field(row, 2).to_php_string(),
        parent: field(row, 3).to_int() as u64,
        count: field(row, 4).to_int() as u64,
        ..Term::default()
    }
}

impl Site for Categorized {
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

    fn term(&self, id: u64, taxonomy: &str) -> Option<Term> {
        self.taxonomy_terms(taxonomy)
            .into_iter()
            .find(|t| t.id == id)
    }

    fn taxonomy_terms(&self, taxonomy: &str) -> Vec<Term> {
        self.taxonomy(taxonomy, "terms").iter().map(term).collect()
    }

    fn term_posts(&self, taxonomy: &str) -> Vec<(u64, u64)> {
        let pair = |row: &Value| (field(row, 0).to_int() as u64, field(row, 1).to_int() as u64);
        self.taxonomy(taxonomy, "posts").iter().map(pair).collect()
    }

    /// Signed as the oracle's `salt` filter signs.
    fn wp_hash(&self, data: &[u8]) -> Option<String> {
        Some(hyscribe_phpser::hash_hmac_md5(data, b"test-salt"))
    }
}

/// Every case of `reference/categories/golden.sh`, in its order: the
/// count of categories blocks, which numbers dropdowns, and whether a
/// categories widget has printed its first dropdown carry over as PHP's
/// statics do.
#[test]
fn matches_php() {
    let theme = twentytwentyfive();
    let golden = include_str!("../../tests/golden/categories.tsv");
    let (mut blocks, mut dropdown_used) = (0, false);
    let mut failures = Vec::new();
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let (markup, query, php) = (unhex(fields[0]), unhex(fields[1]), unhex(fields[3]));
        let site = Categorized {
            site: DefaultInstall {
                home: b"http://127.0.0.1:8081".to_vec(),
            },
            state: json_decode(&unhex(fields[2])).unwrap(),
        };
        let archive = site
            .state
            .get_str("queried")
            .and_then(Value::as_array)
            .map(|queried| {
                let taxonomy = queried[0].1.to_php_string();
                let kind = if taxonomy == b"post_tag" {
                    Taxonomy::Tag
                } else {
                    Taxonomy::Category
                };
                let id = queried[1].1.to_int() as u64;
                let name = String::from_utf8(taxonomy).unwrap();
                Archive::Term(kind, site.term(id, &name))
            });
        let request = Request {
            archive,
            vars: parse_str(&query),
            ..Request::default()
        };
        let mut renderer = Renderer::new(&theme, &site, &request);
        renderer.categories_blocks = blocks;
        renderer.categories_dropdown_used = dropdown_used;
        let ours = renderer.render(&markup);
        (blocks, dropdown_used) = (
            renderer.categories_blocks,
            renderer.categories_dropdown_used,
        );
        if ours != php {
            failures.push(format!(
                "{} {}\n  php:  {}\n  ours: {}",
                String::from_utf8_lossy(&markup),
                String::from_utf8_lossy(&query),
                String::from_utf8_lossy(&php),
                String::from_utf8_lossy(&ours)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(3)].join("\n")
    );
    assert_eq!(golden.lines().count(), 232);
}

/// Terms whose parents are missing or loop, as only inconsistent data
/// has them, with the posts in each.
struct Inconsistent {
    terms: Vec<Term>,
    posts: Vec<(u64, u64)>,
}

impl Site for Inconsistent {
    fn option(&self, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn home_url(&self) -> Vec<u8> {
        Vec::new()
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

    fn taxonomy_terms(&self, _: &str) -> Vec<Term> {
        self.terms.clone()
    }

    fn term_posts(&self, _: &str) -> Vec<(u64, u64)> {
        self.posts.clone()
    }
}

fn render(site: &dyn Site, attributes: &str) -> String {
    let theme = twentytwentyfive();
    let request = Request::default();
    let markup = format!("<!-- wp:categories {attributes} /-->");
    let html = Renderer::new(&theme, site, &request).render(markup.as_bytes());
    String::from_utf8(html).unwrap()
}

/// `Walker::walk()` with no top level takes the first parent not listed as
/// the root; terms under parents not listed come last, flat; a term with
/// no name prints only its closing tag.
#[test]
fn trees_with_missing_parents() {
    let term = |id, name: &str, parent| Term {
        id,
        name: name.as_bytes().to_vec(),
        slug: name.as_bytes().to_vec(),
        parent,
        count: 1,
        ..Term::default()
    };
    let tree = r#"{"showHierarchy":true}"#;
    let rooted = Inconsistent {
        terms: vec![
            term(12, "c", 10),
            term(10, "a", 99),
            term(11, "b", 99),
            term(16, "f", 10),
        ],
        posts: Vec::new(),
    };
    let html = render(&rooted, tree);
    let (a, b, c) = (
        html.find("cat-item-10").unwrap(),
        html.find("cat-item-11").unwrap(),
        html.find("cat-item-12").unwrap(),
    );
    let f = html.find("cat-item-16").unwrap();
    let levels = html.matches("<ul class='children'>").count();
    assert!(a < c && c < f && f < b && levels == 1, "{html}");
    let orphaned = Inconsistent {
        terms: vec![term(14, "e", 0), term(13, "d", 50), term(15, "", 0)],
        posts: Vec::new(),
    };
    let html = render(&orphaned, tree);
    assert!(html.find("cat-item-14").unwrap() < html.find("cat-item-13").unwrap());
    assert!(
        !html.contains("children") && !html.contains("cat-item-15"),
        "{html}"
    );
    assert_eq!(html.matches("</li>").count(), 3);
}

/// Parents that loop end `_pad_term_counts()`'s and `get_term_children()`'s
/// climbs; the walk shows each term once.
#[test]
fn parents_in_a_loop() {
    let term = |id, parent, count| Term {
        id,
        name: format!("t{id}").into_bytes(),
        slug: format!("t{id}").into_bytes(),
        parent,
        count,
        ..Term::default()
    };
    let site = Inconsistent {
        terms: vec![term(20, 21, 0), term(21, 20, 0)],
        posts: vec![(20, 1)],
    };
    let html = render(&site, r#"{"showHierarchy":true,"showPostCounts":true}"#);
    assert_eq!(html.matches("</a> (1)").count(), 2, "{html}");
    let empty = render(&site, r#"{"showHierarchy":true}"#);
    assert!(empty.contains("cat-item-none"), "{empty}");
}

/// Runs `work` on a thread with a small stack and waits for it a while, so
/// a loop fails the test and a stack overflow aborts it.
fn bounded<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || {
            let _ = sender.send(work());
        })
        .unwrap();
    receiver
        .recv_timeout(std::time::Duration::from_secs(20))
        .expect("the render did not finish")
}

fn chain_term(id: u64, parent: u64, count: u64) -> Term {
    Term {
        id,
        name: format!("t{id}").into_bytes(),
        slug: format!("t{id}").into_bytes(),
        parent,
        count,
        ..Term::default()
    }
}

/// `get_ancestors()` stops at a repeat: two terms parented to each other,
/// with the archive's term under them, still render.
#[test]
fn archive_term_under_a_parent_loop() {
    let html = bounded(|| {
        let site = Inconsistent {
            terms: vec![
                chain_term(20, 21, 1),
                chain_term(21, 20, 1),
                chain_term(22, 20, 1),
                chain_term(23, 0, 1),
            ],
            posts: Vec::new(),
        };
        let theme = twentytwentyfive();
        let request = Request {
            archive: Some(Archive::Term(
                Taxonomy::Category,
                Some(chain_term(22, 20, 1)),
            )),
            ..Request::default()
        };
        let markup = br#"<!-- wp:categories {"showHierarchy":true} /-->"#;
        String::from_utf8(Renderer::new(&theme, &site, &request).render(markup)).unwrap()
    });
    assert!(html.contains("cat-item-22 current-cat"), "{html}");
    assert!(html.contains("cat-item-20 current-cat-parent"), "{html}");
    assert!(html.contains("cat-item-21 current-cat-ancestor"), "{html}");
}

/// A chain of terms deeper than the walk's cut renders without a stack
/// overflow, nested to the cut and flat below it.
#[test]
fn term_chain_deeper_than_the_cut() {
    let html = bounded(|| {
        let terms = (1..=3000).map(|id| chain_term(id, id - 1, 1)).collect();
        let site = Inconsistent {
            terms,
            posts: Vec::new(),
        };
        render(&site, r#"{"showHierarchy":true,"showEmpty":true}"#)
    });
    assert_eq!(html.matches("</li>").count(), 3000);
    assert_eq!(
        html.matches("<ul class='children'>").count(),
        crate::pages::MAX_TREE_DEPTH
    );
    assert!(html.contains("cat-item-3000"));
}

/// A deep tree whose only used term is its leaf keeps every term above it
/// in time linear in the terms, not cubic.
#[test]
fn deep_tree_hides_empty_in_time() {
    let started = std::time::Instant::now();
    let html = bounded(|| {
        let terms = (1..=1500)
            .map(|id| chain_term(id, id - 1, u64::from(id == 1500)))
            .collect();
        let site = Inconsistent {
            terms,
            posts: Vec::new(),
        };
        render(&site, r#"{"showHierarchy":true}"#)
    });
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    assert_eq!(html.matches("</li>").count(), 1500);
}

/// A taxonomy that is not registered renders nothing, as in WordPress 7.2.
#[test]
fn unregistered_taxonomy_renders_nothing() {
    let site = Inconsistent {
        terms: Vec::new(),
        posts: Vec::new(),
    };
    for attrs in [
        r#"{"taxonomy":"nope","displayAsDropdown":true}"#,
        r#"{"taxonomy":"nope"}"#,
    ] {
        assert_eq!(render(&site, attrs), "", "{attrs}");
    }
}

/// Every taxonomy core registers is listed as PHP 7.2 lists it: its own
/// "none" item, and a dropdown named by no query variable.
#[test]
fn registered_taxonomies_list_their_none_item() {
    for (taxonomy, none, select) in [
        ("nav_menu", "No tags", "Select Navigation Menu"),
        ("link_category", "No tags", "Select Link Category"),
        ("wp_theme", "No tags", "Select Theme"),
        (
            "wp_template_part_area",
            "No tags",
            "Select Template Part Area",
        ),
        (
            "wp_pattern_category",
            "No pattern categories",
            "Select Pattern Category",
        ),
    ] {
        let html = render(&NoData, &format!(r#"{{"taxonomy":"{taxonomy}"}}"#));
        let item = format!("<li class=\"cat-item-none\">{none}</li></ul>");
        assert!(html.ends_with(&item), "{html}");
        let html = render(
            &NoData,
            &format!(r#"{{"taxonomy":"{taxonomy}","displayAsDropdown":true}}"#),
        );
        assert!(html.contains(" name='' id="), "{html}");
        assert!(html.contains(&format!(">{select}</option>")), "{html}");
    }
}

#[test]
fn no_term_data_lists_nothing() {
    let html = render(&NoData, r#"{"showHierarchy":true,"showPostCounts":true}"#);
    assert!(
        html.contains("<li class=\"cat-item-none\">No categories</li>"),
        "{html}"
    );
}

/// With no terms, the dropdown's only option is "none", selected; on a
/// post format archive, its format is the current term.
#[test]
fn empty_dropdowns_and_format_archives() {
    let html = render(&NoData, r#"{"displayAsDropdown":true}"#);
    assert!(
        html.contains("<option value='-1' selected='selected'>Select Category</option>"),
        "{html}"
    );
    let aside = Term {
        id: 30,
        name: b"Aside".to_vec(),
        slug: b"post-format-aside".to_vec(),
        ..Term::default()
    };
    let site = Inconsistent {
        terms: vec![Term {
            count: 1,
            ..aside.clone()
        }],
        posts: Vec::new(),
    };
    let theme = twentytwentyfive();
    let request = Request {
        archive: Some(Archive::Term(Taxonomy::Format, Some(aside))),
        ..Request::default()
    };
    let markup = br#"<!-- wp:categories {"taxonomy":"post_format"} /-->"#;
    let html = String::from_utf8(Renderer::new(&theme, &site, &request).render(markup)).unwrap();
    assert!(html.contains("cat-item-30 current-cat"), "{html}");
}

/// Terms only, with `Site`'s default answer for the posts in them.
struct TermsOnly(Vec<Term>);

impl Site for TermsOnly {
    fn option(&self, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn home_url(&self) -> Vec<u8> {
        Vec::new()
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

    fn taxonomy_terms(&self, _: &str) -> Vec<Term> {
        self.0.clone()
    }
}

/// An archive of another taxonomy marks nothing current, nor selects in
/// a dropdown of this one, though its term's ID or slug is the same.
#[test]
fn other_taxonomies_archives() {
    let term = |id, slug: &str| Term {
        id,
        name: slug.as_bytes().to_vec(),
        slug: slug.as_bytes().to_vec(),
        ..Term::default()
    };
    let site = TermsOnly(vec![Term {
        count: 1,
        ..term(1, "shared")
    }]);
    let theme = twentytwentyfive();
    let show = |kind, markup: &[u8]| {
        let request = Request {
            archive: Some(Archive::Term(kind, Some(term(1, "shared")))),
            ..Request::default()
        };
        String::from_utf8(Renderer::new(&theme, &site, &request).render(markup)).unwrap()
    };
    let list = show(Taxonomy::Tag, b"<!-- wp:categories /-->");
    assert!(!list.contains("current-cat"), "{list}");
    let tags = br#"<!-- wp:categories {"taxonomy":"post_tag","displayAsDropdown":true} /-->"#;
    assert!(!show(Taxonomy::Category, tags).contains("selected=\"selected\""));
    // Without posts in its terms, `Site` leaves every count as it is.
    let counts = TermsOnly(vec![term(0, "zero"), term(1, "one")]);
    let html = render(
        &counts,
        r#"{"showHierarchy":true,"showPostCounts":true,"showEmpty":true}"#,
    );
    assert_eq!(html.matches("</a> (0)").count(), 2, "{html}");
    // Without term data, nothing to show even with the empty ones.
    assert!(render(&NoData, r#"{"showEmpty":true}"#).contains("No categories"));
}

/// `wp_list_categories` is handed the list and the arguments the block
/// passes, in PHP's order, for a list with items and one with none.
#[test]
fn the_list_categories_filter_is_handed_the_blocks_arguments() {
    use crate::recorder::Recorder;
    use hyscribe_model::hooks::scoped;

    let (extension, calls) = Recorder::answering(&["wp_list_categories"], "<!--x-->");
    let site = TermsOnly(vec![chain_term(3, 0, 2)]);
    let plain = render(&site, r#"{"showPostCounts":true}"#);
    let marked = scoped(&extension, || {
        render(&site, r#"{"showPostCounts":true,"showOnlyTopLevel":true}"#)
    });
    let empty = scoped(&extension, || render(&NoData, r#"{"taxonomy":"post_tag"}"#));
    assert!(!plain.contains("<!--x-->"));
    assert!(marked.ends_with("<!--x--></ul>"), "{marked}");
    assert!(
        empty.ends_with("<li class=\"cat-item-none\">No tags</li><!--x--></ul>"),
        "{empty}"
    );
    let calls = calls.lock().unwrap();
    assert_eq!(calls.len(), 2);
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let expected = Value::Array(vec![
        (key("echo"), Value::Bool(false)),
        (key("hierarchical"), Value::Bool(false)),
        (key("orderby"), text("name")),
        (key("show_count"), Value::Bool(true)),
        (key("taxonomy"), text("category")),
        (key("title_li"), text("")),
        (key("hide_empty"), Value::Bool(true)),
        (key("parent"), Value::Int(0)),
        (key("show_option_none"), text("No categories")),
    ]);
    assert_eq!(calls[0].1[1], expected);
    assert_eq!(
        calls[1].1[1].get_str("taxonomy").map(Value::to_php_string),
        Some(b"post_tag".to_vec())
    );
}
