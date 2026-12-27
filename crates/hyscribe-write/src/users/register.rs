// SPDX-License-Identifier: AGPL-3.0-or-later

//! `register_new_user()`: the checks of the registration form, the new
//! user, and the reset key their welcome mail carries.

use hyscribe_auth::generate_password;
use hyscribe_db::{Meta, Write};
use hyscribe_kses::esc_attr;
use hyscribe_model::hooks::{apply_filters, checked, do_action};
use hyscribe_phpser::{Value, addslashes, is_empty_string, php_trim};
use hyscribe_render::formatting::{is_email, sanitize_user, sanitize_user_strict};

use super::{NOT_CHECKED, ResetKey, UserData, get_password_reset_key, illegal, wp_insert_user};
use crate::Error;
use crate::options::{add_metadata, get_option, update_metadata};
use crate::steps::{Steps, step};

/// An error of `register_new_user()`'s `WP_Error`: its code and message,
/// as markup.
#[derive(Debug, PartialEq, Eq)]
pub struct Rejected {
    /// The error code.
    pub code: &'static str,
    /// The message.
    pub message: String,
}

fn rejected(code: &'static str, message: &str) -> Rejected {
    Rejected {
        code,
        message: message.into(),
    }
}

/// The `registerfail` error: the account could not be made, whom to write
/// to being the site's `admin_email`.
pub fn registration_failed(admin_email: &[u8]) -> Rejected {
    let admin = esc_attr(admin_email);
    Rejected {
        code: "registerfail",
        message: format!(
            "<strong>Error:</strong> Could not register you&hellip; please contact the <a href=\"mailto:{admin}\">site admin</a>!"
        ),
    }
}

/// `validate_username()` of a login as given: it keeps every character
/// `sanitize_user( $login, true )` keeps, and is not `empty()`.
pub(super) fn validate_username(login: &[u8]) -> bool {
    let strict = sanitize_user_strict(login);
    strict == login && !is_empty_string(&strict)
}

/// The checks of `register_new_user( $user_login, $user_email )` on the
/// login and address as given, unslashed; `login_url` is `wp_login_url()`.
/// The errors in the order they are added, none when the registration may
/// go on, with the login as sanitized and the address. A check of an
/// extension that did not run to its end is an error after the others.
async fn check(
    steps: &mut Steps<'_, '_, Error>,
    (login, email): (&[u8], &[u8]),
    login_url: &str,
) -> (Vec<Rejected>, Vec<u8>, Vec<u8>) {
    let mut errors = Vec::new();
    let mut sanitized = sanitize_user(login);
    let hook = "user_registration_email";
    let (email, filtered) = checked(hook, || apply_filters(hook, email.to_vec(), &[]));
    if sanitized.is_empty() {
        errors.push(rejected(
            "empty_username",
            "<strong>Error:</strong> Please enter a username.",
        ));
    } else if !validate_username(login) {
        errors.push(rejected(
            "invalid_username",
            "<strong>Error:</strong> This username is invalid because it uses illegal characters. Please enter a valid username.",
        ));
        sanitized.clear();
    } else if step!(steps, user_id_by_login(&sanitized)).is_some() {
        errors.push(rejected(
            "username_exists",
            "<strong>Error:</strong> This username is already registered. Please choose another one.",
        ));
    } else if illegal(steps, &sanitized).await {
        errors.push(rejected(
            "invalid_username",
            "<strong>Error:</strong> Sorry, that username is not allowed.",
        ));
    }
    let mut email = email;
    if email.is_empty() {
        errors.push(rejected(
            "empty_email",
            "<strong>Error:</strong> Please type your email address.",
        ));
    } else if !is_email(&email) {
        errors.push(rejected(
            "invalid_email",
            "<strong>Error:</strong> The email address is not correct.",
        ));
        email.clear();
    } else if step!(steps, user_id_by_email(php_trim(&email))).is_some() {
        let url = hyscribe_kses::esc_url(login_url.as_bytes());
        errors.push(Rejected {
            code: "email_exists",
            message: format!(
                "<strong>Error:</strong> This email address is already registered. <a href=\"{}\">Log in</a> with this address or choose another one.",
                String::from_utf8_lossy(&url)
            ),
        });
    }
    let hook = "register_post";
    let (login, count) = (&sanitized, errors.len());
    let ((), posted) = checked(hook, || do_action(hook, &[login, &email, &count]));
    let hook = "registration_errors";
    let (mut errors, ran) = checked(hook, || apply_filters(hook, errors, &[login, &email]));
    if filtered.and(posted).and(ran).is_err() {
        errors.push(rejected("extension_check", NOT_CHECKED));
    }
    (errors, sanitized, email)
}

/// `update_user_option( $id, 'default_password_nag', true, true )`: the
/// admin asks the user to change a password drawn for them.
async fn ask_new_password(steps: &mut Steps<'_, '_, Error>, id: u64) {
    let (nag, none) = (Value::Bool(true), Value::Null);
    let meta = async |w: &mut Write<'_>| {
        update_metadata(w, Meta::User, id, "default_password_nag", &nag, &none).await
    };
    steps.run(meta).await;
}

/// `wp_insert_user( $userdata )` of a new account as a shop's checkout makes
/// it: without a password one is drawn as `wp_generate_password()` draws it,
/// and `default_password_nag` set after. In an `admin` request, an Ajax one
/// among them, the new user has no pointer to dismiss
/// (`dismiss_pointers_for_new_users()`). The new user's ID.
pub async fn create_account(
    write: &mut Write<'_>,
    mut data: UserData,
    admin: bool,
) -> Result<u64, Error> {
    let mut steps = Steps::new(write);
    let drawn = data.user_pass.as_deref().is_none_or(is_empty_string);
    if drawn {
        let pass = steps.keep(generate_password(12, true).map_err(Error::Random));
        data.user_pass = Some(pass.into_bytes());
    }
    let id = steps.run(async |w| wp_insert_user(w, &data).await).await;
    if admin {
        let none = Value::String(Vec::new());
        let key = "dismissed_wp_pointers";
        let meta =
            async |w: &mut Write<'_>| add_metadata(w, Meta::User, id, key, &none, false).await;
        steps.run(meta).await;
    }
    if drawn {
        ask_new_password(&mut steps, id).await;
    }
    steps.finish(Ok(id))
}

/// `register_new_user( $user_login, $user_email )` on the login and
/// address as given, unslashed: the new user with a reset key for their
/// mail, or the errors; `login_url` is `wp_login_url()`.
pub async fn register_new_user(
    write: &mut Write<'_>,
    (login, email): (&[u8], &[u8]),
    login_url: &str,
) -> Result<Result<ResetKey, Vec<Rejected>>, Error> {
    let mut steps = Steps::new(write);
    let (errors, login, email) = check(&mut steps, (login, email), login_url).await;
    if !errors.is_empty() {
        return steps.finish(Ok(Err(errors)));
    }
    let pass = steps.keep(generate_password(12, false).map_err(Error::Random));
    let data = UserData {
        user_login: Some(addslashes(&login)),
        user_email: Some(addslashes(&email)),
        user_pass: Some(pass.into_bytes()),
        ..UserData::default()
    };
    // A refusal of `wp_insert_user()` comes before it writes anything.
    let created = steps
        .run(async |w| match wp_insert_user(w, &data).await {
            Err(Error::Refused(_)) => Ok(0),
            other => other,
        })
        .await;
    if created == 0 {
        let admin = steps.run(async |w| get_option(w, "admin_email").await);
        let admin = admin.await.to_php_string();
        return steps.finish(Ok(Err(vec![registration_failed(&admin)])));
    }
    ask_new_password(&mut steps, created).await;
    do_action("register_new_user", &[&created]);
    steps.finish(Ok(()))?;
    let key = get_password_reset_key(write, created).await?;
    Ok(key.map_err(|refusal| vec![rejected(refusal.code, &refusal.message)]))
}
