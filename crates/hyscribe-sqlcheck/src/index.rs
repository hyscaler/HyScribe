// SPDX-License-Identifier: AGPL-3.0-or-later

//! The indexes an extension declares on WordPress's tables (ADR 0003), read
//! so that only letters, digits and `_` reach the DDL the host writes.

use crate::{SCOPED_CORE, WHOLE_CORE};

/// The names of WordPress's own indexes, which no extension takes: one that
/// declared a core index would drop it in its `uninstall`.
const CORE_INDEXES: [&str; 28] = [
    "primary",
    "comment_id",
    "meta_key",
    "comment_post_id",
    "comment_approved_date_gmt",
    "comment_date_gmt",
    "comment_parent",
    "comment_author_email",
    "link_visible",
    "option_name",
    "autoload",
    "post_id",
    "post_name",
    "type_status_date",
    "post_parent",
    "post_author",
    "type_status_author",
    "term_taxonomy_id",
    "term_id_taxonomy",
    "taxonomy",
    "term_id",
    "slug",
    "name",
    "user_id",
    "user_login_key",
    "user_nicename",
    "user_email",
    // Before WordPress 4.9, and left on sites upgraded since.
    "comment_approved",
];

/// MySQL's and MariaDB's longest name.
const MAX_NAME: usize = 64;

/// The most columns an extension's index has.
const MAX_COLUMNS: usize = 8;

/// A plain index on one of WordPress's tables, never a unique one, which
/// would refuse rows WordPress writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoreIndex {
    table: String,
    name: String,
    columns: Vec<String>,
}

impl CoreIndex {
    /// Reads `table.name(column,column)`, the table without the prefix:
    /// none for anything else, a table that is not WordPress's or the name
    /// of one of its indexes.
    pub fn read(declared: &str) -> Option<CoreIndex> {
        let (table, rest) = declared.split_once('.')?;
        let (name, columns) = rest.strip_suffix(')')?.split_once('(')?;
        let core = WHOLE_CORE.iter().chain(&SCOPED_CORE);
        let known = core.into_iter().any(|(core, _)| *core == table);
        let plain = |name: &str| {
            (1..=MAX_NAME).contains(&name.len())
                && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        };
        let lower = !name.bytes().any(|b| b.is_ascii_uppercase());
        let columns: Vec<String> = columns.split(',').map(str::to_owned).collect();
        let twice = |(at, column): (usize, &String)| {
            let before = columns.iter().take(at);
            before
                .into_iter()
                .any(|other| other.eq_ignore_ascii_case(column))
        };
        let taken = known
            && lower
            && plain(name)
            && !CORE_INDEXES.contains(&name)
            && columns.len() <= MAX_COLUMNS
            && columns.iter().all(|column| plain(column))
            && !columns.iter().enumerate().any(twice);
        taken.then(|| CoreIndex {
            table: table.to_owned(),
            name: name.to_owned(),
            columns,
        })
    }

    /// The table, without the prefix.
    pub fn table(&self) -> &str {
        &self.table
    }

    /// Its name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Its columns, in order.
    pub fn columns(&self) -> &[String] {
        &self.columns
    }

    /// Whether `columns` are its own, in order, as servers compare names.
    pub fn is_on(&self, columns: &[String]) -> bool {
        let pairs = || self.columns.iter().zip(columns);
        self.columns.len() == columns.len() && pairs().all(|(a, b)| a.eq_ignore_ascii_case(b))
    }
}

#[cfg(test)]
mod tests;
