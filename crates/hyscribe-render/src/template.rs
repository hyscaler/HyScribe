// SPDX-License-Identifier: AGPL-3.0-or-later

//! Rendering a block template, as `get_the_block_template_html()` and
//! `do_blocks()` do: template parts and patterns are expanded, dynamic
//! blocks run their render callbacks, and the others render their saved
//! markup with their inner blocks put back in place.

use std::collections::HashMap;
use std::sync::Arc;

use hyscribe_html::{Attribute, TagProcessor};
use hyscribe_kses::{esc_html, esc_url};
use hyscribe_model::hooks::{self, CoreFilter, apply_filters_among_with};
use hyscribe_phpser::{Key, Value, is_empty_string, lookup, php_trim};
use hyscribe_theme_json::GlobalStyles;

use crate::bindings::{computed_attributes, replace_html};
use crate::block_hooks::{Callback, apply_block_hooks_to_content};
use crate::blocks::{Block, parse_blocks};
use crate::content_tags::filter_content_tags;
use crate::core_blocks::{self, Context, prepared};
use crate::elements::elements_class;
use crate::ext_blocks::parent_entry;
use crate::formatting::{CORE_SHORTCODE_TAGS, convert_smilies, wptexturize};
use crate::head::Assets;
use crate::interactivity::{Derived, Stores, process_directives_with};
use crate::layout::{LayoutBlock, render_layout, restore_group_inner_container};
use crate::media::{Filter, Loading};
use crate::registry::{BlockType, block_type};
use crate::shortcode::shortcode_unautop;
use crate::shortcodes::Tags;
use crate::site::{Request, Site};
use crate::site_templates::{plugin_part, template_part};
use crate::supports::get_block_wrapper_attributes;
use crate::template_types::named_areas;
use crate::theme::Theme;
use crate::variations::variation_class;

/// `convert_smilies()`, which does nothing unless the site's
/// `use_smilies` option is set.
pub(crate) fn site_smilies(site: &dyn Site, text: &[u8]) -> Vec<u8> {
    smilies(&|name| site.option(name), text)
}

/// `convert_smilies()` when the site has smilies on, over its options.
pub(crate) fn smilies(option: &dyn Fn(&str) -> Option<Vec<u8>>, text: &[u8]) -> Vec<u8> {
    if option("use_smilies").is_some_and(|v| !is_empty_string(&v)) {
        let siteurl = option("siteurl").unwrap_or_default();
        return convert_smilies(
            text,
            &esc_url(&[&siteurl[..], b"/wp-includes/images/smilies/"].concat()),
        );
    }
    text.to_vec()
}

/// `get_the_block_template_html()`: the template's blocks rendered, the
/// template filters run, inside `.wp-site-blocks`, with the skip link.
pub fn render_template(
    theme: &Theme,
    site: &dyn Site,
    request: &Request,
    template: &[u8],
) -> (Vec<u8>, Assets) {
    if is_empty_string(template) {
        let assets = Assets {
            no_template: true,
            ..Assets::default()
        };
        return (Vec::new(), assets);
    }
    let mut renderer = Renderer::new(theme, site, request);
    site.template_phase(true);
    // `get_the_block_template_html()` runs the embeds and the shortcodes
    // before `do_blocks()`.
    let embedded = renderer.embeds(template);
    let embedded = shortcode_unautop(&embedded, &Tags::now().all());
    let embedded = renderer.do_shortcode(&embedded);
    let rendered = renderer.render(&embedded);
    renderer.queue_rendered();
    site.template_phase(false);
    // `wp_enqueue_scripts` and `wp_footer` after the template rendered.
    renderer.assets.rules.extend(renderer.duotone.rules());
    renderer.assets.global_presets = renderer.duotone.global_styles();
    renderer.assets.footer = renderer.duotone.footer();
    let content = site_smilies(site, &wptexturize(&rendered, &CORE_SHORTCODE_TAGS));
    let content = crate::content_tags::template_tags(site, &renderer.context.loading, content);
    let html = [
        b"<div class=\"wp-site-blocks\">".as_slice(),
        &replace(&content, b"]]>", b"]]&gt;"),
        b"</div>",
    ]
    .concat();
    (add_skip_link(html), renderer.assets)
}

/// `block_core_paragraph_add_class()`: the first `<p>` gets the class
/// `wp-block-paragraph`.
fn paragraph_class(html: &[u8]) -> Vec<u8> {
    let mut tags = TagProcessor::new(html);
    if tags.next_tag(Some(b"p"), None) {
        tags.add_class(b"wp-block-paragraph");
    }
    tags.get_updated_html().to_vec()
}

/// `block_core_details_set_img_fetchpriority_low()`: a details block shown
/// closed loads its images with low priority.
fn details_images(html: &[u8], block: &Block) -> Vec<u8> {
    let open = block
        .attrs
        .as_deref()
        .and_then(|attrs| lookup(attrs, "showContent"))
        .is_some_and(|v| !v.is_empty());
    if open {
        return html.to_vec();
    }
    low_priority_images(html)
}

/// Every `img` with `fetchpriority="low"`.
pub(crate) fn low_priority_images(html: &[u8]) -> Vec<u8> {
    let mut tags = TagProcessor::new(html);
    while tags.next_tag(Some(b"img"), None) {
        tags.set_attribute(b"fetchpriority", b"low");
    }
    tags.get_updated_html().to_vec()
}

/// `_block_template_add_skip_link()`: the first `<main>` gets an id if it
/// has none, and a link to it goes before `.wp-site-blocks`.
fn add_skip_link(html: Vec<u8>) -> Vec<u8> {
    let mut tags = TagProcessor::new(&html);
    if !tags.next_tag(Some(b"main"), None) {
        return html;
    }
    let id = match tags.get_attribute(b"id") {
        Some(Attribute::Value(id)) if !id.is_empty() => id,
        _ => {
            tags.set_attribute(b"id", b"wp--skip-link--target");
            b"wp--skip-link--target".to_vec()
        }
    };
    [
        b"<a class=\"skip-link screen-reader-text\" id=\"wp-skip-link\" href=\"".as_slice(),
        &esc_url(&[b"#", &id[..]].concat()),
        b"\">Skip to content</a>",
        tags.get_updated_html(),
    ]
    .concat()
}

/// `str_replace( $search, $with, $subject )`.
pub fn replace(subject: &[u8], search: &[u8], with: &[u8]) -> Vec<u8> {
    if search.is_empty() {
        return subject.to_vec();
    }
    let mut out = Vec::with_capacity(subject.len());
    let mut rest = subject;
    for _ in 0..=subject.len() {
        match rest.windows(search.len()).position(|w| w == search) {
            Some(at) => {
                out.extend_from_slice(rest.get(..at).unwrap_or_default());
                out.extend_from_slice(with);
                rest = rest.get(at + search.len()..).unwrap_or_default();
            }
            None => break,
        }
    }
    out.extend_from_slice(rest);
    out
}

/// Renders post content: `do_blocks()` on `post_content`.
pub fn render_content(
    theme: &Theme,
    site: &dyn Site,
    request: &Request,
    content: &[u8],
) -> Vec<u8> {
    Renderer::new(theme, site, request).render(content)
}

/// Blocks rendered inside this many others render nothing. Each parse
/// counts its own nesting up to [`crate::blocks::MAX_BLOCK_DEPTH`], but
/// synced patterns, post content and template parts parse again, so
/// rendering counts across them: twice the parser's depth leaves room for a
/// template around the deepest content and still fits a 2 MiB worker stack.
pub(crate) const MAX_RENDER_DEPTH: usize = 2 * crate::blocks::MAX_BLOCK_DEPTH;

/// The most bytes of patterns the pattern blocks of one rendering insert:
/// patterns that hold each other twice grow without end.
pub const MOST_INSERTED: usize = 8 << 20;

pub(crate) struct Renderer<'a> {
    pub(crate) context: Context<'a>,
    /// The styles, block supports CSS and script modules rendering
    /// enqueued.
    pub(crate) assets: Assets,
    /// Template parts and patterns being rendered, so one that includes
    /// itself stops instead of recursing forever.
    pub(crate) open_parts: Vec<Vec<u8>>,
    pub(crate) open_patterns: Vec<Vec<u8>>,
    /// The bytes of patterns the pattern blocks may still insert.
    patterns_left: usize,
    /// Posts whose content is being rendered, as `$seen_ids` tracks them.
    pub(crate) open_posts: Vec<u64>,
    /// Posts the latest posts block is rendering in full, its own
    /// `$rendering_stack`.
    pub(crate) latest_posts_open: Vec<u64>,
    /// The categories blocks rendered, which number their dropdowns.
    pub(crate) categories_blocks: u64,
    /// `WP_Widget_Categories::widget()`'s `static $first_dropdown`, spent
    /// once a categories widget has printed its dropdown.
    pub(crate) categories_dropdown_used: bool,
    /// An archive's Text widget must not list the whole gallery.
    pub(crate) in_archive_text_widget: bool,
    /// `WP_Widget_Calendar::$instance`: whether a calendar widget has
    /// printed, after which none is `#calendar_wrap`.
    pub(crate) calendar_widget_shown: bool,
    /// `WP_Widget_Recent_Comments::widget()`'s `static $first_instance`,
    /// spent once a recent comments widget has printed `#recentcomments`.
    pub(crate) recent_comments_shown: bool,
    /// What `wp_nav_menu()` has printed in the request, which the Navigation
    /// Menu widgets and the theme's menus share.
    pub(crate) nav_printed: crate::navigation::Printed,
    /// `gallery_shortcode()`'s `static $instance`, counting its galleries.
    pub(crate) gallery_instances: u64,
    /// The `layout` attribute of the block being rendered, `parentLayout`
    /// to its inner blocks.
    pub(crate) parent_layout: Option<Value>,
    /// The last number `wp_unique_id()` gave out.
    pub(crate) unique_id: u64,
    /// What the duotone support collected.
    pub(crate) duotone: crate::duotone::Duotone,
    /// `wp_unique_prefixed_id( 'wp-elements-' )`'s counter.
    pub(crate) elements_id: u64,
    /// How often each navigation name has been seen, for unique labels.
    pub(crate) navigation_names: HashMap<Vec<u8>, u64>,
    /// The attributes of the navigation block being rendered, its inner
    /// blocks' context.
    pub(crate) navigation: Option<Value>,
    /// The `core/isInsideSubmenu` context: a navigation submenu is rendering
    /// its inner blocks and its `isParentSubmenu` is on.
    pub(crate) inside_submenu: bool,
    /// Whether a navigation block has had submenus; once set, it stays for
    /// the request, as PHP's static does.
    pub(crate) has_submenus: bool,
    /// An interactive block is rendering; its directives are processed
    /// when it ends, with every interactive block inside it.
    in_interactive: bool,
    /// `$comment_depth`, the depth being rendered.
    pub(crate) comment_depth: u64,
    /// The `comments/paginationArrow` context of comments pagination links.
    pub(crate) pagination_arrow: Option<Value>,
    /// The prepared attributes of the social links block being rendered.
    pub(crate) social_links: Option<Value>,
    /// The query pagination block's attributes, its links' context.
    pub(crate) query_pagination: Option<Value>,
    /// The tabs block's context for its tab list and panels.
    pub(crate) tabs: Option<crate::tabs::TabsContext>,
    /// The tab panels counted so far, by tabs ID.
    pub(crate) tab_counters: crate::tabs::TabCounters,
    /// The synced patterns being rendered, by `ref`.
    pub(crate) open_refs: Vec<i64>,
    /// The playlist's prepared attributes, its tracks' context.
    pub(crate) playlist: Option<Value>,
    /// The `pattern/overrides` context a synced pattern gives its blocks.
    pub(crate) pattern_overrides: Option<Value>,
    /// The blocks being rendered, up to [`MAX_RENDER_DEPTH`].
    depth: usize,
    /// The attachment that is the global post, whose content
    /// `prepend_attachment()` adds to.
    pub(crate) attachment: Option<hyscribe_model::Post>,
    /// `wp_audio_shortcode()`'s `static $instance`.
    pub(crate) audio_instances: std::cell::Cell<u64>,
    /// `wp_video_shortcode()`'s `static $instance`.
    pub(crate) video_instances: u64,
    /// `wp_playlist_shortcode()`'s `static $instance`.
    pub(crate) playlist_instances: u64,
    /// `wp_unique_prefixed_id()`'s counters, by prefix.
    pub(crate) prefixed_ids: HashMap<Vec<u8>, u64>,
    /// A dynamic block allowed in an excerpt must not generate another.
    pub(crate) making_excerpt: bool,
    /// The shortcodes being run inside one another.
    pub(crate) shortcode_depth: usize,
    /// What the shortcodes of an extension's `do_shortcode()` may still take.
    pub(crate) shortcode_bounds: Option<crate::shortcodes::ShortcodeBounds>,
    /// `_restore_wpautop_hook()` has added `wpautop()` back after content
    /// with blocks, last of its priority, after `prepend_attachment()`.
    pub(crate) autop_restored: bool,
    /// The theme has no `theme.json`: a classic theme without one.
    pub(crate) without_theme_json: bool,
    /// The classic theme's own global styles, which its layouts and block
    /// styles follow.
    pub(crate) classic_global: Option<&'a GlobalStyles>,
    /// The theme has a template for the attachment page, so the template
    /// loader took `prepend_attachment()` off `the_content`.
    pub(crate) attachment_template: bool,
    /// The image block's lightbox filter is added: the last image that
    /// rendered had the lightbox on.
    pub(crate) lightbox: bool,
    /// The gallery being rendered, its images' context.
    pub(crate) gallery: Option<crate::lightbox::GalleryContext>,
    /// The block types extensions registered, by name, found as blocks
    /// of them come.
    pub(crate) ext_types: HashMap<String, Option<std::rc::Rc<crate::ext_blocks::ExtType>>>,
    /// The context blocks of extensions provide to their inner blocks.
    pub(crate) provided: Vec<(String, Value)>,
    /// Where a post template's item starts in `provided`: the item's blocks
    /// get only the post, as `core/post-template` hands them.
    pub(crate) item_from: Option<usize>,
    /// Where the blocks `do_blocks()` is rendering start in `provided`: each
    /// is a root block, which has no context of the blocks around it.
    pub(crate) root_from: Option<usize>,
    /// Keys of the post's context a root block's `render_block_context`
    /// took out, which the blocks below it do not have.
    pub(crate) hidden: Vec<&'static str>,
    /// Whether an extension filters `render_block_context`, once asked.
    pub(crate) context_filter: Option<bool>,
    /// The names of the blocks being rendered, kept only while an
    /// extension filters `render_block_context`.
    pub(crate) block_parents: Vec<(String, Vec<(Key, Value)>)>,
    /// The same for `pre_render_block`, kept while an extension filters it.
    pub(crate) pre_parents: Vec<(String, Vec<(Key, Value)>)>,
    /// The context `render_block_context` answered for the block about to
    /// render.
    pub(crate) filtered: Option<Vec<(Key, Value)>>,
    /// What the extensions' blocks may still have rendered for them.
    pub(crate) composing: crate::compose::Composing,
}

/// A string attribute.
fn attr<'b>(block: &'b Block, name: &str) -> Option<&'b [u8]> {
    lookup(block.attrs.as_deref()?, name).and_then(Value::as_bytes)
}

impl<'a> Renderer<'a> {
    /// A renderer for one request, with the main query's post as context.
    pub(crate) fn new(theme: &'a Theme, site: &'a dyn Site, request: &'a Request) -> Renderer<'a> {
        Renderer {
            context: Context {
                theme,
                site,
                request,
                post_id: request.post,
                query: None,
                comment: None,
                comment_depth: 0,
                comment_held: false,
                terms: Default::default(),
                loading: Loading::in_the_loop(request.singular || request.feed),
                oembeds: Default::default(),
                alternation: Default::default(),
                passwords: Default::default(),
                cookie_checks: Default::default(),
            },
            assets: Assets::default(),
            open_parts: Vec::new(),
            open_patterns: Vec::new(),
            patterns_left: MOST_INSERTED,
            open_posts: Vec::new(),
            latest_posts_open: Vec::new(),
            categories_blocks: 0,
            categories_dropdown_used: false,
            in_archive_text_widget: false,
            calendar_widget_shown: false,
            recent_comments_shown: false,
            nav_printed: Default::default(),
            gallery_instances: 0,
            parent_layout: None,
            unique_id: 0,
            duotone: Default::default(),
            elements_id: 0,
            navigation_names: HashMap::new(),
            navigation: None,
            inside_submenu: false,
            has_submenus: false,
            in_interactive: false,
            comment_depth: 0,
            pagination_arrow: None,
            social_links: None,
            query_pagination: None,
            tabs: None,
            tab_counters: HashMap::new(),
            open_refs: Vec::new(),
            playlist: None,
            pattern_overrides: None,
            depth: 0,
            attachment: None,
            audio_instances: std::cell::Cell::new(0),
            video_instances: 0,
            playlist_instances: 0,
            prefixed_ids: HashMap::new(),
            making_excerpt: false,
            shortcode_depth: 0,
            shortcode_bounds: None,
            autop_restored: false,
            without_theme_json: theme.global.base_layout(),
            classic_global: None,
            attachment_template: false,
            lightbox: false,
            gallery: None,
            ext_types: HashMap::new(),
            provided: Vec::new(),
            item_from: None,
            root_from: None,
            hidden: Vec::new(),
            context_filter: None,
            block_parents: Vec::new(),
            pre_parents: Vec::new(),
            filtered: None,
            composing: crate::compose::Composing::default(),
        }
    }

    /// The global post and `in_the_loop()` where the renderer is.
    pub(crate) fn global(&self) -> crate::global::Global {
        crate::global::Global {
            post: self.context.post_id,
            in_the_loop: self.context.loading.in_the_loop,
            in_the_content: self.context.loading.in_the_content,
        }
    }

    /// `render_block_core_widget_group()` outside a classic sidebar, which a
    /// block theme has none of: the title, then the inner blocks alone.
    fn widget_group(&mut self, block: &Block) -> Vec<u8> {
        let parsed = block.attrs.as_deref().unwrap_or_default();
        let mut html = prepared("core/widget-group", parsed)
            .get_str("title")
            .filter(|title| !title.is_empty())
            .map(|title| {
                format!(
                    "<h2 class=\"widget-title\">{}</h2>",
                    esc_html(&title.to_php_string())
                )
                .into_bytes()
            })
            .unwrap_or_default();
        html.extend_from_slice(b"<div class=\"wp-widget-group__inner-blocks\">");
        for inner in &block.inner_blocks {
            html.extend(self.block(inner));
        }
        html.extend_from_slice(b"</div>");
        html
    }

    /// Renders under `global`, a classic theme's own global styles.
    pub(crate) fn style_as(&mut self, global: &'a GlobalStyles) {
        self.without_theme_json = global.base_layout();
        self.classic_global = Some(global);
    }

    /// The global styles of the active theme: a classic one's own, else the
    /// block theme's.
    pub(crate) fn own_styles(&self) -> &GlobalStyles {
        self.classic_global.unwrap_or(&self.context.theme.global)
    }

    /// `wp_unique_id( $prefix )`.
    pub(crate) fn unique_id(&mut self, prefix: &str) -> Vec<u8> {
        self.unique_id += 1;
        format!("{prefix}{}", self.unique_id).into_bytes()
    }
}

/// Whether a core block uses the query around it.
fn reads_query(name: &str) -> bool {
    block_type(name).is_some_and(|ty| ty.uses_context.iter().any(|name| name == "query"))
}

/// The stores of the site's extensions.
struct Seeded<'a>(&'a dyn Site);

impl Stores for Seeded<'_> {
    fn state(&self) -> Arc<Vec<(Key, Value)>> {
        self.0.extension_interactivity().state
    }

    fn derived(&self, asked: &Derived<'_>) -> Option<Value> {
        self.0.extension_derived(asked)
    }
}

impl Renderer<'_> {
    /// `do_blocks()`.
    pub(crate) fn render(&mut self, markup: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let parents = std::mem::take(&mut self.block_parents);
        let pre = std::mem::take(&mut self.pre_parents);
        let root = self.root_from.replace(self.provided.len());
        for block in parse_blocks(markup) {
            out.extend(self.block(&block));
        }
        self.root_from = root;
        self.block_parents = parents;
        self.pre_parents = pre;
        out
    }

    /// `render_block()` for one block.
    pub(crate) fn block(&mut self, block: &Block) -> Vec<u8> {
        let over = self.depth == MAX_RENDER_DEPTH || self.context.site.out_of_time();
        if over || !self.may_expand() || !self.composing.block() {
            return Vec::new();
        }
        let data_filtered = hooks::has_filter("render_block_data");
        let watched = data_filtered || hooks::has_filter("pre_render_block");
        if watched && let Some(html) = self.pre_rendered(block) {
            return html;
        }
        self.depth += 1;
        // The global post and loop an extension's callbacks read as the block
        // renders: those of the item of a query loop its inner blocks are in.
        let html = crate::global::publishing(self.global(), || {
            let changed = if data_filtered {
                self.filter_data(block)
            } else {
                self.core_data(block)
            };
            let block = changed.as_ref().unwrap_or(block);
            if watched {
                self.pre_parents.push(parent_entry(block));
            }
            let html = self.dequeuing(|r| {
                if r.context_filtered() {
                    r.render_filtered(block)
                } else {
                    r.render_block(block)
                }
            });
            if watched {
                self.pre_parents.pop();
            }
            html
        });
        self.depth -= 1;
        html
    }

    /// Queues the styles the extensions enqueued since the last call.
    fn queue_rendered(&mut self) {
        for handle in self.context.site.rendered_styles() {
            self.assets.enqueue_style(&handle);
        }
    }

    /// `wp_enqueue_style( $handle )`, after what the extensions enqueued.
    pub(crate) fn enqueue_style(&mut self, handle: &str) {
        self.queue_rendered();
        self.assets.enqueue_style(handle);
    }

    /// Runs `render`: a block that renders nothing dequeues what it and its
    /// inner blocks enqueued.
    pub(crate) fn dequeuing(&mut self, render: impl FnOnce(&mut Self) -> Vec<u8>) -> Vec<u8> {
        self.queue_rendered();
        let styles = self.assets.styles.len();
        let scripts = self.assets.scripts.len();
        let ext_scripts = self.assets.ext_scripts.len();
        let modules = self.assets.modules.len();
        let html = render(self);
        self.queue_rendered();
        if php_trim(&html).is_empty() {
            let gone = self.assets.styles.split_off(styles);
            self.context.site.dequeue_rendered(&gone);
            self.assets.scripts.truncate(scripts);
            self.assets.ext_scripts.truncate(ext_scripts);
            self.assets.modules.truncate(modules);
        }
        html
    }

    /// Core's `render_block_data` callbacks, all of priority 10: the block
    /// they changed, none for one they left.
    pub(crate) fn core_data(&mut self, block: &Block) -> Option<Block> {
        let styled = self.elements(block);
        let varied = self.style_variation(styled.as_ref().unwrap_or(block));
        let changed = varied.or(styled);
        let custom = self.custom_css(changed.as_ref().unwrap_or(block));
        custom.or(changed)
    }

    /// Whether the block's type supports the Interactivity API, as a core
    /// block's or an extension's does: `supports.interactivity` true, or its
    /// `interactive` set.
    fn interactive(&mut self, block: &Block) -> bool {
        self.type_of(block).is_some_and(|ty| {
            ty.supports.get_str("interactivity") == Some(&Value::Bool(true))
                || ty
                    .supports
                    .get_path(&["interactivity", "interactive"])
                    .is_some_and(|set| !set.is_empty())
        })
    }

    pub(crate) fn render_block(&mut self, block: &Block) -> Vec<u8> {
        let root_interactive = !self.in_interactive && self.interactive(block);
        self.in_interactive |= root_interactive;
        // Inner blocks get this block's layout as `parentLayout`.
        let own = block
            .attrs
            .as_deref()
            .and_then(|attrs| lookup(attrs, "layout"))
            .cloned();
        let parent = std::mem::replace(&mut self.parent_layout, own);
        let core = block.name.as_deref().and_then(block_type);
        let extension = block.name.as_deref().filter(|_| core.is_none());
        let mut ext = extension.and_then(|name| self.extension_block(block, name));
        let before = self.provided.len();
        if let Some(ty) = core.filter(|ty| !ty.provides_context.is_empty()) {
            let attributes = ty.prepare(block.attrs.as_deref().unwrap_or_default());
            self.provide(ty, &Value::Array(attributes));
        }
        let html = match block.name.as_deref() {
            Some(_) if ext.is_some() => ext.take().unwrap_or_default(),
            Some("core/template-part") => self.template_part(block),
            Some("core/pattern") => self.pattern(block),
            Some("core/block") => self.synced_pattern(block),
            Some("core/query") => self.query(block),
            // These give their inner blocks no context but their own.
            Some("core/post-template") => self.without_overrides(|r| r.post_template(block)),
            Some("core/tabs") => self.tabs(block),
            Some("core/playlist") => self.playlist(block),
            Some("core/playlist-track") => self.playlist_track(block),
            Some("core/tab-list") => self.tab_list(block),
            Some("core/tab-panel") => self.tab_panel(block),
            Some("core/terms-query") => self.terms_query(block),
            Some("core/term-template") => self.without_overrides(|r| r.term_template(block)),
            Some("core/post-content") => self.post_content(block),
            Some("core/navigation") => self.navigation(block),
            Some("core/search") => self.search(block),
            Some("core/archives") => self.archives(block),
            Some("core/latest-posts") => self.latest_posts(block),
            Some("core/rss") => self.rss(block),
            Some("core/categories") => self.categories(block),
            Some("core/navigation-link") => self.navigation_link(block),
            Some("core/navigation-submenu") => self.navigation_submenu(block),
            Some("core/accordion") => self.accordion(block),
            Some("core/widget-group") => self.widget_group(block),
            Some("core/legacy-widget") => self.legacy_widget(block),
            Some("core/accordion-item") => self.accordion_item(block),
            Some("core/gallery") => self.gallery(block),
            Some("core/file") => self.file(block),
            Some("core/media-text") => self.media_text(block),
            Some("core/home-link") => self.home_link(block),
            Some("core/page-list") => self.page_list(block),
            Some("core/comment-template") => self.without_overrides(|r| r.comment_template(block)),
            Some("core/comments-pagination") => self.comments_pagination(block),
            Some("core/comments-pagination-previous") => self.comments_pagination_previous(block),
            Some("core/comments-pagination-numbers") => self.comments_pagination_numbers(block),
            Some("core/comments-pagination-next") => self.comments_pagination_next(block),
            Some("core/post-excerpt") => self.post_excerpt(block),
            Some("core/post-time-to-read") => self.post_time_to_read(block),
            Some("core/social-links") => self.social_links(block),
            Some("core/social-link") => self.social_link(block),
            Some("core/query-pagination") => self.query_pagination(block),
            Some("core/query-pagination-previous") => self.query_pagination_previous(block),
            Some("core/query-pagination-next") => self.query_pagination_next(block),
            Some("core/query-pagination-numbers") => self.query_pagination_numbers(block),
            Some(name) => {
                let parsed = block.attrs.as_deref().unwrap_or_default();
                let overrides = self.pattern_overrides.as_ref();
                let computed = computed_attributes(&self.context, block, overrides);
                let (mut content, mut inner_blocks) =
                    if core_blocks::comments_skip_inner_blocks(&self.context, name, parsed) {
                        (Vec::new(), Vec::new())
                    } else {
                        self.saved_markup_at(block)
                    };
                if !content.is_empty() {
                    for (attribute, value) in &computed {
                        let replaced = replace_html(
                            &self.context,
                            name,
                            &content,
                            attribute,
                            value,
                            &inner_blocks,
                        );
                        // Inner blocks' offsets hold only while the markup is unchanged.
                        if replaced != content {
                            inner_blocks.clear();
                        }
                        content = replaced;
                    }
                }
                // The form's reply links move it with comment-reply.js.
                if name == "core/post-comments-form" {
                    self.assets.enqueue_script("comment-reply");
                }
                // The legacy template too, and it sets the `cpage` that
                // `wp_head()` reads.
                if let Some(post) = core_blocks::legacy_comments_ran(&self.context, name, parsed) {
                    self.assets.enqueue_script("comment-reply");
                    let cpage = core_blocks::legacy_cpage(&self.context, &post);
                    self.assets.cpage = self.assets.cpage.or(cpage);
                }
                if let Some(module) = core_blocks::view_module(name, parsed, &computed, &content) {
                    self.assets.enqueue_module(module);
                }
                if reads_query(name) {
                    self.read_query(block);
                }
                let rendered =
                    core_blocks::render_bound(&self.context, name, parsed, &computed, &content)
                        .unwrap_or(content);
                if name == "core/image" {
                    self.image_rendered(parsed, &computed, &rendered);
                }
                rendered
            }
            None => self.saved_markup(block),
        };
        self.provided.truncate(before);
        self.parent_layout = parent;
        let theme = self.context.theme;
        for handle in block
            .name
            .as_deref()
            .and_then(|name| theme.style_handles.get(name))
            .into_iter()
            .flatten()
        {
            self.enqueue_style(handle);
        }
        // `enqueue_legacy_post_comments_block_styles()`, which the legacy
        // comments block calls once its own styles are in.
        if let Some(name) = block.name.as_deref() {
            let parsed = block.attrs.as_deref().unwrap_or_default();
            if core_blocks::legacy_comments_ran(&self.context, name, parsed).is_some() {
                self.enqueue_style("wp-block-buttons");
                self.enqueue_style("wp-block-button");
            }
        }
        if let Some(name) = extension {
            self.enqueue_ext_assets(name);
        }
        for id in core.map_or(&[][..], |t| &t.view_script_modules) {
            self.assets.enqueue_module(id);
        }
        let html = self.output_filtered(block, html);
        if root_interactive {
            self.in_interactive = false;
            let directed = process_directives_with(&html, &Seeded(self.context.site));
            for closure in directed.derived {
                self.assets.derived_state(closure);
            }
            if directed.router_region {
                self.add_router();
            }
            return directed.html;
        }
        html
    }

    /// The `render_block` and `render_block_{$name}` filters of `html`.
    pub(crate) fn output_filtered(&mut self, block: &Block, html: Vec<u8>) -> Vec<u8> {
        // The parsed block the filters are handed, with `parentLayout` as
        // `wp_add_parent_layout_to_parsed_block()` adds it.
        let parent_layout = self.parent_layout.clone();
        let parsed = || {
            let mut parsed = block.to_php();
            if let (Value::Array(fields), Some(layout)) = (&mut parsed, &parent_layout) {
                fields.push((Key::String(b"parentLayout".to_vec()), layout.clone()));
            }
            vec![parsed]
        };
        let supports = |html: Value| Value::String(self.supports(block, html.to_php_string()));
        let core: Vec<CoreFilter<'_>> = vec![(10, Box::new(supports))];
        let html = apply_filters_among_with("render_block", Value::String(html), parsed, core);
        let named = format!("render_block_{}", block.name.as_deref().unwrap_or_default());
        let this = std::cell::RefCell::new(&mut *self);
        let own =
            |html: Value| Value::String(this.borrow().own_filters(block, html.to_php_string()));
        let lightbox =
            |html: Value| Value::String(this.borrow_mut().lightbox(block, html.to_php_string()));
        let mut core: Vec<CoreFilter<'_>> = vec![(10, Box::new(own))];
        // `add_filter( 'render_block_core/image', 'block_core_image_render_lightbox', 15, 3 )`,
        // which an image with the lightbox on leaves added for the next, and
        // an extension may take off.
        let removed = || {
            hooks::core_removed(
                "render_block_core/image",
                "block_core_image_render_lightbox",
                15,
            )
        };
        if block.name.as_deref() == Some("core/image") && this.borrow().lightbox && !removed() {
            core.push((15, Box::new(lightbox)));
        }
        apply_filters_among_with(&named, html, parsed, core).to_php_string()
    }

    /// What the first `data-wp-router-region` of a request adds: the
    /// router's `state.url`, its loading bar's styles and, in the footer,
    /// its markup.
    fn add_router(&mut self) {
        if std::mem::replace(&mut self.assets.router_region, true) {
            return;
        }
        let url = crate::feed::self_link(self.context.site, self.context.request);
        let url = vec![(Key::String(b"url".to_vec()), Value::String(url))];
        self.assets.interactivity_state("core/router", url);
        self.enqueue_style(crate::head::ROUTER_STYLE);
    }

    /// Core's `render_block` callbacks: the block supports'.
    fn supports(&mut self, block: &Block, html: Vec<u8>) -> Vec<u8> {
        let html = elements_class(html, block);
        let Some(block_type) = self.type_of(block) else {
            let html = self.fit_text(block, html);
            let html = variation_class(html, block);
            return self.custom_css_class(block, html);
        };
        let html = self.layout(block, &block_type, html);
        let html = self.position(block, &block_type, html);
        let html = crate::dimensions::dimensions(html, block, &block_type);
        let html = self.duotone(block, &block_type, html);
        let html = crate::background::render(html, block, &block_type);
        let html = self.fit_text(block, html);
        let html = variation_class(html, block);
        let html = self.visibility(block, &block_type, html);
        let html = self.custom_css_class(block, html);
        let html = self.states(block, &block_type, html);
        self.navigation_containers(block, html)
    }

    /// `wp_render_typography_support()`: a block with fit text gets the
    /// class and the directives that size its text on its first tag, the
    /// script module that does it is enqueued, and its static font size
    /// stays, as fit text supersedes the other typography features; any
    /// other block's custom font size becomes the fluid one.
    fn fit_text(&mut self, block: &Block, html: Vec<u8>) -> Vec<u8> {
        let fits = block
            .attrs
            .as_deref()
            .and_then(|attrs| lookup(attrs, "fitText"))
            .is_some_and(|fit| !fit.is_empty());
        if !fits {
            let global = &self.context.theme.global;
            return crate::fluid_font::fluid_font_size(html, block, global);
        }
        self.assets
            .enqueue_module("@wordpress/block-editor/utils/fit-text-frontend");
        if is_empty_string(&html) {
            return html;
        }
        let mut tags = TagProcessor::new(&html);
        if !tags.next_tag(None, None) {
            return html;
        }
        tags.add_class(b"has-fit-text");
        let interactive = match tags.get_attribute(b"data-wp-interactive") {
            None => false,
            Some(Attribute::True) => true,
            Some(Attribute::Value(value)) => !is_empty_string(&value),
        };
        if !interactive {
            tags.set_boolean_attribute(b"data-wp-interactive");
        }
        tags.set_attribute(
            b"data-wp-context---core-fit-text",
            br#"core/fit-text::{"fontSize":""}"#,
        );
        tags.set_attribute(
            b"data-wp-init---core-fit-text",
            b"core/fit-text::callbacks.init",
        );
        tags.set_attribute(
            b"data-wp-style--font-size",
            b"core/fit-text::context.fontSize",
        );
        tags.get_updated_html().to_vec()
    }

    /// Core's `render_block_{$name}` callbacks.
    fn own_filters(&self, block: &Block, html: Vec<u8>) -> Vec<u8> {
        match block.name.as_deref() {
            Some("core/paragraph") => paragraph_class(&html),
            Some("core/group") if self.without_theme_json => {
                let attributes = Value::Array(block.attrs.clone().unwrap_or_default());
                restore_group_inner_container(html, &attributes)
            }
            Some("core/details") => details_images(&html, block),
            _ => html,
        }
    }

    /// Renders without a synced pattern's overrides in context.
    fn without_overrides(&mut self, render: impl FnOnce(&mut Self) -> Vec<u8>) -> Vec<u8> {
        let overrides = self.pattern_overrides.take();
        let html = render(self);
        self.pattern_overrides = overrides;
        html
    }

    /// `do_blocks()` on content of its own, whose blocks have no parent.
    pub(crate) fn render_top_level(&mut self, markup: &[u8]) -> Vec<u8> {
        let outer = self.parent_layout.take();
        let overrides = self.pattern_overrides.take();
        let html = self.render(markup);
        self.parent_layout = outer;
        self.pattern_overrides = overrides;
        html
    }

    /// The layout support's `render_block` filter, whose rules go to the
    /// block supports store.
    fn layout(&mut self, block: &Block, block_type: &BlockType, html: Vec<u8>) -> Vec<u8> {
        let name = block.name.as_deref().unwrap_or_default();
        let attributes = Value::Array(block.attrs.clone().unwrap_or_default());
        let first_chunk = match block.inner_content.as_slice() {
            [Some(first), _, ..] => Some(first.as_slice()),
            _ => None,
        };
        let layout_block = LayoutBlock {
            name,
            block_type,
            attributes: &attributes,
            parent_layout: self.parent_layout.as_ref(),
            first_chunk,
            disable_styles: self.context.site.theme_supports("disable-layout-styles"),
        };
        let (html, rules) = render_layout(&layout_block, self.own_styles(), html);
        self.assets.rules.extend(rules);
        html
    }

    /// The block states support's `render_block` filter.
    fn states(&mut self, block: &Block, block_type: &BlockType, html: Vec<u8>) -> Vec<u8> {
        let name = block.name.as_deref().unwrap_or_default();
        let attributes = Value::Array(block.attrs.clone().unwrap_or_default());
        let (html, rules) =
            crate::states::render(html, &attributes, name, block_type, self.own_styles());
        self.assets.rules.extend(rules);
        html
    }

    /// The block visibility support's `render_block` filter.
    fn visibility(&mut self, block: &Block, block_type: &BlockType, html: Vec<u8>) -> Vec<u8> {
        let global = &self.context.theme.global;
        let (html, rules) = crate::visibility::render(html, block, block_type, global);
        self.assets.rules.extend(rules);
        html
    }

    /// The position support's `render_block` filter.
    fn position(&mut self, block: &Block, block_type: &BlockType, html: Vec<u8>) -> Vec<u8> {
        let attributes = Value::Array(block.attrs.clone().unwrap_or_default());
        let global = self.own_styles();
        let mut counter = self.unique_id;
        let (html, rules) =
            crate::position::render(html, &attributes, block_type, global, &mut || {
                counter += 1;
                format!("wp-container-{counter}")
            });
        self.unique_id = counter;
        self.assets.rules.extend(rules);
        html
    }

    /// The block's own markup with its inner blocks rendered in place.
    pub(crate) fn saved_markup(&mut self, block: &Block) -> Vec<u8> {
        self.saved_markup_at(block).0
    }

    /// The saved markup, with where each inner block's output starts.
    fn saved_markup_at(&mut self, block: &Block) -> (Vec<u8>, Vec<usize>) {
        let mut out = Vec::new();
        let mut starts = Vec::new();
        let mut inner = block.inner_blocks.iter();
        for chunk in &block.inner_content {
            match chunk {
                Some(html) => out.extend_from_slice(html),
                None => {
                    starts.push(out.len());
                    if let Some(child) = inner.next() {
                        out.extend(self.block(child));
                    }
                }
            }
        }
        (out, starts)
    }

    /// `render_block_core_template_part()`.
    fn template_part(&mut self, block: &Block) -> Vec<u8> {
        let theme = self.context.theme;
        let other_theme = attr(block, "theme").is_some_and(|t| t != theme.slug().as_bytes());
        let site = self.context.site;
        if other_theme {
            return self.plugin_template_part(block);
        }
        let found =
            attr(block, "slug").and_then(|slug| Some((slug, template_part(theme, site, slug)?)));
        let Some((slug, (content, area))) = found else {
            return Vec::new();
        };
        if self.open_parts.iter().any(|open| open == slug) {
            return Vec::new();
        }
        self.open_parts.push(slug.to_vec());
        let html = self.render_top_level(&content);
        self.open_parts.pop();
        // `_wp_apply_block_content_filters()` after `do_blocks()`.
        let html = site_smilies(site, &wptexturize(&html, &CORE_SHORTCODE_TAGS));
        // The context `template_part_<area>`.
        let loading = self.context.loading.in_area(&area);
        let html = filter_content_tags(site, &loading, &html, Filter::Part(&area));
        let html = replace(&self.autoembed(&html), b"]]>", b"]]&gt;");
        // Core renders the active theme's part with the area's tag by default.
        // WooCommerce's callback below uses div even for a saved override.
        let tag = match attr(block, "tagName").filter(|t| is_tag_name(t)) {
            Some(tag) => tag.to_vec(),
            None => area_tag(&area),
        };
        let wrapper = get_block_wrapper_attributes(
            "core/template-part",
            block.attrs.as_deref().unwrap_or_default(),
            &[],
            &theme.global,
        );
        [
            b"<",
            &tag[..],
            b" ",
            wrapper.as_bytes(),
            b">",
            &html,
            b"</",
            &tag,
            b">",
        ]
        .concat()
    }

    /// A `core/template-part` block of another theme, which core renders as
    /// nothing, unless it names a plugin's own theme, `namespace/namespace`,
    /// and a part of it: the site's saved part or an extension's, in the
    /// element of its `tagName` (a `div` when none or not a tag) around
    /// its blocks, as a store plugin's callback for the block renders them.
    /// A part within itself is left out.
    fn plugin_template_part(&mut self, block: &Block) -> Vec<u8> {
        let theme = self.context.theme;
        let (Some(theme_name), Some(slug)) = (attr(block, "theme"), attr(block, "slug")) else {
            return Vec::new();
        };
        let id = [theme_name, b"//", slug].concat();
        let found = plugin_part(theme, self.context.site, theme_name, slug);
        let Some(content) = found.filter(|content| !is_empty_string(content)) else {
            return Vec::new();
        };
        if self.open_parts.contains(&id) {
            return Vec::new();
        }
        self.open_parts.push(id);
        let html = self.render_top_level(&content);
        self.open_parts.pop();
        let tag = attr(block, "tagName")
            .filter(|tag| is_tag_name(tag))
            .unwrap_or(&b"div"[..]);
        let wrapper = get_block_wrapper_attributes(
            "core/template-part",
            block.attrs.as_deref().unwrap_or_default(),
            &[],
            &theme.global,
        );
        [
            b"<",
            tag,
            b" ",
            wrapper.as_bytes(),
            b">",
            &replace(&html, b"]]>", b"]]&gt;"),
            b"</",
            tag,
            b">",
        ]
        .concat()
    }

    /// `render_block_core_pattern()`, nothing once the patterns inserted
    /// pass [`MOST_INSERTED`].
    fn pattern(&mut self, block: &Block) -> Vec<u8> {
        let theme = self.context.theme;
        let Some(slug) = attr(block, "slug") else {
            return Vec::new();
        };
        let plugins = self.context.site.plugin_patterns();
        let entry = theme.pattern_entry(slug).or_else(|| plugins.pattern(slug));
        let content = entry.and_then(|entry| entry.get_str("content"));
        let Some(content) = theme.pattern(slug).or(content.and_then(Value::as_bytes)) else {
            return Vec::new();
        };
        let siteurl = self.context.site.option("siteurl").unwrap_or_default();
        let content = &crate::theme::under_site(content, &siteurl);
        if self.open_patterns.iter().any(|open| open == slug) {
            return Vec::new();
        }
        let Some(left) = self.patterns_left.checked_sub(content.len()) else {
            return Vec::new();
        };
        self.patterns_left = left;
        self.open_patterns.push(slug.to_vec());
        let registered = registered_pattern(entry, slug, content);
        let content = &apply_block_hooks_to_content(
            content,
            &registered,
            Callback::InsertAndSet,
            theme.slug().as_bytes(),
        );
        let embedded = self.autoembed(content);
        let html = self.render_top_level(&embedded);
        self.open_patterns.pop();
        html
    }

    /// `apply_block_hooks_to_content_from_post_object()` of a post's content:
    /// its blocks with those extensions hooked in, as `the_content` and the
    /// navigation and synced pattern blocks run it.
    pub(crate) fn hooked_post_content(&self, post: &hyscribe_model::Post) -> Vec<u8> {
        if !crate::block_hooks::active() {
            return post.content.clone();
        }
        let ignored = self
            .context
            .site
            .post_meta(post.id, "_wp_ignored_hooked_blocks");
        crate::block_hooks::from_post_object(
            &post.content,
            (&post.post_type, ignored.as_deref()),
            &crate::post::wp_post(post),
            Callback::Insert,
            self.context.theme.slug().as_bytes(),
        )
        .content
    }

    /// `render_block_core_block()`: a published synced pattern's blocks,
    /// once in a chain of patterns.
    fn synced_pattern(&mut self, block: &Block) -> Vec<u8> {
        let parsed = block.attrs.as_deref().unwrap_or_default();
        let id = prepared("core/block", parsed)
            .get_str("ref")
            .map_or(0, Value::to_int);
        let pattern = u64::try_from(id)
            .ok()
            .and_then(|id| self.context.site.post(id))
            .filter(|post| post.post_type == "wp_block");
        let Some(pattern) = pattern else {
            return Vec::new();
        };
        if self.open_refs.contains(&id)
            || pattern.status != "publish"
            || !is_empty_string(&pattern.password)
        {
            return Vec::new();
        }
        self.open_refs.push(id);
        // Its blocks get its own `content`, empty by default, which its
        // normalizing of older formats never reaches.
        let content = prepared("core/block", parsed).get_str("content").cloned();
        let outer = std::mem::replace(&mut self.pattern_overrides, content);
        let hooked = self.hooked_post_content(&pattern);
        let embedded = self.embeds(&hooked);
        let html = self.render(&embedded);
        self.pattern_overrides = outer;
        self.open_refs.pop();
        html
    }
}

/// The tag `get_allowed_block_template_part_areas()` gives an area; a `div`
/// for one that is no element's name, which PHP would print as it is.
fn area_tag(area: &[u8]) -> Vec<u8> {
    let known = named_areas().into_iter().find(|known| known.area == area);
    let tag = known.map(|known| known.text("area_tag"));
    tag.filter(|tag| is_tag_name(tag))
        .unwrap_or_else(|| b"div".to_vec())
}

/// What survives `tag_escape()` unchanged: lower case letters, digits,
/// `_`, `:` and `-`.
fn is_tag_name(tag: &[u8]) -> bool {
    !tag.is_empty()
        && tag.iter().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b':' | b'-')
        })
}

/// A registered pattern as `WP_Block_Patterns_Registry::get_registered()`
/// hands it to the hooks: its name, then each property the theme's file
/// gave it, with the `content` the algorithm starts from.
fn registered_pattern(entry: Option<&Value>, slug: &[u8], content: &[u8]) -> Value {
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let mut fields = vec![(key("name"), Value::String(slug.to_vec()))];
    let own = entry.and_then(Value::as_array).unwrap_or_default();
    fields.extend(
        own.iter()
            .filter(|(name, _)| *name != key("name") && *name != key("content"))
            .cloned(),
    );
    fields.push((key("content"), Value::String(content.to_vec())));
    Value::Array(fields)
}

#[cfg(test)]
mod tests;
