// SPDX-License-Identifier: AGPL-3.0-or-later

//! The indexes an extension declares on WordPress's own tables, the one
//! change to a core table HyScribe makes (the exception of ADR 0003).

use std::time::Duration;

use hyscribe_sqlcheck::CoreIndex;

use crate::delta::{ddl, text};
use crate::statement::{connection_id, kill};
use crate::{DbError, Writer};

/// How long the server may take to build or drop an index.
const BUILD: Duration = Duration::from_secs(30);

/// The column of a row of `SHOW INDEX`; with its prefix length and its kind,
/// so no column's name, where the index is not a plain one on whole columns.
fn column(row: &crate::Row) -> String {
    let [name, unique, kind] = ["Column_name", "Non_unique", "Index_type"]
        .map(|field| text(row, field).unwrap_or_default());
    let name = match text(row, "Sub_part") {
        Some(part) => format!("{name}({part})"),
        None => name,
    };
    match (unique.as_str(), kind.as_str()) {
        ("1", "BTREE") => name,
        ("1", _) => format!("{name} ({kind})"),
        _ => format!("{name} (UNIQUE)"),
    }
}

impl Writer {
    /// Adds `index` to its table, or drops it, on a connection of its own:
    /// false when it is there already, or is not there to drop. Another index
    /// of its name is an error to add beside, and is never dropped.
    pub async fn core_index(&self, index: &CoreIndex, add: bool) -> Result<bool, DbError> {
        self.core_index_within(index, add, BUILD).await
    }

    async fn core_index_within(
        &self,
        index: &CoreIndex,
        add: bool,
        time: Duration,
    ) -> Result<bool, DbError> {
        // Every part is letters, digits and `_`, as `CoreIndex::read` took it.
        let table = format!("{}{}", self.prefix.as_str(), index.table());
        let name = index.name();
        let found = format!("SHOW INDEX FROM `{table}` WHERE Key_name = '{name}'");
        ddl(self, async |conn| {
            let id = connection_id(conn).await;
            let found = sqlx::raw_sql(sqlx::AssertSqlSafe(found));
            let found = found.fetch_all(&mut *conn).await;
            let (id, found) = id.and_then(|id| found.map(|rows| (id, rows)))?;
            let found: Vec<String> = found.iter().map(column).collect();
            let alter = match (add, index.is_on(&found)) {
                (true, true) => return Ok(false),
                (true, false) if found.is_empty() => {
                    let columns = index.columns().join("`, `");
                    format!("ALTER TABLE `{table}` ADD INDEX `{name}` (`{columns}`)")
                }
                (true, false) => {
                    let on = found.join(", ");
                    let why = format!("{table} has another index named {name}, on {on}");
                    return Err(sqlx::Error::Protocol(why));
                }
                (false, true) => format!("ALTER TABLE `{table}` DROP INDEX `{name}`"),
                (false, false) => return Ok(false),
            };
            let altered = sqlx::raw_sql(sqlx::AssertSqlSafe(alter)).execute(conn);
            match tokio::time::timeout(time, altered).await {
                Ok(altered) => altered.map(|_| true),
                Err(_) => {
                    kill(&self.pool, id).await;
                    Err(sqlx::Error::Protocol("the index took too long".into()))
                }
            }
        })
        .await
    }
}

#[cfg(test)]
mod tests;
