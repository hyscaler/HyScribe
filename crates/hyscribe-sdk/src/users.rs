// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The current user, users by ID and user meta (SDK 0.8). A user's profile
//! is personal data, behind `[users] profiles`; their meta is written only
//! under the manifest's `[meta] keys`, never WordPress's own.

use crate::{ObjectKind, SdkError, Value, auth, context, meta};

/// `wp_get_current_user()`: its `ID` and `roles`, with `[users] profiles`
/// its `display_name`, `user_nicename` and `user_url`, and with `[users]
/// logins` its `user_login`, as JSON; `ID` 0 for a visitor.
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
