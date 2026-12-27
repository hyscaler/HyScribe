// SPDX-License-Identifier: AGPL-3.0-or-later

//! Where the front end, the REST API and hs-admin ask whether a post takes
//! comments and how many it has, against `reference/discussion/golden.sh`.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use hyscribe_config::{Mode, PageCache};
use hyscribe_db::Writer;
use tower::ServiceExt;

use super::private_views::{execute, logged_in, site};
use crate::Site;
use crate::admin::tests::{SAVES, nonce_of};

/// The scratch database over the golden's content, the extension active in
/// `state` and `options` (`name=value`, or `-`) stored.
pub(super) async fn stored(state: &str, options: &str) -> hyscribe_config::Database {
    let content = include_str!("../../../../reference/discussion/content.sql");
    stored_with(content, state, options).await
}

/// [`stored`] over another golden's `content`.
pub(super) async fn stored_with(
    content: &str,
    state: &str,
    options: &str,
) -> hyscribe_config::Database {
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..super::fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    execute(&db, content).await;
    let mut sql = format!(
        "UPDATE wp_options SET option_value = 'a:1:{{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}}' \
         WHERE option_name = 'active_plugins'; \
         INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', '{state}', 'auto');"
    );
    if let Some((name, value)) = options.split_once('=') {
        sql.push_str(&format!(
            "UPDATE wp_options SET option_value = '{value}' WHERE option_name = '{name}';"
        ));
    }
    execute(&db, &sql).await;
    db
}

/// The site over `db` with the test extension installed in `dir`.
pub(super) async fn extended(db: &hyscribe_config::Database, dir: &std::path::Path) -> Site {
    let plugins = dir.join("plugins");
    if !plugins.exists() {
        crate::extensions::tests::install(&plugins);
    }
    let writer = Writer::open(db, Mode::Primary).await.unwrap();
    Arc::into_inner(site(db, dir, "").await)
        .unwrap()
        .with_writer(writer)
        .with_extensions(&plugins, &plugins)
}

/// The status and body of `asked` over `site`.
pub(super) async fn answered(site: &Arc<Site>, asked: Request<Body>) -> (StatusCode, String) {
    let reply = crate::live(Arc::clone(site)).oneshot(asked).await.unwrap();
    let status = reply.status();
    let body = axum::body::to_bytes(reply.into_body(), usize::MAX).await;
    (status, String::from_utf8(body.unwrap().to_vec()).unwrap())
}

pub(super) async fn page(site: &Arc<Site>, path: &str, cookie: &str) -> (StatusCode, String) {
    page_accepting(site, path, cookie, "*/*").await
}

/// [`page`] asked for with `accept` as its `Accept`.
pub(super) async fn page_accepting(
    site: &Arc<Site>,
    path: &str,
    cookie: &str,
    accept: &str,
) -> (StatusCode, String) {
    let asked = Request::get(path)
        .header(header::COOKIE, cookie)
        .header(header::ACCEPT, accept);
    answered(site, asked.body(Body::empty()).unwrap()).await
}

/// A visitor's comment on `post`, sent with the form.
pub(super) async fn commented(site: &Arc<Site>, post: &str) -> (StatusCode, String) {
    let form =
        format!("comment_post_ID={post}&author=Ann&email=ann%40example.test&url=&comment=Hello.");
    let asked = Request::post("/wp-comments-post.php")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    answered(site, asked.body(Body::from(form)).unwrap()).await
}

/// The administrator's comment on `post`, through the REST API.
async fn commented_by_rest(site: &Arc<Site>, post: &str) -> (StatusCode, String) {
    let cookie = logged_in(site, "admin").await;
    let nonce = nonce_of(site, &cookie, 1, "wp_rest").await;
    let asked = Request::post("/?rest_route=/wp/v2/comments")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(header::COOKIE, cookie)
        .header("x-wp-nonce", nonce);
    let form = format!("post={post}&content=Hello.");
    answered(site, asked.body(Body::from(form)).unwrap()).await
}

/// The parts of `text` from `start` whose first tag holds one of `naming`,
/// to `end`, which is kept where `through`.
pub(super) fn cuts(
    text: &str,
    start: &str,
    naming: &[&str],
    (end, through): (&str, bool),
) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(start) {
        let from = rest.get(at..).unwrap();
        let tag = from.split_inclusive('>').next().unwrap_or_default();
        let named = naming.iter().any(|name| tag.contains(name));
        let stop = from.find(end).filter(|_| named);
        let length = stop.map(|stop| stop + if through { end.len() } else { 0 });
        found.extend(
            length
                .and_then(|length| from.get(..length))
                .map(String::from),
        );
        rest = from.get(length.unwrap_or(start.len())..).unwrap();
    }
    found
}

/// What `reference/discussion/parts.py` keeps of `text`.
fn parts(text: &str) -> String {
    let text = &text.replace("/hs-admin/edit-comments?", "/wp-admin/edit-comments.php?");
    let comments = ["wp-block-comments", "wp-block-post-comments"];
    let feed = ["Comments Feed\""];
    [
        cuts(text, "<link rel=\"alternate\"", &feed, (">", true)),
        cuts(text, "<div", &comments, ("</main>", false)),
        cuts(text, "<comments>", &[""], ("</comments>", true)),
        cuts(text, "<wfw:commentRss>", &[""], ("</wfw:commentRss>", true)),
        cuts(text, "<slash:comments>", &[""], ("</slash:comments>", true)),
        cuts(text, "<link rel=\"replies\"", &[""], (">", true)),
        cuts(text, "<thr:total>", &[""], ("</thr:total>", true)),
        cuts(
            text,
            "<link rel=\"alternate\" type=\"text/html\"",
            &[""],
            (">", true),
        ),
        cuts(
            text,
            "<div class=\"wp-embed-comments\">",
            &[""],
            ("</div>", true),
        ),
        cuts(
            text,
            "<div class=\"post-com-count-wrapper\">",
            &[""],
            ("</div>", true),
        ),
        cuts(
            text,
            "<div class=\"wp-die-message\">",
            &[""],
            ("</div>", true),
        ),
    ]
    .concat()
    .join("\n")
}

/// A block theme's comments and form, the links to comments of the head, the
/// feeds and the embed, a posted comment, the REST API's and the posts list
/// answer what PHP answers with the plugin's callbacks on `comments_open`,
/// `pings_open` and `get_comments_number`.
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_opens_and_closes_posts_as_php_s_plugin_does() {
    let _saves = SAVES.lock().await;
    let golden = include_str!("../../tests/golden/extension-discussion.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let [state, options, way, asked, status, kept] = line.split('\t').collect::<Vec<_>>()[..]
        else {
            panic!("{line}");
        };
        let db = stored(state, options).await;
        let dir = tempfile::tempdir().unwrap();
        let site = Arc::new(extended(&db, dir.path()).await);
        let (code, body) = match way {
            "page" => page(&site, asked, "").await,
            "admin" => {
                let cookie = logged_in(&site, "admin").await;
                page(&site, "/hs-admin/edit", &cookie).await
            }
            "form" => commented(&site, asked).await,
            _ => commented_by_rest(&site, asked).await,
        };
        let ours = match (way, code) {
            ("rest", StatusCode::CREATED) => String::new(),
            ("rest", _) => body,
            _ => parts(&body),
        };
        let php = String::from_utf8(hyscribe_testkit::unhex(kept)).unwrap();
        if code.as_str() != status || ours != php {
            failures.push(format!(
                "{state} {options} {way} {asked}: {code}\n  php:  {php}\n  ours: {ours}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), 42);
}

/// A callback that does not run to its end closes every post.
#[tokio::test(flavor = "multi_thread")]
async fn a_callback_that_did_not_run_to_its_end_closes_the_post() {
    let _saves = SAVES.lock().await;
    let db = stored("open-traps", "-").await;
    let dir = tempfile::tempdir().unwrap();
    let site = async || Arc::new(extended(&db, dir.path()).await);
    let (_, shown) = page(&site().await, "/?p=1", "").await;
    assert!(!shown.contains("id=\"commentform\""));
    assert_eq!(commented(&site().await, "1").await.0, StatusCode::FORBIDDEN);
    let (status, _) = commented_by_rest(&site().await, "1").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

/// A callback that ends with an error leaves the site's own setting: post 1
/// takes a comment, page 2 takes none.
#[tokio::test(flavor = "multi_thread")]
async fn a_failing_callback_leaves_the_site_s_setting() {
    let _saves = SAVES.lock().await;
    let db = stored("open-fails", "-").await;
    let dir = tempfile::tempdir().unwrap();
    let site = Arc::new(extended(&db, dir.path()).await);
    let (_, shown) = page(&site, "/?p=1", "").await;
    assert!(shown.contains("id=\"commentform\""));
    assert_eq!(commented(&site, "1").await.0, StatusCode::FOUND);
    assert_eq!(commented(&site, "2").await.0, StatusCode::FORBIDDEN);
}

/// A kept page is not served once the setting the callbacks read changed.
#[tokio::test(flavor = "multi_thread")]
async fn a_kept_page_goes_with_the_extension_s_setting() {
    let _saves = SAVES.lock().await;
    let db = stored("-", "-").await;
    let dir = tempfile::tempdir().unwrap();
    let on = PageCache {
        on: true,
        ttl: 600,
        max_size: 1 << 30,
        cdn_ttl: None,
    };
    let site = extended(&db, dir.path()).await;
    let site = site.with_page_cache_in(&dir.path().join("cache"), on);
    let site = Arc::new(site.unwrap());
    let form = async || {
        let (_, shown) = page(&site, "/?p=1", "").await;
        shown.contains("id=\"commentform\"")
    };
    assert!(form().await && form().await);
    let mut write = site.writer.as_ref().unwrap().begin().await.unwrap();
    let closed = hyscribe_phpser::Value::String(b"open-closed".to_vec());
    hyscribe_write::options::update_option(&mut write, "ext_hooks", &closed, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    assert!(!form().await);
}
