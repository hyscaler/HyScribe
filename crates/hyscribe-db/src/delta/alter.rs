// SPDX-License-Identifier: AGPL-3.0-or-later

//! `$wpdb->query( "ALTER TABLE ..." )` of an extension's own table (ADR
//! 0025), for what `dbDelta()` never does: another primary key, an index
//! dropped or made anew. Read as [`super`] reads a `CREATE TABLE`, clause by
//! clause, and written again from what was read.

use std::time::Duration;

use super::{Cursor, Index, Lexed, Lexeme, Out, column, ddl, lex, own_table, print};
use crate::statement::{connection_id, kill};
use crate::{Backend, Connection, DbError, Writer};

/// The longest statement, and the most clauses of one.
const MAX_BYTES: usize = 16 << 10;
const MAX_CLAUSES: usize = 32;

/// How long the server may take to rebuild a table.
const BUILD: Duration = Duration::from_secs(30);

/// One `ALTER TABLE` of an own table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alter {
    table: String,
    clauses: Vec<String>,
}

impl Alter {
    /// The table it changes.
    pub fn table(&self) -> &str {
        &self.table
    }

    /// The statement as it runs.
    pub fn sql(&self) -> String {
        format!("ALTER TABLE `{}` {}", self.table, self.clauses.join(", "))
    }
}

/// The clauses: split at each comma outside parentheses.
fn clauses(lexed: &[Lexed]) -> impl Iterator<Item = &[Lexed]> {
    let mut depth = 0_usize;
    lexed.split(move |(lexeme, _)| match lexeme {
        Lexeme::Punct('(') => {
            depth += 1;
            false
        }
        Lexeme::Punct(')') => {
            depth = depth.saturating_sub(1);
            false
        }
        lexeme => depth == 0 && *lexeme == Lexeme::Punct(','),
    })
}

/// Where `ADD COLUMN` puts the column, `FIRST` or `AFTER` another, taken off
/// the end of its name and type.
fn placed(clause: &[Lexed]) -> (&[Lexed], Vec<Out>) {
    let is = |lexeme: &Lexeme, word: &str| matches!(lexeme, Lexeme::Word(w) if w.eq_ignore_ascii_case(word));
    match clause {
        [rest @ .., (first, _)] if is(first, "FIRST") => (rest, vec![Out::Keyword("FIRST")]),
        [
            rest @ ..,
            (after, _),
            (Lexeme::Word(name) | Lexeme::Quoted(name), _),
        ] if !rest.is_empty() && is(after, "AFTER") => {
            (rest, vec![Out::Keyword("AFTER"), Out::Name(name.clone())])
        }
        _ => (clause, Vec::new()),
    }
}

/// Whether the clause goes on with an index, not a column.
fn indexes(c: &Cursor<'_>) -> bool {
    let words = ["PRIMARY", "KEY", "INDEX", "UNIQUE", "FULLTEXT"];
    matches!(c.peek(), Some((Lexeme::Word(word), _))
        if words.iter().any(|w| word.eq_ignore_ascii_case(w)))
}

fn clause(lexed: &[Lexed]) -> Result<String, String> {
    let mut c = Cursor(lexed);
    if c.keyword("DROP") {
        let dropped = if c.keyword("PRIMARY") {
            c.expect("KEY")?;
            "DROP PRIMARY KEY".into()
        } else if c.keyword("INDEX") || c.keyword("KEY") {
            let (name, _) = c.name().ok_or("DROP INDEX names its index")?;
            format!("DROP INDEX `{name}`")
        } else {
            return Err("only a primary key or an index is dropped".into());
        };
        return match c.done() {
            true => Ok(dropped),
            false => Err("a DROP ends with what it drops".into()),
        };
    }
    if !c.keyword("ADD") {
        return Err("a clause is DROP PRIMARY KEY, DROP INDEX or ADD".into());
    }
    if indexes(&c) {
        let index = Index::read(&mut c, false)?;
        return Ok(format!("ADD {}", index.create()));
    }
    c.keyword("COLUMN");
    let (rest, place) = placed(c.0);
    let (_, mut out) = column(&mut Cursor(rest))?;
    out.extend(place);
    Ok(format!("ADD COLUMN {}", print(&out)))
}

/// Reads `sql`, one `ALTER TABLE` of a table `{prefix}{name}` for a name of
/// `own`: `DROP PRIMARY KEY`, `DROP INDEX`, `ADD` of a primary key or an
/// index, and `ADD COLUMN`, one after another.
pub fn read(sql: &str, prefix: &str, own: &[String]) -> Result<Alter, String> {
    if sql.len() > MAX_BYTES {
        return Err(format!("an ALTER TABLE is at most {MAX_BYTES} bytes"));
    }
    let sql = sql.trim_ascii();
    let lexed = lex(sql.strip_suffix(';').unwrap_or(sql))?;
    let mut c = Cursor(&lexed);
    c.expect("ALTER")?;
    c.expect("TABLE")?;
    let (table, _) = c.name().ok_or("an ALTER TABLE names its table")?;
    own_table(&table, prefix, own)?;
    let clauses: Vec<String> = clauses(c.0).map(clause).collect::<Result<_, _>>()?;
    match clauses.len() > MAX_CLAUSES {
        true => Err(format!("an ALTER TABLE has at most {MAX_CLAUSES} clauses")),
        false => Ok(Alter { table, clauses }),
    }
}

impl Writer {
    /// Runs `alter` on a connection of its own; the server's error where it
    /// refuses it, the table then as it was.
    pub async fn alter_own(&self, alter: &Alter) -> Result<(), DbError> {
        self.alter_within(alter, BUILD).await
    }

    async fn alter_within(&self, alter: &Alter, time: Duration) -> Result<(), DbError> {
        let sql = alter.sql();
        ddl(self, async |conn| {
            altering(conn, &self.pool, sql, time).await
        })
        .await
    }
}

/// Runs `sql` on `conn`, killing it through `pool` past `time`; not at all
/// where the connection cannot tell the id that takes.
async fn altering(
    conn: &mut Connection,
    pool: &sqlx::Pool<Backend>,
    sql: String,
    time: Duration,
) -> Result<(), sqlx::Error> {
    let id = connection_id(conn).await?;
    let altered = sqlx::raw_sql(sqlx::AssertSqlSafe(sql)).execute(conn);
    match tokio::time::timeout(time, altered).await {
        Ok(altered) => altered.map(drop),
        Err(_) => {
            kill(pool, id).await;
            Err(sqlx::Error::Protocol("the table took too long".into()))
        }
    }
}

#[cfg(test)]
mod tests;
