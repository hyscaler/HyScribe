// SPDX-License-Identifier: AGPL-3.0-or-later

//! The legacy comments block, the old `core/post-comments`:
//! `comments_template()` over WordPress's `theme-compat/comments.php`, which
//! `wp_list_comments()` fills with `Walker_Comment`'s HTML5 items, and the
//! classic comment form. Only a user who may edit a comment gets its Edit link.

use std::collections::{HashMap, HashSet};

use hyscribe_kses::esc_url;
use hyscribe_model::{Comment, Post};
use hyscribe_phpser::{Key, Value, is_empty_string, isset};

use super::avatar::{Subject, get_avatar};
use super::comment_form::legacy_comment_form;
use super::comment_list::{self, Callbacks};
use super::{
    Block, Context, align_class, comment_author, comment_author_link, comment_link_at,
    comment_text, comments_open, edit_comment_link, number_format, reply_link,
};
use crate::comment_pages::{comments_pagenum_link, cpage, listed, paging};
use crate::comments::{class_counting, post_comments};
use crate::date;
use crate::kses::wp_kses_no_tags;
use crate::post::the_title;

/// `render_block_core_comments()` of the legacy block, for a `post` that
/// takes comments or has some: `comments_template()`'s output, which a
/// request that is not a single post or page leaves empty, in the block's
/// wrapper.
pub(super) fn legacy_comments(context: &Context<'_>, block: &Block<'_>, post: &Post) -> Vec<u8> {
    // The global post is this one while the template runs.
    let request = crate::site::Request {
        post: Some(post.id),
        ..context.request.clone()
    };
    let context = Context {
        request: &request,
        ..context.clone()
    };
    let output = if context.request.singular {
        comments_template(&context, post)
    } else {
        Vec::new()
    };
    let mut classes = Vec::new();
    if isset(block.attribute("legacy")) {
        classes.push(b"wp-block-post-comments".to_vec());
    }
    classes.extend(align_class(block));
    let wrapper = block.wrapper(&context, &classes.join(&b' '));
    [format!("<div {wrapper}>").as_bytes(), &output, b"</div>"].concat()
}

/// What `comments_template()` sets up for a post: its comments, the
/// top-level ones the page shows, in order, and the comment page.
#[derive(Clone)]
pub(crate) struct Thread {
    all: Vec<Comment>,
    /// The ids of those held for the commenter.
    held: HashSet<u64>,
    /// The top-level comments shown, as places in `all`.
    top: Vec<usize>,
    page: Cpage,
    max_pages: i64,
    /// The page `get_comment_link()` names, 0 for none.
    link_page: i64,
}

/// How `wp_list_comments()` lists: the avatars' size, whether replies
/// nest in an `ol` rather than a `ul`, whether pingbacks and trackbacks
/// are the short `Pingback:` lines, and the theme's callbacks.
pub(crate) struct Style {
    pub(crate) avatar: i64,
    pub(crate) ol: bool,
    pub(crate) short_ping: bool,
    /// `style` is `div`: items are divisions and replies do not nest in a list.
    pub(crate) div: bool,
    /// The theme's callbacks for the items and their ends.
    pub(crate) callbacks: Option<Callbacks>,
}

impl Thread {
    /// `comments_template()`'s query of `post`'s comments.
    pub(crate) fn of(context: &Context<'_>, post: &Post) -> Thread {
        let site = context.site;
        let (all, held) = post_comments(site, context.request, post.id);
        let option = |name| site.option(name).unwrap_or_default();
        let listed = listed(site, &all);
        let paging = paging(site, context.request, listed.len());
        let mut top: Vec<usize> = listed
            .iter()
            .filter_map(|shown| all.iter().position(|c| c.id == shown.id))
            .collect();
        if let Some(paging) = &paging {
            // Pages below the first list the first.
            let offset = paging.paged.map_or(0, |p| (p.max(1) - 1) * paging.number);
            top = top
                .into_iter()
                .skip(usize::try_from(offset).unwrap_or(usize::MAX))
                .take(usize::try_from(paging.number).unwrap_or(usize::MAX))
                .collect();
        }
        if option("comment_order") == b"desc" {
            top.reverse();
        }
        let max_pages = paging.as_ref().map_or(0, |paging| paging.max_pages);
        let page = cpage_var(context, max_pages);
        // get_comment_link() names the page shown, the first of the oldest
        // comments having none.
        let oldest = option("default_comments_page") == b"oldest";
        let link_page = if paging.is_none() || oldest && page.page == 1 {
            0
        } else {
            page.page
        };
        Thread {
            all,
            held,
            top,
            page,
            max_pages,
            link_page,
        }
    }

    /// `have_comments()`.
    pub(crate) fn have_comments(&self) -> bool {
        !self.top.is_empty()
    }

    /// The comment pages, `get_comment_pages_count()`: 1 unpaged.
    pub(crate) fn pages(&self) -> i64 {
        self.max_pages.max(1)
    }

    /// `wp_list_comments()` of the comments shown.
    pub(crate) fn list(&self, context: &Context<'_>, style: &Style) -> String {
        let top: Vec<&Comment> = self.top.iter().filter_map(|&at| self.all.get(at)).collect();
        let list = List {
            context,
            all: &self.all,
            held: &self.held,
            link_page: self.link_page,
            paged: self.max_pages > 0,
            style,
        };
        list.walk(&top)
    }

    /// The comments of a post whose password was not given: none.
    pub(crate) fn empty() -> Thread {
        Thread {
            all: Vec::new(),
            held: HashSet::new(),
            top: Vec::new(),
            page: Cpage {
                page: 0,
                truthy: false,
                set: false,
            },
            max_pages: 0,
            link_page: 0,
        }
    }

    /// The `cpage` query var as the comment tags read it: the page, 1 for
    /// none.
    pub(crate) fn cpage_or_first(&self) -> i64 {
        if self.page.truthy { self.page.page } else { 1 }
    }

    /// `get_comment_pages_count()`: none where the page shows no comments.
    pub(crate) fn comment_pages(&self) -> i64 {
        if self.top.is_empty() { 0 } else { self.pages() }
    }

    /// `get_previous_comments_link( $label )`.
    pub(crate) fn older(&self, context: &Context<'_>, label: &str) -> Option<String> {
        previous_link(context, self.page.page, label)
    }

    /// `get_next_comments_link( $label, $max_page )`: a page count the
    /// comment query did not make is 1, of a post with comments.
    pub(crate) fn newer(
        &self,
        context: &Context<'_>,
        label: &str,
        max_page: i64,
    ) -> Option<String> {
        let next = if self.page.truthy { self.page.page } else { 1 } + 1;
        let max = if max_page != 0 {
            max_page
        } else {
            self.pages()
        };
        (context.request.singular && next <= max)
            .then(|| comments_link(context, (next, max), label, "next_comments_link_attributes"))
    }
}

/// `get_previous_comments_link( $label )` from the page the request names:
/// where no comments were set up that is `cpage` as it is.
pub(crate) fn previous_link(context: &Context<'_>, page: i64, label: &str) -> Option<String> {
    (context.request.singular && page > 1).then(|| {
        comments_link(
            context,
            (page - 1, 0),
            label,
            "previous_comments_link_attributes",
        )
    })
}

/// The `cpage` query var as `get_previous_comments_link()` reads it with no
/// comments set up.
pub(crate) fn request_cpage(context: &Context<'_>) -> i64 {
    cpage_var(context, 0).page
}

/// A comments page link of `(page, max_page)`, `max_page` 0 for the
/// previous one.
fn comments_link(
    context: &Context<'_>,
    (page, max_page): (i64, i64),
    label: &str,
    hook: &str,
) -> String {
    let attributes = hyscribe_model::hooks::apply_filters(hook, String::new(), &[]);
    let label = crate::formatting::encode_ampersands(label.as_bytes(), false);
    format!(
        "<a href=\"{}\" {attributes}>{}</a>",
        String::from_utf8_lossy(&esc_url(&comments_pagenum_link(context, page, max_page))),
        String::from_utf8_lossy(&label)
    )
}

/// `comments_template()`: the comments of the post as the compat template
/// lays them out, then the form.
fn comments_template(context: &Context<'_>, post: &Post) -> Vec<u8> {
    // The compat template stops at a password protected post.
    if context.password_required(post) {
        return b"\t\t<p class=\"nocomments\">This post is password protected. Enter the password to view comments.</p>\n\t".to_vec();
    }
    let thread = Thread::of(context, post);
    let mut out = String::from("\n<!-- You can start editing here. -->\n\n");
    if !thread.have_comments() {
        out.push_str(if comments_open(context, post) {
            "\n\t\t\t<!-- If comments are open, but there are no comments. -->\n\n\t\n"
        } else {
            "\n\t\t\t<!-- If comments are closed. -->\n\t\t<p class=\"nocomments\">Comments are closed.</p>\n\n\t\n"
        });
    } else {
        let previous = thread.older(context, "&laquo; Older Comments");
        let next = thread.newer(context, "Newer Comments &raquo;", 0);
        let nav = format!(
            "\t<div class=\"navigation\">\n\t\t<div class=\"alignleft\">{}</div>\n\t\t<div class=\"alignright\">{}</div>\n\t</div>",
            previous.unwrap_or_default(),
            next.unwrap_or_default()
        );
        out.push_str(&format!(
            "\t<h3 id=\"comments\">\n\t\t{}\t</h3>\n\n{nav}\n\n\t<ol class=\"commentlist\">\n\t",
            title(post)
        ));
        let style = Style {
            avatar: 32,
            ol: false,
            short_ping: false,
            div: false,
            callbacks: None,
        };
        out.push_str(&thread.list(context, &style));
        out.push_str(&format!("\t</ol>\n\n{nav}\n\n"));
    }
    let mut out = out.into_bytes();
    out.extend(legacy_comment_form(context, post));
    out
}

/// The heading: how many responses the post has.
fn title(post: &Post) -> String {
    let title = String::from_utf8_lossy(&the_title(post)).into_owned();
    if post.comment_count == 1 {
        format!("One response to &#8220;{title}&#8221;")
    } else {
        format!(
            "{} responses to &#8220;{title}&#8221;",
            number_format(post.comment_count)
        )
    }
}

/// The `cpage` query var after `comments_template()`: what the request
/// names or else, with several pages, the page it sets.
#[derive(Clone)]
struct Cpage {
    page: i64,
    /// Whether PHP takes it for true, as `abc` is.
    truthy: bool,
    /// Set by `comments_template()`, as the request had none.
    set: bool,
}

fn cpage_var(context: &Context<'_>, max_pages: i64) -> Cpage {
    let given = match cpage(context.request) {
        Value::Null => None,
        Value::String(page) if page.is_empty() => None,
        page => Some(page),
    };
    if let Some(page) = given {
        return Cpage {
            page: page.to_int(),
            truthy: !page.is_empty(),
            set: false,
        };
    }
    let newest = context
        .site
        .option("default_comments_page")
        .unwrap_or_default()
        == b"newest";
    match (max_pages > 1, newest) {
        (false, _) => Cpage {
            page: 0,
            truthy: false,
            set: false,
        },
        (true, newest) => Cpage {
            page: if newest { max_pages } else { 1 },
            truthy: true,
            set: true,
        },
    }
}

/// The `cpage` query var `comments_template()` sets for a request with
/// several comment pages and none named, which `wp_head()` then reads: only
/// a singular request has one.
pub(crate) fn legacy_cpage(context: &Context<'_>, post: &Post) -> Option<i64> {
    let site = context.site;
    let (all, _) = post_comments(site, context.request, post.id);
    let pages = paging(site, context.request, listed(site, &all).len());
    let page = cpage_var(context, pages.map_or(0, |paging| paging.max_pages));
    (page.set && context.request.singular).then_some(page.page)
}

/// What `wp_list_comments()` lists.
struct List<'a, 'c> {
    context: &'a Context<'c>,
    /// Every comment of the post, which the replies come from.
    all: &'a [Comment],
    /// The ids of those held for the commenter.
    held: &'a HashSet<u64>,
    /// The page `get_comment_link()` names, 0 for none.
    link_page: i64,
    /// Whether the comments are in pages.
    paged: bool,
    style: &'a Style,
}

/// The theme's callbacks and the arguments they are called with.
type Calls<'a> = Option<(&'a Callbacks, Vec<(Key, Value)>)>;

/// A step of the walk.
enum Step<'a> {
    Show(&'a Comment, usize),
    CloseLevel,
    /// The end of a comment at a depth, whose replies were listed.
    CloseItem(&'a Comment, usize),
}

const CLOSE_ITEM: &str = "</li><!-- #comment-## -->\n";
const CLOSE_DIV: &str = "</div><!-- #comment-## -->\n";

impl List<'_, '_> {
    /// `Walker_Comment::paged_walk()` over `top` and their replies, without
    /// recursing: a level is open while its replies are on the stack.
    fn walk(&self, top: &[&Comment]) -> String {
        let site = self.context.site;
        let option = |name| site.option(name).unwrap_or_default();
        let threaded = !is_empty_string(&option("thread_comments"));
        // The depth replies nest to; a flat list has none.
        let max_depth = Value::String(option("thread_comments_depth")).to_int();
        let mut children: HashMap<u64, Vec<&Comment>> = HashMap::new();
        if threaded {
            for comment in self.all {
                children.entry(comment.parent).or_default().push(comment);
            }
        }
        // `wp_list_comments()` starts its counts over.
        self.context.alternation.set((0, 0));
        let listing = self.style.callbacks.as_ref().map(|calls| {
            let limit = option("thread_comments_depth");
            let depth = threaded.then_some(&limit[..]);
            let reversed = option("comment_order") == b"desc";
            let page = self.paged.then_some(self.link_page);
            (calls, calls.args((depth, reversed), page))
        });
        let _scope = listing.as_ref().map(|_| comment_list::open());
        let mut calls: Calls<'_> = listing;
        let mut out = String::new();
        let mut steps: Vec<Step> = top.iter().rev().map(|c| Step::Show(c, 0)).collect();
        while let Some(step) = steps.pop() {
            match step {
                Step::Show(comment, depth) => {
                    let replies = children.get(&comment.id);
                    out.push_str(&self.start(&mut calls, comment, depth, replies.is_some()));
                    let depth_i = i64::try_from(depth).unwrap_or(i64::MAX);
                    let nested = max_depth == 0 || max_depth > depth_i + 1;
                    match replies {
                        Some(replies) if nested => {
                            if !self.style.div {
                                out.push_str(if self.style.ol {
                                    "<ol class=\"children\">\n"
                                } else {
                                    "<ul class=\"children\">\n"
                                });
                            }
                            steps.push(Step::CloseItem(comment, depth));
                            steps.push(Step::CloseLevel);
                            steps.extend(replies.iter().rev().map(|c| Step::Show(c, depth + 1)));
                        }
                        // At the deepest level the replies follow in it.
                        Some(replies) => {
                            out.push_str(&self.end(&mut calls, comment, (depth, true)));
                            steps.extend(replies.iter().rev().map(|c| Step::Show(c, depth)));
                        }
                        None => out.push_str(&self.end(&mut calls, comment, (depth, false))),
                    }
                }
                Step::CloseLevel if self.style.div => {}
                Step::CloseLevel => out.push_str(if self.style.ol {
                    "</ol><!-- .children -->\n"
                } else {
                    "</ul><!-- .children -->\n"
                }),
                Step::CloseItem(comment, depth) => {
                    out.push_str(&self.end(&mut calls, comment, (depth, true)));
                }
            }
        }
        out
    }

    /// `Walker_Comment::start_el()`: the theme's callback prints the item,
    /// or core's markup does, for the rest of the list after a callback
    /// that did not answer.
    fn start(
        &self,
        calls: &mut Calls<'_>,
        comment: &Comment,
        depth: usize,
        has_children: bool,
    ) -> String {
        let held = self.held.contains(&comment.id);
        let printed = calls.as_ref().and_then(|(callbacks, args)| {
            comment_list::start(comment, depth + 1, self.link_page);
            let number = callbacks.item?;
            let args = (
                args.as_slice(),
                i64::try_from(depth + 1).unwrap_or(i64::MAX),
            );
            Some(Callbacks::call(number, (comment, held, has_children), args))
        });
        match printed {
            Some(Some(item)) => item,
            fault => {
                if fault.is_some() {
                    *calls = None;
                }
                let parent = if has_children { "parent" } else { "" };
                let class = class_counting(self.context, comment, depth as u64 + 1, parent);
                self.item(comment, depth + 1, &class)
            }
        }
    }

    /// `Walker_Comment::end_el()`: the theme's end callback, or the item's
    /// close; `depth` is the comment's, counting from 0.
    fn end(
        &self,
        calls: &mut Calls<'_>,
        comment: &Comment,
        (depth, has_children): (usize, bool),
    ) -> String {
        let closing = if self.style.div {
            CLOSE_DIV
        } else {
            CLOSE_ITEM
        };
        let Some((callbacks, args)) = calls.as_ref() else {
            return closing.to_string();
        };
        comment_list::ending(depth + 1);
        let Some(number) = callbacks.end else {
            return closing.to_string();
        };
        let held = self.held.contains(&comment.id);
        let args = (args.as_slice(), i64::try_from(depth).unwrap_or(i64::MAX));
        Callbacks::call(number, (comment, held, has_children), args).unwrap_or_else(|| {
            *calls = None;
            closing.to_string()
        })
    }

    /// The element of an item: `div` for that style, else `li`.
    fn tag(&self) -> &'static str {
        if self.style.div { "div" } else { "li" }
    }

    /// `Walker_Comment::ping()`, an `<li>` left open: the author's link of
    /// a pingback or trackback.
    fn ping(&self, comment: &Comment, class: &str) -> String {
        let context = self.context;
        let author = comment_author_link(context, comment);
        let edit = edit_comment_link(
            context,
            comment,
            ("Edit", "<span class=\"edit-link\">", "</span>"),
        );
        format!(
            "\t\t<{tag} id=\"comment-{id}\" class=\"{class}\">\n\t\t\t<div class=\"comment-body\">\n\t\t\t\tPingback: {author} {edit}\t\t\t</div>\n\t\t",
            tag = self.tag(),
            id = comment.id,
            author = String::from_utf8_lossy(&author),
            edit = String::from_utf8_lossy(&edit),
        )
    }

    /// `Walker_Comment::html5_comment()`, an `<li>` left open, for a comment
    /// at `depth`.
    fn item(&self, comment: &Comment, depth: usize, class: &str) -> String {
        let context = self.context;
        if self.style.short_ping && matches!(&comment.comment_type[..], b"pingback" | b"trackback")
        {
            return self.ping(comment, class);
        }
        let site = context.site;
        let commenter = &context.request.commenter;
        let show_pending = !is_empty_string(&commenter.author);
        let held = self.held.contains(&comment.id);
        let note = if is_empty_string(&commenter.email) {
            "Your comment is awaiting moderation. This is a preview; your comment will be visible after it has been approved."
        } else {
            "Your comment is awaiting moderation."
        };
        let avatar = get_avatar(
            context,
            &Subject::Comment(comment),
            self.style.avatar,
            b"",
            "",
            "",
        );
        let author = if held && !show_pending {
            comment_author(context, comment)
        } else {
            comment_author_link(context, comment)
        };
        let option = |name| site.option(name).unwrap_or_default();
        let zone = context.zone();
        let when = |format: &str| date::format(format, &comment.date, zone);
        let when_in = |name| when(&String::from_utf8_lossy(&option(name)));
        let link = comment_link_at(context, comment, self.link_page);
        let mut text = comment_text(site, &comment.content);
        if held && !show_pending && comment.comment_type == b"comment" {
            text = wp_kses_no_tags(&text);
        }
        let reply = if held && !show_pending {
            None
        } else {
            let url = || comment_link_at(context, comment, self.link_page);
            reply_link(context, comment, ("div-comment", depth), &url)
        };
        let edit = edit_comment_link(
            context,
            comment,
            ("Edit", " <span class=\"edit-link\">", "</span>"),
        );
        let moderation = if held {
            format!("\t\t\t\t\t<em class=\"comment-awaiting-moderation\">{note}</em>\n\t\t\t\t\t")
        } else {
            String::new()
        };
        let reply = reply.map_or_else(String::new, |link| {
            format!(
                "<div class=\"reply\">{}</div>",
                String::from_utf8_lossy(&link)
            )
        });
        format!(
            "\t\t<{tag} id=\"comment-{id}\" class=\"{class}\">\n\t\t\t<article id=\"div-comment-{id}\" class=\"comment-body\">\n\t\t\t\t<footer class=\"comment-meta\">\n\t\t\t\t\t<div class=\"comment-author vcard\">\n\t\t\t\t\t\t{avatar}\t\t\t\t\t\t<b class=\"fn\">{author}</b> <span class=\"says\">says:</span>\t\t\t\t\t</div><!-- .comment-author -->\n\n\t\t\t\t\t<div class=\"comment-metadata\">\n\t\t\t\t\t\t<a href=\"{href}\"><time datetime=\"{c}\">{date} at {time}</time></a>{edit}\t\t\t\t\t</div><!-- .comment-metadata -->\n\n\t\t\t\t\t{moderation}\t\t\t\t</footer><!-- .comment-meta -->\n\n\t\t\t\t<div class=\"comment-content\">\n\t\t\t\t\t{text}\t\t\t\t</div><!-- .comment-content -->\n\n\t\t\t\t{reply}\t\t\t</article><!-- .comment-body -->\n\t\t",
            tag = self.tag(),
            id = comment.id,
            avatar = String::from_utf8_lossy(&avatar),
            author = String::from_utf8_lossy(&author),
            href = String::from_utf8_lossy(&esc_url(&link)),
            c = String::from_utf8_lossy(&super::get_comment_time(
                comment,
                b"c",
                when("c").into_bytes()
            )),
            date = String::from_utf8_lossy(&super::get_comment_date(
                comment,
                b"",
                when_in("date_format").into_bytes()
            )),
            time = String::from_utf8_lossy(&super::get_comment_time(
                comment,
                b"",
                when_in("time_format").into_bytes()
            )),
            text = String::from_utf8_lossy(&text),
            edit = String::from_utf8_lossy(&edit),
        )
    }
}

#[cfg(test)]
mod tests;
