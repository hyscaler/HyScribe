// SPDX-License-Identifier: AGPL-3.0-or-later

//! The navigation tags of a classic theme's templates: `the_posts_pagination()`
//! with `paginate_links()` over the main query, `the_post_navigation()` of
//! the global post, and `_navigation_markup()` around them. The filters of
//! their argument arrays (`the_posts_pagination_args`,
//! `paginate_links_output`) and of the adjacent post objects cross to no
//! extension yet.

use hyscribe_kses::{esc_attr, esc_html, esc_url, sanitize_html_class};
use hyscribe_model::Post;
use hyscribe_model::hooks::apply_filters;
use hyscribe_phpser::{Key, Value, add_query_values, parse_str, urlencode_deep};

use super::tags::{key_name, paged};
use super::{Classic, Scope, Unserved};
use crate::core_blocks::{adjacent_post_link, number_format};
use crate::formatting::{html_entity_decode, sprintf};
use crate::permalinks::Permalinks;
use crate::query_pagination::pagenum;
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
fn parsed(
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
fn arg<'a>(args: &'a [(String, Value)], name: &str) -> &'a Value {
    let found = args.iter().find(|(known, _)| known == name);
    found.map_or(&Value::Null, |(_, value)| value)
}

/// The screen reader text as the aria label too, where only it is given.
fn labelled(given: Option<&Value>) -> Option<Value> {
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
        let defaults = [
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
        // Only links joined by new lines, which `array` becomes here.
        let kind = arg(&args, "type").to_php_string();
        if kind != b"plain" && kind != b"array" {
            return Err(Unserved);
        }
        let links = paginate_links(scope, &args)?.join(&b'\n');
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
        if !arg(&args, "excluded_terms").is_empty() {
            return Err(Unserved);
        }
        let taxonomy = text("taxonomy");
        let same = (!arg(&args, "in_same_term").is_empty()).then_some(&taxonomy[..]);
        let post = self
            .post(scope.request)
            .cloned()
            .unwrap_or_else(Post::default);
        let context = &self.renderer(scope, &post).context;
        let link = |format: &[u8], name, previous| {
            adjacent_post_link(context, format, &text(name), previous, same)
        };
        let previous = link(
            b"<div class=\"nav-previous\">%link</div>",
            "prev_text",
            true,
        );
        let next = link(b"<div class=\"nav-next\">%link</div>", "next_text", false);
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

/// `paginate_links( $args )` over the main query and the request's URL:
/// `get_pagenum_link()`'s base and format, the request's query on every
/// link. A `base`, `format`, `total`, `current` or `add_args` of its own is
/// not ported.
fn paginate_links(scope: &Scope<'_>, args: &[(String, Value)]) -> Result<Vec<Vec<u8>>, Unserved> {
    let (site, request) = (scope.site, scope.request);
    // The format of `index.php` permalinks is not ported.
    if Permalinks::of(site).index() {
        return Err(Unserved);
    }
    let first = html_entity_decode(&pagenum(site, request, 1));
    let mut parts = first.splitn(2, |&b| b == b'?');
    let mut base = parts.next().unwrap_or_default().to_vec();
    if base.last() != Some(&b'/') {
        base.push(b'/');
    }
    base.extend_from_slice(b"%_%");
    let structure = site.option("permalink_structure").unwrap_or_default();
    let format: &[u8] = match (structure.is_empty(), structure.ends_with(b"/")) {
        (true, _) => b"?paged=%#%",
        (false, true) => b"page/%#%/",
        (false, false) => b"page/%#%",
    };
    // The request's query on every link; the format's own argument,
    // `paged`, which PHP takes out of it, `get_pagenum_link()` never has.
    let query = urlencode_deep(parse_str(parts.next().unwrap_or_default()));
    let add_args: Vec<(Key, Value)> = query.as_array().unwrap_or_default().to_vec();
    let total = request.max_pages;
    let current = paged(request).max(1);
    let int = |name| arg(args, name).to_int();
    let end_size = u64::try_from(int("end_size")).unwrap_or(0).max(1);
    let mid_size = u64::try_from(int("mid_size")).unwrap_or(2);
    let text = |name| arg(args, name).to_php_string();
    let (before, after) = (text("before_page_number"), text("after_page_number"));
    let show_all = !arg(args, "show_all").is_empty();
    let prev_next = !arg(args, "prev_next").is_empty();
    let fragment = text("add_fragment");
    let href = |n: u64, first: bool| {
        let link = replace(&base, b"%_%", if first { b"" } else { format });
        let link = replace(&link, b"%#%", n.to_string().as_bytes());
        let mut link = if add_args.is_empty() {
            link
        } else {
            add_query_values(&add_args, &link)
        };
        link.extend_from_slice(&fragment);
        esc_url(&apply_filters("paginate_links", link, &[]))
    };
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
    let mut links: Vec<Vec<u8>> = Vec::new();
    if prev_next && current > 1 {
        let href = href(current - 1, current == 2);
        links.push(anchor("prev page-numbers", href, &text("prev_text")));
    }
    let mut dots = false;
    for n in 1..=total {
        let number = [&before[..], number_format(n).as_bytes(), &after].concat();
        let near = n + mid_size >= current && n <= current + mid_size;
        if n == current {
            let aria = esc_attr(&text("aria_current"));
            let span = format!("<span aria-current=\"{aria}\" class=\"page-numbers current\">");
            links.push([span.as_bytes(), &number, b"</span>"].concat());
            dots = true;
        } else if show_all || n <= end_size || near || n + end_size > total {
            links.push(anchor("page-numbers", href(n, n == 1), &number));
            dots = true;
        } else if dots {
            links.push(b"<span class=\"page-numbers dots\">&hellip;</span>".to_vec());
            dots = false;
        }
    }
    if prev_next && current < total {
        let href = href(current + 1, false);
        links.push(anchor("next page-numbers", href, &text("next_text")));
    }
    Ok(links)
}

/// `paginate_links( $args )` as a tag: the links of the main query's pages as
/// the `type` says, none for one page.
pub(super) fn paginate_links_tag(
    scope: &Scope<'_>,
    given: Option<&Value>,
) -> Result<Value, Unserved> {
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let defaults = [
        ("aria_current", text("page")),
        ("show_all", Value::Bool(false)),
        ("prev_next", Value::Bool(true)),
        ("prev_text", text("&laquo; Previous")),
        ("next_text", text("Next &raquo;")),
        ("end_size", Value::Int(1)),
        ("mid_size", Value::Int(2)),
        ("type", text("plain")),
        ("add_fragment", text("")),
        ("before_page_number", text("")),
        ("after_page_number", text("")),
    ];
    let args = parsed(given, &defaults)?;
    let kind = arg(&args, "type").to_php_string();
    if scope.request.max_pages < 2 {
        return Ok(Value::Null);
    }
    let links = paginate_links(scope, &args)?;
    Ok(match &kind[..] {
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
    })
}
