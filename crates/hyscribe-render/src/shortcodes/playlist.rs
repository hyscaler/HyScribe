// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_playlist_shortcode()`: the songs or videos of a post, or those
//! named, as the data MediaElement's playlist script builds its player
//! from, with links to the files for a page without scripts.

use hyscribe_kses::esc_attr;
use hyscribe_model::Post;
use hyscribe_phpser::{Key, Value, is_empty_string, json_encode_localized};

use super::media::mime_of;
use super::{att, given, set_att, validate_boolean};
use crate::attachment::{
    Size, attachment_url, icon_name, image_downsize, metadata, post_thumbnail_id,
};
use crate::template::Renderer;

/// Default padding and border of the playlist wrapper (`$outer`).
const OUTER: i64 = 22;

/// The player's width and height without a `$content_width`.
const DEFAULT: (i64, i64) = (640, 360);

/// `wp_get_attachment_id3_keys( $attachment )`'s keys.
const ID3_KEYS: [&str; 5] = ["artist", "album", "genre", "year", "length_formatted"];

/// `entries` with their names as keys.
fn entries<const N: usize>(entries: [(&str, Value); N]) -> Vec<(Key, Value)> {
    let entries = entries.into_iter();
    entries
        .map(|(name, value)| (Key::String(name.into()), value))
        .collect()
}

/// An array of `values`, by name.
fn named<const N: usize>(values: [(&str, Value); N]) -> Value {
    Value::Array(entries(values))
}

/// `compact( 'src', 'width', 'height' )`.
fn image((src, width, height): (Vec<u8>, i64, i64)) -> Value {
    named([
        ("src", Value::String(src)),
        ("width", Value::Int(width)),
        ("height", Value::Int(height)),
    ])
}

impl Renderer<'_> {
    /// `wp_playlist_shortcode( $attr )`.
    pub(super) fn wp_playlist_shortcode(&mut self, mut attr: Vec<(Key, Value)>) -> Vec<u8> {
        let site = self.context.site;
        self.playlist_instances += 1;
        if given(&attr, "ids").is_some_and(|ids| !ids.is_empty()) {
            // `ids` is explicitly ordered, unless `orderby` says otherwise.
            if given(&attr, "orderby").is_none_or(Value::is_empty) {
                set_att(&mut attr, "orderby", Value::String(b"post__in".to_vec()));
            }
            let ids = given(&attr, "ids").cloned().unwrap_or_default();
            set_att(&mut attr, "include", ids);
        }
        let output = site.hooks().post_playlist(&attr, self.playlist_instances);
        if !is_empty_string(&output) {
            return output;
        }
        let text = |value: &str| Value::String(value.as_bytes().to_vec());
        let post = self.context.post_id.and_then(|id| site.post(id));
        let id = post.map_or(0, |post| i64::try_from(post.id).unwrap_or_default());
        let pairs = [
            ("type", text("audio")),
            ("order", text("ASC")),
            ("orderby", text("menu_order ID")),
            ("id", Value::Int(id)),
            ("include", text("")),
            ("exclude", text("")),
            ("style", text("light")),
            ("tracklist", Value::Bool(true)),
            ("tracknumbers", Value::Bool(true)),
            ("images", Value::Bool(true)),
            ("artists", Value::Bool(true)),
        ];
        let atts = self.shortcode_atts("playlist", &pairs, &attr);
        let audio = matches!(att(&atts, "type"), Value::String(kind) if kind == b"audio");
        let kind = if audio { "audio" } else { "video" };
        let attachments = if !att(&atts, "include").is_empty() {
            self.attached(kind, &atts, None, att(&atts, "include"))
        } else {
            let Ok(parent) = u64::try_from(att(&atts, "id").to_int()) else {
                return Vec::new();
            };
            // `current_user_can( 'read_post' )` even of a published post,
            // which a visitor has not, where a gallery asks if it is public.
            let readable =
                |post: Post| site.can_read_post(parent) && !self.context.password_required(&post);
            if parent != 0 && !site.post(parent).is_some_and(readable) {
                return Vec::new();
            }
            self.attached(kind, &atts, Some(parent), att(&atts, "exclude"))
        };
        if attachments.is_empty() {
            return Vec::new();
        }
        let thumbnail = Some(Size::Named("thumbnail"));
        let links = attachments
            .iter()
            .map(|attachment| self.attachment_link(attachment, thumbnail, false, &[]));
        if self.context.request.feed {
            let lines = links.flat_map(|link| [link, b"\n".to_vec()].concat());
            return std::iter::once(b'\n').chain(lines).collect();
        }
        let links: Vec<u8> = links
            .flat_map(|link| [b"<li>", &link[..], b"</li>"].concat())
            .collect();
        let images = !att(&atts, "images").is_empty();
        let content_width = site.content_width();
        let (theme_width, mut height) = if content_width == 0 {
            DEFAULT
        } else {
            let width = content_width - OUTER;
            let height = (DEFAULT.1 as f64 * width as f64 / DEFAULT.0 as f64).round() as i64;
            (width, height)
        };
        let tracks = attachments
            .iter()
            .map(|attachment| self.track(attachment, audio, images, theme_width, &mut height))
            .enumerate()
            .map(|(at, track)| (Key::Int(i64::try_from(at).unwrap_or_default()), track))
            .collect();
        let flag = |name| Value::Bool(validate_boolean(att(&atts, name)));
        let data = named([
            ("type", text(kind)),
            ("tracklist", flag("tracklist")),
            ("tracknumbers", flag("tracknumbers")),
            ("images", flag("images")),
            ("artists", flag("artists")),
            ("tracks", Value::Array(tracks)),
        ]);
        // `wp_playlist_scripts()`.
        self.enqueue_style("mediaelement");
        self.enqueue_style("wp-mediaelement");
        self.assets.enqueue_script("wp-playlist");
        let style = esc_attr(&att(&atts, "style").to_php_string());
        let (current, height) = if audio {
            let current = "\t\t<div class=\"wp-playlist-current-item\"></div>\n\t";
            (current, String::new())
        } else {
            ("", format!(" height=\"{height}\""))
        };
        [
            format!(
                "<div class=\"wp-playlist wp-{kind}-playlist wp-playlist-{style}\">\n\t{current}\t<{kind} controls=\"controls\" preload=\"none\" width=\"{theme_width}\"\n\t\t{height}\t></{kind}>\n\t<div class=\"wp-playlist-next\"></div>\n\t<div class=\"wp-playlist-prev\"></div>\n\t<noscript>\n\t<ol>\n\t\t",
            )
            .as_bytes(),
            &links,
            b"\t</ol>\n\t</noscript>\n\t<script type=\"application/json\" class=\"wp-playlist-script\">",
            &json_encode_localized(&data).unwrap_or_default(),
            b"</script>\n</div>\n\t",
        ]
        .concat()
    }

    /// A track's data; a video's height at the player's width is left in
    /// `height`, the player's own.
    fn track(
        &self,
        attachment: &Post,
        audio: bool,
        images: bool,
        theme_width: i64,
        height: &mut i64,
    ) -> Value {
        let site = self.context.site;
        let url = attachment_url(site, attachment.id);
        let mime = mime_of(url.as_deref().unwrap_or_default());
        let or_false = |text: Option<Vec<u8>>| text.map_or(Value::Bool(false), Value::String);
        let mut track = entries([
            ("src", or_false(url)),
            ("type", or_false((!mime.is_empty()).then(|| mime.into()))),
            ("title", Value::String(attachment.title.clone())),
            ("caption", Value::String(attachment.excerpt.clone())),
            ("description", Value::String(attachment.content.clone())),
        ]);
        let meta = metadata(site, attachment.id).unwrap_or_default();
        let set = |name: &str| meta.get_str(name).filter(|value| !value.is_empty());
        let tags = ID3_KEYS
            .iter()
            .filter_map(|key| Some((Key::String((*key).into()), set(key)?.clone())));
        let mut put = |name: &str, value| track.push((Key::String(name.into()), value));
        put("meta", Value::Array(tags.collect()));
        if !audio && !meta.is_empty() {
            let mut original = (Value::Int(DEFAULT.0), Value::Int(DEFAULT.1));
            if let (Some(width), Some(tall)) = (set("width"), set("height")) {
                let scaled = tall.to_float() * theme_width as f64 / width.to_float();
                *height = scaled.round() as i64;
                original = (width.clone(), tall.clone());
            }
            let resized = (Value::Int(theme_width), Value::Int(*height));
            let sides = |(width, height)| named([("width", width), ("height", height)]);
            let dimensions = [("original", sides(original)), ("resized", sides(resized))];
            put("dimensions", named(dimensions));
        }
        if images {
            let thumbnail = post_thumbnail_id(site, Some(attachment.id));
            let icon = || {
                let file = site.post_meta(attachment.id, "_wp_attached_file");
                let icon = icon_name(&file.unwrap_or_default(), &attachment.mime_type);
                let icon = format!("/wp-includes/images/media/{icon}.svg");
                (self.context.site_url(icon.as_bytes()), 48, 64)
            };
            for (name, size) in [("image", "full"), ("thumb", "thumbnail")] {
                let found = match thumbnail {
                    0 => Some(icon()),
                    id => image_downsize(site, id, size),
                };
                if let Some(found) = found {
                    put(name, image(found));
                }
            }
        }
        Value::Array(track)
    }
}
