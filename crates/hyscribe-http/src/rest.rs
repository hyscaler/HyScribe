// SPDX-License-Identifier: AGPL-3.0-or-later

//! The REST API (hyscribe-rest, ADR 0013) at `?rest_route=` and, with
//! pretty permalinks, `/wp-json/`: the request read, the logged in cookie
//! checked against HyScribe's sessions, and the answer sent.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::Response;
use hyscribe_admin::editor::variations::variations_of;
use hyscribe_admin::login::Site as LoginSite;
use hyscribe_auth::caps::{CapabilityData, User as Capabilities};
use hyscribe_fetch::{Args, Error as FetchError, Fetched};
use hyscribe_model::{
    Comment, CommentQuery, CommentRow, Post, PostQuery, Term, TermQuery, User, UserQuery,
};
use hyscribe_phpser::{Key, Value, addslashes, is_empty_string, parse_str};
use hyscribe_render::link::rest_url;
use hyscribe_render::permalinks::{Permalinks, author_posts_url, permalink};
use hyscribe_render::site::Site as RenderSite;
use hyscribe_rest::{Answer, Preloaded, Served, preload};
use hyscribe_write::options::{expire_site_transient, set_site_transient};
use tokio::runtime::Handle;

use crate::extensions::theme::preview_page;
use crate::login::{LoginReads, Names, cookie, cookies, joined};
use crate::{Site, now, request_uri};

/// The `rest_route` query var, `rest_api_loaded()` serves the request when
/// it is not empty: `$_GET`'s, slashed as WordPress slashes it, else the
/// rewrite rules'. Any other value than a string is not ported.
pub(crate) fn route(uri: &Uri, query: &HashMap<String, String>) -> Option<Option<Vec<u8>>> {
    let get = parse_str(uri.query().unwrap_or_default().as_bytes());
    let route = match get.get_str("rest_route") {
        Some(Value::String(route)) => addslashes(route),
        Some(_) => return Some(None),
        None => query.get("rest_route")?.as_bytes().to_vec(),
    };
    (!is_empty_string(&route)).then_some(Some(route))
}

/// The request as the API reads it.
pub(crate) struct Asked {
    pub(crate) method: Method,
    pub(crate) uri: Uri,
    pub(crate) headers: HeaderMap,
    pub(crate) body: Bytes,
    pub(crate) route: Vec<u8>,
    /// The connection's address.
    pub(crate) peer: Option<std::net::IpAddr>,
}

/// The answer to a REST request, read on a blocking thread.
pub(crate) async fn respond(site: &Arc<Site>, asked: Asked) -> Response {
    let site = Arc::clone(site);
    let (now, handle) = (now(), Handle::current());
    joined(
        tokio::task::spawn_blocking(hyscribe_model::hooks::carry(move || {
            answer(&site, &asked, now, handle)
        }))
        .await,
    )
}

/// The site and user as the API reads them.
struct Rest<'a> {
    reads: LoginReads<'a>,
    site: &'a Site,
    /// The user of the logged in cookie, 0 for none.
    user: u64,
    caps: OnceCell<Capabilities>,
    /// The active extensions' routes, if any are active.
    plugins: Option<Routes<'a>>,
    /// `$sidebars_widgets` once `retrieve_widgets()` ran for the request.
    retrieved: OnceCell<Option<Vec<(Key, Value)>>>,
}

impl<'a> Rest<'a> {
    fn new(
        reads: LoginReads<'a>,
        site: &'a Site,
        user: u64,
        plugins: Option<Routes<'a>>,
    ) -> Rest<'a> {
        Rest {
            reads,
            site,
            user,
            caps: OnceCell::new(),
            plugins,
            retrieved: OnceCell::new(),
        }
    }
}

/// The REST routes of a request's extensions (ADR 0022), whose callbacks
/// run as the REST API's user, with that user's capabilities.
struct Routes<'a> {
    running: &'a crate::extensions::Running,
    site: Arc<Site>,
    handle: Handle,
    now: i64,
    /// The logged in cookie's session token, the REST API's user's.
    token: Vec<u8>,
}

/// `args`, a callback's, with the headers of a batch's request cut to those
/// its extension `reads` (`[headers] read`): the request is the one argument
/// of a route's permission and main callbacks, and the second of an
/// argument's `validate_callback` and `sanitize_callback`, whose first is
/// the value, left as it is whatever its keys.
fn with_read_headers(args: &[Value], reads: &dyn Fn(&str) -> bool) -> Vec<Value> {
    let mut args = args.to_vec();
    let request = usize::from(args.len() > 1);
    if let Some(Value::Array(entries)) = args.get_mut(request) {
        for (key, headers) in entries.iter_mut() {
            if let (true, Value::Array(sent)) = (key.to_php_string() == b"headers", headers) {
                sent.retain(|(name, _)| reads(&String::from_utf8_lossy(&name.to_php_string())));
            }
        }
    }
    args
}

impl<'a> Routes<'a> {
    /// Those of `site`'s extensions, if any are active.
    fn of(site: &'a Arc<Site>, token: &[u8], now: i64, handle: &Handle) -> Option<Routes<'a>> {
        let running = site.running.as_ref()?;
        Some(Routes {
            running,
            site: Arc::clone(site),
            handle: handle.clone(),
            now,
            token: token.to_vec(),
        })
    }

    /// The extensions' callbacks run as `user`, with their capabilities.
    fn act_as(&self, user: u64) {
        // The site holds the viewer, so what the viewer keeps must not hold the
        // site: neither would ever be freed.
        let (site, handle, now) = (Arc::downgrade(&self.site), self.handle.clone(), self.now);
        let can = move |cap: &str, args: &[Value]| {
            let on = |site: Arc<Site>| {
                crate::extensions::user_can((&site, handle.clone(), now), user, (cap, args))
            };
            site.upgrade().is_some_and(on)
        };
        self.running.viewer.set(user, Arc::new(can));
        let token = if user == 0 { &[][..] } else { &self.token[..] };
        self.running.viewer.session(token);
    }

    /// `wp_loaded`, which `wp-settings.php` fires before `WP::main()`, then
    /// `parse_request`, whose callbacks before `rest_api_loaded()`'s run (the
    /// rest never do: it answers), then `rest_api_init`, which creating the
    /// server fires, as the cookie's user: the response when a callback
    /// ended the request. Nothing runs where no extension hooks any.
    fn started(&self, user: u64, get: &[(Key, Value)], headers: &HeaderMap) -> Option<Response> {
        let request = &self.running.request;
        let hooks = ["wp_loaded", "parse_request", "rest_api_init"];
        if !hooks.iter().any(|hook| request.attached(hook)) {
            return None;
        }
        self.act_as(user);
        let text = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).into_owned();
        let query = get.iter().filter_map(|(name, value)| match value {
            Value::String(value) => Some((text(name.to_php_string()), text(value.clone()))),
            _ => None,
        });
        let added = crate::front::query_vars(&self.site);
        crate::front::set_query_vars(&self.site, &query.collect(), &added);
        let before_rest = (i32::MIN, 9);
        let ended = crate::front::ended(&self.site, "wp_loaded", headers);
        let ended = ended.or_else(|| {
            crate::front::ended_between(&self.site, "parse_request", before_rest, headers)
        });
        if ended.is_none() {
            crate::front::fire(&self.site, "rest_api_init", (i32::MIN, i32::MAX));
        }
        ended
    }
}

impl hyscribe_rest::Plugins for Routes<'_> {
    fn routes(&self) -> Vec<hyscribe_rest::PluginRoute> {
        let routes = self.running.request.routes().into_iter();
        let routes = routes.map(|(place, route)| {
            let grants = self.running.request.grants(place.0);
            let headers = grants.map(|grants| grants.send_headers.iter().cloned().collect());
            // Its own nonce, where its manifest keeps the user on it.
            let own = grants.filter(|grants| grants.own_nonce.contains(&route.namespace));
            hyscribe_rest::PluginRoute {
                place,
                route: route.full(),
                namespace: route.namespace,
                methods: route.methods,
                permission: route.permission,
                callback: route.callback,
                args: route.args,
                allow_batch: route.allow_batch,
                schema: route.schema,
                headers: headers.unwrap_or_default(),
                nonce: own.and_then(|grants| grants.nonce_action.clone()),
            }
        });
        routes.collect()
    }

    fn call(
        &self,
        route: &hyscribe_rest::PluginRoute,
        callback: u32,
        args: &[Value],
        user: u64,
        endpoint_nonce: Option<bool>,
    ) -> Result<Option<Value>, hyscribe_model::hooks::Unrun> {
        self.act_as(user);
        self.running.viewer.vouch(user);
        let grants = self.running.request.grants(route.place.0);
        let args = with_read_headers(args, &|name| {
            grants.is_some_and(|grants| grants.reads(name))
        });
        self.running
            .request
            .route_call(route.place, callback, &args, endpoint_nonce)
    }

    fn cors(&self, hook: &str, core: &[&str]) -> Vec<String> {
        let granted = |grants: &hyscribe_ext::Grants, name: &str| match hook {
            "rest_allowed_cors_headers" => grants.reads(name),
            _ => grants.sends(name) || hyscribe_rest::settable(name),
        };
        crate::sending::cors_names(self.running, hook, core, &granted)
    }
}

/// The meta keys of an extension's `register_meta()` calls as the REST API
/// reads them.
fn registered_keys(keys: Vec<hyscribe_ext::MetaKey>) -> Vec<hyscribe_rest::RegisteredMeta> {
    keys.into_iter()
        .map(|key| hyscribe_rest::RegisteredMeta {
            subtype: key.subtype,
            key: key.key,
            args: key.args,
        })
        .collect()
}

impl hyscribe_rest::Site for Rest<'_> {
    fn plugins(&self) -> Option<&dyn hyscribe_rest::Plugins> {
        let plugins = self.plugins.as_ref();
        plugins.map(|plugins| plugins as &dyn hyscribe_rest::Plugins)
    }

    fn switched(&self) -> bool {
        self.reads.switched().is_some()
    }

    fn registered_meta(&self) -> Vec<hyscribe_rest::RegisteredMeta> {
        let Some(running) = &self.site.running else {
            return Vec::new();
        };
        registered_keys(running.request.post_meta_keys())
    }

    fn registered_user_meta(&self) -> Vec<hyscribe_rest::RegisteredMeta> {
        let Some(running) = &self.site.running else {
            return Vec::new();
        };
        registered_keys(running.request.user_meta_keys())
    }

    fn extension_block_styles(&self) -> (bool, Vec<(String, Value)>) {
        let running = self.site.running.as_ref();
        running.map_or_else(Default::default, |running| {
            running.theme.registered_block_styles()
        })
    }

    fn extension_variations(&self, block: &[u8]) -> Vec<Value> {
        let (types, taxonomies) = (
            crate::admin::own_types(self.site),
            crate::admin::own_taxonomies(self.site),
        );
        let own = variations_of(&types, &taxonomies).into_iter().flatten();
        own.filter(|(name, _)| name.as_bytes() == block)
            .flat_map(|(_, variations)| variations)
            .collect()
    }

    fn registered(&self) -> Vec<hyscribe_rest::Registered> {
        let Some(running) = &self.site.running else {
            return Vec::new();
        };
        running
            .request
            .rewritten()
            .into_iter()
            .filter_map(|each| match each {
                hyscribe_ext::Rewritten::PostType(name, args) => {
                    Some(hyscribe_rest::Registered::PostType { name, args })
                }
                hyscribe_ext::Rewritten::Taxonomy(taxonomy) => {
                    Some(hyscribe_rest::Registered::Taxonomy {
                        name: taxonomy.name,
                        object_types: taxonomy.object_types,
                        args: taxonomy.args,
                    })
                }
                hyscribe_ext::Rewritten::Rule(_)
                | hyscribe_ext::Rewritten::Endpoint(_)
                | hyscribe_ext::Rewritten::Tag(_) => None,
            })
            .collect()
    }

    fn core_links(&self) -> Vec<(String, String)> {
        let running = self.site.running.as_ref();
        running.map_or_else(Vec::new, |running| running.request.core_links())
    }

    /// The options as the API reads them; a site whose theme is not here is
    /// served with the default theme, which the editor then finds active.
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        if name == "stylesheet" && self.site.theme_fallback() {
            return Some(self.site.theme.slug().as_bytes().to_vec());
        }
        CapabilityData::option(&self.reads, name)
    }

    fn theme_mods(&self, stylesheet: &str) -> Value {
        self.reads.reads.theme_mods(stylesheet)
    }

    fn packaged_themes(&self) -> Vec<hyscribe_rest::PackagedTheme> {
        let installed = self.site.installed_themes().into_iter();
        let themes = installed.map(|theme| hyscribe_rest::PackagedTheme {
            slug: theme.slug,
            style: theme.style,
            screenshot: theme.screenshot,
        });
        themes.collect()
    }

    fn sidebars(&self) -> Vec<hyscribe_render::classic::Sidebar> {
        let running = self.site.running.as_ref();
        running.map_or_else(Vec::new, |running| running.theme.registered().1)
    }

    fn retrieve_widgets(&self) -> Option<Vec<(Key, Value)>> {
        let retrieve = || {
            let writer = self.site.writer.as_ref()?;
            let registered = self.sidebars().into_iter();
            let registered: Vec<Key> = registered
                .map(|sidebar| Key::from_php_string(sidebar.id))
                .collect();
            let stylesheet = self.site.option("stylesheet");
            let theme = (&*stylesheet, &*hyscribe_rest::Site::theme(self).name());
            let retrieved = self.reads.reads.block_on(async {
                let begun = writer.begin().await;
                widgets::retrieved(begun, theme, &registered).await
            });
            retrieved.ok()
        };
        self.retrieved.get_or_init(retrieve).clone()
    }

    fn widget_form(&self, base: &str, shown: (&str, &Value), agent: &[u8]) -> Option<String> {
        let browser = hyscribe_admin::admin_bar::Browser {
            user_agent: agent,
            mobile_hint: None,
            isolated: false,
        };
        // The routes that print a form are for users who may edit the theme.
        let rich = self.reads.user_option(self.user, "rich_editing");
        let menus = || RenderSite::taxonomy_terms(&self.reads.reads, "nav_menu");
        let nav_menus = hyscribe_admin::assets::Urls::admin_url(&self.reads, "nav-menus.php");
        let forms = hyscribe_admin::widgets::Forms::new(menus, nav_menus, (rich, &browser));
        hyscribe_admin::widgets::form(&forms, base, shown.0, shown.1)
    }

    fn widget_preview(
        &self,
        request: &hyscribe_render::site::Request,
        widget: (&[u8], Option<&Value>),
    ) -> Option<Vec<u8>> {
        let reads = &self.reads.reads;
        let Some(plugins) = &self.plugins else {
            let page = (self.site, request, reads);
            return Some(preview_page(page, None, &Default::default(), widget));
        };
        let running = plugins.running;
        let classic = running.request.templates().is_some();
        let global = classic.then(|| crate::classic_global_styles(self.site, reads, running));
        let page = (&plugins.site, request, reads);
        running.theme.preview_widget(page, global, widget).ok()
    }

    fn nav_menus(&self) -> Vec<(String, String)> {
        let running = self.site.running.as_ref();
        running.map_or_else(Vec::new, |running| running.theme.menus())
    }

    fn theme_fallback(&self) -> bool {
        self.site.theme_fallback()
    }

    fn rest_url(&self, path: &str) -> String {
        let url = rest_url(self.site.home.as_bytes(), &self.site.permalinks(), path);
        String::from_utf8_lossy(&url).into_owned()
    }

    fn verify_nonce(&self, nonce: &[u8], action: &str) -> bool {
        self.reads.verify_nonce(nonce, action)
    }

    fn create_nonce(&self) -> String {
        self.reads.nonce("wp_rest")
    }

    fn nonce(&self, action: &str) -> String {
        self.reads.nonce(action)
    }

    fn can(&self, user: u64, cap: &str, args: &[Value]) -> bool {
        // Another user's, such as a comment's author.
        if user != self.user && user != 0 {
            let caps = Capabilities::load(&self.reads, self.site.db.prefix(), user);
            return caps.has_cap(&self.reads, cap, args);
        }
        let caps = || {
            self.caps
                .get_or_init(|| Capabilities::load(&self.reads, self.site.db.prefix(), self.user))
        };
        // Everyone exists, a visitor too (`WP_User::has_cap()`).
        if user == 0 {
            return cap == "exist";
        }
        caps().has_cap(&self.reads, cap, args)
    }

    fn public_users(&self) -> bool {
        self.site.public_users
    }
    fn uses_trash(&self) -> bool {
        self.site.constants.empty_trash_days != 0
    }
    fn uses_media_trash(&self) -> bool {
        self.uses_trash() && self.site.constants.media_trash
    }

    fn reads(&self) -> &dyn RenderSite {
        &self.reads.reads
    }

    fn theme(&self) -> &hyscribe_render::theme::Theme {
        crate::active_theme(self.site, &self.reads.reads)
    }

    fn terms(&self, query: &TermQuery) -> Vec<Term> {
        RenderSite::term_query(&self.reads.reads, query)
    }

    fn count_terms(&self, query: &TermQuery) -> u64 {
        self.reads.reads.wait(self.site.db.term_query_count(query))
    }

    fn term_taxonomy_ids(&self, query: &TermQuery) -> Vec<u64> {
        let found = self.reads.reads.wait(self.site.db.term_ids(query));
        found.into_iter().map(|(_, id)| id).collect()
    }

    fn term_link(&self, taxonomy: &str, term: &Term) -> String {
        let link = hyscribe_render::permalinks::term_link(&self.reads.reads, taxonomy, term);
        String::from_utf8_lossy(&link).into_owned()
    }

    fn table_prefix(&self) -> String {
        self.site.db.prefix().into()
    }

    fn comments(&self, query: &CommentQuery) -> Vec<CommentRow> {
        self.reads.reads.wait(self.site.db.comment_query(query))
    }

    fn change_posts(&self, args: &[(Key, Value)], changed: &[&str], query: &mut PostQuery) -> bool {
        let option = |name: &str| RenderSite::option(&self.reads.reads, name).unwrap_or_default();
        let zone =
            hyscribe_render::date::site_zone(&option("timezone_string"), &option("gmt_offset"));
        let listed = crate::extensions::Listed {
            args,
            changed,
            sticky: hyscribe_render::sticky_posts(&option("sticky_posts")),
            start_of_week: Value::String(option("start_of_week")).to_int(),
            site: (zone, crate::now()),
        };
        let change = crate::extensions::main_query::change_listed(self.site, &listed, query);
        self.reads.reads.wait(change)
    }

    fn listed_comments(&self, query: &CommentQuery) -> Vec<CommentRow> {
        let db = crate::extensions::comments::limited(self.site, queried(query));
        self.reads.reads.wait(db.comment_query(query))
    }

    fn count_comments(&self, query: &CommentQuery) -> u64 {
        let db = crate::extensions::comments::limited(self.site, queried(query));
        self.reads.reads.wait(db.count_comment_query(query))
    }

    fn comment_link(&self, comment: &Comment) -> String {
        let post = (comment.post_id != 0)
            .then(|| RenderSite::post(&self.reads.reads, comment.post_id))
            .flatten();
        let link = post.map(|post| permalink(&self.reads.reads, &post));
        let link = String::from_utf8_lossy(&link.unwrap_or_default()).into_owned();
        let links = Permalinks::of(&self.reads.reads);
        let link = if links.pretty() {
            links.trailing(&link)
        } else {
            link
        };
        format!("{link}#comment-{}", comment.id)
    }

    fn users(&self, query: &UserQuery) -> Vec<User> {
        self.reads.reads.wait(self.site.db.user_query(query))
    }

    fn count_users(&self, query: &UserQuery) -> u64 {
        self.reads.reads.wait(self.site.db.count_user_query(query))
    }

    fn user_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        CapabilityData::user_meta(&self.reads, id, key)
    }

    fn user_meta_all(&self, id: u64, key: &str) -> Vec<Option<Vec<u8>>> {
        let values = self.site.db.meta_values(hyscribe_db::Meta::User, id, key);
        self.reads.reads.wait(values)
    }

    fn user_registered(&self, id: u64) -> String {
        self.reads.reads.wait(self.site.db.user_registered(id))
    }

    fn allcaps(&self, id: u64) -> Vec<(Key, Value)> {
        let user = Capabilities::load(&self.reads, self.site.db.prefix(), id);
        user.allcaps().to_vec()
    }

    fn author_link(&self, user: &User) -> String {
        let id = i64::try_from(user.id).unwrap_or_default();
        let link = author_posts_url(&self.reads.reads, id);
        String::from_utf8_lossy(&link).into_owned()
    }

    fn count_user_posts(&self, author: u64, types: &[(String, bool)]) -> u64 {
        self.reads
            .reads
            .wait(self.site.db.count_user_posts(author, types))
    }

    fn posts_of_type(&self, post_type: &str) -> Vec<Post> {
        let reads = &self.reads.reads;
        reads.wait(self.site.db.posts_of_type(post_type))
    }

    fn latest_revision(&self, post: u64) -> Option<(u64, u64)> {
        self.reads.reads.wait(self.site.db.latest_revision(post))
    }

    fn image_size(&self, file: &str) -> Option<Option<(u32, u32)>> {
        let uploads = self.site.uploads.as_ref()?;
        Some(uploads.image_size(file))
    }

    fn file_size(&self, file: &str) -> Option<u64> {
        self.site.uploads.as_ref()?.file_size(file.as_bytes())?
    }

    fn uploads_basedir(&self) -> Option<Vec<u8>> {
        self.site.uploads.as_ref().map(|uploads| uploads.basedir())
    }

    fn wp_hash(&self, data: &[u8]) -> Option<String> {
        RenderSite::wp_hash(&self.reads.reads, data)
    }

    fn embed_secret(&self) -> String {
        hyscribe_render::head::embed_secret()
    }

    fn outbound(&self) -> bool {
        self.site.fetch.is_some()
    }

    fn fetch(&self, url: &[u8], args: Args) -> Option<Result<Fetched, FetchError>> {
        let home = self.site.home.as_bytes();
        let reads = &self.reads.reads;
        let fetch =
            |client: &Arc<hyscribe_fetch::Client>| reads.block_on(client.get(url, home, args));
        self.site.fetch.as_ref().map(fetch)
    }

    fn set_site_transient(&self, name: &str, value: &[u8], expiration: i64) {
        let value = Value::String(value.to_vec());
        // PHP goes on whether the cache is written or not; after a failed
        // statement the commit fails too.
        if let Some(writer) = &self.site.writer {
            self.reads.reads.block_on(async {
                for mut write in writer.begin().await.into_iter() {
                    let _ = set_site_transient(&mut write, name, &value, expiration).await;
                    let _ = write.commit().await;
                }
            });
        }
    }

    fn expire_site_transient(&self, name: &str) {
        if let Some(writer) = &self.site.writer {
            self.reads.reads.block_on(async {
                for mut write in writer.begin().await.into_iter() {
                    let _ = expire_site_transient(&mut write, name).await;
                    let _ = write.commit().await;
                }
            });
        }
    }
}

/// The query vars of a `WP_Comment_Query` for `query`.
fn queried(query: &CommentQuery) -> [(&'static str, Value); 4] {
    let ids = |ids: &[u64]| {
        let entry = |(n, id): (usize, &u64)| (Key::Int(n as i64), Value::Int(id.cast_signed()));
        Value::Array(ids.iter().enumerate().map(entry).collect())
    };
    let types = query.types.iter().enumerate();
    let types = types.map(|(n, name)| (Key::Int(n as i64), Value::String(name.clone().into())));
    [
        ("post__in", ids(&query.posts)),
        ("parent__in", ids(&query.parents)),
        ("type", Value::Array(types.collect())),
        (
            "number",
            Value::Int(query.limit.unwrap_or_default().cast_signed()),
        ),
    ]
}

/// [`reply`], the extensions' `context` calls answering over the
/// request alone, whose main query PHP never runs for the REST API.
fn answer(shared: &Arc<Site>, asked: &Asked, now: i64, handle: Handle) -> Response {
    let Some(running) = &shared.running else {
        return reply(shared, asked, now, handle);
    };
    let request = hyscribe_render::site::Request {
        uri: request_uri(&asked.uri),
        ..Default::default()
    };
    let _ended = running.theme.ended();
    running.theme.begin_rest((shared, &request));
    let response = reply(shared, asked, now, handle);
    running.theme.end_request();
    response
}

fn reply(shared: &Arc<Site>, asked: &Asked, now: i64, handle: Handle) -> Response {
    let site: &Site = shared;
    let header = |name: &str| asked.headers.get(name).map(HeaderValue::as_bytes);
    let cookies = cookies(
        asked
            .headers
            .get_all(header::COOKIE)
            .iter()
            .map(HeaderValue::as_bytes),
    );
    let post = asked.method == Method::POST;
    let mut reads = LoginReads::new(site, handle.clone(), now);
    reads.reads.wait_until(site.deadline());
    let logged_in = cookie(&cookies, &Names::new(site).logged_in());
    let (user, token) = reads.logged_in_user(logged_in, post).unwrap_or_default();
    reads.act_as(user, token.clone());
    let plugins = Routes::of(shared, &token, now, &handle);
    let mut rest = Rest::new(reads, site, user, plugins);
    let entries = |value: Value| value.as_array().unwrap_or_default().to_vec();
    let get = entries(parse_str(asked.uri.query().unwrap_or_default().as_bytes()));
    // An upload's form is `$_POST` and `$_FILES`, as PHP reads it; the REST
    // API reads no body of a GET, so only the route decides.
    let takes_upload = crate::uploads::takes_upload(&asked.uri);
    let sent_form = (post || takes_upload)
        .then(|| crate::multipart::sent(&asked.headers, &asked.body))
        .flatten();
    let files = match &sent_form {
        Some(form) if takes_upload => crate::uploads::files(form, &asked.body, site.upload_max()),
        _ => Vec::new(),
    };
    let form = match &sent_form {
        Some(form) => form.post(),
        None if post => crate::trackback::form(&asked.headers, &asked.body),
        None => Value::default(),
    };
    let remote = crate::comment_post::client_addr(site, &asked.headers, asked.peer);
    // PHP reads a multipart POST into `$_POST`, leaving `php://input` empty.
    let multipart = post
        && header("content-type")
            .and_then(crate::multipart::boundary)
            .is_some();
    let body = match multipart && !takes_upload {
        true => &b""[..],
        false => &asked.body[..],
    };
    if let Some(running) = &site.running {
        let empty = || Value::Array(Vec::new());
        let sent = if post { form.clone() } else { empty() };
        let (arrived, uploads) = match sent_form.as_ref().filter(|_| post) {
            Some(form) => crate::extensions::arrived(site, form, &asked.body),
            None => (empty(), Vec::new()),
        };
        let uri = asked.uri.path_and_query().map_or("", |uri| uri.as_str());
        let from = (&asked.headers, remote.clone());
        let filed = (&asked.method, arrived);
        let mut held = crate::extensions::globals(site, from, (uri, sent), filed);
        held.headers = Some(crate::extensions::sent_headers(&asked.headers));
        let passwords = crate::extensions::rest_passwords(&asked.route);
        crate::extensions::withhold(&mut held, passwords);
        running.superglobals.set((held, uploads));
    }
    if let Some(ended) = rest
        .plugins
        .as_ref()
        .and_then(|plugins| plugins.started(user, &get, &asked.headers))
    {
        return ended;
    }
    let form = entries(form);
    // Read as a form, which PHP has made of it.
    let content_type = match files.is_empty() {
        true => header("content-type"),
        false => Some(&b"application/x-www-form-urlencoded"[..]),
    };
    let postpass = cookie(&cookies, &format!("wp-postpass_{}", Names::new(site).hash));
    let mut request = hyscribe_rest::Request {
        method: asked.method.as_str(),
        route: &asked.route,
        uri: asked
            .uri
            .path_and_query()
            .map_or(b"/", |uri| uri.as_str().as_bytes()),
        get: &get,
        post: &form,
        cookie_user: user,
        origin: header("origin"),
        nonce: header("x-wp-nonce"),
        own_nonce: header("nonce"),
        remote_addr: &remote,
        postpass,
        user_agent: header("user-agent"),
        method_override: header("x-http-method-override"),
        content_type,
        body,
        host: header("host"),
        now,
        client: None,
    };
    let given = clients::Given {
        request: &request,
        path: asked.uri.path().as_bytes(),
        authorization: header("authorization"),
    };
    let client = clients::client(site, &given, &handle);
    request.client = client.as_ref();
    let viewer = request.user(&rest);
    rest.reads.render_as(viewer);
    // Core's routes fire their hooks as the user the check left, no longer the
    // cookie's.
    if let Some(plugins) = &rest.plugins {
        plugins.act_as(viewer);
    }
    let answered = hyscribe_rest::answer(&rest, &request);
    let unfiltered_upload = hyscribe_rest::Site::can(&rest, user, "unfiltered_upload", &[]);
    let Rest { reads, .. } = rest;
    if let Err(err) = reads.reads.finish() {
        return crate::html(crate::database_error(site, &err));
    }
    if let Answer::Write(pending) = &answered {
        // The write's hooks run as the user the API authenticated.
        if let Some(routes) = Routes::of(shared, &token, now, &handle) {
            routes.act_as(pending.plan.user);
        }
    }
    match answered {
        Answer::Served(served) => sent(served),
        Answer::Fatal(served) => sent(fatal(site, &asked.headers, served)),
        Answer::Write(pending) => match &pending.plan.write {
            hyscribe_rest::Write::Upload(upload) => {
                let upload = upload.as_ref().clone();
                let incoming = (&asked.headers, &asked.body, &files[..]);
                let asker = (user, token, now, handle);
                uploads::answer(
                    shared,
                    &request,
                    (*pending, &upload),
                    asker,
                    incoming,
                    unfiltered_upload,
                )
            }
            hyscribe_rest::Write::Edit(edit) => {
                let edit = edit.as_ref().clone();
                let asker = (user, token, now, handle);
                uploads::edit_answer(shared, &request, (*pending, &edit), asker)
            }
            _ => writes::answer(shared, &request, *pending, (user, token, now, handle)),
        },
    }
}

/// The block editor's preloads of `paths` as the admin's user reads them
/// (`block_editor_rest_api_preload()`), over a read of the site of its own;
/// `None` where one is not ported.
pub(crate) fn preloads(
    admin: &LoginReads,
    (user, host, agent): (u64, &str, &[u8]),
    paths: &[(&'static str, String)],
) -> Option<Value> {
    let mut reads = LoginReads::new(admin.site, Handle::current(), admin.now);
    reads.act_as(user, admin.session_token().to_vec());
    reads.render_as(user);
    reads.reads.in_admin();
    reads.reads.wait_until(admin.site.deadline());
    let rest = Rest::new(reads, admin.site, user, None);
    let answered = |method: &str, path: &str| match preload(
        &rest,
        (user, host.as_bytes(), agent, admin.now),
        method,
        path.as_bytes(),
    ) {
        Preloaded::Kept(data, headers) => Some(Some((data, headers))),
        Preloaded::Left => Some(None),
        Preloaded::NotPorted => None,
    };
    let memo = hyscribe_admin::editor::page::preloaded(paths, &answered);
    let Rest { reads, .. } = rest;
    let finished = reads.reads.finish().is_ok();
    memo.filter(|_| finished)
}

/// The script modules of the entity actions and fields `user` may use, over
/// a read of the site of its own (`wp_get_all_registered_entity_action_modules()`).
pub(crate) fn entity_modules(admin: &LoginReads, user: u64) -> Vec<String> {
    let mut reads = LoginReads::new(admin.site, Handle::current(), admin.now);
    reads.act_as(user, admin.session_token().to_vec());
    let rest = Rest::new(reads, admin.site, user, None);
    hyscribe_rest::entity_script_modules(&rest, (user, admin.now))
}

/// A fatal error in an extension's route, as `WP_Fatal_Error_Handler`
/// answers one through `wp_die()` after the headers the REST API sent:
/// JSON for a JSON request, else the error page; the fault is logged with
/// the request's. PHP's JSON also carries the PHP error, which an
/// extension has none of.
fn fatal(site: &Site, headers: &HeaderMap, mut served: Served) -> Served {
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let (kind, body) = if crate::preview_nonce::json_request(headers) {
        let status = Value::Array(vec![(key("status"), Value::Int(500))]);
        let error = Value::Array(vec![
            (
                key("code"),
                Value::String(b"internal_server_error".to_vec()),
            ),
            (
                key("message"),
                Value::String(crate::CRITICAL.as_bytes().to_vec()),
            ),
            (key("data"), status),
            (key("additional_errors"), Value::Array(Vec::new())),
        ]);
        let json = hyscribe_phpser::json_encode(&error).unwrap_or_default();
        ("application/json", json)
    } else {
        let title = "WordPress &rsaquo; Error";
        (
            "text/html",
            hyscribe_admin::die::page(site.public(), title, crate::CRITICAL),
        )
    };
    served
        .headers
        .retain(|(name, _)| !name.eq_ignore_ascii_case("content-type"));
    served
        .headers
        .push(("Content-Type".into(), format!("{kind}; charset=UTF-8")));
    served.body = body;
    served
}

/// The answer the API served.
fn sent(served: Served) -> Response {
    let mut response = Response::new(Body::from(served.body));
    *response.status_mut() =
        StatusCode::from_u16(served.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    // A value can hold a control byte of the request's (a query parameter's
    // name in `Link`): that header alone is left out, where Apache answers 500.
    for (name, value) in served.headers {
        if let (Ok(name), Ok(value)) = (HeaderName::try_from(name), HeaderValue::try_from(value)) {
            response.headers_mut().append(name, value);
        }
    }
    response
}

mod clients;
mod uploads;
mod widgets;
pub(crate) mod writes;

#[cfg(test)]
pub(crate) mod tests;
