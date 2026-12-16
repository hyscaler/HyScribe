// SPDX-License-Identifier: AGPL-3.0-or-later

//! `WP_Sitemaps::render_sitemaps()` of WordPress 7.2, which has no
//! stylesheets, with its posts, taxonomies and users providers. The users
//! provider lists author archives, which give away login names
//! (docs/SECURITY_MODEL.md), so its sitemaps are served only where
//! AUTHOR_ARCHIVES allows author archives. A request that comes in through
//! the `/sitemap.xml` path goes to the index's own URL with a 301, as
//! `redirect_canonical()` sends it; an extension that answers that path
//! itself wins first, on its rewrite rule or its `template_redirect`.

use std::collections::HashMap;
use std::sync::Arc;

use axum::http::Uri;
use hyscribe_db::DbError;
use hyscribe_kses::esc_url;
use hyscribe_model::hooks::apply_filters;
use hyscribe_model::{OrderBy, PostQuery, UserQuery};
use hyscribe_phpser::{Value, is_empty_string, lookup, parse_str};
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
    original: &Uri,
    outcome: Outcome,
) -> Result<Outcome, DbError> {
    match outcome {
        Outcome::Page(_) | Outcome::Feed(..) | Outcome::Favicon | Outcome::Trackback(..)
            if !redirects(&outcome) =>
        {
            Ok(route(site, query, original).await?.unwrap_or(outcome))
        }
        outcome => Ok(outcome),
    }
}

/// Whether `outcome` is a feed that redirects first.
pub(crate) fn redirects(outcome: &Outcome) -> bool {
    matches!(outcome, Outcome::Feed(_, feed) if feed.redirect.is_some())
}

/// Whether `path` is the old `/sitemap.xml` endpoint of the index, the
/// `wp-sitemap.xml` files apart.
pub(crate) fn endpoint(path: &str) -> bool {
    path.rsplit_once('/')
        .is_some_and(|(_, last)| last == "sitemap.xml")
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
    original: &Uri,
) -> Result<Option<Outcome>, DbError> {
    let var = |name: &str| query.get(name).map_or("", String::as_str);
    if !asked(query) {
        // `/sitemap.xml` under plain permalinks, where no path rule sets
        // its var: PHP's canonical sitemap block sends the old endpoint to
        // the index's own URL. Under pretty permalinks canonical itself
        // redirected first, and an extension's rule for the path won
        // there; a hook of one broke before this, and a `sitemap` arg
        // of the request itself keeps the redirect off here.
        let given = parse_str(original.query().unwrap_or_default().as_bytes());
        return Ok(
            if !site.permalinks().pretty()
                && endpoint(original.path())
                && !given
                    .as_array()
                    .is_some_and(|args| lookup(args, "sitemap").is_some())
            {
                Some(Outcome::Redirect(sitemap_url(site, "index", "", 1)))
            } else {
                None
            },
        );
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
    let entries = match map {
        "posts" if POST_TYPES.contains(&subtype) => posts(site, subtype, paged).await?,
        "taxonomies" if TAXONOMIES.contains(&subtype) => terms(site, subtype, paged).await?,
        // Author archives name logins, so only where they are allowed.
        "users" if site.author_archives => users(site, paged).await?,
        _ => Vec::new(),
    };
    Ok(if entries.is_empty() {
        missing()
    } else {
        Some(Outcome::Xml(sitemap::urlset(&entries)))
    })
}

/// `sanitize_text_field()` of a query var.
fn sanitize_text_field(text: &str) -> String {
    String::from_utf8_lossy(&formatting::sanitize_text_field(text.as_bytes())).into_owned()
}

/// `do_robots()`: the admin's paths under the site URL's, which redirect
/// to hs-admin, and with sitemaps on, `WP_Sitemaps::add_robots()`'s line.
pub(crate) fn robots(site: &Site) -> Vec<u8> {
    let siteurl = site.option("siteurl");
    let after_scheme = siteurl.split_once("://").map_or("", |(_, rest)| rest);
    let path = after_scheme
        .split_once('/')
        .map_or(String::new(), |(_, path)| format!("/{path}"));
    let mut text = format!(
        "User-agent: *\nDisallow: {path}/wp-admin/\nAllow: {path}/wp-admin/admin-ajax.php\n"
    );
    // `add_robots()` is added with sitemaps on, and adds for a public site.
    if enabled(site) && !is_empty_string(site.option("blog_public").as_bytes()) {
        let index = esc_url(sitemap_url(site, "index", "", 1).as_bytes());
        text.push_str(&format!("\nSitemap: {}\n", String::from_utf8_lossy(&index)));
    }
    text.into_bytes()
}

/// `WP_Sitemaps_Index::get_sitemap_list()`: each page of each sitemap.
async fn index(site: &Site) -> Result<Vec<Vec<u8>>, DbError> {
    let sitemaps = POST_TYPES
        .iter()
        .map(|t| ("posts", *t))
        .chain(TAXONOMIES.iter().map(|t| ("taxonomies", *t)));
    let mut locs = Vec::new();
    for (map, subtype) in sitemaps {
        let found = match map {
            "posts" => site.db.count_posts(&of_type(subtype, 1)).await,
            _ => site.db.count_terms_with_posts(subtype).await,
        }?;
        let least = u64::from(lists_home(site, subtype));
        let pages = found.div_ceil(u64::from(MAX_URLS)).max(least);
        locs.extend((1..=pages).map(|page| sitemap_url(site, map, subtype, page).into_bytes()));
    }
    // `WP_Sitemaps_Users` comes last, and only where author archives are
    // allowed: with no such user PHP lists no page of it.
    if site.author_archives {
        let found = site
            .db
            .count_user_query(&UserQuery {
                published: Some(post_types(site)),
                ..UserQuery::default()
            })
            .await?;
        locs.extend(
            (1..=found.div_ceil(u64::from(MAX_URLS)))
                .map(|page| sitemap_url(site, "users", "", page).into_bytes()),
        );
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

/// `get_post_types( array( 'public' => true ) )` without the attachment,
/// which the provider leaves out: the core's post and page, and an
/// extension's type registered public.
pub(crate) fn public_types(registered: Vec<(String, Value)>) -> Vec<String> {
    let mut types = vec!["post".to_string(), "page".to_string()];
    types.extend(registered.into_iter().filter_map(|(name, args)| {
        lookup(args.as_array().unwrap_or_default(), "public")
            .is_some_and(|public| !public.is_empty())
            .then_some(name)
    }));
    types
}
