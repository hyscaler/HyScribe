//! `export_wp()`: the posts PHP's SELECT answers, its terms in its own
//! order and its authors in first-occurrence order, read on a blocking
//! thread the way the admin's other screens read, the file sent as its
//! batches of posts are read, and the file's name.

use std::collections::{HashSet, VecDeque};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use hyscribe_phpser::Value;
use hyscribe_render::export::{self, Export};
use tokio::runtime::Handle;

use axum::body::Bytes;
use hyper::body::Frame;
use hyscribe_db::DbError;

use crate::Site;
use crate::reads::Reads;

/// What to export, the fields of `export_wp()`'s arguments that matter
/// without a plugin registered: which content, and the filters.
#[derive(Debug)]
pub(crate) struct Args<'a> {
    /// `content`: `all`, `post`, `page` or a post type of its own.
    pub content: &'a str,
    /// `status`, a post's status; taken off for other content than the
    /// posts' and pages', as PHP does.
    pub status: Option<&'a str>,
    /// `author`, a user id; only posts, pages and attachments are
    /// filtered by it.
    pub author: Option<u64>,
    /// `category`, a category's `term_id`; only posts are filtered by it,
    /// and an id that is no category filters nothing.
    pub category: Option<u64>,
    /// `start_date`: posts dated from that day on.
    pub start_date: Option<&'a str>,
    /// `end_date`: posts dated before the day a month after the one it
    /// names.
    pub end_date: Option<&'a str>,
}

impl<'a> Args<'a> {
    /// The arguments for `content` and no filter.
    pub(crate) fn of(content: &'a str) -> Args<'a> {
        Args {
            content,
            status: None,
            author: None,
            category: None,
            start_date: None,
            end_date: None,
        }
    }
}

/// The post types registered with `can_export` on, which is all of
/// core's own but the revisions, changesets, oEmbed caches and requests.
const EXPORTABLE: &[&str] = &[
    "post",
    "page",
    "attachment",
    "nav_menu_item",
    "custom_css",
    "wp_block",
    "wp_template",
    "wp_template_part",
    "wp_global_styles",
    "wp_navigation",
    "wp_font_family",
    "wp_font_face",
];

/// The post types core registers with `can_export` off: they exist, but
/// asking for one exports the posts instead.
const NOT_EXPORTABLE: &[&str] = &[
    "revision",
    "customize_changeset",
    "oembed_cache",
    "user_request",
];

/// A post type an extension registered: `can_export` is on unless the
/// arguments turn it off.
fn can_export(args: &Value) -> bool {
    args.as_array()
        .unwrap_or_default()
        .iter()
        .find(|(key, _)| key.to_php_string() == b"can_export")
        .is_none_or(|(_, value)| *value == Value::Null || !value.is_empty())
}

/// What `export_wp()` exports for `content` and the post types extensions
/// registered (`registered`, with their arguments): a type that exists but
/// cannot be exported is exported as the posts; a name that is no type, and
/// `all`, export every type that can be, an extension's after core's.
fn export_types<'a>(
    content: &'a str,
    registered: &'a [(String, Value)],
) -> (&'a str, Vec<&'a str>) {
    let own = |name: &str| registered.iter().find(|(own, _)| own == name);
    let mut exportable: Vec<&str> = EXPORTABLE.to_vec();
    exportable.extend(
        registered
            .iter()
            .filter(|(_, args)| can_export(args))
            .map(|(name, _)| name.as_str()),
    );
    let content = if NOT_EXPORTABLE.contains(&content)
        || own(content).is_some_and(|(_, args)| !can_export(args))
    {
        "post"
    } else {
        content
    };
    let single = content != "all" && exportable.contains(&content);
    let types = if single { vec![content] } else { exportable };
    (content, types)
}

/// `get_object_taxonomies( $post_type )`: core's for its own types, and
/// the taxonomies extensions registered for theirs.
fn object_taxonomies<'a>(
    post_type: &str,
    registered: &'a [hyscribe_ext::Taxonomy],
) -> Vec<&'a str> {
    let core: &[&str] = match post_type {
        "post" => &["category", "post_tag", "post_format"],
        "nav_menu_item" => &["nav_menu"],
        "wp_block" => &["wp_pattern_category"],
        "wp_template" | "wp_global_styles" => &["wp_theme"],
        "wp_template_part" => &["wp_theme", "wp_template_part_area"],
        _ => &[],
    };
    let own = registered
        .iter()
        .filter(|taxonomy| taxonomy.object_types.iter().any(|t| t == post_type))
        .map(|taxonomy| taxonomy.name.as_str());
    core.iter().copied().chain(own).collect()
}

/// PHP's truthiness of a request's text: not empty and not `0`.
fn truthy(value: &str) -> bool {
    !matches!(value, "" | "0")
}

/// The days since 1970-01-01 of a civil date, a day past the month's end
/// rolling into the next as `strtotime()` rolls it.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + days - 719_468
}

/// `strtotime()` of what the export form sends, `YYYY-MM` or `YYYY-MM-DD`,
/// as a civil date; none for any other text, which PHP may read in other
/// ways.
fn civil(text: &str) -> Option<(i64, i64, i64)> {
    let mut parts = text.trim().split('-');
    let number = |part: Option<&str>, longest: usize| -> Option<i64> {
        let part = part?;
        (!part.is_empty() && part.len() <= longest && part.bytes().all(|b| b.is_ascii_digit()))
            .then(|| part.parse().ok())
            .flatten()
    };
    let year = number(parts.next().filter(|part| part.len() == 4), 4)?;
    // `strtotime()` reads month 0 as the December before and day 0 as the
    // last day of the month before, so both stay in the range.
    let month = number(parts.next(), 2).filter(|month| (0..=12).contains(month))?;
    let day = match parts.next() {
        Some(part) => number(Some(part), 2).filter(|day| (0..=31).contains(day))?,
        None => 1,
    };
    parts.next().is_none().then_some((year, month, day))
}

/// `gmdate( 'Y-m-d', strtotime( $text ) )`, or with `months_on` the same of
/// `strtotime( '+1 month', strtotime( $text ) )`; a text `strtotime()`
/// does not read is `false` there, the epoch.
fn day(text: &str, month_on: bool) -> String {
    let days = match civil(text) {
        Some((year, month, day)) => {
            let (year, month) = if month == 0 {
                (year - 1, 12)
            } else {
                (year, month)
            };
            let days = days_from_civil(year, month, day);
            if month_on {
                // A month on from the real date, a zero day or month already
                // settled: April 30th and not "May 0th" gives May 30th.
                let (year, month, day) = civil_from_days(days);
                let (year, month) = if month == 12 {
                    (year + 1, 1)
                } else {
                    (year, month + 1)
                };
                days_from_civil(year, month, day)
            } else {
                days
            }
        }
        None if month_on => days_from_civil(1970, 2, 1),
        None => 0,
    };
    hyscribe_render::date::format_unix("Y-m-d", days * 86_400, hyscribe_render::date::Zone::Utc)
}

/// The civil date of the days since 1970-01-01, the inverse of
/// [`days_from_civil`].
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days - era * 146_097;
    let year_of_era = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * of_year + 2) / 153;
    let day = of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// The download's name, `sanitize_key( get_bloginfo( 'name' ) )` and a dot,
/// `WordPress.`, today's date and `.xml`; the key keeps only lower case
/// letters, digits, dashes and underscores, so the name is safe in a header.
pub(crate) fn file_name(site: &Site, handle: &Handle, now: i64) -> String {
    let reads = Reads::new(site, handle.clone());
    let name = reads.wait(site.db.option("blogname")).unwrap_or_default();
    let mut key = hyscribe_kses::sanitize_key(&name);
    if !key.is_empty() {
        key.push('.');
    }
    let date = hyscribe_render::date::format_unix("Y-m-d", now, hyscribe_render::date::Zone::Utc);
    format!("{key}WordPress.{date}.xml")
}

/// What the running extensions registered that the export reads: their
/// post types with their arguments, and their taxonomies.
#[derive(Debug, Default)]
pub(crate) struct Registered {
    pub post_types: Vec<(String, Value)>,
    pub taxonomies: Vec<hyscribe_ext::Taxonomy>,
}

/// A download's file: its start, read whole before the first byte is
/// sent, and the posts still to read.
pub(crate) struct Download {
    /// The channel up to its first item.
    pub head: Vec<u8>,
    pub posts: Posts,
}

/// The posts of a download not sent yet, read twenty at a time as PHP
/// reads them, so what is held is one batch's items, not the file.
pub(crate) struct Posts {
    ids: VecDeque<u64>,
    sticky: Vec<u64>,
    taxonomies: Vec<hyscribe_ext::Taxonomy>,
    /// The file's end was sent.
    ended: bool,
}

impl Posts {
    /// Whether the file's end was given.
    #[cfg(test)]
    pub(crate) fn ended(&self) -> bool {
        self.ended
    }

    /// The items of the next twenty posts, with the file's end after the
    /// last. A database error in any read is the answer, not items without
    /// their rows.
    pub(crate) fn batch(&mut self, site: &Site, handle: &Handle) -> Result<Vec<u8>, DbError> {
        let batch: Vec<u64> = self.ids.drain(..self.ids.len().min(20)).collect();
        let reads = Reads::new(site, handle.clone());
        let mut out = Vec::new();
        for post in reads.wait(site.db.export_posts(&batch)) {
            export::wxr_item(&mut out, &post_item(&reads, site, post, self));
        }
        self.ended = self.ids.is_empty();
        if self.ended {
            out.extend_from_slice(export::wxr_end());
        }
        reads.finish().map(|()| out)
    }
}

/// The start of the file `export_wp()` echoes, with the site's name,
/// description and charset, the `locale` as its language, its clock as
/// the export's moment, and `icon` as `rss2_site_icon()`'s image, and the
/// posts to follow. A database error in any read is the answer, not a
/// file without its rows.
pub(crate) fn start(
    site: &Site,
    handle: &Handle,
    args: &Args,
    (locale, icon): (&[u8], Option<export::Icon>),
    registered: Registered,
) -> Result<Download, DbError> {
    let reads = Reads::new(site, handle.clone());
    let option = |name: &str| {
        String::from_utf8_lossy(&reads.wait(site.db.option(name)).unwrap_or_default()).into_owned()
    };
    let site_out = export::Site {
        name: option("blogname").into_bytes(),
        description: option("blogdescription").into_bytes(),
        url: site.home.as_bytes().to_vec(),
        language: locale
            .iter()
            .map(|b| if *b == b'_' { b'-' } else { *b })
            .collect(),
        charset: option("blog_charset").into_bytes(),
        now: utc_now(),
        icon,
    };
    let (content, types) = export_types(args.content, &registered.post_types);
    let status = args
        .status
        .filter(|status| truthy(status) && matches!(content, "post" | "page"));
    let filtered = matches!(content, "post" | "page" | "attachment");
    let author = args.author.filter(|_| filtered);
    // The screen sends dates for a post, page or attachment export alone.
    let start = args
        .start_date
        .filter(|date| truthy(date))
        .map(|date| day(date, false));
    let end = args
        .end_date
        .filter(|date| truthy(date))
        .map(|date| day(date, true));
    // `term_exists( $id, 'category' )`: a category that does not exist
    // filters nothing.
    let category = match args.category.filter(|_| content == "post") {
        Some(id) => reads.wait(site.db.term(id, "category")),
        None => None,
    };
    let relationship = match &category {
        Some(term) => reads.wait(site.db.category_taxonomy_id(term.id)),
        None => None,
    };
    let ids = reads.wait(site.db.export_ids(
        &types,
        status,
        author,
        start.as_deref(),
        end.as_deref(),
        relationship,
    ));
    let ids = if matches!(content, "all" | "attachment") {
        ids
    } else {
        let mut extra = Vec::new();
        for batch in ids.chunks(20) {
            extra.extend(reads.wait(site.db.export_attachment_ids(batch)));
            extra.extend(reads.wait(site.db.export_thumbnail_ids(batch)));
        }
        let mut seen = HashSet::new();
        ids.into_iter()
            .chain(extra)
            .filter(|id| seen.insert(*id))
            .collect()
    };
    let mut authors: Vec<export::Author> = Vec::new();
    let mut seen_authors: HashSet<u64> = HashSet::new();
    let batches: Vec<&[u64]> = if ids.is_empty() {
        vec![<&[u64]>::default()]
    } else {
        ids.chunks(20).collect()
    };
    for batch in batches {
        for author in reads.wait(site.db.export_authors(batch)) {
            if !seen_authors.insert(author) {
                continue;
            }
            if let Some(user) = reads.wait(site.db.user(author)) {
                authors.push(export::Author {
                    id: user.id,
                    login: user.login,
                    email: user.email,
                    display_name: user.display_name,
                    first_name: user.first_name,
                    last_name: user.last_name,
                });
            }
        }
    }
    let mut terms_out = Vec::new();
    let mut categories = Vec::new();
    let mut tags = Vec::new();
    let mut menus = Vec::new();
    if let Some(term) = category {
        categories.push(term_block(&reads, &site.db, "category".into(), term, true));
    } else if content == "all" {
        let of = |taxonomies: &[&str], meta: bool| -> Vec<export::Term> {
            reads
                .wait(site.db.export_terms(taxonomies))
                .into_iter()
                .map(|(taxonomy, term)| term_block(&reads, &site.db, taxonomy, term, meta))
                .collect()
        };
        categories = of(&["category"], true);
        tags = of(&["post_tag"], true);
        // `get_terms()` of the taxonomies not built in, which with none
        // registered asks for every taxonomy's terms.
        let custom: Vec<&str> = registered
            .taxonomies
            .iter()
            .map(|taxonomy| taxonomy.name.as_str())
            .collect();
        terms_out = of(&custom, true);
        menus = of(&["nav_menu"], false);
        parents_first(&mut categories);
        parents_first(&mut terms_out);
    }
    let sticky = reads
        .wait(site.db.option("sticky_posts"))
        .and_then(|stored| hyscribe_phpser::unserialize(&stored))
        .map_or_else(Vec::new, |value| {
            value
                .as_array()
                .unwrap_or_default()
                .iter()
                .map(|(_, id)| id.to_int().unsigned_abs())
                .collect()
        });
    let head = export::wxr_start(&Export {
        site: site_out,
        authors,
        categories,
        tags,
        terms: terms_out,
        nav_menus: menus,
        posts: Vec::new(),
    });
    let posts = Posts {
        ids: ids.into(),
        sticky,
        taxonomies: registered.taxonomies,
        ended: false,
    };
    reads.finish().map(|()| Download { head, posts })
}

/// The longest the reads of one batch of the file are waited for.
const READ_TIME: std::time::Duration = std::time::Duration::from_secs(30);

/// A download's body: its start, then each batch of items, read on a
/// blocking thread as the client takes the batch before. A read that fails
/// or takes longer than [`READ_TIME`] ends the body with an error before
/// the file's end, which cuts the connection, so the browser reports a
/// failed download rather than keeping a short file that looks whole.
pub(crate) struct Streamed {
    site: Arc<Site>,
    handle: Handle,
    head: Option<Vec<u8>>,
    /// The posts to read; taken while a batch is read and after the end.
    posts: Option<Posts>,
    pending: Option<tokio::task::JoinHandle<Option<Batch>>>,
}

/// The posts left after a batch, and what reading it answered.
type Batch = (Posts, Result<Vec<u8>, DbError>);

impl Streamed {
    pub(crate) fn new(site: Arc<Site>, handle: Handle, download: Download) -> Streamed {
        Streamed {
            site,
            handle,
            head: Some(download.head),
            posts: Some(download.posts),
            pending: None,
        }
    }
}

impl hyper::body::Body for Streamed {
    type Data = Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, std::io::Error>>> {
        let this = self.get_mut();
        if let Some(head) = this.head.take() {
            return Poll::Ready(Some(Ok(Frame::data(Bytes::from(head)))));
        }
        let mut pending = match this.pending.take() {
            Some(pending) => pending,
            None => {
                let Some(mut posts) = this.posts.take().filter(|posts| !posts.ended) else {
                    return Poll::Ready(None);
                };
                let (site, handle) = (Arc::clone(&this.site), this.handle.clone());
                tokio::spawn(async move {
                    let read = tokio::task::spawn_blocking(move || {
                        let next = posts.batch(&site, &handle);
                        (posts, next)
                    });
                    tokio::time::timeout(READ_TIME, read)
                        .await
                        .ok()
                        .and_then(Result::ok)
                })
            }
        };
        let Poll::Ready(read) = std::future::Future::poll(Pin::new(&mut pending), cx) else {
            this.pending = Some(pending);
            return Poll::Pending;
        };
        Poll::Ready(Some(match read {
            Ok(Some((posts, Ok(bytes)))) => {
                this.posts = Some(posts);
                Ok(Frame::data(Bytes::from(bytes)))
            }
            _ => Err(std::io::Error::other("the export could not be read")),
        }))
    }
}

/// A term's block, with its meta when `meta` asks for it.
fn term_block(
    reads: &Reads<'_>,
    db: &hyscribe_db::Db,
    taxonomy: String,
    term: hyscribe_model::Term,
    meta: bool,
) -> export::Term {
    export::Term {
        id: term.id,
        taxonomy: taxonomy.into_bytes(),
        slug: term.slug,
        name: term.name,
        description: term.description,
        parent: term.parent,
        meta: if meta {
            reads
                .wait(db.term_meta(term.id))
                .into_iter()
                .map(|(key, value)| export::Meta { key, value })
                .collect()
        } else {
            Vec::new()
        },
    }
}

/// PHP's loop over the terms: each one waits at the back of the queue
/// until its parent is in the list, so no child comes before its parent
/// and the rest keep the order first given. PHP loops forever on a parent
/// that is not there; the terms left when a full round adds none are
/// appended as they stand.
fn parents_first(terms: &mut Vec<export::Term>) {
    let mut queue: std::collections::VecDeque<export::Term> =
        std::mem::take(terms).into_iter().collect();
    let mut seen: HashSet<u64> = HashSet::new();
    let mut waiting = 0;
    while let Some(term) = queue.pop_front() {
        if term.parent == 0 || seen.contains(&term.parent) {
            seen.insert(term.id);
            terms.push(term);
            waiting = 0;
        } else if waiting > queue.len() {
            terms.push(term);
            terms.extend(queue.drain(..));
        } else {
            waiting += 1;
            queue.push_back(term);
        }
    }
}

/// One post's `<item>`, with its meta, terms and comments.
fn post_item(
    reads: &Reads<'_>,
    site: &Site,
    post: hyscribe_model::Post,
    posts: &Posts,
) -> export::Post {
    let is_attachment = post.post_type == "attachment";
    let author = reads
        .wait(site.db.user(post.author))
        .map_or_else(Vec::new, |user| user.login);
    let terms = reads
        .wait(site.db.export_post_terms(
            post.id,
            &object_taxonomies(&post.post_type, &posts.taxonomies),
        ))
        .into_iter()
        .map(|(taxonomy, term)| export::PostTerm {
            taxonomy: taxonomy.into_bytes(),
            slug: term.slug,
            name: term.name,
        })
        .collect();
    let comments = reads
        .wait(site.db.export_comments(post.id))
        .into_iter()
        .map(|(comment, approved)| {
            let meta = reads
                .wait(site.db.export_comment_meta(comment.id))
                .into_iter()
                .map(|(key, value)| export::Meta { key, value })
                .collect();
            export::Comment {
                id: comment.id,
                author: comment.author,
                author_email: comment.author_email,
                author_url: comment.author_url,
                author_ip: comment.author_ip,
                date: comment.date.into_bytes(),
                date_gmt: comment.date_gmt.into_bytes(),
                content: comment.content,
                approved,
                comment_type: comment.comment_type,
                parent: comment.parent,
                user_id: comment.user_id,
                meta,
            }
        })
        .collect();
    let link = hyscribe_render::permalinks::permalink(reads, &post);
    let attachment_url = if is_attachment {
        hyscribe_render::attachment::attachment_url(reads, post.id).unwrap_or_default()
    } else {
        Vec::new()
    };
    export::Post {
        id: post.id,
        parent: post.parent,
        menu_order: post.menu_order,
        title: post.title,
        content: post.content,
        excerpt: post.excerpt,
        date: post.date.clone(),
        date_gmt: post.date_gmt,
        modified: post.modified.into_bytes(),
        modified_gmt: post.modified_gmt.into_bytes(),
        comment_status: post.comment_status.into_bytes(),
        ping_status: post.ping_status.into_bytes(),
        name: post.name,
        status: post.status.into_bytes(),
        post_type: post.post_type.into_bytes(),
        password: post.password,
        link,
        guid: post.guid,
        author_login: author,
        sticky: posts.sticky.contains(&post.id),
        attachment_url,
        terms,
        meta: reads
            .wait(site.db.posts_meta(&[post.id]))
            .into_iter()
            .map(|(_, key, value)| export::Meta { key, value })
            .collect(),
        comments,
    }
}

/// `current_time( 'mysql', true )`: the clock's `Y-m-d H:i:s` in UTC,
/// the moment PHP stamps the export with.
fn utc_now() -> String {
    hyscribe_render::date::format_unix(
        "Y-m-d H:i:s",
        crate::now(),
        hyscribe_render::date::Zone::Utc,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `gmdate( 'Y-m-d', strtotime( ... ) )` of what the form sends, and a
    /// month on from it for the end date.
    #[test]
    fn days_as_php_reads_them() {
        assert_eq!(day("2020-05", false), "2020-05-01");
        assert_eq!(day("2020-05", true), "2020-06-01");
        assert_eq!(day("2020-12", true), "2021-01-01");
        assert_eq!(day("2020-05-17", false), "2020-05-17");
        assert_eq!(day(" 2020-5-7 ", false), "2020-05-07");
        assert_eq!(
            day("2020-01-31", true),
            "2020-03-02",
            "a month on from the 31st rolls over"
        );
        assert_eq!(day("2021-01-31", true), "2021-03-03");
        assert_eq!(day("2020-12-31", true), "2021-01-31");
        // The zeros `strtotime()` reads as the day or month before.
        assert_eq!(day("2020-05-00", false), "2020-04-30");
        assert_eq!(day("2020-05-00", true), "2020-05-30");
        assert_eq!(day("2020-00-10", false), "2019-12-10");
        assert_eq!(day("2020-00-10", true), "2020-01-10");
        assert_eq!(day("2020-00-00", false), "2019-11-30");
        assert_eq!(day("2020-00-00", true), "2019-12-30");
        assert_eq!(day("2020-00", false), "2019-12-01");
        assert_eq!(day("2020-00", true), "2020-01-01");
        assert_eq!(day("2020-12-00", true), "2020-12-30");
        assert_eq!(day("2020-02-30", false), "2020-03-01");
        assert_eq!(day("2020-02-30", true), "2020-04-01");
        for unread in [
            "",
            "junk",
            "2020",
            "20-05",
            "2020-13",
            "2020-05-32",
            "2020-05-1-1",
            "2020--5",
            "2020-123",
        ] {
            assert_eq!(day(unread, false), "1970-01-01", "{unread}");
            assert_eq!(day(unread, true), "1970-02-01", "{unread}");
        }
    }

    /// `civil_from_days` undoes `days_from_civil` over the whole range of
    /// the export form's years, and knows the dates around the epoch.
    #[test]
    fn civil_dates_round_trip() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert_eq!(civil_from_days(59), (1970, 3, 1));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        assert_eq!(civil_from_days(11_017), (2000, 3, 1));
        assert_eq!(civil_from_days(-719_468), (0, 3, 1));
        for days in -800_000..=3_000_000 {
            let (year, month, day) = civil_from_days(days);
            assert!(
                (1..=12).contains(&month) && (1..=31).contains(&day),
                "{days}"
            );
            assert_eq!(days_from_civil(year, month, day), days, "{days}");
        }
        for (year, month, day) in [(2024, 2, 29), (1900, 3, 1), (2100, 1, 1), (2020, 12, 31)] {
            let days = days_from_civil(year, month, day);
            assert_eq!(civil_from_days(days), (year, month, day));
        }
    }

    /// A number of the date text is its digits alone, no longer than its
    /// field, and not empty.
    #[test]
    fn civil_numbers_are_short_digits() {
        assert_eq!(civil("2020-05-17"), Some((2020, 5, 17)));
        assert_eq!(civil("2020-12"), Some((2020, 12, 1)));
        for unread in [
            "2020-005",
            "2020-0005",
            "2020-05-017",
            "2020-1x",
            "2020-05-x1",
            "2020-",
            "2020-05-",
            "2020-+5",
            "2020-05-+1",
        ] {
            assert_eq!(civil(unread), None, "{unread}");
        }
    }

    /// The export's moment is `Y-m-d H:i:s` of the clock.
    #[test]
    fn the_moment_of_the_export() {
        let now = utc_now();
        let bytes = now.as_bytes();
        assert_eq!(bytes.len(), 19, "{now}");
        for (at, byte) in bytes.iter().enumerate() {
            let expected = match at {
                4 | 7 => b'-',
                10 => b' ',
                13 | 16 => b':',
                _ => 0,
            };
            if expected == 0 {
                assert!(byte.is_ascii_digit(), "{now}");
            } else {
                assert_eq!(*byte, expected, "{now}");
            }
        }
        assert!(now.starts_with("20"), "{now}");
    }

    /// The types a download exports: core's and the extensions', one type
    /// alone, a type that cannot be exported as the posts, a name that is
    /// no type as every type.
    #[test]
    fn extension_types_are_exported() {
        let args = |can_export: Option<bool>| match can_export {
            None => Value::Array(Vec::new()),
            Some(on) => Value::Array(vec![(
                hyscribe_phpser::Key::String(b"can_export".to_vec()),
                Value::Bool(on),
            )]),
        };
        let registered = vec![
            ("ext_item".to_string(), args(None)),
            ("ext_off".to_string(), args(Some(false))),
            ("ext_on".to_string(), args(Some(true))),
        ];
        assert_eq!(
            export_types("ext_item", &registered),
            ("ext_item", vec!["ext_item"])
        );
        assert_eq!(export_types("ext_on", &registered).1, ["ext_on"]);
        assert_eq!(export_types("ext_off", &registered), ("post", vec!["post"]));
        assert_eq!(
            export_types("revision", &registered),
            ("post", vec!["post"])
        );
        let every = export_types("all", &registered).1;
        assert_eq!(every.len(), EXPORTABLE.len() + 2);
        assert!(every.contains(&"ext_item") && every.contains(&"ext_on"));
        assert!(!every.contains(&"ext_off"));
        assert_eq!(export_types("nothing", &registered), ("nothing", every));
        assert_eq!(export_types("all", &[]).1, EXPORTABLE);
        assert_eq!(export_types("ext_item", &[]).1, EXPORTABLE);
    }

    /// No term comes before its parent, and the rest keep their order;
    /// a parent that is not in the list does not hold the loop.
    #[test]
    fn parents_come_first() {
        let term = |id, parent| export::Term {
            id,
            parent,
            ..Default::default()
        };
        // The loop runs on a thread of its own so a loop that never ends
        // fails the test instead of holding it.
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut terms = vec![term(3, 2), term(2, 1), term(1, 0), term(4, 0)];
            parents_first(&mut terms);
            let mut orphans = vec![term(5, 99), term(6, 0), term(7, 98)];
            parents_first(&mut orphans);
            let mut none = Vec::new();
            parents_first(&mut none);
            let ids = |terms: &[export::Term]| terms.iter().map(|t| t.id).collect::<Vec<_>>();
            let _ = sender.send((ids(&terms), ids(&orphans), none.is_empty()));
        });
        let (terms, orphans, none) = receiver
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("the loop ends");
        assert_eq!(terms, [1, 4, 2, 3]);
        assert_eq!(orphans, [6, 7, 5]);
        assert!(none);
    }

    /// PHP's truthiness of a request's text.
    #[test]
    fn truthy_text() {
        assert!(!truthy(""));
        assert!(!truthy("0"));
        assert!(truthy("00"));
        assert!(truthy("draft"));
    }

    /// Terms of two taxonomies come out under their own, an extension's
    /// under the types it registered them for.
    #[test]
    fn taxonomies_of_types() {
        let of = |post_type| object_taxonomies(post_type, &[]);
        assert_eq!(of("post"), ["category", "post_tag", "post_format"]);
        assert_eq!(of("nav_menu_item"), ["nav_menu"]);
        assert_eq!(of("wp_block"), ["wp_pattern_category"]);
        assert_eq!(of("wp_template"), ["wp_theme"]);
        assert_eq!(of("wp_global_styles"), ["wp_theme"]);
        assert_eq!(
            of("wp_template_part"),
            ["wp_theme", "wp_template_part_area"]
        );
        assert!(of("page").is_empty());
        let taxonomy = |name: &str, types: &[&str]| hyscribe_ext::Taxonomy {
            name: name.into(),
            object_types: types.iter().map(|t| (*t).to_string()).collect(),
            args: Value::Null,
        };
        let registered = [
            taxonomy("ext_kind", &["ext_item"]),
            taxonomy("ext_size", &["ext_note", "ext_item"]),
            taxonomy("ext_mood", &["ext_note"]),
        ];
        assert_eq!(
            object_taxonomies("ext_item", &registered),
            ["ext_kind", "ext_size"]
        );
        assert!(object_taxonomies("ext_other", &registered).is_empty());
    }
}
