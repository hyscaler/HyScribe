// SPDX-License-Identifier: AGPL-3.0-or-later

//! The image block's lightbox: `block_core_image_get_lightbox_settings()`,
//! the `render_block_core/image` filter `block_core_image_render_lightbox()`
//! that WordPress adds at priority 15 while an image has the lightbox on,
//! its footer overlay `block_core_image_print_lightbox_overlay()`, and the
//! gallery's lightbox navigation labels.

use std::sync::atomic::{AtomicU64, Ordering};

use hyscribe_html::{Attribute, TagProcessor};
use hyscribe_kses::esc_attr;
use hyscribe_phpser::{Key, Value, isset, json_encode, lookup};

use crate::attachment::{self, Size};
use crate::blocks::Block;
use crate::core_blocks::{merged, prepared};
use crate::pages::named;
use crate::template::Renderer;

/// The module the lightbox enqueues.
const VIEW_MODULE: &str = "@wordpress/block-library/image/view";

/// The overlay's markup, with `{$name}` where PHP's heredoc interpolates.
const OVERLAY: &str = include_str!("lightbox/overlay.html");

const CLOSE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="20" height="20" aria-hidden="true" focusable="false"><path d="m13.06 12 6.47-6.47-1.06-1.06L12 10.94 5.53 4.47 4.47 5.53 10.94 12l-6.47 6.47 1.06 1.06L12 13.06l6.47 6.47 1.06-1.06L13.06 12Z"></path></svg>"#;
const PREV_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="28" height="28" aria-hidden="true" focusable="false"><path d="M14.6 7l-1.2-1L8 12l5.4 6 1.2-1-4.6-5z"></path></svg>"#;
const NEXT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="28" height="28" aria-hidden="true" focusable="false"><path d="M10.6 6L9.4 7l4.6 5-4.6 5 1.2 1 5.4-6z"></path></svg>"#;

/// The button added after the image.
const BUTTON: &str = "<button\n\t\t\tclass=\"lightbox-trigger\"\n\t\t\ttype=\"button\"\n\t\t\taria-haspopup=\"dialog\"\n\t\t\tdata-wp-bind--aria-label=\"state.thisImage.triggerButtonAriaLabel\"\n\t\t\tdata-wp-init=\"callbacks.initTriggerButton\"\n\t\t\tdata-wp-on--click=\"actions.showLightbox\"\n\t\t\tdata-wp-style--right=\"state.thisImage.buttonRight\"\n\t\t\tdata-wp-style--top=\"state.thisImage.buttonTop\"\n\t\t>\n\t\t\t<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"12\" height=\"12\" fill=\"none\" viewBox=\"0 0 12 12\">\n\t\t\t\t<path fill=\"#fff\" d=\"M2 0a2 2 0 0 0-2 2v2h1.5V2a.5.5 0 0 1 .5-.5h2V0H2Zm2 10.5H2a.5.5 0 0 1-.5-.5V8H0v2a2 2 0 0 0 2 2h2v-1.5ZM8 12v-1.5h2a.5.5 0 0 0 .5-.5V8H12v2a2 2 0 0 1-2 2H8Zm2-12a2 2 0 0 1 2 2v2h-1.5V2a.5.5 0 0 0-.5-.5H8V0h2Z\" />\n\t\t\t</svg>\n\t\t</button>";

/// The directives the image gets, in the order PHP sets them.
const IMAGE_DIRECTIVES: [(&str, &str); 9] = [
    ("data-wp-init", "callbacks.setButtonStyles"),
    ("data-wp-on--load", "callbacks.setButtonStyles"),
    ("data-wp-on-window--resize", "callbacks.setButtonStyles"),
    ("data-wp-on--pointerenter", "actions.preloadImageWithDelay"),
    ("data-wp-on--pointerdown", "actions.preloadImage"),
    ("data-wp-on--pointerleave", "actions.cancelPreload"),
    ("data-wp-on--click", "actions.showLightbox"),
    ("data-wp-class--hide", "state.isContentHidden"),
    ("data-wp-class--show", "state.isContentVisible"),
];

/// What the gallery block gives its images: its `galleryId` and the
/// `navigationButtonType` its attributes provide.
#[derive(Clone, Debug)]
pub(crate) struct GalleryContext {
    pub(crate) id: Vec<u8>,
    pub(crate) button_type: Option<Value>,
}

/// `uniqid()`: the time in seconds and microseconds, in 13 hex digits, never
/// the same twice.
pub(crate) fn uniqid() -> Vec<u8> {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_micros()).unwrap_or(u64::MAX)
        });
    // A call in the same microsecond waits for the next, as PHP's `usleep( 1 )` does.
    let micros = LAST
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |last| {
            Some(now.max(last + 1))
        })
        .map_or(now, |last| now.max(last + 1));
    format!("{:08x}{:05x}", micros / 1_000_000, micros % 1_000_000).into_bytes()
}

/// `$attribute` of a tag as PHP's `get_attribute()` returns it.
fn attribute_value(attribute: Option<Attribute>) -> Value {
    match attribute {
        Some(Attribute::Value(value)) => Value::String(value),
        Some(Attribute::True) => Value::Bool(true),
        None => Value::Null,
    }
}

/// `block_core_image_get_lightbox_settings()`: the block's own `lightbox`
/// attribute, else the global settings for the image block. PHP's check of a
/// top level `lightbox` is never reached: theme.json drops a setting outside
/// the blocks that have it (checked against PHP 7.2).
fn settings(theme: &crate::theme::Theme, parsed: &[(Key, Value)]) -> Option<Value> {
    let own = lookup(parsed, "lightbox").filter(|value| isset(Some(value)));
    own.or_else(|| theme.global.setting(&["blocks", "core/image", "lightbox"]))
        .cloned()
}

/// Whether `render_block_core_image()` leaves the lightbox filter added:
/// the lightbox is on and the image is not linked.
pub(crate) fn enabled(
    theme: &crate::theme::Theme,
    parsed: &[(Key, Value)],
    computed: &[(Key, Value)],
) -> bool {
    let attributes = merged(prepared("core/image", parsed), computed);
    let linked = attributes
        .get_str("linkDestination")
        .filter(|link| **link != Value::Null);
    let unlinked = linked.is_none_or(|link| *link == Value::String(b"none".to_vec()));
    unlinked
        && settings(theme, parsed)
            .and_then(|settings| settings.get_str("enabled").cloned())
            .is_some_and(|enabled| enabled == Value::Bool(true))
}

/// `$text` with each `{$name}` replaced from `values`, once, left to right.
fn fill(text: &str, values: &[(&str, &str)]) -> Vec<u8> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("{$") {
        out.push_str(rest.get(..start).unwrap_or_default());
        let after = rest.get(start + 2..).unwrap_or_default();
        let found = values.iter().find(|(name, _)| {
            after
                .strip_prefix(name)
                .is_some_and(|tail| tail.starts_with('}'))
        });
        match found {
            Some((name, value)) => {
                out.push_str(value);
                rest = after.get(name.len() + 1..).unwrap_or_default();
            }
            None => {
                out.push_str("{$");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out.into_bytes()
}

impl Renderer<'_> {
    /// What `render_block_core_image()` leaves of the lightbox when it
    /// rendered `html`: the filter added or removed, and the view module
    /// enqueued. A callback that returned nothing leaves both as they were.
    pub(crate) fn image_rendered(
        &mut self,
        parsed: &[(Key, Value)],
        computed: &[(Key, Value)],
        html: &[u8],
    ) {
        if html.is_empty() {
            return;
        }
        self.lightbox = enabled(self.context.theme, parsed, computed);
        if self.lightbox {
            self.assets.enqueue_module(VIEW_MODULE);
        }
    }

    /// `block_core_image_render_lightbox()`, the image block's
    /// `render_block_core/image` filter at priority 15.
    pub(crate) fn lightbox(&mut self, block: &Block, html: Vec<u8>) -> Vec<u8> {
        let mut tags = TagProcessor::new(&html);
        if tags.next_tag(Some(b"figure"), None) {
            tags.set_bookmark(b"figure");
        }
        if !tags.next_tag(Some(b"img"), None) {
            return html;
        }
        let alt = attribute_value(tags.get_attribute(b"alt"));
        let mut uploaded_src = attribute_value(tags.get_attribute(b"src"));
        let img_class_names = attribute_value(tags.get_attribute(b"class"));
        let img_styles = attribute_value(tags.get_attribute(b"style"));
        let none = || Value::String(b"none".to_vec());
        let (mut img_width, mut img_height, mut srcset) = (none(), none(), Value::Bool(false));
        let text = |text: &str| Value::String(text.as_bytes().to_vec());
        self.assets.interactivity_config(
            "core/image",
            named(vec![
                ("defaultAriaLabel", text("Enlarged image")),
                ("closeButtonText", text("Close")),
                ("prevButtonText", text("Previous")),
                ("nextButtonText", text("Next")),
            ]),
        );
        let custom_aria_label = (!alt.is_empty()).then(|| {
            let label = [b"Enlarged image: ".to_vec(), alt.to_php_string()].concat();
            Value::String(label)
        });
        let parsed = block.attrs.as_deref().unwrap_or_default();
        if let Some(id) = lookup(parsed, "id").filter(|id| isset(Some(id))) {
            let id = u64::try_from(id.to_int()).unwrap_or_default();
            let site = self.context.site;
            let attachment = site.post(id).filter(|post| post.post_type == "attachment");
            uploaded_src = attachment
                .and_then(|_| attachment::attachment_url(site, id))
                .map_or(Value::Bool(false), Value::String);
            let meta = attachment::metadata(site, id).unwrap_or_default();
            let given = |name: &str| meta.get_str(name).filter(|value| **value != Value::Null);
            let (width, height) = (given("width"), given("height"));
            let size = if let (Some(width), Some(height)) = (width, height)
                && !width.is_empty()
                && !height.is_empty()
            {
                Size::from_sides(width, height)
            } else {
                Size::Named("large")
            };
            srcset = attachment::srcset_of(site, id, size)
                .map_or(Value::Bool(false), |set| Value::String(set.into_bytes()));
            img_width = width.cloned().unwrap_or_else(none);
            img_height = height.cloned().unwrap_or_else(none);
        }
        // Without a figure the seek fails and the image's own are read.
        tags.seek(b"figure");
        let figure_class_names = attribute_value(tags.get_attribute(b"class"));
        let figure_styles = attribute_value(tags.get_attribute(b"style"));
        let image_id = uniqid();
        let gallery = self.gallery.clone();
        let scale = lookup(parsed, "scale")
            .filter(|scale| isset(Some(scale)))
            .cloned()
            .unwrap_or(Value::Bool(false));
        let metadata = named(vec![
            ("uploadedSrc", uploaded_src),
            ("lightboxSrcset", srcset),
            ("figureClassNames", figure_class_names),
            ("figureStyles", figure_styles),
            ("imgClassNames", img_class_names),
            ("imgStyles", img_styles),
            ("targetWidth", img_width),
            ("targetHeight", img_height),
            ("scaleAttr", scale),
            ("alt", alt),
            (
                "galleryId",
                gallery
                    .as_ref()
                    .map_or(Value::Null, |g| Value::String(g.id.clone())),
            ),
            ("customAriaLabel", custom_aria_label.unwrap_or(Value::Null)),
            (
                "navigationButtonType",
                gallery
                    .and_then(|g| g.button_type)
                    .filter(|kind| isset(Some(kind)))
                    .unwrap_or_else(|| text("icon")),
            ),
            ("triggerButtonAriaLabel", text("Enlarge")),
        ]);
        let one = vec![(Key::String(image_id.clone()), Value::Array(metadata))];
        self.assets
            .interactivity_state("core/image", named(vec![("metadata", Value::Array(one))]));
        tags.add_class(b"wp-lightbox-container");
        tags.set_attribute(b"data-wp-interactive", b"core/image");
        let context = Value::Array(named(vec![("imageId", Value::String(image_id.clone()))]));
        tags.set_attribute(
            b"data-wp-context",
            &json_encode(&context).unwrap_or_default(),
        );
        tags.set_attribute(b"data-wp-key", &image_id);
        tags.next_tag(Some(b"img"), None);
        for (name, value) in IMAGE_DIRECTIVES {
            tags.set_attribute(name.as_bytes(), value.as_bytes());
        }
        let body = tags.get_updated_html().to_vec();
        let mut button = TagProcessor::new(&body);
        // The image is in the body: the first search found it.
        button.next_tag(Some(b"img"), None);
        let end = button.parsed_up_to();
        button.replace_range(end, end, BUTTON.as_bytes());
        let body = button.get_updated_html().to_vec();
        let (theme, themed) = (self.context.theme, !self.without_theme_json);
        self.assets.add_overlay(|| overlay(theme, themed));
        body
    }

    /// The gallery's lightbox navigation: the images this gallery's
    /// lightboxes put in the state are told where they are in it.
    pub(crate) fn gallery_lightbox(&mut self, html: Vec<u8>, gallery_id: &[u8]) -> Vec<u8> {
        let ours = |metadata: &Value| {
            metadata.get_str("galleryId") == Some(&Value::String(gallery_id.to_vec()))
        };
        let images = self.image_metadata();
        let total = images.iter().filter(|(_, metadata)| ours(metadata)).count();
        if total == 0 {
            return html;
        }
        let mut tags = TagProcessor::new(&html);
        tags.next_tag(None, None);
        tags.set_attribute(b"data-wp-interactive", b"core/gallery");
        let context = Value::Array(named(vec![(
            "galleryId",
            Value::String(gallery_id.to_vec()),
        )]));
        tags.set_attribute(
            b"data-wp-context",
            &json_encode(&context).unwrap_or_default(),
        );
        let mut index = 0;
        while tags.next_tag(Some(b"figure"), None) {
            let key = match tags.get_attribute(b"data-wp-key") {
                Some(Attribute::Value(key)) if !key.is_empty() && key != b"0" => key,
                _ => continue,
            };
            // The state as it is now: an earlier figure may be its own.
            let alt = self
                .image_metadata()
                .into_iter()
                .find(|(id, _)| *id == key)
                .map(|(_, metadata)| metadata.get_str("alt").cloned().unwrap_or(Value::Null));
            let Some(alt) = alt else { continue };
            let (position, label) = (
                index + 1,
                if alt.is_empty() {
                    Vec::new()
                } else {
                    alt.to_php_string()
                },
            );
            let aria = if alt.is_empty() {
                format!("Enlarged image {position} of {total}").into_bytes()
            } else {
                [
                    format!("Enlarged image {position} of {total}: ").into_bytes(),
                    label,
                ]
                .concat()
            };
            let entry = named(vec![
                ("customAriaLabel", Value::String(aria)),
                (
                    "triggerButtonAriaLabel",
                    Value::String(format!("Enlarge {position} of {total}").into_bytes()),
                ),
                ("order", Value::Int(index)),
            ]);
            let one = vec![(Key::String(key), Value::Array(entry))];
            self.assets
                .interactivity_state("core/image", named(vec![("metadata", Value::Array(one))]));
            index += 1;
        }
        tags.get_updated_html().to_vec()
    }

    /// `wp_interactivity_state( 'core/image' )['metadata']`: each image's
    /// ID and what its lightbox keeps.
    fn image_metadata(&self) -> Vec<(Vec<u8>, Value)> {
        let state = lookup(&self.assets.state, "core/image");
        state
            .and_then(|state| state.get_str("metadata"))
            .and_then(Value::as_array)
            .unwrap_or_default()
            .iter()
            .map(|(key, value)| (key.to_php_string(), value.clone()))
            .collect()
    }
}

/// `block_core_image_print_lightbox_overlay()`: the dialog, with the close
/// button and the scrim in the theme's colours when it has a `theme.json`.
fn overlay(theme: &crate::theme::Theme, has_theme_json: bool) -> Vec<u8> {
    let (mut background, mut close) = ("#fff".to_owned(), "#000".to_owned());
    if let Some(color) = theme.global.style(&["color"]).filter(|_| has_theme_json) {
        let given = |name: &str| {
            color
                .get_str(name)
                .filter(|value| !value.is_empty())
                .map(|value| esc_attr(&value.to_php_string()))
        };
        background = given("background").unwrap_or(background);
        close = given("text").unwrap_or(close);
    }
    let dialog = esc_attr(b"Enlarged images");
    let (close_text, prev_text, next_text) =
        (esc_attr(b"Close"), esc_attr(b"Previous"), esc_attr(b"Next"));
    let values = [
        ("dialog_label", dialog.as_str()),
        ("close_button_text", close_text.as_str()),
        ("prev_button_text", prev_text.as_str()),
        ("next_button_text", next_text.as_str()),
        ("close_button_icon", CLOSE_ICON),
        ("prev_button_icon", PREV_ICON),
        ("next_button_icon", NEXT_ICON),
        ("background_color", background.as_str()),
        ("close_button_color", close.as_str()),
    ];
    fill(OVERLAY.trim_end_matches('\n'), &values)
}

#[cfg(test)]
pub(crate) mod tests;
