// SPDX-License-Identifier: AGPL-3.0-or-later

//! Users: `wp_insert_user()`, `wp_update_user()`, `wp_delete_user()` and
//! `WP_User`'s role methods, on a single site. The hooks of an admin request
//! (new user pointers) and the mails of `wp_update_user()` are not ported.

use hyscribe_auth::{generate_password, hash_password, wp_fast_hash};
use hyscribe_db::{Meta, UserFields, Write};
use hyscribe_kses::{esc_url_raw, wp_strip_all_tags};
use hyscribe_model::form_errors::{wp_error, wp_user as checked_user};
use hyscribe_model::hooks::{Unrun, apply_filters, checked, do_action};
use hyscribe_phpser::{Key, Value, addslashes, is_empty_string, md5, php_trim, stripslashes};
use hyscribe_render::date::{format_unix, site_zone};
use hyscribe_render::formatting::{
    insert_error_message, lists_login, sanitize_email, sanitize_title, sanitize_user,
    sanitize_user_strict,
};
use hyscribe_render::kses::{refusal_messages, wp_kses_data, wp_kses_user_description};

use crate::actions::{fire, fire_between, fired, redacted};
use crate::options::{
    Autoload, add_metadata, delete_metadata, delete_object_meta, get_metadata, get_option,
    update_metadata, update_option,
};
use crate::posts::{Context, PostType, trash};
use crate::steps::{Steps, step};
use crate::terms::{LINK_CATEGORY, Registered};
use crate::{Error, MYSQL, name_filters, now, wp_filter_kses};

mod register;
mod roles;

pub use register::{Rejected, create_account, register_new_user, registration_failed};
pub use roles::{add_role, set_role};

/// The files of deleted attachments, each with the folder it must be within.
type Files = Vec<(Vec<u8>, Vec<u8>)>;

/// The core post types whose posts `wp_delete_user()` deletes with their author,
/// those with `delete_with_user`, or with it unset and supporting authors.
const DELETED_WITH_USER: [&str; 6] = [
    "post",
    "page",
    "attachment",
    "revision",
    "wp_template",
    "wp_template_part",
];

/// `wp_insert_user()`'s `$userdata`, each field `None` where the array lacks
/// it. Values are as PHP receives them; the meta functions unslash them.
/// A new user's `user_pass` is the plain password, hashed and never logged;
/// `wp_insert_user()` stores an update's as given, as PHP does.
#[derive(Clone, Default)]
pub struct UserData {
    /// `ID`: the user to update, 0 for a new one.
    pub id: u64,
    /// `user_pass`.
    pub user_pass: Option<Vec<u8>>,
    /// `user_login`.
    pub user_login: Option<Vec<u8>>,
    /// `user_nicename`.
    pub user_nicename: Option<Vec<u8>>,
    /// `user_url`.
    pub user_url: Option<Vec<u8>>,
    /// `user_email`.
    pub user_email: Option<Vec<u8>>,
    /// `display_name`.
    pub display_name: Option<Vec<u8>>,
    /// `nickname`.
    pub nickname: Option<Vec<u8>>,
    /// `first_name`.
    pub first_name: Option<Vec<u8>>,
    /// `last_name`.
    pub last_name: Option<Vec<u8>>,
    /// `description`.
    pub description: Option<Vec<u8>>,
    /// `rich_editing`.
    pub rich_editing: Option<Vec<u8>>,
    /// `syntax_highlighting`.
    pub syntax_highlighting: Option<Vec<u8>>,
    /// `infinite_scrolling`.
    pub infinite_scrolling: Option<Vec<u8>>,
    /// `comment_shortcuts`.
    pub comment_shortcuts: Option<Vec<u8>>,
    /// `admin_color`.
    pub admin_color: Option<Vec<u8>>,
    /// `use_ssl`.
    pub use_ssl: Option<Vec<u8>>,
    /// `user_registered`, `YYYY-MM-DD hh:mm:ss`.
    pub user_registered: Option<Vec<u8>>,
    /// `user_activation_key`.
    pub user_activation_key: Option<Vec<u8>>,
    /// `show_admin_bar_front`.
    pub show_admin_bar_front: Option<Vec<u8>>,
    /// `locale`.
    pub locale: Option<Vec<u8>>,
    /// `role`.
    pub role: Option<Vec<u8>>,
    /// `meta_input`: more user meta, by key.
    pub meta_input: Vec<(String, Value)>,
}

/// PHP's `empty()` of a field.
fn empty(field: &Option<Vec<u8>>) -> bool {
    field.as_deref().is_none_or(is_empty_string)
}

/// The field, or `default` where it is empty.
fn or(field: &Option<Vec<u8>>, default: &[u8]) -> Vec<u8> {
    match field {
        Some(value) if !is_empty_string(value) => value.clone(),
        _ => default.to_vec(),
    }
}

/// `mb_strlen()`.
fn mb_strlen(text: &[u8]) -> usize {
    String::from_utf8_lossy(text).chars().count()
}

/// The user meta `wp_insert_user()` writes, in its order, slashed.
fn user_meta(
    data: &UserData,
    login: &[u8],
    update: bool,
) -> (Vec<u8>, Vec<(&'static str, Vec<u8>)>) {
    let nickname = name_filters(&or(&data.nickname, login));
    let first = name_filters(&or(&data.first_name, b""));
    let last = name_filters(&or(&data.last_name, b""));
    let display = match &data.display_name {
        Some(name) if !is_empty_string(name) => name.clone(),
        _ if update => login.to_vec(),
        _ => match (is_empty_string(&first), is_empty_string(&last)) {
            (false, false) => [&first[..], b" ", &last].concat(),
            (false, true) => first.clone(),
            (true, false) => last.clone(),
            (true, true) => login.to_vec(),
        },
    };
    let comment_shortcuts = match data.comment_shortcuts.as_deref() {
        Some(value) if !is_empty_string(value) && value != b"false" => b"true".to_vec(),
        _ => b"false".to_vec(),
    };
    let mut admin_color = or(&data.admin_color, b"modern");
    admin_color.retain(|b| b.is_ascii_alphanumeric() || b" _.-@".contains(b));
    let meta = vec![
        ("nickname", nickname),
        ("first_name", first),
        ("last_name", last),
        (
            "description",
            wp_filter_kses(&or(&data.description, b""), wp_kses_user_description),
        ),
        ("rich_editing", or(&data.rich_editing, b"true")),
        (
            "syntax_highlighting",
            or(&data.syntax_highlighting, b"true"),
        ),
        ("infinite_scrolling", or(&data.infinite_scrolling, b"true")),
        ("comment_shortcuts", comment_shortcuts),
        ("admin_color", admin_color),
        (
            "use_ssl",
            if empty(&data.use_ssl) { b"0" } else { b"1" }.to_vec(),
        ),
        (
            "show_admin_bar_front",
            or(&data.show_admin_bar_front, b"true"),
        ),
        ("locale", data.locale.clone().unwrap_or_default()),
    ];
    (name_filters(&display), meta)
}

/// The text of a column `wp_unslash()` gives.
fn unslashed_text(text: &[u8]) -> String {
    String::from_utf8_lossy(&stripslashes(text)).into_owned()
}

/// `wp_insert_user( $userdata )`: a new user, its password hashed, or an
/// update of the user `id`, whose `user_pass` PHP takes for a hash and
/// stores as given (`wp_update_user()` hashes a new password). The ID.
pub async fn wp_insert_user(write: &mut Write<'_>, data: &UserData) -> Result<u64, Error> {
    let pass = data.user_pass.as_deref().unwrap_or_default();
    let pass = match data.id {
        0 => Pass::Plain(pass),
        _ if is_empty_string(pass) => Pass::Kept,
        _ => Pass::Hashed(Ok(String::from_utf8_lossy(pass).into_owned())),
    };
    let mut steps = Steps::new(write);
    let id = insert(&mut steps, data, pass, given(data)).await;
    steps.finish(id)
}

/// The keys of `$userdata` a caller gives, in the order `wp_insert_user()`
/// reads an `ArrayAccess` one, but the password, its key, the address and
/// the role, which no extension is handed.
fn given(data: &UserData) -> Vec<(String, Value)> {
    let fields = [
        ("user_login", &data.user_login),
        ("user_nicename", &data.user_nicename),
        ("user_url", &data.user_url),
        ("display_name", &data.display_name),
        ("nickname", &data.nickname),
        ("first_name", &data.first_name),
        ("last_name", &data.last_name),
        ("description", &data.description),
        ("rich_editing", &data.rich_editing),
        ("syntax_highlighting", &data.syntax_highlighting),
        ("infinite_scrolling", &data.infinite_scrolling),
        ("comment_shortcuts", &data.comment_shortcuts),
        ("admin_color", &data.admin_color),
        ("use_ssl", &data.use_ssl),
        ("user_registered", &data.user_registered),
        ("show_admin_bar_front", &data.show_admin_bar_front),
        ("locale", &data.locale),
    ];
    let mut given = Vec::new();
    if data.id != 0 {
        given.push(("ID".to_string(), Value::Int(data.id.cast_signed())));
    }
    for (key, field) in fields {
        let field = field.as_ref().map(|value| Value::String(value.clone()));
        given.extend(field.map(|value| (key.to_string(), value)));
    }
    let meta = data
        .meta_input
        .iter()
        .map(|(key, value)| (Key::String(key.clone().into_bytes()), value.clone()));
    let meta = (!data.meta_input.is_empty()).then(|| Value::Array(meta.collect()));
    given.extend(meta.map(|meta| ("meta_input".to_string(), meta)));
    given
}

/// `do_action( 'profile_update', $user_id, $old_user_data, $userdata )`,
/// which an update fires last; the old user is read only for an extension
/// on it.
const PROFILE_UPDATE: &str = "profile_update";

/// The raw fields given to `wp_insert_user()`, after the ID and, for
/// an update, the previous user.
fn saved_args(id: u64, before: Option<Value>, raw: Vec<(String, Value)>) -> Vec<Value> {
    let raw = raw
        .into_iter()
        .map(|(key, value)| (Key::String(key.into_bytes()), value));
    let mut args = vec![Value::Int(id.cast_signed())];
    args.extend(before);
    args.push(Value::Array(raw.collect()));
    args
}

/// `get_userdata()` of the user `found` before an update, while an
/// extension is on [`PROFILE_UPDATE`].
fn before_update(id: u64, found: Option<&(Vec<u8>, UserFields)>) -> Option<Value> {
    let (login, row) = found.filter(|_| crate::actions::fired(PROFILE_UPDATE))?;
    Some(wp_user(id, login, row))
}

/// A user as an action hands it: a `WP_User` of its row as the database
/// gives it, without what no extension is handed: the password, its key, the
/// address, the roles.
pub fn wp_user(id: u64, login: &[u8], row: &UserFields) -> Value {
    let id_text = id.to_string();
    let columns = [
        ("ID", id_text.as_bytes()),
        ("user_login", login),
        ("user_nicename", &row.nicename),
        ("user_url", &row.url),
        ("user_registered", row.registered.as_bytes()),
        // WordPress writes no other status on a single site.
        ("user_status", b"0"),
        ("display_name", &row.display_name),
    ];
    let columns =
        columns.map(|(name, text)| (Key::String(name.into()), Value::String(text.to_vec())));
    let data = Value::Object {
        class: b"stdClass".to_vec(),
        properties: columns.into(),
    };
    let properties = [
        ("data", data),
        ("ID", Value::Int(id.cast_signed())),
        ("filter", Value::Null),
    ];
    Value::Object {
        class: b"WP_User".to_vec(),
        properties: properties
            .map(|(name, value)| (Key::String(name.into()), value))
            .into(),
    }
}

/// What `wp_insert_user()` makes a nicename of without one: the first 50
/// characters of the login.
fn from_login(login: &[u8]) -> Vec<u8> {
    login.iter().copied().take(50).collect()
}

/// The `user_nicename` `wp_insert_user()` stores for `name`: sanitized, and
/// with a number after it while a user of another login than `login` has it.
async fn own_nicename(
    steps: &mut Steps<'_, '_, Error>,
    name: &[u8],
    login: &[u8],
) -> Result<Vec<u8>, Error> {
    let nicename = sanitize_title(name);
    if is_empty_string(&nicename) {
        return Err(Error::Refused("empty_user_nicename"));
    }
    if mb_strlen(&nicename) > 50 {
        return Err(Error::Refused("user_nicename_too_long"));
    }
    if step!(steps, nicename_owner(&nicename, login)).is_none() {
        return Ok(nicename);
    }
    let base = String::from_utf8_lossy(&nicename).into_owned();
    let mut suffix = 2;
    loop {
        let length = 49 - suffix.to_string().len();
        let alt = format!("{}-{suffix}", base.chars().take(length).collect::<String>());
        if step!(steps, nicename_owner(alt.as_bytes(), login)).is_none() {
            return Ok(alt.into_bytes());
        }
        suffix += 1;
    }
}

/// The password `wp_insert_user()` stores.
enum Pass<'a> {
    /// A password to hash.
    Plain(&'a [u8]),
    /// A hash, or why none was made.
    Hashed(std::io::Result<String>),
    /// The user's own hash.
    Kept,
}

/// `wp_insert_user()` storing `pass`.
async fn insert(
    steps: &mut Steps<'_, '_, Error>,
    data: &UserData,
    pass: Pass<'_>,
    raw: Vec<(String, Value)>,
) -> Result<u64, Error> {
    let hash = match pass {
        Pass::Plain(pass) => hash_password(pass).map(Some),
        Pass::Hashed(hash) => hash.map(Some),
        Pass::Kept => Ok(None),
    };
    let found = match data.id {
        0 => None,
        id => step!(steps, user(id)),
    };
    let hash = steps.keep(hash.map_err(Error::Random));
    let before = before_update(data.id, found.as_ref());
    let old = match data.id {
        0 => None,
        _ => Some(found.ok_or(Error::Refused("invalid_user_id"))?.1),
    };
    let pass = hash
        .or_else(|| old.as_ref().map(|old| old.pass.clone()))
        .unwrap_or_default();
    let login = sanitize_user_strict(data.user_login.as_deref().unwrap_or_default());
    if is_empty_string(&login) {
        return Err(Error::Refused("empty_user_login"));
    }
    if login.len() > 60 {
        return Err(Error::Refused("user_login_too_long"));
    }
    if old.is_none() && step!(steps, user_id_by_login(&login)).is_some() {
        return Err(Error::Refused("existing_user_login"));
    }
    if illegal(steps, &login).await {
        return Err(Error::Refused("invalid_username"));
    }
    let nicename = match &data.user_nicename {
        Some(name) if !is_empty_string(name) => sanitize_user_strict(name),
        _ => from_login(&login),
    };
    let nicename = own_nicename(steps, &nicename, &login).await?;
    let email = wp_filter_kses(
        &sanitize_email(php_trim(&or(&data.user_email, b""))),
        wp_kses_data,
    );
    let old_email = old.as_ref().map(|old| addslashes(&old.email));
    let changed_email = old_email
        .as_ref()
        .is_none_or(|old| !old.eq_ignore_ascii_case(&email));
    let email_id = php_trim(&email);
    if changed_email
        && !is_empty_string(email_id)
        && step!(steps, user_id_by_email(email_id)).is_some()
    {
        return Err(Error::Refused("existing_user_email"));
    }
    let url = or(&data.user_url, b"");
    let url = wp_filter_kses(&esc_url_raw(&wp_strip_all_tags(&url, false)), wp_kses_data);
    if mb_strlen(&url) > 100 {
        return Err(Error::Refused("user_url_too_long"));
    }
    let registered = match &data.user_registered {
        Some(date) if !is_empty_string(date) => date.clone(),
        _ => format_unix(MYSQL, now(), site_zone(b"", b"0")).into_bytes(),
    };
    let (display_name, meta) = user_meta(data, &login, old.is_some());
    let mut fields = UserFields {
        pass,
        nicename: stripslashes(&nicename),
        email: stripslashes(&email),
        url: stripslashes(&url),
        registered: unslashed_text(&registered),
        activation_key: unslashed_text(&or(&data.user_activation_key, b"")),
        display_name: stripslashes(&display_name),
    };
    let id = match &old {
        Some(old) => {
            if old_email.as_deref() != Some(&email[..]) || fields.pass != old.pass {
                fields.activation_key.clear();
            }
            let key = UserFields {
                activation_key: old.activation_key.clone(),
                ..fields.clone()
            };
            if key == *old {
                // Only the reset key differs, a column no page shows.
                step!(steps, set_activation_key(data.id, &fields.activation_key));
            } else if stored_whole(&fields) {
                step!(steps, update_user(data.id, &fields));
            }
            data.id
        }
        None if !stored_whole(&fields) => return Err(Error::Refused("user_not_stored")),
        None => step!(steps, insert_user(&login, &fields)),
    };
    let meta = meta
        .into_iter()
        .map(|(key, value)| (key.to_string(), Value::String(value)));
    for (key, value) in merge(meta.collect(), &data.meta_input) {
        if old.is_some() {
            let none = &Value::Null;
            steps
                .run(async |w| update_metadata(w, Meta::User, id, &key, &value, none).await)
                .await;
        } else {
            steps
                .run(async |w| add_metadata(w, Meta::User, id, &key, &value, false).await)
                .await;
        }
    }
    let role = match &data.role {
        Some(role) => Some(role.clone()),
        None if old.is_none() => {
            let role = steps.run(async |w| get_option(w, "default_role").await);
            Some(role.await.to_php_string())
        }
        None => None,
    };
    if let Some(role) = role {
        steps.run(async |w| set_role(w, id, &role).await).await;
    }
    if old.is_none() {
        counted(steps, "user_register", || saved_args(id, None, raw)).await;
    } else if before.is_some() {
        fire(steps, PROFILE_UPDATE, saved_args(id, before, raw)).await;
    }
    Ok(id)
}

/// Whether `wpdb` takes the nicename, address and display name of `fields`
/// whole: it writes no row with a text that is not UTF-8 or that its column
/// cuts.
fn stored_whole(fields: &UserFields) -> bool {
    let texts = [
        (&fields.nicename, 50),
        (&fields.email, 100),
        (&fields.display_name, 250),
    ];
    texts.into_iter().all(|(text, most)| {
        let text = std::str::from_utf8(text);
        text.is_ok_and(|text| text.chars().count() <= most)
    })
}

/// `array_merge()` of string keys: a key `more` repeats takes its value in
/// place, new keys follow.
fn merge(mut meta: Vec<(String, Value)>, more: &[(String, Value)]) -> Vec<(String, Value)> {
    for (key, value) in more {
        match meta.iter_mut().find(|(name, _)| name == key) {
            Some(entry) => entry.1 = value.clone(),
            None => meta.push((key.clone(), value.clone())),
        }
    }
    meta
}

/// Core registers `wp_maybe_update_user_counts` at 10 before plugins load.
async fn counted(
    steps: &mut Steps<'_, '_, Error>,
    hook: &'static str,
    args: impl FnOnce() -> Vec<Value>,
) {
    if !hyscribe_model::hooks::has_dispatch() {
        return update_user_count(steps).await;
    }
    let args = if fired(hook) {
        redacted(hook, args()).unwrap_or_default()
    } else {
        Vec::new()
    };
    fire_between(steps, hook, args.clone(), (i32::MIN, 9)).await;
    update_user_count(steps).await;
    fire_between(steps, hook, args, (10, i32::MAX)).await;
}

/// `wp_maybe_update_user_counts()` after a user is added or deleted: the
/// `user_count` option, unless it is over 10000.
async fn update_user_count(steps: &mut Steps<'_, '_, Error>) {
    // A missing count reads as 0, where PHP's default is -1: both are small.
    let known = steps.run(async |w| get_option(w, "user_count").await);
    if known.await.to_int() <= 10_000 {
        let count = step!(steps, user_count());
        let count = Value::String(count.to_string().into_bytes());
        let off = Some(Autoload::Off);
        steps
            .run(async |w| update_option(w, "user_count", &count, off).await)
            .await;
    }
}

/// The meta `wp_update_user()` reads back into `$userdata`.
const ADDITIONAL_KEYS: [&str; 12] = [
    "first_name",
    "last_name",
    "nickname",
    "description",
    "rich_editing",
    "syntax_highlighting",
    "infinite_scrolling",
    "comment_shortcuts",
    "admin_color",
    "use_ssl",
    "show_admin_bar_front",
    "locale",
];

/// What `wp_update_user()` did: the user's ID, and what it tells the
/// user of, by the user's login and address before the update.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Updated {
    /// The `ID` column of `wp_users`.
    pub id: u64,
    /// `user_login` before the update.
    pub login: Vec<u8>,
    /// `user_email` before the update.
    pub email: Vec<u8>,
    /// `$send_password_change_email`: a new password was given.
    pub password_changed: bool,
    /// `$send_email_change_email`: the address given, which differs from
    /// the old one slashed, as PHP compares them.
    pub new_email: Option<Vec<u8>>,
}

/// `wp_update_user( $userdata )`: `data`'s fields over the user's own, the
/// new password hashed.
pub async fn wp_update_user(write: &mut Write<'_>, data: &UserData) -> Result<Updated, Error> {
    let mut steps = Steps::new(write);
    let updated = update(&mut steps, data).await;
    steps.finish(updated)
}

async fn update(steps: &mut Steps<'_, '_, Error>, data: &UserData) -> Result<Updated, Error> {
    let Some((login, user)) = step!(steps, user(data.id)) else {
        return Err(Error::Refused("invalid_user_id"));
    };
    let changed = data
        .user_pass
        .as_deref()
        .filter(|pass| !is_empty_string(pass) && *pass != user.pass.as_bytes());
    let pass = changed.map_or_else(|| Ok(user.pass.clone()), hash_password);
    let new_email = data
        .user_email
        .clone()
        .filter(|email| *email != addslashes(&user.email));
    let mut merged = data.clone();
    // `$user`, the row and the meta below as `wp_update_user()` reads them.
    let column = |key: &str, value: &[u8]| (key.to_string(), Value::String(addslashes(value)));
    let mut own = vec![
        column("ID", data.id.to_string().as_bytes()),
        column("user_login", &login),
        column("user_nicename", &user.nicename),
        column("user_url", &user.url),
        column("user_registered", user.registered.as_bytes()),
        column("user_status", b"0"),
        column("display_name", &user.display_name),
    ];
    // `add_magic_quotes()` on the user's own values.
    let fill = |field: &mut Option<Vec<u8>>, value: &[u8]| {
        field.get_or_insert_with(|| addslashes(value));
    };
    fill(&mut merged.user_login, &login);
    fill(&mut merged.user_nicename, &user.nicename);
    fill(&mut merged.user_email, &user.email);
    fill(&mut merged.user_url, &user.url);
    fill(&mut merged.user_registered, user.registered.as_bytes());
    fill(
        &mut merged.user_activation_key,
        user.activation_key.as_bytes(),
    );
    fill(&mut merged.display_name, &user.display_name);
    let fields = [
        &mut merged.first_name,
        &mut merged.last_name,
        &mut merged.nickname,
        &mut merged.description,
        &mut merged.rich_editing,
        &mut merged.syntax_highlighting,
        &mut merged.infinite_scrolling,
        &mut merged.comment_shortcuts,
        &mut merged.admin_color,
        &mut merged.use_ssl,
        &mut merged.show_admin_bar_front,
        &mut merged.locale,
    ];
    for (key, field) in ADDITIONAL_KEYS.into_iter().zip(fields) {
        let values = steps.run(async |w| get_metadata(w, Meta::User, data.id, key).await);
        let values = values.await;
        let value = values.first().map(Value::to_php_string).unwrap_or_default();
        own.push(column(key, &value));
        fill(field, &value);
    }
    let raw = merge(own, &given(data));
    let id = insert(steps, &merged, Pass::Hashed(pass), raw).await?;
    Ok(Updated {
        id,
        login,
        email: user.email,
        password_changed: changed.is_some(),
        new_email,
    })
}

/// `update_login( $id, $new_login )`: the user's sign in name changed as
/// the Change Username plugin changes it, after its checks: between 3 and
/// 60 characters, kept whole by `sanitize_user( $login, true )`, not in the
/// `illegal_user_logins` filter's list and no user's yet, as the database
/// compares names. Their nicename and display name follow where they were
/// the old login, the nicename as `wp_insert_user()` makes one of a login,
/// where the plugin stores the login as it is. A change ends the user's
/// WordPress sessions, then `end_sessions` ends the ones the caller keeps;
/// only then [`PROFILE_UPDATE`] fires, as after the meta of
/// `wp_insert_user()`, given the user before and `ID` and `user_login`, so a
/// failure leaves no action run. Whether it changed: not when the login is
/// the user's own already.
pub async fn update_login(
    write: &mut Write<'_>,
    id: u64,
    login: &[u8],
    end_sessions: impl FnOnce() -> std::io::Result<()>,
) -> Result<bool, Error> {
    let mut steps = Steps::new(write);
    let renamed = rename(&mut steps, id, login, end_sessions).await;
    steps.finish(renamed)
}

async fn rename(
    steps: &mut Steps<'_, '_, Error>,
    id: u64,
    login: &[u8],
    end_sessions: impl FnOnce() -> std::io::Result<()>,
) -> Result<bool, Error> {
    let found = step!(steps, user(id));
    let Some((old, row)) = &found else {
        return Err(Error::Refused("invalid_user_id"));
    };
    if old == login {
        return Ok(false);
    }
    let length = mb_strlen(login);
    if length < 3 {
        return Err(Error::Refused("user_login_too_short"));
    }
    if length > 60 {
        return Err(Error::Refused("user_login_too_long"));
    }
    if !register::validate_username(login) {
        return Err(Error::Refused("invalid_username"));
    }
    if illegal(steps, login).await {
        return Err(Error::Refused("invalid_username"));
    }
    if step!(steps, user_id_by_login(login)).is_some() {
        return Err(Error::Refused("existing_user_login"));
    }
    // The plugin stores the login itself: an author URL needs a nicename.
    let nicename = if row.nicename.eq_ignore_ascii_case(old) {
        own_nicename(steps, &from_login(login), old).await?
    } else {
        row.nicename.clone()
    };
    let before = before_update(id, found.as_ref());
    step!(steps, rename_user(id, old, (login, &nicename)));
    let raw = vec![
        ("ID".to_string(), Value::Int(id.cast_signed())),
        ("user_login".to_string(), Value::String(login.to_vec())),
    ];
    let end = async |w: &mut Write<'_>| {
        delete_metadata(w, Meta::User, id, "session_tokens", &Value::Null, false).await
    };
    steps.run(end).await;
    steps
        .run(async |_| end_sessions().map_err(Error::Sessions))
        .await;
    if before.is_some() {
        fire(steps, PROFILE_UPDATE, saved_args(id, before, raw)).await;
    }
    Ok(true)
}

/// Whether the `illegal_user_logins` filter lists `login`, its callbacks
/// run in the write as every hook of one is.
async fn illegal(steps: &mut Steps<'_, '_, Error>, login: &[u8]) -> bool {
    const HOOK: &str = "illegal_user_logins";
    if !crate::actions::fired(HOOK) {
        return false;
    }
    let listed = async |w: &mut Write<'_>| {
        let none = Value::Array(Vec::new());
        Ok::<_, Error>(crate::actions::apply_filters(w, HOOK, none, Vec::new()))
    };
    lists_login(&steps.run(listed).await, login)
}

/// A password reset key kept for a user, for the mail that carries it.
#[derive(Debug)]
pub struct ResetKey {
    /// The `ID` column of `wp_users`.
    pub id: u64,
    /// `user_login`.
    pub login: Vec<u8>,
    /// `user_email`.
    pub email: Vec<u8>,
    /// The key, whose fast hash is stored.
    pub key: String,
}

/// A `WP_Error` of `retrieve_password()`: its code and message.
#[derive(Debug)]
pub struct Refusal {
    /// The error code.
    pub code: &'static str,
    /// The message, as markup.
    pub message: String,
}

/// The message of a form an extension's check did not run on.
const NOT_CHECKED: &str =
    "<strong>Error:</strong> Your request could not be checked. Please try again later.";

/// The message of a login or address no user has.
const NO_ACCOUNT: &str =
    "<strong>Error:</strong> There is no account with that username or email address.";

/// `get_password_reset_key()` of the user `id`: a new key's fast hash
/// stored after the time as its `user_activation_key`, with the actions
/// `retrieve_password` and `retrieve_password_key`; the `WP_Error` of the
/// update where `wp_update_user()` refuses it, as for a login
/// `illegal_user_logins` lists.
pub async fn get_password_reset_key(
    write: &mut Write<'_>,
    id: u64,
) -> Result<Result<ResetKey, Refusal>, Error> {
    let mut steps = Steps::new(write);
    let Some((login, user)) = step!(steps, user(id)) else {
        return steps.finish(Ok(Err(Refusal {
            code: "invalidcombo",
            message: NO_ACCOUNT.into(),
        })));
    };
    do_action("retreive_password", &[&login]);
    do_action("retrieve_password", &[&login]);
    let key = steps.keep(generate_password(20, false).map_err(Error::Random));
    do_action("retrieve_password_key", &[&login, &key]);
    let hashed = format!("{}:{}", now(), wp_fast_hash(key.as_bytes()));
    let data = UserData {
        id,
        user_activation_key: Some(hashed.into_bytes()),
        ..UserData::default()
    };
    let save = async |w: &mut Write<'_>| match wp_update_user(w, &data).await {
        Ok(_) => Ok(None),
        Err(Error::Refused(code)) => Ok(Some(code)),
        Err(err) => Err(err),
    };
    let refused = steps.run(save).await;
    if let Some(code) = refused {
        let message = insert_error_message(code).unwrap_or(code);
        return steps.finish(Ok(Err(Refusal {
            code,
            message: message.into(),
        })));
    }
    let email = user.email;
    steps.finish(Ok(Ok(ResetKey {
        id,
        login,
        email,
        key,
    })))
}

/// `retrieve_password( $user_login )` up to its mail, the login slashed as
/// `$_POST` holds it: the user's new reset key (`None` when
/// `send_retrieve_password_email` returns false, with no key stored), by
/// their email when the login has an `@` past its first character, else the
/// error PHP gives, or a refusal where an extension's check did not run to
/// its end.
pub async fn retrieve_password(
    write: &mut Write<'_>,
    login: &[u8],
) -> Result<Result<Option<ResetKey>, Refusal>, Error> {
    match lost_password_user(write, login).await? {
        Ok(Some(id)) => get_password_reset_key(write, id).await.map(|r| r.map(Some)),
        Ok(None) => Ok(Ok(None)),
        Err(refusal) => Ok(Err(refusal)),
    }
}

/// `retrieve_password( $user_login )` up to `get_password_reset_key()`,
/// with its filters and actions: the user it gives a key (`None` when
/// `send_retrieve_password_email` returns false), else its error, with
/// nothing written.
pub async fn lost_password_user(
    write: &mut Write<'_>,
    login: &[u8],
) -> Result<Result<Option<u64>, Refusal>, Error> {
    let login = stripslashes(login);
    let login = php_trim(&login);
    let (mut user, mut errors) = (None, None);
    let by_login =
        async |write: &mut Write<'_>| write.user_id_by_login(&sanitize_user(login)).await;
    if is_empty_string(login) {
        errors = Some(Refusal {
            code: "empty_username",
            message: "<strong>Error:</strong> Please enter a username or email address.".into(),
        });
    } else if login
        .iter()
        .position(|&b| b == b'@')
        .is_some_and(|at| at > 0)
    {
        user = write.user_id_by_email(login).await?;
        if user.is_none() {
            user = by_login(write).await?;
        }
        if user.is_none() {
            errors = Some(Refusal {
                code: "invalid_email",
                message: NO_ACCOUNT.into(),
            });
        }
    } else {
        user = by_login(write).await?;
    }
    let hook = "lostpassword_user_data";
    let (user, found) = checked(hook, || apply_filters(hook, user, &[&errors]));
    let (shown_errors, shown_user) = (shown_error(errors.as_ref()), shown_user(user));
    let hook = "lostpassword_post";
    let ((), posted) = checked(hook, || do_action(hook, &[&shown_errors, &shown_user]));
    let hook = "lostpassword_errors";
    let filter = || apply_filters(hook, shown_errors, &[&shown_user]);
    let (answer, filtered) = checked(hook, filter);
    let ran = found.and(posted).and(filtered);
    // An extension only adds a refusal: core's own stays as it is.
    let errors = errors.or_else(|| extension_refusal(&answer));
    let errors = errors.or_else(|| {
        let refusal = |Unrun| Refusal {
            code: "extension_check",
            message: NOT_CHECKED.into(),
        };
        ran.err().map(refusal)
    });
    let found = match (errors, user) {
        (Some(refusal), _) => return Ok(Err(refusal)),
        (None, Some(id)) => write.user(id).await?.map(|row| (id, row)),
        (None, None) => None,
    };
    let Some((id, (row_login, row))) = found else {
        return Ok(Err(Refusal {
            code: "invalidcombo",
            message: NO_ACCOUNT.into(),
        }));
    };
    let send = apply_filters(
        "send_retrieve_password_email",
        Value::Bool(true),
        &[&login.to_vec(), &wp_user(id, &row_login, &row)],
    );
    Ok(Ok((!send.is_empty()).then_some(id)))
}

/// The `WP_Error` of `retrieve_password()` as the hooks are handed it.
fn shown_error(errors: Option<&Refusal>) -> Value {
    let errors = errors.map(|e| [(e.code, e.message.as_str())]);
    wp_error(errors.as_ref().map_or(&[], |e| e.as_slice()))
}

/// The `WP_User` of `retrieve_password()` as the hooks are handed it, none
/// as `false`. It is without its login, which a check's message could show
/// to a visitor who knows the address alone.
fn shown_user(user: Option<u64>) -> Value {
    user.map_or(Value::Bool(false), |id| checked_user(id, None))
}

/// The refusal an extension's answer to `lostpassword_errors` makes: its
/// first message, under the code `extension_check`.
fn extension_refusal(answer: &Value) -> Option<Refusal> {
    let message = refusal_messages(answer).into_iter().next()?;
    Some(Refusal {
        code: "extension_check",
        message,
    })
}

/// `wp_signon()`'s clearing of a user's `user_activation_key` after a
/// login: one `UPDATE` of the column, with no `wp_update_user()` checks
/// or hooks.
pub async fn clear_activation_key(write: &mut Write<'_>, id: u64) -> Result<(), Error> {
    write.clear_activation_key(id).await?;
    Ok(())
}

/// `wp_set_password( $password, $user_id )`: the password's hash stored and
/// the reset key cleared; the user's new hash.
pub async fn wp_set_password(
    write: &mut Write<'_>,
    password: &[u8],
    id: u64,
) -> Result<String, Error> {
    let mut steps = Steps::new(write);
    let (_, user) = set_password(&mut steps, password, id).await;
    steps.finish(Ok(user.pass))
}

/// [`wp_set_password`]'s steps; the user's login and row as written.
async fn set_password(
    steps: &mut Steps<'_, '_, Error>,
    password: &[u8],
    id: u64,
) -> (Vec<u8>, UserFields) {
    let (login, mut user) = step!(steps, user(id)).unwrap_or_default();
    user.pass = steps.keep(hash_password(password).map_err(Error::Random));
    user.activation_key.clear();
    step!(steps, update_user(id, &user));
    do_action("wp_set_password", &[&password.to_vec(), &id]);
    (login, user)
}

/// `reset_password()` of the user `id` with a slashed password: the hash set,
/// the key cleared and the nag emptied; the login and email, for the notice.
pub async fn reset_password(
    write: &mut Write<'_>,
    id: u64,
    password: &[u8],
) -> Result<(Vec<u8>, Vec<u8>), Error> {
    // The hooks get the password as PHP gives it, slashed.
    let new_pass = password.to_vec();
    do_action("password_reset", &[&id, &new_pass]);
    let mut steps = Steps::new(write);
    let (login, user) = set_password(&mut steps, password, id).await;
    let (nag, none) = (Value::Bool(false), Value::Null);
    let meta = async |w: &mut Write<'_>| {
        update_metadata(w, Meta::User, id, "default_password_nag", &nag, &none).await
    };
    steps.run(meta).await;
    do_action("after_password_reset", &[&id, &new_pass]);
    steps.finish(Ok((login, user.email)))
}

/// `send_confirmation_on_profile_email()`'s rows for the user `id` asking
/// for `email`, valid and not its own, slashed as `$_POST` holds it: the
/// change waits in `_new_email` under a random hash for its confirmation,
/// or none waits when another user has the address. The hash waiting,
/// which the confirmation mail carries.
pub async fn request_email_change(
    write: &mut Write<'_>,
    id: u64,
    email: &[u8],
) -> Result<Option<Vec<u8>>, Error> {
    let mut steps = Steps::new(write);
    let key = "_new_email";
    let mut waiting = None;
    if step!(steps, user_id_by_email(php_trim(email))).is_some() {
        let none = &Value::Null;
        let deleted =
            async |w: &mut Write<'_>| delete_metadata(w, Meta::User, id, key, none, false).await;
        steps.run(deleted).await;
    } else {
        let random = steps.keep(generate_password(20, false).map_err(Error::Random));
        let seed = [email, now().to_string().as_bytes(), random.as_bytes()].concat();
        let hash = md5(&seed).into_bytes();
        let change = Value::Array(vec![
            (Key::String(b"hash".to_vec()), Value::String(hash.clone())),
            (
                Key::String(b"newemail".to_vec()),
                Value::String(email.to_vec()),
            ),
        ]);
        waiting = Some(hash);
        let none = &Value::Null;
        let kept =
            async |w: &mut Write<'_>| update_metadata(w, Meta::User, id, key, &change, none).await;
        steps.run(kept).await;
    }
    steps.finish(Ok(waiting))
}

/// `wp_delete_user( $id, $reassign )`: the user and its meta, its posts and
/// links passed to `reassign`, or deleted with it as `request` deletes them
/// (posts and pages to the trash). The files of the attachments deleted, as
/// [`trash::wp_delete_attachment`] gives them, or `None` for no such user.
pub async fn wp_delete_user(
    write: &mut Write<'_>,
    id: u64,
    reassign: Option<u64>,
    request: &Context,
) -> Result<Option<Files>, Error> {
    let mut steps = Steps::new(write);
    let deleted = delete(&mut steps, id, reassign, request).await;
    steps.finish(deleted)
}

async fn delete(
    steps: &mut Steps<'_, '_, Error>,
    id: u64,
    reassign: Option<u64>,
    request: &Context,
) -> Result<Option<Files>, Error> {
    let mut files = Files::new();
    let Some((login, row)) = step!(steps, user(id)) else {
        return Ok(None);
    };
    let args = || {
        vec![
            Value::Int(id.cast_signed()),
            reassign.map_or(Value::Null, |heir| Value::Int(heir.cast_signed())),
            wp_user(id, &login, &row),
        ]
    };
    if fired("delete_user") {
        fire(steps, "delete_user", args()).await;
    }
    if let Some(heir) = reassign {
        step!(steps, reassign_posts(id, heir));
        step!(steps, reassign_links(id, heir));
    } else {
        steps
            .run(async |w| delete_content(w, id, request, &mut files).await)
            .await;
    }
    steps
        .run(async |w| delete_object_meta(w, Meta::User, id).await)
        .await;
    step!(steps, delete_user(id));
    counted(steps, "deleted_user", args).await;
    Ok(Some(files))
}

/// `post_types_to_delete_with_user` runs after `delete_user`, with core's
/// types first and the extension types in registration order.
fn types_to_delete(write: &mut Write<'_>, id: u64, own: &[PostType]) -> Result<Vec<String>, Error> {
    const HOOK: &str = "post_types_to_delete_with_user";
    let selected = own.iter().filter(|kind| kind.delete_with_user);
    let names = DELETED_WITH_USER
        .into_iter()
        .chain(selected.map(PostType::name));
    if !fired(HOOK) {
        return Ok(names.map(str::to_owned).collect());
    }
    let names = names.map(|name| Value::String(name.into()));
    let list = Value::Array((0..).map(Key::Int).zip(names).collect());
    let args = vec![Value::Int(id.cast_signed())];
    let (Value::Array(types), None) = crate::actions::check_filters(write, HOOK, list, args) else {
        return Err(Error::Unported(HOOK));
    };
    Ok(types
        .into_iter()
        .map(|(_, name)| String::from_utf8_lossy(&name.to_php_string()).into_owned())
        .collect())
}

async fn delete_content(
    write: &mut Write<'_>,
    id: u64,
    request: &Context,
    files: &mut Files,
) -> Result<(), Error> {
    let own = hyscribe_model::hooks::post_types().into_iter();
    let own: Vec<_> = own
        .map(|(name, args)| {
            PostType::from_args(&name, &args).with_taxonomies(Registered::linked(&name))
        })
        .collect();
    let names = types_to_delete(write, id, &own)?;
    let names: Vec<_> = names.iter().map(String::as_str).collect();
    if !names.is_empty() {
        for post in write.author_post_ids_of_types(id, &names).await? {
            match trash::wp_delete_attachment(write, request, post, false).await? {
                Some(deleted) => files.extend(deleted.files()),
                None => {
                    trash::delete_from(write, request, (post, false), &own).await?;
                }
            }
        }
    }
    for link in write.owner_link_ids(id).await? {
        let args = || vec![Value::Int(link.cast_signed())];
        crate::actions::do_action(write, "delete_link", args());
        let categories = Registered::core(LINK_CATEGORY);
        trash::delete_relationships(write, link, categories.as_slice()).await?;
        write.delete_link(link).await?;
        crate::actions::do_action(write, "deleted_link", args());
    }
    Ok(())
}

#[cfg(test)]
mod tests;
