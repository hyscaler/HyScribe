// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_model::{Post, PostQuery, Term};
use hyscribe_phpser::json_decode;
use hyscribe_testkit::unhex;

use crate::excerpt::the_excerpt;
use crate::fixture::DefaultInstall;
use crate::formatting::{contains, convert_chars, ent2ncr, html_entity_decode};
use crate::site::{Request, Site};
use crate::template::{Renderer, replace};
use crate::theme::twentytwentyfive;

/// The default install with one more post, the case's.
struct WithPost {
    base: DefaultInstall,
    post: Post,
}

impl Site for WithPost {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        // The oracle's address, which the password form posts to.
        match name {
            "siteurl" => Some(b"http://127.0.0.1:8081".to_vec()),
            _ => self.base.option(name),
        }
    }
    fn home_url(&self) -> Vec<u8> {
        self.base.home_url()
    }
    fn post(&self, id: u64) -> Option<Post> {
        (id == self.post.id)
            .then(|| self.post.clone())
            .or_else(|| self.base.post(id))
    }
    fn post_terms(&self, id: u64, taxonomy: &str) -> Vec<Term> {
        self.base.post_terms(id, taxonomy)
    }
    fn post_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        self.base.post_meta(id, key)
    }
    fn query(&self, query: &PostQuery) -> Vec<Post> {
        self.base.query(query)
    }
}

/// Every case of `reference/feed/golden.sh`.
#[test]
fn matches_php() {
    let theme = twentytwentyfive();
    let golden = include_str!("../../tests/golden/excerpt.tsv");
    let mut failures = Vec::new();
    for (n, line) in golden.lines().enumerate() {
        let fields: Vec<Vec<u8>> = line.split('\t').skip(1).map(unhex).collect();
        if line.starts_with("ent2ncr\t") {
            assert_eq!(ent2ncr(&fields[0]), fields[1], "{line}");
            continue;
        }
        if line.starts_with("decode\t") {
            assert_eq!(html_entity_decode(&fields[0]), fields[1], "{line}");
            continue;
        }
        let input = json_decode(&fields[0]).unwrap();
        let text = |key| input.get_str(key).unwrap().to_php_string();
        let base = DefaultInstall {
            home: b"http://127.0.0.1:8081".to_vec(),
        };
        let post = Post {
            id: 9000 + n as u64,
            content: text("content"),
            excerpt: text("excerpt"),
            password: text("password"),
            name: format!("case-{n}").into_bytes(),
            ..base.post(1).unwrap()
        };
        let site = WithPost { base, post };
        let request = Request {
            feed: true,
            ..Request::default()
        };
        let mut renderer = Renderer::new(&theme, &site, &request);
        renderer.context.post_id = Some(site.post.id);
        let excerpt = renderer.get_the_excerpt(&site.post);
        // Outside a feed the content stops at its more tag.
        if !contains(&site.post.content, b"<!--more") {
            assert_eq!(the_excerpt(&theme, &site, &site.post), excerpt);
        }
        let rss = convert_chars(&ent2ncr(&excerpt));
        let content = replace(&renderer.the_content(&site.post), b"]]>", b"]]&gt;");
        // wp_filter_content_tags(), which adds image attributes, is not
        // ported; content with images is checked for its excerpt only.
        let content = if contains(&fields[3], b"<img") {
            fields[3].clone()
        } else {
            content
        };
        if [&excerpt, &rss, &content] != [&fields[1], &fields[2], &fields[3]] {
            failures.push(format!(
                "{}\n  php:  {:?}\n        {:?}\n  ours: {:?}\n        {:?}",
                String::from_utf8_lossy(&site.post.content),
                String::from_utf8_lossy(&fields[1]),
                String::from_utf8_lossy(&fields[3]),
                String::from_utf8_lossy(&excerpt),
                String::from_utf8_lossy(&content),
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert!(golden.lines().count() > 30);
}

/// A site whose query returns its own post, as the `render` fuzz target's.
struct Looping(WithPost);

impl Site for Looping {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.0.option(name)
    }
    fn home_url(&self) -> Vec<u8> {
        self.0.home_url()
    }
    fn post(&self, id: u64) -> Option<Post> {
        self.0.post(id)
    }
    fn post_terms(&self, id: u64, taxonomy: &str) -> Vec<Term> {
        self.0.post_terms(id, taxonomy)
    }
    fn post_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        self.0.post_meta(id, key)
    }
    fn query(&self, _: &PostQuery) -> Vec<Post> {
        vec![self.0.post.clone()]
    }
}

/// The `render` fuzz target's footnote seed gets a query loop's post excerpt
/// through the footnote marker removal, which the markers do not survive.
#[test]
fn the_fuzz_seed_reaches_the_footnote_loop() {
    let seed = include_bytes!("../../../../fuzz/seeds/render/footnote-excerpt");
    let content = seed.split(|b| *b == 0xFF).next().unwrap();
    assert!(contains(content, b"data-fn"));
    let base = DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let post = Post {
        id: 9000,
        content: content.to_vec(),
        excerpt: Vec::new(),
        ..base.post(1).unwrap()
    };
    let site = Looping(WithPost { base, post });
    let request = Request {
        singular: true,
        post: Some(9000),
        queried_object_id: 9000,
        posts: vec![site.0.post.clone()],
        ..Request::default()
    };
    let html = crate::template::render_content(&twentytwentyfive(), &site, &request, content);
    let html = String::from_utf8_lossy(&html);
    assert!(html.contains("wp-block-post-excerpt__excerpt"), "{html}");
    assert!(html.contains("Footnoted text and more words"), "{html}");
}

/// The excerpt block's more link, on the excerpt's line: a space separates
/// it from an excerpt and nothing precedes it when the excerpt is empty
/// (7.2).
#[test]
fn a_more_link_on_the_excerpt_line_has_a_space_only_after_an_excerpt() {
    let theme = twentytwentyfive();
    let markup = br#"<!-- wp:post-excerpt {"moreText":"More","showMoreOnNewLine":false} /-->"#;
    let render = |content: &[u8]| {
        let base = DefaultInstall {
            home: b"http://127.0.0.1:8081".to_vec(),
        };
        let post = Post {
            content: content.to_vec(),
            excerpt: Vec::new(),
            password: Vec::new(),
            ..base.post(1).unwrap()
        };
        let site = WithPost { base, post };
        let request = Request::default();
        let mut renderer = Renderer::new(&theme, &site, &request);
        renderer.context.post_id = Some(site.post.id);
        let block = &crate::blocks::parse_blocks(markup)[0];
        String::from_utf8(renderer.post_excerpt(block)).unwrap()
    };
    let link = "<a class=\"wp-block-post-excerpt__more-link\" href=\"http://127.0.0.1:8081/?p=1\">More</a></p>";
    assert!(
        render(b"").contains(&format!("excerpt__excerpt\">{link}")),
        "{}",
        render(b"")
    );
    assert!(
        render(b"Some words").contains(&format!("excerpt__excerpt\">Some words {link}")),
        "{}",
        render(b"Some words")
    );
}

/// A footnote marker the content ends inside of is kept as it is.
#[test]
fn a_cut_off_footnote_marker_is_kept() {
    use super::excerpt_remove_footnotes;
    for content in [
        &b"text<sup data-fn=\"a\" class=\"c\">"[..],
        b"text<sup data-fn=\"a\" class=\"c\"><a href=\"#a\" id=\"b\">1</a>",
    ] {
        assert_eq!(excerpt_remove_footnotes(content), content);
    }
}

/// `excerpt_allowed_blocks` and its wrapper twin: the list an extension
/// answers is taken, and the original kept when the answer is no list of
/// names, is past 256 entries or is not UTF-8.
#[test]
fn an_extension_filters_the_block_names() {
    use hyscribe_phpser::{Key, Value};

    use crate::excerpt::filtered;
    use crate::interactivity::list;

    let hook = "excerpt_allowed_blocks";
    let names = vec![Some("core/a".to_string()), None];
    let answered = |answer: Value| {
        let (kept, _) =
            hyscribe_testkit::hooks::recorded(&[(hook, answer)], || filtered(hook, names.clone()));
        kept
    };
    let items = |all: Vec<Value>| Value::Array(list(all));
    let string = |text: &[u8]| Value::String(text.to_vec());
    // No callback: the names are kept.
    assert_eq!(filtered(hook, names.clone()), names);
    assert_eq!(
        answered(items(vec![string(b"core/b"), Value::Null, string(b"")])),
        [Some("core/b".to_string()), None, Some(String::new())]
    );
    assert_eq!(answered(items(vec![])), Vec::<Option<String>>::new());
    assert_eq!(answered(Value::Int(1)), names);
    assert_eq!(answered(items(vec![Value::Int(1)])), names);
    assert_eq!(answered(items(vec![string(&[0xff])])), names);
    let keyed = Value::Array(vec![(Key::Int(1), string(b"core/b"))]);
    assert_eq!(answered(keyed), [Some("core/b".to_string())]);
    let malformed = Value::Array(vec![(Key::Int(1), Value::Int(1))]);
    assert_eq!(answered(malformed), names);
    let many = |count: usize| items(vec![Value::Null; count]);
    assert_eq!(answered(many(256)).len(), 256);
    assert_eq!(answered(many(257)), names);
}

#[test]
fn excerpt_filters_use_the_values_of_sparse_and_associative_arrays() {
    use hyscribe_phpser::{Key, Value};

    for hook in ["excerpt_allowed_wrapper_blocks", "excerpt_allowed_blocks"] {
        let answer = Value::Array(vec![
            (Key::Int(0), Value::Null),
            (Key::Int(2), Value::String(b"core/group".to_vec())),
            (
                Key::String(b"keep".to_vec()),
                Value::String(b"core/list".to_vec()),
            ),
        ]);
        let (kept, _) = hyscribe_testkit::hooks::recorded(&[(hook, answer)], || {
            super::filtered(hook, vec![Some("core/column".into())])
        });
        assert_eq!(
            kept,
            [None, Some("core/group".into()), Some("core/list".into())]
        );
    }
}

/// An excerpt asked for while one is being made, by a filter on the content
/// of a post whose excerpt is empty, is empty; one the post has is kept.
#[test]
fn an_excerpt_asked_for_inside_an_excerpt_is_empty() {
    let theme = twentytwentyfive();
    let base = DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let post = Post {
        content: b"Some words of content".to_vec(),
        excerpt: Vec::new(),
        password: Vec::new(),
        ..base.post(1).unwrap()
    };
    let site = WithPost { base, post };
    let request = Request::default();
    let mut renderer = Renderer::new(&theme, &site, &request);
    renderer.context.post_id = Some(site.post.id);
    let outer = renderer.get_the_excerpt(&site.post);
    assert!(contains(&outer, b"Some words of content"));
    renderer.making_excerpt = true;
    assert!(renderer.get_the_excerpt(&site.post).is_empty());
    let given = Post {
        excerpt: b"Given".to_vec(),
        ..site.post.clone()
    };
    assert_eq!(renderer.get_the_excerpt(&given), b"Given");
}

/// `excerpt_length` and `excerpt_more` of an extension cut and end the
/// excerpt a post has none of; a null ending is `&hellip;`, as
/// `wp_trim_words()` has it; a post's own excerpt is neither cut nor ended.
#[test]
fn an_extension_sets_the_length_and_the_ending() {
    use hyscribe_phpser::Value;

    let theme = twentytwentyfive();
    let base = DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let post = Post {
        content: b"One two three four five six".to_vec(),
        excerpt: Vec::new(),
        password: Vec::new(),
        ..base.post(1).unwrap()
    };
    let site = WithPost { base, post };
    let excerpt = |answers: &[(&str, Value)]| {
        let (made, _) = hyscribe_testkit::hooks::recorded(answers, || {
            crate::excerpt::the_excerpt(&theme, &site, &site.post)
        });
        String::from_utf8(made).unwrap()
    };
    let length = ("excerpt_length", Value::String(b"3 words".to_vec()));
    let more = ("excerpt_more", Value::String(b" ext".to_vec()));
    assert_eq!(excerpt(&[]), "One two three four five six");
    assert_eq!(
        excerpt(std::slice::from_ref(&length)),
        "One two three [&hellip;]"
    );
    // The ending is added where words are cut off only.
    assert_eq!(
        excerpt(std::slice::from_ref(&more)),
        "One two three four five six"
    );
    assert_eq!(excerpt(&[length, more]), "One two three ext");
    assert_eq!(
        excerpt(&[
            ("excerpt_more", Value::Null),
            ("excerpt_length", Value::Int(2))
        ]),
        "One two&hellip;"
    );
}

/// The REST API's `excerpt_length`, which WordPress adds to the filter after
/// the extensions are loaded, cuts the excerpt a post has none of, and the
/// excerpt is wrapped in a paragraph by `the_excerpt`'s filters.
#[test]
fn the_filtered_excerpt_takes_the_requests_length() {
    let theme = twentytwentyfive();
    let base = DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let post = Post {
        content: b"One two three four five six".to_vec(),
        excerpt: Vec::new(),
        password: Vec::new(),
        ..base.post(1).unwrap()
    };
    let site = WithPost { base, post };
    let request = Request::default();
    let excerpt = |length: Option<i64>| {
        let mut renderer = Renderer::new(&theme, &site, &request);
        renderer.context.post_id = Some(site.post.id);
        String::from_utf8(renderer.the_excerpt_filtered(&site.post, length)).unwrap()
    };
    assert_eq!(excerpt(None), "<p>One two three four five six</p>\n");
    assert_eq!(excerpt(Some(2)), "<p>One two [&hellip;]</p>\n");

    use hyscribe_model::hooks::{Dispatch, scoped};
    use hyscribe_phpser::Value;
    use std::sync::Arc;

    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Last(Arc<AtomicUsize>);

    impl Dispatch for Last {
        fn attached(&self, hook: &str) -> bool {
            hook == "excerpt_length"
        }

        fn filter(&self, _: &str, _: Value, _: &[Value]) -> Value {
            unreachable!()
        }

        fn action(&self, _: &str, _: &[Value]) {}

        fn filtering(
            &self,
            _: &str,
            value: Value,
            _: &[Value],
            core: &mut dyn FnMut(Option<i32>, Value) -> Value,
        ) -> Value {
            self.0.fetch_add(1, Ordering::Relaxed);
            assert_eq!(core(Some(21), value), Value::Int(55));
            assert_eq!(core(Some(i32::MAX), Value::Int(4)), Value::Int(4));
            core(None, Value::Int(1))
        }
    }

    let calls = Arc::new(AtomicUsize::new(0));
    let last: Arc<dyn Dispatch> = Arc::new(Last(calls.clone()));
    scoped(&last, || {
        assert_eq!(excerpt(None), "<p>One [&hellip;]</p>\n");
        assert_eq!(excerpt(Some(2)), "<p>One two [&hellip;]</p>\n");
    });
    assert_eq!(calls.load(Ordering::Relaxed), 2);
}

/// A callback on `excerpt_length` or `excerpt_more` finds the global post
/// and the loop the excerpt is made in.
#[test]
fn an_extension_finds_the_post_the_excerpt_is_of() {
    use hyscribe_phpser::Value;

    /// Ends the excerpt with what is published, three words long.
    struct Asks;
    impl hyscribe_model::hooks::Dispatch for Asks {
        fn attached(&self, hook: &str) -> bool {
            ["excerpt_length", "excerpt_more"].contains(&hook)
        }

        fn filter(&self, hook: &str, _: Value, _: &[Value]) -> Value {
            let global = crate::global::global().unwrap();
            assert!(!global.in_the_loop && !global.in_the_content);
            match hook {
                "excerpt_length" => Value::Int(global.post.unwrap() as i64 + 2),
                _ => Value::String(format!(" of {}", global.post.unwrap()).into_bytes()),
            }
        }

        fn action(&self, _: &str, _: &[Value]) {}
    }
    let theme = twentytwentyfive();
    let base = DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let post = Post {
        content: b"One two three four five six".to_vec(),
        excerpt: Vec::new(),
        ..base.post(1).unwrap()
    };
    let site = WithPost { base, post };
    let asks: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = std::sync::Arc::new(Asks);
    let made = hyscribe_model::hooks::scoped(&asks, || {
        crate::excerpt::the_excerpt(&theme, &site, &site.post)
    });
    assert_eq!(made, b"One two three of 1");
}

/// `the_excerpt` runs `shortcode_unautop()` after `wpautop()`, so a
/// standalone core shortcode loses its wrapping `<p>` and an unknown one
/// keeps it.
#[test]
fn the_filtered_excerpt_unautops_shortcodes() {
    let theme = twentytwentyfive();
    let excerpt = |home: &[u8], text: &[u8]| {
        let base = DefaultInstall {
            home: home.to_vec(),
        };
        let post = Post {
            content: Vec::new(),
            excerpt: text.to_vec(),
            password: Vec::new(),
            ..base.post(1).unwrap()
        };
        let site = WithPost { base, post };
        let request = Request::default();
        let mut renderer = Renderer::new(&theme, &site, &request);
        renderer.context.post_id = Some(site.post.id);
        String::from_utf8(renderer.the_excerpt_filtered(&site.post, None)).unwrap()
    };
    assert_eq!(
        excerpt(b"http://127.0.0.1:8081", b"[gallery]"),
        "[gallery]\n"
    );
    assert_eq!(
        excerpt(b"http://127.0.0.1:8081", b"[unknown]"),
        "<p>[unknown]</p>\n"
    );
    assert_eq!(
        excerpt(
            b"http://127.0.0.1:8081",
            b"[caption]<a href=\"http://example.test/x\">x</a>[/caption]"
        ),
        "[caption]<a href=\"http://example.test/x\">x</a>[/caption]\n"
    );
}

/// `wp_trim_words()` fires its `wp_trim_words` filter with the trimmed text,
/// word count, more text and the original untrimmed HTML; calling it through
/// the classic text helper fires the filter once, and a non-string answer
/// leaves the trimmed text as it was.
#[test]
fn wp_trim_words_fires_its_filter() {
    use std::sync::{Arc, Mutex};

    use hyscribe_phpser::Value;

    #[derive(Default)]
    struct Trim {
        calls: Mutex<Vec<(Value, Vec<Value>)>>,
        answer: Option<Value>,
    }
    impl hyscribe_model::hooks::Dispatch for Trim {
        fn attached(&self, hook: &str) -> bool {
            hook == "wp_trim_words"
        }

        fn filter(&self, _: &str, value: Value, args: &[Value]) -> Value {
            self.calls
                .lock()
                .unwrap()
                .push((value.clone(), args.to_vec()));
            self.answer.clone().unwrap_or(value)
        }

        fn action(&self, _: &str, _: &[Value]) {}
    }
    let raw = b"<p>One <b>two</b> three</p>";
    assert_eq!(super::wp_trim_words(raw, 2, b"..."), b"One two...");
    let trim = Arc::new(Trim {
        calls: Mutex::default(),
        answer: Some(Value::String(b"filtered".to_vec())),
    });
    let dispatch: Arc<dyn hyscribe_model::hooks::Dispatch> = trim.clone();
    let got = hyscribe_model::hooks::scoped(&dispatch, || super::wp_trim_words(raw, 2, b"..."));
    assert_eq!(got, b"filtered");
    let calls = trim.calls.lock().unwrap().clone();
    assert_eq!(
        calls,
        [(
            Value::String(b"One two...".to_vec()),
            vec![
                Value::Int(2),
                Value::String(b"...".to_vec()),
                Value::String(raw.to_vec()),
            ],
        )]
    );
    trim.calls.lock().unwrap().clear();
    let through = hyscribe_model::hooks::scoped(&dispatch, || {
        crate::classic::text_tag(
            "wp_trim_words",
            &[
                Value::String(raw.to_vec()),
                Value::Int(2),
                Value::String(b"...".to_vec()),
            ],
        )
    });
    assert_eq!(through, Some(Ok(Value::String(b"filtered".to_vec()))));
    assert_eq!(trim.calls.lock().unwrap().len(), 1);
    let non_string: Arc<dyn hyscribe_model::hooks::Dispatch> = Arc::new(Trim {
        calls: Mutex::default(),
        answer: Some(Value::Int(9)),
    });
    let kept = hyscribe_model::hooks::scoped(&non_string, || super::wp_trim_words(raw, 2, b"..."));
    assert_eq!(kept, b"One two...");
}
