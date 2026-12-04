// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

/// A check's cache is its site's alone and ends with it: the run's setting
/// for the process comes back after.
#[tokio::test]
async fn a_check_turns_its_site_on_and_back() {
    let db = Db::connect(&crate::fixture_database()).await.unwrap();
    let before = db.cache_stats().on;
    let option = async || db.option("blogname").await.unwrap();
    assert!(cached(&db, &option).await.is_some());
    assert_eq!(db.cache_stats().on, before);
    let guard = on(&db).await;
    assert!(db.cache_stats().on);
    drop(guard);
    assert_eq!(db.cache_stats().on, before);
    // Without a stamp file there is no other process to hear of.
    db.refresh();
    let (was, now) = through(&db, option, async {}).await;
    assert_eq!(was, now);
    assert_eq!(db.cache_stats().on, before);
}
