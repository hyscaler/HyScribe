// SPDX-License-Identifier: AGPL-3.0-or-later

//! The meta functions' writes (`add_metadata()`, `update_metadata()`,
//! `delete_metadata()` and `delete_metadata_by_mid()`), for the four meta tables.

use super::{Named, Table, Write};

use crate::{Columns, DbError, Sql, ids_or_none, list};

/// What a meta row belongs to, which names its table.
#[derive(Clone, Copy, Debug)]
pub enum Meta {
    /// `{prefix}postmeta`.
    Post,
    /// `{prefix}commentmeta`.
    Comment,
    /// `{prefix}termmeta`.
    Term,
    /// `{prefix}usermeta`.
    User,
}

/// The statements of one meta table.
struct Statements {
    table: Table,
    add: &'static str,
    update: &'static str,
    update_from: &'static str,
    delete: &'static str,
    ids: &'static str,
    ids_valued: &'static str,
    ids_of_key: &'static str,
    ids_of_key_valued: &'static str,
    object_ids: &'static str,
    object_meta: &'static str,
    /// The rows of several objects, up to their list and after it.
    of_objects: [&'static str; 2],
    value: &'static str,
    row: &'static str,
    set_row: &'static str,
}

/// The statements of the meta table `$table`, whose object column is
/// `$object` and whose ID column is `$id`.
macro_rules! statements {
    ($table:ident, $name:literal, $object:literal, $id:literal) => {
        Statements {
            table: Table::$table,
            add: concat!(
                "INSERT INTO {prefix}",
                $name,
                " (",
                $object,
                ", meta_key, meta_value) VALUES (?, ?, ?)"
            ),
            update: concat!(
                "UPDATE {prefix}",
                $name,
                " SET meta_value = ? WHERE ",
                $object,
                " = ? AND meta_key = ?"
            ),
            update_from: concat!(
                "UPDATE {prefix}",
                $name,
                " SET meta_value = ? WHERE ",
                $object,
                " = ? AND meta_key = ? AND meta_value = ?"
            ),
            delete: concat!("DELETE FROM {prefix}", $name, " WHERE ", $id, " IN ("),
            ids: concat!(
                "SELECT ",
                $id,
                " FROM {prefix}",
                $name,
                " WHERE meta_key = ? AND ",
                $object,
                " = ?"
            ),
            ids_valued: concat!(
                "SELECT ",
                $id,
                " FROM {prefix}",
                $name,
                " WHERE meta_key = ? AND ",
                $object,
                " = ? AND meta_value = ?"
            ),
            ids_of_key: concat!(
                "SELECT ",
                $id,
                " FROM {prefix}",
                $name,
                " WHERE meta_key = ?"
            ),
            ids_of_key_valued: concat!(
                "SELECT ",
                $id,
                " FROM {prefix}",
                $name,
                " WHERE meta_key = ? AND meta_value = ?"
            ),
            object_ids: concat!(
                "SELECT ",
                $id,
                " FROM {prefix}",
                $name,
                " WHERE ",
                $object,
                " = ?"
            ),
            object_meta: concat!(
                "SELECT meta_key, meta_value FROM {prefix}",
                $name,
                " WHERE ",
                $object,
                " = ? ORDER BY ",
                $id
            ),
            of_objects: [
                concat!(
                    "SELECT ",
                    $object,
                    " AS object_id, meta_key, meta_value FROM {prefix}",
                    $name,
                    " WHERE ",
                    $object,
                    " IN ("
                ),
                concat!(" ORDER BY ", $id),
            ],
            value: concat!(
                "SELECT meta_value FROM {prefix}",
                $name,
                " WHERE ",
                $object,
                " = ? AND meta_key = ? ORDER BY ",
                $id,
                " LIMIT 1"
            ),
            row: concat!(
                "SELECT ",
                $object,
                " AS object_id, meta_key, meta_value FROM {prefix}",
                $name,
                " WHERE ",
                $id,
                " = ?"
            ),
            set_row: concat!(
                "UPDATE {prefix}",
                $name,
                " SET meta_key = ?, meta_value = ? WHERE ",
                $id,
                " = ?"
            ),
        }
    };
}

const POST: Statements = statements!(Postmeta, "postmeta", "post_id", "meta_id");
const COMMENT: Statements = statements!(Commentmeta, "commentmeta", "comment_id", "meta_id");
const TERM: Statements = statements!(Termmeta, "termmeta", "term_id", "meta_id");
const USER: Statements = statements!(Usermeta, "usermeta", "user_id", "umeta_id");

impl Meta {
    fn statements(self) -> &'static Statements {
        match self {
            Meta::Post => &POST,
            Meta::Comment => &COMMENT,
            Meta::Term => &TERM,
            Meta::User => &USER,
        }
    }

    /// The table its rows are in.
    pub fn table(self) -> Table {
        self.statements().table
    }

    /// The statement of several objects' rows, around the list of them.
    pub(crate) fn of_objects(self) -> [&'static str; 2] {
        self.statements().of_objects
    }
}

impl Write<'_> {
    /// `add_metadata()`'s `INSERT`: the new row's ID. `None` stores NULL,
    /// as `wpdb` does for PHP's `null`.
    pub async fn add_meta(
        &mut self,
        meta: Meta,
        object: u64,
        key: &str,
        value: Option<&[u8]>,
    ) -> Result<u64, DbError> {
        let s = meta.statements();
        let query = self.sql(s.add).bind(object).bind(key).bind(value);
        self.insert_named(Named::Meta(s.table, key), query).await
    }

    /// `update_metadata()`'s `UPDATE` of every `key` row of `object`.
    pub async fn update_meta(
        &mut self,
        meta: Meta,
        object: u64,
        key: &str,
        value: Option<&[u8]>,
    ) -> Result<u64, DbError> {
        let s = meta.statements();
        let query = self.sql(s.update).bind(value).bind(object).bind(key);
        self.change_named(Named::Meta(s.table, key), query).await
    }

    /// `update_metadata()` with a previous value: only the `key` rows of
    /// `object` holding `previous`.
    pub async fn update_meta_from(
        &mut self,
        meta: Meta,
        (object, key): (u64, &str),
        previous: &[u8],
        value: Option<&[u8]>,
    ) -> Result<u64, DbError> {
        let s = meta.statements();
        let query = self.sql(s.update_from).bind(value).bind(object).bind(key);
        let query = query.bind(previous);
        self.change_named(Named::Meta(s.table, key), query).await
    }

    /// `delete_metadata()`'s and `delete_metadata_by_mid()`'s `DELETE` of
    /// the rows `ids`.
    pub async fn delete_meta(&mut self, meta: Meta, ids: &[u64]) -> Result<u64, DbError> {
        let s = meta.statements();
        let mut sql = Sql::new(s.delete);
        list(&mut sql, ids_or_none(ids));
        let query = sql.query(&self.writer.prefix);
        self.change(s.table, query).await
    }

    /// The `key` rows of `object`, as `update_metadata()` and
    /// `delete_metadata()` find them.
    pub async fn meta_ids(
        &mut self,
        meta: Meta,
        object: u64,
        key: &str,
    ) -> Result<Vec<u64>, DbError> {
        let query = self.sql(meta.statements().ids).bind(key).bind(object);
        self.ids(query).await
    }

    /// The `key` rows of `object` holding `value`, as `delete_metadata()`
    /// finds them.
    pub async fn meta_ids_valued(
        &mut self,
        meta: Meta,
        (object, key): (u64, &str),
        value: &[u8],
    ) -> Result<Vec<u64>, DbError> {
        let query = self
            .sql(meta.statements().ids_valued)
            .bind(key)
            .bind(object);
        self.ids(query.bind(value)).await
    }

    /// The `key` rows of every object, as `delete_metadata()` finds them to
    /// delete them all.
    pub async fn meta_ids_of_key(&mut self, meta: Meta, key: &str) -> Result<Vec<u64>, DbError> {
        let query = self.sql(meta.statements().ids_of_key).bind(key);
        self.ids(query).await
    }

    /// The `key` rows of every object holding `value`.
    pub async fn meta_ids_of_key_valued(
        &mut self,
        meta: Meta,
        key: &str,
        value: &[u8],
    ) -> Result<Vec<u64>, DbError> {
        let query = self
            .sql(meta.statements().ids_of_key_valued)
            .bind(key)
            .bind(value);
        self.ids(query).await
    }

    /// The first `key` value of `object`, as `get_metadata()` reads a
    /// single one, `None` for a NULL as for no row.
    pub async fn meta_value(
        &mut self,
        meta: Meta,
        object: u64,
        key: &str,
    ) -> Result<Option<Vec<u8>>, DbError> {
        let query = self.sql(meta.statements().value).bind(object).bind(key);
        let row = self.optional(query).await?;
        row.map(|row| {
            let mut c = Columns::new(&row);
            let value = c.nullable("meta_value");
            c.finish(value)
        })
        .transpose()
        .map(Option::flatten)
    }

    /// `get_metadata_by_mid()`'s row: its object, key and value, a NULL key
    /// empty and a NULL value `None`.
    pub async fn meta_row(
        &mut self,
        meta: Meta,
        id: u64,
    ) -> Result<Option<(u64, Vec<u8>, Option<Vec<u8>>)>, DbError> {
        let query = self.sql(meta.statements().row).bind(id);
        let Some(row) = self.optional(query).await? else {
            return Ok(None);
        };
        let mut c = Columns::new(&row);
        let object = c.integer("object_id");
        let object = c.finish(object)?;
        let fields = metadata(std::slice::from_ref(&row))?.pop();
        Ok(fields.map(|(key, value)| (object, key, value)))
    }

    /// `update_metadata_by_mid()`'s `UPDATE` of the row `id`.
    pub async fn set_meta_row(
        &mut self,
        meta: Meta,
        id: u64,
        key: &str,
        value: Option<&[u8]>,
    ) -> Result<u64, DbError> {
        let s = meta.statements();
        let query = self.sql(s.set_row).bind(key).bind(value).bind(id);
        self.change_named(Named::Meta(s.table, key), query).await
    }

    /// Every meta row of `object`, as deleting the object finds them.
    pub async fn object_meta_ids(&mut self, meta: Meta, object: u64) -> Result<Vec<u64>, DbError> {
        let query = self.sql(meta.statements().object_ids).bind(object);
        self.ids(query).await
    }

    /// Every meta row of `object`, keys and values in ID order, as
    /// `update_meta_cache()` reads them; a NULL key is empty and a NULL value
    /// is `None`.
    pub async fn object_meta(
        &mut self,
        meta: Meta,
        object: u64,
    ) -> Result<Vec<(Vec<u8>, Option<Vec<u8>>)>, DbError> {
        let query = self.sql(meta.statements().object_meta).bind(object);
        let rows = self.rows(query).await?;
        metadata(&rows)
    }
}

impl crate::Db {
    /// The metadata cache rows in ID order, including NULLs. A user's
    /// complete set can include secrets, so keep it out of the shared cache.
    pub async fn object_meta(
        &self,
        meta: Meta,
        object: u64,
    ) -> Result<Vec<(Vec<u8>, Option<Vec<u8>>)>, DbError> {
        let sql = Sql::new(meta.statements().object_meta).and(object);
        let rows = self.fetch(sql, false).await?;
        metadata(&rows)
    }
}

/// An object's metadata rows, keys and values.
pub(crate) type Metadata = Vec<(Vec<u8>, Option<Vec<u8>>)>;

pub(crate) fn metadata(rows: &[crate::Record]) -> Result<Metadata, DbError> {
    rows.iter()
        .map(|row| {
            let mut c = Columns::new(row);
            let key = c.nullable("meta_key").unwrap_or_default();
            let value = c.nullable("meta_value");
            c.finish((key, value))
        })
        .collect()
}
