// SPDX-License-Identifier: AGPL-3.0-or-later

//! What a request keeps of the options, posts and metadata its extensions
//! read, as PHP's object cache does within one request: the autoloaded
//! options read once, an option, a post or an object's metadata once, the
//! metadata of a query's posts together. An answer is kept under its table's
//! generation (ADR 0026), so a write committed in this process, the request's
//! own among them, is read again. Secrets and roles are never kept. A table's
//! columns are read once too, as `$wpdb` keeps them.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use hyscribe_model::Post;

use crate::cache::{Options, Table, Tables, lock, named};
use crate::record::Record;
use crate::statement::Column;
use crate::write::{Meta, OptionPair};
use crate::{Bind, Columns, Db, DbError, Metadata, Sql, list};

/// The most bytes of options read by name, posts and metadata a request keeps.
const MOST: usize = 16 << 20;

/// What an entry takes beside its names and values.
const ENTRY: usize = 64;

/// The posts of one query whose metadata is read together, and how many
/// such groups wait for a first read.
const GROUP: usize = 32;
const GROUPS: usize = 32;

/// An answer and the generation of its table before it was read.
type At<T> = (u64, T);

#[derive(Default)]
struct Held {
    autoloaded: Option<At<Arc<Options>>>,
    options: HashMap<String, At<Option<Vec<u8>>>>,
    pairs: HashMap<String, At<OptionPair>>,
    meta: HashMap<(Table, u64), At<Arc<Metadata>>>,
    posts: HashMap<u64, At<Option<Post>>>,
    /// Posts queried whose metadata was not read yet.
    queried: Vec<Vec<u64>>,
    /// The columns of the tables an extension wrote to by array: only its
    /// activation, upgrade and removal change them, never on a request's store.
    columns: HashMap<String, Vec<Column>>,
    bytes: usize,
}

impl Held {
    /// Makes room for `bytes` more, dropping everything read by name past
    /// [`MOST`]; false for an answer larger than that.
    fn room(&mut self, bytes: usize) -> bool {
        if bytes > MOST {
            return false;
        }
        if self.bytes + bytes > MOST {
            self.options.clear();
            self.pairs.clear();
            self.meta.clear();
            self.posts.clear();
            self.bytes = 0;
        }
        self.bytes += bytes;
        true
    }

    /// Has `put` keep an answer of `bytes`, if there is room for it.
    fn keep(&mut self, bytes: usize, put: impl FnOnce(&mut Held)) {
        if self.room(bytes) {
            put(self);
        }
    }

    fn post(&mut self, at: u64, id: u64, post: Option<Post>) {
        let texts = post.as_ref().map_or(0, |post| {
            post.content.len() + post.title.len() + post.excerpt.len() + size_of::<Post>()
        });
        self.keep(ENTRY + texts, |held| {
            held.posts.insert(id, (at, post));
        });
    }
}

/// The answer of `entry`, while its table is still at `generation`.
fn fresh<T: Clone>(entry: Option<&At<T>>, generation: u64) -> Option<T> {
    entry
        .filter(|(at, _)| *at == generation)
        .map(|(_, answer)| answer.clone())
}

/// One request's answers, shared by the clones of its [`Db`].
#[derive(Default)]
pub(crate) struct Kept(Mutex<Held>);

impl std::fmt::Debug for Kept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Kept")
    }
}

impl Kept {
    /// The option `name`: from the autoloaded ones, else by name.
    pub(crate) async fn option(&self, db: &Db, name: &str) -> Result<Option<Vec<u8>>, DbError> {
        if named(name.as_bytes()) {
            return db.option_by_name(name).await;
        }
        let at = db.generation(Table::Options);
        let held = {
            let held = lock(&self.0);
            let by_name = fresh(held.options.get(name), at);
            (by_name, fresh(held.autoloaded.as_ref(), at))
        };
        let autoloaded = match held {
            (Some(answer), _) => return Ok(answer),
            (None, Some(options)) => options,
            (None, None) => {
                let options = Arc::new(db.read_autoloaded().await?);
                lock(&self.0).autoloaded = Some((at, Arc::clone(&options)));
                options
            }
        };
        if let Some(value) = autoloaded.get(name) {
            return Ok(Some(value.clone()));
        }
        let answer = db.option_by_name(name).await?;
        let bytes = ENTRY + name.len() + answer.as_ref().map_or(0, Vec::len);
        lock(&self.0).keep(bytes, |held| {
            held.options.insert(name.to_string(), (at, answer.clone()));
        });
        Ok(answer)
    }

    /// The two options of a transient, read together.
    pub(crate) async fn pair(
        &self,
        db: &Db,
        option: &str,
        timeout: &str,
    ) -> Result<OptionPair, DbError> {
        if named(option.as_bytes()) {
            return db.read_pair(option, timeout).await;
        }
        let at = db.generation(Table::Options);
        if let Some(pair) = fresh(lock(&self.0).pairs.get(option), at) {
            return Ok(pair);
        }
        let pair = db.read_pair(option, timeout).await?;
        let texts = [&pair.1, &pair.2].into_iter().flatten().map(Vec::len);
        let bytes = 2 * ENTRY + option.len() + texts.sum::<usize>();
        lock(&self.0).keep(bytes, |held| {
            held.pairs.insert(option.to_string(), (at, pair.clone()));
        });
        Ok(pair)
    }

    /// The columns of `table`, which must be there.
    pub(crate) async fn columns(&self, db: &Db, table: &str) -> Result<Vec<Column>, DbError> {
        if let Some(columns) = lock(&self.0).columns.get(table) {
            return Ok(columns.clone());
        }
        let columns = db.read_columns(table).await?;
        let listed = columns.clone();
        lock(&self.0).columns.insert(table.to_string(), listed);
        Ok(columns)
    }

    /// The post `id`, once a query or a read by ID has answered it.
    pub(crate) async fn post(&self, db: &Db, id: u64) -> Result<Option<Post>, DbError> {
        let at = db.generation(Table::Posts);
        if let Some(post) = fresh(lock(&self.0).posts.get(&id), at) {
            return Ok(post);
        }
        let post = db.post_by_id(id).await?;
        lock(&self.0).post(at, id, post.clone());
        Ok(post)
    }

    /// Keeps the posts a query answered, read when their table was at `at`.
    /// The first read of one's metadata reads them all, as
    /// `update_meta_cache()` does.
    pub(crate) fn queried(&self, at: u64, posts: &[Post]) {
        let ids: Vec<u64> = posts.iter().map(|post| post.id).collect();
        let mut held = lock(&self.0);
        for post in posts {
            held.post(at, post.id, Some(post.clone()));
        }
        let groups = ids.chunks(GROUP).filter(|group| group.len() > 1);
        let groups = groups.map(<[u64]>::to_vec).take(GROUPS);
        held.queried.extend(groups);
        let over = held.queried.len().saturating_sub(GROUPS);
        held.queried.drain(..over);
    }

    /// The metadata of `object` without its secrets, in row order.
    pub(crate) async fn meta(
        &self,
        db: &Db,
        meta: Meta,
        object: u64,
    ) -> Result<Arc<Metadata>, DbError> {
        let table = meta.table();
        let at = db.generation(table);
        let group = {
            let mut held = lock(&self.0);
            if let Some(rows) = fresh(held.meta.get(&(table, object)), at) {
                return Ok(rows);
            }
            let mut queried = held.queried.iter();
            let group = match table {
                Table::Postmeta => queried.position(|group| group.contains(&object)),
                _ => None,
            };
            group.map_or_else(|| vec![object], |group| held.queried.remove(group))
        };
        let rows = db.objects_meta(meta, &group).await?;
        let mut answer = Arc::default();
        let mut held = lock(&self.0);
        for (id, rows) in rows {
            let size = |(key, value): &(Vec<u8>, Option<Vec<u8>>)| {
                ENTRY + key.len() + value.as_ref().map_or(0, Vec::len)
            };
            let bytes = ENTRY + rows.iter().map(size).sum::<usize>();
            let rows = Arc::new(rows);
            if id == object {
                answer = Arc::clone(&rows);
            }
            held.keep(bytes, |held| {
                held.meta.insert((table, id), (at, rows));
            });
        }
        Ok(answer)
    }
}

impl Db {
    /// This connection for the extensions of one request: their options and
    /// metadata are read once and kept until it ends, and nothing is
    /// answered from the object cache other requests share.
    pub fn for_request(&self) -> Db {
        Db {
            kept: Some(Arc::default()),
            ..self.clone()
        }
    }

    pub(crate) fn generation(&self, table: Table) -> u64 {
        self.site.generation(Tables::NONE.with(table))
    }

    /// The values of `key` in the metadata of `object`, in row order.
    pub async fn meta_values(
        &self,
        meta: Meta,
        object: u64,
        key: &str,
    ) -> Result<Vec<Option<Vec<u8>>>, DbError> {
        let of = |rows: &Metadata| {
            let rows = rows.iter().filter(|(name, _)| name == key.as_bytes());
            rows.map(|(_, value)| value.clone()).collect()
        };
        match self.kept_of(meta.table()) {
            Some(kept) if !named(key.as_bytes()) => {
                kept.meta(self, meta, object).await.map(|rows| of(&rows))
            }
            _ => self.object_meta(meta, object).await.map(|rows| of(&rows)),
        }
    }

    /// Each of `ids` with its metadata rows, in row order, without secrets.
    async fn objects_meta(
        &self,
        meta: Meta,
        ids: &[u64],
    ) -> Result<HashMap<u64, Metadata>, DbError> {
        let [select, order] = meta.of_objects();
        let mut sql = Sql::new(select);
        list(&mut sql, ids.iter().map(|id| Bind::Int(*id)));
        sql.push(order);
        let rows = self.fetch(sql, true).await?;
        let row = |row: &Record| {
            let mut c = Columns::new(row);
            let id = c.integer::<u64>("object_id");
            let key = c.nullable("meta_key").unwrap_or_default();
            let value = c.nullable("meta_value");
            c.finish((id, (key, value)))
        };
        let mut found: HashMap<u64, Metadata> = ids.iter().map(|id| (*id, Vec::new())).collect();
        let read = rows
            .iter()
            .map(row)
            .try_for_each(|row| row.map(|(id, row)| found.entry(id).or_default().push(row)));
        read.map(|()| found)
    }
}

#[cfg(test)]
mod tests;
