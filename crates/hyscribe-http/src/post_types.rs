// SPDX-License-Identifier: AGPL-3.0-or-later

//! The front end of the post types and taxonomies extensions register:
//! their posts, their post type archives and their terms' archives, as
//! `WP::parse_request()` and `WP_Query` find them.

use std::collections::HashMap;
use std::sync::Arc;

use hyscribe_model::{PostQuery, TermFilter};
use hyscribe_phpser::{Value, decode, wp_basename};
use hyscribe_render::formatting::{sanitize_title, sanitize_title_for_query};
use hyscribe_render::rewrite_rules::{page_by_path_of, page_path};
use hyscribe_render::site::Archive;
use hyscribe_render::types::{PostType, Taxonomy};

use crate::query::{Resolved, absint, with_children};
use crate::{
    DbError, Outcome, Paging, Site, feed, id_var, list, missing_single, not_found, post_query,
    shown, single_page, singular_args_but, tack, viewer,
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

/// The request's ask: a viewable type's query var, its `post_type` with
/// `p`, `name` or alone, a taxonomy's query var, or `taxonomy` and `term`.
fn asked<'a>(site: &'a Site, query: &HashMap<String, String>) -> Option<Asked<'a>> {
    let rewriter = &site.rewriter;
    let value = |name: &str| query.get(name).filter(|value| !value.is_empty());
    let viewable = rewriter.post_types.iter().filter(|kind| kind.viewable());
    for kind in viewable {
        if let Some(slug) = kind.query_var.as_deref().and_then(value) {
            let slug = slug.clone();
            let lookup = if kind.hierarchical {
                Lookup::Path(slug)
            } else {
                Lookup::Name(slug)
            };
            return Some(Asked::Post(kind, lookup));
        }
    }
    if let Some(kind) = value("post_type").and_then(|name| rewriter.viewable(name)) {
        if let Some(id) = value("p") {
            return Some(Asked::Post(kind, Lookup::Id(absint(id))));
        }
        if let Some(name) = value("name") {
            return Some(Asked::Post(kind, Lookup::Name(name.clone())));
        }
        return kind.archive.is_some().then_some(Asked::Archive(kind));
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
    (format, redirect): (Option<feed::Format>, Option<String>),
    current: &str,
) -> Result<Option<Outcome>, DbError> {
    let Some(asked) = asked(site, query) else {
        return Ok(None);
    };
    let outcome = match asked {
        Asked::Post(kind, lookup) => {
            let asked = (query, raw_query);
            let feeds = (format, redirect);
            single(site, (kind, lookup), asked, (viewer, current), feeds).await?
        }
        Asked::Archive(kind) => {
            let archive = Archive::PostType(kind.name.clone(), kind.label.clone());
            let listing = (vec![kind.name.clone()], Vec::new(), archive);
            archive_of(site, query, viewer, listing, (format, redirect)).await?
        }
        Asked::Term(taxonomy, slug, by_var) => {
            let term = (taxonomy, &slug[..], by_var);
            term_archive(site, term, query, viewer, (format, redirect)).await?
        }
    };
    Ok(Some(outcome))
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
    (format, redirect): (Option<feed::Format>, Option<String>),
) -> Result<Outcome, DbError> {
    let guessed = lookup.guessed();
    // Asked by ID, `feed=rss` goes to `feed=rss2` first among the other
    // arguments, without the type.
    let redirect = match (&lookup, redirect) {
        (Lookup::Id(_), Some(_)) => Some(rss2_by_id(current, raw_query)),
        (_, redirect) => redirect,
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
    let found = site.db.posts(&viewer::listing(asked, viewer)).await?;
    let found = match found.into_iter().next() {
        Some(post) => shown(site, viewer, post, raw_query).await,
        None => None,
    };
    let Some((post, preview)) = found else {
        return Ok(match format {
            Some(format) => {
                let page = std::future::ready(Ok(missing_single(site)));
                let comments = Some(feed::CommentsOf::Post(0, true));
                feed::outcome(site, page, comments, format, redirect, false).await?
            }
            None => match guess(site, kind, &guessed, raw_query).await? {
                // Where the request already is, there is nowhere to go.
                Some(location) if location != current => Outcome::Redirect(location),
                _ => Outcome::Page(Box::new(not_found(site, false))),
            },
        });
    };
    let id = post.id;
    let mut page = single_page(site, post, Paging::of(query));
    page.request.preview = preview;
    Ok(match format {
        Some(format) => {
            let comments = Some(feed::CommentsOf::Post(id, true));
            let page = std::future::ready(Ok(page));
            feed::outcome(site, page, comments, format, redirect, false).await?
        }
        None => Outcome::Page(Box::new(page)),
    })
}

/// `redirect_guess_404_permalink()` of a miss: the first published post of
/// the type whose name starts with `name`, and where it is, the request's
/// arguments kept as `redirect_canonical()` keeps them.
async fn guess(
    site: &Arc<Site>,
    kind: &PostType,
    name: &[u8],
    raw_query: Option<&str>,
) -> Result<Option<String>, DbError> {
    if name.is_empty() {
        return Ok(None);
    }
    let name = String::from_utf8_lossy(name);
    let found = site
        .db
        .guess_post(&name, &[&kind.name], (None, None, None))
        .await?;
    let Some(post) = found else {
        return Ok(None);
    };
    let link = site.permalink(&post).await;
    // `page` and `feed` go first, as `redirect_canonical()` drops them.
    let mut drop = vec!["page", "feed"];
    drop.extend(singular_args_but(id_var(&post)));
    Ok(Some(tack(&link, raw_query, &drop)))
}

/// `get_page_by_path( $path, OBJECT, $kind )`: the id of the post of a
/// hierarchical type at `path`, its parents' names before its own, or 0.
async fn by_path(site: &Arc<Site>, kind: &PostType, path: &str) -> Result<u64, DbError> {
    let parts = page_path(path);
    let candidates = site.db.named_of(&parts, &kind.name).await?;
    let found = page_by_path_of(&parts, &candidates, &kind.name);
    Ok(found.map_or(0, |post| post.id))
}

/// The archive of a term of an extension's taxonomy, its descendants'
/// posts too where the taxonomy is hierarchical.
async fn term_archive(
    site: &Arc<Site>,
    (taxonomy, slug, by_var): (&Taxonomy, &[u8], bool),
    query: &HashMap<String, String>,
    viewer: Option<&Arc<viewer::Viewer>>,
    (format, redirect): (Option<feed::Format>, Option<String>),
) -> Result<Outcome, DbError> {
    // `parse_tax_query()` takes the path a query var holds by its last slug
    // where the rewrite is hierarchical, whatever the taxonomy is.
    let slug = if by_var && taxonomy.rewrite_hierarchical {
        wp_basename(slug)
    } else {
        slug.to_vec()
    };
    let lookup = [(taxonomy.name.clone(), sanitize_title(&slug))];
    let found = site.db.find_terms(&lookup, &[]).await?;
    let Some((_, term)) = found.into_iter().next() else {
        return Ok(Outcome::Page(Box::new(not_found(site, format.is_some()))));
    };
    let mut ids = vec![term.id];
    if taxonomy.hierarchical {
        let children = site.options.get(&format!("{}_children", taxonomy.name));
        let tree = children.and_then(|tree| decode(tree).ok());
        ids = with_children(&tree.unwrap_or(Value::Null), ids);
    }
    let filters = vec![TermFilter {
        taxonomy: taxonomy.name.clone(),
        terms: ids,
        exclude: false,
    }];
    // `get_posts()` lists the types searched that have the taxonomy.
    let searched = |name: &String| {
        let kind = site
            .rewriter
            .post_types
            .iter()
            .find(|kind| kind.name == *name);
        kind.map_or(name == "post" || name == "page", |kind| {
            !kind.exclude_from_search
        })
    };
    let types = taxonomy.object_types.iter().filter(|name| searched(name));
    let archive = Archive::Custom(taxonomy.name.clone(), taxonomy.singular.clone(), term);
    let listing = (types.cloned().collect(), filters, archive);
    archive_of(site, query, viewer, listing, (format, redirect)).await
}

/// A list of `post_types`' posts with the term `filters`, as `archive`,
/// or its feed for `format`.
async fn archive_of(
    site: &Arc<Site>,
    query: &HashMap<String, String>,
    viewer: Option<&Arc<viewer::Viewer>>,
    (post_types, filters, archive): (Vec<String>, Vec<TermFilter>, Archive),
    (format, redirect): (Option<feed::Format>, Option<String>),
) -> Result<Outcome, DbError> {
    let feed = format.is_some();
    let listed = PostQuery {
        post_types,
        ..post_query(site, query, feed, filters, true)
    };
    let resolved = Resolved {
        archive: Some(archive),
        ..Resolved::default()
    };
    let main = (viewer::listing(listed, viewer), resolved);
    let (page, _) = list(site, query, feed, main, None).await?;
    Ok(match format {
        Some(format) => {
            let missing = page.request.not_found && Paging::of(query).is_paged();
            let page = std::future::ready(Ok(page));
            feed::outcome(site, page, None, format, redirect, missing).await?
        }
        None => Outcome::Page(Box::new(page)),
    })
}
