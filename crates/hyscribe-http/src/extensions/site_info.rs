// SPDX-License-Identifier: AGPL-3.0-or-later

//! What an extension's `context` reads of the site anywhere in a request
//! (SDK 0.8): `get_bloginfo()`, the active plugins, the size an upload may
//! have, the active theme and its global settings and styles (SDK 0.10).

use hyscribe_admin::appearance::{HEADER_BYTES, file_data};
use hyscribe_kses::{esc_url_raw, strip_tags};
use hyscribe_phpser::{Key, Value};
use hyscribe_render::classic::get_bloginfo;
use hyscribe_render::kses::wp_kses_plugin_data;

use super::UNSERVED;
use crate::Site;
use crate::reads::Reads;

/// The `context.get` names answered here.
pub(super) const NAMES: &[&str] = &[
    "get_locale",
    "get_bloginfo",
    "is_plugin_active",
    "is_plugin_inactive",
    "wp_get_theme",
    "wp_max_upload_size",
    "wp_get_global_settings",
    "wp_get_global_styles",
    "wp_get_global_stylesheet",
];

/// The version of WordPress HyScribe answers as, `$wp_version`.
const VERSION: &str = include_str!("../../../../wordpress/VERSION");

/// `name( ...$args )` of [`NAMES`] on `site`, read through `reads`.
pub(super) fn answer(
    (site, reads): (&Site, &Reads<'_>),
    name: &str,
    args: &[Value],
) -> Result<Value, &'static str> {
    Ok(match (name, args) {
        ("get_bloginfo", [] | [_] | [_, _]) => {
            let show = args.first().cloned().unwrap_or_default();
            let display = args.get(1).is_some_and(|f| f.to_php_string() == b"display");
            Value::String(bloginfo(site, reads, &show, display)?)
        }
        // English only: another `WPLANG` is not ported.
        ("get_locale", []) => match site.option("WPLANG").as_str() {
            "" | "en_US" => Value::String(b"en_US".to_vec()),
            _ => return Err(UNSERVED),
        },
        ("is_plugin_active" | "is_plugin_inactive", [Value::String(file)]) => {
            let stored = site.options.get("active_plugins").map(Vec::as_slice);
            let active = hyscribe_admin::plugins::option_array(stored).unwrap_or_default();
            let found = active
                .iter()
                .any(|(_, listed)| listed.to_php_string() == *file);
            Value::Bool(found == (name == "is_plugin_active"))
        }
        ("wp_max_upload_size", []) => {
            Value::Int(i64::try_from(site.upload_max()).unwrap_or(i64::MAX))
        }
        ("wp_get_theme", []) => {
            let stylesheet = site.option("stylesheet");
            // The embedded block theme's `style.css`, or an installed
            // classic theme's, read as PHP reads a theme's headers.
            let style = match stylesheet == site.theme.slug() {
                true => None,
                false => Some(installed_style(site, &stylesheet).ok_or(UNSERVED)?),
            };
            let header = |name: &str| match &style {
                None => site.theme.header(name).into_bytes(),
                Some(style) => file_data(style, name),
            };
            let template = match header("Template") {
                template if template.is_empty() => stylesheet.clone().into_bytes(),
                template => template,
            };
            theme_headers(&header, &stylesheet, template)
        }
        ("wp_get_global_settings" | "wp_get_global_styles", [] | [_] | [_, _]) => {
            let (path, resolved) = global_path(args)?;
            let running = site.running.as_ref();
            let running = running.filter(|running| running.request.templates().is_some());
            let classic = running.map(|own| crate::classic_global_styles(site, reads, own));
            let global = classic.as_deref().unwrap_or(site.theme.global_styles());
            let values = resolved.then(|| global.resolved_styles());
            let all = match name {
                "wp_get_global_settings" => global.settings(),
                _ => values.as_ref().unwrap_or(global.styles()),
            };
            let found = path.iter().try_fold(all, |of, key| of.get(key));
            // `_wp_array_get()` answers all of them for a path with nothing.
            found.unwrap_or(all).clone()
        }
        // `$types` is a list of type names; the stylesheet is the site's own
        // global styles over the theme's, as for the settings and styles.
        ("wp_get_global_stylesheet", [] | [_]) => {
            let types = stylesheet_types(args.first())?;
            let running = site.running.as_ref();
            let running = running.filter(|running| running.request.templates().is_some());
            let classic = running.map(|own| crate::classic_global_styles(site, reads, own));
            let global = classic.as_deref().unwrap_or(site.theme.global_styles());
            let types: Vec<&str> = types.iter().map(String::as_str).collect();
            Value::String(global.stylesheet_for(&types).into_bytes())
        }
        _ => return Err(UNSERVED),
    })
}

/// The type names of `$types`: a list of text, none for `null` or the empty
/// list; anything else is not served.
fn stylesheet_types(given: Option<&Value>) -> Result<Vec<String>, &'static str> {
    let list = match given {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(value) => value.as_array().ok_or(UNSERVED)?,
    };
    list.iter()
        .map(|(_, name)| match name {
            Value::String(name) => Ok(String::from_utf8_lossy(name).into_owned()),
            _ => Err(UNSERVED),
        })
        .collect()
}

/// The path `$path` and `$context` name, `block_name` before it, and whether
/// variables are resolved; the theme's own origin is not served.
fn global_path(args: &[Value]) -> Result<(Vec<Key>, bool), &'static str> {
    let array = |at: usize| match args.get(at) {
        None => Ok(&[][..]),
        Some(value) => value.as_array().ok_or(UNSERVED),
    };
    let (path, context) = (array(0)?, array(1)?);
    let (mut keys, mut resolved) = (Vec::new(), false);
    for (name, value) in context {
        match name.to_php_string().as_slice() {
            b"block_name" if !value.is_empty() => {
                let block = Key::from_php_string(value.to_php_string());
                keys = vec![Key::String(b"blocks".to_vec()), block];
            }
            b"origin" if value.to_php_string() == b"base" => return Err(UNSERVED),
            b"transforms" => {
                let transforms = value.as_array().unwrap_or_default();
                resolved = transforms
                    .iter()
                    .any(|(_, name)| name.as_bytes() == Some(b"resolve-variables"));
            }
            _ => {}
        }
    }
    for (_, key) in path {
        keys.push(match key {
            Value::String(name) => Key::from_php_string(name.clone()),
            Value::Int(at) => Key::Int(*at),
            _ => return Err(UNSERVED),
        });
    }
    Ok((keys, resolved))
}

/// `get_bloginfo( $show, $filter )`: the theme's URLs and the version
/// here, the rest as a theme's tag answers them.
fn bloginfo(
    site: &Site,
    reads: &Reads<'_>,
    show: &Value,
    display: bool,
) -> Result<Vec<u8>, &'static str> {
    let themes = format!("{}/wp-content/themes", site.option("siteurl"));
    let (stylesheet, template) = (site.option("stylesheet"), site.option("template"));
    let own = [
        &b"stylesheet_url"[..],
        b"stylesheet_directory",
        b"template_url",
        b"template_directory",
        b"version",
        b"admin_email",
    ];
    let show_bytes = show.to_php_string();
    // Their `bloginfo` and `bloginfo_url` filters are not fired.
    if display && own.contains(&show_bytes.as_slice()) {
        return Err(UNSERVED);
    }
    Ok(match &show_bytes[..] {
        b"stylesheet_url" => format!("{themes}/{stylesheet}/style.css").into_bytes(),
        b"stylesheet_directory" => format!("{themes}/{stylesheet}").into_bytes(),
        b"template_url" | b"template_directory" => format!("{themes}/{template}").into_bytes(),
        b"version" => VERSION.trim().as_bytes().to_vec(),
        b"admin_email" => site.option("admin_email").into_bytes(),
        // The names it refuses are answered above.
        _ => get_bloginfo(reads, show, display).unwrap_or_default(),
    })
}

/// The `style.css` of the installed classic theme `slug`, none for a name
/// that is not a plain folder name or a theme that is not installed.
fn installed_style(site: &Site, slug: &str) -> Option<Vec<u8>> {
    let plain = !slug.is_empty()
        && !slug.starts_with('.')
        && slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    let themes = site.extensions.as_ref()?.themes();
    let path = themes.join(slug).join("public/style.css");
    hyscribe_ext::installed::read_at_most(&path, HEADER_BYTES as u64)
        .ok()
        .filter(|_| plain)
}

/// `wp_get_theme()`'s public headers, each as `WP_Theme::get()` gives it:
/// the name, version, text domain, template and stylesheet, the author and
/// the URIs. Nothing of where the theme lives.
fn theme_headers(header: &dyn Fn(&str) -> Vec<u8>, stylesheet: &str, template: Vec<u8>) -> Value {
    let name = match wp_kses_plugin_data(&header("Theme Name"), false) {
        name if name.is_empty() => stylesheet.as_bytes().to_vec(),
        name => name,
    };
    let entries = [
        ("Name", name),
        ("Version", strip_tags(&header("Version"))),
        ("TextDomain", header("Text Domain")),
        ("Template", template),
        ("Stylesheet", stylesheet.as_bytes().to_vec()),
        ("Author", wp_kses_plugin_data(&header("Author"), true)),
        ("AuthorURI", esc_url_raw(&header("Author URI"))),
        ("ThemeURI", esc_url_raw(&header("Theme URI"))),
        (
            "Description",
            wp_kses_plugin_data(&header("Description"), true),
        ),
    ];
    let entries = entries.map(|(key, value)| (Key::String(key.into()), Value::String(value)));
    Value::Array(entries.to_vec())
}

#[cfg(test)]
mod tests;
