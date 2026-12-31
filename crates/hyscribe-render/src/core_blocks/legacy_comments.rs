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
use super::comment_list::{self, ListArgs, link_page};
use super::{
    Block, Context, align_class, comment_author, comment_author_link, comment_link_at,
    comment_text, comments_open, edit_comment_link, number_format, reply_link_to,
};
use crate::comment_pages::{comments_pagenum_link, cpage, listed, paging};
use crate::comments::{class_counting, post_comments};
use crate::date;
use crate::discussion::comments_number;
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
}

impl Thread {
    /// `comments_template()`'s query of `post`'s comments.
    pub(crate) fn of(context: &Context<'_>, post: &Post) -> Thread {
        let site = context.site;
        let (all, held) = post_comments(site, context.request, post.id);
        let listed = listed(site, &all);
        let paging = paging(site, context.request, listed.len());
        let mut top: Vec<usize> = listed
            .iter()
            .filter_map(|shown| all.iter().position(|c| c.id == shown.id))
            .collect();
        if let Some(paging) = &paging {
            // Pages below the first list the first.
            let offset = paging
                .paged
                .map_or(0, |p| (p.max(1) - 1).saturating_mul(paging.number));
            top = top
                .into_iter()
                .skip(usize::try_from(offset).unwrap_or(usize::MAX))
                .take(usize::try_from(paging.number).unwrap_or(usize::MAX))
                .collect();
        }
        let max_pages = paging.as_ref().map_or(0, |paging| paging.max_pages);
        Thread {
            page: cpage_var(context, max_pages),
            all,
            held,
            top,
            max_pages,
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

    /// `wp_list_comments( $args )`, none where there is nothing to list, and
    /// the page the `cpage` query var is left at.
    pub(crate) fn list(&self, context: &Context<'_>, list: &ListArgs) -> (Option<String>, Cpage) {
        let option = |name| context.site.option(name).unwrap_or_default();
        let none = Value::String(Vec::new());
        let threaded = !is_empty_string(&option("thread_comments"));
        let newest = option("default_comments_page") == b"newest";
        let (mut page, mut per_page) = (list.field("page"), list.field("per_page"));
        let mut var = self.page.clone();
        // A page or a page size of its own lists every comment, which the
        // walk pages; those the template already shows list nothing in PHP.
        let own = !page.is_empty() || !per_page.is_empty();
        let mut shown: Vec<&Comment> = if own {
            let current = match self.page.page {
                0 if newest => 1,
                0 => self.max_pages,
                page => page,
            };
            let size = Value::String(option("comments_per_page")).to_int();
            if (page.to_int(), per_page.to_int()) == (current, size) {
                return (Some(String::new()), var);
            }
            self.all.iter().collect()
        } else {
            self.shown(threaded)
        };
        let kind = list.field("type").to_php_string();
        shown.retain(|comment| of_kind(comment, &kind));
        if shown.is_empty() {
            return (None, var);
        }
        let mut made = Vec::new();
        if !own && self.max_pages > 0 {
            let cpage = match self.page.page {
                1 if !newest => none.clone(),
                page => Value::Int(page),
            };
            made.push(("cpage", cpage));
            (page, per_page) = (Value::Int(0), Value::Int(0));
        }
        if per_page == none && !is_empty_string(&option("page_comments")) {
            per_page = Value::String(option("comments_per_page"));
        }
        if per_page.is_empty() {
            (page, per_page) = (Value::Int(0), Value::Int(0));
        }
        let per_page = per_page.to_int();
        let max_depth = match list.field("max_depth") {
            depth if depth != none => depth,
            _ if threaded => Value::String(option("thread_comments_depth")),
            _ => Value::Int(-1),
        };
        if page == none {
            if var.set {
                let flat = max_depth.to_int() == -1;
                let counted = shown.iter().filter(|comment| flat || comment.parent == 0);
                let pages = (counted.count() as f64 / per_page as f64).ceil() as i64;
                let first = if newest { pages } else { 1 };
                var = Cpage {
                    page: first,
                    truthy: first != 0,
                    set: true,
                };
            }
            page = Value::Int(var.page);
        }
        let page = match page.to_int() {
            0 if per_page != 0 => 1,
            page => page,
        };
        let reversed = match list.field("reverse_top_level") {
            Value::Null => Value::Bool(option("comment_order") == b"desc"),
            given => given,
        };
        let walk = Walk {
            max_depth: max_depth.to_int(),
            page,
            per_page,
            reverse_top: !reversed.is_empty(),
            reverse_children: list.on("reverse_children"),
        };
        made.extend([
            ("max_depth", max_depth),
            ("page", Value::Int(page)),
            ("per_page", Value::Int(per_page)),
            ("reverse_top_level", reversed),
        ]);
        let args = list.parsed(made);
        let listed_page = link_page(context, &[], loop_page(context, &var));
        let style = list.field("style").to_php_string();
        let list = List {
            context,
            held: &self.held,
            link_page: link_page(context, &args, listed_page),
            listed_page,
            args: &args,
            max_depth: walk.max_depth,
            avatar: Some(list.field("avatar_size"))
                .filter(|size| *size != Value::Int(0))
                .map(|size| size.to_int()),
            ol: style == b"ol",
            div: style == b"div",
            short_ping: list.on("short_ping"),
            html5: list.field("format") == Value::String(b"html5".to_vec()),
            item: list.item,
            end: list.end,
        };
        (Some(list.walk(&shown, &walk)), var)
    }

    /// The page the `cpage` query var is at, after a list changed it.
    pub(crate) fn turn_to(&mut self, page: Cpage) {
        self.page = page;
    }

    /// `$wp_query->comments`: the page's comments, each before its replies
    /// where they nest.
    fn shown(&self, threaded: bool) -> Vec<&Comment> {
        let top = self.top.iter().filter_map(|&at| self.all.get(at));
        if !threaded {
            return top.collect();
        }
        let mut replies: HashMap<u64, Vec<&Comment>> = HashMap::new();
        for comment in &self.all {
            replies.entry(comment.parent).or_default().push(comment);
        }
        let mut shown = Vec::with_capacity(self.all.len());
        let mut left: Vec<&Comment> = top.rev().collect();
        while let Some(comment) = left.pop() {
            shown.push(comment);
            let own = replies.remove(&comment.id).unwrap_or_default();
            left.extend(own.into_iter().rev());
        }
        shown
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
        }
    }

    /// The `cpage` query var as the comment tags read it: the page, 1 for
    /// none.
    pub(crate) fn cpage_or_first(&self) -> i64 {
        self.page.or_first()
    }

    /// `get_comment_pages_count()`: none where the page shows no comments.
    pub(crate) fn comment_pages(&self) -> i64 {
        if self.top.is_empty() { 0 } else { self.pages() }
    }

    /// `get_previous_comments_link( $label, $page )`: from `page` if given,
    /// else from the query var.
    pub(crate) fn older(
        &self,
        context: &Context<'_>,
        label: &str,
        page: Option<i64>,
    ) -> Option<String> {
        previous_link(context, page.unwrap_or(self.page.page), label)
    }

    /// `get_next_comments_link( $label, $max_page, $page )`: a page count the
    /// comment query did not make is 1, of a post with comments, and a page
    /// that is none is the first.
    pub(crate) fn newer(
        &self,
        context: &Context<'_>,
        label: &str,
        max_page: i64,
        page: Option<i64>,
    ) -> Option<String> {
        let max = if max_page != 0 {
            max_page
        } else {
            self.pages()
        };
        next_page_link(context, page.unwrap_or(self.cpage_or_first()), max, label)
    }
}

/// `get_next_comments_link()` where no comments were set up: from `page` if
/// given, else from the page the request names, up to `max`.
pub(crate) fn next_link(
    context: &Context<'_>,
    page: Option<i64>,
    max: i64,
    label: &str,
) -> Option<String> {
    let page = page.unwrap_or_else(|| cpage_var(context, 0).or_first());
    next_page_link(context, page, max, label)
}

fn next_page_link(context: &Context<'_>, page: i64, max: i64, label: &str) -> Option<String> {
    let next = page.saturating_add(1);
    (context.request.singular && next <= max)
        .then(|| comments_link(context, (next, max), label, "next_comments_link_attributes"))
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
        let previous = thread.older(context, "&laquo; Older Comments", None);
        let next = thread.newer(context, "Newer Comments &raquo;", 0, None);
        let nav = format!(
            "\t<div class=\"navigation\">\n\t\t<div class=\"alignleft\">{}</div>\n\t\t<div class=\"alignright\">{}</div>\n\t</div>",
            previous.unwrap_or_default(),
            next.unwrap_or_default()
        );
        out.push_str(&format!(
            "\t<h3 id=\"comments\">\n\t\t{}\t</h3>\n\n{nav}\n\n\t<ol class=\"commentlist\">\n\t",
            title(post)
        ));
        out.extend(thread.list(context, &ListArgs::html5()).0);
        out.push_str(&format!("\t</ol>\n\n{nav}\n\n"));
    }
    let mut out = out.into_bytes();
    out.extend(legacy_comment_form(context, post));
    out
}

/// The heading: how many responses the post has.
fn title(post: &Post) -> String {
    let title = String::from_utf8_lossy(&the_title(post)).into_owned();
    let count = comments_number(post);
    let number = count.to_int();
    match number {
        _ if count.as_bytes() == Some(b"1") => format!("One response to &#8220;{title}&#8221;"),
        1 => format!("1 response to &#8220;{title}&#8221;"),
        _ => format!(
            "{} responses to &#8220;{title}&#8221;",
            number_format(number)
        ),
    }
}

/// The `cpage` query var after `comments_template()`: what the request
/// names or else, with several pages, the page it sets.
#[derive(Clone)]
pub(crate) struct Cpage {
    page: i64,
    /// Whether PHP takes it for true, as `abc` is.
    truthy: bool,
    /// Set by `comments_template()`, as the request had none.
    set: bool,
}

impl Cpage {
    /// The page, 1 for one PHP takes for false.
    fn or_first(&self) -> i64 {
        if self.truthy { self.page } else { 1 }
    }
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

/// The page `get_comment_link()` reads from the `cpage` query var in a
/// list, the first of the oldest comments having none.
fn loop_page(context: &Context<'_>, var: &Cpage) -> i64 {
    let order = context.site.option("default_comments_page");
    let oldest = order.unwrap_or_default() == b"oldest";
    if oldest && var.page == 1 { 0 } else { var.page }
}

/// Whether `separate_comments()` puts `comment` under `kind`.
fn of_kind(comment: &Comment, kind: &[u8]) -> bool {
    let own = match &comment.comment_type[..] {
        own if is_empty_string(own) => b"comment",
        own => own,
    };
    match kind {
        b"all" => true,
        b"pings" => matches!(own, b"pingback" | b"trackback"),
        _ => own == kind,
    }
}

/// What `Walker_Comment::paged_walk()` is asked: the depth replies nest to
/// (0 for any, -1 for a flat list), the page and its size, and the orders.
struct Walk {
    max_depth: i64,
    page: i64,
    per_page: i64,
    reverse_top: bool,
    reverse_children: bool,
}

/// The replies left to list, by parent in the order PHP's array has them.
#[derive(Default)]
struct Replies<'a> {
    parents: Vec<u64>,
    of: HashMap<u64, Vec<&'a Comment>>,
}

impl<'a> Replies<'a> {
    fn push(&mut self, comment: &'a Comment) {
        self.of.entry(comment.parent).or_insert_with(|| {
            self.parents.push(comment.parent);
            Vec::new()
        });
        self.of.entry(comment.parent).or_default().push(comment);
    }

    /// `unset_children()`: takes every reply below `comment` away.
    fn unset(&mut self, comment: &Comment) {
        let mut left = vec![comment.id];
        while let Some(id) = left.pop() {
            let own = self.of.remove(&id).unwrap_or_default();
            left.extend(own.iter().map(|reply| reply.id));
        }
    }
}

/// How `Walker_Comment` prints a list.
struct List<'a, 'c> {
    context: &'a Context<'c>,
    /// The ids of those held for the commenter.
    held: &'a HashSet<u64>,
    /// The page `get_comment_link()` names with the list's arguments and
    /// without any, 0 for none.
    link_page: i64,
    listed_page: i64,
    args: &'a [(Key, Value)],
    max_depth: i64,
    /// The avatars' size, none for no avatars.
    avatar: Option<i64>,
    /// Whether replies nest in an `ol` rather than a `ul`.
    ol: bool,
    /// Whether items are divisions and replies do not nest in a list.
    div: bool,
    /// Whether pingbacks and trackbacks are the short `Pingback:` lines.
    short_ping: bool,
    html5: bool,
    /// The theme's callbacks for the items and their ends.
    item: Option<u32>,
    end: Option<u32>,
}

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
    /// `Walker_Comment::paged_walk()`.
    fn walk(&self, comments: &[&Comment], walk: &Walk) -> String {
        if walk.max_depth < -1 {
            return String::new();
        }
        let flat = walk.max_depth == -1;
        let mut top = Vec::new();
        let mut replies = Replies::default();
        for &comment in comments {
            if flat || comment.parent == 0 {
                top.push(comment);
            } else {
                replies.push(comment);
            }
        }
        let total = i64::try_from(top.len()).unwrap_or(i64::MAX);
        let (mut start, mut end) = (0, total);
        if walk.page >= 1 && walk.per_page >= 0 {
            start = (walk.page - 1).saturating_mul(walk.per_page);
            end = start.saturating_add(walk.per_page);
        }
        if walk.reverse_top {
            top.reverse();
            (start, end) = (total.saturating_sub(end), total.saturating_sub(start));
        }
        if walk.reverse_children {
            replies.of.values_mut().for_each(|own| own.reverse());
        }
        // `wp_list_comments()` starts its counts over.
        self.context.alternation.set((0, 0));
        let mut calls = self.item.is_some() || self.end.is_some();
        let _scope = calls.then(comment_list::open);
        let mut out = String::new();
        for (count, comment) in (0..).zip(top) {
            if count < start {
                // The last page lists the replies whose parents are gone.
                if end >= total {
                    replies.unset(comment);
                }
                continue;
            }
            if count >= end {
                break;
            }
            self.show(&mut out, &mut calls, comment, &mut replies);
        }
        if end >= total {
            let mut none = Replies::default();
            for parent in std::mem::take(&mut replies.parents) {
                for orphan in replies.of.remove(&parent).unwrap_or_default() {
                    self.show(&mut out, &mut calls, orphan, &mut none);
                }
            }
        }
        out
    }

    /// `Walker_Comment::display_element()` of `top` and its replies,
    /// without recursing: a level is open while its replies are on the
    /// stack. `calls` is whether the theme's callbacks still answer.
    fn show<'c>(
        &self,
        out: &mut String,
        calls: &mut bool,
        top: &'c Comment,
        replies: &mut Replies<'c>,
    ) {
        let mut steps = vec![Step::Show(top, 0)];
        while let Some(step) = steps.pop() {
            match step {
                Step::Show(comment, depth) => {
                    let own = replies.of.remove(&comment.id);
                    out.push_str(&self.start(calls, comment, depth, own.is_some()));
                    let below = i64::try_from(depth + 1).unwrap_or(i64::MAX);
                    let nested = self.max_depth == 0 || self.max_depth > below;
                    match own {
                        Some(own) if nested => {
                            if !self.div {
                                out.push_str(if self.ol {
                                    "<ol class=\"children\">\n"
                                } else {
                                    "<ul class=\"children\">\n"
                                });
                            }
                            steps.push(Step::CloseItem(comment, depth));
                            steps.push(Step::CloseLevel);
                            steps.extend(own.into_iter().rev().map(|c| Step::Show(c, depth + 1)));
                        }
                        // At the deepest level the replies follow in it.
                        Some(own) => {
                            out.push_str(&self.end(calls, comment, (depth, true)));
                            steps.extend(own.into_iter().rev().map(|c| Step::Show(c, depth)));
                        }
                        None => out.push_str(&self.end(calls, comment, (depth, false))),
                    }
                }
                Step::CloseLevel if self.div => {}
                Step::CloseLevel => out.push_str(if self.ol {
                    "</ol><!-- .children -->\n"
                } else {
                    "</ul><!-- .children -->\n"
                }),
                Step::CloseItem(comment, depth) => {
                    out.push_str(&self.end(calls, comment, (depth, true)));
                }
            }
        }
    }

    /// `Walker_Comment::start_el()`: the theme's callback prints the item,
    /// or core's markup does, for the rest of the list after a callback
    /// that did not answer.
    fn start(
        &self,
        calls: &mut bool,
        comment: &Comment,
        depth: usize,
        has_children: bool,
    ) -> String {
        if *calls {
            comment_list::start(comment, depth + 1, self.listed_page);
        }
        if let Some(number) = self.item.filter(|_| *calls) {
            let held = self.held.contains(&comment.id);
            let args = (self.args, i64::try_from(depth + 1).unwrap_or(i64::MAX));
            match ListArgs::call(number, (comment, held, has_children), args) {
                Some(item) => return item,
                None => *calls = false,
            }
        }
        self.own_item(comment, depth + 1, has_children)
    }

    /// `Walker_Comment::end_el()`: the theme's end callback, or the item's
    /// close; `depth` is the comment's, counting from 0.
    fn end(
        &self,
        calls: &mut bool,
        comment: &Comment,
        (depth, has_children): (usize, bool),
    ) -> String {
        if *calls {
            comment_list::ending(depth + 1);
        }
        if let Some(number) = self.end.filter(|_| *calls) {
            let held = self.held.contains(&comment.id);
            let args = (self.args, i64::try_from(depth).unwrap_or(i64::MAX));
            match ListArgs::call(number, (comment, held, has_children), args) {
                Some(end) => return end,
                None => *calls = false,
            }
        }
        if self.div { CLOSE_DIV } else { CLOSE_ITEM }.to_string()
    }

    /// The element of an item: `div` for that style, else `li`.
    fn tag(&self) -> &'static str {
        if self.div { "div" } else { "li" }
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

    /// Core's markup of an item at `depth`, left open.
    fn own_item(&self, comment: &Comment, depth: usize, has_children: bool) -> String {
        let ping = matches!(&comment.comment_type[..], b"pingback" | b"trackback");
        let short = self.short_ping && ping;
        let parent = if has_children && !short { "parent" } else { "" };
        let class = class_counting(self.context, comment, depth as u64, parent);
        if short {
            return self.ping(comment, &class);
        }
        self.item(comment, depth, &class)
    }

    /// `Walker_Comment::html5_comment()` or `comment()`, by the list's
    /// format, for a comment at `depth`.
    fn item(&self, comment: &Comment, depth: usize, class: &str) -> String {
        let context = self.context;
        let site = context.site;
        let commenter = &context.request.commenter;
        let show_pending = !is_empty_string(&commenter.author);
        let held = self.held.contains(&comment.id);
        let note = if is_empty_string(&commenter.email) {
            "Your comment is awaiting moderation. This is a preview; your comment will be visible after it has been approved."
        } else {
            "Your comment is awaiting moderation."
        };
        let avatar = self.avatar.map(|size| {
            let subject = Subject::Comment(comment);
            get_avatar(context, &subject, size, b"", "", "")
        });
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
        // Only the HTML5 markup keeps a reply from a held comment.
        let reply = if held && !show_pending && self.html5 {
            None
        } else {
            let url = || comment_link_at(context, comment, self.listed_page);
            let below = if self.div && !self.html5 {
                "comment"
            } else {
                "div-comment"
            };
            reply_link_to(
                context,
                comment,
                (below, depth, self.max_depth, false),
                &url,
            )
        };
        let edit = if self.html5 {
            ("Edit", " <span class=\"edit-link\">", "</span>")
        } else {
            ("(Edit)", " &nbsp;&nbsp;", "")
        };
        let edit = edit_comment_link(context, comment, edit);
        let reply = reply.map_or_else(String::new, |link| {
            format!(
                "<div class=\"reply\">{}</div>",
                String::from_utf8_lossy(&link)
            )
        });
        let date = super::get_comment_date(comment, b"", when_in("date_format").into_bytes());
        let time = super::get_comment_time(comment, b"", when_in("time_format").into_bytes());
        let (tag, id) = (self.tag(), comment.id);
        let avatar = avatar.unwrap_or_default();
        let (avatar, author) = (
            String::from_utf8_lossy(&avatar),
            String::from_utf8_lossy(&author),
        );
        let href = esc_url(&link);
        let (href, edit) = (
            String::from_utf8_lossy(&href),
            String::from_utf8_lossy(&edit),
        );
        let (date, time) = (
            String::from_utf8_lossy(&date),
            String::from_utf8_lossy(&time),
        );
        let text = String::from_utf8_lossy(&text);
        if !self.html5 {
            let (open, close) = if self.div {
                (String::new(), "")
            } else {
                (
                    format!("\t\t<div id=\"div-comment-{id}\" class=\"comment-body\">\n\t\t"),
                    "\t\t</div>\n\t\t",
                )
            };
            let moderation = if held {
                format!(
                    "\t\t<em class=\"comment-awaiting-moderation\">{note}</em>\n\t\t<br />\n\t\t"
                )
            } else {
                String::new()
            };
            return format!(
                "\t\t<{tag} class=\"{class}\" id=\"comment-{id}\">\n\t\t{open}\t\t<div class=\"comment-author vcard\">\n\t\t\t{avatar}\t\t\t<cite class=\"fn\">{author}</cite> <span class=\"says\">says:</span>\t\t</div>\n\t\t{moderation}\n\t\t<div class=\"comment-meta commentmetadata\">\n\t\t\t<a href=\"{href}\">{date} at {time}</a>{edit}\t\t</div>\n\n\t\t{text}\n\t\t{reply}\n\t\t{close}\t\t"
            );
        }
        let moderation = if held {
            format!("\t\t\t\t\t<em class=\"comment-awaiting-moderation\">{note}</em>\n\t\t\t\t\t")
        } else {
            String::new()
        };
        let c = super::get_comment_time(comment, b"c", when("c").into_bytes());
        let c = String::from_utf8_lossy(&c);
        format!(
            "\t\t<{tag} id=\"comment-{id}\" class=\"{class}\">\n\t\t\t<article id=\"div-comment-{id}\" class=\"comment-body\">\n\t\t\t\t<footer class=\"comment-meta\">\n\t\t\t\t\t<div class=\"comment-author vcard\">\n\t\t\t\t\t\t{avatar}\t\t\t\t\t\t<b class=\"fn\">{author}</b> <span class=\"says\">says:</span>\t\t\t\t\t</div><!-- .comment-author -->\n\n\t\t\t\t\t<div class=\"comment-metadata\">\n\t\t\t\t\t\t<a href=\"{href}\"><time datetime=\"{c}\">{date} at {time}</time></a>{edit}\t\t\t\t\t</div><!-- .comment-metadata -->\n\n\t\t\t\t\t{moderation}\t\t\t\t</footer><!-- .comment-meta -->\n\n\t\t\t\t<div class=\"comment-content\">\n\t\t\t\t\t{text}\t\t\t\t</div><!-- .comment-content -->\n\n\t\t\t\t{reply}\t\t\t</article><!-- .comment-body -->\n\t\t"
        )
    }
}

#[cfg(test)]
mod tests;
