// SPDX-License-Identifier: AGPL-3.0-or-later

//! Write-then-read checks of the object cache (ADR 0026): a read is
//! answered from the cache the second time, and a write path's commit makes
//! the next read see what it wrote.

use std::fmt::Debug;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use hyscribe_db::Db;
use hyscribe_db::cache::Settings;
use tokio::sync::{Mutex, MutexGuard};

/// The settings tests run the object cache with: on, with `stamp`.
pub fn settings(stamp: Option<PathBuf>) -> Settings {
    Settings {
        on: true,
        bytes: 64 << 20,
        ttl: Duration::from_secs(3600),
        stamp,
        track_commits: true,
        clock: Instant::now,
        wall: std::time::SystemTime::now,
    }
}

/// The checks take turns, so one's site never runs cached for another.
static TURN: Mutex<()> = Mutex::const_new(());

/// The object cache on for `db`'s site alone while it lives, then back to
/// the process's settings, so an uncached run stays uncached.
pub struct On<'a> {
    db: &'a Db,
    _turn: MutexGuard<'static, ()>,
}

impl Drop for On<'_> {
    fn drop(&mut self) {
        self.db.configure_cache(None);
    }
}

/// Turns the object cache on for `db`'s site until the guard is dropped.
pub async fn on(db: &Db) -> On<'_> {
    let turn = TURN.lock().await;
    db.configure_cache(Some(settings(None)));
    On { db, _turn: turn }
}

/// What `read` answers, once its answer is known to come from the cache the
/// second time.
pub async fn cached<T: PartialEq + Debug>(db: &Db, read: &impl AsyncFn() -> T) -> T {
    let _on = on(db).await;
    twice(db, read).await
}

/// What `read` answers, read twice with the cache on, the second time from it.
async fn twice<T: PartialEq + Debug>(db: &Db, read: &impl AsyncFn() -> T) -> T {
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
    let _on = on(db).await;
    let before = twice(db, &read).await;
    write.await;
    (before, read().await)
}

#[cfg(test)]
mod tests;
