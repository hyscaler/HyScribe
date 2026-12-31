// SPDX-License-Identifier: AGPL-3.0-or-later

//! The RSS2 feeds: a list query's posts (`?feed=rss2`), and comments, the
//! site's (`?feed=comments-rss2`) or a post's (`?feed=rss2&p=1`), with
//! the caching headers `WP::send_headers()` gives a feed.

use std::future::Future;
use std::sync::Arc;

use axum::http::{HeaderMap, HeaderName, StatusCode, header};
use axum::response::{IntoResponse, Response};
use hyscribe_db::DbError;
use hyscribe_model::{Comment, Post, PostQuery};
use hyscribe_phpser::md5;
use hyscribe_render::date::{self, Zone};
use hyscribe_render::feed::{atom, atom_comments, rdf, rss2, rss2_comments, rss092};

use crate::login::LoginReads;
use crate::query::absint;
use crate::reads::Reads;
use crate::{Outcome, Page, Rendered, Site, finished, html, login};

/// The months of an HTTP date.
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// What a feed lists besides its page's posts.
pub(crate) struct Feed {
    /// `get_lastpostmodified( 'GMT' )`.
    last_post: Option<String>,
    /// For a comment feed, its comments.
    comments: Option<Comments>,
    format: Format,
    /// Where `redirect_canonical()` sends the feed, if elsewhere.
    pub(crate) redirect: Option<String>,
    /// The query found nothing past its first page: an empty feed of the
    /// 404 page, sent as a 404.
    pub(crate) not_found: bool,
    /// What `WP::send_headers()` says of it: its type, its `Last-Modified`
    /// and its `ETag`.
    pub(crate) sent: [(&'static str, String); 3],
    /// The client's copy is the current one: a 304.
    current: bool,
}

impl Feed {
    /// Whether the client's copy, as `asked` names it, is the current one,
    /// kept for the answer.
    pub(crate) fn current(&mut self, asked: &HeaderMap) -> bool {
        let [_, (_, last_modified), (_, etag)] = &self.sent;
        self.current = not_modified(asked, last_modified, etag);
        self.current
    }

    /// A comment feed, which names commenters and is never cached (ADR 0027).
    pub(crate) fn lists_comments(&self) -> bool {
        self.comments.is_some()
    }
}

/// A feed's format.
#[derive(Clone, Copy)]
pub(crate) enum Format {
    Rss2,
    Atom,
    Rdf,
    Rss092,
    /// One no `do_feed_{$feed}` action serves, which `do_feed()` refuses.
    Invalid,
}

impl Format {
    /// `feed_content_type()`.
    fn content_type(self) -> &'static str {
        match self {
            Format::Rss2 | Format::Rss092 => "application/rss+xml",
            Format::Atom => "application/atom+xml",
            Format::Rdf => "application/rdf+xml",
            Format::Invalid => "application/octet-stream",
        }
    }
}

/// `wp_die()`'s XML for `do_feed()`'s refusal, as `_xml_wp_die_handler()`
/// prints it.
const INVALID: &str = "<error>
    <code>wp_die</code>
    <title><![CDATA[WordPress &amp;rsaquo; Error]]></title>
    <message><![CDATA[&lt;strong&gt;Error:&lt;/strong&gt; This is not a valid feed template.]]></message>
    <data>
        <status>404</status>
    </data>
</error>
";

/// A comment feed's comments, newest first.
pub(crate) struct Comments {
    list: Vec<Comment>,
    /// `get_lastcommentmodified( 'GMT' )`.
    last: Option<String>,
    /// `is_single()`: a post, not a page, was asked for.
    single: bool,
    /// The posts of the comments, for a feed of many posts' comments.
    posts: Option<Vec<Post>>,
}

/// Whose comments a comment feed lists.
pub(crate) enum CommentsOf {
    /// The site's.
    Site,
    /// A post's or page's, and whether a post (not a page) was asked for.
    Post(u64, bool),
    /// Those on the posts a search or archive matches.
    Posts(Box<PostQuery>),
}

/// The feed of `page`, with `comments` for a comment feed. A feed that
/// lists no comments still takes the last comment's change into its
/// `Last-Modified` and `ETag` with `comment_time`, as `WP::send_headers()`
/// does for the feed of a single request.
pub(crate) async fn outcome(
    site: &Site,
    page: impl Future<Output = Result<Page, DbError>>,
    (comments, comment_time): (Option<CommentsOf>, bool),
    format: Format,
    redirect: Option<String>,
    not_found: bool,
) -> Result<Outcome, DbError> {
    let public: Vec<&str> = site
        .rewriter
        .post_types
        .iter()
        .filter(|kind| kind.public)
        .map(|kind| kind.name.as_str())
        .collect();
    let comment_time = comment_time && comments.is_none();
    let (page, last_post, comments, last_comment) = tokio::join!(
        page,
        site.db.last_post_modified(&public),
        listed(site, comments),
        async {
            if comment_time {
                site.db.last_comment_modified().await
            } else {
                Ok(None)
            }
        }
    );
    // Each read's error, if any, as `?` would give it.
    page.and_then(|page| {
        last_post.and_then(|last_post| {
            comments
                .and_then(|comments| last_comment.map(|last| (comments, last)))
                .map(|(comments, last_comment)| {
                    let changed = match &comments {
                        Some(comments) => last_post.clone().max(comments.last.clone()),
                        None => last_post.clone().max(last_comment),
                    };
                    let last_modified = last_modified(changed.as_deref(), page.request.now);
                    let etag = format!("\"{}\"", md5(last_modified.as_bytes()));
                    let charset = site.option("blog_charset");
                    let content_type = format!("{}; charset={charset}", format.content_type());
                    let feed = Feed {
                        last_post,
                        comments,
                        format,
                        redirect,
                        not_found,
                        sent: [
                            ("Content-Type", content_type),
                            ("Last-Modified", last_modified),
                            ("ETag", etag),
                        ],
                        current: false,
                    };
                    feed_outcome(page, feed)
                })
        })
    })
}

/// `page`'s feed. A feed of many posts' comments lists the posts of those
/// comments, as `WP_Query::get_posts()` does.
fn feed_outcome(mut page: Page, mut feed: Feed) -> Outcome {
    if let Some(posts) = feed.comments.as_mut().and_then(|c| c.posts.take()) {
        page.request.posts = posts;
    }
    Outcome::Feed(Box::new(page), feed)
}

/// The comments `of` lists, none for a feed of posts. Not generic, unlike
/// [`outcome`], so its branches are counted once.
async fn listed(site: &Site, of: Option<CommentsOf>) -> Result<Option<Comments>, DbError> {
    let Some(of) = of else {
        return Ok(None);
    };
    let limit = absint(&site.option("posts_per_rss"));
    let single = matches!(of, CommentsOf::Post(_, true));
    let post = match &of {
        CommentsOf::Post(post, _) => Some(*post),
        _ => None,
    };
    let db = crate::extensions::comments::fed(site, post);
    let list = async {
        match &of {
            CommentsOf::Site => db.feed_comments(None, limit).await,
            CommentsOf::Post(post, _) => db.feed_comments(Some(*post), limit).await,
            CommentsOf::Posts(query) => db.archive_feed_comments(query, limit).await,
        }
    };
    let (list, last) = tokio::join!(list, site.db.last_comment_modified());
    let query = match of {
        CommentsOf::Site => Some(PostQuery {
            limit: u32::try_from(limit).unwrap_or(u32::MAX),
            ..PostQuery::default()
        }),
        CommentsOf::Post(..) => None,
        CommentsOf::Posts(query) => Some(*query),
    };
    let posts = match (query, &list) {
        (Some(query), Ok(list)) => {
            let include = Some(list.iter().map(|c| c.post_id).collect());
            site.db
                .posts(&PostQuery { include, ..query })
                .await
                .map(Some)
        }
        _ => Ok(None),
    };
    list.and_then(|list| {
        last.and_then(|last| {
            posts.map(|posts| {
                Some(Comments {
                    list,
                    last,
                    single,
                    posts,
                })
            })
        })
    })
}

/// The feed of `page` as `viewer`, the logged in user, reads it, or 304
/// when `Feed::current` found the client's copy current.
pub(crate) async fn respond(
    site: Arc<Site>,
    page: Page,
    feed: Feed,
    viewer: Option<Arc<crate::viewer::Viewer>>,
) -> Response {
    let [(_, content_type), (_, last_modified), (_, etag)] = feed.sent;
    let cache = [
        (header::LAST_MODIFIED, last_modified),
        (header::ETAG, etag.clone()),
    ];
    if feed.current {
        return (StatusCode::NOT_MODIFIED, cache).into_response();
    }
    if let Some(location) = feed.redirect {
        let headers = [
            (header::CONTENT_TYPE, content_type),
            (header::LOCATION, crate::sent_location(&location)),
            crate::redirect_by(),
        ];
        return (StatusCode::MOVED_PERMANENTLY, headers, cache).into_response();
    }
    if let Format::Invalid = feed.format {
        // `nocache_headers()` takes back the `Last-Modified`.
        let mut headers = login::nocache();
        headers.push((header::ETAG, etag));
        let charset = site.option("blog_charset");
        headers.push((header::CONTENT_TYPE, format!("text/xml; charset={charset}")));
        return login::response(StatusCode::NOT_FOUND, headers, INVALID.into());
    }
    let rendering = Arc::clone(&site);
    let Page { request, title, .. } = page;
    let body = tokio::task::spawn_blocking(hyscribe_model::hooks::carry(move || {
        let mut reads = Reads::new(&rendering, tokio::runtime::Handle::current());
        reads.wait_until(rendering.deadline());
        reads.read_as(viewer);
        reads.prime(&request.posts);
        let last = feed.last_post.as_deref();
        // The extensions' `context` calls answer over the feed, `is_feed()`
        // among them; its loop moves the global post as a block template's.
        let asked = rendering.running.as_ref().map(|running| &running.theme);
        let _ended = asked.map(|asked| asked.ended());
        if let Some(asked) = asked {
            let feed = hyscribe_render::site::Request {
                feed: true,
                ..request.clone()
            };
            asked.begin_blocks((&rendering, &feed));
        }
        let title = title.get();
        let theme = crate::active_theme(&rendering, &reads);
        let title = &title[..];
        // `rss2_site_icon()` and `atom_site_icon()`, which only the posts feeds have.
        let (icon, icon_read) = if matches!(
            (feed.format, &feed.comments),
            (Format::Rss2 | Format::Atom, None)
        ) {
            let site_reads = LoginReads::new(&rendering, tokio::runtime::Handle::current(), 0);
            (
                crate::admin::site_icon(&site_reads, 32),
                site_reads.reads.finish(),
            )
        } else {
            (None, Ok(()))
        };
        // RDF and RSS 0.92 list the query's posts, comment feed or not.
        let made = match (feed.format, &feed.comments) {
            (Format::Atom, Some(comments)) => {
                atom_comments(theme, &reads, &request, title, &comments.list, last)
            }
            (Format::Rss2, Some(comments)) => rss2_comments(
                theme,
                &reads,
                &request,
                title,
                comments.single,
                &comments.list,
                last,
            ),
            (Format::Atom, None) => atom(theme, &reads, &request, title, last, icon.as_deref()),
            (Format::Rss2, None) => rss2(theme, &reads, &request, title, last, icon.as_deref()),
            (Format::Rdf, _) => rdf(theme, &reads, &request, title, last),
            // An invalid feed was refused above.
            (Format::Rss092 | Format::Invalid, _) => rss092(theme, &reads, &request, title, last),
        };
        let extensions_read = asked.map_or(Ok(()), |asked| asked.finish());
        reads
            .finish()
            .and(extensions_read)
            .and(icon_read)
            .map(|()| made)
    }))
    .await;
    let status = if feed.not_found {
        StatusCode::NOT_FOUND
    } else {
        StatusCode::OK
    };
    response(finished(&site, body), status, content_type, cache)
}

/// The feed as the response, or the 500 page when rendering failed.
fn response(
    made: Result<Vec<u8>, Rendered>,
    status: StatusCode,
    content_type: String,
    cache: [(HeaderName, String); 2],
) -> Response {
    match made {
        Ok(feed) => (status, [(header::CONTENT_TYPE, content_type)], cache, feed).into_response(),
        Err(error) => html(error),
    }
}

/// The `Last-Modified` of a feed: the latest post's time, or `now` on a
/// site without posts.
fn last_modified(last: Option<&str>, now: i64) -> String {
    let format = "D, d M Y H:i:s";
    let time = match last {
        Some(last) => date::format(format, last, Zone::Utc),
        None => date::format_unix(format, now, Zone::Utc),
    };
    format!("{time} GMT")
}

/// Whether the client's `If-Modified-Since` and `If-None-Match` show it
/// has this version, as `WP::send_headers()` decides: both must agree when
/// both are sent, either will do otherwise.
fn not_modified(headers: &HeaderMap, last_modified: &str, etag: &str) -> bool {
    let header = |name| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map_or("", str::trim)
    };
    let (client_modified, client_etag) = (
        header(header::IF_MODIFIED_SINCE),
        header(header::IF_NONE_MATCH),
    );
    let since = http_date(client_modified).unwrap_or(0);
    let fresh = http_date(last_modified).is_some_and(|ours| since >= ours);
    let same = client_etag == etag;
    if !client_modified.is_empty() && !client_etag.is_empty() {
        fresh && same
    } else {
        fresh || same
    }
}

/// The longest HTTP date accepted in `If-Modified-Since`.
const MAX_HTTP_DATE: usize = 64;

/// Whether `word` is an English weekday name or its three-letter form,
/// with or without a trailing comma, in any ASCII case.
fn is_weekday(word: &str) -> bool {
    let word = word.strip_suffix(',').unwrap_or(word);
    date::DAYS.iter().any(|day| {
        day.eq_ignore_ascii_case(word)
            || word.len() == 3
                && day
                    .as_bytes()
                    .iter()
                    .zip(word.as_bytes())
                    .all(|(a, b)| a.eq_ignore_ascii_case(b))
    })
}

/// The zone suffix `date::strtotime()` reads for an HTTP date's zone:
/// `GMT` or `UTC` in any case, or a valid numeric offset (`+0000`,
/// `-0500`, `+05:30`).
fn zone_suffix(zone: &str) -> Option<&str> {
    if zone.eq_ignore_ascii_case("GMT") || zone.eq_ignore_ascii_case("UTC") {
        return Some("");
    }
    let (hours, minutes) = match zone.as_bytes() {
        [b'+' | b'-', h1, h2, m1, m2] | [b'+' | b'-', h1, h2, b':', m1, m2] => {
            ([*h1, *h2], [*m1, *m2])
        }
        _ => return None,
    };
    let two = |[a, b]: [u8; 2]| {
        (a.is_ascii_digit() && b.is_ascii_digit()).then(|| (a - b'0') * 10 + (b - b'0'))
    };
    (two(hours)? < 24 && two(minutes)? < 60).then_some(zone)
}

/// `strtotime()` for an HTTP date (RFC 1123, RFC 850 or asctime), in any
/// case, with `GMT`, `UTC` or a numeric offset (`+0000`).
fn http_date(text: &str) -> Option<i64> {
    if text.len() > MAX_HTTP_DATE {
        return None;
    }
    let mut parts = text.split_ascii_whitespace();
    let tokens = std::array::from_fn::<_, 6, _>(|_| parts.next());
    if parts.next().is_some() {
        return None;
    }
    let (year, month, day, time, zone) = match tokens {
        [Some(w), Some(d), Some(m), Some(y), Some(t), Some(z)] if is_weekday(w) => {
            (y.to_string(), m, d, t, Some(z))
        }
        [Some(w), Some(m), Some(d), Some(t), Some(y), None] if is_weekday(w) => {
            (y.to_string(), m, d, t, None)
        }
        [Some(d), Some(m), Some(y), Some(t), Some(z), None] => (y.to_string(), m, d, t, Some(z)),
        [Some(w), Some(dated), Some(t), Some(z), None, None] if is_weekday(w) => {
            let (d, rest) = dated.split_once('-')?;
            let (m, y) = rest.split_once('-')?;
            let year = match y.as_bytes() {
                [a, b] if a.is_ascii_digit() && b.is_ascii_digit() => {
                    let n = u32::from(a - b'0') * 10 + u32::from(b - b'0');
                    let full = if n < 70 { 2000 + n } else { 1900 + n };
                    full.to_string()
                }
                [_, _, _, _] => y.to_string(),
                _ => return None,
            };
            (year, m, d, t, Some(z))
        }
        _ => return None,
    };
    let zone = match zone {
        Some(zone) => zone_suffix(zone)?,
        None => "",
    };
    let [_, _, b':', _, _, b':', _, _] = time.as_bytes() else {
        return None;
    };
    let month = MONTHS.iter().position(|m| m.eq_ignore_ascii_case(month))? + 1;
    date::strtotime(&format!("{year}-{month:02}-{day:0>2} {time}{zone}"))
}

#[cfg(test)]
mod tests;
