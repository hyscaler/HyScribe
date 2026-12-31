// SPDX-License-Identifier: AGPL-3.0-or-later

//! The custom header tags of a classic theme: the header image and its
//! markup, the text colour and the header video. They read the theme's own
//! mods, what its `add_theme_support( 'custom-header' )` gave and the
//! default headers it registered, never the Customizer. An uploaded image,
//! and the text and sizes of an image of the media library, are those of an
//! attachment the viewer sees.

use std::hash::{BuildHasher, RandomState};

use hyscribe_kses::{esc_attr, esc_url, esc_url_raw};
use hyscribe_model::hooks::apply_filters;
use hyscribe_model::{
    Clause, MetaCast, MetaClause, MetaCompare, MetaQuery, MetaTest, Post, PostQuery, StatusFilter,
};
use hyscribe_phpser::{Key, Value, absint, lookup};

use super::mods::directory_uri;
use super::posts::visible;
use super::{Classic, Scope, Unserved};
use crate::attachment::{attachment_url, calculate_sizes, metadata, srcset, uploads_url};
use crate::formatting::{set_url_scheme, sprintf};
use crate::media::{Filter, Given};
use crate::shortcodes::media::any_mime_of;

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

fn key(name: &str) -> Key {
    Key::from_php_string(name.as_bytes().to_vec())
}

/// `$entries[ $name ] = $value`.
fn put(entries: &mut Vec<(Key, Value)>, name: &str, value: Value) {
    crate::shortcodes::set_att(entries, name, value);
}

/// One of `count` at random, none of none.
fn draw(count: usize) -> Option<usize> {
    (RandomState::new().hash_one(count) as usize).checked_rem(count)
}

/// The name of an image is `wanted`, where a mod may be of any type.
fn named(mode: &Value, wanted: &[u8]) -> bool {
    matches!(mode, Value::String(name) if name == wanted)
}

/// The entries of the custom header's data, an object or array.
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

impl Classic {
    /// `vsprintf( $pattern, $directories )` with the theme's directory URIs.
    fn in_directories(&self, scope: &Scope<'_>, pattern: &Value) -> Result<Value, Unserved> {
        let (template, stylesheet) = &self.theme;
        let template = directory_uri(scope.site, template, "template_directory_uri");
        let stylesheet = directory_uri(scope.site, stylesheet, "stylesheet_directory_uri");
        let filled = sprintf(&pattern.to_php_string(), &[&template, &stylesheet]);
        filled.map(Value::String).ok_or(Unserved)
    }

    /// A default header with the directories in its two addresses.
    fn default_header(
        &self,
        scope: &Scope<'_>,
        registered: &Value,
    ) -> Result<Vec<(Key, Value)>, Unserved> {
        let mut header = data_entries(registered.clone());
        for name in ["url", "thumbnail_url"] {
            let pattern = lookup(&header, name).cloned().unwrap_or_default();
            put(&mut header, name, self.in_directories(scope, &pattern)?);
        }
        Ok(header)
    }

    /// `_get_random_header_data()`: one of the uploaded header images or of
    /// the default headers, empty without any; the first picked stays.
    fn random_header(&self, scope: &Scope<'_>) -> Result<Vec<(Key, Value)>, Unserved> {
        if let Some(kept) = self.random_header.get() {
            return Ok(kept.clone());
        }
        let mode = theme_mod(scope, "header_image", string(b""))?;
        let defaults =
            named(&mode, b"random-default-image") || !feature(scope, "random-default").is_empty();
        let picked = if named(&mode, b"random-uploaded-image") {
            self.uploaded_header(scope)
        } else if defaults {
            draw(scope.default_headers.len())
                .and_then(|at| scope.default_headers.get(at))
                .map(|(_, registered)| self.default_header(scope, registered))
                .transpose()?
        } else {
            None
        };
        Ok(picked.map_or(Vec::new(), |picked| {
            self.random_header.get_or_init(|| picked).clone()
        }))
    }

    /// One of `get_uploaded_header_images()` that the viewer sees: all of
    /// the attachments uploaded as a header image of this theme.
    fn uploaded_header(&self, scope: &Scope<'_>) -> Option<Vec<(Key, Value)>> {
        let site = scope.site;
        let query = PostQuery {
            post_types: vec!["attachment".into()],
            statuses: vec![StatusFilter {
                status: "inherit".into(),
                author: None,
                post_type: None,
            }],
            meta: Some(MetaQuery {
                any: false,
                clauses: vec![Clause::One(MetaClause {
                    key: "_wp_attachment_is_custom_header".into(),
                    test: MetaTest::Is(MetaCompare::Equal, self.theme.1.clone()),
                    cast: MetaCast::Char,
                })],
            }),
            limit: u32::MAX,
            ..PostQuery::default()
        };
        let images = site.query(&query);
        let from = draw(images.len())?;
        let mut from_there = images.iter().cycle().skip(from).take(images.len());
        let image = from_there.find(|image| visible(site, image))?;
        let url = esc_url_raw(&attachment_url(site, image.id).unwrap_or_default());
        let meta = metadata(site, image.id).unwrap_or_default();
        let set = |name| meta.get_str(name).filter(|v| **v != Value::Null).cloned();
        let mut header = vec![
            (key("attachment_id"), Value::Int(image.id as i64)),
            (key("url"), string(&url)),
            (key("thumbnail_url"), string(&url)),
            (key("alt_text"), string(&alternative(scope, image))),
            (
                key("attachment_parent"),
                set("attachment_parent").unwrap_or(string(b"")),
            ),
        ];
        for name in ["width", "height"] {
            header.extend(set(name).map(|side| (key(name), side)));
        }
        Some(header)
    }

    /// `get_random_header_image()` where `is_random_header_image()`, given
    /// the `header_image` mod; none where the header is not a random one.
    fn random_image(
        &self,
        scope: &Scope<'_>,
        mode: &Value,
    ) -> Result<Option<Vec<(Key, Value)>>, Unserved> {
        let asked = named(mode, b"random-default-image") || named(mode, b"random-uploaded-image");
        if !asked && !mode.is_empty() {
            return Ok(None);
        }
        let header = self.random_header(scope)?;
        let pictured = lookup(&header, "url").is_some_and(|url| !url.is_empty());
        Ok((asked || pictured).then_some(header))
    }

    /// `get_header_image()`: the URL, an empty string, or `false`.
    fn header_image(&self, scope: &Scope<'_>) -> Result<Value, Unserved> {
        let mode = theme_mod(scope, "header_image", feature(scope, "default-image"))?;
        if named(&mode, b"remove-header") {
            return Ok(Value::Bool(false));
        }
        let url = match self.random_image(scope, &mode)? {
            Some(header) => lookup(&header, "url").cloned().unwrap_or(string(b"")),
            None => mode,
        };
        let Value::String(url) = apply_filters("get_header_image", url, &[]) else {
            return Ok(Value::Bool(false));
        };
        Ok(string(&esc_url_raw(&set_url_scheme(scope.site, &url))))
    }

    /// The header the theme's `default-image` is: the default header
    /// registered with its address, or the address alone.
    fn default_image(
        &self,
        scope: &Scope<'_>,
        default: &Value,
    ) -> Result<Vec<(Key, Value)>, Unserved> {
        let url = self.in_directories(scope, default)?;
        for (_, registered) in scope.default_headers {
            let header = self.default_header(scope, registered)?;
            if lookup(&header, "url") == Some(&url) {
                return Ok(header);
            }
        }
        Ok(vec![(key("url"), url.clone()), (key("thumbnail_url"), url)])
    }

    /// `get_custom_header()` as the properties of its object.
    fn custom_header(&self, scope: &Scope<'_>) -> Result<Vec<(Key, Value)>, Unserved> {
        let default = feature(scope, "default-image");
        let mode = theme_mod(scope, "header_image", default.clone())?;
        let data = if let Some(header) = self.random_image(scope, &mode)? {
            header
        } else {
            let data = theme_mod(scope, "header_image_data", Value::Bool(false))?;
            if !data.is_empty() {
                data_entries(data)
            } else if default.is_empty() {
                Vec::new()
            } else {
                self.default_image(scope, &default)?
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
            crate::shortcodes::set_key(&mut header, name, value);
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
        let size = |name| absint(lookup(&header, name).unwrap_or(&Value::Int(0)));
        let (width, height) = (size("width").cast_signed(), size("height").cast_signed());
        let image = lookup(&header, "attachment_id")
            .and_then(|id| u64::try_from(id.to_int()).ok())
            .and_then(|id| scope.site.post(id))
            .filter(|image| visible(scope.site, image));
        let alt = image.as_ref().map(|image| alternative(scope, image));
        let mut attributes = vec![
            (key("src"), url.clone()),
            (key("width"), Value::Int(width)),
            (key("height"), Value::Int(height)),
            (key("alt"), string(&alt.unwrap_or_default())),
        ];
        let sources = image.and_then(|image| {
            let meta = metadata(scope.site, image.id)?;
            let base = uploads_url(scope.site);
            let url = url.to_php_string();
            let sources = srcset((width, height), &url, &meta, &base, image.id)?;
            let sizes = calculate_sizes((width, height), &url, &meta, image.id);
            Some((sources, sizes)).filter(|(_, sizes)| !sizes.is_empty())
        });
        if let Some((sources, sizes)) = sources {
            attributes.push((key("srcset"), string(sources.as_bytes())));
            attributes.push((key("sizes"), string(&sizes.to_php_string())));
        }
        // The header image is in the viewport, as an image in a header.
        let mut loading = self.loop_loading();
        loading.in_header = true;
        let given = Given {
            width: Some(width),
            height: Some(height),
            ..Given::default()
        };
        let optimization =
            loading.filtered(true, &given, Filter::Other("get_header_image_tag"), &|| {
                Value::Array(attributes.clone())
            });
        for (name, value) in optimization.iter() {
            if !hyscribe_phpser::is_empty_string(value) {
                attributes.push((key(name), string(value)));
            }
        }
        let shown = Value::Array(attributes);
        put(&mut header, "url", url);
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

    /// `get_header_video_settings()`.
    fn header_video_settings(&self, scope: &Scope<'_>) -> Result<Value, Unserved> {
        let header = self.custom_header(scope)?;
        let video = self.header_video_url(scope)?;
        let url = video.to_php_string();
        let mime = if on_youtube(&url) {
            "video/x-youtube"
        } else {
            any_mime_of(&url)
        };
        let side = |name| lookup(&header, name).cloned().unwrap_or_default();
        let entries = |entries: Vec<(&str, Value)>| {
            let entries = entries.into_iter().map(|(name, value)| (key(name), value));
            Value::Array(entries.collect())
        };
        let labels = entries(vec![
            ("pause", string(b"Pause")),
            ("play", string(b"Play")),
            ("pauseSpeak", string(b"Video is paused.")),
            ("playSpeak", string(b"Video is playing.")),
        ]);
        let settings = entries(vec![
            ("mimeType", string(mime.as_bytes())),
            ("posterUrl", self.header_image(scope)?),
            ("videoUrl", video),
            ("width", side("width")),
            ("height", side("height")),
            ("minWidth", Value::Int(900)),
            ("minHeight", Value::Int(500)),
            ("l10n", labels),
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
        let tag = self.header_image_tag(scope)?;
        let open = b"<div id=\"wp-custom-header\" class=\"wp-custom-header\">";
        Ok([&open[..], &tag, b"</div>"].concat())
    }

    /// `the_custom_header_markup()`: the header, and the settings of a video
    /// the page may show, which a preview always may, for the footer's script.
    fn custom_header_markup(&mut self, scope: &Scope<'_>) -> Result<Vec<u8>, Unserved> {
        let markup = self.header_markup(scope)?;
        let video = !markup.is_empty()
            && self.header_video_active(scope)?
            && (scope.site.customize_preview() || !self.header_video_url(scope)?.is_empty());
        if video {
            let settings = self.header_video_settings(scope)?;
            self.header_videos.push(settings);
        }
        Ok(markup)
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
        &mut self,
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
            ("the_custom_header_markup", []) => self.custom_header_markup(scope),
            _ => return None,
        })
    }
}

/// The alternative text of an image as stored.
fn alternative(scope: &Scope<'_>, image: &Post) -> Vec<u8> {
    let stored = scope.site.post_meta(image.id, "_wp_attachment_image_alt");
    stored.unwrap_or_default()
}

/// `#^https?://(?:www\.)?(?:youtube\.com/watch|youtu\.be/)#` matches.
pub(super) fn on_youtube(url: &[u8]) -> bool {
    let rest = url
        .strip_prefix(b"https://")
        .or_else(|| url.strip_prefix(b"http://"));
    rest.is_some_and(|rest| {
        let rest = rest.strip_prefix(b"www.").unwrap_or(rest);
        rest.starts_with(b"youtube.com/watch") || rest.starts_with(b"youtu.be/")
    })
}
