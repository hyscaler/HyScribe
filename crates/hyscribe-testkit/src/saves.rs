// SPDX-License-Identifier: AGPL-3.0-or-later

//! The scratch databases of the tests whose requests really write.
//!
//! Each such test loads the install afresh into a database of its own for as
//! long as it runs, so writing tests run side by side, as many as the
//! server has databases (`reference/default-install/db.sh` makes
//! `wordpress_saves` and `wordpress_saves_2` to `wordpress_saves_8`). A test
//! takes one with `SAVES.lock().await`, keeps the guard, and asks [`name`]
//! for the database wherever it used to write `"wordpress_saves"`. A server
//! with only the first database, as an older container has, runs them one
//! at a time.
//!
//! A test that needs the whole process to itself takes [`Saves::alone`]
//! instead: it waits for every other holder, and none starts until it ends.
//!
//! The name is kept for the thread that holds the guard, which is the one
//! the test's own future runs on (`block_on` polls it there, also under the
//! multi-thread runtime); code a test spawns onto another task is handed
//! the name, not left to ask for it.

use std::cell::Cell;
use std::future::Future;
use std::sync::{Mutex, PoisonError};
use tokio::sync::{
    OnceCell, RwLock, RwLockReadGuard, RwLockWriteGuard, Semaphore, SemaphorePermit,
};

/// The scratch databases, the first the one every older test names.
pub const NAMES: [&str; 8] = [
    "wordpress_saves",
    "wordpress_saves_2",
    "wordpress_saves_3",
    "wordpress_saves_4",
    "wordpress_saves_5",
    "wordpress_saves_6",
    "wordpress_saves_7",
    "wordpress_saves_8",
];

thread_local! {
    /// The index in [`NAMES`] of the database the test of this thread holds.
    static CURRENT: Cell<usize> = const { Cell::new(0) };
}

/// The scratch database the current test holds, the first when it holds
/// none (a test that has [`Saves::alone`] holds the first).
pub fn name() -> &'static str {
    NAMES
        .get(CURRENT.get())
        .copied()
        .unwrap_or("wordpress_saves")
}

/// The pool of scratch databases: what a `static SAVES` is.
pub struct Saves {
    /// How many of [`NAMES`] the server has, known at the first lock.
    size: OnceCell<usize>,
    /// One permit for each database not held.
    free: Semaphore,
    /// The databases held, a bit each.
    taken: Mutex<u8>,
    /// Shared by the holders of a database, exclusive to a test alone.
    whole: RwLock<()>,
}

/// A scratch database held for a test, given back when it drops.
pub struct Held<'a> {
    saves: &'a Saves,
    index: usize,
    _permit: Option<SemaphorePermit<'a>>,
    _share: RwLockReadGuard<'a, ()>,
}

/// The whole process held for a test, which has the first database.
pub struct Alone<'a> {
    _whole: RwLockWriteGuard<'a, ()>,
}

impl Saves {
    /// An empty pool, which looks for its databases at the first lock.
    pub const fn new() -> Saves {
        Saves {
            size: OnceCell::const_new(),
            free: Semaphore::const_new(0),
            taken: Mutex::new(0),
            whole: RwLock::const_new(()),
        }
    }

    /// Takes a database nobody holds, waiting for one, and makes [`name`]
    /// answer with it for this thread until the guard drops.
    pub async fn lock(&self) -> Held<'_> {
        self.lock_of(count(&crate::fixture_database())).await
    }

    /// [`Saves::lock`] with `found` the number of databases the server has.
    async fn lock_of(&self, found: impl Future<Output = usize>) -> Held<'_> {
        let share = self.whole.read().await;
        self.size(found).await;
        let permit = self.free.acquire().await.ok();
        let index = {
            let mut taken = self.taken.lock().unwrap_or_else(PoisonError::into_inner);
            let index = (!*taken).trailing_zeros() as usize;
            *taken |= 1 << index;
            index
        };
        CURRENT.set(index);
        Held {
            saves: self,
            index,
            _permit: permit,
            _share: share,
        }
    }

    /// Waits until no test holds a database, and keeps every other away
    /// until the guard drops: for a test that changes what all share.
    pub async fn alone(&self) -> Alone<'_> {
        let whole = self.whole.write().await;
        CURRENT.set(0);
        Alone { _whole: whole }
    }

    /// The size of the pool, after asking for it once.
    async fn size(&self, found: impl Future<Output = usize>) -> usize {
        *self
            .size
            .get_or_init(|| async { self.start(found.await) })
            .await
    }

    /// Opens the pool over `found` databases, one at least.
    fn start(&self, found: usize) -> usize {
        let size = found.clamp(1, NAMES.len());
        if size < NAMES.len() {
            eprintln!(
                "hyscribe-testkit: {size} of {} scratch databases (wordpress_saves_2 and on) exist, so writing tests wait for each other; run reference/default-install/db.sh up again for all",
                NAMES.len()
            );
        }
        self.free.add_permits(size);
        size
    }
}

impl Default for Saves {
    fn default() -> Saves {
        Saves::new()
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        CURRENT.set(0);
        let mut taken = self
            .saves
            .taken
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *taken &= !(1 << self.index);
    }
}

impl Drop for Alone<'_> {
    fn drop(&mut self) {
        CURRENT.set(0);
    }
}

/// How many of [`NAMES`], from the first on without a gap, the account of
/// `db` can see on its server; none when it cannot be reached.
pub(crate) async fn count(db: &hyscribe_config::Database) -> usize {
    let listed = listed(db).await.unwrap_or_default();
    NAMES
        .iter()
        .take_while(|name| listed.iter().any(|seen| seen.as_str() == **name))
        .count()
}

async fn listed(db: &hyscribe_config::Database) -> Result<Vec<String>, sqlx::Error> {
    use sqlx::Connection;
    let mut conn = sqlx::MySqlConnection::connect_with(&crate::writes::options(db)).await?;
    sqlx::query_scalar("SELECT CAST(schema_name AS CHAR) FROM information_schema.schemata WHERE schema_name LIKE ?")
        .bind("wordpress\\_saves%")
        .fetch_all(&mut conn)
        .await
}

#[cfg(test)]
mod tests;
