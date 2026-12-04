// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The site's URLs (SDK 0.8): `site_url()`, `admin_url()`, `plugins_url()`
//! and their kin as the host builds them anywhere in a request, under
//! hs-admin's and the login screen's paths, each with its filter. A
//! `$scheme` is `http`, `https` or `relative`; any other is the site's.

use alloc::string::String;

use crate::sys::urls as wit;
use crate::{SdkError, Value, context};

/// The text `name` answers for `args`.
fn text(name: &str, args: &[Value]) -> Result<String, SdkError> {
    crate::format::text(context::get(name, args))
}

/// A path and a scheme as PHP passes them: the scheme null when none.
fn path_scheme(path: &str, scheme: Option<&str>) -> [Value; 2] {
    [Value::from(path), scheme.map_or(Value::Null, Value::from)]
}

/// `site_url( $path, $scheme )`.
pub fn site_url(path: &str, scheme: Option<&str>) -> Result<String, SdkError> {
    text("site_url", &path_scheme(path, scheme))
}

/// `home_url( $path, $scheme )`.
pub fn home_url(path: &str, scheme: Option<&str>) -> Result<String, SdkError> {
    text("home_url", &path_scheme(path, scheme))
}

/// `admin_url( $path, $scheme )`: `edit.php?x` is hs-admin's `edit?x`.
pub fn admin_url(path: &str, scheme: Option<&str>) -> Result<String, SdkError> {
    text("admin_url", &path_scheme(path, scheme))
}

/// `network_site_url()`, which is `site_url()` on a single site.
pub fn network_site_url(path: &str, scheme: Option<&str>) -> Result<String, SdkError> {
    text("network_site_url", &path_scheme(path, scheme))
}

/// `network_home_url()`, which is `home_url()` on a single site.
pub fn network_home_url(path: &str, scheme: Option<&str>) -> Result<String, SdkError> {
    text("network_home_url", &path_scheme(path, scheme))
}

/// `network_admin_url()`, which is `admin_url()` on a single site.
pub fn network_admin_url(path: &str, scheme: Option<&str>) -> Result<String, SdkError> {
    text("network_admin_url", &path_scheme(path, scheme))
}

/// `self_admin_url()`, which is `admin_url()` on a single site.
pub fn self_admin_url(path: &str, scheme: Option<&str>) -> Result<String, SdkError> {
    text("self_admin_url", &path_scheme(path, scheme))
}

/// `includes_url( $path, $scheme )`.
pub fn includes_url(path: &str, scheme: Option<&str>) -> Result<String, SdkError> {
    text("includes_url", &path_scheme(path, scheme))
}

/// `content_url( $path )`.
pub fn content_url(path: &str) -> Result<String, SdkError> {
    text("content_url", &[Value::from(path)])
}

/// `rest_url( $path )`.
pub fn rest_url(path: &str) -> Result<String, SdkError> {
    text("rest_url", &[Value::from(path)])
}

/// `plugins_url( $path, __FILE__ )` of the plugin's own main file.
pub fn plugins_url(path: &str) -> Result<String, SdkError> {
    text("plugins_url", &[Value::from(path)])
}

/// `plugin_dir_url( __FILE__ )`.
pub fn plugin_dir_url() -> Result<String, SdkError> {
    text("plugin_dir_url", &[])
}

/// `plugin_dir_path( __FILE__ )`: the package's folder as the site serves
/// it, `/wp-content/plugins/<slug>/`, as a component reads no files.
pub fn plugin_dir_path() -> Result<String, SdkError> {
    text("plugin_dir_path", &[])
}

/// `plugin_basename( __FILE__ )`: the plugin file `active_plugins` names.
pub fn plugin_basename() -> Result<String, SdkError> {
    text("plugin_basename", &[])
}

/// `wp_login_url( $redirect, $force_reauth )`.
pub fn wp_login_url(redirect: &str, force_reauth: bool) -> Result<String, SdkError> {
    text(
        "wp_login_url",
        &[Value::from(redirect), Value::Bool(force_reauth)],
    )
}

/// `wp_registration_url()`.
pub fn wp_registration_url() -> Result<String, SdkError> {
    text("wp_registration_url", &[])
}

/// `wp_lostpassword_url( $redirect )`.
pub fn wp_lostpassword_url(redirect: &str) -> Result<String, SdkError> {
    text("wp_lostpassword_url", &[Value::from(redirect)])
}

/// `url_to_postid( $url )` under the site's permalinks, for a visitor: the
/// ID a `p`, `page_id` or `attachment_id` argument gives, or the post the
/// rules find that a visitor sees, 0 for none.
pub fn url_to_postid(url: &str) -> Result<u64, SdkError> {
    wit::url_to_postid(url)
    }

/// `wp_upload_dir( $time )` as JSON: `path`, `url`, `subdir`, `basedir`,
/// `baseurl` and `error`, in the host's uploads folder; `time` is `yyyy/mm`,
/// none for now. No folder is made and `upload_dir` is not filtered.
pub fn wp_upload_dir(time: Option<&str>) -> Result<Value, SdkError> {
    context::get("wp_upload_dir", &[time.map_or(Value::Null, Value::from)])
}
