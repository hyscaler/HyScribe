// SPDX-License-Identifier: AGPL-3.0-or-later

//! `redirect_canonical()` under pretty permalinks: a request asked for
//! with query vars goes to the pretty link of what it found, and a pretty
//! path to its own form, trailing slash and all.

use std::collections::HashMap;
use std::sync::Arc;

use axum::http::{HeaderMap, StatusCode, Uri, header, uri::Authority};
use axum::response::IntoResponse as _;
use hyscribe_model::PostQuery;
use hyscribe_model::hooks::apply_filters;
use hyscribe_phpser::{Value, add_query_values, parse_str, rawurlencode_deep, remove_query_arg};
use hyscribe_render::permalinks;
use hyscribe_render::site::{Archive, Taxonomy};

use crate::query::{self, absint, clean_query};
use crate::{Outcome, Site, lossy};

/// Only the two spellings of the home host are interchangeable. The
/// request selects a redirect, never its authority or port.
pub(crate) fn alternate_host(home: &str, headers: &HeaderMap) -> bool {
    let Some(host) = headers.get(header::HOST) else {
        return false;
    };
    let Ok(asked) = Authority::try_from(host.as_bytes()) else {
        return false;
    };
    if asked.as_str().contains('@') || (asked.as_str().contains(':') && asked.port().is_none()) {
        return false;
    }
    let Some(home) = hyscribe_kses::url_host(home.as_bytes()) else {
        return false;
    };
    let home = home.to_ascii_lowercase();
    let asked = asked.host().to_ascii_lowercase();
    let asked = asked.as_bytes();
    asked.strip_prefix(b"www.") == Some(home.as_slice())
        || home.strip_prefix(b"www.") == Some(asked)
}

/// Keep a feed's own redirect and its cache headers. Pretty feed links
/// rebuilt without the home port fail PHP's second canonical check.
pub(crate) fn home_host(
    site: &Site,
    uri: &Uri,
    headers: &HeaderMap,
    mut outcome: Outcome,
) -> Outcome {
    if let Some((_, page)) = crate::shown_page(&outcome)
        && !page.hidden
        && page.request.search.is_none()
        && !crate::reserved(uri.path())
        && alternate_host(&site.home, headers)
    {
        let location = || {
            let base = format!("{}{}", site.origin(), uri.path());
            crate::with_query(&base, uri.query().unwrap_or_default())
        };
        if let Outcome::Feed(_, feed) = &mut outcome {
            if !site.permalinks().pretty() || !has_port(site.origin()) {
                feed.redirect.get_or_insert_with(location);
            }
        } else {
            return Outcome::Redirect(location());
        }
    }
    outcome
}

/// PHP strips pasted nonbreaking spaces before checking the index file.
pub(crate) fn trim_nbsp(mut path: &str) -> &str {
    while let Some((head, tail)) = path.split_at_checked(path.len().saturating_sub(6))
        && tail.eq_ignore_ascii_case("%C2%A0")
    {
        path = head;
    }
    path
}

/// Compare the final location with the original request. A guessed link
/// has no page of its own, so cancelling it leaves the 404.
pub(crate) fn redirect(
    site: &Site,
    original: &Uri,
    location: String,
    page: Option<Box<crate::Page>>,
) -> Outcome {
    let base = format!("{}{}", site.origin(), original.path());
    let requested = crate::with_query(&base, original.query().unwrap_or_default());
    if location == requested {
        Outcome::Page(page.unwrap_or_else(|| Box::new(crate::not_found(site, false))))
    } else {
        Outcome::Redirect(location)
    }
}

/// `outcome` with the redirect `redirect_canonical()` gives under pretty
/// permalinks, from `original`, the request as made, and `vars`, the query
/// vars it stands for.
pub(crate) async fn pretty(
    site: &Arc<Site>,
    original: &Uri,
    vars: &HashMap<String, String>,
    viewer: Option<&Arc<crate::viewer::Viewer>>,
    outcome: Outcome,
) -> Outcome {
    let raw = original.query().unwrap_or_default();
    let origin = site.origin();
    let get = parse_str(raw.as_bytes());
    // `! empty( $_GET[ $name ] )`.
    let given = |name: &str| get.get_str(name).is_some_and(|v| !v.is_empty());
    // Query vars the path gave, which a redirect does not carry on.
    let parsed: Vec<&[u8]> = vars
        .keys()
        .filter(|name| get.get_str(name).is_none())
        .map(|name| name.as_bytes())
        .collect();
    let number = |name: &str| vars.get(name).map_or(0, |v| absint(v));
    let (paged, comments) = (number("paged"), number("cpage"));
    let page = match outcome {
        // Feeds are sent as asked.
        Outcome::Feed(page, mut feed) => {
            feed.redirect = None;
            return Outcome::Feed(page, feed);
        }
        Outcome::Redirect(location) => {
            let location = lossy(&remove_query_arg(&parsed, location.as_bytes()));
            return redirect(site, original, location, None);
        }
        // Searches go as asked, and so do comment pages where the address has
        // a port, as the guard below turns them down.
        Outcome::Page(page)
            if !page.hidden
                && page.request.search.is_none()
                && (comments == 0 || !has_port(origin)) =>
        {
            page
        }
        outcome => return outcome,
    };
    let links = site.permalinks();
    let request = &page.request;
    let found = !request.not_found;
    let post = request.posts.first().filter(|_| request.singular && found);
    let mut strip: Vec<&str> = Vec::new();
    // A preview a visitor is not shown is no part of the link.
    if vars
        .get("preview")
        .is_some_and(|v| !hyscribe_phpser::is_empty_string(v.as_bytes()))
    {
        strip.push("preview");
    }
    let mut target = None;
    // PHP's sitemap block reads the query var, which the path's own rule
    // sets as well, so `/sitemap.xml` goes to the index's file from there.
    if crate::sitemaps::asked(vars) {
        let var = |name: &str| vars.get(name).map_or("", String::as_str);
        let page = absint(var("paged"));
        target = links.sitemap_url(&site.home, var("sitemap"), var("sitemap-subtype"), page);
        strip.extend(["sitemap", "sitemap-subtype", "paged"]);
    } else if post.is_some_and(|p| site.front_page() == Some(p.id) && !given("page_id")) {
        // The page on the front is the home page; its pages, `paged` before
        // `page` as `WP_Query` takes them, are the home page's.
        let var = |name: &str| {
            vars.get(name)
                .filter(|v| !hyscribe_phpser::is_empty_string(v.as_bytes()))
        };
        let page = absint(var("paged").or(var("page")).map_or("", String::as_str));
        let home = format!("{}/", site.home);
        target = Some(if page > 1 {
            strip.push("page");
            links.under(&home, &format!("page/{page}"))
        } else {
            home
        });
    } else if let Some(id) = site.posts_page().filter(|&id| {
        request.home && given("page_id") && vars.get("page_id").map(|v| absint(v)) == Some(id)
    }) {
        // The page for posts asked for by `page_id`, when it exists.
        if let Some(post) = site.db.post(id).await.ok().flatten() {
            target = Some(site.permalink(&post).await);
            strip.push("page_id");
        }
    } else if let Some(post) = post {
        // `is_page()` by `page_id`; `is_single()` by `p` or `name`, or under
        // a category it is not in.
        let is_page = post.post_type == "page" || request.attachment_page;
        let (asked, misplaced): (&[&str], bool) = if is_page {
            (if given("page_id") { &["page_id"] } else { &[] }, false)
        } else {
            let asked: &[&str] = if given("p") {
                &["p", "post_type"]
            } else if given("name") {
                &["name"]
            } else {
                &[]
            };
            (
                asked,
                !in_category(site, post.id, vars.get("category_name")).await,
            )
        };
        if !asked.is_empty() || misplaced {
            target = Some(site.permalink_for(post, viewer).await);
            strip.extend(asked);
        }
    } else if given("m") && found && request.date {
        // `is_year()`, `is_month()` or `is_day()`, which `m` sets with a term
        // archive as well; the query var keeps only its digits.
        let m: String = vars
            .get("m")
            .map_or("", String::as_str)
            .chars()
            .filter(char::is_ascii_digit)
            .collect();
        let part = |range: std::ops::Range<usize>| m.get(range).and_then(|p| p.parse().ok());
        let date = match m.len() {
            4 => Some(None),
            6 => Some(part(4..6).map(|month| (month, None))),
            8 => Some(part(4..6).map(|month| (month, part(6..8)))),
            _ => None,
        };
        if let Some((year, date)) = part(0..4).zip(date) {
            target = links.date_link(&site.home, year, date);
            strip.push("m");
        }
    } else if let Some(archive) = request
        .archive
        .as_ref()
        .filter(|_| found && (given("year") || given("monthnum") || given("day")))
    {
        // A date archive asked for by its parts.
        let var = |name: &str| vars.get(name).map_or(0, |v| absint(v));
        let (year, month, day) = (var("year"), var("monthnum"), var("day"));
        let (link, parts): (Option<(u64, Option<u64>)>, &[&str]) = match archive {
            Archive::Day if year > 0 && month > 0 && given("day") => {
                (Some((month, Some(day))), &["year", "monthnum", "day"])
            }
            Archive::Month if year > 0 && given("monthnum") => {
                (Some((month, None)), &["year", "monthnum"])
            }
            // `$_GET['year']` or not, a year's link is the year's path.
            Archive::Year => (None, &["year"]),
            _ => (None, &[]),
        };
        if !parts.is_empty() {
            target = links.date_link(&site.home, year, link);
            strip.extend(parts);
        }
    } else if let Some(Archive::Author(_, Some(user))) = &request.archive
        && matches!(get.get_str("author"), Some(Value::String(id)) if id != b"0" && !id.is_empty() && id.iter().all(u8::is_ascii_digit))
    {
        // `?author=N` of an author with a published post of any type.
        let published = PostQuery {
            authors: vec![user.id],
            limit: 1,
            ..PostQuery::default()
        };
        if !site
            .db
            .posts(&published)
            .await
            .unwrap_or_default()
            .is_empty()
        {
            target = links.author_link(&site.home, &lossy(&user.nicename));
            strip.push("author");
        }
    } else if let Some(Archive::Term(taxonomy, Some(term))) = &request.archive
        && parsed.is_empty()
        && !raw.is_empty()
    {
        // A term archive whose vars all come from the query.
        let name = taxonomy.name();
        let vars: &[&str] = match taxonomy {
            Taxonomy::Category => &["category_name", "cat"],
            Taxonomy::Tag => &["tag", "tag_id"],
            Taxonomy::Format => &["post_format"],
        };
        target = site
            .term_links(name, vec![term.clone()])
            .await
            .into_iter()
            .next();
        strip.extend(["term", "taxonomy"]);
        strip.extend(vars);
    } else if let Some(Archive::Custom(name, _, Some(term))) = &request.archive
        && parsed.is_empty()
        && !raw.is_empty()
    {
        // An extension's term archive whose vars all come from the query.
        let taxonomy = site.rewriter.taxonomy(name);
        target = site
            .term_links(name, vec![term.clone()])
            .await
            .into_iter()
            .next();
        strip.extend(["term", "taxonomy"]);
        strip.extend(taxonomy.and_then(|t| t.query_var.as_deref()));
    }
    // The front page's pages are its own, by `page`; comment pages still run here.
    let front = post.is_some_and(|p| site.front_page() == Some(p.id)) && !given("page_id");
    let paged = if front { 0 } else { paged };
    if found && (paged > 0 || comments > 0) && !crate::sitemaps::asked(vars) {
        // PHP rebuilds the address without its port, so its guard against a
        // chain of redirects turns this one down where there is one.
        if has_port(origin) {
            return Outcome::Page(page);
        }
        // Only a term archive's link counts here: PHP goes by the path for
        // the rest, `?m=2010&paged=1` to the home page.
        let term = matches!(
            request.archive,
            Some(Archive::Term(..) | Archive::Custom(..))
        );
        let path = target.as_deref().filter(|_| term);
        let path = path.map_or(trim_nbsp(original.path()), permalinks::home_path);
        let path = links.trailing(&unpaged(path));
        let mut addl = Vec::new();
        if paged > 1 && post.is_none_or(|p| p.post_type == "page") {
            addl.push(format!("page/{paged}"));
        }
        let first = u64::from(site.option("default_comments_page") != "newest");
        let split = !hyscribe_phpser::is_empty_string(site.option("page_comments").as_bytes());
        if split && comments > first {
            strip.push("cpage");
            addl.push(format!("comment-page-{comments}"));
        }
        let path = if addl.is_empty() {
            path
        } else {
            let index = links.index() && !path.contains("/index.php/");
            let root = if index { "index.php/" } else { "" };
            links.under(&path, &format!("{root}{}", addl.join("/")))
        };
        // A bare origin gets a slash next time, which the guard refuses too.
        if path.is_empty() {
            return Outcome::Page(page);
        }
        target = Some(format!("{origin}{path}"));
        if paged > 0 {
            strip.push("paged");
        }
    }
    // `remove_query_arg()` rebuilds a query, so only when it removes.
    let query = if strip.is_empty() {
        raw.to_string()
    } else {
        let strip: Vec<&[u8]> = strip.iter().map(|name| name.as_bytes()).collect();
        lossy(&remove_query_arg(&strip, raw.as_bytes()))
    };
    let home_path = crate::home_path(&site.home);
    let location = match target {
        Some(target) => {
            let args = rawurlencode_deep(parse_str(query.as_bytes()));
            let args = args.as_array().unwrap_or_default();
            let location = lossy(&add_query_values(args, target.as_bytes()));
            crate::clean_location(&location, clean_query)
        }
        None => {
            let path = trim_nbsp(original.path());
            let path = strip_index(path).unwrap_or_else(|| path.to_string());
            let mut path = query::strip_punctuation(&path).to_string();
            if !links.index() {
                path = path.replace("/index.php/", "/");
            }
            if found && !request.front_page {
                path = links.trailing(&path);
            }
            // `robots.txt` and sitemaps end without one.
            if ["robots", "sitemap"].iter().any(|name| {
                vars.get(*name)
                    .is_some_and(|v| !hyscribe_phpser::is_empty_string(v.as_bytes()))
            }) {
                path = path.trim_end_matches(['/', '\\']).to_string();
            }
            let mut path = permalinks::collapse_slashes(&path);
            // The home page keeps its slash.
            if path.trim_end_matches('/') == home_path {
                path = format!("{home_path}/");
            }
            crate::with_query(&format!("{origin}{path}"), &clean_query(&query))
        }
    };
    redirect(site, original, location, Some(page))
}

/// Whether the origin names a port.
fn has_port(origin: &str) -> bool {
    let host = origin.split_once("://").map_or(origin, |(_, host)| host);
    let end = host.rsplit_once(':').map(|(_, port)| port);
    end.is_some_and(|port| port.bytes().all(|b| b.is_ascii_digit()))
}

/// `path` without the paging, feed and comment paging it ends in, nor a
/// trailing `/index.php`, as `redirect_canonical()` takes them off a page
/// of a list.
fn unpaged(path: &str) -> String {
    let mut path = path;
    loop {
        let trimmed = path.trim_end_matches('/');
        let Some((head, last)) = trimmed.rsplit_once('/') else {
            break;
        };
        let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
        let numbered = ["page", "comment-page-"].iter();
        let mut numbered = numbered.filter_map(|base| last.strip_prefix(base));
        let head = if digits(last) {
            head.strip_suffix("/page")
        } else if numbered.any(digits) {
            Some(head)
        } else if ["feed", "rss", "rss2", "rdf", "atom"].contains(&last) {
            Some(head.strip_suffix("/comments").unwrap_or(head))
        } else {
            None
        };
        match head {
            Some(head) => path = head,
            None => break,
        }
    }
    let path = path.strip_suffix('/').unwrap_or(path);
    let path = path.strip_suffix("/index.php").unwrap_or(path);
    format!("{path}/")
}

/// Whether `post_id` is in the category of `path`, slugs from the top as
/// `get_category_by_path()` reads them, or the structure or the request
/// names no category.
async fn in_category(site: &Arc<Site>, post_id: u64, path: Option<&String>) -> bool {
    if !site.permalinks().uses("%category%") {
        return true;
    }
    let Some(path) = path.filter(|p| !p.is_empty()) else {
        return true;
    };
    let path = path.trim_matches('/').to_owned();
    site.read(true, move |reads| {
        permalinks::category_paths(reads, post_id).contains(&path)
    })
    .await
}

/// `preg_replace( '|/index.php/*?$|', '/' )`: a path ending in `/index.php`
/// and slashes ends in a slash.
pub(crate) fn strip_index(path: &str) -> Option<String> {
    let head = path.trim_end_matches('/').strip_suffix("/index.php")?;
    Some(format!("{head}/"))
}

/// `wp_redirect_admin_locations()`: under pretty permalinks, a 404 for a
/// shorthand of the admin or the login (`/admin`, `/login`), or, as of
/// WordPress 7.2, for `/.well-known/change-password`, goes there with a 302, at hs-admin's and hs-login's addresses.
/// The well-known address is at the root of the origin, whatever the folder
/// of the site, and goes to `wp_change_password_url`, the profile by default.
pub(crate) fn admin_locations(site: &Site, original: &Uri, outcome: Outcome) -> Outcome {
    let Outcome::Page(page) = &outcome else {
        return outcome;
    };
    if !page.request.not_found || !site.permalinks().pretty() {
        return outcome;
    }
    let requested = original.path_and_query().map_or("", |p| p.as_str());
    let requested = requested.trim_end_matches(['/', '\\']);
    let siteurl = site.option("siteurl");
    let siteurl = siteurl.trim_end_matches('/');
    let (home, folder) = (
        permalinks::home_path(&site.home).trim_end_matches('/'),
        permalinks::home_path(siteurl).trim_end_matches('/'),
    );
    let at = |base: &str, name: &str| format!("{base}/{name}");
    let admins = [
        at(home, "wp-admin"),
        at(home, "dashboard"),
        at(home, "admin"),
        at(folder, "dashboard"),
        at(folder, "admin"),
    ];
    let logins = [
        at(home, "wp-login.php"),
        at(home, "login.php"),
        at(home, "login"),
        at(folder, "login"),
    ];
    let location = if admins.iter().any(|admin| admin == requested) {
        format!("{siteurl}/hs-admin/")
    } else if logins.iter().any(|login| login == requested) {
        format!("{siteurl}/hs-login")
    } else if requested == "/.well-known/change-password" {
        let profile = format!("{siteurl}/hs-admin/profile").into_bytes();
        let url = apply_filters("wp_change_password_url", profile, &[]);
        if hyscribe_phpser::is_empty_string(&url) {
            return outcome;
        }
        crate::redirect::wp_safe_redirect(site, &url, &format!("{siteurl}/hs-admin/"))
    } else {
        return outcome;
    };
    Outcome::Answered(
        (
            StatusCode::FOUND,
            [(header::LOCATION, crate::sent_location(&location))],
        )
            .into_response(),
    )
}
