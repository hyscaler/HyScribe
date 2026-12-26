// SPDX-License-Identifier: AGPL-3.0-or-later

//! `tax_query` as `WP_Tax_Query` reads it: first order clauses of a
//! `taxonomy` and `terms` by `term_id`, `slug`, `name` or
//! `term_taxonomy_id`, with each `operator`, nested under `AND` or `OR`. The
//! terms are looked up as `transform_query()` does, in the clause's own
//! taxonomy alone: PHP takes a `term_taxonomy_id` of any.

use hyscribe_db::DbError;
use hyscribe_model::{Clause, Group, TermQuery, TermTest};
use hyscribe_phpser::{Key, Value, absint, lookup};
use hyscribe_render::formatting::sanitize_title;
use hyscribe_write::Read;

use super::{MAX_TERM_CLAUSES, MAX_TERMS};
use crate::extensions::reads::plain_name;

/// How many queries nest in one another.
const MAX_DEPTH: usize = 4;

/// The keys that make a clause a first order one.
const KEYS: [&str; 5] = ["terms", "taxonomy", "include_children", "field", "operator"];

/// The core taxonomies the host does not list to an extension, whose terms
/// a query does not read.
const UNLISTED: [&str; 5] = [
    "nav_menu",
    "link_category",
    "wp_theme",
    "wp_template_part_area",
    "wp_pattern_category",
];

/// Whether a taxonomy is registered, and then whether it is hierarchical.
pub(in crate::extensions) type Registered<'a> = &'a (dyn Fn(&str) -> Option<bool> + Sync);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Operator {
    In,
    NotIn,
    And,
    Exists,
    NotExists,
}

#[derive(Clone, Debug, PartialEq)]
enum Terms {
    Ids(Vec<u64>),
    TaxonomyIds(Vec<u64>),
    Slugs(Vec<Vec<u8>>),
    Names(Vec<Vec<u8>>),
}

/// A first order clause as asked, its terms not looked up yet.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::extensions) struct Asked {
    taxonomy: String,
    /// None for a taxonomy that is not registered.
    hierarchical: Option<bool>,
    operator: Operator,
    terms: Terms,
    children: bool,
}

impl Asked {
    /// `cat`, `tag_id` and the lists of terms as a clause beside those of a
    /// `tax_query`: their children are in the list already.
    pub(super) fn listed(filter: hyscribe_model::TermFilter) -> Asked {
        Asked {
            hierarchical: Some(filter.taxonomy == "category"),
            taxonomy: filter.taxonomy,
            operator: match filter.exclude {
                true => Operator::NotIn,
                false => Operator::In,
            },
            terms: Terms::Ids(filter.terms),
            children: false,
        }
    }

    /// Whether the clause at the top of a query makes it an archive, and
    /// then whether of a taxonomy of its own, `is_tax()`.
    pub(super) fn archive(&self) -> Option<bool> {
        let own = !["category", "post_tag"].contains(&self.taxonomy.as_str());
        (self.operator != Operator::NotIn).then_some(own)
    }
}

/// How many first order clauses `group` holds at any depth.
pub(super) fn count<T>(group: &Group<T>) -> usize {
    let of = |clause: &Clause<T>| match clause {
        Clause::One(_) => 1,
        Clause::Group(group) => count(group),
    };
    group.clauses.iter().map(of).sum()
}

/// `asked`, none when it asks for nothing; `None` when it is not served.
pub(super) fn tax_query(
    asked: Option<&Value>,
    registered: Registered<'_>,
) -> Option<Option<Group<Asked>>> {
    match asked.filter(|asked| !asked.is_empty()) {
        None => Some(None),
        Some(Value::Array(entries)) => {
            let group = group(entries, registered, MAX_DEPTH)?;
            let held = group.as_ref().is_none_or(|g| count(g) <= MAX_TERM_CLAUSES);
            held.then_some(group)
        }
        Some(_) => None,
    }
}

/// Whether a `relation` is `OR`.
pub(super) fn any(entries: &[(Key, Value)]) -> bool {
    let relation = lookup(entries, "relation");
    relation.is_some_and(|relation| relation.to_php_string().eq_ignore_ascii_case(b"or"))
}

/// `sanitize_query()`: the clauses of `entries`, none for none; an entry that
/// is no array is no clause.
fn group(
    entries: &[(Key, Value)],
    registered: Registered<'_>,
    depth: usize,
) -> Option<Option<Group<Asked>>> {
    if depth == 0 || entries.len() > hyscribe_ext::MAX_QUERY_LIST {
        return None;
    }
    let mut clauses = Vec::new();
    for entry in entries.iter().filter_map(|(_, entry)| entry.as_array()) {
        if entry.is_empty() || KEYS.iter().any(|key| lookup(entry, key).is_some()) {
            clauses.push(Clause::One(clause(entry, registered)?));
        } else {
            clauses.extend(group(entry, registered, depth - 1)?.map(Clause::Group));
        }
    }
    let any = any(entries);
    Some((!clauses.is_empty()).then_some(Group { any, clauses }))
}

fn clause(entry: &[(Key, Value)], registered: Registered<'_>) -> Option<Asked> {
    let get = |name| lookup(entry, name);
    let taxonomy = String::from_utf8(get("taxonomy")?.as_bytes()?.to_vec()).ok()?;
    if UNLISTED.contains(&taxonomy.as_str()) {
        return None;
    }
    let operator = match get("operator").map(Value::to_php_string).as_deref() {
        None | Some(b"IN") => Operator::In,
        Some(b"NOT IN") => Operator::NotIn,
        Some(b"AND") => Operator::And,
        Some(b"EXISTS") => Operator::Exists,
        Some(b"NOT EXISTS") => Operator::NotExists,
        Some(_) => return None,
    };
    let given: Vec<&Value> = match get("terms") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(terms)) => terms.iter().map(|(_, term)| term).collect(),
        Some(term) => vec![term],
    };
    if given.len() > MAX_TERMS || given.iter().any(|term| matches!(term, Value::Array(_))) {
        return None;
    }
    let ids = || unique(given.iter().map(|id| absint(id)));
    let texts = |read: fn(&[u8]) -> Option<Vec<u8>>| {
        let texts = given.iter().map(|text| read(&text.to_php_string()));
        texts.collect::<Option<Vec<_>>>().map(unique)
    };
    let terms = match get("field").map(Value::to_php_string).as_deref() {
        None | Some(b"term_id") => Terms::Ids(ids()),
        Some(b"term_taxonomy_id") => Terms::TaxonomyIds(ids()),
        Some(b"slug") => Terms::Slugs(texts(|slug| Some(sanitize_title(slug)))?),
        Some(b"name") => Terms::Names(texts(|name| plain_name(name).ok().map(|()| name.to_vec()))?),
        Some(_) => return None,
    };
    Some(Asked {
        hierarchical: registered(&taxonomy),
        taxonomy,
        operator,
        terms,
        children: get("include_children").is_none_or(|children| !children.is_empty()),
    })
}

/// Each of `values` once, in order.
fn unique<T: PartialEq>(values: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut kept = Vec::new();
    for value in values {
        if !kept.contains(&value) {
            kept.push(value);
        }
    }
    kept
}

/// The clauses of `group` with their terms looked up. The outer `None` is a
/// query not served, whose terms with their children are past the bound; the
/// inner one a query no clause of which adds a condition.
pub(in crate::extensions) async fn looked_up(
    read: &mut Read<'_, '_>,
    group: &Group<Asked>,
    left: &mut usize,
) -> Result<Option<Option<Group<TermTest>>>, DbError> {
    let mut clauses = Vec::new();
    for clause in &group.clauses {
        let found = match clause {
            Clause::One(asked) => test(read, asked, left).await?.map(|t| t.map(Clause::One)),
            Clause::Group(group) => Box::pin(looked_up(read, group, left))
                .await?
                .map(|group| group.map(Clause::Group)),
        };
        match found {
            Some(found) => clauses.extend(found),
            None => return Ok(None),
        }
    }
    let any = group.any;
    Ok(Some(
        (!clauses.is_empty()).then_some(Group { any, clauses }),
    ))
}

/// `get_sql_for_clause()` of `asked`: its test, or none for one that adds no
/// condition. The outer `None` is past the bound.
async fn test(
    read: &mut Read<'_, '_>,
    asked: &Asked,
    left: &mut usize,
) -> Result<Option<Option<TermTest>>, DbError> {
    // `0 = 1`.
    let never = Ok(Some(Some(TermTest::In(Vec::new()))));
    let Some(hierarchical) = asked.hierarchical else {
        return never;
    };
    let taxonomy = || asked.taxonomy.clone();
    match asked.operator {
        Operator::Exists => return Ok(Some(Some(TermTest::Exists(taxonomy(), true)))),
        Operator::NotExists => return Ok(Some(Some(TermTest::Exists(taxonomy(), false)))),
        Operator::In | Operator::NotIn | Operator::And => {}
    }
    let by = TermQuery {
        taxonomy: taxonomy(),
        ..TermQuery::default()
    };
    // `array_filter()`: terms that are all empty ask for none.
    let (query, count, empty) = match asked.terms.clone() {
        Terms::Ids(ids) => {
            let (n, empty) = (ids.len(), ids.iter().all(|id| *id == 0));
            (
                TermQuery {
                    include: ids,
                    ..by.clone()
                },
                n,
                empty,
            )
        }
        Terms::TaxonomyIds(ids) => {
            let (n, empty) = (ids.len(), ids.iter().all(|id| *id == 0));
            (
                TermQuery {
                    taxonomy_ids: ids,
                    ..by.clone()
                },
                n,
                empty,
            )
        }
        Terms::Slugs(slugs) => {
            let (n, empty) = (slugs.len(), slugs.iter().all(|slug| falsy(slug)));
            (
                TermQuery {
                    slugs,
                    ..by.clone()
                },
                n,
                empty,
            )
        }
        Terms::Names(names) => {
            let (n, empty) = (names.len(), names.iter().all(|name| falsy(name)));
            (
                TermQuery {
                    names,
                    ..by.clone()
                },
                n,
                empty,
            )
        }
    };
    let all = asked.operator == Operator::And;
    let mut found = Vec::new();
    if !empty {
        *left = match left.checked_sub(count) {
            Some(left) => left,
            None => return Ok(None),
        };
        let limit = (!hierarchical).then_some(count as u64);
        found = read.term_ids(&TermQuery { limit, ..query }).await?;
        // `Inexistent terms.`
        if all && found.len() < count {
            return never;
        }
    }
    if hierarchical && asked.children && !found.is_empty() {
        let tree = read
            .get_option(&format!("{}_children", asked.taxonomy))
            .await?;
        let with: Vec<u64> = found
            .iter()
            .flat_map(|(term, _)| crate::query::with_children(&tree, vec![*term]))
            .collect();
        let include = unique(with.iter().copied());
        *left = match left.checked_sub(include.len().saturating_sub(found.len())) {
            Some(left) => left,
            None => return Ok(None),
        };
        found = read.term_ids(&TermQuery { include, ..by }).await?;
        // A term given with its parent is listed twice and found once.
        if all && found.len() < with.len() {
            return never;
        }
    }
    let ids: Vec<u64> = found.into_iter().map(|(_, id)| id).collect();
    Ok(Some(match (asked.operator, ids.is_empty()) {
        (Operator::In, _) => Some(TermTest::In(ids)),
        (_, true) => None,
        (Operator::NotIn, false) => Some(TermTest::NotIn(ids)),
        (_, false) => Some(TermTest::All(ids)),
    }))
}

/// `''` and `'0'`.
fn falsy(text: &[u8]) -> bool {
    text.is_empty() || text == b"0"
}

#[cfg(test)]
mod tests;
