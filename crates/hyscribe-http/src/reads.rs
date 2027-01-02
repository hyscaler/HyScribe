// SPDX-License-Identifier: AGPL-3.0-or-later

//! What one request's rendering reads from the database: render's `Site`
//! over `hyscribe-db` (ADR 0009). It runs on a blocking thread and waits on
//! each query; reads are memoized for the request, as WordPress's object
//! cache keeps them, and the first database error is kept so the page can
//! fail as a whole.

use std::cell::RefCell;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::Arc;
use std::time::Instant;

use hyscribe_db::DbError;
use hyscribe_db::cache::Table;
use hyscribe_model::block_templates::RegisteredTemplate;
use hyscribe_model::{
    CalendarMonth, Comment, DateCount, Period, Post, PostQuery, StatusFilter, Term, TermOfObject,
    TermQuery, User,
};
use hyscribe_phpser::{Key, Value};
use hyscribe_render::outbound::{Get, Response};
use hyscribe_render::site::{ClassicBar, LoggedIn, Request, Site as RenderSite};
use hyscribe_write::posts::custom_css_none_kept;
use tokio::runtime::Handle;

use crate::Site;
use crate::extensions::comments::{limited, of_post};
use crate::extensions::{Theme, loops};
use crate::outbound::{Write, remote_get, write};

/// A memo of reads keyed by post and name.
type ByPost<V> = RefCell<HashMap<(u64, String), V>>;

pub(crate) struct Reads<'a> {
    site: &'a Site,
    handle: Handle,
    error: RefCell<Option<DbError>>,
    /// When the request's time is up, for what a request renders.
    until: Option<Instant>,
    options: RefCell<HashMap<String, Option<Vec<u8>>>>,
    posts: RefCell<HashMap<u64, Option<Post>>>,
    users: RefCell<HashMap<u64, Option<User>>>,
    comments: RefCell<HashMap<u64, Vec<Comment>>>,
    comment: RefCell<HashMap<u64, Option<Comment>>>,
    terms: ByPost<Vec<Term>>,
    term: ByPost<Option<Term>>,
    meta: ByPost<Option<Vec<u8>>>,
    date_counts: RefCell<HashMap<(String, Period), Vec<DateCount>>>,
    /// The extensions' registered block templates, built once and shared.
    registered_templates: RefCell<Option<Arc<Vec<RegisteredTemplate>>>>,
    /// The meta and terms of posts a list read, as `update_post_caches()`
    /// primes WordPress's object cache with them.
    primed: RefCell<HashMap<u64, Primed>>,
    /// The terms by taxonomy, and the posts, read as others' ancestors.
    above: RefCell<HashMap<String, HashMap<u64, hyscribe_db::Above>>>,
    /// The logged in user the page is for, none for a visitor.
    viewer: Option<std::sync::Arc<crate::viewer::Viewer>>,
    /// `is_admin_bar_showing()` on the page.
    toolbar: bool,
    /// `is_admin()`.
    admin: bool,
    /// The classic theme state rendering this page, when set directly.
    theme: Option<&'a Theme>,
}

impl<'a> Reads<'a> {
    pub(crate) fn new(site: &'a Site, handle: Handle) -> Reads<'a> {
        Reads {
            site,
            handle,
            error: RefCell::new(None),
            until: None,
            options: RefCell::default(),
            posts: RefCell::default(),
            users: RefCell::default(),
            comments: RefCell::default(),
            comment: RefCell::default(),
            terms: RefCell::default(),
            term: RefCell::default(),
            meta: RefCell::default(),
            date_counts: RefCell::default(),
            registered_templates: RefCell::new(None),
            primed: RefCell::default(),
            above: RefCell::default(),
            viewer: None,
            toolbar: false,
            admin: false,
            theme: None,
        }
    }

    /// Reads the request's scripts, script modules and interactivity state
    /// from `theme`, when rendering through it directly.
    pub(crate) fn with_theme(&mut self, theme: &'a Theme) {
        self.theme = Some(theme);
    }

    fn extension_theme(&self) -> Option<&Theme> {
        let running = || self.site.running.as_ref().map(|running| &*running.theme);
        self.theme.or_else(running)
    }

    /// Reads for an answer waited for until `until`: past it every read fails
    /// and rendering stops.
    pub(crate) fn wait_until(&mut self, until: Instant) {
        self.until = Some(until);
    }

    /// Whether the request's time is up, which fails the page as a database
    /// error does: what was cut short is never served or cached.
    fn expired(&self) -> bool {
        let expired = self.until.is_some_and(|until| Instant::now() >= until);
        if expired {
            self.error
                .borrow_mut()
                .get_or_insert_with(DbError::out_of_time);
        }
        expired
    }

    /// Reads as `viewer`, for capability checks.
    pub(crate) fn read_as(&mut self, viewer: Option<std::sync::Arc<crate::viewer::Viewer>>) {
        self.viewer = viewer;
    }

    /// Whom it reads as.
    pub(crate) fn reader(&self) -> Option<std::sync::Arc<crate::viewer::Viewer>> {
        self.viewer.clone()
    }

    /// Renders for a screen of the admin.
    pub(crate) fn in_admin(&mut self) {
        self.admin = true;
    }

    /// A read in hs-admin may move pre-3.4 mods. Recheck both options in
    /// the write so a concurrent save takes precedence.
    pub(crate) fn mods(&self, stylesheet: &str, admin: bool) -> Value {
        hyscribe_render::theme::mods(
            stylesheet,
            |name| {
                // Stored with any autoload these are in the loaded set, so a
                // name missing there is no option and costs no query.
                if name.starts_with("current_theme") || name.starts_with("mods_") {
                    return self.site.options.get(name).cloned();
                }
                self.option(name)
            },
            || {
                let theme = crate::active_theme(self.site, self);
                if theme.slug() == stylesheet {
                    theme.name()
                } else {
                    hyscribe_render::theme::name_of(stylesheet)
                }
            },
            |name| {
                if admin
                    && !self.met_error()
                    && !hyscribe_write::actions::firing()
                    && !hyscribe_db::reads_inside(Table::Options)
                    && let Some(writer) = &self.site.writer
                {
                    self.block_on(async {
                        if let Ok(mut tx) = writer.begin().await
                            && hyscribe_write::themes::theme_mods(&mut tx, stylesheet, name)
                                .await
                                .is_ok()
                            && tx.commit().await.is_ok()
                        {
                            self.options
                                .borrow_mut()
                                .remove(&format!("theme_mods_{stylesheet}"));
                        }
                    });
                }
            },
        )
    }

    /// Shows the toolbar on the page.
    pub(crate) fn show_toolbar(&mut self) {
        self.toolbar = true;
    }

    /// Reads for a page as `viewer`, who sees the toolbar when they show
    /// it: `is_admin_bar_showing()` of a classic theme's page.
    pub(crate) fn read_page_as(&mut self, viewer: Option<std::sync::Arc<crate::viewer::Viewer>>) {
        self.toolbar = viewer.as_deref().is_some_and(|viewer| viewer.toolbar);
        self.viewer = viewer;
    }

    /// Whether a read met a database error or the request's time is up, an
    /// answer then only its type's default: what must not be written on is
    /// checked with this.
    pub(crate) fn met_error(&self) -> bool {
        self.expired();
        self.error.borrow().is_some()
    }

    /// The first database error a read met, or that the request's time is up.
    pub(crate) fn finish(self) -> Result<(), DbError> {
        self.expired();
        self.error.into_inner().map_or(Ok(()), Err)
    }

    /// Keeps `err` as the reads' error, if it is the first.
    pub(crate) fn fail(&self, err: DbError) {
        self.error.borrow_mut().get_or_insert(err);
    }

    /// `future` run to its end on the runtime.
    pub(crate) fn block_on<T>(&self, future: impl Future<Output = T>) -> T {
        self.handle.block_on(future)
    }

    /// The query's result, or its type's default after an error or past the
    /// request's time.
    pub(crate) fn wait<T: Default>(&self, query: impl Future<Output = Result<T, DbError>>) -> T {
        if self.expired() {
            return T::default();
        }
        #[cfg(test)]
        self.site
            .waits
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let query = crate::extensions::during_call(query);
        self.handle.block_on(query).unwrap_or_else(|err| {
            self.error.borrow_mut().get_or_insert(err);
            T::default()
        })
    }

    /// Reads the meta and terms of `posts` at once, as `update_post_caches()`
    /// does for a query's posts.
    pub(crate) fn prime(&self, posts: &[Post]) {
        let ids: Vec<u64> = posts
            .iter()
            .map(|post| post.id)
            .filter(|id| !self.primed.borrow().contains_key(id))
            .collect();
        if ids.is_empty() {
            return;
        }
        let mut primed: HashMap<u64, Primed> =
            ids.iter().map(|id| (*id, Primed::default())).collect();
        for (id, key, value) in self.wait(self.site.db.posts_meta(&ids)) {
            primed.entry(id).or_default().meta.push((key, value));
        }
        for (id, taxonomy, term) in self.wait(self.site.db.objects_terms(&ids)) {
            let post = primed.entry(id).or_default();
            post.terms.entry(taxonomy).or_default().push(term);
        }
        self.primed.borrow_mut().extend(primed);
    }

    /// Keeps `posts`, as the database has them, for later reads of each.
    pub(crate) fn keep(&self, posts: &[Post]) {
        let mut kept = self.posts.borrow_mut();
        for post in posts {
            kept.entry(post.id).or_insert_with(|| Some(post.clone()));
        }
    }

    /// `get_post_meta( $post_id, $key, true )` from primed meta, `None`
    /// when `post_id`'s meta was not primed.
    pub(crate) fn primed_meta(&self, post_id: u64, key: &str) -> Option<Option<Vec<u8>>> {
        let primed = self.primed.borrow();
        let meta = &primed.get(&post_id)?.meta;
        let first = meta.iter().find(|(k, _)| k == key.as_bytes());
        Some(first.and_then(|(_, value)| value.clone()))
    }

    /// `get_the_terms()` from primed terms, `None` when `post_id`'s terms
    /// were not primed.
    fn primed_terms(&self, post_id: u64, taxonomy: &str) -> Option<Vec<Term>> {
        let primed = self.primed.borrow();
        let terms = &primed.get(&post_id)?.terms;
        Some(terms.get(taxonomy).cloned().unwrap_or_default())
    }

    /// What the page read already of the term or the post `id`.
    fn above_read(&self, id: u64, taxonomy: Option<&str>) -> Option<hyscribe_db::Above> {
        let Some(taxonomy) = taxonomy else {
            let posts = self.posts.borrow();
            let post = posts.get(&id)?.as_ref();
            return Some(post.map(|post| (post.name.clone(), post.parent)));
        };
        let terms = self.term.borrow();
        let term = terms.get(&(id, taxonomy.to_string()))?.as_ref();
        Some(term.map(|term| (term.slug.clone(), term.parent)))
    }

    /// `key`'s entry in `cache`, read with `read` the first time.
    fn memo<K: std::hash::Hash + Eq, V: Clone>(
        &self,
        cache: &RefCell<HashMap<K, V>>,
        key: K,
        read: impl FnOnce() -> V,
    ) -> V {
        if let Some(value) = cache.borrow().get(&key) {
            return value.clone();
        }
        let value = read();
        cache.borrow_mut().insert(key, value.clone());
        value
    }
}

/// A post's meta rows in the order stored and its terms by name.
#[derive(Default)]
struct Primed {
    meta: Vec<(Vec<u8>, Option<Vec<u8>>)>,
    terms: HashMap<String, Vec<Term>>,
}

impl Reads<'_> {
    /// The menus a Customizer preview changes, where `taxonomy` is theirs.
    fn menus_of(&self, taxonomy: &str) -> Option<&crate::customize_preview::menus::Previewed> {
        self.site
            .previewed_menus()
            .filter(|_| taxonomy == "nav_menu")
    }

    /// `current_user_can( $cap, $id )`, false for a visitor.
    fn viewer_can(&self, cap: &str, id: u64) -> bool {
        let can = |viewer: &crate::viewer::Viewer| {
            viewer.can_now(self.site, self.handle.clone(), cap, id)
        };
        self.viewer.as_deref().is_some_and(can)
    }

    /// Drops the memo of a transient just written.
    fn forget_transient(&self, name: &str) {
        let mut options = self.options.borrow_mut();
        options.remove(&format!("_site_transient_{name}"));
        options.remove(&format!("_site_transient_timeout_{name}"));
    }
}

impl RenderSite for Reads<'_> {
    fn out_of_time(&self) -> bool {
        self.expired()
    }

    fn remote_get(&self, url: &[u8], get: &Get) -> Option<Result<Response, Vec<u8>>> {
        // A site without a client fetches nothing, which counts for nothing.
        let client = self.site.fetch.as_deref()?;
        let allowed = self.site.fetches.count();
        allowed.then(|| remote_get((self.site, client), self, url, get))
    }

    fn fetches(&self) -> Option<&hyscribe_render::outbound::Fetches> {
        Some(&self.site.fetches)
    }

    fn feed_allowed(&self, host: &[u8]) -> bool {
        self.site.feed_hosts.iter().any(|allowed| allowed == host)
    }

    fn theme_supports(&self, feature: &str) -> bool {
        let running = self.site.running.as_ref();
        running.is_some_and(|running| running.theme.current_theme_supports(feature))
    }

    fn content_width(&self) -> i64 {
        self.extension_theme().map_or(0, Theme::content_width)
    }

    fn block_theme(&self) -> bool {
        !self.extension_theme().is_some_and(Theme::is_classic)
    }

    fn oembed_cache(&self) -> Option<&hyscribe_render::site::OembedCache> {
        Some(&self.site.oembeds)
    }

    fn embed_hosts(&self) -> &hyscribe_render::site::EmbedHosts {
        &self.site.embed_hosts
    }

    fn post_types(&self) -> &[hyscribe_render::types::PostType] {
        &self.site.rewriter.post_types
    }

    fn taxonomies(&self) -> &[hyscribe_render::types::Taxonomy] {
        &self.site.rewriter.taxonomies
    }

    fn registered_taxonomy(&self, name: &str) -> Option<&hyscribe_render::types::Taxonomy> {
        self.site.rewriter.taxonomy(name)
    }

    fn update_post_meta(&self, post_id: u64, key: &str, value: &[u8]) {
        write(self.site, self, Write::Meta(post_id, key, value));
        if self.site.writer.is_some() {
            let written = Some(value.to_vec());
            self.meta
                .borrow_mut()
                .insert((post_id, key.to_string()), written);
        }
    }

    fn set_site_transient(&self, name: &str, value: &[u8], expiration: i64) {
        write(self.site, self, Write::Transient(name, value, expiration));
        self.forget_transient(name);
    }

    fn delete_site_transient(&self, name: &str) {
        write(self.site, self, Write::Expire(name));
        self.forget_transient(name);
    }

    fn hooks(&self) -> &dyn hyscribe_render::site::Hooks {
        &*self.site.hooks
    }

    fn extension_scripts(&self, footer: bool, printed: &[String]) -> Vec<u8> {
        let theme = self.extension_theme();
        theme.map_or_else(Vec::new, |theme| theme.print_scripts(footer, printed))
    }

    fn extension_modules(&self) -> hyscribe_render::site::ExtensionModules {
        let theme = self.extension_theme();
        theme.map_or_else(Default::default, Theme::modules)
    }

    fn extension_interactivity(&self) -> hyscribe_render::site::Interactivity {
        let theme = self.extension_theme();
        theme.map_or_else(Default::default, Theme::seeded)
    }

    fn extension_derived(&self, asked: &hyscribe_render::Derived<'_>) -> Option<Value> {
        let running = self.site.running.as_ref()?;
        let theme = self.theme.unwrap_or(&running.theme);
        let (slug, callback) = theme.derivation(asked)?;
        let own = Key::from_php_string(asked.namespace.to_vec());
        let own = asked.contexts.get(&own).cloned();
        let args = [
            own.unwrap_or(Value::Array(Vec::new())),
            asked.element.clone(),
            asked.contexts.clone(),
        ];
        let hook = "wp_interactivity_state";
        running
            .request
            .callback_nested(&slug, callback, hook, &args)
    }

    fn added_image_sizes(&self) -> Vec<hyscribe_model::image_sizes::AddedSize> {
        self.site.added_image_sizes()
    }

    fn upload_image_size(&self, file: &[u8]) -> Option<(u32, u32)> {
        let file = std::str::from_utf8(file).ok()?;
        self.site.uploads.as_ref()?.image_size(file)
    }

    fn registered_templates(&self) -> Arc<Vec<RegisteredTemplate>> {
        let mut held = self.registered_templates.borrow_mut();
        held.get_or_insert_with(|| {
            let running = self.site.running.as_ref();
            let templates =
                running.map_or_else(Vec::new, |running| running.request.block_templates());
            Arc::new(templates)
        })
        .clone()
    }

    fn registers_parts_of(&self, theme: &[u8]) -> bool {
        let running = self.site.running.as_ref();
        running.is_some_and(|running| running.request.registers_parts_of(theme))
    }

    fn registered_parts(&self) -> Vec<hyscribe_model::block_templates::RegisteredPart> {
        let running = self.site.running.as_ref();
        running.map_or_else(Vec::new, |running| running.request.block_template_parts())
    }

    fn extension_hosts(&self) -> Vec<Vec<u8>> {
        let home = self.option("home").unwrap_or_default();
        let theme = self.extension_theme();
        theme.map_or_else(Vec::new, |theme| theme.hosts(&home))
    }

    fn extension_styles(&self) -> Vec<hyscribe_render::head::classic::Link> {
        let theme = self.extension_theme();
        theme.map_or_else(Vec::new, Theme::styles)
    }

    fn extension_block_styles(&self) -> Vec<hyscribe_render::head::classic::Link> {
        let theme = self.extension_theme();
        theme.map_or_else(Vec::new, Theme::block_styles)
    }

    fn extension_styles_of(&self, handle: &str) -> Vec<hyscribe_render::head::classic::Link> {
        let theme = self.extension_theme();
        theme.map_or_else(Vec::new, |theme| theme.styles_of(handle))
    }

    fn block_assets_phase(&self, running: bool) {
        if let Some(theme) = self.extension_theme() {
            theme.set_block_assets(running);
        }
    }

    fn template_phase(&self, running: bool) {
        if let Some(theme) = self.extension_theme() {
            theme.set_template(running);
        }
    }

    fn rendered_styles(&self) -> Vec<String> {
        let theme = self.extension_theme();
        theme.map_or_else(Vec::new, Theme::rendered_styles)
    }

    fn dequeue_rendered(&self, handles: &[String]) {
        if let Some(theme) = self.extension_theme() {
            theme.dequeue_rendered(handles);
        }
    }

    fn style_gone(&self, handle: &str) -> bool {
        let theme = self.extension_theme();
        theme.is_some_and(|theme| theme.style_gone(handle))
    }

    fn enqueue_extension_assets(&self, styles: &[String], scripts: &[String], modules: &[String]) {
        if let Some(theme) = self.extension_theme() {
            theme.enqueue_all((styles, scripts, modules));
        }
    }

    fn insert_navigation_fallback(&self, title: &[u8], name: &[u8], content: &[u8]) {
        // A previewed menu's would store what is not saved.
        if !self.site.previewed_live() {
            write(self.site, self, Write::Navigation(title, name, content));
        }
    }

    /// Written once: not when the mods keep -1, and not without a name for
    /// the theme: `current_theme`, else the headers' of the embedded theme.
    fn custom_css_post_lookup(&self, stylesheet: &str) {
        if self.site.writer.is_none() {
            return;
        }
        let mods = self.theme_mods(stylesheet);
        let kept = mods.as_array().is_some_and(custom_css_none_kept);
        if kept {
            return;
        }
        let name = self
            .site
            .options
            .get("current_theme")
            .map(|name| String::from_utf8_lossy(name).into_owned());
        let embedded = (self.site.theme.slug() == stylesheet).then(|| self.site.theme.name());
        if let Some(name) = name.or(embedded) {
            write(self.site, self, Write::CustomCss(stylesheet, &name));
        }
    }

    fn customize_preview(&self) -> bool {
        self.site.previewed_live()
    }

    fn previewing(&self) -> Option<&dyn hyscribe_render::site::Previewing> {
        let page = self.site.overlay.get()?.page()?;
        Some(page)
    }

    /// `wp_get_custom_css_post()` of the active theme: the post its theme
    /// mod `custom_css_post_id` names while it is there, else the newest
    /// `custom_css` post of any status named for the theme, unless the mod
    /// says there is none; a preview's own CSS where it carries one.
    fn custom_css_post(&self, stylesheet: &str) -> Vec<u8> {
        if let Some(previewed) = self.site.previewed_css() {
            return previewed.to_vec();
        }
        let mods = self.theme_mods(stylesheet);
        let id = mods.get_str("custom_css_post_id");
        let id = id.map_or(0, Value::to_int);
        // No post has the ID 0, and a negative one converts to none.
        if let Some(post) = u64::try_from(id).ok().and_then(|id| self.post(id)) {
            return post.content;
        }
        if id == -1 {
            return Vec::new();
        }
        let query = custom_css_query(stylesheet);
        let found = self.query(&query).into_iter().next();
        found.map(|post| post.content).unwrap_or_default()
    }

    fn wp_hash(&self, data: &[u8]) -> Option<String> {
        let salt = self.site.salt("auth", |name| self.option(name))?;
        Some(hyscribe_phpser::hash_hmac_md5(data, &salt))
    }

    fn theme_mods(&self, stylesheet: &str) -> Value {
        self.mods(stylesheet, self.admin)
    }

    fn option(&self, name: &str) -> Option<Vec<u8>> {
        let stored = self.site.options.get(name).map(Vec::as_slice);
        match self.site.url(name).or(stored) {
            Some(value) => Some(value.to_vec()),
            // READ_WHEN_OFF includes the icon, so a missing row is final.
            None if name == "site_icon" => None,
            None => self.memo(&self.options, name.to_string(), || {
                self.wait(self.site.db.option(name))
            }),
        }
    }

    fn home_url(&self) -> Vec<u8> {
        self.site.home.clone().into_bytes()
    }

    fn post(&self, id: u64) -> Option<Post> {
        self.memo(&self.posts, id, || self.wait(self.site.db.post(id)))
    }

    fn is_admin(&self) -> bool {
        self.admin
    }

    fn can_manage_options(&self) -> bool {
        self.viewer_can("manage_options", 0)
    }

    fn html5_supports(&self, kind: &str) -> bool {
        let theme = self.extension_theme();
        theme.is_some_and(|theme| theme.supports_kind("html5", kind))
    }

    fn viewer(&self) -> hyscribe_model::Viewer {
        let seen = |viewer: &crate::viewer::Viewer| viewer.seen.clone();
        let seen = self.viewer.as_deref().map(seen).unwrap_or_default();
        hyscribe_model::Viewer {
            toolbar: self.toolbar,
            ..seen
        }
    }

    fn logged_in(&self, post_id: u64) -> Option<LoggedIn> {
        let viewer = self.viewer.as_deref()?;
        let user = RenderSite::user(self, viewer.seen.user)?;
        let found = viewer.logged_in(self.site, self.handle.clone(), user.display_name, post_id);
        // A failed read fails the page, as any other.
        match found {
            Ok(found) => Some(found),
            Err(err) => {
                self.fail(err);
                None
            }
        }
    }

    fn toolbar_style(&self) -> String {
        let siteurl = self.site.option("siteurl");
        let admin_url =
            |path: &str| format!("{siteurl}/hs-admin/{}", hyscribe_admin::menu::link(path));
        hyscribe_admin::admin_bar::bar_style(&admin_url)
    }

    fn toolbar(&self, request: &Request, theme: &ClassicBar) -> String {
        let Some(viewer) = self.viewer.as_deref().filter(|_| self.toolbar) else {
            return String::new();
        };
        let built = crate::admin::toolbar::classic(self.site, viewer, request, theme);
        // A failed read fails the page, as any other.
        built.unwrap_or_else(|err| {
            self.fail(err);
            String::new()
        })
    }

    fn can_read_post(&self, id: u64) -> bool {
        self.viewer_can("read_post", id)
    }

    fn can_edit_post(&self, id: u64) -> bool {
        self.viewer_can("edit_post", id)
    }

    fn edit_post_link(&self, id: u64) -> Option<Vec<u8>> {
        if !self.viewer_can("edit_post", id) {
            return None;
        }
        let screen = hyscribe_admin::menu::link(&format!("post.php?post={id}&amp;action=edit"));
        let siteurl = self.site.option("siteurl");
        Some(format!("{siteurl}/hs-admin/{screen}").into_bytes())
    }

    fn edit_comment_link(&self, id: u64) -> Option<Vec<u8>> {
        if !self.viewer_can("edit_comment", id) {
            return None;
        }
        let screen =
            hyscribe_admin::menu::link(&format!("comment.php?action=editcomment&amp;c={id}"));
        let siteurl = self.site.option("siteurl");
        Some(format!("{siteurl}/hs-admin/{screen}").into_bytes())
    }

    fn post_terms(&self, post_id: u64, taxonomy: &str) -> Vec<Term> {
        self.memo(&self.terms, (post_id, taxonomy.to_string()), || {
            self.primed_terms(post_id, taxonomy)
                .unwrap_or_else(|| self.wait(self.site.db.post_terms(post_id, taxonomy)))
        })
    }

    fn post_meta(&self, post_id: u64, key: &str) -> Option<Vec<u8>> {
        self.memo(&self.meta, (post_id, key.to_string()), || {
            self.primed_meta(post_id, key)
                .unwrap_or_else(|| self.wait(self.site.db.post_meta(post_id, key)))
        })
    }

    fn page_id_by_path(&self, path: &str, post_type: &str) -> Option<u64> {
        let parts = hyscribe_render::rewrite_rules::page_path(path);
        let found = self.wait(self.site.db.named_of(&parts, post_type));
        hyscribe_render::rewrite_rules::page_by_path_of(&parts, &found, post_type)
            .map(|post| post.id)
    }

    fn post_meta_all(&self, post_id: u64, key: &str) -> Vec<Option<Vec<u8>>> {
        if let Some(primed) = self.primed.borrow().get(&post_id) {
            let of_key = primed.meta.iter().filter(|(k, _)| k == key.as_bytes());
            return of_key.map(|(_, value)| value.clone()).collect();
        }
        self.wait(self.site.db.post_meta_all(post_id, key))
    }

    fn query(&self, query: &PostQuery) -> Vec<Post> {
        let posts = self.wait(self.site.db.posts(query));
        self.prime(&posts);
        self.keep(&posts);
        posts
    }

    fn plugin_patterns(&self) -> Arc<hyscribe_render::theme::PluginPatterns> {
        let running = self.site.running.as_ref();
        running.map_or_else(Arc::default, |running| running.theme.plugin_patterns())
    }

    fn loop_query(&self, args: &Value) -> hyscribe_render::site::LoopFound {
        let named = ["posts_per_page", "category_children", "sticky_posts"];
        let stored = named.map(|name| RenderSite::option(self, name).unwrap_or_default());
        let week = RenderSite::option(self, "start_of_week").unwrap_or_default();
        let options = (&stored, Value::String(week).to_int());
        let viewer = RenderSite::viewer(self);
        let mut read = hyscribe_write::Read::Shadow(&self.site.db);
        let found = loops::found((self.site, &mut read), &viewer, options, args, self.until);
        let found = self.wait(found);
        self.prime(&found.posts);
        self.keep(&found.posts);
        found
    }

    fn count_posts(&self, query: &PostQuery) -> u64 {
        self.wait(self.site.db.count_posts(query))
    }

    fn query_found(&self, query: &PostQuery) -> (Vec<Post>, u64) {
        let (posts, found) = self.wait(self.site.db.posts_found(query));
        self.prime(&posts);
        self.keep(&posts);
        (posts, found)
    }

    fn adjacent_post(
        &self,
        post: &Post,
        previous: bool,
        terms: Option<(&str, &[u64])>,
        excluded: &[u64],
        statuses: &[StatusFilter],
    ) -> Option<Post> {
        let found = self
            .site
            .db
            .adjacent_post(post, previous, terms, excluded, statuses);
        self.wait(found)
    }

    fn comments(&self, post_id: u64) -> Vec<Comment> {
        self.memo(&self.comments, post_id, || {
            let db = limited(self.site, of_post(post_id));
            self.wait(db.comments(post_id))
        })
    }

    fn older_comments(&self, post_id: u64, date_gmt: &str) -> u64 {
        let db = limited(self.site, of_post(post_id));
        self.wait(db.older_comments(post_id, date_gmt))
    }

    fn cloud_terms(&self, taxonomy: &str, limit: u64) -> Vec<Term> {
        self.wait(self.site.db.cloud_terms(taxonomy, limit))
    }

    fn term_query(&self, query: &TermQuery) -> Vec<Term> {
        self.wait(self.site.db.term_query(query))
    }

    fn object_terms(&self, query: &TermQuery) -> Vec<TermOfObject> {
        self.wait(self.site.db.object_terms(query))
    }

    fn taxonomy_terms(&self, taxonomy: &str) -> Vec<Term> {
        let terms = self.wait(self.site.db.taxonomy_terms(taxonomy));
        match self.menus_of(taxonomy) {
            Some(menus) => menus.over(terms),
            None => terms,
        }
    }

    fn previewed_items(&self) -> &[hyscribe_render::site::PreviewedItem] {
        self.site
            .previewed_menus()
            .map_or(&[], |menus| menus.items.as_slice())
    }

    fn term_posts(&self, taxonomy: &str) -> Vec<(u64, u64)> {
        self.wait(self.site.db.term_posts(taxonomy))
    }

    fn multi_author(&self) -> bool {
        self.wait(self.site.db.multi_author())
    }

    fn has_published_posts(&self) -> bool {
        self.wait(self.site.db.has_published_posts("post"))
    }

    fn has_published_type(&self, post_type: &str) -> bool {
        self.wait(self.site.db.has_published_posts(post_type))
    }

    fn calendar_month(
        &self,
        post_type: &str,
        year: i64,
        month: u64,
        last_day: u64,
    ) -> CalendarMonth {
        self.wait(
            self.site
                .db
                .calendar_month(post_type, year, month, last_day),
        )
    }

    fn recent_comments(&self, limit: u64) -> Vec<Comment> {
        let vars = [("number", Value::Int(limit.cast_signed()))];
        let db = limited(self.site, vars);
        self.wait(db.recent_comments(limit))
    }

    fn comment(&self, id: u64) -> Option<Comment> {
        self.memo(&self.comment, id, || self.wait(self.site.db.comment(id)))
    }

    fn held_comment(&self, id: u64) -> Option<Comment> {
        self.wait(self.site.db.held_comment(id))
    }

    fn any_comment(&self, id: u64) -> Option<Comment> {
        self.wait(self.site.db.any_comment(id))
    }

    fn held_comments(&self, post_id: u64, email: &[u8], only: Option<i64>) -> Vec<Comment> {
        let db = limited(self.site, of_post(post_id));
        self.wait(db.held_comments(post_id, email, only))
    }

    fn user_held_comments(&self, post_id: u64, user: u64) -> Vec<Comment> {
        let db = limited(self.site, of_post(post_id));
        self.wait(db.user_held_comments(post_id, user))
    }

    fn user(&self, id: u64) -> Option<User> {
        self.memo(&self.users, id, || self.wait(self.site.db.user(id)))
    }

    fn nickname(&self, id: u64) -> Vec<u8> {
        let nickname = self.wait(self.site.db.user_meta(id, "nickname"));
        nickname.unwrap_or_default()
    }

    fn date_counts(&self, post_type: &str, period: Period) -> Vec<DateCount> {
        self.memo(&self.date_counts, (post_type.to_owned(), period), || {
            self.wait(self.site.db.date_counts(post_type, period))
        })
    }

    fn above(&self, mut id: u64, taxonomy: Option<&str>) -> Vec<hyscribe_render::site::Above> {
        let mut held = self.above.borrow_mut();
        let held = held
            .entry(taxonomy.unwrap_or_default().to_string())
            .or_default();
        let (mut chain, mut seen) = (Vec::new(), HashSet::new());
        while id != 0 && seen.insert(id) {
            if let Entry::Vacant(slot) = held.entry(id)
                && let Some(read) = self.above_read(id, taxonomy)
            {
                slot.insert(read);
            }
            if !held.contains_key(&id) {
                let known = |id| held.contains_key(&id);
                let read = self.wait(self.site.db.above(id, taxonomy, known));
                held.extend(read);
            }
            let Some((name, parent)) = held.get(&id).cloned().flatten() else {
                break;
            };
            chain.push(hyscribe_render::site::Above { id, name, parent });
            id = parent;
        }
        chain
    }

    fn term(&self, id: u64, taxonomy: &str) -> Option<Term> {
        let previewed = self.menus_of(taxonomy).and_then(|menus| menus.menu(id));
        if let Some(menu) = previewed {
            return menu.cloned();
        }
        self.memo(&self.term, (id, taxonomy.to_string()), || {
            self.wait(self.site.db.term(id, taxonomy))
        })
    }
}

/// `wp_get_custom_css_post()`'s query: the newest `custom_css` post of any
/// status named for the theme.
fn custom_css_query(stylesheet: &str) -> PostQuery {
    // `get_post_stati()`.
    let statuses = [
        "publish",
        "future",
        "draft",
        "pending",
        "private",
        "trash",
        "auto-draft",
        "inherit",
    ];
    let name = hyscribe_render::formatting::sanitize_title(stylesheet.as_bytes());
    PostQuery {
        post_types: vec!["custom_css".into()],
        statuses: statuses
            .map(|status| StatusFilter {
                status: status.into(),
                ..Default::default()
            })
            .into(),
        names: vec![String::from_utf8_lossy(&name).into_owned()],
        limit: 1,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests;
