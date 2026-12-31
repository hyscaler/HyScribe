// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_head()`: what a page's `<head>` prints, from the styles and script
//! modules the rendered blocks enqueued, through the `wp_head` action and
//! the `wp_robots` filter. The generator names HyScribe, and the RSD tag is
//! left out while XML-RPC is off.

use std::sync::{OnceLock, PoisonError};

use hyscribe_kses::{esc_attr, esc_url, esc_url_raw, strip_tags, wp_strip_all_tags};
use hyscribe_model::Term;
use hyscribe_model::hooks::{self, Core, CoreFilter, apply_filters_among, do_action_printing};
use hyscribe_phpser::{Key, Value, add_query_arg, is_empty_string, json_decode, urlencode};

use crate::comment_pages::{comments_pagenum_link, cpage};
use crate::discussion::{comments_open, pings_open};
use crate::interactivity::array_replace_recursive;
use crate::layout::{Rule, stylesheet};
use crate::link;
use crate::permalinks;
use crate::post::the_title;
use crate::site::{Archive, Request, Site, Taxonomy};
use crate::template::Renderer;
use crate::theme::{OwnStyle, Theme};
use classic::Link;

mod block_styles;
pub mod classic;
mod embed;
pub(crate) mod footer;
pub mod hints;
mod icon;
pub use icon::{favicon_url, site_icon_tags};
mod preview;
pub use footer::A11Y_REGIONS;
mod title;

use block_styles::{BLOCK_STYLES, THEME_STYLES};
pub use embed::{Share, embed_page, embed_secret, post_embed_html};
pub use footer::{emoji_detection_script, wp_footer};
#[cfg(test)]
pub(crate) use footer::{head_scripts, mediaelement_scripts};
pub use preview::WidgetPreview;
pub use title::{Context, DocumentTitle};

/// The WordPress version the bundled assets come from.
pub(crate) const WP_VERSION: &str = include_str!("../../../wordpress/VERSION");
/// Where `COMMON_CSS` is served from.
const COMMON_SRC: &str = "/wp-includes/css/dist/block-library/common.min.css";

/// `wp-img-auto-sizes-contain`'s inline CSS.
/// The Interactivity API's router, a dynamic dependency of the query block's
/// view.
const ROUTER_MODULE: &str = "@wordpress/interactivity-router";

/// The handle of the router's loading bar styles, which the first
/// `data-wp-router-region` of a request enqueues.
pub(crate) const ROUTER_STYLE: &str = "wp-interactivity-router-animations";

/// `WP_Interactivity_API::get_router_animation_styles()`.
const ROUTER_CSS: &str = include_str!("head/router-animations.css");

/// `WP_Interactivity_API::print_router_markup()`, on `wp_footer`.
const ROUTER_MARKUP: &str = include_str!("head/router-markup.html");

const AUTO_SIZES_CSS: &str =
    "img:is([sizes=auto i],[sizes^=\"auto,\" i]){contain-intrinsic-size:3000px 1500px}";

const COMMON_CSS: &str =
    include_str!("../../../wordpress/wp-includes/css/dist/block-library/common.min.css");
const SKIP_LINK_CSS: &str =
    include_str!("../../../wordpress/wp-includes/css/wp-block-template-skip-link.min.css");
const SCRIPT_MODULES: &[u8] = include_bytes!("../../../wordpress/wp-includes/script-modules.json");

/// `wp_print_styles( $handles )` of extensions' stylesheets: each one's tag
/// and the code added to it, never inlined.
pub fn print_extension_styles(links: &[classic::Link]) -> Vec<u8> {
    links
        .iter()
        .flat_map(|link| Style::extension(link).print(""))
        .collect()
}

/// `styles_inline_size_limit`, the default: how many bytes of stylesheets are inlined.
pub const INLINE_LIMIT: usize = 40_000;

const EMOJI_CSS: &str = "
\timg.wp-smiley, img.emoji {
\t\tdisplay: inline !important;
\t\tborder: none !important;
\t\tbox-shadow: none !important;
\t\theight: 1em !important;
\t\twidth: 1em !important;
\t\tmargin: 0 0.07em !important;
\t\tvertical-align: -0.1em !important;
\t\tbackground: none !important;
\t\tpadding: 0 !important;
\t}";

/// What rendering enqueued for the head and footer.
#[derive(Debug, Default)]
pub struct Assets {
    /// Style handles, in the order blocks enqueued them.
    pub(crate) styles: Vec<String>,
    /// The `block-supports` style engine store.
    pub(crate) rules: Vec<Rule>,
    /// Script module IDs, in the order they were enqueued.
    pub(crate) modules: Vec<String>,
    /// The inline CSS of `block-style-variation-styles`.
    pub(crate) variations: Vec<String>,
    /// The inline CSS of `wp-block-custom-css`.
    pub(crate) custom_css: Vec<String>,
    /// Whether the custom CSS was added before any variation's.
    pub(crate) custom_css_first: bool,
    /// Script handles, in the order they were enqueued.
    pub(crate) scripts: Vec<String>,
    /// The handles of the extensions' scripts that blocks enqueued.
    pub(crate) ext_scripts: Vec<String>,
    /// The Interactivity API's server state, by store namespace.
    pub(crate) state: Vec<(Key, Value)>,
    /// The Interactivity API's configuration, by store namespace.
    pub(crate) config: Vec<(Key, Value)>,
    /// `derivedStateClosures`: each store's closures that answered.
    pub(crate) derived: Vec<(Key, Value)>,
    /// What the image block's lightbox prints in the footer, once: the
    /// overlay, put in the footer by the first lightbox of the request.
    pub(crate) overlay: Option<Vec<u8>>,
    /// The overlay was added to the footer before the router's markup.
    pub(crate) overlay_first: bool,
    /// A `data-wp-router-region` was processed, which adds the router's
    /// markup to the footer: `has_processed_router_region`.
    pub(crate) router_region: bool,
    /// The template was empty, so no skip link is enqueued.
    pub(crate) no_template: bool,
    /// The duotone presets' custom properties, added to the global styles.
    pub(crate) global_presets: String,
    /// What `wp_footer()` prints first of the blocks': duotone filters.
    pub(crate) footer: Vec<u8>,
    /// The `cpage` query var the legacy comments template set.
    pub(crate) cpage: Option<i64>,
}

impl Assets {
    /// `wp_enqueue_style( $handle )`.
    pub(crate) fn enqueue_style(&mut self, handle: &str) {
        enqueue(&mut self.styles, handle);
    }

    /// `wp_enqueue_script( $handle )`.
    pub(crate) fn enqueue_script(&mut self, handle: &str) {
        enqueue(&mut self.scripts, handle);
    }

    /// `wp_enqueue_script( $handle )` of an extension's script.
    pub(crate) fn enqueue_ext_script(&mut self, handle: &str) {
        enqueue(&mut self.ext_scripts, handle);
    }

    /// `wp_enqueue_script_module( $id )`.
    pub(crate) fn enqueue_module(&mut self, id: &str) {
        enqueue(&mut self.modules, id);
    }

    /// `wp_interactivity_state( $namespace, $state )`: merged into what the
    /// namespace holds.
    pub(crate) fn interactivity_state(&mut self, namespace: &str, state: Vec<(Key, Value)>) {
        let entry = (
            Key::String(namespace.as_bytes().to_vec()),
            Value::Array(state),
        );
        self.state = array_replace_recursive(std::mem::take(&mut self.state), vec![entry]);
    }

    /// `wp_interactivity_config( $namespace, $config )`: merged into what
    /// the namespace holds.
    pub(crate) fn interactivity_config(&mut self, namespace: &str, config: Vec<(Key, Value)>) {
        let entry = (
            Key::String(namespace.as_bytes().to_vec()),
            Value::Array(config),
        );
        self.config = array_replace_recursive(std::mem::take(&mut self.config), vec![entry]);
    }

    /// Lists the closure at `path` of the store `namespace` among those that
    /// answered.
    pub(crate) fn derived_state(&mut self, (namespace, path): (Vec<u8>, Vec<u8>)) {
        let (key, path) = (Key::from_php_string(namespace), Value::String(path));
        let held = self.derived.iter_mut().find(|(name, _)| *name == key);
        match held {
            Some((_, Value::Array(paths))) => {
                if !paths.iter().any(|(_, known)| *known == path) {
                    paths.push((
                        Key::Int(i64::try_from(paths.len()).unwrap_or(i64::MAX)),
                        path,
                    ));
                }
            }
            _ => self
                .derived
                .push((key, Value::Array(vec![(Key::Int(0), path)]))),
        }
    }

    /// The variation styles and the custom CSS the blocks added, where they
    /// added any.
    fn added_styles(&self) -> impl Iterator<Item = Style> {
        let added = [
            ("block-style-variation-styles", &self.variations),
            ("wp-block-custom-css", &self.custom_css),
        ];
        let added = added.into_iter().filter(|(_, after)| !after.is_empty());
        added.map(|(handle, after)| Style {
            after: after.clone(),
            ..Style::inline(handle, "")
        })
    }

    /// `add_action( 'wp_footer', 'block_core_image_print_lightbox_overlay' )`:
    /// the overlay's markup, kept from the first image with a lightbox.
    pub(crate) fn add_overlay(&mut self, markup: impl FnOnce() -> Vec<u8>) {
        if self.overlay.is_none() {
            self.overlay_first = !self.router_region;
            self.overlay = Some(markup());
        }
    }
}

/// A queue takes each name once, where it was first enqueued.
fn enqueue(queue: &mut Vec<String>, name: &str) {
    if !queue.iter().any(|queued| queued == name) {
        queue.push(name.to_owned());
    }
}

/// A block template page's `<head>`, as `template-canvas.php` prints it; the
/// viewport, title and script modules follow an extension's at their priority.
pub fn wp_head(
    theme: &Theme,
    site: &dyn Site,
    request: &Request,
    assets: &Assets,
    title: &DocumentTitle,
) -> Vec<u8> {
    let renderer = Renderer::new(theme, site, request);
    let head = Head {
        theme,
        site,
        request,
        context: &renderer.context,
        additional: Default::default(),
    };
    let charset = site.option("blog_charset").unwrap_or_default();
    let mut out = [&b"<head>\n\t<meta charset=\""[..], &charset, b"\" />\n\t"].concat();
    let siteurl = head.siteurl();
    let head = &head;
    // _block_template_viewport_meta_tag(), wp_robots() and
    // _block_template_render_title_tag().
    let mut core = vec![
        Core::late(0, || {
            b"<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\" />\n".to_vec()
        }),
        Core::at(1, || {
            site.enqueue_extension_assets(&[], &assets.ext_scripts, &[]);
            // `wp_common_block_scripts_and_styles()`, which core added
            // before the extensions' callbacks.
            let block_assets = Core::at(10, || {
                site.block_assets_phase(true);
                let printed = do_action_printing("enqueue_block_assets", &[], Vec::new());
                site.block_assets_phase(false);
                printed
            });
            let printed = do_action_printing("wp_enqueue_scripts", &[], vec![block_assets]);
            head.additional_css();
            printed
        }),
        Core::at(1, || head.robots()),
    ];
    if let Some(post) = request.posts.first().filter(|_| request.preview) {
        core.push(Core::at(1, move || post_preview_js(post.id)));
    }
    let siteurl = &siteurl;
    let styles = move || {
        let styles = head.styles(assets).into_iter();
        styles.flat_map(|style| style.print(siteurl)).collect()
    };
    core.extend([
        Core::late(1, || title_tag(title, "_block_template_render_title_tag")),
        Core::at(2, || {
            hints::resource_hints(&site.extension_hosts(), ("wp_head", 2))
        }),
        Core::at(2, || head.feed_links()),
        Core::at(3, || head.feed_links_extra()),
        Core::at(4, || head.oembed_links()),
        Core::at(8, styles),
        Core::at(9, move || {
            let scripts = &assets.scripts;
            let own = footer::head_scripts(siteurl, scripts);
            [own, site.extension_scripts(false, scripts)].concat()
        }),
        Core::at(10, || head.rest_links()),
        Core::at(10, generator),
        Core::at(10, || head.canonical(true, assets.cpage)),
        Core::late(10, move || {
            let (registry, queue, imports) = page_modules(site, siteurl, &assets.modules);
            let modules = Modules {
                registry: &registry,
                queue: &queue,
                imports: &imports,
            };
            modules.head()
        }),
        Core::at(50, || head.font_faces()),
        icon::wp_site_icon(site),
    ]);
    out.extend(do_action_printing("wp_head", &[], core));
    out.extend_from_slice(b"</head>");
    out
}

/// Whether an extension took core's `wp_head` callback `function` off at
/// `priority`.
fn removed(function: &str, priority: i32) -> bool {
    hyscribe_model::hooks::core_removed("wp_head", function, priority)
}

/// The title tag `function` prints, `<title>` and `wp_get_document_title()`,
/// unless an extension took it off.
fn title_tag(title: &DocumentTitle, function: &str) -> Vec<u8> {
    if removed(function, 1) {
        return Vec::new();
    }
    [&b"<title>"[..], &title.get(), b"</title>\n"].concat()
}

/// `wp_get_custom_css()`: the site's Additional CSS, the `custom_css` post of
/// the theme `stylesheet`, looked up as `wp_get_custom_css_post()` looks it
/// up, with its home URL made HTTPS where `wp_replace_insecure_home_url()`
/// does, then through the extensions' `wp_get_custom_css` filter.
pub fn wp_get_custom_css(site: &dyn Site, stylesheet: &str) -> Vec<u8> {
    site.custom_css_post_lookup(stylesheet);
    let css = site.custom_css_post(stylesheet);
    let mut css = crate::content::replace_insecure_home_url(site, &css);
    if hyscribe_model::hooks::has_filter("wp_get_custom_css") {
        let name = Value::String(stylesheet.as_bytes().to_vec());
        css = hyscribe_model::hooks::apply_filters("wp_get_custom_css", css, &[&name]);
    }
    css
}

/// The Additional CSS of a preview in the milestone comments
/// `customize-preview.js` finds it by, which the stored CSS never keeps.
fn milestoned(css: &str) -> String {
    const BEGIN: &str = "/*BEGIN_CUSTOMIZER_CUSTOM_CSS*/";
    const END: &str = "/*END_CUSTOMIZER_CUSTOM_CSS*/";
    let css = css.replace(BEGIN, "").replace(END, "");
    format!("{BEGIN}\n{css}\n{END}")
}

/// `wp_custom_css_cb()` of a classic theme, on `wp_head` at 101: the
/// Additional CSS in a style tag. A block theme's goes into its global
/// styles instead (`wp_enqueue_global_styles()` takes this callback off).
/// The text is set as the HTML API sets a style element's: `</style` escaped.
pub(crate) fn wp_custom_css_cb(site: &dyn Site, stylesheet: &str) -> Vec<u8> {
    if removed("wp_custom_css_cb", 101) {
        return Vec::new();
    }
    let css = wp_get_custom_css(site, stylesheet);
    // PHP's `! $styles`: empty and "0" are false, except in a preview.
    if (css.is_empty() || css == b"0") && !site.customize_preview() {
        return Vec::new();
    }
    [
        &b"<style id=\"wp-custom-css\">\n"[..],
        &style_text(&css),
        b"\n</style>\n",
    ]
    .concat()
}

/// `wp_generator()`, with HyScribe's name and version.
fn generator() -> Vec<u8> {
    let version = env!("CARGO_PKG_VERSION");
    format!("<meta name=\"generator\" content=\"HyScribe {version}\" />\n").into_bytes()
}

/// `wp_post_preview_js()` for the global post `id`.
fn post_preview_js(id: u64) -> Vec<u8> {
    format!(
        "<script>\n\t( function() {{\n\t\tvar query = document.location.search;\n\n\t\tif ( query && query.indexOf( 'preview=true' ) !== -1 ) {{\n\t\t\twindow.name = 'wp-preview-{id}';\n\t\t}}\n\n\t\tif ( window.addEventListener ) {{\n\t\t\twindow.addEventListener( 'pagehide', function() {{ window.name = ''; }} );\n\t\t}}\n\t}}());\n\t//# sourceURL=wp_post_preview_js\t\n</script>\n"
    )
    .into_bytes()
}

struct Head<'a> {
    theme: &'a Theme,
    site: &'a dyn Site,
    request: &'a Request,
    context: &'a crate::core_blocks::Context<'a>,
    /// What `wp_get_custom_css()` answered, asked once.
    additional: std::cell::OnceCell<Vec<u8>>,
}

impl Head<'_> {
    /// The site's Additional CSS, which a block theme's
    /// `wp_enqueue_global_styles()` asks for on `wp_enqueue_scripts`.
    fn additional_css(&self) -> &[u8] {
        self.additional
            .get_or_init(|| wp_get_custom_css(self.site, &self.theme.slug))
    }

    fn option(&self, name: &str) -> Vec<u8> {
        self.site.option(name).unwrap_or_default()
    }

    fn siteurl(&self) -> String {
        String::from_utf8_lossy(&self.option("siteurl")).into_owned()
    }

    fn truthy(&self, name: &str) -> bool {
        !is_empty_string(&self.option(name))
    }

    /// The main query's post on a singular request.
    fn queried_post(&self) -> Option<&hyscribe_model::Post> {
        self.request.posts.first().filter(|_| self.request.singular)
    }

    /// `wp_robots()`: the `wp_robots` filter over core's callbacks, each
    /// setting directives where `when` says.
    fn robots(&self) -> Vec<u8> {
        let public = self.truthy("blog_public");
        let follow = if public { "follow" } else { "nofollow" };
        let no_robots = [("noindex", Value::Bool(true)), (follow, Value::Bool(true))];
        let large = [("max-image-preview", Value::String(b"large".to_vec()))];
        // A comment reply link, or an unapproved comment's preview.
        let asked = |name| self.request.get.get_str(name).is_some();
        let reply = asked("replytocom") || asked("unapproved") && asked("moderation-hash");
        // wp_robots_noindex(), _noindex_embeds(), _noindex_search(),
        // _max_image_preview_large(), and for a reply wp_robots_no_robots().
        let core: Vec<CoreFilter<'_>> = [
            (!public, &no_robots[..]),
            (self.request.embed, &no_robots),
            (self.request.search.is_some(), &no_robots),
            (public, &large),
            (reply, &no_robots),
        ]
        .into_iter()
        .map(|(when, directives)| -> CoreFilter<'_> {
            (
                10,
                Box::new(move |robots| directed(robots, when, directives)),
            )
        })
        .collect();
        let robots = apply_filters_among("wp_robots", Value::Array(Vec::new()), &[], core);
        let content: Vec<Vec<u8>> = robots
            .as_array()
            .unwrap_or_default()
            .iter()
            .filter_map(|(directive, value)| match value {
                Value::String(value) => {
                    Some([&directive.to_php_string(), &b":"[..], value].concat())
                }
                value => (!value.is_empty()).then(|| directive.to_php_string()),
            })
            .collect();
        if content.is_empty() {
            return Vec::new();
        }
        format!(
            "<meta name='robots' content='{}' />\n",
            esc_attr(&content.join(&b", "[..]))
        )
        .into_bytes()
    }

    /// A feed's `<link>`.
    fn feed_link(title: &str, href: &[u8]) -> String {
        format!(
            "<link rel=\"alternate\" type=\"application/rss+xml\" title=\"{}\" href=\"{}\" />\n",
            esc_attr(title.as_bytes()),
            String::from_utf8_lossy(&esc_url(href))
        )
    }

    /// `feed_links()`.
    fn feed_links(&self) -> Vec<u8> {
        let name = String::from_utf8_lossy(&self.option("blogname")).into_owned();
        let mut out = Head::feed_link(
            &format!("{name} &raquo; Feed"),
            &permalinks::feed_link(self.site, "rss2"),
        );
        out.push_str(&Head::feed_link(
            &format!("{name} &raquo; Comments Feed"),
            &permalinks::feed_link(self.site, "comments_rss2"),
        ));
        out.into_bytes()
    }

    /// `feed_links_extra()`.
    fn feed_links_extra(&self) -> Vec<u8> {
        if removed("feed_links_extra", 3) {
            return Vec::new();
        }
        let name = String::from_utf8_lossy(&self.option("blogname")).into_owned();
        let extra = if let Some(post) = self.queried_post() {
            let open = comments_open(self.site, self.request.now, post)
                || pings_open(self.site, self.request.now, post)
                || post.comment_count > 0;
            open.then(|| {
                let title = esc_attr(&strip_tags(&the_title(post)));
                let href = permalinks::post_comments_feed_link(self.site, post, "rss2");
                (format!("{name} &raquo; {title} Comments Feed"), href)
            })
        } else if let Some(Archive::Term(taxonomy, term)) = &self.request.archive {
            // A term archive without its term has no feed of its own, and
            // no search feed either.
            term.as_ref()
                .map(|term| self.term_feed_link(&name, *taxonomy, term))
        } else if let Some(Archive::PostType(kind, object)) = &self.request.archive {
            let title = format!(
                "{name} &raquo; {} Feed",
                String::from_utf8_lossy(&object.label)
            );
            permalinks::post_type_archive_feed_link(self.site, kind, "rss2")
                .map(|href| (title, href))
        } else if let Some(Archive::Custom(taxonomy, singular, Some(term))) = &self.request.archive
        {
            let title = format!(
                "{name} &raquo; {} {} Feed",
                String::from_utf8_lossy(&term.name),
                String::from_utf8_lossy(singular)
            );
            let href = permalinks::term_feed_link(self.site, taxonomy, term, "rss2");
            Some((title, href))
        } else if let Some(Archive::Author(id, user)) = &self.request.archive {
            // get_the_author_meta( 'display_name', (int) get_query_var( 'author' ) ):
            // for 0, `$authordata`'s, which the rendered template leaves at
            // the first post's author.
            let user = if *id == 0 {
                let first = self.request.posts.first();
                first.and_then(|post| self.site.user(post.author))
            } else {
                user.clone()
            };
            let display = user.map_or_else(Vec::new, |user| user.display_name);
            let title = format!(
                "{name} &raquo; Posts by {} Feed",
                String::from_utf8_lossy(&display)
            );
            Some((title, permalinks::author_feed_link(self.site, *id, "rss2")))
        } else {
            self.request.search.as_ref().map(|search| {
                let title = format!(
                    "{name} &raquo; Search Results for &#8220;{}&#8221; Feed",
                    String::from_utf8_lossy(search)
                );
                (
                    title,
                    permalinks::search_feed_link(self.site, search, "rss2"),
                )
            })
        };
        extra
            .map(|(title, href)| Head::feed_link(&title, &href).into_bytes())
            .unwrap_or_default()
    }

    /// `feed_links_extra()` of a term archive: the feed's name and
    /// `get_term_feed_link()`.
    fn term_feed_link(&self, name: &str, taxonomy: Taxonomy, term: &Term) -> (String, Vec<u8>) {
        let slug = taxonomy.name();
        let kind = match taxonomy {
            Taxonomy::Category => "Category",
            Taxonomy::Tag => "Tag",
            Taxonomy::Format => "Format",
        };
        let title = format!(
            "{name} &raquo; {} {kind} Feed",
            String::from_utf8_lossy(&term.name)
        );
        (
            title,
            permalinks::term_feed_link(self.site, slug, term, "rss2"),
        )
    }

    /// The styles a rendered block enqueued by `handle`: the theme's own, an
    /// extension's with those it needs, or a core block's.
    fn enqueued(&self, handle: &str, siteurl: &str) -> Vec<Style> {
        let mut own = self.theme.styles.iter();
        if let Some(own) = own.find(|style| style.handle == handle) {
            return vec![self.own_style(own, siteurl)];
        }
        let links = self.site.extension_styles_of(handle);
        match links.is_empty() {
            true => vec![block_style(handle, siteurl)],
            false => links.iter().map(Style::extension).collect(),
        }
    }

    /// The styles `wp_print_styles()` prints: the queue as the head's
    /// actions build it, after `wp_maybe_inline_styles()`.
    fn styles(&self, assets: &Assets) -> Vec<Style> {
        let siteurl = self.siteurl();
        let mut queue = vec![Style::inline("wp-img-auto-sizes-contain", AUTO_SIZES_CSS)];
        if self.site.viewer().toolbar {
            queue.extend(toolbar_styles(self.site));
        }
        let gone = |handle: &&String| !self.site.style_gone(handle);
        for handle in assets.styles.iter().filter(gone) {
            let mut styles = self.enqueued(handle, &siteurl);
            // enqueue_block_styles_assets(): the theme's block styles' CSS
            // follows their block's stylesheet.
            for style in &mut styles {
                let registered = self.theme.inline_block_styles.iter();
                let own = registered.filter(|(block, _)| of_block(&style.handle, block));
                style.after.extend(own.map(|(_, css)| css.clone()));
            }
            queue.extend(styles);
        }
        let on_page = |name: &str| {
            let handle = format!("wp-block-{}", name.trim_start_matches("core/"));
            queue.iter().any(|style| style.handle == handle)
        };
        // A block theme's `wp_enqueue_global_styles()` puts the Additional
        // CSS, trimmed, before the global styles' own custom CSS.
        let global = self.global_css(&on_page);
        let library = Style::file("wp-block-library", COMMON_SRC, COMMON_CSS, None);
        let mut global = Style::inline("global-styles", &global);
        if !assets.global_presets.is_empty() {
            global.after.push(assets.global_presets.clone());
        }
        let emoji = Style::inline("wp-emoji-styles", EMOJI_CSS);
        // What the extensions enqueued on `enqueue_block_assets`, which
        // `wp_common_block_scripts_and_styles()` fires after the library's.
        let block_assets = self.site.extension_block_styles();
        let block_assets = block_assets.iter().map(Style::extension);
        if assets.variations.is_empty() && assets.custom_css.is_empty() {
            queue.extend([emoji, library]);
            queue.extend(block_assets);
            queue.push(global);
        } else {
            // The variation styles and the custom CSS, enqueued before emoji
            // styles, print after what they depend on.
            queue.extend([library, global]);
            queue.extend(assets.added_styles());
            queue.push(emoji);
            queue.extend(block_assets);
        }
        queue.push(Style::inline(
            "core-block-supports",
            &stylesheet(&assets.rules),
        ));
        if !assets.no_template {
            queue.push(Style::file(
                "wp-block-template-skip-link",
                "/wp-includes/css/wp-block-template-skip-link.min.css",
                SKIP_LINK_CSS,
                None,
            ));
        }
        // The extensions' callbacks on `wp_enqueue_scripts` run before the
        // theme's.
        let extensions = self.site.extension_styles();
        queue.extend(extensions.iter().map(Style::extension));
        for own in self.theme.styles.iter().filter(|own| own.block.is_none()) {
            queue.push(self.own_style(own, &siteurl));
        }
        // A handle prints once, where it was first queued.
        let mut seen = std::collections::HashSet::new();
        queue.retain(|style| seen.insert(style.handle.clone()));
        inline_styles(&mut queue);
        queue
    }

    /// The global styles of a block theme with the blocks `on_page`, the
    /// Additional CSS among them.
    fn global_css(&self, on_page: &dyn Fn(&str) -> bool) -> String {
        let additional = String::from_utf8_lossy(self.additional_css());
        let additional = additional.trim_matches([' ', '\n', '\r', '\t', '\x0b', '\0']);
        let additional = match self.site.customize_preview() {
            true => milestoned(additional),
            false => additional.to_string(),
        };
        self.theme.global.inline_css_with(on_page, &additional)
    }

    /// A stylesheet of the theme's own files, `wp_style_add_data( 'path' )`
    /// named.
    fn own_style(&self, own: &OwnStyle, siteurl: &str) -> Style {
        Style::file(
            &own.handle,
            &format!("{siteurl}/wp-content/themes/{}/{}", own.theme, own.src),
            own.css,
            own.version.as_deref(),
        )
    }

    /// `rel_canonical()`, and with `shortlink`, `wp_shortlink_wp_head()`:
    /// on `wp_head`, where an extension may take `rel_canonical` off.
    fn canonical(&self, shortlink: bool, set_cpage: Option<i64>) -> Vec<u8> {
        let Some(post) = self.queried_post().filter(|post| post.id != 0) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let removed = shortlink && removed("rel_canonical", 10);
        // wp_get_canonical_url()
        if !removed && crate::attachment::post_status(self.site, post) == "publish" {
            let mut url = self.context.permalink(post);
            if self.request.page >= 2 {
                url = permalinks::paged(self.site, &url, self.request.page);
            }
            let cpage = set_cpage.map_or_else(|| cpage(self.request), Value::Int);
            if !cpage.is_empty() {
                url = comments_pagenum_link(self.context, cpage.to_int(), 0);
            }
            out.extend(
                [
                    &b"<link rel=\"canonical\" href=\""[..],
                    &esc_url(&url),
                    b"\" />\n",
                ]
                .concat(),
            );
        }
        if !shortlink {
            return out;
        }
        let front_page =
            link::front_page(&self.option("show_on_front"), &self.option("page_on_front"));
        let shortlink =
            link::shortlink(&self.site.home_url(), front_page, self.request).unwrap_or_default();
        out.extend(
            [
                &b"<link rel='shortlink' href='"[..],
                &esc_url(&shortlink),
                b"' />\n",
            ]
            .concat(),
        );
        out
    }

    /// `wp_oembed_add_discovery_links()`: a singular request's oEmbed
    /// endpoints for its post's permalink.
    fn oembed_links(&self) -> Vec<u8> {
        let Some(post) = self.queried_post() else {
            return Vec::new();
        };
        // `get_oembed_endpoint_url()`: `add_query_arg()` encodes the plain
        // route.
        let links = permalinks::Permalinks::of(self.site);
        let (route, separator): (&str, &[u8]) = if links.pretty() {
            ("/oembed/1.0/embed", b"?url=")
        } else {
            ("%2Foembed%2F1.0%2Fembed", b"&url=")
        };
        let endpoint = [
            &link::rest_url(&self.site.home_url(), &links, route)[..],
            separator,
            &urlencode(&self.context.permalink(post)),
        ]
        .concat();
        let link = |title: &str, kind: &str, href: &[u8]| {
            format!(
                "<link rel=\"alternate\" title=\"{title}\" type=\"{kind}\" href=\"{}\" />\n",
                String::from_utf8_lossy(&esc_url(href))
            )
        };
        let xml = [&endpoint[..], b"&format=xml"].concat();
        [
            link("oEmbed (JSON)", "application/json+oembed", &endpoint),
            link("oEmbed (XML)", "text/xml+oembed", &xml),
        ]
        .concat()
        .into_bytes()
    }

    /// `rest_output_link_wp_head()`, printed without a trailing newline,
    /// as PHP prints it.
    fn rest_links(&self) -> Vec<u8> {
        let links = permalinks::Permalinks::of(self.site);
        let (root, route) = link::rest_links(&self.site.home_url(), &links, self.request);
        let mut out = format!(
            "<link rel=\"https://api.w.org/\" href=\"{}\" />",
            String::from_utf8_lossy(&esc_url(&root))
        );
        if let Some(route) = route {
            out.push_str(&format!(
                "<link rel=\"alternate\" title=\"JSON\" type=\"application/json\" href=\"{}\" />",
                String::from_utf8_lossy(&esc_url(&route))
            ));
        }
        out.into_bytes()
    }

    /// `wp_print_font_faces()`: the theme's font faces from `theme.json`.
    fn font_faces(&self) -> Vec<u8> {
        let siteurl = self.siteurl();
        font_faces(
            self.theme.global.setting(&["typography", "fontFamilies"]),
            &|path| self.theme.file_uri(&siteurl, path),
        )
    }
}

impl Theme {
    /// `wp_print_font_faces()` `with_theme` (not for a missing child), then
    /// `wp_print_font_faces_from_style_variations()`, as the admin prints.
    pub fn admin_font_faces(&self, siteurl: &str, with_theme: bool) -> Vec<u8> {
        let mut known = self
            .admin_fonts
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some((_, _, css)) = known
            .iter()
            .find(|(url, with, _)| url == siteurl && *with == with_theme)
        {
            return css.clone();
        }
        let css = self.build_admin_font_faces(siteurl, with_theme);
        if known.len() >= 4 {
            known.clear();
        }
        known.push((siteurl.to_owned(), with_theme, css.clone()));
        css
    }

    fn build_admin_font_faces(&self, siteurl: &str, with_theme: bool) -> Vec<u8> {
        let theme_uri = |path: &str| self.file_uri(siteurl, path);
        let families = self.global.setting(&["typography", "fontFamilies"]);
        let mut out = if with_theme {
            font_faces(families, &theme_uri)
        } else {
            Vec::new()
        };
        let mut fonts = Vec::new();
        for variation in self.raw_variations() {
            let families = variation
                .get_str("settings")
                .and_then(|v| v.get_str("typography"))
                .and_then(|v| v.get_str("fontFamilies"))
                .and_then(Value::as_array)
                .unwrap_or_default();
            fonts.extend(families.iter().map(|(_, family)| family.clone()));
        }
        let setting = Value::Array(vec![(
            hyscribe_phpser::Key::String(b"theme".to_vec()),
            Value::Array(
                fonts
                    .into_iter()
                    .enumerate()
                    .map(|(i, family)| (hyscribe_phpser::Key::Int(i as i64), family))
                    .collect(),
            ),
        )]);
        out.extend(font_faces(Some(&setting), &theme_uri));
        out
    }
}

/// `wp_print_font_faces()` for a `fontFamilies` setting, with `file:./`
/// sources as the URLs `theme_uri` gives their paths (`get_theme_file_uri()`).
fn font_faces(families: Option<&Value>, theme_uri: &dyn Fn(&str) -> String) -> Vec<u8> {
    let mut css = Vec::new();
    for (_, origin) in families.and_then(Value::as_array).unwrap_or_default() {
        for (_, family) in origin.as_array().unwrap_or_default() {
            let (Some(faces), Some(name)) = (
                family.get_str("fontFace").filter(|v| !v.is_empty()),
                family.get_str("fontFamily").filter(|v| !v.is_empty()),
            ) else {
                continue;
            };
            // maybe_parse_name_from_comma_separated_list()
            let name = name.to_php_string();
            let name = name.split(|&b| b == b',').next().unwrap_or_default();
            let name = trim_quotes(name);
            if name.is_empty() {
                continue;
            }
            for (_, face) in faces.as_array().unwrap_or_default() {
                if let Some(rule) = font_face(face, name, theme_uri) {
                    css.push(rule);
                }
            }
        }
    }
    if css.is_empty() {
        return Vec::new();
    }
    // An `@font-face` rule is left after wp_strip_all_tags().
    let css = wp_strip_all_tags(&css.join(&b'\n'), false);
    [
        &b"<style class=\"wp-fonts-local\">\n"[..],
        &style_text(&css),
        b"\n</style>\n",
    ]
    .concat()
}

/// One `@font-face` rule, as `WP_Font_Face_Resolver` converts a
/// `fontFace` entry and `WP_Font_Face` validates and prints it.
fn font_face(face: &Value, family: &[u8], theme_uri: &dyn Fn(&str) -> String) -> Option<Vec<u8>> {
    // convert_font_face_properties(): the family set, then the keys
    // kebab-cased, which moves camelCase keys to the end.
    let mut properties: Vec<(String, Value)> = face
        .as_array()
        .unwrap_or_default()
        .iter()
        .map(|(key, value)| {
            (
                String::from_utf8_lossy(&key.to_php_string()).into_owned(),
                value.clone(),
            )
        })
        .collect();
    set(
        &mut properties,
        "font-family".to_owned(),
        Value::String(family.to_vec()),
    );
    for (key, value) in properties.clone() {
        let kebab = hyscribe_theme_json::kebab_case(&key);
        set(&mut properties, kebab.clone(), value);
        if kebab != key {
            properties.retain(|(k, _)| *k != key);
        }
    }
    // An empty source fails validation converted or not.
    if let Some((_, src)) = properties.iter_mut().find(|(k, _)| k == "src") {
        *src = theme_file_uris(src, theme_uri);
    }
    // validate_font_face_declarations(), after wp_parse_args().
    let mut face: Vec<(String, Value)> =
        ["font-family", "font-style", "font-weight", "font-display"]
            .iter()
            .zip(["", "normal", "400", "fallback"])
            .map(|(key, default)| (key.to_string(), Value::String(default.as_bytes().to_vec())))
            .collect();
    for (key, value) in properties {
        set(&mut face, key, value);
    }
    let get = |face: &[(String, Value)], key: &str| {
        face.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
    };
    // to_kebab_case() loops over a copy that ends with the definition's
    // family, so that name wins and is never empty.
    let family = get(&face, "font-family").unwrap_or_default();
    let src = get(&face, "src").filter(|v| !v.is_empty())?;
    // A source that is not empty is a list by now.
    let sources: Vec<Vec<u8>> = src
        .as_array()
        .unwrap_or_default()
        .iter()
        .map(|(_, v)| match v {
            Value::String(s) if !is_empty_string(s) => Some(s.clone()),
            _ => None,
        })
        .collect::<Option<_>>()?;
    if !matches!(
        get(&face, "font-weight"),
        Some(Value::String(_) | Value::Int(_))
    ) {
        return None;
    }
    let display = get(&face, "font-display")
        .map(|v| v.to_php_string())
        .unwrap_or_default();
    if !["auto", "block", "fallback", "swap", "optional"]
        .iter()
        .any(|d| d.as_bytes() == display)
    {
        set(
            &mut face,
            "font-display".to_owned(),
            Value::String(b"fallback".to_vec()),
        );
    }
    face.retain(|(key, _)| VALID_FONT_PROPERTIES.contains(&key.as_str()));
    let mut css = Vec::new();
    for (key, value) in &face {
        let value = match key.as_str() {
            "src" => compile_src(&sources),
            "font-family" => {
                let name = family.to_php_string();
                if name.contains(&b' ') && !name.contains(&b'"') && !name.contains(&b'\'') {
                    [&b"\""[..], &name, b"\""].concat()
                } else {
                    name
                }
            }
            "font-variation-settings" if matches!(value, Value::Array(_)) => value
                .as_array()
                .unwrap_or_default()
                .iter()
                .map(|(k, v)| [&b"\""[..], &k.to_php_string(), b"\" ", &v.to_php_string()].concat())
                .collect::<Vec<_>>()
                .join(&b", "[..]),
            _ => value.to_php_string(),
        };
        if !is_empty_string(&value) {
            css.extend([key.as_bytes(), b":", &value, b";"].concat());
        }
    }
    Some([&b"@font-face{"[..], &css, b"}"].concat())
}

/// `to_theme_file_uri()`: `file:./` sources as URLs in the theme.
fn theme_file_uris(src: &Value, theme_uri: &dyn Fn(&str) -> String) -> Value {
    let uri = |url: &Value| match url {
        Value::String(s) if s.starts_with(b"file:./") => {
            let path = String::from_utf8_lossy(s.get(7..).unwrap_or_default());
            Value::String(theme_uri(&path).into_bytes())
        }
        other => other.clone(),
    };
    match src {
        Value::Array(list) => Value::Array(list.iter().map(|(k, v)| (k.clone(), uri(v))).collect()),
        other => Value::Array(vec![(hyscribe_phpser::Key::Int(0), uri(other))]),
    }
}

const VALID_FONT_PROPERTIES: [&str; 14] = [
    "ascent-override",
    "descent-override",
    "font-display",
    "font-family",
    "font-stretch",
    "font-style",
    "font-weight",
    "font-variant",
    "font-feature-settings",
    "font-variation-settings",
    "line-gap-override",
    "size-adjust",
    "src",
    "unicode-range",
];

/// `$array[ $key ] = $value`: in place, or appended.
/// `$robots[ $directive ] = $value` for each of `directives` when `when`,
/// on the directives so far; core's callbacks take only an array.
fn directed(mut robots: Value, when: bool, directives: &[(&str, Value)]) -> Value {
    if let (true, Value::Array(entries)) = (when, &mut robots) {
        for (directive, value) in directives {
            set(
                entries,
                Key::String(directive.as_bytes().to_vec()),
                value.clone(),
            );
        }
    }
    robots
}

/// `$array[ $key ] = $value`: a key keeps the place it first had.
pub(crate) fn set<K: PartialEq, V>(entries: &mut Vec<(K, V)>, key: K, value: V) {
    match entries.iter_mut().find(|(k, _)| *k == key) {
        Some(entry) => entry.1 = value,
        None => entries.push((key, value)),
    }
}

/// `order_src()` and `compile_src()`: data URLs first, then one URL per
/// format, best first.
fn compile_src(sources: &[Vec<u8>]) -> Vec<u8> {
    let mut by_format: Vec<(Vec<u8>, &[u8])> = Vec::new();
    let mut parts: Vec<Vec<u8>> = Vec::new();
    for url in sources {
        if hyscribe_phpser::php_trim(url).starts_with(b"data:") {
            parts.push([&b"url("[..], url, b")"].concat());
            continue;
        }
        let base = url.rsplit(|&b| b == b'/').next().unwrap_or_default();
        let extension = base
            .iter()
            .rposition(|&b| b == b'.')
            .map_or(&b""[..], |at| base.get(at + 1..).unwrap_or_default());
        set(&mut by_format, extension.to_vec(), url);
    }
    for (extension, format) in [
        ("woff2", "woff2"),
        ("woff", "woff"),
        ("ttf", "truetype"),
        ("eot", "embedded-opentype"),
        ("otf", "opentype"),
    ] {
        if let Some((_, url)) = by_format
            .iter()
            .find(|(f, url)| f == extension.as_bytes() && !is_empty_string(url))
        {
            parts.push([&b"url('"[..], url, b"') format('", format.as_bytes(), b"')"].concat());
        }
    }
    parts.join(&b", "[..])
}

fn trim_quotes(text: &[u8]) -> &[u8] {
    let start = text
        .iter()
        .position(|&b| b != b'"' && b != b'\'')
        .unwrap_or(text.len());
    let end = text
        .iter()
        .rposition(|&b| b != b'"' && b != b'\'')
        .map_or(start, |at| at + 1);
    text.get(start..end).unwrap_or_default()
}

/// Whether `handle` is the stylesheet of the core block `block`.
fn of_block(handle: &str, block: &str) -> bool {
    let name = block.strip_prefix("core/");
    name.is_some_and(|name| handle.strip_prefix("wp-block-") == Some(name))
}

/// A style a rendered block enqueued, by its handle: a core block's
/// stylesheet, or nothing for a block without one.
fn block_style(handle: &str, siteurl: &str) -> Style {
    if handle == ROUTER_STYLE {
        return Style::inline(handle, ROUTER_CSS);
    }
    // MediaElement's two stylesheets, linked: `wp_audio_shortcode()` and
    // `wp_video_shortcode()` enqueue them.
    match handle {
        "mediaelement" => {
            let src = "/wp-includes/js/mediaelement/mediaelementplayer-legacy.min.css";
            return Style::link(handle, src, Some("4.2.17"));
        }
        "wp-mediaelement" => {
            let src = "/wp-includes/js/mediaelement/wp-mediaelement.min.css";
            return Style::link(handle, src, None);
        }
        _ => {}
    }
    let name = handle.strip_prefix("wp-block-");
    // `wp-block-<name>-theme`, from a theme's `wp-block-styles` support.
    if let Some(folder) = name.and_then(|name| name.strip_suffix("-theme")) {
        return match THEME_STYLES.iter().find(|(known, _)| *known == folder) {
            Some((_, css)) => Style::file(
                handle,
                &format!("{siteurl}/wp-includes/blocks/{folder}/theme.min.css"),
                css,
                None,
            ),
            None => Style::inline(handle, ""),
        };
    }
    let css = name.and_then(|name| BLOCK_STYLES.iter().find(|(folder, _)| *folder == name));
    match css {
        Some((folder, css)) => Style::file(
            handle,
            &format!("{siteurl}/wp-includes/blocks/{folder}/style.min.css"),
            css,
            None,
        ),
        None => Style::inline(handle, ""),
    }
}

/// A registered style as `WP_Styles` prints it.
struct Style {
    handle: String,
    /// The stylesheet URL, `None` once inlined or for inline-only styles.
    src: Option<String>,
    /// The stylesheet's contents, its `path` data.
    css: Option<std::borrow::Cow<'static, str>>,
    /// `ver`; `None` for the WordPress version.
    version: Option<String>,
    /// The `after` inline styles.
    after: Vec<String>,
    /// `inlined_src`.
    inlined_src: Option<String>,
    /// `$media`.
    media: String,
}

impl Style {
    fn file(handle: &str, src: &str, css: &'static str, version: Option<&str>) -> Style {
        Style {
            handle: handle.to_owned(),
            src: Some(src.to_owned()),
            css: Some(std::borrow::Cow::Borrowed(css)),
            version: version.map(str::to_owned),
            after: Vec::new(),
            inlined_src: None,
            media: "all".into(),
        }
    }

    /// A stylesheet linked as it is, never inlined.
    fn link(handle: &str, src: &str, version: Option<&str>) -> Style {
        Style {
            handle: handle.to_owned(),
            src: Some(src.to_owned()),
            css: None,
            version: version.map(str::to_owned),
            after: Vec::new(),
            inlined_src: None,
            media: "all".into(),
        }
    }

    /// An extension's stylesheet, with the code added after it; one with no
    /// address is only that code.
    fn extension(link: &Link) -> Style {
        let src = (!link.href.is_empty()).then(|| link.href.clone());
        Style {
            src,
            after: link.after.clone(),
            media: link.media.clone(),
            css: link.css.clone().map(std::borrow::Cow::Owned),
            ..Style::link(&link.handle, &link.href, link.version.as_deref())
        }
    }

    /// `wp_register_style( $handle, false )` with `wp_add_inline_style()`,
    /// which ignores empty code.
    fn inline(handle: &str, css: &str) -> Style {
        Style {
            handle: handle.to_owned(),
            src: None,
            css: None,
            version: None,
            after: (!is_empty_string(css.as_bytes()))
                .then(|| css.to_owned())
                .into_iter()
                .collect(),
            inlined_src: None,
            media: "all".into(),
        }
    }

    /// `WP_Styles::do_item()`, a stylesheet's path linked from `base`, the
    /// site's address.
    fn print(&self, base: &str) -> Vec<u8> {
        let mut out = Vec::new();
        if let Some(src) = &self.src {
            let version = self.version.as_deref().unwrap_or(WP_VERSION.trim());
            let absolute = ["http://", "https://", "//"]
                .iter()
                .any(|scheme| src.starts_with(scheme));
            let base = if absolute { "" } else { base };
            let separator = if src.contains('?') { '&' } else { '?' };
            let href = format!(
                "{base}{src}{separator}ver={}",
                String::from_utf8_lossy(&hyscribe_phpser::rawurlencode(version.as_bytes()))
            );
            out.extend(
                format!(
                    "<link rel='stylesheet' id='{}-css' href='{}' media='{}' />\n",
                    esc_attr(self.handle.as_bytes()),
                    String::from_utf8_lossy(&esc_url(href.as_bytes())),
                    esc_attr(self.media.as_bytes())
                )
                .into_bytes(),
            );
        }
        if self.after.is_empty() {
            return out;
        }
        // print_inline_style(), with its source URL comment.
        let source = match (&self.inlined_src, self.after.len()) {
            (Some(src), 1) => String::from_utf8_lossy(&esc_url_raw(src.as_bytes())).into_owned(),
            _ => String::from_utf8_lossy(&hyscribe_phpser::rawurlencode(
                format!("{}-inline-css", self.handle).as_bytes(),
            ))
            .into_owned(),
        };
        let text = [self.after.join("\n"), format!("/*# sourceURL={source} */")].join("\n");
        out.extend(
            [
                format!(
                    "<style id=\"{}-inline-css\">\n",
                    esc_attr(self.handle.as_bytes())
                )
                .as_bytes(),
                &style_text(text.as_bytes()),
                b"\n</style>\n",
            ]
            .concat(),
        );
        out
    }
}

/// `admin-bar`, enqueued as the toolbar is set up, after `dashicons`, which
/// it depends on, with what `wp_enqueue_admin_bar_bump_styles()` and
/// `wp_enqueue_admin_bar_header_styles()` add and the HyScribe item's CSS.
fn toolbar_styles(site: &dyn Site) -> [Style; 2] {
    let bump = "\n\t\t@media screen { html { margin-top: 32px !important; } }\n\t\t@media screen and ( max-width: 782px ) { html { margin-top: 46px !important; } }\n\t";
    let after = vec![
        bump.to_owned(),
        "@media print { #wpadminbar { display:none; } }".to_owned(),
        site.toolbar_style(),
    ];
    let bar = Style {
        after: after.into_iter().filter(|css| !css.is_empty()).collect(),
        ..Style::link("admin-bar", "/wp-includes/css/admin-bar.min.css", None)
    };
    [
        Style::link("dashicons", "/wp-includes/css/dashicons.min.css", None),
        bar,
    ]
}

/// `wp_maybe_inline_styles()`: the smallest stylesheets inlined, until
/// the next would pass the limit.
fn inline_styles(queue: &mut [Style]) {
    let mut candidates: Vec<&mut Style> = queue
        .iter_mut()
        // A stylesheet with contents has a source until it is inlined.
        .filter(|style| style.css.is_some())
        .collect();
    candidates.sort_by_key(|style| style.css.as_deref().map_or(0, str::len));
    let mut total = 0;
    for style in candidates {
        let size = style.css.as_deref().map_or(0, str::len);
        if total + size > INLINE_LIMIT {
            break;
        }
        let src = style.src.take().unwrap_or_default();
        style.after.insert(
            0,
            normalize_relative_css_links(style.css.as_deref().unwrap_or_default(), &src),
        );
        style.inlined_src = Some(src);
        total += size;
    }
}

/// `_wp_normalize_relative_css_links()`: relative `url()`s made relative
/// to the site root instead.
fn normalize_relative_css_links(css: &str, src: &str) -> String {
    let dir = std::str::from_utf8(crate::formatting::dirname(src.as_bytes())).unwrap_or_default();
    let bytes = css.as_bytes();
    let space = |b: &u8| b.is_ascii_whitespace() || *b == 0x0b;
    let skip = |at: usize| {
        at + bytes
            .get(at..)
            .unwrap_or_default()
            .iter()
            .take_while(|b| space(b))
            .count()
    };
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(found) = crate::formatting::find(bytes, at, b"url") {
        // `(url\s*\(\s*['"]?\s*)([^'"\)]+)`
        let open = skip(found + 3);
        if bytes.get(open) != Some(&b'(') {
            out.extend_from_slice(bytes.get(at..found + 3).unwrap_or_default());
            at = found + 3;
            continue;
        }
        // The spaces before and after an opening quote, and the last of them.
        let before = skip(open + 1);
        let quote = usize::from(matches!(bytes.get(before), Some(b'\'' | b'"')));
        let mut start = skip(before + quote);
        let last_space = if start > before + quote {
            Some(start - 1)
        } else {
            (before > open + 1).then(|| before - 1)
        };
        let mut len = bytes
            .get(start..)
            .unwrap_or_default()
            .iter()
            .take_while(|b| !matches!(b, b'\'' | b'"' | b')'))
            .count();
        // The capture takes one byte or more, so `\s*` gives back the last
        // space when nothing else follows.
        if len == 0
            && let Some(space) = last_space
        {
            start = space;
            len = 1;
        }
        out.extend_from_slice(bytes.get(at..start).unwrap_or_default());
        let url = bytes.get(start..start + len).unwrap_or_default();
        let keep = len == 0
            || [&b"http:"[..], b"https:", b"/", b"#", b"data:"]
                .iter()
                .any(|p| url.starts_with(p));
        if keep {
            out.extend_from_slice(url);
        } else {
            let absolute = format!("{dir}/{}", String::from_utf8_lossy(url)).replace("/./", "/");
            out.extend(make_link_relative(&absolute).into_bytes());
        }
        at = start + len;
    }
    out.extend_from_slice(bytes.get(at..).unwrap_or_default());
    String::from_utf8_lossy(&out).into_owned()
}

/// `wp_make_link_relative()`.
fn make_link_relative(link: &str) -> String {
    // `|^(https?:)?//[^/]+(/?.*)|i`
    let lower = link.to_ascii_lowercase();
    let scheme = ["https:", "http:"]
        .iter()
        .find(|p| lower.starts_with(*p))
        .map_or(0, |p| p.len());
    match link.get(scheme..).and_then(|rest| rest.strip_prefix("//")) {
        Some(rest) if !rest.is_empty() && !rest.starts_with('/') => {
            rest.find('/').map_or(String::new(), |at| {
                rest.get(at..).unwrap_or_default().to_owned()
            })
        }
        _ => link.to_owned(),
    }
}

/// `escape_javascript_script_contents()`: the `s` of each `<script` and
/// `</script` that a space, `/` or `>` ends written `\u0073`, so the text
/// never opens or closes a script.
fn script_text(js: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(js.len());
    let mut at = 0;
    while let Some(&b) = js.get(at) {
        if b != b'<' {
            // The text up to the next `<` goes out as it is.
            let rest = js.get(at..).unwrap_or_default();
            let run = rest.iter().position(|&c| c == b'<').unwrap_or(rest.len());
            out.extend_from_slice(rest.get(..run).unwrap_or_default());
            at += run;
            continue;
        }
        let name = at + 1 + usize::from(js.get(at + 1) == Some(&b'/'));
        let named = js
            .get(name..name + 6)
            .is_some_and(|w| w.eq_ignore_ascii_case(b"script"));
        let ended = js
            .get(name + 6)
            .is_some_and(|c| b" \t\x0c\r\n/>".contains(c));
        if named && ended {
            out.extend_from_slice(js.get(at..name).unwrap_or_default());
            let s = if js.get(name) == Some(&b's') {
                "\\u0073"
            } else {
                "\\u0053"
            };
            out.extend_from_slice(s.as_bytes());
            out.extend_from_slice(js.get(name + 1..name + 6).unwrap_or_default());
            at = name + 6;
        } else {
            out.push(b);
            at += 1;
        }
    }
    out
}

/// `set_modifiable_text()` on a `<style>`: `</style` escaped.
fn style_text(css: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(css.len());
    let mut at = 0;
    while let Some(&b) = css.get(at) {
        let closer = css
            .get(at..at + 7)
            .is_some_and(|w| w.eq_ignore_ascii_case(b"</style"));
        if closer {
            out.extend_from_slice(b"\\3c\\2f");
            out.extend_from_slice(css.get(at + 2..at + 7).unwrap_or_default());
            at += 7;
        } else {
            out.push(b);
            at += 1;
        }
    }
    out
}

/// A registered script module.
#[derive(Debug)]
struct Module {
    id: String,
    /// The source as registered, empty for none.
    src: String,
    /// A version string, `false` for the WordPress version, or `null`.
    version: Value,
    /// Each dependency's ID and import type, `static` or `dynamic`.
    dependencies: Vec<(String, String)>,
    in_footer: bool,
    fetchpriority: String,
}

/// The script modules `wp_default_script_modules()` registers, with
/// sources under the site URL.
fn registered_modules(siteurl: &str) -> Vec<Module> {
    static JSON: OnceLock<Value> = OnceLock::new();
    let json = JSON.get_or_init(|| json_decode(SCRIPT_MODULES).unwrap_or_default());
    let text = |v: Option<&Value>| {
        String::from_utf8_lossy(&v.map(Value::to_php_string).unwrap_or_default()).into_owned()
    };
    json.as_array()
        .unwrap_or_default()
        .iter()
        .map(|(id, module)| Module {
            id: String::from_utf8_lossy(&id.to_php_string()).into_owned(),
            src: format!("{siteurl}{}", text(module.get_str("src"))),
            version: module.get_str("version").cloned().unwrap_or_default(),
            dependencies: module
                .get_str("dependencies")
                .and_then(Value::as_array)
                .unwrap_or_default()
                .iter()
                .map(|(_, d)| (text(d.get_str("id")), text(d.get_str("import"))))
                .collect(),
            in_footer: module.get_str("in_footer") == Some(&Value::Bool(true)),
            fetchpriority: text(module.get_str("fetchpriority")),
        })
        .collect()
}

/// The modules a page registers and queues, with the registered modules its
/// classic scripts import: core's and the extensions' (a module registered
/// already keeps its first registration), the queue the blocks' first.
fn page_modules(
    site: &dyn Site,
    siteurl: &str,
    queued: &[String],
) -> (Vec<Module>, Vec<String>, Vec<String>) {
    let mut registry = registered_modules(siteurl);
    let extensions = site.extension_modules();
    for module in extensions.registered {
        if registry.iter().all(|known| known.id != module.id) {
            let src = if module.src.is_empty() {
                String::new()
            } else {
                format!("{siteurl}{}", module.src)
            };
            registry.push(Module {
                id: module.id,
                src,
                version: module.version,
                dependencies: module.dependencies,
                in_footer: module.in_footer,
                fetchpriority: module.fetchpriority,
            });
        }
    }
    let mut queue = queued.to_vec();
    for id in extensions.queue {
        if !queue.contains(&id) {
            queue.push(id);
        }
    }
    let mut imports: Vec<String> = Vec::new();
    for id in extensions.imports {
        if !imports.contains(&id) {
            imports.push(id);
        }
    }
    (registry, queue, imports)
}

/// `WP_Script_Modules` over a registry and its queue.
struct Modules<'a> {
    registry: &'a [Module],
    queue: &'a [String],
    /// The registered modules the page's classic scripts import
    /// (`module_dependencies`), which the import map holds too.
    imports: &'a [String],
}

/// `$priorities`, lowest first.
const PRIORITIES: [&str; 3] = ["low", "auto", "high"];

impl Modules<'_> {
    fn module(&self, id: &str) -> Option<&Module> {
        self.registry.iter().find(|m| m.id == id)
    }

    fn imports<'b>(
        &self,
        module: &'b Module,
        static_only: bool,
    ) -> impl Iterator<Item = &'b String> {
        module
            .dependencies
            .iter()
            .filter(move |(_, import)| import == "static" || (!static_only && import == "dynamic"))
            .map(|(id, _)| id)
    }

    /// `get_src()`.
    fn src(&self, id: &str) -> Vec<u8> {
        let Some(module) = self.module(id).filter(|m| !m.src.is_empty()) else {
            return Vec::new();
        };
        match &module.version {
            Value::Bool(false) => add_query_arg(
                &[(b"ver", Some(WP_VERSION.trim().as_bytes()))],
                module.src.as_bytes(),
            ),
            Value::Null => module.src.as_bytes().to_vec(),
            version => add_query_arg(
                &[(b"ver", Some(&version.to_php_string()))],
                module.src.as_bytes(),
            ),
        }
    }

    /// `get_dependencies()`: every module `ids` import, breadth first.
    fn dependencies(&self, ids: &[String], static_only: bool) -> Vec<String> {
        let mut found: Vec<String> = Vec::new();
        let mut queue: std::collections::VecDeque<String> = ids.iter().cloned().collect();
        while let Some(id) = queue.pop_front() {
            let Some(module) = self.module(&id) else {
                continue;
            };
            for dependency in self.imports(module, static_only) {
                if !found.contains(dependency) && self.module(dependency).is_some() {
                    found.push(dependency.clone());
                    queue.push_back(dependency.clone());
                }
            }
        }
        found
    }

    /// `get_sorted_dependencies()`: dependencies before their dependents,
    /// leaving out what has an unregistered dependency. PHP recurses
    /// forever on a cycle; here a cycle counts as unregistered.
    fn sorted(&self, ids: &[String], static_only: bool) -> Vec<String> {
        let mut sorted = Vec::new();
        for id in ids {
            self.visit(id, static_only, &mut sorted, &mut Vec::new());
        }
        sorted
    }

    fn visit(
        &self,
        id: &str,
        static_only: bool,
        sorted: &mut Vec<String>,
        path: &mut Vec<String>,
    ) -> bool {
        if sorted.iter().any(|s| s == id) {
            return true;
        }
        let Some(module) = self.module(id).filter(|_| !path.iter().any(|p| p == id)) else {
            return false;
        };
        let wanted: Vec<&String> = self.imports(module, static_only).collect();
        if wanted.iter().any(|d| self.module(d).is_none()) {
            return false;
        }
        path.push(id.to_owned());
        for dependency in wanted {
            if !self.visit(dependency, static_only, sorted, path) {
                return false;
            }
        }
        path.pop();
        sorted.push(id.to_owned());
        true
    }

    /// `get_highest_fetchpriority()`.
    fn highest(&self, ids: &[&String]) -> &'static str {
        let index = ids
            .iter()
            .filter_map(|id| self.module(id))
            .map(|m| {
                PRIORITIES
                    .iter()
                    .position(|p| *p == m.fetchpriority)
                    .unwrap_or(0)
            })
            .max()
            .unwrap_or(0);
        PRIORITIES.get(index).copied().unwrap_or("auto")
    }

    /// The queued modules that import `id`, directly or not.
    fn queued_dependents(&self, id: &str) -> Vec<&String> {
        self.queue
            .iter()
            .filter(|q| {
                self.dependencies(&[(*q).clone()], false)
                    .iter()
                    .any(|d| d == id)
            })
            .collect()
    }

    /// The modules the import map holds: those classic scripts import, then
    /// what they and the queue import.
    fn map_ids(&self) -> Vec<String> {
        let mut ids = self.imports.to_vec();
        let wanted = [self.queue, self.imports].concat();
        for id in self.dependencies(&wanted, false) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        ids
    }

    /// `print_import_map()` of `ids`.
    fn import_map(&self, ids: &[String]) -> Vec<u8> {
        let imports: Vec<(hyscribe_phpser::Key, Value)> = ids
            .iter()
            .map(|id| {
                (
                    hyscribe_phpser::Key::String(id.as_bytes().to_vec()),
                    Value::String(self.src(id)),
                )
            })
            .filter(|(_, src)| !src.is_empty())
            .collect();
        if imports.is_empty() {
            return Vec::new();
        }
        let map = Value::Array(vec![(
            hyscribe_phpser::Key::String(b"imports".to_vec()),
            Value::Array(imports),
        )]);
        tag(
            b"script",
            &[
                (b"type", Some(b"importmap")),
                (b"id", Some(b"wp-importmap")),
            ],
            Some(&[&b"\n"[..], &json_hex_tag(&map), b"\n"].concat()),
        )
    }

    /// `print_import_map()`, `print_head_enqueued_script_modules()` and
    /// `print_script_module_preloads()`.
    fn head(&self) -> Vec<u8> {
        let mut out = self.import_map(&self.map_ids());
        for id in self.sorted(self.queue, false) {
            if let Some(module) = self.module(&id).filter(|_| self.in_head(&id)) {
                out.extend(self.script(module));
            }
        }
        out.extend(self.preloads());
        out
    }

    /// `print_script_module_preloads()`: a link for each module the queued
    /// ones import statically and that is not queued itself.
    fn preloads(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for id in self.sorted(self.queue, true) {
            if self.queue.contains(&id) {
                continue;
            }
            let src = self.src(&id);
            if src.is_empty() {
                continue;
            }
            let highest = self.highest(&self.queued_dependents(&id));
            out.extend(
                format!(
                    "<link rel=\"modulepreload\" href=\"{}\" id=\"{}\"",
                    String::from_utf8_lossy(&esc_url(&src)),
                    esc_attr(format!("{id}-js-modulepreload").as_bytes())
                )
                .into_bytes(),
            );
            if highest != "auto" {
                out.extend(
                    format!(" fetchpriority=\"{}\"", esc_attr(highest.as_bytes())).into_bytes(),
                );
            }
            let own = self.module(&id).map_or("", |m| m.fetchpriority.as_str());
            if highest != own && own != "auto" {
                out.extend(
                    format!(" data-wp-fetchpriority=\"{}\"", esc_attr(own.as_bytes())).into_bytes(),
                );
            }
            out.extend_from_slice(b">\n");
        }
        out
    }

    /// Whether `print_head_enqueued_script_modules()` prints `id`: a
    /// queued module for the head with no queued footer dependency.
    fn in_head(&self, id: &String) -> bool {
        self.queue.contains(id)
            && self.module(id).is_some_and(|m| !m.in_footer)
            && !self
                .dependencies(std::slice::from_ref(id), false)
                .iter()
                .any(|d| self.queue.contains(d) && self.module(d).is_some_and(|m| m.in_footer))
    }

    /// `get_loadable_script_module_ids()`: the queue, then the import map's.
    fn loadable_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.queue.to_vec();
        for id in self.map_ids() {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        ids
    }

    /// `print_script_module_data()`: each loadable module's data, filtered
    /// by `script_module_data_{$id}` and printed when it is not empty. The
    /// Interactivity API's server state and configuration are the data of
    /// its module, for a page that loads it; namespaces with an empty state
    /// are left out. The router, which a query block with enhanced
    /// pagination loads on a client side navigation, brings its translated
    /// messages.
    fn data(
        &self,
        config: &[(Key, Value)],
        state: &[(Key, Value)],
        derived: &[(Key, Value)],
    ) -> Vec<u8> {
        let id = "@wordpress/interactivity";
        let loaded_ids = self.dependencies(self.queue, false);
        let loaded = self.queue.iter().any(|q| q == id) || loaded_ids.iter().any(|d| d == id);
        let kept = |entries: &[(Key, Value)]| -> Vec<(Key, Value)> {
            entries
                .iter()
                .filter(|(_, value)| !value.is_empty())
                .cloned()
                .collect()
        };
        let (config, state) = (kept(config), kept(state));
        let mut core: Vec<(&str, Value)> = Vec::new();
        if loaded && !(state.is_empty() && config.is_empty()) {
            let data = Value::Array(
                [
                    ("config", config),
                    ("state", state),
                    ("derivedStateClosures", derived.to_vec()),
                ]
                .into_iter()
                .filter(|(_, entries)| !entries.is_empty())
                .map(|(name, entries)| {
                    (Key::String(name.as_bytes().to_vec()), Value::Array(entries))
                })
                .collect(),
            );
            core.push((id, data));
            if loaded_ids.iter().any(|d| d == ROUTER_MODULE) {
                let messages = Value::Array(vec![
                    (
                        Key::String(b"loading".to_vec()),
                        Value::String(b"Loading page, please wait.".to_vec()),
                    ),
                    (
                        Key::String(b"loaded".to_vec()),
                        Value::String(b"Page Loaded.".to_vec()),
                    ),
                ]);
                let data = Value::Array(vec![(Key::String(b"i18n".to_vec()), messages)]);
                core.push((ROUTER_MODULE, data));
            }
        }
        let mut out = Vec::new();
        for id in self.loadable_ids() {
            let own = core.iter().find(|(known, _)| *known == id);
            let base = own.map_or_else(|| Value::Array(Vec::new()), |(_, data)| data.clone());
            let hook = format!("script_module_data_{id}");
            let data = hooks::apply_filters_taking_any(&hook, base, Vec::new);
            if matches!(&data, Value::Array(entries) if !entries.is_empty()) {
                out.extend(Self::data_tag(&id, &data));
            }
        }
        out
    }

    /// A module's data, as `print_script_module_data()` prints it.
    fn data_tag(id: &str, data: &Value) -> Vec<u8> {
        tag(
            b"script",
            &[
                (
                    b"id",
                    Some(format!("wp-script-module-data-{id}").as_bytes()),
                ),
                (b"type", Some(b"application/json")),
            ],
            Some(&inline_script(
                &hyscribe_phpser::json_encode_script_data(data).unwrap_or_default(),
            )),
        )
    }

    /// A classic theme's footer: the import map, every queued module and the
    /// preloads, as its `wp_footer` actions print them in this order.
    fn all(&self) -> Vec<u8> {
        let mut out = self.import_map(&self.map_ids());
        for id in self.sorted(self.queue, false) {
            if let Some(module) = self.module(&id).filter(|_| self.queue.contains(&id)) {
                out.extend(self.script(module));
            }
        }
        out.extend(self.preloads());
        out
    }

    /// `print_enqueued_script_modules()` in the footer: the queued modules
    /// the head left out.
    fn footer(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for id in self.sorted(self.queue, false) {
            if let Some(module) = self
                .module(&id)
                .filter(|_| self.queue.contains(&id) && !self.in_head(&id))
            {
                out.extend(self.script(module));
            }
        }
        out
    }

    /// `print_script_module()`, once per module. Core block modules support
    /// client-side navigation, which the Interactivity API marks.
    fn script(&self, module: &Module) -> Vec<u8> {
        let src = self.src(&module.id);
        if src.is_empty() {
            return Vec::new();
        }
        let id = format!("{}-js-module", module.id);
        let mut dependents = self.queued_dependents(&module.id);
        dependents.push(&module.id);
        let fetchpriority = self.highest(&dependents);
        let mut attributes: Vec<(&[u8], Option<&[u8]>)> = vec![
            (b"type", Some(b"module")),
            (b"src", Some(&src)),
            (b"id", Some(id.as_bytes())),
        ];
        if fetchpriority != "auto" {
            attributes.push((b"fetchpriority", Some(fetchpriority.as_bytes())));
        }
        if fetchpriority != module.fetchpriority {
            attributes.push((
                b"data-wp-fetchpriority",
                Some(module.fetchpriority.as_bytes()),
            ));
        }
        if module.id.starts_with("@wordpress/block-library") {
            attributes.push((
                b"data-wp-router-options",
                Some(br#"{"loadOnClientNavigation":true}"#),
            ));
        }
        tag(b"script", &attributes, None)
    }
}

/// A `wp-includes/js` script file as WordPress prints it inline: trimmed,
/// with its source URL.
fn script_source(siteurl: &str, name: &str, js: &str) -> Vec<u8> {
    let url = esc_url_raw(format!("{siteurl}/wp-includes/js/{name}.min.js").as_bytes());
    [js.trim().as_bytes(), b"\n//# sourceURL=", &url].concat()
}

/// The text `wp_get_inline_script_tag()` gives a script: between
/// newlines, after trimming newlines and spaces, which these scripts have
/// none of at their ends.
fn inline_script(data: &[u8]) -> Vec<u8> {
    [&b"\n"[..], data, b"\n"].concat()
}

/// A tag as `WP_HTML_Tag_Processor` builds it from `<name></name>`, with
/// `attributes` set (`None` for a boolean one) and, given, its text, a
/// script's escaped; and a newline after it.
pub fn tag(name: &[u8], attributes: &[(&[u8], Option<&[u8]>)], text: Option<&[u8]>) -> Vec<u8> {
    let text = text.map(|text| match name {
        b"script" => script_text(text),
        _ => text.to_vec(),
    });
    let markup = [
        &b"<"[..],
        name,
        b">",
        &text.unwrap_or_default(),
        b"</",
        name,
        b">",
    ]
    .concat();
    let mut tags = hyscribe_html::TagProcessor::new(&markup);
    tags.next_tag(None, None);
    for (attribute, value) in attributes {
        match value {
            Some(value) => tags.set_attribute(attribute, value),
            None => tags.set_boolean_attribute(attribute),
        };
    }
    [tags.get_updated_html(), b"\n"].concat()
}

/// The admin's `print_import_map()`: the registered modules classic scripts
/// import, those `queue` enqueues need, and what they import; then the
/// script modules of `queue`, as the admin's footer prints them; and
/// whether `@wordpress/a11y` is among the modules the page loads, which
/// decides whether `print_a11y_script_module_html()` prints its regions.
pub fn admin_script_modules(
    siteurl: &str,
    imports: &[String],
    queue: &[String],
    own: &[PageModule],
) -> (Vec<u8>, bool) {
    let mut registry = registered_modules(siteurl);
    registry.extend(own.iter().map(|module| {
        let src = Some(&module.src).filter(|src| !src.is_empty());
        Module {
            id: module.id.clone(),
            src: src.map_or(String::new(), |src| format!("{siteurl}{src}")),
            version: match &module.version {
                None => Value::Bool(false),
                Some(version) if version.is_empty() => Value::Null,
                Some(version) => Value::String(version.clone().into_bytes()),
            },
            dependencies: module.dependencies.clone(),
            in_footer: false,
            fetchpriority: module.fetchpriority.clone(),
        }
    }));
    let modules = Modules {
        registry: &registry,
        queue,
        imports: &[],
    };
    let mut ids: Vec<String> = Vec::new();
    for id in imports.iter().filter(|id| modules.module(id).is_some()) {
        if !ids.contains(id) {
            ids.push(id.clone());
        }
    }
    for id in modules.dependencies(&[queue, &ids].concat(), false) {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    let mut out = modules.import_map(&ids);
    let a11y = [queue, &ids]
        .iter()
        .any(|list| list.iter().any(|id| id == A11Y));
    // The admin prints every enqueued module in its footer.
    for id in modules.sorted(queue, false) {
        if let Some(module) = modules.module(&id).filter(|_| queue.contains(&id)) {
            out.extend(modules.script(module));
        }
    }
    out.extend(modules.preloads());
    for module in own.iter().filter(|module| queue.contains(&module.id)) {
        if let Some(data) = &module.data {
            out.extend(Modules::data_tag(&module.id, data));
        }
    }
    (out, a11y)
}

/// A script module a screen registers for itself with
/// `wp_register_script_module()`, as the screens of WordPress's boot package
/// do for each route.
#[derive(Clone)]
pub struct PageModule {
    /// The module's ID.
    pub id: String,
    /// Its source below the site URL, `/wp-includes/build/...`, empty for a
    /// module with no file.
    pub src: String,
    /// Its version, none for the WordPress version and empty for none.
    pub version: Option<String>,
    /// Its `fetchpriority`: `auto`, `low` or `high`.
    pub fetchpriority: String,
    /// Each dependency's ID and import type, `static` or `dynamic`.
    pub dependencies: Vec<(String, String)>,
    /// What `wp_script_module_data()` gives the module, printed with it.
    pub data: Option<Value>,
}

/// The module the screen reader regions belong to.
const A11Y: &str = "@wordpress/a11y";

/// `wp_json_encode( $value, JSON_HEX_TAG | JSON_UNESCAPED_SLASHES )`:
/// PHP's default encoding with slashes left alone and `<` and `>` as
/// escapes, which only strings hold.
pub fn json_hex_tag(value: &Value) -> Vec<u8> {
    let json = hyscribe_phpser::json_encode(value).unwrap_or_default();
    let mut out = Vec::with_capacity(json.len());
    let mut bytes = json.iter();
    while let Some(&b) = bytes.next() {
        match b {
            // An escape and the byte it escapes; `\/` loses its backslash.
            b'\\' => {
                let escaped = bytes.next().copied().unwrap_or_default();
                if escaped != b'/' {
                    out.push(b);
                }
                out.push(escaped);
            }
            b'<' => out.extend_from_slice(b"\\u003C"),
            b'>' => out.extend_from_slice(b"\\u003E"),
            b => out.push(b),
        }
    }
    out
}

#[cfg(test)]
mod tests;
