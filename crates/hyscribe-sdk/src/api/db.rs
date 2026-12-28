// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `$wpdb` (SDK 0.7, ADR 0025). Every statement goes to the host, which
//! parses it, checks it against the manifest's `[database]` and runs it
//! rebuilt with its values bound; what it answers is kept on a [`Db`] as
//! `$wpdb` keeps it.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::ops::Add;

use super::{SdkError, to_wit};
use crate::Value;
use crate::sys::db as wit;

/// `$wpdb->prefix`.
pub fn prefix() -> Result<String, SdkError> {
    wit::prefix()
}

/// `$wpdb->prefix . $name`, as a plugin names its own table.
pub fn table(name: &str) -> Result<String, SdkError> {
    wit::prefix().map(|prefix| prefix + name)
}

/// `$wpdb->get_charset_collate()`.
pub fn charset_collate() -> Result<String, SdkError> {
    wit::charset_collate()
}

/// `dbDelta( $queries )`: `CREATE TABLE` statements of the plugin's own
/// tables, separated by `;`, each definition on a line of its own, in
/// `activate`, `upgrade` and `uninstall` only, before any other statement.
/// The answer is PHP's: what it created, added and changed.
pub fn delta(queries: &str) -> Result<Vec<String>, SdkError> {
    wit::delta(queries)
}

/// `$wpdb->query( "ALTER TABLE ..." )` of an own table, its name with the
/// prefix, for what [`delta`] never does: `DROP PRIMARY KEY`, `DROP INDEX`,
/// `ADD` of a primary key or an index, and `ADD COLUMN`. Needs `[database]
/// alter`, before any statement, in `activate`, in `upgrade` or once
/// `verify_nonce` and `current_user_can` passed in the request.
pub fn alter(sql: &str) -> Result<(), SdkError> {
    crate::sys::own_tables::alter(sql)
}

/// `$wpdb->query( "DROP TABLE IF EXISTS ..." )` of an own table, in
/// `uninstall`, and with `[database] alter` where [`alter`] runs.
pub fn drop(name: &str) -> Result<(), SdkError> {
    wit::drop_table(name)
}

/// `$wpdb->query( "TRUNCATE TABLE ..." )` of an own table.
pub fn truncate(name: &str) -> Result<(), SdkError> {
    wit::truncate_table(name)
}

/// `SHOW TABLES LIKE $table`: whether a table `[database]` grants is there,
/// as an upgrade asks before it changes one.
pub fn table_exists(table: &str) -> Result<bool, SdkError> {
    wit::table_exists(table)
}

/// `SHOW COLUMNS FROM $table LIKE $column`: whether a table `[database]`
/// grants has the column, false for no table.
pub fn column_exists(table: &str, column: &str) -> Result<bool, SdkError> {
    wit::column_exists(table, column)
}

/// `SHOW INDEX FROM $table` of a table `[database]` grants: each index's
/// name (`PRIMARY` for the primary key), its columns in order and whether it
/// is unique, in the server's order.
pub fn indexes(table: &str) -> Result<Vec<(String, Vec<String>, bool)>, SdkError> {
    wit::indexes(table)
}

/// Adds an index the manifest's `[database] indexes` declares, named
/// `table.name`, as a plugin's `ALTER TABLE {$wpdb->comments} ADD INDEX` does,
/// in `activate` and `upgrade` only: false when it is there already, an error
/// when another index has its name.
pub fn add_index(name: &str) -> Result<bool, SdkError> {
    crate::sys::core_indexes::add(name)
}

/// Drops a declared index, in `uninstall` only: false when it is not there, or
/// another active plugin declares it too.
pub fn drop_index(name: &str) -> Result<bool, SdkError> {
    crate::sys::core_indexes::drop(name)
}

pub use crate::sys::transactions::Begun;

/// `START TRANSACTION`, which the host rolls back when the callback that
/// began it returns, traps or runs out of time without [`commit`]. Refused
/// while one is open, so none is committed unasked; [`transaction`] ends
/// its own.
pub fn begin() -> Result<Begun, SdkError> {
    crate::sys::transactions::begin()
}

/// `COMMIT`: an error when nothing was kept.
pub fn commit() -> Result<(), SdkError> {
    crate::sys::transactions::commit()
}

/// `ROLLBACK`.
pub fn rollback() -> Result<(), SdkError> {
    crate::sys::transactions::rollback()
}

/// `work` in a transaction, committed when it answers `Ok` and rolled back
/// when it answers an error. `work` is told whether the transaction is its
/// own or a savepoint in one open already, which may still undo it.
pub fn transaction<T, E: From<SdkError>>(work: impl FnOnce(Begun) -> Result<T, E>) -> Result<T, E> {
    let done = work(begin()?);
    match &done {
        Ok(_) => commit()?,
        Err(_) => rollback()?,
    }
    done
}

/// `$wpdb->prepare( $query, ...$args )`'s query and arguments, kept apart:
/// the host prepares the query and binds the values, so no value ever
/// becomes SQL text. Pieces join with `+` and [`Prepared::join`], as
/// plugins concatenate and implode prepared strings; a `&str` is a piece
/// given as it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Prepared(Vec<wit::Piece>);

/// `$wpdb->prepare( $query, ...$args )`.
pub fn prepare(query: &str, args: &[Value]) -> Prepared {
    Prepared(vec![(query.into(), Some(to_wit(args)))])
}

impl Prepared {
    /// `implode( $separator, $pieces )`.
    pub fn join(separator: &str, pieces: impl IntoIterator<Item = Prepared>) -> Prepared {
        let mut joined = Prepared::default();
        for (i, piece) in pieces.into_iter().enumerate() {
            if i > 0 {
                joined = joined + separator;
            }
            joined = joined + piece;
        }
        joined
    }
}

impl From<&str> for Prepared {
    fn from(query: &str) -> Prepared {
        Prepared(vec![(query.into(), None)])
    }
}

impl From<String> for Prepared {
    fn from(query: String) -> Prepared {
        Prepared(vec![(query, None)])
    }
}

impl Add for Prepared {
    type Output = Prepared;

    fn add(mut self, more: Prepared) -> Prepared {
        self.0.extend(more.0);
        self
    }
}

impl Add<&str> for Prepared {
    type Output = Prepared;

    fn add(self, more: &str) -> Prepared {
        self + Prepared::from(more)
    }
}

/// `$wpdb->esc_like( $text )`: `\`, `%` and `_` escaped with `\`, for a
/// `LIKE` pattern passed to `prepare()`.
pub fn esc_like(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '\\' | '%' | '_') {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    escaped
}

/// `get_results()`'s `$output`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    /// `OBJECT`: each row by column name.
    Object,
    /// `OBJECT_K`: the rows by their first field.
    ObjectK,
    /// `ARRAY_A`: each row by column name.
    ArrayA,
    /// `ARRAY_N`: each row's fields in order.
    ArrayN,
}

/// A field's value as `$wpdb` gives it: its text, `None` for `NULL`.
pub type Field = Option<Vec<u8>>;

/// A row as `get_row()` gives it: each field under its column's name, in
/// the columns' order; a name given twice holds the later field in the
/// first one's place, as PHP's object does.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row(pub Vec<(String, Field)>);

impl Row {
    fn of(columns: &[String], values: Vec<Field>) -> Row {
        let mut row: Vec<(String, Field)> = Vec::with_capacity(columns.len());
        for (column, value) in columns.iter().zip(values) {
            match row.iter_mut().find(|(name, _)| name == column) {
                Some((_, field)) => *field = value,
                None => row.push((column.clone(), value)),
            }
        }
        Row(row)
    }

    /// `$row->$column`.
    pub fn get(&self, column: &str) -> Option<&Field> {
        let found = self.0.iter().find(|(name, _)| name == column);
        found.map(|(_, field)| field)
    }

    /// `$row->$column` as text: none for `NULL`, a column it does not
    /// have, or bytes that are not UTF-8.
    pub fn text(&self, column: &str) -> Option<&str> {
        let field = self.get(column)?.as_deref();
        field.and_then(|bytes| core::str::from_utf8(bytes).ok())
    }

    /// `array_values( get_object_vars( $row ) )`.
    pub fn values(&self) -> Vec<Field> {
        self.0.iter().map(|(_, field)| field.clone()).collect()
    }
}

/// What `get_results()` answers for each `$output`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Results {
    /// `OBJECT` and `ARRAY_A`.
    Rows(Vec<Row>),
    /// `OBJECT_K`: each row under its first field (`NULL` as `''`), the
    /// first row with a key kept.
    Keyed(Vec<(Vec<u8>, Row)>),
    /// `ARRAY_N`.
    Numbered(Vec<Vec<Field>>),
}

/// `$wpdb->field_types`, as `wp_set_wpdb_vars()` sets them: the columns
/// the helpers write as `%d` when not told a format.
const FIELD_TYPES: [&str; 34] = [
    "post_author",
    "post_parent",
    "menu_order",
    "term_id",
    "term_group",
    "term_taxonomy_id",
    "parent",
    "count",
    "object_id",
    "term_order",
    "ID",
    "comment_ID",
    "comment_post_ID",
    "comment_parent",
    "user_id",
    "link_id",
    "link_owner",
    "link_rating",
    "option_id",
    "blog_id",
    "meta_id",
    "post_id",
    "user_status",
    "umeta_id",
    "comment_karma",
    "comment_count",
    "active",
    "cat_id",
    "deleted",
    "lang_id",
    "mature",
    "public",
    "site_id",
    "spam",
];

/// A column and its value, as the helpers take `$data` and `$where`.
pub type Column<'a> = (&'a str, Value);

/// `process_field_formats()`: each field's format, the given ones in turn
/// and the first once they run out, else `%d` for a field of
/// [`FIELD_TYPES`] and `%s` for the rest.
fn formats<'a>(data: &[Column<'_>], format: &[&'a str]) -> Vec<&'a str> {
    let mut given = format.iter().copied();
    let first = format.first().copied().unwrap_or("%s");
    let typed = |field: &str| match FIELD_TYPES.contains(&field) {
        true => "%d",
        false => "%s",
    };
    let shifted = |given: Option<&'a str>| given.filter(|f| !f.is_empty() && *f != "0");
    let formats = data.iter().map(|(field, _)| match format.is_empty() {
        true => typed(field),
        false => shifted(given.next()).unwrap_or(first),
    });
    formats.collect()
}

/// `$where` as `update()` and `delete()` write it with its `formats`, its
/// values added to `values`.
fn conditions(fields: &[Column<'_>], formats: &[&str], values: &mut Vec<Value>) -> String {
    let conditions = fields.iter().zip(formats).map(|((field, value), format)| {
        if *value == Value::Null {
            return format!("`{field}` IS NULL");
        }
        values.push(value.clone());
        format!("`{field}` = {format}")
    });
    conditions.collect::<Vec<_>>().join(" AND ")
}

/// The leading keyword of `query`, as `$wpdb->query()` tells statements
/// apart.
fn verb(query: &str) -> &str {
    query.split(' ').next().unwrap_or_default()
}

const WRITES: [&str; 4] = ["INSERT", "REPLACE", "UPDATE", "DELETE"];

/// `$wpdb`: what the last statement left. Each call runs one statement.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Db {
    /// `$wpdb->insert_id`: the row an `INSERT` or `REPLACE` made.
    pub insert_id: u64,
    /// `$wpdb->rows_affected` of the last write.
    pub rows_affected: u64,
    /// `$wpdb->num_rows` of the last `SELECT`.
    pub num_rows: u64,
    /// `$wpdb->last_error`: the server's error, or why the host refused
    /// the statement; empty when it ran.
    pub last_error: String,
    /// `$wpdb->last_query`: the statement as the host rebuilt and ran it,
    /// `?` for each value.
    pub last_query: String,
}

impl Db {
    /// Runs `statement` as `$wpdb->query()` does: its columns and rows,
    /// none when it failed.
    fn run(&mut self, statement: Prepared) -> Option<(Vec<String>, Vec<Vec<Field>>)> {
        (self.rows_affected, self.num_rows) = (0, 0);
        self.last_error.clear();
        self.last_query.clear();
        let answer = match wit::query(&statement.0) {
            Ok(answer) => answer,
            Err(refused) => {
                self.last_error = reason(refused);
                return None;
            }
        };
        let (query, columns, rows, rows_affected, insert_id, error) = answer;
        self.last_query = query;
        let verb = verb(&self.last_query);
        let inserts = ["INSERT", "REPLACE"].contains(&verb);
        if let Some(error) = error {
            if inserts {
                self.insert_id = 0;
            }
            self.last_error = error;
            return None;
        }
        if WRITES.contains(&verb) {
            self.rows_affected = rows_affected;
        } else if verb != "TRUNCATE" {
            self.num_rows = u64::try_from(rows.len()).unwrap_or(u64::MAX);
        }
        if inserts {
            self.insert_id = insert_id;
        }
        Some((columns, rows))
    }

    /// The rows `query` selects, none when it failed.
    fn rows(&mut self, query: Prepared) -> Vec<Row> {
        let ran = self.run(query).unwrap_or_default();
        let (columns, rows) = ran;
        rows.into_iter().map(|row| Row::of(&columns, row)).collect()
    }

    /// `$wpdb->query( $query )`: the rows a write changed or a `SELECT`
    /// found, 1 (PHP's `true`) for a `TRUNCATE`, none (`false`) when it
    /// failed.
    pub fn query(&mut self, query: impl Into<Prepared>) -> Option<u64> {
        self.run(query.into())?;
        let verb = verb(&self.last_query);
        Some(match verb {
            "TRUNCATE" => 1,
            _ if WRITES.contains(&verb) => self.rows_affected,
            _ => self.num_rows,
        })
    }

    /// `$wpdb->get_results( $query, $output )`: empty when it failed.
    pub fn get_results(&mut self, query: impl Into<Prepared>, output: Output) -> Results {
        let rows = self.rows(query.into());
        match output {
            Output::Object | Output::ArrayA => Results::Rows(rows),
            Output::ArrayN => Results::Numbered(rows.iter().map(Row::values).collect()),
            Output::ObjectK => {
                let mut keyed: Vec<(Vec<u8>, Row)> = Vec::new();
                for row in rows {
                    let first = row.0.first().and_then(|(_, field)| field.clone());
                    let key = first.unwrap_or_default();
                    if !keyed.iter().any(|(kept, _)| *kept == key) {
                        keyed.push((key, row));
                    }
                }
                Results::Keyed(keyed)
            }
        }
    }

    /// `$wpdb->get_row( $query, OBJECT, $y )`: the row at offset `y`.
    pub fn get_row(&mut self, query: impl Into<Prepared>, y: usize) -> Option<Row> {
        self.rows(query.into()).into_iter().nth(y)
    }

    /// `$wpdb->get_var( $query, $x, $y )`: field `x` of row `y`, none for
    /// `NULL` and for `''`, as PHP answers `null` for both.
    pub fn get_var(&mut self, query: impl Into<Prepared>, x: usize, y: usize) -> Field {
        let row = self.get_row(query, y)?;
        var(&row, x)
    }

    /// `$wpdb->get_col( $query, $x )`: field `x` of each row, as `get_var()`
    /// gives it.
    pub fn get_col(&mut self, query: impl Into<Prepared>, x: usize) -> Vec<Field> {
        let rows = self.rows(query.into());
        rows.iter().map(|row| var(row, x)).collect()
    }

    /// `process_fields()`: each text value checked against its column's
    /// character set and length, as PHP checks it before it writes. A value
    /// PHP would cut or strip answers none, with PHP's `last_error`; one
    /// only the server's conversion could check is refused too.
    fn processed(&mut self, table: &str, fields: &[Column<'_>], formats: &[&str]) -> Option<()> {
        let checked = |format: &&str| !matches!(*format, "%d" | "%f");
        if !formats.iter().any(checked) {
            return Some(());
        }
        let columns = match wit::columns(table) {
            Ok(columns) => columns,
            Err(refused) => {
                self.last_error = reason(refused);
                return None;
            }
        };
        let mut failed = Vec::new();
        for ((field, value), _) in fields
            .iter()
            .zip(formats)
            .filter(|(_, format)| checked(format))
        {
            let Value::Text(text) = value else { continue };
            let charset = column_charset(&columns, field);
            match changed(text, charset.as_deref(), column_length(&columns, field)) {
                Some(true) => failed.push(*field),
                Some(false) => {}
                None => {
                    let charset = charset.unwrap_or_default();
                    self.last_error = format!(
                        "{field} is in the character set {charset}, whose conversion the host does not serve"
                    );
                    return None;
                }
            }
        }
        if failed.is_empty() {
            return Some(());
        }
        self.last_error = processing_failed(&failed);
        None
    }

    /// `$wpdb->insert( $table, $data, $format )`: the rows written, none
    /// when it failed.
    pub fn insert(&mut self, table: &str, data: &[Column<'_>], format: &[&str]) -> Option<u64> {
        self.insert_replace(table, data, format, "INSERT")
    }

    /// `$wpdb->replace( $table, $data, $format )`.
    pub fn replace(&mut self, table: &str, data: &[Column<'_>], format: &[&str]) -> Option<u64> {
        self.insert_replace(table, data, format, "REPLACE")
    }

    /// `_insert_replace_helper()`: the statement PHP prepares.
    fn insert_replace(
        &mut self,
        table: &str,
        data: &[Column<'_>],
        format: &[&str],
        kind: &str,
    ) -> Option<u64> {
        self.insert_id = 0;
        let formats = formats(data, format);
        self.processed(table, data, &formats)?;
        let mut values = Vec::new();
        let placeholders = data
            .iter()
            .zip(formats)
            .map(|((_, value), format)| match value {
                Value::Null => "NULL",
                value => {
                    values.push(value.clone());
                    format
                }
            });
        let placeholders = placeholders.collect::<Vec<_>>().join(", ");
        let fields = data.iter().map(|(field, _)| *field).collect::<Vec<_>>();
        let fields = fields.join("`, `");
        let sql = format!("{kind} INTO `{table}` (`{fields}`) VALUES ({placeholders})");
        self.query(prepare(&sql, &values))
    }

    /// `$wpdb->update( $table, $data, $where, $format, $where_format )`.
    pub fn update(
        &mut self,
        table: &str,
        data: &[Column<'_>],
        where_: &[Column<'_>],
        format: &[&str],
        where_format: &[&str],
    ) -> Option<u64> {
        let (formats, where_formats) = (formats(data, format), formats(where_, where_format));
        self.processed(table, data, &formats)?;
        self.processed(table, where_, &where_formats)?;
        let mut values = Vec::new();
        let fields = data
            .iter()
            .zip(formats)
            .map(|((field, value), format)| match value {
                Value::Null => format!("`{field}` = NULL"),
                value => {
                    values.push(value.clone());
                    format!("`{field}` = {format}")
                }
            });
        let fields = fields.collect::<Vec<_>>().join(", ");
        let conditions = conditions(where_, &where_formats, &mut values);
        let sql = format!("UPDATE `{table}` SET {fields} WHERE {conditions}");
        self.query(prepare(&sql, &values))
    }

    /// `$wpdb->delete( $table, $where, $where_format )`.
    pub fn delete(
        &mut self,
        table: &str,
        where_: &[Column<'_>],
        where_format: &[&str],
    ) -> Option<u64> {
        let where_formats = formats(where_, where_format);
        self.processed(table, where_, &where_formats)?;
        let mut values = Vec::new();
        let conditions = conditions(where_, &where_formats, &mut values);
        let sql = format!("DELETE FROM `{table}` WHERE {conditions}");
        self.query(prepare(&sql, &values))
    }
}

/// Why the host refused or failed a call, as `last_error` keeps it.
fn reason(error: SdkError) -> String {
    match error {
        SdkError::Denied(why) | SdkError::Invalid(why) | SdkError::Failed(why) => why,
    }
}

/// `process_fields()`'s `last_error` for the fields whose values failed.
fn processing_failed(fields: &[&str]) -> String {
    match fields {
        [field] => format!(
            "WordPress database error: Processing the value for the following field failed: \
             {field}. The supplied value may be too long or contains invalid data."
        ),
        fields => format!(
            "WordPress database error: Processing the values for the following fields failed: \
             {}. The supplied values may be too long or contain invalid data.",
            fields.join(", ")
        ),
    }
}

/// A column as `SHOW FULL COLUMNS` lists it: name, type and collation.
type ColumnMeta = (String, String, Option<String>);

/// Column types `get_table_charset()` takes a whole table for binary by.
const BINARY_TYPES: [&str; 6] = [
    "BINARY",
    "VARBINARY",
    "TINYBLOB",
    "MEDIUMBLOB",
    "BLOB",
    "LONGBLOB",
];

/// The character set of a collation: its first part.
fn charset_of(collation: &str) -> &str {
    collation.split('_').next().unwrap_or_default()
}

/// `get_table_charset()`: the table's one character set, none for a table
/// without text columns, `binary` for one with a binary column.
fn table_charset(columns: &[ColumnMeta]) -> Option<String> {
    let mut charsets: Vec<String> = Vec::new();
    for (_, ty, collation) in columns {
        let collation = collation.as_deref().unwrap_or_default();
        let charset = charset_of(collation).to_ascii_lowercase();
        if !collation.is_empty() && !charsets.contains(&charset) {
            charsets.push(charset);
        }
        let ty = ty
            .split('(')
            .next()
            .unwrap_or_default()
            .to_ascii_uppercase();
        if BINARY_TYPES.contains(&ty.as_str()) {
            return Some("binary".into());
        }
    }
    if let Some(at) = charsets.iter().position(|charset| charset == "utf8mb3") {
        charsets.remove(at);
        if !charsets.iter().any(|charset| charset == "utf8") {
            charsets.push("utf8".into());
        }
    }
    if charsets.len() > 1 {
        charsets.retain(|charset| charset != "latin1");
        let utf8 = ["utf8", "utf8mb4"]
            .iter()
            .all(|both| charsets.iter().any(|c| c == both));
        if charsets.len() > 1 {
            return Some(
                if utf8 && charsets.len() == 2 {
                    "utf8"
                } else {
                    "ascii"
                }
                .into(),
            );
        }
    }
    charsets.pop()
}

/// The column named `field`, as PHP finds it: in any case.
fn column<'a>(columns: &'a [ColumnMeta], field: &str) -> Option<&'a ColumnMeta> {
    columns
        .iter()
        .find(|(name, ..)| name.eq_ignore_ascii_case(field))
}

/// `get_col_charset()`: the column's character set, none for a column
/// without a collation; the table's for a column it does not have.
fn column_charset(columns: &[ColumnMeta], field: &str) -> Option<String> {
    match column(columns, field) {
        None => table_charset(columns),
        Some((_, _, collation)) => {
            let collation = collation
                .as_deref()
                .filter(|collation| !collation.is_empty());
            collation.map(|collation| charset_of(collation).into())
        }
    }
}

/// `get_col_length()`: whether the column counts bytes rather than
/// characters, and how many it holds; none for a type without a length.
fn column_length(columns: &[ColumnMeta], field: &str) -> Option<(bool, u64)> {
    let (_, ty, _) = column(columns, field)?;
    let (name, rest) = ty.split_once('(').unwrap_or((ty, ""));
    // PHP's `(int)` of what follows the parenthesis: its leading digits.
    let digits = rest
        .trim_start_matches(')')
        .bytes()
        .take_while(u8::is_ascii_digit);
    let length = digits.fold(0u64, |n, d| {
        n.saturating_mul(10).saturating_add(u64::from(d - b'0'))
    });
    match name.to_ascii_lowercase().as_str() {
        "char" | "varchar" => Some((false, length)),
        "binary" | "varbinary" => Some((true, length)),
        "tinyblob" | "tinytext" => Some((true, 255)),
        "blob" | "text" => Some((true, 65_535)),
        "mediumblob" | "mediumtext" => Some((true, 16_777_215)),
        "longblob" | "longtext" => Some((true, 4_294_967_295)),
        _ => None,
    }
}

/// Whether `strip_invalid_text()` changes `value` for a column of
/// `charset` and `length`, which makes `process_fields()` fail; none where
/// PHP would ask the server to convert it.
fn changed(value: &str, charset: Option<&str>, length: Option<(bool, u64)>) -> Option<bool> {
    let Some(charset) = charset else {
        return Some(false);
    };
    let (by_bytes, length) = match length {
        Some((by_bytes, length)) => (by_bytes, Some(length)),
        None => (false, None),
    };
    let longer = |count: usize| {
        length.is_some_and(|length| u64::try_from(count).unwrap_or(u64::MAX) > length)
    };
    let plain = charset == "latin1" || value.is_ascii();
    if (by_bytes || plain) && longer(value.len()) {
        return Some(true);
    }
    if plain {
        return Some(false);
    }
    if !matches!(charset, "utf8" | "utf8mb3" | "utf8mb4") {
        return None;
    }
    // Without `utf8mb4`, the four-byte characters are stripped.
    let stripped = charset != "utf8mb4" && value.chars().any(|c| c.len_utf8() == 4);
    Some(stripped || longer(value.chars().count()))
}

/// Field `x` of `row`, none for `NULL` and `''`.
fn var(row: &Row, x: usize) -> Field {
    let field = row.0.get(x).and_then(|(_, field)| field.clone());
    field.filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests;
