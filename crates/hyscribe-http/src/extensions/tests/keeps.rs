// SPDX-License-Identifier: AGPL-3.0-or-later

//! What an extension keeps from visitors, reads early and prints for
//! another, against `reference/keeps/golden.sh`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::Query;
use axum::http::{Request, Uri, header};
use axum::response::Response;
use hyscribe_config::Database;
use hyscribe_phpser::{Value, json_decode};

use super::{approve_every, guest};
use crate::admin::tests::{SAVES, page_of};

const KEEPS: &str = include_str!("../../../../hyscribe-ext/guest/keeps/hyscribe.ext.toml");
const CONTENT: &str = include_str!("../../../../../reference/keeps/content.sql");

/// The extension in `plugins` as `id`, `manifest` its own, all it asks for
/// approved.
fn installed(plugins: &Path, id: &str, manifest: &str) {
    hyscribe_ext::Manifest::parse(manifest.as_bytes()).unwrap();
    let folder = plugins.join(id);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("hyscribe.ext.toml"), manifest).unwrap();
    std::fs::write(folder.join("extension.wasm"), guest::keeps()).unwrap();
    let all = hyscribe_ext::installed::list(plugins);
    let found = all.iter().find(|found| found.manifest.id == id).unwrap();
    approve_every(found);
}

/// The site over content.sql with the extension active, and the other that
/// prints on its action.
struct Kept {
    site: Arc<crate::Site>,
    config: Database,
    cookies: String,
    _dirs: [tempfile::TempDir; 2],
}

impl Kept {
    async fn new() -> Kept {
        Kept::with(KEEPS).await
    }

    async fn with(manifest: &str) -> Kept {
        let config = super::content_reads(CONTENT).await;
        let plugins = tempfile::tempdir().unwrap();
        installed(plugins.path(), "hyscribe-keeps", manifest);
        let other = KEEPS
            .replace("hyscribe-keeps", "hyscribe-keeps-other")
            .replace("[\"ext_hooks\"]", "[\"ext_hooks\", \"keeps_second\"]");
        installed(plugins.path(), "hyscribe-keeps-other", &other);
        let dir = tempfile::tempdir().unwrap();
        let (site, cookies) = crate::admin::tests::logged_in(&config.name, dir.path()).await;
        let site = Arc::try_unwrap(site).ok().unwrap();
        let writer = hyscribe_db::Writer::open(&config, hyscribe_config::Mode::Primary);
        let site = site
            .with_extensions(plugins.path(), plugins.path())
            .with_writer(writer.await.unwrap());
        let kept = Kept {
            site: Arc::new(site),
            config,
            cookies,
            _dirs: [plugins, dir],
        };
        kept.sql("INSERT INTO wp_options (option_name, option_value) VALUES ('keeps_second', '1'); UPDATE wp_options SET option_value = 'a:2:{i:0;s:33:\"hyscribe-keeps/hyscribe-keeps.php\";i:1;s:45:\"hyscribe-keeps-other/hyscribe-keeps-other.php\";}' WHERE option_name = 'active_plugins'")
            .await;
        kept
    }

    async fn sql(&self, sql: &str) {
        let ran = hyscribe_testkit::writes::run_sql(&self.config, sql.to_string());
        ran.await.unwrap();
        hyscribe_db::cache::flush(&self.config);
    }

    async fn state(&self, state: &str) {
        self.sql(&format!("DELETE FROM wp_options WHERE option_name = 'ext_hooks'; INSERT INTO wp_options (option_name, option_value) VALUES ('ext_hooks', '{state}')"))
            .await;
    }

    async fn get(&self, uri: &str) -> Response {
        self.asked(uri, "").await
    }

    /// The answer to the administrator's script.
    async fn administered(&self, uri: &str) -> Response {
        let page = page_of(self.asked("/hs-admin/post-new", &self.cookies).await).await;
        let (_, rest) = page.split_once("createNonceMiddleware( \"").unwrap();
        let nonce = rest.split_once('"').unwrap().0;
        self.sent(uri, &self.cookies, nonce).await
    }

    async fn asked(&self, uri: &str, cookies: &str) -> Response {
        self.sent(uri, cookies, "").await
    }

    async fn sent(&self, uri: &str, cookies: &str, nonce: &str) -> Response {
        let nonce = Some(nonce).filter(|nonce| !nonce.is_empty());
        let request = Request::builder()
            .uri(uri.replace("[]", "%5B%5D"))
            .header(header::HOST, "127.0.0.1:8081")
            .header(header::COOKIE, cookies);
        let request = match nonce {
            Some(nonce) => request.header("x-wp-nonce", nonce),
            None => request,
        };
        let request = request.body(Body::empty()).unwrap();
        let served = tower::ServiceExt::oneshot(crate::live(self.site.clone()), request);
        served.await.unwrap()
    }
}

/// The arguments a callback was told of, by name: PHP's without those the
/// host keeps to itself.
fn arguments(headers: &mut Vec<(String, String)>) -> Vec<(String, Value)> {
    let own = ["author_email", "has_published_posts"];
    let at = headers.iter().position(|(name, _)| name == "x-keep-args");
    let Some((_, told)) = at.map(|at| headers.remove(at)) else {
        return Vec::new();
    };
    let told = json_decode(told.as_bytes()).unwrap();
    let told = told.as_array().unwrap().iter();
    let mut told: Vec<(String, Value)> = told
        .map(|(name, value)| (name.to_php_string(), value.clone()))
        .map(|(name, value)| (String::from_utf8(name).unwrap(), value))
        .filter(|(name, _)| !own.contains(&name.as_str()))
        .collect();
    told.sort_by(|(a, _), (b, _)| a.cmp(b));
    told
}

/// The request `x-keep-asked` tells, taken out of `headers`, without the
/// parameters no callback is handed.
fn asked(headers: &mut Vec<(String, String)>) -> Vec<(String, Value)> {
    let own = ["capabilities", "author_email", "password"];
    let at = headers.iter().position(|(name, _)| name == "x-keep-asked");
    let Some((_, told)) = at.map(|at| headers.remove(at)) else {
        return Vec::new();
    };
    let told = json_decode(told.as_bytes()).unwrap();
    let part = |name: &str| (name.to_string(), told.get_str(name).unwrap().clone());
    let params = told.get_str("params").and_then(Value::as_array).unwrap();
    let params = params.iter().map(|(name, value)| {
        let name = String::from_utf8(name.to_php_string()).unwrap();
        (name, value.clone())
    });
    let mut params: Vec<_> = params
        .filter(|(name, _)| !own.contains(&name.as_str()))
        .collect();
    params.sort_by(|(a, _), (b, _)| a.cmp(b));
    params.extend(["method", "route"].map(part));
    params
}

/// The headers golden.sh keeps, as it writes them.
fn kept_headers(response: &Response) -> Vec<(String, String)> {
    let kept = |name: &str| {
        let own = ["location", "x-wp-total", "x-wp-totalpages", "link"];
        own.contains(&name) || name.starts_with("x-keep-")
    };
    let mut found: Vec<(String, String)> = Vec::new();
    for (name, value) in response.headers() {
        let value = value.to_str().unwrap();
        match found.iter_mut().find(|(known, _)| known == name.as_str()) {
            Some((_, all)) => *all = format!("{all}, {value}"),
            None if kept(name.as_str()) => found.push((name.to_string(), value.into())),
            None => {}
        }
    }
    found.sort();
    found
}

/// What golden.sh keeps of a page: its comments' IDs and the plugin's marks.
#[allow(clippy::string_slice)]
fn marks(page: &str) -> String {
    let mut found = String::new();
    for line in page.lines() {
        let mut rest = line;
        let starts = [
            "comment-",
            "<!-- keep",
            "--wp--custom--keep: ",
            "<link rel=\"alternate\" type=\"application/rss+xml\"",
        ];
        if line.starts_with("@font-face") && line.contains("Keep") {
            found += line;
            found.push('\n');
            continue;
        }
        while let Some((at, start)) = starts
            .iter()
            .filter_map(|start| rest.find(start).map(|at| (at, *start)))
            .min()
        {
            let from = &rest[at..];
            let end = match start {
                "comment-" => {
                    let digits = from[8..].bytes().take_while(u8::is_ascii_digit).count();
                    8 + digits
                }
                "<!-- keep" => from.rfind("-->").unwrap() + 3,
                "--wp--custom--keep: " => from.find(';').unwrap(),
                _ => from.find('>').unwrap() + 1,
            };
            if end > 8 {
                found += &from[..end];
                found.push('\n');
            }
            rest = &from[end..];
        }
    }
    found
}

/// PHP's `body` with HyScribe's names for the login screen and the admin.
fn named(body: String) -> String {
    let body = crate::tests::as_hyscribe(body);
    let names = [
        ("wp-login.php", "hs-login"),
        ("/wp-admin/c.php", "/hs-admin/c"),
        ("\\/wp-admin\\/c.php", "\\/hs-admin\\/c"),
    ];
    names
        .iter()
        .fold(body, |body, (php, ours)| body.replace(php, ours))
}

/// Each answer of the golden, in each state, over the database in use.
#[tokio::test(flavor = "multi_thread")]
async fn what_an_extension_keeps_is_kept_as_in_php() {
    let _saves = SAVES.lock().await;
    let kept = Kept::new().await;
    let mut wrong = Vec::new();
    let (mut seen, mut state) = (0, String::new());
    for row in include_str!("../../../tests/golden/keeps.tsv").lines() {
        let row: Vec<&str> = row.split('\t').collect();
        if state != row[0] {
            state = row[0].into();
            kept.state(if row[0] == "-" { "" } else { row[0] }).await;
        }
        let what = format!("{} {}", row[0], row[1]);
        let response = if state.starts_with("keep-args-admin") {
            kept.administered(row[1]).await
        } else {
            kept.get(row[1]).await
        };
        let status = response.status().as_u16().to_string();
        let mut headers = kept_headers(&response);
        let told = (arguments(&mut headers), asked(&mut headers));
        let mut page = page_of(response).await;
        if !row[1].contains("rest_route=") && !row[1].contains("feed=") {
            page = marks(&page);
        }
        let php = json_decode(row[3].as_bytes()).unwrap();
        let php = php.as_array().unwrap().iter();
        let mut php: Vec<(String, String)> = php
            .map(|(key, value)| [key.to_php_string(), value.to_php_string()])
            .map(|pair| pair.map(|text| String::from_utf8(text).unwrap()))
            .map(|[key, value]| (key, value))
            .collect();
        let given = (arguments(&mut php), asked(&mut php));
        if told != given {
            wrong.push(format!("{what}: given\n  {given:?}\n  {told:?}"));
        }
        if status != row[2] || headers != php {
            wrong.push(format!(
                "{what}: {} {php:?}\n  {status} {headers:?}",
                row[2]
            ));
        }
        let body = named(String::from_utf8(hyscribe_testkit::unhex(row[4])).unwrap());
        let redirect = status.starts_with('3');
        if page != body && !redirect {
            let differs = crate::tests::first_difference(&body, &page);
            wrong.push(format!("{what}: {differs}"));
        }
        seen += 1;
    }
    assert!(
        wrong.is_empty(),
        "{} of {seen}:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    assert!(seen > 250);
}

/// Every collection and single item an extension's hooks may keep.
const ASKED: [&str; 6] = ["posts", "pages", "media", "categories", "comments", "users"];
const ONE: [&str; 6] = [
    "posts/871",
    "pages/873",
    "media/874",
    "categories/870",
    "comments/871",
    "users/1",
];

fn route(path: &str) -> String {
    format!("/index.php?rest_route=/wp/v2/{path}")
}

/// A callback that asks for what the host does not serve or was not granted,
/// answers nothing or fails shows no item, single or listed; one that answers
/// what it was handed changes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_that_cannot_be_kept_to_shows_nothing() {
    let _saves = SAVES.lock().await;
    let kept = Kept::new().await;
    let mut open = Vec::new();
    kept.state("").await;
    for path in ASKED.iter().chain(&ONE) {
        let response = kept.get(&route(path)).await;
        assert_eq!(response.status(), 200, "{path}");
        open.push((kept_headers(&response), page_of(response).await));
    }
    kept.state("keep-same").await;
    for (path, open) in ASKED.iter().chain(&ONE).zip(&open) {
        let response = kept.get(&route(path)).await;
        assert_eq!(response.status(), 200, "{path}");
        assert_eq!((kept_headers(&response), page_of(response).await), *open);
    }
    let refused = |status: u16| matches!(status, 401 | 500 | 501);
    for state in [
        "keep-unserved",
        "keep-nothing",
        "keep-trap",
        "keep-timeout",
        "keep-fail",
        "keep-query-error",
        "keep-rest-error",
    ] {
        kept.state(state).await;
        for path in ASKED {
            let response = kept.get(&route(path)).await;
            let status = response.status().as_u16();
            if state != "keep-unserved" {
                assert_fatal(&response, state, path);
            }
            let page = page_of(response).await;
            if state != "keep-unserved" {
                assert!(page.contains("There has been a critical error"), "{page}");
                assert!(!page.contains("private reason"), "{page}");
            }
            assert!(refused(status), "{state} {path}: {status} {page}");
            assert!(!page.contains("Kept"), "{state} {path}: {page}");
        }
    }
    kept.state("keep-ungranted").await;
    for path in ["posts", "pages", "media"] {
        let response = kept.get(&route(path)).await;
        assert!(refused(response.status().as_u16()), "{path}");
    }
    kept.state("keep-trap-prepare").await;
    for path in ASKED.iter().chain(&ONE) {
        let response = kept.get(&route(path)).await;
        let status = response.status().as_u16();
        let page = page_of(response).await;
        assert!(!page.contains("Kept"), "{path}: {page}");
        assert!(refused(status) || page.starts_with('['), "{path}: {status}");
    }
}

fn assert_fatal(response: &Response, state: &str, path: &str) {
    assert_eq!(response.status(), 500, "{state} {path}");
    let headers = response.headers();
    let cache = headers["cache-control"].to_str().unwrap();
    assert!(cache.contains("no-store"), "{cache}");
    assert!(!headers.contains_key("x-wp-total"));
    assert!(!headers.contains_key("x-wp-totalpages"));
    for link in headers.get_all("link") {
        let link = link.to_str().unwrap();
        assert!(!link.contains("rel=\"next\"") && !link.contains("rel=\"prev\""));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_query_refuses_totals_and_embedded_lists() {
    let _saves = SAVES.lock().await;
    let kept = Kept::new().await;
    kept.state("keep-fail").await;
    for path in ASKED {
        let head = route(&format!("{path}&_method=HEAD&per_page=1"));
        assert_fatal(&kept.get(&head).await, "HEAD", path);
    }
    for path in [
        "posts&_envelope=1",
        "posts/871&_embed=replies",
        "posts/871&_embed=wp:term&_envelope=1",
    ] {
        let response = kept.get(&route(path)).await;
        assert_fatal(&response, "GET", path);
        let page = page_of(response).await;
        assert!(!page.contains("Kept"), "{path}: {page}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_site_editor_leaves_out_only_the_failed_preload() {
    let _saves = SAVES.lock().await;
    let kept = Kept::new().await;
    for state in ["", "keep-fail"] {
        kept.state(state).await;
        let response = kept.asked("/hs-admin/site-editor", &kept.cookies).await;
        assert_eq!(response.status(), 200);
        let page = page_of(response).await;
        let (_, rest) = page.split_once("createPreloadingMiddleware( ").unwrap();
        let (json, _) = rest.split_once(" ) );").unwrap();
        let memo = json_decode(json.as_bytes()).unwrap();
        let paths = memo.as_array().unwrap().iter();
        let mut paths = paths.map(|(key, _)| key.to_php_string());
        let navigation = paths.any(|path| path.starts_with(b"/wp/v2/navigation?"));
        assert_eq!(navigation, state.is_empty());
        assert!(memo.get_str("/wp/v2/settings").is_some());
        assert!(memo.get_path(&["OPTIONS", "/wp/v2/navigation"]).is_some());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_recount_keeps_the_filtered_offset() {
    let _saves = SAVES.lock().await;
    let kept = Kept::new().await;
    kept.state(r#"keep-args {"offset":100}"#).await;
    for path in ["posts", "posts&page=2"] {
        let response = kept.get(&route(path)).await;
        assert_eq!(response.status(), 200);
        assert_eq!(response.headers()["x-wp-total"], "0");
        assert_eq!(response.headers()["x-wp-totalpages"], "0");
        assert_eq!(page_of(response).await, "[]");
    }
    kept.state(r#"keep-args {"offset":"100x"}"#).await;
    let response = kept.get(&route("posts&page=2")).await;
    assert_eq!(response.status(), 400);
    let page = page_of(response).await;
    assert!(page.contains("rest_post_invalid_page_number"), "{page}");
}

/// An argument the host serves with a value it does not read as PHP would
/// refuses the collection, whichever it is.
#[tokio::test(flavor = "multi_thread")]
async fn an_argument_of_another_type_refuses_the_collection() {
    let _saves = SAVES.lock().await;
    let kept = Kept::new().await;
    let lists = |names: &[&str]| names.iter().map(|n| format!(r#""{n}":"x""#)).collect();
    let mut asked: Vec<(&str, Vec<String>)> = vec![
        (
            "posts",
            lists(&[
                "post__in",
                "post__not_in",
                "post_parent__in",
                "post_parent__not_in",
                "author__in",
                "author__not_in",
                "post_name__in",
                "tax_query",
                "posts_per_page",
            ]),
        ),
        (
            "categories",
            lists(&["include", "exclude", "parent", "order", "number", "offset"]),
        ),
        (
            "comments",
            lists(&[
                "comment__in",
                "comment__not_in",
                "post__in",
                "post__not_in",
                "author__in",
                "author__not_in",
                "parent__in",
                "parent__not_in",
                "parent",
                "order",
                "number",
                "offset",
            ]),
        ),
        (
            "users",
            lists(&["include", "exclude", "order", "number", "offset"]),
        ),
    ];
    let more = [
        r#""posts_per_page":101"#,
        r#""posts_per_page":-1"#,
        r#""orderby":"none""#,
        r#""meta_value":"x""#,
        r#""date_query":[{"column":"x","after":"2026"}]"#,
    ];
    asked[0].1.extend(more.map(String::from));
    let clause = r#"{"taxonomy":"category","field":"term_id","terms":[1]}"#;
    let nine = format!(r#""tax_query":[{}]"#, [clause; 9].join(","));
    asked[0].1.push(nine);
    let excluded = "posts&search=-words&orderby=relevance";
    asked.push((excluded, vec![r#""post__not_in":[1]"#.into()]));
    let more = ["type__not_in", "author_email", "search"];
    asked[2]
        .1
        .extend(more.map(|name| format!(r#""{name}":[1]"#)));
    asked.push(("comments&parent=5", vec![r#""parent":1"#.into()]));
    let mut served = Vec::new();
    for (path, all) in asked {
        for more in all {
            kept.state(&format!("keep-args {{{more}}}")).await;
            let status = kept.get(&route(path)).await.status().as_u16();
            if status != 401 {
                served.push(format!("{path} {more}: {status}"));
            }
        }
    }
    assert!(served.is_empty(), "{served:?}");
}

/// A plugin's address or search narrows the comments a visitor is listed,
/// and one it takes back does not.
#[tokio::test(flavor = "multi_thread")]
async fn an_address_or_a_search_narrows_the_comments() {
    let _saves = SAVES.lock().await;
    let kept = Kept::new().await;
    let listed = async |state: &str, more: &str| {
        kept.state(state).await;
        let response = kept
            .get(&route(&format!("comments&_fields=id{more}")))
            .await;
        assert_eq!(response.status(), 200, "{state}");
        page_of(response).await
    };
    let all = listed("", "").await;
    assert!(all.contains(r#"{"id":1}"#), "{all}");
    let one = r#"[{"id":1}]"#;
    for (asked, expected) in [
        (r#""author_email":"wapuu@wordpress.example""#, one),
        (r#""author_email":"nobody@wordpress.example""#, "[]"),
        (r#""search":"Gravatar""#, one),
        (r#""search":"not in any comment""#, "[]"),
    ] {
        let state = format!("keep-args {{{asked}}}");
        assert_eq!(listed(&state, "").await, expected, "{asked}");
    }
    let back = r#"keep-args {"search":""}"#;
    assert_eq!(listed(back, "&search=not+in+any+comment").await, all);
}

/// What the query found beneath a redirect is asked for only where one is
/// sent and an extension hears it.
#[tokio::test(flavor = "multi_thread")]
async fn a_redirect_s_page_is_found_for_who_hears_it() {
    let _saves = SAVES.lock().await;
    let kept = Kept::new().await;
    let seen = async |uri: &str| {
        let now = kept.site.reloaded().await.unwrap();
        let running = crate::extensions::request(&now, "/");
        let site = Arc::new(crate::Site { running, ..now });
        let uri: Uri = uri.parse().unwrap();
        let query = Query::<HashMap<String, String>>::try_from_uri(&uri);
        let query = query.unwrap().0;
        let found = crate::redirect_seen(&site, (&uri, &uri), &query, None).await;
        let (outcome, seen) = found.unwrap();
        let moved = matches!(outcome, crate::Outcome::Redirect(_));
        (moved, seen.map(|(feed, request)| (feed, request.not_found)))
    };
    kept.state("keep-redirect").await;
    for (uri, expected) in [
        ("/?p=871", (false, None)),
        ("/index.php?p=871", (true, Some((false, false)))),
        ("/?page_id=871", (true, Some((false, true)))),
        ("/?page_id=871&feed=", (true, Some((false, true)))),
    ] {
        assert_eq!(seen(uri).await, expected, "{uri}");
    }
    kept.state("").await;
    assert_eq!(seen("/?page_id=871").await, (true, None));
}

/// An item's class on the toolbar of the site and of hs-admin.
#[tokio::test(flavor = "multi_thread")]
async fn a_toolbar_item_has_its_class() {
    let _saves = SAVES.lock().await;
    let kept = Kept::new().await;
    kept.state("keep-bar").await;
    let item = r#"<li role='group' id='wp-admin-bar-keep-item' class="keep-open"><a class='ab-item' role="menuitem" href='/k/'>Closed</a></li>"#;
    for uri in ["/", "/hs-admin/"] {
        let page = page_of(kept.asked(uri, &kept.cookies).await).await;
        assert!(page.contains(item), "{uri}: {page}");
    }
    assert!(!page_of(kept.get("/").await).await.contains("keep-item"));
}

/// A comment condition the host does not serve shows no comment at all.
#[tokio::test(flavor = "multi_thread")]
async fn an_unserved_comment_condition_lists_no_comment() {
    let _saves = SAVES.lock().await;
    let kept = Kept::new().await;
    for state in ["email", "regexp", "list", "trap"] {
        kept.state(&format!("keep-comments-{state}")).await;
        for uri in ["/?feed=comments-rss2", "/?p=871"] {
            let page = page_of(kept.get(uri).await).await;
            assert!(!page.contains("comment-87"), "{state} {uri}: {page}");
        }
    }
}

/// A list of comments an extension renders itself leaves out what its own
/// filter does, though it is running.
#[tokio::test(flavor = "multi_thread")]
async fn a_list_an_extension_renders_keeps_what_it_keeps() {
    let _saves = SAVES.lock().await;
    let kept = Kept::new().await;
    kept.state("keep-comments-nested").await;
    let page = page_of(kept.get("/").await).await;
    assert!(page.contains("#comment-872"), "{page}");
    for review in ["#comment-874", "#comment-875"] {
        assert!(!page.contains(review), "{review}: {page}");
    }
}

/// `comment_feed_where` and `comments_clauses` are told the post a feed or a
/// list is of.
#[tokio::test(flavor = "multi_thread")]
async fn a_list_of_comments_names_its_post() {
    let _saves = SAVES.lock().await;
    let kept = Kept::new().await;
    for (state, own) in [("", true), ("keep-comments-one", false)] {
        kept.state(state).await;
        for (uri, listed) in [
            ("/?feed=comments-rss2", true),
            ("/?feed=rss2&p=871", own),
            ("/?page_id=873", true),
            ("/?p=871", own),
        ] {
            let feed = page_of(kept.get(uri).await).await;
            assert_eq!(
                feed.contains("#comment-87"),
                listed,
                "{state} {uri}: {feed}"
            );
        }
    }
}

/// `max-age` on a page that asked who visits is the visitor's browser's
/// alone; a person's page, and what would share it, is not kept.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_that_asks_who_visits_keeps_its_own_age_for_a_visitor() {
    let _saves = SAVES.lock().await;
    let kept = Kept::new().await;
    let sent = |response: &Response, name| {
        let value = response.headers().get(name);
        value.map(|value| value.to_str().unwrap().to_string())
    };
    let never = "no-cache, must-revalidate, max-age=0, no-store, private";
    for (state, cookies, control) in [
        ("keep-cache", "", "private, max-age=300"),
        ("keep-cache", &*kept.cookies, never),
        ("keep-cache-anyone", "", "max-age=300"),
        ("keep-cache-shared", "", never),
        ("keep-cache-none", "", "no-store"),
    ] {
        kept.state(state).await;
        for _ in 0..2 {
            let response = kept.asked("/?p=871", cookies).await;
            assert_eq!(response.status(), 200);
            let what = format!("{state} {}", !cookies.is_empty());
            assert_eq!(
                sent(&response, "cache-control").as_deref(),
                Some(control),
                "{what}"
            );
            let expires = sent(&response, "expires");
            let past = "Wed, 11 Jan 1984 05:00:00 GMT".to_string();
            assert_eq!(expires, (control == never).then_some(past), "{what}");
        }
    }
}

/// What a callback on `render_block_core/group` costs a page of 200 groups of
/// which one matters to it: run with `cargo test --release -p hyscribe-http
/// --lib -- --ignored --nocapture a_render_callback`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement, run by hand in release"]
async fn a_render_callback_on_every_group_of_a_page() {
    let _saves = SAVES.lock().await;
    let kept = Kept::new().await;
    let group = |inner: &str, mark: bool| {
        let mark = if mark { r#","keepMark":true"# } else { "" };
        format!(
            "<!-- wp:group {{\"layout\":{{\"type\":\"constrained\"}}{mark}}} --><div class=\"wp-block-group\">{inner}</div><!-- /wp:group -->"
        )
    };
    let text = "Some words of a paragraph of a page. ".repeat(6);
    let paragraph = format!("<!-- wp:paragraph --><p>{text}</p><!-- /wp:paragraph -->");
    let flat: String = (0..200).map(|n| group(&paragraph, n == 100)).collect();
    let nested: String = (0..20)
        .map(|n| {
            (0..10).fold(paragraph.clone(), |inner, at| {
                group(&inner, (n, at) == (9, 0))
            })
        })
        .collect();
    for (shape, content) in [("flat", flat), ("20 trees 10 deep", nested)] {
        kept.sql(&format!(
            "UPDATE wp_posts SET post_content = '{content}' WHERE ID = 871"
        ))
        .await;
        for state in ["", "keep-group"] {
            kept.state(state).await;
            let page = page_of(kept.get("/?p=871").await).await;
            assert_eq!(page.contains("keep:mark"), !state.is_empty());
            let mut took: Vec<f64> = Vec::new();
            for _ in 0..60 {
                let started = std::time::Instant::now();
                let page = page_of(kept.get("/?p=871").await).await;
                took.push(started.elapsed().as_secs_f64() * 1e3);
                assert!(page.contains("wp-block-group"));
            }
            took.sort_by(f64::total_cmp);
            let bytes = content.len();
            println!(
                "{shape} ({bytes} bytes), state {state:?}: median {:.2} ms, best {:.2} ms",
                took[30], took[0]
            );
        }
    }
}
