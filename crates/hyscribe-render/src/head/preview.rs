// SPDX-License-Identifier: AGPL-3.0-or-later

//! The page the block widgets editor previews a legacy widget in
//! (`WP_REST_Widget_Types_Controller::render_legacy_widget_preview_iframe()`).
//! A REST request loads no block assets on demand and has no template buffer:
//! every core block's stylesheet and all of the global styles are in the head,
//! and what the widget enqueues prints in the footer.

use hyscribe_model::hooks::{Core, do_action_printing};
use hyscribe_phpser::{Key, Value};
use hyscribe_theme_json::GlobalStyles;

use super::classic::{CLASSIC_CSS, CLASSIC_SRC};
use super::footer::{
    a11y_container, footer_actions, footer_scripts, siteurl, wp_print_footer_scripts,
};
use super::{
    AUTO_SIZES_CSS, COMMON_CSS, COMMON_SRC, DocumentTitle, EMOJI_CSS, Head, Style, block_style,
    generator, hints, inline_styles, title_tag, wp_custom_css_cb,
};
use crate::blocks::Block;
use crate::layout::stylesheet;
use crate::post::body_classes;
use crate::site::{Request, Site};
use crate::template::Renderer;
use crate::theme::{Theme, core_style_handles};

/// `wp-block-library-theme`, for a classic theme that supports `wp-block-styles`.
const LIBRARY_THEME_SRC: &str = "/wp-includes/css/dist/block-library/theme.min.css";
const LIBRARY_THEME_CSS: &str =
    include_str!("../../../../wordpress/wp-includes/css/dist/block-library/theme.min.css");

/// The markup between the head's styles and the body.
const RESET: &str = "\t\t\t<style>
\t\t\t\t/* Reset theme styles */
\t\t\t\thtml, body, #page, #content {
\t\t\t\t\tpadding: 0 !important;
\t\t\t\t\tmargin: 0 !important;
\t\t\t\t}
\t\t\t</style>
\t\t</head>
\t\t<body class=\"";

/// What the preview of a legacy widget is rendered with.
pub struct WidgetPreview<'a> {
    /// The active theme.
    pub theme: &'a Theme,
    /// A classic theme's global styles, none for a block theme, whose own
    /// they are.
    pub classic: Option<&'a GlobalStyles>,
    /// The site, read for the page.
    pub site: &'a dyn Site,
    /// The REST request, without a main query.
    pub request: &'a Request,
    /// `wp_get_document_title()`.
    pub title: &'a DocumentTitle,
    /// `current_theme_supports()` of a classic theme.
    pub supports: &'a dyn Fn(&str) -> bool,
    /// The active theme's `template` and `stylesheet`.
    pub active: (&'a str, &'a str),
    /// Whether the site's custom background was changed from the theme's, and
    /// `_custom_background_cb()`'s style element, empty for none.
    pub background: (bool, &'a [u8]),
}

impl WidgetPreview<'_> {
    fn supports(&self, feature: &str) -> bool {
        match self.classic {
            Some(_) => (self.supports)(feature),
            // _add_default_theme_supports()
            None => ["automatic-feed-links", "responsive-embeds"].contains(&feature),
        }
    }

    /// The preview of a widget of the class `id_base` with `instance`, the
    /// block's attribute.
    pub fn page(&self, id_base: &[u8], instance: Option<&Value>) -> Vec<u8> {
        let mut renderer = Renderer::new(self.theme, self.site, self.request);
        renderer.without_theme_json = !self.theme.has_theme_json();
        renderer.classic_global = self.classic;
        let charset = self.site.option("blog_charset").unwrap_or_default();
        let mut out = [
            &b"\t\t<!doctype html>\n\t\t<html lang=\"en-US\">\n\t\t<head>\n\t\t\t<meta charset=\""[..],
            &charset,
            b"\" />\n\t\t\t<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\" />\n",
            b"\t\t\t<link rel=\"profile\" href=\"https://gmpg.org/xfn/11\" />\n\t\t\t",
        ]
        .concat();
        let (head, printed) = self.head(&renderer);
        out.extend(head);
        out.extend_from_slice(RESET.as_bytes());
        out.extend(body_classes(
            self.site,
            self.request,
            self.active,
            (self.supports("responsive-embeds"), self.background.0),
            &[],
        ));
        out.extend_from_slice(b"\">\n\t\t<div id=\"page\" class=\"site\">\n\t\t\t<div id=\"content\" class=\"site-content\">\n\t\t\t\t");
        let text = |name: &str| Key::String(name.as_bytes().to_vec());
        let id_base = Value::String(id_base.to_vec());
        let instance = instance.cloned().unwrap_or(Value::Null);
        out.extend(renderer.legacy_widget(&Block {
            name: Some("core/legacy-widget".into()),
            attrs: Some(vec![
                (text("idBase"), id_base),
                (text("instance"), instance),
            ]),
            inner_blocks: Vec::new(),
            inner_html: Vec::new(),
            inner_content: Vec::new(),
        }));
        out.extend_from_slice(b"\t\t\t</div><!-- #content -->\n\t\t</div><!-- #page -->\n\t\t");
        out.extend(self.footer(&renderer, &printed));
        out.extend_from_slice(b"\t\t</body>\n\t\t</html>\n\t\t");
        out
    }

    fn head_of<'b>(&'b self, renderer: &'b Renderer) -> Head<'b> {
        Head {
            theme: self.theme,
            site: self.site,
            request: self.request,
            context: &renderer.context,
            additional: Default::default(),
        }
    }

    /// What `wp_head()` prints, and the handles of the styles it printed.
    fn head(&self, renderer: &Renderer) -> (Vec<u8>, Vec<String>) {
        let head = &self.head_of(renderer);
        let siteurl = head.siteurl();
        let printed = std::cell::RefCell::new(Vec::new());
        let block_assets = || {
            self.site.block_assets_phase(true);
            let out = do_action_printing("enqueue_block_assets", &[], Vec::new());
            self.site.block_assets_phase(false);
            out
        };
        let mut core = Vec::new();
        if self.supports("title-tag") {
            core.push(Core::at(1, || {
                title_tag(self.title, "_wp_render_title_tag")
            }));
        }
        core.extend([
            Core::at(1, || {
                let core = vec![Core::at(10, block_assets)];
                let out = do_action_printing("wp_enqueue_scripts", &[], core);
                if self.classic.is_none() {
                    head.additional_css();
                }
                out
            }),
            Core::at(1, || head.robots()),
            Core::at(2, || {
                hints::resource_hints(&self.site.extension_hosts(), ("wp_head", 2))
            }),
        ]);
        if self.supports("automatic-feed-links") {
            core.push(Core::at(2, || head.feed_links()));
        }
        core.extend([
            Core::at(8, || {
                let styles = self.styles(head, &siteurl);
                let handles = styles.iter().map(|style| style.handle.clone());
                printed.borrow_mut().extend(handles);
                styles.iter().flat_map(|s| s.print(&siteurl)).collect()
            }),
            Core::at(9, || self.site.extension_scripts(false, &[])),
            Core::at(10, || head.rest_links()),
            Core::at(10, generator),
            Core::at(10, || self.background.1.to_vec()),
        ]);
        match self.classic {
            Some(_) => core.push(Core::at(101, || wp_custom_css_cb(self.site, self.active.1))),
            None => core.push(Core::at(50, || head.font_faces())),
        }
        let out = do_action_printing("wp_head", &[], core);
        (out, printed.into_inner())
    }

    /// The queue `wp_print_styles()` prints in the head.
    fn styles(&self, head: &Head, siteurl: &str) -> Vec<Style> {
        let mut library = Style::file("wp-block-library", COMMON_SRC, COMMON_CSS, None);
        // enqueue_block_styles_assets()
        let registered = self.theme.inline_block_styles.iter();
        library.after = registered.map(|(_, css)| css.clone()).collect();
        let mut queue = vec![
            Style::inline("wp-img-auto-sizes-contain", AUTO_SIZES_CSS),
            Style::inline("wp-emoji-styles", EMOJI_CSS),
            library,
        ];
        let block_styles = self.supports("wp-block-styles");
        if block_styles {
            let (src, css) = (LIBRARY_THEME_SRC, LIBRARY_THEME_CSS);
            queue.push(Style::file("wp-block-library-theme", src, css, None));
        }
        if self.classic.is_some_and(GlobalStyles::base_layout) {
            queue.push(Style::file(
                "classic-theme-styles",
                CLASSIC_SRC,
                CLASSIC_CSS,
                None,
            ));
        }
        for handle in core_style_handles() {
            if queue.iter().all(|style| style.handle != *handle) {
                queue.push(block_style(handle, siteurl));
            }
        }
        let block_assets = self.site.extension_block_styles();
        queue.extend(block_assets.iter().map(Style::extension));
        // Without assets on demand the blocks' own global styles are among
        // the others.
        let css = match self.classic {
            Some(global) => global.inline_css(&|_| true),
            None => head.global_css(&|_| true),
        };
        queue.push(Style::inline("global-styles", &css));
        queue.extend(self.site.extension_styles().iter().map(Style::extension));
        for own in self.theme.styles.iter().filter(|own| own.block.is_none()) {
            queue.push(head.own_style(own, siteurl));
        }
        inline_styles(&mut queue);
        queue
    }

    /// What `wp_footer()` prints after the widget `renderer` rendered,
    /// without the styles the head `printed`.
    fn footer(&self, renderer: &Renderer, printed: &[String]) -> Vec<u8> {
        let assets = &renderer.assets;
        let siteurl = &siteurl(self.site);
        let core = vec![
            Core::at(10, || {
                footer_actions(self.site, siteurl, assets, self.classic.is_some())
            }),
            Core::at(20, || {
                let scripts = wp_print_footer_scripts(|| {
                    let late = self.late_styles(renderer, printed, siteurl);
                    let late = late.iter().flat_map(|style| style.print(siteurl));
                    late.chain(footer_scripts(self.site, assets)).collect()
                });
                [scripts, a11y_container(self.site, siteurl, assets)].concat()
            }),
        ];
        do_action_printing("wp_footer", &[], core)
    }

    /// `print_late_styles()`: the styles enqueued after the head, inlined on
    /// their own.
    fn late_styles(&self, renderer: &Renderer, printed: &[String], siteurl: &str) -> Vec<Style> {
        let assets = &renderer.assets;
        let head = self.head_of(renderer);
        let mut late: Vec<Style> = assets.added_styles().collect();
        // Queued before they were registered, so in the order they were.
        if assets.custom_css_first {
            late.reverse();
        }
        // Core registers a block's `-theme` stylesheet on demand only.
        let on_demand = |handle: &str| {
            let block = handle.strip_suffix("-theme");
            block.is_some_and(|block| core_style_handles().iter().any(|core| *core == block))
        };
        let blocks = assets.styles.iter().filter(|handle| !on_demand(handle));
        late.extend(blocks.flat_map(|handle| head.enqueued(handle, siteurl)));
        late.extend(self.site.extension_styles().iter().map(Style::extension));
        // wp_enqueue_stored_styles(): in the footer of a classic theme alone.
        if self.classic.is_some() {
            let css = stylesheet(&assets.rules);
            late.push(Style::inline("core-block-supports", &css));
        }
        late.retain(|style| !printed.contains(&style.handle));
        inline_styles(&mut late);
        late
    }
}

#[cfg(test)]
mod tests;
