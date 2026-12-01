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

use sqlparser::ast::Statement;

pub use hyscribe_phpser::{Float, Value};
pub use prepare::{Prepared, prepare};

/// The largest statement text, in bytes.
pub const MAX_TEXT: usize = 256 * 1024;
/// The largest total size of a statement's values, in bytes.
pub const MAX_VALUES: usize = 16 * 1024 * 1024;

/// Core tables an extension may read whole when granted; it writes them in
/// a later round.
pub const WHOLE_CORE: [&str; 6] = [
    "posts",
    "terms",
    "term_taxonomy",
    "term_relationships",
    "comments",
    "links",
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

/// Columns of the whole core tables readable only with `[database] personal`.
pub const PERSONAL: [&str; 3] = ["comment_author_email", "comment_author_IP", "comment_agent"];

/// An extension's `[database]` grant: table names without the prefix.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Grants {
    /// Tables it creates and owns: read, written and truncated.
    pub own: Vec<String>,
    /// Tables it only reads.
    pub read: Vec<String>,
    /// Tables it reads and writes.
    pub write: Vec<String>,
    /// Whether it may read the [`PERSONAL`] columns.
    pub personal: bool,
}

/// What a statement is checked against.
#[derive(Clone, Copy, Debug)]
pub struct Policy<'a> {
    /// The site's table prefix.
    pub prefix: &'a str,
    /// The extension's grants.
    pub grants: &'a Grants,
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

/// The stack the checker runs on. The caps bound the tree's depth; this
/// holds the deepest tree they allow, in an unoptimized build too.
const STACK: usize = 64 * 1024 * 1024;

/// Checks `query` against `policy` and rebuilds it, on a thread of its own
/// so its depth never depends on the caller's stack.
pub fn check(policy: Policy<'_>, query: &Prepared) -> Result<CheckedStatement, Refused> {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("sqlcheck".into())
            .stack_size(STACK)
            .spawn_scoped(scope, || checked(policy, query))
            .ok()
            .and_then(|worker| worker.join().ok())
            .unwrap_or(Err(Refused::Invalid("the checker could not run".into())))
    })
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
mod tests {
    use super::*;

    #[test]
    fn only_the_same_tree_passes_the_round_trip() {
        let grants = Grants::default();
        let policy = Policy {
            prefix: "wp_",
            grants: &grants,
        };
        let mut statement = lex::parse(&Prepared::raw("SELECT 1").unwrap(), false).unwrap();
        check::statement(policy, &mut statement, Some(&mut Vec::new())).unwrap();
        assert_eq!(round_trip(policy, &statement, "SELECT 1"), Ok(()));
        for other in [
            "SELECT 2",
            "SELECT 'x'",
            "SELECT",
            "SELECT \u{E000}",
            "SHOW TABLES",
        ] {
            assert_eq!(
                round_trip(policy, &statement, other),
                Err(Refused::RoundTrip),
                "{other}"
            );
        }
    }
}
