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
        statuses: &[hyscribe_model::StatusFilter],
    ) -> Option<Post> {
        match &self.forced {
            Some(forced) => Some(forced.clone()),
            None => self.base.adjacent_post(post, previous, terms, statuses),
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

/// A legacy comments block goes on to its template, and enqueues
/// `comment-reply.js`, for a post that takes comments or has some.
#[test]
fn legacy_comments_run_for_posts_with_comments() {
    let theme = twentytwentyfive();
    let request = Request::default();
    let case = |status: &str, count: i64, name: &str, markup: &[u8]| {
        let site = Fixture {
            post: Some(Post {
                id: 1,
                comment_status: status.into(),
                comment_count: count,
                ..Post::default()
            }),
            ..Fixture::default()
        };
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
            passwords: Default::default(),
            cookie_checks: Default::default(),
        };
        let block = &parse_blocks(markup)[0];
        let attrs = block.attrs.as_deref().unwrap();
        legacy_comments_ran(&context, name, attrs).map(|post| post.id)
    };
    let legacy = b"<!-- wp:comments {\"legacy\":true} /-->";
    let plain = b"<!-- wp:comments /-->";
    let old = b"<!-- wp:post-comments /-->";
    assert_eq!(case("open", 0, "core/comments", legacy), Some(1));
    assert_eq!(case("open", 0, "core/post-comments", old), Some(1));
    assert_eq!(case("closed", 3, "core/comments", legacy), Some(1));
    assert_eq!(case("closed", 1, "core/comments", legacy), Some(1));
    assert_eq!(case("closed", 0, "core/comments", legacy), None);
    assert_eq!(case("open", 0, "core/comments", plain), None);
    assert_eq!(case("open", 0, "core/group", legacy), None);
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
    let avatar = String::from_utf8(comment_avatar(&options(b"1"), b"a@b.test", 50)).unwrap();
    assert!(avatar.contains("?s=50&#038;d=mm' srcset="), "{avatar}");
    assert_eq!(
        comment_avatar(&options(b"0"), b"a@b.test", 50),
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
    assert_eq!(String::from_utf8(url).unwrap(), expected);
    // The editor's discussion settings' avatar, as `post-editor.tsv` has it.
    let forced = forced_avatar_url(&options, 96);
    let expected = "https://secure.gravatar.com/avatar/?s=96&d=mm&f=y&r=g";
    assert_eq!(String::from_utf8(forced).unwrap(), expected);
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
