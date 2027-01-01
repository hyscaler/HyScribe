// SPDX-License-Identifier: Apache-2.0 OR MIT

//! What a plugin reads of the site anywhere in a request (SDK 0.8):
//! `get_bloginfo()`, the active plugins, the active theme and its global
//! settings and styles. The options
//! these read need no grant, as `options::get` of them needs none.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::{SdkError, Value, context, json};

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

/// `wp_get_global_settings( $path, array( 'block_name' => $block ) )` (SDK
/// 0.10): the active theme's settings with the site's own over them, all of
/// them for a path that names nothing, as in PHP.
pub fn wp_get_global_settings(path: &[&str], block: Option<&str>) -> Result<Value, SdkError> {
    global("wp_get_global_settings", path, block)
}

/// `wp_get_global_styles( $path, array( 'block_name' => $block ) )` (SDK
/// 0.10).
pub fn wp_get_global_styles(path: &[&str], block: Option<&str>) -> Result<Value, SdkError> {
    global("wp_get_global_styles", path, block)
}

/// `wp_get_global_stylesheet( $types )` (SDK 0.10): the CSS of the active
/// theme's and the site's global styles for `types` (`variables`, `styles`,
/// `presets`, `custom-css`), block styles included; none given is
/// `variables`, `styles` and `presets`.
pub fn wp_get_global_stylesheet(types: &[&str]) -> Result<String, SdkError> {
    let args = [self::path(types)];
    crate::format::text(context::get("wp_get_global_stylesheet", &args))
}

/// [`wp_get_global_styles`] with the `resolve-variables` transform: values
/// in place of the variables of presets and custom settings.
pub fn wp_get_global_styles_resolved(
    path: &[&str],
    block: Option<&str>,
) -> Result<Value, SdkError> {
    let mut context: Vec<(&str, String)> = Vec::new();
    context.extend(block.map(|block| ("block_name", json::string(block))));
    context.push(("transforms", r#"["resolve-variables"]"#.into()));
    let context: Vec<(&str, &str)> = context.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let context = Value::Json(json::object(&context));
    context::get("wp_get_global_styles", &[self::path(path), context])
}

fn path(path: &[&str]) -> Value {
    let keys: Vec<String> = path.iter().map(|key| json::string(key)).collect();
    Value::Json(format!("[{}]", keys.join(",")))
}

fn global(name: &str, path: &[&str], block: Option<&str>) -> Result<Value, SdkError> {
    let block = block.map(|block| {
        let block = json::string(block);
        Value::Json(json::object(&[("block_name", block.as_str())]))
    });
    let args: Vec<Value> = [Some(self::path(path)), block]
        .into_iter()
        .flatten()
        .collect();
    context::get(name, &args)
}
