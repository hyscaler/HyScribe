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
    let running = crate::extensions::request(&extended, false).unwrap();
    let extended = Arc::new(Site {
        running: Some(running),
        ..extended
    });
    let handle = Handle::current();
    let reading = extended.clone();
    let admin = tokio::task::spawn_blocking(move || {
        let reads = LoginReads::new(&reading, handle, now());
        Arc::new(Viewer::read(&reads, 1, Vec::new()))
    })
    .await
    .unwrap();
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
