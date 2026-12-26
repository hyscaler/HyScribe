// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_dropdown_pages()` of the published posts of one type.

use hyscribe_kses::{esc_attr, esc_html};
use hyscribe_model::{Post, PostQuery};
use hyscribe_phpser::{Key, Value};

use crate::post::wp_post_fields;

use super::{add_child, get, get_pages, named, parse_args, text_of, walk_root};

/// How deep an option is indented: what lies deeper stays at this depth.
const MAX_INDENT: usize = 64;

/// `wp_dropdown_pages( $args )` with `echo` off, of the published posts of
/// `kind`, read by `site`: empty where none is listed. `None` for what a
/// filter may not ask for: another type or status, a search by meta or
/// an author by login. The texts are escaped where PHP prints them as they are.
pub fn dropdown_pages(
    site: &dyn Fn(&PostQuery) -> Vec<Post>,
    kind: &str,
    given: &[(Key, Value)],
) -> Option<String> {
    let args = parse_args(
        named(vec![("name", Value::String(b"page_id".to_vec()))]),
        given,
    );
    let only = |name: &str, one: &str| {
        get(&args, name).is_none_or(|v| matches!(v, Value::String(v) if v == one.as_bytes()))
    };
    let unset = |name: &str| get(&args, name).is_none_or(Value::is_empty);
    if !(only("post_type", kind) && only("post_status", "publish"))
        || !(unset("meta_key") && unset("meta_value") && unset("walker"))
    {
        return None;
    }
    let pages: Vec<Post> = get_pages(site, kind, &args)?
        .into_iter()
        .map(|(_, page)| page)
        .collect();
    if pages.is_empty() {
        return Some(String::new());
    }
    let attribute = |name: &str| esc_attr(&text_of(&args, name));
    let id = if unset("id") { "name" } else { "id" };
    let class = match unset("class") {
        true => String::new(),
        false => format!(" class='{}'", attribute("class")),
    };
    let mut out = format!(
        "<select name='{}'{class} id='{}'>\n",
        attribute("name"),
        attribute(id)
    );
    let mut option = |value: &str, name: &str| {
        if !unset(name) {
            let label = esc_html(&text_of(&args, name));
            out.push_str(&format!("\t<option value=\"{value}\">{label}</option>\n"));
        }
    };
    option("-1", "show_option_no_change");
    option(&attribute("option_none_value"), "show_option_none");
    let depth = get(&args, "depth").map_or(0, Value::to_int);
    let selected = get(&args, "selected").map_or(0, Value::to_int);
    let field = Key::String(text_of(&args, "value_field"));
    let password = Key::String(b"post_password".to_vec());
    for (page, depth) in levels(&pages, depth) {
        let mut fields = wp_post_fields(page).into_iter();
        // A password stays where it is.
        let held = fields.find(|(name, _)| *name == field && field != password);
        let value = held.map_or_else(
            || page.id.to_string(),
            |(_, value)| esc_attr(&value.to_php_string()),
        );
        let title = match page.title.is_empty() {
            true => format!("#{} (no title)", page.id),
            false => esc_html(&page.title),
        };
        let selected = match i64::try_from(page.id) == Ok(selected) {
            true => " selected=\"selected\"",
            false => "",
        };
        out.push_str(&format!(
            "\t<option class=\"level-{depth}\" value=\"{value}\"{selected}>{}{title}</option>\n",
            "&nbsp;".repeat(depth.min(MAX_INDENT) * 3)
        ));
    }
    out.push_str("</select>\n");
    Some(out)
}

/// `Walker::walk()` of `pages` to `max_depth` levels (0 for any, -1 for a
/// flat list): each with its depth, and for any depth those whose parent was
/// not reached last.
fn levels(pages: &[Post], max_depth: i64) -> Vec<(&Post, usize)> {
    if max_depth < 0 {
        let flat = pages.iter().filter(|_| max_depth == -1);
        return flat.map(|page| (page, 0)).collect();
    }
    let top = if pages.iter().any(|page| page.parent == 0) {
        0
    } else {
        walk_root(pages, |page| (page.id, page.parent)).unwrap_or(0)
    };
    let mut children: Vec<(u64, Vec<&Post>)> = Vec::new();
    for page in pages {
        add_child(&mut children, page.parent, page);
    }
    let mut below = |parent: u64, depth: usize| {
        let at = children.iter().position(|(id, _)| *id == parent);
        let found = at.map(|at| children.remove(at).1).unwrap_or_default();
        found.into_iter().rev().map(move |page| (page, depth))
    };
    let mut stack: Vec<(&Post, usize)> = below(top, 0).collect();
    let mut found = Vec::new();
    while let Some((page, depth)) = stack.pop() {
        found.push((page, depth));
        if max_depth == 0 || max_depth > depth as i64 + 1 {
            stack.extend(below(page.id, depth + 1));
        }
    }
    if max_depth == 0 {
        let orphans = children.into_iter().flat_map(|(_, pages)| pages);
        found.extend(orphans.map(|page| (page, 0)));
    }
    found
}
