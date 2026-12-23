// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

/// The holders at once have different databases, each is the name its own
/// thread asks for, and a database is free again when its guard drops.
#[tokio::test]
async fn holders_have_databases_of_their_own() {
    let saves = Saves::new();
    assert_eq!(name(), "wordpress_saves");
    let first = saves.lock_of(async { 3 }).await;
    assert_eq!(name(), "wordpress_saves");
    let second = saves.lock_of(async { 99 }).await;
    assert_eq!(name(), "wordpress_saves_2");
    let third = saves.lock_of(async { 0 }).await;
    assert_eq!(name(), "wordpress_saves_3");
    // A fourth waits for the first to end.
    let waiting = tokio::time::timeout(
        std::time::Duration::from_millis(50),
        saves.lock_of(async { 0 }),
    )
    .await;
    assert!(waiting.is_err());
    drop(first);
    assert_eq!(name(), "wordpress_saves");
    let again = saves.lock_of(async { 0 }).await;
    assert_eq!(name(), "wordpress_saves");
    drop((second, third, again));
}

/// A pool of one database gives it to one test at a time, and a pool never
/// has more than the names.
#[tokio::test]
async fn the_size_is_the_databases_found_between_one_and_the_names() {
    let one = Saves::new();
    assert_eq!(one.size(async { 0 }).await, 1);
    assert_eq!(one.size(async { 5 }).await, 1);
    let many = Saves::new();
    assert_eq!(many.size(async { 99 }).await, NAMES.len());
    assert_eq!(many.free.available_permits(), NAMES.len());
}

/// A test alone waits for the holders and keeps the others away.
#[tokio::test]
async fn a_test_alone_waits_for_the_holders_and_keeps_others_away() {
    let saves = Saves::default();
    let held = saves.lock_of(async { 2 }).await;
    let short = std::time::Duration::from_millis(50);
    assert!(tokio::time::timeout(short, saves.alone()).await.is_err());
    drop(held);
    let alone = saves.alone().await;
    assert_eq!(name(), "wordpress_saves");
    assert!(
        tokio::time::timeout(short, saves.lock_of(async { 2 }))
            .await
            .is_err()
    );
    drop(alone);
    drop(saves.lock_of(async { 2 }).await);
}

/// The databases the server has are counted from the first without a gap,
/// and a server out of reach has none.
#[tokio::test]
async fn the_databases_of_the_server_are_counted() {
    let found = count(&crate::fixture_database()).await;
    assert!((1..=NAMES.len()).contains(&found), "{found}");
    let unreachable = hyscribe_config::Database {
        port: 1,
        ..crate::fixture_database()
    };
    assert_eq!(count(&unreachable).await, 0);
}
