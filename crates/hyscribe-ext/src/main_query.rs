// SPDX-License-Identifier: AGPL-3.0-or-later

//! The main query of a front end request as extensions change it (SDK
//! 0.9, ADR 0033): `pre_get_posts` with the query's vars, then
//! `posts_where`, `posts_join`, `posts_orderby` and `posts_clauses` in
//! `WP_Query::get_posts()`'s order. The `main-query` interface reads and
//! sets the vars and adds typed clauses while they run; no SQL text an
//! extension writes is ever run.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use hyscribe_phpser::{Key, Value};
use hyscribe_sqlcheck::clauses::{Clauses, MAX_QUERY_CONDITIONS, MAX_REQUEST_CONDITIONS, Spec};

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
pub(crate) const FLAGS: [&str; 22] = [
    "is_main_query",
    "is_home",
    "is_front_page",
    "is_archive",
    "is_search",
    "is_feed",
    "is_comment_feed",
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
    "is_single",
    "is_page",
    "is_attachment",
    "is_404",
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
    /// The conditions added to this query so far, typed ones and the
    /// clauses of the queries set.
    spent: usize,
    /// The conditions of every main query of the request so far.
    request: Arc<AtomicUsize>,
    pub(crate) spec: Spec,
}

/// The vars `WP_Query` holds as integers, 0 when not given.
const INTS: [&str; 8] = [
    "p",
    "page_id",
    "year",
    "monthnum",
    "day",
    "w",
    "paged",
    "attachment_id",
];
/// The vars it holds as integers when given, else ''.
const INTS_WHEN_GIVEN: [&str; 4] = ["hour", "minute", "second", "menu_order"];
/// The vars it holds as arrays, empty when not given.
const LISTS: [&str; 15] = [
    "category__in",
    "category__not_in",
    "category__and",
    "tag__in",
    "tag__not_in",
    "tag__and",
    "tag_slug__in",
    "tag_slug__and",
    "post__in",
    "post__not_in",
    "post_name__in",
    "post_parent__in",
    "post_parent__not_in",
    "author__in",
    "author__not_in",
];

/// The request's vars, text from the URL, as `WP_Query` holds them: what
/// `get()` answers, as PHP's recorded answers show (`main-query.tsv`).
fn typed(mut vars: BTreeMap<String, Value>) -> BTreeMap<String, Value> {
    for name in INTS {
        let given = vars.get(name).map_or(0, hyscribe_phpser::absint);
        vars.insert(name.to_owned(), int(given));
    }
    for name in INTS_WHEN_GIVEN {
        if let Some(given) = vars
            .get(name)
            .filter(|given| !matches!(given, Value::String(text) if text.is_empty()))
        {
            let given = int(hyscribe_phpser::absint(given));
            vars.insert(name.to_owned(), given);
        }
    }
    for name in LISTS {
        vars.entry(name.to_owned())
            .or_insert_with(|| Value::Array(Vec::new()));
    }
    // `cat` keeps only digits, commas and minus signs.
    if let Some(Value::String(cat)) = vars.get_mut("cat") {
        cat.retain(|byte| byte.is_ascii_digit() || matches!(byte, b',' | b'-'));
    }
    vars
}

fn array(vars: BTreeMap<String, Value>) -> Value {
    let entries = vars.into_iter();
    Value::Array(
        entries
            .map(|(name, value)| (Key::String(name.into_bytes()), value))
            .collect(),
    )
}

fn int(value: u64) -> Value {
    Value::Int(i64::try_from(value).unwrap_or(i64::MAX))
}

impl MainQuery {
    pub(crate) fn new(
        vars: BTreeMap<String, Value>,
        flags: BTreeSet<String>,
        request: Arc<AtomicUsize>,
    ) -> MainQuery {
        MainQuery {
            vars: typed(vars),
            flags,
            request,
            ..MainQuery::default()
        }
    }

    /// Takes `n` conditions from the query's budget and the request's, or
    /// says which one has none left.
    pub(crate) fn spend(&mut self, n: usize) -> Result<(), &'static str> {
        if self.spent.saturating_add(n) > MAX_QUERY_CONDITIONS {
            return Err("at most 256 conditions are added to a query");
        }
        let taken = self.request.fetch_add(n, Ordering::Relaxed);
        if taken.saturating_add(n) > MAX_REQUEST_CONDITIONS {
            self.request.fetch_sub(n, Ordering::Relaxed);
            return Err("at most 1024 conditions are added in a request");
        }
        self.spent += n;
        Ok(())
    }

    /// `$query->get( $name )`: '' for a var not set.
    pub(crate) fn get(&self, name: &str) -> Value {
        let value = self.set.get(name).or_else(|| self.vars.get(name));
        value.cloned().unwrap_or(Value::String(Vec::new()))
    }

    /// The post type the query was made for, whatever a hook set since.
    pub(crate) fn listed(&self) -> String {
        let of = self.vars.get("post_type").map(Value::to_php_string);
        String::from_utf8_lossy(&of.unwrap_or_default()).into_owned()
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
        array(self.current())
    }

    /// The vars as they are once `name` is set to `value`.
    pub(crate) fn with(&self, name: &str, value: &Value) -> Value {
        let mut vars = self.current();
        vars.insert(name.to_owned(), value.clone());
        array(vars)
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
