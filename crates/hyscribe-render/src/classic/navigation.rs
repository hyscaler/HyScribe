// SPDX-License-Identifier: AGPL-3.0-or-later

//! The navigation tags of a classic theme's templates: `the_posts_pagination()`
//! with `paginate_links()` over the main query, `the_post_navigation()` of
//! the global post, and `_navigation_markup()` around them. The filters of
//! their argument arrays (`the_posts_pagination_args`,
//! `paginate_links_output`) and of the adjacent post objects cross to no
//! extension yet.

use hyscribe_kses::{esc_attr, esc_html, esc_url, sanitize_html_class};
use hyscribe_model::hooks::apply_filters;
use hyscribe_phpser::{Key, Value, add_query_values, parse_str, urlencode_deep};

use super::tags::{key_name, paged};
use super::{Classic, Scope, Unserved};
use crate::core_blocks::number_format;
use crate::formatting::{html_entity_decode, repeats, sprintf, untrailingslashit, within};
use crate::permalinks::Permalinks;
use crate::query_pagination::{MAX_PAGE_LINKS, Step, pagenum, steps};
use crate::template::replace;

/// `_navigation_markup( $links, $css_class, $screen_reader_text, $aria_label )`.
pub(super) fn navigation_markup(
    links: &[u8],
    class: &[u8],
    screen_reader_text: &[u8],
    aria_label: &[u8],
) -> Result<Vec<u8>, Unserved> {
    let template = b"\n\t<nav class=\"navigation %1$s\" aria-label=\"%4$s\">\n\t\t<h2 class=\"screen-reader-text\">%2$s</h2>\n\t\t<div class=\"nav-links\">%3$s</div>\n\t</nav>".to_vec();
    let template = apply_filters("navigation_markup_template", template, &[&class.to_vec()]);
    let class = sanitize_html_class(class, b"");
    let text = match screen_reader_text {
        b"" => &b"Posts navigation"[..],
        text => text,
    };
    let label = if aria_label.is_empty() {
        text
    } else {
        aria_label
    };
    let (text, label) = (esc_html(text), esc_html(label));
    let args: [&[u8]; 4] = [&class, text.as_bytes(), links, label.as_bytes()];
    sprintf(&template, &args).ok_or(Unserved)
}

/// The arguments a navigation tag takes over its defaults, as
/// `wp_parse_args()` merges them; a name it does not port is refused.
pub(super) fn parsed(
    given: Option<&Value>,
    defaults: &[(&str, Value)],
) -> Result<Vec<(String, Value)>, Unserved> {
    let mut args: Vec<(String, Value)> = defaults
        .iter()
        .map(|(name, value)| (name.to_string(), value.clone()))
        .collect();
    let given = match given {
        None => &[][..],
        Some(Value::Array(given)) => given.as_slice(),
        Some(_) => return Err(Unserved),
    };
    for (key, value) in given {
        let name = String::from_utf8_lossy(key_name(key)).into_owned();
        let known = args.iter_mut().find(|(known, _)| *known == name);
        known.ok_or(Unserved)?.1 = value.clone();
    }
    Ok(args)
}

/// The argument `name` of `args`, which [`parsed`] gave every default.
pub(super) fn arg<'a>(args: &'a [(String, Value)], name: &str) -> &'a Value {
    let found = args.iter().find(|(known, _)| known == name);
    found.map_or(&Value::Null, |(_, value)| value)
}

/// The screen reader text as the aria label too, where only it is given.
pub(super) fn labelled(given: Option<&Value>) -> Option<Value> {
    let Some(Value::Array(given)) = given else {
        return given.cloned();
    };
    let get = |name: &[u8]| given.iter().find(|(key, _)| key_name(key) == name);
    let text = get(b"screen_reader_text").filter(|(_, text)| !text.is_empty());
    let label = get(b"aria_label").is_some_and(|(_, label)| !label.is_empty());
    let mut given = given.clone();
    if let (Some((_, text)), false) = (text, label) {
        given.retain(|(key, _)| key_name(key) != b"aria_label");
        given.push((Key::String(b"aria_label".to_vec()), text.clone()));
    }
    Some(Value::Array(given))
}

impl Classic {
    /// `get_the_posts_pagination( $args )`: the main query's page links,
    /// nothing for one page.
    pub(super) fn posts_pagination(
        &self,
        scope: &Scope<'_>,
        given: Option<&Value>,
    ) -> Result<Vec<u8>, Unserved> {
        let request = scope.request;
        if request.max_pages <= 1 {
            return Ok(Vec::new());
        }
        let text = |text: &str| Value::String(text.as_bytes().to_vec());
        let defaults = vec![
            ("base", Value::Null),
            ("format", Value::Null),
            ("total", Value::Null),
            ("current", Value::Null),
            ("add_args", Value::Array(Vec::new())),
            ("mid_size", Value::Int(1)),
            ("prev_text", text("Previous")),
            ("next_text", text("Next")),
            ("screen_reader_text", text("Posts pagination")),
            ("aria_label", text("Posts pagination")),
            ("class", text("pagination")),
            ("end_size", Value::Int(1)),
            ("show_all", Value::Bool(false)),
            ("prev_next", Value::Bool(true)),
            ("aria_current", text("page")),
            ("type", text("plain")),
            ("add_fragment", text("")),
            ("before_page_number", text("")),
            ("after_page_number", text("")),
        ];
        let args = parsed(labelled(given).as_ref(), &defaults)?;
        // A string comes back whatever the type: plain is the next best.
        let mut kind = arg(&args, "type").to_php_string();
        if kind == b"array" {
            kind = b"plain".to_vec();
        }
        let paging = main_paging(scope, &args)?;
        let links = paginated(paginate_links(&args, &paging)?, &kind).to_php_string();
        let text = |name| arg(&args, name).to_php_string();
        navigation_markup(
            &links,
            &text("class"),
            &text("screen_reader_text"),
            &text("aria_label"),
        )
    }

    /// `get_the_post_navigation( $args )`: links to the global post's
    /// previous and next posts, nothing without either.
    pub(super) fn post_navigation(
        &self,
        scope: &Scope<'_>,
        given: Option<&Value>,
    ) -> Result<Vec<u8>, Unserved> {
        let text = |text: &str| Value::String(text.as_bytes().to_vec());
        let defaults = [
            ("prev_text", text("%title")),
            ("next_text", text("%title")),
            ("in_same_term", Value::Bool(false)),
            ("excluded_terms", text("")),
            ("taxonomy", text("category")),
            ("screen_reader_text", text("Post navigation")),
            ("aria_label", text("Posts")),
            ("class", text("post-navigation")),
        ];
        let args = parsed(labelled(given).as_ref(), &defaults)?;
        let text = |name| arg(&args, name).to_php_string();
        let link = |format: &[u8], name: &str, previous| {
            let given = [
                Value::String(format.to_vec()),
                arg(&args, name).clone(),
                arg(&args, "in_same_term").clone(),
                arg(&args, "excluded_terms").clone(),
                arg(&args, "taxonomy").clone(),
            ];
            self.adjacent_link(scope, previous, &given)
        };
        let previous = link(
            b"<div class=\"nav-previous\">%link</div>",
            "prev_text",
            true,
        )?;
        let next = link(b"<div class=\"nav-next\">%link</div>", "next_text", false)?;
        if previous.is_empty() && next.is_empty() {
            return Ok(Vec::new());
        }
        navigation_markup(
            &[previous, next].concat(),
            &text("class"),
            &text("screen_reader_text"),
            &text("aria_label"),
        )
    }
}

/// What `paginate_links()` pages over: the link's base and format, the
/// pages and the arguments added to each link.
pub(super) struct Paging {
    pub(super) base: Vec<u8>,
    pub(super) format: Vec<u8>,
    pub(super) total: i64,
    pub(super) current: i64,
    pub(super) add_args: Vec<(Key, Value)>,
}

/// The names `paginate_links()` takes, with what it defaults them to apart
/// from the paging: [`Paging`]'s own are `null` for the default.
pub(super) fn paginate_defaults(prev: &str, next: &str) -> Vec<(&'static str, Value)> {
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    vec![
        ("base", Value::Null),
        ("format", Value::Null),
        ("total", Value::Null),
        ("current", Value::Null),
        ("aria_current", text("page")),
        ("show_all", Value::Bool(false)),
        ("prev_next", Value::Bool(true)),
        ("prev_text", text(prev)),
        ("next_text", text(next)),
        ("end_size", Value::Int(1)),
        ("mid_size", Value::Int(2)),
        ("type", text("plain")),
        ("add_args", Value::Array(Vec::new())),
        ("add_fragment", text("")),
        ("before_page_number", text("")),
        ("after_page_number", text("")),
    ]
}

/// The paging of `paginate_links( $args )` over the main query and the
/// request's URL: `get_pagenum_link()`'s base and format and the request's
/// pages, each unless `$args` gives its own; the request's query is on every
/// link but for the arguments the format names.
pub(super) fn main_paging(scope: &Scope<'_>, args: &[(String, Value)]) -> Result<Paging, Unserved> {
    let (site, request) = (scope.site, scope.request);
    let links = Permalinks::of(site);
    let (mut base, query) = first_page(scope);
    let structure = site.option("permalink_structure").unwrap_or_default();
    let slashed = structure.ends_with(b"/");
    // Without a slash at the end of the structure the first page's address
    // has none, and the format starts with one.
    let bare = !structure.is_empty() && !slashed;
    if bare {
        base = untrailingslashit(&base).to_vec();
    } else if base.last() != Some(&b'/') {
        base.push(b'/');
    }
    base.extend_from_slice(b"%_%");
    // Past the home page the first page's address has `index.php` already.
    let through_index = links.index() && !contains(&base, b"index.php");
    let format: &[u8] = match (structure.is_empty(), slashed, through_index) {
        (true, _, _) => b"?paged=%#%",
        (false, true, false) => b"page/%#%/",
        (false, false, false) => b"/page/%#%",
        (false, true, true) => b"index.php/page/%#%/",
        (false, false, true) => b"/index.php/page/%#%",
    };
    own_paging(
        args,
        query,
        (
            base,
            format.to_vec(),
            request.max_pages as i64,
            paged(request).max(1) as i64,
        ),
    )
}

/// Whether `haystack` holds `needle`, `strpos() !== false`.
fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|at| at == needle)
}

/// The address of the first page of the main query, without its query, and
/// the query: `explode( '?', html_entity_decode( get_pagenum_link() ) )`.
pub(super) fn first_page(scope: &Scope<'_>) -> (Vec<u8>, Option<Vec<u8>>) {
    let first = html_entity_decode(&pagenum(scope.site, scope.request, 1));
    let mut parts = first.splitn(2, |&b| b == b'?');
    let address = parts.next().unwrap_or_default().to_vec();
    (address, parts.next().map(<[u8]>::to_vec))
}

/// `paginate_links()`'s paging: what `$args` gives of the base, format,
/// total and current page over the `defaults`, and its added arguments with
/// the request's query on them.
pub(super) fn own_paging(
    args: &[(String, Value)],
    query: Option<Vec<u8>>,
    (base, format, total, current): (Vec<u8>, Vec<u8>, i64, i64),
) -> Result<Paging, Unserved> {
    let own = |name: &str| Some(arg(args, name)).filter(|value| **value != Value::Null);
    let base = own("base").map_or(base, Value::to_php_string);
    let format = own("format").map_or(format, Value::to_php_string);
    // Each `%_%` of the base takes the whole format.
    let places = base.windows(3).filter(|place| *place == b"%_%").count();
    if places.saturating_mul(format.len()) > MAX_ADDRESS {
        return Err(Unserved);
    }
    let total = own("total").map_or(total, Value::to_int);
    let current = own("current").map_or(current, Value::to_int);
    let given = arg(args, "add_args").as_array().unwrap_or_default();
    let add_args = merged_args(query.as_deref(), (&base, &format), given);
    Ok(Paging {
        base,
        format,
        total,
        current,
        add_args,
    })
}

/// `$args['add_args']` with the request's query on it, but for the
/// arguments the base and format name.
pub(super) fn merged_args(
    query: Option<&[u8]>,
    (base, format): (&[u8], &[u8]),
    given: &[(Key, Value)],
) -> Vec<(Key, Value)> {
    let mut add_args = given.to_vec();
    let Some(query) = query else {
        return add_args;
    };
    let joined = replace(base, b"%_%", format);
    let format_query = joined.splitn(2, |&b| b == b'?').nth(1).unwrap_or_default();
    let named = parse_str(format_query);
    let named = named.as_array().unwrap_or_default();
    let mut url = parse_str(query).as_array().unwrap_or_default().to_vec();
    url.retain(|(key, _)| !named.iter().any(|(known, _)| known == key));
    let encoded = urlencode_deep(Value::Array(url));
    for (key, value) in encoded.as_array().unwrap_or_default() {
        match (key, add_args.iter_mut().find(|(known, _)| known == key)) {
            (Key::String(_), Some(found)) => found.1 = value.clone(),
            _ => add_args.push((key.clone(), value.clone())),
        }
    }
    add_args
}

/// The bytes of one link's address.
const MAX_ADDRESS: usize = 64 << 10;

/// The arguments of `args` at any depth, each of which every link reads.
fn weight(args: &[(Key, Value)]) -> usize {
    let below = |value: &Value| value.as_array().map_or(0, weight);
    args.iter().map(|(_, value)| 1 + below(value)).sum()
}

/// The links of `paginate_links( $args )` over `paging`, refused where they
/// are more, longer or slower to make than a page can hold.
pub(super) fn paginate_links(
    args: &[(String, Value)],
    paging: &Paging,
) -> Result<Vec<Vec<u8>>, Unserved> {
    let Paging {
        base,
        format,
        total,
        current,
        add_args,
    } = paging;
    let (total, current) = (*total, *current);
    let int = |name| arg(args, name).to_int();
    let end_size = int("end_size").max(1);
    let mid_size = if int("mid_size") < 0 {
        2
    } else {
        int("mid_size")
    };
    let text = |name| arg(args, name).to_php_string();
    let (before, after) = (text("before_page_number"), text("after_page_number"));
    let show_all = !arg(args, "show_all").is_empty();
    let prev_next = !arg(args, "prev_next").is_empty();
    let fragment = text("add_fragment");
    let address = |n: i64, first: bool| {
        let link = replace(base, b"%_%", if first { b"" } else { format });
        let link = replace(&link, b"%#%", n.to_string().as_bytes());
        let mut link = if add_args.is_empty() {
            link
        } else {
            add_query_values(add_args, &link)
        };
        link.extend_from_slice(&fragment);
        link
    };
    let href =
        |n: i64, first: bool| esc_url(&apply_filters("paginate_links", address(n, first), &[]));
    let anchor = |class: &str, href: Vec<u8>, label: &[u8]| {
        let parts: [&[u8]; 5] = [
            b"<a class=\"",
            class.as_bytes(),
            b"\" href=\"",
            &href,
            b"\">",
        ];
        [&parts.concat()[..], label, b"</a>"].concat()
    };
    if total < 2 {
        return Ok(Vec::new());
    }
    let steps = steps(total, current, (end_size, mid_size, show_all)).ok_or(Unserved)?;
    let work = steps.len().saturating_mul(1 + weight(add_args));
    let longest = address(total, false).len() + before.len() + after.len();
    if work > MAX_PAGE_LINKS as usize || !repeats(steps.len(), longest) {
        return Err(Unserved);
    }
    let mut links: Vec<Vec<u8>> = Vec::new();
    // An extension may answer an address of any length for each.
    let mut made = 0;
    if prev_next && current > 1 {
        let href = href(current - 1, current == 2);
        links.push(anchor("prev page-numbers", href, &text("prev_text")));
    }
    for step in steps {
        let Step::Page(n) = step else {
            links.push(b"<span class=\"page-numbers dots\">&hellip;</span>".to_vec());
            continue;
        };
        let number = [&before[..], number_format(n).as_bytes(), &after].concat();
        let link = if n == current {
            let aria = esc_attr(&text("aria_current"));
            let span = format!("<span aria-current=\"{aria}\" class=\"page-numbers current\">");
            [span.as_bytes(), &number, b"</span>"].concat()
        } else {
            anchor("page-numbers", href(n, n == 1), &number)
        };
        made += link.len();
        if !within(made, 0) {
            return Err(Unserved);
        }
        links.push(link);
    }
    if prev_next && current != 0 && current < total {
        let href = href(current + 1, false);
        links.push(anchor("next page-numbers", href, &text("next_text")));
    }
    Ok(links)
}

/// What `paginate_links()` answers for its `type`: the links as an array, a
/// list or lines of text.
pub(super) fn paginated(links: Vec<Vec<u8>>, kind: &[u8]) -> Value {
    match kind {
        b"array" => Value::Array(
            links
                .into_iter()
                .enumerate()
                .map(|(at, link)| (Key::Int(at as i64), Value::String(link)))
                .collect(),
        ),
        b"list" => {
            let items = links.join(&b"</li>\n\t<li>"[..]);
            Value::String(
                [
                    &b"<ul class='page-numbers'>\n\t<li>"[..],
                    &items,
                    b"</li>\n</ul>\n",
                ]
                .concat(),
            )
        }
        _ => Value::String(links.join(&b'\n')),
    }
}

/// `paginate_links( $args )` as a tag: the links of the main query's pages as
/// the `type` says, none for fewer than two pages.
pub(super) fn paginate_links_tag(
    scope: &Scope<'_>,
    given: Option<&Value>,
) -> Result<Value, Unserved> {
    let defaults = paginate_defaults("&laquo; Previous", "Next &raquo;");
    let args = parsed(given, &defaults)?;
    let paging = main_paging(scope, &args)?;
    if paging.total < 2 {
        return Ok(Value::Null);
    }
    let links = paginate_links(&args, &paging)?;
    Ok(paginated(links, &arg(&args, "type").to_php_string()))
}
