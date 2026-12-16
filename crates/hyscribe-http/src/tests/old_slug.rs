// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_old_slug_redirect()` (WordPress 7.2, `wp-includes/query.php`): a
//! post's old address answers 301 to its current permalink, over posts of
//! each status that carry `_wp_old_slug` and `_wp_old_date` in
//! `wordpress_saves`. The locations are the ones PHP gave on the side by
//! side sites for the same shapes of request (the page and embed endpoints,
//! the query string dropped, a feed left alone).

use std::sync::Arc;

use axum::http::{StatusCode, header};
use hyscribe_model::hooks::{Dispatch, within};
use hyscribe_phpser::Value;

use super::private_views::{database, execute, logged_in, site};
use super::{Reply, answer_with};
use crate::admin::tests::SAVES;
use crate::{Site, router};

const POSTS: &str = "INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, \
    post_content, post_title, post_excerpt, post_status, post_name, post_password, to_ping, \
    pinged, post_content_filtered, post_type, post_mime_type) VALUES \
    (970, 1, '2026-03-15 10:00:00', '2026-03-15 10:00:00', 'a', 'One', '', 'publish', 'new-one', '', '', '', '', 'post', ''), \
    (971, 1, '2026-03-15 10:00:00', '2026-03-15 10:00:00', 'a', 'Dated', '', 'publish', 'dated-new', '', '', '', '', 'post', ''), \
    (972, 1, '2026-03-15 10:00:00', '2026-03-15 10:00:00', 'a', 'Both', '', 'publish', 'both-new', '', '', '', '', 'post', ''), \
    (973, 1, '2026-03-15 10:00:00', '2026-03-15 10:00:00', 'a', 'Draft', '', 'draft', 'draft-new', '', '', '', '', 'post', ''), \
    (974, 1, '2026-03-15 10:00:00', '2026-03-15 10:00:00', 'a', 'Private', '', 'private', 'private-new', '', '', '', '', 'post', ''), \
    (975, 1, '2026-03-15 10:00:00', '2026-03-15 10:00:00', 'a', 'Gone', '', 'trash', 'gone-new__trashed', '', '', '', '', 'post', ''), \
    (976, 1, '2026-03-15 10:00:00', '2026-03-15 10:00:00', 'a', 'Locked', '', 'publish', 'locked-new', 'secret', '', '', '', 'post', ''), \
    (977, 1, '2026-03-15 10:00:00', '2026-03-15 10:00:00', 'a', 'Page', '', 'publish', 'page-new', '', '', '', '', 'page', ''), \
    (978, 1, '2026-03-15 10:00:00', '2026-03-15 10:00:00', 'a', 'Reused', '', 'publish', 'reused-old', '', '', '', '', 'post', ''), \
    (979, 1, '2026-03-15 10:00:00', '2026-03-15 10:00:00', 'a', 'Taker', '', 'publish', 'reused', '', '', '', '', 'post', ''), \
    (980, 1, '2026-03-15 10:00:00', '2026-03-15 10:00:00', '', 'File', '', 'publish', 'file-new', '', '', '', '', 'attachment', 'image/png'), \
    (981, 1, '2026-03-15 10:00:00', '2026-03-15 10:00:00', 'a', 'Future', '', 'future', 'future-new', '', '', '', '', 'post', '')";

const META: &str = "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES \
    (970, '_wp_old_slug', 'old-one'), (971, '_wp_old_date', '2026-02-10'), \
    (972, '_wp_old_slug', 'both-old'), (972, '_wp_old_date', '2025-01-05'), \
    (973, '_wp_old_slug', 'draft-old'), (974, '_wp_old_slug', 'private-old'), \
    (975, '_wp_old_slug', 'gone-old'), (976, '_wp_old_slug', 'locked-old'), \
    (977, '_wp_old_slug', 'page-old'), (978, '_wp_old_slug', 'reused'), \
    (980, '_wp_old_slug', 'file-old'), (981, '_wp_old_slug', 'future-old')";

const DATED: &str = "permalink_structure=/%25year%25/%25monthnum%25/%25postname%25/";

async fn setup(options: &str) -> (Arc<Site>, tempfile::TempDir) {
    let db = database().await;
    execute(&db, POSTS).await;
    execute(&db, META).await;
    let dir = tempfile::tempdir().unwrap();
    (site(&db, dir.path(), options).await, dir)
}

async fn get(site: &Arc<Site>, path: &str, cookie: &str) -> Reply {
    answer_with(router(Arc::clone(site)), "GET", path, cookie).await
}

fn location(reply: &Reply) -> &str {
    reply
        .headers
        .get(header::LOCATION)
        .map_or("", |v| v.to_str().unwrap())
}

/// The redirect of `path` for a visitor: its status and location.
async fn moved(site: &Arc<Site>, path: &str) -> (StatusCode, String) {
    let reply = get(site, path, "").await;
    (reply.status, location(&reply).to_string())
}

const HOME: &str = "http://127.0.0.1:8081";

#[tokio::test(flavor = "multi_thread")]
async fn an_old_slug_goes_to_the_permalink() {
    let _saves = SAVES.lock().await;
    let (site, _dir) = setup(DATED).await;
    let new = format!("{HOME}/2026/03/new-one/");
    let to = |status, location: &str| (status, location.to_string());
    for (path, want) in [
        ("/2026/03/old-one/", to(StatusCode::MOVED_PERMANENTLY, &new)),
        // The query string is not carried; the page and embed are.
        (
            "/2026/03/old-one/?x=1",
            to(StatusCode::MOVED_PERMANENTLY, &new),
        ),
        (
            "/2026/03/old-one/page/2/",
            to(StatusCode::MOVED_PERMANENTLY, &format!("{new}page/2/")),
        ),
        (
            "/2026/03/old-one/?paged=3",
            to(StatusCode::MOVED_PERMANENTLY, &format!("{new}page/3/")),
        ),
        (
            "/2026/03/old-one/embed/",
            to(StatusCode::MOVED_PERMANENTLY, &format!("{new}embed/")),
        ),
        // The page of the post, comment pages and trackbacks are left out.
        (
            "/2026/03/old-one/2/",
            to(StatusCode::MOVED_PERMANENTLY, &new),
        ),
        (
            "/2026/03/old-one/comment-page-2/",
            to(StatusCode::MOVED_PERMANENTLY, &new),
        ),
        // The date narrows the old slug: another month is no old address.
        ("/2025/01/old-one/", to(StatusCode::NOT_FOUND, "")),
        // The old date, with the post's name, and with an old slug.
        (
            "/2026/02/dated-new/",
            to(
                StatusCode::MOVED_PERMANENTLY,
                &format!("{HOME}/2026/03/dated-new/"),
            ),
        ),
        ("/2026/03/dated-new/", to(StatusCode::OK, "")),
        (
            "/2025/01/both-old/",
            to(
                StatusCode::MOVED_PERMANENTLY,
                &format!("{HOME}/2026/03/both-new/"),
            ),
        ),
        // A name that is no old slug, and an old slug in use by another post.
        ("/2026/03/no-such-thing/", to(StatusCode::NOT_FOUND, "")),
        ("/2026/03/reused/", to(StatusCode::OK, "")),
        // A page is hierarchical: PHP leaves it to others.
        ("/page-old/", to(StatusCode::NOT_FOUND, "")),
        (
            "/2026/03/locked-old/",
            to(
                StatusCode::MOVED_PERMANENTLY,
                &format!("{HOME}/2026/03/locked-new/"),
            ),
        ),
        // The attachment type is asked for by query var.
        (
            "/?post_type=attachment&name=file-old&year=2026",
            to(StatusCode::MOVED_PERMANENTLY, &format!("{HOME}/file-new/")),
        ),
        (
            "/?post_type=page&name=old-one",
            to(StatusCode::NOT_FOUND, ""),
        ),
        // Nor is a page's own old slug one, by its type or by its path.
        (
            "/?post_type=page&name=page-old",
            to(StatusCode::NOT_FOUND, ""),
        ),
        (
            "/?pagename=no-such-page&name=old-one",
            to(StatusCode::NOT_FOUND, ""),
        ),
        // An attachment's slug is looked up among attachments only.
        (
            "/?attachment=no-such-file&name=file-old",
            to(StatusCode::MOVED_PERMANENTLY, &format!("{HOME}/file-new/")),
        ),
        // A date part of 0 is none, and the first page is the post itself.
        (
            "/?name=old-one&year=2026&monthnum=0",
            to(StatusCode::MOVED_PERMANENTLY, &new),
        ),
        (
            "/2026/03/old-one/?paged=1",
            to(StatusCode::MOVED_PERMANENTLY, &new),
        ),
    ] {
        let (status, got) = moved(&site, path).await;
        let got = if status == StatusCode::MOVED_PERMANENTLY {
            got
        } else {
            String::new()
        };
        assert_eq!((status, got), want, "{path}");
    }
    // A feed of the old address is no 404 and is served as it was.
    let feed = get(&site, "/2026/03/old-one/feed/", "").await;
    assert_ne!(feed.status, StatusCode::MOVED_PERMANENTLY);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_post_the_user_may_not_see_is_not_given_away() {
    let _saves = SAVES.lock().await;
    let (site, _dir) = setup(DATED).await;
    let admin = logged_in(&site, "admin").await;
    for (old, new) in [
        ("draft-old", "draft-new"),
        ("private-old", "private-new"),
        ("gone-old", "gone-new__trashed"),
        ("future-old", "future-new"),
    ] {
        let path = format!("/2026/03/{old}/");
        let visitor = get(&site, &path, "").await;
        assert_eq!(visitor.status, StatusCode::NOT_FOUND, "{old}");
        assert_eq!(location(&visitor), "", "{old}");
        let user = get(&site, &path, &admin).await;
        // The administrator is sent on unless the post is in the trash.
        if old == "gone-old" {
            assert_eq!(user.status, StatusCode::NOT_FOUND, "{old}");
        } else {
            assert_eq!(user.status, StatusCode::MOVED_PERMANENTLY, "{old}");
            assert!(location(&user).starts_with(HOME), "{old} {new}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn plain_permalinks_go_to_the_plain_link() {
    let _saves = SAVES.lock().await;
    let (site, _dir) = setup("").await;
    assert_eq!(
        moved(&site, "/?name=old-one").await,
        (StatusCode::MOVED_PERMANENTLY, format!("{HOME}/?p=970"))
    );
    assert_eq!(
        moved(&site, "/?name=nothing").await.0,
        StatusCode::NOT_FOUND
    );
}

/// A dispatcher answering the two filters.
struct Filters {
    id: Option<i64>,
    url: Option<&'static str>,
}

impl Dispatch for Filters {
    fn attached(&self, hook: &str) -> bool {
        matches!(hook, "old_slug_redirect_post_id" | "old_slug_redirect_url")
    }
    fn filter(&self, hook: &str, value: Value, _args: &[Value]) -> Value {
        // As a callback that reads the database waits; it panics on a thread
        // that serves requests.
        tokio::runtime::Handle::current().block_on(async {});
        match (hook, self.id, self.url) {
            ("old_slug_redirect_post_id", Some(id), _) => Value::Int(id),
            ("old_slug_redirect_url", _, Some(url)) => Value::String(url.as_bytes().to_vec()),
            _ => value,
        }
    }
    fn action(&self, _hook: &str, _args: &[Value]) {}
}

#[tokio::test(flavor = "multi_thread")]
async fn the_filters_decide_the_post_and_the_address() {
    let _saves = SAVES.lock().await;
    let (site, _dir) = setup(DATED).await;
    let with = |id, url| -> Option<Arc<dyn Dispatch>> { Some(Arc::new(Filters { id, url })) };
    let run = async |filters, path: &str| {
        let reply = within(filters, get(&site, path, "")).await;
        (reply.status, location(&reply).to_string())
    };
    // The ID filter turns a miss into a redirect, or a hit into a miss.
    assert_eq!(
        run(with(Some(971), None), "/2026/03/nothing/").await,
        (
            StatusCode::MOVED_PERMANENTLY,
            format!("{HOME}/2026/03/dated-new/")
        )
    );
    assert_eq!(
        run(with(Some(0), None), "/2026/03/old-one/").await.0,
        StatusCode::NOT_FOUND
    );
    // A post that does not exist is no redirect.
    assert_eq!(
        run(with(Some(99999), None), "/2026/03/old-one/").await.0,
        StatusCode::NOT_FOUND
    );
    // The URL filter changes the address within the site, never leaves it.
    assert_eq!(
        run(
            with(None, Some("http://127.0.0.1:8081/elsewhere/")),
            "/2026/03/old-one/"
        )
        .await,
        (StatusCode::MOVED_PERMANENTLY, format!("{HOME}/elsewhere/"))
    );
    assert_eq!(
        run(
            with(None, Some("https://evil.example/x")),
            "/2026/03/old-one/"
        )
        .await,
        (
            StatusCode::MOVED_PERMANENTLY,
            format!("{HOME}/2026/03/new-one/")
        )
    );
    assert_eq!(
        run(with(None, Some("")), "/2026/03/old-one/").await.0,
        StatusCode::NOT_FOUND
    );
}
