// SPDX-License-Identifier: AGPL-3.0-or-later

//! `url_to_postid()` for an extension (SDK 0.8): the post a URL of the site
//! links to, as PHP finds it for a visitor under the site's permalinks,
//! through the rules and slug lookups that route HyScribe's own requests.

use std::collections::HashMap;
use std::sync::Arc;

use hyscribe_db::DbError;
use hyscribe_kses::{parse_url, str_replace};
use hyscribe_model::Post;
use hyscribe_render::permalinks::home_path;

use crate::rewrite::{is_query_var, parse_request};
use crate::{Site, Slug, by_slug, lossy, single_post};

/// What a URL names: a post ID as the URL gives it, or a post found
/// through the rules, which a visitor must see.
pub(super) enum Named {
    Id(u64),
    Post(Box<Post>),
}

/// `parse_url( $url, PHP_URL_HOST )` without `www.`, empty for none.
fn host(url: &str) -> Vec<u8> {
    let host = parse_url(url.as_bytes()).and_then(|parts| parts.host);
    str_replace(&host.unwrap_or_default(), b"www.", b"")
}

/// `preg_match( '#[?&](p|page_id|attachment_id)=(\d+)#' )`'s number,
/// through `absint()`.
fn id_arg(url: &str) -> Option<u64> {
    // Each piece after a `?` or `&` runs to the next one, which no number crosses.
    url.split(['?', '&']).skip(1).find_map(|rest| {
        let value = ["p=", "page_id=", "attachment_id="]
            .iter()
            .find_map(|name| rest.strip_prefix(name))?;
        let digits = value.bytes().take_while(u8::is_ascii_digit).count();
        let digits = value.get(..digits).filter(|digits| !digits.is_empty())?;
        // `intval()` stops at PHP's largest integer.
        Some(
            digits
                .parse()
                .unwrap_or(i64::MAX as u64)
                .min(i64::MAX as u64),
        )
    })
}

/// `url_to_postid( $url )` on `site`: none for no post.
pub(super) async fn url_to_postid(site: &Arc<Site>, url: &str) -> Result<Option<Named>, DbError> {
    let home = site.home.as_str();
    let url_host = host(url);
    if !url_host.is_empty() && url_host != host(home) {
        return Ok(None);
    }
    if let Some(id) = id_arg(url).filter(|&id| id > 0) {
        return Ok(Some(Named::Id(id)));
    }
    let url = url.split('#').next().unwrap_or_default();
    let url = url.split('?').next().unwrap_or_default();
    // `set_url_scheme()` with the home URL's scheme.
    let scheme = home.split_once("://").map_or("http", |(scheme, _)| scheme);
    let url = url.trim_matches([' ', '\t', '\n', '\r', '\0', '\x0B']);
    let url = match url.strip_prefix("//") {
        Some(rest) => format!("http://{rest}"),
        None => url.to_string(),
    };
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let rest = url
        .split_once("://")
        .filter(|(given, _)| !given.is_empty() && given.bytes().all(word));
    let mut url = match rest {
        Some((_, rest)) => format!("{scheme}://{rest}"),
        None => url,
    };
    if home.contains("://www.") {
        if !url.contains("://www.") {
            url = url.replace("://", "://www.");
        }
    } else {
        url = url.replace("://www.", "://");
    }
    if let Some(front) = site.front_page().filter(|&id| id != 0)
        && url.trim_matches('/') == home
        && site.db.post(front).await?.is_some()
    {
        return Ok(Some(Named::Id(front)));
    }
    if site.rewriter.is_empty() {
        return Ok(None);
    }
    if !site.permalinks().index() {
        url = url.replace("index.php/", "");
    }
    let slashed = format!("{}/", url.trim_end_matches('/'));
    let url = if slashed.contains(&format!("{home}/")) {
        url.replace(home, "")
    } else {
        let home_path = format!("{}/", home_path(home));
        slashed
            .strip_prefix(&home_path)
            .unwrap_or(&slashed)
            .to_string()
    };
    let request = url.trim_matches('/');
    let parsed = parse_request(site, &site.rewriter, "", &format!("/{request}")).await?;
    if parsed.rule.is_empty() {
        return Ok(None);
    }
    let query: HashMap<String, String> = parsed
        .vars
        .into_iter()
        .filter(|(name, _)| is_query_var(name))
        .map(|(name, value)| (name, lossy(&value)))
        .collect();
    // A post named by its ID must be of the type the rule names.
    let (id, post_type) = match single_post(&query) {
        Some((_, id, post_type)) => (id, Some(post_type)),
        None => match by_slug(site, None, &query, None, None).await? {
            Some(Slug::Attachment(post, _)) => return Ok(Some(Named::Post(post))),
            Some(Slug::Post((_, id, _), _)) => (id, None),
            Some(Slug::Moved(_)) | None => (0, None),
        },
    };
    // The page for posts lists the posts: no singular query.
    if post_type.is_none() && (id == 0 || site.posts_page() == Some(id)) {
        return Ok(None);
    }
    let found = site.db.post(id).await?;
    Ok(found
        .filter(|post| post_type.is_none_or(|post_type| post.post_type == post_type))
        .map(|post| Named::Post(Box::new(post))))
}

#[cfg(test)]
mod tests;
