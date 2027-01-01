// SPDX-License-Identifier: AGPL-3.0-or-later

use std::collections::HashMap;

use hyscribe_phpser::json_decode;
use hyscribe_testkit::unhex;

use super::*;
use crate::blocks::parse_blocks;
use crate::site::{Archive, Taxonomy};
use crate::theme::twentytwentyfive;

/// The options, home URL and post one golden case rendered with.
#[derive(Default)]
struct Fixture {
    options: HashMap<String, Vec<u8>>,
    home: Vec<u8>,
    post: Option<Post>,
    terms: HashMap<String, Vec<hyscribe_model::Term>>,
}

impl Site for Fixture {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.options.get(name).cloned()
    }

    fn home_url(&self) -> Vec<u8> {
        self.home.clone()
    }

    fn post(&self, id: u64) -> Option<Post> {
        self.post.clone().filter(|post| post.id == id)
    }

    fn post_terms(&self, _: u64, taxonomy: &str) -> Vec<hyscribe_model::Term> {
        self.terms.get(taxonomy).cloned().unwrap_or_default()
    }

    fn post_meta(&self, _: u64, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn query(&self, _: &hyscribe_model::PostQuery) -> Vec<Post> {
        Vec::new()
    }

    /// The fixture database's one user.
    fn user(&self, id: u64) -> Option<hyscribe_model::User> {
        (id == 1).then(|| hyscribe_model::User {
            id,
            display_name: b"admin".to_vec(),
            nicename: b"admin".to_vec(),
            ..Default::default()
        })
    }
}

fn object(json: &[u8]) -> Value {
    json_decode(json).unwrap()
}

fn text(value: &Value, name: &str) -> String {
    String::from_utf8(value.get_str(name).unwrap().to_php_string()).unwrap()
}

/// A post from `get_post( $id, ARRAY_A )`.
fn post(row: &Value) -> Post {
    Post {
        id: row.get_str("ID").unwrap().to_float() as u64,
        author: row.get_str("post_author").unwrap().to_int() as u64,
        comment_count: row.get_str("comment_count").unwrap().to_int(),
        comment_status: text(row, "comment_status"),
        title: row.get_str("post_title").unwrap().to_php_string(),
        status: text(row, "post_status"),
        parent: row.get_str("post_parent").map_or(0, |v| v.to_int() as u64),
        password: row.get_str("post_password").unwrap().to_php_string(),
        post_type: text(row, "post_type"),
        date: text(row, "post_date"),
        modified: text(row, "post_modified"),
        ..Post::default()
    }
}

fn render_markup(context: &Context<'_>, markup: &[u8]) -> Vec<u8> {
    let block = &parse_blocks(markup)[0];
    // With its bindings resolved, as `WP_Block::render()` resolves them.
    let computed = crate::bindings::computed_attributes(context, block, None);
    render_bound(
        context,
        block.name.as_deref().unwrap(),
        block.attrs.as_deref().unwrap(),
        &computed,
        &block.inner_html,
    )
    .unwrap()
}

/// The `site` and `post` cases: what the block rendered with, and PHP's
/// output.
fn case(kind: &str, state: &Value, data: &Value) -> (Fixture, Request, Option<u64>) {
    let mut site = Fixture::default();
    let mut request = Request::default();
    if kind == "term" {
        if state.get_str("query").unwrap().to_php_string() == b"cat=1" {
            request.archive = Some(Archive::Term(
                Taxonomy::Category,
                Some(hyscribe_model::Term {
                    id: 1,
                    description: state.get_str("description").unwrap().to_php_string(),
                    ..Default::default()
                }),
            ));
        }
        return (site, request, None);
    }
    if kind == "site" {
        for name in ["blogname", "blogdescription"] {
            site.options
                .insert(name.into(), data.get_str(name).unwrap().to_php_string());
        }
        site.options.insert(
            "page_for_posts".into(),
            state.get_str("page_for_posts").unwrap().to_php_string(),
        );
        site.home = data.get_str("home").unwrap().to_php_string();
        let flag = |name| state.get_str(name) == Some(&Value::Bool(true));
        request = Request {
            front_page: flag("front_page"),
            home: flag("home"),
            paged: if flag("paged") { 2 } else { 0 },
            queried_object_id: state.get_str("queried_object_id").unwrap().to_float() as u64,
            ..Request::default()
        };
        return (site, request, None);
    }
    site.home = state.get_str("home").unwrap().to_php_string();
    site.options.insert(
        "date_format".into(),
        state.get_str("date_format").unwrap().to_php_string(),
    );
    site.options.insert("gmt_offset".into(), b"0".to_vec());
    site.post = (*data != Value::Null).then(|| post(data));
    let id = state.get_str("post").unwrap().to_float() as u64;
    (site, request, (id != 0).then_some(id))
}

/// Every case of `reference/core-blocks/golden.sh`.
#[test]
fn matches_php() {
    let theme = twentytwentyfive();
    let golden = include_str!("../../tests/golden/core-blocks.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let mut fields = line.split('\t');
        let kind = fields.next().unwrap();
        let mut field = || unhex(fields.next().unwrap());
        if kind == "class"
            || kind == "query"
            || kind == "body"
            || kind == "content"
            || kind == "teaser"
            || kind == "terms"
            || kind == "adjacent"
            || kind == "comments"
            || kind == "pagination"
            || kind == "ownpage"
            || kind == "filter"
            || kind == "excerpt"
        {
            continue;
        }
        if kind == "diff" {
            let number = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap().parse::<i64>().unwrap();
            let (from, to, php) = (number(field()), number(field()), field());
            assert_eq!(
                date::human_time_diff(from, to).into_bytes(),
                php,
                "{from} {to}"
            );
            continue;
        }
        let (markup, state, data, php) = (field(), object(&field()), object(&field()), field());
        let (site, request, post_id) = case(kind, &state, &data);
        let context = Context {
            theme: &theme,
            site: &site,
            request: &request,
            post_id,
            query: None,
            comment: None,
            comment_depth: 0,
            comment_held: false,
            terms: Default::default(),
            loading: Default::default(),
            oembeds: Default::default(),
            alternation: Default::default(),
            passwords: Default::default(),
            cookie_checks: Default::default(),
        };
        let ours = render_markup(&context, &markup);
        if ours != php {
            failures.push(format!(
                "{}\n  {state:?}\n  php:  {}\n  ours: {}",
                String::from_utf8_lossy(&markup),
                String::from_utf8_lossy(&php),
                String::from_utf8_lossy(&ours)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(6)].join("\n")
    );
    assert!(golden.lines().count() > 700);
}

/// `human-diff` measures from the request time, which PHP's golden cannot
/// fix, so these use `human_time_diff()` as checked above.
#[test]
fn relative_dates() {
    let theme = twentytwentyfive();
    let site = Fixture {
        post: Some(Post {
            id: 7,
            status: "publish".into(),
            post_type: "post".into(),
            date: "2026-10-27 10:00:00".into(),
            modified: "2026-10-27 10:00:00".into(),
            ..Post::default()
        }),
        ..Fixture::default()
    };
    let requests: Vec<Request> = [7200, -120, 0]
        .map(|delta| Request {
            now: date::stored_unix("2026-10-27 10:00:00", Zone::Utc) + delta,
            ..Request::default()
        })
        .into();
    let at = |now: i64| Context {
        theme: &theme,
        site: &site,
        request: requests.iter().find(|r| r.now == now).unwrap(),
        post_id: Some(7),
        query: None,
        comment: None,
        comment_depth: 0,
        comment_held: false,
        terms: Default::default(),
        loading: Default::default(),
        oembeds: Default::default(),
        alternation: Default::default(),
        passwords: Default::default(),
        cookie_checks: Default::default(),
    };
    let markup = br#"<!-- wp:post-date {"format":"human-diff"} /-->"#;
    let posted = date::stored_unix("2026-10-27 10:00:00", Zone::Utc);
    let html = |now| String::from_utf8(render_markup(&at(now), markup)).unwrap();
    assert!(html(posted + 7200).contains(">2 hours ago</time>"));
    assert!(html(posted - 120).contains(">2 minutes from now</time>"));
    assert!(html(posted).contains(">1 second ago</time>"));
    let unreadable = br#"<!-- wp:post-date {"datetime":"soon","format":"human-diff"} /-->"#;
    let html = String::from_utf8(render_markup(&at(posted), unreadable)).unwrap();
    assert!(html.contains(">57 years ago</time>"), "{html}");
}

#[test]
fn blocks_without_a_callback_render_their_saved_markup() {
    let theme = twentytwentyfive();
    let site = Fixture::default();
    let context = Context {
        theme: &theme,
        site: &site,
        request: &Request::default(),
        post_id: None,
        query: None,
        comment: None,
        comment_depth: 0,
        comment_held: false,
        terms: Default::default(),
        loading: Default::default(),
        oembeds: Default::default(),
        alternation: Default::default(),
        passwords: Default::default(),
        cookie_checks: Default::default(),
    };
    assert_eq!(render(&context, "core/paragraph", &[], b""), None);
    assert_eq!(
        render(&context, "core/site-title", &[], b""),
        Some(Vec::new())
    );
    // Without a post, no footnotes.
    assert_eq!(
        render(&context, "core/footnotes", &[], b""),
        Some(Vec::new())
    );
    // Without term data, `Site` has no tags to show.
    assert_eq!(
        render(&context, "core/tag-cloud", &[], b""),
        Some(Vec::new())
    );
    // Without comment data, `Site` has no recent comments.
    let latest = render(&context, "core/latest-comments", &[], b"").unwrap();
    assert!(
        String::from_utf8(latest)
            .unwrap()
            .ends_with(">No comments to show.</div>")
    );
}

#[test]
fn bindings_and_the_front_page() {
    let theme = twentytwentyfive();
    let mut site = Fixture {
        home: b"http://example.test".to_vec(),
        post: Some(Post {
            id: 9,
            title: b"Front".to_vec(),
            status: "publish".into(),
            post_type: "page".into(),
            date: "2026-10-27 10:00:00".into(),
            modified: "2026-10-27 10:00:00".into(),
            ..Post::default()
        }),
        ..Fixture::default()
    };
    site.options
        .insert("show_on_front".into(), b"page".to_vec());
    site.options.insert("page_on_front".into(), b"9".to_vec());
    let context = Context {
        theme: &theme,
        site: &site,
        request: &Request::default(),
        post_id: Some(9),
        query: None,
        comment: None,
        comment_depth: 0,
        comment_held: false,
        terms: Default::default(),
        loading: Default::default(),
        oembeds: Default::default(),
        alternation: Default::default(),
        passwords: Default::default(),
        cookie_checks: Default::default(),
    };
    let html =
        |markup: &str| String::from_utf8(render_markup(&context, markup.as_bytes())).unwrap();
    assert!(
        html(r#"<!-- wp:post-title {"isLink":true} /-->"#)
            .contains(r#"<a href="http://example.test/" target="_self" >Front</a>"#)
    );
    let bound = |source: &str, field: &str| {
        html(&format!(
            r#"<!-- wp:post-date {{"metadata":{{"bindings":{{"datetime":{{"source":"{source}","args":{{"field":"{field}"}}}}}}}}}} /-->"#
        ))
    };
    assert_eq!(bound("core/post-data", "title"), "");
    // A binding without arguments leaves the legacy date in place.
    let sourced = html(
        r#"<!-- wp:post-date {"metadata":{"bindings":{"datetime":{"source":"core/post-data"}}}} /-->"#,
    );
    assert!(
        sourced.contains(r#"<time datetime="2026-10-27T10:00:00+00:00">"#),
        "{sourced}"
    );
    assert_eq!(bound("core/post-meta", "date"), "");
    // PHP binds the link as the date, which strtotime() cannot read.
    assert!(
        bound("core/post-data", "link")
            .contains(r#"<time datetime="http://example.test/"></time>"#)
    );
}

/// The `terms` cases: the post terms block over `golden.php`'s term sets.
#[test]
fn post_terms_match_php() {
    let golden = include_str!("../../tests/golden/core-blocks.tsv");
    let theme = twentytwentyfive();
    let mut count = 0;
    for line in golden.lines().filter(|line| line.starts_with("terms\t")) {
        let mut fields = line.split('\t').skip(1).map(unhex);
        let mut field = || fields.next().unwrap();
        let (markup, state, php) = (field(), object(&field()), field());
        let mut site = Fixture {
            home: state.get_str("home").unwrap().to_php_string(),
            ..Fixture::default()
        };
        for (taxonomy, terms) in state
            .get_str("terms")
            .unwrap()
            .as_array()
            .unwrap_or_default()
        {
            let terms = terms
                .as_array()
                .unwrap()
                .iter()
                .map(|(_, term)| {
                    let slug = term.get(&Key::Int(1)).unwrap().to_php_string();
                    hyscribe_model::Term {
                        id: term.get(&Key::Int(0)).unwrap().to_int() as u64,
                        name: slug.clone(),
                        slug,
                        ..hyscribe_model::Term::default()
                    }
                })
                .collect();
            let Key::String(taxonomy) = taxonomy else {
                panic!()
            };
            site.terms
                .insert(String::from_utf8(taxonomy.clone()).unwrap(), terms);
        }
        let request = Request::default();
        let context = Context {
            theme: &theme,
            site: &site,
            request: &request,
            post_id: (state.get_str("context") == Some(&Value::Bool(true))).then_some(1001),
            query: None,
            comment: None,
            comment_depth: 0,
            comment_held: false,
            terms: Default::default(),
            loading: Default::default(),
            oembeds: Default::default(),
            alternation: Default::default(),
            passwords: Default::default(),
            cookie_checks: Default::default(),
        };
        assert_eq!(
            String::from_utf8_lossy(&render_markup(&context, &markup)),
            String::from_utf8_lossy(&php),
            "{} {:?}",
            String::from_utf8_lossy(&markup),
            state
        );
        count += 1;
    }
    assert!(count > 70);
}

/// The fixture database, with one more post from the golden in memory.
struct WithPost {
    base: crate::fixture::DefaultInstall,
    post: Option<Post>,
    date_format: Vec<u8>,
    /// What the adjacent query is rewritten to give, when it is.
    forced: Option<Post>,
}

impl Site for WithPost {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        match name {
            "date_format" => Some(self.date_format.clone()),
            _ => self.base.option(name),
        }
    }
    fn home_url(&self) -> Vec<u8> {
        self.base.home_url()
    }
    fn post(&self, id: u64) -> Option<Post> {
        let own = self
            .post
            .iter()
            .chain(&self.forced)
            .find(|post| post.id == id);
        own.cloned().or_else(|| self.base.post(id))
    }
    fn post_terms(&self, post_id: u64, taxonomy: &str) -> Vec<hyscribe_model::Term> {
        match &self.forced {
            Some(_) => vec![hyscribe_model::Term {
                id: 1,
                ..hyscribe_model::Term::default()
            }],
            None => self.base.post_terms(post_id, taxonomy),
        }
    }
    fn post_meta(&self, post_id: u64, key: &str) -> Option<Vec<u8>> {
        self.base.post_meta(post_id, key)
    }
    fn query(&self, query: &hyscribe_model::PostQuery) -> Vec<Post> {
        self.base.query(query)
    }
    fn adjacent_post(
        &self,
        post: &Post,
        previous: bool,
        terms: Option<(&str, &[u64])>,
        excluded: &[u64],
        statuses: &[hyscribe_model::StatusFilter],
    ) -> Option<Post> {
        match &self.forced {
            Some(forced) => Some(forced.clone()),
            None => self
                .base
                .adjacent_post(post, previous, terms, excluded, statuses),
        }
    }
}

/// The `adjacent` cases: the post navigation link around the fixture's post.
#[test]
fn post_navigation_links_match_php() {
    post_navigation_links(false);
}

/// The `adjacent` cases with a script in the label, which 7.2's sanitizer
/// drops with its text.
#[test]
fn post_navigation_link_scripts_match_php() {
    post_navigation_links(true);
}

/// The `adjacent` cases whose markup has a script (or has none).
fn post_navigation_links(scripts: bool) {
    let golden = include_str!("../../tests/golden/core-blocks.tsv");
    let theme = twentytwentyfive();
    let mut count = 0;
    for line in golden.lines().filter(|line| line.starts_with("adjacent\t")) {
        let mut fields = line.split('\t').skip(1).map(unhex);
        let mut field = || fields.next().unwrap();
        let (markup, state, row, php) = (field(), object(&field()), object(&field()), field());
        if markup.windows(7).any(|w| w == b"<script") != scripts {
            continue;
        }
        let full = |row: &Value| Post {
            date: text(row, "post_date"),
            ..post(row)
        };
        let site = WithPost {
            base: crate::fixture::DefaultInstall {
                home: state.get_str("home").unwrap().to_php_string(),
            },
            post: (row != Value::Null).then(|| full(&row)),
            date_format: state.get_str("date_format").unwrap().to_php_string(),
            forced: state
                .get_str("forced")
                .filter(|v| **v != Value::Null)
                .map(full),
        };
        let request = Request {
            singular: state.get_str("singular") == Some(&Value::Bool(true)),
            attachment: state.get_str("attachment") == Some(&Value::Bool(true)),
            ..Request::default()
        };
        let context = Context {
            theme: &theme,
            site: &site,
            request: &request,
            post_id: Some(site.post.as_ref().map_or(9999, |post| post.id)),
            query: None,
            comment: None,
            comment_depth: 0,
            comment_held: false,
            terms: Default::default(),
            loading: Default::default(),
            oembeds: Default::default(),
            alternation: Default::default(),
            passwords: Default::default(),
            cookie_checks: Default::default(),
        };
        assert_eq!(
            String::from_utf8_lossy(&render_markup(&context, &markup)),
            String::from_utf8_lossy(&php),
            "{} {:?}",
            String::from_utf8_lossy(&markup),
            site.post.as_ref().map(|post| post.id)
        );
        count += 1;
    }
    assert!(count > if scripts { 0 } else { 200 });
}

/// The `comments` cases: the comments wrapper and title.
#[test]
fn comments_match_php() {
    let golden = include_str!("../../tests/golden/core-blocks.tsv");
    let theme = twentytwentyfive();
    let mut count = 0;
    for line in golden.lines().filter(|line| line.starts_with("comments\t")) {
        let mut fields = line.split('\t').skip(1).map(unhex);
        let mut field = || fields.next().unwrap();
        let (markup, row, php) = (field(), object(&field()), field());
        let site = Fixture {
            post: (row != Value::Null).then(|| post(&row)),
            ..Fixture::default()
        };
        let request = Request::default();
        let context = Context {
            theme: &theme,
            site: &site,
            request: &request,
            post_id: site.post.as_ref().map(|post| post.id),
            query: None,
            comment: None,
            comment_depth: 0,
            comment_held: false,
            terms: Default::default(),
            loading: Default::default(),
            oembeds: Default::default(),
            alternation: Default::default(),
            passwords: Default::default(),
            cookie_checks: Default::default(),
        };
        assert_eq!(
            String::from_utf8_lossy(&render_markup(&context, &markup)),
            String::from_utf8_lossy(&php),
            "{} {:?}",
            String::from_utf8_lossy(&markup),
            site.post.as_ref().map(|post| post.id)
        );
        count += 1;
    }
    assert_eq!(count, 56);
}

/// The legacy comments block runs `comments_template()`, which leaves a
/// request that is not a single post or page without comments.
#[test]
fn legacy_comments_need_a_single_post() {
    let theme = twentytwentyfive();
    let site = Fixture {
        post: Some(Post {
            id: 1,
            comment_status: "open".into(),
            ..Post::default()
        }),
        ..Fixture::default()
    };
    let request = Request::default();
    let context = Context {
        theme: &theme,
        site: &site,
        request: &request,
        post_id: Some(1),
        query: None,
        comment: None,
        comment_depth: 0,
        comment_held: false,
        terms: Default::default(),
        loading: Default::default(),
        oembeds: Default::default(),
        alternation: Default::default(),
        passwords: Default::default(),
        cookie_checks: Default::default(),
    };
    for (markup, class) in [
        (
            &b"<!-- wp:comments {\"legacy\":true} /-->"[..],
            "wp-block-post-comments wp-block-comments",
        ),
        (
            b"<!-- wp:post-comments --><div>saved</div><!-- /wp:post-comments -->",
            "wp-block-post-comments",
        ),
    ] {
        let html = format!("<div class=\"{class}\"></div>");
        assert_eq!(render_markup(&context, markup), html.as_bytes());
    }
}

/// `run` over post 1 of `status` with `count` comments.
fn discussed<R>(status: &str, count: i64, run: impl FnOnce(&Context<'_>) -> R) -> R {
    let theme = twentytwentyfive();
    let request = Request::default();
    let site = Fixture {
        post: Some(Post {
            id: 1,
            comment_status: status.into(),
            comment_count: count,
            ..Post::default()
        }),
        ..Fixture::default()
    };
    run(&Context {
        theme: &theme,
        site: &site,
        request: &request,
        post_id: Some(1),
        query: None,
        comment: None,
        comment_depth: 0,
        comment_held: false,
        terms: Default::default(),
        loading: Default::default(),
        oembeds: Default::default(),
        alternation: Default::default(),
        passwords: Default::default(),
        cookie_checks: Default::default(),
    })
}

/// A count a filter answers as the number 1 is not PHP's `'1'`.
#[test]
fn a_count_of_the_number_one_is_a_number() {
    let title = |answers: &[(&str, Value)]| {
        let shown = || {
            discussed("open", 1, |context| {
                render_markup(context, b"<!-- wp:comments-title /-->")
            })
        };
        let (html, _) = hyscribe_testkit::hooks::recorded(answers, shown);
        String::from_utf8(html).unwrap()
    };
    assert!(title(&[]).contains(">One response to &#8220;"));
    let answered = title(&[("get_comments_number", Value::Int(1))]);
    assert!(answered.contains(">1 response to &#8220;"), "{answered}");
}

/// A legacy comments block goes on to its template, and enqueues
/// `comment-reply.js`, for a post that takes comments or has some; the inner
/// blocks are left where it does, or where the post has neither.
#[test]
fn legacy_comments_run_for_posts_with_comments() {
    let case = |status: &str, count: i64, name: &str, markup: &[u8]| {
        discussed(status, count, |context| {
            let block = &parse_blocks(markup)[0];
            let attrs = block.attrs.as_deref().unwrap();
            let ran = legacy_comments_ran(context, name, attrs).map(|post| post.id);
            (ran, comments_skip_inner_blocks(context, name, attrs))
        })
    };
    let legacy = b"<!-- wp:comments {\"legacy\":true} /-->";
    let plain = b"<!-- wp:comments /-->";
    let old = b"<!-- wp:post-comments /-->";
    assert_eq!(case("open", 0, "core/comments", legacy), (Some(1), true));
    assert_eq!(case("open", 0, "core/post-comments", old), (Some(1), true));
    assert_eq!(case("closed", 3, "core/comments", legacy), (Some(1), true));
    assert_eq!(case("closed", 1, "core/comments", legacy), (Some(1), true));
    assert_eq!(case("closed", 0, "core/comments", legacy), (None, true));
    assert_eq!(case("open", 0, "core/comments", plain), (None, false));
    assert_eq!(case("closed", 0, "core/comments", plain), (None, true));
    assert_eq!(case("open", 0, "core/group", legacy), (None, false));
}

/// Without an `avatar_default` option `get_option()` falls back to
/// `mystery`, and without `avatar_rating` there is no rating.
#[test]
fn avatar_defaults_without_options() {
    let theme = twentytwentyfive();
    let site = Fixture {
        options: HashMap::from([("show_avatars".to_owned(), b"1".to_vec())]),
        ..Fixture::default()
    };
    let request = Request::default();
    let context = Context {
        theme: &theme,
        site: &site,
        request: &request,
        post_id: None,
        query: None,
        comment: None,
        comment_depth: 0,
        comment_held: false,
        terms: Default::default(),
        loading: Default::default(),
        oembeds: Default::default(),
        alternation: Default::default(),
        passwords: Default::default(),
        cookie_checks: Default::default(),
    };
    assert_eq!(
        String::from_utf8(render_markup(
            &context,
            br#"<!-- wp:avatar {"userId":1} /-->"#
        ))
        .unwrap(),
        "<div class=\"wp-block-avatar\"><img alt='admin Avatar' \
         src='https://secure.gravatar.com/avatar/?s=96&#038;d=mm' \
         srcset='https://secure.gravatar.com/avatar/?s=192&#038;d=mm 2x' \
         class='avatar avatar-96 photo avatar-default wp-block-avatar__image' height='96' \
         width='96' loading='lazy' decoding='async'/></div>"
    );
}

/// An avatar's shadow follows its border on the image's own style, where
/// `get_avatar()` leaves the extra attributes unescaped.
#[test]
fn avatar_shadows_join_the_border() {
    let theme = twentytwentyfive();
    let site = Fixture {
        options: HashMap::from([("show_avatars".to_owned(), b"1".to_vec())]),
        ..Fixture::default()
    };
    let request = Request::default();
    let context = Context {
        theme: &theme,
        site: &site,
        request: &request,
        post_id: None,
        query: None,
        comment: None,
        comment_depth: 0,
        comment_held: false,
        terms: Default::default(),
        loading: Default::default(),
        oembeds: Default::default(),
        alternation: Default::default(),
        passwords: Default::default(),
        cookie_checks: Default::default(),
    };
    let style = |attributes: &str| {
        let markup = format!("<!-- wp:avatar {attributes} /-->");
        let html = String::from_utf8(render_markup(&context, markup.as_bytes())).unwrap();
        html.split_once(" style=\"")
            .map(|(_, rest)| rest.split_once('"').unwrap().0.to_owned())
    };
    assert_eq!(
        style(r##"{"userId":1,"style":{"shadow":"4px 4px 0 #000"}}"##).as_deref(),
        Some("box-shadow:4px 4px 0 #000;")
    );
    assert_eq!(
        style(r#"{"userId":1,"style":{"border":{"radius":"5px"},"shadow":"var:preset|shadow|natural"}}"#)
            .as_deref(),
        Some("border-radius:5px;box-shadow:var(--wp--preset--shadow--natural);")
    );
    assert_eq!(style(r#"{"userId":1,"style":{"shadow":""}}"#), None);
    assert_eq!(style(r#"{"userId":1}"#), None);
}

/// A site without comment data has no comment to reply to, even for a
/// post numbered 0, so the form keeps its plain title and a zero parent.
#[test]
fn comment_form_without_comment_data() {
    let theme = twentytwentyfive();
    let site = Fixture {
        post: Some(Post {
            id: 0,
            status: "publish".into(),
            post_type: "post".into(),
            comment_status: "open".into(),
            ..Post::default()
        }),
        ..Fixture::default()
    };
    let request = Request {
        get: hyscribe_phpser::parse_str(b"replytocom=1"),
        ..Request::default()
    };
    let context = Context {
        theme: &theme,
        site: &site,
        request: &request,
        post_id: Some(0),
        query: None,
        comment: None,
        comment_depth: 0,
        comment_held: false,
        terms: Default::default(),
        loading: Default::default(),
        oembeds: Default::default(),
        alternation: Default::default(),
        passwords: Default::default(),
        cookie_checks: Default::default(),
    };
    let html =
        String::from_utf8(render_markup(&context, b"<!-- wp:post-comments-form /-->")).unwrap();
    assert!(html.contains(">Leave a Reply</h3>"), "{html}");
    assert!(
        html.contains("name='comment_parent' id='comment_parent' value='0'"),
        "{html}"
    );
}

/// The default install's post with a footnotes meta, protected or not.
struct Footnoted {
    site: crate::fixture::DefaultInstall,
    meta: Vec<u8>,
    protected: bool,
}

impl Site for Footnoted {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.site.option(name)
    }

    fn home_url(&self) -> Vec<u8> {
        self.site.home_url()
    }

    fn post(&self, id: u64) -> Option<Post> {
        let post = self.site.post(id)?;
        let password = if self.protected {
            b"pw".to_vec()
        } else {
            Vec::new()
        };
        Some(Post { password, ..post })
    }

    fn post_terms(&self, _: u64, _: &str) -> Vec<hyscribe_model::Term> {
        Vec::new()
    }

    fn post_meta(&self, _: u64, key: &str) -> Option<Vec<u8>> {
        (key == "footnotes").then(|| self.meta.clone())
    }

    fn query(&self, _: &hyscribe_model::PostQuery) -> Vec<Post> {
        Vec::new()
    }
}

/// Every case of `reference/footnotes/golden.sh`.
#[test]
fn footnotes_match_php() {
    let theme = twentytwentyfive();
    let golden = include_str!("../../tests/golden/footnotes.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let site = Footnoted {
            site: crate::fixture::DefaultInstall {
                home: b"http://127.0.0.1:8081".to_vec(),
            },
            meta: unhex(fields[1]),
            protected: fields[2] == "1",
        };
        let request = Request::default();
        let context = Context {
            theme: &theme,
            site: &site,
            request: &request,
            post_id: Some(1),
            query: None,
            comment: None,
            comment_depth: 0,
            comment_held: false,
            terms: Default::default(),
            loading: Default::default(),
            oembeds: Default::default(),
            alternation: Default::default(),
            passwords: Default::default(),
            cookie_checks: Default::default(),
        };
        let ours = render_markup(&context, &unhex(fields[0]));
        if ours != unhex(fields[3]) {
            failures.push(format!(
                "{:?}\n  php:  {}\n  ours: {}",
                String::from_utf8_lossy(&unhex(fields[1])),
                String::from_utf8_lossy(&unhex(fields[3])),
                String::from_utf8_lossy(&ours)
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), 44);
}

/// Every case of `reference/small-blocks/golden.sh`.
#[test]
fn small_blocks_match_php() {
    let theme = twentytwentyfive();
    let site = crate::fixture::DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let request = Request::default();
    let golden = include_str!("../../tests/golden/small-blocks.tsv");
    for line in golden.lines() {
        let (markup, php) = line.split_once('\t').unwrap();
        let (markup, php) = (unhex(markup), unhex(php));
        let ours = crate::template::Renderer::new(&theme, &site, &request).render(&markup);
        assert_eq!(
            String::from_utf8_lossy(&ours),
            String::from_utf8_lossy(&php),
            "{}",
            String::from_utf8_lossy(&markup)
        );
    }
    assert_eq!(golden.lines().count(), 10);
}

/// `array_merge()` with string keys: replaced in place, else appended.
#[test]
fn computed_attributes_merge_as_array_merge() {
    let key = |k: &str| Key::String(k.as_bytes().to_vec());
    let attributes = Value::Array(vec![(key("a"), Value::Int(1)), (key("b"), Value::Int(2))]);
    let computed = [(key("b"), Value::Int(3)), (key("c"), Value::Int(4))];
    assert_eq!(
        super::merged(attributes, &computed),
        Value::Array(vec![
            (key("a"), Value::Int(1)),
            (key("b"), Value::Int(3)),
            (key("c"), Value::Int(4)),
        ])
    );
}

/// `get_avatar()` in the admin: lazy, from the site's avatar options, and
/// nothing when avatars are off.
#[test]
fn admin_avatars_load_lazily() {
    let user = hyscribe_model::User {
        email: b" Admin@Example.test ".to_vec(),
        display_name: b"Ann Example".to_vec(),
        ..hyscribe_model::User::default()
    };
    let options = |show: &'static str| {
        move |name: &str| match name {
            "show_avatars" => Some(show.as_bytes().to_vec()),
            "avatar_default" => Some(b"initials".to_vec()),
            "avatar_rating" => Some(b"G".to_vec()),
            _ => None,
        }
    };
    let avatar = String::from_utf8(user_avatar(&options("1"), &user, 28)).unwrap();
    assert!(
        avatar.starts_with("<img alt='' src='https://secure.gravatar.com/avatar/"),
        "{avatar}"
    );
    assert!(
        avatar.contains("?s=28&#038;d=initials&#038;r=g&#038;initials=AE' srcset='"),
        "{avatar}"
    );
    assert!(avatar.contains("?s=56&#038;d=initials"), "{avatar}");
    assert!(avatar.ends_with(" class='avatar avatar-28 photo' height='28' width='28' loading='lazy' decoding='async'/>"), "{avatar}");
    assert_eq!(user_avatar(&options(""), &user, 28), [] as [u8; 0]);
}

/// The admin's comment avatars: the mystery person by default, none when
/// the site shows no avatars.
#[test]
fn comment_avatars() {
    let options =
        |show: &'static [u8]| move |name: &str| (name == "show_avatars").then(|| show.to_vec());
    let avatar =
        String::from_utf8(comment_avatar(&options(b"1"), (None, b"a@b.test"), 50)).unwrap();
    assert!(avatar.contains("?s=50&#038;d=mm' srcset="), "{avatar}");
    assert_eq!(
        comment_avatar(&options(b"0"), (None, b"a@b.test"), 50),
        [] as [u8; 0]
    );
}

/// The Discussion settings' avatars: the default forced, initials from the
/// address's name with dots, underscores and hyphens as spaces.
#[test]
fn default_avatars_are_forced() {
    let options = |name: &str| (name == "avatar_rating").then(|| b"G".to_vec());
    let avatar =
        |email: &[u8]| String::from_utf8(default_avatar(&options, email, "initials", 32)).unwrap();
    assert!(
        avatar(b"jo.an_li-x@b.test")
            .contains("?s=32&#038;d=initials&#038;f=y&#038;r=g&#038;initials=jx' srcset="),
        "{}",
        avatar(b"jo.an_li-x@b.test")
    );
    assert!(avatar(b"nobody").contains("?s=32&#038;d=initials&#038;f=y&#038;r=g' srcset="));
}

/// The admin's `comment_text` runs `wp_kses_post()` after `make_clickable()`.
#[test]
fn admin_comment_text_is_kses_d() {
    let option = |name: &str| (name == "siteurl").then(|| b"http://s.test".to_vec());
    let text = admin_comment_text(
        &option,
        b"http://s.test/",
        b"<script>x</script>see http://e.test",
    );
    let text = String::from_utf8(text).unwrap();
    assert!(
        text.starts_with("<p>see <a href=\"http://e.test\""),
        "{text}"
    );
    assert!(text.ends_with("</a></p>\n"), "{text}");
}

/// `get_avatar_url()`: the address's SHA-256 at the size, the mystery
/// person by default.
#[test]
fn avatar_urls_are_gravatars() {
    let options = |name: &str| (name == "avatar_rating").then(|| b"G".to_vec());
    let url = avatar_url(&options, b" A@b.test", b"", 24);
    let hash = "d98fb7ed563d6a2727d2de61d3ec97dbdf76dbc88916a54cefb32e3f54d531fa";
    let expected = format!("https://secure.gravatar.com/avatar/{hash}?s=24&d=mm&r=g");
    assert_eq!(url, Value::String(expected.into_bytes()));
    // The editor's discussion settings' avatar, as `post-editor.tsv` has it.
    assert_eq!(
        nobody_avatar_url(&options, 99, 24),
        avatar_url(&options, b"", b"", 24)
    );
    let forced = forced_avatar_url(&options, 96);
    let expected = "https://secure.gravatar.com/avatar/?s=96&d=mm&f=y&r=g";
    assert_eq!(forced, Value::String(expected.into()));
}

/// The avatar block over the fixture, as its user 1 or as the commenter of
/// a comment, with avatars shown.
fn avatar_block(comment: Option<hyscribe_model::Comment>) -> String {
    avatar_block_of(1, comment)
}

/// [`avatar_block`] of `user` where there is no comment.
fn avatar_block_of(user: u64, comment: Option<hyscribe_model::Comment>) -> String {
    let markup = format!(r#"<!-- wp:avatar {{"userId":{user},"size":48}} /-->"#);
    avatar_block_in(&markup, comment)
}

fn avatar_block_in(markup: &str, comment: Option<hyscribe_model::Comment>) -> String {
    with_avatars(comment, |context| render_markup(context, markup.as_bytes()))
}

fn with_avatars(
    comment: Option<hyscribe_model::Comment>,
    run: impl FnOnce(&Context<'_>) -> Vec<u8>,
) -> String {
    with_avatars_shown(b"1", comment, run)
}

/// [`with_avatars`] with `show_avatars` as given.
fn with_avatars_shown(
    shown: &[u8],
    comment: Option<hyscribe_model::Comment>,
    run: impl FnOnce(&Context<'_>) -> Vec<u8>,
) -> String {
    let theme = twentytwentyfive();
    let site = Fixture {
        options: HashMap::from([
            ("show_avatars".to_owned(), shown.to_vec()),
            ("avatar_rating".to_owned(), b"G".to_vec()),
        ]),
        ..Fixture::default()
    };
    let request = Request::default();
    let context = Context {
        theme: &theme,
        site: &site,
        request: &request,
        post_id: None,
        query: None,
        comment,
        comment_depth: 0,
        comment_held: false,
        terms: Default::default(),
        loading: Default::default(),
        oembeds: Default::default(),
        alternation: Default::default(),
        passwords: Default::default(),
        cookie_checks: Default::default(),
    };
    String::from_utf8(run(&context)).unwrap()
}

fn commenter(kind: &str, user_id: u64) -> hyscribe_model::Comment {
    hyscribe_model::Comment {
        id: 5,
        author: b"Wapuu".to_vec(),
        author_email: b" A@b.test".to_vec(),
        comment_type: kind.as_bytes().to_vec(),
        user_id,
        ..hyscribe_model::Comment::default()
    }
}

fn avatar_options(show: &'static str) -> impl Fn(&str) -> Option<Vec<u8>> {
    move |name: &str| match name {
        "show_avatars" => Some(show.as_bytes().to_vec()),
        "avatar_default" => Some(b"initials".to_vec()),
        "avatar_rating" => Some(b"G".to_vec()),
        _ => None,
    }
}

fn avatar_user() -> hyscribe_model::User {
    hyscribe_model::User {
        id: 7,
        email: b" Secret@Example.test ".to_vec(),
        display_name: b"Ann Example".to_vec(),
        ..hyscribe_model::User::default()
    }
}

const A_B_HASH: &str = "d98fb7ed563d6a2727d2de61d3ec97dbdf76dbc88916a54cefb32e3f54d531fa";

/// Everything the admin and the front end print of an avatar, as one text.
fn avatars() -> Vec<String> {
    let options = avatar_options("1");
    let user = avatar_user();
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
    vec![
        avatar_block(None),
        avatar_block(Some(commenter("comment", 0))),
        avatar_block(Some(commenter("comment", 1))),
        avatar_block(Some(commenter("pingback", 0))),
        text(user_avatar(&options, &user, 28)),
        text(user_avatar(&options, &user, -24)),
        text(user_avatar(&avatar_options(""), &user, 28)),
        text(comment_avatar(&options, (None, b"a@b.test"), 50)),
        text(comment_avatar(&options, (Some(&user), b"a@b.test"), 0)),
        text(default_avatar(
            &options,
            b"jo.an_li-x@b.test",
            "initials",
            32,
        )),
        text(default_avatar(
            &avatar_options(""),
            b"nobody",
            "mystery",
            32,
        )),
        text(avatar_url(&options, b" A@b.test", b"", 24).to_php_string()),
        text(user_avatar_url(&options, &user, 24).to_php_string()),
        text(comment_avatar_url(&options, (&commenter("reaction", 0), None), 24).to_php_string()),
        text(
            comment_avatar_url(&options, (&commenter("comment", 7), Some(&user)), 24)
                .to_php_string(),
        ),
        text(comment_avatar_url(&options, (&commenter("pingback", 0), None), 24).to_php_string()),
        text(forced_avatar_url(&options, 96).to_php_string()),
        // Of a user who is no more.
        avatar_block_of(99, None),
    ]
}

/// With a callback on an avatar filter that changes nothing, every avatar
/// prints as it does without one.
#[test]
fn avatars_with_filters_attached_print_as_they_do_without() {
    let plain = avatars();
    let (hooked, fired) = hyscribe_testkit::hooks::recorded(&[], avatars);
    assert_eq!(hooked, plain);
    assert!(fired.iter().any(|(hook, ..)| hook == "get_avatar"));
}

/// The filters come in PHP's order, the 2x URL's first, and no extension is
/// handed an address: the user's ID, or the address's hash.
#[test]
fn avatar_filters_are_handed_the_id_or_the_hash_and_never_the_address() {
    let options = avatar_options("1");
    let user = avatar_user();
    let (_, fired) = hyscribe_testkit::hooks::recorded(&[], || user_avatar(&options, &user, 28));
    assert!(!format!("{fired:?}").to_lowercase().contains("secret"));
    let fired = avatar_calls(fired);
    let names: Vec<&str> = fired.iter().map(|(hook, ..)| hook.as_str()).collect();
    let mut expected = vec!["pre_get_avatar"];
    for _ in 0..2 {
        expected.extend(["pre_get_avatar_data", "get_avatar_url", "get_avatar_data"]);
    }
    expected.push("get_avatar");
    assert_eq!(names, expected);
    for (hook, _, args) in &fired {
        assert_eq!(args[0], Value::Int(7), "{hook}");
    }
    let (_, first, args) = &fired[0];
    assert_eq!(*first, Value::Null);
    let Value::Array(handed) = &args[1] else {
        panic!("{args:?}");
    };
    let get = |name: &str| args[1].get_str(name).cloned().unwrap();
    assert_eq!(get("size"), Value::Int(28));
    assert_eq!(get("force_display"), Value::Bool(false));
    assert_eq!(get("loading"), Value::String(b"lazy".to_vec()));
    assert_eq!(get("decoding"), Value::String(b"async".to_vec()));
    assert_eq!(get("extra_attr"), Value::String(Vec::new()));
    assert_eq!(handed.len(), 14);
    // `get_avatar_data()` adds its own keys, and the URL is as it is for the
    // size asked, twice the size for the first call.
    let (_, url, given) = &fired[2];
    assert!(
        matches!(url, Value::String(url) if url.starts_with(b"https://secure.gravatar.com/avatar/"))
    );
    assert_eq!(given[1].get_str("size"), Some(&Value::Int(56)));
    assert_eq!(given[1].get_str("found_avatar"), Some(&Value::Bool(true)));
    assert_eq!(given[1].get_str("processed_args"), Some(&Value::Null));
    assert_eq!(fired[5].2[1].get_str("size"), Some(&Value::Int(28)));
    let (_, html, last) = fired.last().unwrap();
    assert!(matches!(html, Value::String(html) if html.starts_with(b"<img alt=''")));
    let default = Value::String(b"initials".to_vec());
    assert_eq!(
        last[1..4],
        [Value::Int(28), default, Value::String(Vec::new())]
    );
    // A commenter with no account is told the address's hash.
    let hash = Value::String(format!("{A_B_HASH}@sha256.gravatar.com").into_bytes());
    let (_, fired) = hyscribe_testkit::hooks::recorded(&[], || {
        comment_avatar(&options, (None, b" A@b.test"), 50)
    });
    let fired = avatar_calls(fired);
    assert_eq!(fired[0].2[0], hash);
    assert_eq!(
        fired[0].2[1].get_str("default"),
        Some(&Value::String(b"mystery".to_vec()))
    );
    // No address, nothing to tell.
    let (_, fired) = hyscribe_testkit::hooks::recorded(&[], || forced_avatar_url(&options, 96));
    assert_eq!(fired[0].2[0], Value::String(Vec::new()));
    assert_eq!(
        fired[0].1.get_str("force_default"),
        Some(&Value::Bool(true))
    );
    // The avatar block: a user's ID, a registered commenter's, or the hash.
    let (_, fired) = hyscribe_testkit::hooks::recorded(&[], || avatar_block(None));
    let fired = avatar_calls(fired);
    assert_eq!(fired[0].2[0], Value::Int(1));
    let (_, fired) =
        hyscribe_testkit::hooks::recorded(&[], || avatar_block(Some(commenter("comment", 1))));
    let fired = avatar_calls(fired);
    assert_eq!(fired[0].2[0], Value::Int(1));
    let (_, fired) =
        hyscribe_testkit::hooks::recorded(&[], || avatar_block(Some(commenter("comment", 0))));
    let fired = avatar_calls(fired);
    assert_eq!(fired[0].2[0], hash);
}

fn answered<R>(answers: &[(&str, Value)], run: impl FnOnce() -> R) -> R {
    hyscribe_testkit::hooks::recorded(answers, run).0
}

/// What `pre_get_avatar` answers is the avatar, which `get_avatar` then
/// filters; `get_avatar_url` gives the address of both sizes, escaped.
#[test]
fn avatar_filters_replace_the_html_and_the_url() {
    let options = avatar_options("1");
    let user = avatar_user();
    let string = |text: &str| Value::String(text.as_bytes().to_vec());
    let run = |answers: &[(&str, Value)]| {
        String::from_utf8(answered(answers, || user_avatar(&options, &user, 28))).unwrap()
    };
    assert_eq!(
        run(&[("pre_get_avatar", string("<i>pre</i>"))]),
        "<i>pre</i>"
    );
    let both = [
        ("pre_get_avatar", string("<i>pre</i>")),
        ("get_avatar", string("<i>done</i>")),
    ];
    assert_eq!(run(&both), "<i>done</i>");
    assert_eq!(run(&[("get_avatar", Value::Bool(false))]), "");
    let cdn = [("get_avatar_url", string("https://cdn.test/a.png?x=1&y=2"))];
    let shown = run(&cdn);
    assert!(
        shown.contains("src='https://cdn.test/a.png?x=1&#038;y=2' srcset='https://cdn.test/a.png?x=1&#038;y=2 2x'"),
        "{shown}"
    );
    assert_eq!(run(&[("get_avatar_url", Value::Bool(false))]), "");
    // Another type than the arguments' array is not taken.
    assert_eq!(run(&[("get_avatar_data", string("x"))]), run(&[]));
}

fn entries(pairs: &[(&str, Value)]) -> Value {
    Value::Array(
        pairs
            .iter()
            .map(|(name, value)| (Key::String(name.as_bytes().to_vec()), value.clone()))
            .collect(),
    )
}

/// An answer to `get_avatar_data` is what the `<img>` is made from: its
/// alternative text, classes, extra attributes and the loading ones.
#[test]
fn avatar_data_answers_make_the_image() {
    let options = avatar_options("1");
    let user = avatar_user();
    let string = |text: &str| Value::String(text.as_bytes().to_vec());
    let classes = Value::Array(vec![(Key::Int(0), string("a")), (Key::Int(1), string("b"))]);
    let data = |class: Value, extra: &str| {
        entries(&[
            ("size", Value::Int(40)),
            ("height", Value::Int(41)),
            ("width", Value::Int(42)),
            ("default", string("mm")),
            ("force_default", Value::Bool(false)),
            ("url", string("https://cdn.test/d.png")),
            ("found_avatar", Value::Bool(true)),
            ("alt", string("ALT")),
            ("class", class),
            ("extra_attr", string(extra)),
            ("loading", string("lazy")),
            ("fetchpriority", string("high")),
            ("decoding", string("weird")),
        ])
    };
    let run = |answer: Value| {
        let answers = [("get_avatar_data", answer)];
        String::from_utf8(answered(&answers, || user_avatar(&options, &user, 28))).unwrap()
    };
    assert_eq!(
        run(data(classes, "data-x='1' loading = 'eager'")),
        "<img alt='ALT' src='https://cdn.test/d.png' srcset='https://cdn.test/d.png 2x' \
         class='avatar avatar-40 photo a b' height='41' width='42' \
         data-x='1' loading = 'eager' fetchpriority='high'/>"
    );
    let shown = run(data(string("solo"), "xloading='x'"));
    assert!(
        shown.contains("class='avatar avatar-40 photo solo'"),
        "{shown}"
    );
    assert!(
        shown.ends_with("xloading='x' loading='lazy' fetchpriority='high'/>"),
        "{shown}"
    );
    let forced = run(entries(&[
        ("size", Value::Int(40)),
        ("url", string("/x.png")),
        ("force_default", Value::Bool(true)),
        ("found_avatar", Value::Bool(true)),
    ]));
    assert!(
        forced.contains("class='avatar avatar-40 photo avatar-default'"),
        "{forced}"
    );
}

/// A URL given to `pre_get_avatar_data` is kept, and `get_avatar_url` does
/// not run; a comment type without avatars has none for `get_avatar_data`.
#[test]
fn avatar_data_before_and_without_a_url() {
    let string = |text: &str| Value::String(text.as_bytes().to_vec());
    let pre = entries(&[
        ("size", Value::Int(30)),
        ("height", Value::Int(30)),
        ("width", Value::Int(30)),
        ("url", string("https://cdn.test/p.png")),
    ]);
    let answers = [("pre_get_avatar_data", pre)];
    let (shown, fired) = hyscribe_testkit::hooks::recorded(&answers, || avatar_block(None));
    assert!(shown.contains("src='https://cdn.test/p.png'"), "{shown}");
    assert!(
        shown.contains("class='avatar avatar-30 photo avatar-default"),
        "{shown}"
    );
    assert!(!fired.iter().any(|(hook, ..)| hook == "get_avatar_url"));
    let (shown, fired) =
        hyscribe_testkit::hooks::recorded(&[], || avatar_block(Some(commenter("pingback", 0))));
    assert!(!shown.contains("<img"), "{shown}");
    let (_, data, _) = fired
        .iter()
        .find(|(hook, ..)| hook == "get_avatar_data")
        .unwrap();
    assert_eq!(data.get_str("url"), Some(&Value::Bool(false)));
    assert!(!fired.iter().any(|(hook, ..)| hook == "get_avatar_url"));
}

/// The Discussion settings show avatars whether or not the site does; a
/// site that shows none gives an admin list none, `pre_get_avatar` first.
#[test]
fn avatars_follow_show_avatars_with_filters_attached() {
    let user = avatar_user();
    let (none, fired) =
        hyscribe_testkit::hooks::recorded(&[], || user_avatar(&avatar_options(""), &user, 28));
    assert!(none.is_empty());
    assert_eq!(avatar_calls(fired).len(), 1);
    let (shown, _) = hyscribe_testkit::hooks::recorded(&[], || {
        default_avatar(&avatar_options(""), b"nobody", "mystery", 32)
    });
    assert!(shown.starts_with(b"<img"));
}

/// `user_avatar_url()` hashes the user's address, takes initials from their
/// name, and hands the user's ID to the avatar filters.
#[test]
fn user_avatar_url_uses_the_users_address_name_and_id() {
    let options = avatar_options("1");
    let user = hyscribe_model::User {
        id: 7,
        email: b" A@b.test".to_vec(),
        display_name: b"Ann Example".to_vec(),
        ..hyscribe_model::User::default()
    };
    let query = "s=24&d=initials&r=g&initials=AE";
    let expected = format!("https://secure.gravatar.com/avatar/{A_B_HASH}?{query}");
    let run = || user_avatar_url(&options, &user, 24);
    let expected = Value::String(expected.into_bytes());
    assert_eq!(run(), expected);
    let (hooked, fired) = hyscribe_testkit::hooks::recorded(&[], run);
    assert_eq!(hooked, expected);
    assert_eq!(fired[0].0, "pre_get_avatar_data");
    assert_eq!(fired[0].2[0], Value::Int(7));
}

/// The avatar URLs of the REST API: a comment type without avatars runs
/// `pre_get_avatar_data` and has `false` unless it is given a URL, and so
/// has an avatar whose URL a callback makes `false`.
#[test]
fn an_avatar_without_a_url_is_false() {
    let options = avatar_options("1");
    let pingback = commenter("pingback", 0);
    let run = || comment_avatar_url(&options, (&pingback, None), 24);
    assert_eq!(run(), Value::Bool(false));
    let (hooked, fired) = hyscribe_testkit::hooks::recorded(&[], run);
    assert_eq!(hooked, Value::Bool(false));
    let names: Vec<&str> = fired.iter().map(|(hook, ..)| hook.as_str()).collect();
    assert_eq!(names, ["pre_get_avatar_data", "get_avatar_data"]);
    let given = Value::String(b"https://cdn.test/p.png".to_vec());
    let pre = entries(&[("url", given.clone())]);
    assert_eq!(answered(&[("pre_get_avatar_data", pre)], run), given);
    let none = [("get_avatar_url", Value::Bool(false))];
    let user = avatar_user();
    let of_user = answered(&none, || user_avatar_url(&options, &user, 24));
    assert_eq!(of_user, Value::Bool(false));
}

/// The size, default and rating `pre_get_avatar_data` answers are the URL's
/// as they are, each left out when empty.
#[test]
fn the_avatar_s_url_has_the_filtered_arguments_as_they_are() {
    let options = avatar_options("1");
    let user = avatar_user();
    let string = |text: &str| Value::String(text.as_bytes().to_vec());
    let url = |size: Value, rating: &str| {
        let pre = entries(&[
            ("size", size),
            ("default", string("mm")),
            ("rating", string(rating)),
        ]);
        let url = answered(&[("pre_get_avatar_data", pre)], || {
            user_avatar_url(&options, &user, 24)
        });
        let url = String::from_utf8(url.to_php_string()).unwrap();
        url.split_once('?').unwrap().1.to_owned()
    };
    assert_eq!(url(Value::Int(-7), "PG"), "s=-7&d=mm&r=PG");
    assert_eq!(url(Value::Int(0), ""), "d=mm");
}

/// The Discussion settings' avatars tell the callbacks PHP's arguments:
/// `force_display` is not one of them.
#[test]
fn a_default_avatar_is_not_told_to_be_displayed() {
    let options = avatar_options("");
    let (_, fired) = hyscribe_testkit::hooks::recorded(&[], || {
        default_avatar(&options, b"nobody", "mystery", 32)
    });
    let fired = avatar_calls(fired);
    let told = fired[0].2[1].get_str("force_display");
    assert_eq!(told, Some(&Value::Bool(false)));
}

/// A classic theme's tag prints the avatar and tells the callbacks its ID.
#[test]
fn a_theme_s_avatar_is_an_image_of_the_id_it_names() {
    let face = || {
        vec![(
            Key::String(b"class".to_vec()),
            Value::String(b"face".to_vec()),
        )]
    };
    let look = || (48, Value::String(Vec::new()), &b"Wapuu"[..]);
    let run = || {
        with_avatars(None, |context| {
            tag_avatar(context, &Value::Int(99), look(), face())
        })
    };
    let plain = run();
    assert!(plain.starts_with("<img alt='Wapuu'"), "{plain}");
    assert!(plain.contains(" face' height='48' width='48'"), "{plain}");
    let (hooked, fired) = hyscribe_testkit::hooks::recorded(&[], run);
    assert_eq!(hooked, plain);
    assert_eq!(avatar_calls(fired)[0].2[0], Value::Int(99));
}

/// `force_display` prints a theme's avatar where the site shows none.
#[test]
fn a_theme_s_avatar_can_be_displayed_where_none_are() {
    let tag = |force| {
        with_avatars_shown(b"0", None, |context| {
            let args = vec![(Key::String(b"force_display".to_vec()), Value::Bool(force))];
            let look = (48, Value::String(Vec::new()), &b""[..]);
            tag_avatar(context, &Value::Int(99), look, args)
        })
    };
    assert_eq!(tag(false), "");
    assert!(tag(true).starts_with("<img alt=''"));
}

/// The avatar block tells the callbacks the user ID it names as it is.
#[test]
fn the_avatar_block_tells_the_id_it_names() {
    for id in ["99", "-1"] {
        let markup = format!(r#"<!-- wp:avatar {{"userId":{id},"size":48}} /-->"#);
        let run = || avatar_block_in(&markup, None);
        let (_, fired) = hyscribe_testkit::hooks::recorded(&[], run);
        let fired = avatar_calls(fired);
        assert_eq!(fired[0].2[0], Value::Int(id.parse().unwrap()));
    }
}

/// `gravatar_default` clears `default` to `false` for the avatar filters
/// and leaves no `d` query argument on the Gravatar URL.
#[test]
fn gravatar_default_omits_the_default_argument_with_filters_attached() {
    let options = |name: &str| match name {
        "avatar_default" => Some(b"gravatar_default".to_vec()),
        "avatar_rating" => Some(b"G".to_vec()),
        _ => None,
    };
    let expected = format!("https://secure.gravatar.com/avatar/{A_B_HASH}?s=24&r=g");
    let run = || avatar_url(&options, b" A@b.test", b"", 24);
    let expected = Value::String(expected.into_bytes());
    assert_eq!(run(), expected);
    let (hooked, fired) = hyscribe_testkit::hooks::recorded(&[], run);
    assert_eq!(hooked, expected);
    let default = fired[0].1.get_str("default");
    assert_eq!(default, Some(&Value::Bool(false)));
}

/// The avatar filter path runs only while an extension has a callback on
/// one of the five avatar filters.
#[test]
fn avatar_hooks_attach_only_for_avatar_filters() {
    use std::sync::Arc;

    use hyscribe_model::hooks::{Dispatch, scoped};

    struct Only(&'static str);
    impl Dispatch for Only {
        fn attached(&self, hook: &str) -> bool {
            hook == self.0
        }
        fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
            value
        }
        fn action(&self, _: &str, _: &[Value]) {}
    }
    assert!(!avatar_hooks::attached());
    assert!(!avatar_hooks::image_filters());
    let has = |hook: &'static str| {
        let dispatch: Arc<dyn Dispatch> = Arc::new(Only(hook));
        scoped(&dispatch, avatar_hooks::attached)
    };
    assert!(!has("the_content"));
    for hook in [
        "pre_get_avatar",
        "pre_get_avatar_data",
        "get_avatar_data",
        "get_avatar_url",
        "get_avatar",
    ] {
        assert!(has(hook), "{hook}");
    }
}

/// Answers `post_password_required` with `answer`, and notes that it ran.
struct PasswordFilter {
    answer: Value,
    ran: std::sync::atomic::AtomicBool,
}

impl hyscribe_model::hooks::Dispatch for PasswordFilter {
    fn attached(&self, hook: &str) -> bool {
        hook == "post_password_required"
    }

    fn filter(&self, hook: &str, _value: Value, args: &[Value]) -> Value {
        assert_eq!(hook, "post_password_required");
        assert_eq!(args.len(), 1);
        self.ran.store(true, std::sync::atomic::Ordering::SeqCst);
        self.answer.clone()
    }

    fn action(&self, _hook: &str, _args: &[Value]) {}
}

/// A post with a password is hidden from a visitor without its cookie, and
/// an extension's `post_password_required` answer counts by PHP's truth:
/// anything not empty keeps it hidden, an empty one lets it show.
#[test]
fn an_extension_s_password_answer_counts_by_php_truth() {
    let theme = twentytwentyfive();
    let site = Fixture::default();
    let context = Context {
        theme: &theme,
        site: &site,
        request: &Request::default(),
        post_id: None,
        query: None,
        comment: None,
        comment_depth: 0,
        comment_held: false,
        terms: Default::default(),
        loading: Default::default(),
        oembeds: Default::default(),
        alternation: Default::default(),
        passwords: Default::default(),
        cookie_checks: Default::default(),
    };
    let post = Post {
        id: 7,
        password: b"pw".to_vec(),
        ..Post::default()
    };
    assert!(context.password_required(&post));
    let open = Post {
        password: Vec::new(),
        ..post.clone()
    };
    assert!(!context.password_required(&open));
    let text = |s: &str| Value::String(s.as_bytes().to_vec());
    for (answer, required) in [
        (Value::Bool(true), true),
        (Value::Int(1), true),
        (text("yes"), true),
        (Value::Bool(false), false),
        (Value::Int(0), false),
        (text("0"), false),
        (text(""), false),
        (Value::Null, false),
        (Value::Array(Vec::new()), false),
    ] {
        let filter = std::sync::Arc::new(PasswordFilter {
            answer: answer.clone(),
            ran: false.into(),
        });
        let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = filter.clone();
        let (protected, unprotected) = hyscribe_model::hooks::scoped(&dispatch, || {
            (
                context.password_required(&post),
                context.password_required(&open),
            )
        });
        assert_eq!(protected, required, "{answer:?}");
        assert_eq!(
            unprotected, required,
            "{answer:?} on a post with no password"
        );
        assert!(filter.ran.load(std::sync::atomic::Ordering::SeqCst));
    }
    // One that did not run to its end lets nothing show, whatever was answered.
    for answer in [None, Some(Value::Bool(false))] {
        let checks = hyscribe_testkit::hooks::unrun(&["post_password_required"], answer);
        let hidden = || [&post, &open].map(|post| context.password_required(post));
        assert_eq!(hyscribe_model::hooks::scoped(&checks, hidden), [true, true]);
    }
}

/// The cookie that is the hash of a post's password opens it, one that is
/// not does not, and one request hashes at most 32 different passwords.
#[test]
fn a_cookie_opens_only_the_post_it_is_the_hash_of() {
    let theme = twentytwentyfive();
    let site = Fixture::default();
    let hash = hyscribe_auth::postpass::hash_post_password_with(b"pw", [1; 6]);
    let asking = |cookie: Option<Vec<u8>>| Request {
        postpass: cookie,
        ..Request::default()
    };
    macro_rules! with {
        ($request:expr) => {
            Context {
                theme: &theme,
                site: &site,
                request: $request,
                post_id: None,
                query: None,
                comment: None,
                comment_depth: 0,
                comment_held: false,
                terms: Default::default(),
                loading: Default::default(),
                oembeds: Default::default(),
                alternation: Default::default(),
                passwords: Default::default(),
                cookie_checks: Default::default(),
            }
        };
    }
    let post = |password: &str| Post {
        id: 7,
        password: password.as_bytes().to_vec(),
        ..Post::default()
    };
    let request = asking(Some(hash));
    let context = with!(&request);
    assert!(!context.password_required(&post("pw")));
    assert!(!context.password_required(&post("pw")), "from the memo");
    assert!(context.password_required(&post("other")));
    for n in 0..40 {
        assert!(context.password_required(&post(&format!("x{n}"))));
    }
    assert!(
        !context.password_required(&post("pw")),
        "still the first check's"
    );
    let request = asking(Some(b"$P$Bnotahash".to_vec()));
    assert!(with!(&request).password_required(&post("pw")));
    let request = asking(None);
    assert!(with!(&request).password_required(&post("pw")));
}

/// The comment date block's dates go through the `get_comment_date` filter
/// of the extensions, in PHP's order: the date (a Unix time for a
/// `human-diff` one), then the `c` of its `datetime`, each handed the
/// format as the block gave it and the comment's ID.
#[test]
fn the_comment_date_block_applies_the_comment_date_filter() {
    use crate::recorder::Recorder;
    use hyscribe_model::hooks::scoped;
    let theme = twentytwentyfive();
    let site = Fixture {
        options: HashMap::from([("date_format".to_owned(), b"F j, Y".to_vec())]),
        ..Fixture::default()
    };
    let request = Request {
        now: 1_772_600_767 + 3 * 3600,
        ..Request::default()
    };
    let comment = hyscribe_model::Comment {
        id: 7,
        date: "2026-03-04 05:06:07".into(),
        ..hyscribe_model::Comment::default()
    };
    let context = Context {
        theme: &theme,
        site: &site,
        request: &request,
        post_id: Some(1),
        query: None,
        comment: Some(comment),
        comment_depth: 1,
        comment_held: false,
        terms: Default::default(),
        loading: Default::default(),
        oembeds: Default::default(),
        alternation: Default::default(),
        passwords: Default::default(),
        cookie_checks: Default::default(),
    };
    let render = |markup: &[u8]| String::from_utf8(render_markup(&context, markup)).unwrap();
    let plain = render(b"<!-- wp:comment-date /-->");
    assert!(
        plain.contains("<time datetime=\"2026-03-04T05:06:07+00:00\"><a href=\"#comment-7\">March 4, 2026</a></time>"),
        "{plain}"
    );
    let text = |value: &str| Value::String(value.as_bytes().to_vec());
    let (extension, calls) = Recorder::answering(&["get_comment_date"], "~");
    let marked = scoped(&extension, || render(b"<!-- wp:comment-date /-->"));
    assert!(
        marked.contains("<time datetime=\"2026-03-04T05:06:07+00:00~\"><a href=\"#comment-7\">March 4, 2026~</a></time>"),
        "{marked}"
    );
    scoped(&extension, || {
        render(br#"<!-- wp:comment-date {"format":"Y"} /-->"#)
    });
    // A `human-diff` date asks for the Unix time, which an answer that is
    // not a number leaves as it was.
    let human = scoped(&extension, || {
        render(br#"<!-- wp:comment-date {"format":"human-diff"} /-->"#)
    });
    assert!(human.contains("3 hours ago</a></time>"), "{human}");
    let (same, again) = Recorder::answering(&["get_comment_date"], "");
    let human = scoped(&same, || {
        render(br#"<!-- wp:comment-date {"format":"human-diff"} /-->"#)
    });
    assert!(human.contains("3 hours ago</a></time>"), "{human}");
    let calls: Vec<_> = calls
        .lock()
        .unwrap()
        .iter()
        .map(|(_, args)| args.clone())
        .collect();
    assert_eq!(calls[0], [text("March 4, 2026"), text(""), Value::Int(7)]);
    assert_eq!(
        calls[1],
        [text("2026-03-04T05:06:07+00:00"), text("c"), Value::Int(7)]
    );
    assert_eq!(calls[2], [text("2026"), text("Y"), Value::Int(7)]);
    assert_eq!(calls[4], [text("1772600767"), text("U"), Value::Int(7)]);
    assert_eq!(again.lock().unwrap().len(), 2);
}

/// `get_comment_time()`'s filter is handed the format, that the time is not
/// GMT and is translated, and the comment's ID, and answers for the legacy
/// comments' template.
#[test]
fn the_comment_time_filter_is_handed_its_arguments() {
    use crate::recorder::Recorder;
    use hyscribe_model::hooks::scoped;
    let comment = hyscribe_model::Comment {
        id: 7,
        ..hyscribe_model::Comment::default()
    };
    assert_eq!(
        get_comment_time(&comment, b"c", b"12:00".to_vec()),
        b"12:00"
    );
    let (extension, calls) = Recorder::answering(&["get_comment_time"], "~");
    let time = scoped(&extension, || {
        get_comment_time(&comment, b"c", b"12:00".to_vec())
    });
    assert_eq!(time, b"12:00~");
    let text = |value: &str| Value::String(value.as_bytes().to_vec());
    assert_eq!(
        calls.lock().unwrap()[0].1,
        [
            text("12:00"),
            text("c"),
            Value::Bool(false),
            Value::Bool(true),
            Value::Int(7)
        ]
    );
}

/// A preview's title stands after a block that uses no query, as before it:
/// only a query block's own takes the page's post object away.
#[test]
fn a_block_without_a_query_keeps_the_previewed_post() {
    let theme = twentytwentyfive();
    let site = crate::fixture::DefaultInstall { home: Vec::new() };
    let previewed = Post {
        title: b"As previewed".to_vec(),
        ..site.post(1).unwrap()
    };
    let request = Request {
        post: Some(1),
        posts: vec![previewed],
        singular: true,
        ..Request::default()
    };
    let title = "<!-- wp:post-title /-->";
    for before in ["", "<!-- wp:site-title /-->"] {
        let markup = format!("{before}{title}");
        let page =
            crate::template::Renderer::new(&theme, &site, &request).render(markup.as_bytes());
        let page = String::from_utf8(page).unwrap();
        assert!(page.contains(">As previewed</h2>"), "{page}");
    }
}

/// Loading optimization precedes the avatar filters, without an address.
fn avatar_calls(fired: Vec<hyscribe_testkit::hooks::Fired>) -> Vec<hyscribe_testkit::hooks::Fired> {
    let mut calls = fired
        .into_iter()
        .filter(|(name, ..)| !name.starts_with("wp_theme_json_data_"));
    let pre = calls.next().unwrap();
    assert_eq!(pre.0, "pre_wp_get_loading_optimization_attributes");
    assert_eq!(pre.1, Value::Bool(false));
    assert_eq!(pre.2[0], Value::String(b"img".to_vec()));
    assert_eq!(pre.2[2], Value::String(b"get_avatar".to_vec()));
    assert_eq!(pre.2[1].get_str("loading"), Some(&Value::Null));
    assert_eq!(pre.2[1].get_str("decoding"), Some(&Value::Null));
    let lazy = calls.next().unwrap();
    assert_eq!(lazy.0, "wp_lazy_loading_enabled");
    assert_eq!(lazy.2, [pre.2[0].clone(), pre.2[2].clone()]);
    let post = calls.next().unwrap();
    assert_eq!(post.0, "wp_get_loading_optimization_attributes");
    assert_eq!(post.2, pre.2);
    let rest: Vec<_> = calls.collect();
    assert_eq!(rest[0].0, "pre_get_avatar");
    rest
}

/// A query title of an empty type prints nothing, on an archive too, and a
/// level PHP casts to 0 is a paragraph.
#[test]
fn a_query_title_follows_its_type_and_level() {
    let theme = twentytwentyfive();
    let site = crate::fixture::DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let request = Request {
        archive: Some(Archive::Date),
        ..Request::default()
    };
    let renderer = crate::template::Renderer::new(&theme, &site, &request);
    let titled = |attributes: &str| {
        let markup = format!("<!-- wp:query-title {{{attributes}}} /-->");
        String::from_utf8(render_markup(&renderer.context, markup.as_bytes())).unwrap()
    };
    assert_eq!(titled(r#""type":"""#), "");
    for (level, tag) in [("0", "p"), (r#""0""#, "p"), ("0.0", "p"), ("3", "h3")] {
        let title = titled(&format!(r#""type":"archive","level":{level}"#));
        assert!(title.starts_with(&format!("<{tag} ")), "{level}: {title}");
    }
    assert!(titled(r#""type":"archive""#).starts_with("<h1 "));
}

#[test]
fn avatar_loading_can_be_disabled_or_overridden() {
    let lazy = [("wp_lazy_loading_enabled", Value::Bool(false))];
    let shown = answered(&lazy, || avatar_block(None));
    assert!(!shown.contains("loading="));
    assert!(shown.contains("decoding='async'"));
    let show = || {
        with_avatars(None, |context| {
            let args = vec![(
                Key::String(b"decoding".to_vec()),
                Value::String(b"sync".to_vec()),
            )];
            let look = (48, Value::String(Vec::new()), &b""[..]);
            tag_avatar(context, &Value::Int(7), look, args)
        })
    };
    assert!(show().contains("decoding='sync'"));
    let answer = entries(&[("decoding", Value::String(b"auto".to_vec()))]);
    let shown = answered(
        &[("pre_wp_get_loading_optimization_attributes", answer)],
        show,
    );
    assert!(shown.contains("decoding='auto'"));
}

#[test]
fn avatar_optimization_runs_without_avatar_callbacks() {
    const HOOKS: &[&[&str]] = &[
        &[crate::media::PRE],
        &[crate::media::POST],
        &[crate::media::LAZY],
    ];
    for &hooks in HOOKS {
        let (extension, calls) = crate::recorder::Recorder::answering(hooks, "");
        let html = hyscribe_model::hooks::scoped(&extension, || avatar_block(None));
        assert_eq!(html, avatar_block(None));
        let calls = calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, hooks[0]);
        assert_eq!(
            calls[0].1.last(),
            Some(&Value::String(b"get_avatar".to_vec()))
        );
    }
}

/// The previous link of an attachment page is empty when the visitor may
/// not read the post the file is attached to.
#[test]
fn an_attachment_page_links_no_unreadable_parent() {
    let theme = twentytwentyfive();
    let link = |status: &str| {
        let forced = Post {
            id: 9001,
            title: b"Secret".to_vec(),
            status: status.into(),
            post_type: "post".into(),
            date: "2026-11-02 00:00:00".into(),
            ..Post::default()
        };
        let site = WithPost {
            base: crate::fixture::DefaultInstall {
                home: b"http://127.0.0.1:8081".to_vec(),
            },
            post: Some(Post {
                id: 9000,
                parent: 9001,
                status: "inherit".into(),
                post_type: "attachment".into(),
                ..Post::default()
            }),
            date_format: b"F j, Y".to_vec(),
            forced: Some(forced),
        };
        let request = Request {
            attachment: true,
            ..Request::default()
        };
        let mut renderer = crate::template::Renderer::new(&theme, &site, &request);
        renderer.context.post_id = Some(9000);
        let context = &renderer.context;
        let link = adjacent_post_link(context, b"%link", b"%title", true, (None, &[]));
        String::from_utf8(link.unwrap()).unwrap()
    };
    assert!(link("publish").contains("Secret"));
    for status in ["draft", "private", "request-pending"] {
        assert_eq!(link(status), "", "{status}");
    }
}
