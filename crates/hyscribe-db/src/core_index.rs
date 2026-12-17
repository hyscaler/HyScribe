// SPDX-License-Identifier: AGPL-3.0-or-later

//! The indexes an extension declares on WordPress's own tables, the one
//! change to a core table HyScribe makes (the exception of ADR 0003).

use std::time::Duration;

use hyscribe_sqlcheck::CoreIndex;

use crate::delta::ddl;
use crate::statement::kill;
use crate::{DbError, Writer};

/// How long the server may take to build or drop an index.
const BUILD: Duration = Duration::from_secs(30);

impl Writer {
    /// Adds `index` to its table, or drops it, on a connection of its own:
    /// false when an index of its name is there already, or is not there to
    /// drop, as plugins ask `SHOW INDEX` first.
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
        let alter = match add {
            true => {
                let columns = index.columns().join("`, `");
                format!("ALTER TABLE `{table}` ADD INDEX `{name}` (`{columns}`)")
            }
            false => format!("ALTER TABLE `{table}` DROP INDEX `{name}`"),
        };
        ddl(self, async |conn| {
            let found = sqlx::raw_sql(sqlx::AssertSqlSafe(found));
            let there = !found.fetch_all(&mut *conn).await?.is_empty();
            if there == add {
                return Ok(false);
            }
            let id = sqlx::query_scalar("SELECT CONNECTION_ID()");
            let id = id.fetch_one(&mut *conn).await.unwrap_or_default();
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
