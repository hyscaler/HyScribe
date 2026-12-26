// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_list_pages()` over `get_pages()` and `Walker_Page`, as the pages
//! widget calls it: no title item, every level, no dates.

use std::any::Any;

use hyscribe_kses::{esc_attr, esc_url};
use hyscribe_model::hooks::{apply_filters, apply_filters_among, has_filter};
use hyscribe_model::{Post, PostQuery};
use hyscribe_phpser::{Key, Value, php_trim};

use crate::blocks::is_pcre_space;
use crate::core_blocks::Context;
use crate::date;
use crate::formatting::{repeats, sanitize_text_field};
use crate::navigation::post_ancestors;
use crate::post::{title_filters, wp_post};
use crate::query_loop::order_by;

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

/// The arguments of `get_pages()` that change which pages it finds, none of
/// which is ported.
const PAGE_QUERY: [&str; 9] = [
    "include",
    "exclude_tree",
    "number",
    "offset",
    "meta_key",
    "meta_value",
    "parent",
    "post_type",
    "post_status",
];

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
/// for an argument that picks other pages, another walker or an order the
/// host does not make, and for more around the links than may be printed.
pub(crate) fn list_pages(context: &Context<'_>, given: &[(Key, Value)]) -> Option<Vec<u8>> {
    let mut args = parse_args(list_defaults(context), given);
    if get(&args, "child_of").is_some_and(|v| !v.is_empty())
        || get(&args, "authors").is_some_and(|v| !v.is_empty())
        || get(&args, "walker").is_some_and(|v| !v.is_empty())
        || PAGE_QUERY.iter().any(|name| get(&args, name).is_some())
        || get(&args, "sort_order").is_some_and(|v| v.to_php_string() != b"ASC")
    {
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
    // Sanitize, mostly to keep spaces out.
    let exclude: Vec<u8> = text_of(&args, "exclude")
        .into_iter()
        .filter(|b| b.is_ascii_digit() || *b == b',')
        .collect();
    let excluded: Vec<Vec<u8>> = if exclude.is_empty() || exclude == b"0" {
        Vec::new()
    } else {
        exclude.split(|&b| b == b',').map(<[u8]>::to_vec).collect()
    };
    let excluded = apply_filters("wp_list_pages_excludes", excluded, &[]);
    put(&mut args, "exclude", Value::String(excluded.join(&b',')));
    put(&mut args, "hierarchical", Value::Int(0));
    let pages = get_pages(
        context,
        &text_of(&args, "sort_column"),
        &text_of(&args, "exclude"),
    );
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
            .enumerate()
            .map(|(at, page)| (Key::Int(at as i64), handed_page(page)))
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
    put(
        &mut walked,
        "pages_with_children",
        Value::Array(
            with_children
                .iter()
                .map(|id| (Key::Int(id.cast_signed()), Value::Bool(true)))
                .collect(),
        ),
    );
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

/// `get_pages()` with the published pages, no tree, and `sort_column` and
/// `exclude` as given.
fn get_pages(context: &Context<'_>, sort_column: &[u8], exclude: &[u8]) -> Vec<Post> {
    // wp_list_pages() keeps digits and commas; wp_parse_id_list() then
    // takes each number through absint().
    let exclude: Vec<u8> = exclude
        .iter()
        .copied()
        .filter(|b| b.is_ascii_digit() || *b == b',')
        .collect();
    let exclude = exclude
        .split(|&b| b == b',')
        .filter(|id| !id.is_empty())
        .map(|id| Value::String(id.to_vec()).to_int().unsigned_abs())
        .collect();
    // wp_parse_list(), all ascending (a repeated key orders nothing
    // more); none leaves the query's own `post_title`.
    let keys: Vec<(Key, Value)> = sort_column
        .split(|&b| b == b',' || is_pcre_space(b))
        .filter(|key| !key.is_empty())
        .map(|key| {
            // trim() also takes a NUL off the ends.
            let key: &[u8] = match php_trim(key) {
                b"post_modified_gmt" => b"post_modified",
                b"modified_gmt" => b"modified",
                key => key,
            };
            (Key::String(key.to_vec()), Value::String(b"ASC".to_vec()))
        })
        .collect();
    let by = if keys.is_empty() {
        Value::String(b"post_title".to_vec())
    } else {
        Value::Array(keys)
    };
    let mut query = PostQuery {
        post_types: vec!["page".into()],
        exclude,
        limit: u32::MAX,
        ..PostQuery::default()
    };
    query.order = order_by(&by, true, &query);
    context.site.query(&query)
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
        // Without a top level page, those sharing the first's parent are
        // the top level.
        let top_parent = if pages.iter().any(|page| page.parent == 0) {
            0
        } else {
            pages.first().map_or(0, |page| page.parent)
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
        output.extend(title_filters(&title));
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
            let mut exclude = text_of(&list_args, "exclude");
            if get(&list_args, "exclude").is_some_and(|v| !v.is_empty()) {
                exclude.push(b',');
            } else {
                exclude.clear();
            }
            exclude.extend(context.site.option("page_on_front").unwrap_or_default());
            put(&mut list_args, "exclude", Value::String(exclude));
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

#[cfg(test)]
mod tests;
