// SPDX-License-Identifier: AGPL-3.0-or-later

//! What hs-admin's actions write once they pass PHP's checks (ADR 0012,
//! MVP phase 3): each action's handler runs in one [`Write`], committed
//! when it answers and rolled back when it stops. An action with no
//! handler is answered 501; docs/ADMIN.md says how one is added.

use std::future::Future;
use std::pin::Pin;

use axum::http::StatusCode;
use axum::response::Response;
use hyscribe_admin::actions::{ActionSite, Asked};
use hyscribe_admin::menu::MenuUser;
use hyscribe_admin::posts::{Answer, PAGE, POST, PostType, PostsSite};
use hyscribe_phpser::{Key, Value, lookup};
use tokio::runtime::Handle;

use crate::login::LoginReads;
use crate::mail::Outbox;
use hyscribe_admin::terms::{Added, Taxonomy, saved_row, term_added};
use hyscribe_config::Constants;
use hyscribe_db::{DbError, Write};
use hyscribe_kses::url_host;
use hyscribe_model::Term;

use super::{Admin, HTML, JSON, XML, ajax_text};
use crate::redirect::wp_validate_redirect;

pub(crate) mod classic;
mod comments;
pub(super) mod customize;
pub(super) mod dashboard;
pub(super) mod heartbeat;
mod image_editor;
pub(super) mod media;
pub(super) mod nav_menus;
pub(super) mod options;
pub(crate) mod plugins;
pub(super) mod post_lock;
pub(crate) mod posts;
pub(super) use posts::update_post_meta;
pub(super) mod requests;
pub(super) mod screen;
pub(crate) mod terms;
pub(crate) mod themes;
mod user_edit;

pub(super) use user_edit::destroy_sessions;
mod users;
pub(crate) mod widgets;

/// Why an action keeps nothing it wrote.
pub(super) enum Stop<T = Answer> {
    /// PHP's `wp_die()` part way, with this answer.
    Died(T),
    /// A write function's error.
    Failed(hyscribe_write::Error),
}

impl<T> From<hyscribe_write::Error> for Stop<T> {
    fn from(err: hyscribe_write::Error) -> Stop<T> {
        Stop::Failed(err)
    }
}

impl<T> From<DbError> for Stop<T> {
    fn from(err: DbError) -> Stop<T> {
        Stop::Failed(err.into())
    }
}

/// A handler's work: the action's answer, or why it stopped.
pub(super) type Saving<'a, T = Answer> = Pin<Box<dyn Future<Output = Result<T, Stop<T>>> + 'a>>;

/// What a handler reads of the site and the current user as the checks
/// read them, not seeing the action's writes; each call goes through [`read`].
pub(crate) trait Acting: ActionSite {
    /// `admin_url( $path )`.
    fn admin_url(&self, path: &str) -> String;
    /// `get_comment_link()` of the comment `id`.
    fn comment_url(&self, id: u64) -> String;
    /// `user_can( $user, $cap )`.
    fn user_can(&self, user: u64, cap: &str) -> bool;
    /// `wp_create_nonce( $action )` for the current user.
    fn create_nonce(&self, action: &str) -> String;
    /// The extensions' request and the active theme's state, where the site
    /// has extensions.
    fn running(&self) -> Option<&crate::extensions::Running> {
        None
    }
    /// `current_theme_supports( $feature )` of the active theme.
    fn supports(&self, feature: &str) -> bool;
    /// `get_theme_support( $feature )[0]` of the running theme with its
    /// defaults, false where not supported.
    fn theme_support_args(&self, _: &str) -> Value {
        Value::Bool(false)
    }
    /// The capability constants of the configuration.
    fn constants(&self) -> Constants;
    /// The configured `SECRET_KEY` where `wp_salt()` takes it.
    fn secret_key(&self) -> Option<hyscribe_config::Secret>;
    /// Which users the site shows its visitors.
    fn shown(&self) -> crate::extensions::Shown;
    /// `wp_verify_nonce( $nonce, $action )`: 1 for this tick's, 2 for the
    /// tick before's, else 0.
    fn nonce_state(&self, nonce: &[u8], action: &str) -> u8;
    /// `is_user_logged_in()` past the auth cookie's grace period.
    fn logged_in(&self) -> bool;
    /// The mails the action sends once it commits (ADR 0016).
    fn outbox(&self) -> &Outbox;
    /// Keeps `files` (each with the folder it must be within, under the
    /// uploads folder) to delete once the action is committed; false
    /// without an uploads folder.
    fn delete_files(&self, files: Vec<(Vec<u8>, Vec<u8>)>) -> bool;
    /// Whether the profile form can be shown again after a refused save.
    fn form_renders(&self) -> bool {
        true
    }
    /// Deletes the files kept, once the action is `committed`, or forgets
    /// them; the files [`Acting::written`] named stay if it is.
    fn settle_files(&self, _committed: bool) {}
    /// Notes files the action wrote under the uploads folder (each by its
    /// path within it), which are deleted again unless the action commits.
    fn written(&self, _files: Vec<String>) {}
    /// The extensions installed in `hyscribe/plugins/`, if the site has them.
    fn extensions(&self) -> Option<&hyscribe_ext::Runtime>;
    /// The uploads folder, where an activation's extensions place files.
    fn uploads(&self) -> Option<std::sync::Arc<crate::Uploads>>;
    /// The login sessions, which an extension's change of a sign in name ends.
    fn sessions(&self) -> Option<std::sync::Arc<hyscribe_auth::sessions::Sessions>>;
    /// Whether the person switched to the acting user.
    fn switched(&self) -> bool {
        false
    }
    /// The extensions' database accounts, where the site makes them.
    fn accounts(&self) -> Option<&hyscribe_db::Accounts>;
    /// Notes that the action made the extension `id`'s account.
    fn account_made(&self, id: &str);
    /// The extensions whose accounts the action made, forgotten after.
    fn made_accounts(&self) -> Vec<String>;
    /// `wp_hash( $data )`, none where the site has no salt.
    fn wp_hash(&self, _: &[u8]) -> Option<String> {
        None
    }
    /// The names of the image sizes themes and extensions added.
    fn added_image_names(&self) -> Vec<String>;
    /// The image sizes themes and extensions added.
    fn added_image_sizes(&self) -> Vec<hyscribe_model::image_sizes::AddedSize> {
        Vec::new()
    }
    /// The slugs `get_page_templates()` lists for `post_type`, where the
    /// site knows them.
    fn page_template_slugs(&self, _post_type: &str) -> Option<Vec<Vec<u8>>> {
        None
    }
    /// `set_post_thumbnail()` of a post of `post_type` with `image`, or -1
    /// for none: the image to keep, 0 to remove the one it has, or `None`
    /// where neither changes.
    fn thumbnail(&self, post_type: &str, image: i64) -> Option<u64>;
    /// `get_preview_post_link( $id, $args )` of a post of a type visitors
    /// may view.
    fn preview_url(&self, id: u64, args: &[(&str, String)]) -> Option<String>;
    /// `wp_safe_redirect()`'s location: `location` if it stays on the
    /// site's host, else `fallback`.
    fn on_site(&self, location: &[u8], fallback: &str) -> String;
    /// `get_attachment_link( $id )`.
    fn attachment_page(&self, id: u64) -> Vec<u8>;
    /// The active theme's name.
    fn theme_name(&self) -> String;
    /// The menu locations the request's active theme registered, each with
    /// its description.
    fn registered_menus(&self) -> Vec<(String, String)>;
    /// The sidebars the request's active theme registered.
    fn registered_sidebars(&self) -> Vec<hyscribe_render::classic::Sidebar> {
        Vec::new()
    }
    /// The taxonomies the extensions registered.
    fn registered_taxonomies(&self) -> Vec<hyscribe_admin::own_taxonomies::TaxonomyScreen>;
    /// The post types the extensions registered, with their taxonomies and
    /// the post statuses registered, as their posts' writes read them.
    fn registered_post_types(&self) -> Vec<hyscribe_ext::OwnType>;
    /// The form of a widget of the class `base` with its number and
    /// instance, or the class's template; none where it is not ported.
    fn widget_form(
        &self,
        base: &str,
        instance: Option<(&str, &Value)>,
        agent: &[u8],
    ) -> Option<String>;
    /// [`Acting::widget_form`] of an instance as the Customizer shows it.
    fn customizer_form(&self, base: &str, shown: (&str, &Value), agent: &[u8]) -> Option<String>;
    /// The link of the feed at `url`, or the error of its fetch.
    fn feed_link(&self, url: &[u8]) -> Result<Vec<u8>, Vec<u8>>;
}

/// An answer once the action's mails were sent: changed only by mails it
/// waited for, `waited` of them, `sent` sent.
pub(super) trait Mailed {
    /// The answer PHP gives when `wp_mail()` returned what it did.
    fn mailed(self, waited: usize, sent: usize) -> Self;
}

/// Whether `kind` is core's posts or pages.
pub(super) fn core_type(kind: &str) -> bool {
    ["post", "page"].contains(&kind)
}

impl Acting for Admin<'_> {
    fn running(&self) -> Option<&crate::extensions::Running> {
        self.site.running.as_ref()
    }
    fn theme_support_args(&self, feature: &str) -> Value {
        crate::admin::customize::env::support_args_of(self.site.running.as_ref(), feature)
    }
    fn supports(&self, feature: &str) -> bool {
        hyscribe_admin::widgets::WidgetsSite::supports(self, feature)
    }
    fn form_renders(&self) -> bool {
        self.form_shown
    }
    fn admin_url(&self, path: &str) -> String {
        hyscribe_admin::assets::Urls::admin_url(self, path)
    }
    fn wp_hash(&self, data: &[u8]) -> Option<String> {
        hyscribe_render::site::Site::wp_hash(&self.reads.reads, data)
    }
    fn added_image_names(&self) -> Vec<String> {
        let added = self.site.added_image_sizes();
        added.into_iter().map(|size| size.name).collect()
    }
    fn added_image_sizes(&self) -> Vec<hyscribe_model::image_sizes::AddedSize> {
        self.site.added_image_sizes()
    }
    fn theme_name(&self) -> String {
        hyscribe_admin::page::PageSite::active_theme(self).name()
    }
    fn registered_menus(&self) -> Vec<(String, String)> {
        hyscribe_admin::nav_menus::MenusSite::registered_menus(self)
    }
    fn registered_sidebars(&self) -> Vec<hyscribe_render::classic::Sidebar> {
        let running = self.site.running.as_ref();
        running
            .map(|running| running.theme.registered().1)
            .unwrap_or_default()
    }
    fn registered_taxonomies(&self) -> Vec<hyscribe_admin::own_taxonomies::TaxonomyScreen> {
        hyscribe_admin::menu::MenuUser::own_taxonomies(self)
    }
    fn registered_post_types(&self) -> Vec<hyscribe_ext::OwnType> {
        let running = self.site.running.as_ref();
        running.map_or_else(Vec::new, |running| running.request.own_types())
    }
    fn widget_form(
        &self,
        base: &str,
        instance: Option<(&str, &Value)>,
        agent: &[u8],
    ) -> Option<String> {
        let browser = hyscribe_admin::admin_bar::Browser {
            user_agent: agent,
            mobile_hint: None,
            isolated: false,
        };
        hyscribe_admin::widgets::saved_form(self, base, instance, &browser)
    }
    fn customizer_form(&self, base: &str, shown: (&str, &Value), agent: &[u8]) -> Option<String> {
        let form = self.widget_form(base, Some(shown), agent)?;
        Some(hyscribe_admin::widgets::form_in_customizer(
            self, base, shown.1, form,
        ))
    }
    fn feed_link(&self, url: &[u8]) -> Result<Vec<u8>, Vec<u8>> {
        hyscribe_render::feed_link(&self.reads.reads, url, self.reads.now)
    }
    fn page_template_slugs(&self, post_type: &str) -> Option<Vec<Vec<u8>>> {
        let listed = read(|| hyscribe_admin::posts::PostsSite::page_templates(self, post_type));
        Some(
            listed
                .into_iter()
                .map(|(slug, _)| slug.into_bytes())
                .collect(),
        )
    }
    fn thumbnail(&self, post_type: &str, image: i64) -> Option<u64> {
        use hyscribe_admin::classic::ClassicSite;
        let own = hyscribe_admin::menu::MenuUser::own_types(self);
        let own = own.iter().find(|own| own.name == post_type);
        let supported = own.map_or(core_type(post_type), |own| own.supports("thumbnail"));
        if !supported || !self.featured_images(post_type) {
            return None;
        }
        if image == -1 {
            return Some(0);
        }
        let image = image.unsigned_abs();
        PostsSite::post(self, image)?;
        let shown = hyscribe_render::attachment::image_downsize;
        let shown = shown(&self.reads.reads, image, "thumbnail").is_some();
        Some(if shown { image } else { 0 })
    }
    fn preview_url(&self, id: u64, args: &[(&str, String)]) -> Option<String> {
        let post = PostsSite::post(self, id)?;
        let own = hyscribe_admin::menu::MenuUser::own_types(self);
        let viewable = core_type(&post.post_type)
            || own
                .iter()
                .any(|own| own.name == post.post_type && own.viewable);
        viewable.then_some(())?;
        let args: Vec<_> = args
            .iter()
            .map(|(name, value)| (name.as_bytes(), Some(value.as_bytes())))
            .collect();
        let link = self.permalink(&post);
        let unfiltered = hyscribe_admin::posts::preview_address(self, &link, &args);
        let link = hyscribe_admin::posts::preview_link(self, &post, &link, &args);
        let unfiltered = text(&unfiltered);
        Some(match link == unfiltered.as_bytes() {
            true => unfiltered,
            false => self.on_site(&link, &unfiltered),
        })
    }
    fn on_site(&self, location: &[u8], fallback: &str) -> String {
        crate::redirect::wp_safe_redirect(self.site, location, fallback)
    }
    fn attachment_page(&self, id: u64) -> Vec<u8> {
        let can_read =
            |id: u64| self.current_user_can("read_post", &[Value::Int(id.cast_signed())]);
        match PostsSite::post(self, id) {
            Some(post) => {
                let link = hyscribe_render::attachment::attachment_link;
                link(&self.reads.reads, &post, false, &can_read)
            }
            None => format!("{}/", self.site.home).into_bytes(),
        }
    }
    fn constants(&self) -> Constants {
        self.site.constants
    }
    fn secret_key(&self) -> Option<hyscribe_config::Secret> {
        self.site.secret_key()
    }
    fn shown(&self) -> crate::extensions::Shown {
        self.site.shown()
    }
    fn comment_url(&self, id: u64) -> String {
        let comment = hyscribe_admin::comments::CommentsSite::parent_comment(self, id);
        comment.map(|(link, _)| link).unwrap_or_default()
    }
    fn user_can(&self, user: u64, cap: &str) -> bool {
        hyscribe_admin::profile::ProfileSite::user_can(self, user, cap)
    }
    fn create_nonce(&self, action: &str) -> String {
        hyscribe_admin::page::PageSite::nonce(self, action)
    }
    fn nonce_state(&self, nonce: &[u8], action: &str) -> u8 {
        self.reads.nonce_state(nonce, action)
    }
    fn logged_in(&self) -> bool {
        !self.grace
    }
    fn outbox(&self) -> &Outbox {
        &self.outbox
    }
    fn delete_files(&self, files: Vec<(Vec<u8>, Vec<u8>)>) -> bool {
        self.files.borrow_mut().extend(files);
        self.site.uploads.is_some()
    }
    fn extensions(&self) -> Option<&hyscribe_ext::Runtime> {
        self.site.extensions.as_deref()
    }
    fn uploads(&self) -> Option<std::sync::Arc<crate::Uploads>> {
        self.site.uploads.clone()
    }
    fn sessions(&self) -> Option<std::sync::Arc<hyscribe_auth::sessions::Sessions>> {
        self.site.sessions.clone()
    }
    fn switched(&self) -> bool {
        self.reads.switched().is_some()
    }
    fn accounts(&self) -> Option<&hyscribe_db::Accounts> {
        self.site.accounts.as_deref()
    }
    fn account_made(&self, id: &str) {
        self.made.borrow_mut().push(id.to_string());
    }
    fn made_accounts(&self) -> Vec<String> {
        std::mem::take(&mut *self.made.borrow_mut())
    }
    fn settle_files(&self, committed: bool) {
        let files = std::mem::take(&mut *self.files.borrow_mut());
        let written = std::mem::take(&mut *self.written.borrow_mut());
        if let Some(uploads) = self.site.uploads.as_ref() {
            match committed {
                true => uploads.delete(&files),
                false => written.iter().for_each(|file| uploads.delete_written(file)),
            }
        }
    }
    fn written(&self, files: Vec<String>) {
        self.written.borrow_mut().extend(files);
    }
}

/// A call to the [`Acting`] site from a handler, which blocks on its reads.
pub(super) fn read<T>(call: impl FnOnce() -> T) -> T {
    tokio::task::block_in_place(call)
}

/// What PHP does once an action's checks pass, reading and writing the
/// database only through the action's `Write`, so it sees its own writes.
pub(super) type Handler<T = Answer> =
    for<'a, 'w> fn(&'a mut Write<'w>, &'a Asked<'a>, &'a dyn Acting) -> Saving<'a, T>;

/// What an `admin-ajax.php` action answers, sent once committed.
#[derive(Debug, PartialEq)]
pub(super) enum Ajax {
    /// `wp_die( $text )`, or the text echoed before `wp_die()`.
    Text(String),
    /// `wp_send_json()`'s JSON.
    Json(String),
    /// `wp_send_json()`'s JSON with an explicit HTTP status.
    JsonStatus(StatusCode, String),
    /// `WP_Ajax_Response::send()`'s XML.
    Xml(String),
    /// The terms list's row of a term saved (`single_row()`).
    TermRow(Taxonomy, Term),
    /// `wp_ajax_add_tag()`'s answer for the term added.
    TermAdded(Taxonomy, Added),
    /// A comment's row of the comments list in `WP_Ajax_Response` XML.
    CommentRow(comments::Row),
    /// Quick Edit's answer: the posts list's row of the post saved.
    PostRow(u64),
    /// The custom field `wp_ajax_add_meta()` saved.
    Field(classic::Field),
    /// `_wp_ajax_add_hierarchical_term()`'s answer.
    TermsAdded(terms::AddedTerms),
    /// The items `wp_ajax_add_menu_item()` saved, as the menu edits them.
    MenuItems(Vec<u64>),
    /// `wp_send_json_success( wp_prepare_attachment_for_js( $id ) )`.
    Attachment(u64),
    /// The same with the sizes of a site icon, which `WP_Site_Icon::additional_sizes()`
    /// leaves for `image_size_names_choose`.
    SiteIcon(u64),
    /// `wp_ajax_image_editor()`'s answer to a restore of the attachment: the
    /// message and the panel as the rows left it.
    ImageEditor(u64, image_editor::Message),
    /// `wp_ajax_image_editor()`'s answer to a save or a scale.
    ImageSaved(image_editor::Saved),
}

/// The handler of `action` (as `hyscribe_admin::actions::action` names it)
/// on `screen` (hs-admin's path without `/hs-admin/`); none while not ported.
pub(super) fn handler(screen: &str, action: &[u8]) -> Option<Handler> {
    match (screen, action) {
        // Checked by its own nonce alone, so no screen's action may take it.
        (_, b"screen-options") => Some(screen::options),
        ("users", b"promote") => Some(users::promote),
        ("post", b"editpost") => Some(posts::editpost),
        ("post", b"preview") => Some(classic::preview),
        ("post", b"get-post-lock") => Some(classic::take_lock),
        ("post", b"trash") => Some(posts::trash),
        ("post", b"untrash") => Some(posts::untrash),
        ("post", b"delete") => Some(posts::delete),
        ("revision", b"restore") => Some(posts::restore),
        ("users", b"dodelete") => Some(users::dodelete),
        ("users", b"resetpassword") => Some(users::resetpassword),
        ("user-new", b"createuser") => Some(user_edit::create),
        ("profile" | "user-edit", b"profile-email") => Some(user_edit::email_link),
        ("profile", b"update") => Some(user_edit::profile),
        ("user-edit", b"update") => Some(user_edit::update),
        ("edit-comments", _) => Some(comments::bulk),
        ("comment", b"editedcomment") => Some(comments::edited),
        ("comment", action) => comments::moderation(action),
        ("options", b"update") => Some(options::update),
        ("options", b"adminhash") => Some(options::adminhash),
        ("options", b"dismiss") => Some(options::dismiss),
        ("options-permalink", b"") => Some(options::permalinks),
        ("options-privacy", b"create-privacy-page") => Some(options::create_privacy_page),
        ("options-privacy", b"set-privacy-page") => Some(options::set_privacy_page),
        ("themes", b"activate") => Some(themes::activate),
        ("plugins", b"activate") => Some(plugins::activate),
        ("plugins", b"deactivate") => Some(plugins::deactivate),
        ("edit-tags", b"add-tag") => Some(terms::add_tag),
        ("edit-tags", b"delete") => Some(terms::delete),
        ("edit-tags", b"bulk-delete") => Some(terms::bulk_delete),
        ("edit-tags", b"editedtag") => Some(terms::edited_tag),
        ("post", b"post-quickdraft-save") => Some(dashboard::quickdraft_save),
        ("edit", _) => Some(posts::bulk),
        ("upload", _) => Some(media::bulk),
        ("widgets", b"savewidget") => Some(widgets::save_form),
        ("widgets", b"removeinactivewidgets") => Some(widgets::clear_form),
        _ => None,
    }
}

/// The handler of the `admin-ajax.php` action `action`, if ported.
pub(super) fn ajax_handler(action: &[u8]) -> Option<Handler<Ajax>> {
    match action {
        b"add-tag" => Some(terms::ajax_add_tag),
        b"inline-save-tax" => Some(terms::inline_save_tax),
        b"delete-tag" => Some(terms::ajax_delete_tag),
        b"dim-comment" => Some(comments::dim),
        b"delete-comment" => Some(comments::delete),
        b"edit-comment" => Some(comments::quick_edit),
        b"replyto-comment" => Some(comments::reply),
        b"inline-save" => Some(posts::inline_save),
        b"save-user-color-scheme" => Some(user_edit::color_scheme),
        b"send-password-reset" => Some(user_edit::password_reset),
        b"update-welcome-panel" => Some(dashboard::update_welcome_panel),
        b"health-check-site-status-result" => Some(dashboard::site_status_result),
        b"closed-postboxes" => Some(screen::closed_postboxes),
        b"hidden-columns" => Some(screen::hidden_columns),
        b"meta-box-order" => Some(screen::meta_box_order),
        b"meta-box-reordering" => Some(screen::meta_box_reordering),
        b"add-menu-item" => Some(nav_menus::ajax_add),
        b"menu-locations-save" => Some(nav_menus::ajax_locations),
        b"add-meta" => Some(classic::ajax_add_field),
        b"delete-meta" => Some(classic::ajax_delete_field),
        name if name.starts_with(b"add-") => Some(terms::ajax_add_terms),
        b"heartbeat" => Some(heartbeat::heartbeat),
        b"save-attachment" => Some(media::save_attachment),
        b"save-attachment-compat" => Some(media::save_attachment_compat),
        b"delete-post" => Some(media::delete_post),
        b"image-editor" => Some(image_editor::image_editor),
        b"crop-image" => Some(image_editor::crop_image),
        b"wp-remove-post-lock" => Some(post_lock::remove_post_lock),
        b"dashboard-widgets" => Some(dashboard::primary_widget),
        b"get-community-events" => Some(dashboard::community_events),
        b"customize_save" => Some(customize::save),
        b"customize_trash" => Some(customize::trash),
        b"customize_dismiss_autosave_or_lock" => Some(customize::dismiss),
        b"customize-nav-menus-insert-auto-draft" => Some(customize::create_post),
        b"save-widget" => Some(widgets::save),
        b"update-widget" => Some(widgets::customize),
        b"widgets-order" => Some(widgets::order),
        b"delete-inactive-widgets" => Some(widgets::delete_inactive),
        _ => None,
    }
}

/// `$array[ $name ] = $value`: in place, or at the end.
fn put(entries: &mut Vec<(Key, Value)>, name: Key, value: Value) {
    match entries.iter_mut().find(|(known, _)| *known == name) {
        Some((_, kept)) => *kept = value,
        None => entries.push((name, value)),
    }
}

/// `wp_get_referer()`.
fn referer(asked: &Asked) -> Option<Vec<u8>> {
    let host = url_host(asked.home.as_bytes()).unwrap_or_default();
    asked.wp_get_referer(&|location| wp_validate_redirect(location, &host, b"", ""))
}

/// The response of an Ajax action's `answer`, its rows read once committed.
pub(super) fn ajax_served(admin: &Admin, asked: &Asked, answer: Ajax) -> Response {
    // The rows' edit links come back to `wp_get_referer()`, empty when false.
    let referer = || String::from_utf8_lossy(&referer(asked).unwrap_or_default()).into_owned();
    let (kind, body) = match answer {
        Ajax::Text(text) => (HTML, text),
        Ajax::Json(json) => (JSON, json),
        Ajax::JsonStatus(status, json) => return ajax_text(status, JSON, json.into_bytes()),
        Ajax::Xml(xml) => (XML, xml),
        Ajax::TermRow(taxonomy, term) => (HTML, saved_row(admin, &taxonomy, &term, &referer())),
        Ajax::TermAdded(taxonomy, added) => (XML, term_added(admin, &taxonomy, &added, &referer())),
        Ajax::CommentRow(row) => (XML, row.sent(admin, asked)),
        Ajax::PostRow(id) => (HTML, post_row(admin, asked, id)),
        Ajax::Field(field) => (XML, field.sent(admin)),
        Ajax::TermsAdded(added) => (XML, added.sent(admin)),
        Ajax::ImageEditor(id, message) => return image_editor_served(admin, id, message),
        Ajax::ImageSaved(saved) => return image_saved_served(admin, saved),
        Ajax::MenuItems(ids) => {
            let reads = read_again(admin, admin.site);
            let fresh = Admin::reading(&reads, admin.site, admin.user.clone());
            let items = hyscribe_admin::nav_menus::added_items(&fresh, &ids);
            (HTML, hyscribe_admin::menu::clean_links(&items))
        }
        Ajax::Attachment(id) | Ajax::SiteIcon(id) => {
            let names: &[&str] = match answer {
                Ajax::SiteIcon(_) => &SITE_ICON_NAMES,
                _ => &super::media::SIZES,
            };
            (JSON, attachment_json(admin, id, names))
        }
    };
    ajax_text(StatusCode::OK, kind, body.into_bytes())
}

/// Reads of `site` for the acting user, with the rows as the action left
/// them.
fn read_again<'a>(admin: &Admin, site: &'a crate::Site) -> LoginReads<'a> {
    let mut reads = LoginReads::new(site, Handle::current(), admin.reads.now);
    reads.act_as(admin.user.id, admin.reads.session_token().to_vec());
    reads
}

/// `wp_ajax_image_editor()`'s answer after a restore: the panel over the
/// rows as they are now, with the message, as `wp_send_json_success()` or,
/// for an error, `wp_send_json_error()`.
fn image_editor_served(admin: &Admin, id: u64, message: image_editor::Message) -> Response {
    use hyscribe_admin::media::image_editor::Note;
    let reads = read_again(admin, admin.site);
    let fresh = Admin::reading(&reads, admin.site, admin.user.clone());
    let (note, name, said, success) = match message {
        image_editor::Message::Msg(said) => (Note::Msg(said), "msg", said, true),
        image_editor::Message::Error(said) => (Note::Error(said), "error", said, false),
    };
    let html = match super::media::printed_editor(&fresh, id, Some(note)) {
        Err(died) => return ajax_text(StatusCode::OK, HTML, died.into()),
        Ok(html) => html,
    };
    let data = super::object(vec![
        ("message", super::object(vec![(name, super::text(said))])),
        ("html", super::text(html)),
    ]);
    let json = super::object(vec![("success", Value::Bool(success)), ("data", data)]);
    let json = hyscribe_phpser::json_encode(&json).unwrap_or_default();
    ajax_text(StatusCode::OK, JSON, json)
}

/// `wp_ajax_image_editor()`'s answer to a save or a scale: what was made,
/// and for a scale the panel over the rows as they are now.
fn image_saved_served(admin: &Admin, saved: image_editor::Saved) -> Response {
    use hyscribe_admin::media::image_editor::Note;
    use hyscribe_render::attachment::{Size, attachment_url, image_src, metadata};
    let reads = read_again(admin, admin.site);
    let fresh = Admin::reading(&reads, admin.site, admin.user.clone());
    let id = saved.id;
    let mut fields = Vec::new();
    if let Some((width, height)) = saved.size {
        fields.push(("fw", Value::Int(i64::from(width))));
        fields.push(("fh", Value::Int(i64::from(height))));
    }
    if let Some(attachment_screen) = saved.thumbnail {
        let reads = &fresh.reads.reads;
        let url = if attachment_screen {
            let size = Size::Dimensions {
                width: 900,
                height: 600,
                original_ratio: false,
            };
            image_src(reads, id, size).map(|(url, ..)| url)
        } else {
            let file = attachment_url(reads, id).unwrap_or_default();
            let sizes = metadata(reads, id).unwrap_or_default();
            match sizes
                .get_path(&["sizes", "thumbnail"])
                .filter(|thumb| !thumb.is_empty())
            {
                Some(thumb) => {
                    let name = thumb.get_str("file").map(Value::to_php_string);
                    Some(super::media::beside(&file, &name.unwrap_or_default()))
                }
                None => Some([file.as_slice(), b"?w=128&h=128"].concat()),
            }
        };
        fields.push(("thumbnail", url.map_or(Value::Null, super::text)));
    }
    fields.push(("msg", super::text("Image saved")));
    let message = super::object(fields);
    let data = if saved.scale {
        // A save has just written the sizes the panel reads.
        let html = super::media::printed_editor(&fresh, id, Some(Note::Msg("Image saved")))
            .unwrap_or_else(str::to_string);
        super::object(vec![("message", message), ("html", super::text(html))])
    } else {
        message
    };
    let json = super::object(vec![("success", Value::Bool(true)), ("data", data)]);
    let json = hyscribe_phpser::json_encode(&json).unwrap_or_default();
    ajax_text(StatusCode::OK, JSON, json)
}

/// The sizes of a site icon, as the filter leaves them: the sizes of
/// `WP_Site_Icon::$site_icon_sizes` below 512, the largest first.
const SITE_ICON_NAMES: [&str; 5] = [
    "site_icon-270",
    "site_icon-192",
    "site_icon-180",
    "site_icon-64",
    "site_icon-32",
];

/// `wp_send_json_success( wp_prepare_attachment_for_js( $id ) )` over the
/// sizes `names`.
fn attachment_json(admin: &Admin, id: u64, names: &[&str]) -> String {
    let reads = read_again(admin, admin.site);
    let fresh = Admin::reading(&reads, admin.site, admin.user.clone());
    let post = fresh.full_post(id).unwrap_or_default();
    let data = super::media::prepared_for_js(&fresh, &post, names);
    let json = [(b"success".as_slice(), Value::Bool(true)), (b"data", data)];
    let json = json.map(|(key, value)| (Key::String(key.to_vec()), value));
    let json = hyscribe_phpser::json_encode(&Value::Array(json.to_vec()));
    text(&json.unwrap_or_default())
}

/// `wp_ajax_inline_save()`'s row of the post `id`, on the list `screen`
/// names, over the options as the action left them (sticky posts).
fn post_row(admin: &Admin, asked: &Asked, id: u64) -> String {
    let reloaded = Handle::current().block_on(admin.site.reloaded());
    let site = reloaded.as_ref().unwrap_or(admin.site);
    let reads = read_again(admin, site);
    let fresh = Admin::reading(&reads, site, admin.user.clone());
    let field = |name| lookup(asked.post, name).map_or_else(Vec::new, Value::to_php_string);
    let post = PostsSite::post(&fresh, id);
    // The list of a type an extension registered, where the post is of one.
    let own = post.as_ref().and_then(|post| {
        let list = format!("edit-{}", post.post_type);
        (field("screen") == list.as_bytes())
            .then(|| PostType::named(post.post_type.as_bytes(), MenuUser::own_types(&fresh)))
            .flatten()
    });
    let kind = match (&own, &field("screen")[..]) {
        (Some(own), _) => own,
        (None, b"edit-page") => &PAGE,
        (None, _) => &POST,
    };
    let filter = text(&field("post_status"));
    let excerpt = field("post_view") == b"excerpt";
    post.map_or_else(String::new, |post| {
        hyscribe_admin::posts::saved_row(&fresh, &post, kind, &filter, excerpt)
    })
}

/// An ID as `(int)` casts it, none below 1.
pub(super) fn id_of(value: Option<&Value>) -> u64 {
    u64::try_from(value.map_or(0, Value::to_int)).unwrap_or_default()
}

pub(super) fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Drops the database accounts an action made that it did not keep.
async fn unmake(site: &dyn Acting) {
    let made = site.made_accounts();
    if let Some(accounts) = site.accounts() {
        for id in made {
            let _ = accounts.remove(&id).await;
        }
    }
}

/// Runs `handler` as one action in `write`, once begun: committed when
/// the handler answers, then its mails sent; rolled back, its mails
/// dropped, when it dies or fails.
pub(super) async fn act<'w, T: Mailed>(
    write: Result<Write<'w>, DbError>,
    handler: Handler<T>,
    asked: &Asked<'_>,
    site: &dyn Acting,
) -> Result<T, hyscribe_write::Error> {
    let mut write = write?;
    let answer = handler(&mut write, asked, site).await;
    settle(write, answer, site).await
}

/// The end of [`act`], once its handler gave `answer`.
async fn settle<T: Mailed>(
    write: Write<'_>,
    answer: Result<T, Stop<T>>,
    site: &dyn Acting,
) -> Result<T, hyscribe_write::Error> {
    let answer = match answer {
        Ok(answer) => write.commit().await.map(|()| answer).map_err(Into::into),
        // Nothing the action queued is sent: the outbox is the request's.
        Err(Stop::Died(answer)) => {
            unmake(site).await;
            site.settle_files(false);
            return Ok(answer);
        }
        Err(Stop::Failed(err)) => Err(err),
    };
    if answer.is_err() {
        unmake(site).await;
    }
    site.settle_files(answer.is_ok());
    let answer = answer.inspect_err(|_| site.outbox().clear())?;
    let (waited, sent) = site.outbox().send().await;
    Ok(answer.mailed(waited, sent))
}

/// The test theme and requests through the router, for the screens' tests.
#[cfg(test)]
pub(super) use widgets::tests::{approved_theme, live};

#[cfg(test)]
pub(crate) mod tests;
