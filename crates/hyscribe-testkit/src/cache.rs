// SPDX-License-Identifier: AGPL-3.0-or-later

//! Write-then-read checks of the object cache (ADR 0026): a read is
//! answered from the cache the second time, and a write path's commit makes
//! the next read see what it wrote.

use std::fmt::Debug;
use std::path::PathBuf;
use std::sync::Once;
use std::time::{Duration, Instant};

use hyscribe_db::Db;
use hyscribe_db::cache::{Settings, configure};

/// The settings tests run the object cache with: on, with `stamp`.
pub fn settings(stamp: Option<PathBuf>) -> Settings {
    Settings {
        on: true,
        bytes: 64 << 20,
        ttl: Duration::from_secs(3600),
        stamp,
        clock: Instant::now,
    }
}

/// Turns the object cache on for the process's sites, once.
pub fn on() {
    static ON: Once = Once::new();
    ON.call_once(|| configure(settings(None)));
}

/// What `read` answers, once its answer is known to come from the cache the
/// second time.
pub async fn cached<T: PartialEq + Debug>(db: &Db, read: &impl AsyncFn() -> T) -> T {
    on();
    let first = read().await;
    let hits = db.cache_stats().hits;
    let second = read().await;
    assert!(db.cache_stats().hits > hits, "the read was not cached");
    assert_eq!(first, second);
    first
}

/// What `read` answers before and after `write`, the first of them cached:
/// the second must show what the write path committed.
pub async fn through<T: PartialEq + Debug>(
    db: &Db,
    read: impl AsyncFn() -> T,
    write: impl Future,
) -> (T, T) {
    let before = cached(db, &read).await;
    write.await;
    (before, read().await)
}
