// SPDX-License-Identifier: AGPL-3.0-or-later

//! The saves of Add User, Edit User and the profile (`user-new.php`,
//! `user-edit.php` and `profile.php`, through `edit_user()`), and the
//! user's Ajax writes, with the mails PHP sends of them (ADR 0016).

use hyscribe_admin::actions::Asked;
use hyscribe_admin::posts::Answer;
use hyscribe_auth::sessions::Sessions;
use hyscribe_db::{Meta, Write};
use hyscribe_kses::{ALLOWED_PROTOCOLS, esc_html, esc_url_raw, sanitize_key};
use hyscribe_model::hooks::{do_action, editable_role};
use hyscribe_phpser::{
    Key, Value, absint, add_query_arg, addslashes, hash_equals, is_empty_string, json_encode,
    lookup, php_trim, remove_query_arg, stripslashes, urlencode,
};
use hyscribe_render::formatting::{
    illegal_user_login, insert_error_message, is_email, sanitize_text_field, sanitize_user,
    sanitize_user_strict,
};
use hyscribe_write::Error;
use hyscribe_write::caps::Caps;
use hyscribe_write::options::{add_metadata, delete_metadata, get_metadata, get_option};
use hyscribe_write::users::{
    UserData, get_password_reset_key, request_email_change, wp_insert_user, wp_update_user,
};

use super::screen::update_user_meta;
use super::users::{can_promote, retrieve_password_mail};
use super::{Acting, Ajax, Mailed, Saving, Stop, id_of, text};
use crate::mail::{EMAIL_FAILURE, MailSite, Queued, queue_changes};
use hyscribe_mail::email_change_request;

/// What PHP cannot go on with: not ported.
fn unported(what: &'static str) -> Stop {
    Stop::Failed(Error::Unported(what))
}

/// What `edit_user()` returns: the user's ID, or the messages of the
/// `WP_Error` its form shows again.
enum Edited {
    Saved(u64),
    Refused(Vec<String>),
}

/// A `WP_Error`'s messages grouped by code, the codes in the order each was
/// first added, as `get_error_messages()` lists them.
#[derive(Default)]
struct Errors(Vec<(&'static str, Vec<&'static str>)>);

impl Errors {
    fn add(&mut self, code: &'static str, message: &'static str) {
        match self.0.iter_mut().find(|(known, _)| *known == code) {
            Some((_, messages)) => messages.push(message),
            None => self.0.push((code, vec![message])),
        }
    }

    fn messages(self) -> Vec<String> {
        let all = self.0.into_iter().flat_map(|(_, messages)| messages);
        all.map(str::to_string).collect()
    }
}

const INVALID_EMAIL: &str = "<strong>Error:</strong> The email address is not correct.";
const EMPTY_LOGIN: &str = "<strong>Error:</strong> Please enter a username.";
const EMPTY_NICKNAME: &str = "<strong>Error:</strong> Please enter a nickname.";
const EMPTY_PASSWORD: &str = "<strong>Error:</strong> Please enter a password.";
const BACKSLASH: &str = "<strong>Error:</strong> Passwords may not contain the character \"\\\".";
const MISMATCH: &str = "<strong>Error:</strong> Passwords do not match. Please enter the same password in both password fields.";
const INVALID_LOGIN: &str = "<strong>Error:</strong> This username is invalid because it uses illegal characters. Please enter a valid username.";
const TAKEN_LOGIN: &str =
    "<strong>Error:</strong> This username is already registered. Please choose another one.";
const BANNED_LOGIN: &str = "<strong>Error:</strong> Sorry, that username is not allowed.";
const EMPTY_EMAIL: &str = "<strong>Error:</strong> Please enter an email address.";
const TAKEN_EMAIL: &str =
    "<strong>Error:</strong> This email is already registered. Please choose another one.";

/// A write function's refusal, which `edit_user()` returns for its form
/// to show again.
fn refused(err: Error) -> Result<Edited, Stop> {
    match err {
        Error::Refused(code) => {
            let message = insert_error_message(code).unwrap_or(code);
            Ok(Edited::Refused(vec![message.to_string()]))
        }
        err => Err(Stop::Failed(err)),
    }
}

/// The fields of the user forms that PHP's string functions read.
const FIELDS: [&str; 13] = [
    "user_login",
    "pass1",
    "pass2",
    "role",
    "email",
    "url",
    "first_name",
    "last_name",
    "nickname",
    "display_name",
    "description",
    "locale",
    "admin_color",
];

/// An array as a field, which PHP's string functions cannot take: not ported.
fn arrays_refused(asked: &Asked) -> Result<(), Stop> {
    let array = |name| matches!(lookup(asked.post, name), Some(Value::Array(_)));
    match FIELDS.into_iter().any(array) {
        true => Err(unported("an array as a field of the user form")),
        false => Ok(()),
    }
}

/// `$_POST[ $name ]`, slashed as PHP holds it.
fn posted(asked: &Asked, name: &str) -> Option<Vec<u8>> {
    lookup(asked.post, name).map(|value| addslashes(&value.to_php_string()))
}

/// `isset( $_POST[ $name ] ) && $text === $_POST[ $name ]`.
fn posted_is(asked: &Asked, name: &str, text: &str) -> bool {
    lookup(asked.post, name).and_then(Value::as_bytes) == Some(text.as_bytes())
}

/// `edit_user()`'s URL: one with a protocol WordPress allows, else `http://`.
fn user_url(url: &[u8]) -> Vec<u8> {
    if is_empty_string(url) || url == b"http://" {
        return Vec::new();
    }
    let url = esc_url_raw(url);
    let lower = url.to_ascii_lowercase();
    let allowed = ALLOWED_PROTOCOLS
        .iter()
        .any(|protocol| lower.starts_with(format!("{protocol}:").as_bytes()));
    if allowed {
        url
    } else {
        [&b"http://"[..], &url].concat()
    }
}

/// `edit_user( $user_id )` by `current`: the user `id`, 0 for a new one,
/// from `$_POST`, its email the one `email` (unslashed) leaves, and an
/// update's notices to the user queued. The user's ID, or the errors of the
/// form PHP shows again, with nothing written.
async fn edit_user(
    write: &mut Write<'_>,
    (asked, site): (&Asked<'_>, &dyn Acting),
    (id, current): (u64, &Caps),
    email: Option<Vec<u8>>,
) -> Result<Edited, Stop> {
    let update = id != 0;
    let mut user = UserData {
        id,
        ..UserData::default()
    };
    let mut errors = Errors::default();
    // A login not posted is refused by `wp_insert_user()`.
    if !update {
        let login = lookup(asked.post, "user_login");
        user.user_login = login.map(|login| sanitize_user_strict(&login.to_php_string()));
    }
    let pass = |name| php_trim(&posted(asked, name).unwrap_or_default()).to_vec();
    let (pass1, pass2) = (pass("pass1"), pass("pass2"));
    if let Some(role) = posted(asked, "role").filter(|_| current.can("promote_users", &[])) {
        let role = sanitize_text_field(&role);
        let name = format!("{}user_roles", write.prefix());
        let roles = get_option(write, &name).await?;
        let editable = editable_role(roles.as_array().unwrap_or_default(), &role) == Ok(true);
        if !is_empty_string(&role) && !editable {
            let message = "Sorry, you are not allowed to give users that role.";
            return Err(Stop::Died(Answer::Denied(message)));
        }
        if asked.user != id || can_promote(write, &role).await? {
            user.role = Some(role);
        }
    }
    if let Some(email) = email {
        if is_email(&email) {
            user.user_email = Some(email);
        } else {
            errors.add("invalid_email", INVALID_EMAIL);
        }
    }
    user.user_url = posted(asked, "url").map(|url| user_url(&url));
    let field = |name| posted(asked, name).map(|text| sanitize_text_field(&text));
    user.first_name = field("first_name");
    user.last_name = field("last_name");
    user.nickname = field("nickname");
    user.display_name = field("display_name");
    user.description = posted(asked, "description").map(|text| php_trim(&text).to_vec());
    // No language is installed, and none is downloaded.
    user.locale = field("locale").map(|locale| match &locale[..] {
        b"" => b"en_US".to_vec(),
        _ => Vec::new(),
    });
    if update {
        let flag = |name| {
            if posted_is(asked, name, "false") {
                "false"
            } else {
                "true"
            }
        };
        user.rich_editing = Some(flag("rich_editing").into());
        user.syntax_highlighting = Some(flag("syntax_highlighting").into());
        user.infinite_scrolling = Some(flag("infinite_scrolling").into());
        let color = field("admin_color");
        user.admin_color = Some(color.unwrap_or_else(|| b"modern".to_vec()));
        let bar = lookup(asked.post, "admin_bar_front").is_some();
        user.show_admin_bar_front = Some(if bar { "true" } else { "false" }.into());
    }
    let shortcuts = posted_is(asked, "comment_shortcuts", "true");
    user.comment_shortcuts = Some(if shortcuts { "true" } else { "" }.into());
    let ssl = lookup(asked.post, "use_ssl").is_some_and(|ssl| !ssl.is_empty());
    user.use_ssl = Some(if ssl { "1" } else { "0" }.into());
    // The login the checks read: an update's is the stored one.
    let stored = match update {
        true => write.user(id).await?.map(|(login, _)| login),
        false => user.user_login.clone(),
    };
    let login = stored.unwrap_or_default();
    if !update && user.user_login.as_deref().is_some_and(<[u8]>::is_empty) {
        errors.add("user_login", EMPTY_LOGIN);
    }
    if update && user.nickname.as_deref().is_none_or(is_empty_string) {
        errors.add("nickname", EMPTY_NICKNAME);
    }
    if !update && is_empty_string(&pass1) {
        errors.add("pass", EMPTY_PASSWORD);
    }
    if stripslashes(&pass1).contains(&b'\\') {
        errors.add("pass", BACKSLASH);
    }
    if (update || !is_empty_string(&pass1)) && pass1 != pass2 {
        errors.add("pass", MISMATCH);
    }
    if !is_empty_string(&pass1) {
        user.user_pass = Some(pass1);
    }
    if let (false, Some(posted)) = (update, posted(asked, "user_login")) {
        // `validate_username()` of the login as posted.
        let valid = sanitize_user_strict(&posted);
        if valid != posted || is_empty_string(&valid) {
            errors.add("user_login", INVALID_LOGIN);
        }
        // `username_exists()`.
        let taken = write
            .user_id_by_login(&sanitize_user(php_trim(&login)))
            .await?;
        if taken.is_some() {
            errors.add("user_login", TAKEN_LOGIN);
        }
    }
    // The login `illegal_user_logins` lists.
    if illegal_user_login(&login) {
        errors.add("invalid_username", BANNED_LOGIN);
    }
    match user.user_email.as_deref() {
        None => errors.add("empty_email", EMPTY_EMAIL),
        Some(email) => {
            let owner = write.user_id_by_email(php_trim(email)).await?;
            // A new user's ID is 0, which no owner has.
            if owner.is_some_and(|owner| owner != id) {
                errors.add("email_exists", TAKEN_EMAIL);
            }
        }
    }
    if !errors.0.is_empty() {
        return Ok(Edited::Refused(errors.messages()));
    }
    if !update {
        let made = wp_insert_user(write, &user).await;
        return made.map(Edited::Saved).or_else(refused);
    }
    let updated = match wp_update_user(write, &user).await {
        Ok(updated) => updated,
        Err(err) => return refused(err),
    };
    queue_changes(write, asked.home, &updated, site.outbox()).await?;
    Ok(Edited::Saved(updated.id))
}

/// `user-new.php`'s `createuser`: the new user, past `user_register`'s
/// admin hook, and `wp_new_user_notification()`'s mails: the admin's, and
/// the user's with a password reset key when they are to be told of the
/// account; then the users list, or the form for one who may not list
/// users. A form with errors is shown again.
pub(super) fn create<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a> {
    Box::pin(async move {
        let current = Caps::load(write, asked.user, None, site.constants()).await?;
        arrays_refused(asked)?;
        let email = posted(asked, "email").map(|email| stripslashes(&email));
        let id = match edit_user(write, (asked, site), (0, &current), email).await? {
            Edited::Saved(id) => id,
            Edited::Refused(messages) => return Ok(Answer::Again(messages)),
        };
        let none = Value::String(Vec::new());
        add_metadata(write, Meta::User, id, "dismissed_wp_pointers", &none, false).await?;
        let mail_site = MailSite::read(write, asked.home).await?;
        let user = write.user(id).await?;
        let (login, email) = user
            .map(|(login, user)| (login, user.email))
            .unwrap_or_default();
        let user = hyscribe_mail::User {
            login: &login,
            email: &email,
        };
        let mail = hyscribe_mail::new_user_to_admin(&mail_site.site(), &user);
        site.outbox()
            .queue(Queued::Background("wp_new_user_notification", mail));
        if lookup(asked.post, "send_user_notification").is_some() {
            // A key refused leaves the user without their mail, as PHP does.
            let reset = get_password_reset_key(write, id).await?.ok();
            let key = reset.as_ref().map(|reset| reset.key.as_bytes());
            let mail =
                key.map(|key| hyscribe_mail::new_user_to_user(&mail_site.site(), &user, key));
            let queued = mail.map(|mail| Queued::Background("wp_new_user_notification", mail));
            queued
                .into_iter()
                .for_each(|queued| site.outbox().queue(queued));
        }
        Ok(Answer::Redirect(if current.can("list_users", &[]) {
            format!("users?update=add&id={id}")
        } else {
            "user-new?update=add".into()
        }))
    })
}

/// A confirmation link or a nonce-checked dismissal on the profile.
pub(super) fn email_link<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a> {
    Box::pin(async move {
        let id = asked.user;
        let profile = format!("{}/hs-admin/profile", asked.home);
        if let Some(given) = asked.get("newuseremail") {
            let pending = get_metadata(write, Meta::User, id, "_new_email").await?;
            let field = |name| pending.first()?.get_str(name)?.as_bytes();
            let email = field("hash")
                .zip(given.as_bytes())
                .filter(|(known, sent)| !known.is_empty() && hash_equals(known, sent))
                .and_then(|_| field("newemail"));
            let Some(email) = email else {
                return Ok(Answer::Redirect(format!("{profile}?error=new-email")));
            };
            let user = UserData {
                id,
                user_email: Some(esc_html(php_trim(email)).into_bytes()),
                ..UserData::default()
            };
            match wp_update_user(write, &user).await {
                Ok(saved) => queue_changes(write, asked.home, &saved, site.outbox()).await?,
                // PHP deletes the request even if the address is now taken.
                Err(Error::Refused(_)) => {}
                Err(err) => return Err(err.into()),
            }
        }
        delete_metadata(write, Meta::User, id, "_new_email", &Value::Null, false).await?;
        Ok(Answer::Redirect(format!("{profile}?updated=true")))
    })
}

pub(super) fn profile<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a> {
    Box::pin(updated(write, asked, site, true))
}

/// `update` of `profile.php` and `user-edit.php`: the user saved by
/// `edit_user()`, after an email change of one's own waits for its
/// confirmation; then their edit screen with `updated`.
pub(super) fn update<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a> {
    Box::pin(updated(write, asked, site, false))
}

async fn updated(
    write: &mut Write<'_>,
    asked: &Asked<'_>,
    site: &dyn Acting,
    profile: bool,
) -> Result<Answer, Stop> {
    let given = asked
        .request("user_id")
        .filter(|id| !id.is_empty())
        .map_or(0, absint);
    let id = if given == 0 { asked.user } else { given };
    // `profile.php` defines `IS_PROFILE_PAGE` before loading `user-edit.php`.
    do_action(
        if profile || id == asked.user {
            "personal_options_update"
        } else {
            "edit_user_profile_update"
        },
        &[&id],
    );
    let referer = match asked.request("wp_http_referer").filter(|r| !r.is_empty()) {
        Some(Value::Array(_)) => return Err(unported("an array as wp_http_referer")),
        referer => referer.map(|r| esc_url_raw(&addslashes(&r.to_php_string()))),
    };
    let referer = referer.map(|r| remove_query_arg(&[b"update", b"delete_count", b"user_id"], &r));
    arrays_refused(asked)?;
    let mut email = posted(asked, "email");
    // `send_confirmation_on_profile_email()` of one's own save, the only
    // one it acts on (and always on the profile page).
    if id == asked.user {
        let user = write.user(id).await?;
        let (login, own) = user
            .map(|(login, user)| (login, user.email))
            .unwrap_or_default();
        if email.as_deref() != Some(&own[..]) {
            if let Some(new) = email.as_deref().filter(|email| is_email(email))
                && let Some(hash) = request_email_change(write, id, new).await?
            {
                let mail_site = MailSite::read(write, asked.home).await?;
                let mail = email_change_request(&mail_site.site(), &login, new, &hash);
                let kind = "send_confirmation_on_profile_email";
                site.outbox().queue(Queued::Background(kind, mail));
            }
            email = Some(own);
        }
    }
    let current = Caps::load(write, asked.user, None, site.constants()).await?;
    let email = email.map(|email| stripslashes(&email));
    if let Edited::Refused(messages) =
        edit_user(write, (asked, site), (id, &current), email).await?
    {
        // A form that cannot be shown leaves nothing written or mailed.
        if !site.form_renders() {
            return Err(unported(
                "a form with application passwords PHP would repair",
            ));
        }
        return Ok(Answer::Again(messages));
    }
    let link = if id == asked.user {
        format!("{}/hs-admin/profile", asked.home)
    } else {
        format!("{}/hs-admin/user-edit?user_id={id}", asked.home)
    };
    let mut redirect = add_query_arg(&[(b"updated", Some(b"1"))], link.as_bytes());
    if let Some(referer) = referer.filter(|referer| !is_empty_string(referer)) {
        let referer = urlencode(&referer);
        redirect = add_query_arg(&[(b"wp_http_referer", Some(&referer))], &redirect);
    }
    Ok(Answer::Redirect(text(&redirect)))
}

/// `wp_send_json_success( $data )` or `wp_send_json_error( $data )`, an
/// Ajax action's answer.
fn json(success: bool, data: Value) -> Ajax {
    Ajax::Json(text(&json_body(success, data)))
}

/// The `{"success", "data"}` body of `wp_send_json_success()` and `wp_send_json_error()`.
fn json_body(success: bool, data: Value) -> Vec<u8> {
    let response = Value::Array(vec![
        (Key::String(b"success".to_vec()), Value::Bool(success)),
        (Key::String(b"data".to_vec()), data),
    ]);
    json_encode(&response).unwrap_or_default()
}

/// `admin-ajax.php`'s `save-user-color-scheme`: the current user's scheme,
/// registered as the checks found.
pub(super) fn color_scheme<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    _: &'a dyn Acting,
) -> Saving<'a, Ajax> {
    Box::pin(async move {
        let scheme = lookup(asked.post, "color_scheme").map(Value::to_php_string);
        let scheme = sanitize_key(&scheme.unwrap_or_default());
        let previous = get_metadata(write, Meta::User, asked.user, "admin_color").await?;
        let previous = previous.first().map(Value::to_php_string);
        let previous = previous.unwrap_or_default();
        let value = Value::String(scheme.clone().into_bytes());
        update_user_meta(write, asked.user, "admin_color", &value).await?;
        let class = |scheme: &[u8]| Value::String([&b"admin-color-"[..], scheme].concat());
        Ok(json(
            true,
            Value::Array(vec![
                (Key::String(b"previousScheme".to_vec()), class(&previous)),
                (
                    Key::String(b"currentScheme".to_vec()),
                    class(scheme.as_bytes()),
                ),
            ]),
        ))
    })
}

/// `admin-ajax.php`'s `destroy-sessions` past its checks, which write no
/// row: HyScribe's own sessions of the user (ADR 0011) end, all but
/// the one of `token` for the current user. `name` gives a display name.
pub(in crate::admin) fn destroy_sessions(
    sessions: Option<&Sessions>,
    asked: &Asked,
    token: &[u8],
    name: impl FnOnce(u64) -> Vec<u8>,
) -> Vec<u8> {
    let id = lookup(asked.post, "user_id").map_or(0, absint);
    let own = id == asked.user;
    // A session that cannot be removed expires all the same.
    let _ = sessions.map(|sessions| match own {
        true => sessions.destroy_others(id, token, crate::now()),
        false => sessions.destroy_all(id),
    });
    let message = match own {
        true => b"You are now logged out everywhere else.".to_vec(),
        false => [&name(id)[..], b" has been logged out."].concat(),
    };
    let message = vec![(Key::String(b"message".to_vec()), Value::String(message))];
    json_body(true, Value::Array(message))
}

/// `admin-ajax.php`'s `send-password-reset` for a user the current one may
/// edit, as the checks found: `retrieve_password()`'s key kept and its
/// mail sent.
pub(super) fn password_reset<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a, Ajax> {
    Box::pin(async move {
        let user = write.user(id_of(lookup(asked.post, "user_id"))).await?;
        let (login, name) =
            user.map_or_else(Default::default, |(login, user)| (login, user.display_name));
        Ok(
            match retrieve_password_mail(write, &login, (asked, site)).await? {
                Ok(_) => {
                    let message = [&b"A password reset link was emailed to "[..], &name, b"."];
                    json(true, Value::String(message.concat()))
                }
                Err(refusal) => json(false, Value::String(refusal.message.into())),
            },
        )
    })
}

/// `send-password-reset` is the only Ajax action that waits for its mail:
/// the error PHP sends when it was not sent.
impl Mailed for Ajax {
    fn mailed(self, waited: usize, sent: usize) -> Ajax {
        if sent < waited {
            json(false, Value::String(EMAIL_FAILURE.into()))
        } else {
            self
        }
    }
}

#[cfg(test)]
mod tests;
