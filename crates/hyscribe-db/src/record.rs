// SPDX-License-Identifier: AGPL-3.0-or-later

//! Rows the read pool answered, as owned values (ADR 0026): what the object
//! cache keeps, since the rows sqlx returns hold on to the connection's
//! read buffer. Every read decodes from them, cached or not.

use std::fmt;
use std::sync::Arc;

use sqlx::{Column as _, Row as _, TypeInfo as _};

use crate::Row;

/// A column of an answer: its name and the type the server reported.
#[derive(Debug)]
struct Column {
    name: String,
    ty: String,
}

/// One row, cheap to clone: its columns are shared with the other rows of
/// its answer, and its values with its clones.
#[derive(Clone, Debug)]
pub(crate) struct Record {
    columns: Arc<[Column]>,
    values: Arc<[Option<Box<[u8]>>]>,
}

/// The memory a value, a row and a column take beside their bytes.
const VALUE: usize = 24;
const ROW: usize = 48;
const COLUMN: usize = 64;

impl Record {
    /// `rows` as records sharing one list of columns.
    pub(crate) fn all(rows: &[Row]) -> Vec<Record> {
        let Some(first) = rows.first() else {
            return Vec::new();
        };
        let columns: Arc<[Column]> = first
            .columns()
            .iter()
            .map(|c| Column {
                name: c.name().to_string(),
                ty: c.type_info().name().to_string(),
            })
            .collect();
        rows.iter()
            .map(|row| {
                // Bytes of a column in range always decode.
                let value = |i| row.try_get_unchecked::<Option<&[u8]>, _>(i).ok().flatten();
                Record {
                    columns: Arc::clone(&columns),
                    values: (0..columns.len())
                        .map(|i| value(i).map(Box::from))
                        .collect(),
                }
            })
            .collect()
    }

    /// Each column's name and value, `None` for `NULL`.
    pub(crate) fn cells(&self) -> impl Iterator<Item = (&str, Option<&[u8]>)> {
        let cells = self.columns.iter().zip(self.values.iter());
        cells.map(|(c, v)| (c.name.as_str(), v.as_deref()))
    }

    /// What `records` take in memory, their shared columns counted once.
    pub(crate) fn weight(records: &[Record]) -> usize {
        let columns = records.first().map_or(0, |record| {
            let columns = record.columns.iter();
            columns.map(|c| COLUMN + c.name.len() + c.ty.len()).sum()
        });
        let values = records.iter().flat_map(|record| record.values.iter());
        let values: usize = values
            .map(|v| VALUE + v.as_ref().map_or(0, |v| v.len()))
            .sum();
        columns + values + ROW * records.len()
    }
}

/// Where a value is: a column's name or its place.
pub(crate) trait Index: sqlx::ColumnIndex<Row> + fmt::Debug + Copy {
    /// The item of the column this index names, among `(name, item)` pairs.
    fn find<'a, T>(self, items: impl Iterator<Item = (&'a str, T)>) -> Option<T>;
}

impl Index for &str {
    fn find<'a, T>(self, mut items: impl Iterator<Item = (&'a str, T)>) -> Option<T> {
        items.find(|(name, _)| *name == self).map(|(_, item)| item)
    }
}

impl Index for usize {
    fn find<'a, T>(self, mut items: impl Iterator<Item = (&'a str, T)>) -> Option<T> {
        items.nth(self).map(|(_, item)| item)
    }
}

/// A row's values as the server sent them, whatever holds them.
pub(crate) trait Cells {
    /// The type the server reported for the value at `index`, and its
    /// bytes, `None` for `NULL`.
    fn cell<I: Index>(&self, index: I) -> Result<(&str, Option<&[u8]>), sqlx::Error>;
}

impl Cells for sqlx::mysql::MySqlRow {
    fn cell<I: Index>(&self, index: I) -> Result<(&str, Option<&[u8]>), sqlx::Error> {
        let value = self.try_get_unchecked::<Option<&[u8]>, _>(index)?;
        Ok((self.column(index).type_info().name(), value))
    }
}

impl Cells for Record {
    fn cell<I: Index>(&self, index: I) -> Result<(&str, Option<&[u8]>), sqlx::Error> {
        let cells = self.columns.iter().zip(self.values.iter());
        let cells = cells.map(|(c, v)| (c.name.as_str(), (c.ty.as_str(), v.as_deref())));
        let cell = index.find(cells);
        cell.ok_or_else(|| sqlx::Error::ColumnNotFound(format!("{index:?}")))
    }
}

/// The error of a `NULL` read as a value, as sqlx gives it.
pub(crate) fn null(index: impl fmt::Debug) -> sqlx::Error {
    sqlx::Error::ColumnDecode {
        index: format!("{index:?}"),
        source: Box::new(sqlx::error::UnexpectedNullError),
    }
}

#[cfg(test)]
mod tests;
