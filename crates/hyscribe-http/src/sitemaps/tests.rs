// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::admin::tests::SAVES;
use crate::tests::private_views::{execute, site};

/// An author whose only published post is of a type an extension
/// registers public is listed in the users sitemap while the extension
/// runs, and is not without it. (The test extension turns sitemaps off,
/// so the provider is asked directly.)
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_s_public_type_makes_its_authors_listed() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    execute(&db, include_str!("../../../../reference/rest/users.sql")).await;
    let post = "INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status, comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES (9903, 702, '2026-10-01 09:00:00', '2026-10-01 09:00:00', '', 'Item', '', 'publish', 'closed', 'closed', '', 'item', '', '', '2026-10-01 09:00:00', '2026-10-01 09:00:00', '', 0, '', 0, 'ext_item', '', 0);";
    execute(&db, post).await;
    let dir = tempfile::tempdir().unwrap();
    let links = |entries: Vec<Entry>| -> Vec<String> {
        let locs = entries.into_iter().map(|entry| entry.loc);
        locs.map(|loc| String::from_utf8(loc).unwrap()).collect()
    };
    let author = "http://127.0.0.1:8081/?author=702";
    let plain = site(&db, dir.path(), "").await;
    let without = links(users(&plain, 1).await.unwrap());
    assert_eq!(without, ["http://127.0.0.1:8081/?author=1"]);

    let active = "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';";
    execute(&db, active).await;
    hyscribe_db::cache::flush(&db);
    let plugins = dir.path().join("plugins");
    crate::extensions::tests::install(&plugins);
    let extended = Arc::into_inner(site(&db, dir.path(), "").await)
        .unwrap()
        .with_extensions(&plugins, &plugins);
    let running = crate::extensions::request(&extended, false).unwrap();
    let dispatch = crate::extensions::dispatch(&running);
    let extended = Arc::new(Site {
        running: Some(running),
        ..extended
    });
    assert_eq!(extended.option("blog_public"), "1");
    let file = hyscribe_model::hooks::scoped(&dispatch, || robots(&extended));
    assert_eq!(
        file,
        b"User-agent: *\nDisallow: /wp-admin/\nAllow: /wp-admin/admin-ajax.php\n"
    );
    let with = links(users(&extended, 1).await.unwrap());
    assert_eq!(with, ["http://127.0.0.1:8081/?author=1", author]);
}
