// SPDX-License-Identifier: AGPL-3.0-or-later

//! The query pagination blocks of a query that inherits the main one, with
//! plain permalinks.

use hyscribe_html::TagProcessor;
use hyscribe_kses::{esc_html, esc_url};
use hyscribe_phpser::{
    Key, Value, add_query_arg, add_query_values, parse_str, remove_query_arg, urlencode_deep,
};

use crate::blocks::Block;
use crate::core_blocks::{number_format, prepared, render};
use crate::formatting::{encode_ampersands, html_entity_decode};
use crate::permalinks::Permalinks;
use crate::query_loop::{inherits, own_counts, own_page, own_query};
use crate::site::{Request, Site};
use crate::supports::get_block_wrapper_attributes;
use crate::template::Renderer;

impl Renderer<'_> {
    /// The query pagination block; its links get its `paginationArrow`
    /// and `showLabel` as context.
    pub(crate) fn query_pagination(&mut self, block: &Block) -> Vec<u8> {
        let name = "core/query-pagination";
        let parsed = block.attrs.as_deref().unwrap_or_default();
        let outer = self.query_pagination.replace(prepared(name, parsed));
        let content = self.saved_markup(block);
        self.query_pagination = outer;
        render(&self.context, name, parsed, &content).unwrap_or_default()
    }

    /// `render_block_core_query_pagination_previous()`.
    pub(crate) fn query_pagination_previous(&mut self, block: &Block) -> Vec<u8> {
        self.read_query(block);
        let content = self.previous_link(block);
        self.enhanced_link(content, b"wp-block-query-pagination-previous", b"previous")
    }

    /// `render_block_core_query_pagination_next()`.
    pub(crate) fn query_pagination_next(&mut self, block: &Block) -> Vec<u8> {
        self.read_query(block);
        let content = self.next_link(block);
        self.enhanced_link(content, b"wp-block-query-pagination-next", b"next")
    }

    /// The query block has enhanced pagination: the context's
    /// `enhancedPagination`.
    fn enhanced(&self) -> bool {
        self.context
            .query
            .as_ref()
            .is_some_and(|query| query.enhanced_pagination)
    }

    /// The directives the enhanced pagination of a query puts on its
    /// previous or next link, for the client-side router.
    fn enhanced_link(&self, content: Vec<u8>, class: &[u8], direction: &[u8]) -> Vec<u8> {
        if !self.enhanced() {
            return content;
        }
        let mut tags = TagProcessor::new(&content);
        if !tags.next_tag(Some(b"a"), Some(class)) {
            return content;
        }
        tags.set_attribute(b"data-wp-key", &[b"query-pagination-", direction].concat());
        tags.set_attribute(b"data-wp-on--click", b"core/query::actions.navigate");
        tags.set_attribute(b"data-wp-on--mouseenter", b"core/query::actions.prefetch");
        tags.set_attribute(b"data-wp-watch", b"core/query::callbacks.prefetch");
        tags.get_updated_html().to_vec()
    }

    /// The numbers' links with the enhanced pagination's keys, and its
    /// click handler on each link.
    fn enhanced_numbers(&self, numbers: Vec<u8>) -> Vec<u8> {
        if !self.enhanced() {
            return numbers;
        }
        let mut tags = TagProcessor::new(&numbers);
        let mut index = 0;
        while tags.next_tag(None, Some(b"page-numbers")) {
            // PHP skips a link that already has a key; the paginator's own never do.
            tags.set_attribute(b"data-wp-key", format!("index-{index}").as_bytes());
            index += 1;
            if tags.get_tag().as_deref() == Some(&b"A"[..]) {
                tags.set_attribute(b"data-wp-on--click", b"core/query::actions.navigate");
            }
        }
        tags.get_updated_html().to_vec()
    }

    /// The previous page link, before any enhanced pagination directives.
    fn previous_link(&self, block: &Block) -> Vec<u8> {
        let request = self.context.request;
        let name = "core/query-pagination-previous";
        let (wrapper, label) = self.link_parts(name, block, b"Previous Page");
        let label = [self.query_arrow("previous"), label].concat();
        if inherits(&self.context) {
            // get_previous_posts_link()
            if is_single(request) || request.paged <= 1 {
                return Vec::new();
            }
            let href = esc_url(&self.page_link(request.paged - 1));
            return link(&href, &wrapper, &encode_ampersands(&label, false));
        }
        let (key, page) = own_page(&self.context);
        let total = self.total(own_counts(&self.context, page).2);
        if page <= 1 || page > total {
            return Vec::new();
        }
        link(&own_link(request, &key, page - 1), &wrapper, &label)
    }

    /// The next page link, before any enhanced pagination directives.
    fn next_link(&self, block: &Block) -> Vec<u8> {
        let request = self.context.request;
        let name = "core/query-pagination-next";
        let (wrapper, label) = self.link_parts(name, block, b"Next Page");
        let label = [label, self.query_arrow("next")].concat();
        if inherits(&self.context) {
            // get_next_posts_link(), up to the query's `pages` if fewer
            let next = request.paged.max(1) + 1;
            let max = i64::try_from(request.max_pages).unwrap_or(i64::MAX);
            if is_single(request) || i64::try_from(next).unwrap_or(i64::MAX) > self.total(max) {
                return Vec::new();
            }
            let href = esc_url(&self.page_link(next));
            return link(&href, &wrapper, &encode_ampersands(&label, false));
        }
        // Past the query's `pages`, or on its last page, there is no next.
        let (key, page) = own_page(&self.context);
        let pages = self.query_pages();
        if pages != 0 && pages <= page {
            return Vec::new();
        }
        let max = own_counts(&self.context, page).2;
        if max == 0 || max == page {
            return Vec::new();
        }
        link(&own_link(request, &key, page + 1), &wrapper, &label)
    }

    /// `render_block_core_query_pagination_numbers()`.
    pub(crate) fn query_pagination_numbers(&mut self, block: &Block) -> Vec<u8> {
        self.read_query(block);
        let name = "core/query-pagination-numbers";
        let parsed = block.attrs.as_deref().unwrap_or_default();
        let mid_size = prepared(name, parsed)
            .get_str("midSize")
            .map_or(2, Value::to_int);
        let request = self.context.request;
        let home = self.home();
        let numbers = if inherits(&self.context) {
            let max = i64::try_from(request.max_pages).unwrap_or(i64::MAX);
            let numbers = Numbers {
                base: None,
                pretty: self
                    .pretty()
                    .map(|(slash, index)| (self.page_link(1), slash, index)),
                key: b"paged".to_vec(),
                args: Vec::new(),
                current: request.paged.max(1),
                total: self.total(max),
                mid_size,
            };
            numbers.links(request, &home)
        } else {
            let (key, page) = own_page(&self.context);
            let total = self.total(own_counts(&self.context, page).2);
            // `paged`, which a query that inherits reads, stays on the links.
            let paged = request
                .get
                .get_str("paged")
                .map(Value::to_int)
                .filter(|&n| n != 0);
            let args = match paged {
                Some(paged) => vec![(string_key(b"paged"), Value::Int(paged))],
                None if page != 1 => vec![(string_key(b"cst"), Value::String(Vec::new()))],
                None => Vec::new(),
            };
            let current = u64::try_from(page.max(1)).unwrap_or(1);
            let numbers = Numbers {
                base: Some(Vec::new()),
                pretty: None,
                key,
                args,
                current,
                total,
                mid_size,
            };
            numbers.links(request, &home)
        };
        if numbers.is_empty() {
            return Vec::new();
        }
        let numbers = self.enhanced_numbers(numbers);
        let wrapper = get_block_wrapper_attributes(name, parsed, &[], &self.context.theme.global);
        [
            b"<div ".as_slice(),
            wrapper.as_bytes(),
            b">",
            &numbers,
            b"</div>",
        ]
        .concat()
    }

    /// The query's `pages`, as `(int)` casts it.
    fn query_pages(&self) -> i64 {
        own_query(&self.context)
            .get_str("pages")
            .map_or(0, Value::to_int)
    }

    /// The pages there are: `max`, or the query's `pages` when that is set
    /// and fewer; a negative `pages` leaves none.
    fn total(&self, max: i64) -> i64 {
        let pages = self.query_pages();
        if pages == 0 { max } else { pages.min(max) }
    }

    fn home(&self) -> Vec<u8> {
        self.context.site.home_url()
    }

    /// Whether permalinks are pretty, and then whether they end in a slash
    /// and whether they go through `index.php`.
    fn pretty(&self) -> Option<(bool, bool)> {
        let structure = self.context.site.option("permalink_structure");
        let structure = structure.unwrap_or_default();
        let index = Permalinks::new(&String::from_utf8_lossy(&structure), "", "").index();
        (!structure.is_empty()).then(|| (structure.ends_with(b"/"), index))
    }

    /// `get_pagenum_link( $page )` of the main query, pretty or plain.
    fn page_link(&self, page: u64) -> Vec<u8> {
        pagenum(self.context.site, self.context.request, page)
    }

    /// A link's wrapper attributes and label: the `label` attribute, or
    /// `default`, which only names the link when the label is hidden.
    fn link_parts(&self, name: &str, block: &Block, default: &[u8]) -> (Vec<u8>, Vec<u8>) {
        let parsed = block.attrs.as_deref().unwrap_or_default();
        let mut wrapper =
            get_block_wrapper_attributes(name, parsed, &[], &self.context.theme.global)
                .into_bytes();
        let text = prepared(name, parsed)
            .get_str("label")
            .filter(|label| !label.is_empty())
            .map_or_else(
                || default.to_vec(),
                |l| esc_html(&l.to_php_string()).into_bytes(),
            );
        let shown = self
            .query_pagination
            .as_ref()
            .and_then(|p| p.get_str("showLabel"))
            .is_none_or(|v| !v.is_empty());
        if shown {
            (wrapper, text)
        } else {
            wrapper.extend_from_slice(&[b" aria-label=\"", &text[..], b"\""].concat());
            (wrapper, Vec::new())
        }
    }

    /// `get_query_pagination_arrow()`.
    fn query_arrow(&self, direction: &str) -> Vec<u8> {
        let arrow = self
            .query_pagination
            .as_ref()
            .and_then(|p| p.get_str("paginationArrow"));
        arrow_span("query", arrow, direction)
    }
}

/// A pagination link's arrow: `arrow` (`arrow` or `chevron`) for `block`
/// (`comments` or `query`), pointing `direction`; none for other arrows.
pub(crate) fn arrow_span(block: &str, arrow: Option<&Value>, direction: &str) -> Vec<u8> {
    let arrow = arrow.map(Value::to_php_string);
    let (symbol, kind) = match (arrow.as_deref(), direction) {
        (Some(b"arrow"), "next") => ("→", "arrow"),
        (Some(b"arrow"), _) => ("←", "arrow"),
        (Some(b"chevron"), "next") => ("»", "chevron"),
        (Some(b"chevron"), _) => ("«", "chevron"),
        _ => return Vec::new(),
    };
    format!(
        "<span class='wp-block-{block}-pagination-{direction}-arrow is-arrow-{kind}' aria-hidden='true'>{symbol}</span>"
    )
    .into_bytes()
}

/// `is_single()`: a post, not a page, is the main query's.
pub(crate) fn is_single(request: &Request) -> bool {
    request.singular
        && !request.attachment_page
        && request.posts.first().is_some_and(|p| p.post_type != "page")
}

/// The previous or next posts link, `href` already escaped.
pub(crate) fn link(href: &[u8], wrapper: &[u8], label: &[u8]) -> Vec<u8> {
    [
        b"<a href=\"".as_slice(),
        href,
        b"\" ",
        wrapper,
        b">",
        label,
        b"</a>",
    ]
    .concat()
}

/// A page of a query of its own: `add_query_arg( $key, $page )` on the
/// request, escaped.
fn own_link(request: &Request, key: &[u8], page: i64) -> Vec<u8> {
    esc_url(&add_query_arg(
        &[(key, Some(page.to_string().as_bytes()))],
        &request.uri,
    ))
}

fn string_key(key: &[u8]) -> Key {
    Key::String(key.to_vec())
}

/// `get_pagenum_link( $page )`, escaped, pretty or plain.
pub(crate) fn pagenum(site: &dyn Site, request: &Request, page: u64) -> Vec<u8> {
    esc_url(&pagenum_raw(site, request, page))
}

/// [`pagenum`] before `esc_url()`: `$result` of `get_pagenum_link()`, which
/// its filter and `sanitize_url()` take.
pub(crate) fn pagenum_raw(site: &dyn Site, request: &Request, page: u64) -> Vec<u8> {
    let home = site.home_url();
    let structure = site.option("permalink_structure").unwrap_or_default();
    let structure = String::from_utf8_lossy(&structure);
    Permalinks::new(&structure, "", "")
        .pagenum_link(&String::from_utf8_lossy(&home), &request.uri, page)
        .map_or_else(
            || pagenum_link_raw(request, &home, page),
            String::into_bytes,
        )
}

/// `get_pagenum_link( $page )` with plain permalinks: the request without
/// `paged`, on the home URL, with `paged` set past the first page.
pub(crate) fn pagenum_link(request: &Request, home: &[u8], page: u64) -> Vec<u8> {
    esc_url(&pagenum_link_raw(request, home, page))
}

/// [`pagenum_link`] before `esc_url()`.
fn pagenum_link_raw(request: &Request, home: &[u8], page: u64) -> Vec<u8> {
    let uri = remove_query_arg(&[b"paged"], &request.uri);
    let path = home_path(home);
    let uri = uri
        .get(..path.len())
        .filter(|prefix| prefix.eq_ignore_ascii_case(&path))
        .and_then(|_| uri.get(path.len()..))
        .unwrap_or(&uri);
    let start = uri.iter().position(|&b| b != b'/').unwrap_or(uri.len());
    let mut base = home.strip_suffix(b"/").unwrap_or(home).to_vec();
    base.push(b'/');
    base.extend_from_slice(uri.get(start..).unwrap_or_default());
    if page > 1 {
        add_query_arg(&[(b"paged", Some(page.to_string().as_bytes()))], &base)
    } else {
        base
    }
}

/// The path of the home URL, `parse_url( home_url() )['path'] ?? ''`.
pub(crate) fn home_path(home: &[u8]) -> Vec<u8> {
    // `scheme:`, the empty part before the host, the host, then the path.
    home.splitn(4, |&b| b == b'/')
        .nth(3)
        .map_or_else(Vec::new, |path| [b"/", path].concat())
}

/// `paginate_links()` without previous and next links: `base` (the request's
/// path when `None`), with `?<key>=<n>` past the first page, then `args` and
/// the request's query without `key`, on every link.
struct Numbers {
    base: Option<Vec<u8>>,
    /// Pretty permalinks' first page link, whether they end in a slash and
    /// whether they go through `index.php`: `page/<n>` follows the base, as
    /// `paginate_links()`'s format there, after `index.php/` where the
    /// first page's link has none.
    pretty: Option<(Vec<u8>, bool, bool)>,
    key: Vec<u8>,
    args: Vec<(Key, Value)>,
    current: u64,
    total: i64,
    mid_size: i64,
}

impl Numbers {
    /// The page numbers, current and ends shown, `mid_size` either side of
    /// the current page.
    fn links(mut self, request: &Request, home: &[u8]) -> Vec<u8> {
        let total = u64::try_from(self.total).unwrap_or(0);
        if total < 2 {
            return Vec::new();
        }
        let (mut path, query) = match &self.pretty {
            Some((first, ..)) => split_url(first),
            None => current_url(request, home),
        };
        // Without a slash after the permalinks, the slash is the format's.
        let bare = matches!(self.pretty, Some((_, false, _)));
        while path.last() == Some(&b'/') {
            path.pop();
        }
        if !bare {
            path.push(b'/');
        }
        let base = self.base.take().unwrap_or(path);
        // array_merge(): a later string key replaces an earlier one in
        // place; integer keys are appended, numbered from 0.
        let key = string_key(&self.key);
        let mut index = 0;
        for (name, value) in query
            .as_array()
            .unwrap_or_default()
            .iter()
            .filter(|(k, _)| *k != key)
        {
            match (name, self.args.iter_mut().find(|(k, _)| k == name)) {
                (Key::Int(_), _) => {
                    self.args.push((Key::Int(index), value.clone()));
                    index += 1;
                }
                (_, Some(arg)) => arg.1 = value.clone(),
                (_, None) => self.args.push((name.clone(), value.clone())),
            }
        }
        let mid = u64::try_from(self.mid_size).unwrap_or(2);
        page_numbers(total, self.current, mid, |n| {
            let mut link = base.clone();
            match (&self.pretty, n > 1) {
                (_, false) => {}
                (Some((url, slash, index)), true) => {
                    if bare {
                        link.push(b'/');
                    }
                    if *index && !crate::formatting::contains(url, b"index.php") {
                        link.extend_from_slice(b"index.php/");
                    }
                    link.extend_from_slice(format!("page/{n}").as_bytes());
                    if *slash {
                        link.push(b'/');
                    }
                }
                (None, true) => link.extend_from_slice(
                    &[b"?", &self.key[..], b"=", n.to_string().as_bytes()].concat(),
                ),
            }
            with_args(&self.args, link)
        })
    }
}

/// `paginate_links()`'s current URL, `get_pagenum_link()`: its path and
/// its query args, URL encoded.
pub(crate) fn current_url(request: &Request, home: &[u8]) -> (Vec<u8>, Value) {
    split_url(&pagenum_link(request, home, 1))
}

/// A page link's path and its query args, URL encoded.
fn split_url(link: &[u8]) -> (Vec<u8>, Value) {
    let first = html_entity_decode(link);
    let mut parts = first.splitn(2, |&b| b == b'?');
    let path = parts.next().unwrap_or_default().to_vec();
    (
        path,
        urlencode_deep(parse_str(parts.next().unwrap_or_default())),
    )
}

/// `link` with `args` added, unchanged without any (where adding none would
/// still append a `?`).
pub(crate) fn with_args(args: &[(Key, Value)], link: Vec<u8>) -> Vec<u8> {
    if args.is_empty() {
        link
    } else {
        add_query_values(args, &link)
    }
}

/// The page links one call may make, those of a theme's arguments too.
pub(crate) const MAX_PAGE_LINKS: i64 = 100_000;

/// What `paginate_links()` prints between the previous and next links.
#[derive(Clone, Copy)]
pub(crate) enum Step {
    Page(i64),
    Dots,
}

/// The numbers `paginate_links()` prints of `total` pages: `end` at both
/// ends, `current` with `mid` either side unless it is 0, or all of them.
/// Visits only what prints; `None` past [`MAX_PAGE_LINKS`].
pub(crate) fn steps(
    total: i64,
    current: i64,
    (end, mid, all): (i64, i64, bool),
) -> Option<Vec<Step>> {
    let near = match current {
        0 => (1, 0),
        _ => (current.saturating_sub(mid), current.saturating_add(mid)),
    };
    let first = if all { total } else { end };
    let mut runs = [(1, first), near, (total.saturating_sub(end - 1), total)];
    runs.sort_unstable();
    let (mut steps, mut done, mut pages) = (Vec::new(), 0_i64, 0_i64);
    for (from, to) in runs {
        let to = to.min(total);
        let from = from.max(done.saturating_add(1));
        if from > to || to == done {
            continue;
        }
        if from > done + 1 {
            steps.push(Step::Dots);
        }
        pages = pages.saturating_add(to - from).saturating_add(1);
        if pages > MAX_PAGE_LINKS {
            return None;
        }
        steps.extend((from..=to).map(Step::Page));
        done = to;
    }
    Some(steps)
}

/// `paginate_links()`'s page numbers, joined by new lines: page `current`
/// marked, the first and last pages and `mid` either side of `current`
/// linked to `href( n )`, dots for the gaps. A `mid` that would link more
/// than [`MAX_PAGE_LINKS`] is taken as one that does not.
pub(crate) fn page_numbers(
    total: u64,
    current: u64,
    mid: u64,
    href: impl Fn(u64) -> Vec<u8>,
) -> Vec<u8> {
    let whole = |number| i64::try_from(number).unwrap_or(i64::MAX);
    let current = whole(current);
    let sizes = (1, whole(mid).min(MAX_PAGE_LINKS / 3), false);
    let steps = steps(whole(total), current, sizes).unwrap_or_default();
    let link = |step: &Step| match *step {
        Step::Page(n) if n == current => format!(
            "<span aria-current=\"page\" class=\"page-numbers current\">{}</span>",
            number_format(n)
        )
        .into_bytes(),
        Step::Page(n) => [
            b"<a class=\"page-numbers\" href=\"".as_slice(),
            &esc_url(&href(n.unsigned_abs())),
            b"\">",
            number_format(n).as_bytes(),
            b"</a>",
        ]
        .concat(),
        Step::Dots => b"<span class=\"page-numbers dots\">&hellip;</span>".to_vec(),
    };
    let links: Vec<Vec<u8>> = steps.iter().map(link).collect();
    links.join(&b'\n')
}

#[cfg(test)]
mod tests;
