// SPDX-License-Identifier: AGPL-3.0-or-later

//! `tax_query` as `WP_Tax_Query` reads it: first order clauses of a
//! `taxonomy` and `terms` by `term_id`, `slug`, `name` or
//! `term_taxonomy_id`, with each `operator`, nested under `AND` or `OR`. The
//! terms are looked up as `transform_query()` does, in the clause's own
//! taxonomy alone: PHP takes a `term_taxonomy_id` of any.

use hyscribe_db::DbError;
use hyscribe_model::{Clause, Group, TermQuery, TermTest};
use hyscribe_phpser::{Key, Value, absint, lookup, php_trim, wp_basename};
use hyscribe_render::formatting::{sanitize_title, sanitize_title_for_query};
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
    /// `true` when given as uppercase `NOT IN`, which keeps the clause out
    /// of `queried_terms`.
    NotIn(bool),
    /// `true` when given as uppercase `AND`, which fails on missing terms
    /// in `transform_query()`.
    And(bool),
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
    pub(in crate::extensions) fn listed(filter: hyscribe_model::TermFilter) -> Asked {
        Asked {
            hierarchical: Some(filter.taxonomy == "category"),
            taxonomy: filter.taxonomy,
            operator: match filter.exclude {
                true => Operator::NotIn(true),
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
        (self.operator != Operator::NotIn(true)).then_some(own)
    }
}

/// `category_name`, `tag` and the lists of slugs and of terms a post must all
/// have, as `parse_tax_query()` makes clauses of them; `None` for a list where
/// a text is asked, a text where a list is, and a term of 0.
pub(super) fn named(entries: &[(Key, Value)]) -> Option<Vec<Asked>> {
    let get = |name| lookup(entries, name).filter(|value| !value.is_empty());
    let clause = |taxonomy: &str, operator, terms, children| Asked {
        taxonomy: taxonomy.into(),
        hierarchical: Some(taxonomy == "category"),
        operator,
        terms,
        children,
    };
    let slugs = |parts: Vec<&[u8]>| {
        let parts = parts.into_iter().map(sanitize_title_for_query);
        Terms::Slugs(unique(parts))
    };
    let mut clauses = Vec::new();
    if let Some(name) = get("category_name") {
        let name = wp_basename(&text(name)?);
        let parts = |by: u8| split(&name, move |b| b == by);
        // Each of `a+b` is asked for, any of `a,b`.
        let asked = match name.contains(&b'+') {
            true => parts(b'+').into_iter().map(|part| vec![part]).collect(),
            false => vec![parts(b',').into_iter().map(php_trim).collect()],
        };
        let of = |parts| clause("category", Operator::In, slugs(parts), true);
        clauses.extend(asked.into_iter().map(of));
    }
    // `''` alone asks for no tag.
    let tag = lookup(entries, "tag").filter(|tag| **tag != Value::Null);
    let tag = tag.map_or(Some(Vec::new()), text)?;
    if !tag.is_empty() {
        let blank = |b: u8| matches!(b, b'\r' | b'\n' | b'\t' | b' ');
        let each = |b: u8| b == b'+' || blank(b);
        let (operator, parts) = if tag.contains(&b',') {
            (Operator::In, split(&tag, |b| b == b',' || blank(b)))
        } else if tag.iter().any(|&b| each(b)) || get("cat").is_some() {
            (Operator::And(true), split(&tag, each))
        } else {
            (Operator::In, vec![tag.as_slice()])
        };
        clauses.push(clause("post_tag", operator, slugs(parts), false));
    }
    for (name, operator) in [
        ("tag_slug__in", Operator::In),
        ("tag_slug__and", Operator::And(true)),
    ] {
        let Some(asked) = get(name) else { continue };
        let asked = list(asked)?;
        let asked: Vec<&[u8]> = asked.iter().map(Value::as_bytes).collect::<Option<_>>()?;
        clauses.push(clause("post_tag", operator, slugs(asked), false));
    }
    for (name, taxonomy) in [("category__and", "category"), ("tag__and", "post_tag")] {
        let Some(asked) = get(name) else { continue };
        let ids = unique(list(asked)?.iter().map(absint));
        if ids.contains(&0) {
            return None;
        }
        clauses.push(clause(
            taxonomy,
            Operator::And(true),
            Terms::Ids(ids),
            false,
        ));
    }
    Some(clauses)
}

/// A text or an integer as text.
fn text(value: &Value) -> Option<Vec<u8>> {
    matches!(value, Value::String(_) | Value::Int(_)).then(|| value.to_php_string())
}

/// The entries of a list within the bound.
fn list(value: &Value) -> Option<Vec<Value>> {
    let entries = value.as_array()?;
    let held = entries.len() <= hyscribe_ext::MAX_QUERY_LIST;
    held.then(|| entries.iter().map(|(_, value)| value.clone()).collect())
}

/// `preg_split()` at each run of the bytes `at` takes.
fn split(text: &[u8], at: impl Fn(u8) -> bool) -> Vec<&[u8]> {
    let mut parts = Vec::new();
    let mut rest = text;
    while let Some(end) = rest.iter().position(|&b| at(b)) {
        let (part, after) = rest.split_at(end);
        parts.push(part);
        let run = after.iter().take_while(|&&b| at(b)).count();
        rest = after.get(run..).unwrap_or_default();
    }
    parts.push(rest);
    parts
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
pub(in crate::extensions) fn tax_query(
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
    let raw = get("operator").map(Value::to_php_string);
    let upper = raw.as_deref().map(<[u8]>::to_ascii_uppercase);
    let operator = match upper.as_deref() {
        None | Some(b"IN") => Operator::In,
        Some(b"NOT IN") => Operator::NotIn(raw.as_deref() == Some(b"NOT IN")),
        Some(b"AND") => Operator::And(raw.as_deref() == Some(b"AND")),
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
    let texts = || given.iter().map(|text| text.to_php_string());
    let terms = match get("field").map(Value::to_php_string).as_deref() {
        None | Some(b"term_id") => Terms::Ids(ids()),
        Some(b"term_taxonomy_id") => Terms::TaxonomyIds(ids()),
        Some(b"slug") => Terms::Slugs(unique(texts().map(|slug| sanitize_title(&slug)))),
        Some(b"name") => {
            let names = texts().map(|name| plain_name(&name).ok().map(|()| name));
            Terms::Names(unique(names.collect::<Option<Vec<_>>>()?))
        }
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
        Operator::In | Operator::NotIn(_) | Operator::And(_) => {}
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
    // `transform_query()` checks `'AND' === $query['operator']` in uppercase,
    // except `term_taxonomy_id` without children, which skips it and counts
    // all given IDs directly in SQL.
    let strict_and = match asked.operator {
        Operator::And(exact) => {
            exact
                || matches!(asked.terms, Terms::TaxonomyIds(_)) && !(hierarchical && asked.children)
        }
        _ => false,
    };
    let mut found = Vec::new();
    if !empty {
        *left = match left.checked_sub(count) {
            Some(left) => left,
            None => return Ok(None),
        };
        let limit = (!hierarchical).then_some(count as u64);
        found = read.term_ids(&TermQuery { limit, ..query }).await?;
        // `Inexistent terms.`
        if strict_and && found.len() < count {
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
        if matches!(asked.operator, Operator::And(true)) && found.len() < with.len() {
            return never;
        }
    }
    let ids: Vec<u64> = found.into_iter().map(|(_, id)| id).collect();
    Ok(Some(match (asked.operator, ids.is_empty()) {
        (Operator::In, _) => Some(TermTest::In(ids)),
        (_, true) => None,
        (Operator::NotIn(_), false) => Some(TermTest::NotIn(ids)),
        (_, false) => Some(TermTest::All(ids)),
    }))
}

/// `''` and `'0'`.
fn falsy(text: &[u8]) -> bool {
    text.is_empty() || text == b"0"
}

#[cfg(test)]
mod tests;
