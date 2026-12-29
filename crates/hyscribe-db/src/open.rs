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
        self.write.core.any(tables)
    }

    fn over(&self) -> bool {
        Instant::now() >= self.until
    }

    /// Runs `work` in the transaction and gives it back, or rolls it back
    /// once its time has passed, killing the statement `work` waits for.
    pub async fn run(self, work: impl AsyncFnOnce(&mut Write<'_>)) -> Option<Open> {
        self.run_until(None, work).await
    }

    /// As [`Open::run`], ending no later than `limit` if it is earlier than
    /// the transaction's own time.
    pub async fn run_until(
        self,
        limit: Option<Instant>,
        work: impl AsyncFnOnce(&mut Write<'_>),
    ) -> Option<Open> {
        let until = limit.map_or(self.until, |at| self.until.min(at));
        let mut open = self.before(until).await?;
        let ran = tokio::time::timeout_at(until, work(&mut open.write)).await;
        open.ran(ran.is_ok(), until).await
    }

    /// After work that `finished` in time or was cut off waiting on a
    /// statement, which is killed.
    async fn ran(self, finished: bool, until: Instant) -> Option<Open> {
        if !finished {
            kill(&self.write.writer.pool, self.id).await;
        }
        self.before(until).await
    }

    /// Itself while `until` has not passed; else rolled back, before anything
    /// more is sent in it.
    async fn before(self, until: Instant) -> Option<Open> {
        if Instant::now() >= until {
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
