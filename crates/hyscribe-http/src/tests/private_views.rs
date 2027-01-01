// SPDX-License-Identifier: AGPL-3.0-or-later

//! The front end for a visitor and each role logged in, over the posts of
//! `reference/private-views/content.sql` in every status
//! (`reference/private-views/golden.sh`), the cookies that must leave a
//! request a visitor's, and what a `pagename` finds.

use std::sync::Arc;

use axum::http::{HeaderMap, StatusCode, header};
use tokio::runtime::Handle;

use super::{NoFallback, PINNED_NOW, Reply, answer_with, as_wordpress, fixture_config};
use crate::admin::tests::{SAVES, salted, sha256};
use crate::login::LoginReads;
use crate::{Site, router};

/// Each role's cookies.
type Logins = Vec<(String, String)>;

/// The login names of the golden's roles.
const ROLES: [(&str, &str); 5] = [
    ("administrator", "admin"),
    ("editor", "editor"),
    ("author", "author"),
    ("contributor", "contributor"),
    ("subscriber", "subscriber"),
];

/// `wordpress_saves` as the golden script leaves the oracle's database:
/// the default install, `reference/rest/users.sql` and the golden's posts.
pub(crate) async fn database() -> hyscribe_config::Database {
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    for sql in [
        include_str!("../../../../reference/rest/users.sql"),
        include_str!("../../../../reference/private-views/content.sql"),
    ] {
        execute(&db, sql).await;
    }
    db
}

pub(crate) async fn execute(db: &hyscribe_config::Database, sql: &str) {
    let ran = hyscribe_testkit::writes::run_sql(db, sql.to_string());
    ran.await.unwrap();
}

/// The site over `db` with the oracle's address, salts and sessions in
/// `dir`, with the options of the query string `options`, as
/// `reference/pages/options.php` filters them.
pub(crate) async fn site(
    db: &hyscribe_config::Database,
    dir: &std::path::Path,
    options: &str,
) -> Arc<Site> {
    let conn = hyscribe_db::Db::connect(db).await.unwrap();
    let oracle = Some("http://127.0.0.1:8081".to_string());
    let mut site = Site::load(conn, oracle.clone(), oracle).await.unwrap();
    for (name, value) in options.split('&').filter_map(|pair| pair.split_once('=')) {
        let value = hyscribe_phpser::urldecode(value.as_bytes());
        // An option asked for wins over the oracle's address constants.
        site.urls.retain(|(url, _)| *url != name);
        Arc::make_mut(&mut site.options).insert(name.into(), value);
    }
    site.hooks = Arc::new(NoFallback);
    site.build_rewriter();
    let sessions = hyscribe_auth::sessions::Sessions::new(dir);
    // PHP serves author archives.
    let site = salted(site).with_author_archives(true);
    Arc::new(site.with_sessions(sessions))
}

/// The cookies of `login` logged in at `/hs-login`.
pub(crate) async fn logged_in(site: &Arc<Site>, login: &str) -> String {
    let form = format!("log={login}&pwd=reference-only-password");
    let asked = axum::http::Request::builder()
        .method("POST")
        .uri("/hs-login")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(axum::body::Body::from(form))
        .unwrap();
    let response = tower::ServiceExt::oneshot(router(Arc::clone(site)), asked)
        .await
        .unwrap();
    let pairs = response.headers().get_all(header::SET_COOKIE).iter();
    let pairs = pairs.map(|c| c.to_str().unwrap().split(';').next().unwrap().to_string());
    let cookies: Vec<String> = pairs.collect();
    assert!(cookies.len() > 1, "{login} logged in");
    cookies.join("; ")
}

/// `wp_create_nonce( "post_preview_$id" )` at `now` for the user `cookie`
/// logs in, a visitor without one.
async fn preview_nonce(site: &Arc<Site>, cookie: &str, id: &str, now: i64) -> String {
    let (site, cookie) = (Arc::clone(site), cookie.to_string());
    let action = format!("post_preview_{id}");
    tokio::task::spawn_blocking(move || {
        let mut reads = LoginReads::new(&site, Handle::current(), now);
        let jar = crate::login::cookies([cookie.as_bytes()]);
        if let Some((user, token)) = reads.current_user(&jar, false) {
            reads.act_as(user, token);
        }
        hyscribe_admin::login::Site::nonce(&reads, &action)
    })
    .await
    .unwrap()
}

/// The answer to `path` with `cookie` at `now`.
async fn view(site: &Arc<Site>, path: &str, cookie: &str, now: i64) -> Reply {
    PINNED_NOW
        .scope(
            now,
            answer_with(router(Arc::clone(site)), "GET", path, cookie),
        )
        .await
}

fn header_of(headers: &HeaderMap, name: header::HeaderName) -> &str {
    headers.get(name).map_or("", |v| v.to_str().unwrap())
}

/// Every request of `reference/private-views/views.list` answers as PHP
/// does for its user: the status, redirect and page, and a logged in user's cache headers.
#[tokio::test(flavor = "multi_thread")]
async fn private_views_match_php() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    let golden = include_str!("../../tests/golden/private-views.tsv");
    let mut sites: Vec<(String, Arc<Site>, Logins)> = Vec::new();
    // PHP's pages, when recorded here, to show where ours differ.
    let raw = std::fs::read_to_string("../../target/pages/private-views.tsv").unwrap_or_default();
    let mut failures = Vec::new();
    let mut unedited = 0;
    for (at, line) in golden.lines().enumerate() {
        let fields: Vec<&str> = line.split('\t').collect();
        let (options, user) = match fields[0].split_once("_user=") {
            Some((options, user)) => (options.trim_end_matches('&'), user),
            None => (fields[0], ""),
        };
        if !sites.iter().any(|(known, ..)| known == options) {
            let site = site(&db, dir.path(), options).await;
            let mut jars = Vec::new();
            for (role, login) in ROLES {
                jars.push((role.to_string(), logged_in(&site, login).await));
            }
            sites.push((options.to_string(), site, jars));
        }
        let (_, site, jars) = sites.iter().find(|(known, ..)| known == options).unwrap();
        let cookie = jars
            .iter()
            .find(|(role, _)| role == user)
            .map_or("", |(_, cookie)| cookie.as_str());
        let now: i64 = fields[6].parse().unwrap();
        let path = String::from_utf8(hyscribe_testkit::unhex(fields[1])).unwrap();
        let asked = match path.split_once("%nonce") {
            Some((before, rest)) => {
                let (id, after) = rest.split_once('%').unwrap();
                let nonce = preview_nonce(site, cookie, id, now).await;
                format!("{before}{nonce}{after}")
            }
            None => path.clone(),
        };
        let reply = view(site, &asked, cookie, now).await;
        let ours = [
            reply.status.as_str(),
            header_of(&reply.headers, header::LOCATION),
            header_of(&reply.headers, header::CACHE_CONTROL),
            header_of(&reply.headers, header::EXPIRES),
        ];
        let page = as_wordpress(reply.body);
        if protected_search(user, &path) {
            // A deliberate difference (docs/COMPATIBILITY.md): PHP's
            // search finds the administrator's password protected post
            // for any logged in user; ours only for who may edit it.
            assert!(!in_results(&page), "{user} {path}");
            unedited += 1;
            continue;
        }
        let body = sha256(&page);
        // A visitor's cache headers are as before: PHP also sends
        // `nocache_headers()` for a 404 and a protected post, not ported.
        let compared = if user.is_empty() { 2 } else { 4 };
        if ours[..compared] != fields[2..2 + compared] || body != fields[7] {
            let php = raw.lines().nth(at).and_then(|l| l.split('\t').nth(7));
            let php = php.map(|hex| String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap());
            let differ = php.map(|php| super::first_difference(&php, &page));
            failures.push(format!("{user} {} {path}: {ours:?} {differ:?}", fields[0]));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), 646);
    // Four searches as each of the three roles that may not edit it.
    assert_eq!(unedited, 12);
}

/// Whether `path` as `user` is a search PHP answers with the
/// administrator's password protected post (907, "Admin locked words")
/// for a user who may not edit it, which ours leaves out.
fn protected_search(user: &str, path: &str) -> bool {
    let searched = path.contains("s=words") || path.contains("s=locked");
    matches!(user, "author" | "contributor" | "subscriber")
        && searched
        && !path.contains("name=admin-private")
}

/// Whether the administrator's password protected post (907) is among a
/// page's search results: those before Twenty Twenty-Five's "More posts",
/// which lists the latest posts whatever was searched, as PHP does.
pub(crate) fn in_results(page: &str) -> bool {
    let results = page.split(">More posts</h2>").next().unwrap_or_default();
    results.contains("Admin locked")
}

/// A search finds a password protected post for its author and for who may
/// edit others' posts, as PHP does, and leaves it out for other users.
#[tokio::test(flavor = "multi_thread")]
async fn a_protected_post_is_searched_by_its_editors() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    let served = site(&db, dir.path(), "").await;
    let searched = async |cookie: &str| {
        let reply = answer_with(router(Arc::clone(&served)), "GET", "/?s=locked", cookie).await;
        assert_eq!(reply.status, StatusCode::OK);
        in_results(&as_wordpress(reply.body))
    };
    let mut found = Vec::new();
    for login in ["editor", "author"] {
        let cookie = logged_in(&served, login).await;
        found.push((login, searched(&cookie).await));
    }
    assert_eq!(found, [("editor", true), ("author", false)]);
    // The author's own protected post is found.
    let author = "(SELECT ID FROM wp_users WHERE user_login = 'author')";
    let owned = format!("UPDATE wp_posts SET post_author = {author} WHERE ID = 907");
    execute(&db, &owned).await;
    let cookie = logged_in(&served, "author").await;
    assert!(searched(&cookie).await);
}

/// A cookie that does not verify leaves the request a visitor's, byte for
/// byte: tampered, expired, or of a user deleted since; a user whose role
/// was lowered sees what their new role sees.
#[tokio::test(flavor = "multi_thread")]
async fn untrusted_cookies_are_visitors() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(&db, dir.path(), "").await;
    let now = crate::now();
    // A private post, a draft and its preview, then lists: the home page,
    // a page's query block, the posts feed and a private post's comment feed.
    let paths = [
        "/?p=904",
        "/?p=901",
        "/?p=901&preview=true",
        "/",
        "/?page_id=942",
        "/?feed=rss2",
        "/?p=941&feed=rss2",
    ];
    let mut visitor = Vec::new();
    for path in paths {
        visitor.push(view(&site, path, "", now).await);
    }
    let same = |reply: &Reply, i: usize, why: &str| {
        let theirs: &Reply = &visitor[i];
        assert_eq!(reply.status, theirs.status, "{why} {}", paths[i]);
        assert_eq!(reply.body, theirs.body, "{why} {}", paths[i]);
        // The page cache's Vary marks the visitor's answer only (check mode).
        let unvaried = |reply: &Reply| {
            let mut headers = reply.headers.clone();
            headers.remove(axum::http::header::VARY);
            headers
        };
        assert_eq!(unvaried(reply), unvaried(theirs), "{why} {}", paths[i]);
    };
    let admin = logged_in(&site, "admin").await;
    assert_eq!(
        view(&site, paths[0], &admin, now).await.status,
        StatusCode::OK
    );
    // A changed byte in each cookie's signature.
    let tampered = admin.replace("%7C", "%7Cx");
    // Past its expiry, two days on.
    let later = now + 3 * 86_400;
    for (i, path) in paths.iter().enumerate() {
        same(&view(&site, path, &tampered, now).await, i, "tampered");
        same(&view(&site, path, &admin, later).await, i, "expired");
    }
    // Only the auth cookie, which the browser keeps for the admin, counts too.
    let auth = admin
        .split("; ")
        .find(|pair| !pair.contains("logged_in") && !pair.contains("test_cookie"))
        .unwrap();
    assert_eq!(
        view(&site, paths[0], auth, now).await.status,
        StatusCode::OK
    );
    let author = logged_in(&site, "author").await;
    let editor = logged_in(&site, "editor").await;
    let subscriber = logged_in(&site, "subscriber").await;
    assert_eq!(
        view(&site, "/?p=916", &author, now).await.status,
        StatusCode::OK
    );
    execute(&db, "DELETE FROM wp_users WHERE ID = 702").await;
    let gone = view(&site, "/?p=916", &author, now).await;
    assert_eq!(gone.status, StatusCode::NOT_FOUND);
    same(&view(&site, paths[0], &author, now).await, 0, "deleted");
    assert_eq!(
        view(&site, paths[0], &editor, now).await.status,
        StatusCode::OK
    );
    let lowered = "UPDATE wp_usermeta SET meta_value = 'a:1:{s:10:\"subscriber\";b:1;}' \
                   WHERE user_id = 701 AND meta_key = 'wp_capabilities'";
    execute(&db, lowered).await;
    // Not the home page: their own private post stays theirs to read.
    for path in &paths[..3] {
        let as_editor = view(&site, path, &editor, now).await;
        let as_subscriber = view(&site, path, &subscriber, now).await;
        assert_eq!(as_editor.status, as_subscriber.status, "lowered {path}");
        assert_eq!(as_editor.body, as_subscriber.body, "lowered {path}");
    }
}

/// The render reads as the request's user: an administrator may read
/// another's private post and gets the link to edit it, a subscriber may
/// not, a visitor never.
#[tokio::test(flavor = "multi_thread")]
async fn renders_read_as_the_user() {
    use hyscribe_render::site::Site as _;
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(&db, dir.path(), "").await;
    for (login, readable) in [("admin", true), ("subscriber", false), ("", false)] {
        let mut headers = HeaderMap::new();
        if !login.is_empty() {
            let cookie = logged_in(&site, login).await;
            headers.insert(header::COOKIE, cookie.parse().unwrap());
        }
        let viewer = crate::viewer::current(&site, &headers, false).await;
        assert_eq!(viewer.is_some(), !login.is_empty(), "{login}");
        let site = Arc::clone(&site);
        let can = tokio::task::spawn_blocking(move || {
            let mut reads = crate::reads::Reads::new(&site, Handle::current());
            reads.read_as(viewer);
            (reads.can_read_post(904), reads.edit_post_link(904))
        });
        let edit = b"http://127.0.0.1:8081/hs-admin/post?post=904&amp;action=edit".to_vec();
        let link = readable.then_some(edit);
        assert_eq!(can.await.unwrap(), (readable, link), "{login}");
    }
}

/// The editor's preloads render for a screen of the admin, where a video is
/// 640 pixels wide at most, and as its user, whom the login block offers to
/// log out; the post's own page keeps the width and offers a visitor to log
/// in.
#[tokio::test(flavor = "multi_thread")]
async fn the_editor_s_preloads_render_in_the_admin() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    let film = "INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, \
                post_title, post_excerpt, post_status, post_name, to_ping, pinged, \
                post_content_filtered) VALUES (962, 1, '2026-11-06 10:00:00', \
                '2026-11-06 10:00:00', \
                '[video src=\"http://127.0.0.1:8081/a.mp4\" width=\"800\" height=\"400\"]<!-- wp:loginout /-->', \
                'Film', '', 'publish', 'film', '', '', '')";
    execute(&db, film).await;
    let site = site(&db, dir.path(), "").await;
    let page = view(&site, "/?p=962", "", crate::now()).await;
    assert!(page.body.contains("width=\"800\""), "{}", page.body);
    assert!(page.body.contains(">Log in</a>"), "{}", page.body);
    let memo = tokio::task::spawn_blocking(move || {
        let mut reads = crate::login::LoginReads::new(&site, Handle::current(), crate::now());
        reads.act_as(1, Vec::new());
        let paths = [("GET", "/wp/v2/posts/962?context=edit".to_string())];
        crate::rest::preloads(&reads, (1, "127.0.0.1:8081", b""), &paths)
    });
    let memo = hyscribe_phpser::json_encode(&memo.await.unwrap().unwrap()).unwrap();
    let memo = String::from_utf8(memo).unwrap();
    assert!(memo.contains("width=\\\"640\\\""), "{memo}");
    assert!(memo.contains(">Log out<"), "{memo}");
}

/// A site whose theme is not here is served with the default one, and the
/// editor's preloads give it as the active theme.
#[tokio::test(flavor = "multi_thread")]
async fn the_editor_s_preloads_name_the_theme_served() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    let missing = "stylesheet=labblock-child&template=labblock";
    let site = site(&db, dir.path(), missing).await;
    let memo = tokio::task::spawn_blocking(move || {
        let mut reads = crate::login::LoginReads::new(&site, Handle::current(), crate::now());
        reads.act_as(1, Vec::new());
        let paths = [
            "/wp/v2/themes?context=edit&status=active",
            "/wp/v2/settings",
        ];
        let paths = paths.map(|path| ("GET", path.to_string()));
        crate::rest::preloads(&reads, (1, "127.0.0.1:8081", b""), &paths)
    });
    let memo = hyscribe_phpser::json_encode(&memo.await.unwrap().unwrap()).unwrap();
    let memo = String::from_utf8(memo).unwrap();
    for name in ["stylesheet", "template"] {
        let named = format!("\"{name}\":\"twentytwentyfive\"");
        assert!(memo.contains(&named), "{name}: {memo}");
    }
    assert!(!memo.contains("labblock"), "{memo}");
    // The other options stay the site's own.
    assert!(!memo.contains("\"title\":\"twentytwentyfive\""), "{memo}");
    assert!(
        memo.contains("\"title\":\"HyScribe Default Install\""),
        "{memo}"
    );
}

/// A `pagename` also finds an attachment at the path, as PHP's
/// `get_page_by_path()` does: a published one answers with its page. A private
/// one, or one under a draft or a private page, only for who may see that
/// post, as `WP_Query::get_posts()` checks `get_post_status()`.
#[tokio::test(flavor = "multi_thread")]
async fn a_pagename_finds_an_attachment_the_user_may_see() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    let rows = [
        (960, "publish", "stray-file", "attachment", 0),
        (961, "private", "kept-file", "attachment", 0),
        (962, "draft", "draft-page", "page", 0),
        (963, "inherit", "on-draft", "attachment", 962),
        (964, "private", "private-page", "page", 0),
        (965, "inherit", "on-private", "attachment", 964),
    ];
    let rows = rows.map(|(id, status, name, kind, parent)| {
        format!(
            "({id}, 1, '2026-11-06 10:00:00', '2026-11-06 10:00:00', '', '{name}', '', \
             '{status}', '{name}', '', '', '', '{kind}', 'image/png', {parent})"
        )
    });
    let insert = format!(
        "INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, \
         post_title, post_excerpt, post_status, post_name, to_ping, pinged, \
         post_content_filtered, post_type, post_mime_type, post_parent) VALUES {}",
        rows.join(", ")
    );
    execute(&db, &insert).await;
    let site = site(&db, dir.path(), "").await;
    let admin = logged_in(&site, "admin").await;
    let now = crate::now();
    for (cookie, kept) in [
        ("", StatusCode::NOT_FOUND),
        (admin.as_str(), StatusCode::OK),
    ] {
        let published = view(&site, "/?pagename=stray-file", cookie, now).await;
        assert_eq!(published.status, StatusCode::OK, "{cookie}");
        for path in [
            "kept-file",
            "draft-page/on-draft",
            "private-page/on-private",
        ] {
            let page = view(&site, &format!("/?pagename={path}"), cookie, now).await;
            assert_eq!(page.status, kept, "{path} {cookie}");
        }
    }
}

/// A plugin may store NULL in any meta table: the pages, feeds, REST
/// answers and admin screens over such rows answer as over any other.
#[tokio::test(flavor = "multi_thread")]
async fn null_meta_fails_no_page() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    let mut failed = Vec::new();
    for rows in [
        "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES (1, 'total_sales', NULL)",
        "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES \
         (1, '_thumbnail_id', NULL), (1, 'enclosure', NULL), (1, '_wp_page_template', NULL), (1, NULL, NULL); \
         INSERT INTO wp_termmeta (term_id, meta_key, meta_value) VALUES (1, 'order', NULL); \
         INSERT INTO wp_commentmeta (comment_id, meta_key, meta_value) VALUES (1, 'rating', NULL); \
         INSERT INTO wp_usermeta (user_id, meta_key, meta_value) VALUES (1, 'k', NULL), (701, 'k', NULL); \
         UPDATE wp_usermeta SET meta_value = NULL WHERE user_id = 1 AND meta_key IN ('locale', 'description', 'nickname'); \
         UPDATE wp_usermeta SET meta_value = NULL WHERE user_id = 704 AND meta_key = 'wp_capabilities'",
    ] {
        execute(&db, rows).await;
        let site = site(&db, dir.path(), "").await;
        let admin = logged_in(&site, "admin").await;
        for (path, cookie) in [
            ("/", ""),
            ("/?p=1", ""),
            ("/?cat=1", ""),
            ("/?s=hello", ""),
            ("/?feed=rss2", ""),
            ("/?feed=atom", ""),
            ("/?rest_route=/wp/v2/posts", ""),
            ("/?rest_route=/wp/v2/posts/1", ""),
            ("/?p=1", &admin),
            ("/hs-admin/", &admin),
            ("/hs-admin/edit", &admin),
            ("/hs-admin/users", &admin),
            ("/hs-admin/profile", &admin),
            ("/hs-admin/edit-comments", &admin),
            ("/hs-admin/export?download=true&content=all", &admin),
        ] {
            let page = view(&site, path, cookie, crate::now()).await;
            if page.status != StatusCode::OK {
                failed.push(format!("{} {path} over {rows:.60}", page.status));
            }
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}
