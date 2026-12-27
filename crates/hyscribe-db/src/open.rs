// SPDX-License-Identifier: AGPL-3.0-or-later

//! A transaction an extension opened in a page view (ADR 0025), held
//! between its host calls and ended at its time whatever it is doing.

use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;

use crate::cache::Tables;
use crate::statement::{connection_id, kill};
use crate::{DbError, Write, Writer, db_error};

/// An open transaction, rolled back when dropped.
pub struct Open {
    write: Write<'static>,
    /// Its connection at the server, whose statement is killed at its time.
    id: u64,
    until: Instant,
}

impl Open {
    /// Opens a transaction on a connection of `writer`'s that ends `time`
    /// from now.
    pub async fn begin(writer: Arc<Writer>, time: Duration) -> Result<Open, DbError> {
        Open::held(writer.begin_shared().await?, time).await
    }

    async fn held(mut write: Write<'static>, time: Duration) -> Result<Open, DbError> {
        let until = Instant::now() + time;
        let id = connection_id(write.tx.conn()).await.map_err(db_error);
        id.map(|id| Open { write, id, until })
    }

    /// When it ends.
    pub fn until(&self) -> Instant {
        self.until
    }

    /// Whether it wrote one of `tables`, whose rows are then read in it alone.
    pub fn wrote(&self, tables: Tables) -> bool {
        tables.tables().any(|table| self.write.core.contains(table))
    }

    fn over(&self) -> bool {
        Instant::now() >= self.until
    }

    /// Runs `work` in the transaction and gives it back, or rolls it back
    /// once its time has passed, killing the statement `work` waits for.
    pub async fn run(self, work: impl AsyncFnOnce(&mut Write<'_>)) -> Option<Open> {
        let mut open = self.in_time().await?;
        let ran = tokio::time::timeout_at(open.until, work(&mut open.write)).await;
        open.ran(ran.is_ok()).await
    }

    /// After work that `finished` in time or was cut off waiting on a
    /// statement, which is killed.
    async fn ran(self, finished: bool) -> Option<Open> {
        if !finished {
            kill(&self.write.writer.pool, self.id).await;
        }
        self.in_time().await
    }

    /// Itself while its time lasts; else rolled back, before anything more
    /// is sent in it.
    async fn in_time(self) -> Option<Open> {
        if self.over() {
            self.rollback().await;
            return None;
        }
        Some(self)
    }

    /// Commits the transaction; rolled back past its time, and when a
    /// statement of it failed the whole, as a deadlock does.
    pub async fn commit(self) -> Result<(), DbError> {
        let failed = match self.over() {
            true => Err(DbError("the transaction ran out of time".into())),
            false => self.write.failure(),
        };
        if failed.is_err() {
            self.rollback().await;
            return failed;
        }
        self.write.commit().await
    }

    /// Undoes the transaction, its locks gone when this returns.
    pub async fn rollback(self) {
        self.write.rollback().await;
    }
}

#[cfg(test)]
mod tests;
