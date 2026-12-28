// SPDX-License-Identifier: AGPL-3.0-or-later

//! A request's reads while an extension holds a transaction open, or while
//! its callbacks answer a write's action (ADR 0025): one of a table the
//! transaction wrote is made in it, as on PHP's one connection. Its rows are
//! nobody else's before the commit, so they are neither answered from the
//! object cache nor kept in it.

use std::cell::RefCell;
use std::future::Future;
use std::marker::PhantomData;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU16, Ordering};

use tokio::sync::{Mutex, mpsc, oneshot};

use crate::cache::{Table, Tables, readable};
use crate::record::Record;
use crate::write::Query;
use crate::{Db, DbError, Open, Prefix, Sql, Write, kept::Kept};

/// Where a request keeps its open transaction between the calls on it.
pub trait Holder: Send + Sync {
    /// Whether the transaction wrote one of `tables`, or is lost.
    fn wrote(&self, tables: Tables) -> bool;
    /// The transaction, for one read: none once it is lost.
    fn take(&self) -> Option<Open>;
    /// Keeps the transaction again: `None` when its time ended it.
    fn give(&self, open: Option<Open>);
}

/// Database work another thread runs in the write it holds.
pub type Job =
    Box<dyn for<'a, 'w> FnOnce(&'a mut Write<'w>) -> Pin<Box<dyn Future<Output = ()> + 'a>> + Send>;

/// The core tables a transaction wrote, as it writes them.
#[derive(Clone, Default)]
pub struct Wrote(Arc<AtomicU16>);

impl Wrote {
    pub(crate) fn add(&self, tables: Tables) {
        self.0.fetch_or(tables.bits(), Ordering::Relaxed);
    }

    pub(crate) fn any(&self, tables: Tables) -> bool {
        self.0.load(Ordering::Relaxed) & tables.bits() != 0
    }
}

#[derive(Clone)]
pub(crate) enum Inside {
    /// A transaction kept between calls; reads joined in one future wait
    /// for each other's turn.
    Open(Arc<dyn Holder>, Arc<Mutex<()>>),
    /// A write whose own task runs what is sent to it.
    Action(mpsc::Sender<Job>, Wrote),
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
        Within::entered(Inside::Open(holder, Arc::default()))
    }

    /// The reads of this thread in the write that runs `jobs`, once it
    /// `wrote` their tables.
    pub fn action(jobs: mpsc::Sender<Job>, wrote: Wrote) -> Within {
        Within::entered(Inside::Action(jobs, wrote))
    }

    fn entered(inside: Inside) -> Within {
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
    let wrote = match &inside {
        Inside::Open(holder, _) => holder.wrote(tables()),
        Inside::Action(_, wrote) => wrote.any(tables()),
    };
    wrote.then_some(inside)
}

/// Whether this thread's reads of `table` look into an open transaction, so
/// what they find is not to be kept.
pub fn reads_inside(table: Table) -> bool {
    of(|| Tables::NONE.with(table)).is_some()
}

/// The open transaction, when it wrote a table `sql` reads.
pub(crate) fn reading(sql: &Sql) -> Option<Inside> {
    of(|| readable(&sql.text, &sql.binds).unwrap_or(Tables::ALL))
}

impl Db {
    /// What the request keeps of `tables`: not read by an open transaction
    /// that wrote one, nor while a commit to one may still land.
    pub(crate) fn kept_of(&self, tables: &[Table]) -> Option<&Arc<Kept>> {
        let kept = self.kept.as_ref()?;
        let tables = Tables::of(tables);
        if of(|| tables).is_some() {
            return None;
        }
        // Another process may have written.
        self.site.refresh();
        (!self.site.waiting(tables)).then_some(kept)
    }
}

impl Inside {
    /// The rows `sql` selects in the transaction.
    pub(crate) async fn rows(&self, sql: Sql, prefix: &Prefix) -> Result<Vec<Record>, DbError> {
        let (holder, turn) = match self {
            Inside::Open(holder, turn) => (holder, turn),
            Inside::Action(jobs, _) => return asked(jobs, sql.query(prefix)).await,
        };
        let _turn = turn.lock().await;
        let lost = || DbError("the transaction ran out of time and was rolled back".into());
        let open = holder.take().ok_or_else(lost)?;
        let mut rows = Err(lost());
        let left = open.run(async |write| rows = write.rows(sql.query(prefix)).await);
        holder.give(left.await);
        rows
    }
}

/// The rows `query` selects in the write that runs `jobs`.
async fn asked(jobs: &mpsc::Sender<Job>, query: Query) -> Result<Vec<Record>, DbError> {
    let (answer, rows) = oneshot::channel();
    let job: Job = Box::new(move |write| {
        Box::pin(async move {
            // A reader that no longer waits takes no answer.
            let _ = answer.send(write.rows(query).await);
        })
    });
    // A job not taken is dropped, and its answer with it.
    let _ = jobs.send(job).await;
    let ended = |_| DbError("the write whose action is answered has ended".into());
    rows.await.map_err(ended)?
}

#[cfg(test)]
mod tests;
