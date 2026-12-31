// SPDX-License-Identifier: AGPL-3.0-or-later

//! A classic theme's `wp_head()` and `wp_footer()` (ADR 0023): core's
//! callbacks at their priorities among the extensions', which print what
//! they answer, and WordPress 6.9's template
//! output buffer, which loads block assets on demand and moves the global
//! styles and the styles enqueued after the head into it once the page is
//! done (`wp_hoist_late_printed_styles()`), and the toolbar of a user who
//! shows it. Not ported yet: the late core block styles, which no template
//! tag served enqueues yet, font faces, a site icon and a `custom_css`
//! post's styles.

use std::sync::{Mutex, MutexGuard, PoisonError};

use hyscribe_model::hooks::{Core, do_action_printing};
use hyscribe_theme_json::GlobalStyles;

use super::footer::{
    a11y_container, footer_actions, footer_scripts, siteurl, wp_print_footer_scripts,
};
use super::{
    AUTO_SIZES_CSS, Assets, COMMON_CSS, COMMON_SRC, DocumentTitle, EMOJI_CSS, Head, Style,
    block_style, inline_styles, normalize_relative_css_links, of_block, style_text, toolbar_styles,
};
use crate::classic::BlockSupports;
use crate::site::{ClassicBar, Request, Site};
use crate::template::Renderer;
use crate::theme::{Theme, core_style_handles};

/// Where `classic-theme-styles` is served from, and its CSS, inlined.
pub(super) const CLASSIC_SRC: &str = "/wp-includes/css/classic-themes.min.css";
pub(super) const CLASSIC_CSS: &str =
    include_str!("../../../../wordpress/wp-includes/css/classic-themes.min.css");

/// A stylesheet of an extension's package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// `$handle`.
    pub handle: String,
    /// The file's address, empty for a style with no source.
    pub href: String,
    /// `$ver`, `None` for WordPress's version.
    pub version: Option<String>,
    /// `$media`.
    pub media: String,
    /// `wp_add_inline_style()`'s code, printed after it.
    pub after: Vec<String>,
    /// The file's contents, its `path` data: set for a style that may be
    /// inlined as `wp_maybe_inline_styles()` inlines it.
    pub css: Option<String>,
}

/// A style in the queue: core's, by handle, or an extension's file.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Queued {
    Core(&'static str),
    Link(Link),
}

impl Queued {
    fn handle(&self) -> &str {
        match self {
            Queued::Core(handle) => handle,
            Queued::Link(link) => &link.handle,
        }
    }
}

/// The styles a classic page has enqueued, core's and the extensions'
/// alike, how far its head printed them, and what its footer kept to hoist.
#[derive(Debug, Default)]
pub struct Enqueued {
    styles: Vec<Queued>,
    printed: usize,
    /// The core blocks' styles the content enqueued, once the footer has
    /// them: their handles, and as printed.
    blocks: Vec<String>,
    core_blocks: Vec<u8>,
    /// What follows them beside the block library.
    extra: Vec<u8>,
    global: Vec<u8>,
    late: Vec<u8>,
}

impl Enqueued {
    /// `wp_enqueue_style()` of an extension's file, once for each handle.
    pub fn enqueue_style(&mut self, link: Link) {
        self.style(Queued::Link(link));
    }

    /// `wp_add_inline_style()` of an extension's style already enqueued,
    /// printed with it unless it was printed already.
    pub fn add_inline_style(&mut self, handle: &str, css: &str) {
        for queued in &mut self.styles {
            if let Queued::Link(link) = queued
                && link.handle == handle
            {
                link.after.push(css.into());
            }
        }
    }

    /// `wp_dequeue_style()` of an extension's style not yet printed.
    pub fn dequeue_style(&mut self, handle: &str) {
        let printed = self.printed.min(self.styles.len());
        let mut at = 0;
        self.styles.retain(|queued| {
            at += 1;
            at <= printed || !matches!(queued, Queued::Link(link) if link.handle == handle)
        });
    }

    /// Whether the head printed the extension style `handle`.
    pub fn is_printed(&self, handle: &str) -> bool {
        self.styles
            .iter()
            .take(self.printed)
            .any(|queued| matches!(queued, Queued::Link(link) if link.handle == handle))
    }

    /// Whether the style `handle` is in the queue, printed or not.
    pub fn is_enqueued(&self, handle: &str) -> bool {
        self.blocks.iter().any(|block| block == handle)
            || self.styles.iter().any(|queued| queued.handle() == handle)
    }

    /// The extensions' stylesheets enqueued, in order.
    pub fn links(&self) -> Vec<Link> {
        let links = self.styles.iter().filter_map(|queued| match queued {
            Queued::Link(link) => Some(link.clone()),
            Queued::Core(_) => None,
        });
        links.collect()
    }

    fn style(&mut self, queued: Queued) {
        if !self.styles.iter().any(|q| q.handle() == queued.handle()) {
            self.styles.push(queued);
        }
    }
}

fn held(enqueued: &Mutex<Enqueued>) -> MutexGuard<'_, Enqueued> {
    enqueued.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A classic theme's page as its head and footer print it.
pub struct ClassicPage<'a> {
    /// The active theme, whose patterns, parts and block styles its posts have.
    pub theme: &'a Theme,
    /// The global styles of the theme's `theme.json`.
    pub global: &'a GlobalStyles,
    /// The site, read for the page.
    pub site: &'a dyn Site,
    /// The page's request.
    pub request: &'a Request,
    /// `wp_get_document_title()`.
    pub title: &'a DocumentTitle,
    /// `current_theme_supports()`.
    pub supports: &'a dyn Fn(&str) -> bool,
    /// The active theme's `stylesheet`.
    pub stylesheet: &'a str,
    /// What the page enqueued, shared with the extensions' calls.
    pub enqueued: &'a Mutex<Enqueued>,
    /// Where the head leaves the global styles to hoist: unique to the page.
    pub hole: &'a str,
    /// Whether the template has called `wp_body_open()`, where the toolbar
    /// rendered if the user shows it.
    pub body_opened: bool,
    /// The core blocks' styles the posts' content enqueued, in order.
    pub content_styles: &'a [String],
    /// What the block supports of the posts' content left.
    pub block_supports: &'a BlockSupports,
    /// `_custom_background_cb()`'s style element, empty for none.
    pub background: &'a [u8],
    /// Whether the active theme has a file of its own at a path, which a
    /// child theme's parent may have instead.
    pub own_file: &'a dyn Fn(&str) -> bool,
}

impl ClassicPage<'_> {
    /// What `wp_head()` prints.
    pub fn wp_head(&self) -> Vec<u8> {
        let renderer = Renderer::new(self.theme, self.site, self.request);
        let head = Head {
            theme: self.theme,
            site: self.site,
            request: self.request,
            context: &renderer.context,
            additional: Default::default(),
        };
        let enqueue = |handle: &'static str| held(self.enqueued).style(Queued::Core(handle));
        let feeds = (self.supports)("automatic-feed-links");
        let mut core = vec![
            Core::at(0, move || {
                enqueue("wp-img-auto-sizes-contain");
                Vec::new()
            }),
            Core::at(1, || self.title_tag()),
            Core::at(1, || self.enqueue_scripts()),
            Core::at(1, || head.robots()),
        ];
        if let Some(post) = self.request.posts.first().filter(|_| self.request.preview) {
            core.push(Core::at(1, move || super::post_preview_js(post.id)));
        }
        core.push(Core::at(2, || {
            super::hints::resource_hints(&self.site.extension_hosts(), ("wp_head", 2))
        }));
        if feeds {
            core.push(Core::at(2, || head.feed_links()));
            core.push(Core::at(3, || head.feed_links_extra()));
        }
        core.push(Core::at(4, || head.oembed_links()));
        core.push(Core::at(8, || self.print_styles()));
        core.push(Core::at(9, || self.site.extension_scripts(false, &[])));
        core.push(Core::at(10, || head.rest_links()));
        core.push(Core::at(10, super::generator));
        core.push(Core::at(10, || head.canonical(true, None)));
        core.push(Core::at(10, || self.background.to_vec()));
        core.push(Core::at(50, || self.font_faces()));
        core.push(Core::at(101, || {
            super::wp_custom_css_cb(self.site, self.stylesheet)
        }));
        do_action_printing("wp_head", &[], core)
    }

    /// `wp_print_font_faces()`: those of the `theme.json` settings, which an
    /// extension's filter may give a theme without the file.
    fn font_faces(&self) -> Vec<u8> {
        let siteurl = siteurl(self.site);
        let uri = |path: &str| {
            let folder = match (self.own_file)(path) {
                true => self.stylesheet,
                false => self.theme.template_slug(),
            };
            format!("{siteurl}/wp-content/themes/{folder}/{path}")
        };
        let families = self.global.setting(&["typography", "fontFamilies"]);
        super::font_faces(families, &uri)
    }

    /// `_wp_render_title_tag()`, for a theme that supports `title-tag`.
    fn title_tag(&self) -> Vec<u8> {
        if !(self.supports)("title-tag") {
            return Vec::new();
        }
        super::title_tag(self.title, "_wp_render_title_tag")
    }

    /// `wp_enqueue_scripts`: core's styles for a classic theme that loads
    /// block assets on demand, with the placeholders the buffer replaces.
    fn enqueue_scripts(&self) -> Vec<u8> {
        let enqueue = |handles: &'static [&'static str]| {
            Core::at(10, move || {
                let mut enqueued = held(self.enqueued);
                for handle in handles {
                    enqueued.style(Queued::Core(handle));
                }
                Vec::new()
            })
        };
        // `wp_enqueue_classic_theme_styles()`, for a theme without a `theme.json`.
        let library: &[&str] = if self.global.base_layout() {
            &[
                "wp-block-library",
                "classic-theme-styles",
                "wp-block-styles-placeholder",
            ]
        } else {
            &["wp-block-library", "wp-block-styles-placeholder"]
        };
        let mut core = Vec::new();
        // `wp_enqueue_admin_bar_bump_styles()` and
        // `wp_enqueue_admin_bar_header_styles()`, which core adds first.
        if self.site.viewer().toolbar {
            core.push(enqueue(&["dashicons", "admin-bar"]));
        }
        core.extend([
            enqueue(&["wp-emoji-styles"]),
            enqueue(library),
            // `wp_common_block_scripts_and_styles()` fires it after them.
            Core::at(10, || {
                do_action_printing("enqueue_block_assets", &[], Vec::new())
            }),
            enqueue(&["wp-global-styles-placeholder"]),
        ]);
        do_action_printing("wp_enqueue_scripts", &[], core)
    }

    /// `wp_print_styles()`: the queue so far, `common.css` inlined.
    fn print_styles(&self) -> Vec<u8> {
        let mut enqueued = held(self.enqueued);
        let out = enqueued
            .styles
            .iter()
            .flat_map(|q| self.print_style(q))
            .collect();
        enqueued.printed = enqueued.styles.len();
        out
    }

    /// `WP_Styles::do_item()` of `queued`, as the buffer leaves it.
    fn print_style(&self, queued: &Queued) -> Vec<u8> {
        match queued {
            Queued::Core("wp-img-auto-sizes-contain") => {
                Style::inline("wp-img-auto-sizes-contain", AUTO_SIZES_CSS).print("")
            }
            Queued::Core("wp-emoji-styles") => {
                Style::inline("wp-emoji-styles", EMOJI_CSS).print("")
            }
            Queued::Core(handle @ ("dashicons" | "admin-bar")) => {
                let [dashicons, admin_bar] = toolbar_styles(self.site);
                let style = if *handle == "dashicons" {
                    dashicons
                } else {
                    admin_bar
                };
                style.print(&siteurl(self.site))
            }
            Queued::Core("wp-block-library") => block_library(),
            Queued::Core("classic-theme-styles") => Style {
                inlined_src: Some(CLASSIC_SRC.into()),
                ..Style::inline("classic-theme-styles", CLASSIC_CSS)
            }
            .print(""),
            Queued::Core(handle @ "core-block-supports") => {
                Style::inline(handle, &self.block_supports.rules).print("")
            }
            Queued::Core(handle @ "core-block-supports-duotone") => Style {
                after: self.block_supports.duotone.clone(),
                ..Style::inline(handle, "")
            }
            .print(""),
            // Taken out by the buffer, its line left.
            Queued::Core("wp-block-styles-placeholder") => b"\n".to_vec(),
            // `wp-global-styles-placeholder`, which the buffer replaces.
            Queued::Core(_) => [self.hole.as_bytes(), b"\n"].concat(),
            Queued::Link(link) => Style::extension(link).print(""),
        }
    }

    /// What `wp_footer()` prints, keeping the global styles and the styles
    /// enqueued after the head for [`hoist`].
    pub fn wp_footer(&self) -> Vec<u8> {
        let siteurl = siteurl(self.site);
        let assets = Assets {
            footer: self.block_supports.svgs.clone(),
            ..Assets::default()
        };
        let mut core = vec![
            // `wp_enqueue_stored_styles()`.
            Core::at(1, || {
                if !self.block_supports.rules.is_empty() {
                    held(self.enqueued).style(Queued::Core("core-block-supports"));
                }
                Vec::new()
            }),
            // `WP_Duotone::output_footer_assets()` among them.
            Core::at(10, || {
                held(self.enqueued).style(Queued::Core("core-block-supports-duotone"));
                footer_actions(self.site, &siteurl, &assets, true)
            }),
            Core::at(20, || {
                [
                    wp_print_footer_scripts(|| {
                        self.capture();
                        footer_scripts(self.site, &assets)
                    }),
                    a11y_container(self.site, &siteurl, &assets),
                ]
                .concat()
            }),
        ];
        // `wp_admin_bar_render()`, for a template that never called
        // `wp_body_open()`.
        if !self.body_opened {
            let bar = ClassicBar::of(self.supports, false);
            core.push(Core::at(1000, move || {
                self.site.toolbar(self.request, &bar).into_bytes()
            }));
        }
        do_action_printing("wp_footer", &[], core)
    }

    /// The capture of `wp_hoist_late_printed_styles()`: the global styles,
    /// then the styles enqueued since the head.
    fn capture(&self) {
        let mut enqueued = held(self.enqueued);
        for handle in self.content_styles {
            let new = !enqueued.blocks.contains(handle);
            enqueued.blocks.extend(new.then(|| handle.clone()));
        }
        let on_page = |block: &str| {
            let handle = format!("wp-block-{}", block.trim_start_matches("core/"));
            enqueued.is_enqueued(&handle)
        };
        let css = self.global.inline_css(&on_page);
        let global = Style::inline("global-styles", &css).print("");
        let late = enqueued.styles.get(enqueued.printed..).unwrap_or_default();
        let late = late.iter().flat_map(|q| self.print_style(q)).collect();
        // The core blocks' styles, in the registry's order, inlined as
        // `wp_maybe_inline_styles()` does on `wp_footer`, on their own.
        let siteurl = siteurl(self.site);
        let order = core_style_handles().iter();
        let registered = &self.theme.inline_block_styles;
        let mut styles: Vec<Style> = order
            .filter(|handle| enqueued.blocks.contains(handle))
            .map(|handle| {
                let mut style = block_style(handle, &siteurl);
                let own = registered
                    .iter()
                    .filter(|(block, _)| of_block(handle, block));
                style.after.extend(own.map(|(_, css)| css.clone()));
                style
            })
            .collect();
        inline_styles(&mut styles);
        let core_blocks = styles.iter().flat_map(|style| style.print("")).collect();
        (enqueued.global, enqueued.late) = (global, late);
        enqueued.core_blocks = core_blocks;
        enqueued.extra = library_extra(self.theme);
    }
}

/// `wp-block-library` with `common.css` inlined, as the buffer leaves it
/// once it takes out the placeholder.
fn block_library() -> Vec<u8> {
    let css = normalize_relative_css_links(COMMON_CSS, COMMON_SRC);
    let text = format!("\n{css}\n\n/*# sourceURL={COMMON_SRC} */\n");
    [
        &b"<style id=\"wp-block-library-inline-css\">"[..],
        &style_text(text.as_bytes()),
        b"</style>\n",
    ]
    .concat()
}

/// What `wp_add_inline_style()` gives `wp-block-library`, which the buffer
/// prints after the blocks' own: the styles `theme` registers for blocks that
/// are not core's.
fn library_extra(theme: &Theme) -> Vec<u8> {
    let registered = theme.inline_block_styles.iter();
    let foreign = registered.filter(|(block, _)| !block.starts_with("core/"));
    let foreign: String = foreign.map(|(_, css)| format!("{css}\n")).collect();
    if foreign.is_empty() {
        return Vec::new();
    }
    let text = format!("\n{foreign}/*# sourceURL=wp-block-library-inline-css */\n");
    [
        &b"<style id=\"wp-block-library-inline-css-extra\">"[..],
        &style_text(text.as_bytes()),
        b"</style>\n",
    ]
    .concat()
}

/// The template output buffer's filter: the global styles the footer kept
/// in the head's `hole`, and the late styles before the first `</head>`.
pub fn hoist(page: &[u8], enqueued: &Mutex<Enqueued>, hole: &str) -> Vec<u8> {
    let enqueued = held(enqueued);
    let Some(at) = crate::formatting::find(page, 0, hole.as_bytes()) else {
        return page.to_vec();
    };
    let mut out = page.get(..at).unwrap_or_default().to_vec();
    // The core blocks' styles follow the block library's, else the late ones.
    let mut late = Vec::new();
    let blocks = [&enqueued.core_blocks[..], &enqueued.extra].concat();
    match library_end(&out).filter(|_| !blocks.is_empty()) {
        Some(end) => {
            out.splice(end..end, [&b"\n"[..], &blocks].concat());
        }
        None => late.extend_from_slice(&enqueued.core_blocks),
    }
    late.extend_from_slice(&enqueued.late);
    out.extend_from_slice(&enqueued.global);
    let rest = page.get(at + hole.len()..).unwrap_or_default();
    let head_end = (!late.is_empty()).then(|| head_end(rest)).flatten();
    match head_end {
        Some(end) => {
            out.extend_from_slice(rest.get(..end).unwrap_or_default());
            out.extend_from_slice(&late);
            out.push(b'\n');
            out.extend_from_slice(rest.get(end..).unwrap_or_default());
        }
        None => out.extend_from_slice(rest),
    }
    out
}

/// Where the block library's inline style ends in `head`.
fn library_end(head: &[u8]) -> Option<usize> {
    let tag = b"<style id=\"wp-block-library-inline-css\">";
    let start = crate::formatting::find(head, 0, tag)?;
    let close = b"</style>";
    Some(crate::formatting::find(head, start, close)? + close.len())
}

/// Where the first `</head>` closer starts, its name in any case.
fn head_end(html: &[u8]) -> Option<usize> {
    (0..html.len()).find(|&at| {
        let tag = html.get(at..at + 6).unwrap_or_default();
        let after = html.get(at + 6).copied();
        tag.eq_ignore_ascii_case(b"</head")
            && matches!(
                after,
                Some(b'>' | b'/' | b' ' | b'\t' | b'\n' | b'\x0c' | b'\r')
            )
    })
}

#[cfg(test)]
mod tests;
