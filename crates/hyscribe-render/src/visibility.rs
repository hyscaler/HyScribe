// SPDX-License-Identifier: AGPL-3.0-or-later

//! The block visibility support: `wp_render_block_visibility_support()`,
//! the `render_block` filter that hides a block set to `false` and gives a
//! block hidden on some viewports a class, with the rule that hides it in
//! that viewport's media query.

use hyscribe_html::TagProcessor;
use hyscribe_phpser::{Key, Value, is_empty_string};
use hyscribe_theme_json::GlobalStyles;

use crate::blocks::Block;
use crate::layout::Rule;
use crate::registry::BlockType;

/// What the filter makes of a block's HTML and the rules it adds to the
/// `block-supports` store.
pub(crate) fn render(
    html: Vec<u8>,
    block: &Block,
    block_type: &BlockType,
    global: &GlobalStyles,
) -> (Vec<u8>, Vec<Rule>) {
    let visibility = block
        .attrs
        .as_deref()
        .and_then(|attrs| hyscribe_phpser::lookup(attrs, "metadata"))
        .and_then(|metadata| metadata.get_str("blockVisibility"));
    // Hidden whatever the block's support, so a block that once had it does
    // not show after the support went.
    if visibility == Some(&Value::Bool(false)) {
        return (Vec::new(), Vec::new());
    }
    // `block_has_support( $block_type, 'visibility', true )`.
    let supported = matches!(
        block_type.supports.get_path(&["visibility"]),
        None | Some(Value::Bool(true) | Value::Array(_))
    );
    let sizes = match visibility.and_then(|v| v.get_str("viewport")) {
        Some(Value::Array(config)) if supported => config,
        _ => return (html, Vec::new()),
    };
    let queries = global.viewport_media_queries_with_desktop();
    let mut hidden: Vec<(&str, &str)> = Vec::new();
    for (size, shown) in sizes {
        let Key::String(size) = size else { continue };
        let found = queries.iter().find(|(state, _)| {
            state
                .strip_prefix('@')
                .is_some_and(|s| s.as_bytes() == size)
        });
        if let Some((state, query)) = found
            && *shown == Value::Bool(false)
        {
            hidden.push((state.trim_start_matches('@'), query));
        }
    }
    if hidden.is_empty() {
        return (html, Vec::new());
    }
    hidden.sort_unstable();
    let classes: Vec<String> = hidden
        .iter()
        .map(|(size, _)| format!("wp-block-hidden-{size}"))
        .collect();
    let rules = hidden
        .iter()
        .zip(&classes)
        .map(|((_, query), class)| Rule {
            selector: format!(".{class}"),
            declarations: vec![(
                "display".to_owned(),
                Value::String(b"none !important".to_vec()),
            )],
            group: Some((*query).to_owned()),
        })
        .collect();
    (add_classes(html, &classes.join(" ")), rules)
}

/// The classes on the first tag, and `fetchpriority="auto"` on every image,
/// so that an image hidden in one viewport does not take the high priority
/// or the lazy loading count of the ones that show.
fn add_classes(html: Vec<u8>, classes: &str) -> Vec<u8> {
    if is_empty_string(&html) {
        return html;
    }
    let mut tags = TagProcessor::new(&html);
    if !tags.next_tag(None, None) {
        return html;
    }
    tags.add_class(classes.as_bytes());
    loop {
        if tags.get_tag().as_deref() == Some(b"IMG") {
            tags.set_attribute(b"fetchpriority", b"auto");
        }
        if !tags.next_tag(None, None) {
            break;
        }
    }
    tags.get_updated_html().to_vec()
}

#[cfg(test)]
mod tests;
