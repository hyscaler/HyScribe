// SPDX-License-Identifier: AGPL-3.0-or-later

//! The cover block, `render_block_core_cover()`: the post's featured image
//! as its background, put before the inner container. An embedded video
//! background asks `wp_oembed_get()` for the video's iframe, through the
//! embed code's own fetch, which `HTTP_OUTBOUND` and the allowed hosts
//! guard (`docs/SECURITY_MODEL.md`): where nothing is fetched, the cover
//! keeps its saved markup as PHP does when that fetch fails.

use hyscribe_html::{Attribute, TagProcessor};
use hyscribe_kses::{esc_attr, esc_url, wp_parse_url};
use hyscribe_phpser::{Key, Value, array_merge, json_encode, parse_str, urlencode};

use super::{Block, Context};
use crate::attachment::{
    ImageOptions, attachment_alt, focal_position, image_downsize, post_thumbnail_id,
    wp_get_attachment_image,
};
use crate::blocks::is_pcre_space;
use crate::embed::oembed_html;
use crate::figure::Figures;
use crate::formatting::{find, is_word};
use crate::pages::put;

/// `render_block_core_cover()`.
pub(super) fn cover(context: &Context<'_>, block: &Block<'_>) -> Vec<u8> {
    let content = block.content;
    let attribute = |name| block.attribute(name);
    let text = |name| attribute(name).map(Value::to_php_string);
    let truthy = |name| attribute(name).is_some_and(|v| !v.is_empty());
    if text("backgroundType").as_deref() == Some(b"embed-video") {
        // An empty or `0` URL is no embed to PHP; neither names a host, so
        // the fetch refuses it as well.
        let url = attribute("url").and_then(Value::as_bytes);
        return match url {
            Some(url) => embed_background(context, content, url),
            None => content.to_vec(),
        };
    }
    // An uploaded video background is saved with `autoplay`, which the view
    // module stops for a visitor who prefers reduced motion. The directives
    // are added here rather than in the saved markup.
    if text("backgroundType").as_deref() == Some(b"video") {
        return stop_background_video(content);
    }
    let image_background = text("backgroundType").as_deref() == Some(b"image");
    if !image_background || attribute("useFeaturedImage") == Some(&Value::Bool(false)) {
        return content.to_vec();
    }
    // Both axes must be numbers.
    let position = attribute("focalPoint")
        .filter(|point| {
            ["x", "y"].iter().all(|axis| {
                point
                    .get_str(axis)
                    .is_some_and(|value| *value != Value::Null && value.is_numeric())
            })
        })
        .map(focal_position);
    // The global post, which a post template sets.
    let thumbnail = post_thumbnail_id(context.site, context.post_id);
    let image = if !(truthy("hasParallax") || truthy("isRepeated")) {
        let mut attr: Vec<(&str, Vec<u8>)> = vec![
            ("class", b"wp-block-cover__image-background".to_vec()),
            ("data-object-fit", b"cover".to_vec()),
        ];
        if let Some(position) = &position {
            attr.push(("data-object-position", position.clone().into_bytes()));
            attr.push(("style", format!("object-position:{position};").into_bytes()));
        }
        let size = text("sizeSlug").unwrap_or_else(|| b"post-thumbnail".to_vec());
        let size = String::from_utf8_lossy(&size);
        wp_get_attachment_image(
            context.site,
            &context.loading,
            thumbnail,
            &size,
            &attr,
            &ImageOptions {
                post_thumbnail: true,
                ..ImageOptions::default()
            },
        )
    } else {
        let size = text("sizeSlug").unwrap_or_else(|| b"full".to_vec());
        let Some((url, _, _)) =
            image_downsize(context.site, thumbnail, &String::from_utf8_lossy(&size))
        else {
            return content.to_vec();
        };
        let mut tags = TagProcessor::new(b"<div></div>");
        tags.next_tag(None, None);
        let alt = attachment_alt(context.site, thumbnail);
        if !hyscribe_phpser::is_empty_string(&alt) {
            tags.set_attribute(b"role", b"img");
            tags.set_attribute(b"aria-label", &alt);
        }
        tags.add_class(b"wp-block-cover__image-background");
        tags.add_class(format!("wp-image-{thumbnail}").as_bytes());
        for flag in ["hasParallax", "isRepeated"] {
            if truthy(flag) {
                tags.add_class(if flag == "hasParallax" {
                    b"has-parallax"
                } else {
                    b"is-repeated"
                });
            }
        }
        let style = format!(
            "background-position:{};background-image:url({});",
            position.as_deref().unwrap_or("50% 50%"),
            String::from_utf8_lossy(&esc_url(&url))
        );
        tags.set_attribute(b"style", style.as_bytes());
        tags.get_updated_html().to_vec()
    };
    match inner_container(content) {
        Some(at) => [
            content.get(..at).unwrap_or_default(),
            &image,
            content.get(at..).unwrap_or_default(),
        ]
        .concat(),
        None => content.to_vec(),
    }
}

/// The embedded video background: the `<figure class="wp-block-embed">`
/// the editor saved, replaced with the oEmbed provider's iframe, its source
/// given the parameters of a muted background video.
fn embed_background(context: &Context<'_>, content: &[u8], url: &[u8]) -> Vec<u8> {
    let Some(oembed) = oembed_html(context.site, url, &context.oembeds) else {
        return content.to_vec();
    };
    let mut tags = TagProcessor::new(&oembed);
    let source = tags
        .next_tag(Some(b"IFRAME"), None)
        .then(|| tags.get_attribute(b"src"))
        .flatten();
    let Some(Attribute::Value(source)) = source.filter(|s| *s != Attribute::Value(Vec::new()))
    else {
        return content.to_vec();
    };
    let (iframe_src, reduced_motion_src) = background_sources(&source);
    let context_json = Value::Array(vec![
        (
            Key::String(b"src".to_vec()),
            Value::String(iframe_src.clone()),
        ),
        (
            Key::String(b"reducedMotionSrc".to_vec()),
            reduced_motion_src.map_or(Value::Null, Value::String),
        ),
    ]);
    let json = json_encode(&context_json).unwrap_or_default();
    let iframe = [
        &b"<div class=\"wp-block-cover__video-background wp-block-cover__embed-background\" data-wp-interactive=\"core/cover\" data-wp-context='"[..],
        esc_attr(&json).as_bytes(),
        b"'><iframe src=\"",
        &esc_url(&iframe_src),
        b"\" data-wp-bind--src=\"state.videoSrc\" title=\"Background video\" frameborder=\"0\" allow=\"autoplay; fullscreen\"></iframe></div>",
    ]
    .concat();
    let mut figure = TagProcessor::new(content);
    let found = figure.next_tag(Some(b"FIGURE"), Some(b"wp-block-embed"));
    match embed_figure(content).filter(|_| found) {
        Some((start, end)) => [
            content.get(..start).unwrap_or_default(),
            &iframe,
            content.get(end..).unwrap_or_default(),
        ]
        .concat(),
        None => content.to_vec(),
    }
}

/// The iframe's source with the background video parameters of its
/// provider, and the same without the ones that start playing, which a
/// visitor who prefers reduced motion gets; the second is `None` for a
/// source with no host, which keeps its own.
fn background_sources(source: &[u8]) -> (Vec<u8>, Option<Vec<u8>>) {
    let lower = source.to_ascii_lowercase();
    let has = |needle: &[u8]| find(&lower, 0, needle).is_some();
    let provider = if has(b"youtube.com") || has(b"youtu.be") {
        "youtube"
    } else if has(b"vimeo.com") {
        "vimeo"
    } else if has(b"videopress.com") {
        "videopress"
    } else if has(b"wordpress.tv") {
        "wordpress-tv"
    } else {
        ""
    };
    let Some(parts) = wp_parse_url(source).filter(|parts| parts.host.is_some()) else {
        return (source.to_vec(), None);
    };
    let host = parts.host.clone().unwrap_or_default();
    let mut query = parts.query.as_deref().map_or_else(Vec::new, |query| {
        parse_str(query).as_array().unwrap_or_default().to_vec()
    });
    let mut autoplay: Vec<(Key, Value)> = Vec::new();
    let one = || Value::String(b"1".to_vec());
    let zero = || Value::String(b"0".to_vec());
    match provider {
        "youtube" => {
            for (name, value) in [
                ("mute", one()),
                ("loop", one()),
                ("controls", zero()),
                ("modestbranding", one()),
                ("playsinline", one()),
            ] {
                put(&mut query, name, value);
            }
            // The loop needs the playlist parameter.
            let path = parts.path.clone().unwrap_or_default();
            let video = path.rsplit(|b| *b == b'/').next().unwrap_or_default();
            if !video.is_empty() && video != b"0" {
                put(&mut query, "playlist", Value::String(video.to_vec()));
            }
            put(&mut autoplay, "autoplay", one());
        }
        "vimeo" => {
            for (name, value) in [
                ("muted", one()),
                ("loop", one()),
                ("controls", zero()),
                ("transparent", zero()),
            ] {
                put(&mut query, name, value);
            }
            // Its background mode always autoplays.
            put(&mut autoplay, "autoplay", one());
            put(&mut autoplay, "background", one());
        }
        "videopress" | "wordpress-tv" => {
            put(&mut query, "loop", one());
            put(&mut query, "muted", one());
            put(&mut autoplay, "autoplay", one());
        }
        _ => {}
    }
    let mut base = [
        parts.scheme.clone().unwrap_or_default(),
        b"://".to_vec(),
        host,
    ]
    .concat();
    if let Some(path) = &parts.path {
        base.extend_from_slice(path);
    }
    let with_query = |base: &[u8], query: &[(Key, Value)]| {
        if query.is_empty() {
            base.to_vec()
        } else {
            [base, b"?", &http_build_query(query, b"")].concat()
        }
    };
    let reduced = with_query(&base, &query);
    let playing = if autoplay.is_empty() {
        reduced.clone()
    } else {
        with_query(&base, &array_merge(query, autoplay))
    };
    (playing, Some(reduced))
}

/// `http_build_query( $data )`: names and values URL encoded, nested arrays
/// as `name[key]`.
fn http_build_query(data: &[(Key, Value)], parent: &[u8]) -> Vec<u8> {
    let mut parts: Vec<Vec<u8>> = Vec::new();
    for (key, value) in data {
        let name = urlencode(&key.to_php_string());
        let name = if parent.is_empty() {
            name
        } else {
            [parent, b"%5B", &name, b"%5D"].concat()
        };
        match value {
            Value::Array(children) if !children.is_empty() => {
                parts.push(http_build_query(children, &name));
            }
            Value::Array(_) | Value::Null => {}
            value => parts.push([&name[..], b"=", &urlencode(&value.to_php_string())].concat()),
        }
    }
    parts.join(&b'&')
}

/// `/<figure\s+[^>]*\bwp-block-embed\b[^>]*>.*?<\/figure>/is`: where the first
/// match starts and ends.
fn embed_figure(content: &[u8]) -> Option<(usize, usize)> {
    Figures::new(content, b"wp-block-embed", true).next()
}

/// The view module of a cover with a video background.
pub(super) const VIEW_MODULE: &str = "@wordpress/block-library/cover/view";

/// The `<video>` of the cover's background with the directives that stop
/// it, `callbacks.stopBackgroundVideo`.
fn stop_background_video(content: &[u8]) -> Vec<u8> {
    let mut tags = TagProcessor::new(content);
    if !tags.next_tag(Some(b"VIDEO"), Some(b"wp-block-cover__video-background")) {
        return content.to_vec();
    }
    tags.set_attribute(b"data-wp-interactive", b"core/cover");
    tags.set_attribute(b"data-wp-init", b"callbacks.stopBackgroundVideo");
    tags.get_updated_html().to_vec()
}

/// `/<div\b[^>]+wp-block-cover__inner-container[\s|"][^>]*>/U`: where the
/// first such tag starts, in one pass: the earliest `<div` since the last
/// `>` is the one a match starts at.
fn inner_container(content: &[u8]) -> Option<usize> {
    const CLASS: &[u8] = b"wp-block-cover__inner-container";
    // A match ends at a `>`, and neither the class nor the byte after it is
    // one, so the scan can stop at the last.
    let last_close = content.iter().rposition(|b| *b == b'>')?;
    let mut opener = None;
    for (at, byte) in content.iter().enumerate().take(last_close) {
        let rest = content.get(at..).unwrap_or_default();
        if *byte == b'>' {
            opener = None;
        } else if opener.is_none()
            && rest.starts_with(b"<div")
            && !content.get(at + 4).copied().is_some_and(is_word)
        {
            opener = Some(at);
        }
        // `\b` keeps the class from following `<div` at once, so `[^>]+`
        // holds.
        let after = content.get(at + CLASS.len()).copied();
        let ends = after.is_some_and(|b| is_pcre_space(b) || matches!(b, b'|' | b'"'));
        if opener.is_some() && rest.starts_with(CLASS) && ends {
            return opener;
        }
    }
    None
}

#[cfg(test)]
mod tests;
