// SPDX-License-Identifier: AGPL-3.0-or-later

//! The statements of `hyscribe search-replace`: one fixed pair for each text
//! column of the core tables that may hold an address, and for a plugin's
//! table named on the command line a pair of the names the database lists.

use std::borrow::Cow;

use super::{Query, Table, Write};
use crate::{DbError, db_error};

/// The largest value a column's type keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Most {
    Bytes(usize),
    Characters(usize),
}

const TEXT: Most = Most::Bytes(65_535);
const LONGTEXT: Most = Most::Bytes(u32::MAX as usize);

/// A column the command searches, with the statements that read and write it.
#[derive(Clone, Debug)]
pub struct SearchColumn {
    /// The table's name, without the prefix.
    pub table: Cow<'static, str>,
    /// The core table, none for a plugin's.
    core: Option<Table>,
    /// The column's name.
    pub column: Cow<'static, str>,
    /// Whether the column names the row (a post's `guid`), which the
    /// command leaves alone unless asked.
    pub identity: bool,
    most: Most,
    select: Cow<'static, str>,
    update: Cow<'static, str>,
}

impl SearchColumn {
    /// Whether `value` fits the column's type. The session has no strict
    /// mode, as WordPress's has none, so a longer value would be cut short.
    pub fn holds(&self, value: &[u8]) -> bool {
        match self.most {
            Most::Bytes(most) => value.len() <= most,
            Most::Characters(most) => String::from_utf8_lossy(value).chars().count() <= most,
        }
    }
}

macro_rules! column {
    ($table:expr, $name:literal, $key:literal, $column:literal, $most:expr, $identity:literal) => {
        SearchColumn {
            table: Cow::Borrowed($name),
            core: Some($table),
            column: Cow::Borrowed($column),
            identity: $identity,
            most: $most,
            select: Cow::Borrowed(concat!(
                "SELECT ",
                $key,
                " AS id, ",
                $column,
                " AS value FROM {prefix}",
                $name,
                " WHERE (",
                $column,
                " LIKE ? ESCAPE '|' OR ",
                $column,
                " LIKE ? ESCAPE '|') AND ",
                $key,
                " > ? ORDER BY ",
                $key,
                " LIMIT ? FOR UPDATE"
            )),
            update: Cow::Borrowed(concat!(
                "UPDATE {prefix}",
                $name,
                " SET ",
                $column,
                " = ? WHERE ",
                $key,
                " = ?"
            )),
        }
    };
}

/// Every searched column, in the order the command goes through them. What
/// they hold is addresses and text with addresses in it; names, slugs,
/// dates, emails, passwords and keys are not among them.
pub const SEARCH_COLUMNS: &[SearchColumn] = &[
    column!(Table::Posts, "posts", "ID", "post_content", LONGTEXT, false),
    column!(Table::Posts, "posts", "ID", "post_title", TEXT, false),
    column!(Table::Posts, "posts", "ID", "post_excerpt", TEXT, false),
    column!(
        Table::Posts,
        "posts",
        "ID",
        "post_content_filtered",
        LONGTEXT,
        false
    ),
    column!(Table::Posts, "posts", "ID", "to_ping", TEXT, false),
    column!(Table::Posts, "posts", "ID", "pinged", TEXT, false),
    column!(
        Table::Posts,
        "posts",
        "ID",
        "guid",
        Most::Characters(255),
        true
    ),
    column!(
        Table::Postmeta,
        "postmeta",
        "meta_id",
        "meta_value",
        LONGTEXT,
        false
    ),
    column!(
        Table::Comments,
        "comments",
        "comment_ID",
        "comment_content",
        TEXT,
        false
    ),
    column!(
        Table::Comments,
        "comments",
        "comment_ID",
        "comment_author_url",
        Most::Characters(200),
        false
    ),
    column!(
        Table::Commentmeta,
        "commentmeta",
        "meta_id",
        "meta_value",
        LONGTEXT,
        false
    ),
    column!(
        Table::TermTaxonomy,
        "term_taxonomy",
        "term_taxonomy_id",
        "description",
        LONGTEXT,
        false
    ),
    column!(
        Table::Termmeta,
        "termmeta",
        "meta_id",
        "meta_value",
        LONGTEXT,
        false
    ),
    column!(
        Table::Users,
        "users",
        "ID",
        "user_url",
        Most::Characters(100),
        false
    ),
    column!(
        Table::Usermeta,
        "usermeta",
        "umeta_id",
        "meta_value",
        LONGTEXT,
        false
    ),
    column!(
        Table::Options,
        "options",
        "option_id",
        "option_value",
        LONGTEXT,
        false
    ),
    column!(
        Table::Links,
        "links",
        "link_id",
        "link_url",
        Most::Characters(255),
        false
    ),
    column!(
        Table::Links,
        "links",
        "link_id",
        "link_image",
        Most::Characters(255),
        false
    ),
];

/// `text` as a `LIKE` pattern for a value that contains it, with `|` as the
/// escape character.
fn contains(text: &str) -> String {
    let mut pattern = String::from("%");
    for c in text.chars() {
        if matches!(c, '|' | '%' | '_') {
            pattern.push('|');
        }
        pattern.push(c);
    }
    pattern.push('%');
    pattern
}

/// The columns of a table with what the command needs to know of them.
const LISTED: &str = "SELECT t.TABLE_NAME AS table_name, COALESCE(t.ENGINE, '') AS engine, \
     c.COLUMN_NAME AS name, LOWER(c.DATA_TYPE) AS kind, \
     COALESCE(c.CHARACTER_MAXIMUM_LENGTH, 0) AS characters, \
     COALESCE(c.CHARACTER_OCTET_LENGTH, 0) AS bytes, c.COLUMN_KEY AS keyed, UPPER(c.EXTRA) AS extra \
     FROM information_schema.TABLES AS t JOIN information_schema.COLUMNS AS c \
     ON c.TABLE_SCHEMA = t.TABLE_SCHEMA AND c.TABLE_NAME = t.TABLE_NAME \
     WHERE t.TABLE_SCHEMA = DATABASE() AND t.TABLE_NAME = ? ORDER BY c.ORDINAL_POSITION";

/// The integer column types a table's primary key may have.
const INTEGERS: [&str; 5] = ["tinyint", "smallint", "mediumint", "int", "bigint"];

/// A column as [`LISTED`] tells of it.
struct Listed {
    table: String,
    engine: String,
    name: String,
    kind: String,
    characters: usize,
    bytes: usize,
    keyed: String,
    extra: String,
}

impl Listed {
    /// Whether it is a text column, as `wp search-replace` takes them, that
    /// the database does not compute itself.
    fn searched(&self) -> bool {
        (self.kind == "varchar" || self.kind.ends_with("text")) && !self.extra.contains("GENERATED")
    }
}

/// A name the database lists, quoted for a statement.
fn quoted(name: &str) -> String {
    format!("`{}`", name.replace('`', "``"))
}

impl Write<'_> {
    /// The columns of `table`, in order.
    async fn listed(&mut self, table: &str) -> Result<Vec<Listed>, DbError> {
        let rows = self
            .rows(sqlx::query(LISTED).bind(table.to_owned()))
            .await?;
        rows.iter()
            .map(|row| {
                let mut c = crate::Columns::new(row);
                let listed = Listed {
                    table: c.text("table_name"),
                    engine: c.text("engine"),
                    name: c.text("name"),
                    kind: c.text("kind"),
                    characters: c.integer("characters"),
                    bytes: c.integer("bytes"),
                    keyed: c.text("keyed"),
                    extra: c.text("extra"),
                };
                c.finish(listed)
            })
            .collect()
    }

    /// The text columns of the plugin's table `name`, without the prefix,
    /// that the command goes through: a table whose engine rolls back, with
    /// one integer key of values from 1.
    pub async fn plugin_columns(&mut self, name: &str) -> Result<Vec<SearchColumn>, DbError> {
        let full = format!("{}{name}", self.prefix());
        let refused = |why: &str| Err(DbError(format!("{full} {why}")));
        let listed = self.listed(&full).await?;
        let Some(first) = listed.first() else {
            return refused("is not a table of this site");
        };
        let keys: Vec<&Listed> = listed.iter().filter(|c| c.keyed == "PRI").collect();
        let key = match keys[..] {
            [key] if INTEGERS.contains(&key.kind.as_str()) => quoted(&key.name),
            _ => return refused("has no primary key of one integer column, so it is not searched"),
        };
        if !first.engine.eq_ignore_ascii_case("InnoDB") {
            return refused("uses an engine that cannot roll back, so it is not written to");
        }
        let table = quoted(&first.table);
        let below = format!("SELECT {key} AS id FROM {table} WHERE {key} < 1 LIMIT 1");
        let below = self.rows(sqlx::query(sqlx::AssertSqlSafe(below))).await?;
        if !below.is_empty() {
            return refused("has a row whose key is below 1, so it is not searched");
        }
        let columns = listed.iter().filter(|c| c.searched()).map(|c| {
            let column = quoted(&c.name);
            SearchColumn {
                table: Cow::Owned(name.to_owned()),
                core: None,
                column: Cow::Owned(c.name.clone()),
                identity: false,
                most: match c.kind.as_str() {
                    "varchar" => Most::Characters(c.characters),
                    _ => Most::Bytes(c.bytes),
                },
                select: Cow::Owned(format!(
                    "SELECT {key} AS id, {column} AS value FROM {table} WHERE ({column} LIKE ? \
                     ESCAPE '|' OR {column} LIKE ? ESCAPE '|') AND {key} > ? ORDER BY {key} \
                     LIMIT ? FOR UPDATE"
                )),
                update: Cow::Owned(format!("UPDATE {table} SET {column} = ? WHERE {key} = ?")),
            }
        });
        Ok(columns.collect())
    }

    /// A column's statement, a core table's with the site's prefix.
    fn search_sql(&self, sql: Cow<'static, str>) -> Query {
        match sql {
            Cow::Borrowed(sql) => self.sql(sql),
            Cow::Owned(sql) => sqlx::query(sqlx::AssertSqlSafe(sql)),
        }
    }

    /// Up to `limit` rows of `column` after row `after`, in the order of
    /// their IDs, whose value holds either of the two `searches` (case
    /// insensitively, as `LIKE` compares; the command then looks for the
    /// exact text). The rows are locked for the rest of the action.
    pub async fn rows_holding(
        &mut self,
        column: &SearchColumn,
        searches: (&str, &str),
        after: u64,
        limit: u64,
    ) -> Result<Vec<(u64, Vec<u8>)>, DbError> {
        let query = self.search_sql(column.select.clone());
        let query = query
            .bind(contains(searches.0))
            .bind(contains(searches.1))
            .bind(after)
            .bind(limit);
        self.held = true;
        let rows = self.rows(query).await?;
        rows.iter()
            .map(|row| {
                let mut c = crate::Columns::new(row);
                let id = c.integer("id");
                let value = c.bytes("value");
                c.finish((id, value))
            })
            .collect()
    }

    /// Sets `column` of the row `id` to `value`.
    pub async fn set_column(
        &mut self,
        column: &SearchColumn,
        id: u64,
        value: &[u8],
    ) -> Result<u64, DbError> {
        let query = self.search_sql(column.update.clone()).bind(value).bind(id);
        match column.core {
            Some(table) => self.change(table, query).await,
            None => {
                let ran = self.statement(async |conn| query.execute(conn).await.map_err(db_error));
                ran.await.map(|done| done.rows_affected())
            }
        }
    }
}
