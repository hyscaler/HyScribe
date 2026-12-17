// SPDX-License-Identifier: AGPL-3.0-or-later

//! A transaction an extension opened in a page view (ADR 0025), held
//! between its host calls: an action that ends at its time whatever it is
//! doing, so its locks and its connection are never kept from others longer.

use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;

use crate::statement::kill;
use crate::{DbError, Write, Writer};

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
        let mut write = writer.begin_shared().await?;
        let until = Instant::now() + time;
        let id = sqlx::query_scalar("SELECT CONNECTION_ID()");
        // A connection that fails here fails the next statement too.
        let id = id.fetch_one(&mut *write.tx).await.unwrap_or_default();
        Ok(Open { write, id, until })
    }

    /// When it ends.
    pub fn until(&self) -> Instant {
        self.until
    }

    /// Runs `work` in the transaction and gives it back, or rolls it back
    /// once its time has passed, killing the statement `work` waits for.
    pub async fn run(mut self, work: impl AsyncFnOnce(&mut Write<'_>)) -> Option<Open> {
        let ran = tokio::time::timeout_at(self.until, work(&mut self.write)).await;
        if ran.is_err() {
            kill(&self.write.writer.pool, self.id).await;
        }
        if ran.is_err() || Instant::now() >= self.until {
            self.rollback().await;
            return None;
        }
        Some(self)
    }

    /// Commits the transaction; rolled back when a statement of it failed
    /// the whole, as a deadlock does.
    pub async fn commit(self) -> Result<(), DbError> {
        let failed = self.write.failure();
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
