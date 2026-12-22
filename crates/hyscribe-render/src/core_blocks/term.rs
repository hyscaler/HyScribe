// SPDX-License-Identifier: AGPL-3.0-or-later

//! The term blocks: on the term template's term, or on a term archive's.

use hyscribe_kses::{esc_html, esc_url};
use hyscribe_model::Term;
use hyscribe_phpser::{Value, is_empty_string};

use super::{Block, Context, align_link_classes, element};
use crate::autop::wpautop;
use crate::formatting::{CORE_SHORTCODE_TAGS, convert_chars, wptexturize};

/// `render_block_core_term_description()`: the description through the
/// `term_description` display filters, as `get_term_field()` gives it for
/// the template's term and `term_description()` for the queried one.
pub(super) fn term_description(context: &Context<'_>, block: &Block<'_>) -> Vec<u8> {
    let Some((_, term)) = queried_term(context) else {
        return Vec::new();
    };
    let text = wptexturize(&term.description, &CORE_SHORTCODE_TAGS);
    let description = wpautop(&convert_chars(&text), true);
    if is_empty_string(&description) {
        return Vec::new();
    }
    let wrapper = block.wrapper(context, &align_link_classes(block, Vec::new()));
    element(b"div", &wrapper, &description)
}

/// The term of the term template's `termId` and `taxonomy` context, else
/// the queried term, with its taxonomy.
fn queried_term(context: &Context<'_>) -> Option<(String, Term)> {
    if let Some((taxonomy, id)) = &context.terms.term {
        Some((taxonomy.clone(), context.site.term(*id, taxonomy)?))
    } else {
        let (taxonomy, term) = context.request.archive.as_ref()?.queried_term()?;
        Some((taxonomy.into(), term.clone()))
    }
}

/// `render_block_core_term_name()`: the name through the `term_name`
/// display filters (`get_term_field()`), in a paragraph or a heading of the
/// block's level, linked to the term's archive if asked.
pub(super) fn term_name(context: &Context<'_>, block: &Block<'_>) -> Vec<u8> {
    let Some((taxonomy, term)) = queried_term(context) else {
        return Vec::new();
    };
    let tag = super::tag(block.attribute("level"), b"p");
    let display = esc_html(&convert_chars(&wptexturize(
        &term.name,
        &CORE_SHORTCODE_TAGS,
    )))
    .into_bytes();
    let name = if block.attribute("isLink").is_some_and(|v| !v.is_empty()) {
        let link = crate::permalinks::term_link(context.site, &taxonomy, &term);
        [
            &b"<a href=\""[..],
            &esc_url(&link),
            b"\">",
            &display,
            b"</a>",
        ]
        .concat()
    } else {
        display
    };
    let wrapper = block.wrapper(context, &align_link_classes(block, Vec::new()));
    element(&tag, &wrapper, &name)
}

/// `render_block_core_term_count()`: the term's post count in the block's
/// brackets.
pub(super) fn term_count(context: &Context<'_>, block: &Block<'_>) -> Vec<u8> {
    let Some((_, term)) = queried_term(context) else {
        return Vec::new();
    };
    let count = term.count;
    let bracket = block.attribute("bracketType").map(Value::to_php_string);
    let count = match bracket.as_deref() {
        Some(b"round") => format!("({count})"),
        Some(b"square") => format!("[{count}]"),
        Some(b"curly") => format!("{{{count}}}"),
        Some(b"angle") => format!("<{count}>"),
        _ => count.to_string(),
    };
    element(b"div", &block.wrapper(context, b""), count.as_bytes())
}

#[cfg(test)]
mod tests;
