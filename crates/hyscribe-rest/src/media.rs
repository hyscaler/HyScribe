// SPDX-License-Identifier: AGPL-3.0-or-later

//! `WP_REST_Attachments_Controller`: `/wp/v2/media` and its single items,
//! read only, as the posts controller serves them with the attachments'
//! own arguments, fields and links. What PHP reads from the file on disk
//! (a size missing from the metadata, an original image's dimensions)
//! answers 501.

use hyscribe_render::link::item_route;
use std::sync::LazyLock;

use hyscribe_image::subsizes::{SubSize, image_resize_dimensions, registered_image_subsizes};
use hyscribe_model::Post;
use hyscribe_phpser::{
    Key, Maybe, Value, is_empty_string, json_decode, maybe_unserialize, wp_basename,
};
use hyscribe_render::attachment::{attachment_url, image_downsize, is_image, metadata};
use hyscribe_render::rest::Rendering;

use crate::posts::args::id;
use crate::posts::prepare::embeds_own;
use crate::posts::{self, Kind};
use crate::request::{Arg, Params, typed};
use crate::response::{RestError, int, list, object, text};
use crate::types::context_arg;
use crate::{Context, Endpoint};

const MIME_TYPES: &[u8] = include_bytes!("../../../wordpress/wp-includes/mime-types.json");

/// The endpoints of the route `regex`, if one of these.
pub(crate) fn endpoints(regex: &str) -> Option<Vec<Endpoint>> {
    match regex {
        "/wp/v2/media" => Some(posts::type_endpoints(Kind::Attachment, false)),
        "/wp/v2/media/(?P<id>[\\d]+)" => {
            let mut endpoints = posts::type_endpoints(Kind::Attachment, true);
            // A single attachment takes no excerpt length or password.
            for get in endpoints.iter_mut().take(1) {
                get.args = vec![id(), context_arg()];
            }
            Some(endpoints)
        }
        "/wp/v2/media/(?P<id>[\\d]+)/edit" => Some(vec![Endpoint {
            args: edit_args(),
            permission: edit_permission,
            callback: None,
        }]),
        _ => None,
    }
}

/// `get_edit_media_item_args()`: the edit's own arguments, then the
/// attachment's fields it takes, in PHP's order.
fn edit_args() -> Vec<Arg> {
    let fields = posts::args::save(Kind::Attachment);
    let mut args = vec![
        typed("src", r#"{"type":"string","format":"uri","required":true}"#),
        typed("modifiers", MODIFIERS),
        typed(
            "rotation",
            r#"{"type":"integer","minimum":0,"exclusiveMinimum":true,"maximum":360,"exclusiveMaximum":true}"#,
        ),
    ];
    args.extend(
        ["x", "y", "width", "height"]
            .map(|name| typed(name, r#"{"type":"number","minimum":0,"maximum":100}"#)),
    );
    args.extend(
        ["caption", "description", "title", "post", "alt_text"]
            .into_iter()
            .filter_map(|name| fields.iter().find(|arg| arg.name == name).cloned()),
    );
    args
}

/// The `modifiers` schema: each entry one of the editor's three edits,
/// told by its `type` and given by its `args`.
const MODIFIERS: &str = r#"{"type":"array","minItems":1,"items":{"type":"object","required":["type","args"],"oneOf":[{"title":"Flip","properties":{"type":{"type":"string","enum":["flip"]},"args":{"type":"object","required":["flip"],"properties":{"flip":{"type":"object","required":["horizontal","vertical"],"properties":{"horizontal":{"type":"boolean"},"vertical":{"type":"boolean"}}}}}}},{"title":"Rotation","properties":{"type":{"type":"string","enum":["rotate"]},"args":{"type":"object","required":["angle"],"properties":{"angle":{"type":"number"}}}}},{"title":"Crop","properties":{"type":{"type":"string","enum":["crop"]},"args":{"type":"object","required":["left","top","width","height"],"properties":{"left":{"type":"number"},"top":{"type":"number"},"width":{"type":"number"},"height":{"type":"number"}}}}}]}}"#;

/// `edit_media_item_permissions_check()`.
fn edit_permission(context: &Context, params: &Params) -> Result<(), RestError> {
    if !context.can("upload_files") {
        let message = "Sorry, you are not allowed to upload media on this site.";
        return Err(context.forbidden("rest_cannot_edit_image", message));
    }
    posts::update_permission(context, params, Kind::Attachment)
}

/// `get_media_types()`: the allowed MIME types by their first part.
fn media_types() -> &'static [(String, Vec<String>)] {
    static TYPES: LazyLock<Vec<(String, Vec<String>)>> = LazyLock::new(|| {
        let allowed = json_decode(MIME_TYPES).unwrap_or_default();
        let mut types: Vec<(String, Vec<String>)> = Vec::new();
        for (_, mime) in allowed.as_array().unwrap_or_default() {
            let mime = String::from_utf8_lossy(&mime.to_php_string()).into_owned();
            let kind = mime.split('/').next().unwrap_or_default().to_string();
            match types.iter_mut().find(|(known, _)| *known == kind) {
                Some((_, mimes)) => mimes.push(mime),
                None => types.push((kind, vec![mime])),
            }
        }
        types
    });
    &TYPES
}

/// The arguments the attachments add to the collection's.
pub(crate) fn collection_args() -> Vec<Arg> {
    let kinds: Vec<String> = media_types()
        .iter()
        .map(|(kind, _)| format!("\"{kind}\""))
        .collect();
    vec![
        typed(
            "media_type",
            &format!(
                r#"{{"default":null,"type":"array","items":{{"type":"string","enum":[{}]}}}}"#,
                kinds.join(",")
            ),
        ),
        typed(
            "mime_type",
            r#"{"default":null,"type":"array","items":{"type":"string"}}"#,
        ),
    ]
}

/// The `post_mime_type` `prepare_items_query()` limits attachments to:
/// each media type's types, and each MIME type asked for that is allowed.
pub(crate) fn mime_types(params: &Params, kind: Kind) -> Vec<String> {
    if kind != Kind::Attachment {
        return Vec::new();
    }
    let asked = |name| {
        let list = params
            .get(name)
            .and_then(Value::as_array)
            .unwrap_or_default();
        list.iter()
            .map(|(_, item)| String::from_utf8_lossy(&item.to_php_string()).into_owned())
            .collect::<Vec<String>>()
    };
    let group = |kind: &str| {
        let types = media_types().iter();
        types
            .clone()
            .find(|(known, _)| known == kind)
            .map(|(_, mimes)| mimes)
    };
    let mut all: Vec<String> = asked("media_type")
        .iter()
        .filter_map(|kind| group(kind))
        .flatten()
        .cloned()
        .collect();
    for mime in asked("mime_type") {
        let first = mime.split('/').next().unwrap_or_default();
        if group(first).is_some_and(|mimes| mimes.contains(&mime)) {
            all.push(mime);
        }
    }
    let mut unique = Vec::new();
    for mime in all {
        if !unique.contains(&mime) {
            unique.push(mime);
        }
    }
    unique
}

/// The attachments' own part of `create_item_permissions_check()`, whose
/// `upload_files` is the type's `create_posts` checked already.
pub(crate) fn create_permission(context: &Context, params: &Params) -> Result<(), RestError> {
    let post = params.get("post").filter(|post| !post.is_empty());
    // A negative ID is no post: `edit_post` is refused for it, as for any missing one.
    let can = |post: &Value| {
        u64::try_from(post.to_int()).is_ok_and(|post| context.can_for("edit_post", post))
    };
    if post.is_some_and(|post| !can(post)) {
        let message = "Sorry, you are not allowed to upload media to this post.";
        return Err(context.forbidden("rest_cannot_edit", message));
    }
    Ok(())
}

/// `get_post_status()` of an attachment: its parent's, or published without
/// one, or a trashed parent's status before.
pub(crate) fn post_status(context: &Context, post: &Post) -> String {
    hyscribe_render::attachment::post_status(context.site.reads(), post)
}

/// `get_attachment_link()`, with `%postname%` left in the link of a
/// `sample` one.
pub(crate) fn attachment_link(context: &Context, post: &Post, sample: bool) -> Vec<u8> {
    let can_read = |id| context.can_for("read_post", id);
    hyscribe_render::attachment::attachment_link(context.site.reads(), post, sample, &can_read)
}

/// `wp_get_registered_image_subsizes()` of the site's options.
pub(crate) fn registered_sizes(context: &Context) -> Vec<SubSize> {
    registered_image_subsizes(
        &|name| context.option(name).unwrap_or_default(),
        &context.site.reads().added_image_sizes(),
    )
}

/// `wp_getimagesize( wp_get_original_image_path() )` of an image with an
/// `original_image` in `meta`; `None` without one or where the file gives
/// no size. 501 where the site does not read its uploads, or the name
/// leaves the attachment's folder.
pub(crate) fn original_image_size(
    context: &Context,
    id: u64,
    meta: &Value,
) -> Result<Option<(u32, u32)>, RestError> {
    let original = meta.get_str("original_image").map(Value::to_php_string);
    let Some(original) = original.filter(|original| !original.is_empty()) else {
        return Ok(None);
    };
    let attached = context.site.post_meta(id, "_wp_attached_file");
    let attached = String::from_utf8_lossy(&attached.unwrap_or_default()).into_owned();
    let original = String::from_utf8_lossy(&original).into_owned();
    let path = original_path(&attached, &original).ok_or_else(RestError::not_ported)?;
    let size = context.site.image_size(&path);
    size.ok_or_else(RestError::not_ported)
}

/// `get_attachment_filesize()`: the metadata's `filesize` when it is a
/// number above 0, else the size of the original image's file or the
/// attached file when it is readable, else none. A name that is not text, or
/// leaves the uploads folder, and a site that does not read its uploads, give
/// none too: nothing outside the uploads is read.
fn attachment_filesize(
    context: &Context,
    (file, original): (&[u8], Option<&[u8]>),
    meta: Option<&Value>,
) -> Option<i64> {
    let stored = meta.and_then(|meta| meta.get_str("filesize"));
    if let Some(size) = stored.filter(|size| size.is_numeric() && size.to_float() > 0.0) {
        return Some(size.to_int());
    }
    let attached = std::str::from_utf8(file).ok()?;
    let path = match original {
        Some(original) => original_path(attached, std::str::from_utf8(original).ok()?)?,
        None => attached.to_string(),
    };
    if path.is_empty() {
        return None;
    }
    let size = context.site.file_size(&path)?;
    Some(i64::try_from(size).unwrap_or(i64::MAX))
}

/// `path_join( dirname( $attached ), $original )` within the uploads
/// folder, `None` where `path_join()` would leave it: an absolute name,
/// or one with `..`.
pub(crate) fn original_path(attached: &str, original: &str) -> Option<String> {
    let folder = attached.rsplit_once('/').map_or("", |(folder, _)| folder);
    let path = if folder.is_empty() {
        original.to_string()
    } else {
        format!("{folder}/{original}")
    };
    let escapes = attached.starts_with('/') || original.starts_with('/');
    (!escapes && !path.split('/').any(|part| part == "..")).then_some(path)
}

/// `missing_image_sizes`: the sizes an image, or a PDF's fallbacks, could
/// have and lack; 501 where PHP reads an original image's file the site
/// cannot.
pub(crate) fn missing_sizes(
    context: &Context,
    post: &Post,
    image: bool,
    meta: Option<&Value>,
) -> Result<Value, RestError> {
    let names = |names: Vec<&str>| list(names.into_iter().map(text).collect());
    let has = |name: &str| {
        meta.and_then(|meta| meta.get_path(&["sizes", name]))
            .is_some()
    };
    let registered = registered_sizes(context);
    if !image {
        if post.mime_type != "application/pdf" {
            return Ok(names(Vec::new()));
        }
        let fallback = ["thumbnail", "medium", "large"];
        let missing = registered
            .iter()
            .map(|size| size.name.as_str())
            .filter(|name| fallback.contains(name) && !has(name));
        return Ok(names(missing.collect()));
    }
    let Some(meta) = meta.filter(|meta| !meta.is_empty()) else {
        return Ok(names(
            registered.iter().map(|size| size.name.as_str()).collect(),
        ));
    };
    let side = |key| u32::try_from(meta.get_str(key).map_or(0, Value::to_int)).unwrap_or(0);
    let mut full = (side("width"), side("height"));
    // The originally uploaded image's dimensions are the full size's.
    if let Some(original) = original_image_size(context, post.id, meta)? {
        full = original;
    }
    let missing = registered
        .iter()
        .filter(|size| {
            image_resize_dimensions(full, (size.width, size.height), &size.crop).is_some()
        })
        .map(|size| size.name.as_str())
        .filter(|name| !has(name));
    Ok(names(missing.collect()))
}

/// `media_details`: the metadata, an empty object without any, each size
/// with its URL and the full size added.
fn media_details(context: &Context, post: &Post, meta: Option<&Value>) -> Value {
    let empty = || Value::Object {
        class: b"stdClass".to_vec(),
        properties: Vec::new(),
    };
    let Some(Value::Array(meta)) = meta.filter(|meta| !meta.is_empty()) else {
        return empty();
    };
    let reads = context.site.reads();
    let mut details = meta.clone();
    let sizes_key = Key::String(b"sizes".to_vec());
    let sizes = details.iter_mut().find(|(key, _)| *key == sizes_key);
    let Some((_, sizes)) = sizes else {
        details.push((sizes_key, empty()));
        return Value::Array(details);
    };
    if sizes.is_empty() {
        *sizes = empty();
        return Value::Array(details);
    }
    // A size's MIME type renamed and its URL added, and the full size.
    let mime = Key::String(b"mime-type".to_vec());
    let mut named: Vec<(Key, Value)> = sizes
        .as_array()
        .unwrap_or_default()
        .iter()
        .map(|(name, size)| {
            let mut fields = size.as_array().unwrap_or_default().to_vec();
            let at = fields.iter().position(|(key, _)| *key == mime);
            let renamed = at.map(|at| fields.remove(at).1);
            fields.extend(renamed.map(|value| (Key::String(b"mime_type".to_vec()), value)));
            let label = String::from_utf8_lossy(&name.to_php_string()).into_owned();
            let url = image_downsize(reads, post.id, &label);
            fields.extend(url.map(|(url, ..)| (Key::String(b"source_url".to_vec()), text(url))));
            (name.clone(), Value::Array(fields))
        })
        .collect();
    let full = image_downsize(reads, post.id, "full").map(|(url, width, height)| {
        object([
            ("file", text(wp_basename(&url))),
            ("width", Value::Int(width)),
            ("height", Value::Int(height)),
            ("mime_type", text(post.mime_type.clone())),
            ("source_url", text(url)),
        ])
    });
    named.retain(|(key, _)| full.is_none() || key.to_php_string() != b"full");
    named.extend(full.map(|full| (Key::String(b"full".to_vec()), full)));
    *sizes = Value::Array(named);
    Value::Array(details)
}

/// The fields the attachments controller adds to a post's, those in
/// `fields`, in its order.
pub(crate) fn fields(
    context: &Context,
    fields: &[Vec<u8>],
    post: &Post,
    rendering: &mut Rendering,
) -> Result<Vec<(Key, Value)>, RestError> {
    let wants = |name: &str| fields.iter().any(|field| field == name.as_bytes());
    let reads = context.site.reads();
    // A caption from an empty excerpt renders the content too.
    let renders = wants("description") || wants("caption");
    if renders && embeds_own(context, post.id, &post.content) {
        return Err(RestError::not_ported());
    }
    let file = context
        .site
        .post_meta(post.id, "_wp_attached_file")
        .unwrap_or_default();
    let image = is_image(&file, &post.mime_type);
    let meta = metadata(reads, post.id).filter(|meta| matches!(meta, Value::Array(_)));
    let mut data: Vec<(Key, Value)> = Vec::new();
    let mut put = |name: &str, value: Value| data.push((Key::String(name.into()), value));
    if wants("description") {
        let rendered = rendering.the_content(post);
        let parts = [
            ("raw", text(post.content.clone())),
            ("rendered", text(rendered)),
        ];
        put("description", object(parts));
    }
    if wants("caption") {
        let rendered = rendering.the_excerpt(post, None);
        let parts = [
            ("raw", text(post.excerpt.clone())),
            ("rendered", text(rendered)),
        ];
        put("caption", object(parts));
    }
    if wants("alt_text") {
        let alt = context.site.post_meta(post.id, "_wp_attachment_image_alt");
        put("alt_text", text(alt.unwrap_or_default()));
    }
    if wants("media_type") {
        put("media_type", text(if image { "image" } else { "file" }));
    }
    if wants("mime_type") {
        put("mime_type", text(post.mime_type.clone()));
    }
    if wants("media_details") {
        put("media_details", media_details(context, post, meta.as_ref()));
    }
    if wants("post") {
        let parent = (post.parent != 0).then(|| int(post.parent));
        put("post", parent.unwrap_or(Value::Null));
    }
    if wants("edit_root") {
        put("edit_root", int(edit_root(context, post.id)));
    }
    if wants("source_url") {
        let url = attachment_url(reads, post.id);
        put("source_url", url.map_or(Value::Bool(false), text));
    }
    if wants("missing_image_sizes") {
        put(
            "missing_image_sizes",
            missing_sizes(context, post, image, meta.as_ref())?,
        );
    }
    let original = meta
        .as_ref()
        .filter(|_| image)
        .and_then(|meta| meta.get_str("original_image"))
        .map(Value::to_php_string)
        .filter(|original| !original.is_empty());
    if wants("filename") {
        let name = original.clone().unwrap_or(file.clone());
        let name = (!is_empty_string(&name)).then(|| text(wp_basename(&name)));
        put("filename", name.unwrap_or(Value::Null));
    }
    if wants("filesize") {
        let size = attachment_filesize(context, (&file, original.as_deref()), meta.as_ref());
        put("filesize", size.map_or(Value::Null, Value::Int));
    }
    if image {
        if wants("exif_orientation") {
            let orientation = meta
                .as_ref()
                .and_then(|meta| meta.get_path(&["image_meta", "orientation"]))
                .map_or(0, Value::to_int);
            put("exif_orientation", Value::Int(orientation.max(1)));
        }
        if wants("image_output_format") {
            let format = output_format(context, post, &file);
            put("image_output_format", format.map_or(Value::Null, text));
        }
        if wants("image_save_progressive") {
            let progressive = crate::hooks::apply_filters(
                "image_save_progressive",
                Value::Bool(false),
                &[&post.mime_type],
            );
            put(
                "image_save_progressive",
                Value::Bool(!progressive.is_empty()),
            );
        }
        if wants("image_quality") {
            let output_mime = output_mime(context, post, &file);
            let unfiltered = context
                .site
                .post_meta(post.id, "_wp_attachment_metadata")
                .and_then(|stored| match maybe_unserialize(&stored) {
                    Maybe::Value(meta @ Value::Array(_)) => Some(meta),
                    _ => None,
                });
            let side = |key| {
                unfiltered
                    .as_ref()
                    .and_then(|meta| meta.get_str(key))
                    .map_or(0, |value| value.to_int().max(0))
            };
            let full_quality = encode_quality(&output_mime, (side("width"), side("height")));
            let mut sizes = Vec::new();
            for size in registered_sizes(context) {
                let quality = encode_quality(
                    &output_mime,
                    (i64::from(size.width), i64::from(size.height)),
                );
                if quality != full_quality {
                    sizes.push((Key::String(size.name.into_bytes()), Value::Int(quality)));
                }
            }
            let quality = object([
                ("default", Value::Int(full_quality)),
                ("sizes", Value::Array(sizes)),
            ]);
            put("image_quality", quality);
        }
    }
    Ok(data)
}

/// `get_attached_file( $id )`, or an empty string when falsy, as the
/// attachments controller passes it to `image_editor_output_format`.
pub(crate) fn attached_file(context: &Context, id: u64, file: &[u8]) -> Value {
    let windows = file.get(1) == Some(&b':') && file.get(2) == Some(&b'\\');
    let relative = !is_empty_string(file) && !file.starts_with(b"/") && !windows;
    let path = match context.site.uploads_basedir().filter(|_| relative) {
        Some(base) => [&base[..], b"/", file].concat(),
        None => file.to_vec(),
    };
    let path = crate::hooks::apply_filters("get_attached_file", Value::String(path), &[&id]);
    if path.is_empty() {
        Value::String(Vec::new())
    } else {
        path
    }
}

/// What `image_editor_output_format` answers for the post's own type: the
/// filtered list, or the post's own type where it is no list.
fn filtered_formats(context: &Context, post: &Post, file: &[u8]) -> Value {
    let mime = post.mime_type.as_str();
    let filename = attached_file(context, post.id, file);
    let formats = object([(mime, text(mime))]);
    crate::hooks::apply_filters(
        "image_editor_output_format",
        formats,
        &[&filename, &post.mime_type],
    )
}

/// `WP_REST_Attachments_Controller::get_image_output_format()`: the output
/// type when it is another one, as text.
fn output_format(context: &Context, post: &Post, file: &[u8]) -> Option<String> {
    let mime = post.mime_type.as_str();
    let filtered = filtered_formats(context, post, file);
    let Value::Array(_) = &filtered else {
        return None;
    };
    let Value::String(output) = filtered.get_str(mime)? else {
        return None;
    };
    (output != mime.as_bytes()).then(|| String::from_utf8_lossy(output).into_owned())
}

/// `$output_formats[ $mime_type ] ?? $mime_type` of `image_quality`: an entry
/// that is there is the output type, whatever it is, and a number is the
/// text `wp_get_image_encode_quality( string )` takes it as.
fn output_mime(context: &Context, post: &Post, file: &[u8]) -> String {
    let filtered = filtered_formats(context, post, file);
    let entry = match &filtered {
        Value::Array(_) => filtered
            .get_str(&post.mime_type)
            .filter(|v| **v != Value::Null),
        _ => None,
    };
    entry.map_or_else(
        || post.mime_type.clone(),
        |entry| String::from_utf8_lossy(&entry.to_php_string()).into_owned(),
    )
}

/// `wp_get_image_encode_quality( $mime_type, $size )`: 86 for WebP else 82,
/// through `wp_editor_set_quality` and, for JPEG, `jpeg_quality`, resetting
/// non-numeric or out-of-range answers to the default and squashing 0 to 1.
pub(crate) fn encode_quality(mime: &str, (width, height): (i64, i64)) -> i64 {
    let default = if mime == "image/webp" { 86 } else { 82 };
    let size = object([("width", Value::Int(width)), ("height", Value::Int(height))]);
    let mut quality = crate::hooks::apply_filters(
        "wp_editor_set_quality",
        Value::Int(default),
        &[&mime.to_string(), &size],
    );
    if mime == "image/jpeg" {
        quality = crate::hooks::apply_filters("jpeg_quality", quality, &[&"image_resize"]);
    }
    let quality = if quality.is_numeric() {
        quality.to_int()
    } else {
        default
    };
    match quality {
        0 => 1,
        1..=100 => quality,
        _ => default,
    }
}

/// `wp_get_edit_root_attachment_id()` (7.2): the attachment the chain of
/// edits ending at `id` started from, or 0.
pub(crate) fn edit_root(context: &Context, id: u64) -> u64 {
    let stored = context.site.post_meta(id, "_wp_attachment_edit_root_id");
    let root = stored.map_or(0, |stored| Value::String(stored).to_int());
    // A record of the attachment as its own root is broken, not a chain.
    u64::try_from(root)
        .ok()
        .filter(|root| *root != id)
        .unwrap_or(0)
}

/// The `edit-root` link of an attachment's edit context, which like
/// `featured_media` is left out when the root is gone or unreadable.
pub(crate) fn edit_root_link(
    context: &Context,
    post: &Post,
    response: &mut crate::response::Response,
) {
    let root = edit_root(context, post.id);
    let Some(root) = context.site.post(root).filter(|_| root != 0) else {
        return;
    };
    if post_status(context, &root) != "publish" && !context.can_for("read_post", root.id) {
        return;
    }
    let route = crate::types::items_route(&root.post_type)
        .map_or_else(|| "/".to_string(), |route| item_route(&route, root.id));
    response.add_link_with(
        "https://api.w.org/edit-root",
        context.rest_url(&route),
        vec![("embeddable", Value::Bool(true))],
    );
}

/// The `attached-to` link `prepare_links()` adds for a parent.
pub(crate) fn attached_to(
    context: &Context,
    post: &Post,
    response: &mut crate::response::Response,
) {
    let parent = (post.parent != 0).then(|| context.site.post(post.parent));
    let Some(parent) = parent.flatten() else {
        return;
    };
    let route = crate::types::items_route(&parent.post_type)
        .map_or_else(|| "/".to_string(), |route| item_route(&route, parent.id));
    response.add_link_with(
        "https://api.w.org/attached-to",
        context.rest_url(&route),
        vec![
            ("embeddable", Value::Bool(true)),
            ("post_type", text(parent.post_type.clone())),
            ("id", int(parent.id)),
        ],
    );
}
