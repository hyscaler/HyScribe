// SPDX-License-Identifier: AGPL-3.0-or-later

//! Posts' content and excerpts as the REST API renders them: outside the
//! loop and the main query, each post the global one in turn, with the
//! unique IDs and lazy loading counted on from post to post as PHP's
//! globals count them through a request.

use hyscribe_model::Post;
use hyscribe_phpser::{Key, Value};

use crate::blocks::Block;
use crate::classic::Sidebar;
use crate::content::THE_CONTENT_PRIORITIES;
pub use crate::core_blocks::Passwords;
use crate::global::with_post;
use crate::post::post_class_asking;
pub use crate::shortcodes::ShortcodeBounds;
use crate::site::{Request, Site};
use crate::template::Renderer;
use crate::theme::Theme;
use crate::widgets::Placed;

/// The rendering of one REST request.
pub struct Rendering<'a> {
    renderer: Renderer<'a>,
}

impl<'a> Rendering<'a> {
    /// A request's rendering; `request` gives its URI and query.
    pub fn new(theme: &'a Theme, site: &'a dyn Site, request: &'a Request) -> Rendering<'a> {
        let mut renderer = Renderer::new(theme, site, request);
        renderer.without_theme_json = !theme.has_theme_json();
        Rendering { renderer }
    }

    /// Asks for the passwords `passwords` says from here on.
    pub fn ask(&mut self, passwords: Passwords) {
        self.renderer.context.passwords = passwords;
    }

    /// `post_password_required( $post )` of the passwords asked for.
    pub fn password_required(&self, post: &Post) -> bool {
        self.renderer.context.password_required(post)
    }

    /// `get_post_class( '', $post )` where the post asks as
    /// [`Rendering::password_required`] says.
    pub fn post_class(&self, post: &Post) -> Vec<u8> {
        let context = &self.renderer.context;
        let required = self.password_required(post);
        with_post(post.id, || {
            post_class_asking(context.site, Some(context.request), "", post, required)
        })
    }

    /// `apply_filters( 'the_content', $post->post_content )`.
    pub fn the_content(&mut self, post: &Post) -> Vec<u8> {
        let renderer = &mut self.renderer;
        renderer.context.post_id = Some(post.id);
        renderer.attachment = attachment(post);
        renderer.apply_the_content(&post.content, &THE_CONTENT_PRIORITIES)
    }

    /// `do_shortcode( $content )` within `bounds`, or which of them it passed.
    pub fn do_shortcode(
        &mut self,
        content: &[u8],
        bounds: ShortcodeBounds,
    ) -> Result<Vec<u8>, &'static str> {
        self.renderer.do_shortcode_within(content, bounds)
    }

    /// `do_blocks( $content )` within `bounds`, or which of them it passed.
    pub fn do_blocks(
        &mut self,
        content: &[u8],
        bounds: ShortcodeBounds,
    ) -> Result<Vec<u8>, &'static str> {
        self.renderer.do_blocks_within(content, bounds)
    }

    /// `render_block()` of the block `name` with `attributes` and nothing
    /// inside, as the block renderer builds it, with the post `post` the
    /// global one.
    pub fn render_block(
        &mut self,
        name: &str,
        attributes: Vec<(Key, Value)>,
        post: Option<u64>,
    ) -> Vec<u8> {
        self.renderer.context.post_id = post;
        let block = Block {
            name: Some(name.into()),
            attrs: Some(attributes),
            inner_blocks: Vec::new(),
            inner_html: Vec::new(),
            inner_content: Vec::new(),
        };
        self.renderer.block(&block)
    }

    /// `wp_render_widget()` of the widget `id` in the theme's `sidebar`;
    /// `None` for one HyScribe does not print.
    pub fn sidebar_widget(&mut self, id: &[u8], sidebar: &Sidebar) -> Option<Vec<u8>> {
        self.renderer.context.post_id = None;
        match self.renderer.sidebar_widget(id, &sidebar.wrappers()) {
            Placed::Shown(shown) => Some(shown),
            Placed::Unregistered => Some(Vec::new()),
            Placed::NotPorted => None,
        }
    }

    /// The `get_the_excerpt` filters of `$post->post_excerpt`, with
    /// the request's `excerpt_length` as `length`, then the `the_excerpt` filters.
    pub fn the_excerpt(&mut self, post: &Post, length: Option<i64>) -> Vec<u8> {
        let renderer = &mut self.renderer;
        renderer.context.post_id = Some(post.id);
        renderer.attachment = attachment(post);
        renderer.the_excerpt_filtered(post, length)
    }
}

/// The global post `prepend_attachment()` reads, if an attachment.
fn attachment(post: &Post) -> Option<Post> {
    (post.post_type == "attachment").then(|| post.clone())
}
