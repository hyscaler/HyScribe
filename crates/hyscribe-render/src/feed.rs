// SPDX-License-Identifier: AGPL-3.0-or-later

//! The RSS2 feeds of the main query's posts and of comments, as
//! `feed-rss2.php` and `feed-rss2-comments.php` print them, with the
//! templates' whitespace.
//!
//! The generator names HyScribe, as the page head does. Not ported
//! yet: the Atom, RDF and RSS 0.92 feeds, comment feeds of searches and
//! archives, comment links to a later comment page, `wp_staticize_emoji()` and
//! oEmbed in feed content.

use std::sync::OnceLock;

use hyscribe_kses::{esc_attr, esc_html, esc_url, strip_tags};
use hyscribe_model::{Comment, Post};
use hyscribe_phpser::{Value, is_empty_string, php_trim};

use crate::content::password_form;
use crate::core_blocks::{
    Context, comment_author, comment_author_url, comment_link, comment_text, comments_open,
};
use crate::date::{self, Zone};
use crate::discussion::{comments_hash, comments_number};
use crate::formatting::{contains, convert_chars, ent2ncr, html_entity_decode};
use crate::global::{publishing, with_post};
use crate::link::host;
use crate::permalinks;
use crate::post::{get_the_guid, the_title};
use crate::site::{Request, Site};
use crate::template::{Renderer, replace};
use crate::theme::Theme;

mod namespaces;

/// `feed-rss2.php` for the main query's posts. `title` is
/// `wp_get_document_title()`; `last_modified` is
/// `get_lastpostmodified( 'GMT' )`, the build date of a feed without
/// posts; `icon` is `get_site_icon_url( 32 )`, which `rss2_site_icon()`
/// prints as the channel's image.
pub fn rss2(
    theme: &Theme,
    site: &dyn Site,
    request: &Request,
    title: &[u8],
    last_modified: Option<&str>,
    icon: Option<&[u8]>,
) -> Vec<u8> {
    let option = |name| site.option(name).unwrap_or_default();
    let charset = option("blog_charset");
    let built = build_date(request, &[], last_modified, "r");
    let mut out = [
        b"<?xml version=\"1.0\" encoding=\"".as_slice(),
        &charset,
        b"\"?><rss version=\"2.0\"\n\t",
        &namespaces::print(site.hooks(), "rss2"),
        b">\n\n<channel>\n\t<title>",
        title,
        b"</title>\n\t<atom:link href=\"",
        &esc_url(&self_link(site, request)),
        b"\" rel=\"self\" type=\"application/rss+xml\" />\n\t<link>",
        &bloginfo_rss(&site.home_url()),
        b"</link>\n\t<description>",
        &bloginfo_rss(&option("blogdescription")),
        b"</description>\n\t<lastBuildDate>",
        built.as_bytes(),
        b"</lastBuildDate>\n\t<language>en-US</language>\n\
          \t<sy:updatePeriod>\n\thourly\t</sy:updatePeriod>\n\
          \t<sy:updateFrequency>\n\t1\t</sy:updateFrequency>\n\t",
        GENERATOR,
        b"\n",
    ]
    .concat();
    if let Some(icon) = icon {
        out.extend(site_icon(site, title, icon));
    }
    let request = &in_feed(request);
    let mut renderer = Renderer::new(theme, site, request);
    for post in &request.posts {
        out.extend(in_loop(&mut renderer, post, |renderer| {
            item(renderer, post)
        }));
    }
    out.extend_from_slice(b"</channel>\n</rss>\n");
    out
}

/// `rss2_site_icon()`'s `<image>` for the icon at `url`, titled with the
/// feed's title, else the site's name.
fn site_icon(site: &dyn Site, title: &[u8], url: &[u8]) -> Vec<u8> {
    let name = bloginfo(&site.option("blogname").unwrap_or_default());
    let title = if is_empty_string(title) { &name } else { title };
    [
        b"\n<image>\n\t<url>".as_slice(),
        &convert_chars(url),
        b"</url>\n\t<title>",
        title,
        b"</title>\n\t<link>",
        &bloginfo(&site.home_url()),
        b"</link>\n\t<width>32</width>\n\t<height>32</height>\n</image> \n",
    ]
    .concat()
}

/// `run` with `post` the loop's global post, as `the_post()` sets it.
fn in_loop<T>(
    renderer: &mut Renderer<'_>,
    post: &Post,
    run: impl FnOnce(&mut Renderer<'_>) -> T,
) -> T {
    renderer.context.post_id = Some(post.id);
    let global = renderer.global();
    publishing(global, || run(renderer))
}

/// The request as `is_feed()`, in which posts show in full.
fn in_feed(request: &Request) -> Request {
    Request {
        feed: true,
        ..request.clone()
    }
}

/// `feed-rss2-comments.php` for `comments`, newest first: a singular
/// request's, with its post (if any) as the main query's, a search's or
/// archive's, or the site's. `title` is `wp_get_document_title()` for the
/// site's or an archive's feed; `single` is
/// `is_single()`, a post (not a page) asked for; `last_modified` is
/// `get_lastpostmodified( 'GMT' )`.
pub fn rss2_comments(
    theme: &Theme,
    site: &dyn Site,
    request: &Request,
    title: &[u8],
    single: bool,
    comments: &[Comment],
    last_modified: Option<&str>,
) -> Vec<u8> {
    let option = |name| site.option(name).unwrap_or_default();
    let post = request.posts.first();
    let channel_title = if request.singular {
        [
            b"Comments on: ".as_slice(),
            &post.map(title_rss).unwrap_or_default(),
        ]
        .concat()
    } else if let Some(search) = &request.search {
        search_comments_title(site, search)
    } else {
        [b"Comments for ".as_slice(), title].concat()
    };
    let renderer = Renderer::new(theme, site, request);
    let link = if single {
        post.map(|post| esc_url(&renderer.context.permalink(post)))
            .unwrap_or_default()
    } else {
        bloginfo_rss(&site.home_url())
    };
    let built = build_date(request, comments, last_modified, "r");
    let mut out = [
        b"<?xml version=\"1.0\" encoding=\"".as_slice(),
        &option("blog_charset"),
        b"\"?><rss version=\"2.0\"\n\t",
        &namespaces::print(site.hooks(), "rss2-comments"),
        b"\n\t>\n<channel>\n\t<title>\n\t",
        &channel_title,
        b"\t</title>\n\t<atom:link href=\"",
        &esc_url(&self_link(site, request)),
        b"\" rel=\"self\" type=\"application/rss+xml\" />\n\t<link>",
        &link,
        b"</link>\n\t<description>",
        &bloginfo_rss(&option("blogdescription")),
        b"</description>\n\t<lastBuildDate>",
        built.as_bytes(),
        b"</lastBuildDate>\n\
          \t<sy:updatePeriod>\n\thourly\t</sy:updatePeriod>\n\
          \t<sy:updateFrequency>\n\t1\t</sy:updateFrequency>\n\t",
        GENERATOR,
        b"\n",
    ]
    .concat();
    for comment in comments {
        out.extend(with_post(comment.post_id, || {
            comment_item(&renderer, comment)
        }));
    }
    out.extend_from_slice(b"</channel>\n</rss>\n");
    out
}

/// One `<item>` of the comment loop, with the template's whitespace.
fn comment_item(renderer: &Renderer<'_>, comment: &Comment) -> Vec<u8> {
    let context = &renderer.context;
    let site = context.site;
    let post = site.post(comment.post_id).unwrap_or_default();
    let author = ent2ncr(&comment_author(context, comment));
    let title = comment_title(context, &post, &author);
    let guid = comment_guid(&post, comment.id);
    let body = if !context.password_required(&post) {
        let text = feed_comment_text(context, comment);
        [
            b"\t\t\t<description><![CDATA[".as_slice(),
            esc_html(&ent2ncr(&text)).as_bytes(),
            b"]]></description>\n\t\t\t<content:encoded><![CDATA[",
            &comment_text(site, &text),
            b"]]></content:encoded>\n\t\t",
        ]
        .concat()
    } else {
        [
            b"\t\t\t<description>Protected Comments: Please enter your password to view comments.</description>\n\t\t\t<content:encoded><![CDATA[".as_slice(),
            &password_form(renderer, &post),
            b"]]></content:encoded>\n\t\t",
        ]
        .concat()
    };
    [
        b"\t<item>\n\t\t<title>\n\t\t".as_slice(),
        &title,
        b"\t\t</title>\n\t\t<link>",
        &esc_url(&comment_link(context, comment)),
        b"</link>\n\n\t\t<dc:creator><![CDATA[",
        &author,
        b"]]></dc:creator>\n\t\t<pubDate>",
        date::format("D, d M Y H:i:s +0000", &comment.date_gmt, Zone::Utc).as_bytes(),
        b"</pubDate>\n\t\t<guid isPermaLink=\"false\">",
        &guid,
        b"</guid>\n\n\t\t",
        &body,
        b"\n\t\t\t</item>\n\t",
    ]
    .concat()
}

/// `get_feed_build_date( $format )`: the latest change among the main
/// query's posts and a comment feed's `comments`, else `last_modified`.
fn build_date(
    request: &Request,
    comments: &[Comment],
    last_modified: Option<&str>,
    format: &str,
) -> String {
    request
        .posts
        .iter()
        .map(|post| post.modified_gmt.as_str())
        .chain(comments.iter().map(|c| c.date_gmt.as_str()))
        .max()
        .or(last_modified)
        .map(|stored| date::format(format, stored, Zone::Utc))
        .unwrap_or_default()
}

/// `get_bloginfo_rss()` of a value.
pub(crate) fn bloginfo(text: &[u8]) -> Vec<u8> {
    convert_chars(&strip_tags(text))
}

/// `bloginfo_rss()` of a value: `get_bloginfo_rss()` with the `bloginfo_rss`
/// filter's `ent2ncr()`, which turns named entities into numeric ones.
pub(crate) fn bloginfo_rss(text: &[u8]) -> Vec<u8> {
    ent2ncr(&bloginfo(text))
}

/// `get_the_title_rss()`.
fn title_rss(post: &Post) -> Vec<u8> {
    esc_html(&strip_tags(&ent2ncr(&the_title(post)))).into_bytes()
}

/// `get_the_generator( 'rdf' )`, naming HyScribe and its version.
const RDF_GENERATOR: &[u8] = concat!(
    "<admin:generatorAgent rdf:resource=\"",
    env!("CARGO_PKG_REPOSITORY"),
    "?v=",
    env!("CARGO_PKG_VERSION"),
    "\" />"
)
.as_bytes();

/// `feed-rdf.php` for the main query's posts; the arguments are
/// [`rss2`]'s.
pub fn rdf(
    theme: &Theme,
    site: &dyn Site,
    request: &Request,
    title: &[u8],
    last_modified: Option<&str>,
) -> Vec<u8> {
    let option = |name| site.option(name).unwrap_or_default();
    let home = bloginfo_rss(&site.home_url());
    let request = &in_feed(request);
    let mut renderer = Renderer::new(theme, site, request);
    let permalinks: Vec<Vec<u8>> = request
        .posts
        .iter()
        .map(|post| esc_url(&renderer.context.permalink(post)))
        .collect();
    let mut out = [
        b"<?xml version=\"1.0\" encoding=\"".as_slice(),
        &option("blog_charset"),
        b"\"?><rdf:RDF\n\txmlns=\"http://purl.org/rss/1.0/\"\n\t",
        &namespaces::print(site.hooks(), "rdf"),
        b">\n<channel rdf:about=\"",
        &home,
        b"\">\n\t<title>",
        title,
        b"</title>\n\t<link>",
        &home,
        b"</link>\n\t<description>",
        &bloginfo_rss(&option("blogdescription")),
        b"</description>\n\t<dc:date>",
        build_date(request, &[], last_modified, ATOM_DATE).as_bytes(),
        b"\t</dc:date>\n\t<sy:updatePeriod>\n\thourly\t</sy:updatePeriod>\n\
          \t<sy:updateFrequency>\n\t1\t</sy:updateFrequency>\n\
          \t<sy:updateBase>2000-01-01T12:00+00:00</sy:updateBase>\n\t",
        RDF_GENERATOR,
        b"\n\t<items>\n\t\t<rdf:Seq>\n\t\t",
    ]
    .concat();
    for permalink in &permalinks {
        out.extend(
            [
                b"\t\t\t<rdf:li rdf:resource=\"".as_slice(),
                permalink,
                b"\"/>\n\t\t",
            ]
            .concat(),
        );
    }
    out.extend_from_slice(b"\t\t</rdf:Seq>\n\t</items>\n</channel>\n");
    let use_excerpt = !is_empty_string(&option("rss_use_excerpt"));
    for (post, permalink) in request.posts.iter().zip(&permalinks) {
        out.extend(in_loop(&mut renderer, post, |renderer| {
            let subjects: Vec<u8> = category_names(site, post, convert_chars)
                .iter()
                .flat_map(|name| {
                    [
                        b"\t\t<dc:subject><![CDATA[".as_slice(),
                        name,
                        b"]]></dc:subject>\n",
                    ]
                    .concat()
                })
                .collect();
            let excerpt = excerpt_rss(renderer, post);
            let content = if use_excerpt {
                Vec::new()
            } else {
                [
                    b"\t<content:encoded><![CDATA[".as_slice(),
                    &content_feed(renderer, post),
                    b"]]></content:encoded>\n\t",
                ]
                .concat()
            };
            [
                b"<item rdf:about=\"".as_slice(),
                permalink,
                b"\">\n\t<title>",
                &title_rss(post),
                b"</title>\n\t<link>",
                permalink,
                b"</link>\n\n\t<dc:creator><![CDATA[",
                &display_name(site, post),
                b"]]></dc:creator>\n\t<dc:date>",
                date::format(ATOM_DATE, &post.date_gmt, Zone::Utc).as_bytes(),
                b"</dc:date>\n\t",
                &subjects,
                b"\n\t\t\t<description><![CDATA[",
                &excerpt,
                b"]]></description>\n\t",
                &content,
                b"\n\t</item>\n",
            ]
            .concat()
        }));
    }
    out.extend_from_slice(b"</rdf:RDF>\n");
    out
}

/// `get_the_generator( 'comment' )`, naming HyScribe and its version.
const COMMENT_GENERATOR: &[u8] = concat!(
    "<!-- generator=\"HyScribe/",
    env!("CARGO_PKG_VERSION"),
    "\" -->"
)
.as_bytes();

/// `feed-rss.php`, RSS 0.92, for the main query's posts; the arguments are
/// [`rss2`]'s.
pub fn rss092(
    theme: &Theme,
    site: &dyn Site,
    request: &Request,
    title: &[u8],
    last_modified: Option<&str>,
) -> Vec<u8> {
    let option = |name| site.option(name).unwrap_or_default();
    let request = &in_feed(request);
    let mut out = [
        b"<?xml version=\"1.0\" encoding=\"".as_slice(),
        &option("blog_charset"),
        b"\"?><rss version=\"0.92\">\n<channel>\n\t<title>",
        title,
        b"</title>\n\t<link>",
        &bloginfo_rss(&site.home_url()),
        b"</link>\n\t<description>",
        &bloginfo_rss(&option("blogdescription")),
        b"</description>\n\t<lastBuildDate>",
        build_date(request, &[], last_modified, "D, d M Y H:i:s +0000").as_bytes(),
        b"</lastBuildDate>\n\t<docs>http://backend.userland.com/rss092</docs>\n\
          \t<language>en-US</language>\n\t",
        COMMENT_GENERATOR,
        b"\n\n",
    ]
    .concat();
    let mut renderer = Renderer::new(theme, site, request);
    for post in &request.posts {
        out.extend(in_loop(&mut renderer, post, |renderer| {
            let link = esc_url(&renderer.context.permalink(post));
            [
                b"\t<item>\n\t\t<title>".as_slice(),
                &title_rss(post),
                b"</title>\n\t\t<description><![CDATA[",
                &excerpt_rss(renderer, post),
                b"]]></description>\n\t\t<link>",
                &link,
                b"</link>\n\t\t\t</item>\n",
            ]
            .concat()
        }));
    }
    out.extend_from_slice(b"</channel>\n</rss>\n");
    out
}

/// `feed-atom-comments.php` for `comments`, newest first; the arguments
/// are [`rss2_comments`]'s.
pub fn atom_comments(
    theme: &Theme,
    site: &dyn Site,
    request: &Request,
    title: &[u8],
    comments: &[Comment],
    last_modified: Option<&str>,
) -> Vec<u8> {
    let option = |name| site.option(name).unwrap_or_default();
    let html_type = bloginfo_rss(&option("html_type"));
    let renderer = Renderer::new(theme, site, request);
    let context = &renderer.context;
    let post = request.posts.first();
    let (channel_title, alternate, feed) = if request.singular {
        // Without the post, its permalink and feed link are empty.
        let hash: &[u8] = match post {
            Some(post) => comments_hash(&comments_number(post)),
            None => b"#respond",
        };
        let permalink = post.map(|post| context.permalink(post)).unwrap_or_default();
        let feed = post
            .map(|post| esc_url(&permalinks::post_comments_feed_link(site, post, "atom")))
            .unwrap_or_default();
        let title = post.map(title_rss).unwrap_or_default();
        (
            [b"Comments on ".as_slice(), &title].concat(),
            esc_url(&[&permalink[..], hash].concat()),
            feed,
        )
    } else if let Some(search) = &request.search {
        let link = permalinks::search_comments_feed_link(site, search, "atom");
        (
            search_comments_title(site, search),
            [&site.home_url()[..], b"?s=", esc_attr(search).as_bytes()].concat(),
            link,
        )
    } else {
        (
            [b"Comments for ".as_slice(), title].concat(),
            bloginfo_rss(&site.home_url()),
            bloginfo_rss(&permalinks::feed_link(site, "comments_atom")),
        )
    };
    let links = [
        b"\t<link rel=\"alternate\" type=\"".as_slice(),
        &html_type,
        b"\" href=\"",
        &alternate,
        b"\" />\n\t<link rel=\"self\" type=\"application/atom+xml\" href=\"",
        &feed,
        b"\" />\n\t<id>",
        &feed,
        b"</id>\n",
    ]
    .concat();
    let mut out = [
        b"<?xml version=\"1.0\" encoding=\"".as_slice(),
        &option("blog_charset"),
        b"\" ?><feed\n\txmlns=\"http://www.w3.org/2005/Atom\"\n\txml:lang=\"en-US\"\n\t",
        &namespaces::print(site.hooks(), "atom-comments"),
        b">\n\t<title type=\"text\">\n\t",
        &channel_title,
        b"\t</title>\n\t<subtitle type=\"text\">",
        &bloginfo_rss(&option("blogdescription")),
        b"</subtitle>\n\n\t<updated>",
        build_date(request, comments, last_modified, ATOM_DATE).as_bytes(),
        b"</updated>\n\n",
        &links,
        ATOM_GENERATOR,
        b"\n",
    ]
    .concat();
    for comment in comments {
        out.extend(with_post(comment.post_id, || {
            atom_comment_entry(&renderer, comment, &html_type)
        }));
    }
    out.extend_from_slice(b"</feed>\n");
    out
}

/// One `<entry>` of the Atom comment loop, with the template's whitespace.
fn atom_comment_entry(renderer: &Renderer<'_>, comment: &Comment, html_type: &[u8]) -> Vec<u8> {
    let context = &renderer.context;
    let site = context.site;
    let post = site.post(comment.post_id).unwrap_or_default();
    let author = ent2ncr(&comment_author(context, comment));
    let title = comment_title(context, &post, &author);
    let link = esc_url(&comment_link(context, comment));
    let url = comment_author_url(comment);
    let uri = if url.is_empty() {
        Vec::new()
    } else {
        [b"<uri>".as_slice(), &url, b"</uri>"].concat()
    };
    let guid = comment_guid(&post, comment.id);
    let date = date::format(ATOM_DATE, &comment.date_gmt, Zone::Utc);
    let text = if !context.password_required(&post) {
        comment_text(site, &feed_comment_text(context, comment))
    } else {
        password_form(renderer, &post)
    };
    let (reference, href) = match parent(site, comment) {
        Some(parent) => {
            let parent_post = site.post(parent.post_id).unwrap_or_default();
            (
                comment_guid(&parent_post, parent.id),
                comment_link(context, &parent),
            )
        }
        None => (
            esc_url(&get_the_guid(&post)),
            esc_url(&context.permalink(&post)),
        ),
    };
    [
        b"\t<entry>\n\t\t<title>\n\t\t".as_slice(),
        &title,
        b"\t\t</title>\n\t\t<link rel=\"alternate\" href=\"",
        &link,
        b"\" type=\"",
        html_type,
        b"\" />\n\n\t\t<author>\n\t\t\t<name>",
        &author,
        b"</name>\n\t\t\t",
        &uri,
        b"\n\t\t</author>\n\n\t\t<id>",
        &guid,
        b"</id>\n\t\t<updated>",
        date.as_bytes(),
        b"</updated>\n\t\t<published>",
        date.as_bytes(),
        b"</published>\n\n\t\t\t\t\t<content type=\"html\" xml:base=\"",
        &link,
        b"\"><![CDATA[",
        &text,
        b"]]></content>\n\t\t\n\t\t\t\t\t<thr:in-reply-to ref=\"",
        &reference,
        b"\" href=\"",
        &href,
        b"\" type=\"",
        html_type,
        b"\" />\n\t\t\t\t</entry>\n\t",
    ]
    .concat()
}

/// `get_comments_number()` of a post whose comments a feed links to:
/// `get_comments_number() || comments_open()`.
fn discussed(context: &Context<'_>, post: &Post) -> Option<Value> {
    let count = comments_number(post);
    (!count.is_empty() || comments_open(context, post)).then_some(count)
}

/// `the_excerpt_rss()` for the loop's post.
fn excerpt_rss(renderer: &mut Renderer<'_>, post: &Post) -> Vec<u8> {
    convert_chars(&ent2ncr(&renderer.get_the_excerpt(post)))
}

/// `get_the_content_feed()` for the loop's post.
fn content_feed(renderer: &mut Renderer<'_>, post: &Post) -> Vec<u8> {
    replace(&renderer.the_content(post), b"]]>", b"]]&gt;")
}

/// The title of a search's comment feed: the site's name and the search,
/// escaped as `get_search_query()` gives it.
fn search_comments_title(site: &dyn Site, search: &[u8]) -> Vec<u8> {
    let name = bloginfo(&site.option("blogname").unwrap_or_default());
    [
        b"Comments for ".as_slice(),
        &name,
        b" searching on ",
        esc_attr(search).as_bytes(),
    ]
    .concat()
}

/// `get_the_author()` for the post: its author's display name.
fn display_name(site: &dyn Site, post: &Post) -> Vec<u8> {
    site.user(post.author)
        .map(|user| user.display_name)
        .unwrap_or_default()
}

/// A comment item's title: who wrote it, and on which post outside a
/// singular feed.
fn comment_title(context: &Context<'_>, post: &Post, author: &[u8]) -> Vec<u8> {
    if context.request.singular {
        [b"By: ".as_slice(), author].concat()
    } else {
        [b"Comment on ".as_slice(), &title_rss(post), b" by ", author].concat()
    }
}

/// `get_comment_guid()`: the post's GUID and the comment's anchor.
fn comment_guid(post: &Post, id: u64) -> Vec<u8> {
    esc_url(
        &[
            get_the_guid(post).as_ref(),
            format!("#comment-{id}").as_bytes(),
        ]
        .concat(),
    )
}

/// The comment `comment` answers, if any.
fn parent(site: &dyn Site, comment: &Comment) -> Option<Comment> {
    site.comment(comment.parent).filter(|_| comment.parent != 0)
}

/// `get_comment_text()` in a comment feed: a reply starts with a link to
/// the comment it answers.
fn feed_comment_text(context: &Context<'_>, comment: &Comment) -> Vec<u8> {
    let Some(parent) = parent(context.site, comment) else {
        return comment.content.clone();
    };
    [
        b"In reply to <a href=\"".as_slice(),
        &esc_url(&comment_link(context, &parent)),
        b"\">",
        &comment_author(context, &parent),
        b"</a>.\n\n",
        &comment.content,
    ]
    .concat()
}

/// `get_the_generator( 'atom' )`, naming HyScribe and its version.
const ATOM_GENERATOR: &[u8] = concat!(
    "<generator uri=\"",
    env!("CARGO_PKG_REPOSITORY"),
    "\" version=\"",
    env!("CARGO_PKG_VERSION"),
    "\">HyScribe</generator>"
)
.as_bytes();

/// Atom's date format.
const ATOM_DATE: &str = "Y-m-d\\TH:i:s\\Z";

/// The MIME types a visitor may upload, `get_allowed_mime_types()`.
const MIME_TYPES: &[u8] = include_bytes!("../../../wordpress/wp-includes/mime-types.json");

/// `feed-atom.php` for the main query's posts. `title` is
/// `wp_get_document_title()`; `last_modified` is
/// `get_lastpostmodified( 'GMT' )`, the update time of a feed without
/// posts; `icon` is `get_site_icon_url( 32 )`, which `atom_site_icon()`
/// prints.
pub fn atom(
    theme: &Theme,
    site: &dyn Site,
    request: &Request,
    title: &[u8],
    last_modified: Option<&str>,
    icon: Option<&[u8]>,
) -> Vec<u8> {
    let option = |name| site.option(name).unwrap_or_default();
    let updated = build_date(request, &[], last_modified, ATOM_DATE);
    let mut out = [
        b"<?xml version=\"1.0\" encoding=\"".as_slice(),
        &option("blog_charset"),
        b"\"?><feed\n\txmlns=\"http://www.w3.org/2005/Atom\"\n\txml:lang=\"en-US\"\n\t",
        &namespaces::print(site.hooks(), "atom"),
        b">\n\t<title type=\"text\">",
        title,
        b"</title>\n\t<subtitle type=\"text\">",
        &bloginfo_rss(&option("blogdescription")),
        b"</subtitle>\n\n\t<updated>",
        updated.as_bytes(),
        b"</updated>\n\n\t<link rel=\"alternate\" type=\"",
        &bloginfo_rss(&option("html_type")),
        b"\" href=\"",
        &bloginfo_rss(&site.home_url()),
        b"\" />\n\t<id>",
        &permalinks::feed_link(site, "atom"),
        b"</id>\n\t<link rel=\"self\" type=\"application/atom+xml\" href=\"",
        &esc_url(&self_link(site, request)),
        b"\" />\n\n\t",
        ATOM_GENERATOR,
        b"\n",
    ]
    .concat();
    if let Some(icon) = icon {
        out.extend([b"<icon>", &convert_chars(icon)[..], b"</icon>\n"].concat());
    }
    let request = &in_feed(request);
    let mut renderer = Renderer::new(theme, site, request);
    for post in &request.posts {
        out.extend(in_loop(&mut renderer, post, |renderer| {
            entry(renderer, post)
        }));
    }
    out.extend_from_slice(b"</feed>\n");
    out
}

/// One `<entry>` of the Atom loop, with the template's whitespace.
fn entry(renderer: &mut Renderer<'_>, post: &Post) -> Vec<u8> {
    let context = &renderer.context;
    let site = context.site;
    let option = |name| site.option(name).unwrap_or_default();
    let raw_type = option("html_type");
    // html_type_rss()
    let kind: &[u8] = if contains(&raw_type, b"xhtml") {
        b"xhtml"
    } else {
        b"html"
    };
    let html_type = bloginfo_rss(&raw_type);
    let title = title_rss(post);
    let permalink = esc_url(&context.permalink(post));
    let user = site.user(post.author).unwrap_or_default();
    let uri = if user.url.is_empty() {
        Vec::new()
    } else {
        [b"\t\t\t\t<uri>".as_slice(), &user.url, b"</uri>\n\t\t\t\t"].concat()
    };
    let guid = esc_url(&get_the_guid(post));
    let scheme = esc_attr(&bloginfo(&site.home_url()));
    let categories: Vec<u8> = category_names(site, post, <[u8]>::to_vec)
        .iter()
        .flat_map(|name| {
            format!(
                "<category scheme=\"{scheme}\" term=\"{}\" />",
                esc_attr(name)
            )
            .into_bytes()
        })
        .collect();
    let replies = if let Some(count) = discussed(context, post) {
        let count = count.to_php_string();
        let feed = esc_url(&permalinks::post_comments_feed_link(site, post, "atom"));
        [
            b"\t\t\t<link rel=\"replies\" type=\"".as_slice(),
            &html_type,
            b"\" href=\"",
            &permalink,
            b"#comments\" thr:count=\"",
            &count,
            b"\" />\n\t\t\t<link rel=\"replies\" type=\"application/atom+xml\" href=\"",
            &feed,
            b"\" thr:count=\"",
            &count,
            b"\" />\n\t\t\t<thr:total>",
            &count,
            b"</thr:total>\n\t\t",
        ]
        .concat()
    } else {
        Vec::new()
    };
    let enclosure = atom_enclosure(&renderer.context, post);
    let use_excerpt = !is_empty_string(&option("rss_use_excerpt"));
    let excerpt = excerpt_rss(renderer, post);
    let content = if use_excerpt {
        Vec::new()
    } else {
        let content = content_feed(renderer, post);
        [
            b"\t\t\t<content type=\"".as_slice(),
            kind,
            b"\" xml:base=\"",
            &permalink,
            b"\"><![CDATA[",
            &content,
            b"]]></content>\n\t\t",
        ]
        .concat()
    };
    [
        b"\t<entry>\n\t\t<author>\n\t\t\t<name>".as_slice(),
        &user.display_name,
        b"</name>\n\t\t\t",
        &uri,
        b"\t\t</author>\n\n\t\t<title type=\"",
        kind,
        b"\"><![CDATA[",
        &title,
        b"]]></title>\n\t\t<link rel=\"alternate\" type=\"",
        &html_type,
        b"\" href=\"",
        &permalink,
        b"\" />\n\n\t\t<id>",
        &guid,
        b"</id>\n\t\t<updated>",
        date::format(ATOM_DATE, &post.modified_gmt, Zone::Utc).as_bytes(),
        b"</updated>\n\t\t<published>",
        date::format(ATOM_DATE, &post.date_gmt, Zone::Utc).as_bytes(),
        b"</published>\n\t\t",
        &categories,
        b"\n\t\t<summary type=\"",
        kind,
        b"\"><![CDATA[",
        &excerpt,
        b"]]></summary>\n\n\t\t",
        &content,
        b"\n\t\t",
        &enclosure,
        &replies,
        b"\t</entry>\n\t",
    ]
    .concat()
}

/// `atom_enclosure()`: a link for each `enclosure` field of the post.
fn atom_enclosure(context: &Context<'_>, post: &Post) -> Vec<u8> {
    if context.password_required(post) {
        return Vec::new();
    }
    let site = context.site;
    let hooks = site.hooks();
    let fields = site.post_meta_all(post.id, "enclosure");
    let links = fields
        .iter()
        .flatten()
        .map(|field| atom_enclosure_link(field));
    links.flat_map(|link| hooks.atom_enclosure(link)).collect()
}

/// One `enclosure` field's link: the URL, then a numeric length and an
/// allowed type in either order.
fn atom_enclosure_link(field: &[u8]) -> Vec<u8> {
    static TYPES: OnceLock<Value> = OnceLock::new();
    let types = TYPES.get_or_init(|| hyscribe_phpser::json_decode(MIME_TYPES).unwrap_or_default());
    let allowed = |line: &[u8]| {
        types
            .as_array()
            .unwrap_or_default()
            .iter()
            .any(|(_, kind)| kind.as_bytes() == Some(line))
    };
    let lines: Vec<&[u8]> = field.split(|&b| b == b'\n').collect();
    let (mut length, mut kind): (&[u8], &[u8]) = (b"0", b"");
    for line in lines.iter().skip(1).take(2) {
        if Value::String(line.to_vec()).is_numeric() {
            length = php_trim(line);
        } else if allowed(line) {
            kind = php_trim(line);
        }
    }
    let url = lines.first().map_or(&[][..], |url| php_trim(url));
    format!(
        "<link href=\"{}\" rel=\"enclosure\" length=\"{}\" type=\"{}\" />\n",
        String::from_utf8_lossy(&esc_url(url)),
        Value::String(esc_attr(length).into_bytes()).to_int(),
        esc_attr(kind)
    )
    .into_bytes()
}

/// `get_the_generator( 'rss2' )`, naming HyScribe and its version.
pub(crate) const GENERATOR: &[u8] = concat!(
    "<generator>",
    env!("CARGO_PKG_REPOSITORY"),
    "?v=",
    env!("CARGO_PKG_VERSION"),
    "</generator>"
)
.as_bytes();

/// One `<item>` of the loop, with the template's whitespace.
fn item(renderer: &mut Renderer<'_>, post: &Post) -> Vec<u8> {
    let context = &renderer.context;
    let site = context.site;
    let title = title_rss(post);
    let permalink = context.permalink(post);
    let discussed = discussed(context, post);
    let comments = if let Some(count) = &discussed {
        [
            b"\t\t\t<comments>".as_slice(),
            &esc_url(&[&permalink[..], comments_hash(count)].concat()),
            b"</comments>\n\t\t",
        ]
        .concat()
    } else {
        Vec::new()
    };
    let author = display_name(site, post);
    let guid = esc_url(&get_the_guid(post));
    let use_excerpt = !is_empty_string(&site.option("rss_use_excerpt").unwrap_or_default());
    let excerpt = excerpt_rss(renderer, post);
    let description = [
        b"\t\t\t<description><![CDATA[".as_slice(),
        &excerpt,
        b"]]></description>\n",
    ]
    .concat();
    let body = if use_excerpt {
        [&description[..], b"\t\t"].concat()
    } else {
        let content = content_feed(renderer, post);
        let encoded = if content.is_empty() {
            &excerpt
        } else {
            &content
        };
        [
            &description[..],
            b"\t\t\t\t\t\t\t\t\t\t<content:encoded><![CDATA[",
            encoded,
            b"]]></content:encoded>\n\t\t\t\t\t",
        ]
        .concat()
    };
    let comment_feed = if let Some(count) = &discussed {
        [
            b"\t\t\t<wfw:commentRss>".as_slice(),
            &esc_url(&permalinks::post_comments_feed_link(site, post, "rss2")),
            b"</wfw:commentRss>\n\t\t\t<slash:comments>",
            &count.to_php_string(),
            b"</slash:comments>\n\t\t",
        ]
        .concat()
    } else {
        Vec::new()
    };
    [
        b"\t<item>\n\t\t<title>".as_slice(),
        &title,
        b"</title>\n\t\t<link>",
        &esc_url(&permalink),
        b"</link>\n\t\t",
        &comments,
        b"\n\t\t<dc:creator><![CDATA[",
        &author,
        b"]]></dc:creator>\n\t\t<pubDate>",
        date::format("D, d M Y H:i:s +0000", &post.date_gmt, Zone::Utc).as_bytes(),
        b"</pubDate>\n\t\t",
        &categories(site, post),
        b"\t\t<guid isPermaLink=\"false\">",
        &guid,
        b"</guid>\n\n\t\t",
        &body,
        b"\n\t\t",
        &comment_feed,
        b"\n\t\t",
        &enclosure(&renderer.context, post),
        b"\n\t\t\t</item>\n\t",
    ]
    .concat()
}

/// `get_the_category_rss( 'rss2' )`: the post's categories, then its tags,
/// each name once.
fn categories(site: &dyn Site, post: &Post) -> Vec<u8> {
    // sanitize_term_field( 'name', ..., 'rss' )
    category_names(site, post, convert_chars)
        .iter()
        .flat_map(|name| {
            [
                b"\t\t<category><![CDATA[".as_slice(),
                &html_entity_decode(name),
                b"]]></category>\n",
            ]
            .concat()
        })
        .collect()
}

/// The names of the post's categories, then its tags, as `filter` leaves
/// them, each once.
fn category_names(site: &dyn Site, post: &Post, filter: fn(&[u8]) -> Vec<u8>) -> Vec<Vec<u8>> {
    let mut names: Vec<Vec<u8>> = Vec::new();
    for taxonomy in ["category", "post_tag"] {
        for term in site.post_terms(post.id, taxonomy) {
            let name = filter(&term.name);
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names
}

/// `rss_enclosure()`: an element for each `enclosure` field of the post.
fn enclosure(context: &Context<'_>, post: &Post) -> Vec<u8> {
    if context.password_required(post) {
        return Vec::new();
    }
    let site = context.site;
    let hooks = site.hooks();
    let fields = site.post_meta_all(post.id, "enclosure");
    let elements = fields
        .iter()
        .flatten()
        .map(|field| enclosure_element(field));
    elements
        .flat_map(|element| hooks.rss_enclosure(element))
        .collect()
}

/// One `enclosure` field's element: URL, length and type on lines of their
/// own; none for a field with fewer than three.
fn enclosure_element(field: &[u8]) -> Vec<u8> {
    let lines: Vec<&[u8]> = field.split(|&b| b == b'\n').collect();
    let [url, length, kind, ..] = lines.as_slice() else {
        return Vec::new();
    };
    let kind = php_trim(kind)
        .split(|&b| b == b' ' || b == b'\t')
        .next()
        .unwrap_or_default();
    let length = Value::String(php_trim(length).to_vec())
        .to_int()
        .unsigned_abs();
    [
        b"<enclosure url=\"".as_slice(),
        &esc_url(php_trim(url)),
        b"\" length=\"",
        length.to_string().as_bytes(),
        b"\" type=\"",
        esc_attr(kind).as_bytes(),
        b"\" />\n",
    ]
    .concat()
}

/// `get_self_link()`: the requested URI on the home URL's host, over https
/// where the site is.
pub(crate) fn self_link(site: &dyn Site, request: &Request) -> Vec<u8> {
    let home = site.home_url();
    let scheme: &[u8] = match home.starts_with(b"https://") {
        true => b"https://",
        false => b"http://",
    };
    [scheme, &host(&home), &request.uri].concat()
}

#[cfg(test)]
mod tests;
