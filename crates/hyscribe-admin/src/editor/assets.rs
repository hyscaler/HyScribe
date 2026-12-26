// SPDX-License-Identifier: AGPL-3.0-or-later

//! `_wp_get_iframed_editor_assets()`: the styles and scripts the editor's
//! canvas loads.

use hyscribe_phpser::{Key, Value};
use hyscribe_render::theme::Theme;

use crate::assets::Assets;
use crate::page::object;
use crate::posts::PostsSite;

/// The inline styles of the block styles the theme registers, which
/// `enqueue_block_styles_assets()` adds to `wp-block-library`.
pub(crate) fn block_style_css(theme: &Theme) -> Vec<(Key, Value)> {
    let inline = theme
        .registered("block_styles")
        .iter()
        .filter_map(|(_, entry)| {
            let style = entry.get(&Key::Int(1));
            style
                .and_then(|style| style.get_str("inline_style"))
                .cloned()
        });
    inline.zip(0..).map(|(css, i)| (Key::Int(i), css)).collect()
}

/// `__unstableResolvedAssets`: `wp-edit-blocks` and what it needs, what the
/// extensions and the theme enqueue for blocks, the theme's fonts, and
/// `wp-polyfill`.
pub(crate) fn resolved_assets(site: &dyn PostsSite) -> Value {
    let mut assets = Assets::new();
    // A theme with `theme.json` has its own reset.
    assets.style_done("wp-reset-editor-styles");
    assets.enqueue_script("wp-polyfill");
    assets.enqueue_style("wp-edit-blocks");
    let editor_styles = site.canvas_assets(&mut assets);
    for (handle, src, ver) in site.active_theme().editor_styles() {
        assets.register_style(handle, &src, ver);
        assets.enqueue_style(handle);
    }
    for handle in &editor_styles {
        assets.enqueue_style(handle);
    }
    // Nothing is added to the stylesheet for a theme without inline block styles.
    let inline = block_style_css(site.active_theme());
    if !inline.is_empty() {
        assets.set_style_data("wp-block-library", "after", Value::Array(inline));
    }
    let mut printed = assets.print_admin_styles(site);
    printed.extend(site.font_faces(true));
    let mut script = assets.print_head_scripts(site);
    script.extend(assets.print_footer_scripts(site));
    object(vec![
        ("styles", Value::String(printed)),
        ("scripts", Value::String(script)),
    ])
}
