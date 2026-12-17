// SPDX-License-Identifier: AGPL-3.0-or-later

//! The manifest's `[database]` (SDK 0.7, ADR 0025): the tables an extension
//! creates and owns, those of WordPress or of other plugins it reads or
//! writes, by their names without the prefix, and whether it reads the
//! personal data they hold.

use std::collections::BTreeSet;

use hyscribe_sqlcheck::{NETWORK_CORE, SCOPED_CORE, WHOLE_CORE};

/// `[database]`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tables {
    /// `own`: the tables it creates with `dbDelta()`, reads, writes and
    /// drops in its `uninstall`.
    pub own: BTreeSet<String>,
    /// `read`: tables it only reads.
    pub read: BTreeSet<String>,
    /// `write`: tables it reads and writes.
    pub write: BTreeSet<String>,
    /// `personal`: the [`hyscribe_sqlcheck::PERSONAL`] columns of the tables
    /// it reads.
    pub personal: bool,
    /// `core_indexes`: indexes it adds to WordPress's tables, each written
    /// `table.name (column, ...)` (ADR 0003's amendment).
    pub core_indexes: BTreeSet<String>,
}

/// An index `[database] core_indexes` declares on a WordPress table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoreIndex {
    /// The table, without the prefix.
    pub table: String,
    /// The index's name.
    pub name: String,
    /// Its columns, in order.
    pub columns: Vec<String>,
}

/// The indexes WordPress's schema gives its tables, which no extension
/// adds again or drops.
const CORE_INDEXES: [(&str, &[&str]); 12] = [
    ("commentmeta", &["comment_id", "meta_key"]),
    (
        "comments",
        &[
            "comment_post_id",
            "comment_approved_date_gmt",
            "comment_date_gmt",
            "comment_parent",
            "comment_author_email",
        ],
    ),
    ("links", &["link_visible"]),
    ("options", &["option_name", "autoload"]),
    ("postmeta", &["post_id", "meta_key"]),
    (
        "posts",
        &[
            "post_name",
            "type_status_date",
            "post_parent",
            "post_author",
            "type_status_author",
        ],
    ),
    ("term_relationships", &["term_taxonomy_id"]),
    ("term_taxonomy", &["term_id_taxonomy", "taxonomy"]),
    ("termmeta", &["term_id", "meta_key"]),
    ("terms", &["slug", "name"]),
    ("usermeta", &["user_id", "meta_key"]),
    ("users", &["user_login_key", "user_nicename", "user_email"]),
];

/// The most columns an index has (MySQL's limit).
const MAX_COLUMNS: usize = 16;

/// Whether `name` is an index or column name a declaration takes: ASCII
/// letters, digits and `_`, at most 64.
fn identifier(name: &str) -> bool {
    (1..=64).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

impl CoreIndex {
    /// The declaration `table.name (column, ...)`: a WordPress table of a
    /// single site, a name of lower case letters, digits and `_` that is
    /// none of the table's own indexes, and 1 to 16 columns.
    pub fn read(declared: &str) -> Result<CoreIndex, String> {
        let refused = |why: &str| format!("[database] core_indexes {declared:?} {why}");
        let (table, rest) = declared
            .split_once('.')
            .ok_or_else(|| refused("is not table.name (column, ...)"))?;
        let (name, columns) = rest
            .split_once('(')
            .and_then(|(name, columns)| Some((name.trim_end(), columns.strip_suffix(')')?)))
            .ok_or_else(|| refused("is not table.name (column, ...)"))?;
        let core = CORE_INDEXES.iter().find(|(core, _)| *core == table);
        let Some((_, own)) = core else {
            return Err(refused("is not on a WordPress table of the site"));
        };
        let lower = name.to_ascii_lowercase();
        if !identifier(name) || lower != name {
            return Err(refused(
                "is not named with lower case letters, digits and _",
            ));
        }
        if lower == "primary" || own.contains(&lower.as_str()) {
            return Err(refused("names one of WordPress's own indexes"));
        }
        let columns: Vec<String> = columns.split(',').map(|c| c.trim().to_string()).collect();
        if columns.len() > MAX_COLUMNS || !columns.iter().all(|column| identifier(column)) {
            return Err(refused("does not list 1 to 16 columns by name"));
        }
        Ok(CoreIndex {
            table: table.into(),
            name: name.into(),
            columns,
        })
    }
}

/// The longest name, so `{prefix}{name}` fits 64 bytes with a prefix of 16.
const MAX_NAME: usize = 48;

/// What reading the core table `name` shows, none for another table.
fn shows(name: &str) -> Option<&'static str> {
    let core = WHOLE_CORE.iter().chain(&SCOPED_CORE);
    core.into_iter()
        .find(|(core, _)| *core == name)
        .map(|(_, words)| *words)
}

/// Whether `name` is one of WordPress's tables, a single site's or a
/// network's.
fn core(name: &str) -> bool {
    shows(name).is_some() || NETWORK_CORE.contains(&name)
}

/// Whether `name` is a table name a grant may give.
fn named(name: &str) -> bool {
    (1..=MAX_NAME).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

impl Tables {
    /// Whether it asks for no table.
    pub fn is_empty(&self) -> bool {
        *self == Tables::default()
    }

    /// The checks before anything loads: names of the form a grant takes,
    /// none in two lists, HyScribe's own state and the network's tables in
    /// none, no core table as its own, `users` and `usermeta` never
    /// written, and no own name of a network site's tables.
    pub(crate) fn check(&self) -> Result<(), String> {
        let lists = [
            ("own", &self.own),
            ("read", &self.read),
            ("write", &self.write),
        ];
        for (list, names) in lists {
            if let Some(name) = names.iter().find(|name| !named(name)) {
                return Err(format!(
                    "[database] {list} {name} is not a table: lowercase letters, digits and _, \
                     at most {MAX_NAME}, without the prefix"
                ));
            }
        }
        let all = || self.own.iter().chain(&self.read).chain(&self.write);
        if let Some(name) = all().find(|name| name.starts_with("hyscribe_")) {
            return Err(format!(
                "{name} is HyScribe's own: no extension reads or writes it"
            ));
        }
        if let Some(name) = all().find(|name| NETWORK_CORE.contains(&name.as_str())) {
            return Err(format!(
                "{name} is a network's table: no extension reads or writes it"
            ));
        }
        let twice = |name: &&String| {
            let lists = [&self.own, &self.read, &self.write];
            lists.iter().filter(|list| list.contains(*name)).count() > 1
        };
        if let Some(name) = all().find(twice) {
            return Err(format!("{name} is in two lists of [database]"));
        }
        if let Some(name) = self.own.iter().find(|name| core(name)) {
            return Err(format!(
                "{name} is WordPress's: [database] own names the extension's own"
            ));
        }
        let site = |name: &&String| {
            let (digits, _) = name.split_once('_').unwrap_or_default();
            !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
        };
        if let Some(name) = all().find(site) {
            return Err(format!("{name} names a network site's tables"));
        }
        let users = |name: &&String| matches!(name.as_str(), "users" | "usermeta");
        if let Some(name) = self.write.iter().find(users) {
            return Err(format!(
                "{name} is WordPress's: the [users] and meta interfaces write it"
            ));
        }
        let indexes = self.core_indexes()?;
        let named = |index: &&CoreIndex| {
            let same = |other: &&CoreIndex| other.table == index.table && other.name == index.name;
            indexes.iter().filter(same).count() > 1
        };
        if let Some(index) = indexes.iter().find(named) {
            return Err(format!(
                "[database] core_indexes declares {} on {} twice",
                index.name, index.table
            ));
        }
        Ok(())
    }

    /// The indexes `core_indexes` declares, each read by [`CoreIndex::read`].
    pub fn core_indexes(&self) -> Result<Vec<CoreIndex>, String> {
        self.core_indexes
            .iter()
            .map(|declared| CoreIndex::read(declared))
            .collect()
    }

    /// The declared index `name` on the WordPress table `table`.
    pub(crate) fn core_index(&self, table: &str, name: &str) -> Result<CoreIndex, String> {
        // The declarations were read when the manifest loaded.
        let mut indexes = self
            .core_indexes
            .iter()
            .flat_map(|declared| CoreIndex::read(declared));
        let found = indexes.find(|index| index.table == table && index.name == name);
        found.ok_or(format!(
            "index {name} on {table} is not in the manifest's [database] core_indexes"
        ))
    }

    /// What the Plugins screen lists before activation.
    pub(crate) fn listed(&self) -> [(&'static str, Vec<String>); 5] {
        let shown = |name: &String| match shows(name) {
            Some(words) => format!("{name}: {words}"),
            None => name.clone(),
        };
        let personal = self.personal.then(|| {
            "commenters' email and IP addresses and browsers, posts' passwords".to_string()
        });
        [
            (
                "Database tables it creates",
                self.own.iter().cloned().collect(),
            ),
            (
                "Database tables it reads",
                self.read.iter().map(shown).collect(),
            ),
            (
                "Database tables it writes",
                self.write.iter().cloned().collect(),
            ),
            (
                "Personal data in the database",
                personal.into_iter().collect(),
            ),
            (
                "Indexes it adds to WordPress's tables",
                self.core_indexes.iter().cloned().collect(),
            ),
        ]
    }

    /// The own table `name`, to make, drop or empty.
    pub(crate) fn owns(&self, name: &str) -> Result<(), String> {
        match self.own.contains(name) {
            true => Ok(()),
            false => Err(format!("{name} is not in the manifest's [database] own")),
        }
    }

    /// The `table.name` of a core index it declares that `other` declares
    /// too, whatever its columns: one extension's drop would be the other's.
    pub fn core_index_clashes(&self, other: &Tables) -> Option<String> {
        let named = |tables: &Tables| -> Vec<(String, String)> {
            let indexes = tables.core_indexes().unwrap_or_default();
            indexes.into_iter().map(|i| (i.table, i.name)).collect()
        };
        let theirs = named(other);
        let ours = named(self);
        let shared = ours.into_iter().find(|index| theirs.contains(index));
        shared.map(|(table, name)| format!("{table}.{name}"))
    }

    /// The own names it shares with `other`'s.
    pub fn clashes<'a>(&'a self, other: &'a Tables) -> impl Iterator<Item = &'a String> {
        self.own.intersection(&other.own)
    }
}

#[cfg(test)]
mod tests;
