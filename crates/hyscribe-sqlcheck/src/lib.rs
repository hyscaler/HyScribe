// SPDX-License-Identifier: AGPL-3.0-or-later

//! The SQL checker of extension database access (ADR 0025). An extension's
//! statement is parsed with `sqlparser`'s MySQL dialect, checked against an
//! allowlist of node types and functions and against the extension's
//! `[database]` grants, and printed again by HyScribe's own printer in a
//! closed alphabet with every string literal bound. The printed text must
//! parse back to the checked tree, or the statement is refused.
//!
//! No I/O: the host runs a [`CheckedStatement`]'s text with its parameters.

mod check;
mod lex;
mod prepare;

use std::collections::BTreeSet;
use std::panic::AssertUnwindSafe;
use std::sync::OnceLock;
use std::sync::mpsc::{SyncSender, sync_channel};

use sqlparser::ast::Statement;

pub use hyscribe_phpser::{Float, Value};
pub use prepare::{Prepared, prepare};

/// The largest statement text, in bytes.
pub const MAX_TEXT: usize = 256 * 1024;
/// The largest total size of a statement's values, in bytes.
pub const MAX_VALUES: usize = 16 * 1024 * 1024;

/// Core tables an extension may read whole when granted, and what reading
/// one shows, for the Plugins screen; it writes them in a later round.
pub const WHOLE_CORE: [(&str, &str); 6] = [
    ("posts", "every post, drafts and private posts included"),
    ("comments", "every comment, held and spam ones included"),
    ("terms", "every category, tag and other term"),
    ("term_taxonomy", "which taxonomy each term is of"),
    ("term_relationships", "which terms each post has"),
    ("links", "the link manager's links"),
];

/// Core tables whose rows other grants govern (ADR 0025's row scopes, a
/// later round), and multisite's network tables: refused whatever the grants.
pub const SCOPED_CORE: [&str; 13] = [
    "options",
    "postmeta",
    "termmeta",
    "commentmeta",
    "users",
    "usermeta",
    "blogs",
    "blogmeta",
    "site",
    "sitemeta",
    "signups",
    "registration_log",
    "blog_versions",
];

/// Columns of the whole core tables readable only with `[database] personal`,
/// with their tables: commenters' addresses and browsers, posts' passwords.
pub const PERSONAL: [(&str, &str); 4] = [
    ("comments", "comment_author_email"),
    ("comments", "comment_author_IP"),
    ("comments", "comment_agent"),
    ("posts", "post_password"),
];

/// What a statement is checked against: the site's table prefix and the
/// extension's `[database]` grant (`hyscribe_ext::Tables`), table names
/// without the prefix.
#[derive(Clone, Copy, Debug)]
pub struct Policy<'a> {
    /// The site's table prefix.
    pub prefix: &'a str,
    /// Tables it creates and owns: read, written and truncated.
    pub own: &'a BTreeSet<String>,
    /// Tables it only reads.
    pub read: &'a BTreeSet<String>,
    /// Tables it reads and writes.
    pub write: &'a BTreeSet<String>,
    /// Whether it may read the [`PERSONAL`] columns.
    pub personal: bool,
}

/// Why a statement was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Too long, not exactly one statement, not SQL the parser reads, or a
    /// placeholder or argument `prepare` does not take.
    Invalid(String),
    /// A statement kind, clause, operator, function or name outside the
    /// allowlist.
    NotAllowed(String),
    /// A table the grants do not cover for the way it is used.
    Table(String),
    /// A personal column, without `[database] personal`.
    Personal(String),
    /// The printed statement did not parse back to the checked tree: a
    /// checker bug; nothing runs.
    RoundTrip,
}

/// The statement kinds an extension may run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `SELECT`, with `UNION` and `WITH`.
    Select,
    /// `INSERT`.
    Insert,
    /// `REPLACE`.
    Replace,
    /// `UPDATE`.
    Update,
    /// `DELETE`.
    Delete,
    /// `TRUNCATE` of an own table: DDL, so it commits implicitly.
    Truncate,
}

/// A statement that passed the checker: its rebuilt text, with `?` for
/// every value, and the values in the order of the markers. Only [`check`]
/// makes one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckedStatement {
    sql: String,
    params: Vec<String>,
    kind: Kind,
}

impl CheckedStatement {
    /// The printed statement.
    pub fn sql(&self) -> &str {
        &self.sql
    }

    /// The bound values, one per `?`.
    pub fn params(&self) -> &[String] {
        &self.params
    }

    /// The statement's kind.
    pub fn kind(&self) -> Kind {
        self.kind
    }
}

/// What a checked statement answered, as PHP's `mysqli` gives `$wpdb` its
/// text protocol: each value its text, or `None` for `NULL`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    /// The column names, as `mysqli_fetch_object()` names its properties.
    pub columns: Vec<String>,
    /// The rows, each a value for each column.
    pub rows: Vec<Vec<Option<Vec<u8>>>>,
    /// `mysqli_affected_rows()`.
    pub rows_affected: u64,
    /// `mysqli_insert_id()`.
    pub insert_id: u64,
}

/// Why a checked statement answered no rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unanswered {
    /// The server's error message, `$wpdb->last_error`: the plugin's.
    Server(String),
    /// More rows or bytes than [`Bounds`] lets through.
    TooLarge,
    /// Cut at its time limit.
    TimedOut,
    /// The host could not run it: no database, or the action has failed.
    Failed(String),
}

/// What a statement may take: its time, and its answer's rows and bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    /// The time it may run, lock waits included.
    pub time: std::time::Duration,
    /// The rows it may answer.
    pub rows: usize,
    /// The bytes of its values.
    pub bytes: usize,
}

/// The stack the checker runs on. The caps bound the tree's depth; this
/// holds the deepest tree they allow, in an unoptimized build too.
const STACK: usize = 64 * 1024 * 1024;

/// The checks waiting for the worker; a caller past them waits its turn.
const QUEUE: usize = 64;

/// A check sent to the worker: it answers on its own channel.
type Job = Box<dyn FnOnce() + Send>;

/// The worker's queue, started on first use: one long-lived thread with
/// the checker's stack, so no statement pays for a thread of its own.
fn worker() -> Option<&'static SyncSender<Job>> {
    static WORKER: OnceLock<Option<SyncSender<Job>>> = OnceLock::new();
    let started = WORKER.get_or_init(|| {
        let (queue, jobs) = sync_channel::<Job>(QUEUE);
        let spawned = std::thread::Builder::new()
            .name("sqlcheck".into())
            .stack_size(STACK)
            .spawn(move || jobs.into_iter().for_each(|job| job()));
        spawned.ok().map(|_| queue)
    });
    started.as_ref()
}

/// Checks `query` against `policy` and rebuilds it, on the checker's
/// worker, so its depth never depends on the caller's stack.
pub fn check(policy: Policy<'_>, query: &Prepared) -> Result<CheckedStatement, Refused> {
    let lists = (
        policy.own.clone(),
        policy.read.clone(),
        policy.write.clone(),
    );
    let (prefix, personal, query) = (policy.prefix.to_owned(), policy.personal, query.clone());
    let (answer, answered) = sync_channel(1);
    let job: Job = Box::new(move || {
        let (own, read, write) = &lists;
        let policy = Policy {
            prefix: &prefix,
            own,
            read,
            write,
            personal,
        };
        // A panic is a checker bug: the statement is refused and the worker lives on.
        let checked = std::panic::catch_unwind(AssertUnwindSafe(|| checked(policy, &query)));
        let _ = answer.send(checked.unwrap_or(Err(Refused::RoundTrip)));
    });
    let sent = worker().and_then(|queue| queue.send(job).ok());
    let checked = sent.and_then(|()| answered.recv().ok());
    checked.unwrap_or(Err(Refused::Invalid("the checker could not run".into())))
}

fn checked(policy: Policy<'_>, query: &Prepared) -> Result<CheckedStatement, Refused> {
    let (text, values) = query.sizes();
    if text > MAX_TEXT || values > MAX_VALUES {
        return Err(Refused::Invalid(
            "the query or its values are too long".into(),
        ));
    }
    let mut statement = lex::parse(query, false)?;
    let mut values = Vec::new();
    let (kind, marked) = check::statement(policy, &mut statement, Some(&mut values))?;
    let (sql, order) = unmark(&marked);
    let params = order
        .into_iter()
        .filter_map(|number| values.get(number).cloned())
        .collect();
    round_trip(policy, &statement, &sql).map(|()| CheckedStatement { sql, params, kind })
}

/// The walk's text with each placeholder mark as `?`, and the numbers of
/// the placeholders in text order.
fn unmark(marked: &str) -> (String, Vec<usize>) {
    let mut sql = String::with_capacity(marked.len());
    let mut order = Vec::new();
    for (i, piece) in marked.split(check::PARAM).enumerate() {
        if i % 2 == 0 {
            sql.push_str(piece);
        } else {
            sql.push('?');
            order.push(piece.parse().unwrap_or(usize::MAX));
        }
    }
    (sql, order)
}

/// Parses the printed text again and compares its normalized tree with the
/// checked one.
fn round_trip(policy: Policy<'_>, checked: &Statement, sql: &str) -> Result<(), Refused> {
    let printed = Prepared::raw(sql).map_err(|_| Refused::RoundTrip)?;
    let mut again = lex::parse(&printed, true).map_err(|_| Refused::RoundTrip)?;
    check::statement(policy, &mut again, None).map_err(|_| Refused::RoundTrip)?;
    (again == *checked).then_some(()).ok_or(Refused::RoundTrip)
}

#[cfg(test)]
mod tests;
