// SPDX-License-Identifier: AGPL-3.0-or-later

//! `prepare_tax_query()`: the terms a collection of posts asks for or leaves
//! out, of each taxonomy of its type.

use hyscribe_model::{Clause, Group, PostQuery, TermFilter, TermOrder, TermQuery, TermTest};
use hyscribe_phpser::Value;

use super::Kind;
use crate::terms::{children, hierarchical, hierarchy};
use crate::{Context, Params, RestError};

/// The most terms the filters of a request ask for with those under them,
/// well under the values one query binds.
const MAX_TERMS: usize = 5_000;

/// One taxonomy's terms to include or leave out.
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
            let mut ids: Vec<u64> = Vec::new();
            for (_, id) in terms.and_then(Value::as_array).unwrap_or_default() {
                let id = id.to_int().unsigned_abs();
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
            if !ids.is_empty() {
                filters.push(Asked {
                    children: field("include_children").is_some() && hierarchical(taxonomy),
                    all: field("operator").is_some_and(|op| op.as_bytes() == Some(b"AND")),
                    filter: TermFilter {
                        taxonomy: (*taxonomy).into(),
                        terms: ids,
                        exclude,
                    },
                });
            }
        }
    }
    filters
}

/// `WP_Tax_Query::get_sql_for_clause()` of `asked`: none for one that adds
/// no condition.
fn test(context: &Context, asked: Asked, left: &mut usize) -> Result<Option<TermTest>, RestError> {
    let TermFilter {
        taxonomy,
        mut terms,
        exclude,
    } = asked.filter;
    let mut count = terms.len();
    if asked.children {
        let tree = match hierarchy(context, &taxonomy) {
            Some(tree) => tree,
            None => unstored(context, &taxonomy)?,
        };
        let under: Vec<u64> = terms.iter().flat_map(|&id| children(&tree, id)).collect();
        // A term given with one above it counts twice and is found once.
        count += under.len();
        terms.extend(under);
        terms.sort_unstable();
        terms.dedup();
    }
    *left = left
        .checked_sub(terms.len())
        .ok_or_else(RestError::not_ported)?;
    let found = context.site.term_taxonomy_ids(&TermQuery {
        taxonomy,
        include: terms,
        ..TermQuery::default()
    });
    Ok(match (exclude, asked.all) {
        (true, _) => (!found.is_empty()).then_some(TermTest::NotIn(found)),
        (false, true) if found.len() == count => Some(TermTest::All(found)),
        // One of the terms is not there.
        (false, true) => Some(TermTest::In(Vec::new())),
        (false, false) => Some(TermTest::In(found)),
    })
}

/// The hierarchy of `taxonomy` that `_get_term_hierarchy()` reads from its
/// terms where the option does not hold it, and which only PHP then stores.
fn unstored(context: &Context, taxonomy: &str) -> Result<Vec<(u64, Vec<u64>)>, RestError> {
    let terms = context.site.terms(&TermQuery {
        taxonomy: taxonomy.into(),
        order: Some((TermOrder::TermId, false)),
        limit: Some(MAX_TERMS as u64 + 1),
        ..TermQuery::default()
    });
    if terms.len() > MAX_TERMS {
        return Err(RestError::not_ported());
    }
    let mut tree: Vec<(u64, Vec<u64>)> = Vec::new();
    for term in terms.iter().filter(|term| term.parent > 0) {
        match tree.iter_mut().find(|(parent, _)| *parent == term.parent) {
            Some((_, under)) => under.push(term.id),
            None => tree.push((term.parent, vec![term.id])),
        }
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
