// SPDX-License-Identifier: AGPL-3.0-or-later

//! What an extension's `context` reads of the site anywhere in a request
//! (SDK 0.8): `get_bloginfo()`, the active plugins and the active theme.

use hyscribe_phpser::{Key, Value};
use hyscribe_render::classic::get_bloginfo;

use super::UNSERVED;
use crate::Site;
use crate::reads::Reads;

/// The `context.get` names answered here.
pub(super) const NAMES: [&str; 5] = [
    "get_locale",
    "get_bloginfo",
    "is_plugin_active",
    "is_plugin_inactive",
    "wp_get_theme",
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
        ("wp_get_theme", []) => {
            let theme = &site.theme;
            if site.option("stylesheet") != theme.slug() {
                return Err(UNSERVED);
            }
            let template = theme.template_slug();
            let headers = [
                ("Name", theme.name()),
                ("Version", theme.header("Version")),
                ("TextDomain", theme.header("Text Domain")),
                ("Template", template.to_string()),
                ("Stylesheet", theme.slug().to_string()),
            ];
            let entries = headers
                .map(|(key, value)| (Key::String(key.into()), Value::String(value.into_bytes())));
            Value::Array(entries.to_vec())
        }
        _ => return Err(UNSERVED),
    })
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

#[cfg(test)]
mod tests;
