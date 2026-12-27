// SPDX-License-Identifier: AGPL-3.0-or-later

//! A request's reads while an extension holds a transaction open (ADR
//! 0025): one of a table the transaction wrote is made in it, as on PHP's
//! one connection. Its rows are nobody else's before the commit, so they
//! are neither answered from the object cache nor kept in it.

use std::cell::RefCell;
use std::marker::PhantomData;
use std::sync::Arc;

use tokio::sync::Mutex;

use crate::cache::{Table, Tables, readable};
use crate::record::Record;
use crate::{Db, DbError, Open, Prefix, Sql, kept::Kept};

/// Where a request keeps its open transaction between the calls on it.
pub trait Holder: Send + Sync {
    /// Whether the transaction wrote one of `tables`, or is lost.
    fn wrote(&self, tables: Tables) -> bool;
    /// The transaction, for one read: none once it is lost.
    fn take(&self) -> Option<Open>;
    /// Keeps the transaction again: `None` when its time ended it.
    fn give(&self, open: Option<Open>);
}

#[derive(Clone)]
pub(crate) struct Inside {
    holder: Arc<dyn Holder>,
    /// Reads joined in one future wait for each other here.
    turn: Arc<Mutex<()>>,
}

thread_local! {
    static INSIDE: RefCell<Option<Inside>> = const { RefCell::new(None) };
}

/// Makes this thread's reads look into a transaction until dropped, there.
pub struct Within {
    before: Option<Inside>,
    /// Not to be sent: it restores what its own thread had.
    here: PhantomData<*const ()>,
}

impl Within {
    /// The reads of this thread, for one host call, in what `holder` keeps.
    pub fn new(holder: Arc<dyn Holder>) -> Within {
        let inside = Inside {
            holder,
            turn: Arc::default(),
        };
        Within {
            before: INSIDE.replace(Some(inside)),
            here: PhantomData,
        }
    }
}

impl Drop for Within {
    fn drop(&mut self) {
        INSIDE.set(self.before.take());
    }
}

/// The open transaction, when it wrote one of `tables`.
fn of(tables: impl FnOnce() -> Tables) -> Option<Inside> {
    let inside = INSIDE.with_borrow(Clone::clone)?;
    inside.holder.wrote(tables()).then_some(inside)
}

/// The open transaction, when it wrote a table `sql` reads.
pub(crate) fn reading(sql: &Sql) -> Option<Inside> {
    of(|| readable(&sql.text, &sql.binds).unwrap_or(Tables::ALL))
}

impl Db {
    /// What the request keeps of `table`, which an open transaction that
    /// wrote it does not read.
    pub(crate) fn kept_of(&self, table: Table) -> Option<&Arc<Kept>> {
        let kept = self.kept.as_ref();
        kept.filter(|_| of(|| Tables::NONE.with(table)).is_none())
    }
}

impl Inside {
    /// The rows `sql` selects in the transaction.
    pub(crate) async fn rows(&self, sql: Sql, prefix: &Prefix) -> Result<Vec<Record>, DbError> {
        let _turn = self.turn.lock().await;
        let lost = || DbError("the transaction ran out of time and was rolled back".into());
        let open = self.holder.take().ok_or_else(lost)?;
        let mut rows = Err(lost());
        let left = open.run(async |write| rows = write.rows(sql.query(prefix)).await);
        self.holder.give(left.await);
        rows
    }
}

#[cfg(test)]
mod tests;
