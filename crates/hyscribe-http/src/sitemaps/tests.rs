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

/// Answers what `answer` makes of each `wp_sitemaps_*` filter.
struct Answers(Answer);

type Answer = Box<dyn Fn(&str, Value, &[Value]) -> Value + Send + Sync>;

impl hyscribe_model::hooks::Dispatch for Answers {
    fn attached(&self, hook: &str) -> bool {
        hook.starts_with("wp_sitemaps_")
    }
    fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        (self.0)(hook, value, args)
    }
    fn action(&self, _hook: &str, _args: &[Value]) {}
}

/// Where `future` runs with the extensions answering as `answer` does.
async fn answering<F: std::future::Future>(
    answer: impl Fn(&str, Value, &[Value]) -> Value + Send + Sync + 'static,
    future: F,
) -> F::Output {
    let dispatch: Arc<dyn hyscribe_model::hooks::Dispatch> = Arc::new(Answers(Box::new(answer)));
    hyscribe_model::hooks::within(Some(dispatch), future).await
}

fn keyed(names: &[&str]) -> Value {
    let entry = |name: &&str| {
        (
            Key::String(name.as_bytes().to_vec()),
            Value::Array(Vec::new()),
        )
    };
    Value::Array(names.iter().map(entry).collect())
}

/// How many authors each of the first three pages of the users sitemap lists.
async fn users_of(site: &Arc<Site>) -> [usize; 3] {
    let mut found = [0; 3];
    for (page, count) in (1..).zip(&mut found) {
        *count = users(site, page).await.unwrap().len();
    }
    found
}

/// The types and taxonomies an extension registers public and viewable are
/// in the index and have their sitemaps, in registration order after core's;
/// a private one has none. The filters of the max URLs, the post types, the
/// taxonomies and the providers shape them, and an answer out of bounds
/// leaves core's value.
#[tokio::test(flavor = "multi_thread")]
async fn extensions_types_and_the_sitemap_filters() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let users = include_str!("../../../../reference/rest/users.sql");
    execute(&db, users).await;
    let post = |id: u32, author: u32, name: &str| {
        format!(
            "INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status, comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES ({id}, {author}, '2026-10-01 09:00:00', '2026-10-01 09:00:00', '', '{name}', '', 'publish', 'closed', 'closed', '', '{name}', '', '', '2026-10-01 09:00:00', '2026-10-01 09:00:00', '', 0, '', 0, 'ext_product', '', 0);"
        )
    };
    let sql = [
        post(9910, 1, "boots"),
        post(9911, 702, "shoes"),
        "INSERT INTO wp_terms (term_id, name, slug, term_group) VALUES (9920, 'Footwear', 'footwear', 0);".into(),
        "INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent, count) VALUES (9920, 9920, 'ext_product_cat', '', 0, 2);".into(),
        "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';".into(),
        "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_catalog', '1', 'auto');".into(),
    ];
    execute(&db, &sql.join("\n")).await;
    hyscribe_db::cache::flush(&db);
    let dir = tempfile::tempdir().unwrap();
    let plugins = dir.path().join("plugins");
    crate::extensions::tests::install(&plugins);
    let site = Arc::into_inner(site(&db, dir.path(), "").await)
        .unwrap()
        .with_extensions(&plugins, &plugins);
    let running = crate::extensions::request(&site, "/").unwrap();
    let mut site = Site {
        running: Some(running),
        ..site
    };
    site.build_rewriter();
    let site = Arc::new(site);
    let text = |locs: Vec<Vec<u8>>| -> Vec<String> {
        locs.into_iter()
            .map(|loc| String::from_utf8(loc).unwrap())
            .collect()
    };
    let home = "http://127.0.0.1:8081/?sitemap=";
    let product = format!("{home}posts&sitemap-subtype=ext_product&paged=");
    let category = format!("{home}taxonomies&sitemap-subtype=ext_product_cat&paged=1");

    let plain = text(index(&site).await.unwrap());
    assert!(plain.contains(&format!("{product}1")), "{plain:?}");
    assert!(plain.contains(&category), "{plain:?}");
    let types = post_subtypes(&site);
    assert_eq!(types[..2], ["post", "page"]);
    assert!(types.contains(&"ext_product".to_string()), "{types:?}");
    assert!(!types.contains(&"ext_coupon".to_string()), "{types:?}");
    assert!(!types.contains(&"attachment".to_string()), "{types:?}");
    assert_eq!(posts(&site, "ext_product", 1).await.unwrap().len(), 2);
    assert_eq!(terms(&site, "ext_product_cat", 1).await.unwrap().len(), 1);

    // Each page holds as many URLs as the filter allows, per object type.
    let one = |hook: &str, value: Value, args: &[Value]| match (hook, args) {
        ("wp_sitemaps_max_urls", [Value::String(kind)]) if kind == b"post" => Value::Int(1),
        _ => value,
    };
    let paged = answering(one, async { text(index(&site).await.unwrap()) }).await;
    assert!(paged.contains(&format!("{product}2")), "{paged:?}");
    assert!(!paged.contains(&format!("{product}3")), "{paged:?}");
    assert!(paged.contains(&category), "{paged:?}");
    let first = answering(one, async { posts(&site, "ext_product", 2).await.unwrap() }).await;
    assert_eq!(first.len(), 1);
    let query = of_type("ext_product", 3, 20);
    assert_eq!((query.limit, query.offset), (20, 40));
    assert_eq!(query.order, [(OrderBy::Id, true)]);
    let each = |_: &str, _: Value, _: &[Value]| Value::Int(1);
    let authors = answering(each, async { users_of(&site).await }).await;
    assert_eq!(authors, [1, 1, 0]);

    // An answer outside 1 to 50000, or not an integer, leaves 2000.
    for bad in [
        Value::Int(0),
        Value::Int(-5),
        Value::Int(50_001),
        Value::Null,
    ] {
        let answer = move |_: &str, _: Value, _: &[Value]| bad.clone();
        let kept = answering(answer, async { max_urls("post") }).await;
        assert_eq!(kept, 2000);
    }
    let wide = |_: &str, _: Value, _: &[Value]| Value::Int(50_000);
    assert_eq!(answering(wide, async { max_urls("user") }).await, 50_000);

    // A page past the last, or a sitemap of a provider left out, is a 404.
    let asked = |map: &str, subtype: &str, page: &str| {
        HashMap::from([
            ("sitemap".to_string(), map.to_string()),
            ("sitemap-subtype".to_string(), subtype.to_string()),
            ("paged".to_string(), page.to_string()),
        ])
    };
    let missing = |outcome: &Outcome| matches!(outcome, Outcome::Page(p) if p.request.not_found);
    for (page, gone) in [("2", false), ("3", true)] {
        let query = asked("posts", "ext_product", page);
        let on = move |hook: &str, value: Value, args: &[Value]| match hook {
            "wp_sitemaps_enabled" => Value::Bool(true),
            _ => one(hook, value, args),
        };
        let shown = answering(on, async { route(&site, &query).await.unwrap().unwrap() }).await;
        assert_eq!(missing(&shown), gone, "{page}");
    }
    let query = asked("taxonomies", "category", "1");
    for (left_out, gone) in [(b"posts".as_slice(), false), (b"taxonomies", true)] {
        let on = move |hook: &str, value: Value, args: &[Value]| match (hook, args) {
            ("wp_sitemaps_enabled", _) => Value::Bool(true),
            ("wp_sitemaps_add_provider", [Value::String(name)]) => Value::Bool(name != left_out),
            _ => value,
        };
        let shown = answering(on, async { route(&site, &query).await.unwrap().unwrap() }).await;
        assert_eq!(missing(&shown), gone);
    }

    // The post types and taxonomies an answer names, in its order.
    let narrow = |hook: &str, value: Value, _: &[Value]| match hook {
        "wp_sitemaps_post_types" => keyed(&["ext_product", "post"]),
        "wp_sitemaps_taxonomies" => keyed(&["category"]),
        _ => value,
    };
    let listed = answering(narrow, async { text(index(&site).await.unwrap()) }).await;
    let first_posts: Vec<&String> = listed.iter().filter(|loc| loc.contains("posts")).collect();
    assert_eq!(first_posts.len(), 2, "{listed:?}");
    assert!(first_posts[0].contains("ext_product"), "{listed:?}");
    assert!(first_posts[1].contains("subtype=post&"), "{listed:?}");
    assert!(listed.iter().any(|loc| loc.contains("subtype=category")));
    assert!(
        !listed.iter().any(|loc| loc.contains("post_tag")),
        "{listed:?}"
    );
    // A name no type has is left out; no array leaves the list as it is.
    let made_up = |hook: &str, value: Value, _: &[Value]| match hook {
        "wp_sitemaps_post_types" => keyed(&["post", "ghost"]),
        "wp_sitemaps_taxonomies" => Value::Bool(false),
        _ => value,
    };
    let lists = async {
        (
            super::listed(&site, "posts"),
            super::listed(&site, "taxonomies"),
        )
    };
    let (types, taxonomies) = answering(made_up, lists).await;
    assert_eq!(types, ["post"]);
    assert_eq!(taxonomies, taxonomy_subtypes(&site));

    // A provider an extension answers `false`, or no provider, for is out of
    // the index.
    let without = |hook: &str, value: Value, args: &[Value]| match (hook, args) {
        ("wp_sitemaps_add_provider", [Value::String(name)]) if name == b"taxonomies" => {
            Value::Bool(false)
        }
        _ => value,
    };
    let listed = answering(without, async { text(index(&site).await.unwrap()) }).await;
    assert!(!listed.iter().any(|loc| loc.contains("sitemap=taxonomies")));
    assert!(listed.contains(&format!("{product}1")));
    let other = |hook: &str, value: Value, _: &[Value]| match hook {
        "wp_sitemaps_add_provider" => Value::String(b"x".to_vec()),
        _ => value,
    };
    let kept = answering(other, async { text(index(&site).await.unwrap()) }).await;
    assert!(kept.is_empty(), "{kept:?}");

    // A type or taxonomy has a sitemap when it is public and viewable, and
    // the attachment has none.
    let mut site = Arc::into_inner(site).unwrap();
    let kind = site.rewriter.post_types.iter().find(|kind| kind.public);
    let kind = kind.unwrap().clone();
    let taxonomy = site.rewriter.taxonomies.iter().find(|kind| kind.public);
    let taxonomy = taxonomy.unwrap().clone();
    let mut mixed = crate::rewrite::Rewriter::default();
    for (name, public, queryable) in [
        ("post", true, true),
        ("both", true, true),
        ("unviewable", true, false),
        ("unlisted", false, true),
        ("attachment", true, true),
    ] {
        mixed.post_types.push(hyscribe_render::types::PostType {
            name: name.into(),
            public,
            queryable,
            ..kind.clone()
        });
        mixed.taxonomies.push(hyscribe_render::types::Taxonomy {
            name: name.into(),
            public,
            queryable,
            ..taxonomy.clone()
        });
    }
    site.rewriter = Arc::new(mixed);
    assert_eq!(post_subtypes(&site), ["post", "page", "both"]);
    let own = taxonomy_subtypes(&site);
    assert_eq!(own[TAXONOMIES.len()..], ["post", "both", "attachment"]);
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
    assert_eq!(pages(0, 2000, true), 1);
    assert_eq!(pages(0, 2000, false), 0);
    assert_eq!(pages(2000, 2000, true), 1);
    assert_eq!(pages(2001, 2000, false), 2);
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
        assert_eq!(fired[fired.len() - 1].0, "robots_txt");
        let kept = if size == 65536 {
            prefix.as_bytes()
        } else {
            &[]
        };
        assert_eq!(answer, [kept, &plain].concat());
    }
}

/// A page of a sitemap whose rows cannot be read answers the error, though
/// its count was read.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_whose_rows_cannot_be_read_fails() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let site = site(&db, dir.path(), "").await;
    let page = |map: &str, subtype: &str| {
        HashMap::from([
            ("sitemap".to_string(), map.to_string()),
            ("sitemap-subtype".to_string(), subtype.to_string()),
            ("paged".to_string(), "1".to_string()),
        ])
    };
    let pages = [
        page("posts", "post"),
        page("posts", "page"),
        page("taxonomies", "category"),
        page("users", ""),
    ];
    for query in &pages {
        let answer = route(&site, query).await.unwrap().unwrap();
        assert!(matches!(answer, Outcome::Xml(_)), "{query:?}");
    }
    let sql = "ALTER TABLE wp_posts DROP COLUMN ping_status;
        ALTER TABLE wp_users DROP COLUMN user_url;
        RENAME TABLE wp_terms TO wp_terms_kept;";
    execute(&db, sql).await;
    hyscribe_db::cache::flush(&db);
    for query in &pages {
        assert!(route(&site, query).await.is_err(), "{query:?}");
    }
    execute(&db, "RENAME TABLE wp_terms_kept TO wp_terms;").await;
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
}
