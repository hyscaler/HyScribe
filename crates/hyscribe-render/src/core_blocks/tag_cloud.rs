// SPDX-License-Identifier: AGPL-3.0-or-later

//! The tag cloud block, `render_block_core_tag_cloud()`, over
//! `wp_tag_cloud()` and `wp_generate_tag_cloud()`.

use hyscribe_kses::{esc_attr, esc_html, esc_url};
use hyscribe_phpser::{Value, absint, float_to_string, string_to_float, strnatcasecmp};

use hyscribe_model::Term;

use super::{Block, Context, number_format};
use crate::categories::keep_used;
use crate::permalinks::term_link;
use crate::post::post_format_string;
use crate::site::Site;

/// The taxonomies WordPress registers, with their plural labels.
pub(crate) const TAXONOMIES: [(&str, &str); 8] = [
    ("category", "Categories"),
    ("post_tag", "Tags"),
    ("nav_menu", "Navigation Menus"),
    ("link_category", "Link Categories"),
    ("post_format", "Formats"),
    ("wp_theme", "Themes"),
    ("wp_template_part_area", "Template Part Areas"),
    ("wp_pattern_category", "Pattern Categories"),
];

/// `render_block_core_tag_cloud()`: nothing without tags.
pub(super) fn tag_cloud(context: &Context<'_>, block: &Block<'_>) -> Vec<u8> {
    let text = |name| {
        block
            .attribute(name)
            .map(Value::to_php_string)
            .unwrap_or_default()
    };
    let taxonomy = String::from_utf8_lossy(&text("taxonomy")).into_owned();
    // The attribute's schema keeps it from 1 to 100.
    let number = block.attribute("numberOfTags").map_or(45, absint);
    let show_count = block
        .attribute("showTagCounts")
        .is_some_and(|v| !v.is_empty());
    let cloud = wp_tag_cloud(
        context,
        &taxonomy,
        &text("smallestFontSize"),
        &text("largestFontSize"),
        number,
        show_count,
    );
    if cloud.is_empty() {
        return Vec::new();
    }
    let wrapper = block.wrapper(context, b"");
    [format!("<p {wrapper}>").as_bytes(), &cloud, b"</p>"].concat()
}

/// `wp_tag_cloud()`: the links to the `number` most used terms of
/// `taxonomy`, by name, sized from `smallest` to `largest` by use, one to
/// a line; nothing without terms.
pub(crate) fn wp_tag_cloud(
    context: &Context<'_>,
    taxonomy: &str,
    smallest: &[u8],
    largest: &[u8],
    number: u64,
    show_count: bool,
) -> Vec<u8> {
    // get_term_link() fails for a taxonomy that is not registered, and
    // wp_tag_cloud() then prints nothing.
    if !TAXONOMIES.iter().any(|(name, _)| *name == taxonomy) {
        return Vec::new();
    }
    let unit = font_unit(smallest);
    let smallest = string_to_float(smallest);
    let largest = string_to_float(largest);
    let mut tags = used_terms(context.site, (taxonomy, taxonomy == "category"), number);
    // _post_format_get_terms(): a format's name is its label.
    if taxonomy == "post_format" {
        for term in &mut tags {
            term.name = post_format_string(&term.slug).as_bytes().to_vec();
        }
    }
    let link = |term: &Term| esc_url(&term_link(context.site, taxonomy, term));
    generated(tags, (smallest, largest, &unit), show_count, &link).join(&b'\n')
}

/// `get_terms()` by use, the most used first: the `number` first terms of a
/// taxonomy, given with whether it is hierarchical, that some post has.
fn used_terms(site: &dyn Site, (taxonomy, hierarchical): (&str, bool), number: u64) -> Vec<Term> {
    if !hierarchical {
        return site.cloud_terms(taxonomy, number);
    }
    // A tree's query is not limited: empty terms with a used one below
    // stay, then the most used are kept.
    let all = site.taxonomy_terms(taxonomy);
    let mut used = all.clone();
    keep_used(&all, &mut used);
    used.sort_by_key(|term| std::cmp::Reverse(term.count));
    used.truncate(usize::try_from(number).unwrap_or(usize::MAX));
    used
}

/// The list `wp_ajax_get_tagcloud()` answers: the 45 most used terms of the
/// taxonomy, given with whether it is hierarchical, as buttons; empty
/// without any.
pub fn tag_buttons(site: &dyn Site, taxonomy: (&str, bool)) -> Vec<u8> {
    let tags = used_terms(site, taxonomy, 45);
    if tags.is_empty() {
        return Vec::new();
    }
    let links = generated(tags, (8.0, 22.0, "pt"), false, &|_| b"#".to_vec());
    let links = links.join(&b"</li>\n\t<li>"[..]);
    [
        &b"<ul class='wp-tag-cloud' role='list'>\n\t<li>"[..],
        &links,
        b"</li>\n</ul>\n",
    ]
    .concat()
}

/// `wp_generate_tag_cloud()`'s links of `tags` in an array, by name, sized
/// in `unit` from `smallest` to `largest`; a link to `#` is a button.
fn generated(
    mut tags: Vec<Term>,
    (smallest, largest, unit): (f64, f64, &str),
    show_count: bool,
    link: &dyn Fn(&Term) -> Vec<u8>,
) -> Vec<Vec<u8>> {
    // A stable sort by name, as uasort() keeps ties in order.
    tags.sort_by(|a, b| strnatcasecmp(&a.name, &b.name));
    let scaled: Vec<i64> = tags.iter().map(|term| scale(term.count)).collect();
    let min = scaled.iter().copied().min().unwrap_or_default();
    let max = scaled.iter().copied().max().unwrap_or_default();
    let spread = (max - min).max(1);
    let font_spread = largest - smallest;
    let font_spread = if font_spread < 0.0 { 1.0 } else { font_spread };
    let step = font_spread / spread as f64;
    tags.iter()
        .zip(&scaled)
        .enumerate()
        .map(|(position, (term, &scaled))| {
            let count = term.count;
            let label = if count == 1 { "item" } else { "items" };
            let formatted = format!("{} {label}", number_format(count));
            let size = smallest + (scaled - min) as f64 * step;
            let size = format!("{}{unit}", float_to_string(size));
            let shown = if show_count {
                format!("<span class=\"tag-link-count\"> ({count})</span>")
            } else {
                String::new()
            };
            let url = link(term);
            let role = if url == b"#" {
                " role=\"button\""
            } else {
                ""
            };
            // Told where the links' sizes differ or the counts show.
            let label = if show_count || font_spread > 0.0 {
                let name = esc_attr(&term.name);
                format!(" aria-label=\"{name} ({})\"", esc_attr(formatted.as_bytes()))
            } else {
                String::new()
            };
            [
                &b"<a href=\""[..],
                &url,
                format!(
                    "\"{role} class=\"tag-cloud-link tag-link-{} tag-link-position-{}\" style=\"font-size: {};\"{label}>",
                    term.id,
                    position + 1,
                    esc_attr(size.as_bytes()),
                )
                .as_bytes(),
                esc_html(&term.name).as_bytes(),
                shown.as_bytes(),
                b"</a>",
            ]
            .concat()
        })
        .collect()
}

/// The unit of the smallest font size, as `/^[0-9.]+(?P<unit>[a-z%]+)$/i`
/// finds it (`$` also before a final newline), else `pt`.
fn font_unit(size: &[u8]) -> String {
    let size = size.strip_suffix(b"\n").unwrap_or(size);
    let number = size
        .iter()
        .take_while(|b| b.is_ascii_digit() || **b == b'.')
        .count();
    let unit = size.get(number..).unwrap_or_default();
    let valid = number > 0
        && !unit.is_empty()
        && unit.iter().all(|b| b.is_ascii_alphabetic() || *b == b'%');
    if valid {
        String::from_utf8_lossy(unit).into_owned()
    } else {
        "pt".into()
    }
}

/// `default_topic_count_scale()`: `round( log10( $count + 1 ) * 100 )`.
fn scale(count: u64) -> i64 {
    ((count as f64 + 1.0).log10() * 100.0).round() as i64
}

#[cfg(test)]
pub(crate) mod tests;
