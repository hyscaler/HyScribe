// SPDX-License-Identifier: AGPL-3.0-or-later

//! The manifest's `[database]` (SDK 0.7, ADR 0025): the tables an extension
//! creates and owns, those of WordPress or of other plugins it reads or
//! writes, by their names without the prefix, and whether it reads the
//! personal data they hold.

use std::collections::BTreeSet;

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
    /// `personal`: commenters' email and IP addresses in the tables it reads.
    pub personal: bool,
}

/// The longest name, so `{prefix}{name}` fits 64 bytes with a prefix of 16.
const MAX_NAME: usize = 48;

/// WordPress's tables, a single site's and a network's.
const CORE: [&str; 18] = [
    "posts",
    "postmeta",
    "comments",
    "commentmeta",
    "terms",
    "termmeta",
    "term_taxonomy",
    "term_relationships",
    "options",
    "links",
    "users",
    "usermeta",
    "blogs",
    "blogmeta",
    "signups",
    "site",
    "sitemeta",
    "registration_log",
];

/// The core tables an extension may read whole, and how the Plugins
/// screen tells what reading them shows. The others need row scopes,
/// which are not served yet.
const WHOLE: [(&str, &str); 6] = [
    ("posts", "every post, drafts and private posts included"),
    ("comments", "every comment, held and spam ones included"),
    ("terms", "every category, tag and other term"),
    ("term_taxonomy", "which taxonomy each term is of"),
    ("term_relationships", "which terms each post has"),
    ("links", "the link manager's links"),
];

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
    /// none in two lists, HyScribe's own state in none, no core table as
    /// its own or written, the core tables read only whole, and no own
    /// name of a network site's tables.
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
        let twice = |name: &&String| {
            let lists = [&self.own, &self.read, &self.write];
            lists.iter().filter(|list| list.contains(*name)).count() > 1
        };
        if let Some(name) = all().find(twice) {
            return Err(format!("{name} is in two lists of [database]"));
        }
        let core = |name: &&String| CORE.contains(&name.as_str());
        if let Some(name) = self.own.iter().find(core) {
            return Err(format!(
                "{name} is WordPress's: [database] own names the extension's own"
            ));
        }
        let site = |name: &&String| {
            let (digits, _) = name.split_once('_').unwrap_or_default();
            !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
        };
        if let Some(name) = self.own.iter().find(site) {
            return Err(format!("{name} names a network site's tables"));
        }
        if let Some(name) = self.write.iter().find(core) {
            return Err(format!(
                "{name} is WordPress's: writing it is not served yet"
            ));
        }
        let scoped = |name: &&String| core(name) && !WHOLE.iter().any(|(whole, _)| whole == *name);
        if let Some(name) = self.read.iter().find(scoped) {
            return Err(format!(
                "{name} is WordPress's: reading it is not served yet"
            ));
        }
        Ok(())
    }

    /// What the Plugins screen lists before activation.
    pub(crate) fn listed(&self) -> [(&'static str, Vec<String>); 4] {
        let shown = |name: &String| match WHOLE.iter().find(|(whole, _)| whole == name) {
            Some((_, words)) => format!("{name}: {words}"),
            None => name.clone(),
        };
        let personal = self
            .personal
            .then(|| "commenters' email and IP addresses".to_string());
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
        ]
    }

    /// The own table `name`, to make, drop or empty.
    pub(crate) fn owns(&self, name: &str) -> Result<(), String> {
        match self.own.contains(name) {
            true => Ok(()),
            false => Err(format!("{name} is not in the manifest's [database] own")),
        }
    }

    /// The own names it shares with `other`'s.
    pub fn clashes<'a>(&'a self, other: &'a Tables) -> impl Iterator<Item = &'a String> {
        self.own.intersection(&other.own)
    }
}

#[cfg(test)]
mod tests;
