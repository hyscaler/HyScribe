// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_model::{PostQuery, Term};
use hyscribe_phpser::json_decode;
use hyscribe_testkit::unhex;

use super::*;
use crate::site::{Request, Site};
use crate::template::render_content;
use crate::theme::twentytwentyfive;

/// One in-memory post of the golden script, seen from `home`.
struct Fixture {
    post: Post,
    home: Vec<u8>,
    siteurl: Vec<u8>,
    smilies: bool,
    migration: Option<Vec<u8>>,
}

impl Site for Fixture {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        match name {
            "use_smilies" => Some(if self.smilies {
                b"1".to_vec()
            } else {
                b"0".to_vec()
            }),
            "siteurl" => Some(self.siteurl.clone()),
            "https_migration_required" => self.migration.clone(),
            _ => None,
        }
    }

    fn home_url(&self) -> Vec<u8> {
        self.home.clone()
    }

    fn post(&self, id: u64) -> Option<Post> {
        (id == self.post.id).then(|| self.post.clone())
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
}

/// The site and request of a `content` or `teaser` case.
fn case(state: &[u8], row: &[u8]) -> (Fixture, Request) {
    let state = json_decode(state).unwrap();
    let row = json_decode(row).unwrap();
    let text = |name| row.get_str(name).unwrap().to_php_string();
    let post = Post {
        id: row.get_str("ID").unwrap().to_int() as u64,
        title: text("post_title"),
        content: text("post_content"),
        excerpt: row
            .get_str("post_excerpt")
            .map_or_else(Vec::new, Value::to_php_string),
        password: text("post_password"),
        status: "publish".into(),
        post_type: "post".into(),
        ..Post::default()
    };
    // The script sets `$more` in a singular request, as for the post asked for.
    let singular = state.get_str("singular") == Some(&Value::Bool(true));
    let request = Request {
        singular,
        queried_object_id: if singular { post.id } else { 0 },
        page: state.get_str("page").map_or(0, |p| p.to_int() as u64),
        post: Some(post.id),
        ..Request::default()
    };
    let site = Fixture {
        post,
        home: state.get_str("home").unwrap().to_php_string(),
        siteurl: state.get_str("siteurl").unwrap().to_php_string(),
        smilies: true,
        migration: None,
    };
    (site, request)
}

/// The `content` and `teaser` cases of `reference/core-blocks/golden.sh`.
#[test]
fn post_content_matches_php() {
    let theme = twentytwentyfive();
    let golden = include_str!("../../tests/golden/core-blocks.tsv");
    let mut count = 0;
    for line in golden.lines() {
        let mut fields = line.split('\t');
        let kind = fields.next().unwrap();
        let mut field = || unhex(fields.next().unwrap());
        let (ours, php, what) = match kind {
            "content" => {
                let (markup, state, row, php) = (field(), field(), field(), field());
                let (site, request) = case(&state, &row);
                (
                    render_content(&theme, &site, &request, &markup),
                    php,
                    markup,
                )
            }
            "excerpt" => {
                let (markup, state, row, php) = (field(), field(), field(), field());
                let (site, mut request) = case(&state, &row);
                let state = json_decode(&state).unwrap();
                // get_the_excerpt() sets up its post itself: the request's is post 1.
                if request.singular {
                    request.queried_object_id = 1;
                }
                if state.get_str("post") != Some(&Value::Bool(true)) {
                    request.post = None;
                }
                let mut renderer = Renderer::new(&theme, &site, &request);
                renderer.elements_id = state.get_str("elements").unwrap().to_int() as u64;
                (renderer.render(&markup), php, markup)
            }
            "teaser" => {
                let (state, row, php) = (field(), field(), field());
                let (site, request) = case(&state, &row);
                let renderer = Renderer::new(&theme, &site, &request);
                (
                    get_the_content(&renderer, &site.post, None, false),
                    php,
                    row,
                )
            }
            _ => continue,
        };
        assert_eq!(
            String::from_utf8_lossy(&ours),
            String::from_utf8_lossy(&php),
            "{}",
            String::from_utf8_lossy(&what)
        );
        count += 1;
    }
    assert!(count >= 146);
}

/// `reference/insecure-home-url/golden.sh`: its content, then each home,
/// siteurl and `https_migration_required` state with the result.
#[test]
fn insecure_home_urls_match_php() {
    let mut lines = include_str!("../../tests/golden/insecure-home-url.tsv").lines();
    let content = unhex(lines.next().unwrap());
    let mut count = 0;
    for line in lines {
        let [home, siteurl, stored, set, expected] =
            <[&str; 5]>::try_from(line.split('\t').collect::<Vec<_>>()).unwrap();
        let site = Fixture {
            post: Post::default(),
            home: unhex(home),
            siteurl: unhex(siteurl),
            smilies: false,
            migration: (set == "1").then(|| unhex(stored)),
        };
        assert_eq!(
            String::from_utf8_lossy(&replace_insecure_home_url(&site, &content)),
            String::from_utf8_lossy(&if expected == "=" {
                content.clone()
            } else {
                unhex(expected)
            }),
            "home {:?} siteurl {:?} option {:?}",
            String::from_utf8_lossy(&site.home),
            String::from_utf8_lossy(&site.siteurl),
            site.migration.as_deref().map(String::from_utf8_lossy),
        );
        count += 1;
    }
    assert_eq!(count, 384);
}

#[test]
fn post_content_needs_a_post() {
    let theme = twentytwentyfive();
    let (mut site, request) = case(
        br#"{"singular":true,"home":"","siteurl":""}"#,
        br#"{"ID":5,"post_title":"T","post_content":"<p>:)</p>","post_password":""}"#,
    );
    let html = |site: &Fixture, request: &Request, markup: &str| {
        String::from_utf8(render_content(&theme, site, request, markup.as_bytes())).unwrap()
    };
    let outside = Request {
        post: None,
        ..request.clone()
    };
    assert_eq!(html(&site, &outside, "<!-- wp:post-content /-->"), "");
    let missing = Request {
        post: Some(6),
        ..request.clone()
    };
    assert_eq!(html(&site, &missing, "<!-- wp:post-content /-->"), "");
    assert_eq!(
        html(
            &site,
            &request,
            r#"<!-- wp:post-content {"tagName":"section"} /-->"#
        ),
        r#"<section class="entry-content wp-block-post-content is-layout-flow wp-block-post-content-is-layout-flow">"#.to_string()
            + "<p>\u{1f642}</p>\n</section>"
    );
    site.smilies = false;
    assert!(html(&site, &request, "<!-- wp:post-content /-->").contains("<p>:)</p>"));
    site.smilies = true;
    // Unterminated more tags and delimiters are left as they are; without
    // blocks, wpautop() gives the tag a paragraph of its own.
    site.post.content = b"<p>a</p><!--more".to_vec();
    assert!(
        html(&site, &request, "<!-- wp:post-content /-->").contains("<p>a</p>\n<p><!--more\n</p>")
    );
    site.post.content = b"<p>a</p><!--more--><!-- wp:more".to_vec();
    assert!(
        html(&site, &request, "<!-- wp:post-content /-->")
            .contains(r#"<span id="more-5"></span><!-- wp:more"#)
    );
}

/// A protected post's password form, in a block theme, enqueues the button
/// block's stylesheet, as PHP's does on the Theme Test Data's pages.
#[test]
fn password_forms_enqueue_the_button_style() {
    let theme = twentytwentyfive();
    for (password, enqueued) in [("enter", true), ("", false)] {
        let row = format!(
            r#"{{"ID":5,"post_title":"T","post_content":"<p>x</p>","post_password":"{password}"}}"#
        );
        let (site, request) = case(
            br#"{"singular":true,"home":"","siteurl":""}"#,
            row.as_bytes(),
        );
        let mut renderer = Renderer::new(&theme, &site, &request);
        renderer.render(b"<!-- wp:post-content /-->");
        let styles = &renderer.assets.styles;
        assert_eq!(styles.iter().any(|s| s == "wp-block-button"), enqueued);
    }
}

/// The content of an attachment, the global post, has its link first, as
/// `prepend_attachment()` puts it; another post's has not, and the global
/// post is as it was after.
#[test]
fn attachment_content_has_its_link_first() {
    let theme = twentytwentyfive();
    let (mut site, request) = case(
        br#"{"singular":true,"home":"","siteurl":""}"#,
        br#"{"ID":5,"post_title":"T","post_content":"Words","post_password":""}"#,
    );
    let mut renderer = Renderer::new(&theme, &site, &request);
    let plain = String::from_utf8(renderer.the_content(&site.post)).unwrap();
    assert_eq!(plain, "<p>Words</p>\n");
    site.post.post_type = "attachment".into();
    site.post.mime_type = "image/png".into();
    site.post.guid = b"http://s.test/wp-content/uploads/a.png".to_vec();
    let mut renderer = Renderer::new(&theme, &site, &request);
    let content = String::from_utf8(renderer.the_content(&site.post)).unwrap();
    let link = "<p class=\"attachment\"><a href='http://s.test/wp-content/uploads/a.png'>";
    assert!(content.starts_with(link), "{content}");
    assert!(content.ends_with("</p>\n<p>Words</p>\n"), "{content}");
    assert!(renderer.attachment.is_none());
}

/// What a callback of `the_content` sees of `doing_filter( 'the_content' )`:
/// it is running there, and not after.
struct SeesTheContent(std::sync::Mutex<Vec<bool>>);

impl hyscribe_model::hooks::Dispatch for SeesTheContent {
    fn attached(&self, hook: &str) -> bool {
        hook == "the_content"
    }

    fn filter(
        &self,
        _: &str,
        value: hyscribe_phpser::Value,
        _: &[hyscribe_phpser::Value],
    ) -> hyscribe_phpser::Value {
        let inside = crate::global::global().is_some_and(|global| global.in_the_content);
        self.0.lock().unwrap().push(inside);
        value
    }

    fn action(&self, _: &str, _: &[hyscribe_phpser::Value]) {}
}

/// A filter of `the_content` runs with `in_the_content` published, and the
/// flag is gone once the filter has run.
#[test]
fn a_the_content_filter_runs_inside_the_content() {
    let theme = twentytwentyfive();
    let (site, request) = case(
        br#"{"singular":true,"home":"","siteurl":""}"#,
        br#"{"ID":5,"post_title":"T","post_content":"Words","post_password":""}"#,
    );
    let seen = std::sync::Arc::new(SeesTheContent(std::sync::Mutex::new(Vec::new())));
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = seen.clone();
    hyscribe_model::hooks::scoped(&dispatch, || {
        let mut renderer = Renderer::new(&theme, &site, &request);
        renderer.the_content(&site.post);
    });
    assert_eq!(*seen.0.lock().unwrap(), [true]);
    assert!(crate::global::global().is_none_or(|global| !global.in_the_content));
}

#[test]
fn empty_paragraphs_stay_empty() {
    let theme = twentytwentyfive();
    let (site, request) = case(
        br#"{"singular":true,"home":"","siteurl":""}"#,
        br#"{"ID":5,"post_title":"T","post_content":"","post_password":""}"#,
    );
    assert_eq!(
        render_content(&theme, &site, &request, b"<!-- wp:paragraph /-->"),
        b""
    );
}

#[test]
fn later_pages_of_a_post() {
    let theme = twentytwentyfive();
    let (site, request) = case(br#"{"singular":true,"home":"","siteurl":""}"#, br#"{"ID":5,"post_title":"T","post_content":"<p>One</p><!--nextpage--><p>Two</p><!--nextpage--><p>Three</p>","post_password":""}"#);
    let page = |n| {
        let request = Request {
            page: n,
            ..request.clone()
        };
        String::from_utf8(render_content(
            &theme,
            &site,
            &request,
            b"<!-- wp:post-content /-->",
        ))
        .unwrap()
    };
    assert!(page(2).contains("<p>Two</p>") && !page(2).contains("Three"));
    // A page past the last shows the last, as WordPress does.
    assert!(page(9).contains("<p>Three</p>"));
}

/// `get_the_password_form()` tells a wrong password from none yet by the
/// `wp-postpass_` cookie and `wp_get_raw_referer()` being the post's own
/// address: the `_wp_http_referer` query var when it is not empty (nor
/// `0`), else the `Referer` header when that is not.
#[test]
fn a_password_form_shows_the_error_for_a_cookie_and_the_post_s_own_referer() {
    let theme = twentytwentyfive();
    let (site, request) = case(
        br#"{"singular":true,"home":"","siteurl":""}"#,
        br#"{"ID":5,"post_title":"T","post_content":"<p>x</p>","post_password":"enter"}"#,
    );
    let own = String::from_utf8(crate::permalinks::permalink(&site, &site.post)).unwrap();
    let other = "/elsewhere";
    let query =
        |value: &str| hyscribe_phpser::parse_str(format!("_wp_http_referer={value}").as_bytes());
    let shown = |cookie: bool, get: &str, header: Option<&str>| {
        let request = Request {
            postpass: cookie.then(|| b"not-the-hash".to_vec()),
            get: query(get),
            referer: header.map(|header| header.as_bytes().to_vec()),
            ..request.clone()
        };
        let html = render_content(&theme, &site, &request, b"<!-- wp:post-content /-->");
        let html = String::from_utf8(html).unwrap();
        assert!(html.contains("post-password-form"), "{html}");
        let error = html.contains("<p id=\"error-pwbox-5\">Invalid password.</p>");
        assert_eq!(error, html.contains(" password-form-error"), "{html}");
        assert_eq!(error, html.contains(" aria-describedby=\"error-pwbox-5\""));
        error
    };
    // The header names the post, or the query var does.
    assert!(shown(true, "", Some(&own)));
    assert!(shown(true, &own, None));
    // A query var that is empty or `0` leaves it to the header.
    assert!(shown(true, "0", Some(&own)));
    // A query var that is not empty wins over the header.
    assert!(!shown(true, other, Some(&own)));
    assert!(shown(true, &own, Some(other)));
    // No cookie, another page or no referer is no wrong password.
    assert!(!shown(false, &own, Some(&own)));
    assert!(!shown(true, "", Some(other)));
    assert!(!shown(true, "", None));
    assert!(!shown(true, "", Some("")));
    assert!(!shown(true, "", Some("0")));
}

/// Answers the message of a wrong password with its own, as a filter of the
/// plugin that attached it does.
struct Worded;

impl hyscribe_model::hooks::Dispatch for Worded {
    fn attached(&self, hook: &str) -> bool {
        hook == "the_password_form_incorrect_password"
    }

    fn filter(&self, _: &str, _: Value, args: &[Value]) -> Value {
        assert_eq!(args.len(), 1);
        Value::String(b"Try again.".to_vec())
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// A filter on `the_password_form_incorrect_password` words the error of a
/// wrong password, given the post.
#[test]
fn a_filter_words_the_wrong_password_error() {
    let theme = twentytwentyfive();
    let (site, request) = case(
        br#"{"singular":true,"home":"","siteurl":""}"#,
        br#"{"ID":5,"post_title":"T","post_content":"<p>x</p>","post_password":"enter"}"#,
    );
    let own = crate::permalinks::permalink(&site, &site.post);
    let request = Request {
        postpass: Some(b"not-the-hash".to_vec()),
        referer: Some(own),
        ..request
    };
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = std::sync::Arc::new(Worded);
    let html = hyscribe_model::hooks::scoped(&dispatch, || {
        render_content(&theme, &site, &request, b"<!-- wp:post-content /-->")
    });
    let html = String::from_utf8(html).unwrap();
    assert!(
        html.contains("<p id=\"error-pwbox-5\">Try again.</p>"),
        "{html}"
    );
}

/// `the_content_more_link` of an extension is handed the link and its text
/// and answers the markup in the link's place; a singular request has none.
#[test]
fn an_extension_filters_the_more_link() {
    let theme = twentytwentyfive();
    let state = br#"{"singular":false,"home":"","siteurl":""}"#;
    let row =
        br#"{"ID":5,"post_title":"T","post_content":"Before<!--more-->After","post_password":""}"#;
    let (site, request) = case(state, row);
    let html = || {
        let markup = b"<!-- wp:post-content /-->";
        String::from_utf8(render_content(&theme, &site, &request, markup)).unwrap()
    };
    let (shown, fired) = hyscribe_testkit::hooks::recorded(&[], html);
    assert!(shown.contains("class=\"more-link\""), "{shown}");
    let more = fired
        .iter()
        .find(|(hook, ..)| hook == "the_content_more_link")
        .unwrap();
    let text = b"<span aria-label=\"Continue reading T\">(more&hellip;)</span>".to_vec();
    assert_eq!(more.2, [Value::String(text)]);
    let answer = Value::String(b"<b>mine</b>".to_vec());
    let (shown, _) = hyscribe_testkit::hooks::recorded(&[("the_content_more_link", answer)], html);
    assert!(shown.contains("Before<b>mine</b>"), "{shown}");
    assert!(!shown.contains("more-link"), "{shown}");
}

/// The delimiters go, lone and unended ones as the lazy pattern takes them,
/// in linear time when a post has many of one kind only.
#[test]
fn more_delimiters_go_in_linear_time() {
    let clean = |part: &str| {
        let all = format!("{part}<!-- wp:more -->");
        String::from_utf8(remove_more_delimiters(all.as_bytes(), part.as_bytes())).unwrap()
    };
    assert_eq!(
        clean("a<!-- wp:more {\"x\":1} -->b<!-- /wp:more -->c"),
        "abc"
    );
    assert_eq!(clean("a<!-- /wp:more -->b<!-- wp:more -->c"), "abc");
    assert_eq!(clean("a<!-- wp:more --><!-- wp:more"), "a<!-- wp:more");
    assert_eq!(clean("none"), "none");
    assert_eq!(
        remove_more_delimiters(b"x", b"<!-- /wp:more -->"),
        b"<!-- /wp:more -->"
    );
    let many = 300_000;
    for delimiter in ["<!-- wp:more -->x", "<!-- /wp:more -->x"] {
        assert!(
            clean(&delimiter.repeat(many)) == "x".repeat(many),
            "{delimiter}"
        );
    }
}
