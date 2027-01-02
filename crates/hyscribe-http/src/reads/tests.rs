// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::Arc;

use super::*;
use crate::tests::fixture_config;

/// A logged in user whose nonce's salts cannot be read fails the page, and
/// one whose account is gone is a visitor to the comment form.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_comment_form_read_fails_the_page() {
    let ok = hyscribe_db::Db::connect(&fixture_config()).await.unwrap();
    let site = Arc::new(Site::load(ok, None, None).await.unwrap());
    let viewer = crate::viewer::of_user(&site, 1).await;
    assert!(viewer.is_some());
    let mut site = Arc::into_inner(site).unwrap();
    let mut config = fixture_config();
    config.prefix = hyscribe_config::Prefix::new("missing_").unwrap();
    site.db = hyscribe_db::Db::connect(&config).await.unwrap();
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let mut reads = Reads::new(&site, handle.clone());
        reads.read_as(viewer.clone());
        let admin = User {
            id: 1,
            display_name: b"admin".to_vec(),
            ..User::default()
        };
        reads.users.borrow_mut().insert(1, Some(admin));
        assert_eq!(RenderSite::logged_in(&reads, 1), None);
        assert!(reads.finish().is_err());
        let mut gone = Reads::new(&site, handle);
        gone.read_as(viewer);
        gone.users.borrow_mut().insert(1, None);
        assert_eq!(RenderSite::logged_in(&gone, 1), None);
        assert!(gone.finish().is_ok());
    })
    .await
    .unwrap();
}

/// Every read of a request's registered templates shares the one list.
#[tokio::test(flavor = "multi_thread")]
async fn registered_templates_are_shared_within_a_request() {
    let db = hyscribe_db::Db::connect(&fixture_config()).await.unwrap();
    let site = Site::load(db, None, None).await.unwrap();
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let reads = Reads::new(&site, handle);
        let first = RenderSite::registered_templates(&reads);
        let second = RenderSite::registered_templates(&reads);
        assert!(Arc::ptr_eq(&first, &second));
        assert!(reads.finish().is_ok());
    })
    .await
    .unwrap();
}

/// A list's posts come with their meta and terms: reading them asks nothing
/// more and answers what a read of each answers.
#[tokio::test(flavor = "multi_thread")]
async fn a_query_primes_its_posts_meta_and_terms() {
    let db = hyscribe_db::Db::connect(&fixture_config()).await.unwrap();
    let site = Arc::new(Site::load(db, None, None).await.unwrap());
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let reads = Reads::new(&site, handle);
        let query = PostQuery {
            post_types: vec!["post".into(), "page".into()],
            limit: 10,
            ..PostQuery::default()
        };
        let posts = RenderSite::query(&reads, &query);
        assert_eq!(posts.len(), 2);
        let primed = site.waits.load(std::sync::atomic::Ordering::Relaxed);
        for post in &posts {
            let one = reads.wait(site.db.post_terms(post.id, "category"));
            assert_eq!(RenderSite::post_terms(&reads, post.id, "category"), one);
            assert!(RenderSite::post_terms(&reads, post.id, "pa_colour").is_empty());
            let one = reads.wait(site.db.post_meta(post.id, "_wp_page_template"));
            assert_eq!(
                RenderSite::post_meta(&reads, post.id, "_wp_page_template"),
                one
            );
            assert_eq!(
                RenderSite::post_meta(&reads, post.id, "_thumbnail_id"),
                None
            );
            assert_eq!(RenderSite::post(&reads, post.id).as_ref(), Some(post));
        }
        // Only the reads of each post the test made itself.
        assert_eq!(
            site.waits.load(std::sync::atomic::Ordering::Relaxed),
            primed + 4
        );
        RenderSite::query(&reads, &query);
        assert_eq!(
            site.waits.load(std::sync::atomic::Ordering::Relaxed),
            primed + 5
        );
        assert_eq!(reads.primed_meta(4, "_thumbnail_id"), None);
        assert!(reads.finish().is_ok());
    })
    .await
    .unwrap();
}

/// `query_found` returns a search's posts and total while priming their meta
/// and terms and keeping the posts for later reads.
#[tokio::test(flavor = "multi_thread")]
async fn query_found_primes_its_posts() {
    let db = hyscribe_db::Db::connect(&fixture_config()).await.unwrap();
    let site = Arc::new(Site::load(db, None, None).await.unwrap());
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let reads = Reads::new(&site, handle);
        let query = PostQuery {
            post_types: vec!["post".into(), "page".into()],
            search: vec!["hello".into()],
            sentence: "hello".into(),
            search_count: 1,
            limit: 10,
            ..PostQuery::default()
        };
        let (posts, found) = RenderSite::query_found(&reads, &query);
        assert_eq!((posts.len(), found), (1, 1));
        let post = &posts[0];
        let primed = site.waits.load(std::sync::atomic::Ordering::Relaxed);
        assert_eq!(RenderSite::post(&reads, post.id).as_ref(), Some(post));
        let terms = RenderSite::post_terms(&reads, post.id, "category");
        assert_eq!(terms.len(), 1);
        let meta = RenderSite::post_meta(&reads, post.id, "_thumbnail_id");
        assert_eq!(meta, None);
        let waited = site.waits.load(std::sync::atomic::Ordering::Relaxed);
        assert_eq!(waited, primed);
        assert!(reads.finish().is_ok());
    })
    .await
    .unwrap();
}

/// In hs-admin the mods stored under the theme's name are read as they are
/// when the write that moves them fails, and that is no read's error.
#[tokio::test(flavor = "multi_thread")]
async fn old_mods_that_cannot_be_moved_are_still_read() {
    let db = hyscribe_db::Db::connect(&fixture_config()).await.unwrap();
    let mut site = Site::load(db, None, None).await.unwrap();
    let options = Arc::make_mut(&mut site.options);
    options.insert("current_theme".into(), b"Old".to_vec());
    let stored = b"a:1:{s:1:\"a\";i:1;}".to_vec();
    options.insert("mods_Old".into(), stored.clone());
    let mut missing = fixture_config();
    missing.prefix = hyscribe_config::Prefix::new("missing_").unwrap();
    let writer = hyscribe_db::Writer::open(&missing, hyscribe_config::Mode::Primary).await;
    site.writer = Some(Arc::new(writer.unwrap().unwrap()));
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let reads = Reads::new(&site, handle);
        let mods = reads.mods("hyscribe-none", true);
        assert_eq!(mods.get_str("a"), Some(&Value::Int(1)));
        assert_eq!(reads.mods("hyscribe-none", true), mods);
        assert!(reads.finish().is_ok());
        assert_eq!(site.options.get("mods_Old"), Some(&stored));
    })
    .await
    .unwrap();
}

/// The Additional CSS post is the one the theme's mod names while it is
/// there, none when the mod says so without asking the database, else the
/// newest `custom_css` post named for the theme.
#[tokio::test(flavor = "multi_thread")]
async fn the_additional_css_post_follows_the_mod() {
    let db = hyscribe_db::Db::connect(&fixture_config()).await.unwrap();
    let mut site = Site::load(db, None, None).await.unwrap();
    let mods = |id: &str| format!("a:1:{{s:18:\"custom_css_post_id\";i:{id};}}").into_bytes();
    let options = Arc::make_mut(&mut site.options);
    options.insert("theme_mods_one".into(), mods("1"));
    options.insert("theme_mods_none".into(), mods("-1"));
    let site = Arc::new(site);
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let reads = Reads::new(&site, handle);
        let waits = || site.waits.load(std::sync::atomic::Ordering::Relaxed);
        assert!(!RenderSite::custom_css_post(&reads, "one").is_empty());
        let before = waits();
        assert!(RenderSite::custom_css_post(&reads, "none").is_empty());
        assert_eq!(waits(), before);
        assert!(RenderSite::custom_css_post(&reads, "unset").is_empty());
        assert!(waits() > before);
        let query = custom_css_query("Twenty Twenty-Five");
        assert_eq!(query.post_types, ["custom_css"]);
        assert_eq!(query.names, ["twenty-twenty-five"]);
        assert_eq!(query.limit, 1);
        let statuses: Vec<&str> = query.statuses.iter().map(|s| s.status.as_str()).collect();
        assert_eq!(statuses.len(), 8);
        assert!(statuses.contains(&"trash") && statuses.contains(&"auto-draft"));
    })
    .await
    .unwrap();
}

/// Only a viewer who may manage options does, and a request with no theme
/// running supports no html5 kind.
#[tokio::test(flavor = "multi_thread")]
async fn the_widgets_ask_who_manages_options_and_what_html5_the_theme_has() {
    let db = hyscribe_db::Db::connect(&fixture_config()).await.unwrap();
    let site = Arc::new(Site::load(db, None, None).await.unwrap());
    let admin = crate::viewer::of_user(&site, 1).await;
    assert!(admin.is_some());
    let site = Arc::into_inner(site).unwrap();
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let mut reads = Reads::new(&site, handle.clone());
        assert!(!RenderSite::can_manage_options(&reads));
        reads.read_as(admin);
        assert!(RenderSite::can_manage_options(&reads));
        assert!(!RenderSite::html5_supports(&reads, "navigation-widgets"));
        assert!(reads.finish().is_ok());
    })
    .await
    .unwrap();
}

/// The html5 kinds and the other sites of the scripts in the queue are those
/// of the theme the page is read with.
#[tokio::test(flavor = "multi_thread")]
async fn the_theme_s_kinds_and_hosts_are_read() {
    use hyscribe_ext::{Asset, AssetKind, ThemeCall};
    use hyscribe_phpser::Key;
    let db = hyscribe_db::Db::connect(&fixture_config()).await.unwrap();
    let site = Site::load(db, None, None).await.unwrap();
    let theme = crate::extensions::Theme::new(false);
    theme.classic();
    let list = Value::Array(vec![(
        Key::Int(0),
        Value::String(b"navigation-widgets".to_vec()),
    )]);
    theme
        .answer(&ThemeCall::AddSupport("html5".into(), vec![list]))
        .unwrap();
    let far = Asset {
        kind: AssetKind::Script,
        handle: "far".into(),
        src: "https://cdn.example.com/a.js".into(),
        deps: Vec::new(),
        version: None,
        placement: "true".into(),
    };
    theme
        .register_remote_asset("plug", &far, true, false)
        .unwrap();
    theme.enqueue(AssetKind::Script, "far").unwrap();
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let mut reads = Reads::new(&site, handle);
        assert!(RenderSite::extension_hosts(&reads).is_empty());
        reads.with_theme(&theme);
        assert!(RenderSite::html5_supports(&reads, "navigation-widgets"));
        assert_eq!(RenderSite::extension_hosts(&reads), [b"cdn.example.com"]);
    })
    .await
    .unwrap();
}

/// Past the request's time a read asks the database nothing, rendering
/// stops and the page fails, so that nothing cut short is served or cached.
#[tokio::test(flavor = "multi_thread")]
async fn reads_stop_with_the_request() {
    let db = hyscribe_db::Db::connect(&fixture_config()).await.unwrap();
    let site = Site::load(db, None, None).await.unwrap();
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let mut reads = Reads::new(&site, handle);
        assert!(RenderSite::post(&reads, 1).is_some());
        reads.wait_until(site.deadline());
        assert!(!RenderSite::out_of_time(&reads));
        assert!(RenderSite::post(&reads, 2).is_some());
        assert!(!reads.met_error());
        let asked = site.waits.load(std::sync::atomic::Ordering::Relaxed);
        reads.wait_until(Instant::now());
        assert!(reads.met_error());
        assert!(RenderSite::post(&reads, 3).is_none());
        assert_eq!(site.waits.load(std::sync::atomic::Ordering::Relaxed), asked);
        assert!(RenderSite::out_of_time(&reads));
        let failed = reads.finish().unwrap_err();
        assert_eq!(failed.to_string(), "the request ran out of time");
    })
    .await
    .unwrap();
}

/// The active theme's html5 kinds are supported, and no other.
#[tokio::test(flavor = "multi_thread")]
async fn the_active_theme_s_html5_kinds_are_supported() {
    let active = "active_plugins=a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}";
    let site = crate::tests::classic::site_on(&fixture_config(), active).await;
    let dir = tempfile::tempdir().unwrap();
    crate::extensions::tests::install(dir.path());
    let site = Arc::into_inner(site).unwrap();
    let mut site = site.with_extensions(dir.path(), dir.path());
    site.running = crate::extensions::request(&site, "/");
    assert!(site.running.is_some());
    let handle = Handle::current();
    let shown = tokio::task::spawn_blocking(move || {
        let reads = Reads::new(&site, handle);
        ["navigation-widgets", "script"].map(|kind| RenderSite::html5_supports(&reads, kind))
    });
    assert_eq!(shown.await.unwrap(), [false, true]);
}

/// An error met outside a read fails the page as a read's does.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_answer_fails_the_page() {
    let site = crate::tests::oracle_site().await;
    let reads = Reads::new(&site, Handle::current());
    reads.fail(DbError::out_of_time());
    assert!(reads.met_error());
    assert!(reads.finish().is_err());
}

/// What a page read of a term or a post names it above another too, without
/// asking the database again.
#[tokio::test(flavor = "multi_thread")]
async fn what_the_page_read_is_not_read_again_above_another() {
    let db = hyscribe_db::Db::connect(&fixture_config()).await.unwrap();
    let site = Site::load(db, None, None).await.unwrap();
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let reads = Reads::new(&site, handle);
        let term = RenderSite::term(&reads, 1, "category").unwrap();
        let page = RenderSite::post(&reads, 2).unwrap();
        assert!(RenderSite::post(&reads, 999).is_none());
        let waits = || site.waits.load(std::sync::atomic::Ordering::Relaxed);
        let asked = waits();
        for (id, taxonomy, name) in [(1, Some("category"), term.slug), (2, None, page.name)] {
            let above = RenderSite::above(&reads, id, taxonomy);
            let above: Vec<_> = above
                .into_iter()
                .map(|a| (a.id, a.name, a.parent))
                .collect();
            assert_eq!(above, [(id, name, 0)]);
        }
        assert!(RenderSite::above(&reads, 999, None).is_empty());
        assert_eq!(waits(), asked);
        assert!(RenderSite::above(&reads, 1, Some("post_tag")).is_empty());
        assert_eq!(waits(), asked + 1);
    })
    .await
    .unwrap();
}

/// The page reads through the connection its extensions' calls keep for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_reads_what_its_request_keeps() {
    use sqlx::ConnectOptions;
    let _saves = crate::admin::tests::SAVES.lock().await;
    let config = crate::extensions::tests::content_reads("DO 0").await;
    let active = "active_plugins=a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}";
    let site = crate::tests::classic::site_on(&config, active).await;
    let dir = tempfile::tempdir().unwrap();
    crate::extensions::tests::install(dir.path());
    let site = Arc::into_inner(site).unwrap();
    let site = site.with_extensions(dir.path(), dir.path());
    let running = crate::extensions::request(&site, "/").unwrap();
    let kept = running.db.post(2).await.unwrap().unwrap().title;
    // Written past the core, so nothing tells the request.
    let at = sqlx::mysql::MySqlConnectOptions::new()
        .host(&config.host)
        .port(config.port)
        .username(&config.user)
        .password(config.password.expose())
        .database(&config.name);
    let mut conn = at.connect().await.unwrap();
    sqlx::raw_sql("UPDATE wp_posts SET post_title = 'Other' WHERE ID = 2")
        .execute(&mut conn)
        .await
        .unwrap();
    let title = "SELECT post_title FROM wp_posts WHERE ID = 2";
    let title: String = sqlx::query_scalar(title)
        .fetch_one(&mut conn)
        .await
        .unwrap();
    assert_eq!(title, "Other");
    let page = crate::run_by(site, &running).await;
    assert_eq!(page.db.post(2).await.unwrap().unwrap().title, kept);
}

/// The size of an image in the uploads folder is read from its file: none
/// without uploads, for a missing file or for a name that is not text.
#[tokio::test(flavor = "multi_thread")]
async fn an_upload_image_size_is_that_of_its_file() {
    let db = hyscribe_db::Db::connect(&fixture_config()).await.unwrap();
    let mut site = Site::load(db, None, None).await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let small = format!(
        "{}/../hyscribe-image/tests/corpus/small.jpg",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::copy(small, dir.path().join("a.jpg")).unwrap();
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let reads = Reads::new(&site, handle.clone());
        assert_eq!(RenderSite::upload_image_size(&reads, b"a.jpg"), None);
        assert!(reads.finish().is_ok());
        let limits = hyscribe_config::ImageLimits::default();
        site.uploads = Some(Arc::new(crate::Uploads::new(
            dir.path().into(),
            1 << 20,
            limits,
        )));
        let reads = Reads::new(&site, handle);
        assert_eq!(
            RenderSite::upload_image_size(&reads, b"a.jpg"),
            Some((120, 90))
        );
        assert_eq!(RenderSite::upload_image_size(&reads, b"missing.jpg"), None);
        assert_eq!(RenderSite::upload_image_size(&reads, b"\xFF.jpg"), None);
        assert!(reads.finish().is_ok());
    })
    .await
    .unwrap();
}

/// The options query includes site_icon even with autoload off. Neither
/// an absent row nor a zero asks the database anything else.
#[tokio::test]
async fn an_unset_site_icon_costs_no_read() {
    let db = hyscribe_db::Db::connect(&fixture_config()).await.unwrap();
    let mut site = Site::load(db, None, None).await.unwrap();
    for icon in [None, Some(b"0".to_vec())] {
        Arc::make_mut(&mut site.options).remove("site_icon");
        if let Some(icon) = icon {
            Arc::make_mut(&mut site.options).insert("site_icon".into(), icon);
        }
        let reads = Reads::new(&site, Handle::current());
        let before = site.waits.load(std::sync::atomic::Ordering::Relaxed);
        assert!(
            hyscribe_render::head::favicon_url(&reads)
                .ends_with(b"/wp-includes/images/w-logo-gray-white-bg.png")
        );
        assert_eq!(
            site.waits.load(std::sync::atomic::Ordering::Relaxed),
            before
        );
    }
}
