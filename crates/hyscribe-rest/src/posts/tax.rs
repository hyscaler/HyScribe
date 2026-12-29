// SPDX-License-Identifier: AGPL-3.0-or-later

//! `prepare_tax_query()`: the terms a collection of posts asks for or leaves
//! out, of each taxonomy of its type.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use hyscribe_model::{Clause, Group, PostQuery, TermFilter, TermQuery, TermTest};
use hyscribe_phpser::{Key, Value};

use super::{Kind, strings};
use crate::filters::entry;
use crate::response::{int, list, object, text};
use crate::terms::{Tree, hierarchical, hierarchy, once};
use crate::{Context, Params, RestError};

/// The most terms the filters of a request ask for with those under them,
/// well under the values one query binds.
const MAX_TERMS: usize = 5_000;

/// The most terms a post is asked to have all of: each post's are counted.
const MAX_ALL: usize = 256;

/// One taxonomy's terms to include or leave out, as the request sent them.
struct Sent {
    taxonomy: &'static str,
    terms: Vec<u64>,
    children: bool,
    all: bool,
    exclude: bool,
}

/// One taxonomy's terms to include or leave out, each once.
struct Asked {
    filter: TermFilter,
    /// `include_children`, of a hierarchical taxonomy.
    children: bool,
    /// The operator `AND`: posts with every term.
    all: bool,
}

/// Sets the clauses of `query` by terms: plain ones, or a `WP_Tax_Query`
/// where a filter asks for the terms under its own, for every term, or for
/// either of several clauses.
pub(super) fn filter(
    query: &mut PostQuery,
    context: &Context,
    params: &Params,
    kind: Kind,
) -> Result<(), RestError> {
    let asked = asked(params, kind);
    let formats = usize::from(query.formats.is_some());
    let any = asked.len() + formats > 1 && params.text("tax_relation") == b"OR";
    if asked.is_empty() || !any && !asked.iter().any(|asked| asked.children || asked.all) {
        query.terms = asked.into_iter().map(|asked| asked.filter).collect();
        return Ok(());
    }
    let mut left = MAX_TERMS;
    let mut clauses = Vec::new();
    for asked in asked {
        clauses.extend(test(context, asked, &mut left)?.map(Clause::One));
    }
    // PHP puts the formats among the other clauses, whatever relates those.
    if any {
        clauses.extend(formats_test(context, query).map(Clause::Group));
    }
    query.tax = (!clauses.is_empty()).then_some(Group { any, clauses });
    Ok(())
}

fn asked(params: &Params, kind: Kind) -> Vec<Asked> {
    let filter = |sent: Sent| Asked {
        children: sent.children && hierarchical(sent.taxonomy),
        all: sent.all,
        filter: TermFilter {
            taxonomy: sent.taxonomy.into(),
            terms: once(sent.terms.into_iter()),
            exclude: sent.exclude,
        },
    };
    sent(params, kind).into_iter().map(filter).collect()
}

/// The filters of the request that name terms, as `prepare_tax_query()`
/// reads them.
fn sent(params: &Params, kind: Kind) -> Vec<Sent> {
    let mut filters = Vec::new();
    for (taxonomy, base) in kind.taxonomies() {
        for (name, exclude) in [(*base, false), (kind.exclude(base), true)] {
            let Some(limit) = params.get(name).filter(|limit| !limit.is_empty()) else {
                continue;
            };
            let field = |key: &str| limit.get_str(key).filter(|value| !value.is_empty());
            let terms = if crate::schema::is_list(limit) {
                Some(limit)
            } else {
                field("terms")
            };
            let ids = terms.and_then(Value::as_array).unwrap_or_default().iter();
            let terms: Vec<u64> = ids.map(|(_, id)| id.to_int().unsigned_abs()).collect();
            if !terms.is_empty() {
                filters.push(Sent {
                    taxonomy,
                    terms,
                    children: field("include_children").is_some(),
                    all: field("operator").is_some_and(|op| op.as_bytes() == Some(b"AND")),
                    exclude,
                });
            }
        }
    }
    filters
}

/// The `tax_query` of `prepare_tax_query()` with `format`'s clauses.
pub(super) fn args(
    params: &Params,
    kind: Kind,
    format: Option<&Value>,
) -> Option<Vec<(Key, Value)>> {
    let relation = params
        .get("tax_relation")
        .filter(|relation| !relation.is_empty());
    let mut clauses: Vec<Value> = Vec::new();
    for sent in sent(params, kind) {
        let operator = match (sent.exclude, sent.all) {
            (true, _) => "NOT IN",
            (false, true) => "AND",
            (false, false) => "IN",
        };
        clauses.push(object([
            ("taxonomy", text(sent.taxonomy)),
            ("field", text("term_id")),
            ("terms", list(sent.terms.into_iter().map(int).collect())),
            ("include_children", Value::Bool(sent.children)),
            ("operator", text(operator)),
        ]));
    }
    let numbered = |clauses: Vec<Value>| (0..).map(Key::Int).zip(clauses);
    let formats = format.map(|_| {
        // `unset()` leaves the others their keys.
        let (standard, named): (Vec<_>, Vec<_>) = (0..)
            .zip(strings(params, "format"))
            .partition(|(_, format)| format == b"standard");
        let of = |operator: &str| {
            vec![
                entry("taxonomy", text("post_format")),
                entry("field", text("slug")),
                entry("operator", text(operator)),
            ]
        };
        let mut wanted = Vec::new();
        if !standard.is_empty() {
            wanted.push(Value::Array(of("NOT EXISTS")));
        }
        if !named.is_empty() {
            let terms = named
                .iter()
                .map(|(at, format)| (Key::Int(*at), text([b"post-format-", &format[..]].concat())));
            let mut clause = of("IN");
            clause.insert(2, entry("terms", Value::Array(terms.collect())));
            wanted.push(Value::Array(clause));
        }
        let mut formats = vec![entry("relation", text("OR"))];
        formats.extend(numbered(wanted));
        formats
    });
    let relation = relation.map(|relation| entry("relation", relation.clone()));
    if relation.is_none() && clauses.is_empty() {
        return formats;
    }
    if let Some(formats) = formats {
        clauses.push(Value::Array(vec![
            entry("relation", text("AND")),
            (Key::Int(0), Value::Array(formats)),
        ]));
    }
    Some(relation.into_iter().chain(numbered(clauses)).collect())
}

/// `WP_Tax_Query::get_sql_for_clause()` of `asked`: none for one that adds
/// no condition.
fn test(context: &Context, asked: Asked, left: &mut usize) -> Result<Option<TermTest>, RestError> {
    let TermFilter {
        taxonomy,
        mut terms,
        exclude,
    } = asked.filter;
    let mut twice = false;
    if asked.children {
        let tree = match hierarchy(context, &taxonomy) {
            Some(tree) => tree,
            None => unstored(context, &taxonomy)?,
        };
        (terms, twice) = with_children(&tree, &terms, *left).ok_or_else(RestError::not_ported)?;
    }
    let count = terms.len();
    *left = left.checked_sub(count).ok_or_else(RestError::not_ported)?;
    if asked.all && count > MAX_ALL {
        return Err(RestError::not_ported());
    }
    let found = context.site.term_taxonomy_ids(&TermQuery {
        taxonomy,
        include: terms,
        ..TermQuery::default()
    });
    Ok(match (exclude, asked.all) {
        (true, _) => (!found.is_empty()).then_some(TermTest::NotIn(found)),
        (false, true) if found.len() == count && !twice => Some(TermTest::All(found)),
        // One of the terms is not there, or PHP counts it twice.
        (false, true) => Some(TermTest::In(Vec::new())),
        (false, false) => Some(TermTest::In(found)),
    })
}

/// `terms` with those under them in `tree`, each once, and whether one is
/// there twice for PHP, which adds what is under each to the list: given with
/// one above it, or under two. None past `most`. A stored hierarchy that runs
/// in a circle, on which PHP never ends, is read once.
fn with_children(tree: &Tree, terms: &[u64], most: usize) -> Option<(Vec<u64>, bool)> {
    // The given term each was first found under.
    let mut under: HashMap<u64, u64> = HashMap::new();
    let (mut found, mut twice) = (Vec::new(), false);
    for given in terms {
        let mut next = found.len();
        let mut reached = std::slice::from_ref(given);
        loop {
            for id in reached {
                match under.entry(*id) {
                    Entry::Occupied(first) => twice |= first.get() != given,
                    Entry::Vacant(new) => {
                        new.insert(*given);
                        found.push(*id);
                    }
                }
            }
            if found.len() > most {
                return None;
            }
            let Some(id) = found.get(next) else {
                break;
            };
            reached = tree.get(id).map(Vec::as_slice).unwrap_or_default();
            next += 1;
        }
    }
    Some((found, twice))
}

/// The hierarchy of `taxonomy` that `_get_term_hierarchy()` reads from its
/// terms where the option does not hold it, and which only PHP then stores.
fn unstored(context: &Context, taxonomy: &str) -> Result<Tree, RestError> {
    let every = TermQuery {
        taxonomy: taxonomy.into(),
        ..TermQuery::default()
    };
    if context.site.count_terms(&every) > MAX_TERMS as u64 {
        return Err(RestError::not_ported());
    }
    let terms = context.site.terms(&every);
    let mut tree = Tree::new();
    for term in terms.iter().filter(|term| term.parent > 0) {
        tree.entry(term.parent).or_default().push(term.id);
    }
    Ok(tree)
}

/// The formats `query` asks for, taken from it as a clause.
fn formats_test(context: &Context, query: &mut PostQuery) -> Option<Group<TermTest>> {
    let formats = query.formats.take()?;
    let mut clauses = Vec::new();
    if formats.standard {
        clauses.push(Clause::One(TermTest::Exists("post_format".into(), false)));
    }
    if !formats.slugs.is_empty() {
        let slugs = formats.slugs.into_iter().map(String::into_bytes);
        clauses.push(Clause::One(TermTest::In(context.site.term_taxonomy_ids(
            &TermQuery {
                taxonomy: "post_format".into(),
                slugs: slugs.collect(),
                ..TermQuery::default()
            },
        ))));
    }
    Some(Group { any: true, clauses })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_term_brings_those_under_it_once() {
        let tree = Tree::from([(1, vec![2, 3]), (3, vec![4, 3]), (4, vec![5]), (6, vec![5])]);
        let found = |terms: &[u64], most| with_children(&tree, terms, most);
        assert_eq!(found(&[1], 5), Some((vec![1, 2, 3, 4, 5], false)));
        assert_eq!(found(&[1], 4), None);
        assert_eq!(found(&[5, 9], 2), Some((vec![5, 9], false)));
        assert_eq!(found(&[5, 9], 1), None);
        // Given above it or below it, and under two.
        assert_eq!(found(&[4, 5], 9), Some((vec![4, 5], true)));
        assert_eq!(found(&[5, 4], 9), Some((vec![5, 4], true)));
        assert_eq!(found(&[4, 6], 9), Some((vec![4, 5, 6], true)));
        assert_eq!(found(&[], 0), Some((Vec::new(), false)));
    }

    /// Every term of a hierarchy as deep as it has terms, each given.
    #[test]
    fn a_deep_hierarchy_is_walked_once() {
        let last = 200_000;
        let tree: Tree = (1..last).map(|id| (id, vec![id + 1])).collect();
        let every: Vec<u64> = (1..=last).collect();
        let most = every.len();
        assert_eq!(with_children(&tree, &every, most), Some((every, true)));
        assert_eq!(with_children(&tree, &[1], most - 1), None);
    }
}
