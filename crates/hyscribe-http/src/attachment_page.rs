// SPDX-License-Identifier: AGPL-3.0-or-later

//! What a request for an attachment gets: the redirect of
//! `redirect_canonical()`, to its file while `wp_attachment_pages_enabled`
//! is off, to its pretty link else, or the attachment's page, or the 404
//! page of one the user cannot see.

use std::collections::HashMap;
use std::sync::Arc;

use axum::http::Uri;
use hyscribe_db::DbError;
use hyscribe_model::Post;
use hyscribe_phpser::{is_empty_string, parse_str};
use hyscribe_render::attachment::{attachment_link, attachment_url, post_status};
use hyscribe_render::site::{Request, Site as RenderSite};

use crate::{
    Outcome, Page, Paging, Site, lossy, not_found, php_set, preview_nonce, rewrite, single_page,
    tack_with, trackback, viewer, with_query,
};

/// The post types `is_post_type_viewable()` accepts among the ones a
/// visitor can reach.
const VIEWABLE_TYPES: [&str; 3] = ["post", "page", "attachment"];

/// What an attachment's page needs of the database.
#[derive(Default)]
struct Facts {
    /// `get_post_status()`.
    status: String,
    /// `wp_get_attachment_url()`.
    url: Option<String>,
    /// `get_attachment_link()`.
    link: String,
    /// The parent, when it exists, with its `get_post_status()`.
    parent: Option<Post>,
}

/// The request that found an attachment.
pub(crate) struct Asked<'a> {
    pub query: &'a HashMap<String, String>,
    /// The request as made.
    pub original: &'a Uri,
    /// The query var that found it: `name`, `p` or `page_id` finds a single
    /// post (an attachment only without a parent), and `pagename` or `page_id`
    /// one with a parent as a page.
    pub key: &'static str,
}

impl Asked<'_> {
    /// Whether `redirect_canonical()` rewrites the request to the
    /// attachment's link: no other query var is set, as `wp-trackback.php`
    /// sets `tb`.
    fn alone(&self) -> bool {
        let own = |name: &str| matches!(name, "attachment" | "attachment_id");
        let mut names = self.query.keys();
        !trackback::is_file(self.original.path())
            && names.all(|name| own(name) || !rewrite::is_query_var(name))
    }

    /// Where `redirect_canonical()` sends the request, `pages` being
    /// `wp_attachment_pages_enabled` and `origin` the site's.
    fn location(
        &self,
        facts: &Facts,
        origin: &str,
        (pretty, pages): (bool, bool),
    ) -> Option<String> {
        let asked = format!("{origin}{}", self.original.path());
        let canonical = pretty && self.alone();
        let id = self.query.get("attachment_id");
        let by_id = canonical && id.is_some_and(|id| !is_empty_string(id.as_bytes()));
        let by_p = pretty && self.key == "p";
        let drop: &[&str] = if by_id {
            &["attachment_id"]
        } else if by_p {
            &["p", "post_type"]
        } else {
            &[]
        };
        let to = if pages {
            canonical.then_some(facts.link.as_str())
        } else {
            // Without a file's address only the query's change is left.
            facts.url.as_deref().or((by_id || by_p).then_some(&asked))
        };
        let raw_query = self.original.query();
        let location = tack_with(to?, raw_query, drop, false);
        let current = with_query(&asked, raw_query.unwrap_or_default());
        (location != current).then_some(location)
    }
}

/// The outcome of a request that found the attachment `post`, for the user
/// who asks.
pub(crate) async fn outcome(
    site: &Arc<Site>,
    mut post: Post,
    viewer: Option<&Arc<viewer::Viewer>>,
    asked: Asked<'_>,
    beneath: &mut Option<Request>,
) -> Result<Outcome, DbError> {
    let attachment = !matches!(asked.key, "name" | "p" | "page_id") || post.parent == 0;
    let wanted = post.clone();
    let mut facts = site
        .read_through(viewer, Facts::default(), move |reads| {
            let parent = (wanted.parent != 0).then(|| reads.post(wanted.parent));
            Facts {
                status: post_status(reads, &wanted),
                url: attachment_url(reads, wanted.id).map(|url| lossy(&url)),
                link: lossy(&attachment_link(reads, &wanted, false, &|_| true)),
                parent: parent.flatten().map(|parent| Post {
                    status: post_status(reads, &parent),
                    ..parent
                }),
            }
        })
        .await?;
    // The query judges and previews it by the status it inherits.
    let own = std::mem::replace(&mut post.status, std::mem::take(&mut facts.status));
    let seen = viewer::seen(site, viewer, &post).await;
    if seen == viewer::Seen::Hidden {
        return Ok(Outcome::Page(Box::new(Page {
            hidden: own != "auto-draft",
            ..not_found(site, false)
        })));
    }
    let preview = php_set(
        &parse_str(asked.original.query().unwrap_or_default().as_bytes()),
        "preview",
    );
    let nonce = (preview, preview_nonce::asked(asked.original.query()));
    post = viewer::previewed(site, viewer, (post, seen), nonce).await;
    post.status = own;
    let pages = site.option("wp_attachment_pages_enabled");
    let pages = !is_empty_string(pages.as_bytes());
    let pretty = site.permalinks().pretty();
    let redirected = attachment && seen == viewer::Seen::Shown;
    if let Some(location) = redirected
        .then(|| asked.location(&facts, site.origin(), (pretty, pages)))
        .flatten()
    {
        // `redirect_canonical()` drops the redirect of a file whose parent
        // cannot be seen.
        let kept = match facts.parent.filter(|_| !pages) {
            Some(parent) => {
                VIEWABLE_TYPES.contains(&parent.post_type.as_str()) && parent.status == "publish"
                    || viewer::private_readable(site, viewer, parent.id, &parent.status).await
            }
            None => true,
        };
        if kept {
            let mut found = single_page(site, post, Paging::default()).request;
            found.attachment = true;
            *beneath = Some(found);
            return Ok(Outcome::Redirect(location));
        }
    }
    let as_page = matches!(asked.key, "pagename" | "page_id") && post.parent != 0;
    let mut page = single_page(site, post, Paging::default());
    if as_page {
        page.candidates = as_page_templates(&page);
    }
    page.request.attachment = attachment;
    page.request.attachment_page = as_page;
    page.request.preview = seen == viewer::Seen::Preview;
    Ok(Outcome::Page(Box::new(page)))
}

/// The templates of an attachment found by the path of a page: a page's
/// after an attachment's own.
pub(crate) fn as_page_templates(page: &Page) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for name in &page.candidates {
        if name.starts_with("single-") {
            continue;
        }
        if name == "single" {
            for post in &page.request.posts {
                names.push(format!("page-{}", lossy(&post.name)));
                names.push(format!("page-{}", post.id));
            }
            names.push("page".into());
            continue;
        }
        names.push(name.clone());
    }
    names
}
