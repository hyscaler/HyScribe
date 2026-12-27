// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The current user, users by ID and user meta (SDK 0.8). A user's profile
//! is personal data, behind `[users] profiles`; their meta is written only
//! under the manifest's `[users] meta`, never WordPress's own. Profile fields
//! are written under `[users] write` and sign in names changed under
//! `[users] login_write`, accounts created under `[users] create`, the
//! current user's own changed under `[users] own`, and the visitor signed in
//! and out under `[users] sign_in`, `sessions` and `log_out` (SDK 0.9).

use alloc::string::String;
use alloc::vec::Vec;

use crate::{ObjectKind, SdkError, Value, auth, context, meta};

/// `wp_get_current_user()`: its `ID` and `roles`, with `[users] profiles`
/// its `display_name`, `user_nicename` and `user_url`, and with `[users]
/// logins` its `user_login`, with `own_email` its `user_email` (SDK 0.10),
/// as JSON; `ID` 0 for a visitor.
pub fn wp_get_current_user() -> Result<Value, SdkError> {
    context::get("wp_get_current_user", &[])
}

/// `get_current_user_id()`.
pub fn get_current_user_id() -> u64 {
    auth::current_user()
}

/// `get_user_by( 'id', $id )`'s public profile, as `reads::get_users`
/// lists users; `Value::Bool(false)` for a user the site does not show.
pub fn get_user_by_id(id: u64) -> Result<Value, SdkError> {
    let id = i64::try_from(id).unwrap_or(i64::MAX);
    context::get("get_user_by", &[Value::from("id"), Value::Int(id)])
}

/// `get_user_by( 'slug', $nicename )`, as [`get_user_by_id`] answers.
pub fn get_user_by_slug(nicename: &str) -> Result<Value, SdkError> {
    context::get("get_user_by", &[Value::from("slug"), Value::from(nicename)])
}

/// `get_user_by( 'login', $login )`, as [`get_user_by_id`] answers; with
/// `[users] logins`.
pub fn get_user_by_login(login: &str) -> Result<Value, SdkError> {
    context::get("get_user_by", &[Value::from("login"), Value::from(login)])
}

/// `get_user_by( 'email', $email )`, as [`get_user_by_id`] answers; with
/// `[database] personal`.
pub fn get_user_by_email(email: &str) -> Result<Value, SdkError> {
    context::get("get_user_by", &[Value::from("email"), Value::from(email)])
}

/// `wp_update_user( $userdata )` of the user `id` with `fields`, each a
/// profile field `[users] write` names and its value slashed, as PHP takes
/// it: the user's ID, or the code of PHP's `WP_Error`, as
/// `invalid_user_id`. `denied` for a person who may not edit the user, as
/// `current_user_can( 'edit_user', $id )` says, and for a visitor.
pub fn wp_update_user(id: u64, fields: &[(&str, &str)]) -> Result<Result<u64, String>, SdkError> {
    crate::sys::users::update_user(id, &owned(fields))
}

/// The user `id`'s sign in name changed to `login` under `[users]
/// login_write`, as the Change Username plugin does it; their sessions
/// end. The user's ID, or the code of the check it failed:
/// `user_login_too_short`, `user_login_too_long`, `invalid_username` or
/// `existing_user_login`, `empty_user_nicename` where nothing of it is left
/// for a nicename that follows, or `invalid_user_id`. `denied` as
/// [`wp_update_user`] is, and in the cron, `upgrade` and `uninstall`.
pub fn update_login(id: u64, login: &str) -> Result<Result<u64, String>, SdkError> {
    crate::sys::users::update_login(id, login)
}

/// `user_can( $user_id, $capability, ...$args )` for any user, under
/// `[users] capabilities`: false for no such user. `args` is empty, or a
/// post's ID for `edit_post`, `delete_post`, `read_post`, `publish_post`
/// and the same of pages, of a post type the extension may read.
pub fn user_can(user: u64, capability: &str, args: &[Value]) -> Result<bool, SdkError> {
    let id = i64::try_from(user).unwrap_or(i64::MAX);
    let mut asked = alloc::vec![Value::Int(id), Value::from(capability)];
    asked.extend_from_slice(args);
    match context::get("user_can", &asked)? {
        Value::Bool(can) => Ok(can),
        other => Err(SdkError::Failed(alloc::format!("{other:?} is no bool"))),
    }
}

fn owned(fields: &[(&str, &str)]) -> Vec<(String, String)> {
    let fields = fields.iter();
    fields
        .map(|(field, value)| ((*field).into(), (*value).into()))
        .collect()
}

/// `wp_insert_user( $userdata )` of a new account with `role`, one `[users]
/// create` names, from `user_login`, `user_pass`, `user_email`,
/// `first_name`, `last_name` and `display_name`, each as typed: the host
/// slashes it, as WordPress's forms do. Without a
/// `user_pass` the host draws one and sets `default_password_nag`. Check the
/// form's nonce first. The user's ID, or the code of PHP's `WP_Error`, as
/// `existing_user_email`, or `registerfail` past the site's registration
/// limits.
pub fn wp_insert_user(
    role: &str,
    fields: &[(&str, &str)],
) -> Result<Result<u64, String>, SdkError> {
    crate::sys::users::insert_user(role, &owned(fields))
}

/// `wp_update_user( $userdata )` of the current user's own account, each
/// field one `[users] own` names, as typed. `password` is their current one, which a
/// new `user_pass` needs, and a new `user_email` where the account may do
/// more than a customer's: `empty_password` without it, `incorrect_password`
/// when it is wrong. Check the form's nonce first.
pub fn update_own_account(
    fields: &[(&str, &str)],
    password: Option<&str>,
) -> Result<Result<u64, String>, SdkError> {
    crate::sys::users::update_own(&owned(fields), password)
}

/// `wp_update_user( $userdata )` of the user `id`, a customer, for a shop's
/// staff (SDK 0.10): `fields` are `user_email` and `user_pass`, as typed.
/// Denied unless the person acting is signed in with `edit_users` and their
/// nonce passed in this request (`auth::verify_nonce`, or a REST route), and
/// `id` is someone else whose one role is one `[users] customers` names. The
/// customer is told of the change by email. `invalid_user_id` for no such
/// user, `existing_user_email` for an address someone has.
pub fn update_customer(id: u64, fields: &[(&str, &str)]) -> Result<Result<u64, String>, SdkError> {
    crate::sys::users::update_customer(id, &owned(fields))
}

/// `wp_delete_user( $id, $reassign )` of a customer (SDK 0.10), denied as
/// [`update_customer`] is, for a person with `delete_users` and the roles of
/// `[users] delete_customers`. What the customer wrote goes to the user
/// `reassign`, or to the trash with the account. False for no such user.
pub fn delete_customer(id: u64, reassign: Option<u64>) -> Result<bool, SdkError> {
    crate::sys::users::delete_customer(id, reassign)
}

/// `wp_signon( $credentials )` as typed, under `[users] sign_in`: the cookies go with
/// the answer, and the current user stays who they were until the next
/// request. Check the form's nonce first. The user's ID, or each error's
/// code and message, as markup.
pub fn wp_signon(
    login: &str,
    password: &str,
    remember: bool,
) -> Result<Result<u64, Vec<(String, String)>>, SdkError> {
    crate::sys::users::sign_on(login, password, remember)
}

/// `wp_set_current_user( $id )` and `wp_set_auth_cookie( $id, $remember )`
/// under `[users] sessions`: for the account [`wp_insert_user`] created in
/// this request, or the current user.
pub fn start_session(id: u64, remember: bool) -> Result<(), SdkError> {
    crate::sys::users::start_session(id, remember)
}

/// `wp_logout()` under `[users] log_out`: false where no one is logged in.
/// Check the link's nonce first.
pub fn wp_logout() -> Result<bool, SdkError> {
    crate::sys::users::log_out()
}

/// `wp_rand( $min, $max )`, each bound at most 4294967295 from 0.
pub fn wp_rand(min: i64, max: i64) -> Result<i64, SdkError> {
    match context::get("wp_rand", &[Value::Int(min), Value::Int(max)])? {
        Value::Int(drawn) => Ok(drawn),
        other => Err(SdkError::Failed(alloc::format!("{other:?} is no number"))),
    }
}

/// `update_user_meta( $user_id, $key, $value )`.
pub fn update_user_meta(user: u64, key: &str, value: &Value) -> Result<bool, SdkError> {
    meta::update(ObjectKind::User, user, key, value, None)
}

/// `add_user_meta( $user_id, $key, $value, $unique )`: the row's ID, none
/// when `unique` found one.
pub fn add_user_meta(
    user: u64,
    key: &str,
    value: &Value,
    unique: bool,
) -> Result<Option<u64>, SdkError> {
    meta::add(ObjectKind::User, user, key, value, unique)
}

/// `delete_user_meta( $user_id, $key, $value )`, every value without one.
pub fn delete_user_meta(user: u64, key: &str, value: Option<&Value>) -> Result<bool, SdkError> {
    meta::delete(ObjectKind::User, user, key, value)
}
