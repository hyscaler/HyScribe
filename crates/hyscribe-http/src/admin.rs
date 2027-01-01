// SPDX-License-Identifier: AGPL-3.0-or-later

//! hs-admin's screens at `/hs-admin/` (ADR 0008): `auth_redirect()` before
//! any of them; screens not ported yet answer `501`.

use std::borrow::Cow;
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::Response;
use hyscribe_admin::about::{Tab, about};
use hyscribe_admin::actions::{ActionSite, Asked, Body, Refusal, admin_ajax};
use hyscribe_admin::admin_bar::{BarSite, Browser, ExtNode};
use hyscribe_admin::appearance::{Notice as ThemesNotice, themes};
use hyscribe_admin::assets::Urls;
use hyscribe_admin::boot::Boot;
use hyscribe_admin::classic::{ClassicSite, Opened, classic_editor};
use hyscribe_admin::comments::{
    CommentArgs, CommentEditSite, CommentQuery, CommentsSite, MODERATED, comment_edit,
    comment_order, edit_comments,
};
use hyscribe_admin::dashboard::{
    CommentCounts, DashboardSite, ExtWidget, RecentComment, comment_status, dashboard,
};
use hyscribe_admin::editor::NewPostArgs;
use hyscribe_admin::editor::page::preload_paths;
use hyscribe_admin::login::{READ_ONLY, Site as LoginSite};
use hyscribe_admin::media::{
    AttachmentArgs, LibraryArgs, MediaSite, NewArgs, attachment_edit, media_new, upload,
};
use hyscribe_admin::menu::MenuUser;
use hyscribe_admin::nav_menus::MenusSite;
use hyscribe_admin::own_taxonomies::TaxonomyScreen;
use hyscribe_admin::own_types::{OwnTaxonomy, OwnType};
use hyscribe_admin::page::{
    PageSite, REMOVABLE, Request, query_strings, removable_query_args, without_removable,
};
use hyscribe_admin::plugins::{Args as PluginArgs, Plugin, plugins};
use hyscribe_admin::posts::{
    Answer, BULK, ListArgs, PostType, PostsSite, ScreenQuery, Screened, edit, kept_ids, sorted_ids,
};
use hyscribe_admin::profile::{
    EditArgs, ProfileSite, Refusal as ProfileRefusal, profile, user_edit,
};
use hyscribe_admin::settings::{SettingsSite, general, reading, writing};
use hyscribe_admin::settings_more;
use hyscribe_admin::site_health::{EnvFile, Environment, HealthSite, Install, info, status};
use hyscribe_admin::terms::{
    Taxonomy as Terms, TermArgs, TermEditArgs, TermsSite, edit_tags, term_edit,
};
use hyscribe_admin::tools::{self, Requests, RequestsArgs, ToolsSite, privacy_requests};
use hyscribe_admin::users::{
    DeleteArgs, ListedUser, UserArgs, UserQuery, UsersSite, delete_users, user_order, users,
};
use hyscribe_admin::widgets::{WidgetsSite, blocks_screen, classic_screen, widgets};
use hyscribe_auth::caps::{CapPost, CapabilityData, User as Capabilities, roles_with};
use hyscribe_db::{CommentFilter, StatusOrder, StatusQuery, UserFilter};
use hyscribe_model::{Post, PostQuery, Term, TermOrder, TermQuery, User};
use hyscribe_phpser::{
    Key, Value, addslashes, is_empty_string, json_encode, lookup, parse_str, stripslashes,
    urlencode,
};
use hyscribe_render::comment_author_of;
use hyscribe_render::date::Zone;
use hyscribe_render::formatting::sanitize_title;
use hyscribe_render::global::{Global, publishing};
use hyscribe_render::permalinks::{self, home_path};
use hyscribe_render::post::password_required_in_admin;
use hyscribe_render::site::{Archive, Site as RenderSite, Taxonomy};
use tokio::runtime::Handle;

use crate::login::{
    LoginReads, Names, PATH, cookie, cookies, is_ssl, joined, nocache, renewed_cookies, response,
    switching,
};
use crate::redirect::wp_sanitize_redirect;
use crate::{Site, now};

mod classic_ajax;
pub(crate) mod customize;
mod delete;
pub(crate) mod export;
mod install;
pub(crate) mod media;
mod nav_menus;
mod permissions;
mod privacy;
pub(crate) mod saves;
pub(crate) mod toolbar;
mod upgrade;
mod uploads;
mod views;

pub(crate) use install::takes_package;
pub(crate) use upgrade::next_load;

/// Whether `path` is an hs-admin screen: its files have an extension and
/// are served, or missing, as Apache serves `wp-admin`'s.
pub(crate) fn is_admin(path: &str) -> bool {
    let screen = path
        .rsplit('/')
        .next()
        .is_none_or(|name| !name.contains('.'));
    (path == "/hs-admin" || path.starts_with("/hs-admin/")) && screen
}

/// Whether a POST to `uri` may be one to an extension's admin page: an admin
/// screen asked with a `page`, whose multipart body its `$_POST` and `$_FILES`
/// are read from.
pub(crate) fn takes_page_form(uri: &Uri) -> bool {
    let route = hyscribe_phpser::parse_str(uri.query().unwrap_or_default().as_bytes());
    is_admin(uri.path())
        && route
            .get_str("page")
            .and_then(Value::as_bytes)
            .is_some_and(|page| !page.is_empty())
}

/// The answer to a request for an admin screen, a POST or not, from the
/// connection's `peer`; `form` is `$_POST`, `None` for a body only PHP
/// reads, and `files` `$_FILES`. `held` is the `$_FILES` and the files that
/// arrived of a multipart POST to an extension's page.
pub(crate) async fn respond(
    site: &Arc<Site>,
    uri: Uri,
    headers: HeaderMap,
    (post, peer): (bool, Option<std::net::IpAddr>),
    (form, files, held): (Option<Value>, crate::uploads::Files, Held),
) -> Response {
    let site = Arc::clone(site);
    let (now, handle) = (now(), Handle::current());
    // `$_SERVER['REQUEST_URI']` has the site's folder, which `uri` lacks.
    let siteurl = site.option("siteurl");
    let folder = home_path(&siteurl).trim_end_matches('/');
    let request_uri = format!(
        "{folder}{}",
        uri.path_and_query().map_or("", |p| p.as_str())
    );
    joined(
        tokio::task::spawn_blocking(hyscribe_model::hooks::carry(move || {
            let ip = crate::comment_post::client_addr(&site, &headers, peer);
            let asked = Asking {
                uri: &uri,
                request_uri: &request_uri,
                headers: &headers,
                post,
                form: form.as_ref(),
                files: &files,
                held: &held,
                ip,
            };
            answer(&site, &asked, now, handle)
        }))
        .await,
    )
}

/// The `$_FILES` of a multipart POST to an extension's page, and the bytes
/// of the files that arrived.
pub(crate) type Held = Option<(Value, crate::extensions::Uploads)>;

/// An admin request as read.
struct Asking<'a> {
    /// The path below the site's folder and the query: what routes.
    uri: &'a Uri,
    /// `$_SERVER['REQUEST_URI']`: `uri` under the site's folder.
    request_uri: &'a str,
    headers: &'a HeaderMap,
    post: bool,
    form: Option<&'a Value>,
    /// `$_FILES`, by field.
    files: &'a [(Vec<u8>, crate::uploads::Sent)],
    /// `$_FILES` and the files that arrived, of a multipart POST to an
    /// extension's page, which the extensions read.
    held: &'a Held,
    /// `$_SERVER['REMOTE_ADDR']`.
    ip: Vec<u8>,
}

/// `entries` of `$_GET` or `$_POST`.
fn entries(value: Option<&Value>) -> &[(Key, Value)] {
    value.and_then(Value::as_array).unwrap_or_default()
}

/// The answer to a refused action.
fn refused(public: bool, refusal: Refusal) -> Response {
    let status = StatusCode::from_u16(refusal.status).unwrap_or(StatusCode::FORBIDDEN);
    if status == StatusCode::NOT_IMPLEMENTED {
        return not_ported();
    }
    let (kind, body) = match refusal.body {
        Body::Page(title, message) => {
            let page = hyscribe_admin::die::page(public, title, &message);
            return response(status, screen_headers(), page);
        }
        Body::Text(text) => ("text/html; charset=UTF-8", text.into_bytes()),
        Body::Json(json) => (JSON, json.as_bytes().to_vec()),
    };
    ajax_text(status, kind, body)
}

/// An answer as `admin-ajax.php` sends it, of the type `kind`.
fn ajax_text(status: StatusCode, kind: &str, body: Vec<u8>) -> Response {
    response(status, ajax_headers(kind), body)
}

/// The headers `admin-ajax.php` sends before any action.
fn ajax_headers(kind: &str) -> Vec<(header::HeaderName, String)> {
    let mut headers = nocache();
    headers.push((header::CONTENT_TYPE, kind.to_string()));
    headers.push((header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()));
    headers.push((
        header::HeaderName::from_static("x-robots-tag"),
        "noindex".to_string(),
    ));
    headers
}

/// `501`, for what is not ported.
fn not_ported() -> Response {
    response(StatusCode::NOT_IMPLEMENTED, nocache(), Vec::new())
}

/// A `302` to `location`, as `wp_redirect()` sends it, naming hs-admin's
/// screens without `.php` (ADR 0008).
fn redirect(headers: Vec<(header::HeaderName, String)>, location: &[u8]) -> Response {
    redirect_with(StatusCode::FOUND, headers, location)
}

/// [`redirect`] with the `status` `wp_redirect( $location, $status )` is given.
fn redirect_with(
    status: StatusCode,
    headers: Vec<(header::HeaderName, String)>,
    location: &[u8],
) -> Response {
    response(status, redirecting(headers, location), Vec::new())
}

/// `headers` with those `wp_redirect( $location )` sends.
fn redirecting(
    mut headers: Vec<(header::HeaderName, String)>,
    location: &[u8],
) -> Vec<(header::HeaderName, String)> {
    let location = wp_sanitize_redirect(location);
    let location = hyscribe_admin::menu::clean_links(&String::from_utf8_lossy(&location));
    headers.push(crate::redirect_by());
    headers.push((header::LOCATION, location));
    headers
}

/// A logged in user's answer: over HTTPS if their `use_ssl` asks for it.
fn admitted(https: bool, use_ssl: bool, here: &[u8], serve: impl FnOnce() -> Response) -> Response {
    if !https && use_ssl {
        redirect(nocache(), &[&b"https://"[..], here].concat())
    } else {
        serve()
    }
}

/// A logged in user in the admin, on a blocking thread.
pub(crate) struct Admin<'a> {
    reads: &'a LoginReads<'a>,
    site: &'a Site,
    caps: Capabilities,
    user: hyscribe_model::User,
    /// The posts read, each once, as WordPress's object cache keeps them.
    posts: RefCell<HashMap<u64, Option<hyscribe_model::Post>>>,
    comment_counts: OnceCell<CommentCounts>,
    /// The held comments of each listed post, read with the list.
    pending: RefCell<HashMap<u64, u64>>,
    /// The user's `wp-settings-{ID}` cookie, if sent.
    settings: Option<String>,
    /// The `Referer` header, if sent.
    referer: Option<String>,
    /// `$_SERVER['REQUEST_URI']`, slashed.
    uri: String,
    /// The comments of each post, of every status, as paged comment links
    /// read them.
    post_comments: RefCell<HashMap<u64, Vec<(hyscribe_model::Comment, String)>>>,
    /// The Quick Draft form's auto-draft this view wrote, if it did.
    draft: Option<u64>,
    /// The block editor's post and global styles post this view wrote its
    /// edit lock and first view for, and the lock.
    edited: Option<(u64, u64, String)>,
    /// The post the classic editor's view opens on.
    classic: Option<hyscribe_model::Post>,
    /// The theme's global styles post the site editor's view wrote or found.
    styles: Option<u64>,
    /// The sidebars this view of the Widgets screen stored.
    widgets: Option<Vec<(Key, Value)>>,
    /// `show_welcome_panel` as this view's `?welcome=` saves it.
    welcome: Option<Vec<u8>>,
    /// The mails of the action, sent once it commits (ADR 0016).
    outbox: crate::mail::Outbox,
    /// `$GLOBALS['login_grace_period']`: the auth cookie expired within
    /// its grace.
    grace: bool,
    /// The files an action deletes once it is committed.
    files: RefCell<Vec<(Vec<u8>, Vec<u8>)>>,
    /// The files an action wrote, deleted unless it is committed.
    written: RefCell<Vec<String>>,
    /// The extensions whose database accounts an action made, dropped
    /// unless it is committed (ADR 0025).
    made: RefCell<Vec<String>>,
    /// The site, shared with what outlives the request's thread: the body
    /// of an export download. Set for a request the router answers.
    shared: Option<Arc<Site>>,
    /// The user form whose save was refused, shown again with its errors.
    again: Option<Again>,
    /// What "Use This Page" saved, which the Privacy screen is shown with.
    privacy: Option<hyscribe_admin::settings::PrivacySaved>,
    /// The list and notices after a personal data form or row action.
    requests: Option<RequestsArgs>,
    /// Whether the profile form of the user a save is for can be shown again,
    /// read before the save runs.
    form_shown: bool,
}

/// A refused save of Add User, Edit User or the profile, which PHP answers
/// with the form again: the errors, and the request's `$_POST`, `user_id`
/// and `wp_http_referer`, which the form reads back.
struct Again {
    messages: Vec<String>,
    post: Vec<(Key, Value)>,
    user_id: Option<String>,
    referer: Option<String>,
}

impl<'a> Admin<'a> {
    pub(crate) fn new(
        reads: &'a LoginReads<'a>,
        site: &'a Site,
        user: hyscribe_model::User,
    ) -> Admin<'a> {
        let admin = Admin::reading(reads, site, user);
        if let Some(running) = &site.running {
            let list_users = admin.caps.has_cap(reads, "list_users", &[]);
            running.viewer.log_in(admin.user.id, list_users);
            running.viewer.session(reads.session_token());
            // As `admin.php`, `admin-ajax.php` and `admin-post.php` fire it.
            tokio::task::block_in_place(|| running.request.action("admin_init", &[]));
        }
        admin
    }

    /// The user and what they may do, as the admin reads them, without
    /// logging them in for the extensions.
    pub(crate) fn reading(
        reads: &'a LoginReads<'a>,
        site: &'a Site,
        user: hyscribe_model::User,
    ) -> Admin<'a> {
        let caps = Capabilities::load(reads, site.db.prefix(), user.id);
        Admin {
            caps,
            reads,
            site,
            user,
            posts: RefCell::default(),
            comment_counts: OnceCell::new(),
            pending: RefCell::default(),
            settings: None,
            referer: None,
            uri: String::new(),
            post_comments: RefCell::default(),
            draft: None,
            edited: None,
            classic: None,
            styles: None,
            widgets: None,
            welcome: None,
            grace: false,
            outbox: crate::mail::Outbox::new(Arc::clone(&site.mailer)),
            files: RefCell::default(),
            written: RefCell::default(),
            made: RefCell::default(),
            shared: None,
            again: None,
            privacy: None,
            requests: None,
            form_shown: true,
        }
    }

    /// Each user's `{prefix}capabilities`, by user ID.
    fn capabilities(&self) -> Vec<(u64, Vec<u8>)> {
        let key = format!("{}capabilities", self.site.db.prefix());
        self.reads.reads.wait(self.site.db.users_meta(&key))
    }

    /// A comment with what its rows show, `post` the one it is read with.
    fn comment_row(
        &self,
        comment: hyscribe_model::Comment,
        approved: &str,
        post: Option<hyscribe_model::Post>,
    ) -> RecentComment {
        let permalink = post
            .as_ref()
            .map(|post| self.permalink(post))
            .unwrap_or_default();
        let link = self.comment_link(&comment, post.as_ref().map(|_| permalink.as_str()));
        RecentComment {
            link,
            permalink,
            status: comment_status(approved),
            user: (comment.user_id != 0)
                .then(|| self.reads.reads.wait(self.site.db.user(comment.user_id)))
                .flatten(),
            can_edit: self.comment_editable(post.as_ref()),
            post: post.filter(|_| comment.post_id != 0),
            comment,
        }
    }

    /// `get_comment_link()` of `comment` on the post at `permalink`; only a
    /// site that pages comments reads the post's comments.
    fn comment_link(&self, comment: &hyscribe_model::Comment, permalink: Option<&str>) -> String {
        let option = |name: &str| self.site.raw_option(name).to_vec();
        let paged = !hyscribe_phpser::is_empty_string(&option("page_comments"));
        let mut cache = self.post_comments.borrow_mut();
        let all = cache.entry(comment.post_id).or_insert_with(|| {
            let filter = CommentFilter {
                approved: &["0", "1", "spam", "trash", "post-trashed"],
                user: None,
                types: &[],
                search: None,
                post: comment.post_id,
            };
            let read = self.site.db.list_comments(&filter, &[], u32::MAX, 0);
            if paged {
                self.reads.reads.wait(read)
            } else {
                Vec::new()
            }
        });
        let all: Vec<_> = all
            .iter()
            .map(|(c, approved)| (c, approved.as_str()))
            .collect();
        hyscribe_admin::comments::comment_link(
            &option,
            permalink,
            &self.uri,
            &all,
            comment,
            self.user.id,
        )
    }

    /// `post` as its link reads it: a private one the user may read links as
    /// a published one does.
    fn readable<'p>(&self, post: &'p hyscribe_model::Post) -> Cow<'p, hyscribe_model::Post> {
        if post.status != "private" || !self.can_for("read_post", post.id) {
            return Cow::Borrowed(post);
        }
        let mut post = post.clone();
        post.status = "publish".into();
        Cow::Owned(post)
    }

    /// `edit_comment` of a comment on `post`: `edit_posts` without one.
    fn comment_editable(&self, post: Option<&hyscribe_model::Post>) -> bool {
        post.map_or_else(
            || self.can("edit_posts"),
            |post| self.can_for("edit_post", post.id),
        )
    }

    fn full_post(&self, id: u64) -> Option<hyscribe_model::Post> {
        if let Some(post) = self.posts.borrow().get(&id) {
            return post.clone();
        }
        let post = self.reads.reads.wait(self.site.db.post(id));
        self.posts.borrow_mut().insert(id, post.clone());
        post
    }

    fn posts(
        &self,
        status: &str,
        author: Option<u64>,
        order: StatusOrder,
        limit: u32,
    ) -> Vec<hyscribe_model::Post> {
        let query = StatusQuery {
            status,
            author,
            order,
            limit,
        };
        self.reads.reads.wait(self.site.db.posts_by_status(&query))
    }
}

/// The admin's capability checks, with the posts and comments they name.
impl CapabilityData for Admin<'_> {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        CapabilityData::option(self.reads, name)
    }
    fn user_meta(&self, user_id: u64, key: &str) -> Option<Vec<u8>> {
        self.reads.user_meta(user_id, key)
    }
    fn user_exists(&self, user_id: u64) -> bool {
        self.reads.user_exists(user_id)
            || self.reads.reads.wait(self.site.db.user(user_id)).is_some()
    }
    fn post(&self, id: u64) -> Option<CapPost> {
        self.full_post(id).map(|post| CapPost {
            id: post.id,
            author: post.author,
            status: post.status,
            post_type: post.post_type,
            parent: post.parent,
        })
    }
    fn post_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        let primed = self.reads.reads.primed_meta(id, key);
        primed.unwrap_or_else(|| self.reads.reads.wait(self.site.db.post_meta(id, key)))
    }
    fn comment_post(&self, id: u64) -> Option<u64> {
        let comment = self.reads.reads.wait(self.site.db.any_comment(id));
        comment.map(|comment| comment.post_id)
    }
    fn term_taxonomy(&self, id: u64) -> Option<String> {
        self.reads.reads.wait(self.site.db.term_taxonomy(id))
    }
    fn constant(&self, name: &str) -> bool {
        self.reads.constant(name)
    }
}

impl ActionSite for Admin<'_> {
    fn current_user_can(&self, cap: &str, args: &[Value]) -> bool {
        self.caps.has_cap(self, cap, args)
    }
    fn verify_nonce(&self, nonce: &[u8], action: &str) -> bool {
        self.reads.verify_nonce(nonce, action)
    }
    fn validate_redirect(&self, location: &[u8]) -> Vec<u8> {
        ProfileSite::validate_redirect(self, location, "")
    }
    fn comment_approved(&self, id: u64) -> Option<Vec<u8>> {
        CommentsSite::comment_approved(self, id).map(String::into_bytes)
    }
    fn user_roles(&self) -> Option<Vec<u8>> {
        UsersSite::user_roles(self)
    }
    fn lock_holder(&self, post: u64) -> Option<String> {
        // The checks ask only about a post they found.
        let post = PostsSite::post(self, post).unwrap_or_default();
        let holder = hyscribe_admin::posts::lock_holder(self, &post)?;
        Some(String::from_utf8_lossy(&holder.display_name).into_owned())
    }
    fn user_option(&self, name: &str) -> Option<Vec<u8>> {
        PageSite::user_option(self, name)
    }
    fn classic_widgets_screen(&self) -> bool {
        classic_screen(self)
    }
    fn stylesheet(&self) -> String {
        let stylesheet = self.reads.reads.option("stylesheet").unwrap_or_default();
        String::from_utf8_lossy(&stylesheet).into_owned()
    }
    fn changeset(&self, uuid: &str) -> Option<(u64, String)> {
        self.reads.reads.wait(self.site.db.changeset(uuid))
    }
    fn registered_types(&self) -> Vec<OwnType> {
        MenuUser::own_types(self)
    }
    fn autosave(&self, id: u64) -> bool {
        PostsSite::post(self, id).is_some_and(|post| hyscribe_admin::revisions::is_autosave(&post))
    }
    fn adopted_changeset(&self) -> Option<String> {
        customize::env::Changesets::adoptable_changeset(self)
    }
    fn revisions_enabled(&self, id: u64, supported: bool) -> bool {
        PostsSite::post(self, id).is_some_and(|post| {
            let handed = || hyscribe_admin::posts::hook_post(&post);
            hyscribe_model::hooks::revisions_enabled(&post.post_type, supported, handed)
        })
    }
    fn registered_settings(&self) -> Vec<(String, String)> {
        let running = self.site.running.as_ref();
        let settings = running.map(|running| running.request.settings());
        let settings = settings.unwrap_or_default().into_iter();
        settings
            .map(|setting| (setting.group, setting.option))
            .collect()
    }
}

/// The post types the extensions registered, as hs-admin shows them.
pub(crate) fn own_types(site: &Site) -> Vec<OwnType> {
    let Some(running) = site.running.as_ref() else {
        return Vec::new();
    };
    let taxonomies = running.request.taxonomies();
    let types = running.request.post_types().into_iter();
    types
        .map(|(name, args)| {
            let own = taxonomies
                .iter()
                .filter(|taxonomy| taxonomy.object_types.contains(&name))
                .map(|taxonomy| OwnTaxonomy::registered(&taxonomy.name, &taxonomy.args))
                .collect();
            OwnType::registered(&name, &args, own)
        })
        .collect()
}

/// The taxonomies the extensions registered, as hs-admin shows them.
pub(crate) fn own_taxonomies(site: &Site) -> Vec<TaxonomyScreen> {
    let running = site.running.iter();
    let registered = running.flat_map(|running| running.request.taxonomies());
    registered
        .map(|own| TaxonomyScreen::registered(&own.name, &own.object_types, &own.args))
        .collect()
}

impl MenuUser for Admin<'_> {
    /// A capability of an extension's page may name several, joined by `|`:
    /// any one shows the page.
    fn can(&self, cap: &str) -> bool {
        let has = |cap: &str| self.caps.has_cap(self, cap, &[]);
        cap.split('|').any(has)
    }
    fn own_types(&self) -> Vec<OwnType> {
        own_types(self.site)
    }
    fn own_taxonomies(&self) -> Vec<TaxonomyScreen> {
        own_taxonomies(self.site)
    }
    fn classic_widgets(&self) -> bool {
        classic_screen(self)
    }
    fn classic_menus(&self) -> bool {
        hyscribe_admin::nav_menus::supported(self)
    }
    fn classic_editor(&self) -> Option<&'static str> {
        hyscribe_admin::site_editor::classic_file(hyscribe_admin::page::PageSite::active_theme(
            self,
        ))
    }
    fn theme_supports(&self, feature: &str) -> bool {
        WidgetsSite::supports(self, feature)
    }
    fn customizes(&self) -> bool {
        let running = self.site.running.as_ref();
        running.is_some_and(|running| running.request.attached("customize_register"))
    }
    fn moderated_comments(&self) -> u64 {
        DashboardSite::comment_counts(self).moderated
    }
    /// `get_transient()` without its timeout: the transients read here
    /// never expire.
    fn transient(&self, name: &str) -> Option<Vec<u8>> {
        self.reads.reads.option(&format!("_transient_{name}"))
    }
    fn plugin_pages(&self) -> Vec<hyscribe_admin::menu::PluginPage> {
        let running = self.site.running.as_ref();
        let pages = running
            .map(|running| running.request.pages())
            .unwrap_or_default();
        pages
            .into_iter()
            .map(|(_, page)| plugin_page(page))
            .collect()
    }
    fn hidden_items(&self) -> Vec<(String, String)> {
        let running = self.site.running.as_ref();
        running
            .map(|running| running.request.hidden_items())
            .unwrap_or_default()
    }
}

/// The `featuredImageId` of the media settings: the post's thumbnail, `-1`
/// for none (PHP's empty: no meta, `""` or `"0"`).
fn featured_image(thumbnail: Option<Vec<u8>>) -> Value {
    thumbnail
        .filter(|id| !Value::String(id.clone()).is_empty())
        .map_or(Value::Int(-1), Value::String)
}

/// WordPress keeps no owner in the settings transient. Remember the
/// registrants for its lifetime without changing PHP's rows or URL.
#[derive(Debug)]
pub(crate) struct SettingsReturn {
    user: u64,
    until: i64,
    group: Vec<u8>,
    owners: Vec<String>,
    errors: Vec<Value>,
}

impl SettingsReturn {
    fn owns(&self, user: u64, request: &hyscribe_ext::Request, ext: usize) -> bool {
        let current = request.group_owners(&self.group);
        self.user == user
            && self
                .owners
                .iter()
                .any(|owner| current.contains(owner) && request.index(owner) == Some(ext))
    }

    /// A later save may have replaced the shared transient.
    fn matches(&self, errors: &[(Key, Value)]) -> bool {
        self.errors.iter().eq(errors.iter().map(|(_, error)| error))
    }
}

/// The `page` an extension's admin page is asked with, beside any other
/// argument its callbacks read from `$_GET`.
fn page_argument(get: &Value) -> Option<&str> {
    let page = get.get_str("page").and_then(Value::as_bytes)?;
    std::str::from_utf8(page).ok()
}

/// PHP's refusal of the admin page `slug` that nothing registered under
/// `screen`; `None` for the old Header and Background screens of a theme that
/// has them, which are not ported, and for a file no menu page goes through.
fn unregistered(admin: &Admin, screen: &str, slug: &str) -> Option<Response> {
    let parents = [
        "admin",
        "themes",
        "plugins",
        "users",
        "tools",
        "options-general",
        "edit",
        "upload",
        "edit-comments",
        "index",
    ];
    let old = ["custom-header", "custom-background"];
    let known = screen == "themes" && old.contains(&slug) && admin.supports(slug);
    let missing = parents.contains(&screen) && !slug.is_empty() && !known;
    let message = "The requested page does not exist.";
    missing.then(|| served(admin, Answer::Missing(message)))
}

/// The files of `wp-admin` that only redirect or refuse on a single site.
fn plain_screen(admin: &Admin, screen: &str) -> Option<Response> {
    let to = |path| Answer::Redirect(Urls::admin_url(admin, path));
    let answer = match screen {
        "media" => to("upload.php?error=deprecated"),
        "moderation" => to("edit-comments.php?comment_status=moderated"),
        "my-sites" | "ms-delete-site" => Answer::Died("Multisite support is not enabled."),
        _ => return None,
    };
    Some(served(admin, answer))
}

/// An active extension's admin page asked with a `page` under
/// `screen` (`admin`, or a core menu's file), as `admin.php` serves it:
/// the access check first, then its callback if it is on the page's hook
/// for the user; a page no active extension has as [`unregistered`] says.
fn extension_screen(
    admin: &Admin,
    screen: &str,
    query: &str,
    request: &Request,
) -> Option<Response> {
    use hyscribe_admin::extension_page::{extension_page, settings_fields};
    use hyscribe_admin::menu::{Look, Screen, admin_menu, admin_page_exists, plugin_page_hook};
    let get = parse_str(query.as_bytes());
    let running = admin.site.running.as_ref();
    let slug = page_argument(&get)?;
    let found = running.and_then(|running| {
        let (ext, page) = running.request.registered_page(slug)?;
        Some((running, ext, page))
    });
    let Some((running, ext, page)) = found else {
        return unregistered(admin, screen, slug);
    };
    let pagenow = format!("{screen}.php");
    // `admin.php` sets `$typenow` from a `post_type` that exists, as under
    // the menu of an extension's post type; any other page is found by its
    // slug alone.
    let kind = get.get_str("post_type").and_then(Value::as_bytes);
    let kind = kind.and_then(|kind| std::str::from_utf8(kind).ok());
    let typenow = kind.filter(|kind| hyscribe_admin::actions::post_type_known(admin, kind));
    let asked = Screen {
        pagenow: &pagenow,
        typenow: typenow.unwrap_or_default(),
        taxonomy: "",
        parent_file: None,
        submenu_file: None,
        plugin_page: Some(slug),
    };
    // `wp_admin_page_exists()`, before the access check.
    if !admin_page_exists(admin, &asked) {
        let missing = Answer::Missing("The requested page does not exist.");
        return Some(served(admin, missing));
    }
    if admin_menu(admin, &asked, Look::Block, "").is_none() {
        return Some(served(admin, Answer::from_page(None)));
    }
    // A top level page asked under a menu the user may reach, without its
    // capability: no callback is on its hook.
    // `$the_parent`: the file, with the type under the menu of a post type.
    let the_parent = match typenow {
        Some(kind) => format!("{pagenow}?post_type={kind}"),
        None => pagenow.clone(),
    };
    let Some(hook) = plugin_page_hook(admin, &the_parent, slug) else {
        let message = format!("Cannot load {slug}.");
        return Some(died(admin, StatusCode::INTERNAL_SERVER_ERROR, &message));
    };
    // Only the plugin whose group this user just saved reads its notices.
    let saved = crate::extensions::lock(&admin.site.settings_return).clone();
    let saved = saved.filter(|saved| {
        admin.reads.now <= saved.until && saved.owns(admin.user.id, &running.request, ext)
    });
    if let Some(saved) = saved {
        let errors = hyscribe_admin::settings::saved_errors(admin, request.uri);
        if saved.matches(&errors) {
            running.request.returned_errors(ext, &saved.errors);
        }
    }
    running.request.loading_page(ext);
    let given = running.superglobals.request();
    let asked = Asked {
        get: entries(Some(&given)),
        post: &[],
        referer: None,
        uri: b"",
        home: "",
        user: admin.user.id,
        now: 0,
        ip: b"",
        agent: b"",
        form: None,
    };
    set_current_screen(admin, &running.request, &hook, &asked);
    if let Some(answered) = loaded(admin, &running.request, &format!("load-{hook}")) {
        return Some(answered);
    }
    let groups = running
        .request
        .settings()
        .into_iter()
        .map(|setting| setting.group);
    let fields = groups.map(|group| {
        let fields = settings_fields(admin, &group, request.uri);
        (group, fields.into_bytes())
    });
    running.fields.set(fields.collect());
    let callback = || {
        let printed = running.request.page(ext, slug);
        printed.ok_or_else(|| crate::CRITICAL_MAILED.to_string())
    };
    // `admin-header.php` requires `options-head.php` under Settings.
    let head = match page.parent.as_deref() {
        Some("options-general.php") => {
            hyscribe_admin::settings::options_head(admin, "", request.uri)
        }
        _ => String::new(),
    };
    let titles = (
        page.page_title.as_str(),
        head.as_str(),
        &callback as &dyn Fn() -> Result<Vec<u8>, String>,
    );
    let (tabs, sidebar) = running.request.help();
    let tabs: Vec<hyscribe_admin::page::HelpTab> = tabs
        .iter()
        .map(|tab| hyscribe_admin::page::HelpTab {
            id: &tab.id,
            title: &tab.title,
            content: &tab.content,
        })
        .collect();
    let help = (tabs.as_slice(), sidebar.as_str());
    let page = extension_page(
        admin,
        (&pagenow, typenow.unwrap_or_default(), slug, &hook),
        titles,
        help,
        request,
    );
    Some(served(admin, Answer::from_page(page)))
}

/// An extension's admin page asked by `POST`, as `admin.php` serves it: its
/// `load-{$page_hook}` action reads the form, then the page prints; none for
/// any other screen, which only an action of its own takes a POST to.
fn posted(
    admin: &Admin,
    path: &str,
    request_uri: &str,
    (url, origin, browser): (&str, &str, &Browser),
) -> Option<Response> {
    let screen = path.strip_prefix("/hs-admin/").unwrap_or_default();
    let canonical = saves::text(&without_removable(url.as_bytes()));
    let raw = String::from_utf8_lossy(&stripslashes(request_uri.as_bytes())).into_owned();
    let query = raw.split_once('?').map_or("", |(_, query)| query);
    let request = Request {
        canonical: &canonical,
        origin,
        uri: request_uri,
        browser,
    };
    extension_screen(admin, screen, query, &request)
}

/// `do_action( "admin_action_{$action}" )` of an extension (SDK 0.10), which
/// `admin.php` fires for who may open the screen, before the screen's own
/// actions: its `wp_die()` or `wp_safe_redirect()`, the blank page
/// `admin.php` ends with, or `None` where the screen goes on. Core's own
/// actions stay core's.
fn extension_action(admin: &Admin, screen: &str, asked: &Asked) -> Option<Response> {
    use hyscribe_admin::menu::{Look, Screen, admin_menu};
    let running = admin.site.running.as_ref()?;
    let action = asked.request("action").and_then(Value::as_bytes)?;
    let action = &*String::from_utf8_lossy(action);
    let hook = format!("admin_action_{action}");
    let lists = screen == "edit";
    if !(lists || screen == "admin")
        || asked.get("page").is_some()
        || lists && hyscribe_admin::actions::core_list_action(action)
        || !running.request.attached(&hook)
    {
        return None;
    }
    let kind = asked.request("post_type").and_then(Value::as_bytes);
    let kind = kind.and_then(|kind| std::str::from_utf8(kind).ok());
    let kind = kind.filter(|kind| hyscribe_admin::actions::post_type_known(admin, kind));
    let opened = Screen {
        pagenow: &format!("{screen}.php"),
        typenow: kind.unwrap_or_default(),
        taxonomy: "",
        parent_file: None,
        submenu_file: None,
        plugin_page: None,
    };
    if admin_menu(admin, &opened, Look::Block, "").is_none() {
        return Some(served(admin, Answer::from_page(None)));
    }
    let answered = loaded(admin, &running.request, &hook);
    let blank = || response(StatusCode::OK, screen_headers(), Vec::new());
    answered.or_else(|| (!lists).then(blank))
}

/// An action before an extension's page prints (`load-{$page_hook}`, SDK
/// 0.8), or its own (`admin_action_{$action}`): its `wp_die()` or
/// `wp_safe_redirect()` ends the request there.
fn loaded(admin: &Admin, request: &hyscribe_ext::Request, action: &str) -> Option<Response> {
    tokio::task::block_in_place(|| request.action(action, &[]));
    answered(admin, request.answer()?)
}

/// The screens no extension's `admin_init` keeps the user from who may turn
/// that extension off there, each with the capability it asks.
const KEPT_OPEN: [(&str, &str); 4] = [
    ("plugins", "activate_plugins"),
    ("plugin-permissions", "activate_plugins"),
    ("themes", "switch_themes"),
    ("theme-permissions", "switch_themes"),
];

/// What an extension's `admin_init` ends the request for the screen `name`
/// with, as a plugin keeps customers out of the dashboard; `None` where the
/// menu turns the user away first, as `admin.php` does, and on a screen of
/// [`KEPT_OPEN`].
fn initialised(admin: &Admin, name: &str, asked: &Asked) -> Option<Response> {
    let answer = admin.site.running.as_ref()?.request.answer()?;
    if kept_open(admin, name) || !may_open(admin, name, asked) {
        return None;
    }
    answered(admin, answer)
}

/// Whether `name` is a screen of [`KEPT_OPEN`] for the user.
fn kept_open(admin: &Admin, name: &str) -> bool {
    KEPT_OPEN
        .iter()
        .any(|(screen, cap)| *screen == name && admin.can(cap))
}

/// `$pagenow` of the screen `name`, the dashboard's when it is empty.
fn page_file(name: &str) -> String {
    format!("{}.php", if name.is_empty() { "index" } else { name })
}

/// Whether the menu lets the user in to the screen `name`, as `admin.php`
/// checks before `admin_init`.
fn may_open(admin: &Admin, name: &str, asked: &Asked) -> bool {
    use hyscribe_admin::menu::{Look, Screen, admin_menu};
    let text = |name| asked.request(name).and_then(Value::as_bytes);
    let text = |name| text(name).and_then(|kind| std::str::from_utf8(kind).ok());
    let kind =
        text("post_type").filter(|kind| hyscribe_admin::actions::post_type_known(admin, kind));
    let page = asked.get("page").and_then(Value::as_bytes);
    let page = page.map(String::from_utf8_lossy);
    let opened = Screen {
        pagenow: &page_file(name),
        typenow: kind.unwrap_or_default(),
        taxonomy: text("taxonomy").unwrap_or_default(),
        parent_file: None,
        submenu_file: None,
        plugin_page: page.as_deref(),
    };
    admin_menu(admin, &opened, Look::Block, "").is_some()
}

/// `set_current_screen()` of the screen whose `$hook_suffix` is `hook`: the
/// `$typenow` and `$taxnow` it leaves.
fn set_current_screen(
    admin: &Admin,
    request: &hyscribe_ext::Request,
    hook: &str,
    asked: &Asked,
) -> (String, String) {
    let screen = hyscribe_admin::current_screen::current_screen(admin, hook, asked);
    let now = (screen.post_type.clone(), screen.taxonomy.clone());
    request.set_screen(hyscribe_ext::CurrentScreen {
        id: screen.id,
        base: screen.base,
        action: screen.action.into(),
        post_type: screen.post_type,
        taxonomy: screen.taxonomy,
        is_block_editor: screen.is_block_editor,
    });
    now
}

/// The admin's addresses that are no screens, which load none.
const NO_SCREENS: [&str; 3] = ["admin-post", "load-scripts", "load-styles"];

/// `load-{$pagenow}` of one of core's screens, and the older names PHP fires
/// with it, once the menu let the user in: what an extension ends the
/// request with there. A screen of [`KEPT_OPEN`] opens all the same. An
/// extension's own page has its own action, and the Permalinks screen's save
/// fires it in its write.
fn screen_loaded(admin: &Admin, name: &str, asked: &Asked, post: bool) -> Option<Response> {
    let running = admin.site.running.as_ref()?;
    if asked.get("page").is_some() || NO_SCREENS.contains(&name) {
        return None;
    }
    let pagenow = page_file(name);
    let open = std::cell::LazyCell::new(|| may_open(admin, name, asked));
    // The editors' screens ask the block editor's filters.
    if ["post", "post-new"].contains(&name) && !*open {
        return None;
    }
    let (kind, taxonomy) = set_current_screen(admin, &running.request, &pagenow, asked);
    let older = match name {
        "post-new" if kind == "page" => Some("load-page-new.php"),
        "post" if kind == "page" => Some("load-page.php"),
        "edit-tags" if taxonomy == "category" => Some("load-categories.php"),
        "term" => Some("load-edit-tags.php"),
        _ => None,
    };
    let hooks = [Some(format!("load-{pagenow}")), older.map(String::from)];
    let mut hooks = hooks
        .iter()
        .flatten()
        .filter(|hook| running.request.attached(hook))
        .peekable();
    let saves = post && name == "options-permalink";
    if saves || hooks.peek().is_none() || !*open {
        return None;
    }
    let answer = hooks.find_map(|hook| {
        tokio::task::block_in_place(|| running.request.action(hook, &[]));
        running.request.answer()
    })?;
    match kept_open(admin, name) {
        true => None,
        false => answered(admin, answer),
    }
}

/// The response of an extension's `answer` to an admin request.
fn answered(admin: &Admin, answer: hyscribe_ext::Answer) -> Option<Response> {
    let hyscribe_ext::Answer::Died(message, title, status) = answer else {
        let file = matches!(
            answer,
            hyscribe_ext::Answer::File(..) | hyscribe_ext::Answer::Sent(..)
        );
        let mut sent = crate::front::response(admin.site, answer, nocache(), &HeaderMap::new());
        // A download or an answer from an admin page is never sniffed into a page.
        if let (true, Some(sent)) = (file, sent.as_mut()) {
            let nosniff = HeaderValue::from_static("nosniff");
            sent.headers_mut()
                .insert(header::X_CONTENT_TYPE_OPTIONS, nosniff);
        }
        return sent;
    };
    let title = match title.is_empty() {
        true => "HyScribe &rsaquo; Error",
        false => &title,
    };
    let body = hyscribe_admin::die::page(admin.reads.public(), title, &message);
    let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    Some(response(status, screen_headers(), body))
}

/// An extension's admin page as the menu adds it.
fn plugin_page(page: hyscribe_ext::AdminPage) -> hyscribe_admin::menu::PluginPage {
    hyscribe_admin::menu::PluginPage {
        parent: page.parent,
        page_title: page.page_title,
        menu_title: page.menu_title,
        capability: page.capability,
        slug: page.slug,
        icon: page.icon,
        position: page.position,
    }
}

impl BarSite for Admin<'_> {
    /// The items for this side of the site whose capability the user has,
    /// by the priority of the callback that adds them, then as added.
    fn extension_nodes(&self, front: bool) -> Vec<ExtNode> {
        let Some(running) = self.site.running.as_ref() else {
            return Vec::new();
        };
        let side = if front { "admin" } else { "front" };
        let nodes = running.request.bar_nodes();
        let mut shown: Vec<ExtNode> = nodes
            .into_iter()
            .map(|(_, node)| node)
            .filter(|node| node.screens != side && self.may(&node.capability))
            .map(|node| ExtNode {
                id: node.id,
                parent: node.parent,
                title: node.title,
                href: node.href,
                priority: node.priority,
                class: node.class,
            })
            .collect();
        shown.sort_by_key(|node| node.priority);
        shown
    }
    fn home_url(&self) -> String {
        LoginSite::home_url(self.reads)
    }
    fn admin_url(&self, path: &str) -> String {
        Urls::admin_url(self.reads, path)
    }
    fn blogname(&self) -> String {
        self.reads.name()
    }
    fn logout_url(&self) -> String {
        let nonce = LoginSite::nonce(self.reads, "log-out");
        self.reads
            .login_url(&format!("?action=logout&amp;_wpnonce={nonce}"))
    }
    fn switch_back(&self) -> Option<hyscribe_admin::admin_bar::SwitchBack> {
        self.reads.switch_back()
    }
    fn names(&self) -> (String, String) {
        let text = saves::text;
        (text(&self.user.display_name), text(&self.user.login))
    }
    fn avatar(&self, size: i64) -> String {
        let avatar =
            hyscribe_render::user_avatar(&|name| self.reads.reads.option(name), &self.user, size);
        String::from_utf8_lossy(&avatar).into_owned()
    }
    fn archive_link(&self, post_type: &str) -> Option<String> {
        let link = permalinks::post_type_archive_link(&self.reads.reads, post_type)?;
        Some(String::from_utf8_lossy(&link).into_owned())
    }
    fn site_icon(&self, size: i64) -> Option<Vec<u8>> {
        hyscribe_admin::media::site_icon_url(self, size)
    }
}

impl Urls for Admin<'_> {
    fn site_url(&self) -> String {
        self.reads.site_url()
    }
    fn admin_url(&self, path: &str) -> String {
        Urls::admin_url(self.reads, path)
    }
    fn fill(&self, text: &str) -> String {
        self.reads.fill(text)
    }
}

impl PageSite for Admin<'_> {
    fn own_editor(&self, kind: &str) -> Option<(String, bool)> {
        let own = MenuUser::own_types(self);
        let own = own.iter().find(|own| own.name == kind)?;
        let block =
            own.block_editor() && hyscribe_admin::editor::use_block_editor_for_post_type(kind);
        Some((own.cap("edit_posts"), block))
    }
    fn plugin_files(&self) -> Vec<String> {
        let (installed, _) = self.site.installed_plugins(self.reads.now);
        installed.into_iter().map(|plugin| plugin.file).collect()
    }
    fn entity_modules(&self) -> Vec<String> {
        crate::rest::entity_modules(self.reads, self.user.id)
    }
    fn additional_css(&self) -> Vec<u8> {
        hyscribe_render::head::wp_get_custom_css(&self.reads.reads, &self.site.option("stylesheet"))
    }
    fn extension_editor_styles(&self) -> Vec<(Vec<u8>, String)> {
        let url = self.reads.site_url();
        let running = self.site.running.as_ref();
        running.map_or_else(Vec::new, |running| running.theme.editor_styles(&url))
    }
    fn extension_block_styles(&self) -> (bool, Vec<(String, Value)>) {
        let running = self.site.running.as_ref();
        running.map_or_else(Default::default, |running| {
            running.theme.registered_block_styles()
        })
    }
    fn extension_assets(&self, assets: &mut hyscribe_admin::assets::Assets, styles: bool) {
        if let Some(running) = &self.site.running {
            running.theme.admin_assets(assets, styles);
        }
    }
    fn show_assets(&self, assets: &dyn Fn() -> hyscribe_admin::assets::Assets) {
        if let Some(running) = &self.site.running {
            running.theme.show_assets(assets());
        }
    }
    fn enqueue_block_types(&self) {
        let theme = self.site.running.as_ref().map(|running| &running.theme);
        for block in block_types() {
            let styles = [block.styles, block.editor_styles].concat();
            let scripts = [block.scripts, block.editor_scripts].concat();
            theme
                .into_iter()
                .for_each(|t| t.enqueue_all((&styles, &scripts, &[])));
        }
    }
    fn block_assets_phase(&self, running: bool) {
        if let Some(extensions) = &self.site.running {
            extensions.theme.set_block_assets(running);
            if !running {
                extensions.theme.enqueue_block_styles();
            }
        }
    }
    fn canvas_assets(&self, assets: &mut hyscribe_admin::assets::Assets) -> Vec<String> {
        let Some(running) = &self.site.running else {
            return Vec::new();
        };
        // Registered before the canvas, as `init` registers them in PHP.
        let blocks = block_types();
        let page = running.theme.open_canvas();
        for block in &blocks {
            let block = (&block.styles[..], &block.scripts[..], &[][..]);
            running.theme.enqueue_all(block);
        }
        running.theme.set_block_assets(true);
        hyscribe_model::hooks::do_action("enqueue_block_assets", &[]);
        running.theme.set_block_assets(false);
        running.theme.enqueue_block_styles();
        running.theme.admin_assets(assets, true);
        running.theme.admin_assets(assets, false);
        running.theme.close_canvas(page);
        blocks
            .into_iter()
            .flat_map(|block| block.editor_styles)
            .collect()
    }
    fn extension_media(
        &self,
        assets: &mut hyscribe_admin::assets::Assets,
        browser: &Browser,
    ) -> String {
        let Some(asked) = self.site.running.as_ref().and_then(|r| r.theme.media()) else {
            return String::new();
        };
        // The post's ID, nonce and featured image only for a post the user may edit.
        let post = asked
            .and_then(|id| PostsSite::post(self, id))
            .filter(|post| PostsSite::can_post(self, "edit_post", post))
            .map(|post| {
                let thumbnail = PostsSite::meta(self, &post, "_thumbnail_id");
                (post.id, Some(featured_image(thumbnail)))
            });
        let (templates, data) = hyscribe_admin::media::enqueue_media(self, browser, post);
        for (handle, data) in &data {
            assets.set_script_data(handle, "data", Value::String(data.as_bytes().to_vec()));
        }
        if browser.isolated {
            assets.enqueue_script("media-frame-upload");
        }
        templates
    }

    fn extension_modules(&self) -> (Vec<hyscribe_render::head::PageModule>, Vec<String>) {
        match &self.site.running {
            Some(running) => running.theme.admin_modules(),
            None => (Vec::new(), Vec::new()),
        }
    }
    fn user_option(&self, name: &str) -> Option<Vec<u8>> {
        self.reads.user_option(self.user.id, name)
    }
    fn settings_cookie(&self) -> Option<String> {
        self.settings.clone()
    }
    fn user_id(&self) -> u64 {
        self.user.id
    }
    fn nonce(&self, action: &str) -> String {
        LoginSite::nonce(self.reads, action)
    }
    fn admin_color(&self) -> Option<Vec<u8>> {
        self.reads.user_option(self.user.id, "admin_color")
    }
    fn preferences(&self) -> Option<Vec<u8>> {
        let key = format!("{}persisted_preferences", self.site.db.prefix());
        self.reads.user_meta(self.user.id, &key)
    }
    fn login_url(&self) -> String {
        LoginSite::login_url(self.reads, "")
    }
    fn template(&self) -> String {
        self.site.option("template")
    }
    fn stylesheet(&self) -> String {
        self.site.option("stylesheet")
    }
    fn active_theme(&self) -> &hyscribe_render::theme::Theme {
        crate::active_theme(self.site, &self.reads.reads)
    }
    fn installed_themes(&self) -> Vec<hyscribe_admin::appearance::InstalledTheme> {
        self.site.installed_themes()
    }
    fn font_faces(&self, with_theme: bool) -> Vec<u8> {
        let url = self.reads.site_url();
        self.active_theme().admin_font_faces(&url, with_theme)
    }
}

/// What each block type of the extensions enqueues in the block editor, in
/// the order they were registered: a `viewScript` stays on the site's pages.
fn block_types() -> Vec<hyscribe_model::hooks::BlockAssets> {
    let names = hyscribe_model::hooks::block_names();
    let types = names
        .iter()
        .filter_map(|name| hyscribe_model::hooks::block_assets(name));
    types.collect()
}

impl Admin<'_> {
    /// An extension's capability for what it adds: none asked of anyone
    /// logged in.
    fn may(&self, capability: &str) -> bool {
        capability.is_empty() || MenuUser::can(self, capability)
    }
}

impl DashboardSite for Admin<'_> {
    /// The widgets whose capability the user has, each printed here.
    fn extension_widgets(&self) -> Vec<ExtWidget> {
        let Some(running) = self.site.running.as_ref() else {
            return Vec::new();
        };
        let widgets = running.request.dashboard_widgets();
        let shown = widgets.into_iter().filter(|(_, w)| self.may(&w.capability));
        shown
            .map(|(ext, widget)| ExtWidget {
                inside: String::from_utf8_lossy(&running.request.widget(ext, &widget.id))
                    .into_owned(),
                id: widget.id,
                title: widget.title,
                context: widget.context,
                priority: widget.priority,
            })
            .collect()
    }
    fn show_welcome_panel(&self) -> Option<Vec<u8>> {
        let stored = || self.reads.user_meta(self.user.id, "show_welcome_panel");
        self.welcome.clone().or_else(stored)
    }
    fn user_email(&self) -> Vec<u8> {
        self.user.email.clone()
    }
    fn published(&self, post_type: &str) -> u64 {
        let query = hyscribe_model::PostQuery {
            post_types: vec![post_type.to_string()],
            ..hyscribe_model::PostQuery::default()
        };
        self.reads.reads.wait(self.site.db.count_posts(&query))
    }
    fn comment_counts(&self) -> CommentCounts {
        *self
            .comment_counts
            .get_or_init(|| self.post_comment_counts(0))
    }
    /// `wp_dashboard_recent_comments()`'s search: batches of the latest
    /// comments, kept while the user may see their post.
    fn recent_comments(&self, global: Option<&hyscribe_model::Post>) -> Vec<RecentComment> {
        let pending = self.can("edit_posts");
        let (mut offset, mut number) = (0, 25);
        let mut found = Vec::new();
        loop {
            let batch = self.reads.reads.wait(self.site.db.list_comments(
                &CommentFilter {
                    approved: if pending { &["0", "1"] } else { &["1"] },
                    user: None,
                    types: &[],
                    search: None,
                    post: 0,
                },
                &[("comment_date_gmt", true), ("comment_ID", true)],
                number,
                offset,
            ));
            if batch.is_empty() {
                return found;
            }
            for (comment, approved) in batch {
                let post = match comment.post_id {
                    0 => global.cloned(),
                    id => self.full_post(id),
                };
                let id = post.as_ref().map_or(0, |post| post.id);
                let protected = post.as_ref().is_some_and(password_required_in_admin);
                if !self.can_for("edit_post", id) && (protected || !self.can_for("read_post", id)) {
                    continue;
                }
                found.push(self.comment_row(comment, &approved, post));
                if found.len() == 5 {
                    return found;
                }
            }
            offset += number;
            number = 50;
        }
    }
    fn recent_posts(&self, status: &str) -> Vec<hyscribe_model::Post> {
        if status == "future" {
            // `perm => editable`: others' only for those who may edit them.
            let author = (!self.can("edit_others_posts")).then_some(self.user.id);
            return self.posts("future", author, StatusOrder::DateAsc, 5);
        }
        self.posts(status, None, StatusOrder::DateDesc, 5)
    }
    fn quick_draft(&self) -> Option<u64> {
        if self.draft.is_some() {
            return self.draft;
        }
        let stored = self
            .reads
            .user_option(self.user.id, "dashboard_quick_press_last_post_id")?;
        let id = u64::try_from(Value::String(stored).to_int()).unwrap_or_default();
        self.full_post(id)
            .filter(|post| post.status == "auto-draft")
            .map(|post| post.id)
    }
    fn drafts(&self) -> Vec<hyscribe_model::Post> {
        self.posts("draft", Some(self.user.id), StatusOrder::ModifiedDesc, 4)
    }
}

impl Admin<'_> {
    /// The posts `query` selects with the extensions' `clauses` and how many
    /// it matches on every page.
    fn selected(
        &self,
        query: &PostQuery,
        clauses: Option<&hyscribe_ext::sql::clauses::Clauses>,
    ) -> (Vec<Post>, u64) {
        let db = &self.site.db;
        let posts = self.reads.reads.wait(db.main_posts(query, clauses));
        let found = self.reads.reads.wait(db.count_main_posts(query, clauses));
        self.reads.reads.prime(&posts);
        self.reads.reads.keep(&posts);
        let ids: Vec<u64> = posts.iter().map(|post| post.id).collect();
        let held = self
            .reads
            .reads
            .wait(self.site.db.pending_comments_of(&ids));
        let mut pending = self.pending.borrow_mut();
        pending.extend(ids.iter().map(|id| (*id, 0)));
        pending.extend(held);
        drop(pending);
        let mut kept = self.posts.borrow_mut();
        for post in &posts {
            kept.entry(post.id).or_insert_with(|| Some(post.clone()));
        }
        drop(kept);
        (posts, found)
    }
}

impl PostsSite for Admin<'_> {
    /// The boxes the extensions' `add_meta_boxes` callbacks leave for the
    /// editor of `post`.
    fn extension_boxes(&self, post: &Post) -> Vec<hyscribe_admin::posts::ExtBox> {
        let Some(running) = self.site.running.as_ref() else {
            return Vec::new();
        };
        let object = hyscribe_render::post::wp_post(post);
        let boxes =
            tokio::task::block_in_place(|| running.request.meta_boxes(&post.post_type, &object));
        boxes
            .into_iter()
            .map(|added| hyscribe_admin::posts::ExtBox {
                id: added.id,
                title: added.title,
                context: added.context,
                priority: added.priority,
                early: added.early,
            })
            .collect()
    }
    fn extension_box(&self, post: &Post, id: &str) -> Option<String> {
        let running = self.site.running.as_ref()?;
        let printed = tokio::task::block_in_place(|| running.request.meta_box(id, post.id))?;
        Some(String::from_utf8_lossy(&printed).into_owned())
    }
    fn can_post(&self, cap: &str, post: &Post) -> bool {
        self.can_for(cap, post.id)
    }
    fn can_for(&self, cap: &str, id: u64) -> bool {
        let id = i64::try_from(id).unwrap_or_default();
        self.caps.has_cap(self, cap, &[Value::Int(id)])
    }
    fn permalink(&self, post: &Post) -> String {
        let link = permalinks::permalink(&self.reads.reads, &self.readable(post));
        String::from_utf8_lossy(&link).into_owned()
    }
    fn clock(&self) -> (Zone, i64) {
        (self.site.zone(), self.reads.now)
    }
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        CapabilityData::option(self.reads, name)
    }
    fn theme_mods(&self) -> Value {
        self.reads.reads.mods(&self.site.option("stylesheet"), true)
    }
    fn max_upload_size(&self) -> u64 {
        let configured = self.site.install.upload_max_size;
        self.site
            .uploads
            .as_ref()
            .map_or(configured, |uploads| uploads.max_size())
    }
    fn added_image_sizes(&self) -> Vec<hyscribe_model::image_sizes::AddedSize> {
        self.site.added_image_sizes()
    }
    fn post_class(&self, class: &str, post: &Post) -> String {
        let classes = hyscribe_render::global::with_post(post.id, || {
            hyscribe_render::post::post_class(&self.reads.reads, None, class, post)
        });
        String::from_utf8_lossy(&classes).into_owned()
    }
    fn post_terms(&self, post: &Post, taxonomy: &str) -> Vec<Term> {
        RenderSite::post_terms(&self.reads.reads, post.id, taxonomy)
    }
    fn meta(&self, post: &Post, key: &str) -> Option<Vec<u8>> {
        CapabilityData::post_meta(self, post.id, key)
    }
    fn userdata(&self, id: u64) -> Option<hyscribe_model::User> {
        RenderSite::user(&self.reads.reads, id)
    }
    fn pending_comments(&self, post: &Post) -> u64 {
        if let Some(found) = self.pending.borrow().get(&post.id) {
            return *found;
        }
        self.reads
            .reads
            .wait(self.site.db.pending_comments(post.id))
    }
    fn excerpt(&self, post: &Post) -> Vec<u8> {
        hyscribe_render::the_excerpt(self.active_theme(), &self.reads.reads, post)
    }
    fn terms(&self, taxonomy: &str) -> Vec<Term> {
        RenderSite::taxonomy_terms(&self.reads.reads, taxonomy)
    }
    fn popular_terms(&self, taxonomy: &str) -> Vec<u64> {
        let query = TermQuery {
            taxonomy: taxonomy.into(),
            nonempty: true,
            order: Some((TermOrder::Count, true)),
            limit: Some(10),
            ..TermQuery::default()
        };
        RenderSite::term_query(&self.reads.reads, &query)
            .iter()
            .map(|term| term.id)
            .collect()
    }
    fn authors(&self, cap: &str) -> Vec<User> {
        let prefix = self.site.db.prefix();
        let mut names = vec![cap.to_string()];
        names.extend(roles_with(self, prefix, cap));
        let key = format!("{prefix}capabilities");
        self.reads.reads.wait(self.site.db.users_with(&key, &names))
    }
    fn post_formats(&self) -> &[&'static str] {
        self.active_theme().post_formats()
    }
    fn list_posts(&self, query: &PostQuery) -> (Vec<Post>, u64) {
        self.selected(query, None)
    }
    fn screen_posts(&self, args: &ListArgs, page: ScreenQuery) -> Screened {
        let searched = !page.query.sentence.is_empty();
        let changed = crate::extensions::main_query::screen(self.site, args, page);
        let (query, clauses) = self.reads.reads.wait(changed);
        let (posts, found) = self.selected(&query, clauses.as_ref());
        Screened {
            posts,
            found,
            answered: searched && query.sentence.is_empty(),
        }
    }
    fn status_counts(&self, post_type: &str, private_author: Option<u64>) -> Vec<(String, u64)> {
        let counts = self.site.db.status_counts(post_type, private_author);
        self.reads.reads.wait(counts)
    }
    fn own_posts(&self, post_type: &str) -> u64 {
        let count = self.site.db.own_posts(post_type, self.user.id);
        self.reads.reads.wait(count)
    }
    fn sticky_count(&self, post_type: &str, ids: &[u64]) -> u64 {
        self.reads
            .reads
            .wait(self.site.db.sticky_count(post_type, ids))
    }
    fn months(&self, post_type: &str, trash: bool) -> Vec<(u32, u32)> {
        self.reads
            .reads
            .wait(self.site.db.post_months(post_type, trash))
    }
    fn post(&self, id: u64) -> Option<Post> {
        self.full_post(id)
    }
    fn page_templates(&self, post_type: &str) -> Vec<(String, String)> {
        let theme = self.active_theme();
        let listed = theme.page_templates(post_type);
        hyscribe_render::site_templates::extension_page_templates(
            theme,
            &self.reads.reads,
            listed,
            post_type,
        )
    }
    fn uses_trash(&self) -> bool {
        self.site.constants.empty_trash_days != 0
    }
}

impl CommentEditSite for Admin<'_> {
    fn comment_to_edit(&self, id: u64) -> Option<hyscribe_admin::dashboard::RecentComment> {
        let comment = self.reads.reads.wait(self.site.db.any_comment(id))?;
        let approved = CommentsSite::comment_approved(self, id).unwrap_or_default();
        let post = self.full_post(comment.post_id);
        Some(self.comment_row(comment, &approved, post))
    }
    fn referer(&self) -> Option<Vec<u8>> {
        let referer =
            hyscribe_admin::profile::wp_get_referer(self, self.referer.as_deref(), &self.uri);
        referer.map(String::into_bytes)
    }
}

impl CommentsSite for Admin<'_> {
    fn list_comments(&self, query: &CommentQuery<'_>) -> (Vec<RecentComment>, u64) {
        let filter = CommentFilter {
            approved: query.approved,
            user: query.user,
            types: query.types,
            search: query.search,
            post: query.post,
        };
        let limit = u32::try_from(query.number).unwrap_or(u32::MAX);
        let offset = u32::try_from(query.offset).unwrap_or(u32::MAX);
        let found = self.reads.reads.wait(self.site.db.list_comments(
            &filter,
            query.order,
            limit,
            offset,
        ));
        let rows = found
            .into_iter()
            .map(|(comment, approved)| {
                let post = self.full_post(comment.post_id);
                self.comment_row(comment, &approved, post)
            })
            .collect();
        let total = self.reads.reads.wait(self.site.db.count_comments(&filter));
        (rows, total)
    }
    fn post_comment_counts(&self, post: u64) -> CommentCounts {
        let counts = self.site.db.comment_counts(self.user.id, post);
        let [approved, moderated, spam, trash, mine] = self.reads.reads.wait(counts);
        CommentCounts {
            approved,
            moderated,
            spam,
            trash,
            mine,
        }
    }
    fn approved_before(&self, id: u64) -> bool {
        let meta = self.site.db.comment_meta(id, "_wp_trash_meta_status");
        self.reads.reads.wait(meta).as_deref() == Some(b"1")
    }
    fn parent_comment(&self, id: u64) -> Option<(String, Vec<u8>)> {
        let comment = self.reads.reads.wait(self.site.db.any_comment(id))?;
        let post = self.full_post(comment.post_id);
        let row = self.comment_row(comment, "", post);
        let author = comment_author_of(&row.comment, row.user.as_ref());
        Some((row.link, author))
    }
    fn has_comments(&self, types: &[&str]) -> bool {
        self.reads.reads.wait(self.site.db.has_comment_types(types))
    }
    fn comment_approved(&self, id: u64) -> Option<String> {
        self.reads.reads.wait(self.site.db.comment_approved(id))
    }
}

impl UsersSite for Admin<'_> {
    fn user_roles(&self) -> Option<Vec<u8>> {
        self.reads
            .reads
            .option(&format!("{}user_roles", self.site.db.prefix()))
    }
    fn all_capabilities(&self) -> Vec<Vec<u8>> {
        self.capabilities()
            .into_iter()
            .map(|(_, caps)| caps)
            .collect()
    }
    fn list_users(&self, query: &UserQuery<'_>) -> (Vec<ListedUser>, u64) {
        let key = format!("{}capabilities", self.site.db.prefix());
        let filter = UserFilter {
            caps_key: &key,
            roles: query.roles,
            include: query.include,
            search: query.search,
            all_private: self.can("read_private_posts"),
            me: self.user.id,
        };
        let limit = u32::try_from(query.number).unwrap_or(u32::MAX);
        let offset = u32::try_from(query.offset).unwrap_or(u32::MAX);
        let users = self.site.db.list_users(&filter, query.order, limit, offset);
        let users = self.reads.reads.wait(users);
        let ids: Vec<u64> = users.iter().map(|user| user.id).collect();
        let counts = self
            .site
            .db
            .user_post_counts(&ids, filter.all_private, filter.me);
        let counts = self.reads.reads.wait(counts);
        let capabilities = self.capabilities();
        let found = |id: u64| {
            capabilities
                .iter()
                .find(|(user, _)| *user == id)
                .map(|(_, caps)| caps.clone())
                .unwrap_or_default()
        };
        let listed = users
            .into_iter()
            .map(|user| ListedUser {
                capabilities: found(user.id),
                posts: counts
                    .iter()
                    .find(|(author, _)| *author == user.id)
                    .map_or(0, |(_, n)| *n),
                user,
            })
            .collect();
        (
            listed,
            self.reads.reads.wait(self.site.db.count_users(&filter)),
        )
    }
    fn users_without_role(&self, regex: &str) -> Vec<u64> {
        let key = format!("{}capabilities", self.site.db.prefix());
        self.reads
            .reads
            .wait(self.site.db.users_without_role(&key, regex))
    }
    fn author_url(&self, id: u64) -> Option<String> {
        if !self.site.author_archives {
            return None;
        }
        let id = i64::try_from(id).unwrap_or_default();
        let url = hyscribe_render::permalinks::author_posts_url(&self.reads.reads, id);
        Some(String::from_utf8_lossy(&url).into_owned())
    }
    fn switch_url(&self, id: u64) -> Option<String> {
        self.reads.switch_url(&self.caps, id)
    }
    fn owns_content(&self, id: u64) -> bool {
        self.reads.reads.wait(self.site.db.owns_content(id))
    }
}

impl ProfileSite for Admin<'_> {
    fn profile_user(&self, id: u64) -> Option<hyscribe_model::User> {
        self.userdata(id)
    }
    fn user_option_of(&self, id: u64, name: &str) -> Option<Vec<u8>> {
        self.reads.user_option(id, name)
    }
    fn user_can(&self, id: u64, cap: &str) -> bool {
        Capabilities::load(self, self.site.db.prefix(), id).has_cap(self, cap, &[])
    }
    /// Count of user `id`'s unexpired HyScribe sessions at the request's time.
    fn sessions(&self, id: u64) -> usize {
        let sessions = self.site.sessions.as_ref();
        sessions.map_or(0, |sessions| sessions.count(id, self.reads.now))
    }
    fn generated_password(&self) -> String {
        hyscribe_auth::generate_password(24, true).unwrap_or_default()
    }
    fn validate_redirect(&self, location: &[u8], fallback: &str) -> Vec<u8> {
        let host = hyscribe_kses::url_host(self.site.home.as_bytes()).unwrap_or_default();
        crate::redirect::wp_validate_redirect(location, &host, fallback.as_bytes(), "")
    }
    fn application_passwords(&self, id: u64) -> Option<Vec<u8>> {
        self.reads.user_meta(id, "_application_passwords")
    }
}

impl ToolsSite for Admin<'_> {
    fn post_authors(&self, post_type: &str) -> Vec<u64> {
        self.reads.reads.wait(self.site.db.post_authors(post_type))
    }
    fn named_status_counts(&self, post_type: &str, name: &str) -> Vec<(String, u64)> {
        let counts = self.site.db.named_status_counts(post_type, name);
        self.reads.reads.wait(counts)
    }
}

impl ClassicSite for Admin<'_> {
    fn meta_entries(&self, id: u64) -> Vec<(u64, Vec<u8>, Vec<u8>)> {
        self.reads.reads.wait(self.site.db.post_meta_entries(id))
    }
    fn meta_keys(&self) -> Vec<Vec<u8>> {
        self.reads.reads.wait(self.site.db.post_meta_keys())
    }
    fn can_meta(&self, cap: &str, id: u64, key: &[u8]) -> bool {
        let id = Value::Int(i64::try_from(id).unwrap_or_default());
        let key = Value::String(key.to_vec());
        self.caps.has_cap(self, cap, &[id, key])
    }
    fn pings(&self, id: u64) -> (Vec<u8>, Vec<u8>) {
        let pings = self.reads.reads.wait(self.site.db.post_pings(id));
        pings.unwrap_or_default()
    }
    fn sample(&self, post: &Post) -> (String, Vec<u8>) {
        let link = permalinks::sample_link(&self.reads.reads, &self.readable(post));
        let unsent = ["auto-draft", "draft", "pending", "future"].contains(&post.status.as_str());
        let name = if unsent {
            let named = if post.name.is_empty() {
                &post.title
            } else {
                &post.name
            };
            let name = sanitize_title(named);
            if name.is_empty() {
                post.id.to_string().into_bytes()
            } else {
                name
            }
        } else {
            post.name.clone()
        };
        let own = MenuUser::own_types(self);
        let nested = post.post_type == "page"
            || own
                .iter()
                .any(|own| own.name == post.post_type && own.hierarchical);
        let parent = nested.then_some(post.parent);
        let taken = |name: &[u8]| {
            let name = String::from_utf8_lossy(name);
            let taken = self
                .site
                .db
                .post_slug_taken(&name, (post.id, &post.post_type), parent);
            self.reads.reads.wait(taken)
        };
        let name = hyscribe_write::posts::unique_sample(name, nested, &taken);
        (String::from_utf8_lossy(&link).into_owned(), name)
    }
    fn featured_images(&self, post_type: &str) -> bool {
        match &self.site.running {
            Some(running) => running.theme.supports_kind("post-thumbnails", post_type),
            None => WidgetsSite::supports(self, "post-thumbnails"),
        }
    }
}

impl MediaSite for Admin<'_> {
    fn attachment_mime_types(&self) -> Vec<String> {
        self.reads.reads.wait(self.site.db.mime_types("attachment"))
    }
    fn slug_taken(&self, slug: &[u8], id: u64) -> bool {
        let slug = String::from_utf8_lossy(slug);
        self.reads
            .reads
            .wait(self.site.db.post_name_taken(&slug, id))
    }
    fn attached_file_size(&self, file: &[u8]) -> Option<u64> {
        self.site.uploads.as_ref()?.file_size(file)?
    }
}

impl HealthSite for Admin<'_> {
    fn installed_plugins(&self) -> Vec<Plugin> {
        self.site.installed_plugins(self.reads.now).0
    }
    fn install(&self) -> Install {
        Install::clone(&self.site.install)
    }
    fn primary(&self) -> bool {
        self.site.writer.is_some()
    }
    fn login_limits(&self) -> [u32; 3] {
        let limits = self.site.limiter.limits();
        [limits.address, limits.account, limits.window]
    }
    fn registration_limit(&self) -> Option<u32> {
        self.site.limiter.limits().registrations
    }
    fn table_prefix(&self) -> String {
        self.site.db.prefix().into()
    }
    fn database_server(&self) -> (String, String) {
        self.reads.reads.wait(self.site.db.server())
    }
    fn environment(&self) -> Environment {
        environment(&self.site.install.binary)
    }
    fn page_cache(&self) -> Option<hyscribe_admin::site_health::PageCache> {
        self.site
            .page_cache
            .as_deref()
            .map(crate::PageCache::health)
    }
    fn object_cache(&self) -> hyscribe_admin::site_health::ObjectCache {
        let stats = self.site.db.cache_stats();
        let wide = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
        hyscribe_admin::site_health::ObjectCache {
            on: stats.on,
            size: wide(stats.size),
            ttl: stats.ttl.as_secs(),
            entries: wide(stats.entries),
            bytes: wide(stats.bytes),
            hits: stats.hits,
            misses: stats.misses,
        }
    }
    fn theme_folder(&self, slug: &str) -> Option<String> {
        let folder = self.site.running.as_ref()?.themes.join(slug);
        folder.is_dir().then(|| folder.display().to_string())
    }
}

/// The `.env` file, the disk and the service of the `hyscribe/` folder the
/// binary at `binary` is in.
pub(crate) fn environment(binary: &str) -> Environment {
    let home = std::path::Path::new(binary)
        .parent()
        .filter(|home| !home.as_os_str().is_empty())
        .unwrap_or(std::path::Path::new("."));
    let env_file = match std::fs::metadata(home.join(".env")) {
        Ok(file) => env_mode(&file),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => EnvFile::Missing,
        Err(_) => EnvFile::Unreadable,
    };
    let service_pid = match hyscribe_service::status(&hyscribe_service::Paths::new(home)) {
        Ok(
            hyscribe_service::Status::Running(pid) | hyscribe_service::Status::Starting(Some(pid)),
        ) => Some(pid),
        _ => None,
    };
    Environment {
        env_file,
        disk_free: hyscribe_service::disk_free(home),
        service_pid,
        pid: std::process::id(),
    }
}

/// The `.env` file's permission bits.
#[cfg(unix)]
fn env_mode(file: &std::fs::Metadata) -> EnvFile {
    use std::os::unix::fs::PermissionsExt;
    EnvFile::Mode(file.permissions().mode() & 0o777)
}

/// Windows has no permission bits, and its access lists are not read
/// (docs/SECURITY_MODEL.md): they could not be checked.
#[cfg(windows)]
fn env_mode(_file: &std::fs::Metadata) -> EnvFile {
    EnvFile::Unreadable
}

impl SettingsSite for Admin<'_> {
    fn defined(&self, name: &str) -> bool {
        self.site.defined.contains(&name)
    }
    fn storage(&self) -> Option<hyscribe_admin::settings::StorageNote> {
        self.site
            .uploads
            .as_ref()
            .and_then(|uploads| uploads.note())
    }
    fn extension_fields(&self, page: &str, section: &str) -> String {
        let running = self.site.running.as_ref();
        let printed = running.map(|running| running.request.settings_fields(page, section));
        String::from_utf8_lossy(&printed.unwrap_or_default()).into_owned()
    }
    fn extension_sections(&self, page: &str) -> String {
        let running = self.site.running.as_ref();
        let printed = running.map(|running| running.request.settings_sections(page));
        String::from_utf8_lossy(&printed.unwrap_or_default()).into_owned()
    }
    fn privacy_saved(&self) -> Option<hyscribe_admin::settings::PrivacySaved> {
        self.privacy.clone()
    }
}

impl TermsSite for Admin<'_> {
    fn list_terms(&self, query: &TermQuery) -> Vec<Term> {
        RenderSite::term_query(&self.reads.reads, query)
    }
    fn count_terms(&self, taxonomy: &str, search: Option<&str>) -> u64 {
        let count = self.site.db.count_terms(taxonomy, search);
        self.reads.reads.wait(count)
    }
    fn term_link(&self, term: &Term, taxonomy: &str) -> String {
        let link = hyscribe_render::permalinks::term_link(&self.reads.reads, taxonomy, term);
        String::from_utf8_lossy(&link).into_owned()
    }
}

impl WidgetsSite for Admin<'_> {
    fn sidebars(&self) -> Vec<hyscribe_render::classic::Sidebar> {
        saves::Acting::registered_sidebars(self)
    }
    fn retrieved(&self) -> Option<Vec<(Key, Value)>> {
        self.widgets.clone()
    }
    /// An extension theme's features or those its setup added; an embedded
    /// theme's as exported, core's own among them.
    fn supports(&self, feature: &str) -> bool {
        let running = self.site.running.as_ref();
        if running.is_some_and(|running| running.theme.current_theme_supports(feature)) {
            return true;
        }
        let theme = &self.site.theme;
        let mut features = theme.registered("theme_features").iter();
        self.site.option("stylesheet") == theme.slug()
            && features.any(|(_, known)| known.as_bytes() == Some(feature.as_bytes()))
    }
}

impl MenusSite for Admin<'_> {
    fn registered_menus(&self) -> Vec<(String, String)> {
        let running = self.site.running.as_ref();
        running.map_or_else(Vec::new, |running| running.theme.menus())
    }
    fn previewed_menus(&self, terms: Vec<Term>) -> Vec<Term> {
        let Some(previewed) = self.site.previewed_menus() else {
            return terms;
        };
        let mut terms = previewed.over(terms);
        terms.sort_by(|a, b| a.name.cmp(&b.name));
        terms
    }
    fn previewed_items(&self) -> &[hyscribe_render::site::PreviewedItem] {
        RenderSite::previewed_items(&self.reads.reads)
    }
    fn previewed_setting(&self, id: &str) -> Option<Value> {
        let shown = &self.site.previewed_menus()?.shown;
        let found = shown.iter().find(|(known, _)| known == id);
        found.map(|(_, value)| value.clone())
    }
}

/// The terms list's arguments; `None` for one not ported yet.
fn term_args(query: &str, own: &[TaxonomyScreen]) -> Option<TermArgs> {
    let (mut taxonomy, mut paged, mut search, mut orderby, mut order, mut message) =
        (None, None, None, None, None, None);
    let mut post_type = None;
    let mut error = false;
    for (key, value) in query_strings(query)? {
        match key.as_str() {
            "taxonomy" => taxonomy = Some(value),
            "paged" => paged = Some(value),
            "s" => search = Some(value),
            "orderby" => orderby = Some(value),
            "order" => order = Some(value),
            "message" => message = Some(value),
            "error" => error = true,
            // The search form's own field, and the menu's.
            "post_type" => post_type = Some(value),
            _ => return None,
        }
    }
    Some(TermArgs {
        taxonomy: Terms::for_screen(taxonomy?.as_bytes(), own, post_type.as_deref())?,
        paged,
        search,
        orderby,
        order,
        message,
        error,
    })
}

/// The arguments of `edit-comments.php` ported so far; `None` for others.
fn comment_args(query: &str) -> Option<CommentArgs> {
    let mut args = CommentArgs::default();
    for (key, value) in query_strings(query)? {
        let value = Some(value);
        match key.as_str() {
            "comment_status" => args.status = value,
            "user_id" => args.user_id = value,
            "paged" => args.paged = value,
            "s" => args.search = value,
            "comment_type" => args.kind = value,
            "orderby" => args.orderby = value,
            "order" => args.order = value,
            "mode" => args.mode = value,
            "p" => args.post = value,
            "ids" => args.ids = value,
            "error" => args.error = value,
            // Sent back after unapproving, with no notice.
            "unapproved" => {}
            "_wp_http_referer" => {
                args.sent_back = value
                    .as_deref()
                    .is_some_and(|v| !is_empty_string(v.as_bytes()));
            }
            // The form's own fields: no action chosen, the list not read from them.
            "action" | "action2" if value.as_deref() == Some("-1") => {}
            "_wpnonce"
            | "filter_action"
            | "pagegen_timestamp"
            | "_total"
            | "_per_page"
            | "_page"
            | "_ajax_fetch_list_nonce" => {}
            name => {
                let mut counts = MODERATED.iter().zip(&mut args.moderated);
                *counts.find(|(m, _)| **m == name)?.1 = value;
            }
        }
    }
    // The meta and `comment__in` orders are not ported.
    args.clauses = comment_order(
        args.orderby.as_deref().unwrap_or_default(),
        args.order.as_deref().unwrap_or_default(),
    )?;
    Some(args)
}

/// The arguments of `users.php` ported so far; `None` for others.
fn user_args(query: &str) -> Option<UserArgs> {
    let mut args = UserArgs::default();
    for (key, value) in query_strings(query)? {
        let value = Some(value);
        match key.as_str() {
            "role" => args.role = value,
            "s" => args.search = value,
            "orderby" => args.orderby = value,
            "order" => args.order = value,
            "paged" => args.paged = value,
            "update" => args.update = value,
            "delete_count" => args.delete_count = value,
            "reset_count" => args.reset_count = value,
            "id" => args.id = value,
            "_wp_http_referer" => {
                args.sent_back = value
                    .as_deref()
                    .is_some_and(|v| !is_empty_string(v.as_bytes()));
            }
            // The form's own fields: no action chosen, the list not read from them.
            "action" | "action2" if value.as_deref() == Some("-1") => {}
            "_wpnonce" | "new_role" | "new_role2" => {}
            _ => return None,
        }
    }
    // The meta and list orders are not ported.
    let role = args.role.as_deref().unwrap_or_default();
    let roles = !is_empty_string(role.as_bytes()) && role != "none";
    args.clauses = user_order(args.orderby.as_deref(), args.order.as_deref(), roles)?;
    Some(args)
}

/// Whether `users.php` is asked for its `delete` action.
fn is_deletion(query: &str) -> bool {
    parse_str(query.as_bytes())
        .get_str("action")
        .and_then(Value::as_bytes)
        == Some(b"delete")
}

/// The arguments of the deletion's confirmation page, and those of the
/// users list's bulk form it ignores; `None` for others.
fn delete_args(query: &str) -> Option<DeleteArgs> {
    const KNOWN: [&str; 10] = [
        "action",
        "action2",
        "new_role",
        "new_role2",
        "users",
        "user",
        "error",
        "wp_http_referer",
        "_wpnonce",
        "_wp_http_referer",
    ];
    let parsed = parse_str(query.as_bytes());
    let request = parsed.as_array().unwrap_or_default();
    let known = |key: &Key| KNOWN.contains(&&*String::from_utf8_lossy(&key.to_php_string()));
    if !request.iter().all(|(key, _)| known(key)) {
        return None;
    }
    let users = match lookup(request, "users").filter(|users| !users.is_empty()) {
        Some(Value::Array(users)) => users.iter().map(|(_, id)| id.to_int()).collect(),
        Some(user) => vec![user.to_int()],
        None => lookup(request, "user")
            .filter(|user| !user.is_empty())
            .map(Value::to_int)
            .into_iter()
            .collect(),
    };
    let referer = match lookup(request, "wp_http_referer") {
        // `remove_query_arg()` of an array is a fatal error.
        Some(Value::Array(_)) => return None,
        referer => {
            referer.map(|referer| String::from_utf8_lossy(&referer.to_php_string()).into_owned())
        }
    };
    Some(DeleteArgs {
        users,
        error: lookup(request, "error").is_some(),
        referer,
    })
}

/// The arguments of `user-edit.php` and `profile.php` ported so far;
/// `None` for others.
fn edit_args(admin: &Admin, query: &str) -> Option<EditArgs> {
    let mut args = EditArgs::default();
    for (key, value) in query_strings(query)? {
        let value = Some(value);
        match key.as_str() {
            "user_id" => args.user_id = value,
            "wp_http_referer" => args.referer = value,
            "updated" => args.updated = true,
            "error" => args.error = value,
            // The refused save's own request, which the form shown again reads.
            _ if admin.again.is_some() => {}
            _ => return None,
        }
    }
    args.refusal = admin.again.as_ref().map(|again| ProfileRefusal {
        user_id: again.user_id.clone(),
        referer: again.referer.clone(),
        messages: again.messages.clone(),
    });
    Some(args)
}

/// An installed extension as the Plugins screen lists it, with what its
/// `origin.txt` and the kept `index` say of it.
fn listed(
    installed: hyscribe_ext::installed::Installed,
    index: Option<&hyscribe_registry::index::Index>,
) -> Plugin {
    use hyscribe_admin::plugins::{FailedUpgrade, Origin, Update, VisitorFaults};
    use hyscribe_ext::origin::{self, Signer};
    let read = origin::read(&installed.folder).ok().flatten();
    let shown = match read.as_ref().map(|origin| &origin.signer) {
        Some(None) => Origin::Unsigned,
        Some(Some((Signer::Trusted, _))) => Origin::Trusted,
        _ => Origin::Unremarked,
    };
    let revoked = read.and_then(|origin| origin.revoked);
    let offer = index.and_then(|index| hyscribe_registry::install::offer(&installed, index));
    let update = match (revoked, offer) {
        (Some((_, reason)), _) => Some(Update::Revoked(reason)),
        (None, Some((_, version))) => Some(Update::Offer(version.clone())),
        (None, None) => None,
    };
    let states = hyscribe_ext::decisions::states(&installed).0;
    let count = |wanted| states.values().filter(|state| **state == wanted).count();
    let pending = count(hyscribe_ext::decisions::State::Pending);
    let refused = count(hyscribe_ext::decisions::State::Refused);
    let decided = !matches!(hyscribe_ext::decisions::effective(&installed), Ok(None));
    let manifest = installed.manifest;
    let limits = manifest.limits;
    let unix = |at: u64| i64::try_from(at).unwrap_or(i64::MAX);
    let asked = |time: std::time::Duration| u64::try_from(time.as_millis()).unwrap_or(u64::MAX);
    Plugin {
        id: manifest.id,
        sha256: installed.sha256,
        file: manifest.replaces.unwrap_or_default(),
        grants: manifest.grants.listed(),
        sensitive: manifest.grants.sensitive.into_iter().collect(),
        limits: (limits != hyscribe_ext::DEFAULT).then(|| {
            let memory = u64::try_from(limits.memory() >> 20).unwrap_or(u64::MAX);
            (asked(limits.call()), asked(limits.request()), memory)
        }),
        name: manifest.name,
        description: manifest.description,
        version: manifest.version,
        author: manifest.author,
        author_uri: manifest.author_uri,
        plugin_uri: manifest.plugin_uri,
        approved: installed.approved,
        decided,
        pending,
        refused,
        disabled: installed.disabled,
        visitor_faults: installed.visitors.map(|visitors| VisitorFaults {
            count: visitors.count,
            at: unix(visitors.last.at),
            kind: visitors.last.kind.name(),
            hook: visitors.last.hook,
        }),
        failed_upgrade: installed.failed_upgrade.map(|failed| FailedUpgrade {
            times: failed.times,
            at: unix(failed.at),
            due: unix(failed.due()),
            reason: failed.reason,
        }),
        origin: shown,
        update,
    }
}

impl crate::Site {
    /// Whether the site's own theme is one HyScribe does not serve, being
    /// neither built in nor installed, approved and enabled, so that
    /// [`Site::reloaded`] serves the site with the default theme. A theme
    /// its fault record disables counts as absent: the runtime falls back
    /// to the default theme for it exactly as for a missing one, as does one
    /// the registry revoked and a child whose parent is gone or revoked.
    pub(crate) fn theme_fallback(&self) -> bool {
        let stylesheet = self.option("stylesheet");
        if stylesheet == self.theme.slug() {
            return false;
        }
        let template = self.option("template");
        let served = self.extensions.as_deref().and_then(|runtime| {
            let themes = runtime.themes();
            hyscribe_ext::installed::theme(themes, &stylesheet, &template).filter(|installed| {
                let parent =
                    hyscribe_ext::installed::parent_revoked(themes, &stylesheet, &template);
                installed.approved
                    && !installed.disabled
                    && !hyscribe_ext::installed::revoked(installed)
                    && parent.is_none()
            })
        });
        served.is_none()
    }

    /// The stylesheet the block editor's preloads name: the site's own, or
    /// the theme the site is served with where it has none here.
    pub(crate) fn editor_stylesheet(&self) -> String {
        if self.theme_fallback() {
            self.theme.slug().to_string()
        } else {
            self.option("stylesheet")
        }
    }

    /// The themes installed in the themes folder, with what the Themes
    /// screen reads of each: its `style.css` headers and its screenshot.
    pub(crate) fn installed_themes(&self) -> Vec<hyscribe_admin::appearance::InstalledTheme> {
        use hyscribe_admin::appearance::{HEADER_BYTES, InstalledTheme, SCREENSHOTS};
        let Some(runtime) = self.extensions.as_deref() else {
            return Vec::new();
        };
        let found = hyscribe_ext::installed::themes(runtime.themes());
        found
            .into_iter()
            .map(|installed| {
                let public = installed.folder.join("public");
                let style = hyscribe_ext::installed::read_at_most(
                    &public.join("style.css"),
                    HEADER_BYTES as u64,
                );
                let screenshot = SCREENSHOTS
                    .into_iter()
                    .find(|extension| public.join(format!("screenshot.{extension}")).is_file());
                InstalledTheme {
                    slug: installed.manifest.id.clone(),
                    style: style.unwrap_or_default(),
                    screenshot,
                    package: listed(installed, None),
                }
            })
            .collect()
    }

    /// The extensions installed in the plugins folder, as the Plugins
    /// screen lists them at `now` (none without the folder), and whether
    /// the kept registry index is out of date.
    pub(crate) fn installed_plugins(&self, now: i64) -> (Vec<Plugin>, bool) {
        let runtime = self.extensions.as_deref();
        let found = runtime.map(|runtime| hyscribe_ext::installed::list(runtime.plugins()));
        let kept = self.registry.as_deref().map(|(folder, roots)| {
            let now = u64::try_from(now).unwrap_or_default();
            hyscribe_registry::kept::shown(folder, roots, now)
        });
        let index = kept.as_ref().and_then(|kept| kept.as_ref().ok()?.as_ref());
        let plugins = found.unwrap_or_default().into_iter();
        let plugins = plugins.map(|installed| listed(installed, index)).collect();
        (plugins, kept.is_some_and(|kept| kept.is_err()))
    }
}

/// The value of `name` in a query that may give only it: `None` for
/// another argument, `Some(None)` for none.
fn only_argument(query: &str, name: &str) -> Option<Option<String>> {
    let mut found = None;
    for (key, value) in query_strings(query)? {
        if key != name {
            return None;
        }
        found = Some(value);
    }
    Some(found)
}

/// The notice the Themes screen's arguments ask for, `None` for an argument
/// the screen does not take here.
fn themes_notice(query: &str) -> Option<ThemesNotice> {
    let (mut broken, mut activated, mut previewed) = (false, false, false);
    let (mut deleted, mut child) = (false, false);
    for (key, _) in query_strings(query)? {
        match key.as_str() {
            "broken" => broken = true,
            "activated" => activated = true,
            "previewed" => previewed = true,
            "deleted" => deleted = true,
            "delete-active-child" => child = true,
            _ => return None,
        }
    }
    Some(match (broken, activated, previewed) {
        (true, ..) => ThemesNotice::Broken,
        (_, true, true) => ThemesNotice::Previewed,
        (_, true, false) => ThemesNotice::Activated,
        _ if deleted => ThemesNotice::Deleted,
        _ if child => ThemesNotice::ActiveChild,
        _ => ThemesNotice::None,
    })
}

/// The headers of an admin screen: `nocache_headers()` and
/// `send_frame_options_header()`; every response has `wp_admin_headers()`'s.
fn screen_headers() -> Vec<(header::HeaderName, String)> {
    let mut headers = nocache();
    headers.push((header::CONTENT_TYPE, "text/html; charset=UTF-8".to_string()));
    headers.push((header::X_FRAME_OPTIONS, "SAMEORIGIN".to_string()));
    headers
}

/// The posts list's term, date and search filters, which `main_query()`
/// reads.
const FILTERS: [&str; 8] = [
    "m",
    "cat",
    "category_name",
    "tag",
    "post_format",
    "s",
    "exact",
    "sentence",
];

/// `WP_Query`'s `cat` once cleaned: sorted integers unless that leaves it
/// empty.
fn cat_var(raw: &str) -> String {
    let kept = kept_ids(raw);
    if is_empty_string(kept.as_bytes()) {
        return kept;
    }
    let ids: Vec<String> = sorted_ids(&kept).iter().map(i64::to_string).collect();
    ids.join(",")
}

/// The posts list's arguments, with the filters of `main_query()` for
/// them; `None` for a query with arguments not ported yet.
fn list_args(admin: &Admin, request_uri: &str) -> Option<ListArgs> {
    let query = request_uri.split_once('?').map_or("", |(_, query)| query);
    let args = parse_str(query.as_bytes());
    let mut list = ListArgs {
        settings: admin.settings.clone(),
        ..ListArgs::default()
    };
    // `is_base_request()`: no argument but `paged`, or only the post type
    // or a view mode.
    let mut named = 0;
    let mut added = false;
    let mut alone = false;
    let mut vars = HashMap::new();
    // The extensions' taxonomies, which `WP_Query` filters by through their
    // query variable, or `taxonomy` with `term`.
    let own: Vec<OwnTaxonomy> = hyscribe_model::hooks::taxonomies()
        .iter()
        .map(|own| OwnTaxonomy::registered(&own.name, &own.args))
        .collect();
    let mut chosen: Vec<(String, String)> = Vec::new();
    let mut notice = removable_query_args(false);
    notice.extend(REMOVABLE.map(<[u8]>::to_vec));
    for (key, value) in args.as_array().unwrap_or_default() {
        if !matches!(key, Key::String(key) if key == b"paged") {
            named += 1;
        }
        if let (Key::String(key), Value::String(value)) = (key, value) {
            let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
            list.asked.insert(text(key), text(value));
        }
        match (key, value) {
            (Key::String(key), Value::String(value)) if key == b"post_status" => {
                list.status = String::from_utf8(value.clone()).ok()?;
            }
            (Key::String(key), Value::String(value)) if key == b"post_type" => {
                list.post_type = PostType::named(value, admin.own_types())?;
                alone = true;
            }
            (Key::String(key), Value::String(value)) if key == b"mode" => {
                let mode = String::from_utf8(value.clone()).ok()?;
                alone = !is_empty_string(mode.as_bytes());
                list.mode = Some(mode);
            }
            (Key::String(key), Value::String(value)) if key == b"paged" => {
                list.paged = Some(String::from_utf8(value.clone()).ok()?);
            }
            (Key::String(key), Value::String(value))
                if [&b"author"[..], b"all_posts", b"show_sticky"].contains(&key.as_slice())
                    || FILTERS.iter().any(|name| name.as_bytes() == key) =>
            {
                let value = String::from_utf8(value.clone()).ok()?;
                let name = String::from_utf8_lossy(key).into_owned();
                match name.as_str() {
                    "author" => list.author = Some(value),
                    "all_posts" => list.all_posts = Some(value),
                    "show_sticky" => list.show_sticky = !is_empty_string(value.as_bytes()),
                    _ => {
                        match name.as_str() {
                            "m" => list.m = value.clone(),
                            "post_format" => list.post_format = value.clone(),
                            "cat" => list.cat = cat_var(&value),
                            "s" => list.search = Some(value.clone()),
                            _ => {}
                        }
                        vars.insert(name, value);
                    }
                }
            }
            // `taxonomy` with `term`, which `WP_Query` filters by.
            (Key::String(key), Value::String(value)) if key == b"taxonomy" || key == b"term" => {
                let value = String::from_utf8(value.clone()).ok()?;
                vars.insert(String::from_utf8_lossy(key).into_owned(), value);
            }
            // An extension taxonomy's query variable: one slug; lists and
            // paths of terms are not ported.
            (Key::String(key), Value::String(value))
                if own
                    .iter()
                    .any(|t| t.query_var.as_deref().map(str::as_bytes) == Some(key)) =>
            {
                let value = String::from_utf8(value.clone()).ok()?;
                if value.contains(['+', ',', '/']) {
                    return None;
                }
                let taxonomy = own
                    .iter()
                    .find(|t| t.query_var.as_deref().map(str::as_bytes) == Some(key));
                if let Some(taxonomy) = taxonomy.filter(|_| !is_empty_string(value.as_bytes())) {
                    chosen.push((taxonomy.name.clone(), value));
                }
            }
            (Key::String(key), Value::String(value)) if key == b"orderby" || key == b"order" => {
                let value = Some(String::from_utf8(value.clone()).ok()?);
                if key == b"orderby" {
                    list.orderby = value;
                } else {
                    list.order = value;
                }
            }
            // The arguments of a bulk action's notice; `skipped` has none.
            (Key::String(key), Value::String(value))
                if key == b"ids"
                    || key == b"skipped"
                    || BULK.iter().any(|b| b.as_bytes() == key) =>
            {
                let value = Some(String::from_utf8(value.clone()).ok()?);
                match BULK
                    .iter()
                    .zip(&mut list.counts)
                    .find(|(b, _)| b.as_bytes() == key)
                {
                    Some((_, count)) => *count = value,
                    None if key == b"ids" => list.ids = value,
                    None => {}
                }
            }
            // The form's own fields: no action chosen, the list not read from them.
            (Key::String(key), Value::String(value))
                if [&b"action"[..], b"action2"].contains(&key.as_slice()) && value == b"-1" => {}
            (Key::String(key), Value::String(value)) if key == b"_wp_http_referer" => {
                list.sent_back = !is_empty_string(value);
            }
            // What a bulk action leaves of its request, which the list does not read.
            (Key::String(key), _)
                if [
                    &b"_wpnonce"[..],
                    b"filter_action",
                    b"doaction",
                    b"screen",
                    b"sticky",
                    b"post_category",
                    b"tax_input",
                    b"post_parent",
                    b"page_template",
                    b"keep_private",
                ]
                .contains(&key.as_slice()) => {}
            // Only an extension's list has arguments core does not read, which
            // its hooks may; any list has those of a notice.
            (Key::String(key), _)
                if !crate::rewrite::is_query_var(&String::from_utf8_lossy(key))
                    && !admin
                        .site
                        .rewriter
                        .type_query_vars()
                        .any(|var| var.as_bytes() == key) =>
            {
                added |= !notice.iter().any(|arg| arg == key);
            }
            _ => return None,
        }
    }
    if added && list.post_type.own().is_none() {
        return None;
    }
    list.base = named == 0 || named == 1 && alone;
    // `taxonomy` with `term` of an extension's taxonomy filters as its query
    // variable does.
    let own_taxonomy = vars
        .get("taxonomy")
        .cloned()
        .filter(|taxonomy| own.iter().any(|t| t.name == *taxonomy));
    if let Some(taxonomy) = own_taxonomy {
        vars.remove("taxonomy");
        let term = vars.remove("term").unwrap_or_default();
        if !is_empty_string(term.as_bytes()) {
            chosen.push((taxonomy, term));
        }
    }
    if !vars.is_empty() {
        let (query, resolved) = admin
            .reads
            .reads
            .wait(crate::main_query(admin.site, &vars, false));
        list.filters = PostQuery {
            terms: query.terms,
            year: query.year,
            month: query.month,
            day: query.day,
            time: query.time,
            search: query.search,
            exact: query.exact,
            sentence: query.sentence,
            search_count: query.search_count,
            // The admin's searches are a logged in user's.
            logged_in: true,
            ..PostQuery::default()
        };
        // `WP_Query` sets `cat` to the queried category.
        if let Some((Taxonomy::Category, term)) = resolved.archive.as_ref().and_then(Archive::term)
        {
            list.cat = term.id.to_string();
        }
    }
    for (taxonomy, slug) in chosen {
        let terms = admin.reads.reads.wait(admin.site.db.find_terms(
            &[(
                taxonomy.clone(),
                hyscribe_render::formatting::sanitize_title(slug.as_bytes()),
            )],
            &[],
        ));
        let found = terms.into_iter().map(|(_, term)| term.id).collect();
        // `include_children` of a hierarchical taxonomy.
        let found = match own.iter().find(|t| t.name == taxonomy) {
            Some(own) if own.hierarchical => {
                let name = format!("{taxonomy}_children");
                let tree = admin.reads.reads.wait(admin.site.option_by_name(&name));
                let tree = tree.and_then(|tree| hyscribe_phpser::decode(&tree).ok());
                crate::query::with_children(&tree.unwrap_or(Value::Null), found)
            }
            _ => found,
        };
        list.filters.terms.push(hyscribe_model::TermFilter {
            taxonomy,
            terms: found,
            exclude: false,
        });
    }
    Some(list)
}

/// `get_site_icon_url( $size )` outside the admin, as the login screen and
/// the feeds ask: no `admin_init`, and the viewer stays who they are.
pub(crate) fn site_icon(reads: &LoginReads, size: i64) -> Option<Vec<u8>> {
    let admin = Admin::reading(reads, reads.site, hyscribe_model::User::default());
    hyscribe_admin::media::site_icon_url(&admin, size)
}

/// The screen at `path` for `admin`, `None` for one not ported yet.
/// The block editor's page of the post the view wrote its edit lock for,
/// once every preload is answered; `None` before. A `new` one has the fields
/// its address names.
fn block_editor(admin: &Admin, request: &Request, new: Option<&NewPostArgs>) -> Option<Answer> {
    block_editor_with(admin, request, new, &rest_preloads(admin, request))
}

/// The classic editor's page of the post the view opened, or the denial of a
/// user the menu turns away; `None` before.
fn classic_page(
    admin: &Admin,
    opened: &Opened,
    request: &Request,
    new: Option<&NewPostArgs>,
) -> Option<Answer> {
    let mut post = admin.classic.clone()?;
    if let Some(new) = new {
        new.fill(&mut post);
    }
    let page = editing(post.id, || classic_editor(admin, &post, opened, request));
    Some(Answer::from_page(page))
}

/// `page` made with the global `$post` of an editing screen, which its hooks
/// read from `admin_enqueue_scripts` on: a new post's is its draft.
fn editing<R>(post: u64, page: impl FnOnce() -> R) -> R {
    let global = Global {
        post: Some(post),
        ..Global::default()
    };
    publishing(global, page)
}

/// What answers the editors' preloads, `None` where one is not ported.
pub(super) type Preloads<'a> = dyn Fn(&[(&'static str, String)]) -> Option<Value> + 'a;

/// The REST API's answers to the editors' preloads for `admin`.
fn rest_preloads<'a>(
    admin: &'a Admin,
    request: &'a Request,
) -> impl Fn(&[(&'static str, String)]) -> Option<Value> + 'a {
    let host = request.origin.rsplit("//").next().unwrap_or_default();
    let agent = request.browser.user_agent;
    move |paths| crate::rest::preloads(admin.reads, (admin.user.id, host, agent), paths)
}

/// [`block_editor`] with the preloads `preloads` answers.
fn block_editor_with(
    admin: &Admin,
    request: &Request,
    new: Option<&NewPostArgs>,
    preloads: &Preloads,
) -> Option<Answer> {
    let (id, styles, lock) = admin.edited.as_ref()?;
    let mut post = admin.full_post(*id)?;
    if let Some(new) = new {
        new.fill(&mut post);
    }
    let stylesheet = admin.site.editor_stylesheet();
    let edit_theme = admin.can("edit_theme_options");
    let paths = preload_paths(&post, &admin.own_types(), *styles, edit_theme, &stylesheet);
    let preloads = preloads(&paths)?;
    let editing = hyscribe_admin::editor::form::Editing {
        post: &post,
        lock,
        browser: request.browser,
        uri: request.uri,
    };
    let page = self::editing(*id, || {
        hyscribe_admin::editor::page::editor_page(admin, &editing, &preloads, request)
    });
    Some(Answer::from_page(page))
}

/// `export.php`'s download: the WXR file `export_wp()` writes for the
/// screen's `content` and filters, with the headers it sends. `None` when
/// the query has no `download`, of any value, or holds a list where PHP
/// reads a text,
/// which the screen's other arguments answer as before, and for a view the
/// router did not start, which has no site to share. Only a user who may
/// `export` gets it; it writes nothing. A read that fails before the file's
/// first byte is the error page; one after cuts the download short.
fn export_download(admin: &Admin, query: &str) -> Option<Response> {
    let parsed = parse_str(query.as_bytes());
    let entries = entries(Some(&parsed));
    let download = Key::String(b"download".to_vec());
    // `isset( $_GET['download'] )`: a list is set too.
    entries.iter().find(|(key, _)| *key == download)?;
    let mut pairs = Vec::new();
    for (key, value) in entries.iter().filter(|(key, _)| *key != download) {
        let Value::String(value) = value else {
            return None;
        };
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        pairs.push((text(&key.to_php_string()), text(value)));
    }
    let get = |name: &str| {
        pairs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    };
    if !admin.can("export") {
        return Some(denied(
            admin,
            "Sorry, you are not allowed to export the content of this site.",
        ));
    }
    // `(int) $_GET[...]`: a negative author is one no post has.
    let id = |name: &str| match Value::String(get(name).unwrap_or_default().into()).to_int() {
        0 => None,
        n => Some(u64::try_from(n).ok()),
    };
    let author = |name: &str| id(name).map(|id| id.unwrap_or(u64::MAX));
    let args = match get("content") {
        None | Some("all") => export::Args::of("all"),
        Some("posts") => export::Args {
            // `include` of `get_terms()` reads ids with `absint()`.
            category: match Value::String(get("cat").unwrap_or_default().into()).to_int() {
                0 => None,
                n => Some(n.unsigned_abs()),
            },
            author: author("post_author"),
            start_date: get("post_start_date"),
            end_date: get("post_end_date"),
            status: get("post_status"),
            ..export::Args::of("post")
        },
        Some("pages") => export::Args {
            author: author("page_author"),
            start_date: get("page_start_date"),
            end_date: get("page_end_date"),
            status: get("page_status"),
            ..export::Args::of("page")
        },
        Some("attachment") => export::Args {
            start_date: get("attachment_start_date"),
            end_date: get("attachment_end_date"),
            ..export::Args::of("attachment")
        },
        Some(other) => export::Args::of(other),
    };
    // The file is read after the request ends, as fast as the client takes
    // it, so its reads go without the request's time limit.
    let site = Arc::new(admin.shared.as_ref()?.with_long_reads());
    let handle = Handle::current();
    let locale = admin.reads.locale(admin.user.id);
    let registered = site
        .running
        .as_ref()
        .map_or_else(Default::default, |running| export::Registered {
            post_types: running.request.post_types(),
            taxonomies: running.request.taxonomies(),
        });
    // `rss2_site_icon()`'s title, `get_wp_title_rss()`: the document title
    // of an admin request, which has no query, so the site's name.
    let icon = hyscribe_admin::media::site_icon_url(admin, 32).map(|url| {
        let title = hyscribe_render::head::DocumentTitle {
            title: String::new(),
            page: None,
            context: hyscribe_render::head::Context::Site(site.name()),
        };
        hyscribe_render::export::Icon {
            url,
            title: title.get(),
        }
    });
    let Ok(download) = export::start(&site, &handle, &args, (&locale, icon), registered) else {
        // As the admin's other screens: no detail of the error is shown.
        return Some(died(
            admin,
            StatusCode::INTERNAL_SERVER_ERROR,
            "Database error.",
        ));
    };
    let charset =
        String::from_utf8_lossy(&admin.reads.reads.option("blog_charset").unwrap_or_default())
            .into_owned();
    let mut headers = nocache();
    headers.push((
        header::HeaderName::from_static("content-description"),
        "File Transfer".to_string(),
    ));
    headers.push((
        header::CONTENT_DISPOSITION,
        format!(
            "attachment; filename={}",
            export::file_name(admin.site, &handle, admin.reads.now)
        ),
    ));
    headers.push((header::CONTENT_TYPE, format!("text/xml; charset={charset}")));
    let mut answer = response(StatusCode::OK, headers, Vec::new());
    *answer.body_mut() = axum::body::Body::new(export::Streamed::new(site, handle, download));
    Some(answer)
}

/// The pairs of a query string, as `parse_str()` reads them.
fn query_pairs(query: &str) -> Vec<(hyscribe_phpser::Key, Value)> {
    parse_str(query.as_bytes())
        .as_array()
        .unwrap_or_default()
        .to_vec()
}

/// The page of the boot screen `boot` once its preloads, which `preloads`
/// answers, are; `None` before. The plugins route is not ported, so the
/// Connectors screen goes without the preloads of its plugin records.
fn boot_with(admin: &Admin, boot: Boot, request: &Request, preloads: &Preloads) -> Option<Answer> {
    let paths = |plugins| hyscribe_admin::boot::preload_paths(boot, plugins);
    let preloads = preloads(&paths(true)).or_else(|| preloads(&paths(false)))?;
    let page = hyscribe_admin::boot::boot_page(admin, boot, &preloads, request);
    Some(Answer::from_page(page))
}

/// The site editor's page `query` asks for, once its view found or wrote
/// the theme's global styles post and every preload is answered; `None`
/// before.
fn site_editor_page(admin: &Admin, query: &str, request: &Request) -> Option<Answer> {
    site_editor_with(admin, query, request, &rest_preloads(admin, request))
}

/// [`site_editor_page`] with the preloads `preloads` answers.
fn site_editor_with(
    admin: &Admin,
    query: &str,
    request: &Request,
    preloads: &Preloads,
) -> Option<Answer> {
    use hyscribe_admin::site_editor::{context_post, preload_paths, site_editor_page};
    let styles = admin.styles?;
    let post = context_post(admin, query)?;
    let stylesheet = admin.site.option("stylesheet");
    let paths = preload_paths(post.as_ref(), styles, &stylesheet, query);
    let preloads = preloads(&paths)?;
    let page = site_editor_page(admin, post.as_ref(), &preloads, request);
    Some(Answer::from_page(page))
}

pub(crate) fn screen(
    admin: &Admin,
    path: &str,
    request_uri: &str,
    url: &str,
    origin: &str,
    browser: &Browser,
) -> Option<Response> {
    // The screens with the media library's templates or its list, which
    // `MEDIA_TRASH` changes, are not ported with it.
    let media = ["upload", "post", "post-new", "options-general"];
    let screen = path.strip_prefix("/hs-admin/").unwrap_or_default();
    if admin.site.constants.media_trash && media.contains(&screen) {
        return None;
    }
    let canonical = saves::text(&without_removable(url.as_bytes()));
    let raw = String::from_utf8_lossy(&stripslashes(request_uri.as_bytes())).into_owned();
    let query = raw.split_once('?').map_or("", |(_, query)| query);
    // `wp_set_up_cross_origin_isolation()`, on the screen's `load-` action.
    let isolated = isolation_screen(admin, screen, query).filter(|isolated| {
        // `is_ssl()`: the request's own scheme.
        let secure = origin.starts_with("https://");
        let request = hyscribe_admin::isolation::Request {
            client_side_media: hyscribe_admin::isolation::client_side_media(secure, origin),
            user_agent: browser.user_agent,
            can_upload: admin.can("upload_files"),
            query,
        };
        hyscribe_admin::isolation::sends_header(*isolated, &request)
    });
    let browser = &Browser {
        isolated: isolated.is_some(),
        ..*browser
    };
    let request = Request {
        canonical: &canonical,
        origin,
        uri: request_uri,
        browser,
    };
    let extension = || extension_screen(admin, screen, query, &request);
    if let Some(response) = plain_screen(admin, screen).or_else(extension) {
        return Some(response);
    }
    // The Settings screens are sent back with `settings-updated` or `updated` alone.
    let settings = || {
        let back = only_argument(query, "settings-updated").or(only_argument(query, "updated"));
        back.map(drop)
    };
    let answer = match path {
        "/hs-admin/options-general" | "/hs-admin/options-writing" | "/hs-admin/options-reading" => {
            settings()?;
            match path {
                "/hs-admin/options-general" => general(admin, &request),
                "/hs-admin/options-writing" => writing(admin, &request),
                _ => reading(admin, &request),
            }
        }
        // The Policy Guide tab is PHP's own file, `privacy-policy-guide.php`.
        "/hs-admin/options-privacy"
            if lookup(&query_pairs(query), "tab").and_then(Value::as_bytes)
                == Some(b"policyguide") =>
        {
            settings_more::privacy_policy_guide(admin, &request)
        }
        "/hs-admin/options-discussion"
        | "/hs-admin/options-media"
        | "/hs-admin/options-permalink"
        | "/hs-admin/options-privacy" => {
            // "Use This Page" shows the screen in its own answer.
            if admin.privacy.is_none() {
                settings()?;
            }
            let screen = match path {
                "/hs-admin/options-discussion" => settings_more::discussion,
                "/hs-admin/options-media" => settings_more::media,
                "/hs-admin/options-permalink" => settings_more::permalink,
                _ => settings_more::privacy,
            };
            screen(admin, &request)
        }
        "/hs-admin/about" => Answer::from_page(about(admin, Tab::About, &request)),
        "/hs-admin/credits" => Answer::from_page(about(admin, Tab::Credits, &request)),
        "/hs-admin/freedoms" => {
            // `freedoms.php` sends the old privacy notice link to its screen.
            if lookup(&query_pairs(query), "privacy-notice").is_some() {
                let to = BarSite::admin_url(admin, "privacy.php");
                let status = StatusCode::MOVED_PERMANENTLY;
                return Some(redirect_with(status, screen_headers(), to.as_bytes()));
            }
            Answer::from_page(about(admin, Tab::Freedoms, &request))
        }
        "/hs-admin/privacy" => Answer::from_page(about(admin, Tab::Privacy, &request)),
        "/hs-admin/contribute" => Answer::from_page(about(admin, Tab::Contribute, &request)),
        // Neither is isolated, and one whose preloads are not ported is not served.
        "/hs-admin/font-library" | "/hs-admin/options-connectors" => {
            let boot = if path == "/hs-admin/font-library" {
                Boot::FontLibrary
            } else {
                Boot::Connectors
            };
            let preloads = rest_preloads(admin, &request);
            return boot_with(admin, boot, &request, &preloads).map(|answer| served(admin, answer));
        }
        "/hs-admin/tools" => Answer::from_page(tools::tools(admin, &request)),
        "/hs-admin/widgets" if blocks_screen(admin) => {
            use hyscribe_admin::widgets::{block_widgets, preload_paths};
            // The routes store what the theme's sidebars change.
            let preloads = rest_preloads(admin, &request)(&preload_paths())?;
            block_widgets(admin, &preloads, &request)
        }
        "/hs-admin/widgets" => widgets(admin, query, &request)?,
        "/hs-admin/customize" => customize::customize(admin, query, &request)?,
        "/hs-admin/export-personal-data" | "/hs-admin/erase-personal-data" => {
            let requests = match path {
                "/hs-admin/export-personal-data" => Requests::Export,
                _ => Requests::Erase,
            };
            let parsed;
            let args = match &admin.requests {
                Some(args) => args,
                None => {
                    parsed = RequestsArgs::parse(query)?;
                    &parsed
                }
            };
            let answer = privacy_requests(admin, requests, args, &request);
            return answer.map(|answer| served(admin, answer));
        }
        // Their arguments and actions are not ported, but the Themes
        // screen's notices.
        "/hs-admin/themes" | "/hs-admin/import" | "/hs-admin/export" => {
            if let Some(download) = (path == "/hs-admin/export")
                .then(|| export_download(admin, query))
                .flatten()
            {
                return Some(download);
            }
            let notice = (path == "/hs-admin/themes")
                .then(|| themes_notice(query))
                .flatten();
            if request_uri.contains('?') && notice.is_none() {
                return None;
            }
            match path {
                "/hs-admin/themes" => themes(admin, &request, notice.unwrap_or_default()),
                "/hs-admin/import" => tools::import(admin, &request),
                _ => tools::export(admin, &request),
            }
        }
        // Their actions are not ported.
        "/hs-admin/upload" => upload(admin, &LibraryArgs::parse(query)?, &request)?,
        "/hs-admin/media-new" => {
            let args = NewArgs::parse(query, admin.settings.clone())?;
            media_new(admin, &args, &request)
        }
        // An attachment's edit screen, or the editor of the post's type.
        "/hs-admin/post" => {
            let args = AttachmentArgs::parse(query, admin.referer.clone())?;
            // The view takes the user's edit lock, which shadow mode does not.
            if admin.site.writer.is_none() && views::free_attachment(admin, query).is_some() {
                return None;
            }
            let opened = Opened {
                new: false,
                message: args.message.as_deref(),
                revision: args.revision.as_deref(),
                referer: args.referer.as_deref(),
            };
            editing(
                saves::id_of(Some(&Value::String(args.post.clone().into()))),
                || attachment_edit(admin, &args, &request),
            )
            .or_else(|| classic_page(admin, &opened, &request, None))
            .or_else(|| block_editor(admin, &request, None))?
        }
        "/hs-admin/post-new" => {
            let args = NewPostArgs::parse(query)?;
            let opened = Opened {
                new: true,
                message: args.message.as_deref(),
                revision: args.revision.as_deref(),
                referer: admin.referer.as_deref(),
            };
            hyscribe_admin::editor::post_new(admin, &args)
                .or_else(|| classic_page(admin, &opened, &request, Some(&args)))
                .or_else(|| block_editor(admin, &request, Some(&args)))?
        }
        "/hs-admin/revision" => hyscribe_admin::revisions::revision(admin, query, &request)?,
        // Nobody may update here (the updates are HyScribe's releases;
        // `update_core` is never granted): refused as PHP refuses the menu.
        "/hs-admin/update-core" => Answer::from_page(None),
        "/hs-admin/plugin-install" => install::screen(admin, query, &request)?,
        // The installed extensions listed.
        "/hs-admin/plugins" => {
            let (installed, stale) = admin.site.installed_plugins(admin.reads.now);
            plugins(
                admin,
                &request,
                (&installed, stale),
                &PluginArgs::parse(query)?
                    .vouched(|nonce, action| ActionSite::verify_nonce(admin, nonce, action)),
            )?
        }
        "/hs-admin/site-health" if !admin.can("view_site_health_checks") => Answer::from_page(None),
        // The Status tab with HyScribe's own checks, and the Info tab of a
        // theme the site has.
        "/hs-admin/site-health" => {
            let tab = only_argument(query, "tab")?;
            let template = admin.active_theme().template_slug();
            let whole = admin.site.option("template") == template && !admin.site.theme_fallback();
            // An empty tab is the Status tab, as the Info tab links it.
            match tab.as_deref() {
                None | Some("") => Answer::from_page(status(admin, &request)),
                Some("debug") if whole => Answer::from_page(info(admin, &request)),
                Some(_) => return None,
            }
        }
        // The menu holds another address where it links the patterns alone, so
        // the screen's own check refuses.
        "/hs-admin/site-editor" if !admin.can("edit_theme_options") => {
            match MenuUser::classic_editor(admin) {
                None | Some("site-editor.php") => Answer::from_page(None),
                Some(_) => Answer::Denied(
                    "<h1>You need a higher level of permission.</h1><p>Sorry, you are not allowed to edit theme options on this site.</p>",
                ),
            }
        }
        "/hs-admin/site-editor" if admin.site.theme_fallback() => {
            return Some(died(
                admin,
                StatusCode::NOT_IMPLEMENTED,
                SITE_EDITOR_FALLBACK,
            ));
        }
        "/hs-admin/site-editor" => hyscribe_admin::site_editor::site_editor(query, request_uri)
            .or_else(|| site_editor_page(admin, query, &request))?,
        "/hs-admin/profile" => profile(admin, &edit_args(admin, query)?, &request)?,
        "/hs-admin/user-edit" => user_edit(admin, &edit_args(admin, query)?, &request)?,
        "/hs-admin/user-new" => {
            let (mut update, mut user_id) = (None, None);
            for (key, value) in query_strings(query)? {
                match key.as_str() {
                    "update" => update = Some(value),
                    "user_id" => user_id = Some(value),
                    // The refused save's own request, which the form shown again reads.
                    _ if admin.again.is_some() => {}
                    _ => return None,
                }
            }
            let args = (update.as_deref(), user_id.as_deref());
            let again = admin.again.as_ref();
            let again = again.map(|again| (&again.messages[..], &again.post[..]));
            hyscribe_admin::user_new::user_new(admin, args, &request, again)
        }
        // Past its checks, the deletion asks for its confirmation.
        "/hs-admin/users" if is_deletion(query) => {
            delete_users(admin, &delete_args(query)?, &request)?
        }
        "/hs-admin/users" => users(admin, &user_args(query)?, &request),
        "/hs-admin/" | "/hs-admin/index" => {
            // `welcome` saves the welcome panel's option for a user who sees
            // it, which shadow mode does not.
            let welcome = parse_str(query.as_bytes()).get_str("welcome").is_some();
            if welcome && admin.can("edit_theme_options") && admin.welcome.is_none() {
                return None;
            }
            Answer::from_page(dashboard(admin, &request))
        }
        // Only the edit screen is ported of `comment.php`'s pages.
        "/hs-admin/comment" => {
            let mut id = None;
            for (key, value) in query_strings(query)? {
                match (key.as_str(), value.as_str()) {
                    ("action", "editcomment") => {}
                    ("c", _) => id = Some(crate::query::absint(&value)),
                    _ => return None,
                }
            }
            comment_edit(admin, id?, &request)?
        }
        "/hs-admin/edit-comments" => {
            let args = comment_args(query)?;
            // Only posts', pages' and attachments' comments are listed.
            let post = args
                .post
                .as_deref()
                .map(|p| Value::String(p.into()).to_int());
            let listed = post.and_then(|id| PostsSite::post(admin, id.unsigned_abs()));
            if listed.is_some_and(|post| {
                !["post", "page", "attachment"].contains(&post.post_type.as_str())
            }) {
                return None;
            }
            edit_comments(admin, &args, admin.settings.as_deref(), &request)?
        }
        "/hs-admin/edit-tags" => {
            let own = MenuUser::own_taxonomies(admin);
            if let Some(args) = term_args(query, &own) {
                edit_tags(admin, &args, &request)
            } else {
                let fields = parse_str(query.as_bytes());
                let name = fields.get_str("taxonomy").and_then(Value::as_bytes)?;
                own.iter()
                    .find(|tax| !tax.show_ui && tax.name.as_bytes() == name)?;
                Answer::Died("Sorry, you are not allowed to edit terms in this taxonomy.")
            }
        }
        "/hs-admin/term" => {
            let args = TermEditArgs::parse(
                query,
                admin.referer.clone(),
                &MenuUser::own_taxonomies(admin),
            )?;
            term_edit(admin, &args, &request)
        }
        "/hs-admin/edit" => match list_args(admin, &raw) {
            Some(args) => edit(admin, &args, &canonical, origin, request_uri, browser)?,
            None => unlisted(admin, query)?,
        },
        _ => return None,
    };
    let mut response = served(admin, answer);
    if isolated.is_some() {
        response.headers_mut().insert(
            header::HeaderName::from_static(hyscribe_admin::isolation::HEADER),
            HeaderValue::from_static(hyscribe_admin::isolation::VALUE),
        );
    }
    Some(response)
}

/// What `edit.php` answers for a post type that no extension registered or
/// that has no screen: it dies. `None` for a type that has a list, whose
/// arguments are not ported.
fn unlisted(admin: &Admin, query: &str) -> Option<Answer> {
    let fields = parse_str(query.as_bytes());
    let name = fields.get_str("post_type").and_then(Value::as_bytes)?;
    let name = String::from_utf8_lossy(name);
    if admin
        .own_types()
        .iter()
        .any(|own| own.name == name && !own.show_ui)
    {
        return Some(Answer::Died(
            "Sorry, you are not allowed to edit posts in this post type.",
        ));
    }
    (!hyscribe_admin::actions::post_type_known(admin, &name))
        .then_some(Answer::Died("Invalid post type."))
}

/// The screen of the three that WordPress 7.2 may isolate, if `screen` is
/// one (`wp_set_up_cross_origin_isolation()`).
fn isolation_screen(
    admin: &Admin,
    screen: &str,
    query: &str,
) -> Option<hyscribe_admin::isolation::Screen> {
    use hyscribe_admin::isolation::Screen;
    match screen {
        "media-new" => Some(Screen::MediaNew),
        // Where the block editor edits the post: its screen is the editor's
        // from the load action on.
        "post" | "post-new" => {
            let get = hyscribe_phpser::parse_str(query.as_bytes());
            let post_type = if screen == "post" {
                let id = get.get_str("post").map_or(0, Value::to_int);
                u64::try_from(id)
                    .ok()
                    .and_then(|id| admin.full_post(id))
                    .map(|post| post.post_type)
            } else {
                Some(match get.get_str("post_type") {
                    Some(Value::String(kind)) => String::from_utf8_lossy(kind).into_owned(),
                    _ => "post".into(),
                })
            };
            post_type
                .filter(|kind| kind == "post" || kind == "page")
                .map(|_| Screen::Editor)
        }
        "upload" => {
            let args = LibraryArgs::parse(query)?;
            let grid = hyscribe_admin::media::library_mode(admin, &args) == "grid";
            Some(Screen::Library { grid })
        }
        // The block widgets editor's screen is the block editor's; the menu
        // lists only the classic screen, so `admin.php` lets every user in.
        "widgets" if hyscribe_admin::widgets::block_editor(admin) => Some(Screen::Editor),
        // `admin.php` turns away a user the menu does not let in before the
        // screen's `load-` action runs.
        "site-editor" if admin.can("edit_theme_options") => Some(Screen::SiteEditor {
            block_theme: hyscribe_admin::page::has_block_theme(admin),
        }),
        _ => None,
    }
}

/// The response that serves a screen's answer.
fn served(admin: &Admin, answer: Answer) -> Response {
    match answer {
        Answer::Page(html) => response(StatusCode::OK, screen_headers(), html.into_bytes()),
        Answer::Redirect(to) => redirect(screen_headers(), to.as_bytes()),
        Answer::Denied(message) => denied(admin, message),
        Answer::Forbidden(message) => denied(admin, &message),
        Answer::Died(message) => died(admin, StatusCode::INTERNAL_SERVER_ERROR, message),
        Answer::Missing(message) => died(admin, StatusCode::NOT_FOUND, message),
        Answer::Conflict(message) => died(admin, StatusCode::CONFLICT, message),
        Answer::DiedRedirecting(to, message) => {
            let body = hyscribe_admin::die::page(admin.reads.public(), DIED, &message);
            let headers = redirecting(screen_headers(), to.as_bytes());
            response(StatusCode::INTERNAL_SERVER_ERROR, headers, body)
        }
        // `save()` shows the screens these two ask for.
        Answer::Again(_) | Answer::PrivacySaved(_) => not_ported(),
    }
}

/// What the Site Editor says on a site whose theme is not installed here:
/// its saves would go to the theme the site is shown with, not to the
/// site's own.
const SITE_EDITOR_FALLBACK: &str = "The Site Editor is not available while the site's theme is not installed here. The site is shown with the Ipsum theme, and the editor's saves would go to Ipsum instead of your theme. Install the theme or activate another one under Appearance > Themes.";

/// The title of `wp_die()`'s page on an admin screen.
const DIED: &str = "HyScribe &rsaquo; Error";

/// `wp_die( $message, 403 )` on an admin screen.
fn denied(admin: &Admin, message: &str) -> Response {
    died(admin, StatusCode::FORBIDDEN, message)
}

/// `wp_die( $message )` with `status` on an admin screen.
fn died(admin: &Admin, status: StatusCode, message: &str) -> Response {
    let body = hyscribe_admin::die::page(admin.reads.public(), DIED, message);
    response(status, screen_headers(), body)
}

/// What an action past its checks came to.
enum Saved {
    /// The answer.
    Done(Response),
    /// A user form refused, or the Privacy screen after "Use This Page": the
    /// screen is shown, as `admin.again` and `admin.privacy` say.
    Again,
}

/// Whether `action` of `screen` saves a user form, which is shown again when
/// the save is refused; the email links of the profile save no form.
fn saves_user_form(screen: &str, action: &[u8]) -> bool {
    matches!(screen, "user-edit" | "profile") && action == b"update"
}

/// The answer to an action past its checks: 501 without a handler, shadow
/// mode's `wp_die()` without a writer, else the handler's in one action.
fn save(admin: &mut Admin, screen: &str, asked: &Asked) -> Saved {
    if matches!(screen, "export-personal-data" | "erase-personal-data") {
        let Some(writer) = &admin.site.writer else {
            return Saved::Done(not_ported());
        };
        let saved = saves::requests::save(writer, asked, admin);
        return match Handle::current().block_on(saved) {
            Ok(args) => {
                admin.requests = Some(args);
                Saved::Again
            }
            Err(err) => Saved::Done(failed(admin, err)),
        };
    }
    let action = hyscribe_admin::actions::action(screen, asked);
    let Some(handler) = saves::handler(screen, &action) else {
        return Saved::Done(not_ported());
    };
    let Some(writer) = &admin.site.writer else {
        return Saved::Done(denied(admin, READ_ONLY));
    };
    if saves_user_form(screen, &action) {
        // Read before the action's transaction, which a form that cannot be
        // shown again must not commit.
        let user = asked.request("user_id").map_or(0, hyscribe_phpser::absint);
        let user = if user == 0 { asked.user } else { user };
        admin.form_shown = hyscribe_admin::profile::form_renders(admin, user);
    }
    // Held until the activation is committed, so that no deletion uninstalls
    // the plugin meanwhile.
    let runtime = admin.site.extensions.as_deref();
    let activating = runtime.filter(|_| screen == "plugins" && action == b"activate");
    let locked = activating
        .map(|runtime| hyscribe_ext::installed::lock_activation(runtime.plugins()))
        .transpose();
    let _held = match locked {
        Ok(held) => held,
        Err(why) => return Saved::Done(crate::html(crate::database_error(admin.site, &why))),
    };
    let act = |admin: &Admin| {
        let begun = async { saves::act(writer.begin().await, handler, asked, admin).await };
        Handle::current().block_on(begun)
    };
    if action == b"post-quickdraft-save" {
        return Saved::Done(quick_draft(admin, writer, asked, act));
    }
    match act(admin) {
        Ok(Answer::Again(messages)) => {
            let text = |name| {
                let value = asked.request(name).map(Value::to_php_string);
                value.map(|value| String::from_utf8_lossy(&value).into_owned())
            };
            // `absint( $_REQUEST['user_id'] )`, which an array makes 1.
            let user = asked.request("user_id").filter(|id| !id.is_empty());
            admin.again = Some(Again {
                messages,
                post: asked.post.to_vec(),
                user_id: user.map(|id| hyscribe_phpser::absint(id).to_string()),
                referer: text("wp_http_referer"),
            });
            Saved::Again
        }
        Ok(Answer::PrivacySaved(saved)) => {
            admin.privacy = Some(saved);
            Saved::Again
        }
        Ok(answer) => {
            let running = admin.site.running.as_ref();
            let saved = running.and_then(|r| crate::extensions::lock(&r.fields.saved).take());
            if saved.is_some() {
                *crate::extensions::lock(&admin.site.settings_return) = saved;
            }
            Saved::Done(served(admin, answer))
        }
        Err(err) => Saved::Done(failed(admin, err)),
    }
}

/// An `admin-ajax.php` action past its checks, as [`save`]: 501 without a
/// handler, and shadow mode's `wp_die()` is the message alone.
fn ajax_save(admin: &Admin, asked: &Asked) -> Response {
    let action = asked.request("action").map(Value::to_php_string);
    let Some(handler) = saves::ajax_handler(&action.unwrap_or_default()) else {
        return not_ported();
    };
    let Some(writer) = &admin.site.writer else {
        return ajax_text(StatusCode::FORBIDDEN, HTML, READ_ONLY.into());
    };
    let saved = Handle::current()
        .block_on(async { saves::act(writer.begin().await, handler, asked, admin).await });
    match saved {
        Ok(answer) => saves::ajax_served(admin, asked, answer),
        Err(err) => failed(admin, err),
    }
}

/// `wp_ajax_generate_password()`, and `wp_ajax_nopriv_generate_password()`
/// for a visitor: `wp_send_json_success( wp_generate_password( 24 ) )`.
/// The kernel's random source does not fail in practice; if it did, the
/// suggestion would be empty.
fn generated_password() -> Response {
    let password = hyscribe_auth::generate_password(24, true).unwrap_or_default();
    let json = object(vec![
        ("success", Value::Bool(true)),
        ("data", text(password)),
    ]);
    ajax_text(StatusCode::OK, JSON, json_encode(&json).unwrap_or_default())
}

/// The type of `admin-ajax.php`'s answers but for XML and JSON.
const HTML: &str = "text/html; charset=UTF-8";

/// The type of `WP_Ajax_Response::send()`'s answers.
const XML: &str = "text/xml; charset=UTF-8";

/// The type of `wp_send_json()`'s answers.
const JSON: &str = "application/json; charset=UTF-8";

/// The answer to a write function's error: 501 for what is not ported,
/// text `wpdb` refuses among it, else the database error page.
fn failed(admin: &Admin, err: hyscribe_write::Error) -> Response {
    match err {
        hyscribe_write::Error::Unported(_) | hyscribe_write::Error::InvalidText(_) => not_ported(),
        err => crate::html(crate::database_error(admin.site, &format!("{err:?}"))),
    }
}

/// `post.php`'s Quick Draft once checked: saved by `act` with a valid
/// nonce and a title or content, then the form, a page view, with its notice.
fn quick_draft(
    admin: &mut Admin,
    writer: &hyscribe_db::Writer,
    asked: &Asked,
    act: impl FnOnce(&Admin) -> Result<Answer, hyscribe_write::Error>,
) -> Response {
    let nonce = asked.request("_wpnonce").map(Value::to_php_string);
    let verified = nonce.is_some_and(|nonce| ActionSite::verify_nonce(admin, &nonce, "add-post"));
    let notice = match hyscribe_admin::actions::quickdraft_filled(asked) {
        _ if !verified => (
            "Unable to submit this form, please refresh and try again.",
            "error",
        ),
        None => return not_ported(),
        Some(false) => (
            "Cannot create a draft post with empty title and content.",
            "error",
        ),
        Some(true) => match act(admin) {
            Ok(_) => {
                // The checks read the auto-draft the save made a draft.
                admin.posts.borrow_mut().clear();
                ("Draft created successfully.", "success")
            }
            Err(err) => return failed(admin, err),
        },
    };
    let view = views::quick_press(admin);
    let uri = String::from_utf8_lossy(asked.uri).into_owned();
    views::viewed(admin, writer, view, &|admin| {
        let form = hyscribe_admin::dashboard::quick_press(admin, &uri, Some(notice));
        response(StatusCode::OK, screen_headers(), form.into_bytes())
    })
}

/// `response` setting `cookies` too.
fn with_cookies(mut response: Response, cookies: Vec<String>) -> Response {
    for cookie in cookies {
        if let Ok(value) = HeaderValue::from_str(&cookie) {
            response.headers_mut().append(header::SET_COOKIE, value);
        }
    }
    response
}

/// The `wp-saving-post` cookie that tells the editor's script the post `id`
/// was saved, where the script sent its own.
fn saved_cookie(
    cookies: &[(Vec<u8>, Vec<u8>)],
    id: u64,
    now: i64,
    (names, https): (&Names, bool),
) -> Option<String> {
    let name = "wp-saving-post";
    let asked = cookie(cookies, name)? == format!("{id}-check").as_bytes();
    asked.then(|| {
        let path = format!("{}hs-admin", names.site_path());
        let value = format!("{id}-saved");
        crate::login::php_cookie(name, value.as_bytes(), (now + 86_400, now), &path, https)
    })
}

/// What an action reads of the request: `$_GET` and `$_POST`, unslashed.
fn action_request<'a>(
    site: &'a Site,
    asking: &'a Asking,
    get: &'a Value,
    uri: &'a [u8],
    (user, now): (u64, i64),
) -> Asked<'a> {
    Asked {
        get: entries(Some(get)),
        post: entries(asking.form),
        referer: asking
            .headers
            .get(header::REFERER)
            .map(HeaderValue::as_bytes),
        uri,
        home: &site.home,
        user,
        now,
        ip: &asking.ip,
        agent: (asking.headers.get(header::USER_AGENT)).map_or(b"", HeaderValue::as_bytes),
        form: None,
    }
}

/// The extensions' `wp_ajax_{$action}`, or `wp_ajax_nopriv_{$action}` for a
/// visitor, of an action that is not core's (SDK 0.8): what they print,
/// then `wp_die( '0' )`, unless one answered with `wp_send_json()`,
/// `wp_die()` or a redirect. None when no extension answers the action.
fn extension_ajax(site: &Site, asked: &Asked, logged_in: bool) -> Option<Response> {
    let running = site.running.as_ref()?;
    let action = asked.request("action").map(Value::to_php_string)?;
    let action = String::from_utf8(action).ok()?;
    let hook = match logged_in {
        true => format!("wp_ajax_{action}"),
        false => format!("wp_ajax_nopriv_{action}"),
    };
    if hyscribe_admin::actions::core_ajax(&action) || !running.request.attached(&hook) {
        return None;
    }
    running.request.ajax_action(&hook);
    let printed = tokio::task::block_in_place(|| {
        hyscribe_model::hooks::do_action_printing(&hook, &[], Vec::new())
    });
    Some(match running.request.answer() {
        Some(hyscribe_ext::Answer::Sent(status, headers, body)) => {
            let kind = headers
                .iter()
                .rev()
                .find(|(name, _)| name.eq_ignore_ascii_case("content-type"));
            let kind = kind.map_or(HTML, |(_, kind)| kind.as_str());
            let status = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
            ajax_text(status, kind, [printed, body].concat())
        }
        // `wp_safe_redirect()` and `exit`, held to the site's host and the
        // approved ones as on the front end; what was printed is dropped.
        Some(moved @ hyscribe_ext::Answer::Redirect(..)) => {
            return crate::front::response(site, moved, ajax_headers(HTML), &HeaderMap::new());
        }
        // The other answers are refused in an Ajax callback.
        _ => ajax_text(StatusCode::OK, HTML, [printed, b"0".to_vec()].concat()),
    })
}

/// `admin-ajax.php`, which sends no one to log in: the user of the auth
/// cookie, else of the logged in cookie. The extensions' `context` calls
/// answer over the request alone, as in a REST request: PHP runs no main
/// query for either.
fn ajax_answer(
    shared: &Arc<Site>,
    asking: &Asking,
    reads: &mut LoginReads,
    cookies: &[(Vec<u8>, Vec<u8>)],
) -> Response {
    let site: &Site = shared;
    let _ended = site.running.as_ref().map(|running| {
        let request = hyscribe_render::site::Request {
            uri: asking.request_uri.as_bytes().to_vec(),
            ..Default::default()
        };
        let ended = running.theme.ended();
        running.theme.begin_request((shared, &request), None);
        ended
    });
    let names = Names::new(site);
    // `wp_doing_ajax()` gives every cookie an hour's grace.
    let auth = cookie(cookies, &names.auth(is_ssl(site)));
    let logged_in = cookie(cookies, &names.logged_in());
    let (user, valid) = match reads.auth_user(auth, true, is_ssl(site)) {
        Some(user) => (Some(user), auth),
        None => (reads.logged_in_user(logged_in, true), logged_in),
    };
    if let Some(running) = site.running.as_ref().filter(|_| user.is_none()) {
        running.viewer.log_in(0, false);
    }
    let expiration = valid.and_then(hyscribe_auth::cookie::parse_auth_cookie);
    let expiration = expiration.map_or(0, |c| Value::String(c.expiration.to_vec()).to_int());
    let get = parse_str(asking.uri.query().unwrap_or_default().as_bytes());
    let uri = asking.request_uri.as_bytes();
    let id = user.as_ref().map_or(0, |(id, _)| *id);
    let asked = action_request(site, asking, &get, uri, (id, reads.now));
    let refusal = match user {
        Some((id, token)) => {
            reads.act_as(id, token);
            let user = reads.reads.wait(site.db.user(id)).unwrap_or_default();
            let mut admin = Admin::new(reads, site, user);
            admin.grace = expiration < reads.now;
            if switching::closed(reads, "admin-ajax", &asked) {
                return ajax_text(StatusCode::FORBIDDEN, HTML, switching::CLOSED.into());
            }
            if let Some(answer) = ajax_initialised(site) {
                return answer;
            }
            if let Some(answer) = extension_ajax(site, &asked, true) {
                return answer;
            }
            let action = hyscribe_admin::actions::action("admin-ajax", &asked);
            match admin_ajax(Some(&admin), &asked) {
                // `wp_ajax_rest_nonce()`: `exit( wp_create_nonce( 'wp_rest' ) )`.
                Ok(()) if action == b"rest-nonce" => {
                    let nonce = PageSite::nonce(&admin, "wp_rest").into_bytes();
                    return ajax_text(StatusCode::OK, HTML, nonce);
                }
                Ok(()) if action == b"customize_refresh_nonces" => {
                    let json = customize::refresh_nonces(&admin);
                    return ajax_text(StatusCode::OK, JSON, json);
                }
                Ok(()) if action == b"destroy-sessions" => {
                    let name = |id| {
                        PostsSite::userdata(&admin, id)
                            .unwrap_or_default()
                            .display_name
                    };
                    let sessions = site.sessions.as_deref();
                    let json =
                        saves::destroy_sessions(sessions, &asked, reads.session_token(), name);
                    return ajax_text(StatusCode::OK, JSON, json);
                }
                Ok(()) if action == b"search-install-plugins" => {
                    let host = asking.headers.get(header::HOST);
                    let host = host.map_or(&b""[..], HeaderValue::as_bytes);
                    let scheme = if is_ssl(site) { "https://" } else { "http://" };
                    let origin = format!("{scheme}{}", String::from_utf8_lossy(host));
                    // Add Plugins is beside `admin-ajax`, as PHP's `network_admin_url()`.
                    let path = asking.request_uri.rsplit_once("admin-ajax");
                    let base = path.map_or("", |(base, _)| base);
                    return install::live_search(&admin, &asked, (&origin, base));
                }
                Ok(()) if action == b"wp-privacy-export-personal-data" => {
                    return privacy::export(&admin, &asked);
                }
                Ok(()) if action == b"wp-privacy-erase-personal-data" => {
                    return privacy::erase(&admin, &asked);
                }
                Ok(()) if action == b"delete-theme" && site.browser_install.is_some() => {
                    return delete::theme_ajax(&admin, &asked);
                }
                Ok(()) if action == b"generate-password" => {
                    return generated_password();
                }
                Ok(()) => {
                    return media::read(&admin, &asked)
                        .or_else(|| nav_menus::read(&admin, &asked, &action))
                        .or_else(|| classic_ajax::read(&admin, &asked, &action))
                        .unwrap_or_else(|| ajax_save(&admin, &asked));
                }
                Err(refusal) => refusal,
            }
        }
        None => {
            // `admin-ajax.php` fires `admin_init` for a visitor as for a user.
            if let Some(running) = &site.running {
                tokio::task::block_in_place(|| running.request.action("admin_init", &[]));
            }
            if let Some(answer) = ajax_initialised(site) {
                return answer;
            }
            if let Some(answer) = extension_ajax(site, &asked, false) {
                return answer;
            }
            match admin_ajax(None, &asked) {
                Ok(()) if hyscribe_admin::actions::action("admin-ajax", &asked) == b"heartbeat" => {
                    let json = saves::heartbeat::nopriv(reads.now).into_bytes();
                    return ajax_text(StatusCode::OK, JSON, json);
                }
                // `admin_ajax(None)` lets through `heartbeat` and
                // `generate-password` alone.
                Ok(()) => return generated_password(),
                Err(refusal) => refusal,
            }
        }
    };
    refused(reads.public(), refusal)
}

/// What an extension's `admin_init` ends an `admin-ajax.php` request with:
/// its redirect, or its `wp_die()`, which prints the message alone there.
fn ajax_initialised(site: &Site) -> Option<Response> {
    match site.running.as_ref()?.request.answer()? {
        hyscribe_ext::Answer::Died(message, _, status) => {
            let status = StatusCode::from_u16(status).unwrap_or_default();
            Some(ajax_text(status, HTML, message.into_bytes()))
        }
        answer => crate::front::response(site, answer, nocache(), &HeaderMap::new()),
    }
}

/// The type of the post whose meta box fields the request saves, as the
/// block editor's `meta-box-loader` form does and the classic editor's own:
/// empty when there is no such post, so that no extension reads the form.
fn meta_box_save(reads: &LoginReads<'_>, asking: &Asking) -> Option<String> {
    let query = asking.uri.query().unwrap_or_default();
    let get = parse_str(query.as_bytes());
    if !asking.post || asking.uri.path() != "/hs-admin/post" {
        return None;
    }
    let form = asking.form.and_then(Value::as_array).unwrap_or_default();
    let id = saves::id_of(lookup(form, "post_ID"));
    let post = reads.reads.wait(reads.site.db.post(id));
    if get.get_str("meta-box-loader").is_some() {
        return Some(post.map(|post| post.post_type).unwrap_or_default());
    }
    // An attachment's screen has no box of an extension's.
    post.map(|post| post.post_type)
        .filter(|post_type| post_type != "attachment")
}

/// `edit.php`'s back-compat redirect to a post's comments (`?p=`,
/// `?attachment_id=`, `?page_id=`), for a post type this port lists;
/// `501` for an unported core type, `None` when none of the three is set.
fn edit_redirect(admin: &Admin, asked: &Asked) -> Option<Response> {
    let id = hyscribe_admin::actions::edit_comment_redirect(asked)?;
    let post_type = asked
        .request("post_type")
        .map(Value::to_php_string)
        .unwrap_or_else(|| b"post".to_vec());
    Some(
        if PostType::named(&post_type, admin.own_types()).is_some() {
            let to = Urls::admin_url(admin, &format!("edit-comments.php?p={id}"));
            redirect(screen_headers(), to.as_bytes())
        } else {
            not_ported()
        },
    )
}

fn answer(shared: &Arc<Site>, asking: &Asking, now: i64, handle: Handle) -> Response {
    let site: &Site = shared;
    let (uri, headers, post) = (asking.uri, asking.headers, asking.post);
    let names = Names::new(site);
    let https = is_ssl(site);
    let cookies = cookies(
        headers
            .get_all(header::COOKIE)
            .iter()
            .map(HeaderValue::as_bytes),
    );
    let mut reads = LoginReads::new(site, handle, now);
    if asking.form.is_none() {
        return not_ported();
    }
    // The extensions read the request's superglobals on any hs-admin request.
    if let Some(running) = &site.running {
        let uri = asking.uri.path_and_query().map_or("", |uri| uri.as_str());
        let form = asking.form.cloned().unwrap_or(Value::Array(Vec::new()));
        let held = (asking.headers, asking.ip.clone());
        let (files, uploads) = match asking.held {
            Some((files, uploads)) => (files.clone(), uploads.clone()),
            None => (Value::Array(Vec::new()), Vec::new()),
        };
        // Before the first hook of the request that can read the form.
        if let Some(post_type) = meta_box_save(&reads, asking) {
            running.request.saving_meta_boxes(&post_type);
        }
        let method = if asking.post {
            Method::POST
        } else {
            Method::GET
        };
        let mut globals = crate::extensions::globals(site, held, (uri, form), (&method, files));
        let withheld = crate::extensions::admin_withheld(asking.uri.path(), &globals.request);
        crate::extensions::withhold(&mut globals, &withheld);
        running.superglobals.set((globals, uploads));
    }
    if upgrade::is(uri.path()) {
        let get = parse_str(uri.query().unwrap_or_default().as_bytes());
        // Its page reads nothing from the database, so there is no read to finish.
        return upgrade::screen(site, &reads, asking, entries(Some(&get)));
    }
    if uri.path() != "/hs-admin/admin-ajax"
        && let Some(upgrading) = upgrade::gate(site, asking)
    {
        return upgrading;
    }
    if uri.path() == "/hs-admin/admin-ajax" {
        let answer = ajax_answer(shared, asking, &mut reads, &cookies);
        return match reads.reads.finish() {
            Ok(()) => answer,
            Err(err) => crate::html(crate::database_error(site, &err)),
        };
    }
    let user = reads.auth_user(cookie(&cookies, &names.auth(https)), post, https);
    // `$_SERVER['HTTP_HOST'] . $_SERVER['REQUEST_URI']`.
    let host = headers
        .get(header::HOST)
        .map_or(&b""[..], HeaderValue::as_bytes);
    // `wp_magic_quotes()` slashes `$_SERVER['REQUEST_URI']` too.
    let raw_uri = asking.request_uri;
    let requested = addslashes(raw_uri.as_bytes());
    let requested = String::from_utf8_lossy(&requested).into_owned();
    let here = [host, requested.as_bytes()].concat();
    let scheme: &[u8] = if https { b"https://" } else { b"http://" };
    let answer = match user {
        Some((id, token)) => {
            let use_ssl = reads
                .user_option(id, "use_ssl")
                .is_some_and(|v| !Value::String(v).is_empty());
            admitted(https, use_ssl, &here, || {
                // The auth cookie's token, which `/hs-login` gives the logged
                // in cookie too: `wp_get_session_token()`'s.
                reads.act_as(id, token);
                let user = reads.reads.wait(site.db.user(id)).unwrap_or_default();
                let mut admin = Admin::new(&reads, site, user);
                admin.shared = Some(Arc::clone(shared));
                if let Some(writer) = &site.writer {
                    views::scheduled(site, writer, now);
                }
                let get = parse_str(uri.query().unwrap_or_default().as_bytes());
                let asked = action_request(site, asking, &get, raw_uri.as_bytes(), (id, now));
                let name = uri.path().strip_prefix("/hs-admin/").unwrap_or_default();
                let logged_in = cookie(&cookies, &names.logged_in());
                if switching::closed(&reads, name, &asked) {
                    let title = "WordPress &rsaquo; Error";
                    let page = hyscribe_admin::die::page(reads.public(), title, switching::CLOSED);
                    return response(StatusCode::FORBIDDEN, screen_headers(), page);
                }
                if let Some(answer) = initialised(&admin, name, &asked) {
                    let renewed = renewed_cookies(&reads, &names, logged_in, https);
                    return with_cookies(answer, renewed);
                }
                if let Some(answer) = screen_loaded(&admin, name, &asked, post) {
                    let renewed = renewed_cookies(&reads, &names, logged_in, https);
                    return with_cookies(answer, renewed);
                }
                let installs = name == "update" && site.browser_install.is_some();
                let deletion = site
                    .browser_install
                    .as_deref()
                    .filter(|_| asked.get("page").is_none())
                    .zip(delete::asked_for(&admin, name, &asked));
                let decides = match name {
                    "plugin-permissions" => Some(hyscribe_ext::manifest::Kind::Plugin),
                    "theme-permissions" => Some(hyscribe_ext::manifest::Kind::Theme),
                    _ => None,
                };
                let menus = name == "nav-menus";
                if post && uploads::SCREENS.contains(&name) {
                    let answer = uploads::upload(&admin, name, &asked, asking.files);
                    let renewed = renewed_cookies(&reads, &names, logged_in, https);
                    return with_cookies(answer, renewed);
                }
                if let Some(answer) = extension_action(&admin, name, &asked) {
                    let renewed = renewed_cookies(&reads, &names, logged_in, https);
                    return with_cookies(answer, renewed);
                }
                // A deletion checks for itself, below: past these checks only a
                // save or a screen may follow.
                let checked = match deletion {
                    Some(_) => None,
                    None => hyscribe_admin::actions::admin(&admin, name, &asked, post),
                };
                if matches!(checked, Some(Ok(())))
                    && name == "edit"
                    && let Some(answer) = edit_redirect(&admin, &asked)
                {
                    let renewed = renewed_cookies(&reads, &names, logged_in, https);
                    return with_cookies(answer, renewed);
                }
                match checked {
                    Some(Err(refusal)) => return refused(reads.public(), refusal),
                    // The deletion's confirmation page, a screen.
                    Some(Ok(()))
                        if !post
                            && name == "users"
                            && hyscribe_admin::actions::action(name, &asked) == b"delete" => {}
                    Some(Ok(())) => match save(&mut admin, name, &asked) {
                        Saved::Done(saved) => {
                            let mut renewed = renewed_cookies(&reads, &names, logged_in, https);
                            let edits = name == "post"
                                && hyscribe_admin::actions::action(name, &asked) == b"editpost";
                            if edits && saved.status() == StatusCode::FOUND {
                                let id = saves::id_of(asked.post("post_ID"));
                                renewed.extend(saved_cookie(&cookies, id, now, (&names, https)));
                            }
                            return with_cookies(saved, renewed);
                        }
                        // The screen, with the errors, as a view of it.
                        Saved::Again => {}
                    },
                    None => {}
                }
                let settings = cookie(&cookies, &format!("wp-settings-{id}"));
                admin.settings = settings.map(|value| String::from_utf8_lossy(value).into_owned());
                let header = |name: &str| headers.get(name).map(HeaderValue::as_bytes);
                admin.referer =
                    header("referer").map(|value| String::from_utf8_lossy(value).into_owned());
                admin.uri.clone_from(&requested);
                let browser = Browser {
                    user_agent: header("user-agent").unwrap_or_default(),
                    mobile_hint: header("sec-ch-ua-mobile"),
                    isolated: false,
                };
                let text = saves::text;
                let url = text(&[scheme, &here].concat());
                let origin = text(&[scheme, host].concat());
                let canonical = text(&without_removable(url.as_bytes()));
                let request = Request {
                    canonical: &canonical,
                    origin: &origin,
                    uri: &requested,
                    browser: &browser,
                };
                let client = std::str::from_utf8(&asking.ip)
                    .ok()
                    .and_then(|ip| ip.parse().ok());
                if let Some(install) = site.browser_install.as_deref().filter(|_| installs) {
                    let asked = (&asked, post, asking.files);
                    let answer = install::update(&admin, install, asked, &request, client);
                    let renewed = renewed_cookies(&reads, &names, logged_in, https);
                    return with_cookies(answer, renewed);
                }
                if let Some((install, deletion)) = deletion {
                    let delete = match deletion {
                        delete::Deletion::Plugins => delete::plugins,
                        delete::Deletion::Theme => delete::theme,
                    };
                    let answer = delete(&admin, install, (&asked, post), &request, client);
                    let renewed = renewed_cookies(&reads, &names, logged_in, https);
                    return with_cookies(answer, renewed);
                }
                if let Some(kind) = decides {
                    let answer =
                        permissions::permissions(&admin, (&asked, kind), post, &request, client);
                    let renewed = renewed_cookies(&reads, &names, logged_in, https);
                    return with_cookies(answer, renewed);
                }
                if menus {
                    let asked = nav_menus::Request {
                        asked: &asked,
                        get: &get,
                        cookies: &cookies,
                        origin: &origin,
                        host: &String::from_utf8_lossy(host),
                        uri: &requested,
                        query: uri.query().unwrap_or_default(),
                        browser: &browser,
                    };
                    let answer = nav_menus::answer(&admin, &asked);
                    let renewed = renewed_cookies(&reads, &names, logged_in, https);
                    return with_cookies(answer, renewed);
                }
                let render = |admin: &Admin| {
                    // A POST no action claims is an extension's page's alone; a
                    // refused user form is its screen again.
                    let shown = admin.again.is_some()
                        || admin.privacy.is_some()
                        || admin.requests.is_some();
                    let answered = match post && !shown {
                        true => posted(admin, uri.path(), &requested, (&url, &origin, &browser)),
                        false => screen(admin, uri.path(), &requested, &url, &origin, &browser),
                    };
                    answered.unwrap_or_else(not_ported)
                };
                match &site.writer {
                    Some(writer) => {
                        let query = uri.query().unwrap_or_default();
                        // `export-personal-data.php` runs it before its list.
                        if !post
                            && admin.requests.is_none()
                            && views::cleans_requests(&admin, uri.path(), query)
                            && let Err(err) = views::requests_cleaned(&admin, writer)
                        {
                            return failed(&admin, err);
                        }
                        let view = views::plan(
                            &mut admin,
                            &cookies,
                            (
                                uri.path(),
                                uri.query().unwrap_or_default(),
                                &String::from_utf8_lossy(host),
                            ),
                            (&get, &browser),
                            now,
                        );
                        views::viewed(&mut admin, writer, view, &render)
                    }
                    None => render(&admin),
                }
            })
        }
        None => {
            // `wp_login_url( $redirect, true )`.
            let back = urlencode(&[scheme, &here].concat());
            let login = format!(
                "{}{PATH}?redirect_to={}&reauth=1",
                reads.site_url(),
                String::from_utf8_lossy(&back)
            );
            let mut headers = nocache();
            headers.push((header::CONTENT_TYPE, HTML.to_string()));
            redirect(headers, login.as_bytes())
        }
    };
    match reads.reads.finish() {
        Ok(()) => answer,
        Err(err) => crate::html(crate::database_error(site, &err)),
    }
}

/// A PHP array with string keys.
pub(crate) fn object(entries: Vec<(&str, Value)>) -> Value {
    let entries = entries
        .into_iter()
        .map(|(key, value)| (Key::String(key.into()), value));
    Value::Array(entries.collect())
}

pub(crate) fn text(bytes: impl Into<Vec<u8>>) -> Value {
    Value::String(bytes.into())
}

#[cfg(test)]
pub(crate) mod tests;

/// The Themes screen's arguments choose its notice: broken before the rest,
/// a preview only with an activation, any other argument none.
#[test]
fn the_themes_notice_follows_the_arguments() {
    for (query, notice) in [
        ("", Some(ThemesNotice::None)),
        ("previewed=1", Some(ThemesNotice::None)),
        ("activated=1", Some(ThemesNotice::Activated)),
        ("activated=1&previewed=1", Some(ThemesNotice::Previewed)),
        ("broken=1&activated=1", Some(ThemesNotice::Broken)),
        ("activated=1&x=1", None),
        ("deleted=true", Some(ThemesNotice::Deleted)),
        ("delete-active-child=true", Some(ThemesNotice::ActiveChild)),
        (
            "deleted=true&delete-active-child=true",
            Some(ThemesNotice::Deleted),
        ),
        ("activated=1&deleted=true", Some(ThemesNotice::Activated)),
    ] {
        assert_eq!(themes_notice(query), notice, "{query}");
    }
}
