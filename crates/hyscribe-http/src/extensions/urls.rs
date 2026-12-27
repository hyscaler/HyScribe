// SPDX-License-Identifier: AGPL-3.0-or-later

//! The site's URLs an extension's `context` reads anywhere in a request
//! (SDK 0.8): `site_url()`, `admin_url()` and their kin as PHP builds them,
//! under hs-admin's and the login screen's paths, each with its filter.

use hyscribe_model::hooks::apply_filters;
use hyscribe_phpser::{Key, Value, add_query_arg, is_empty_string, php_trim, urlencode};
use hyscribe_render::attachment::upload_baseurl;
use hyscribe_render::date::{format_unix, site_zone};
use hyscribe_render::link::rest_url;
use hyscribe_render::permalinks::Permalinks;

use super::UNSERVED;
use crate::Site;

/// The `context.get` names answered here.
pub(super) const NAMES: &[&str] = &[
    "site_url",
    "network_site_url",
    "home_url",
    "network_home_url",
    "admin_url",
    "network_admin_url",
    "self_admin_url",
    "includes_url",
    "content_url",
    "rest_url",
    "get_rest_url",
    "wp_login_url",
    "wp_registration_url",
    "wp_lostpassword_url",
    "plugins_url",
    "plugin_dir_url",
    "wp_upload_dir",
];

/// `$path && is_string( $path )`: the path a URL gains, none otherwise.
fn path(arg: Option<&Value>) -> Option<&[u8]> {
    match arg {
        Some(Value::String(path)) if !is_empty_string(path) => Some(path),
        _ => None,
    }
}

/// `ltrim( $path, '/' )`.
fn ltrim(path: &[u8]) -> &[u8] {
    let start = path.iter().position(|&b| b != b'/').unwrap_or(path.len());
    path.get(start..).unwrap_or_default()
}

/// `set_url_scheme( $url, $scheme )`: `http`, `https` or `relative` as
/// asked, any other the request's, which is the site's (`is_ssl()`).
fn set_url_scheme(url: &[u8], scheme: Option<&Value>, ssl: bool) -> Vec<u8> {
    let rest = url.windows(3).position(|w| w == b"://");
    let Some(at) = rest else {
        return url.to_vec();
    };
    let after = url.get(at + 3..).unwrap_or_default();
    let asked = match scheme {
        Some(Value::String(scheme)) => scheme.as_slice(),
        _ => b"",
    };
    match asked {
        b"relative" => {
            let path = after.iter().position(|&b| b == b'/');
            let path = path.map_or(&b""[..], |at| after.get(at..).unwrap_or_default());
            match path {
                [] => Vec::new(),
                path => [&b"/"[..], ltrim(path)].concat(),
            }
        }
        b"http" | b"https" => [asked, b"://", after].concat(),
        _ if ssl => [&b"https://"[..], after].concat(),
        _ => [&b"http://"[..], after].concat(),
    }
}

/// `get_site_url( null, $path, $scheme )`, or `get_home_url()` of `base`,
/// without its filter.
fn under(base: &str, args: &[Value], ssl: bool) -> Vec<u8> {
    let mut url = set_url_scheme(base.as_bytes(), args.get(1), ssl);
    if let Some(path) = path(args.first()) {
        url.push(b'/');
        url.extend_from_slice(ltrim(path));
    }
    url
}

/// The argument at `at`, null when it is not given.
fn given(args: &[Value], at: usize) -> Value {
    args.get(at).cloned().unwrap_or_default()
}

/// `apply_filters( $hook, $url, ...$args )`.
fn filtered(hook: &str, url: Vec<u8>, args: &[Value]) -> Value {
    let args: Vec<&dyn std::any::Any> = args.iter().map(|v| v as &dyn std::any::Any).collect();
    Value::String(apply_filters(hook, url, &args))
}

/// `site_url( $path, $scheme )` of HyScribe's `path` under `base`, its
/// filter given PHP's `shown` path and the blog id as null.
fn site_url(base: &str, (path, shown): (&[u8], &[u8]), scheme: Value) -> Vec<u8> {
    let url = under(
        base,
        &[Value::String(path.to_vec()), scheme.clone()],
        crate::login::is_https(base),
    );
    let args = [Value::String(shown.to_vec()), scheme, Value::Null];
    filtered("site_url", url, &args).to_php_string()
}

/// `site_url( 'wp-login.php' . $query, 'login' )`, under the login
/// screen's path.
fn login(base: &str, query: &str) -> Vec<u8> {
    let path = format!("{}{query}", crate::login::PATH);
    let shown = format!("wp-login.php{query}");
    let scheme = Value::String(b"login".to_vec());
    site_url(base, (path.as_bytes(), shown.as_bytes()), scheme)
}

/// `$redirect` as `redirect_to`, when it is not `empty()`.
fn redirect_to(url: Vec<u8>, redirect: &[u8]) -> Vec<u8> {
    match is_empty_string(redirect) {
        true => url,
        false => add_query_arg(&[(b"redirect_to", Some(&urlencode(redirect)))], &url),
    }
}

/// `name( ...$args )` of [`NAMES`] on `site`.
pub(super) fn answer(site: &Site, name: &str, args: &[Value]) -> Result<Value, &'static str> {
    match name {
        "wp_upload_dir" => upload_dir(site, &given(args, 0)),
        _ => answer_at(
            &site.home,
            &|name| site.raw_option(name).to_vec(),
            name,
            args,
        ),
    }
}

/// [`answer`] of a site at `home` with the options `option` reads, as an
/// action answers it without a site; `wp_upload_dir()` is [`upload_dir_in`].
pub(super) fn answer_at(
    home: &str,
    option: &dyn Fn(&str) -> Vec<u8>,
    name: &str,
    args: &[Value],
) -> Result<Value, &'static str> {
    let option = |name: &str| String::from_utf8_lossy(&option(name)).into_owned();
    let base = option("siteurl");
    let ssl = crate::login::is_https(&base);
    Ok(match name {
        "site_url" | "network_site_url" => {
            let path = path(args.first()).unwrap_or_default();
            Value::String(site_url(&base, (path, path), given(args, 1)))
        }
        "home_url" | "network_home_url" => {
            let url = under(home, args, ssl);
            filtered(
                "home_url",
                url,
                &[given(args, 0), given(args, 1), Value::Null],
            )
        }
        "admin_url" | "network_admin_url" | "self_admin_url" => {
            let mut url = site_url(&base, (b"hs-admin/", b"wp-admin/"), given(args, 1));
            if let Some(path) = path(args.first()) {
                let file = hyscribe_admin::menu::link(&String::from_utf8_lossy(ltrim(path)));
                url.extend_from_slice(file.as_bytes());
            }
            filtered(
                "admin_url",
                url,
                &[given(args, 0), Value::Null, given(args, 1)],
            )
        }
        "includes_url" => {
            let shown = b"/wp-includes/";
            let mut url = site_url(&base, (shown, shown), given(args, 1));
            if let Some(path) = path(args.first()) {
                url.extend_from_slice(ltrim(path));
            }
            filtered("includes_url", url, &[given(args, 0), given(args, 1)])
        }
        "content_url" => {
            let base = format!("{base}/wp-content");
            let url = under(&base, &[given(args, 0)], ssl);
            filtered("content_url", url, &[given(args, 0)])
        }
        "rest_url" | "get_rest_url" => {
            let path = match name {
                "rest_url" => given(args, 0),
                _ => given(args, 1),
            };
            let route = [&b"/"[..], ltrim(&path.to_php_string())].concat();
            let [structure, category, tag] =
                ["permalink_structure", "category_base", "tag_base"].map(&option);
            let links = Permalinks::new(&structure, &category, &tag);
            let route = String::from_utf8_lossy(&route);
            Value::String(rest_url(home.as_bytes(), &links, &route))
        }
        "wp_login_url" => {
            let redirect = given(args, 0).to_php_string();
            let mut url = redirect_to(login(&base, ""), &redirect);
            let reauth = given(args, 1);
            if !reauth.is_empty() {
                url = add_query_arg(&[(b"reauth", Some(b"1"))], &url);
            }
            let redirect = Value::String(redirect);
            filtered(
                "login_url",
                url,
                &[redirect, Value::Bool(!reauth.is_empty())],
            )
        }
        "wp_registration_url" => filtered("register_url", login(&base, "?action=register"), &[]),
        "wp_lostpassword_url" => {
            let redirect = given(args, 0).to_php_string();
            let url = redirect_to(login(&base, "?action=lostpassword"), &redirect);
            filtered("lostpassword_url", url, &[Value::String(redirect)])
        }
        // The host names the plugin's own file, `<slug>/<file>.php`.
        "plugins_url" | "plugin_dir_url" => {
            let file = given(args, 1).to_php_string();
            let folder = file.split(|&b| b == b'/').next().unwrap_or_default();
            let base = format!("{base}/wp-content/plugins");
            let mut url = set_url_scheme(base.as_bytes(), None, ssl);
            url.push(b'/');
            url.extend_from_slice(folder);
            if let Some(path) = path(args.first()) {
                url.push(b'/');
                url.extend_from_slice(ltrim(path));
            }
            let url = filtered("plugins_url", url, &[given(args, 0), Value::String(file)]);
            match name {
                // `trailingslashit()`.
                "plugin_dir_url" => {
                    let mut url = url.to_php_string();
                    while let Some(b'/' | b'\\') = url.last() {
                        url.pop();
                    }
                    url.push(b'/');
                    Value::String(url)
                }
                _ => url,
            }
        }
        _ => return Err(UNSERVED),
    })
}

/// `wp_upload_dir( $time )` in HyScribe's uploads folder, never outside it:
/// the default folder only, no folder made and its `upload_dir` filter not fired.
fn upload_dir(site: &Site, time: &Value) -> Result<Value, &'static str> {
    let uploads = site.uploads.as_ref().ok_or(UNSERVED)?;
    upload_dir_in(uploads, &|name| site.raw_option(name).to_vec(), time)
}

/// `wp_upload_dir( $time )` of `uploads` with the options `option` reads,
/// as an action answers it without a site.
pub(super) fn upload_dir_in(
    uploads: &crate::Uploads,
    option: &dyn Fn(&str) -> Vec<u8>,
    time: &Value,
) -> Result<Value, &'static str> {
    let path = option("upload_path");
    let path = php_trim(&path);
    let default = is_empty_string(path) || path == b"wp-content/uploads";
    if !default || !is_empty_string(&option("upload_url_path")) {
        return Err(UNSERVED);
    }
    let subdir = match is_empty_string(&option("uploads_use_yearmonth_folders")) {
        true => Vec::new(),
        false => {
            let time = match time.is_empty() {
                true => {
                    let zone = site_zone(&option("timezone_string"), &option("gmt_offset"));
                    format_unix("Y-m-d H:i:s", crate::now(), zone).into_bytes()
                }
                false => time.to_php_string(),
            };
            let part = |range: std::ops::Range<usize>| {
                time.get(range.start..range.end.min(time.len()))
                    .unwrap_or_default()
            };
            [&b"/"[..], part(0..4), b"/", part(5..7)].concat()
        }
    };
    let basedir = uploads.basedir();
    let baseurl = upload_baseurl(&option);
    let entries = [
        ("path", [&basedir[..], &subdir].concat()),
        ("url", [&baseurl[..], &subdir].concat()),
        ("subdir", subdir.clone()),
        ("basedir", basedir),
        ("baseurl", baseurl),
    ];
    let mut entries: Vec<(Key, Value)> = entries
        .into_iter()
        .map(|(key, value)| (Key::String(key.into()), Value::String(value)))
        .collect();
    entries.push((Key::String(b"error".to_vec()), Value::Bool(false)));
    Ok(Value::Array(entries))
}

#[cfg(test)]
mod tests;
