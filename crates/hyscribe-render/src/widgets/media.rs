// SPDX-License-Identifier: AGPL-3.0-or-later

//! The media widgets, over `WP_Widget_Media::widget()`: the image and
//! gallery widgets.
//!
//! A stored instance is unserialized as it was saved, so its values can be
//! of any type. Where PHP would compare a width or height loosely or
//! multiply it, a value that is not an integer or a numeric string is read
//! through `(int)` here, and a float is truncated; where PHP throws a
//! `TypeError` (an array, or a string that is no number, multiplied in
//! view; an array caption), the image renders without the high priority
//! check and the array as `Array`. In the gallery, an array `itemtag`,
//! `icontag` or `captiontag`, which `tag_escape()` refuses with a
//! `TypeError`, falls back to `dl`, `dt` or `dd`, and an image's height and
//! width are compared as `(float)` for its orientation, where PHP compares
//! strings that are no numbers as strings.

use hyscribe_kses::{esc_attr, esc_html, esc_url};
use hyscribe_model::{Post, hooks};
use hyscribe_phpser::{Key, Value, absint, is_empty_string, php_trim, wp_parse_id_list};

use super::{Args, display_args, text_value, title_filter, titled, widget_object, with_defaults};
use crate::attachment::{
    ImageOptions, Size, attachment_image, attachment_is_image, attachment_url, metadata,
};
use crate::media::{Filter, Given, Loading};
use crate::shortcodes::{given, set_att};
use crate::site::Site;
use crate::template::Renderer;

/// `get_intermediate_image_sizes()` without the sizes a theme or an
/// extension adds: core's, and the two it adds with `add_image_size()`.
pub const IMAGE_SIZES: [&str; 6] = [
    "thumbnail",
    "medium",
    "medium_large",
    "large",
    "1536x1536",
    "2048x2048",
];

/// The schema keys of a media widget, each with its default, in order: the
/// video widget's for any base not of the other three.
pub fn media_schema(base: &str) -> &'static [(&'static str, &'static str)] {
    const SOURCE: [(&str, &str); 3] = [("attachment_id", "0"), ("url", ""), ("title", "")];
    match base {
        "media_audio" => &[
            ("preload", "none"),
            ("loop", ""),
            ("mp3", ""),
            ("ogg", ""),
            ("flac", ""),
            ("m4a", ""),
            ("wav", ""),
            SOURCE[0],
            SOURCE[1],
            SOURCE[2],
        ],
        "media_image" => &[
            ("size", "medium"),
            ("width", "0"),
            ("height", "0"),
            ("caption", ""),
            ("alt", ""),
            ("link_type", "custom"),
            ("link_url", ""),
            ("image_classes", ""),
            ("link_classes", ""),
            ("link_rel", ""),
            ("link_target_blank", ""),
            ("image_title", ""),
            SOURCE[0],
            SOURCE[1],
            SOURCE[2],
        ],
        "media_gallery" => &[
            ("title", ""),
            ("ids", ""),
            ("columns", "3"),
            ("size", "thumbnail"),
            ("link_type", "post"),
            ("orderby_random", ""),
        ],
        _ => &[
            ("preload", "metadata"),
            ("loop", ""),
            ("content", ""),
            ("mp4", ""),
            ("m4v", ""),
            ("webm", ""),
            ("ogv", ""),
            ("flv", ""),
            SOURCE[0],
            SOURCE[1],
            SOURCE[2],
        ],
    }
}

fn media_defaults(base: &str, instance: &Value) -> Value {
    let defaults = media_schema(base).iter().map(|&(name, default)| {
        let value = match name {
            "width" | "height" | "attachment_id" => Value::Int(0),
            "columns" => Value::Int(3),
            "link_target_blank" | "orderby_random" => Value::Bool(false),
            _ => text_value(default),
        };
        (name, value)
    });
    with_defaults(defaults.collect(), instance)
}

/// PHP checks the selection and prints the title before filtering the media.
fn media_start(
    args: &Args,
    instance: &Value,
    number: &[u8],
    base: &str,
    name: &str,
    hook: &str,
) -> (Vec<u8>, Option<Value>) {
    let title = instance
        .get_str("title")
        .map(Value::to_php_string)
        .unwrap_or_default();
    let title = title_filter(title, || {
        vec![media_defaults(base, instance), text_value(base)]
    });
    let mut out = args.before_widget.clone();
    out.extend(titled(args, &title));
    let filtered = hooks::has_filter(hook).then(|| {
        let id = [base.as_bytes(), b"-", number].concat();
        let display = display_args(args, (number != b"-1").then_some((&id, name)));
        hooks::apply_filters(
            hook,
            media_defaults(base, instance),
            &[&display, &widget_object(base, number)],
        )
    });
    (out, filtered)
}

impl Renderer<'_> {
    /// `WP_Widget_Media_Image::widget()`: nothing without an attachment or
    /// a URL; the wrapper and title alone for an attachment that is no
    /// image and no URL; else the title and the image, linked and
    /// captioned as the instance asks.
    pub(super) fn media_image_widget(
        &mut self,
        number: &[u8],
        args: &Args,
        instance: &Value,
    ) -> Vec<u8> {
        let site = self.context.site;
        let attachment = |instance: &Value| {
            instance
                .get_str("attachment_id")
                .and_then(|id| attachment_post(site, id))
        };
        let stored = attachment(instance);
        if stored.is_none() && !super::checked(instance, "url") {
            return Vec::new();
        }
        let (mut out, filtered) = media_start(
            args,
            instance,
            number,
            "media_image",
            "Image",
            "widget_media_image_instance",
        );
        let attachment = filtered.as_ref().map_or(stored, attachment);
        let instance = filtered.as_ref().unwrap_or(instance);
        let field = |name: &str, default: Value| instance.get_str(name).cloned().unwrap_or(default);
        let text = |name: &str| field(name, Value::String(Vec::new()));
        let url = text("url");
        let image = attachment.filter(|post| attachment_is_image(site, post));
        let (width, height) = (
            field("width", Value::Int(0)),
            field("height", Value::Int(0)),
        );
        let caption;
        let caption_width;
        let mut html = if let Some(post) = &image {
            caption = match instance.get_str("caption") {
                None => Value::String(Vec::new()),
                Some(Value::Null) => Value::String(post.excerpt.clone()),
                Some(given) if is_empty_string(php_trim(&given.to_php_string())) => {
                    Value::String(Vec::new())
                }
                Some(given) => given.clone(),
            };
            let size = field("size", Value::String(b"medium".to_vec()));
            // `in_array( $size, ..., true )`: `custom` is not listed.
            let added = site.added_image_sizes();
            let named = match &size {
                Value::String(name) => IMAGE_SIZES
                    .into_iter()
                    .chain(["full"])
                    .chain(added.iter().map(|added| added.name.as_str()))
                    .find(|known| known.as_bytes() == name.as_slice()),
                _ => None,
            };
            let (size, class) = if let Some(name) = named {
                caption_width = size_from_meta(site, post.id, name);
                (Size::Named(name), name.as_bytes().to_vec())
            } else {
                caption_width = width.to_int();
                let class = [width.to_php_string(), b"x".to_vec(), height.to_php_string()].concat();
                (Size::from_sides(&width, &height), class)
            };
            let mut classes = [b"image wp-image-", post.id.to_string().as_bytes(), b" "].concat();
            classes.extend(text("image_classes").to_php_string());
            for prefix in [&b" attachment-"[..], b" size-"] {
                classes.extend_from_slice(prefix);
                classes.extend_from_slice(&class);
            }
            let mut attr = vec![
                ("class", classes),
                ("style", b"max-width: 100%; height: auto;".to_vec()),
            ];
            let title = text("image_title");
            if !title.is_empty() {
                attr.push(("title", title.to_php_string()));
            }
            let alt = text("alt");
            if !alt.is_empty() {
                attr.push(("alt", alt.to_php_string()));
            }
            attachment_image(
                site,
                &self.context.loading,
                post.id,
                size,
                &attr,
                &ImageOptions::default(),
            )
        } else {
            if url.is_empty() {
                out.extend_from_slice(&args.after_widget);
                return out;
            }
            caption = text("caption");
            caption_width = width.to_int();
            url_image(
                &self.context.loading,
                &url,
                &text("alt"),
                &text("image_classes"),
                &width,
                &height,
            )
        };
        let link_type = field("link_type", Value::String(b"custom".to_vec()));
        let link_type = match &link_type {
            Value::String(kind) => kind.as_slice(),
            _ => b"",
        };
        let link_url = text("link_url");
        let href = match (link_type, &image) {
            (b"file", Some(post)) => attachment_url(site, post.id).unwrap_or_default(),
            (b"file", None) => url.to_php_string(),
            (b"post", Some(post)) => self.context.permalink(post),
            (b"custom", _) if !link_url.is_empty() => link_url.to_php_string(),
            _ => Vec::new(),
        };
        if !is_empty_string(&href) {
            let mut link = [b"<a href=\"", &esc_url(&href)[..], b"\""].concat();
            for (name, attribute) in [("link_classes", "class"), ("link_rel", "rel")] {
                let value = text(name);
                if !value.is_empty() {
                    link.extend(format!(" {attribute}=\"").into_bytes());
                    link.extend(esc_attr(&value.to_php_string()).into_bytes());
                    link.push(b'"');
                }
            }
            if !text("link_target_blank").is_empty() {
                link.extend_from_slice(b" target=\"_blank\"");
            }
            link.push(b'>');
            link.extend(html);
            link.extend_from_slice(b"</a>");
            html = link;
        }
        if !caption.is_empty() {
            let attr = [("width", Value::Int(caption_width)), ("caption", caption)]
                .map(|(name, value)| (Key::String(name.as_bytes().to_vec()), value));
            html = self.img_caption_shortcode(&attr, Some(&html));
        }
        out.extend(html);
        out.extend_from_slice(&args.after_widget);
        out
    }

    /// `WP_Widget_Media_Gallery::widget()`: nothing unless `ids` lists
    /// attachments only (ID 0 is the global post, which `get_post_type( 0 )`
    /// reads), else the title and `gallery_shortcode()` of the instance,
    /// linked as `link_type` asks and in random order for `orderby_random`.
    pub(super) fn media_gallery_widget(
        &mut self,
        number: &[u8],
        args: &Args,
        instance: &Value,
    ) -> Vec<u8> {
        let site = self.context.site;
        let valid = |id: u64| {
            match id {
                0 => self.context.global_post(),
                id => site.post(id),
            }
            .is_some_and(|post| post.post_type == "attachment")
        };
        let Some(ids) = instance.get_str("ids").filter(|ids| !ids.is_empty()) else {
            return Vec::new();
        };
        if !wp_parse_id_list(ids).into_iter().all(valid) {
            return Vec::new();
        }
        let (mut out, filtered) = media_start(
            args,
            instance,
            number,
            "media_gallery",
            "Gallery",
            "widget_media_gallery_instance",
        );
        let allowed = filtered.as_ref().is_none_or(|answer| {
            let ids = answer
                .get_str("ids")
                .map(wp_parse_id_list)
                .unwrap_or_default();
            !ids.is_empty() && ids.len() <= 100 && ids.into_iter().all(valid)
        });
        if allowed {
            out.extend(
                self.gallery_shortcode(gallery_attributes(filtered.as_ref().unwrap_or(instance))),
            );
        }
        out.extend_from_slice(&args.after_widget);
        out
    }

    /// `wp_get_attachment_link( $id, $size, $permalink, false, false, $attr )`
    /// with `size` none when it is empty or `none`: the image, else the
    /// title, else the file's name, linked to the file or the attachment's
    /// page; `Missing Attachment` when it has no URL.
    pub(crate) fn attachment_link(
        &self,
        attachment: &Post,
        size: Option<Size<'_>>,
        permalink: bool,
        attr: &[(&str, Vec<u8>)],
    ) -> Vec<u8> {
        let site = self.context.site;
        let Some(url) = attachment_url(site, attachment.id) else {
            return b"Missing Attachment".to_vec();
        };
        let url = if permalink {
            self.context.permalink(attachment)
        } else {
            url
        };
        let text = self.attachment_link_text(attachment, None, size, attr);
        [b"<a href='", &esc_url(&url)[..], b"'>", &text, b"</a>"].concat()
    }

    /// What `wp_get_attachment_link()` links: the `text` given, else the
    /// image; a blank one gives way to the title, then to the file's name.
    pub(crate) fn attachment_link_text(
        &self,
        attachment: &Post,
        text: Option<Vec<u8>>,
        size: Option<Size<'_>>,
        attr: &[(&str, Vec<u8>)],
    ) -> Vec<u8> {
        let site = self.context.site;
        let image = |size| {
            attachment_image(
                site,
                &self.context.loading,
                attachment.id,
                size,
                attr,
                &ImageOptions::default(),
            )
        };
        let mut text = text.unwrap_or_else(|| size.map_or_else(Vec::new, image));
        if php_trim(&text).is_empty() {
            text = attachment.title.clone();
        }
        if php_trim(&text).is_empty() {
            let file = site
                .post_meta(attachment.id, "_wp_attached_file")
                .unwrap_or_default();
            text = esc_html(&file_name(&file)).into_bytes();
        }
        text
    }
}

/// `pathinfo( $path, PATHINFO_FILENAME )`: the last part after a `/`,
/// trailing ones aside, up to its last dot. Unlike `wp_basename()`, PHP's
/// `basename()` keeps a backslash.
fn file_name(path: &[u8]) -> Vec<u8> {
    let end = path
        .iter()
        .rposition(|&b| b != b'/')
        .map_or(0, |last| last + 1);
    let path = path.get(..end).unwrap_or_default();
    let start = path
        .iter()
        .rposition(|&b| b == b'/')
        .map_or(0, |slash| slash + 1);
    let name = path.get(start..).unwrap_or_default();
    let dot = name.iter().rposition(|&b| b == b'.').unwrap_or(name.len());
    name.get(..dot).unwrap_or(name).to_vec()
}

/// `tag_escape()`: letters, digits, `-`, `_` and `:`, in lower case.
pub(crate) fn tag_escape(tag: &[u8]) -> Vec<u8> {
    tag.iter()
        .filter(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':'))
        .map(u8::to_ascii_lowercase)
        .collect()
}

/// `get_post( $id )` when it is an attachment, as `has_content()` and
/// `is_attachment_with_mime_type()` look it up: none for an empty ID.
fn attachment_post(site: &dyn Site, id: &Value) -> Option<Post> {
    if id.is_empty() {
        return None;
    }
    let id = u64::try_from(id.to_int()).ok()?;
    site.post(id).filter(|post| post.post_type == "attachment")
}

/// `_wp_get_image_size_from_meta()`'s width, 0 when the size is not stored.
fn size_from_meta(site: &dyn Site, id: u64, size: &str) -> i64 {
    let meta = metadata(site, id).unwrap_or_default();
    let sized = if size == "full" {
        Some(&meta)
    } else {
        meta.get_path(&["sizes", size])
            .filter(|sized| !sized.is_empty())
    };
    sized
        .and_then(|sized| sized.get_str("width"))
        .map_or(0, |width| i64::try_from(absint(width)).unwrap_or(i64::MAX))
}

/// The image widget's `<img>` for a URL with no attachment: a width or
/// height of integer 0 is left empty, and the loading attributes are those
/// of the `widget_media_image` context.
fn url_image(
    loading: &Loading,
    url: &Value,
    alt: &Value,
    classes: &Value,
    width: &Value,
    height: &Value,
) -> Vec<u8> {
    let dimension = |value: &Value| match value {
        Value::Int(0) => Value::String(Vec::new()),
        other => other.clone(),
    };
    let (width, height) = (dimension(width), dimension(height));
    // `isset()` of both, and the product PHP multiplies them to.
    let given = Given {
        width: (!matches!(width, Value::Null)).then(|| width.to_int()),
        height: (!matches!(height, Value::Null)).then(|| height.to_int()),
        ..Given::default()
    };
    let mut attrs = vec![
        ("class", [&b"image "[..], &classes.to_php_string()].concat()),
        ("src", url.to_php_string()),
        ("alt", alt.to_php_string()),
        ("width", width.to_php_string()),
        ("height", height.to_php_string()),
    ];
    let optimization = loading.filtered(true, &given, Filter::Other("widget_media_image"), &|| {
        let entries = attrs.iter().map(|(name, value)| {
            let value = match *name {
                "src" => url.clone(),
                "alt" => alt.clone(),
                "width" => width.clone(),
                "height" => height.clone(),
                _ => Value::String(value.clone()),
            };
            (Key::String(name.as_bytes().to_vec()), value)
        });
        Value::Array(entries.collect())
    });
    attrs.extend(
        optimization
            .iter()
            .map(|(name, value)| (name, value.to_vec())),
    );
    let mut image = b"<img".to_vec();
    for (name, value) in attrs {
        image.extend(format!(" {name}=\"{}\"", esc_attr(&value)).into_bytes());
    }
    image.extend_from_slice(b" />");
    image
}

/// `WP_Widget_Media_Gallery::render_media()`'s `$shortcode_atts`: the
/// instance over the schema's defaults, with `link` from `link_type`, and
/// `rand` for `orderby` when `orderby_random` is set.
fn gallery_attributes(instance: &Value) -> Vec<(Key, Value)> {
    let mut attributes = media_defaults("media_gallery", instance)
        .as_array()
        .unwrap_or_default()
        .to_vec();
    let link = given(&attributes, "link_type").cloned().unwrap_or_default();
    set_att(&mut attributes, "link", link);
    if given(&attributes, "orderby_random").is_some_and(|random| !random.is_empty()) {
        set_att(&mut attributes, "orderby", text_value("rand"));
    }
    attributes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_images_give_their_original_attributes_to_loading_filters() {
        let text = |s: &str| Value::String(s.as_bytes().to_vec());
        let (html, fired) = hyscribe_testkit::hooks::recorded(&[], || {
            url_image(
                &Loading::default(),
                &text("/x"),
                &text("A"),
                &text("small"),
                &Value::Int(15),
                &Value::Int(0),
            )
        });
        assert_eq!(fired[0].2[2], text("widget_media_image"));
        let attr = &fired[0].2[1];
        assert_eq!(attr.get_str("class"), Some(&text("image small")));
        assert_eq!(attr.get_str("src"), Some(&text("/x")));
        assert_eq!(attr.get_str("alt"), Some(&text("A")));
        assert_eq!(attr.get_str("width"), Some(&Value::Int(15)));
        assert_eq!(attr.get_str("height"), Some(&text("")));
        assert!(html.ends_with(br#"decoding="async" loading="lazy" />"#));
    }

    #[test]
    fn url_images_keep_scalar_types_until_the_markup_is_escaped() {
        let (html, fired) = hyscribe_testkit::hooks::recorded(&[], || {
            url_image(
                &Loading::default(),
                &Value::Int(42),
                &Value::Bool(false),
                &Value::String(b"a&b".to_vec()),
                &Value::Int(0),
                &Value::Int(24),
            )
        });
        let attr = &fired[0].2[1];
        assert_eq!(attr.get_str("src"), Some(&Value::Int(42)));
        assert_eq!(attr.get_str("alt"), Some(&Value::Bool(false)));
        assert_eq!(attr.get_str("height"), Some(&Value::Int(24)));
        assert_eq!(
            html,
            br#"<img class="image a&amp;b" src="42" alt="" width="" height="24" decoding="async" loading="lazy" />"#
        );
    }
}
