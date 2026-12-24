// SPDX-License-Identifier: AGPL-3.0-or-later

//! A classic theme's mods as `get_theme_mods()` reads them, which
//! `get_theme_mod()` answers and `set_theme_mod()` and `remove_theme_mod()`
//! change (ADR 0023). The request keeps them once read, and what it
//! writes.

use hyscribe_model::hooks::apply_filters;
use hyscribe_phpser::{Key, Maybe, Value, lookup, maybe_unserialize};

use super::Unserved;
use crate::formatting::sprintf;
use crate::site::Site;

/// A theme's mods as `get_theme_mods()` reads them.
#[derive(Clone, Debug, PartialEq)]
pub struct Mods {
    entries: Vec<(Key, Value)>,
    /// `get_template_directory_uri()` and `get_stylesheet_directory_uri()`.
    uris: (Vec<u8>, Vec<u8>),
}

impl Mods {
    /// `get_theme_mods()` of the theme `template` and `stylesheet`. A
    /// theme whose mods are kept under its name, as before WordPress 3.4,
    /// is not ported.
    pub fn read(site: &dyn Site, (template, stylesheet): (&str, &str)) -> Result<Mods, Unserved> {
        let uris = (
            directory_uri(site, template, "template_directory_uri"),
            directory_uri(site, stylesheet, "stylesheet_directory_uri"),
        );
        let stored = site.option(&format!("theme_mods_{stylesheet}"));
        let mods = stored.as_deref().map_or(Value::Bool(false), unserialized);
        // Without `current_theme` PHP looks under the name in the theme's
        // headers, which are not read: such mods are not found.
        let name = site
            .option("current_theme")
            .filter(|_| mods == Value::Bool(false));
        let legacy = name.map(|name| [&b"mods_"[..], &name].concat());
        if legacy.is_some_and(|legacy| site.option(&String::from_utf8_lossy(&legacy)).is_some()) {
            return Err(Unserved);
        }
        let entries = match mods {
            Value::Array(entries) => entries,
            _ => Vec::new(),
        };
        Ok(Mods { entries, uris })
    }

    /// `get_theme_mods()`.
    pub fn entries(&self) -> &[(Key, Value)] {
        &self.entries
    }

    /// Takes `entries` as the mods, once written.
    pub fn written(&mut self, entries: Vec<(Key, Value)>) {
        self.entries = entries;
    }

    /// `get_theme_mod( $name, $default )`: a `default` with a `sprintf()`
    /// pattern gets the theme's directory URIs.
    pub fn get(&self, site: &dyn Site, name: &str, default: Value) -> Result<Value, Unserved> {
        let hook = format!("theme_mod_{name}");
        if let Some(value) = lookup(&self.entries, name).filter(|value| **value != Value::Null) {
            return Ok(apply_filters(
                &hook,
                core_mod(site, name, value.clone()),
                &[],
            ));
        }
        let default = match default {
            Value::String(pattern) if has_pattern(&pattern) => {
                let pattern = without_last_percent(pattern);
                let uris: [&[u8]; 2] = [&self.uris.0, &self.uris.1];
                Value::String(sprintf(&pattern, &uris).ok_or(Unserved)?)
            }
            other => other,
        };
        Ok(apply_filters(&hook, core_mod(site, name, default), &[]))
    }

    /// `set_theme_mod( $name, $value )`: what the mods are with `value`,
    /// through `pre_set_theme_mod_{$name}`, for the caller to write. The
    /// custom logo, which core also writes to `site_logo`, is not ported.
    pub fn set(&self, name: &str, value: Value) -> Result<Vec<(Key, Value)>, Unserved> {
        if name == "custom_logo" {
            return Err(Unserved);
        }
        let mut mods = self.entries.clone();
        let old = lookup(&mods, name).cloned().unwrap_or(Value::Bool(false));
        let value = apply_filters(&format!("pre_set_theme_mod_{name}"), value, &[&old]);
        let key = Key::from_php_string(name.as_bytes().to_vec());
        match mods.iter_mut().find(|(known, _)| *known == key) {
            Some((_, held)) => *held = value,
            None => mods.push((key, value)),
        }
        Ok(mods)
    }

    /// `remove_theme_mod( $name )`: what the mods are without it, for the
    /// caller to write, `None` when it is not set. The custom logo, and the
    /// last mod of a theme that supports one (`logo`), are not ported, as
    /// core deletes `site_logo` with them.
    pub fn remove(&self, name: &str, logo: bool) -> Result<Option<Vec<(Key, Value)>>, Unserved> {
        if !hyscribe_phpser::isset(lookup(&self.entries, name)) {
            return Ok(None);
        }
        let key = Key::from_php_string(name.as_bytes().to_vec());
        let mut mods = self.entries.clone();
        mods.retain(|(known, _)| *known != key);
        if name == "custom_logo" || mods.is_empty() && logo {
            return Err(Unserved);
        }
        Ok(Some(mods))
    }

    /// Whether `body_class()` adds `custom-background`: the background
    /// color differs from the theme's default color, or there is an image,
    /// given the theme's default color and image.
    pub fn custom_background(
        &self,
        site: &dyn Site,
        (color_default, image_default): (Value, Value),
    ) -> Result<bool, Unserved> {
        let color = self.get(site, "background_color", color_default.clone())?;
        let image = self.get(site, "background_image", image_default)?;
        Ok(color != color_default || !image.is_empty())
    }

    /// `_custom_background_cb()`: the `style` element of the custom
    /// background, empty when the color is the theme's default and there is
    /// no image. `defaults` are the theme support's `default-color`,
    /// `default-image`, `default-position-x`, `default-position-y`,
    /// `default-size`, `default-repeat` and `default-attachment`. A value
    /// that would end the element is not ported.
    pub fn background_style(
        &self,
        site: &dyn Site,
        defaults: [Value; 7],
    ) -> Result<Vec<u8>, Unserved> {
        let [color_default, image_default, x, y, size, repeat, attachment] = defaults;
        let image = self.get(site, "background_image", image_default)?;
        let image = scheme_of(site, image.to_php_string());
        let color = self.get(site, "background_color", color_default.clone())?;
        let color = match color == color_default || color.is_empty() {
            true => Vec::new(),
            false => hashed(&color.to_php_string()),
        };
        let image = match hyscribe_phpser::is_empty_string(&image) {
            true => Vec::new(),
            false => image,
        };
        if image.is_empty() && color.is_empty() {
            return Ok(Vec::new());
        }
        let mut style = Vec::new();
        if !color.is_empty() {
            style.extend_from_slice(b"background-color: ");
            style.extend_from_slice(&color);
            style.push(b';');
        }
        if !image.is_empty() {
            let choice = |name: &str, default: Value, allowed: &[&str], fallback: &str| {
                let chosen = self.get(site, name, default)?.to_php_string();
                let chosen = String::from_utf8_lossy(&chosen).into_owned();
                Ok::<_, Unserved>(match allowed.contains(&chosen.as_str()) {
                    true => chosen,
                    false => fallback.to_string(),
                })
            };
            let x = choice(
                "background_position_x",
                x,
                &["left", "center", "right"],
                "left",
            )?;
            let y = choice(
                "background_position_y",
                y,
                &["top", "center", "bottom"],
                "top",
            )?;
            let size = choice(
                "background_size",
                size,
                &["auto", "contain", "cover"],
                "auto",
            )?;
            let repeat = choice(
                "background_repeat",
                repeat,
                &["repeat-x", "repeat-y", "repeat", "no-repeat"],
                "repeat",
            )?;
            let fixed = choice("background_attachment", attachment, &["fixed"], "scroll")?;
            let url = hyscribe_kses::esc_url_raw(&image);
            style.extend_from_slice(b" background-image: url(\"");
            style.extend_from_slice(&url);
            style.extend_from_slice(
                format!(
                    "\"); background-position: {x} {y}; background-size: {size}; background-repeat: {repeat}; background-attachment: {fixed};"
                )
                .as_bytes(),
            );
        }
        if style.contains(&b'<') {
            return Err(Unserved);
        }
        let mut printed =
            b"<style id=\"custom-background-css\">\nbody.custom-background { ".to_vec();
        printed.extend_from_slice(style.trim_ascii());
        printed.extend_from_slice(b" }\n</style>\n");
        Ok(printed)
    }
}

/// `set_url_scheme( $url )` with no scheme: the request's own, the home URL's
/// here, replaces any scheme of the trimmed URL, and a `//` one gains it.
fn scheme_of(site: &dyn Site, url: Vec<u8>) -> Vec<u8> {
    let scheme: &[u8] = match site.home_url().starts_with(b"https://") {
        true => b"https",
        false => b"http",
    };
    let trimmed = hyscribe_phpser::php_trim(&url);
    let url = match trimmed.starts_with(b"//") {
        true => [&b"http:"[..], trimmed].concat(),
        false => trimmed.to_vec(),
    };
    let word = url
        .iter()
        .take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'_')
        .count();
    match url.get(word..).and_then(|rest| rest.strip_prefix(b"://")) {
        Some(rest) if word > 0 => [scheme, b"://", rest].concat(),
        _ => url,
    }
}

/// `maybe_hash_hex_color()`: a color of three or six hexadecimal digits,
/// with or without its `#`, has one.
fn hashed(color: &[u8]) -> Vec<u8> {
    let bare = color.strip_prefix(b"#").unwrap_or(color);
    let hex = matches!(bare.len(), 3 | 6) && bare.iter().all(u8::is_ascii_hexdigit);
    match hex {
        true => [&b"#"[..], bare].concat(),
        false => color.to_vec(),
    }
}

/// An option's stored value as `get_option()` answers it.
fn unserialized(stored: &[u8]) -> Value {
    match maybe_unserialize(stored) {
        Maybe::Plain(plain) => Value::String(plain.to_vec()),
        Maybe::Value(value) => value,
        Maybe::Invalid(_) => Value::Bool(false),
    }
}

/// Core's own filter of a mod: `_override_custom_logo_theme_mod()` puts
/// the `site_logo` option before the custom logo.
fn core_mod(site: &dyn Site, name: &str, value: Value) -> Value {
    match site.option("site_logo").filter(|_| name == "custom_logo") {
        Some(logo) => unserialized(&logo),
        None => value,
    }
}

/// `get_theme_root_uri()` and the theme `slug`'s folder in it, through
/// the `theme_root_uri` filter and `hook`.
fn directory_uri(site: &dyn Site, slug: &str, hook: &str) -> Vec<u8> {
    let siteurl = site.option("siteurl").unwrap_or_default();
    let root = [&siteurl[..], b"/wp-content/themes"].concat();
    let encoded = hyscribe_phpser::rawurlencode(slug.as_bytes());
    let slug = String::from_utf8_lossy(&encoded).replace("%2F", "/");
    let root = apply_filters("theme_root_uri", root, &[&siteurl, &slug]);
    let uri = [&root[..], b"/", slug.as_bytes()].concat();
    apply_filters(hook, uri, &[&slug, &root])
}

/// `preg_replace( '#(?<!%)%$#', '', $default )`: one `%` at the end, or
/// before a line feed there, is dropped.
fn without_last_percent(pattern: Vec<u8>) -> Vec<u8> {
    let (body, line) = match pattern.strip_suffix(b"\n") {
        Some(body) => (body, &b"\n"[..]),
        None => (&pattern[..], &b""[..]),
    };
    match body.strip_suffix(b"%") {
        Some(kept) if !kept.ends_with(b"%") => [kept, line].concat(),
        _ => pattern,
    }
}

/// `preg_match( '#(?<!%)%(?:\d+\$?)?s#', $default )`.
fn has_pattern(text: &[u8]) -> bool {
    let mut before = None;
    text.iter().enumerate().any(|(at, &byte)| {
        let escaped = before == Some(b'%');
        before = Some(byte);
        if byte != b'%' || escaped {
            return false;
        }
        let rest = text.get(at + 1..).unwrap_or_default();
        let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
        let rest = rest.get(digits..).unwrap_or_default();
        let rest = match rest.strip_prefix(b"$") {
            Some(after) if digits > 0 => after,
            _ => rest,
        };
        rest.first() == Some(&b's')
    })
}

#[cfg(test)]
mod tests;
