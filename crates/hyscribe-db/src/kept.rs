// SPDX-License-Identifier: AGPL-3.0-or-later

//! What a request keeps of what it reads, as PHP's object cache does within
//! one request: the autoloaded options read once, a selection's answer once,
//! the metadata and the terms of a query's posts together. An answer is kept
//! under its tables' generations (ADR 0026), so a write committed in this
//! process, the request's own among them, is read again. Secrets and roles
//! are never kept. A table's columns are read once too, as `$wpdb` keeps them.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use hyscribe_model::{Post, Term};

use crate::cache::{Key, Options, Table, Tables, lock, named};
use crate::record::Record;
use crate::statement::{Column, Session};
use crate::write::Meta;
use crate::{Bind, Columns, Db, DbError, Metadata, Sql, list};

/// The most bytes of answers, posts, metadata and terms a request keeps.
const MOST: usize = 16 << 20;

/// What an entry takes beside its names and values.
const ENTRY: usize = 64;

/// The tables an object's terms are read from.
const TERMS: [Table; 3] = [Table::Terms, Table::TermTaxonomy, Table::TermRelationships];

/// The posts of one query whose metadata is read together, and how many
/// such groups wait for a first read.
const GROUP: usize = 32;
const GROUPS: usize = 32;

/// An answer and the generation of its table before it was read.
type At<T> = (u64, T);

/// A term's slug or a post's name, and its parent; none for one missing.
pub type Above = Option<(Vec<u8>, u64)>;

/// An object's terms by name, each with its taxonomy.
type ObjectTerms = Arc<Vec<(String, Term)>>;

#[derive(Default)]
struct Held {
    autoloaded: Option<At<Arc<Options>>>,
    answers: HashMap<Key, At<Arc<[Record]>>>,
    meta: HashMap<(Table, u64), At<Arc<Metadata>>>,
    terms: HashMap<u64, At<ObjectTerms>>,
    posts: HashMap<u64, At<Post>>,
    /// By ID and taxonomy, a post's empty.
    above: HashMap<(u64, String), At<Above>>,
    /// Posts queried whose metadata was not read yet, and whose terms.
    queried: [Vec<Vec<u64>>; 2],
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
            self.answers.clear();
            self.meta.clear();
            self.terms.clear();
            self.posts.clear();
            self.above.clear();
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

    /// Takes the group `object` was queried in, whose rows of one kind are
    /// then read together; the object alone when it was in none.
    fn group(&mut self, kind: usize, object: u64) -> Vec<u64> {
        let queried = self.queried.get_mut(kind);
        let group = queried.and_then(|queried| {
            let at = queried.iter().position(|group| group.contains(&object))?;
            Some(queried.remove(at))
        });
        group.unwrap_or_else(|| vec![object])
    }
}

/// The groups of [`Held::queried`].
const META: usize = 0;
const TERM: usize = 1;

/// The answer of `entry`, while its table is still at `generation`.
fn fresh<T: Clone>(entry: Option<&At<T>>, generation: u64) -> Option<T> {
    entry
        .filter(|(at, _)| *at == generation)
        .map(|(_, answer)| answer.clone())
}

/// One request's answers, shared by the clones of its [`Db`].
#[derive(Default)]
pub(crate) struct Kept {
    held: Mutex<Held>,
    /// The connection its extensions' statements run on, between two.
    session: Arc<Mutex<Option<Session>>>,
    /// What the reads of the page keep ([`Db::of_page`]), apart, as the
    /// object cache may have answered them.
    page: Option<Arc<Kept>>,
}

impl std::fmt::Debug for Kept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Kept")
    }
}

impl Kept {
    /// The request's connection, for one statement; one idle for long is
    /// given back to the pool.
    pub(crate) fn session(&self) -> Option<Session> {
        let session = lock(&self.session).take();
        session.filter(Session::fresh)
    }

    /// Holds `session` for the request's next statement; of two that ran at
    /// once, one.
    pub(crate) fn hold(&self, session: Session) {
        lock(&self.session).get_or_insert(session);
    }

    /// The answer kept for `key`, of tables at `generation`.
    pub(crate) fn answer(&self, key: &Key, generation: u64) -> Option<Arc<[Record]>> {
        fresh(lock(&self.held).answers.get(key), generation)
    }

    /// Keeps the answer of `key`, whose tables were at `at` before it.
    pub(crate) fn answered(&self, key: Key, at: u64, records: &Arc<[Record]>) {
        let bytes = ENTRY + key.weight() + Record::weight(records);
        lock(&self.held).keep(bytes, |held| {
            held.answers.insert(key, (at, Arc::clone(records)));
        });
    }

    /// The option `name`: from the autoloaded ones, else by name.
    pub(crate) async fn option(&self, db: &Db, name: &str) -> Result<Option<Vec<u8>>, DbError> {
        if named(name.as_bytes()) {
            return db.option_by_name(name).await;
        }
        let at = db.generation(Table::Options);
        let held = fresh(lock(&self.held).autoloaded.as_ref(), at);
        let autoloaded = match held {
            Some(options) => options,
            None => {
                let options = match db.shared {
                    true => db.autoload_options().await?,
                    false => Arc::new(db.read_autoloaded().await?),
                };
                lock(&self.held).autoloaded = Some((at, Arc::clone(&options)));
                options
            }
        };
        match autoloaded.get(name) {
            Some(value) => Ok(Some(value.clone())),
            None => db.option_by_name(name).await,
        }
    }

    /// The columns of `table`, which must be there.
    pub(crate) async fn columns(&self, db: &Db, table: &str) -> Result<Vec<Column>, DbError> {
        if let Some(columns) = lock(&self.held).columns.get(table) {
            return Ok(columns.clone());
        }
        let columns = db.read_columns(table).await?;
        let listed = columns.clone();
        lock(&self.held).columns.insert(table.to_string(), listed);
        Ok(columns)
    }

    /// The post `id`, when a query has answered it.
    pub(crate) fn post(&self, at: u64, id: u64) -> Option<Post> {
        fresh(lock(&self.held).posts.get(&id), at)
    }

    /// Keeps the posts a query answered, read when their table was at `at`,
    /// for the page too. The first read of one's metadata reads them all, as
    /// `update_meta_cache()` does, and the first of its terms, as
    /// `update_object_term_cache()` does.
    pub(crate) fn queried(&self, at: u64, posts: &[Post]) {
        if let Some(page) = &self.page {
            page.queried(at, posts);
        }
        let ids: Vec<u64> = posts.iter().map(|post| post.id).collect();
        let mut held = lock(&self.held);
        for post in posts {
            let texts = post.content.len() + post.title.len() + post.excerpt.len();
            held.keep(ENTRY + texts + size_of::<Post>(), |held| {
                held.posts.insert(post.id, (at, post.clone()));
            });
        }
        for queried in &mut held.queried {
            let groups = ids.chunks(GROUP).filter(|group| group.len() > 1);
            queried.extend(groups.map(<[u64]>::to_vec).take(GROUPS));
            let over = queried.len().saturating_sub(GROUPS);
            queried.drain(..over);
        }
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
            let mut held = lock(&self.held);
            if let Some(rows) = fresh(held.meta.get(&(table, object)), at) {
                return Ok(rows);
            }
            match table {
                Table::Postmeta => held.group(META, object),
                _ => vec![object],
            }
        };
        let rows = db.objects_meta(meta, &group).await?;
        let mut answer = Arc::default();
        let mut held = lock(&self.held);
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

    /// The terms of `object` in every taxonomy, by name.
    async fn terms(&self, db: &Db, object: u64) -> Result<ObjectTerms, DbError> {
        let at = db.site.generation(Tables::of(&TERMS));
        let group = {
            let mut held = lock(&self.held);
            if let Some(terms) = fresh(held.terms.get(&object), at) {
                return Ok(terms);
            }
            held.group(TERM, object)
        };
        let mut found: HashMap<u64, Vec<(String, Term)>> =
            group.iter().map(|id| (*id, Vec::new())).collect();
        for (id, taxonomy, term) in db.objects_terms(&group).await? {
            found.entry(id).or_default().push((taxonomy, term));
        }
        let mut answer = Arc::default();
        let mut held = lock(&self.held);
        for (id, terms) in found {
            let size = |(taxonomy, term): &(String, Term)| {
                ENTRY + taxonomy.len() + term.name.len() + term.description.len()
            };
            let bytes = ENTRY + terms.iter().map(size).sum::<usize>();
            let terms = Arc::new(terms);
            if id == object {
                answer = Arc::clone(&terms);
            }
            held.keep(bytes, |held| {
                held.terms.insert(id, (at, terms));
            });
        }
        Ok(answer)
    }
}

impl Db {
    /// This connection for the extensions of one request: what they read is
    /// read once and kept until it ends, and nothing is answered from the
    /// object cache other requests share.
    pub fn for_request(&self) -> Db {
        let page = Arc::new(Kept::default());
        Db {
            kept: Some(Arc::new(Kept {
                session: Arc::clone(&page.session),
                page: Some(page),
                ..Kept::default()
            })),
            shared: false,
            ..self.clone()
        }
    }

    /// The connection for the page of the request whose extensions read
    /// through this one ([`Db::for_request`]): it keeps what it reads too,
    /// and the object cache answers it as it answers any page.
    #[must_use]
    pub fn of_page(&self) -> Db {
        let kept = self.kept.as_ref().and_then(|kept| kept.page.clone());
        Db {
            shared: kept.is_some(),
            kept,
            ..self.clone()
        }
    }

    /// `get_the_terms( $post_id, $taxonomy )`: ordered by name, as
    /// `wp_get_object_terms()` orders them. In a request the terms of every
    /// taxonomy are read with the first.
    pub async fn post_terms(&self, post_id: u64, taxonomy: &str) -> Result<Vec<Term>, DbError> {
        let Some(kept) = self.kept_of(&TERMS) else {
            return self.read_post_terms(post_id, taxonomy).await;
        };
        let terms = kept.terms(self, post_id).await?;
        let of = terms.iter().filter(|(of, _)| of == taxonomy);
        Ok(of.map(|(_, term)| term.clone()).collect())
    }

    /// The term `id` of `taxonomy`, or the post `id` for none, and those above
    /// it, nearest first, up to a missing one, one of a loop or one `known`.
    /// A request reads each once, however many links have it in their path.
    pub async fn above(
        &self,
        mut id: u64,
        taxonomy: Option<&str>,
        known: impl Fn(u64) -> bool,
    ) -> Result<Vec<(u64, Above)>, DbError> {
        let tables = match taxonomy {
            Some(_) => &[Table::Terms, Table::TermTaxonomy][..],
            None => &[Table::Posts],
        };
        let kept = self.kept_of(tables);
        let at = self.site.generation(Tables::of(tables));
        let (mut chain, mut seen) = (Vec::new(), HashSet::new());
        while id != 0 && !known(id) && seen.insert(id) {
            let key = (id, taxonomy.unwrap_or_default().to_string());
            let held = kept.and_then(|kept| fresh(lock(&kept.held).above.get(&key), at));
            let found = match held {
                Some(found) => found,
                None => {
                    let found = match taxonomy {
                        Some(taxonomy) => {
                            let term = self.term(id, taxonomy).await?;
                            term.map(|term| (term.slug, term.parent))
                        }
                        None => self.post(id).await?.map(|post| (post.name, post.parent)),
                    };
                    if let Some(kept) = kept {
                        let bytes = 2 * ENTRY + found.as_ref().map_or(0, |(name, _)| name.len());
                        lock(&kept.held).keep(bytes, |held| {
                            held.above.insert(key, (at, found.clone()));
                        });
                    }
                    found
                }
            };
            let next = found.as_ref().map_or(0, |(_, parent)| *parent);
            chain.push((id, found));
            id = next;
        }
        Ok(chain)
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
        match self.kept_of(&[meta.table()]) {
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
        let rows = self.uncollected(sql, true).await?;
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
pub(crate) mod tests;
