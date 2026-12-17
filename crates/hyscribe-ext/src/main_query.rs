// SPDX-License-Identifier: AGPL-3.0-or-later

//! The main query of a list page or a feed as extensions change it (SDK
//! 0.8, ADR 0033): `pre_get_posts` with the query's vars, then
//! `posts_where`, `posts_join`, `posts_orderby` and `posts_clauses` in
//! `WP_Query::get_posts()`'s order. The `main-query` interface reads and
//! sets the vars and adds typed clauses while they run; no SQL text an
//! extension writes is ever run.

use std::collections::{BTreeMap, BTreeSet};

use hyscribe_phpser::{Key, Value};
use hyscribe_sqlcheck::clauses::{Clauses, Spec};

/// The hooks, in the order they fire.
pub(crate) const PRE_GET_POSTS: &str = "pre_get_posts";
pub(crate) const POSTS_WHERE: &str = "posts_where";
pub(crate) const POSTS_JOIN: &str = "posts_join";
pub(crate) const POSTS_ORDERBY: &str = "posts_orderby";
pub(crate) const POSTS_CLAUSES: &str = "posts_clauses";

/// `posts_clauses`' keys, as `WP_Query` hands them over.
const CLAUSE_KEYS: [&str; 7] = [
    "where", "groupby", "join", "orderby", "distinct", "fields", "limits",
];

/// The conditional tags `is` answers.
pub(crate) const FLAGS: [&str; 17] = [
    "is_main_query",
    "is_home",
    "is_front_page",
    "is_archive",
    "is_search",
    "is_feed",
    "is_paged",
    "is_category",
    "is_tag",
    "is_tax",
    "is_author",
    "is_date",
    "is_year",
    "is_month",
    "is_day",
    "is_post_type_archive",
    "is_singular",
];

/// What the hooks changed: the vars `set` gave, each its last value, and
/// the clauses, none when no extension added one.
#[derive(Debug, Default)]
pub struct Changed {
    /// The vars set, by name.
    pub vars: BTreeMap<String, Value>,
    /// The clauses, each join checked under its extension's grants.
    pub clauses: Option<Clauses>,
    /// Whether a column named no join of its extension's: the query finds
    /// nothing, as PHP's finds nothing when its SQL fails.
    pub refused: bool,
}

/// The main query while its hooks run.
#[derive(Debug, Default)]
pub(crate) struct MainQuery {
    vars: BTreeMap<String, Value>,
    flags: BTreeSet<String>,
    set: BTreeMap<String, Value>,
    /// The vars each extension set, by its place.
    owned: BTreeSet<(usize, String)>,
    pub(crate) spec: Spec,
}

impl MainQuery {
    pub(crate) fn new(vars: BTreeMap<String, Value>, flags: BTreeSet<String>) -> MainQuery {
        MainQuery {
            vars,
            flags,
            ..MainQuery::default()
        }
    }

    /// `$query->get( $name )`: '' for a var not set.
    pub(crate) fn get(&self, name: &str) -> Value {
        let value = self.set.get(name).or_else(|| self.vars.get(name));
        value.cloned().unwrap_or(Value::String(Vec::new()))
    }

    /// `$query->set( $name, $value )` by the extension at place `me`.
    pub(crate) fn set(&mut self, me: usize, name: &str, value: Value) {
        self.owned.insert((me, name.to_owned()));
        self.set.insert(name.to_owned(), value);
    }

    /// Whether the extension at place `me` may set `name`: one it set
    /// already, or a new one while it has set fewer than `most`.
    pub(crate) fn room_for(&self, me: usize, name: &str, most: usize) -> bool {
        let mine = self.owned.iter().filter(|(owner, _)| *owner == me);
        mine.count() < most || self.owned.contains(&(me, name.to_owned()))
    }

    /// The vars as the hooks see them: the query's with those set.
    pub(crate) fn current(&self) -> BTreeMap<String, Value> {
        let mut vars = self.vars.clone();
        vars.extend(self.set.iter().map(|(k, v)| (k.clone(), v.clone())));
        vars
    }

    /// Whether the conditional tag `flag` holds.
    pub(crate) fn is(&self, flag: &str) -> bool {
        self.flags.contains(flag)
    }

    /// The query's vars as the hooks' argument: `$query->query_vars`.
    pub(crate) fn argument(&self) -> Value {
        let entries = self
            .current()
            .into_iter()
            .map(|(name, value)| (Key::String(name.into_bytes()), value));
        Value::Array(entries.collect())
    }

    /// `posts_clauses`' value: each clause empty, as the typed clauses
    /// stand in for their text.
    pub(crate) fn clause_texts() -> Value {
        let empty = |key: &str| {
            (
                Key::String(key.as_bytes().to_vec()),
                Value::String(Vec::new()),
            )
        };
        Value::Array(CLAUSE_KEYS.iter().map(|key| empty(key)).collect())
    }

    /// What the hooks changed, and the extension a refusal is its, with why.
    pub(crate) fn changed(self) -> (Changed, Option<(usize, &'static str)>) {
        let mut changed = Changed {
            vars: self.set,
            ..Changed::default()
        };
        if self.spec.is_empty() {
            return (changed, None);
        }
        match self.spec.clauses() {
            Ok(clauses) => {
                changed.clauses = Some(clauses);
                (changed, None)
            }
            Err(refused) => {
                changed.refused = true;
                (changed, Some(refused))
            }
        }
    }
}
