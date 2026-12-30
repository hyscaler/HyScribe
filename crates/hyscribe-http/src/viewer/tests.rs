// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::admin::tests::SAVES;
use crate::tests::private_views::site;

/// A post of a status an extension registered is shown to nobody, the
/// administrator included, whatever its arguments say; a status nothing
/// registered is shown to who may edit the post, as PHP shows it.
#[tokio::test(flavor = "multi_thread")]
async fn a_status_an_extension_registered_shows_a_post_to_nobody() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let active = "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';";
    crate::tests::private_views::execute(&db, active).await;
    hyscribe_db::cache::flush(&db);
    let plugins = dir.path().join("plugins");
    crate::extensions::tests::install(&plugins);
    let plain = site(&db, dir.path(), "").await;
    let extended = Arc::into_inner(plain)
        .unwrap()
        .with_extensions(&plugins, &plugins);
    let running = crate::extensions::request(&extended, "/").unwrap();
    let extended = Arc::new(Site {
        running: Some(running),
        ..extended
    });
    let handle = Handle::current();
    let reading = extended.clone();
    let (admin, nobody) = tokio::task::spawn_blocking(move || {
        let reads = LoginReads::new(&reading, handle.clone(), now());
        let admin = Arc::new(Viewer::read(&reads, 1, Vec::new()));
        let nobody = Viewer::read(&reads, 99_999, Vec::new());
        // The links `wp_register()` and `wp_logout_url()` take: the admin
        // for who may read, and none for a user with no capabilities.
        let site = |viewer: &Viewer| viewer.logged_in(&reading, handle.clone(), Vec::new(), 1);
        let (member, stranger) = (site(&admin).unwrap(), site(&nobody).unwrap());
        assert!(member.read && !stranger.read);
        assert!(admin.seen.read && !nobody.seen.read);
        assert!(member.admin.ends_with(b"/hs-admin/"), "{:?}", member.admin);
        assert!(!member.logout_nonce.is_empty());
        (admin, nobody)
    })
    .await
    .unwrap();
    drop(nobody);
    let post = |status: &str| Post {
        id: 1,
        status: status.into(),
        ..Post::default()
    };
    let shown = |status: &'static str, viewer: Option<&Arc<Viewer>>| {
        let (site, post) = (extended.clone(), post(status));
        let viewer = viewer.cloned();
        async move { seen(&site, viewer.as_ref(), &post).await }
    };
    for status in ["ext_hold", "ext_closed"] {
        assert_eq!(shown(status, Some(&admin)).await, Seen::Hidden, "{status}");
        assert_eq!(shown(status, None).await, Seen::Hidden, "{status}");
    }
    assert_eq!(shown("ext_other", Some(&admin)).await, Seen::Shown);
    assert_eq!(shown("draft", Some(&admin)).await, Seen::Preview);
    assert_eq!(shown("publish", None).await, Seen::Shown);
}

/// A request to a route of an extension leaves nothing behind once it is
/// answered: the site it was served by, a copy for the request, is freed.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_to_an_extension_s_route_leaves_no_site_behind() {
    use tower::ServiceExt;
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let active = "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';";
    crate::tests::private_views::execute(&db, active).await;
    hyscribe_db::cache::flush(&db);
    let plugins = dir.path().join("plugins");
    crate::extensions::tests::install(&plugins);
    let plain = site(&db, dir.path(), "").await;
    let runtime = Arc::new(hyscribe_ext::Runtime::new(&plugins, &plugins));
    let extended = Arc::new(Site {
        extensions: Some(Arc::clone(&runtime)),
        ..Arc::into_inner(plain).unwrap()
    });
    for path in ["/", "/?rest_route=/ext/v1/items"] {
        let request = axum::http::Request::builder()
            .uri(path)
            .header("host", "127.0.0.1:8081")
            .body(axum::body::Body::empty())
            .unwrap();
        let live = crate::live(Arc::clone(&extended));
        let answer = live.oneshot(request).await.unwrap();
        assert_eq!(answer.status(), 200, "{path}");
        drop(answer);
        // The site's own and this test's; the request's work after its
        // answer may take a moment.
        for _ in 0..100 {
            if Arc::strong_count(&runtime) == 2 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert_eq!(Arc::strong_count(&runtime), 2, "{path}");
    }
}
