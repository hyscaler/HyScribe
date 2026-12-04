// SPDX-License-Identifier: AGPL-3.0-or-later

//! The object cache's shared state (ADR 0026): one per site in the
//! process, keyed by the database's address, name and table prefix, which
//! every [`crate::Db`] and [`crate::Writer`] of the site share. Each core
//! table has a generation that a committed write bumps, and the layers that
//! keep their own copies of the site's data hear of each change.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use hyscribe_config::Database;

/// A WordPress core table, by its name without the prefix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Table {
    /// `posts`.
    Posts,
    /// `postmeta`.
    Postmeta,
    /// `comments`.
    Comments,
    /// `commentmeta`.
    Commentmeta,
    /// `terms`.
    Terms,
    /// `term_taxonomy`.
    TermTaxonomy,
    /// `term_relationships`.
    TermRelationships,
    /// `termmeta`.
    Termmeta,
    /// `users`.
    Users,
    /// `usermeta`.
    Usermeta,
    /// `options`.
    Options,
    /// `links`.
    Links,
}

impl Table {
    /// Every core table, in the order of its bit in [`Tables`].
    pub const ALL: [Table; 12] = [
        Table::Posts,
        Table::Postmeta,
        Table::Comments,
        Table::Commentmeta,
        Table::Terms,
        Table::TermTaxonomy,
        Table::TermRelationships,
        Table::Termmeta,
        Table::Users,
        Table::Usermeta,
        Table::Options,
        Table::Links,
    ];

    /// The table's name without the prefix.
    pub fn name(self) -> &'static str {
        match self {
            Table::Posts => "posts",
            Table::Postmeta => "postmeta",
            Table::Comments => "comments",
            Table::Commentmeta => "commentmeta",
            Table::Terms => "terms",
            Table::TermTaxonomy => "term_taxonomy",
            Table::TermRelationships => "term_relationships",
            Table::Termmeta => "termmeta",
            Table::Users => "users",
            Table::Usermeta => "usermeta",
            Table::Options => "options",
            Table::Links => "links",
        }
    }

    /// The core table named `name`, without the prefix.
    pub fn named(name: &str) -> Option<Table> {
        Table::ALL.into_iter().find(|table| table.name() == name)
    }

    fn bit(self) -> u16 {
        1 << self as u16
    }
}

/// A set of core tables.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tables(u16);

impl Tables {
    /// Every core table.
    pub const ALL: Tables = Tables((1 << Table::ALL.len()) - 1);

    /// No table.
    pub const NONE: Tables = Tables(0);

    /// The set with `table` added.
    pub fn with(self, table: Table) -> Tables {
        Tables(self.0 | table.bit())
    }

    /// The set with every table of `other` added.
    pub fn union(self, other: Tables) -> Tables {
        Tables(self.0 | other.0)
    }

    /// Whether `table` is in the set.
    pub fn contains(self, table: Table) -> bool {
        self.0 & table.bit() != 0
    }

    /// Whether the set has no table.
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The tables of the set, in [`Table::ALL`]'s order.
    pub fn tables(self) -> impl Iterator<Item = Table> {
        Table::ALL.into_iter().filter(move |t| self.contains(*t))
    }
}

/// What one committed action, or a flush, changed on a site.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// Every table written.
    pub tables: Tables,
    /// The tables written by a statement that names no single option or
    /// meta key, such as a row deleted by its ID: any row may have changed.
    pub unnamed: Tables,
    /// The options written by name, each once, in the order first written.
    pub options: Vec<String>,
    /// The meta keys written by name, with their meta table, each once.
    pub meta_keys: Vec<(Table, String)>,
    /// Whether an extension's SQL or a `TRUNCATE` ran, or the change came
    /// from outside the action (a flush, another process), so that what it
    /// wrote is not known.
    pub loud: bool,
}

impl Changes {
    /// A change of every table that names nothing: a flush.
    pub fn everything() -> Changes {
        Changes {
            tables: Tables::ALL,
            unnamed: Tables::ALL,
            loud: true,
            ..Changes::default()
        }
    }

    /// Notes a write to `table` that names no option or meta key.
    pub(crate) fn unnamed(&mut self, table: Table) {
        self.tables = self.tables.with(table);
        self.unnamed = self.unnamed.with(table);
    }

    /// Notes a write of the option `name`.
    pub(crate) fn option(&mut self, name: &str) {
        self.tables = self.tables.with(Table::Options);
        if !self.options.iter().any(|known| known == name) {
            self.options.push(name.to_string());
        }
    }

    /// Notes a write of the meta key `key` in `table`.
    pub(crate) fn meta_key(&mut self, table: Table, key: &str) {
        self.tables = self.tables.with(table);
        if !self.meta_keys.iter().any(|(t, k)| *t == table && k == key) {
            self.meta_keys.push((table, key.to_string()));
        }
    }

    /// Notes a statement whose writes are not known, on every table.
    pub(crate) fn loud(&mut self) {
        let everything = Changes::everything();
        self.tables = everything.tables;
        self.unnamed = everything.unnamed;
        self.loud = true;
    }
}

/// What hears of a site's changes, after each commit and flush.
pub type Listener = Box<dyn Fn(&Changes) + Send + Sync>;

/// The cache state of one site.
pub(crate) struct Site {
    /// Each table's generation, by its place in [`Table::ALL`].
    generations: [AtomicU64; Table::ALL.len()],
    listeners: Mutex<Vec<Listener>>,
}

impl std::fmt::Debug for Site {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Site")
            .field("generations", &self.generations)
            .finish_non_exhaustive()
    }
}

/// The sites of the process, by [`key`].
static SITES: LazyLock<Mutex<HashMap<String, Arc<Site>>>> = LazyLock::new(Mutex::default);

/// What tells one site from another: the server, the database and the prefix.
fn key(config: &Database) -> String {
    format!(
        "{}\n{}\n{}",
        config.address(),
        config.name,
        config.prefix.as_str()
    )
}

impl Site {
    fn new() -> Site {
        Site {
            generations: Default::default(),
            listeners: Mutex::default(),
        }
    }

    /// The state of `config`'s site, made on first use.
    pub(crate) fn of(config: &Database) -> Arc<Site> {
        let mut sites = SITES.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(
            sites
                .entry(key(config))
                .or_insert_with(|| Arc::new(Site::new())),
        )
    }

    /// The sum of the generations of `tables`, which only grows, so an
    /// unchanged sum means none of them changed.
    #[cfg_attr(not(test), expect(dead_code, reason = "the read cache comes next"))]
    pub(crate) fn generation(&self, tables: Tables) -> u64 {
        self.counters(tables)
            .map(|counter| counter.load(Ordering::SeqCst))
            .fold(0, u64::wrapping_add)
    }

    /// The generation counters of `tables`.
    fn counters(&self, tables: Tables) -> impl Iterator<Item = &AtomicU64> {
        let counters = Table::ALL.into_iter().zip(&self.generations);
        counters.filter_map(move |(table, counter)| tables.contains(table).then_some(counter))
    }

    /// Records what `changes` changed, then tells the listeners.
    pub(crate) fn changed(&self, changes: &Changes) {
        for counter in self.counters(changes.tables) {
            counter.fetch_add(1, Ordering::SeqCst);
        }
        let listeners = self
            .listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        for listener in listeners.iter() {
            listener(changes);
        }
    }

    pub(crate) fn listen(&self, listener: Listener) {
        let mut listeners = self
            .listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        listeners.push(listener);
    }
}

/// Forgets everything cached of `config`'s site, for a change made
/// without HyScribe's writer: the listeners hear of every table.
pub fn flush(config: &Database) {
    Site::of(config).changed(&Changes::everything());
}

#[cfg(test)]
mod tests;
