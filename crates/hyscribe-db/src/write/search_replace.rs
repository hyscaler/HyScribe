// SPDX-License-Identifier: AGPL-3.0-or-later

//! The statements of `hyscribe search-replace`: one fixed pair for each text
//! column of the core tables that may hold an address, so no table or
//! column name is ever built from input.

use super::{Table, Write};
use crate::DbError;

/// A column the command searches, with the statements that read and write it.
#[derive(Debug)]
pub struct SearchColumn {
    /// The core table.
    pub table: Table,
    /// The column's name.
    pub column: &'static str,
    /// Whether the column names the row (a post's `guid`), which the
    /// command leaves alone unless asked.
    pub identity: bool,
    select: &'static str,
    update: &'static str,
}

impl SearchColumn {
    /// Whether `value` fits the column's type. The session has no strict
    /// mode, as WordPress's has none, so a longer value would be cut short.
    pub fn holds(&self, value: &[u8]) -> bool {
        let characters = || String::from_utf8_lossy(value).chars().count();
        match self.column {
            "post_title" | "post_excerpt" | "to_ping" | "pinged" | "comment_content" => {
                value.len() <= 65_535
            }
            "guid" | "link_url" | "link_image" => characters() <= 255,
            "comment_author_url" => characters() <= 200,
            "user_url" => characters() <= 100,
            _ => true,
        }
    }
}

macro_rules! column {
    ($table:expr, $name:literal, $key:literal, $column:literal, $identity:literal) => {
        SearchColumn {
            table: $table,
            column: $column,
            identity: $identity,
            select: concat!(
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
            ),
            update: concat!(
                "UPDATE {prefix}",
                $name,
                " SET ",
                $column,
                " = ? WHERE ",
                $key,
                " = ?"
            ),
        }
    };
}

/// Every searched column, in the order the command goes through them. What
/// they hold is addresses and text with addresses in it; names, slugs,
/// dates, emails, passwords and keys are not among them.
pub const SEARCH_COLUMNS: &[SearchColumn] = &[
    column!(Table::Posts, "posts", "ID", "post_content", false),
    column!(Table::Posts, "posts", "ID", "post_title", false),
    column!(Table::Posts, "posts", "ID", "post_excerpt", false),
    column!(Table::Posts, "posts", "ID", "post_content_filtered", false),
    column!(Table::Posts, "posts", "ID", "to_ping", false),
    column!(Table::Posts, "posts", "ID", "pinged", false),
    column!(Table::Posts, "posts", "ID", "guid", true),
    column!(Table::Postmeta, "postmeta", "meta_id", "meta_value", false),
    column!(
        Table::Comments,
        "comments",
        "comment_ID",
        "comment_content",
        false
    ),
    column!(
        Table::Comments,
        "comments",
        "comment_ID",
        "comment_author_url",
        false
    ),
    column!(
        Table::Commentmeta,
        "commentmeta",
        "meta_id",
        "meta_value",
        false
    ),
    column!(
        Table::TermTaxonomy,
        "term_taxonomy",
        "term_taxonomy_id",
        "description",
        false
    ),
    column!(Table::Termmeta, "termmeta", "meta_id", "meta_value", false),
    column!(Table::Users, "users", "ID", "user_url", false),
    column!(Table::Usermeta, "usermeta", "umeta_id", "meta_value", false),
    column!(
        Table::Options,
        "options",
        "option_id",
        "option_value",
        false
    ),
    column!(Table::Links, "links", "link_id", "link_url", false),
    column!(Table::Links, "links", "link_id", "link_image", false),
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

impl Write<'_> {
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
        let query = self.sql(column.select);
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
        let query = self.sql(column.update).bind(value).bind(id);
        self.change(column.table, query).await
    }
}
