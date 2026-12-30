// SPDX-License-Identifier: AGPL-3.0-or-later

//! `WP_Sitemaps::render_sitemaps()` of WordPress 7.2, which has no
//! stylesheets, with its posts, taxonomies and users providers. The users
//! provider lists author archives, which give away login names
//! (docs/SECURITY_MODEL.md), so its sitemaps are served only where
//! AUTHOR_ARCHIVES allows author archives.

use std::collections::HashMap;
use std::sync::Arc;

use hyscribe_db::DbError;
use hyscribe_kses::esc_url;
use hyscribe_model::hooks::{
    apply_filters, apply_filters_among_untyped_with, do_action_printing, has_action, has_filter,
};
use hyscribe_model::{OrderBy, PostQuery, UserQuery};
use hyscribe_phpser::{Value, is_empty_string, lookup};
use hyscribe_render::date::{self, Zone};
use hyscribe_render::formatting;
use hyscribe_render::sitemap::{self, Entry};

use crate::query::absint;
use crate::{Outcome, Site, not_found};

/// `wp_sitemaps_get_max_urls()`.
const MAX_URLS: u32 = 2000;

/// The post types and taxonomies with sitemaps, in registration order.
const POST_TYPES: [&str; 2] = ["post", "page"];
const TAXONOMIES: [&str; 3] = ["category", "post_tag", "post_format"];

/// `outcome`, or the sitemap or 404 of the sitemap query vars,
/// which `render_sitemaps()` serves after redirect_canonical()'s redirects.
pub(crate) async fn serve(
    site: &Arc<Site>,
    query: &HashMap<String, String>,
    outcome: Outcome,
) -> Result<Outcome, DbError> {
    match outcome {
        Outcome::Page(_) | Outcome::Feed(..) | Outcome::Favicon | Outcome::Trackback(..)
            if !redirects(&outcome) =>
        {
            Ok(route(site, query).await?.unwrap_or(outcome))
        }
        outcome => Ok(outcome),
    }
}

/// Whether `outcome` is a feed that redirects first.
pub(crate) fn redirects(outcome: &Outcome) -> bool {
    matches!(outcome, Outcome::Feed(_, feed) if feed.redirect.is_some())
}

/// Whether the query asks for a sitemap, `0` being none, as PHP takes it:
/// its 404 is `send_404()`'s, with `nocache_headers()`.
pub(crate) fn asked(query: &HashMap<String, String>) -> bool {
    query
        .get("sitemap")
        .is_some_and(|name| !is_empty_string(name.as_bytes()))
}

/// `WP_Sitemaps::sitemaps_enabled()`: on for a site search engines may
/// index, as the `wp_sitemaps_enabled` filter answers.
fn enabled(site: &Site) -> bool {
    let public = !is_empty_string(site.option("blog_public").as_bytes());
    let running = site.running.as_ref();
    if !running.is_some_and(|running| running.request.attached("wp_sitemaps_enabled")) {
        return public;
    }
    tokio::task::block_in_place(|| apply_filters("wp_sitemaps_enabled", public, &[]))
}

/// The sitemap or 404 of the sitemap query var; `None` without it.
async fn route(
    site: &Arc<Site>,
    query: &HashMap<String, String>,
) -> Result<Option<Outcome>, DbError> {
    let var = |name: &str| query.get(name).map_or("", String::as_str);
    if !asked(query) {
        return Ok(None);
    }
    let missing = || Some(Outcome::Page(Box::new(not_found(site, false))));
    // Raw, as `render_sitemaps()` tests it, then sanitized: a name that
    // does not survive is a 404.
    let map = sanitize_text_field(var("sitemap"));
    let map = map.as_str();
    if is_empty_string(map.as_bytes()) || !enabled(site) {
        return Ok(missing());
    }
    if map == "index" {
        return Ok(Some(Outcome::Xml(sitemap::index(&index(site).await?))));
    }
    let paged = absint(var("paged")).max(1);
    let subtype = sanitize_text_field(var("sitemap-subtype"));
    let subtype = subtype.as_str();
    if !providers(site).any(|pair| pair == (map, subtype))
        || paged > max_pages(site, map, subtype).await?
    {
        return Ok(missing());
    }
    let entries = match map {
        "posts" => posts(site, subtype, paged).await?,
        "taxonomies" => terms(site, subtype, paged).await?,
        _ => users(site, paged).await?,
    };
    Ok(Some(Outcome::Xml(sitemap::urlset(&entries))))
}

/// `sanitize_text_field()` of a query var.
fn sanitize_text_field(text: &str) -> String {
    String::from_utf8_lossy(&formatting::sanitize_text_field(text.as_bytes())).into_owned()
}

/// `do_robots()`: the admin's paths under the site URL's, which redirect
/// to hs-admin, and with sitemaps on, `WP_Sitemaps::add_robots()`'s line.
pub(crate) fn robots(site: &Site) -> Vec<u8> {
    let print = || do_action_printing("do_robotstxt", &[], Vec::new());
    let mut output = if has_action("do_robotstxt") {
        tokio::task::block_in_place(print)
    } else {
        print()
    };
    if output.len() > 64 * 1024 {
        output.clear();
    }
    let siteurl = site.option("siteurl");
    let after_scheme = siteurl.split_once("://").map_or("", |(_, rest)| rest);
    let path = after_scheme
        .split_once('/')
        .map_or(String::new(), |(_, path)| format!("/{path}"));
    let text = format!(
        "User-agent: *\nDisallow: {path}/wp-admin/\nAllow: {path}/wp-admin/admin-ajax.php\n"
    );
    let public = !is_empty_string(site.option("blog_public").as_bytes());
    let sitemap = if enabled(site) && public {
        let index = esc_url(sitemap_url(site, "index", "", 1).as_bytes());
        format!("\nSitemap: {}\n", String::from_utf8_lossy(&index))
    } else {
        String::new()
    };
    let body = if has_filter("robots_txt") {
        tokio::task::block_in_place(|| robots_txt(text, &sitemap, public))
    } else {
        (text + &sitemap).into_bytes()
    };
    output.extend(body);
    output
}

/// `WP_Sitemaps::add_robots()` joins at init, after plugins at priority
/// zero and before priority one. An oversized answer leaves core's file.
fn robots_txt(text: String, sitemap: &str, public: bool) -> Vec<u8> {
    let append = |value: Value| {
        if sitemap.is_empty() {
            return value;
        }
        let mut bytes = value.to_php_string();
        bytes.extend_from_slice(sitemap.as_bytes());
        Value::String(bytes)
    };
    let answer = apply_filters_among_untyped_with(
        "robots_txt",
        Value::String(text.as_bytes().to_vec()),
        || vec![Value::Bool(public)],
        vec![(1, Box::new(append))],
    );
    let bytes = answer.to_php_string();
    if bytes.len() <= 64 * 1024 {
        bytes
    } else {
        (text + sitemap).into_bytes()
    }
}

fn providers(site: &Site) -> impl Iterator<Item = (&'static str, &'static str)> {
    POST_TYPES
        .into_iter()
        .map(|t| ("posts", t))
        .chain(TAXONOMIES.into_iter().map(|t| ("taxonomies", t)))
        .chain(site.author_archives.then_some(("users", "")))
}

fn pages(found: u64, home: bool) -> u64 {
    found.div_ceil(u64::from(MAX_URLS)).max(u64::from(home))
}

/// The index and the individual files use the same counts. Check the
/// count before asking the database for a visitor's offset.
async fn max_pages(site: &Site, map: &str, subtype: &str) -> Result<u64, DbError> {
    let found = match map {
        "posts" => site.db.count_posts(&of_type(subtype, 1)).await?,
        "taxonomies" => site.db.count_terms_with_posts(subtype).await?,
        _ => {
            site.db
                .count_user_query(&UserQuery {
                    published: Some(post_types(site)),
                    ..UserQuery::default()
                })
                .await?
        }
    };
    Ok(pages(found, lists_home(site, subtype)))
}

/// Each page of each sitemap in registration order.
async fn index(site: &Site) -> Result<Vec<Vec<u8>>, DbError> {
    let mut locs = Vec::new();
    for (map, subtype) in providers(site) {
        let pages = max_pages(site, map, subtype).await?;
        locs.extend((1..=pages).map(|page| sitemap_url(site, map, subtype, page).into_bytes()));
    }
    Ok(locs)
}

/// `get_sitemap_url()`.
fn sitemap_url(site: &Site, map: &str, subtype: &str, page: u64) -> String {
    site.permalinks()
        .sitemap_url(&site.home, map, subtype, page)
        .unwrap_or_else(|| match (map, subtype) {
            ("index", _) => format!("{}/?sitemap=index", site.home),
            // `get_sitemap_url()` adds the subtype only when it has one.
            (_, "") => format!("{}/?sitemap={map}&paged={page}", site.home),
            _ => format!(
                "{}/?sitemap={map}&sitemap-subtype={subtype}&paged={page}",
                site.home
            ),
        })
}

/// Whether the sitemap of `post_type` starts with the home page: the page
/// sitemap does where the home page lists the latest posts.
fn lists_home(site: &Site, post_type: &str) -> bool {
    post_type == "page" && site.option("show_on_front") == "posts"
}

/// Page `paged` of the published posts of `post_type`, by ID.
fn of_type(post_type: &str, paged: u64) -> PostQuery {
    PostQuery {
        post_types: vec![post_type.into()],
        order: vec![(OrderBy::Id, true)],
        limit: MAX_URLS,
        offset: u32::try_from((paged - 1).saturating_mul(u64::from(MAX_URLS))).unwrap_or(u32::MAX),
        ..PostQuery::default()
    }
}

/// `DATE_W3C` in the site's zone of a stored GMT time.
fn w3c(gmt: &str, zone: Zone) -> Option<String> {
    date::strtotime(gmt).map(|unix| date::format_unix("Y-m-d\\TH:i:sP", unix, zone))
}

/// `WP_Sitemaps_Posts::get_url_list()`: the home page first in the page
/// sitemap, dated by the latest change among the latest posts.
async fn posts(site: &Arc<Site>, post_type: &str, paged: u64) -> Result<Vec<Entry>, DbError> {
    let mut entries = Vec::new();
    if paged == 1 && lists_home(site, post_type) {
        // The home list's query: `posts_per_page` posts, sticky ones first.
        let home = crate::post_query(site, &HashMap::new(), false, vec![], false);
        let latest = site.db.posts(&home).await?;
        let modified = latest.iter().map(|post| post.modified_gmt.as_str()).max();
        entries.push(Entry {
            loc: format!("{}/", site.home).into_bytes(),
            lastmod: modified.and_then(|gmt| w3c(gmt, site.zone())),
        });
    }
    let posts = site.db.posts(&of_type(post_type, paged)).await?;
    let dates: Vec<Option<String>> = posts
        .iter()
        .map(|p| w3c(&p.modified_gmt, site.zone()))
        .collect();
    for (link, lastmod) in site.links(posts).await.into_iter().zip(dates) {
        entries.push(Entry {
            lastmod,
            loc: link.into_bytes(),
        });
    }
    Ok(entries)
}

/// `WP_Sitemaps_Taxonomies::get_url_list()`: the terms with posts, linked
/// as get_term_link() links them.
async fn terms(site: &Arc<Site>, taxonomy: &str, paged: u64) -> Result<Vec<Entry>, DbError> {
    let offset = (paged - 1).saturating_mul(u64::from(MAX_URLS));
    let terms = site
        .db
        .terms_with_posts(taxonomy, MAX_URLS.into(), offset)
        .await?;
    Ok(site
        .term_links(taxonomy, terms)
        .await
        .into_iter()
        .map(|link| Entry {
            loc: link.into_bytes(),
            lastmod: None,
        })
        .collect())
}

/// `WP_Sitemaps_Users::get_url_list()`: the users with a published post of
/// a public post type, in `WP_User_Query`'s default order by login, linked
/// as `get_author_posts_url()` links them, with no lastmod, which PHP
/// leaves out.
async fn users(site: &Arc<Site>, paged: u64) -> Result<Vec<Entry>, DbError> {
    let offset = (paged - 1).saturating_mul(u64::from(MAX_URLS));
    let found = site
        .db
        .user_query(&UserQuery {
            published: Some(post_types(site)),
            limit: Some(u64::from(MAX_URLS)),
            offset,
            ..UserQuery::default()
        })
        .await?;
    Ok(found
        .into_iter()
        .map(|user| {
            let nicename = String::from_utf8_lossy(&user.nicename);
            let link = site
                .permalinks()
                .author_link(&site.home, &nicename)
                .unwrap_or_else(|| format!("{}/?author={}", site.home, user.id));
            Entry {
                loc: link.into_bytes(),
                lastmod: None,
            }
        })
        .collect())
}

/// The types of the users provider's `has_published_posts`.
fn post_types(site: &Site) -> Vec<String> {
    public_types(
        site.running
            .as_ref()
            .map_or_else(Vec::new, |running| running.request.post_types()),
    )
}

/// `get_post_types( array( 'public' => true ) )` without the attachment and
/// the page, which the provider leaves out: the core's post, and an
/// extension's type registered public. A user who published pages alone has
/// an empty author archive, so their login name stays out of the sitemap.
pub(crate) fn public_types(registered: Vec<(String, Value)>) -> Vec<String> {
    let mut types = vec!["post".to_string()];
    types.extend(registered.into_iter().filter_map(|(name, args)| {
        lookup(args.as_array().unwrap_or_default(), "public")
            .is_some_and(|public| !public.is_empty())
            .then_some(name)
    }));
    types
}

#[cfg(test)]
mod tests;
