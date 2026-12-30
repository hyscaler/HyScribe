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
    let running = crate::extensions::request(&extended, "/").unwrap();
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

/// Users with no published post fill no page of the users sitemap.
#[tokio::test(flavor = "multi_thread")]
async fn the_users_sitemap_counts_authors_only() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let written = site(&db, dir.path(), "").await;
    assert_eq!(max_pages(&written, "users", "").await.unwrap(), 1);
    execute(&db, "UPDATE wp_posts SET post_status = 'draft';").await;
    hyscribe_db::cache::flush(&db);
    let unwritten = site(&db, dir.path(), "").await;
    assert_eq!(max_pages(&unwritten, "users", "").await.unwrap(), 0);
}

#[tokio::test]
async fn sitemap_pages_stop_at_the_count() {
    let site = crate::tests::oracle_site().await;
    for (map, subtype) in [("posts", "post"), ("taxonomies", "category")] {
        for page in ["1", "2", "9223372036854775807"] {
            let query = HashMap::from([
                ("sitemap".into(), map.into()),
                ("sitemap-subtype".into(), subtype.into()),
                ("paged".into(), page.into()),
            ]);
            let result = route(&site, &query).await.unwrap().unwrap();
            if page == "1" {
                assert!(matches!(result, Outcome::Xml(_)));
            } else {
                assert!(matches!(result, Outcome::Page(p) if p.request.not_found));
            }
        }
    }
    assert_eq!(pages(0, true), 1);
    assert_eq!(pages(0, false), 0);
    assert_eq!(pages(2000, true), 1);
    assert_eq!(pages(2001, false), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn robots_prints_the_action_then_echoes_the_filter_result() {
    use hyscribe_model::hooks::{Dispatch, scoped};

    struct Late(Value);

    impl Dispatch for Late {
        fn attached(&self, hook: &str) -> bool {
            hook == "robots_txt"
        }

        fn filter(&self, _: &str, _: Value, _: &[Value]) -> Value {
            self.0.clone()
        }

        fn action(&self, _: &str, _: &[Value]) {}

        fn filtering(
            &self,
            hook: &str,
            value: Value,
            args: &[Value],
            core: &mut dyn FnMut(Option<i32>, Value) -> Value,
        ) -> Value {
            let value = core(Some(10), value);
            assert!(value.to_php_string().windows(8).any(|s| s == b"Sitemap:"));
            core(None, self.filter(hook, value, args))
        }
    }

    let site = crate::tests::oracle_site().await;
    for (answer, text) in [
        (Value::Bool(false), ""),
        (Value::Int(12), "12"),
        (Value::Array(Vec::new()), "Array"),
    ] {
        let dispatch: Arc<dyn Dispatch> = Arc::new(Late(answer));
        assert_eq!(scoped(&dispatch, || robots(&site)), text.as_bytes());
    }
    let plain = robots(&site);
    let (private, fired) =
        hyscribe_testkit::hooks::recorded(&[("robots_txt", Value::Bool(false))], || {
            robots_txt("Private".into(), "", false)
        });
    assert_eq!(fired[0].2, [Value::Bool(false)]);
    assert!(private.is_empty());
    for size in [65536, 65537] {
        let prefix = "#".repeat(size);
        let (answer, fired) =
            hyscribe_testkit::hooks::recorded_printing(&[], &[("do_robotstxt", &prefix)], || {
                robots(&site)
            });
        assert_eq!(fired[0].0, "do_robotstxt");
        assert_eq!(fired[1].0, "robots_txt");
        let kept = if size == 65536 {
            prefix.as_bytes()
        } else {
            &[]
        };
        assert_eq!(answer, [kept, &plain].concat());
    }
}
