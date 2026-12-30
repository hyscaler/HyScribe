// SPDX-License-Identifier: AGPL-3.0-or-later

//! The `Last-Modified` and `ETag` of a feed (`WP::send_headers()`): the
//! feed of a single request, the posts page and a comment feed count the
//! last comment's change as well as the last post's, as `withoutcomments`
//! turns off.

use axum::http::header;

use super::answer_with;
use super::private_views::{execute, site};
use crate::admin::tests::SAVES;
use crate::router;

const COMMENT: &str = "INSERT INTO wp_comments (comment_post_ID, comment_author, comment_author_email, comment_author_url, comment_author_IP, comment_date, comment_date_gmt, comment_content, comment_karma, comment_approved, comment_agent, comment_type, comment_parent, user_id) VALUES (1, 'A', 'a@example.test', '', '127.0.0.1', '2031-03-04 05:06:07', '2031-03-04 05:06:07', 'x', 0, '1', '', 'comment', 0, 0);";

#[tokio::test(flavor = "multi_thread")]
async fn feeds_count_the_last_comment_where_php_does() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let posts_page = "UPDATE wp_options SET option_value = 'page' WHERE option_name = 'show_on_front'; UPDATE wp_options SET option_value = '2' WHERE option_name = 'page_for_posts';";
    execute(&db, &format!("{COMMENT}\n{posts_page}")).await;
    hyscribe_db::cache::flush(&db);
    let dir = tempfile::tempdir().unwrap();
    let site = site(&db, dir.path(), "").await;
    let modified = |path: &'static str| {
        let site = site.clone();
        async move {
            let reply = answer_with(router(site), "GET", path, "").await;
            assert_eq!(reply.status, 200, "{path}");
            let get = |name| {
                reply
                    .headers
                    .get(name)
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .to_owned()
            };
            (get(header::LAST_MODIFIED), get(header::ETAG))
        }
    };
    let comment = "Tue, 04 Mar 2031 05:06:07 GMT";
    // A post's feed lists its comments, so counts them.
    assert_eq!(modified("/?feed=rss2&p=1").await.0, comment);
    assert_eq!(modified("/?feed=rss2&withcomments=1").await.0, comment);
    assert_eq!(modified("/?feed=comments-rss2").await.0, comment);
    // The posts page lists posts only, and its headers count the comments.
    let posts_page = modified("/?feed=rss2&page_id=2").await;
    assert_eq!(posts_page.0, comment);
    assert_eq!(
        posts_page.1,
        format!("\"{}\"", hyscribe_phpser::md5(comment.as_bytes()))
    );
    // Not where `withoutcomments` is set, nor for the feed of the posts.
    for path in [
        "/?feed=rss2&p=1&withoutcomments=1",
        "/?feed=rss2&page_id=2&withoutcomments=1",
        "/?feed=rss2",
    ] {
        let (last_modified, etag) = modified(path).await;
        assert_ne!(last_modified, comment, "{path}");
        assert_ne!(etag, posts_page.1, "{path}");
    }
}
