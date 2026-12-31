// SPDX-License-Identifier: AGPL-3.0-or-later

//! The fluid font size of `wp_render_typography_support()`, the
//! `render_block` filter that swaps a block's custom font size in its saved
//! markup for the fluid `clamp()` of the theme's settings.

use hyscribe_kses::esc_attr;
use hyscribe_phpser::{Key, Value, isset};
use hyscribe_theme_json::GlobalStyles;

use crate::blocks::{Block, is_pcre_space};

/// The block's `style.typography.fontSize`, a string or a number: the only
/// kinds `preg_quote()` takes.
fn custom_size(block: &Block) -> Option<(Value, Vec<u8>)> {
    let attrs = block.attrs.as_deref()?;
    let size = hyscribe_phpser::lookup(attrs, "style")?
        .get_str("typography")?
        .get_str("fontSize")?;
    if !isset(Some(size)) {
        return None;
    }
    match size {
        Value::String(text) => Some((size.clone(), text.clone())),
        Value::Int(_) | Value::Float(_) => Some((size.clone(), size.to_php_string())),
        _ => None,
    }
}

/// Where `font-size\s*:\s*<size>\s*;?` first matches: its start and end.
fn find_declaration(html: &[u8], size: &[u8]) -> Option<(usize, usize)> {
    const NAME: &[u8] = b"font-size";
    let spaces = |from: usize| {
        html.get(from..)
            .unwrap_or_default()
            .iter()
            .take_while(|b| is_pcre_space(**b))
            .count()
    };
    let mut start = 0;
    while let Some(found) = html
        .get(start..)
        .unwrap_or_default()
        .windows(NAME.len())
        .position(|w| w == NAME)
    {
        let at = start + found;
        start = at + 1;
        let colon = at + NAME.len() + spaces(at + NAME.len());
        if html.get(colon) != Some(&b':') {
            continue;
        }
        let after = colon + 1;
        let run = spaces(after);
        // `\s*` gives back what the size needs, longest first.
        for taken in (0..=run).rev() {
            let value = after + taken;
            if html.get(value..value + size.len()) == Some(size) {
                let end = value + size.len();
                let end = end + spaces(end);
                let end = end + usize::from(html.get(end) == Some(&b';'));
                return Some((at, end));
            }
        }
    }
    None
}

/// The saved markup with the first `font-size` of the custom size made the
/// fluid size, when the settings make it another.
pub(crate) fn fluid_font_size(html: Vec<u8>, block: &Block, global: &GlobalStyles) -> Vec<u8> {
    let Some((custom, text)) = custom_size(block) else {
        return html;
    };
    let preset = Value::Array(vec![(Key::String(b"size".to_vec()), custom.clone())]);
    // A size that is set always has a value, empty where it is none.
    let fluid = global.font_size_value(&preset).unwrap_or(Value::Null);
    if fluid == custom || fluid.is_empty() {
        return html;
    }
    let Some((start, end)) = find_declaration(&html, &text) else {
        return html;
    };
    let before = html.get(..start).unwrap_or_default();
    let after = html.get(end..).unwrap_or_default();
    let mut out = before.to_vec();
    out.extend_from_slice(b"font-size:");
    out.extend_from_slice(esc_attr(&fluid.to_php_string()).as_bytes());
    out.push(b';');
    out.extend_from_slice(after);
    out
}

#[cfg(test)]
mod tests;
