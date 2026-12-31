// SPDX-License-Identifier: AGPL-3.0-or-later

//! The manifest's `[database]` (SDK 0.7, ADR 0025): the tables an extension
//! creates and owns, those of WordPress or of other plugins it reads or
//! writes, by their names without the prefix, and whether it reads the
//! personal data they hold.

use std::collections::BTreeSet;

use hyscribe_sqlcheck::{CoreIndex, NETWORK_CORE, SCOPED_CORE, WHOLE_CORE};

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
    /// `alter`: it drops its own tables and changes their keys outside its
    /// `uninstall` too (SDK 0.10).
    pub alter: bool,
    /// `indexes`: the indexes it adds to WordPress's tables, each
    /// `table.name(column,column)` (SDK 0.9, the exception of ADR 0003).
    pub indexes: BTreeSet<String>,
}

/// The most indexes an extension adds to WordPress's tables, each a cost to
/// every write of its table.
const MAX_INDEXES: usize = 8;

/// The longest name, so `{prefix}{name}` fits 64 bytes with a prefix of 16.
const MAX_NAME: usize = 48;

/// What reading the core table `name` shows, none for another table.
pub(crate) fn shows(name: &str) -> Option<&'static str> {
    let core = WHOLE_CORE.iter().chain(&SCOPED_CORE);
    core.into_iter()
        .find(|(core, _)| *core == name)
        .map(|(_, words)| *words)
}

/// What writing a core table lets the extension change: its statements
/// store markup as written, past the filtering WordPress gives a save.
const CHANGES: [(&str, &str); 2] = [
    (
        "posts",
        "changes any post's content, title and status, drafts and private posts included, without the filtering of a post's markup",
    ),
    (
        "comments",
        "changes any comment's text and status, held and spam ones included, without the filtering of a comment's markup",
    ),
];

/// The written table `name` as the screens list it: with what writing it
/// changes, for a core table [`CHANGES`] names.
pub(crate) fn written(name: &str) -> String {
    let changes = CHANGES.iter().find(|(table, _)| *table == name);
    match changes {
        Some((_, words)) => format!("{name}: {words}"),
        None => name.to_string(),
    }
}

/// Whether `name` is one of WordPress's tables, a single site's or a
/// network's.
pub(crate) fn core(name: &str) -> bool {
    shows(name).is_some() || NETWORK_CORE.contains(&name)
}

/// Whether `name` is a table name a grant may give.
fn named(name: &str) -> bool {
    (1..=MAX_NAME).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// What `personal` gives of the tables, as the screens say it.
pub(crate) const PERSONAL: &str =
    "commenters' email and IP addresses and browsers, posts' passwords";

/// What `alter` lets the extension do, as the screens say it.
pub(crate) const ALTER: &str = "drops its own tables and changes their keys while it is activated, upgraded or asked to by a signed in person";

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
        if self.alter && self.own.is_empty() {
            return Err("[database] alter changes the tables own names, and it names none".into());
        }
        self.check_indexes()
    }

    /// The checks of `indexes`: each of the form the host takes, on a
    /// core table and not named as one of WordPress's own, no name twice.
    fn check_indexes(&self) -> Result<(), String> {
        let mut names = BTreeSet::new();
        for declared in &self.indexes {
            let Some(index) = CoreIndex::read(declared) else {
                return Err(format!(
                    "[database] indexes {declared} is not table.name(column,column) of one of WordPress's tables, with a name that is not WordPress's"
                ));
            };
            if !names.insert((index.table().to_owned(), index.name().to_owned())) {
                return Err(format!("[database] indexes names {declared} twice"));
            }
        }
        match names.len() > MAX_INDEXES {
            true => Err(format!("[database] indexes takes at most {MAX_INDEXES}")),
            false => Ok(()),
        }
    }

    /// The declared index `name`, as `table.name`.
    pub(crate) fn index(&self, name: &str) -> Result<CoreIndex, String> {
        let found = self
            .core_indexes()
            .find(|index| format!("{}.{}", index.table(), index.name()) == name);
        found.ok_or_else(|| format!("{name} is not in the manifest's [database] indexes"))
    }

    /// What the Plugins screen lists before activation.
    pub(crate) fn listed(&self) -> [(&'static str, Vec<String>); 6] {
        let shown = |name: &String| match shows(name) {
            Some(words) => format!("{name}: {words}"),
            None => name.clone(),
        };
        let personal = self.personal.then(|| PERSONAL.to_string());
        let alter = self.alter.then(|| ALTER.to_string());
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
                self.write.iter().map(String::as_str).map(written).collect(),
            ),
            (
                "Personal data in the database",
                personal.into_iter().collect(),
            ),
            (
                "Indexes it adds to WordPress's tables",
                self.indexes.iter().cloned().collect(),
            ),
            (
                "Changes to its database tables",
                alter.into_iter().collect(),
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

    /// The declared indexes, read.
    fn core_indexes(&self) -> impl Iterator<Item = CoreIndex> {
        self.indexes
            .iter()
            .filter_map(|index| CoreIndex::read(index))
    }

    /// Whether it declares an index of `index`'s name on its table.
    pub(crate) fn names_index(&self, index: &CoreIndex) -> bool {
        self.core_indexes().any(|other| same(index, &other))
    }

    /// The index it declares under a name `other` gives to other columns.
    pub(crate) fn index_clash(&self, other: &Tables) -> Option<&String> {
        let clashes = |mine: &CoreIndex| {
            let mut theirs = other.core_indexes();
            theirs.any(|their| same(mine, &their) && !mine.is_on(their.columns()))
        };
        let mut declared = self.indexes.iter();
        declared.find(|index| CoreIndex::read(index).is_some_and(|index| clashes(&index)))
    }

    /// The own names it shares with `other`'s.
    pub fn clashes<'a>(&'a self, other: &'a Tables) -> impl Iterator<Item = &'a String> {
        self.own.intersection(&other.own)
    }
}

/// Whether the two are one index to the server, by table and name.
fn same(one: &CoreIndex, other: &CoreIndex) -> bool {
    (one.table(), one.name()) == (other.table(), other.name())
}

#[cfg(test)]
mod tests;
