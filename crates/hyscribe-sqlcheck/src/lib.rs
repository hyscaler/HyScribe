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
pub mod clauses;
mod decimals;
mod index;
mod lex;
mod prepare;
mod scope;

use std::collections::BTreeSet;
use std::panic::AssertUnwindSafe;
use std::sync::OnceLock;
use std::sync::mpsc::{SyncSender, sync_channel};

use sqlparser::ast::Statement;

pub use hyscribe_phpser::{Float, Value};
pub use index::CoreIndex;
pub use prepare::{Prepared, prepare};

/// The largest statement text, in bytes.
pub const MAX_TEXT: usize = 256 * 1024;
/// The largest total size of a statement's values, in bytes.
pub const MAX_VALUES: usize = 16 * 1024 * 1024;
/// The bytes of a parameter MySQL keeps where it holds a value in a
/// temporary table, a `UNION`'s or a derived table's.
const WHOLE: usize = 65_532;

/// Core tables an extension reads and writes whole when granted, and what
/// reading one shows, for the Plugins screen.
pub const WHOLE_CORE: [(&str, &str); 6] = [
    ("posts", "every post, drafts and private posts included"),
    ("comments", "every comment, held and spam ones included"),
    ("terms", "every category, tag and other term"),
    ("term_taxonomy", "which taxonomy each term is of"),
    ("term_relationships", "which terms each post has"),
    ("links", "the link manager's links"),
];

/// Core tables an extension reads only in the rows and columns its other
/// grants cover (ADR 0025's row scopes), and what reading one shows, for
/// the Plugins screen.
pub const SCOPED_CORE: [(&str, &str); 6] = [
    (
        "options",
        "the options [capabilities] options names, and the site's name, addresses and formats",
    ),
    ("postmeta", "posts' meta under the keys [meta] names"),
    ("termmeta", "terms' meta under the keys [meta] names"),
    ("commentmeta", "comments' meta under the keys [meta] names"),
    (
        "users",
        "the public profiles [users] grants, of the users the site shows",
    ),
    (
        "usermeta",
        "users' meta under the keys [meta] names, of the users the site shows",
    ),
];

/// Multisite's network tables: refused whatever the grants.
pub const NETWORK_CORE: [&str; 7] = [
    "blogs",
    "blogmeta",
    "site",
    "sitemeta",
    "signups",
    "registration_log",
    "blog_versions",
];

/// Options no grant reads or writes: the keys and salts `wp_salt()` signs
/// with, recovery mode's keys and the post by mail account's password;
/// `{prefix}user_roles` by [`secret_option`].
pub const SECRET_OPTIONS: [&str; 11] = [
    "secret_key",
    "auth_key",
    "secure_auth_key",
    "logged_in_key",
    "nonce_key",
    "auth_salt",
    "secure_auth_salt",
    "logged_in_salt",
    "nonce_salt",
    "recovery_keys",
    "mailserver_pass",
];

/// The tails of option names WordPress builds from a table prefix or a
/// recovery session, which no grant reads or writes whatever comes before.
pub const SECRET_TAILS: [&str; 2] = ["user_roles", "_paused_extensions"];

/// Whether no grant reads or writes the option `name`: a [`SECRET_OPTIONS`]
/// name, the roles of any table prefix or a recovery session's paused
/// extensions, compared without case, as the option names' collation
/// compares them.
pub fn secret_option(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    SECRET_OPTIONS.contains(&name.as_str()) || SECRET_TAILS.iter().any(|tail| name.ends_with(tail))
}

/// User meta no grant serves: a user's sessions, application passwords, pending
/// email confirmation and roles, `{$prefix}capabilities` and `{$prefix}user_level` of any prefix,
/// compared without case, as the meta keys' collation compares them.
pub fn secret_user_meta(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    matches!(
        key.as_str(),
        "session_tokens" | "_application_passwords" | "_new_email"
    ) || key.ends_with("capabilities")
        || key.ends_with("user_level")
}

/// Whether no other spelling of `name` but its letters' case reaches its row:
/// printable ASCII, since the collation ignores accents, widths and control
/// characters; no space at an end, which padding or `trim()` drops; and no
/// backslash, which `wp_unslash()` drops after the grant is checked.
pub fn plain_name(name: &str) -> bool {
    name.bytes()
        .all(|b| (b' '..=b'~').contains(&b) && b != b'\\')
        && name.trim() == name
}

/// Whether `grants` names `key`, or a prefix of it ending in `*`.
pub fn named(grants: &BTreeSet<String>, key: &str) -> bool {
    grants.iter().any(|grant| match grant.strip_suffix('*') {
        Some(prefix) => key.starts_with(prefix),
        None => grant == key,
    })
}

/// The users a reader may see (ADR 0022's visitor rule), by their IDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    /// Every user: the reader may list users, or author archives are on.
    All,
    /// The reader, and the authors of published posts.
    Authors(u64),
    /// The reader alone; none for a visitor, user 0.
    Me(u64),
}

/// The rows and columns of the row scoped tables an extension reads and
/// writes, from its grants beside `[database]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scopes {
    /// The options it reads: those it names and those every extension reads.
    pub options_read: BTreeSet<String>,
    /// The options it writes: those it names.
    pub options_write: BTreeSet<String>,
    /// The meta keys it reads (`[meta] keys` and `read`), names or prefixes
    /// ending in `*`.
    pub meta_read: BTreeSet<String>,
    /// The meta keys it writes (`[meta] keys`).
    pub meta_write: BTreeSet<String>,
    /// `[users] logins`: users' sign in names.
    pub logins: bool,
    /// The users it sees, their profiles and their meta.
    pub users: Shown,
}

impl Default for Scopes {
    fn default() -> Self {
        Scopes {
            options_read: BTreeSet::new(),
            options_write: BTreeSet::new(),
            meta_read: BTreeSet::new(),
            meta_write: BTreeSet::new(),
            logins: false,
            users: Shown::Me(0),
        }
    }
}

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
    /// The rows and columns of the [`SCOPED_CORE`] tables.
    pub scopes: &'a Scopes,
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
    /// A column of `users` its scope leaves out: a secret, or the sign in
    /// name without `[users] logins`.
    Secret(String),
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
    typed: Option<String>,
    params: Vec<String>,
    split: Option<Vec<String>>,
    columns: decimals::Columns,
    kind: Kind,
    scoped: bool,
    core: bool,
    locking: bool,
    counts: bool,
}

impl CheckedStatement {
    /// The printed statement.
    pub fn sql(&self) -> &str {
        &self.sql
    }

    /// The printed statement with each `?` where the literal's type counts
    /// made text or a date again: `CONCAT(?)`, `CAST(? AS DATE)`. Its values
    /// are [`Self::typed_params`]. None where it would be [`Self::sql`].
    /// MySQL refuses it over a column of a narrower character set, which
    /// `sql` can still answer.
    pub fn typed(&self) -> Option<&str> {
        self.typed.as_deref()
    }

    /// The values [`Self::typed`] binds: [`Self::params`], a long one in
    /// parts that it joins again, as a server may cut a whole one.
    pub fn typed_params(&self) -> &[String] {
        self.split.as_deref().unwrap_or(&self.params)
    }

    /// The digits after the point MariaDB prints for the column `at` of the
    /// `count` a `SELECT` answers, where it is a `DOUBLE` of a fixed number.
    pub fn decimals(&self, at: usize, count: usize) -> Option<usize> {
        self.columns.digits(at, count)
    }

    /// The bound values, one per `?`.
    pub fn params(&self) -> &[String] {
        &self.params
    }

    /// The statement's kind.
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// Whether it names a row scoped table, whose rows only the checker
    /// holds to their scope.
    pub fn scoped(&self) -> bool {
        self.scoped
    }

    /// Whether it names a core table, whose rows the site's caches hold.
    pub fn core(&self) -> bool {
        self.core
    }

    /// Whether it locks rows it reads (`FOR UPDATE`, `LOCK IN SHARE MODE`),
    /// so a `SELECT` runs where writes do.
    pub fn locking(&self) -> bool {
        self.locking
    }

    /// Whether it asks what the connection's statement before it counted
    /// (`FOUND_ROWS()`, `ROW_COUNT()`).
    pub fn counts(&self) -> bool {
        self.counts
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
    /// How long the statement itself took, without the wait for a connection
    /// and the round trips that set and lift its limit.
    pub took: std::time::Duration,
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
    let scopes = policy.scopes.clone();
    let (answer, answered) = sync_channel(1);
    let job: Job = Box::new(move || {
        let (own, read, write) = &lists;
        let policy = Policy {
            prefix: &prefix,
            own,
            read,
            write,
            personal,
            scopes: &scopes,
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
    let walked = check::walked(policy, &mut statement, Some(&mut values), false)?;
    let (sql, order) = unmark(&walked.sql, false);
    let typed = walked.sql.contains(check::TYPED);
    let typed = typed.then(|| unmark(&walked.sql, true));
    let split = typed.as_ref().map(|(_, marks)| parts_of(marks, &values));
    let typed = typed.map(|(typed, _)| typed);
    let params = order
        .into_iter()
        .filter_map(|number| values.get(number).cloned())
        .collect();
    let trips = round_trip(policy, &statement, &sql, false).and_then(|()| {
        let typed = typed.as_ref();
        typed.map_or(Ok(()), |typed| round_trip(policy, &statement, typed, true))
    });
    trips.map(|()| CheckedStatement {
        sql,
        typed,
        params,
        split,
        columns: decimals::columns(&statement),
        kind: walked.kind,
        scoped: walked.scoped,
        core: walked.core,
        locking: walked.locking,
        counts: walked.counts,
    })
}

/// The value of each placeholder of `marks`, a number in turn more than once
/// taking its value's [`whole_parts`].
fn parts_of(marks: &[usize], values: &[String]) -> Vec<String> {
    let mut parts = Vec::with_capacity(marks.len());
    for marks in marks.chunk_by(|a, b| a == b) {
        let value = marks.first().and_then(|number| values.get(*number));
        let value = value.map(String::as_str).unwrap_or_default();
        match marks.len() {
            1 => parts.push(value.to_owned()),
            _ => parts.extend(whole_parts(value).map(str::to_owned)),
        }
    }
    parts
}

/// `text` in parts of at most [`WHOLE`] bytes, one at least.
fn whole_parts(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = Some(text);
    std::iter::from_fn(move || {
        let text = rest?;
        let (part, more) = text.split_at(text.floor_char_boundary(WHOLE));
        rest = (!more.is_empty()).then_some(more);
        Some(part)
    })
}

/// The walk's text with each placeholder mark as `?`, and the numbers of
/// the placeholders in text order; with the typed parts, or without them.
fn unmark(marked: &str, typed: bool) -> (String, Vec<usize>) {
    let parts = marked.split(check::TYPED).enumerate();
    let marked: String = parts
        .filter(|(i, _)| typed || i % 2 == 0)
        .map(|(_, part)| part)
        .collect();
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
/// checked one; `typed` for the text with the typed parts.
fn round_trip(
    policy: Policy<'_>,
    checked: &Statement,
    sql: &str,
    typed: bool,
) -> Result<(), Refused> {
    let printed = Prepared::raw(sql).map_err(|_| Refused::RoundTrip)?;
    let mut again = lex::parse(&printed, true).map_err(|_| Refused::RoundTrip)?;
    check::walked(policy, &mut again, None, typed).map_err(|_| Refused::RoundTrip)?;
    (again == *checked).then_some(()).ok_or(Refused::RoundTrip)
}

#[cfg(test)]
mod tests;
