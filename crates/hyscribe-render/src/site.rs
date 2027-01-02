// SPDX-License-Identifier: AGPL-3.0-or-later

//! What dynamic blocks read from the site and the request (ADR 0009).

use std::sync::Arc;

use hyscribe_model::{
    CalendarMonth, Comment, DateCount, Period, Post, PostQuery, StatusFilter, Term, TermOfObject,
    TermQuery, User, Viewer,
};
use hyscribe_phpser::{Key, Value};

pub use crate::embed::OembedCache;
use crate::head::classic::Link;
use crate::interactivity::Derived;
pub use crate::outbound::{EmbedHosts, Fetches, Get, Hooks, NavMenuItem, PreviewedItem, Response};

/// What a classic theme decides of its toolbar: whether its template
/// opened the body with `wp_body_open()` before the toolbar rendered. The
/// items of the other features it supports lead to screens that answer 501,
/// so hs-admin leaves them out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClassicBar {
    /// `did_action( 'wp_body_open' )`.
    pub body_opened: bool,
    /// Whether the theme has menus or sidebars, whose Menus screen the
    /// toolbar links.
    pub menus: bool,
}

impl ClassicBar {
    /// The toolbar of a theme with `supports` as `current_theme_supports()`,
    /// the body `body_opened`.
    pub(crate) fn of(supports: &dyn Fn(&str) -> bool, body_opened: bool) -> ClassicBar {
        ClassicBar {
            body_opened,
            menus: supports("menus") || supports("widgets"),
        }
    }
}

/// What a page tells the Customizer's preview it is printed for:
/// `WP_Customize_Nav_Menus` and `WP_Customize_Widgets` in the frame.
pub trait Previewing {
    /// A menu was asked for with the arguments `args`, signed by `hmac`.
    fn menu(&self, hmac: &str, args: &Value);

    /// The registered sidebar `index` was asked for.
    fn sidebar(&self, index: &[u8]);

    /// The widget `id` was printed.
    fn widget(&self, id: &[u8]);

    /// `start_dynamic_sidebar()`: which printing of the sidebar `index` this
    /// is, and whether comments mark its ends.
    fn begins(&self, index: &[u8]) -> (i64, bool);

    /// The one widget to print of the sidebar `index`, where it alone is
    /// refreshed.
    fn only(&self, index: &[u8]) -> Option<Vec<u8>>;
}

/// What the `WP_Query` of a query loop's changed arguments finds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoopFound {
    /// `posts`.
    pub posts: Vec<Post>,
    /// `found_posts`.
    pub found: u64,
    /// `posts_per_page`, -1 for every post.
    pub per_page: i64,
    /// `max_num_pages`.
    pub pages: i64,
}

/// `is_taxonomy_viewable( $taxonomy )`.
pub(crate) fn taxonomy_viewable(site: &dyn Site, taxonomy: &[u8]) -> bool {
    let mut own = site.taxonomies().iter();
    matches!(taxonomy, b"category" | b"post_tag" | b"post_format")
        || own.any(|own| own.name.as_bytes() == taxonomy && own.queryable)
}

/// A term or a post on the way up from another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Above {
    /// Its ID.
    pub id: u64,
    /// The term's slug or the post's name.
    pub name: Vec<u8>,
    /// The ID of its parent, 0 for none.
    pub parent: u64,
}

/// The site's data, as blocks read it while rendering.
pub trait Site {
    /// `get_option( $name )` as stored, `None` when the option is missing.
    fn option(&self, name: &str) -> Option<Vec<u8>>;

    /// `get_theme_mods()` for the active stylesheet.
    fn theme_mods(&self, stylesheet: &str) -> Value {
        crate::theme::mods(
            stylesheet,
            |name| self.option(name),
            || crate::theme::name_of(stylesheet),
            |_| {},
        )
    }

    /// `home_url()`: the `home` option, or what `WP_HOME` sets.
    fn home_url(&self) -> Vec<u8>;

    /// `get_post( $id )`, whatever its type and status.
    fn post(&self, id: u64) -> Option<Post>;

    /// `wp_get_current_user()` as the queries see it: a visitor without one.
    fn viewer(&self) -> Viewer {
        Viewer::default()
    }

    /// Whether the request's time is up, so that rendering stops: nobody
    /// waits for its answer any more.
    fn out_of_time(&self) -> bool {
        false
    }

    /// `is_admin()`: what the editor's screen preloads renders in the admin.
    fn is_admin(&self) -> bool {
        false
    }

    /// `current_user_can( 'manage_options' )`, which a visitor never can.
    fn can_manage_options(&self) -> bool {
        false
    }

    /// `current_theme_supports( 'html5', $kind )` of an extension's theme;
    /// an embedded theme lists its own kinds.
    fn html5_supports(&self, _kind: &str) -> bool {
        false
    }

    /// The logged in user as `comment_form()` shows them on a page whose
    /// global post is `post_id`; none for a visitor.
    fn logged_in(&self, _post_id: u64) -> Option<LoggedIn> {
        None
    }

    /// The CSS of the toolbar's HyScribe item (ADR 0008), which follows the
    /// `admin-bar` stylesheet.
    fn toolbar_style(&self) -> String {
        String::new()
    }

    /// The toolbar `wp_admin_bar_render()` prints on a classic theme's page
    /// for the logged in user, with the markup before it, or nothing when the
    /// page shows none.
    fn toolbar(&self, _request: &Request, _theme: &ClassicBar) -> String {
        String::new()
    }

    /// `current_user_can( 'read_post', $id )`, which a visitor never can
    /// of a post that is not public.
    fn can_read_post(&self, _id: u64) -> bool {
        false
    }

    /// `current_user_can( 'edit_post', $id )`, which a visitor never can.
    fn can_edit_post(&self, _id: u64) -> bool {
        false
    }

    /// `get_edit_post_link( $id )` of a post whose screen is `post.php`,
    /// before its filter: none for a user who may not edit it.
    fn edit_post_link(&self, _id: u64) -> Option<Vec<u8>> {
        None
    }

    /// `get_edit_comment_link( $id )` before its filter: none for a user
    /// who may not edit the comment.
    fn edit_comment_link(&self, _id: u64) -> Option<Vec<u8>> {
        None
    }

    /// `get_the_terms( $post_id, $taxonomy )`, in WordPress's order.
    fn post_terms(&self, post_id: u64, taxonomy: &str) -> Vec<Term>;

    /// `get_post_meta( $post_id, $key, true )`, `None` when unset.
    fn post_meta(&self, post_id: u64, key: &str) -> Option<Vec<u8>>;

    /// The ID `get_page_by_path( $path, OBJECT, $post_type )` finds, `None`
    /// when it finds nothing.
    fn page_id_by_path(&self, _path: &str, _post_type: &str) -> Option<u64> {
        None
    }

    /// `get_post_meta( $post_id, $key )`: every value, in the order stored.
    fn post_meta_all(&self, post_id: u64, key: &str) -> Vec<Option<Vec<u8>>> {
        self.post_meta(post_id, key).into_iter().map(Some).collect()
    }

    /// The published posts a `WP_Query` with `query`'s arguments finds.
    fn query(&self, query: &PostQuery) -> Vec<Post>;

    /// `new WP_Query( $args )` of a query loop whose arguments an extension
    /// changed, over what the visitor may see: nothing where it is not served.
    fn loop_query(&self, _args: &Value) -> LoopFound {
        LoopFound::default()
    }

    /// `found_posts` of that query: its posts on every page.
    fn count_posts(&self, query: &PostQuery) -> u64 {
        let all = PostQuery {
            limit: u32::MAX,
            offset: 0,
            ..query.clone()
        };
        self.query(&all).len() as u64
    }

    /// The published posts `query` selects and `found_posts` across every page.
    fn query_found(&self, query: &PostQuery) -> (Vec<Post>, u64) {
        (self.query(query), self.count_posts(query))
    }

    /// A post's approved comments, oldest first, then by ID. Sites without
    /// comment data have none.
    fn comments(&self, _post_id: u64) -> Vec<Comment> {
        vec![]
    }

    /// How many approved top level comments of every type, notes too,
    /// `post_id` has from before `date_gmt`: `get_page_of_comment()`'s
    /// count. Sites without notes count their comments.
    fn older_comments(&self, post_id: u64, date_gmt: &str) -> u64 {
        let comments = self.comments(post_id);
        let older = comments
            .iter()
            .filter(|c| c.parent == 0 && c.date_gmt.as_str() < date_gmt);
        older.count() as u64
    }

    /// The approved comments on published posts, newest first, `limit` of
    /// them. Sites without comment data have none.
    fn recent_comments(&self, _limit: u64) -> Vec<Comment> {
        vec![]
    }

    /// `get_comment( $id )` when that comment is approved, of any type.
    /// Sites without comment data have none.
    fn comment(&self, _id: u64) -> Option<Comment> {
        None
    }

    /// `get_comment( $id )` when that comment is held for moderation.
    /// Sites without comment data have none.
    fn held_comment(&self, _id: u64) -> Option<Comment> {
        None
    }

    /// `get_comment( $id )` in any state: approved, held, spam or trashed.
    /// Sites without comment data have none; by default a comment this
    /// site shows, approved or held.
    fn any_comment(&self, id: u64) -> Option<Comment> {
        self.comment(id).or_else(|| self.held_comment(id))
    }

    /// The comments of `post_id` held for moderation, notes left out, whose
    /// author's email is `email`, oldest first then by ID; only comment
    /// `only` when set: `include_unapproved` of a comment query. Sites
    /// without comment data have none.
    fn held_comments(&self, _post_id: u64, _email: &[u8], _only: Option<i64>) -> Vec<Comment> {
        vec![]
    }

    /// The comments of `post_id` held for moderation that the user `user`
    /// wrote, notes left out, oldest first then by ID: what a comment
    /// query's `include_unapproved` adds for a logged in user. Sites
    /// without comment data have none.
    fn user_held_comments(&self, _post_id: u64, _user: u64) -> Vec<Comment> {
        vec![]
    }

    /// `get_userdata( $id )`. Sites without user data have none.
    fn user(&self, _id: u64) -> Option<User> {
        None
    }

    /// The `nickname` of the user `id`, empty for none.
    fn nickname(&self, _id: u64) -> Vec<u8> {
        Vec::new()
    }

    /// `wp_hash( $data )`, `None` without the salts it signs with.
    fn wp_hash(&self, _data: &[u8]) -> Option<String> {
        None
    }

    /// `get_term( $id, $taxonomy )`. Sites without term data have none.
    fn term(&self, _id: u64, _taxonomy: &str) -> Option<Term> {
        None
    }

    /// `get_terms()` for a tag cloud: the terms of `taxonomy` with posts,
    /// the most used first, `limit` of them, with their post counts.
    /// Sites without term data have none.
    fn cloud_terms(&self, _taxonomy: &str, _limit: u64) -> Vec<Term> {
        vec![]
    }

    /// The terms `WP_Term_Query`'s SQL selects, in its order. Sites
    /// without term data have none.
    fn term_query(&self, _query: &TermQuery) -> Vec<Term> {
        vec![]
    }

    /// The terms of the query's objects, a row for each object that has
    /// one, in the query's order. Sites without term data have none.
    fn object_terms(&self, _query: &TermQuery) -> Vec<TermOfObject> {
        vec![]
    }

    /// Every term of `taxonomy` with its post count, by name. Sites
    /// without term data have none.
    fn taxonomy_terms(&self, _taxonomy: &str) -> Vec<Term> {
        vec![]
    }

    /// The menus' items a Customizer preview changes, in its order.
    fn previewed_items(&self) -> &[PreviewedItem] {
        &[]
    }

    /// The published posts in each term of `taxonomy`, as `(term ID, post
    /// ID)`. Sites without term data have none.
    fn term_posts(&self, _taxonomy: &str) -> Vec<(u64, u64)> {
        vec![]
    }

    /// Whether a post is published. Sites without post data have none.
    fn has_published_posts(&self) -> bool {
        false
    }

    /// Whether a post of `post_type` is published, for a type other than
    /// `post`. Sites without post data have none.
    fn has_published_type(&self, _post_type: &str) -> bool {
        false
    }

    /// `get_calendar()`'s reads of the posts of `post_type` in a month with
    /// `last_day` days. Sites without post data have no posts in it or
    /// around it.
    fn calendar_month(
        &self,
        _post_type: &str,
        _year: i64,
        _month: u64,
        _last_day: u64,
    ) -> CalendarMonth {
        Default::default()
    }

    /// `is_multi_author()`'s read: whether published posts have more than
    /// one author. Sites without post data have not.
    fn multi_author(&self) -> bool {
        false
    }

    /// `wp_get_archives()`'s periods of the published posts of `_post_type`,
    /// newest first. Sites without post data have none.
    fn date_counts(&self, _post_type: &str, _period: Period) -> Vec<DateCount> {
        vec![]
    }

    /// `get_adjacent_post()`: the post of `post`'s type in one of
    /// `statuses` (published, for none) just before (`previous`) or after
    /// it by date, then ID, sharing one of `terms` in their taxonomy when
    /// given, and in none of the terms `excluded` names. Sites without other
    /// posts have none.
    fn adjacent_post(
        &self,
        _post: &Post,
        _previous: bool,
        _terms: Option<(&str, &[u64])>,
        _excluded: &[u64],
        _statuses: &[StatusFilter],
    ) -> Option<Post> {
        None
    }

    /// `wp_safe_remote_get( $url, $args )` through the outbound client
    /// (ADR 0019): the response, or `WP_Error`'s message. `None` while
    /// `HTTP_OUTBOUND` is off, as sites without a client fetch nothing.
    fn remote_get(&self, _url: &[u8], _args: &Get) -> Option<Result<Response, Vec<u8>>> {
        None
    }

    /// What the page fetched so far, where the site keeps it.
    fn fetches(&self) -> Option<&Fetches> {
        None
    }

    /// `current_theme_supports( $feature )` for a feature the blocks read
    /// of a classic theme, such as `disable-layout-styles`: no embedded
    /// theme supports one.
    fn theme_supports(&self, _feature: &str) -> bool {
        false
    }

    /// The active theme's `$content_width`, 0 for none.
    fn content_width(&self) -> i64 {
        0
    }

    /// The block patterns the plugins add and take out.
    fn plugin_patterns(&self) -> std::sync::Arc<crate::theme::PluginPatterns> {
        std::sync::Arc::default()
    }
    /// `wp_is_block_theme()`: whether the active theme has block templates.
    /// A classic theme, one of an extension, has none.
    fn block_theme(&self) -> bool {
        true
    }

    /// Whether the RSS block may fetch from `host`, in lower case: whether
    /// `RSS_ALLOWED_HOSTS` names it. None may by default.
    fn feed_allowed(&self, _host: &[u8]) -> bool {
        false
    }

    /// Where embeds a block fetches are kept for a while, in memory: none
    /// for sites that keep nothing, which fetch every time.
    fn oembed_cache(&self) -> Option<&OembedCache> {
        None
    }

    /// The post types the active extensions registered, in order.
    fn post_types(&self) -> &[crate::types::PostType] {
        &[]
    }

    /// The taxonomies the active extensions registered, in order.
    fn taxonomies(&self) -> &[crate::types::Taxonomy] {
        &[]
    }

    /// A registered taxonomy by name, for term links.
    fn registered_taxonomy(&self, name: &str) -> Option<&crate::types::Taxonomy> {
        self.taxonomies().iter().find(|t| t.name == name)
    }

    /// Where embeds may fetch from: nowhere, as sites without a
    /// client fetch nothing.
    fn embed_hosts(&self) -> &EmbedHosts {
        static NOWHERE: EmbedHosts = EmbedHosts {
            providers: false,
            hosts: Vec::new(),
        };
        &NOWHERE
    }

    /// `update_post_meta( $post_id, $key, $value )`, which a page view
    /// writes in primary mode only: shadow mode and tests write nothing.
    fn update_post_meta(&self, _post_id: u64, _key: &str, _value: &[u8]) {}

    /// `set_site_transient( $name, $value, $expiration )`, the value
    /// serialized; written in primary mode only.
    fn set_site_transient(&self, _name: &str, _value: &[u8], _expiration: i64) {}

    /// `delete_site_transient( $name )`; written in primary mode only.
    fn delete_site_transient(&self, _name: &str) {}

    /// `wp_insert_post()` of the `wp_navigation` post `WP_Navigation_Fallback`
    /// makes from a classic menu or a page list: the title, slug and content as the
    /// function stores them before its filters, written in primary mode
    /// only.
    fn insert_navigation_fallback(&self, _title: &[u8], _name: &[u8], _content: &[u8]) {}

    /// `wp_get_custom_css_post()`'s lookup for the active theme `stylesheet`,
    /// which keeps `custom_css_post_id` -1 in its mods for none, written in
    /// primary mode only: what a classic head's `wp_custom_css_cb` writes.
    fn custom_css_post_lookup(&self, _stylesheet: &str) {}

    /// `is_customize_preview()`: the page answers a Customizer preview.
    fn customize_preview(&self) -> bool {
        false
    }

    /// The Customizer's preview this page is printed for, which refreshes
    /// menus and widgets by themselves.
    fn previewing(&self) -> Option<&dyn Previewing> {
        None
    }

    /// The content of the `custom_css` post `wp_get_custom_css_post()` finds
    /// for the active theme `stylesheet`, its Additional CSS; empty for none,
    /// as by default.
    fn custom_css_post(&self, _stylesheet: &str) -> Vec<u8> {
        Vec::new()
    }

    /// The block templates the extensions registered with
    /// `register_block_template()`, in the order registered, shared so the
    /// request does not clone their content for each read; none by default.
    fn registered_templates(
        &self,
    ) -> Arc<Vec<hyscribe_model::block_templates::RegisteredTemplate>> {
        Arc::default()
    }

    /// The block template parts the extensions registered, in the order
    /// registered; none by default.
    fn registered_parts(&self) -> Vec<hyscribe_model::block_templates::RegisteredPart> {
        vec![]
    }

    /// Whether an extension registered a template part of the theme
    /// `namespace/namespace`; false for none. A site that holds the parts
    /// overrides it to answer without copying them.
    fn registers_parts_of(&self, theme: &[u8]) -> bool {
        self.registered_parts()
            .iter()
            .any(|part| part.theme().as_bytes() == theme)
    }

    /// `wp_getimagesize()` of `file`, a path inside the uploads folder as an
    /// attachment's `_wp_attached_file` gives it: its width and height, none
    /// where it is missing, outside the folder or not an image; none by
    /// default.
    fn upload_image_size(&self, _file: &[u8]) -> Option<(u32, u32)> {
        None
    }

    /// The sizes the active theme and the extensions add with
    /// `add_image_size()`, in the order added; none by default.
    fn added_image_sizes(&self) -> Vec<hyscribe_model::image_sizes::AddedSize> {
        Vec::new()
    }

    /// `wp_print_head_scripts()`, or `wp_print_footer_scripts()` in the
    /// `footer`, of the scripts the extensions enqueued, after the core
    /// scripts the page `printed` itself; none by default.
    fn extension_scripts(&self, _footer: bool, _printed: &[String]) -> Vec<u8> {
        Vec::new()
    }

    /// The script modules the extensions registered and enqueued on the
    /// page, and the modules their scripts import; none by default.
    fn extension_modules(&self) -> ExtensionModules {
        Default::default()
    }

    /// The answer of a derived state closure an extension put in
    /// [`Site::extension_interactivity`]; none where it did not answer.
    fn extension_derived(&self, _asked: &Derived<'_>) -> Option<Value> {
        None
    }

    /// The Interactivity API's state and configuration the extensions
    /// seeded while the page rendered; none by default.
    fn extension_interactivity(&self) -> Interactivity {
        Interactivity::default()
    }

    /// The other sites the scripts and styles the extensions enqueued come
    /// from, `wp_dependencies_unique_hosts()`; none by default.
    fn extension_hosts(&self) -> Vec<Vec<u8>> {
        vec![]
    }

    /// The stylesheets the extensions enqueued on a block theme's page, in
    /// order; none by default.
    fn extension_styles(&self) -> Vec<Link> {
        Vec::new()
    }

    /// The stylesheets a block's registered handle brings to the queue,
    /// the styles it needs first; none for a handle no extension
    /// registered.
    fn extension_styles_of(&self, _handle: &str) -> Vec<Link> {
        Vec::new()
    }

    /// The stylesheets the extensions enqueued on `enqueue_block_assets`
    /// of a block theme's page, in order; none by default.
    fn extension_block_styles(&self) -> Vec<Link> {
        Vec::new()
    }

    /// Whether the extensions' callbacks on `enqueue_block_assets` are
    /// running, which puts the styles they enqueue in their own place.
    fn block_assets_phase(&self, _running: bool) {}

    /// The term `id` of `taxonomy`, or the post `id` for none, and those above
    /// it, nearest first, up to a missing one or one already listed.
    fn above(&self, mut id: u64, taxonomy: Option<&str>) -> Vec<Above> {
        let (mut chain, mut seen) = (Vec::new(), std::collections::HashSet::new());
        while id != 0 && seen.insert(id) {
            let found = match taxonomy {
                Some(taxonomy) => (self.term(id, taxonomy)).map(|term| (term.slug, term.parent)),
                None => self.post(id).map(|post| (post.name, post.parent)),
            };
            let Some((name, parent)) = found else { break };
            chain.push(Above { id, name, parent });
            id = parent;
        }
        chain
    }

    /// Whether a block theme's template is rendering, which gives the styles
    /// the extensions enqueue their place among the blocks'.
    fn template_phase(&self, _running: bool) {}

    /// The handles of the styles the extensions enqueued in the template
    /// since the last call, in order; none by default.
    fn rendered_styles(&self) -> Vec<String> {
        Vec::new()
    }

    /// `wp_dequeue_style()` of what a block that rendered nothing enqueued.
    fn dequeue_rendered(&self, _handles: &[String]) {}

    /// Whether an extension took its style `handle` out of the queue again,
    /// or printed it already.
    fn style_gone(&self, _handle: &str) -> bool {
        false
    }

    /// `wp_enqueue_style()`, `wp_enqueue_script()` and
    /// `wp_enqueue_script_module()` of the handles and ids that the
    /// extensions' blocks brought as they rendered.
    fn enqueue_extension_assets(
        &self,
        _styles: &[String],
        _scripts: &[String],
        _modules: &[String],
    ) {
    }

    /// The filters the embeds and the RSS block run, under WordPress's
    /// names; none attached by default.
    fn hooks(&self) -> &dyn Hooks {
        &()
    }
}

/// What extensions seeded the Interactivity API with, by store: each store
/// as `wp_interactivity_state()` or `wp_interactivity_config()` holds it,
/// shared until an extension changes one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Interactivity {
    /// `wp_interactivity_state()`'s stores.
    pub state: Arc<Vec<(Key, Value)>>,
    /// `wp_interactivity_config()`'s stores.
    pub config: Arc<Vec<(Key, Value)>>,
}

/// A script module an extension registered (`wp_register_script_module()`).
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptModule {
    /// `$id`.
    pub id: String,
    /// The path below the site URL, empty for a module with no file.
    pub src: String,
    /// `$version`: `false` for WordPress's, `null` for none, or text.
    pub version: Value,
    /// Each dependency's id and import type, `static` or `dynamic`.
    pub dependencies: Vec<(String, String)>,
    /// `in_footer`.
    pub in_footer: bool,
    /// `fetchpriority`.
    pub fetchpriority: String,
}

/// What the extensions did with script modules on the page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExtensionModules {
    /// The modules registered, in order.
    pub registered: Vec<ScriptModule>,
    /// The modules enqueued, in order.
    pub queue: Vec<String>,
    /// The modules the enqueued scripts name in `module_dependencies`.
    pub imports: Vec<String>,
}

/// The main query's conditionals that blocks check.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request {
    /// `is_front_page()`
    pub front_page: bool,
    /// `is_home()`
    pub home: bool,
    /// The `paged` query var, as `absint()` casts it.
    pub paged: u64,
    /// `$wp_query->max_num_pages`.
    pub max_pages: u64,
    /// `$wp_query->found_posts`.
    pub found_posts: u64,
    /// `get_queried_object_id()`
    pub queried_object_id: u64,
    /// The global `$post`: the main query's first post, which top-level
    /// blocks get as their `postId` context.
    pub post: Option<u64>,
    /// `time()`, which relative dates are measured from.
    pub now: i64,
    /// The main query's posts, which query blocks that inherit it list.
    pub posts: Vec<Post>,
    /// `is_archive()`: which archive, if any.
    pub archive: Option<Archive>,
    /// `is_date()`, which a category archive with a date can be as well.
    pub date: bool,
    /// `is_search()`: the raw search query, `get_query_var( 's' )`.
    pub search: Option<Vec<u8>>,
    /// `get_query_var( 's' )`, which a 404 keeps where `search` is gone.
    pub search_query: Vec<u8>,
    /// `is_singular()`: the main query's one post is the queried object.
    pub singular: bool,
    /// `is_attachment()`: an attachment asked for as one, or one without a
    /// parent; an attached one found by `name` is only a single post.
    pub attachment: bool,
    /// Whether the attachment was found by a page's path under its parent:
    /// `is_page()`, not `is_single()`.
    pub attachment_page: bool,
    /// `is_404()`
    pub not_found: bool,
    /// `is_preview()`
    pub preview: bool,
    /// `is_embed()`
    pub embed: bool,
    /// `is_robots()`
    pub robots: bool,
    /// `is_favicon()`
    pub favicon: bool,
    /// `is_trackback()`
    pub trackback: bool,
    /// `is_feed()`: posts show in full, as a singular post does.
    pub feed: bool,
    /// The `page` query var, 0 or 1 on the first page.
    pub page: u64,
    /// `$_SERVER['REQUEST_URI']`: the path and query as requested.
    pub uri: Vec<u8>,
    /// `$_GET`: the query as `parse_str()` reads it.
    pub get: Value,
    /// `wp_get_current_commenter()`: the commenter's cookies.
    pub commenter: Commenter,
    /// The value of the `wp-postpass_` cookie, which `post_password_required()`
    /// checks against each protected post's password; none when not sent.
    pub postpass: Option<Vec<u8>>,
    /// The `Referer` header, which the password form compares with the
    /// post's address to tell a wrong password from none yet.
    pub referer: Option<Vec<u8>>,
    /// The query vars: `$_GET` with what the path gives under pretty
    /// permalinks.
    pub vars: Value,
    /// What its headers say of the program that asks.
    pub agent: Agent,
}

/// What a page may read of the program that asks for it. The page cache
/// serves no request with either set, so an answer without them is shared.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Agent {
    /// `wp_is_json_request()`.
    pub json: bool,
    /// `$is_IE`.
    pub ie: bool,
}

/// A logged in user as `comment_form()` shows them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoggedIn {
    /// Their `display_name`.
    pub name: Vec<u8>,
    /// `get_edit_user_link()`: their profile screen.
    pub profile: Vec<u8>,
    /// `site_url( 'wp-login.php', 'login' )`.
    pub login: Vec<u8>,
    /// `wp_create_nonce( 'log-out' )`.
    pub logout_nonce: String,
    /// `admin_url()`, which `wp_register()` links to.
    pub admin: Vec<u8>,
    /// `current_user_can( 'read' )`.
    pub read: bool,
    /// `wp_create_nonce( "unfiltered-html-comment_$post_id" )`, for a user
    /// who may post unfiltered HTML.
    pub unfiltered_html: Option<String>,
}

/// `wp_get_current_commenter()`: the name, email and URL in the commenter
/// cookies, as `sanitize_comment_cookies()` leaves them, empty for a
/// cookie that is not sent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Commenter {
    /// `comment_author`, escaped for attributes.
    pub author: Vec<u8>,
    /// `comment_author_email`, escaped for attributes.
    pub email: Vec<u8>,
    /// `comment_author_url`.
    pub url: Vec<u8>,
}

impl Request {
    /// `is_paged()`
    pub fn is_paged(&self) -> bool {
        self.paged > 1
    }

    /// The site's home: the front page, or a home that is not the page for
    /// posts, as the site title and home link blocks check it.
    pub(crate) fn is_site_home(&self, site: &dyn Site) -> bool {
        let page_for_posts = site
            .option("page_for_posts")
            .map_or(0, |v| Value::String(v).to_int());
        self.front_page
            || self.home && u64::try_from(page_for_posts).ok() != Some(self.queried_object_id)
    }
}

/// The taxonomies a visitor can query.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taxonomy {
    /// `category`.
    Category,
    /// `post_tag`.
    Tag,
    /// `post_format`.
    Format,
}

impl Taxonomy {
    /// The taxonomy's name, such as `post_tag`.
    pub fn name(self) -> &'static str {
        match self {
            Taxonomy::Category => "category",
            Taxonomy::Tag => "post_tag",
            Taxonomy::Format => "post_format",
        }
    }
}

/// What the post type object of an extension's type answers on its
/// archive: `labels->name`, `has_archive`, `hierarchical` and `public`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostTypeObject {
    /// `labels->name`.
    pub label: Vec<u8>,
    /// `has_archive`: the archive's slug.
    pub has_archive: Vec<u8>,
    /// `hierarchical`.
    pub hierarchical: bool,
    /// `public`.
    pub public: bool,
}

/// The archives the default install has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Archive {
    /// A category, tag or post format archive, and its term, which a query
    /// naming no term that exists lacks.
    Term(Taxonomy, Option<Term>),
    /// `?m=YYYY`.
    Year,
    /// `?m=YYYYMM`.
    Month,
    /// `?m=YYYYMMDD`.
    Day,
    /// A week's or a time's: no year, month or day.
    Date,
    /// An author's (`is_author()`): `get_queried_object_id()`, which
    /// `(int) get_query_var( 'author' )` gives, and that user, if any.
    Author(i64, Option<User>),
    /// An extension's post type's (`is_post_type_archive()`): its name and
    /// its object.
    PostType(String, PostTypeObject),
    /// A term of an extension's taxonomy (`is_tax()`): the taxonomy, its
    /// `labels->singular_name`, and the term.
    Custom(String, Vec<u8>, Option<Term>),
}

impl Archive {
    /// The queried term of a term archive, with its taxonomy.
    pub fn term(&self) -> Option<(Taxonomy, &Term)> {
        match self {
            Archive::Term(taxonomy, Some(term)) => Some((*taxonomy, term)),
            _ => None,
        }
    }

    /// The queried term of a term archive, core's or an extension's, with
    /// its taxonomy's name.
    pub fn queried_term(&self) -> Option<(&str, &Term)> {
        match self {
            Archive::Term(taxonomy, Some(term)) => Some((taxonomy.name(), term)),
            Archive::Custom(taxonomy, _, Some(term)) => Some((taxonomy, term)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
