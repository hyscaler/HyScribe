// SPDX-License-Identifier: AGPL-3.0-or-later

//! A custom field stored under a key the database's collation takes for one
//! of core's, as PHP WordPress lets an author store it.

use super::private_views::{execute, site};
use super::{fixture_config, request};
use crate::admin::tests::SAVES;

/// A field whose name only the database takes for an embed's cache is no
/// embed of the post, wherever its content shows; core's own still is.
#[tokio::test(flavor = "multi_thread")]
async fn a_custom_field_is_no_other_by_the_collation() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_config()
    };
    let url = "https://vimeo.com/22439234";
    let sizes = r#"a:2:{s:5:"width";i:500;s:6:"height";i:750;}"#;
    let suffix = hyscribe_phpser::md5(format!("{url}{sizes}").as_bytes());
    let dir = tempfile::tempdir().unwrap();
    for (before, shown) in [("\u{200b}", false), ("", true)] {
        hyscribe_testkit::writes::load_default_install(&db)
            .await
            .unwrap();
        let rows = format!(
            "UPDATE wp_posts SET post_content = '<!-- wp:paragraph --><p>Seen</p>\
             <!-- /wp:paragraph -->\n\n{url}\n' WHERE ID = 1; \
             INSERT INTO wp_postmeta (post_id, meta_key, meta_value) \
             VALUES (1, '{before}_oembed_{suffix}', '<b>planted</b>')"
        );
        execute(&db, &rows).await;
        hyscribe_db::cache::flush(&db);
        let site = site(&db, dir.path(), "").await;
        for uri in ["/?p=1", "/?rest_route=/wp/v2/posts/1", "/?feed=rss2", "/"] {
            let page = request(&site, "GET", uri).await.body;
            assert!(page.contains("Seen"), "{uri}: {page}");
            assert_eq!(page.contains("planted"), shown, "{uri}");
        }
    }
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    hyscribe_db::cache::flush(&db);
}
