// SPDX-License-Identifier: AGPL-3.0-or-later

//! The main query of a list page or a feed as extensions change it (ADR
//! 0029): the vars `pre_get_posts` may set, read as `WP_Query::get_posts()`
//! reads them, and the typed clauses of the clause filters. A var
//! `WP_Query` reads that is not served here is refused when it is set; a
//! var of the extension's own is kept, as `WP_Query` keeps it.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use hyscribe_db::DbError;
use hyscribe_ext::sql::clauses::Clauses;
use hyscribe_model::{PostQuery, TermFilter};
use hyscribe_phpser::{Value, absint, lookup};

use crate::Site;

/// The vars `WP_Query` reads that the main query does not serve.
const UNSERVED: [&str; 60] = [
    "error",
    "m",
    "p",
    "post_parent",
    "subpost",
    "subpost_id",
    "attachment",
    "attachment_id",
    "name",
    "pagename",
    "page_id",
    "second",
    "minute",
    "hour",
    "day",
    "monthnum",
    "year",
    "w",
    "category_name",
    "tag",
    "cat",
    "tag_id",
    "author",
    "author_name",
    "feed",
    "tb",
    "paged",
    "meta_value",
    "preview",
    "s",
    "sentence",
    "title",
    "fields",
    "menu_order",
    "embed",
    "category__in",
    "category__not_in",
    "category__and",
    "post__not_in",
    "post_name__in",
    "tag__in",
    "tag__not_in",
    "tag__and",
    "tag_slug__in",
    "tag_slug__and",
    "post_parent__in",
    "post_parent__not_in",
    "author__in",
    "author__not_in",
    "search_columns",
    "post_type",
    "post_status",
    "nopaging",
    "offset",
    "ignore_sticky_posts",
    "suppress_filters",
    "date_query",
    "meta_compare",
    "meta_type",
    "perm",
];

/// The taxonomies whose terms have no children.
const FLAT: [&str; 2] = ["post_tag", "post_format"];

/// A `tax_query` clause as `WP_Tax_Query` reads it.
#[derive(Debug, PartialEq)]
struct TaxClause {
    taxonomy: String,
    field: Field,
    terms: Vec<Value>,
    exclude: bool,
    children: bool,
}

/// The field a clause's terms name.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Field {
    TermId,
    TermTaxonomyId,
    Slug,
}

/// Why `$query->set( $name, $value )` is not served, if it is not.
/// `vars` are the query's as the hooks hold them, which an order and a meta
/// query read each other from, whichever comes first.
pub(super) fn served(
    name: &str,
    value: &Value,
    vars: &BTreeMap<String, Value>,
    stored: &[u8],
) -> Result<(), String> {
    let with_meta = |meta: Option<&Value>| {
        let meta = meta.and_then(super::query::meta_query);
        matches!(meta, Some(Some(_)))
    };
    match name {
        "posts_per_page" => per_page(value, stored).map(drop),
        "orderby" => ordered(value, with_meta(vars.get("meta_query"))),
        "order" => match value {
            Value::String(_) => Ok(()),
            _ => Err("order is ASC or DESC".into()),
        },
        "meta_key" if value.is_empty() => Ok(()),
        "meta_key" => Err("a meta_key order is not served on the main query".into()),
        "meta_query" => match super::query::meta_query(value) {
            Some(Some(_))
                if vars
                    .get("orderby")
                    .is_some_and(|by| !super::query::core_keys(by)) =>
            {
                Err("a meta_query with an orderby outside core's is not served".into())
            }
            Some(_) => Ok(()),
            None => Err("the meta_query is not served on the main query".into()),
        },
        "tax_query" => tax_query(value).map(drop),
        "post__in" => ids(value).map(drop),
        name if UNSERVED.contains(&name) => Err(format!("{name} is not served on the main query")),
        _ => Ok(()),
    }
}

/// `posts_per_page`: 1 to 100, or the site's for ''.
fn per_page(value: &Value, stored: &[u8]) -> Result<u32, String> {
    let asked = hyscribe_admin::media::posts_per_page(Some(value), stored);
    match asked.and_then(|n| u32::try_from(n).ok()) {
        Some(n @ 1..=100) => Ok(n),
        _ => Err("posts_per_page is 1 to 100".into()),
    }
}

/// `orderby`, but the relevance order a search keeps, the database's order
/// (`none`, `false` or an empty list) and, with a meta query, a key outside
/// core's.
fn ordered(value: &Value, meta: bool) -> Result<(), String> {
    let keys: Vec<Vec<u8>> = match value {
        Value::Array(keys) => keys.iter().map(|(key, _)| key.to_php_string()).collect(),
        Value::String(by) => by.split(|&b| b == b' ').map(<[u8]>::to_vec).collect(),
        _ => return Err("orderby is a string or a list".into()),
    };
    if keys.iter().any(|key| key == b"relevance") {
        return Err("the relevance order is not served on the main query".into());
    }
    if super::query::unordered(value) {
        return Err("an orderby of none is not served on the main query".into());
    }
    match meta && !super::query::core_keys(value) {
        true => Err("an orderby outside core's with a meta_query is not served".into()),
        false => Ok(()),
    }
}

/// `post__in`: post IDs, none for an empty list.
fn ids(value: &Value) -> Result<Vec<u64>, String> {
    let ids = value.as_array().ok_or("post__in is a list")?;
    let id = |(_, id): &(hyscribe_phpser::Key, Value)| match id {
        Value::Int(id) => u64::try_from(*id).ok(),
        _ => None,
    };
    ids.iter()
        .map(id)
        .collect::<Option<_>>()
        .ok_or_else(|| "post__in lists post IDs".into())
}

/// A `tax_query` of first order clauses joined by `AND`: a taxonomy, its
/// terms by `term_id`, `term_taxonomy_id` or `slug`, `IN` or `NOT IN`, and
/// the children of a category's terms only.
fn tax_query(value: &Value) -> Result<Vec<TaxClause>, String> {
    let entries = value.as_array().ok_or("tax_query is a list")?;
    let mut clauses = Vec::new();
    for (key, entry) in entries {
        if key.to_php_string() == b"relation" {
            match entry.to_php_string().eq_ignore_ascii_case(b"and") {
                true => continue,
                false => return Err("a tax_query's relation is AND".into()),
            }
        }
        clauses.push(tax_clause(entry)?);
    }
    Ok(clauses)
}

fn tax_clause(entry: &Value) -> Result<TaxClause, String> {
    let fields = entry.as_array().ok_or("a tax_query clause is a list")?;
    let get = |name| lookup(fields, name);
    let Some(Value::String(taxonomy)) = get("taxonomy") else {
        return Err("a tax_query clause names its taxonomy; nested ones are not served".into());
    };
    let taxonomy = String::from_utf8_lossy(taxonomy).into_owned();
    let text = |name, default: &str| {
        get(name).map_or_else(|| default.as_bytes().to_vec(), Value::to_php_string)
    };
    let field = match text("field", "term_id").to_ascii_lowercase().as_slice() {
        b"term_id" | b"id" => Field::TermId,
        b"term_taxonomy_id" => Field::TermTaxonomyId,
        b"slug" => Field::Slug,
        _ => return Err("a tax_query field is term_id, term_taxonomy_id or slug".into()),
    };
    let exclude = match text("operator", "IN").to_ascii_uppercase().as_slice() {
        b"IN" => false,
        b"NOT IN" => true,
        _ => return Err("a tax_query operator is IN or NOT IN".into()),
    };
    let terms = match get("terms") {
        Some(Value::Array(terms)) => terms.iter().map(|(_, term)| term.clone()).collect(),
        Some(term @ (Value::String(_) | Value::Int(_))) => vec![term.clone()],
        _ => return Err("a tax_query clause's terms are a term or a list".into()),
    };
    let children = get("include_children").is_none_or(|children| !children.is_empty());
    let hierarchical = !FLAT.contains(&taxonomy.as_str());
    if children && hierarchical && (taxonomy != "category" || field == Field::TermTaxonomyId) {
        let why = "include_children is false but for a category's terms by term_id or slug";
        return Err(why.into());
    }
    Ok(TaxClause {
        taxonomy,
        field,
        terms,
        exclude,
        children: children && hierarchical,
    })
}

/// The conditional tags of a list page that hold.
pub(crate) struct Flags {
    pub(crate) feed: bool,
    pub(crate) search: bool,
    pub(crate) paged: bool,
    pub(crate) front: bool,
    pub(crate) date: bool,
    pub(crate) archive: bool,
    /// The archive's own tags, such as `is_category` or `is_month`.
    pub(crate) kinds: Vec<&'static str>,
}

impl Flags {
    fn names(&self) -> BTreeSet<String> {
        let archive = self.date || self.archive;
        let home = !archive && !self.search && !self.feed;
        let held = [
            ("is_main_query", true),
            ("is_feed", self.feed),
            ("is_search", self.search),
            ("is_paged", self.paged),
            ("is_archive", archive),
            ("is_home", home),
            ("is_front_page", home && self.front),
            ("is_date", self.date),
        ];
        let held = held.into_iter().filter(|(_, on)| *on).map(|(name, _)| name);
        held.chain(self.kinds.iter().copied())
            .map(String::from)
            .collect()
    }
}

/// The post types the front end serves that are publicly queryable.
const QUERYABLE: [&str; 2] = ["post", "attachment"];

/// Runs the main query's hooks over `query`, the request's `asked` vars:
/// the clauses they added. A refusal leaves the query finding nothing, as
/// PHP's finds nothing when its SQL fails.
pub(crate) async fn change(
    site: &Site,
    asked: &HashMap<String, String>,
    flags: &Flags,
    query: &mut PostQuery,
) -> Result<Option<Clauses>, DbError> {
    let Some(running) = &site.running else {
        return Ok(None);
    };
    let vars: BTreeMap<String, Value> = asked
        .iter()
        .filter(|(name, _)| crate::rewrite::is_query_var(name))
        // `WP::parse_request()` drops a `post_type` that is not publicly
        // queryable, as `page` is not.
        .filter(|(name, value)| name.as_str() != "post_type" || QUERYABLE.contains(&value.as_str()))
        .map(|(name, value)| (name.clone(), Value::String(value.as_bytes().to_vec())))
        .collect();
    let changed = running.request.main_query(vars, flags.names());
    let get = |name: &str| changed.vars.get(name);
    // A feed lists `posts_per_rss` posts whatever the page size.
    let stored = site.raw_option("posts_per_page");
    if let Some(Ok(per_page)) = get("posts_per_page").map(|value| per_page(value, stored))
        && !flags.feed
    {
        let paged = absint(&Value::String(
            asked.get("paged").cloned().unwrap_or_default().into_bytes(),
        ));
        query.limit = per_page;
        query.offset = u32::try_from(crate::offset(paged, per_page.into())).unwrap_or(u32::MAX);
    }
    if let Some(Some(meta)) = get("meta_query").and_then(super::query::meta_query) {
        query.meta = Some(meta);
    }
    if let Some(Ok(ids)) = get("post__in").map(ids)
        && !ids.is_empty()
    {
        query.include = Some(ids);
    }
    for clause in get("tax_query")
        .and_then(|value| tax_query(value).ok())
        .unwrap_or_default()
    {
        terms(site, clause, query).await?;
    }
    if get("orderby").is_some() || get("order").is_some() {
        let by = get("orderby").cloned().unwrap_or(Value::Null);
        // An order the `query` call does not serve was refused when set.
        let order = super::query::order(Some(&by), get("order"), query);
        query.order = order.unwrap_or_default();
    }
    if changed.refused {
        query.include = Some(Vec::new());
    }
    Ok(changed.clauses)
}

/// A `tax_query` clause on `query`: terms by `term_taxonomy_id` in any
/// taxonomy, as `WP_Tax_Query` reads them; by ID or slug in the clause's,
/// with a category's children.
async fn terms(site: &Site, clause: TaxClause, query: &mut PostQuery) -> Result<(), DbError> {
    let numbers = || {
        clause
            .terms
            .iter()
            .map(absint)
            .filter(|&id| id != 0)
            .collect::<Vec<_>>()
    };
    let mut ids = match clause.field {
        Field::TermTaxonomyId => {
            query.term_taxonomy_ids.push((numbers(), clause.exclude));
            return Ok(());
        }
        Field::TermId => numbers(),
        Field::Slug => {
            let slugs: Vec<(String, Vec<u8>)> = clause
                .terms
                .iter()
                .map(|slug| (clause.taxonomy.clone(), slug.to_php_string()))
                .collect();
            let found = site.db.find_terms(&slugs, &[]).await?;
            found.into_iter().map(|(_, term)| term.id).collect()
        }
    };
    if clause.children {
        let stored = site
            .options
            .get("category_children")
            .map_or(&[][..], Vec::as_slice);
        let tree = hyscribe_phpser::decode(stored).unwrap_or(Value::Null);
        ids = crate::query::with_children(&tree, ids);
    }
    query.terms.push(TermFilter {
        taxonomy: clause.taxonomy,
        terms: ids,
        exclude: clause.exclude,
    });
    Ok(())
}

#[cfg(test)]
mod tests;
