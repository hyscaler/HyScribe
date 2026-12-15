// SPDX-License-Identifier: AGPL-3.0-or-later

//! The front end of the post types and taxonomies extensions register:
//! their posts, their post type archives and their terms' archives, as
//! `WP::parse_request()` and `WP_Query` find them.

use std::collections::HashMap;
use std::sync::Arc;

use hyscribe_model::{PostQuery, TermFilter};
use hyscribe_phpser::{Value, decode, wp_basename};
use hyscribe_render::formatting::sanitize_title;
use hyscribe_render::site::Archive;
use hyscribe_render::types::{PostType, Taxonomy};

use crate::query::{Resolved, absint, with_children};
use crate::{
    DbError, Outcome, Paging, Site, feed, list, missing_single, not_found, post_query, shown,
    single_page, viewer,
};

/// What a request asks of the extensions' types.
enum Asked<'a> {
    /// A post of the type, by `name` or by `p`.
    Post(&'a PostType, Lookup),
    /// The type's archive (`has_archive`).
    Archive(&'a PostType),
    /// The archive of a term of the taxonomy, by slug.
    Term(&'a Taxonomy, Vec<u8>),
}

/// How a post is asked for.
enum Lookup {
    Name(String),
    Id(u64),
}

/// The request's ask: a viewable type's query var, its `post_type` with
/// `p`, `name` or alone, a taxonomy's query var, or `taxonomy` and `term`.
fn asked<'a>(site: &'a Site, query: &HashMap<String, String>) -> Option<Asked<'a>> {
    let rewriter = &site.rewriter;
    let value = |name: &str| query.get(name).filter(|value| !value.is_empty());
    let viewable = rewriter.post_types.iter().filter(|kind| kind.viewable());
    for kind in viewable {
        if let Some(slug) = kind.query_var.as_deref().and_then(value) {
            return Some(Asked::Post(kind, Lookup::Name(slug.clone())));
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
            return Some(Asked::Term(taxonomy, slug.as_bytes().to_vec()));
        }
    }
    let taxonomy = value("taxonomy").and_then(|name| rewriter.taxonomy(name));
    let taxonomy = taxonomy.filter(|taxonomy| taxonomy.queryable)?;
    Some(Asked::Term(taxonomy, value("term")?.as_bytes().to_vec()))
}

/// What the request gets, when it asks for an extension's type: `format`
/// its feed, `redirect` the feed's own redirect.
pub(crate) async fn outcome(
    site: &Arc<Site>,
    (query, raw_query): (&HashMap<String, String>, Option<&str>),
    viewer: Option<&Arc<viewer::Viewer>>,
    (format, redirect): (Option<feed::Format>, Option<String>),
) -> Result<Option<Outcome>, DbError> {
    let Some(asked) = asked(site, query) else {
        return Ok(None);
    };
    let outcome = match asked {
        Asked::Post(kind, lookup) => {
            let asked = (query, raw_query);
            single(site, (kind, lookup), asked, viewer, format).await?
        }
        Asked::Archive(kind) => {
            let archive = Archive::PostType(kind.name.clone(), kind.label.clone());
            let listing = (vec![kind.name.clone()], Vec::new(), archive);
            archive_of(site, query, viewer, listing, (format, redirect)).await?
        }
        Asked::Term(taxonomy, slug) => {
            term_archive(site, (taxonomy, &slug), query, viewer, (format, redirect)).await?
        }
    };
    Ok(Some(outcome))
}

/// A post of an extension's type, or its comments' feed for `format`.
async fn single(
    site: &Arc<Site>,
    (kind, lookup): (&PostType, Lookup),
    (query, raw_query): (&HashMap<String, String>, Option<&str>),
    viewer: Option<&Arc<viewer::Viewer>>,
    format: Option<feed::Format>,
) -> Result<Outcome, DbError> {
    let (names, include) = match lookup {
        Lookup::Name(name) => (vec![name], None),
        Lookup::Id(id) => (Vec::new(), Some(vec![id])),
    };
    let asked = PostQuery {
        post_types: vec![kind.name.clone()],
        names,
        include,
        limit: 1,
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
                feed::outcome(site, page, comments, format, None, false).await?
            }
            None => Outcome::Page(Box::new(not_found(site, false))),
        });
    };
    let id = post.id;
    let mut page = single_page(site, post, Paging::of(query));
    page.request.preview = preview;
    Ok(match format {
        Some(format) => {
            let comments = Some(feed::CommentsOf::Post(id, true));
            let page = std::future::ready(Ok(page));
            feed::outcome(site, page, comments, format, None, false).await?
        }
        None => Outcome::Page(Box::new(page)),
    })
}

/// The archive of a term of an extension's taxonomy, its descendants'
/// posts too where the taxonomy is hierarchical.
async fn term_archive(
    site: &Arc<Site>,
    (taxonomy, slug): (&Taxonomy, &[u8]),
    query: &HashMap<String, String>,
    viewer: Option<&Arc<viewer::Viewer>>,
    (format, redirect): (Option<feed::Format>, Option<String>),
) -> Result<Outcome, DbError> {
    // `parse_tax_query()` takes a hierarchical term's path by its last slug.
    let slug = if taxonomy.hierarchical {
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
