// SPDX-License-Identifier: AGPL-3.0-or-later

//! The main query as extensions change it (ADR 0033): the vars `pre_get_posts` may set, read as `WP_Query::get_posts()`
//! reads them, and the typed clauses of the clause filters. A var
//! `WP_Query` reads that is not served here is refused when it is set; a
//! var of the extension's own is kept, as `WP_Query` keeps it.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use hyscribe_admin::posts::{ListArgs, ScreenQuery};
use hyscribe_db::DbError;
use hyscribe_ext::sql::clauses::Clauses;
use hyscribe_ext::{Changed, Request};
use hyscribe_model::{Clause, OrderBy, Post, PostQuery, TermFilter, TermQuery};
use hyscribe_phpser::{Value, absint, lookup, php_trim};
use hyscribe_write::Read;

use crate::Site;

/// The vars `WP_Query` reads that the main query does not serve.
const UNSERVED: [&str; 57] = [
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
    let get = |of: &str| {
        if of == name {
            Some(value)
        } else {
            vars.get(of)
        }
    };
    match name {
        "posts_per_page" => per_page(value, stored).map(drop),
        "orderby" => ordered(value, super::query::meta(get).flatten().as_ref()),
        "order" => match value {
            Value::String(_) => Ok(()),
            _ => Err("order is ASC or DESC".into()),
        },
        "meta_query"
        | "meta_key"
        | "meta_value"
        | "meta_compare"
        | "meta_type"
        | "meta_compare_key"
        | "meta_type_key" => {
            // A value waits for its key, which PHP reads all at once.
            let meta = super::query::meta(get).ok_or_else(|| {
                format!("{name} is not served on the main query, or is set before its meta_key")
            })?;
            match (meta, vars.get("orderby")) {
                (Some(meta), Some(by)) => ordered(by, Some(&meta)),
                _ => Ok(()),
            }
        }
        "tax_query" => match tax_query(value) {
            Ok(_) => Ok(()),
            // Whether a taxonomy is registered changes no clause's shape.
            Err(_) => super::query::terms::tax_query(Some(value), &|_| None)
                .map(drop)
                .ok_or_else(|| {
                    "a tax_query is clauses of a taxonomy and its terms, under AND or OR, at most 4 deep"
                        .into()
                }),
        },
        "post__in" => ids(value).map(drop),
        name if UNSERVED.contains(&name) => Err(format!("{name} is not served on the main query")),
        _ => Ok(()),
    }
}

/// Why `$query->set( 's', $value )` on a list screen is not served: only ''
/// is, which takes the search out for the extension to answer.
pub(super) fn unsearched(value: &Value) -> Result<(), String> {
    match value {
        Value::String(text) if text.is_empty() => Ok(()),
        _ => Err("s is set to '' only, on a list screen of the extension's own type".into()),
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
/// (`none`, `false` or an empty list) and a key of a meta query that does not
/// sort every post.
fn ordered(value: &Value, meta: Option<&super::query::Meta>) -> Result<(), String> {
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
    let order = super::query::order(Some(value), None, &PostQuery::default(), meta);
    order
        .map(drop)
        .ok_or_else(|| "the orderby is not served with the meta_query".into())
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
    pub(crate) posts_page: bool,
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
        let home = self.posts_page || !archive && !self.search && !self.feed;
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

/// Without a callback, keep the ordinary post lookups.
pub(crate) fn hooks(site: &Site) -> Option<&Request> {
    let request = site.running.as_ref()?.request.as_ref();
    request.has_main_query_hooks().then_some(request)
}

fn vars(site: &Site, asked: &HashMap<String, String>) -> BTreeMap<String, Value> {
    let added = crate::front::query_vars(site);
    let mut vars: BTreeMap<String, Value> = asked
        .iter()
        .filter(|(name, _)| crate::rewrite::is_query_var(name) || added.contains(name.as_str()))
        // `WP::parse_request()` drops a `post_type` that is not publicly
        // queryable, as `page` is not.
        .filter(|(name, value)| {
            name.as_str() != "post_type"
                || crate::queryable_post_type(asked).is_some()
                || site.rewriter.viewable(value).is_some()
        })
        .map(|(name, value)| (name.clone(), Value::String(value.as_bytes().to_vec())))
        .collect();
    if let Some((kind, slug)) = crate::post_types::named_type(site, asked) {
        vars.insert(
            "post_type".into(),
            Value::String(kind.name.as_bytes().to_vec()),
        );
        vars.insert("name".into(), Value::String(slug.as_bytes().to_vec()));
    }
    for taxonomy in &site.rewriter.taxonomies {
        let key = taxonomy.query_var.as_ref();
        if let Some(Value::String(slug)) = key.and_then(|k| vars.get_mut(k)) {
            for byte in slug {
                if *byte == b' ' {
                    *byte = b'+';
                }
            }
        }
    }
    for key in ["name", "pagename"] {
        if let Some(Value::String(name)) = vars.get_mut(key) {
            *name = php_trim(name).to_vec();
        }
    }
    for (old, name) in [("subpost", "attachment"), ("subpost_id", "attachment_id")] {
        if let Some(value) = asked.get(old).filter(|v| !v.is_empty()) {
            vars.insert(name.into(), Value::String(value.as_bytes().to_vec()));
        }
    }
    vars
}

/// `parse_query()` already called `set_404()`. Only the feed flag survives.
/// A lookup that merely finds nothing becomes a 404 later, in `handle_404()`.
fn error(site: &Site, request: &Request, asked: &HashMap<String, String>, feed: bool) -> Changed {
    let mut vars = vars(site, asked);
    vars.insert("error".into(), Value::String(b"404".to_vec()));
    let mut flags = BTreeSet::from(["is_main_query".into(), "is_404".into()]);
    if feed {
        flags.insert("is_feed".into());
    }
    request.main_query(vars, flags)
}

pub(crate) fn missing(site: &Site, asked: &HashMap<String, String>) {
    if let Some(request) = hooks(site) {
        let feed = asked.get("feed").is_some_and(|v| !v.is_empty());
        error(site, request, asked, feed);
    }
}

/// The hooks over the request's `vars`. Where they set one of `orderby` and
/// `order`, the other stays as asked.
fn main_query(
    request: &Request,
    asked: &HashMap<String, String>,
    vars: BTreeMap<String, Value>,
    flags: BTreeSet<String>,
) -> Changed {
    let list = asked.get(crate::ORDERBY_LIST);
    let by = list.map(|list| hyscribe_phpser::parse_str(list.as_bytes()));
    let by = by.or_else(|| vars.get("orderby").cloned());
    let order = vars.get("order").cloned();
    let mut changed = request.main_query(vars, flags);
    keep_asked(&mut changed.vars, by, order);
    changed
}

fn keep_asked(set: &mut BTreeMap<String, Value>, by: Option<Value>, order: Option<Value>) {
    let (name, asked) = match (set.contains_key("orderby"), set.contains_key("order")) {
        (true, false) => ("order", order),
        (false, true) => ("orderby", by),
        _ => return,
    };
    set.extend(asked.map(|asked| (name.to_owned(), asked)));
}

/// `p`, `page_id` and `attachment_id` each take precedence over `post__in`.
/// The caller still checks the type, status and permissions of the row.
pub(crate) async fn by_id(
    site: &Site,
    asked: &HashMap<String, String>,
    key: &str,
    id: u64,
) -> Result<Option<Post>, DbError> {
    let Some(request) = hooks(site) else {
        return site.db.post(id).await;
    };
    let query = PostQuery {
        include: Some(vec![id]),
        statuses_out: Some(Vec::new()),
        limit: 1,
        ..PostQuery::default()
    };
    one(site, request, asked, key, query).await
}

/// A singular query keeps its own post selector. PHP builds neither a
/// taxonomy condition nor a page limit for it. We only consume its first row.
pub(crate) async fn one(
    site: &Site,
    request: &Request,
    asked: &HashMap<String, String>,
    key: &str,
    mut query: PostQuery,
) -> Result<Option<Post>, DbError> {
    let feed = asked.get("feed").is_some_and(|v| !v.is_empty());
    let changed = if crate::asks_404(asked) {
        let changed = error(site, request, asked, feed);
        apply_tax(site, &changed, &mut query).await?;
        changed
    } else {
        let vars = vars(site, asked);
        let named = |key| matches!(vars.get(key), Some(Value::String(name)) if !name.is_empty());
        let id = |key| vars.get(key).is_some_and(|value| absint(value) != 0);
        let attachment = named("attachment") || id("attachment_id");
        let page = !attachment && !named("name") && !id("p");
        // Only a page looked up by path has a queried object before the query.
        let front = page
            && key == "pagename"
            && site
                .front_page()
                .is_some_and(|id| query.include.as_ref().is_some_and(|ids| ids.contains(&id)));
        let held = [
            ("is_main_query", true),
            ("is_singular", true),
            ("is_single", !page),
            ("is_page", page),
            ("is_attachment", attachment),
            ("is_front_page", front),
            ("is_feed", feed),
            ("is_comment_feed", comment_feed(asked, feed, true)),
            ("is_paged", crate::Paging::of(asked).is_paged()),
        ];
        let flags = held
            .into_iter()
            .filter(|(_, on)| *on)
            .map(|(name, _)| name.to_owned())
            .collect();
        main_query(request, asked, vars, flags)
    };
    let by_id = matches!(key, "p" | "page_id" | "attachment_id");
    apply(&changed, &mut query, (by_id, feed));
    let posts = site.db.main_posts(&query, changed.clauses.as_ref()).await?;
    Ok(posts.into_iter().next())
}

/// Runs the main query's hooks over `query`, the request's `asked` vars:
/// the clauses they added. A refusal leaves the query finding nothing, as
/// PHP's finds nothing when its SQL fails.
pub(crate) async fn change(
    site: &Site,
    asked: &HashMap<String, String>,
    flags: &Flags,
    query: &mut PostQuery,
) -> Result<Option<Clauses>, DbError> {
    let Some(request) = hooks(site) else {
        return Ok(None);
    };
    let changed = if crate::asks_404(asked) || crate::date_query(asked).invalid {
        error(site, request, asked, flags.feed)
    } else {
        let mut names = flags.names();
        if comment_feed(asked, flags.feed, false) {
            names.insert("is_comment_feed".into());
        }
        main_query(request, asked, vars(site, asked), names)
    };
    let paged = absint(&Value::String(
        asked.get("paged").cloned().unwrap_or_default().into_bytes(),
    ));
    changed_query(site, changed, (paged, flags.feed), query).await
}

/// Whether `parse_query()` calls the query one of a comment feed.
fn comment_feed(asked: &HashMap<String, String>, feed: bool, singular: bool) -> bool {
    let set = |name: &str| {
        let value = asked.get(name).cloned().unwrap_or_default();
        !Value::String(value.into_bytes()).is_empty()
    };
    let named = asked.get("feed").is_some_and(|f| f.contains("comments-"));
    feed && (named || set("withcomments") || singular && !set("withoutcomments"))
}

/// The query of the list screen for `args` as the hooks change it, with
/// their clauses: only of a type an extension registered.
pub(crate) async fn screen(
    site: &Site,
    args: &ListArgs,
    page: ScreenQuery,
) -> Result<(PostQuery, Option<Clauses>), DbError> {
    let own = args.post_type.own();
    let (Some(request), Some(kind)) = (hooks(site), own) else {
        return Ok((page.query, None));
    };
    let archive = site
        .rewriter
        .post_types
        .iter()
        .any(|found| found.name == kind.name && found.archive.is_some());
    let (listed, flags) = screen_vars(&kind.name, archive, args, &page);
    let mut vars = vars(site, &args.asked);
    vars.extend(listed);
    let changed = main_query(request, &args.asked, vars, flags);
    let mut query = page.query;
    let clauses = changed_query(site, changed, (page.page, false), &mut query).await;
    clauses.map(|clauses| (query, clauses))
}

/// The query vars `wp_edit_posts_query()` gives the list of type `kind`, which
/// has an `archive` or not, and the conditional tags its query answers.
fn screen_vars(
    kind: &str,
    archive: bool,
    args: &ListArgs,
    page: &ScreenQuery,
) -> (Vec<(String, Value)>, BTreeSet<String>) {
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let (orderby, order) = &page.order;
    // A tree lists every post.
    let per_page = match page.query.limit {
        u32::MAX => -1,
        _ => i64::try_from(page.per_page).unwrap_or(i64::MAX),
    };
    let vars = [
        ("post_type", text(kind)),
        ("post_status", text(&args.status)),
        ("orderby", text(orderby)),
        ("order", text(order)),
        ("posts_per_page", Value::Int(per_page)),
    ];
    let taxonomy = !page.query.terms.is_empty();
    let flags = [
        ("is_main_query", true),
        ("is_search", !page.query.search.is_empty()),
        ("is_paged", page.page > 1),
        ("is_post_type_archive", archive),
        ("is_tax", taxonomy),
        ("is_archive", archive || taxonomy),
    ];
    let flags = flags.into_iter().filter(|(_, on)| *on);
    (
        vars.map(|(name, value)| (name.to_owned(), value)).to_vec(),
        flags.map(|(name, _)| name.to_owned()).collect(),
    )
}

/// What the hooks `changed` applied to `query`, on page `paged` of a list or
/// of a feed: their clauses.
async fn changed_query(
    site: &Site,
    changed: Changed,
    (paged, feed): (u64, bool),
    query: &mut PostQuery,
) -> Result<Option<Clauses>, DbError> {
    let get = |name: &str| changed.vars.get(name);
    // A feed lists `posts_per_rss` posts whatever the page size.
    let stored = site.raw_option("posts_per_page");
    if let Some(Ok(per_page)) = get("posts_per_page").map(|value| per_page(value, stored))
        && !feed
    {
        query.limit = per_page;
        query.offset = u32::try_from(crate::offset(paged, per_page.into())).unwrap_or(u32::MAX);
    }
    apply_tax(site, &changed, query).await?;
    apply(&changed, query, (false, feed));
    Ok(changed.clauses)
}

async fn apply_tax(site: &Site, changed: &Changed, query: &mut PostQuery) -> Result<(), DbError> {
    let Some(value) = changed.vars.get("tax_query") else {
        return Ok(());
    };
    match tax_query(value) {
        Ok(clauses) => {
            for clause in clauses {
                terms(site, clause, query).await?;
            }
            Ok(())
        }
        Err(_) => grouped(site, value, query).await,
    }
}

/// A `tax_query` past the plain clauses of [`tax_query`], read as the
/// `query` call reads it. The clauses of the archive asked for stand beside
/// its own under its `relation`, as `parse_tax_query()` adds them.
async fn grouped(site: &Site, value: &Value, query: &mut PostQuery) -> Result<(), DbError> {
    let registered = |name: &str| hierarchical(site, name);
    let asked = super::query::terms::tax_query(Some(value), &registered);
    let Some(mut group) = asked.flatten() else {
        return Ok(());
    };
    if group.any {
        let archive = std::mem::take(&mut query.terms).into_iter();
        let archive = archive.map(super::query::terms::Asked::listed);
        group.clauses.extend(archive.map(Clause::One));
    }
    looked_up(site, &group, query).await
}

/// Whether the taxonomy `name` is hierarchical, none for one not registered.
pub(super) fn hierarchical(site: &Site, name: &str) -> Option<bool> {
    match name {
        "category" => Some(true),
        "post_tag" | "post_format" => Some(false),
        name => site.rewriter.taxonomy(name).map(|known| known.hierarchical),
    }
}

/// Puts what `listed` changed on `query`, as [`super::query::change_listed`]
/// reads it; false for what is not served.
pub(crate) async fn change_listed(
    site: &Site,
    listed: &super::Listed<'_>,
    query: &mut PostQuery,
) -> Result<bool, DbError> {
    let registered = |name: &str| hierarchical(site, name);
    let Some(tax) = super::query::change_listed(query, listed, &registered) else {
        return Ok(false);
    };
    match tax {
        Some(group) => looked_up(site, &group, query).await.map(|()| true),
        None => Ok(true),
    }
}

/// Reads the terms of `group`'s clauses onto `query`.
async fn looked_up(
    site: &Site,
    group: &hyscribe_model::Group<super::query::terms::Asked>,
    query: &mut PostQuery,
) -> Result<(), DbError> {
    let mut left = super::query::MAX_TERMS;
    let mut read = Read::Shadow(&site.db);
    match super::query::terms::looked_up(&mut read, group, &mut left).await? {
        Some(tests) => query.tax = tests,
        // More terms than a query takes: it finds nothing.
        None => query.include = Some(Vec::new()),
    }
    Ok(())
}

/// The changes shared by lists and singular queries. A path already
/// resolved to an ID must meet both that restriction and `post__in`.
fn apply(changed: &Changed, query: &mut PostQuery, (by_id, feed): (bool, bool)) {
    let get = |name: &str| changed.vars.get(name);
    if get("s").is_some() {
        query.search.clear();
        query.sentence.clear();
        query.order.retain(|(by, _)| *by != OrderBy::Relevance);
    }
    let meta = super::query::meta(get).flatten();
    if let Some(meta) = &meta {
        query.meta = Some(meta.query.clone());
    }
    if !by_id
        && let Some(Ok(ids)) = get("post__in").map(ids)
        && !ids.is_empty()
    {
        match &mut query.include {
            Some(only) => only.retain(|id| ids.contains(id)),
            None => query.include = Some(ids),
        }
    }
    if get("orderby").is_some() || get("order").is_some() {
        let by = get("orderby").cloned().unwrap_or(Value::Null);
        // An order the `query` call does not serve was refused when set.
        let order = super::query::order(Some(&by), get("order"), query, meta.as_ref());
        query.order = crate::distinct(order.unwrap_or_default());
        // Relevance stays first in a search no order is named for.
        if !query.exact && (!feed || !by.is_empty()) {
            super::query::relevance(query, Some(&by));
        }
    }
    if changed.refused {
        query.include = Some(Vec::new());
    }
}

/// A `tax_query` clause on `query`: its terms in the clause's own taxonomy,
/// with a category's children by ID or slug.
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
            // PHP takes one of any taxonomy, which no grant would cover.
            let taxonomy_ids = numbers();
            let found = match taxonomy_ids.is_empty() {
                true => Vec::new(),
                false => {
                    let own = TermQuery {
                        taxonomy: clause.taxonomy,
                        taxonomy_ids,
                        ..TermQuery::default()
                    };
                    site.db.term_ids(&own).await?
                }
            };
            let own = found.into_iter().map(|(_, id)| id).collect();
            query.term_taxonomy_ids.push((own, clause.exclude));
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
