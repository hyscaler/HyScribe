// SPDX-License-Identifier: AGPL-3.0-or-later

//! The password form of a protected post and what a visitor then sees, over
//! `reference/postpass/content.sql` (`reference/postpass/golden.sh`): the
//! submit's answers, the pages, feeds and REST answers with no, a wrong and
//! the right cookie, and the caches, which never hold or tell of a page
//! shown to a visitor with the cookie.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{HeaderMap, StatusCode, header};
use tower::ServiceExt;

use super::as_wordpress;
use super::private_views::{execute, site};
use crate::admin::tests::{SAVES, sha256};
use crate::login::Names;
use crate::{Site, router};

const PASSWORD: &[u8] = b"pw";

/// `wordpress_saves` as the golden script leaves the oracle's database: the
/// default install and the protected post and page with their comments.
async fn database() -> hyscribe_config::Database {
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..super::fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    execute(
        &db,
        include_str!("../../../../reference/postpass/content.sql"),
    )
    .await;
    db
}

struct Answer {
    status: StatusCode,
    headers: HeaderMap,
    body: Vec<u8>,
}

impl Answer {
    fn header(&self, name: header::HeaderName) -> &str {
        self.headers.get(name).map_or("", |v| v.to_str().unwrap())
    }

    fn cookies(&self) -> Vec<&str> {
        let all = self.headers.get_all(header::SET_COOKIE).iter();
        all.map(|c| c.to_str().unwrap())
            .filter(|c| c.starts_with("wp-postpass_"))
            .collect()
    }
}

/// A request as a browser sends it: `kind` is `form`, `json` or `none`.
struct Asked<'a> {
    method: &'a str,
    target: &'a str,
    referer: &'a str,
    kind: &'a str,
    body: &'a [u8],
    cookie: &'a str,
}

impl Default for Asked<'_> {
    fn default() -> Self {
        Asked {
            method: "GET",
            target: "/",
            referer: "-",
            kind: "none",
            body: b"",
            cookie: "",
        }
    }
}

async fn send(app: axum::Router, asked: &Asked<'_>) -> Answer {
    let mut request = axum::http::Request::builder()
        .method(asked.method)
        .uri(asked.target);
    if asked.referer != "-" {
        request = request.header(header::REFERER, asked.referer);
    }
    request = match asked.kind {
        "form" => request.header(header::CONTENT_TYPE, "application/x-www-form-urlencoded"),
        "json" => request.header(header::CONTENT_TYPE, "application/json"),
        _ => request,
    };
    if !asked.cookie.is_empty() {
        request = request.header(header::COOKIE, asked.cookie);
    }
    let body = Body::from(asked.body.to_vec());
    let response = app.oneshot(request.body(body).unwrap()).await.unwrap();
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status,
        headers: parts.headers,
        body: axum::body::to_bytes(body, usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    }
}

/// The cookie header of a visitor who typed `password`, or none.
fn cookie_of(site: &Site, value: &str) -> String {
    format!("wp-postpass_{}={value}", Names::new(site).hash)
}

/// The value of a cookie PHP's `setcookie()` would send for `password`.
fn hashed(password: &[u8]) -> String {
    let hash = hyscribe_auth::postpass::hash_post_password(password);
    String::from_utf8(hyscribe_phpser::rawurlencode(&hash)).unwrap()
}

/// The password a submit's body carries, the last one of a repeated key.
fn posted_password(kind: &str, body: &[u8]) -> Option<Vec<u8>> {
    if kind == "json" {
        return Some(PASSWORD.to_vec());
    }
    let mut found = None;
    for pair in body.split(|b| *b == b'&') {
        let (name, value) =
            pair.split_at(pair.iter().position(|b| *b == b'=').unwrap_or(pair.len()));
        if name == b"post_password" {
            found = Some(hyscribe_phpser::urldecode(
                value.get(1..).unwrap_or_default(),
            ));
        }
    }
    found
}

/// A cookie of the answer as the golden records it: the hash checked
/// against `password` and masked, the date masked, and the attributes PHP
/// does not send left out.
fn masked(cookie: &str, password: Option<&[u8]>) -> String {
    let cookie = cookie
        .strip_suffix("; HttpOnly; SameSite=Lax")
        .expect("a postpass cookie is HttpOnly and SameSite=Lax");
    let (name, rest) = cookie.split_once('=').unwrap();
    let (value, attributes) = rest.split_once(';').unwrap();
    let raw = hyscribe_phpser::urldecode(value.as_bytes());
    let password = password.expect("a cookie is set for a posted password");
    let mark = if raw == b"*" {
        assert!(password.len() > 4096);
        "%star%"
    } else {
        assert!(
            hyscribe_auth::postpass::cookie_matches(password, &raw),
            "{cookie}"
        );
        "%hash%"
    };
    let masked: Vec<String> = attributes
        .split(';')
        .map(|part| match part.trim_start().starts_with("expires=") {
            true => " expires=%expires%".to_string(),
            false => part.to_string(),
        })
        .collect();
    format!("{name}={mark};{}", masked.join(";"))
}

/// Every submit of `reference/postpass/submit.list` is answered as PHP
/// answers it: the status, redirect, cookie, cache headers and body.
#[tokio::test(flavor = "multi_thread")]
async fn submits_match_php() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(&db, dir.path(), "").await;
    let golden = include_str!("../../tests/golden/postpass-submit.tsv");
    let list = include_str!("../../../../reference/postpass/submit.list");
    let cases = list.lines().filter(|line| !line.starts_with('#'));
    let mut failures = Vec::new();
    let mut count = 0;
    for (case, row) in cases.zip(golden.lines()) {
        count += 1;
        let [name, method, target, referer, kind, body] = case.split('\t').collect::<Vec<_>>()[..]
        else {
            panic!("{case}");
        };
        let want: Vec<&str> = row.split('\t').collect();
        assert_eq!(want[0], name);
        let to_ours = |text: &str| text.replace("/wp-login.php", "/hs-login");
        let asked = Asked {
            method,
            target: &to_ours(target),
            referer: &to_ours(referer),
            kind,
            body: body.as_bytes(),
            cookie: "",
        };
        let got = send(router(Arc::clone(&site)), &asked).await;
        let password = posted_password(kind, body.as_bytes());
        let cookies: Vec<String> = got
            .cookies()
            .iter()
            .map(|c| masked(c, password.as_deref()))
            .collect();
        let location = got
            .header(header::LOCATION)
            .replace("/hs-login", "/wp-login.php")
            .replace("/hs-admin/", "/wp-admin/");
        let ours = [
            got.status.as_str().to_string(),
            location,
            cookies.join("|"),
            got.header(header::CACHE_CONTROL).to_string(),
            hex(&got.body),
        ];
        if ours
            .iter()
            .map(String::as_str)
            .ne(want[1..].iter().copied())
        {
            let text =
                |hex: &str| String::from_utf8_lossy(&hyscribe_testkit::unhex(hex)).into_owned();
            let differ = super::first_difference(&text(want[5]), &text(&ours[4]));
            failures.push(format!(
                "{name}: {:?} {:?} {differ}",
                &ours[..4],
                &want[1..5]
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(count, golden.lines().count());
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// An embed's markup carries random IDs and secrets: the golden keeps its
/// post classes and excerpt.
fn kept(path: &str, body: String) -> String {
    if !path.contains("embed=true") {
        return body;
    }
    let lines = body.lines();
    let kept = lines.filter(|l| {
        l.contains("class=\"wp-embed post-") || l.contains("class=\"wp-embed-excerpt\"")
    });
    kept.map(|line| format!("{line}\n")).collect()
}

/// Every view of `reference/postpass/views.list` answers as PHP does with
/// no cookie, a wrong one, the password itself and the right one.
#[tokio::test(flavor = "multi_thread")]
async fn views_match_php() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(&db, dir.path(), "").await;
    let golden = include_str!("../../tests/golden/postpass-views.tsv");
    let raw = std::fs::read_to_string("../../target/pages/postpass.tsv")
        .or_else(|_| std::fs::read_to_string("../../.gate/postpass.tsv"))
        .unwrap_or_default();
    let states = [
        ("none", String::new()),
        ("wrong", cookie_of(&site, &hashed(b"other"))),
        ("plain", cookie_of(&site, "pw")),
        ("right", cookie_of(&site, &hashed(PASSWORD))),
    ];
    let mut failures = Vec::new();
    for (at, line) in golden.lines().enumerate() {
        let f: Vec<&str> = line.split('\t').collect();
        let [
            path,
            referer,
            state,
            status,
            location,
            kind,
            control,
            digest,
        ] = f[..]
        else {
            panic!("{line}");
        };
        let cookie = &states.iter().find(|(name, _)| *name == state).unwrap().1;
        let asked = Asked {
            target: path,
            referer,
            cookie,
            form: None,
            ..Asked::default()
        };
        let got = send(router(Arc::clone(&site)), &asked).await;
        let body = kept(
            path,
            as_wordpress(String::from_utf8(got.body.clone()).unwrap()),
        );
        let ours = [
            got.status.as_str(),
            &got.header(header::LOCATION)
                .replace("/hs-login", "/wp-login.php"),
            got.header(header::CONTENT_TYPE),
            got.header(header::CACHE_CONTROL),
            &sha256(&body),
        ]
        .map(String::from);
        // A redirect's content type and cache headers are the canonical
        // redirect's, which the cookie does not change.
        let redirect = status.starts_with('3');
        let theirs = [
            status,
            location,
            if redirect { ours[2].as_str() } else { kind },
            control,
            digest,
        ];
        if ours.iter().map(String::as_str).ne(theirs) {
            let php = raw.lines().nth(at).and_then(|l| l.split('\t').nth(3));
            let php =
                php.map(|h| String::from_utf8_lossy(&hyscribe_testkit::unhex(h)).into_owned());
            let differ = php.map(|php| super::first_difference(&kept(path, php), &body));
            failures.push(format!("{path} {state}: {ours:?} {differ:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), 4 * 26);
}

/// The site's routes behind a page cache and `CDN_CACHE_TTL`, as the
/// service builds them.
fn cached_routes(
    site: &Arc<Site>,
    dir: &std::path::Path,
) -> (axum::Router, Arc<crate::page_cache::PageCache>) {
    let cache =
        Arc::new(crate::page_cache::PageCache::open(dir, &site.home, 600, 1 << 24).unwrap());
    let routes = axum::Router::new()
        .fallback(crate::page)
        .with_state(Arc::clone(site));
    let routes = crate::cached(routes, (Some(Arc::clone(&cache)), Some(300)));
    let app = crate::layered(
        routes,
        1 << 20,
        Duration::from_secs(30),
        crate::files::Statics::new(Arc::clone(site), crate::files::FOLDER_TTL),
    );
    (app, cache)
}

/// A page shown to a visitor with the password cookie, right or wrong, is
/// never stored in the page cache or told to a shared cache, and so never
/// reaches another visitor; the visitor without it is shown the form.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_shown_to_the_cookie_is_never_cached_or_shared() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(&db, dir.path(), "").await;
    let cache_dir = tempfile::tempdir().unwrap();
    let (app, cache) = cached_routes(&site, cache_dir.path());
    let right = cookie_of(&site, &hashed(PASSWORD));
    let wrong = cookie_of(&site, &hashed(b"other"));
    let targets = [
        "/?p=1",
        "/?page_id=2",
        "/",
        "/?feed=rss2",
        "/?feed=atom",
        "/?s=Welcome",
        "/?p=1&embed=true",
    ];
    let content = "Welcome to WordPress. This is your first post.";
    for target in targets {
        for (cookie, shown) in [(&right, true), (&wrong, false), (&right, true)] {
            let asked = Asked {
                target,
                cookie,
                form: None,
                ..Asked::default()
            };
            let got = send(app.clone(), &asked).await;
            assert_eq!(got.status, StatusCode::OK, "{target}");
            let control = got.header(header::CACHE_CONTROL);
            assert!(
                !control.contains("public") && !control.contains("s-maxage"),
                "{target}: {control}"
            );
            assert!(got.headers.get("cdn-cache-control").is_none(), "{target}");
            let body = String::from_utf8_lossy(&got.body);
            let has = body.contains(content);
            assert_eq!(
                has && target == "/?p=1",
                shown && target == "/?p=1",
                "{target} {cookie}"
            );
        }
        assert_eq!(cache.held().0, 0, "{target} was stored");
    }
    // Nobody is then served what the cookie unlocked.
    for target in targets {
        let got = send(
            app.clone(),
            &Asked {
                target,
                form: None,
                ..Asked::default()
            },
        )
        .await;
        let body = String::from_utf8_lossy(&got.body);
        let wanted = target == "/" || target.starts_with("/?feed") || target.starts_with("/?s=");
        assert!(wanted || !body.contains(content), "{target}");
        if target == "/?p=1" || target == "/?page_id=2" {
            assert!(body.contains("post-password-form"), "{target}");
        }
    }
}

/// A render checks a cookie against at most 32 different passwords, the
/// newest posts' first; a post past them stays hidden whatever the cookie.
#[tokio::test(flavor = "multi_thread")]
async fn a_render_checks_a_cookie_against_few_passwords() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    execute(
        &db,
        "INSERT INTO wp_posts (post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status, comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count)
         WITH RECURSIVE n (n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM n WHERE n < 40)
         SELECT 1, '2026-12-01 12:00:00' - INTERVAL n MINUTE, '2026-12-01 12:00:00' - INTERVAL n MINUTE, CONCAT('<!-- wp:paragraph --><p>Marker', n, 'End</p><!-- /wp:paragraph -->'), CONCAT('Many ', n), '', 'publish', 'closed', 'closed', CONCAT('p', n), CONCAT('many-', n), '', '', '2026-12-01 12:00:00', '2026-12-01 12:00:00', '', 0, CONCAT('http://127.0.0.1:8081/?p=', 500 + n), 0, 'post', '', 0 FROM n",
    )
    .await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(&db, dir.path(), "posts_per_page=60").await;
    let shown = |password: &'static str| {
        let site = Arc::clone(&site);
        async move {
            let cookie = cookie_of(&site, &hashed(password.as_bytes()));
            let asked = Asked {
                cookie: &cookie,
                form: None,
                ..Asked::default()
            };
            let got = send(router(site), &asked).await;
            String::from_utf8(got.body).unwrap()
        }
    };
    let first = shown("p1").await;
    assert!(first.contains("Marker1End") && !first.contains("Marker2End"));
    let inside = shown("p30").await;
    assert!(inside.contains("Marker30End") && !inside.contains("Marker29End"));
    let beyond = shown("p38").await;
    assert!(
        !beyond.contains("Marker38End"),
        "past the cap it stays hidden"
    );
}
