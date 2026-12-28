// SPDX-License-Identifier: Apache-2.0 OR MIT

//! What a plugin reads of the site anywhere in a request (SDK 0.8):
//! `get_bloginfo()`, the active plugins and the active theme. The options
//! these read need no grant, as `options::get` of them needs none.

use alloc::string::String;

use crate::{SdkError, Value, context};

/// `get_bloginfo( $show )`; `admin_email` needs the option in the
/// manifest's grant.
pub fn get_bloginfo(show: &str) -> Result<String, SdkError> {
    crate::format::text(context::get("get_bloginfo", &[Value::from(show)]))
}

/// `get_bloginfo( $show, 'display' )`, its filters fired.
pub fn get_bloginfo_display(show: &str) -> Result<String, SdkError> {
    let args = [Value::from(show), Value::from("display")];
    crate::format::text(context::get("get_bloginfo", &args))
}

/// `is_plugin_active( $plugin )` of a plugin file, `akismet/akismet.php`.
pub fn is_plugin_active(plugin: &str) -> Result<bool, SdkError> {
    Ok(context::get("is_plugin_active", &[Value::from(plugin)])? == Value::Bool(true))
}

/// `is_plugin_inactive( $plugin )`.
pub fn is_plugin_inactive(plugin: &str) -> Result<bool, SdkError> {
    Ok(context::get("is_plugin_inactive", &[Value::from(plugin)])? == Value::Bool(true))
}

/// `wp_max_upload_size()`: the bytes an uploaded file may have, 0 where the
/// site keeps no uploads.
pub fn wp_max_upload_size() -> Result<u64, SdkError> {
    let size = context::get("wp_max_upload_size", &[])?;
    Ok(crate::wp::absint(&size))
}

/// `wp_get_theme()`'s `Name`, `Version`, `TextDomain`, `Template`,
/// `Stylesheet`, `Author`, `AuthorURI`, `ThemeURI` and `Description`, as
/// JSON.
pub fn wp_get_theme() -> Result<Value, SdkError> {
    context::get("wp_get_theme", &[])
}
