// SPDX-License-Identifier: AGPL-3.0-or-later

//! The custom header tags of a classic theme: the header image and its
//! markup, the text colour and the header video. They read the theme's own
//! mods and what its `add_theme_support( 'custom-header' )` gave. A random
//! header and the default headers a theme registered are not served. The
//! host prints the header video's script and settings.

use hyscribe_kses::{esc_attr, esc_url, esc_url_raw};
use hyscribe_model::hooks::apply_filters;
use hyscribe_phpser::{Key, Maybe, Value, absint, lookup, maybe_unserialize};

use super::{Classic, Scope, Unserved};
use crate::attachment::{attachment_url, site_options, srcset, upload_baseurl};
use crate::formatting::set_url_scheme;
use crate::shortcodes::{is_youtube, mime_of};

/// `get_theme_support( 'custom-header', $key )`: `false` for a theme that
/// does not support one, or has no such argument.
fn feature(scope: &Scope<'_>, key: &str) -> Value {
    (scope.header)().map_or(Value::Bool(false), |args| {
        lookup(&args, key).cloned().unwrap_or(Value::Bool(false))
    })
}

fn string(text: &[u8]) -> Value {
    Value::String(text.to_vec())
}

/// A theme mod: `get_theme_mod( $name, $default )`.
fn theme_mod(scope: &Scope<'_>, name: &str, default: Value) -> Result<Value, Unserved> {
    (scope.mods)(name, default)
}

/// The key of `value` of the custom header's data, an object or array.
fn data_entries(value: Value) -> Vec<(Key, Value)> {
    match value {
        Value::Array(entries)
        | Value::Object {
            properties: entries,
            ..
        } => entries,
        _ => Vec::new(),
    }
}

/// The width and height of the custom header's data.
fn dimensions(header: &[(Key, Value)]) -> (u64, u64) {
    let size = |name| absint(lookup(header, name).unwrap_or(&Value::Int(0)));
    (size("width"), size("height"))
}

/// The `alt` of the header image, and the `srcset` and `sizes` of one of the
/// media library, attachment `id`.
fn library_attributes(
    scope: &Scope<'_>,
    id: u64,
    url: &[u8],
    (width, height): (u64, u64),
) -> Vec<(&'static str, Vec<u8>)> {
    if id == 0 {
        return vec![("alt", Vec::new())];
    }
    let alt = scope.site.post_meta(id, "_wp_attachment_image_alt");
    let mut attributes = vec![("alt", alt.unwrap_or_default())];
    let meta = scope.site.post_meta(id, "_wp_attachment_metadata");
    let Maybe::Value(meta) = maybe_unserialize(&meta.unwrap_or_default()) else {
        return attributes;
    };
    let base = upload_baseurl(&site_options(scope.site));
    let size = (width.cast_signed(), height.cast_signed());
    if let Some(srcset) = srcset(size, url, &meta, &base) {
        attributes.push(("srcset", srcset.into_bytes()));
        let sizes = format!("(max-width: {width}px) 100vw, {width}px");
        attributes.push(("sizes", sizes.into_bytes()));
    }
    attributes
}

impl Classic {
    /// `get_header_image()`: the URL, an empty string, or `false`. A theme
    /// cannot register default headers here, so a random header of them is
    /// empty; one picked from the uploaded images is not served.
    fn header_image(&self, scope: &Scope<'_>) -> Result<Value, Unserved> {
        let mode = theme_mod(scope, "header_image", feature(scope, "default-image"))?;
        let named = |name: &[u8]| matches!(&mode, Value::String(text) if text == name);
        if named(b"remove-header") {
            return Ok(Value::Bool(false));
        }
        if named(b"random-uploaded-image") {
            return Err(Unserved);
        }
        let url = if named(b"random-default-image") {
            string(b"")
        } else {
            mode
        };
        let Value::String(url) = apply_filters("get_header_image", url, &[]) else {
            return Ok(Value::Bool(false));
        };
        Ok(string(&esc_url_raw(&set_url_scheme(scope.site, &url))))
    }

    /// `get_custom_header()` as the properties of its object.
    fn custom_header(&self, scope: &Scope<'_>) -> Result<Vec<(Key, Value)>, Unserved> {
        let key = |name: &str| Key::from_php_string(name.as_bytes().to_vec());
        let default = feature(scope, "default-image");
        let mode = theme_mod(scope, "header_image", default.clone())?;
        let named = |name: &[u8]| matches!(&mode, Value::String(text) if text == name);
        let data = if named(b"random-uploaded-image") {
            return Err(Unserved);
        } else if named(b"random-default-image") {
            Vec::new()
        } else {
            let data = theme_mod(scope, "header_image_data", Value::Bool(false))?;
            if !data.is_empty() {
                data_entries(data)
            } else if default.is_empty() {
                Vec::new()
            } else if default.to_php_string().contains(&b'%') {
                // `vsprintf()` with the theme's directory URIs.
                return Err(Unserved);
            } else {
                vec![
                    (key("url"), default.clone()),
                    (key("thumbnail_url"), default),
                ]
            }
        };
        let mut header = vec![
            (key("url"), string(b"")),
            (key("thumbnail_url"), string(b"")),
            (key("width"), feature(scope, "width")),
            (key("height"), feature(scope, "height")),
            (key("video"), feature(scope, "video")),
        ];
        for (name, value) in data {
            match header.iter_mut().find(|(known, _)| *known == name) {
                Some((_, held)) => *held = value,
                None => header.push((name, value)),
            }
        }
        for (name, held) in &mut header {
            if *name == key("width") || *name == key("height") {
                *held = Value::Int(absint(held).cast_signed());
            }
        }
        Ok(header)
    }

    /// `get_header_image_tag()`.
    fn header_image_tag(&self, scope: &Scope<'_>) -> Result<Vec<u8>, Unserved> {
        let mut header = self.custom_header(scope)?;
        let url = self.header_image(scope)?;
        if url.is_empty() {
            return Ok(Vec::new());
        }
        let (width, height) = dimensions(&header);
        let id = lookup(&header, "attachment_id").map_or(0, absint);
        // The header image is in the viewport, as an image in a header.
        let mut loading = self.loop_loading();
        loading.in_header = true;
        let optimization = loading.img(width.cast_signed(), height.cast_signed());
        let mut attributes = vec![
            ("src", url.to_php_string()),
            ("width", width.to_string().into_bytes()),
            ("height", height.to_string().into_bytes()),
        ];
        attributes.extend(library_attributes(
            scope,
            id,
            &url.to_php_string(),
            (width, height),
        ));
        for (name, value) in [
            ("decoding", optimization.decoding),
            ("loading", optimization.loading),
            ("fetchpriority", optimization.fetchpriority),
        ] {
            if let Some(value) = value {
                attributes.push((name, value.as_bytes().to_vec()));
            }
        }
        let shown = Value::Array(
            attributes
                .iter()
                .map(|(name, value)| {
                    (
                        Key::from_php_string(name.as_bytes().to_vec()),
                        string(value),
                    )
                })
                .collect(),
        );
        let url_key = Key::from_php_string(b"url".to_vec());
        if let Some((_, held)) = header.iter_mut().find(|(key, _)| *key == url_key) {
            *held = url;
        }
        let object = Value::Object {
            class: b"stdClass".to_vec(),
            properties: header,
        };
        let attributes = apply_filters("get_header_image_tag_attributes", shown, &[&object]);
        let mut html = b"<img".to_vec();
        for (key, value) in attributes.as_array().unwrap_or_default() {
            html.extend(b" ");
            html.extend(super::tags::key_name(key));
            html.extend(b"=\"");
            html.extend(esc_attr(&value.to_php_string()).into_bytes());
            html.extend(b"\"");
        }
        html.extend(b" />");
        Ok(apply_filters(
            "get_header_image_tag",
            html,
            &[&object, &attributes],
        ))
    }

    /// `get_header_video_url()`: the URL, or `false`.
    fn header_video_url(&self, scope: &Scope<'_>) -> Result<Value, Unserved> {
        let id = absint(&theme_mod(scope, "header_video", Value::Bool(false))?);
        let url = if id != 0 {
            attachment_url(scope.site, id).map_or(Value::Bool(false), |url| string(&url))
        } else {
            theme_mod(scope, "external_header_video", Value::Bool(false))?
        };
        let url = apply_filters("get_header_video_url", url, &[]);
        if id == 0 && url.is_empty() {
            return Ok(Value::Bool(false));
        }
        Ok(string(&esc_url_raw(&set_url_scheme(
            scope.site,
            &url.to_php_string(),
        ))))
    }

    /// `get_header_video_settings()`: what the header video's script reads.
    fn header_video_settings(&self, scope: &Scope<'_>) -> Result<Value, Unserved> {
        let header = self.custom_header(scope)?;
        let video = self.header_video_url(scope)?;
        let (width, height) = dimensions(&header);
        let url = video.to_php_string();
        let mime = if is_youtube(&url) {
            "video/x-youtube"
        } else {
            mime_of(&url)
        };
        let object = |entries: Vec<(&str, Value)>| {
            let entries = entries.into_iter();
            let entries = entries.map(|(name, value)| (Key::String(name.into()), value));
            Value::Array(entries.collect())
        };
        let l10n = object(vec![
            ("pause", string(b"Pause")),
            ("play", string(b"Play")),
            ("pauseSpeak", string(b"Video is paused.")),
            ("playSpeak", string(b"Video is playing.")),
        ]);
        let settings = object(vec![
            ("mimeType", string(mime.as_bytes())),
            ("posterUrl", self.header_image(scope)?),
            ("videoUrl", video),
            ("width", Value::Int(width.cast_signed())),
            ("height", Value::Int(height.cast_signed())),
            ("minWidth", Value::Int(900)),
            ("minHeight", Value::Int(500)),
            ("l10n", l10n),
        ]);
        Ok(apply_filters("header_video_settings", settings, &[]))
    }

    /// `get_custom_header_markup()`: the header in its container, which the
    /// Customizer's preview keeps with nothing in it.
    fn header_markup(&self, scope: &Scope<'_>) -> Result<Vec<u8>, Unserved> {
        let custom = !self.header_image(scope)?.is_empty()
            || !self.header_video_url(scope)?.is_empty() && self.header_video_active(scope)?;
        if !custom && !scope.site.customize_preview() {
            return Ok(Vec::new());
        }
        Ok([
            &b"<div id=\"wp-custom-header\" class=\"wp-custom-header\">"[..],
            &self.header_image_tag(scope)?,
            b"</div>",
        ]
        .concat())
    }

    /// `is_header_video_active()`.
    fn header_video_active(&self, scope: &Scope<'_>) -> Result<bool, Unserved> {
        if feature(scope, "video").is_empty() {
            return Ok(false);
        }
        let callback = feature(scope, "video-active-callback");
        // A callback of the theme's own is its PHP, which is not run.
        let show = if callback.is_empty() {
            true
        } else {
            let name = String::from_utf8_lossy(&callback.to_php_string()).into_owned();
            if !name.starts_with("is_") {
                return Err(Unserved);
            }
            self.is(scope, &name, &[])?
        };
        let shown = apply_filters("is_header_video_active", Value::Bool(show), &[]);
        Ok(!shown.is_empty())
    }

    /// The header tags that answer a value, `None` for another tag.
    pub(super) fn header_get(
        &self,
        scope: &Scope<'_>,
        name: &str,
        args: &[Value],
    ) -> Option<Result<Value, Unserved>> {
        let hex = |scope: &Scope<'_>| {
            theme_mod(
                scope,
                "header_textcolor",
                feature(scope, "default-text-color"),
            )
        };
        Some(match (name, args) {
            ("get_header_image", []) => self.header_image(scope),
            ("has_header_image", []) => self
                .header_image(scope)
                .map(|url| Value::Bool(!url.is_empty())),
            ("get_header_textcolor", []) => hex(scope),
            ("display_header_text", []) => {
                if feature(scope, "header-text").is_empty() {
                    return Some(Ok(Value::Bool(false)));
                }
                hex(scope).map(|color| Value::Bool(color.to_php_string() != b"blank"))
            }
            ("get_custom_header", []) => {
                self.custom_header(scope).map(|properties| Value::Object {
                    class: b"stdClass".to_vec(),
                    properties,
                })
            }
            ("get_header_image_tag", []) => self.header_image_tag(scope).map(Value::String),
            ("get_header_video_url", []) => self.header_video_url(scope),
            ("get_header_video_settings", []) => self.header_video_settings(scope),
            ("get_custom_header_markup", []) => self.header_markup(scope).map(Value::String),
            ("has_header_video", []) => self
                .header_video_url(scope)
                .map(|url| Value::Bool(!url.is_empty())),
            ("is_header_video_active", []) => self.header_video_active(scope).map(Value::Bool),
            ("has_custom_header", []) => (|| -> Result<Value, Unserved> {
                if !self.header_image(scope)?.is_empty() {
                    return Ok(Value::Bool(true));
                }
                let video = !self.header_video_url(scope)?.is_empty();
                Ok(Value::Bool(video && self.header_video_active(scope)?))
            })(),
            _ => return None,
        })
    }

    /// The header tags that print, `None` for another tag.
    pub(super) fn header_print(
        &self,
        scope: &Scope<'_>,
        name: &str,
        args: &[Value],
    ) -> Option<Result<Vec<u8>, Unserved>> {
        Some(match (name, args) {
            ("header_image", []) => self.header_image(scope).map(|url| {
                if url.is_empty() {
                    Vec::new()
                } else {
                    esc_url(&url.to_php_string())
                }
            }),
            ("header_textcolor", []) => theme_mod(
                scope,
                "header_textcolor",
                feature(scope, "default-text-color"),
            )
            .map(|color| color.to_php_string()),
            ("the_header_image_tag", []) => self.header_image_tag(scope),
            ("the_header_video_url", []) => self.header_video_url(scope).map(|url| {
                if url.is_empty() {
                    Vec::new()
                } else {
                    esc_url(&url.to_php_string())
                }
            }),
            ("the_custom_header_markup", []) => self.header_markup(scope),
            _ => return None,
        })
    }
}
