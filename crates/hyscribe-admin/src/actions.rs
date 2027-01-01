// SPDX-License-Identifier: AGPL-3.0-or-later

//! The checks admin actions make before they write, as WordPress makes
//! them: `check_admin_referer()`, `check_ajax_referer()` and the
//! capability checks of each action. An action that passes them all goes
//! to its write's handler in the HTTP route ([`action`] names it), or is
//! answered `501` when it has none, as is one whose next step is not ported.

use hyscribe_auth::caps::{
    CapPost, CapabilityData, post_type_exists, taxonomy_cap, taxonomy_cap_of,
};
use hyscribe_kses::{esc_html, esc_url, esc_url_raw, sanitize_key};
use hyscribe_model::hooks::{apply_filters, editable_role};
use hyscribe_phpser::{
    Key, Maybe, Value, absint, addslashes, lookup, maybe_unserialize, php_trim, remove_query_arg,
};
use hyscribe_render::formatting::sanitize_text_field;

/// What the checks read of the site and the current user.
pub trait ActionSite: CapabilityData {
    /// `current_user_can( $cap, ...$args )`.
    fn current_user_can(&self, cap: &str, args: &[Value]) -> bool;
    /// `wp_verify_nonce( $nonce, $action )` for the current user.
    fn verify_nonce(&self, nonce: &[u8], action: &str) -> bool;
    /// `wp_validate_redirect( $location, '' )`.
    fn validate_redirect(&self, location: &[u8]) -> Vec<u8>;
    /// The comment's `comment_approved`, `None` without the comment.
    fn comment_approved(&self, id: u64) -> Option<Vec<u8>>;
    /// The roles as stored, `{prefix}user_roles`.
    fn user_roles(&self) -> Option<Vec<u8>>;
    /// `wp_check_post_lock( $post )`: the display name of another user
    /// whose edit lock on the post is fresh.
    fn lock_holder(&self, post: u64) -> Option<String>;
    /// `get_user_option( $name )` of the current user.
    fn user_option(&self, name: &str) -> Option<Vec<u8>>;
    /// The settings the extensions registered (`register_setting()`), as
    /// `(group, option)`, in the order registered.
    fn registered_settings(&self) -> Vec<(String, String)>;
    /// Whether the Widgets screen is the classic one, which takes the form.
    fn classic_widgets_screen(&self) -> bool;
    /// `get_stylesheet()`.
    fn stylesheet(&self) -> String;
    /// The `customize_changeset` post of `uuid`, as `find_changeset_post_id()`
    /// finds it in any status: its ID and status.
    fn changeset(&self, uuid: &str) -> Option<(u64, String)>;
    /// The UUID of the changeset the Customizer adopts where none is named.
    fn adopted_changeset(&self) -> Option<String>;
    /// The post types the extensions registered, as the admin shows them.
    fn registered_types(&self) -> Vec<crate::own_types::OwnType>;
    /// `wp_is_post_autosave( $id )`.
    fn autosave(&self, id: u64) -> bool;
    /// `wp_revisions_enabled( $id )`, of a type with revisions where
    /// `supported`.
    fn revisions_enabled(&self, _id: u64, supported: bool) -> bool {
        supported
    }
}

/// `post_type_exists( $name )`, core's types and the extensions'.
pub fn post_type_known(site: &dyn ActionSite, name: &str) -> bool {
    post_type_exists(name) || site.registered_types().iter().any(|own| own.name == name)
}

/// The request an action is read from.
pub struct Asked<'a> {
    /// `$_GET`, unslashed.
    pub get: &'a [(Key, Value)],
    /// `$_POST`, unslashed.
    pub post: &'a [(Key, Value)],
    /// The `Referer` header.
    pub referer: Option<&'a [u8]>,
    /// `$_SERVER['REQUEST_URI']`, unslashed.
    pub uri: &'a [u8],
    /// `home_url()`.
    pub home: &'a str,
    /// `get_current_user_id()`.
    pub user: u64,
    /// `time()`, in Unix seconds.
    pub now: i64,
    /// `$_SERVER['REMOTE_ADDR']`.
    pub ip: &'a [u8],
    /// `$_SERVER['HTTP_USER_AGENT']`, empty when not sent.
    pub agent: &'a [u8],
    /// `$_POST` when a handler changed it after the request was made, as
    /// the Menus screen does with `nav-menu-data`; `$_REQUEST` is not.
    pub form: Option<&'a [(Key, Value)]>,
}

impl Asked<'_> {
    /// `$_REQUEST[ $name ]`: `$_POST`'s before `$_GET`'s.
    pub fn request(&self, name: &str) -> Option<&Value> {
        lookup(self.post, name).or_else(|| lookup(self.get, name))
    }

    /// `$_REQUEST['plugin']` as text, empty when absent.
    pub fn plugin(&self) -> String {
        let plugin = self.request("plugin").map(Value::to_php_string);
        String::from_utf8_lossy(&plugin.unwrap_or_default()).into_owned()
    }

    /// `$_GET[ $name ]`.
    pub fn get(&self, name: &str) -> Option<&Value> {
        lookup(self.get, name)
    }

    /// `$_POST[ $name ]`.
    pub fn post(&self, name: &str) -> Option<&Value> {
        lookup(self.posted(), name)
    }

    /// `$_POST` as the handlers read it.
    pub fn posted(&self) -> &[(Key, Value)] {
        self.form.unwrap_or(self.post)
    }

    /// `! empty( $_REQUEST[ $name ] )`.
    fn filled(&self, name: &str) -> bool {
        self.request(name).is_some_and(|value| !value.is_empty())
    }

    /// `(int) $_REQUEST[ $name ]`, 0 when not set.
    fn int(&self, name: &str) -> i64 {
        self.request(name).map_or(0, Value::to_int)
    }

    /// `$_REQUEST[ $name ]`, if a string equal to `text`.
    fn is(&self, name: &str, text: &str) -> bool {
        self.request(name).and_then(Value::as_bytes) == Some(text.as_bytes())
    }

    /// `! empty( $_REQUEST['action'] ) ? sanitize_text_field( ... ) : ''`.
    fn action(&self) -> Vec<u8> {
        self.request("action")
            .filter(|action| !action.is_empty())
            .and_then(Value::as_bytes)
            .map(sanitize_text_field)
            .unwrap_or_default()
    }

    /// `wp_get_referer()`.
    fn referer(&self, site: &dyn ActionSite) -> Option<Vec<u8>> {
        self.wp_get_referer(&|location| site.validate_redirect(location))
    }

    /// `wp_get_referer()`, with `validate` as `wp_validate_redirect( $location, '' )`.
    pub fn wp_get_referer(&self, validate: &dyn Fn(&[u8]) -> Vec<u8>) -> Option<Vec<u8>> {
        let given = self
            .request("_wp_http_referer")
            .filter(|referer| !referer.is_empty())
            .and_then(Value::as_bytes);
        let raw = given.or(self
            .referer
            .filter(|r| !Value::String(r.to_vec()).is_empty()))?;
        let here = [self.home.as_bytes(), self.uri].concat();
        let validated = (raw != self.uri && raw != here).then(|| validate(raw));
        validated.filter(|referer| !referer.is_empty())
    }

    /// The Add form, which PHP skips when a Retry button was pressed.
    pub fn adds_request(&self) -> bool {
        let action = self
            .post("action")
            .and_then(Value::as_bytes)
            .unwrap_or_default();
        self.post("privacy_action_email_retry").is_none()
            && matches!(
                sanitize_key(action).as_str(),
                "add_export_personal_data_request" | "add_remove_personal_data_request"
            )
    }

    /// The selected rows of a personal data requests table.
    pub fn request_ids(&self) -> Vec<u64> {
        self.request("request_id")
            .map(hyscribe_phpser::wp_parse_id_list)
            .unwrap_or_default()
    }

    /// `WP_List_Table::current_action()` when it is not empty, `delete_all`
    /// for a list that empties a status.
    pub fn current_action(&self, delete_all: bool) -> Option<Value> {
        if delete_all
            && ["delete_all", "delete_all2"]
                .iter()
                .any(|n| self.request(n).is_some())
        {
            return Some(Value::String(b"delete_all".to_vec()));
        }
        if self.filled("filter_action") {
            return None;
        }
        self.request("action")
            .filter(|action| action.as_bytes() != Some(b"-1") && !action.is_empty())
            .cloned()
    }
}

/// How a refusal is sent.
#[derive(Debug, PartialEq)]
pub enum Body {
    /// `wp_die()`'s page, with its title.
    Page(&'static str, String),
    /// `wp_die()` for an Ajax request: the message alone.
    Text(String),
    /// `wp_send_json_error()`.
    Json(&'static str),
}

/// A refusal: its status and what is sent.
#[derive(Debug, PartialEq)]
pub struct Refusal {
    /// The HTTP status.
    pub status: u16,
    /// What is sent.
    pub body: Body,
}

/// `wp_die()`'s default title.
const ERROR: &str = "HyScribe &rsaquo; Error";

/// A request whose checks are not ported: answered 501, and no handler runs.
fn not_ported() -> Refusal {
    Refusal {
        status: 501,
        body: Body::Text(String::new()),
    }
}

fn died(status: u16, message: impl Into<String>) -> Refusal {
    Refusal {
        status,
        body: Body::Page(ERROR, message.into()),
    }
}

/// `wp_die( '<h1>You need a higher level of permission.</h1><p>...</p>', 403 )`.
fn higher(message: &str) -> Refusal {
    died(
        403,
        format!("<h1>You need a higher level of permission.</h1><p>{message}</p>"),
    )
}

/// One response of `WP_Ajax_Response::add()`, to the action `action` on
/// the object `id`: `data` (XML already), then the `supplemental` fields.
pub fn ajax_response(
    action: &str,
    (what, id, position): (&str, u64, &str),
    data: &str,
    supplemental: &[(&str, &[u8])],
) -> String {
    let fields: String = supplemental
        .iter()
        .map(|(key, value)| {
            let value = String::from_utf8_lossy(value);
            format!("<{key}><![CDATA[{value}]]></{key}>")
        })
        .collect();
    format!(
        "<response action='{action}_{id}'><{what} id='{id}' position='{position}'>{data}<supplemental>{fields}</supplemental></{what}></response>"
    )
}

/// `WP_Ajax_Response::send()`'s XML of `responses`.
pub fn wp_ajax(responses: &[String]) -> String {
    format!(
        "<?xml version='1.0' encoding='UTF-8' standalone='yes'?><wp_ajax>{}</wp_ajax>",
        responses.concat()
    )
}

fn ajax(status: u16, body: &str) -> Refusal {
    Refusal {
        status,
        body: Body::Text(body.into()),
    }
}

/// The checks' outcome: `Ok` once they pass, for the `501` of a write not
/// ported.
pub type Checked = Result<(), Refusal>;

/// `wp_nonce_ays( $action )`.
fn nonce_ays(site: &dyn ActionSite, asked: &Asked) -> Refusal {
    let mut html = String::from("The link you followed has expired.");
    if let Some(referer) = asked.referer(site) {
        let back = site.validate_redirect(&esc_url_raw(&remove_query_arg(&[b"updated"], &referer)));
        html.push_str(&format!(
            "</p><p><a href=\"{}\">Please try again.</a>",
            String::from_utf8_lossy(&esc_url(&back))
        ));
    }
    Refusal {
        status: 403,
        body: Body::Page("An error occurred.", html),
    }
}

/// `wp_verify_nonce()` of the value given, `(string)` cast.
fn verified(site: &dyn ActionSite, nonce: Option<&Value>, action: &str) -> bool {
    nonce.is_some_and(|nonce| site.verify_nonce(&nonce.to_php_string(), action))
}

/// `check_admin_referer( $action, $field )`.
fn admin_referer(site: &dyn ActionSite, asked: &Asked, action: &str, field: &str) -> Checked {
    if verified(site, asked.request(field), action) {
        Ok(())
    } else {
        Err(nonce_ays(site, asked))
    }
}

/// `check_admin_referer( $action )`.
pub fn referer(site: &dyn ActionSite, asked: &Asked, action: &str) -> Checked {
    admin_referer(site, asked, action, "_wpnonce")
}

/// `check_ajax_referer( $action, $field )`: `-1` with a `403`.
fn ajax_referer(
    site: &dyn ActionSite,
    asked: &Asked,
    action: &str,
    field: Option<&str>,
) -> Checked {
    let nonce = field
        .and_then(|field| asked.request(field))
        .or_else(|| asked.request("_ajax_nonce"))
        .or_else(|| asked.request("_wpnonce"));
    if verified(site, nonce, action) {
        Ok(())
    } else {
        Err(ajax(403, "-1"))
    }
}

/// `current_user_can( $cap, $id )`.
fn can_for(site: &dyn ActionSite, cap: &str, id: i64) -> bool {
    site.current_user_can(cap, &[Value::Int(id)])
}

/// `(array) $value`'s items.
pub fn items(value: &Value) -> Vec<Value> {
    match value {
        Value::Array(entries) => entries.iter().map(|(_, item)| item.clone()).collect(),
        value => vec![value.clone()],
    }
}

/// The display name of who holds a fresh edit lock on the post.
fn lock_holder(site: &dyn ActionSite, id: i64) -> Option<String> {
    site.lock_holder(u64::try_from(id).unwrap_or_default())
}

/// The checks of an action on the admin screen `screen` (hs-admin's path
/// without `/hs-admin/`); `None` for a request that is not one.
pub fn admin(site: &dyn ActionSite, screen: &str, asked: &Asked, post: bool) -> Option<Checked> {
    // `admin.php`'s `set_screen_options()`, before any screen's own.
    if screen_options(asked) {
        return Some(admin_referer(
            site,
            asked,
            "screen-options-nonce",
            "screenoptionnonce",
        ));
    }
    // `admin.php` serves the plugin's page of a `page` and ends there, before
    // the screen's own actions; that page checks what it is asked to do.
    if asked.get("page").is_some() {
        return None;
    }
    let checked = match screen {
        "edit" => posts_list(site, asked)?,
        "post" => post_action(site, asked, post)?,
        "edit-tags" => terms_list(site, asked)?,
        "edit-comments" => comments_list(site, asked)?,
        "comment" => comment_action(site, asked)?,
        "users" => users_list(site, asked)?,
        "user-new" => user_new(site, asked)?,
        "profile" | "user-edit" => user_edit(site, asked, screen == "profile")?,
        "options" => options(site, asked),
        "options-permalink" => permalinks(site, asked)?,
        "options-privacy" => privacy(site, asked)?,
        "export-personal-data" | "erase-personal-data" => {
            personal_data(site, asked, screen == "erase-personal-data")?
        }
        "themes" => themes(site, asked)?,
        "plugins" => plugins(site, asked)?,
        "revision" => restore(site, asked)?,
        "upload" => media_list(site, asked)?,
        "widgets" => widgets(site, asked)?,
        _ => return None,
    };
    Some(checked)
}

/// Whether `action` is one the posts list does itself, `-1` its menu's
/// first line.
pub fn core_list_action(action: &str) -> bool {
    ["-1", "delete", "delete_all", "edit", "trash", "untrash"].contains(&action)
}

/// `WP_Media_List_Table::current_action()`: attaching, detaching and
/// emptying the Trash before the list's own.
pub fn media_action(asked: &Asked) -> Option<Value> {
    let named = |name: &str| Some(Value::String(name.as_bytes().to_vec()));
    let given = |name| asked.request(name).is_some();
    if given("media") && given("found_post_id") {
        return named("attach");
    }
    if given("media") && given("parent_post_id") {
        return named("detach");
    }
    if given("delete_all") || given("delete_all2") {
        return named("delete_all");
    }
    asked.current_action(false)
}

/// `upload.php`'s bulk actions in list mode: the mode the list's form sends,
/// else the user's.
fn media_list(site: &dyn ActionSite, asked: &Asked) -> Option<Checked> {
    let doaction = media_action(asked)?;
    let mode = asked.get("mode").and_then(Value::as_bytes);
    let mode = match mode.filter(|mode| matches!(*mode, b"grid" | b"list")) {
        Some(mode) => Some(mode.to_vec()),
        None => site.user_option("media_library_mode"),
    };
    if mode.is_none_or(|mode| mode == b"grid" || Value::String(mode).is_empty()) {
        return None;
    }
    if !site.current_user_can("upload_files", &[]) {
        return Some(Err(no_access()));
    }
    Some(referer(site, asked, "bulk-media").and_then(|()| media_bulk(site, asked, &doaction)))
}

/// The refusals of `upload.php`'s action before its first write: the
/// first attachment the user may not change, or that cannot be.
fn media_bulk(site: &dyn ActionSite, asked: &Asked, doaction: &Value) -> Checked {
    let ids = match (asked.request("media"), asked.request("ids")) {
        (Some(media), _) => items(media),
        (None, Some(Value::String(ids))) => ids
            .split(|&b| b == b',')
            .map(|id| Value::String(id.to_vec()))
            .collect(),
        _ => return Ok(()),
    };
    let Some(first) = ids.first().map(Value::to_int) else {
        return Ok(());
    };
    let (denied, failed): (&str, Option<String>) = match doaction.as_bytes() {
        Some(b"trash") => (
            "Sorry, you are not allowed to move this item to the Trash.",
            trash_check(&post_status(site, first)).map(Into::into),
        ),
        Some(b"untrash") => (
            "Sorry, you are not allowed to restore this item from the Trash.",
            untrash_check(&post_status(site, first)).map(Into::into),
        ),
        Some(b"delete") => {
            let post = u64::try_from(first).ok().and_then(|id| site.post(id));
            let attachment = post.is_some_and(|post| post.post_type == "attachment");
            let error = (!attachment).then(|| "Error in deleting the attachment.".into());
            ("Sorry, you are not allowed to delete this item.", error)
        }
        _ => return Ok(()),
    };
    if !can_for(site, "delete_post", first) {
        return Err(died(500, denied));
    }
    failed.map_or(Ok(()), |error| Err(died(500, error)))
}

/// `revision.php`'s restore of a revision the user may edit the post of,
/// unlocked and with its revisions on; the screen sends any other back.
fn restore(site: &dyn ActionSite, asked: &Asked) -> Option<Checked> {
    let args = crate::revisions::RevisionArgs::read(&|name| asked.request(name).cloned())?;
    if args.action != "restore" {
        return None;
    }
    let revision = site
        .post(args.revision)
        .filter(|r| r.post_type == "revision")?;
    let post = site.post(revision.parent)?;
    if !can_for(site, "edit_post", post.id.cast_signed()) {
        return None;
    }
    let own = site.registered_types();
    let own = own.iter().find(|own| own.name == post.post_type);
    let supported = own.is_none_or(|own| own.supports("revisions"));
    if !site.revisions_enabled(post.id, supported) && !site.autosave(revision.id)
        || site.lock_holder(post.id).is_some()
    {
        return None;
    }
    Some(referer(
        site,
        asked,
        &format!("restore-post_{}", args.revision),
    ))
}

/// `admin.php`'s refusal of a screen the menu does not offer the user.
fn no_access() -> Refusal {
    died(403, "Sorry, you are not allowed to access this page.")
}

/// Back-compat redirects on `edit.php` to a post's comments (`?p=`,
/// `?attachment_id=`, `?page_id=`), checked before any bulk action.
pub fn edit_comment_redirect(asked: &Asked) -> Option<u64> {
    ["p", "attachment_id", "page_id"]
        .into_iter()
        .find_map(|name| asked.request(name).filter(|id| !id.is_empty()).map(absint))
}

/// `edit.php`'s back-compat redirects and bulk actions on posts, pages and
/// the types extensions registered: `edit.php` dies for a type that does
/// not exist or has no screen, and a registered type is checked by its own
/// `edit_posts`.
fn posts_list(site: &dyn ActionSite, asked: &Asked) -> Option<Checked> {
    enum Step {
        Redirect,
        Bulk(Value),
    }
    let step = if edit_comment_redirect(asked).is_some() {
        Step::Redirect
    } else {
        Step::Bulk(asked.current_action(true)?)
    };
    let name = match asked.request("post_type").map(Value::to_php_string) {
        None => "post".to_string(),
        Some(name) => String::from_utf8_lossy(&name).into_owned(),
    };
    let registered = site.registered_types();
    let own = registered.iter().find(|own| own.name == name);
    let edit = match (name.as_str(), own) {
        ("post", _) => "edit_posts".to_string(),
        ("page", _) => "edit_pages".to_string(),
        (_, Some(own)) if own.show_ui => own.cap("edit_posts"),
        // No screen: `edit.php` dies, once the posts menu has let the user in.
        (_, own) if own.is_some() || !post_type_exists(&name) => {
            if !site.current_user_can("edit_posts", &[]) {
                return Some(Err(no_access()));
            }
            let message = if own.is_some() {
                "Sorry, you are not allowed to edit posts in this post type."
            } else {
                "Invalid post type."
            };
            return Some(Err(died(500, message)));
        }
        _ => return Some(Ok(())),
    };
    // The menu offers the posts list to who may edit posts.
    if !site.current_user_can("edit_posts", &[]) {
        return Some(Err(no_access()));
    }
    if !site.current_user_can(&edit, &[]) {
        return Some(Err(higher(
            "Sorry, you are not allowed to edit posts in this post type.",
        )));
    }
    match step {
        Step::Redirect => Some(Ok(())),
        Step::Bulk(doaction) => Some(posts_bulk(site, asked, &doaction)),
    }
}

/// The status check of `wp_trash_post()` or `wp_untrash_post()`, which
/// fail without writing for a post in, or not in, the Trash.
type StatusCheck = fn(&str) -> Option<&'static str>;

fn trash_check(status: &str) -> Option<&'static str> {
    (status == "trash").then_some("Error in moving the item to Trash.")
}

fn untrash_check(status: &str) -> Option<&'static str> {
    (status != "trash").then_some("Error in restoring the item from Trash.")
}

/// `get_post( $id )`'s status, empty without the post.
fn post_status(site: &dyn ActionSite, id: i64) -> String {
    let post = u64::try_from(id).ok().and_then(|id| site.post(id));
    post.map(|post| post.status).unwrap_or_default()
}

fn posts_bulk(site: &dyn ActionSite, asked: &Asked, doaction: &Value) -> Checked {
    referer(site, asked, "bulk-posts")?;
    // `ids` and `post` that PHP refuses with a fatal error are not ported,
    // nor emptying a status (`delete_all`), which no action below matches.
    let ids = match (
        asked.request("media"),
        asked.request("ids"),
        asked.request("post"),
    ) {
        (Some(media), _, _) => items(media),
        (None, Some(Value::String(ids)), _) => {
            let parts = ids.split(|&b| b == b',');
            parts.map(|id| Value::String(id.to_vec())).collect()
        }
        (None, None, Some(Value::Array(posts))) => items(&Value::Array(posts.clone())),
        _ => return Ok(()),
    };
    let first = match ids.first() {
        Some(id) if asked.request("media").is_none_or(|media| !media.is_empty()) => id.to_int(),
        _ => return Ok(()),
    };
    let (denied, check): (&str, Option<StatusCheck>) = match doaction.as_bytes() {
        Some(b"trash") => (
            "Sorry, you are not allowed to move this item to the Trash.",
            Some(trash_check),
        ),
        Some(b"untrash") => (
            "Sorry, you are not allowed to restore this item from the Trash.",
            Some(untrash_check),
        ),
        Some(b"delete") => ("Sorry, you are not allowed to delete this item.", None),
        _ => return Ok(()),
    };
    // The first post is written unless refused, or locked and skipped.
    if !can_for(site, "delete_post", first) {
        return Err(died(500, denied));
    }
    if doaction.as_bytes() == Some(b"trash") && lock_holder(site, first).is_some() {
        return Ok(());
    }
    let error = check.and_then(|check| check(&post_status(site, first)));
    error.map_or(Ok(()), |error| Err(died(500, error)))
}

/// `post.php`'s trash, restore and delete; `None` for the edit screen.
fn post_action(site: &dyn ActionSite, asked: &Asked, post: bool) -> Option<Checked> {
    let title = "Sorry, you are not allowed to edit this item.";
    let mismatch = |message: &str| Refusal {
        status: 400,
        body: Body::Page(title, message.into()),
    };
    let (get_id, post_id) = (asked.get("post"), asked.post("post_ID"));
    let differ =
        matches!((get_id, post_id), (Some(get), Some(post)) if get.to_int() != post.to_int());
    let id = get_id.or(post_id).map_or(0, Value::to_int);
    let found = u64::try_from(id)
        .ok()
        .filter(|&id| id != 0)
        .and_then(|id| site.post(id));
    // `WP_Screen::get()` asks `use_block_editor_for_post()` first, which
    // checks the meta box loader's nonce for a post it is not told to leave
    // to an extension's editor, before `post.php`'s own checks.
    if !differ
        && asked.get("meta-box-loader").is_some()
        && found.is_some()
        && !crate::editor::replaced(u64::try_from(id).unwrap_or_default())
        && let Err(refused) = admin_referer(site, asked, "meta-box-loader", "meta-box-loader-nonce")
    {
        return Some(Err(refused));
    }
    if differ {
        return Some(Err(mismatch("A post ID mismatch has been detected.")));
    }
    let given_type = asked.post("post_type");
    if let (Some(given), Some(found)) = (given_type, &found)
        && given.as_bytes() != Some(found.post_type.as_bytes())
    {
        return Some(Err(mismatch("A post type mismatch has been detected.")));
    }
    let action = action("post", asked);
    let (gone, denied, check): (&str, &str, Option<StatusCheck>) = match action.as_slice() {
        b"trash" => (
            "The item you are trying to move to the Trash no longer exists.",
            "Sorry, you are not allowed to move this item to the Trash.",
            Some(trash_check),
        ),
        b"untrash" => (
            "The item you are trying to restore from the Trash no longer exists.",
            "Sorry, you are not allowed to restore this item from the Trash.",
            Some(untrash_check),
        ),
        b"delete" => (
            "This item has already been deleted.",
            "Sorry, you are not allowed to delete this item.",
            None,
        ),
        b"editpost" | b"preview" => {
            return Some(referer(site, asked, &format!("update-post_{id}")));
        }
        b"get-post-lock" => return take_lock(site, asked, (id, found)),
        b"post-quickdraft-save" if post => return Some(quickdraft(site, asked, found, id)),
        _ => return post.then_some(Ok(())),
    };
    let nonce = format!("{}-post_{id}", String::from_utf8_lossy(&action));
    Some(referer(site, asked, &nonce).and_then(|()| {
        let found = found.ok_or_else(|| died(410, gone))?;
        if !post_type_known(site, &found.post_type) {
            return Err(died(400, "Invalid post type."));
        }
        if !can_for(site, "delete_post", id) {
            return Err(died(403, denied));
        }
        if action == b"trash"
            && let Some(name) = lock_holder(site, id)
        {
            let message =
                format!("You cannot move this item to the Trash. {name} is currently editing.");
            return Err(died(409, message));
        }
        let error = check.and_then(|check| check(&found.status));
        error.map_or(Ok(()), |error| Err(died(500, error)))
    }))
}

/// `post.php`'s `$action`: `delete` for the Delete button, `preview` for the
/// classic editor's Preview button, else `$_REQUEST['action']`; `edit` that
/// takes a lock over is `get-post-lock`.
fn post_php_action(asked: &Asked) -> Vec<u8> {
    let preview = asked.post("wp-preview").and_then(Value::as_bytes);
    if asked.post("deletepost").is_some() {
        b"delete".to_vec()
    } else if preview == Some(b"dopreview") {
        b"preview".to_vec()
    } else if asked.is("action", "edit")
        && asked
            .get("get-post-lock")
            .is_some_and(|lock| !lock.is_empty())
    {
        b"get-post-lock".to_vec()
    } else {
        asked.action()
    }
}

/// `post.php`'s checks before `get-post-lock` takes the post's lock over;
/// `None` for a post whose editor holds none.
fn take_lock(
    site: &dyn ActionSite,
    asked: &Asked,
    (id, found): (i64, Option<CapPost>),
) -> Option<Checked> {
    let own = site.registered_types();
    let edited = |post: &CapPost| {
        let own = own.iter().find(|own| own.name == post.post_type);
        match own {
            Some(own) => own.show_ui,
            None => ["post", "page", "attachment"].contains(&post.post_type.as_str()),
        }
    };
    let found = found.filter(edited)?;
    if !can_for(site, "edit_post", id) {
        let refused = "Sorry, you are not allowed to edit this item.";
        return Some(Err(died(403, refused)));
    }
    if found.status == "trash" {
        let refused = "You cannot edit this item because it is in the Trash. Please restore it and try again.";
        return Some(Err(died(409, refused)));
    }
    Some(referer(site, asked, &format!("lock-post_{id}")))
}

/// `WP_Terms_List_Table::current_action()`: `bulk-delete` for the bulk action.
fn terms_action(asked: &Asked) -> Option<Vec<u8>> {
    if asked.is("action", "delete") && asked.request("delete_tags").is_some() {
        return Some(b"bulk-delete".to_vec());
    }
    let action = asked.current_action(false)?.to_php_string();
    // A Delete of no term does nothing: the list is shown, or sent back to
    // where it was when the request names that.
    if action == b"delete" && asked.request("tag_ID").is_none() && !asked.filled("_wp_http_referer")
    {
        return None;
    }
    Some(action)
}

/// `trim( $_POST[ $name ] )` of the Quick Draft form, on the slashed value
/// as PHP trims it; `None` for an array, PHP's fatal error.
pub fn quickdraft_field(asked: &Asked, name: &str) -> Option<Vec<u8>> {
    let given = match asked.post(name) {
        Some(Value::Array(_)) => return None,
        given => given.map(Value::to_php_string).unwrap_or_default(),
    };
    Some(php_trim(&addslashes(&given)).to_vec())
}

/// Whether the Quick Draft form has a title or content, which a draft
/// needs; `None` for a field PHP cannot trim.
pub fn quickdraft_filled(asked: &Asked) -> Option<bool> {
    let title = quickdraft_field(asked, "post_title")?;
    let content = quickdraft_field(asked, "content")?;
    Some(!Value::String(title).is_empty() || !Value::String(content).is_empty())
}

/// `post.php`'s Quick Draft: `exit` for who may not create posts, then,
/// with a valid nonce, the referer of its post's type and, once the form is
/// filled, `edit_post()`'s capability check. The rest answers with the form.
fn quickdraft(site: &dyn ActionSite, asked: &Asked, found: Option<CapPost>, id: i64) -> Checked {
    if !site.current_user_can("edit_posts", &[]) {
        return Err(ajax(200, ""));
    }
    if !verified(site, asked.request("_wpnonce"), "add-post") {
        return Ok(());
    }
    let kind = found.map(|post| post.post_type).unwrap_or_default();
    referer(site, asked, &format!("add-{kind}"))?;
    match quickdraft_filled(asked) {
        Some(true) if !can_for(site, "edit_post", id) => {
            Err(died(500, "Sorry, you are not allowed to edit this post."))
        }
        _ => Ok(()),
    }
}

/// `edit-tags.php`'s actions on categories, tags and extensions' taxonomies.
fn terms_list(site: &dyn ActionSite, asked: &Asked) -> Option<Checked> {
    let doaction = terms_action(asked)?;
    // Without a taxonomy the screen is not ported.
    let taxonomy = asked.request("taxonomy").and_then(Value::as_bytes);
    let taxonomy = taxonomy.map(|name| String::from_utf8_lossy(name).into_owned());
    // A taxonomy that is neither core's two nor an extension's has no screen.
    let manage = match taxonomy.as_deref() {
        Some(name @ ("category" | "post_tag")) => taxonomy_cap(name, "manage_terms"),
        Some(name) => {
            let own = hyscribe_model::hooks::taxonomies();
            match own.iter().find(|own| own.name == name) {
                Some(own) => {
                    let screen = crate::own_taxonomies::TaxonomyScreen::registered(
                        &own.name,
                        &own.object_types,
                        &own.args,
                    );
                    if !screen.show_ui {
                        return Some(Err(died(
                            500,
                            "Sorry, you are not allowed to edit terms in this taxonomy.",
                        )));
                    }
                    Some(screen.manage_terms)
                }
                None => None,
            }
        }
        None => None,
    };
    let Some(manage) = manage else {
        return Some(Ok(()));
    };
    if !site.current_user_can(&manage, &[]) {
        return Some(Err(higher(
            "Sorry, you are not allowed to manage terms in this taxonomy.",
        )));
    }
    let checked = match doaction.as_slice() {
        // Adding and bulk deleting check the taxonomy's own capabilities, which
        // core's two map to `manage_terms`, checked above.
        b"add-tag" => admin_referer(site, asked, "add-tag", "_wpnonce_add-tag").and_then(|()| {
            let may = taxonomy_cap_of(taxonomy.as_deref().unwrap_or_default(), "edit_terms")
                .is_some_and(|cap| site.current_user_can(&cap, &[]));
            if may {
                Ok(())
            } else {
                Err(higher(
                    "Sorry, you are not allowed to create terms in this taxonomy.",
                ))
            }
        }),
        b"delete" if asked.request("tag_ID").is_some() => {
            let id = asked.int("tag_ID");
            referer(site, asked, &format!("delete-tag_{id}")).and_then(|()| {
                if can_for(site, "delete_term", id) {
                    Ok(())
                } else {
                    Err(higher("Sorry, you are not allowed to delete this item."))
                }
            })
        }
        b"bulk-delete" => referer(site, asked, "bulk-tags").and_then(|()| {
            let name = taxonomy.as_deref().unwrap_or_default();
            let may = taxonomy_cap_of(name, "delete_terms")
                .is_some_and(|cap| site.current_user_can(&cap, &[]));
            if may {
                Ok(())
            } else {
                Err(higher("Sorry, you are not allowed to delete these items."))
            }
        }),
        b"editedtag" => {
            let id = asked.post("tag_ID").map_or(0, Value::to_int);
            referer(site, asked, &format!("update-tag_{id}")).and_then(|()| {
                if can_for(site, "edit_term", id) {
                    Ok(())
                } else {
                    Err(higher("Sorry, you are not allowed to edit this item."))
                }
            })
        }
        _ => Ok(()),
    };
    Some(checked)
}

/// `edit-comments.php`'s bulk actions, which refuse nothing after the
/// nonce: comments the user may not edit are left out.
fn comments_list(site: &dyn ActionSite, asked: &Asked) -> Option<Checked> {
    asked.current_action(true)?;
    if !site.current_user_can("edit_posts", &[]) {
        return Some(Err(no_access()));
    }
    Some(referer(site, asked, "bulk-comments"))
}

/// `comment.php`'s `$action`.
fn comment_php_action(asked: &Asked) -> Vec<u8> {
    let action = match asked.action() {
        _ if asked.post("deletecomment").is_some() => b"deletecomment".to_vec(),
        action if action == b"cdc" => b"delete".to_vec(),
        action if action == b"mac" => b"approve".to_vec(),
        action => action,
    };
    match asked.get("dt").and_then(Value::as_bytes) {
        Some(dt @ (b"spam" | b"trash")) => dt.to_vec(),
        _ => action,
    }
}

/// `comment.php`'s refusal of a comment on a trashed post, then the nonce
/// of its moderations and of the edit screen's save; `None` for its pages.
fn comment_action(site: &dyn ActionSite, asked: &Asked) -> Option<Checked> {
    let id = asked.request("c").map(absint);
    let post = id.and_then(|id| site.comment_post(id));
    if post
        .and_then(|post| site.post(post))
        .is_some_and(|post| post.status == "trash")
    {
        return Some(Err(died(
            500,
            "You cannot edit this comment because the associated post is in the Trash. Please restore the post first, then try again.",
        )));
    }
    let id = id.unwrap_or_default();
    let nonce = match comment_php_action(asked).as_slice() {
        b"approvecomment" | b"unapprovecomment" => format!("approve-comment_{id}"),
        b"deletecomment" | b"trashcomment" | b"untrashcomment" | b"spamcomment"
        | b"unspamcomment" => format!("delete-comment_{id}"),
        b"editedcomment" => {
            let id = asked.post("comment_ID").map_or(0, Value::to_int);
            // `edit_comment()`'s own check.
            let checked = referer(
                site,
                asked,
                &format!("update-comment_{}", id.unsigned_abs()),
            );
            return Some(checked.and_then(|()| {
                if can_for(site, "edit_comment", id) {
                    Ok(())
                } else {
                    Err(died(
                        500,
                        "Sorry, you are not allowed to edit comments on this post.",
                    ))
                }
            }));
        }
        _ => return None,
    };
    Some(referer(site, asked, &nonce))
}

/// The user IDs of `$_REQUEST['users']`, `intval()`ed.
pub fn user_ids(asked: &Asked) -> Vec<i64> {
    asked
        .request("users")
        .map(|users| items(users).iter().map(Value::to_int).collect())
        .unwrap_or_default()
}

/// `WP_Users_List_Table::current_action()`: `promote` for the role change.
fn users_action(asked: &Asked) -> Option<Vec<u8>> {
    if asked.request("changeit").is_some() {
        return Some(b"promote".to_vec());
    }
    asked
        .current_action(false)
        .as_ref()
        .map(Value::to_php_string)
}

/// The action of a request whose checks passed, as its write's handler is
/// registered: `screen-options` for the Screen Options form, the lists'
/// `current_action()`, `post.php`'s `delete` for its Delete button,
/// `options.php`'s email confirmation (`adminhash`) and dismissal, the
/// Privacy screen's `$_POST['action']`, else `$_REQUEST['action']`.
pub fn action(screen: &str, asked: &Asked) -> Vec<u8> {
    match screen {
        "admin-ajax" => asked.action(),
        _ if screen_options(asked) => b"screen-options".to_vec(),
        "users" => users_action(asked).unwrap_or_default(),
        "edit" | "edit-comments" => (asked.current_action(true).as_ref())
            .map(Value::to_php_string)
            .unwrap_or_default(),
        "comment" => comment_php_action(asked),
        "profile" | "user-edit" if asked.action() != b"update" => {
            let given = asked.request("user_id").filter(|id| !id.is_empty());
            let own = screen == "profile"
                || given.map_or(0, |id| id.to_int().unsigned_abs()) == asked.user;
            if own && (asked.get("newuseremail").is_some() || dismiss_email(asked)) {
                b"profile-email".to_vec()
            } else {
                Vec::new()
            }
        }
        "options" if asked.get("adminhash").is_some_and(|hash| !hash.is_empty()) => {
            b"adminhash".to_vec()
        }
        "options" if dismissed(asked) => b"dismiss".to_vec(),
        // Those two handlers' checks run only for their own arguments.
        "options" if [&b"adminhash"[..], b"dismiss"].contains(&&asked.action()[..]) => Vec::new(),
        "options-privacy" => privacy_action(asked).unwrap_or_default(),
        "export-personal-data" | "erase-personal-data" => b"privacy-requests".to_vec(),
        "plugins" => plugins_action(asked).unwrap_or_default(),
        // `$_GET`'s, as the checks read it: a body cannot name another.
        "themes" => (asked.get("action"))
            .map(Value::to_php_string)
            .unwrap_or_default(),
        "widgets" => widgets_action(asked).unwrap_or_default().to_vec(),
        "edit-tags" => terms_action(asked).unwrap_or_default(),
        "post" => post_php_action(asked),
        _ => asked.action(),
    }
}

/// Whether the Screen Options form is posted: `$_POST['wp_screen_options']`, an array.
fn screen_options(asked: &Asked) -> bool {
    matches!(asked.post("wp_screen_options"), Some(Value::Array(_)))
}

/// `users.php`'s actions.
fn users_list(site: &dyn ActionSite, asked: &Asked) -> Option<Checked> {
    let doaction = users_action(asked)?;
    if !site.current_user_can("list_users", &[]) {
        return Some(Err(higher("Sorry, you are not allowed to list users.")));
    }
    let me = i64::try_from(asked.user).unwrap_or_default();
    let checked = match doaction.as_slice() {
        b"promote" => referer(site, asked, "bulk-users").and_then(|()| promote(site, asked, me)),
        b"dodelete" => referer(site, asked, "delete-users").and_then(|()| {
            if !asked.filled("users") || !asked.filled("delete_option") {
                return Ok(());
            }
            // Each user's `delete_user` maps to this on a single site.
            if site.current_user_can("delete_users", &[]) {
                Ok(())
            } else {
                Err(died(403, "Sorry, you are not allowed to delete users."))
            }
        }),
        b"resetpassword" => referer(site, asked, "bulk-users").and_then(|()| {
            // `edit_user` maps to nothing for oneself and to `edit_users` for
            // another, whom PHP checks before it writes.
            let others = user_ids(asked).into_iter().any(|id| id != me);
            if others && !site.current_user_can("edit_users", &[]) {
                Err(died(500, "Sorry, you are not allowed to edit this user."))
            } else {
                Ok(())
            }
        }),
        b"remove" => {
            referer(site, asked, "bulk-users").and(Err(died(400, "You cannot remove users.")))
        }
        b"doremove" => {
            referer(site, asked, "remove-users").and(Err(died(400, "You cannot remove users.")))
        }
        b"delete" => referer(site, asked, "bulk-users"),
        _ => Ok(()),
    };
    Some(checked)
}

/// The role change of `users.php`.
fn promote(site: &dyn ActionSite, asked: &Asked, me: i64) -> Checked {
    if !site.current_user_can("promote_users", &[]) {
        return Err(died(403, "Sorry, you are not allowed to edit this user."));
    }
    if !asked.filled("users") {
        return Ok(());
    }
    let role = match asked.request("new_role") {
        Some(Value::String(role)) => role.clone(),
        None => Vec::new(),
        // An array is a fatal error in PHP, which writes nothing.
        Some(_) => return Err(not_ported()),
    };
    let stored = site.user_roles().unwrap_or_default();
    let all = match maybe_unserialize(&stored) {
        Maybe::Value(Value::Array(all)) => all,
        _ => Vec::new(),
    };
    let editable = role == b"none" || editable_role(&all, &role) == Ok(true);
    if Value::String(role.clone()).is_empty() || !editable {
        return Err(died(
            403,
            "Sorry, you are not allowed to give users that role.",
        ));
    }
    // Each user's `promote_user` maps to `promote_users`, checked above.
    for id in user_ids(asked) {
        if id != me {
            return Ok(());
        }
        if role == b"none" {
            return Err(died(403, "Sorry, you cannot remove your own role."));
        }
    }
    Ok(())
}

/// `user-new.php`'s actions.
fn user_new(site: &dyn ActionSite, asked: &Asked) -> Option<Checked> {
    let (nonce, field) = if asked.is("action", "adduser") {
        ("add-user", "_wpnonce_add-user")
    } else if asked.is("action", "createuser") {
        ("create-user", "_wpnonce_create-user")
    } else {
        return None;
    };
    if !site.current_user_can("create_users", &[]) {
        return Some(Err(higher("Sorry, you are not allowed to create users.")));
    }
    Some(admin_referer(site, asked, nonce, field))
}

fn dismiss_email(asked: &Asked) -> bool {
    asked.get("dismiss").and_then(Value::as_bytes)
        == Some(format!("{}_new_email", asked.user).as_bytes())
}

/// `user-edit.php`'s and `profile.php`'s actions.
fn user_edit(site: &dyn ActionSite, asked: &Asked, profile: bool) -> Option<Checked> {
    let me = asked.user;
    let given = asked
        .request("user_id")
        .filter(|id| !id.is_empty())
        .map_or(0, |id| id.to_int().unsigned_abs());
    let own = profile || given == me;
    // An update must pass its own checks even when the link carries a hash.
    let update = asked.action() == b"update";
    let confirmed = own && !update && asked.get("newuseremail").is_some();
    let dismiss = own && !update && dismiss_email(asked);
    if !update && !dismiss && !confirmed {
        return None;
    }
    let id = if given == 0 && own { me } else { given };
    if id == 0 || !site.user_exists(id) {
        return Some(Err(died(500, "Invalid user ID.")));
    }
    if confirmed {
        return Some(Ok(()));
    }
    if dismiss {
        return Some(referer(site, asked, &format!("dismiss-{me}_new_email")));
    }
    let id = i64::try_from(id).unwrap_or_default();
    Some(
        referer(site, asked, &format!("update-user_{id}")).and_then(|()| {
            if can_for(site, "edit_user", id) {
                Ok(())
            } else {
                Err(died(500, "Sorry, you are not allowed to edit this user."))
            }
        }),
    )
}

/// The option pages `options.php` saves.
const OPTION_PAGES: [&str; 8] = [
    "general",
    "discussion",
    "media",
    "reading",
    "writing",
    "misc",
    "options",
    "privacy",
];

/// `options.php`'s `$option_page`: `options` when not given.
pub fn option_page(asked: &Asked) -> Vec<u8> {
    let given = asked
        .request("option_page")
        .filter(|page| !page.is_empty())
        .and_then(Value::as_bytes)
        .map(|page| sanitize_text_field(&addslashes(page)))
        .filter(|page| !Value::String(page.clone()).is_empty());
    given.unwrap_or_else(|| b"options".to_vec())
}

/// `options.php`'s dismissal of a pending admin email change.
fn dismissed(asked: &Asked) -> bool {
    asked.get("dismiss").and_then(Value::as_bytes) == Some(b"new_admin_email")
}

/// `options.php`'s capability for `$option_page`: `manage_options`, as its
/// `option_page_capability_{$option_page}` filter leaves it.
fn option_page_capability(page: &[u8]) -> String {
    let hook = format!("option_page_capability_{}", String::from_utf8_lossy(page));
    apply_filters(&hook, "manage_options".to_string(), &[])
}

/// `options.php`'s `$allowed_options` for `page`: core's pages, and the
/// groups of the settings the extensions registered.
fn allowed_page(site: &dyn ActionSite, page: &[u8]) -> bool {
    OPTION_PAGES.iter().any(|known| known.as_bytes() == page)
        || (site.registered_settings())
            .iter()
            .any(|(group, _)| group.as_bytes() == page)
}

/// `options.php`, which saves the Settings screens.
fn options(site: &dyn ActionSite, asked: &Asked) -> Checked {
    let page = option_page(asked);
    if !site.current_user_can(&option_page_capability(&page), &[]) {
        return Err(higher(
            "Sorry, you are not allowed to manage options for this site.",
        ));
    }
    if asked.get("adminhash").is_some_and(|hash| !hash.is_empty()) {
        return Ok(());
    }
    if dismissed(asked) {
        return referer(site, asked, "dismiss-1-new_admin_email");
    }
    if asked.action() != b"update" {
        return Ok(());
    }
    let nonce = if page == b"options" && asked.post("option_page").is_none() {
        "update-options".to_string()
    } else {
        format!("{}-options", String::from_utf8_lossy(&page))
    };
    referer(site, asked, &nonce)?;
    if !allowed_page(site, &page) {
        return Err(died(
            500,
            format!(
                "<strong>Error:</strong> The <code>{}</code> options page is not in the allowed options list.",
                esc_html(&page)
            ),
        ));
    }
    Ok(())
}

/// The Permalinks screen's save.
fn permalinks(site: &dyn ActionSite, asked: &Asked) -> Option<Checked> {
    if asked.post("permalink_structure").is_none() && asked.post("category_base").is_none() {
        return None;
    }
    if !site.current_user_can("manage_options", &[]) {
        return Some(Err(no_access()));
    }
    Some(referer(site, asked, "update-permalink"))
}

/// The two forms share a screen. Retry takes precedence over Add, and
/// checked rows go through the table's nonce even when no action was chosen.
fn personal_data(site: &dyn ActionSite, asked: &Asked, erase: bool) -> Option<Checked> {
    let retry = asked.post("privacy_action_email_retry").is_some();
    let action = asked
        .post("action")
        .and_then(Value::as_bytes)
        .unwrap_or_default();
    let add = asked.adds_request();
    let bulk = !asked.request_ids().is_empty();
    if !retry && !add && !bulk && !matches!(action, b"resend" | b"complete" | b"delete" | b"-1") {
        return None;
    }
    let cap = if erase {
        "erase_others_personal_data"
    } else {
        "export_others_personal_data"
    };
    if !site.current_user_can(cap, &[]) {
        return Some(Err(no_access()));
    }
    if erase && !site.current_user_can("delete_users", &[]) {
        return Some(Err(died(
            500,
            "Sorry, you are not allowed to erase personal data on this site.",
        )));
    }
    if add && let Err(error) = referer(site, asked, "personal-data-request") {
        return Some(Err(error));
    }
    Some(if retry || bulk {
        referer(site, asked, "bulk-privacy_requests")
    } else {
        Ok(())
    })
}

/// `options-privacy.php`'s `$_POST['action']`, when not empty.
fn privacy_action(asked: &Asked) -> Option<Vec<u8>> {
    let action = asked.post("action").filter(|action| !action.is_empty())?;
    Some(action.to_php_string())
}

/// The Privacy screen's actions, outside its policy guide tab.
fn privacy(site: &dyn ActionSite, asked: &Asked) -> Option<Checked> {
    if asked.get("tab").and_then(Value::as_bytes) == Some(b"policyguide") {
        return None;
    }
    let action = privacy_action(asked)?;
    if !site.current_user_can("manage_privacy_options", &[]) {
        return Some(Err(no_access()));
    }
    Some(referer(site, asked, &String::from_utf8_lossy(&action)))
}

/// `themes.php`'s actions, which PHP runs only for who may switch themes:
/// only the nonce of a theme's activation is checked; which themes exist
/// is not ported.
fn themes(site: &dyn ActionSite, asked: &Asked) -> Option<Checked> {
    let action = asked.get("action")?;
    let switches = site.current_user_can("switch_themes", &[]);
    // The menu offers the screen to who may do either.
    if !switches && !site.current_user_can("edit_theme_options", &[]) {
        return Some(Err(no_access()));
    }
    // Anyone else is shown the screen, whatever the action.
    if !switches {
        return None;
    }
    let stylesheet = asked.get("stylesheet").map(Value::to_php_string);
    let stylesheet = String::from_utf8_lossy(&stylesheet.unwrap_or_default()).into_owned();
    match action.as_bytes() {
        Some(b"activate") => Some(referer(site, asked, &format!("switch-theme_{stylesheet}"))),
        Some(b"delete") => Some(theme_deletion(site, asked)),
        _ => Some(Ok(())),
    }
}

/// The checks of `themes.php`'s deletion, the nonce first, as PHP checks it.
/// `delete_themes` is granted only with `EXTENSION_BROWSER_INSTALL`
/// (docs/ADMIN.md).
pub fn theme_deletion(site: &dyn ActionSite, asked: &Asked) -> Checked {
    let stylesheet = asked.get("stylesheet").map(Value::to_php_string);
    let stylesheet = String::from_utf8_lossy(&stylesheet.unwrap_or_default()).into_owned();
    referer(site, asked, &format!("delete-theme_{stylesheet}"))?;
    match site.current_user_can("delete_themes", &[]) {
        true => Ok(()),
        false => Err(higher("Sorry, you are not allowed to delete this item.")),
    }
}

/// Whether the request is `themes.php`'s deletion of a theme, which the
/// Screen Options form never is.
pub fn deletes_theme(asked: &Asked) -> bool {
    action("themes", asked) == b"delete"
}

/// `WP_Plugins_List_Table::current_action()`: clearing the recently active
/// list before the list's own.
fn plugins_action(asked: &Asked) -> Option<Vec<u8>> {
    if asked.post("clear-recent-list").is_some() {
        return Some(b"clear-recent-list".to_vec());
    }
    Some(asked.current_action(false)?.to_php_string())
}

/// Whether the request is `plugins.php`'s deletion of the plugins checked,
/// which the Screen Options form never is.
pub fn deletes_plugins(asked: &Asked) -> bool {
    action("plugins", asked) == b"delete-selected"
}

/// The checks of `plugins.php`'s deletion. `delete_plugins` is granted only
/// with `EXTENSION_BROWSER_INSTALL` (docs/ADMIN.md).
pub fn plugins_deletion(site: &dyn ActionSite, asked: &Asked) -> Checked {
    if !site.current_user_can("activate_plugins", &[]) {
        return Err(no_access());
    }
    if !site.current_user_can("delete_plugins", &[]) {
        let message = "Sorry, you are not allowed to delete plugins for this site.";
        return Err(died(500, message));
    }
    referer(site, asked, "bulk-plugins")
}

/// `plugins.php`'s actions, once the menu let the user in: activating and
/// deactivating one plugin by its nonce; deleting by the list's nonce, for who may; the others
/// are not ported.
fn plugins(site: &dyn ActionSite, asked: &Asked) -> Option<Checked> {
    let action = plugins_action(asked)?;
    if action == b"delete-selected" {
        return Some(plugins_deletion(site, asked));
    }
    if !site.current_user_can("activate_plugins", &[]) {
        return Some(Err(no_access()));
    }
    let plugin = asked.plugin();
    Some(match &action[..] {
        b"activate" => referer(site, asked, &format!("activate-plugin_{plugin}")),
        b"deactivate" => referer(site, asked, &format!("deactivate-plugin_{plugin}")),
        _ => Ok(()),
    })
}

/// The action `widgets-form.php` takes from its form without JavaScript.
fn widgets_action(asked: &Asked) -> Option<&'static [u8]> {
    let sent = |name| asked.post(name).is_some();
    if sent("savewidget") || sent("removewidget") {
        return Some(b"savewidget");
    }
    sent("removeinactivewidgets").then_some(b"removeinactivewidgets")
}

/// `widgets.php`'s form without JavaScript, and the link of its
/// accessibility mode, which the screen follows past its nonce; a block
/// theme's screen, the block widgets editor, takes neither.
fn widgets(site: &dyn ActionSite, asked: &Asked) -> Option<Checked> {
    let action = widgets_action(asked);
    let access = asked.get("widgets-access").is_some();
    if (action.is_none() && !access) || !site.classic_widgets_screen() {
        return None;
    }
    if !site.current_user_can("edit_theme_options", &[]) {
        return Some(Err(no_access()));
    }
    if access && let Err(refused) = referer(site, asked, "widgets-access") {
        return Some(Err(refused));
    }
    let action = action?;
    if action == b"savewidget" {
        let id = asked.post("widget-id").map(Value::to_php_string);
        let id = crate::text(&id.unwrap_or_default());
        return Some(referer(site, asked, &format!("save-delete-widget-{id}")));
    }
    let field = "_wpnonce_remove_inactive_widgets";
    Some(admin_referer(site, asked, "remove-inactive-widgets", field))
}

/// The nonce of the Menus screen's `action`, past the screen's own checks;
/// `saves` when it was posted locations to save.
pub fn nav_menus(site: &dyn ActionSite, asked: &Asked, action: &[u8], saves: bool) -> Checked {
    match action {
        b"add-menu-item" => {
            admin_referer(site, asked, "add-menu_item", "menu-settings-column-nonce")
        }
        b"move-up-menu-item" | b"move-down-menu-item" => referer(site, asked, "move-menu_item"),
        b"delete-menu-item" => {
            let action = format!("delete-menu_item_{}", asked.int("menu-item"));
            referer(site, asked, &action)
        }
        b"delete" => referer(
            site,
            asked,
            &format!("delete-nav_menu-{}", asked.int("menu")),
        ),
        b"delete_menus" => referer(site, asked, "nav_menus_bulk_actions"),
        b"update" => admin_referer(site, asked, "update-nav_menu", "update-nav-menu-nonce"),
        b"locations" if saves => referer(site, asked, "save-menu-locations"),
        _ => Ok(()),
    }
}

/// The Ajax actions `admin-ajax.php` answers for a user logged in, by the
/// method that registers them.
const AJAX_GET: [&str; 8] = [
    "fetch-list",
    "ajax-tag-search",
    "imgedit-preview",
    "oembed-cache",
    "autocomplete-user",
    "dashboard-widgets",
    "logged-in",
    "rest-nonce",
];

const AJAX_POST: [&str; 88] = [
    "oembed-cache",
    "image-editor",
    "delete-comment",
    "delete-tag",
    "delete-link",
    "delete-meta",
    "delete-post",
    "trash-post",
    "untrash-post",
    "delete-page",
    "dim-comment",
    "add-link-category",
    "add-tag",
    "get-tagcloud",
    "get-comments",
    "replyto-comment",
    "edit-comment",
    "add-menu-item",
    "add-meta",
    "add-user",
    "closed-postboxes",
    "hidden-columns",
    "meta-box-reordering",
    "update-welcome-panel",
    "menu-get-metabox",
    "wp-link-ajax",
    "menu-locations-save",
    "menu-quick-search",
    "meta-box-order",
    "get-permalink",
    "sample-permalink",
    "inline-save",
    "inline-save-tax",
    "find_posts",
    "widgets-order",
    "save-widget",
    "delete-inactive-widgets",
    "set-post-thumbnail",
    "date_format",
    "time_format",
    "wp-remove-post-lock",
    "dismiss-wp-pointer",
    "upload-attachment",
    "get-attachment",
    "query-attachments",
    "save-attachment",
    "save-attachment-compat",
    "send-link-to-editor",
    "send-attachment-to-editor",
    "save-attachment-order",
    "media-create-image-subsizes",
    "heartbeat",
    "get-revision-diffs",
    "save-user-color-scheme",
    "update-widget",
    "query-themes",
    "parse-embed",
    "set-attachment-thumbnail",
    "parse-media-shortcode",
    "destroy-sessions",
    "install-plugin",
    "activate-plugin",
    "update-plugin",
    "crop-image",
    "generate-password",
    "save-wporg-username",
    "delete-plugin",
    "search-plugins",
    "search-install-plugins",
    "update-theme",
    "delete-theme",
    "install-theme",
    "get-post-thumbnail-html",
    "get-community-events",
    "edit-theme-plugin-file",
    "wp-privacy-export-personal-data",
    "wp-privacy-erase-personal-data",
    "health-check-site-status-result",
    "health-check-dotorg-communication",
    "health-check-is-in-debug-mode",
    "health-check-background-updates",
    "health-check-loopback-requests",
    "health-check-get-sizes",
    "toggle-auto-updates",
    "send-password-reset",
    "wp-fullscreen-save-post",
    "press-this-save-post",
    "press-this-add-category",
];

/// The color schemes `register_admin_color_schemes()` registers, and
/// HyScribe's (ADR 0008).
const COLOR_SCHEMES: [&str; 10] = [
    "fresh",
    "light",
    "modern",
    "blue",
    "midnight",
    "sunrise",
    "ectoplasm",
    "ocean",
    "coffee",
    "hyscribe",
];

/// The Ajax actions core's own classes hook: those of its taxonomies, the
/// Customizer's and those of the classic header and background screens.
const AJAX_HOOKED: [&str; 16] = [
    "add-category",
    "add-post_tag",
    "customize_save",
    "customize_trash",
    "customize_refresh_nonces",
    "customize_load_themes",
    "customize_override_changeset_lock",
    "customize_dismiss_autosave_or_lock",
    "load-available-menu-items-customizer",
    "search-available-menu-items-customizer",
    "customize-nav-menus-insert-auto-draft",
    "custom-background-add",
    "set-background-image",
    "custom-header-crop",
    "custom-header-add",
    "custom-header-remove",
];

/// Whether `action` is one of core's Ajax actions, which an extension's
/// hooks never answer, ported or not.
pub fn core_ajax(action: &str) -> bool {
    action == DEPENDENCIES
        || AJAX_GET.contains(&action)
        || AJAX_POST.contains(&action)
        || AJAX_HOOKED.contains(&action)
}

/// `WP_Plugin_Dependencies::check_plugin_dependencies_during_ajax()`'s action.
const DEPENDENCIES: &str = "check_plugin_dependencies";

/// `admin-ajax.php`: the action's checks for the logged in user, if any.
pub fn admin_ajax(site: Option<&dyn ActionSite>, asked: &Asked) -> Checked {
    // An empty action, `''` or `'0'`, is refused as one not registered.
    let action = match asked.request("action") {
        Some(action @ Value::String(_)) => action.to_php_string(),
        _ => return Err(ajax(400, "0")),
    };
    let action = String::from_utf8_lossy(&action).into_owned();
    // A visitor's actions; hyscribe-http answers each one that passes here.
    let Some(site) = site else {
        return match action.as_str() {
            "generate-password" | "heartbeat" => Ok(()),
            _ => Err(ajax(400, "0")),
        };
    };
    // The Customizer's manager is made for a request that names a changeset
    // or turns it on, and checks its own nonce first. Actions with no
    // arm here are not ported (ADR 0037) and go to no handler.
    if ["wp_customize", "customize_changeset_uuid"]
        .iter()
        .any(|n| asked.request(n).is_some())
    {
        let named = asked.request("customize_changeset_uuid");
        return match (action.as_str(), named) {
            ("customize_save", Some(_)) if asked.post("action").is_some() => {
                customize_save(site, asked)
            }
            ("update-widget", _) if asked.post("action").is_some() => customize_widget(site, asked),
            (
                "load-available-menu-items-customizer" | "search-available-menu-items-customizer",
                _,
            ) => customize_menu_items(site, asked),
            ("customize-nav-menus-insert-auto-draft", _) => customize_insert(site, asked),
            ("customize_refresh_nonces", _) => customize_refresh_nonces(site, asked),
            ("customize_trash", _) => customize_trash(site, asked),
            ("customize_dismiss_autosave_or_lock", _) => customize_dismiss(site, asked),
            _ => Err(not_ported()),
        };
    }
    let registered = |given: Option<&Value>, list: &[&str]| {
        given.and_then(Value::as_bytes) == Some(action.as_bytes()) && list.contains(&&*action)
    };
    let known = action == DEPENDENCIES
        || registered(asked.get("action"), &AJAX_GET)
        || registered(asked.post("action"), &AJAX_POST)
        || asked.post("action").is_some() && added_taxonomy(&action).is_some();
    if !known {
        return Err(ajax(400, "0"));
    }
    ajax_action(site, asked, &action)
}

/// The capability to edit the terms of the taxonomy whose `add-<name>`
/// `action` is, the hook `WP_Taxonomy::add_hooks()` gives each.
fn added_taxonomy(action: &str) -> Option<String> {
    taxonomy_cap_of(action.strip_prefix("add-")?, "edit_terms")
}

/// `wp_send_json_error( $code )`, with the status given.
fn json_error(status: u16, body: &'static str) -> Refusal {
    Refusal {
        status,
        body: Body::Json(body),
    }
}

/// `wp_is_uuid( $uuid )`: five groups of hexadecimal digits,
/// lower case ones alone.
pub fn is_uuid(uuid: &str) -> bool {
    let groups: Vec<&str> = uuid.split('-').collect();
    let sizes = [8, 4, 4, 4, 12];
    groups.len() == sizes.len()
        && groups.iter().zip(sizes).all(|(group, size)| {
            group.len() == size
                && group
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        })
}

/// `WP_Customize_Manager`'s setup for the changeset `uuid`, if one is named
/// (`_wp_customize_include()` and `setup_theme()`): whether the user may
/// customize.
fn customize_manager(
    site: &dyn ActionSite,
    asked: &Asked,
    uuid: Option<&str>,
) -> Result<bool, Refusal> {
    if uuid.is_some_and(|uuid| !is_uuid(uuid)) {
        return Err(ajax(200, "-1"));
    }
    // Another theme than the active one is previewed, which is not ported.
    let theme = asked.request("customize_theme").map(Value::to_php_string);
    if theme.is_some_and(|theme| !theme.is_empty() && theme != site.stylesheet().as_bytes()) {
        return Err(not_ported());
    }
    let changeset = uuid.and_then(|uuid| site.changeset(uuid));
    let customize = site.current_user_can("edit_theme_options", &[]);
    if !customize && changeset.is_none() {
        // `wp_die( $this->messenger_channel ? 0 : -1 )`.
        let channel = manager_key(asked, "customize_messenger_channel");
        let embedded = !channel.is_empty() && channel != "0";
        return Err(ajax(200, if embedded { "0" } else { "-1" }));
    }
    Ok(customize)
}

/// A key of the manager: `$_GET` and `$_POST` merged, the latter winning.
fn manager_key(asked: &Asked, name: &str) -> String {
    match asked.request(name) {
        Some(Value::String(bytes)) => sanitize_key(bytes),
        _ => String::new(),
    }
}

/// `_wp_customize_include()` and `setup_theme()` for an Ajax request whose
/// action `WP_Customize_Manager` hooks: when neither `wp_customize=on` nor a
/// non-empty `customize_changeset_uuid` is given, the manager is not loaded
/// and `admin-ajax.php` answers `400 "0"`.
fn customize_included(site: &dyn ActionSite, asked: &Asked) -> Result<bool, Refusal> {
    let on = asked.request("wp_customize").and_then(Value::as_bytes) == Some(b"on");
    let uuid = asked
        .request("customize_changeset_uuid")
        .filter(|given| !given.is_empty());
    if !on && uuid.is_none() {
        return Err(ajax(400, "0"));
    }
    let uuid = uuid.map(|_| manager_key(asked, "customize_changeset_uuid"));
    customize_manager(site, asked, uuid.as_deref())
}

/// The changeset post `(id, status)` the request names or, when no UUID was
/// given, the one `establish_loaded_changeset()` adopts.
pub fn changeset_of(site: &dyn ActionSite, asked: &Asked) -> Option<(u64, String)> {
    let given = asked
        .request("customize_changeset_uuid")
        .filter(|given| !given.is_empty());
    let uuid = match given {
        Some(_) => manager_key(asked, "customize_changeset_uuid"),
        None => site.adopted_changeset()?,
    };
    site.changeset(&uuid)
}

/// `WP_Customize_Manager::refresh_nonces()`: requires the manager to be
/// included and previewing (`is_preview()`); no nonce of its own, since
/// renewing expired nonces is its purpose.
fn customize_refresh_nonces(site: &dyn ActionSite, asked: &Asked) -> Checked {
    customize_included(site, asked).map(drop)
}

/// `WP_Customize_Manager::handle_changeset_trash_request()`, up to the
/// database lock and write.
fn customize_trash(site: &dyn ActionSite, asked: &Asked) -> Checked {
    let customize = customize_included(site, asked)?;
    if ajax_referer(site, asked, "trash_customize_changeset", Some("nonce")).is_err() {
        return Err(json_error(
            200,
            r#"{"success":false,"data":{"code":"invalid_nonce","message":"There was an authentication problem. Please reload and try again."}}"#,
        ));
    }
    if changeset_of(site, asked).is_none() {
        return Err(json_error(
            200,
            r#"{"success":false,"data":{"message":"No changes saved yet, so there is nothing to trash.","code":"non_existent_changeset"}}"#,
        ));
    }
    // `customize_changeset` maps `delete_post` to `customize` (`edit_theme_options`).
    if !customize {
        return Err(json_error(
            200,
            r#"{"success":false,"data":{"code":"changeset_trash_unauthorized","message":"Unable to trash changes."}}"#,
        ));
    }
    Ok(())
}

/// `WP_Customize_Manager::handle_dismiss_autosave_or_lock_request()`, up
/// to the lock and auto-draft writes. Unlike PHP, a request naming both
/// `dismiss_lock` and `dismiss_autosave` on a changeset still checks
/// `edit_post` (`customize`) before touching its lock.
fn customize_dismiss(site: &dyn ActionSite, asked: &Asked) -> Checked {
    let customize = customize_included(site, asked)?;
    if ajax_referer(
        site,
        asked,
        "customize_dismiss_autosave_or_lock",
        Some("nonce"),
    )
    .is_err()
    {
        return Err(json_error(
            403,
            r#"{"success":false,"data":"invalid_nonce"}"#,
        ));
    }
    let dismiss_lock = asked.post("dismiss_lock").is_some_and(|v| !v.is_empty());
    let dismiss_autosave = asked
        .post("dismiss_autosave")
        .is_some_and(|v| !v.is_empty());
    if !dismiss_lock && !dismiss_autosave {
        return Err(json_error(
            500,
            r#"{"success":false,"data":"unknown_error"}"#,
        ));
    }
    if dismiss_lock {
        if changeset_of(site, asked).is_none() && !dismiss_autosave {
            return Err(json_error(
                404,
                r#"{"success":false,"data":"no_changeset_to_dismiss_lock"}"#,
            ));
        }
        if !customize {
            return Err(json_error(
                403,
                r#"{"success":false,"data":"cannot_remove_changeset_lock"}"#,
            ));
        }
    }
    Ok(())
}

/// `WP_Customize_Widgets::wp_ajax_update_widget()`, up to the hooks it fires.
fn customize_widget(site: &dyn ActionSite, asked: &Asked) -> Checked {
    let customize = customize_on(site, asked)?;
    ajax_referer(site, asked, "update-widget", Some("nonce"))?;
    allowed(customize)
}

/// The manager of an Ajax request that turns the Customizer on or names a
/// changeset, and whether the user may customize.
fn customize_on(site: &dyn ActionSite, asked: &Asked) -> Result<bool, Refusal> {
    let given = asked.request("customize_changeset_uuid");
    let on = asked.request("wp_customize").and_then(Value::as_bytes) == Some(b"on");
    if !on && given.is_none() {
        return Err(not_ported());
    }
    let uuid = given.filter(|given| !given.is_empty());
    let uuid = uuid.map(|_| manager_key(asked, "customize_changeset_uuid"));
    customize_manager(site, asked, uuid.as_deref())
}

/// `ajax_load_available_items()` and `ajax_search_available_items()`, up to
/// what they read. The panel adds them for a user who may customize.
fn customize_menu_items(site: &dyn ActionSite, asked: &Asked) -> Checked {
    if !customize_on(site, asked)? {
        return Err(ajax(400, "0"));
    }
    let action = "customize-menus";
    ajax_referer(site, asked, action, Some("customize-menus-nonce"))
}

/// `ajax_insert_auto_draft_post()`, up to its insert.
fn customize_insert(site: &dyn ActionSite, asked: &Asked) -> Checked {
    if !customize_on(site, asked)? {
        return Err(ajax(400, "0"));
    }
    let field = Some("customize-menus-nonce");
    if ajax_referer(site, asked, "customize-menus", field).is_err() {
        return Err(json_error(400, r#"{"success":false,"data":"bad_nonce"}"#));
    }
    let params = asked.post("params").and_then(Value::as_array);
    let Some(params) = params.filter(|params| !params.is_empty()) else {
        let missing = r#"{"success":false,"data":"missing_params"}"#;
        return Err(json_error(400, missing));
    };
    let known = [b"post_type".as_slice(), b"post_title"];
    if !(params.iter()).all(|(key, _)| known.contains(&key.to_php_string().as_slice())) {
        let illegal = r#"{"success":false,"data":"illegal_params"}"#;
        return Err(json_error(400, illegal));
    }
    let (post_type, title) = created_post(asked);
    if !post_type_known(site, &post_type) {
        let missing = r#"{"success":false,"data":"missing_post_type_param"}"#;
        return Err(json_error(400, missing));
    }
    // The panel makes posts and pages alone.
    let (create, publish, failed) = match post_type.as_str() {
        "post" => (
            "edit_posts",
            "publish_posts",
            r#"{"success":false,"data":{"message":"Post could not be created: Empty title."}}"#,
        ),
        "page" => (
            "edit_pages",
            "publish_pages",
            r#"{"success":false,"data":{"message":"Page could not be created: Empty title."}}"#,
        ),
        _ => return Err(not_ported()),
    };
    if !site.current_user_can(create, &[]) || !site.current_user_can(publish, &[]) {
        let refused = r#"{"success":false,"data":"insufficient_post_permissions"}"#;
        return Err(json_error(403, refused));
    }
    match &title[..] {
        b"" => {
            let missing = r#"{"success":false,"data":"missing_post_title"}"#;
            Err(json_error(400, missing))
        }
        b"0" => Err(json_error(200, failed)),
        _ => Ok(()),
    }
}

/// The type and the trimmed title `$_POST['params']` gives a new post, an
/// array read as empty.
pub fn created_post(asked: &Asked) -> (String, Vec<u8>) {
    let params = asked.post("params");
    let given = |name: &str| {
        let given = params.and_then(|params| params.get_str(name));
        given.and_then(Value::as_bytes).unwrap_or_default()
    };
    let post_type = String::from_utf8_lossy(given("post_type")).into_owned();
    (post_type, php_trim(given("post_title")).to_vec())
}

/// `wp_ajax_customize_save`, up to the first write: the manager's setup,
/// then `save()` and the start of `save_changeset_post()`. A schedule and an
/// autosave are not ported and answer 501 (ADR 0037).
fn customize_save(site: &dyn ActionSite, asked: &Asked) -> Checked {
    let uuid = manager_key(asked, "customize_changeset_uuid");
    // An empty value is no UUID: the manager makes one, which no save names.
    if uuid.is_empty()
        && asked
            .request("customize_changeset_uuid")
            .is_some_and(Value::is_empty)
    {
        return Err(not_ported());
    }
    let customize = customize_manager(site, asked, Some(&uuid))?;
    let stylesheet = site.stylesheet();
    let nonce = asked.request("nonce");
    if !verified(site, nonce, &format!("save-customize_{stylesheet}")) {
        return Err(json_error(
            200,
            "{\"success\":false,\"data\":\"invalid_nonce\"}",
        ));
    }
    // `current_user_can( 'edit_post' )` of the changeset: the `customize`
    // capability, which whoever names no stored one has. A changeset already
    // published is refused later, by the save itself, with a fresh UUID for
    // the next one.
    if !customize {
        let denied = "{\"success\":false,\"data\":\"cannot_edit_changeset_post\"}";
        return Err(json_error(200, denied));
    }
    if asked
        .post("customize_changeset_data")
        .is_some_and(|data| !data.is_empty())
    {
        let data = asked
            .post("customize_changeset_data")
            .map(Value::to_php_string);
        let decoded = data.and_then(|data| hyscribe_phpser::json_decode(&data));
        if !matches!(decoded, Some(Value::Array(_))) {
            return Err(json_error(
                200,
                "{\"success\":false,\"data\":\"invalid_customize_changeset_data\"}",
            ));
        }
    }
    if let Some(status) = asked.post("customize_changeset_status") {
        let status = status.to_php_string();
        if !["draft", "pending", "publish", "future"]
            .iter()
            .any(|known| known.as_bytes() == status)
        {
            return Err(json_error(
                400,
                "{\"success\":false,\"data\":\"bad_customize_changeset_status\"}",
            ));
        }
    }
    // A date and an autosave are not ported.
    let autosave = asked.post("customize_changeset_autosave");
    let scheduled = asked.post("customize_changeset_date").is_some();
    if scheduled || autosave.is_some_and(|autosave| !autosave.is_empty()) {
        return Err(not_ported());
    }
    Ok(())
}

/// `wp_send_json_error()` with no data.
fn site_health_error() -> Refusal {
    Refusal {
        status: 200,
        body: Body::Json("{\"success\":false}"),
    }
}

/// `wp_die( -1 )` unless `can`.
fn allowed(can: bool) -> Checked {
    if can { Ok(()) } else { Err(ajax(200, "-1")) }
}

/// `$_POST[ $name ]` as `(int)` casts it, 0 when not set.
pub fn post_int(asked: &Asked, name: &str) -> i64 {
    asked.post(name).map_or(0, Value::to_int)
}

/// The screen a user setting is saved for: `wp_die( 0 )` unless
/// `sanitize_key()` keeps it.
fn screen_page(asked: &Asked) -> Checked {
    let page = asked.post("page").map_or(Some(&b""[..]), Value::as_bytes);
    if page.is_some_and(|page| sanitize_key(page).as_bytes() == page) {
        Ok(())
    } else {
        Err(ajax(200, "0"))
    }
}

fn ajax_action(site: &dyn ActionSite, asked: &Asked, action: &str) -> Checked {
    match action {
        "delete-tag" => {
            let id = post_int(asked, "tag_ID");
            ajax_referer(site, asked, &format!("delete-tag_{id}"), None)?;
            allowed(can_for(site, "delete_term", id))
        }
        "add-tag" => {
            ajax_referer(site, asked, "add-tag", Some("_wpnonce_add-tag"))?;
            let taxonomy = asked.post("taxonomy").filter(|t| !t.is_empty());
            let taxonomy = taxonomy.map_or(b"post_tag".to_vec(), Value::to_php_string);
            // An unknown taxonomy is a fatal error in PHP.
            let cap = taxonomy_cap_of(&String::from_utf8_lossy(&taxonomy), "edit_terms");
            cap.map_or(Ok(()), |cap| allowed(site.current_user_can(&cap, &[])))
        }
        "inline-save-tax" => {
            ajax_referer(site, asked, "taxinlineeditnonce", Some("_inline_edit"))?;
            let taxonomy = asked
                .post("taxonomy")
                .and_then(Value::as_bytes)
                .map(sanitize_key);
            if taxonomy_cap_of(&taxonomy.unwrap_or_default(), "edit_terms").is_none() {
                return Err(ajax(200, "0"));
            }
            let id = post_int(asked, "tax_ID");
            allowed(id != 0 && can_for(site, "edit_term", id))
        }
        "inline-save" => {
            ajax_referer(site, asked, "inlineeditnonce", Some("_inline_edit"))?;
            let id = post_int(asked, "post_ID");
            if id == 0 {
                return Err(ajax(200, ""));
            }
            let (cap, kind) = match asked.post("post_type").and_then(Value::as_bytes) {
                Some(b"page") => ("edit_page", "page"),
                _ => ("edit_post", "post"),
            };
            if !can_for(site, cap, id) {
                let message = format!("Sorry, you are not allowed to edit this {kind}.");
                return Err(ajax(200, &message));
            }
            match lock_holder(site, id) {
                Some(name) => {
                    let name = esc_html(name.as_bytes());
                    let message =
                        format!("Saving is disabled: {name} is currently editing this {kind}.");
                    Err(ajax(200, &message))
                }
                None => Ok(()),
            }
        }
        "sample-permalink" => {
            let field = Some("samplepermalinknonce");
            ajax_referer(site, asked, "samplepermalink", field)?;
            match post_int(asked, "post_id") {
                0 => Err(ajax(200, "")),
                id => allowed(can_for(site, "edit_post", id)),
            }
        }
        "get-post-thumbnail-html" => {
            let id = post_int(asked, "post_id");
            ajax_referer(site, asked, &format!("update-post_{id}"), None)?;
            allowed(can_for(site, "edit_post", id))
        }
        "ajax-tag-search" => assigned(site, asked.get("tax")),
        "get-tagcloud" => assigned(site, asked.post("tax")),
        "get-comments" => {
            ajax_referer(site, asked, "get-comments", None)?;
            let id = asked.request("p").map_or(0, absint);
            allowed(id != 0 && can_for(site, "edit_post", id.cast_signed()))
        }
        "wp-link-ajax" => {
            let field = Some("_ajax_linking_nonce");
            ajax_referer(site, asked, "internal-linking", field)
        }
        "add-meta" => {
            ajax_referer(site, asked, "add-meta", Some("_ajax_nonce-add-meta"))?;
            let adds = ["metakeyselect", "metakeyinput"];
            if adds.iter().all(|name| asked.post(name).is_none()) {
                // The entry changed names the post whose capability is asked.
                return Ok(());
            }
            let id = post_int(asked, "post_id");
            allowed(can_for(site, "edit_post", id))
        }
        "delete-meta" => {
            let id = post_int(asked, "id");
            ajax_referer(site, asked, &format!("delete-meta_{id}"), None)
        }
        "delete-comment" | "dim-comment" => comment_ajax(site, asked, action == "dim-comment"),
        "save-attachment" | "save-attachment-compat" => attachment_ajax(site, asked, action),
        "wp-remove-post-lock" => {
            let id = post_int(asked, "post_ID");
            let lock = asked.post("active_post_lock");
            let post = u64::try_from(id).ok().and_then(|id| site.post(id));
            // `wp_die( 0 )` without a post or a lock sent to drop.
            if id == 0 || lock.is_none_or(Value::is_empty) || post.is_none() {
                return Err(ajax(200, "0"));
            }
            ajax_referer(site, asked, &format!("update-post_{id}"), None)?;
            allowed(can_for(site, "edit_post", id))?;
            // `explode()` of a list is a fatal error in PHP, which this
            // reaches only past the checks above, as `explode()` does.
            if matches!(lock, Some(Value::Array(_))) {
                return Err(not_ported());
            }
            Ok(())
        }
        // `wp_ajax_image_editor()`: a post the user may edit, then its nonce.
        "image-editor" => {
            let id = post_int(asked, "postid");
            allowed(id != 0 && can_for(site, "edit_post", id))?;
            ajax_referer(site, asked, &format!("image_editor-{id}"), None)
        }
        // `wp_ajax_imgedit_preview()`, registered for `$_GET`.
        "imgedit-preview" => {
            let id = asked.get("postid").map_or(0, Value::to_int);
            allowed(id != 0 && can_for(site, "edit_post", id))?;
            ajax_referer(site, asked, &format!("image_editor-{id}"), None)
        }
        // `wp_ajax_crop_image()`: the nonce of `nonce` alone, then a post the
        // user may edit, which `wp_send_json_error()` refuses.
        "crop-image" => {
            let id = asked.post("id").map_or(0, absint);
            let nonce = asked.request("nonce");
            if !verified(site, nonce, &format!("image_editor-{id}")) {
                return Err(ajax(403, "-1"));
            }
            match id != 0 && can_for(site, "edit_post", id.cast_signed()) {
                true => Ok(()),
                false => Err(site_health_error()),
            }
        }
        "delete-post" => {
            let id = post_int(asked, "id");
            ajax_referer(site, asked, &format!("delete-post_{id}"), None)?;
            // No one may delete a post that is not there, which PHP checks next.
            allowed(can_for(site, "delete_post", id))
        }
        // `wp_send_json_error()` without a nonce.
        "heartbeat" if asked.post("_nonce").is_none_or(Value::is_empty) => Err(Refusal {
            status: 200,
            body: Body::Json("{\"success\":false}"),
        }),
        "edit-comment" | "replyto-comment" => {
            let field = "_ajax_nonce-replyto-comment";
            ajax_referer(site, asked, "replyto-comment", Some(field))?;
            if action == "edit-comment" {
                return allowed(can_for(site, "edit_comment", post_int(asked, "comment_ID")));
            }
            // `wp_ajax_replyto_comment()`: a post the user may edit.
            let post = post_int(asked, "comment_post_ID");
            let found = u64::try_from(post).ok().and_then(|id| site.post(id));
            allowed(found.is_some() && can_for(site, "edit_post", post))
        }
        "add-menu-item" => {
            let field = Some("menu-settings-column-nonce");
            ajax_referer(site, asked, "add-menu_item", field)?;
            allowed(site.current_user_can("edit_theme_options", &[]))
        }
        "menu-get-metabox" | "menu-quick-search" => {
            allowed(site.current_user_can("edit_theme_options", &[]))
        }
        "menu-locations-save" => {
            allowed(site.current_user_can("edit_theme_options", &[]))?;
            let field = Some("menu-settings-column-nonce");
            ajax_referer(site, asked, "add-menu_item", field)?;
            match asked.post("menu-locations") {
                Some(_) => Ok(()),
                None => Err(ajax(200, "0")),
            }
        }
        "closed-postboxes" => {
            ajax_referer(site, asked, "closedpostboxes", Some("closedpostboxesnonce"))?;
            // A list given as an array is a fatal error in PHP.
            let lists = ["closed", "hidden"].map(|name| asked.post(name));
            if lists
                .iter()
                .any(|list| matches!(list, Some(Value::Array(_))))
            {
                Ok(())
            } else {
                screen_page(asked)
            }
        }
        "hidden-columns" => {
            ajax_referer(
                site,
                asked,
                "screen-options-nonce",
                Some("screenoptionnonce"),
            )?;
            screen_page(asked)
        }
        "meta-box-order" => {
            ajax_referer(site, asked, "meta-box-order", None)?;
            screen_page(asked)
        }
        "meta-box-reordering" => ajax_referer(
            site,
            asked,
            "screen-options-nonce",
            Some("screenoptionnonce"),
        ),
        "update-welcome-panel" => {
            ajax_referer(
                site,
                asked,
                "welcome-panel-nonce",
                Some("welcomepanelnonce"),
            )?;
            allowed(site.current_user_can("edit_theme_options", &[]))
        }
        "save-user-color-scheme" => {
            ajax_referer(site, asked, "save-color-scheme", Some("nonce"))?;
            let scheme = asked
                .post("color_scheme")
                .and_then(Value::as_bytes)
                .map(sanitize_key);
            if COLOR_SCHEMES.contains(&scheme.unwrap_or_default().as_str()) {
                Ok(())
            } else {
                Err(Refusal {
                    status: 200,
                    body: Body::Json("{\"success\":false}"),
                })
            }
        }
        "send-password-reset" => {
            let id = post_int(asked, "user_id");
            ajax_referer(
                site,
                asked,
                &format!("reset-password-for-{id}"),
                Some("nonce"),
            )?;
            if can_for(site, "edit_user", id) {
                Ok(())
            } else {
                Err(Refusal {
                    status: 200,
                    body: Body::Json(
                        "{\"success\":false,\"data\":\"Cannot send password reset, permission denied.\"}",
                    ),
                })
            }
        }
        "destroy-sessions" => {
            let id = post_int(asked, "user_id");
            let user = u64::try_from(id).is_ok_and(|id| site.user_exists(id));
            if user
                && can_for(site, "edit_user", id)
                && verified(site, asked.post("nonce"), &format!("update-user_{id}"))
            {
                Ok(())
            } else {
                Err(Refusal {
                    status: 200,
                    body: Body::Json(
                        "{\"success\":false,\"data\":{\"message\":\"Could not log out user sessions. Please try again.\"}}",
                    ),
                })
            }
        }
        // The checks HyScribe has no tests for: past `check_ajax_referer()` and
        // the capability, `wp_send_json_error()`, as the Status tab lists none.
        "health-check-dotorg-communication"
        | "health-check-background-updates"
        | "health-check-loopback-requests"
        | "health-check-get-sizes" => {
            let nonce = match action {
                "health-check-get-sizes" => "health-check-site-status-result",
                _ => "health-check-site-status",
            };
            ajax_referer(site, asked, nonce, None)?;
            Err(site_health_error())
        }
        "widgets-order" | "save-widget" => {
            ajax_referer(site, asked, "save-sidebar-widgets", Some("savewidgets"))?;
            let named = action == "widgets-order" || asked.post("id_base").is_some();
            allowed(named && site.current_user_can("edit_theme_options", &[]))
        }
        "delete-inactive-widgets" => {
            let field = Some("removeinactivewidgets");
            ajax_referer(site, asked, "remove-inactive-widgets", field)?;
            allowed(site.current_user_can("edit_theme_options", &[]))
        }
        "wp-privacy-export-personal-data" | "wp-privacy-erase-personal-data" => {
            privacy_ajax(site, asked, action == "wp-privacy-erase-personal-data")
        }
        // `wp_ajax_get_community_events()` checks only `community_events`.
        "get-community-events" => ajax_referer(site, asked, "community_events", None),
        "search-install-plugins" => ajax_referer(site, asked, "updates", None),
        "health-check-site-status-result" => {
            ajax_referer(site, asked, "health-check-site-status-result", None)?;
            if site.current_user_can("view_site_health_checks", &[]) {
                Ok(())
            } else {
                Err(site_health_error())
            }
        }
        // Without the Customizer's manager, which checks it, there is no such
        // action; PHP dies calling the manager it lacks.
        "update-widget" => Err(ajax(400, "0")),
        // Open to every logged in user, or checked by what answers them.
        "heartbeat" | "rest-nonce" | "generate-password" | "dashboard-widgets"
        | "query-attachments" | "get-attachment" | "delete-theme" => Ok(()),
        _ => match added_taxonomy(action) {
            Some(cap) => {
                let field = format!("_ajax_nonce-{action}");
                ajax_referer(site, asked, action, Some(&field))?;
                allowed(site.current_user_can(&cap, &[]))
            }
            // An action no arm checks is refused, never handed on.
            None => Err(not_ported()),
        },
    }
}

/// The checks of a request for the terms of `taxonomy`, as sent: one that
/// is registered, whose terms the user may assign.
fn assigned(site: &dyn ActionSite, taxonomy: Option<&Value>) -> Checked {
    let name = taxonomy.and_then(Value::as_bytes).map(sanitize_key);
    match taxonomy_cap_of(&name.unwrap_or_default(), "assign_terms") {
        Some(cap) => allowed(site.current_user_can(&cap, &[])),
        None => Err(ajax(200, "0")),
    }
}

/// `wp_ajax_wp_privacy_export_personal_data()` and
/// `wp_ajax_wp_privacy_erase_personal_data()` up to their nonce: a request's
/// ID, then the capability to export others' data, or both that erase takes,
/// then the nonce of that request.
fn privacy_ajax(site: &dyn ActionSite, asked: &Asked, erase: bool) -> Checked {
    let error = |json| {
        Err(Refusal {
            status: 200,
            body: Body::Json(json),
        })
    };
    let Some(id) = asked.post("id").filter(|id| !id.is_empty()) else {
        return error("{\"success\":false,\"data\":\"Missing request ID.\"}");
    };
    let id = id.to_int();
    if id < 1 {
        return error("{\"success\":false,\"data\":\"Invalid request ID.\"}");
    }
    let (kind, caps): (_, &[&str]) = match erase {
        true => ("erase", &["erase_others_personal_data", "delete_users"]),
        false => ("export", &["export_others_personal_data"]),
    };
    if !caps.iter().all(|cap| site.current_user_can(cap, &[])) {
        return error(
            "{\"success\":false,\"data\":\"Sorry, you are not allowed to perform this action.\"}",
        );
    }
    let nonce = format!("wp-privacy-{kind}-personal-data-{id}");
    ajax_referer(site, asked, &nonce, Some("security"))
}

/// `wp_ajax_save_attachment()` and `wp_ajax_save_attachment_compat()`:
/// the attachment its user may edit, with the changes or fields it is sent;
/// `wp_send_json_error()` otherwise. Fields that are not a list are not
/// ported. A new parent must be a post the user may edit, which PHP does
/// not check here.
fn attachment_ajax(site: &dyn ActionSite, asked: &Asked, action: &str) -> Checked {
    let error = || Refusal {
        status: 200,
        body: Body::Json("{\"success\":false}"),
    };
    let id = asked.request("id").map(absint);
    let compat = action == "save-attachment-compat";
    if id.is_none() || !compat && asked.request("changes").is_none() {
        return Err(error());
    }
    let id = id.unwrap_or_default();
    if id == 0 {
        return Err(error());
    }
    if compat {
        let fields = asked.request("attachments").filter(|all| !all.is_empty());
        match fields {
            None => return Err(error()),
            Some(Value::Array(_)) => {}
            Some(_) => return Err(not_ported()),
        }
        let fields = fields.and_then(|all| all.get_str(&id.to_string()));
        if fields.is_none_or(Value::is_empty) {
            return Err(error());
        }
    }
    ajax_referer(site, asked, &format!("update-post_{id}"), Some("nonce"))?;
    let post = site
        .post(id)
        .filter(|_| can_for(site, "edit_post", id.cast_signed()));
    let Some(post) = post.filter(|post| post.post_type == "attachment") else {
        return Err(error());
    };
    let changes = asked.request("changes").filter(|_| !compat);
    let parent = changes
        .and_then(|changes| changes.get_str("parent"))
        .map_or(0, Value::to_int);
    let moved = parent != 0 && parent != post.parent.cast_signed();
    if moved && !can_for(site, "edit_post", parent) {
        return Err(error());
    }
    Ok(())
}

/// `wp_ajax_delete_comment()` and `wp_ajax_dim_comment()`: a comment
/// missing, or the status it has already, is answered with what is not
/// ported.
fn comment_ajax(site: &dyn ActionSite, asked: &Asked, dim: bool) -> Checked {
    let id = post_int(asked, "id");
    let Some(approved) = u64::try_from(id)
        .ok()
        .and_then(|id| site.comment_approved(id))
    else {
        return Ok(());
    };
    allowed(
        can_for(site, "edit_comment", id) || dim && site.current_user_can("moderate_comments", &[]),
    )?;
    // `wp_get_comment_status()`.
    let status: Option<&[u8]> = match approved.as_slice() {
        b"1" => Some(b"approved"),
        b"0" => Some(b"unapproved"),
        b"spam" => Some(b"spam"),
        b"trash" => Some(b"trash"),
        _ => None,
    };
    if dim && status.is_some() && asked.post("new").and_then(Value::as_bytes) == status {
        return Ok(());
    }
    let nonce = if dim {
        "approve-comment"
    } else {
        "delete-comment"
    };
    ajax_referer(site, asked, &format!("{nonce}_{id}"), None)
}

#[cfg(test)]
mod tests;
