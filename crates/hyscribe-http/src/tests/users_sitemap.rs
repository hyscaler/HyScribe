// SPDX-License-Identifier: AGPL-3.0-or-later

//! The users sitemap and the sitemap index over a database that fails.

use std::sync::Arc;

use axum::http::StatusCode;

use super::private_views::{execute, site};
use super::{answer_with, fixture_config};
use crate::admin::tests::SAVES;

/// The default install afresh in `wordpress_saves`, with the users of
/// `reference/rest/users.sql`.
async fn database() -> hyscribe_config::Database {
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    execute(&db, include_str!("../../../../reference/rest/users.sql")).await;
    db
}

/// A visitor's GET of `path` from `site`.
async fn get(site: &Arc<crate::Site>, path: &str) -> super::Reply {
    answer_with(crate::live(Arc::clone(site)), "GET", path, "").await
}

/// With the users table gone the index and the users sitemap show the
/// error page and no partial list, while the other sitemaps, which never
/// read it, are served; the table back, both answer again.
#[tokio::test(flavor = "multi_thread")]
async fn a_failing_users_read_shows_the_error_page() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(&db, dir.path(), "").await;
    let paths = ["/?sitemap=index", "/?sitemap=users&paged=1"];
    for path in paths {
        assert_eq!(get(&site, path).await.status, StatusCode::OK, "{path}");
    }
    execute(&db, "RENAME TABLE wp_users TO wp_users_away").await;
    hyscribe_db::cache::flush(&db);
    for path in paths {
        let reply = get(&site, path).await;
        assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR, "{path}");
        assert!(
            reply
                .body
                .contains("Error establishing a database connection"),
            "{path}"
        );
        assert!(!reply.body.contains("<loc>"), "{path}");
    }
    let posts = get(&site, "/?sitemap=posts&sitemap-subtype=post").await;
    assert_eq!(posts.status, StatusCode::OK);
    execute(&db, "RENAME TABLE wp_users_away TO wp_users").await;
    hyscribe_db::cache::flush(&db);
    for path in paths {
        assert_eq!(get(&site, path).await.status, StatusCode::OK, "{path}");
    }
}

/// A published page alone lists nobody, as the provider leaves the pages
/// out; a published post does.
#[tokio::test(flavor = "multi_thread")]
async fn a_user_with_pages_alone_is_not_listed() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(&db, dir.path(), "").await;
    let path = "/?sitemap=users&paged=1";
    let author = "/?author=702</loc>";
    let owned =
        "UPDATE wp_posts SET post_author = 702 WHERE post_status = 'publish' AND post_type =";
    execute(&db, &format!("{owned} 'page'")).await;
    hyscribe_db::cache::flush(&db);
    let listed = get(&site, path).await.body;
    assert!(listed.contains("/?author=1</loc>"), "{listed}");
    assert!(!listed.contains(author), "{listed}");
    execute(&db, &format!("{owned} 'post'")).await;
    hyscribe_db::cache::flush(&db);
    let listed = get(&site, path).await.body;
    assert!(listed.contains(author), "{listed}");
}
