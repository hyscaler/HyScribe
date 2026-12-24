// SPDX-License-Identifier: AGPL-3.0-or-later

//! The front end of the post types and taxonomies extensions register:
//! their posts, their post type archives and their terms' archives, as
//! `WP::parse_request()` and `WP_Query` find them.

use std::collections::HashMap;
use std::sync::Arc;

use hyscribe_model::{PostQuery, TermFilter};
use hyscribe_phpser::{decode, wp_basename};
use hyscribe_render::formatting::{sanitize_title, sanitize_title_for_query};
use hyscribe_render::rewrite_rules::{page_by_path_of, page_path};
use hyscribe_render::site::{Archive, PostTypeObject};
use hyscribe_render::types::{PostType, Taxonomy};

use crate::query::{Resolved, absint, with_children};
use crate::{
    DbError, Outcome, Page, Paging, Site, feed, id_var, list, missing_single, not_found,
    post_query, shown, single_page, singular_args_but, tack, viewer,
};

/// What a request asks of the extensions' types.
enum Asked<'a> {
    /// A post of the type, by `name` or by `p`.
    Post(&'a PostType, Lookup),
    /// The type's archive (`has_archive`).
    Archive(&'a PostType),
    /// The archive of a term of the taxonomy, by slug, and whether by the
    /// taxonomy's query var rather than `taxonomy` and `term`.
    Term(&'a Taxonomy, Vec<u8>, bool),
}

/// How a post is asked for.
enum Lookup {
    /// By `name`, as `post_name` is sanitized.
    Name(String),
    /// By the path of a hierarchical type's query var, which `WP` hands
    /// to `pagename`.
    Path(String),
    Id(u64),
}

impl Lookup {
    /// The `name` `redirect_guess_404_permalink()` reads after a miss: the
    /// sanitized name, or the last name of a path.
    fn guessed(&self) -> Vec<u8> {
        match self {
            Lookup::Name(name) => sanitize_title_for_query(name.as_bytes()),
            Lookup::Path(path) => sanitize_title_for_query(&wp_basename(path.as_bytes())),
            Lookup::Id(_) => Vec::new(),
        }
    }
}

/// The post type and name that `WP::parse_request()` takes from a type's query var.
pub(crate) fn named_type<'a, 'q>(
    site: &'a Site,
    query: &'q HashMap<String, String>,
) -> Option<(&'a PostType, &'q str)> {
    let mut types = site
        .rewriter
        .post_types
        .iter()
        .filter(|kind| kind.viewable());
    types.find_map(|kind| {
        let slug = query.get(kind.query_var.as_ref()?)?;
        (!hyscribe_phpser::is_empty_string(slug.as_bytes())).then_some((kind, slug.as_str()))
    })
}

/// The request's ask: a viewable type's query var, its `post_type` with
/// `p`, `name` or alone, a taxonomy's query var, or `taxonomy` and `term`.
fn asked<'a>(site: &'a Site, query: &HashMap<String, String>) -> Option<Asked<'a>> {
    let rewriter = &site.rewriter;
    let value = |name: &str| query.get(name).filter(|value| !value.is_empty());
    if let Some((kind, slug)) = named_type(site, query) {
        let lookup = if kind.hierarchical {
            Lookup::Path(slug.to_owned())
        } else {
            Lookup::Name(slug.to_owned())
        };
        return Some(Asked::Post(kind, lookup));
    }
    if let Some(kind) = value("post_type").and_then(|name| rewriter.viewable(name)) {
        if let Some(id) = value("p") {
            return Some(Asked::Post(kind, Lookup::Id(absint(id))));
        }
        if let Some(name) = value("name") {
            return Some(Asked::Post(kind, Lookup::Name(name.clone())));
        }
        return Some(Asked::Archive(kind));
    }
    for taxonomy in &rewriter.taxonomies {
        if let Some(slug) = taxonomy.query_var.as_deref().and_then(value) {
            return Some(Asked::Term(taxonomy, slug.as_bytes().to_vec(), true));
        }
    }
    let taxonomy = value("taxonomy").and_then(|name| rewriter.taxonomy(name));
    let taxonomy = taxonomy.filter(|taxonomy| taxonomy.queryable)?;
    Some(Asked::Term(
        taxonomy,
        value("term")?.as_bytes().to_vec(),
        false,
    ))
}

/// What the request gets, when it asks for an extension's type: `format`
/// its feed, `redirect` the feed's own redirect.
pub(crate) async fn outcome(
    site: &Arc<Site>,
    (query, raw_query): (&HashMap<String, String>, Option<&str>),
    viewer: Option<&Arc<viewer::Viewer>>,
    (format, mut redirect): (Option<feed::Format>, Option<String>),
    current: &str,
) -> Result<Option<Outcome>, DbError> {
    let Some(asked) = asked(site, query) else {
        return Ok(None);
    };
    let feed = format.is_some();
    let served = match asked {
        Asked::Post(kind, lookup) => {
            // Asked by ID, `feed=rss` goes to `feed=rss2` first among the
            // other arguments, without the type.
            if let (Lookup::Id(_), Some(_)) = (&lookup, &redirect) {
                redirect = Some(rss2_by_id(current, raw_query));
            }
            let asked = (query, raw_query);
            single(site, (kind, lookup), asked, (viewer, current), feed).await?
        }
        Asked::Archive(kind) => {
            // Without `has_archive` the type's posts are listed, as the
            // blog is, not as an archive.
            let archive = kind.archive.as_ref().map(|slug| {
                let object = PostTypeObject {
                    label: kind.label.clone(),
                    has_archive: slug.clone().into_bytes(),
                    hierarchical: kind.hierarchical,
                    public: kind.public,
                };
                Archive::PostType(kind.name.clone(), object)
            });
            let listing = (vec![kind.name.clone()], Vec::new(), archive);
            archive_of(site, query, viewer, listing, feed).await?
        }
        Asked::Term(taxonomy, slug, by_var) => {
            let term = (taxonomy, &slug[..], by_var);
            term_archive(site, term, query, viewer, feed).await?
        }
    };
    Ok(Some(match (served, format) {
        (Served::Feed(page, comments, missing), Some(format)) => {
            let page = std::future::ready(Ok(*page));
            feed::outcome(site, page, comments, format, redirect, missing).await?
        }
        (Served::Feed(page, ..), None) => Outcome::Page(page),
        (Served::Done(outcome), _) => *outcome,
    }))
}

/// What a request for a type's page has made: an answer, or a page that
/// is its feed when one was asked for, with the comments it lists and
/// whether it is a 404's.
enum Served {
    Done(Box<Outcome>),
    Feed(Box<Page>, Option<feed::CommentsOf>, bool),
}

/// The request's address with `feed=rss2` ahead of its other arguments but
/// `feed=rss` and `post_type`.
fn rss2_by_id(current: &str, raw_query: Option<&str>) -> String {
    let base = current.split('?').next().unwrap_or(current);
    let kept = raw_query
        .unwrap_or_default()
        .split('&')
        .filter(|pair| *pair != "feed=rss" && !pair.starts_with("post_type="));
    let args: Vec<&str> = ["feed=rss2"].into_iter().chain(kept).collect();
    format!("{base}?{}", args.join("&"))
}

/// A post of an extension's type, or its comments' feed for `format`.
async fn single(
    site: &Arc<Site>,
    (kind, lookup): (&PostType, Lookup),
    (query, raw_query): (&HashMap<String, String>, Option<&str>),
    (viewer, current): (Option<&Arc<viewer::Viewer>>, &str),
    feed: bool,
) -> Result<Served, DbError> {
    let guessed = lookup.guessed();
    let by_id = match &lookup {
        Lookup::Id(id) => Some(*id),
        _ => None,
    };
    let key = if matches!(lookup, Lookup::Id(_)) {
        "p"
    } else {
        "name"
    };
    let (names, include) = match lookup {
        Lookup::Path(path) => (Vec::new(), Some(vec![by_path(site, kind, &path).await?])),
        Lookup::Name(name) => {
            let name = sanitize_title_for_query(name.as_bytes());
            (vec![String::from_utf8_lossy(&name).into_owned()], None)
        }
        Lookup::Id(id) => (Vec::new(), Some(vec![id])),
    };
    let asked = PostQuery {
        post_types: vec![kind.name.clone()],
        names,
        include,
        limit: 1,
        // A logged in user's query finds the post in any status, and
        // `shown` leaves out one they may not see, as for core's types.
        statuses_out: viewer.map(|_| Vec::new()),
        ..PostQuery::default()
    };
    let asked = viewer::listing(asked, viewer);
    let found = match crate::extensions::main_query::hooks(site) {
        Some(request) => {
            crate::extensions::main_query::one(site, request, query, key, asked).await?
        }
        None => site.db.posts(&asked).await?.into_iter().next(),
    };
    let found = match found {
        Some(post) => shown(site, viewer, post, raw_query).await,
        None => None,
    };
    let Some((post, preview)) = found else {
        if feed {
            let comments = Some(feed::CommentsOf::Post(0, true));
            return Ok(Served::Feed(
                Box::new(missing_single(site)),
                comments,
                false,
            ));
        }
        // A miss asked by ID goes to the post's own link, whatever its type,
        // as `redirect_canonical()` sends a 404's `p`.
        if let Some(id) = by_id {
            let missing = not_found(site, false);
            let outcome = crate::redirect_to(site, id, raw_query, viewer, current, missing).await;
            return Ok(Served::Done(Box::new(outcome?)));
        }
        return Ok(Served::Done(Box::new(
            match guess(site, kind, &guessed, raw_query).await {
                Some(location) => Outcome::Redirect(location),
                None => Outcome::Page(Box::new(not_found(site, false))),
            },
        )));
    };
    let id = post.id;
    let mut page = single_page(site, post, Paging::of(query));
    page.request.preview = preview;
    Ok(Served::Feed(
        Box::new(page),
        Some(feed::CommentsOf::Post(id, true)),
        false,
    ))
}

/// `redirect_guess_404_permalink()` of a miss: the first published post of
/// the type whose name starts with `name`, and where it is, the request's
/// arguments kept as `redirect_canonical()` keeps them. A read that fails
/// finds none, as `$wpdb` answers a failed query with nothing.
async fn guess(
    site: &Arc<Site>,
    kind: &PostType,
    name: &[u8],
    raw_query: Option<&str>,
) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    let name = String::from_utf8_lossy(name);
    let found = site
        .db
        .guess_post(&name, &[&kind.name], (None, None, None))
        .await;
    let post = found.ok().flatten()?;
    let link = site.permalink(&post).await;
    // `page` and `feed` go first, as `redirect_canonical()` drops them.
    let mut drop = vec!["page", "feed"];
    drop.extend(singular_args_but(id_var(&post)));
    Some(tack(&link, raw_query, &drop))
}

/// `get_page_by_path( $path, OBJECT, $kind )`: the id of the post of a
/// hierarchical type at `path`, its parents' names before its own, or 0.
async fn by_path(site: &Arc<Site>, kind: &PostType, path: &str) -> Result<u64, DbError> {
    let parts = page_path(path);
    let candidates = site.db.named_of(&parts, &kind.name).await?;
    let found = page_by_path_of(&parts, &candidates, &kind.name);
    Ok(found.map_or(0, |post| post.id))
}

/// The clauses of a term query as `WP_Query::parse_tax_query()` makes them
/// from `var`: a query var holding `+` is one clause for each of its terms
/// (all wanted), else one clause for the comma separated terms, sorted
/// (any wanted); `term` of `taxonomy` and `term` is one term, as it is.
fn term_clauses(var: &[u8], by_var: bool) -> Vec<Vec<Vec<u8>>> {
    if !by_var {
        return vec![vec![var.to_vec()]];
    }
    let var: Vec<u8> = var
        .iter()
        .map(|b| if *b == b' ' { b'+' } else { *b })
        .collect();
    // `preg_split( '/[x]+/' )`: runs of the separator split, the ends too.
    let parts = |separator: u8| -> Vec<Vec<u8>> {
        let (mut parts, mut part, mut run) = (Vec::new(), Vec::new(), false);
        for byte in &var {
            if *byte != separator {
                run = false;
                part.push(*byte);
            } else if !run {
                run = true;
                parts.push(std::mem::take(&mut part));
            }
        }
        parts.push(part);
        parts
    };
    if var.contains(&b'+') {
        parts(b'+').into_iter().map(|term| vec![term]).collect()
    } else {
        let mut terms = parts(b',');
        terms.sort();
        vec![terms]
    }
}

/// Whether `get_posts()` searches the type `name`: an extension's type
/// unless it is excluded from search, else only `post` and `page`.
fn searched(types: &[PostType], name: &str) -> bool {
    let kind = types.iter().find(|kind| kind.name == name);
    kind.map_or(name == "post" || name == "page", |kind| {
        !kind.exclude_from_search
    })
}

/// The archive of the terms an extension's taxonomy is asked for, their
/// descendants' posts too where the taxonomy is hierarchical.
async fn term_archive(
    site: &Arc<Site>,
    (taxonomy, slug, by_var): (&Taxonomy, &[u8], bool),
    query: &HashMap<String, String>,
    viewer: Option<&Arc<viewer::Viewer>>,
    feed: bool,
) -> Result<Served, DbError> {
    // `parse_tax_query()` takes the path a query var holds by its last slug
    // where the rewrite is hierarchical, whatever the taxonomy is.
    let slug = if by_var && taxonomy.rewrite_hierarchical {
        wp_basename(slug)
    } else {
        slug.to_vec()
    };
    let clauses: Vec<Vec<Vec<u8>>> = term_clauses(&slug, by_var)
        .iter()
        .map(|clause| clause.iter().map(|raw| sanitize_title(raw)).collect())
        .collect();
    let lookup: Vec<(String, Vec<u8>)> = clauses
        .iter()
        .flatten()
        .filter(|slug| !slug.is_empty())
        .map(|slug| (taxonomy.name.clone(), slug.clone()))
        .collect();
    let found = site.db.find_terms(&lookup, &[]).await?;
    let term_of = |slug: &Vec<u8>| {
        found
            .iter()
            .find(|(_, term)| term.slug == *slug)
            .map(|(_, t)| t)
    };
    // `get_queried_object()`: the first term of the first clause.
    let object = clauses.iter().flatten().next().and_then(term_of).cloned();
    let tree = if taxonomy.hierarchical {
        let name = format!("{}_children", taxonomy.name);
        // A read that fails leaves the terms without their tree, as an option that is not there does.
        let children = site.option_by_name(&name).await.ok().flatten();
        children.and_then(|tree| decode(&tree).ok())
    } else {
        None
    };
    let filters: Vec<TermFilter> = clauses
        .iter()
        .map(|clause| {
            let ids: Vec<u64> = clause
                .iter()
                .filter_map(|slug| term_of(slug).map(|term| term.id))
                .collect();
            let ids = match &tree {
                Some(tree) => with_children(tree, ids),
                None => ids,
            };
            TermFilter {
                taxonomy: taxonomy.name.clone(),
                terms: ids,
                exclude: false,
            }
        })
        .collect();
    // `get_posts()` lists the types searched that have the taxonomy.
    let types = taxonomy
        .object_types
        .iter()
        .filter(|name| searched(&site.rewriter.post_types, name));
    let archive = Archive::Custom(
        taxonomy.name.clone(),
        taxonomy.singular.clone(),
        object.clone(),
    );
    let listing = (types.cloned().collect(), filters, Some(archive));
    let served = archive_of(site, query, viewer, listing, feed).await?;
    // With no queried object, a page with no posts is a 404.
    match served {
        Served::Feed(page, ..) if object.is_none() && page.request.posts.is_empty() => Ok(
            Served::Done(Box::new(Outcome::Page(Box::new(not_found(site, feed))))),
        ),
        served => Ok(served),
    }
}

/// A list of `post_types`' posts with the term `filters`, as `archive`,
/// or its feed for `format`.
async fn archive_of(
    site: &Arc<Site>,
    query: &HashMap<String, String>,
    viewer: Option<&Arc<viewer::Viewer>>,
    (post_types, filters, archive): (Vec<String>, Vec<TermFilter>, Option<Archive>),
    feed: bool,
) -> Result<Served, DbError> {
    let listed = PostQuery {
        post_types,
        ..post_query(site, query, feed, filters, true)
    };
    let resolved = Resolved {
        archive,
        ..Resolved::default()
    };
    let main = (viewer::listing(listed, viewer), resolved);
    let (page, _) = list(site, query, feed, main, None).await?;
    let missing = past_the_end(page.request.not_found, Paging::of(query).is_paged());
    Ok(Served::Feed(Box::new(page), None, missing))
}

/// Whether a feed's page is missing: a page past the first with no posts.
/// An empty first page is an empty feed.
fn past_the_end(not_found: bool, paged: bool) -> bool {
    not_found && paged
}

#[cfg(test)]
mod tests;
