// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_list_pages()` over `get_pages()` and `Walker_Page`, as the pages
//! widget calls it: no title item, every level, no dates.

use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use hyscribe_kses::{esc_attr, esc_url};
use hyscribe_model::hooks::{apply_filters, apply_filters_among, has_filter};
use hyscribe_model::{OrderBy, Post, PostQuery};
use hyscribe_phpser::{Key, Value, absint, php_trim, wp_parse_id_list};

use crate::blocks::is_pcre_space;
use crate::core_blocks::Context;
use crate::date;
use crate::formatting::{repeats, sanitize_text_field};
use crate::navigation::post_ancestors;
use crate::post::{title_filters, wp_post};
use crate::query_loop::order_by;

mod dropdown;

pub use dropdown::dropdown_pages;

/// `wp_list_pages( array( 'title_li' => '', 'echo' => 0, 'sort_column' =>
/// $sort_column, 'exclude' => $exclude ) )`: the published pages as nested
/// list items, sorted by the columns of `sort_column`; nothing without
/// pages.
pub(crate) fn wp_list_pages(context: &Context<'_>, sort_column: &[u8], exclude: &[u8]) -> Vec<u8> {
    let text = |text: &[u8]| Value::String(text.to_vec());
    let given = named(vec![
        ("title_li", text(b"")),
        ("echo", Value::Int(0)),
        ("sort_column", text(sort_column)),
        ("exclude", text(exclude)),
    ]);
    list_pages(context, &given).unwrap_or_default()
}

/// An array of named values.
pub(crate) fn named(entries: Vec<(&str, Value)>) -> Vec<(Key, Value)> {
    entries
        .into_iter()
        .map(|(name, value)| (Key::String(name.as_bytes().to_vec()), value))
        .collect()
}

/// The value `$args[ $name ]` holds.
pub(crate) fn get<'a>(args: &'a [(Key, Value)], name: &str) -> Option<&'a Value> {
    let key = Key::String(name.as_bytes().to_vec());
    args.iter().find(|(known, _)| *known == key).map(|(_, v)| v)
}

/// The string `$args[ $name ]` holds.
pub(crate) fn text_of(args: &[(Key, Value)], name: &str) -> Vec<u8> {
    get(args, name)
        .map(Value::to_php_string)
        .unwrap_or_default()
}

/// `$args[ $name ] = $value`.
pub(crate) fn put(args: &mut Vec<(Key, Value)>, name: &str, value: Value) {
    let key = Key::String(name.as_bytes().to_vec());
    match args.iter_mut().find(|(known, _)| *known == key) {
        Some((_, slot)) => *slot = value,
        None => args.push((key, value)),
    }
}

/// `wp_parse_args( $given, $defaults )`: the defaults, then the arguments.
pub(crate) fn parse_args(defaults: Vec<(Key, Value)>, given: &[(Key, Value)]) -> Vec<(Key, Value)> {
    let mut args = defaults;
    for (key, value) in given {
        match args.iter_mut().find(|(known, _)| known == key) {
            Some((_, slot)) => *slot = value.clone(),
            None => args.push((key.clone(), value.clone())),
        }
    }
    args
}

/// `wp_list_pages()`'s defaults.
fn list_defaults(context: &Context<'_>) -> Vec<(Key, Value)> {
    let text = |text: &[u8]| Value::String(text.to_vec());
    named(vec![
        ("depth", Value::Int(0)),
        ("show_date", text(b"")),
        (
            "date_format",
            text(&context.site.option("date_format").unwrap_or_default()),
        ),
        ("child_of", Value::Int(0)),
        ("exclude", text(b"")),
        ("title_li", text(b"Pages")),
        ("echo", Value::Int(1)),
        ("authors", text(b"")),
        ("sort_column", text(b"menu_order, post_title")),
        ("link_before", text(b"")),
        ("link_after", text(b"")),
        ("item_spacing", text(b"preserve")),
        ("walker", text(b"")),
    ])
}

/// Whether the host answers `args` as `get_pages()` does: published pages,
/// listed by its own walker. A page's meta is no visitor's to search, so
/// `meta_key` and `meta_value` are not taken.
fn ported(args: &[(Key, Value)]) -> bool {
    let empty = |name: &str| get(args, name).is_none_or(Value::is_empty);
    let only = |name: &str, one: &[u8]| {
        get(args, name).is_none_or(|v| matches!(v, Value::String(v) if v == one))
    };
    ["walker", "meta_key", "meta_value"].into_iter().all(empty)
        && only("post_type", b"page")
        && only("post_status", b"publish")
}

/// The page as the filters of a list are handed it: a list names pages the
/// visitor may not have opened, so one with a password crosses without its
/// content and excerpt.
fn handed_page(page: &Post) -> Value {
    if page.password.is_empty() {
        return wp_post(page);
    }
    wp_post(&Post {
        content: Vec::new(),
        excerpt: Vec::new(),
        ..page.clone()
    })
}

/// `wp_list_pages( $args )` with `echo` false, and what it filters: `None`
/// for an argument the host does not take ([`ported`], an author by login),
/// and for more around the links than may be printed.
pub(crate) fn list_pages(context: &Context<'_>, given: &[(Key, Value)]) -> Option<Vec<u8>> {
    let mut args = parse_args(list_defaults(context), given);
    if !ported(&args) {
        return None;
    }
    if !matches!(
        text_of(&args, "item_spacing").as_slice(),
        b"preserve" | b"discard"
    ) {
        put(
            &mut args,
            "item_spacing",
            Value::String(b"preserve".to_vec()),
        );
    }
    let excluded: Vec<Vec<u8>> = ids(&args, "exclude")
        .into_iter()
        .filter(|&id| id != 0)
        .map(|id| id.to_string().into_bytes())
        .collect();
    let excluded = apply_filters("wp_list_pages_excludes", excluded, &[]);
    put(&mut args, "exclude", Value::String(excluded.join(&b',')));
    put(&mut args, "hierarchical", Value::Int(0));
    let (places, pages): (Vec<usize>, Vec<Post>) =
        get_pages(&|query| context.site.query(query), "page", &args)?
            .into_iter()
            .unzip();
    let around =
        ["link_before", "link_after", "date_format"].map(|name| text_of(&args, name).len());
    if !repeats(pages.len(), around.iter().sum()) {
        return None;
    }
    let mut output = Vec::new();
    let title_li = get(&args, "title_li").is_some_and(|v| !v.is_empty());
    if !pages.is_empty() {
        if title_li {
            output.extend(b"<li class=\"pagenav\">");
            output.extend(text_of(&args, "title_li"));
            output.extend(b"<ul>");
        }
        output.extend(walk_page_tree(context, &pages, &args));
        if title_li {
            output.extend(b"</ul></li>");
        }
    }
    if !has_filter("wp_list_pages") {
        return Some(output);
    }
    let pages = Value::Array(
        pages
            .iter()
            .zip(&places)
            .map(|(page, &at)| (Key::Int(at as i64), handed_page(page)))
            .collect(),
    );
    let all = Value::Array(args);
    let filtered = apply_filters_among(
        "wp_list_pages",
        Value::String(output),
        &[&all, &pages],
        Vec::new(),
    );
    Some(filtered.to_php_string())
}

/// `walk_page_tree( $pages, $args['depth'], $current_page, $args )`, the
/// current page found as `wp_list_pages()` finds it.
fn walk_page_tree(context: &Context<'_>, pages: &[Post], args: &[(Key, Value)]) -> Vec<u8> {
    let request = context.request;
    let queried = request.queried_object_id;
    // is_page() or is_attachment(), or the page for posts.
    let current = if (request.singular
        && context
            .site
            .post(queried)
            .is_some_and(|post| post.post_type == "page" || post.post_type == "attachment"))
        || request.home
    {
        queried
    } else {
        0
    };
    let current_post = context.site.post(current);
    let mut with_children: Vec<u64> = Vec::new();
    for page in pages {
        if page.parent != 0 && !with_children.contains(&page.parent) {
            with_children.push(page.parent);
        }
    }
    let mut walked = args.to_vec();
    if !with_children.is_empty() {
        let children = with_children.iter();
        let children = children.map(|id| (Key::Int(id.cast_signed()), Value::Bool(true)));
        put(
            &mut walked,
            "pages_with_children",
            Value::Array(children.collect()),
        );
    }
    let (t, n) = if text_of(args, "item_spacing") == b"preserve" {
        ("\t", "\n")
    } else {
        ("", "")
    };
    let walker = Walker {
        context,
        current,
        ancestors: current_post
            .as_ref()
            .map(|post| post_ancestors(context.site, post))
            .unwrap_or_default(),
        current_parent: current_post.map(|post| post.parent),
        page_for_posts: context
            .site
            .option("page_for_posts")
            .map_or(0, |id| Value::String(id).to_int()),
        with_children,
        args: walked,
        spacing: (t, n),
    };
    let depth = get(args, "depth").map_or(0, Value::to_int);
    walker.walk(pages, depth)
}

/// `wp_parse_id_list( $args[ $name ] )`.
fn ids(args: &[(Key, Value)], name: &str) -> Vec<u64> {
    get(args, name).map(wp_parse_id_list).unwrap_or_default()
}

/// `get_pages( $args )` of the published posts of `kind`, read by `site`,
/// each with its key in PHP's array, which `exclude_tree` leaves gaps in.
/// `None` for an author named by login, which a theme may not look up.
fn get_pages(
    site: &dyn Fn(&PostQuery) -> Vec<Post>,
    kind: &str,
    args: &[(Key, Value)],
) -> Option<Vec<(usize, Post)>> {
    let int = |name: &str| get(args, name).map_or(0, Value::to_int);
    let mut query = PostQuery {
        post_types: vec![kind.into()],
        limit: u32::MAX,
        ..PostQuery::default()
    };
    let mut child_of = int("child_of");
    let mut tree = get(args, "hierarchical").is_none_or(|v| !v.is_empty());
    if child_of == 0 && int("parent") > 0 {
        tree = false;
    }
    // `include` leaves `child_of`, `parent` and `exclude` out.
    if get(args, "include").is_some_and(|v| !v.is_empty()) {
        child_of = 0;
        tree = false;
        query.include = Some(ids(args, "include"));
    } else {
        query.exclude = ids(args, "exclude");
        query.parents = match get(args, "parent") {
            Some(Value::Array(parents)) => parents.iter().map(|(_, id)| absint(id)).collect(),
            Some(parent) if parent.is_numeric() => {
                u64::try_from(parent.to_int()).into_iter().collect()
            }
            _ => Vec::new(),
        };
    }
    if get(args, "authors").is_some_and(|v| !v.is_empty()) {
        query.authors = ids(args, "authors");
        if query.authors.contains(&0) {
            return None;
        }
    }
    // `posts_per_page`, of which 0 and -1 are every page; only a page of
    // them starts at an offset.
    let number = int("number");
    if !matches!(number, 0 | -1) {
        query.limit = u32::try_from(number.unsigned_abs()).unwrap_or(u32::MAX);
        query.offset = u32::try_from(int("offset").unsigned_abs()).unwrap_or(u32::MAX);
    }
    query.order = page_order(args, &query);
    let mut pages = site(&query);
    match u64::try_from(child_of) {
        Ok(0) if !tree => {}
        Ok(id) => pages = page_children(id, &pages),
        // No page has a parent below 0.
        Err(_) => pages.clear(),
    }
    let mut excluded = HashSet::new();
    for id in ids(args, "exclude_tree") {
        excluded.insert(id);
        excluded.extend(page_children(id, &pages).iter().map(|page| page.id));
    }
    let kept = pages.into_iter().enumerate();
    Some(
        kept.filter(|(_, page)| !excluded.contains(&page.id))
            .collect(),
    )
}

/// The order `get_pages()` asks for: the columns of `sort_column`, each in
/// `sort_order`, or `post_title` for none.
fn page_order(args: &[(Key, Value)], query: &PostQuery) -> Vec<(OrderBy, bool)> {
    let order = get(args, "sort_order")
        .cloned()
        .unwrap_or_else(|| Value::String(b"ASC".to_vec()));
    let keys: Vec<(Key, Value)> = text_of(args, "sort_column")
        .split(|&b| b == b',' || is_pcre_space(b))
        .filter(|key| !key.is_empty())
        .map(|key| {
            // trim() also takes a NUL off the ends.
            let key: &[u8] = match php_trim(key) {
                b"post_modified_gmt" => b"post_modified",
                b"modified_gmt" => b"modified",
                key => key,
            };
            (Key::String(key.to_vec()), order.clone())
        })
        .collect();
    if keys.is_empty() {
        let ascending = order.is_empty() || order.to_php_string().eq_ignore_ascii_case(b"asc");
        return order_by(&Value::String(b"post_title".to_vec()), ascending, query);
    }
    order_by(&Value::Array(keys), true, query)
}

/// `get_page_children( $id, $pages )`: the pages of `pages` below `id`, each
/// followed by its own, once, as a chain of parents may be a circle.
fn page_children(id: u64, pages: &[Post]) -> Vec<Post> {
    let mut children: HashMap<u64, Vec<&Post>> = HashMap::new();
    for page in pages {
        children.entry(page.parent).or_default().push(page);
    }
    let mut to_look = children.remove(&id).unwrap_or_default();
    to_look.reverse();
    let mut found = Vec::new();
    while let Some(page) = to_look.pop() {
        found.push(page.clone());
        let below = children.remove(&page.id).unwrap_or_default();
        to_look.extend(below.into_iter().rev());
    }
    found
}

/// `Walker_Page`.
struct Walker<'a> {
    context: &'a Context<'a>,
    /// The page the request shows, or none.
    current: u64,
    /// The ids of the current page's ancestors, as `get_post_ancestors()` lists them.
    ancestors: Vec<u64>,
    /// Its parent, when it exists.
    current_parent: Option<u64>,
    /// `page_for_posts`, marked as the parent when no page is current.
    page_for_posts: i64,
    /// The pages some listed page has as its parent.
    with_children: Vec<u64>,
    /// The arguments a filter is handed, with `pages_with_children`.
    args: Vec<(Key, Value)>,
    /// `$t` and `$n`: a tab and a new line where `item_spacing` preserves.
    spacing: (&'static str, &'static str),
}

impl Walker<'_> {
    /// `Walker::walk()` to `max_depth` levels (0 for any, -1 for a flat
    /// list): the top level, each page followed by its children, then, for
    /// any depth, the pages whose parent was not reached, flat.
    fn walk(&self, pages: &[Post], max_depth: i64) -> Vec<u8> {
        let mut output = Vec::new();
        if max_depth < -1 {
            return output;
        }
        if max_depth == -1 {
            for page in pages {
                self.display(page, &mut Vec::new(), (0, 1), &mut output);
            }
            return output;
        }
        let top_parent = if pages.iter().any(|page| page.parent == 0) {
            0
        } else {
            walk_root(pages, |page| (page.id, page.parent)).unwrap_or(0)
        };
        let mut children: Vec<(u64, Vec<&Post>)> = Vec::new();
        let mut top = Vec::new();
        for page in pages {
            if page.parent == top_parent {
                top.push(page);
            } else {
                add_child(&mut children, page.parent, page);
            }
        }
        for page in top {
            self.display(page, &mut children, (0, max_depth), &mut output);
        }
        if max_depth == 0 {
            for (_, orphans) in std::mem::take(&mut children) {
                for page in orphans {
                    self.display(page, &mut Vec::new(), (0, 0), &mut output);
                }
            }
        }
        output
    }

    /// `display_element()`: `page` and, below it, its children.
    fn display(
        &self,
        page: &Post,
        children: &mut Vec<(u64, Vec<&Post>)>,
        (depth, max_depth): (usize, i64),
        output: &mut Vec<u8>,
    ) {
        let (t, n) = self.spacing;
        self.start_el(page, depth, output);
        let deeper = max_depth == 0 || max_depth > depth as i64 + 1;
        if let Some(at) = children
            .iter()
            .position(|(parent, _)| *parent == page.id)
            .filter(|_| deeper && depth < MAX_TREE_DEPTH)
        {
            let (_, below) = children.remove(at);
            let indent = t.repeat(depth);
            output.extend(format!("{n}{indent}<ul class='children'>{n}").into_bytes());
            for child in below {
                self.display(child, children, (depth + 1, max_depth), output);
            }
            output.extend(format!("{indent}</ul>{n}").into_bytes());
        }
        output.extend(format!("</li>{n}").into_bytes());
    }

    /// `Walker_Page::start_el()`: the item and its link.
    fn start_el(&self, page: &Post, depth: usize, output: &mut Vec<u8>) {
        let mut classes = vec!["page_item".to_string(), format!("page-item-{}", page.id)];
        if self.with_children.contains(&page.id) {
            classes.push("page_item_has_children".into());
        }
        if self.current != 0 {
            if self.ancestors.contains(&page.id) {
                classes.push("current_page_ancestor".into());
            }
            if page.id == self.current {
                classes.push("current_page_item".into());
            } else if self.current_parent == Some(page.id) {
                classes.push("current_page_parent".into());
            }
        } else if i64::try_from(page.id) == Ok(self.page_for_posts) {
            classes.push("current_page_parent".into());
        }
        // Made for a callback alone: it copies the page and every argument.
        let filtered = |hook: &str, value: Value| {
            let handed: [&dyn Any; 4] = [
                &handed_page(page),
                &(depth as i64),
                &Value::Array(self.args.clone()),
                &(self.current as i64),
            ];
            apply_filters_among(hook, value, &handed, Vec::new())
        };
        let classes = if has_filter("page_css_class") {
            let list = Value::Array(
                classes
                    .iter()
                    .enumerate()
                    .map(|(at, class)| {
                        (
                            Key::Int(at as i64),
                            Value::String(class.as_bytes().to_vec()),
                        )
                    })
                    .collect(),
            );
            let filtered = filtered("page_css_class", list);
            let classes: Vec<Vec<u8>> = filtered
                .as_array()
                .unwrap_or_default()
                .iter()
                .map(|(_, class)| class.to_php_string())
                .collect();
            classes.join(&b' ')
        } else {
            classes.join(" ").into_bytes()
        };
        let classes = if classes.is_empty() || classes == b"0" {
            String::new()
        } else {
            format!(" class=\"{}\"", esc_attr(&classes))
        };
        let title = if page.title.is_empty() {
            format!("#{} (no title)", page.id).into_bytes()
        } else {
            page.title.clone()
        };
        let aria = if page.id == self.current { "page" } else { "" };
        let mut atts = named(vec![
            ("href", Value::String(self.context.permalink(page))),
            ("aria-current", Value::String(aria.as_bytes().to_vec())),
        ]);
        if has_filter("page_menu_link_attributes") {
            let filtered = filtered("page_menu_link_attributes", Value::Array(atts));
            atts = filtered.as_array().unwrap_or_default().to_vec();
        }
        let mut attributes = Vec::new();
        for (name, value) in &atts {
            let scalar = matches!(
                value,
                Value::String(_) | Value::Int(_) | Value::Float(_) | Value::Bool(_)
            );
            if scalar
                && !matches!(value, Value::Bool(false))
                && !matches!(value, Value::String(text) if text.is_empty())
            {
                let name = name.to_php_string();
                let value = value.to_php_string();
                attributes.push(b' ');
                attributes.extend(&name);
                attributes.extend(b"=\"");
                match name.as_slice() {
                    b"href" => attributes.extend(esc_url(&value)),
                    _ => attributes.extend(esc_attr(&value).into_bytes()),
                }
                attributes.push(b'"');
            }
        }
        let (t, _) = self.spacing;
        output.extend(t.repeat(depth).into_bytes());
        output.extend(b"<li");
        output.extend(classes.into_bytes());
        output.extend(b"><a");
        output.extend(attributes);
        output.push(b'>');
        output.extend(text_of(&self.args, "link_before"));
        output.extend(title_filters(&title, page.id.cast_signed()));
        output.extend(text_of(&self.args, "link_after"));
        output.extend(b"</a>");
        if get(&self.args, "show_date").is_some_and(|v| !v.is_empty()) {
            let time = if text_of(&self.args, "show_date") == b"modified" {
                &page.modified
            } else {
                &page.date
            };
            let format = String::from_utf8_lossy(&text_of(&self.args, "date_format")).into_owned();
            output.push(b' ');
            output.extend(date::format(&format, time, self.context.zone()).into_bytes());
        }
    }
}

/// `wp_page_menu( $args )` with `echo` false: the pages as a menu, `None`
/// where the pages list would not be ported.
pub(crate) fn wp_page_menu(context: &Context<'_>, given: &[(Key, Value)]) -> Option<Vec<u8>> {
    let text = |text: &[u8]| Value::String(text.to_vec());
    let defaults = named(vec![
        ("sort_column", text(b"menu_order, post_title")),
        ("menu_id", text(b"")),
        ("menu_class", text(b"menu")),
        ("container", text(b"div")),
        ("echo", Value::Bool(true)),
        ("link_before", text(b"")),
        ("link_after", text(b"")),
        ("before", text(b"<ul>")),
        ("after", text(b"</ul>")),
        ("item_spacing", text(b"discard")),
        ("walker", text(b"")),
    ]);
    let mut args = parse_args(defaults, given);
    if !matches!(
        text_of(&args, "item_spacing").as_slice(),
        b"preserve" | b"discard"
    ) {
        put(&mut args, "item_spacing", text(b"discard"));
    }
    let n = if text_of(&args, "item_spacing") == b"preserve" {
        "\n"
    } else {
        ""
    };
    if has_filter("wp_page_menu_args") {
        let filtered =
            apply_filters_among("wp_page_menu_args", Value::Array(args), &[], Vec::new());
        args = filtered.as_array().unwrap_or_default().to_vec();
    }
    let mut menu = Vec::new();
    let mut list_args = args.clone();
    let show_home = get(&args, "show_home").filter(|v| !v.is_empty());
    if let Some(show_home) = show_home {
        let words = match show_home {
            Value::Bool(true) | Value::Int(1) => b"Home".to_vec(),
            Value::String(one) if one == b"1" => b"Home".to_vec(),
            other => other.to_php_string(),
        };
        let class = if context.request.front_page && context.request.paged <= 1 {
            "class=\"current_page_item\""
        } else {
            ""
        };
        menu.extend(format!("<li {class}><a href=\"").into_bytes());
        menu.extend(esc_url(&[&context.site.home_url()[..], b"/"].concat()));
        menu.extend(b"\">");
        menu.extend(text_of(&args, "link_before"));
        menu.extend(words);
        menu.extend(text_of(&args, "link_after"));
        menu.extend(b"</a></li>");
        // If the front page is a page, add it to the exclude list.
        if context.site.option("show_on_front").as_deref() == Some(b"page".as_slice()) {
            let front = context.site.option("page_on_front").unwrap_or_default();
            let excluded = ids(&list_args, "exclude").into_iter().map(u64::cast_signed);
            let excluded = excluded.chain([Value::String(front).to_int()]);
            let excluded = (0..)
                .zip(excluded)
                .map(|(at, id)| (Key::Int(at), Value::Int(id)));
            put(&mut list_args, "exclude", Value::Array(excluded.collect()));
        }
    }
    put(&mut list_args, "echo", Value::Bool(false));
    put(&mut list_args, "title_li", text(b""));
    menu.extend(list_pages(context, &list_args)?);
    let mut container = sanitize_text_field(&text_of(&args, "container"));
    // Fallback in case `wp_nav_menu()` was called without a container.
    if container.is_empty() {
        container = b"div".to_vec();
    }
    if !menu.is_empty() {
        // wp_nav_menu() doesn't set before and after.
        let nav_fallback = get(&args, "fallback_cb")
            .is_some_and(|v| matches!(v, Value::String(name) if name == b"wp_page_menu"));
        if nav_fallback && container != b"ul" {
            put(
                &mut args,
                "before",
                Value::String(format!("<ul>{n}").into_bytes()),
            );
            put(&mut args, "after", text(b"</ul>"));
        }
        menu = [text_of(&args, "before"), menu, text_of(&args, "after")].concat();
    }
    let mut attrs = Vec::new();
    for (name, key) in [("id", "menu_id"), ("class", "menu_class")] {
        if get(&args, key).is_some_and(|v| !v.is_empty()) {
            attrs.extend(format!(" {name}=\"").into_bytes());
            attrs.extend(esc_attr(&text_of(&args, key)).into_bytes());
            attrs.push(b'"');
        }
    }
    let menu = [
        &b"<"[..],
        &container,
        &attrs,
        b">",
        &menu,
        b"</",
        &container,
        b">",
        n.as_bytes(),
    ]
    .concat();
    let all = Value::Array(args);
    let menu = apply_filters_among("wp_page_menu", Value::String(menu), &[&all], Vec::new());
    Some(menu.to_php_string())
}

/// How many levels of a tree the walkers nest: what lies deeper is listed flat
/// after the rest (pages, terms and menu items with no depth limit) or left out
/// (page lists, menus with a depth), so a stored chain cannot overflow the stack.
pub(crate) const MAX_TREE_DEPTH: usize = 64;

/// Adds `item` to the children of `parent`, a group made when it is the
/// first, so the groups keep the order their first child came in.
pub(crate) fn add_child<T>(children: &mut Vec<(u64, Vec<T>)>, parent: u64, item: T) {
    match children.iter_mut().find(|(id, _)| *id == parent) {
        Some((_, siblings)) => siblings.push(item),
        None => children.push((parent, vec![item])),
    }
}

/// The parent whose children `Walker::walk()` takes as the top level of
/// `items` where none is top level: that of the first item whose parent is
/// not listed, else the first's. `node` is an item's ID and its parent's.
pub(crate) fn walk_root<'a, T, K: Eq + Hash>(
    items: &'a [T],
    node: impl Fn(&'a T) -> (K, K),
) -> Option<K> {
    let listed: HashSet<K> = items.iter().map(|item| node(item).0).collect();
    let mut parents = items.iter().map(|item| node(item).1);
    let first = items.first().map(|item| node(item).1);
    parents.find(|parent| !listed.contains(parent)).or(first)
}

#[cfg(test)]
mod tests;
