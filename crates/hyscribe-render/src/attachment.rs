// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_get_attachment_image()` for a named size or a width and height, and
//! what it builds on: an attachment's URL and stored metadata, the size's
//! dimensions, and `srcset` and `sizes` from the sizes stored.

use hyscribe_kses::{esc_attr, strip_tags};
use hyscribe_model::hooks::{self, CoreFilter, apply_filters_among_with};
use hyscribe_phpser::{
    Key, Maybe, Value, float_to_string, is_empty_string, isset, maybe_unserialize, php_trim,
    wp_array_set, wp_basename,
};

use crate::formatting::{contains, dirname, find, untrailingslashit};
use crate::media::{Filter, Given, Loading};
use crate::post::wp_post;
use crate::site::Site;
use crate::template::replace;
use hyscribe_model::Post;

mod icon;
pub use icon::icon_name;

/// The `$size` of `image_downsize()` and `wp_get_attachment_image()`.
#[derive(Clone, Copy, Debug)]
pub enum Size<'a> {
    /// A registered size's name, such as `thumbnail` or `large`.
    Named(&'a str),
    /// A width and height, the best stored size for them. `original_ratio`
    /// is PHP's `0 === $size[0] || 0 === $size[1]`: a side that is the
    /// integer 0, where a stored size's ratio is compared with the
    /// original's rather than the size's; another zero (`'0'`, null) is
    /// compared as the size.
    Dimensions {
        /// The width asked for.
        width: i64,
        /// The height asked for.
        height: i64,
        /// Whether a stored size's ratio is compared with the original's.
        original_ratio: bool,
    },
}

impl Size<'_> {
    /// `array( $width, $height )`, each read through `(int)`.
    pub fn from_sides(width: &Value, height: &Value) -> Size<'static> {
        Size::Dimensions {
            width: width.to_int(),
            height: height.to_int(),
            original_ratio: matches!(width, Value::Int(0)) || matches!(height, Value::Int(0)),
        }
    }
}

impl std::fmt::Display for Size<'_> {
    /// The size's class name: its name, or `implode( 'x', $size )` of the
    /// integer sides.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Size::Named(name) => f.write_str(name),
            Size::Dimensions { width, height, .. } => write!(f, "{width}x{height}"),
        }
    }
}

/// What callers add around `wp_get_attachment_image()` with filters.
#[derive(Default)]
pub(crate) struct ImageOptions<'a> {
    /// `get_the_post_thumbnail()`'s `wp-post-image` class.
    pub(crate) post_thumbnail: bool,
    /// A `wp_get_attachment_image_src` filter on the width and height.
    pub(crate) resize: Option<&'a dyn Fn(i64, i64) -> (i64, i64)>,
}

/// `wp_get_attachment_image( $id, $size, false, $attr )`: `attr` overrides
/// or adds attributes, in order; a `loading` or `fetchpriority` in it is
/// read as given, and an empty one left out. A numeric `width` or `height`
/// in it is the one printed; a `decoding` in it is not ported, as no caller
/// gives one.
pub(crate) fn wp_get_attachment_image(
    site: &dyn Site,
    loading: &Loading,
    id: u64,
    size: &str,
    attr: &[(&str, Vec<u8>)],
    options: &ImageOptions<'_>,
) -> Vec<u8> {
    attachment_image(site, loading, id, Size::Named(size), attr, options)
}

/// `wp_get_attachment_image( $id, $size, false, $attr )` outside a page's
/// loop, as an extension asks for it; inside the `the_content` filter
/// (`in_the_content`) it gets no loading attributes, which the filter's own
/// pass over the content adds with the images' counts.
pub fn attachment_image_tag(
    site: &dyn Site,
    id: u64,
    size: Size<'_>,
    attr: &[(&str, Vec<u8>)],
    in_the_content: bool,
) -> Vec<u8> {
    let options = ImageOptions::default();
    let loading = Loading::in_the_content(in_the_content);
    attachment_image(site, &loading, id, size, attr, &options)
}

/// `wp_get_attachment_image()` for any `size`.
pub(crate) fn attachment_image(
    site: &dyn Site,
    loading: &Loading,
    id: u64,
    size: Size<'_>,
    attr: &[(&str, Vec<u8>)],
    options: &ImageOptions<'_>,
) -> Vec<u8> {
    let Some((src, width, height)) = src_filtered(site, id, size, options.resize) else {
        return Vec::new();
    };
    let mut attrs: Vec<(String, Vec<u8>)> = vec![
        ("src".into(), src.clone()),
        (
            "class".into(),
            format!("attachment-{size} size-{size}").into_bytes(),
        ),
        ("alt".into(), attachment_alt(site, id)),
    ];
    for (name, value) in attr {
        set(&mut attrs, name, value.clone());
    }
    // A numeric `width` or `height` of the caller's is not overwritten.
    let own = |attrs: &[(String, Vec<u8>)], name: &str| {
        get(attrs, name)
            .map(|value| Value::String(value.to_vec()))
            .filter(Value::is_numeric)
            .map(|value| value.to_int())
    };
    let caller_own = (
        own(&attrs, "width").is_some(),
        own(&attrs, "height").is_some(),
    );
    for (name, side) in [("width", width), ("height", height)] {
        if own(&attrs, name).is_none() {
            set(&mut attrs, name, side.to_string().into_bytes());
        }
    }
    let given = Given {
        width: own(&attrs, "width"),
        height: own(&attrs, "height"),
        loading: get(&attrs, "loading"),
        fetchpriority: get(&attrs, "fetchpriority"),
    };
    let context = if options.post_thumbnail {
        Filter::Other("the_post_thumbnail")
    } else if loading.in_shortcode {
        Filter::Other("do_shortcode")
    } else {
        Filter::None
    };
    let optimization = loading.filtered(true, &given, context, &|| {
        attribute_array(&attrs, caller_own)
    });
    for (name, value) in optimization.iter() {
        set(&mut attrs, name, value.to_vec());
    }
    // A `loading` or `fetchpriority` given as false is left out.
    attrs.retain(|(name, value)| match name.as_str() {
        "decoding" => matches!(value.as_slice(), b"async" | b"sync" | b"auto"),
        "loading" | "fetchpriority" => !is_empty_string(value),
        _ => true,
    });
    if get(&attrs, "srcset").is_none_or(<[u8]>::is_empty) {
        let size = (
            i64::try_from(width.unsigned_abs()).unwrap_or(i64::MAX),
            i64::try_from(height.unsigned_abs()).unwrap_or(i64::MAX),
        );
        if let Some(meta) = metadata(site, id) {
            let made = srcset(size, &src, &meta, &uploads_url(site), id);
            let sizes = calculate_sizes(size, &src, &meta, id);
            let kept = get(&attrs, "sizes").is_some_and(|sizes| !is_empty_string(sizes));
            if let Some(srcset) = made.filter(|_| !sizes.is_empty() || kept) {
                set(&mut attrs, "srcset", srcset.into_bytes());
                if !kept {
                    set(&mut attrs, "sizes", sizes.to_php_string());
                }
            }
        }
    }
    // `wp_img_tag_add_auto_sizes`: lazy images size themselves.
    let auto = add_auto_sizes();
    let lazy = get(&attrs, "loading") == Some(b"lazy");
    if let Some(sizes) = get(&attrs, "sizes").filter(|_| auto && lazy) {
        let sizes = with_auto(sizes);
        set(&mut attrs, "sizes", sizes);
    }
    let args = || {
        vec![
            site.post(id).as_ref().map_or(Value::Null, wp_post),
            size_value(size),
        ]
    };
    let (width, height, attrs) = image_attributes(
        args,
        &attrs,
        options.post_thumbnail,
        ((width, height), caller_own),
    );
    let mut html = String::from("<img");
    for (name, value) in [("width", width), ("height", height)] {
        if value != 0 {
            html.push_str(&format!(" {name}=\"{value}\""));
        }
    }
    for (name, value) in attrs {
        html.push_str(&format!(" {name}=\"{}\"", esc_attr(&value)));
    }
    html.push_str(" />");
    html.into_bytes()
}

/// `$attr` as an extension gets it. The image's own sides are integers; one
/// the caller gave (`own`: the width, the height) is as it was given.
fn attribute_array(attrs: &[(String, Vec<u8>)], own: (bool, bool)) -> Value {
    let side = |value: &[u8]| Value::Int(Value::String(value.to_vec()).to_int());
    let array = attrs.iter().map(|(name, value)| {
        let value = match name.as_str() {
            "width" if !own.0 => side(value),
            "height" if !own.1 => side(value),
            "loading" | "fetchpriority" if value.is_empty() => Value::Bool(false),
            _ => Value::String(value.clone()),
        };
        (Key::String(name.as_bytes().to_vec()), value)
    });
    Value::Array(array.collect())
}

/// `wp_get_attachment_image_attributes`: the sides (`absint()` of a numeric
/// one) and the other attributes. An answer holding a non scalar is not taken.
fn image_attributes(
    args: impl FnOnce() -> Vec<Value>,
    attrs: &[(String, Vec<u8>)],
    post_thumbnail: bool,
    (sides, own): ((i64, i64), (bool, bool)),
) -> (u64, u64, Vec<(String, Vec<u8>)>) {
    let array = attribute_array(attrs, own);
    let thumbnail = move |attr: Value| match attr {
        Value::Array(mut attr) if post_thumbnail => {
            let class = Key::String(b"class".to_vec());
            match attr.iter_mut().find(|(key, _)| *key == class) {
                Some((_, value)) => {
                    *value = Value::String([&value.to_php_string()[..], b" wp-post-image"].concat())
                }
                None => attr.push((class, Value::String(b" wp-post-image".to_vec()))),
            }
            Value::Array(attr)
        }
        attr => attr,
    };
    // Added at 10 as the thumbnail is fetched, after the extensions' at 10.
    let core: Vec<CoreFilter<'_>> = vec![(11, Box::new(thumbnail))];
    let filtered = apply_filters_among_with(
        "wp_get_attachment_image_attributes",
        array.clone(),
        args,
        core,
    );
    let scalar =
        |(_, value): &(Key, Value)| !matches!(value, Value::Array(_) | Value::Object { .. });
    let all_scalar = filtered
        .as_array()
        .is_some_and(|all| all.iter().all(scalar));
    let filtered = if all_scalar {
        filtered
    } else {
        thumbnail(array)
    };
    let mut out = Vec::new();
    let (mut width, mut height) = sides;
    for (name, value) in filtered.as_array().unwrap_or_default() {
        match &name.to_php_string()[..] {
            b"width" if value.is_numeric() => width = value.to_int(),
            b"height" if value.is_numeric() => height = value.to_int(),
            b"width" | b"height" => {}
            name => out.push((
                String::from_utf8_lossy(name).into_owned(),
                value.to_php_string(),
            )),
        }
    }
    (width.unsigned_abs(), height.unsigned_abs(), out)
}

fn get<'a>(attrs: &'a [(String, Vec<u8>)], name: &str) -> Option<&'a [u8]> {
    attrs
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, v)| v.as_slice())
}

/// `$attrs[ $name ] = $value`: in place, or added last.
fn set(attrs: &mut Vec<(String, Vec<u8>)>, name: &str, value: Vec<u8>) {
    match attrs.iter_mut().find(|(n, _)| n == name) {
        Some(found) => found.1 = value,
        None => attrs.push((name.to_string(), value)),
    }
}

/// `get_post_thumbnail_id( $post )`: 0 without a post or thumbnail, as no
/// post has ID 0 or below.
pub fn post_thumbnail_id(site: &dyn Site, post: Option<u64>) -> u64 {
    post.filter(|id| site.post(*id).is_some())
        .and_then(|id| site.post_meta(id, "_thumbnail_id"))
        .map_or(0, |id| {
            u64::try_from(Value::String(id).to_int()).unwrap_or(0)
        })
}

/// The attachment's alt text, `trim( strip_tags( ... ) )`.
pub(crate) fn attachment_alt(site: &dyn Site, id: u64) -> Vec<u8> {
    let alt = site
        .post_meta(id, "_wp_attachment_image_alt")
        .unwrap_or_default();
    php_trim(&strip_tags(&alt)).to_vec()
}

/// A focal point as `object-position`: each axis `round( $x * 100 )`%.
pub(crate) fn focal_position(point: &Value) -> String {
    let percent =
        |axis| float_to_string((point.get_str(axis).map_or(0.0, Value::to_float) * 100.0).round());
    format!("{}% {}%", percent("x"), percent("y"))
}

/// `wp_get_upload_dir()['baseurl']` from the options `option` reads.
pub fn upload_baseurl(option: &dyn Fn(&str) -> Vec<u8>) -> Vec<u8> {
    let url_path = option("upload_url_path");
    if !is_empty_string(&url_path) {
        return url_path;
    }
    let siteurl = option("siteurl");
    let path = option("upload_path");
    let path = php_trim(&path);
    // A path inside `ABSPATH` is relative; the default and absolute ones
    // sit under `WP_CONTENT_URL`.
    if is_empty_string(path) || path == b"wp-content/uploads" || path.starts_with(b"/") {
        [&siteurl[..], b"/wp-content/uploads"].concat()
    } else {
        [untrailingslashit(&siteurl), b"/", path].concat()
    }
}

/// `wp_get_upload_dir()['baseurl']` of `site`.
pub(crate) fn uploads_url(site: &dyn Site) -> Vec<u8> {
    upload_baseurl(&site_options(site))
}

/// The site's options, as `upload_baseurl()` reads them.
pub(crate) fn site_options(site: &dyn Site) -> impl Fn(&str) -> Vec<u8> {
    |name| site.option(name).unwrap_or_default()
}

/// `get_post_status()`: an attachment's is its parent's, or published
/// without one, or a trashed parent's status before.
pub fn post_status(site: &dyn Site, post: &Post) -> String {
    let mut seen = vec![post.id];
    let mut post = post.clone();
    while post.status == "inherit" {
        let parent = (!seen.contains(&post.parent))
            .then(|| site.post(post.parent))
            .flatten();
        let Some(parent) = parent else {
            return "publish".into();
        };
        if parent.status == "trash" {
            let before = site.post_meta(parent.id, "_wp_trash_meta_status");
            let before = before.filter(|status| !is_empty_string(status));
            return before.map_or("publish".into(), |status| {
                String::from_utf8_lossy(&status).into_owned()
            });
        }
        seen.push(parent.id);
        post = parent;
    }
    match post.status.as_str() {
        "private" | "trash" | "auto-draft" => post.status,
        _ if post.post_type == "attachment" => "publish".into(),
        _ => post.status,
    }
}

/// Whether the page's user may be shown the title of `post`, an ancestor: one
/// they may read, or one in the trash that was published, as its files are.
pub(crate) fn nameable(site: &dyn Site, post: &Post) -> bool {
    let file = Post {
        status: "inherit".into(),
        parent: post.id,
        ..Post::default()
    };
    post_status(site, &file) == "publish" || site.can_read_post(post.id)
}

/// `get_attachment_link()`, with `%postname%` left in the link of a
/// `sample` one; `can_read` is `current_user_can( 'read_post', $id )`. The
/// link goes through the `attachment_link` filter of the extensions.
pub fn attachment_link(
    site: &dyn Site,
    post: &Post,
    sample: bool,
    can_read: &dyn Fn(u64) -> bool,
) -> Vec<u8> {
    let link = unfiltered_link(site, post, sample, can_read);
    if !hooks::has_filter("attachment_link") {
        return link;
    }
    let args: [&dyn std::any::Any; 1] = [&(post.id as i64)];
    hooks::apply_filters("attachment_link", link, &args)
}

/// [`attachment_link`] before the filter.
fn unfiltered_link(
    site: &dyn Site,
    post: &Post,
    sample: bool,
    can_read: &dyn Fn(u64) -> bool,
) -> Vec<u8> {
    let links = crate::permalinks::Permalinks::of(site);
    let home = String::from_utf8_lossy(&site.home_url()).into_owned();
    let plain = || format!("{home}/?attachment_id={}", post.id).into_bytes();
    // `wp_force_plain_post_permalink()`.
    let status = post_status(site, post);
    let shown = status == "publish" || status == "private" && can_read(post.id) || sample;
    let parent = (post.parent != 0).then(|| site.post(post.parent)).flatten();
    let viewable = |parent: &Post| {
        let name = parent.post_type.as_str();
        let own = site.post_types().iter().find(|kind| kind.name == name);
        let core = ["post", "page", "attachment"].contains(&name);
        parent.id != post.id && (core || own.is_some_and(|kind| kind.viewable()))
    };
    if !shown || post.parent != 0 && !parent.as_ref().is_some_and(viewable) {
        return plain();
    }
    // `_get_page_link()` ignores `page_on_front` for a parent page.
    let parent_link = parent.map(|parent| {
        String::from_utf8_lossy(&crate::permalinks::link_with_front(site, &parent, None))
            .into_owned()
    });
    links
        .attachment_link(&home, post, parent_link.as_deref(), sample)
        .map_or_else(plain, String::into_bytes)
}

/// `wp_get_attachment_url()`, from `_wp_attached_file`.
pub fn attachment_url(site: &dyn Site, id: u64) -> Option<Vec<u8>> {
    let file = site.post_meta(id, "_wp_attached_file").unwrap_or_default();
    let guid = || site.post(id).map(|post| post.guid).unwrap_or_default();
    file_url(&file, guid, &uploads_url(site))
}

/// `wp_get_attachment_url()` of an attachment whose `_wp_attached_file` is
/// `file`, under the uploads' `base` URL; its `guid` without one.
pub fn file_url(file: &[u8], guid: impl FnOnce() -> Vec<u8>, base: &[u8]) -> Option<Vec<u8>> {
    let url = if is_empty_string(file) {
        guid()
    } else if contains(file, b"wp-content/uploads") {
        let directory = [base, b"/", relative_path(file)].concat();
        [untrailingslashit(&directory), b"/", &wp_basename(file)].concat()
    } else {
        [base, b"/", file].concat()
    };
    (!url.is_empty()).then_some(url)
}

/// `wp_get_attachment_metadata()`: the stored value, through the filter of
/// the extensions of the same name, handed the attachment's ID. PHP turns
/// down one that is not an array or is empty, and an answer that is no
/// array, and gives a `sizes` that is no array an empty one; neither has
/// keys for the callers.
pub fn metadata(site: &dyn Site, id: u64) -> Option<Value> {
    let stored = site.post_meta(id, "_wp_attachment_metadata")?;
    let Maybe::Value(value) = maybe_unserialize(&stored) else {
        return None;
    };
    let kept = matches!(&value, Value::Array(entries) if !entries.is_empty());
    if !kept || !hooks::has_filter("wp_get_attachment_metadata") {
        return Some(value);
    }
    let answer = hooks::apply_filters_taking_any("wp_get_attachment_metadata", value, || {
        vec![Value::Int(i64::try_from(id).unwrap_or_default())]
    });
    let Value::Array(mut entries) = answer else {
        return None;
    };
    let sizes = Key::String(b"sizes".to_vec());
    if let Some((_, sizes)) = entries.iter_mut().find(|(key, _)| *key == sizes)
        && !matches!(sizes, Value::Array(_))
    {
        *sizes = Value::Array(Vec::new());
    }
    Some(Value::Array(entries))
}

/// `wp_attachment_is( 'image', $post )`: an attached file, and an image
/// type, or an image extension for an imported one.
pub(crate) fn attachment_is_image(site: &dyn Site, post: &Post) -> bool {
    let file = site
        .post_meta(post.id, "_wp_attached_file")
        .unwrap_or_default();
    is_image(&file, &post.mime_type)
}

/// `wp_attachment_is( 'image' )` of an attachment of type `mime` whose
/// `_wp_attached_file` is `file`.
pub fn is_image(file: &[u8], mime: &str) -> bool {
    !is_empty_string(file)
        && (mime.starts_with("image/") || mime == "import" && image_extension(file))
}

/// `wp_calculate_image_sizes( $size_array, $src, $meta, $id )`: `false` for
/// no width, else the `sizes` answered to `wp_calculate_image_sizes`, which
/// is not taken where longer than [`MAX_FILTERED`].
pub fn calculate_sizes(size: (i64, i64), src: &[u8], meta: &Value, id: u64) -> Value {
    if size.0 == 0 {
        return Value::Bool(false);
    }
    let sizes = format!("(max-width: {0}px) 100vw, {0}px", size.0.unsigned_abs());
    let sizes = Value::String(sizes.into_bytes());
    if !hooks::has_filter("wp_calculate_image_sizes") {
        return sizes;
    }
    let args = || {
        let id = Value::Int(i64::try_from(id).unwrap_or_default());
        vec![
            size_array(size),
            Value::String(src.to_vec()),
            meta.clone(),
            id,
        ]
    };
    let answer = hooks::apply_filters_taking_any("wp_calculate_image_sizes", sizes.clone(), args);
    if bounded(&answer) { answer } else { sizes }
}

/// `$sizes` led by `auto, ` unless it starts with a valid `auto`.
pub fn with_auto(sizes: &[u8]) -> Vec<u8> {
    let first = sizes.split(|b| *b == b',').next().unwrap_or_default();
    match first.trim_ascii().eq_ignore_ascii_case(b"auto") {
        true => sizes.to_vec(),
        false => [b"auto, ", sizes].concat(),
    }
}

/// `apply_filters( 'wp_img_tag_add_auto_sizes', true )`.
pub fn add_auto_sizes() -> bool {
    hooks::apply_filters_truthy("wp_img_tag_add_auto_sizes", true, &[])
}

/// `$size` as the filters of `wp_get_attachment_image_src` and
/// `wp_get_attachment_image_attributes` are given it.
fn size_value(size: Size<'_>) -> Value {
    match size {
        Size::Named(name) => Value::String(name.as_bytes().to_vec()),
        Size::Dimensions { width, height, .. } => size_array((width, height)),
    }
}

/// `wp_get_attachment_image_src( $id, $size )` with its filter, the URL,
/// width and height as `(int)` reads them, `resize` being the site logo
/// block's callback at 10. An answer that is no array with a string URL is
/// `false`; one longer than [`MAX_FILTERED`] is not taken.
pub(crate) fn src_filtered(
    site: &dyn Site,
    id: u64,
    size: Size<'_>,
    resize: Option<&dyn Fn(i64, i64) -> (i64, i64)>,
) -> Option<(Vec<u8>, i64, i64)> {
    let found = image_src(site, id, size);
    filter_src(found, (id, size_value(size), false), resize)
}

/// `wp_get_attachment_image_attributes` over the attributes `attrs` of the
/// media list's image of `post` for the box `size`, `sides` its own: the
/// sides and the other attributes.
pub fn filtered_attributes(
    post: &hyscribe_model::Post,
    size: (i64, i64),
    attrs: &[(String, Vec<u8>)],
    sides: (i64, i64),
) -> (u64, u64, Vec<(String, Vec<u8>)>) {
    let args = || vec![wp_post(post), size_array(size)];
    image_attributes(args, attrs, false, (sides, (true, true)))
}

/// `wp_get_attachment_image_src` over `found`, an image or, with `icon`, a
/// type's icon, for a box `size`: the filter of the admin's lists.
pub fn filtered_image_src(
    id: u64,
    size: (i64, i64),
    icon: bool,
    found: Option<(Vec<u8>, i64, i64, bool)>,
) -> Option<(Vec<u8>, i64, i64)> {
    filter_src(found, (id, size_array(size), icon), None)
}

fn filter_src(
    found: Option<(Vec<u8>, i64, i64, bool)>,
    (id, size, icon): (u64, Value, bool),
    resize: Option<&dyn Fn(i64, i64) -> (i64, i64)>,
) -> Option<(Vec<u8>, i64, i64)> {
    if resize.is_none() && !hooks::has_filter("wp_get_attachment_image_src") {
        return found.map(|(url, width, height, _)| (url, width, height));
    }
    let image = found.map_or(Value::Bool(false), |(url, width, height, resized)| {
        Value::Array(vec![
            (Key::Int(0), Value::String(url)),
            (Key::Int(1), Value::Int(width)),
            (Key::Int(2), Value::Int(height)),
            (Key::Int(3), Value::Bool(resized)),
        ])
    });
    let resized = |image: Value| match (resize, &image) {
        (Some(resize), Value::Array(parts)) => {
            let side = |at| parts.iter().find(|(key, _)| *key == Key::Int(at));
            let (Some((_, url)), Some((_, width)), Some((_, height))) = (side(0), side(1), side(2))
            else {
                return image;
            };
            let (width, height) = (width.to_int(), height.to_int());
            if width == 0 || height == 0 {
                return image;
            }
            let (width, height) = resize(width, height);
            Value::Array(vec![
                (Key::Int(0), url.clone()),
                (Key::Int(1), Value::Int(width)),
                (Key::Int(2), Value::Int(height)),
            ])
        }
        _ => image,
    };
    let args = || {
        let id = Value::Int(i64::try_from(id).unwrap_or_default());
        vec![id, size, Value::Bool(icon)]
    };
    let core: Vec<CoreFilter<'_>> = vec![(10, Box::new(&resized))];
    let answer = hooks::apply_filters_among_untyped_with(
        "wp_get_attachment_image_src",
        image.clone(),
        args,
        core,
    );
    let answer = if bounded(&answer) {
        answer
    } else {
        resized(image)
    };
    let source = answer.as_array()?;
    let part = |at| {
        source
            .iter()
            .find(|(key, _)| *key == Key::Int(at))
            .map(|(_, v)| v)
    };
    let url = match part(0) {
        Some(Value::String(url)) => url.clone(),
        _ => return None,
    };
    let side = |at| part(at).map_or(0, Value::to_int);
    Some((url, side(1), side(2)))
}

/// `wp_attachment_is( 'video' )` of an attachment of type `mime` whose
/// `_wp_attached_file` is `file`.
pub fn is_video(file: &[u8], mime: &str) -> bool {
    !is_empty_string(file)
        && (mime.starts_with("video/") || mime == "import" && video_extension(file))
}

/// `wp_get_attachment_image_srcset( $id, $size )`: `None` for `false`.
pub fn srcset_of(site: &dyn Site, id: u64, size: Size<'_>) -> Option<String> {
    let (url, width, height) = src_filtered(site, id, size, None)?;
    let side = |side: i64| i64::try_from(side.unsigned_abs()).unwrap_or(i64::MAX);
    let meta = metadata(site, id)?;
    srcset(
        (side(width), side(height)),
        &url,
        &meta,
        &uploads_url(site),
        id,
    )
}

/// `image_downsize()` for a named size: the URL, width and height.
pub fn image_downsize(site: &dyn Site, id: u64, size: &str) -> Option<(Vec<u8>, i64, i64)> {
    downsize(site, id, Size::Named(size))
}

/// `image_downsize()` for any `size`.
pub(crate) fn downsize(site: &dyn Site, id: u64, size: Size<'_>) -> Option<(Vec<u8>, i64, i64)> {
    image_src(site, id, size).map(|(url, width, height, _)| (url, width, height))
}

/// `wp_get_attachment_image_src( $id, $size )`, without its filter: the
/// URL, width and height, and whether a stored size took the original's place.
pub fn image_src(site: &dyn Site, id: u64, size: Size<'_>) -> Option<(Vec<u8>, i64, i64, bool)> {
    let post = site
        .post(id)
        .filter(|post| post.post_type == "attachment")?;
    let mut url = attachment_url(site, id)?;
    let meta = metadata(site, id).unwrap_or_default();
    // `image_get_intermediate_size()` reads the metadata of its own.
    if hooks::has_filter("wp_get_attachment_metadata") {
        metadata(site, id);
    }
    let is_image = attachment_is_image(site, &post);
    let mut name = wp_basename(&url);
    let (mut width, mut height) = (0, 0);
    let mut intermediate = false;
    let use_size = |sized: &Value, url: &mut Vec<u8>, name: &mut Vec<u8>| {
        let file = sized
            .get_str("file")
            .map(Value::to_php_string)
            .unwrap_or_default();
        *url = replace(url, name, &file);
        *name = file;
        dimensions(sized)
    };
    if !is_image {
        let full = meta
            .get_path(&["sizes", "full"])
            .filter(|full| !full.is_empty())?;
        (width, height) = use_size(full, &mut url, &mut name);
    }
    let edit = site.is_admin();
    match size {
        Size::Named(named) => {
            let stored = meta
                .get_path(&["sizes", named])
                .filter(|sized| !sized.is_empty());
            let given = Value::String(named.as_bytes().to_vec());
            if let Some(sized) = stored
                .and_then(|sized| filtered_intermediate(sized.clone(), (id, &meta, &url), &given))
            {
                (width, height) = use_size(&sized, &mut url, &mut name);
                intermediate = true;
            } else if let Some(thumb) = old_thumbnail(site, id, named, &meta) {
                let (file, sides) = thumb;
                url = replace(&url, &name, &file);
                (width, height) = sides;
                intermediate = true;
            }
        }
        Size::Dimensions {
            width: max_width,
            height: max_height,
            original_ratio,
        } => {
            if let Some(sized) = best_size(&meta, max_width, max_height, original_ratio) {
                let (w, h) = dimensions(sized);
                let (w, h) = constrain_for_editor(site, (w, h), size, edit);
                let mut data = sized.clone();
                wp_array_set(&mut data, &["width"], Value::Int(w));
                wp_array_set(&mut data, &["height"], Value::Int(h));
                let given = Value::Array(vec![
                    (Key::Int(0), Value::Int(max_width)),
                    (Key::Int(1), Value::Int(max_height)),
                ]);
                if let Some(sized) = filtered_intermediate(data, (id, &meta, &url), &given) {
                    (width, height) = use_size(&sized, &mut url, &mut name);
                    intermediate = true;
                }
            }
        }
    }
    let isset = |key| isset(meta.get_str(key));
    if width == 0 && height == 0 && isset("width") && isset("height") {
        (width, height) = dimensions(&meta);
    }
    let (width, height) = constrain_for_editor(site, (width, height), size, edit);
    Some((url, width, height, intermediate))
}

/// What `image_get_intermediate_size()` ends with: the stored size `data`
/// with its `path` and `url`, through the `image_get_intermediate_size`
/// filter, `None` where that answers a falsy value.
fn filtered_intermediate(
    data: Value,
    (id, meta, attachment_url): (u64, &Value, &[u8]),
    size: &Value,
) -> Option<Value> {
    if !hooks::has_filter("image_get_intermediate_size") {
        return Some(data);
    }
    let mut data = data;
    let file = data.get_str("file").map(Value::to_php_string);
    let attached = meta.get_str("file").map(Value::to_php_string);
    let path = data.get_str("path");
    if let (true, Some(file), Some(attached)) = (
        path.is_none_or(Value::is_empty),
        file.filter(|file| !file.is_empty()),
        attached.filter(|attached| !attached.is_empty()),
    ) {
        let join = |base: &[u8], file: &[u8]| [untrailingslashit(base), b"/", file].concat();
        let path = join(dirname(&attached), &file);
        let url = join(dirname(attachment_url), &file);
        wp_array_set(&mut data, &["path"], Value::String(path));
        wp_array_set(&mut data, &["url"], Value::String(url));
    }
    let id = Value::Int(i64::try_from(id).unwrap_or_default());
    let data = hooks::apply_filters("image_get_intermediate_size", data, &[&id, size]);
    (!data.is_empty()).then_some(data)
}

/// The old `thumb` of the metadata, which `image_downsize()` falls back to
/// for the size `thumbnail`: its file name, taken within the attached
/// file's folder as PHP replaces the name, and its width and height where
/// the file is there and is an image.
fn old_thumbnail(
    site: &dyn Site,
    id: u64,
    size: &str,
    meta: &Value,
) -> Option<(Vec<u8>, (i64, i64))> {
    let Some(Value::String(thumb)) = meta.get_str("thumb").filter(|_| size == "thumbnail") else {
        return None;
    };
    let attached = site.post_meta(id, "_wp_attached_file")?;
    let thumb = wp_basename(thumb);
    // A path outside the uploads is not read; a bare folder is no image.
    if is_empty_string(&thumb) || attached.first() == Some(&b'/') {
        return None;
    }
    let file = replace(&attached, &wp_basename(&attached), &thumb);
    let (width, height) = site.upload_image_size(&file)?;
    Some((thumb, (i64::from(width), i64::from(height))))
}

/// `image_get_intermediate_size()` for a width and height: the stored size
/// of exactly that size, else the smallest at least as large in the same
/// ratio (or in the original's, for `original_ratio`), else the thumbnail
/// when both fit within its width, as PHP compares them.
fn best_size(meta: &Value, width: i64, height: i64, original_ratio: bool) -> Option<&Value> {
    let sizes = meta.get_str("sizes").filter(|sizes| !sizes.is_empty())?;
    let full = sizes.get_str("full");
    let original = match full {
        Some(full) if !isset(meta.get_str("file")) && isset(Some(full)) => dimensions(full),
        _ => dimensions(meta),
    };
    let mut candidates = std::collections::BTreeMap::new();
    for (_, sized) in sizes.as_array().unwrap_or_default() {
        let (w, h) = dimensions(sized);
        if (w, h) == (width, height) {
            candidates.insert(w.saturating_mul(h), sized);
            break;
        }
        if w >= width && h >= height {
            let same_ratio = if original_ratio {
                matches_ratio(w, h, original.0, original.1)
            } else {
                matches_ratio(w, h, width, height)
            };
            if same_ratio {
                candidates.insert(w.saturating_mul(h), sized);
            }
        }
    }
    if let Some((_, best)) = candidates.pop_first() {
        return Some(best);
    }
    let thumbnail = sizes
        .get_str("thumbnail")
        .filter(|thumbnail| !thumbnail.is_empty())?;
    // PHP checks the height against the thumbnail's width too.
    let thumbnail_width = dimensions(thumbnail).0;
    (width <= thumbnail_width && height <= thumbnail_width).then_some(thumbnail)
}

/// An image's `width` and `height` as integers.
fn dimensions(image: &Value) -> (i64, i64) {
    let get = |key| image.get_str(key).map_or(0, Value::to_int);
    (get("width"), get("height"))
}

/// `image_constrain_size_for_editor()` in the `edit` context, which also
/// narrows a size a theme or an extension added to the content width.
pub fn image_constrain_size_for_edit(
    site: &dyn Site,
    (width, height): (i64, i64),
    size: &str,
) -> (i64, i64) {
    constrain_for_editor(site, (width, height), Size::Named(size), true)
}

/// `image_constrain_size_for_editor()`, in the `edit` context when `edit`.
fn constrain_for_editor(
    site: &dyn Site,
    (width, height): (i64, i64),
    size: Size<'_>,
    edit: bool,
) -> (i64, i64) {
    let (max_width, max_height) = match size {
        Size::Named(size) => named_maximum(site, (width, height), size, edit),
        Size::Dimensions {
            width: max_width,
            height: max_height,
            ..
        } => (max_width, max_height),
    };
    let max = Value::Array(vec![
        (Key::Int(0), Value::Int(max_width)),
        (Key::Int(1), Value::Int(max_height)),
    ]);
    let wanted = match size {
        Size::Named(size) => Value::String(size.as_bytes().to_vec()),
        Size::Dimensions { width, height, .. } => Value::Array(vec![
            (Key::Int(0), Value::Int(width)),
            (Key::Int(1), Value::Int(height)),
        ]),
    };
    let context = Value::String(if edit {
        b"edit".to_vec()
    } else {
        b"display".to_vec()
    });
    let max = hooks::apply_filters("editor_max_image_size", max, &[&wanted, &context]);
    let (max_width, max_height) = pair(&max);
    constrain_dimensions(width, height, max_width, max_height)
}

/// `list( $a, $b ) = $value`: the integers at 0 and 1, 0 where missing.
fn pair(value: &Value) -> (i64, i64) {
    let at = |at| value.get(&Key::Int(at)).map_or(0, Value::to_int);
    (at(0), at(1))
}

/// The width and height `image_constrain_size_for_editor()` allows a named
/// size, before `editor_max_image_size`.
fn named_maximum(
    site: &dyn Site,
    (width, height): (i64, i64),
    size: &str,
    edit: bool,
) -> (i64, i64) {
    let option = |name: &str| Value::String(site.option(name).unwrap_or_default()).to_int();
    match size {
        "thumb" | "thumbnail" => match (option("thumbnail_size_w"), option("thumbnail_size_h")) {
            (0, 0) => (128, 96),
            max => max,
        },
        "medium" | "medium_large" | "large" => {
            let width = option(&format!("{size}_size_w"));
            let height = option(&format!("{size}_size_h"));
            // A theme's `$content_width` narrows the two larger.
            match site.content_width() {
                content if content > 0 && size != "medium" => (width.min(content), height),
                _ => (width, height),
            }
        }
        // The sizes a theme or an extension added, and then the two core adds
        // with `add_image_size()` when none registered the name again.
        _ => match hyscribe_model::image_sizes::find(&site.added_image_sizes(), size) {
            Some(added) => {
                let width = i64::from(added.width);
                // Only in the admin: a theme's authors know what they do.
                match site.content_width() {
                    content if content > 0 && edit => (width.min(content), i64::from(added.height)),
                    _ => (width, i64::from(added.height)),
                }
            }
            None => match size {
                "1536x1536" => (1536, 1536),
                "2048x2048" => (2048, 2048),
                _ => (width, height),
            },
        },
    }
}

/// `wp_constrain_dimensions()`.
pub fn constrain_dimensions(
    width: i64,
    height: i64,
    max_width: i64,
    max_height: i64,
) -> (i64, i64) {
    if max_width == 0 && max_height == 0 {
        return (width, height);
    }
    let (w, h) = constrained(width, height, max_width, max_height);
    let given = Value::Array(vec![
        (Key::Int(0), Value::Int(w)),
        (Key::Int(1), Value::Int(h)),
    ]);
    let args = [width, height, max_width, max_height].map(Value::Int);
    let args: Vec<&dyn std::any::Any> = args.iter().map(|arg| arg as &dyn std::any::Any).collect();
    pair(&hooks::apply_filters(
        "wp_constrain_dimensions",
        given,
        &args,
    ))
}

/// `wp_constrain_dimensions()` before its filter.
fn constrained(width: i64, height: i64, max_width: i64, max_height: i64) -> (i64, i64) {
    let ratio =
        |current: i64, max: i64| (max > 0 && current > max).then(|| max as f64 / current as f64);
    let (width_ratio, height_ratio) = (ratio(width, max_width), ratio(height, max_height));
    let (w_ratio, h_ratio) = (width_ratio.unwrap_or(1.0), height_ratio.unwrap_or(1.0));
    let (smaller, larger) = (w_ratio.min(h_ratio), w_ratio.max(h_ratio));
    let scaled = |value: i64, ratio: f64| (value as f64 * ratio).round() as i64;
    let ratio = if scaled(width, larger) > max_width || scaled(height, larger) > max_height {
        smaller
    } else {
        larger
    };
    let mut w = scaled(width, ratio).max(1);
    let mut h = scaled(height, ratio).max(1);
    // Round up a dimension one short of its limit.
    if width_ratio.is_some() && w == max_width - 1 {
        w = max_width;
    }
    if height_ratio.is_some() && h == max_height - 1 {
        h = max_height;
    }
    (w, h)
}

/// `wp_image_matches_ratio()`: within a pixel once the larger is scaled to
/// the smaller's width.
pub fn matches_ratio(width: i64, height: i64, other_width: i64, other_height: i64) -> bool {
    let mut pair = [(width, height), (other_width, other_height)];
    pair.sort_unstable();
    let [(small_width, small_height), (large_width, large_height)] = pair;
    let (scaled_width, scaled_height) =
        constrain_dimensions(large_width, large_height, small_width, 0);
    scaled_width.abs_diff(small_width) <= 1 && scaled_height.abs_diff(small_height) <= 1
}

/// What an extension's answer to a `wp_calculate_image_*` or
/// `wp_get_attachment_image_src` filter may hold, as encoded: a longer one is
/// not taken and the value goes on as core made it.
const MAX_FILTERED: usize = 64 << 10;

/// Whether `answer` is within [`MAX_FILTERED`].
fn bounded(answer: &Value) -> bool {
    hyscribe_phpser::encode(answer).len() <= MAX_FILTERED
}

/// `array( $width, $height )` as the srcset and sizes filters are given it.
fn size_array((width, height): (i64, i64)) -> Value {
    Value::Array(vec![
        (Key::Int(0), Value::Int(width)),
        (Key::Int(1), Value::Int(height)),
    ])
}

/// The limit `max_srcset_image_width` answers as `$image['width'] > $max`
/// compares: none for an answer that is false, 0 or empty, and for one that
/// is no number, which no width exceeds.
fn width_limit(answer: &Value) -> Option<f64> {
    (answer.is_numeric() && !answer.is_empty()).then(|| answer.to_float())
}

/// `wp_calculate_image_srcset( $size_array, $src, $meta, $id )`, with the
/// 2048 pixel limit and the filters of `wp_calculate_image_srcset_meta`,
/// `max_srcset_image_width` and `wp_calculate_image_srcset`, where `id` is
/// the attachment's or 0.
pub fn srcset(
    size: (i64, i64),
    src: &[u8],
    meta: &Value,
    baseurl: &[u8],
    id: u64,
) -> Option<String> {
    let id = i64::try_from(id).unwrap_or_default();
    let requested = || size_array(size);
    let given = || vec![requested(), Value::String(src.to_vec()), Value::Int(id)];
    let mut own = None;
    if hooks::has_filter("wp_calculate_image_srcset_meta") {
        let answer =
            hooks::apply_filters_taking_any("wp_calculate_image_srcset_meta", meta.clone(), given);
        own = Some(answer).filter(bounded);
    }
    let meta = own.as_ref().unwrap_or(meta);
    let file = meta
        .get_str("file")
        .map(Value::to_php_string)
        .unwrap_or_default();
    // An unset file reads as empty, and no sizes leave one source, too few.
    let sizes = meta.get_str("sizes").and_then(Value::as_array);
    let sizes = sizes.filter(|_| file.len() >= 4)?;
    let (width, height) = size;
    if width < 1 {
        return None;
    }
    let mut candidates: Vec<(i64, i64, Vec<u8>, Vec<u8>)> = sizes
        .iter()
        .filter_map(|(_, image)| {
            image.as_array()?;
            let value = image
                .get_str("width")
                .map(Value::to_php_string)
                .unwrap_or_default();
            let dimension = |key| image.get_str(key).map_or(0, Value::to_int);
            let file = image
                .get_str("file")
                .map(Value::to_php_string)
                .unwrap_or_default();
            Some((dimension("width"), dimension("height"), file, value))
        })
        .collect();
    // The full size, unless a GIF's thumbnail shows it is animated.
    let gif = meta
        .get_path(&["sizes", "thumbnail", "mime-type"])
        .map(Value::to_php_string);
    if gif.as_deref() != Some(b"image/gif") {
        let dimension = |key| meta.get_str(key).map_or(0, Value::to_int);
        let value = meta
            .get_str("width")
            .map(Value::to_php_string)
            .unwrap_or_default();
        candidates.push((
            dimension("width"),
            dimension("height"),
            wp_basename(&file),
            value,
        ));
    } else if contains(src, &file) {
        return None;
    }
    let dirname = relative_path(&file);
    let dirname = if dirname.is_empty() {
        Vec::new()
    } else {
        [dirname, b"/"].concat()
    };
    let base = [untrailingslashit(baseurl), b"/", &dirname].concat();
    let name = wp_basename(src);
    let edit = edit_hash(&name);
    let limit = hooks::has_filter("max_srcset_image_width").then(|| {
        let limit =
            hooks::apply_filters_taking_any("max_srcset_image_width", Value::Int(2048), || {
                vec![requested()]
            });
        width_limit(&limit)
    });
    let limit = limit.unwrap_or(Some(2048.0));
    let mut sources: Vec<(i64, Vec<u8>, Vec<u8>)> = Vec::new();
    let mut matched = false;
    for (image_width, image_height, file, value) in candidates {
        let is_src = !matched && contains(src, &[&dirname[..], &file].concat());
        matched |= is_src;
        // `! strpos()`: a hash at the start counts as missing.
        let edited_away = edit.is_some_and(|hash| find(&file, 0, hash).is_none_or(|at| at == 0));
        let too_wide = limit.is_some_and(|limit| image_width as f64 > limit);
        if edited_away || (too_wide && !is_src) {
            continue;
        }
        if matches_ratio(width, height, image_width, image_height) {
            let source = (image_width, [&base[..], &file].concat(), value);
            if is_src {
                sources.retain(|(w, _, _)| *w != image_width);
                sources.insert(0, source);
            } else if let Some(found) = sources.iter_mut().find(|(w, _, _)| *w == image_width) {
                *found = source;
            } else {
                sources.push(source);
            }
        }
    }
    let mut sources: Vec<Source> = sources
        .into_iter()
        .map(|(_, url, value)| (url, value, b"w".to_vec()))
        .collect();
    if hooks::has_filter("wp_calculate_image_srcset") {
        let listed = sources_value(&sources);
        let answer = hooks::apply_filters_taking_any("wp_calculate_image_srcset", listed, || {
            let mut args = given();
            args.insert(2, meta.clone());
            args
        });
        // What is no array is `false`: no `srcset`.
        if !matches!(answer, Value::Array(_)) {
            return None;
        }
        sources = taken_sources(&answer).unwrap_or(sources);
    }
    if !matched || sources.len() < 2 {
        return None;
    }
    let mut srcset = String::new();
    for (url, value, descriptor) in &sources {
        let url = String::from_utf8_lossy(url).replace(' ', "%20");
        let (value, descriptor) = (
            String::from_utf8_lossy(value),
            String::from_utf8_lossy(descriptor),
        );
        srcset.push_str(&format!("{url} {value}{descriptor}, "));
    }
    // `rtrim( $srcset, ', ' )`.
    Some(srcset.trim_end_matches([',', ' ']).to_string())
}

/// The sources as `wp_calculate_image_srcset` is given them: by width, each
/// with its `url`, `descriptor` and `value`.
fn sources_value(sources: &[(Vec<u8>, Vec<u8>, Vec<u8>)]) -> Value {
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let listed = sources.iter().map(|(url, value, descriptor)| {
        let width = Value::String(value.clone()).to_int();
        let value = match value.iter().all(u8::is_ascii_digit) {
            true => Value::Int(width),
            false => Value::String(value.clone()),
        };
        let source = Value::Array(vec![
            (key("url"), Value::String(url.clone())),
            (key("descriptor"), Value::String(descriptor.clone())),
            (key("value"), value),
        ]);
        (Key::Int(width), source)
    });
    Value::Array(listed.collect())
}

/// A source's URL, value and descriptor.
type Source = (Vec<u8>, Vec<u8>, Vec<u8>);

/// The sources of an array answered to `wp_calculate_image_srcset`: its
/// first 256 entries that are arrays, none where it is longer than
/// [`MAX_FILTERED`]. A part a source lacks is empty, as PHP prints a missing
/// one.
fn taken_sources(answer: &Value) -> Option<Vec<Source>> {
    if !bounded(answer) {
        return None;
    }
    let part = |source: &Value, name: &str| source.get_str(name).map(Value::to_php_string);
    let sources = answer
        .as_array()
        .unwrap_or_default()
        .iter()
        .filter_map(|(_, source)| {
            source.as_array()?;
            let url = part(source, "url").unwrap_or_default();
            let value = part(source, "value").unwrap_or_default();
            Some((url, value, part(source, "descriptor").unwrap_or_default()))
        });
    Some(sources.take(256).collect())
}

/// The `-e` and thirteen digits an edited image's file name carries.
pub(crate) fn edit_hash(name: &[u8]) -> Option<&[u8]> {
    name.windows(15)
        .find(|w| w.starts_with(b"-e") && w.iter().skip(2).all(u8::is_ascii_digit))
}

/// `_wp_get_attachment_relative_path()`.
fn relative_path(file: &[u8]) -> &[u8] {
    let dir = dirname(file);
    if dir == b"." {
        return b"";
    }
    match find(dir, 0, b"wp-content/uploads") {
        Some(at) => {
            let rest = dir.get(at + 18..).unwrap_or_default();
            let start = rest.iter().position(|b| *b != b'/').unwrap_or(rest.len());
            rest.get(start..).unwrap_or_default()
        }
        None => dir,
    }
}

/// The extension of `file` after its last dot, as `wp_check_filetype()`
/// keeps it.
fn extension(file: &[u8]) -> Option<&[u8]> {
    file.rsplit(|b| *b == b'.')
        .next()
        .filter(|e| e.len() < file.len())
}

/// A video extension `wp_attachment_is( 'video' )` accepts for an imported
/// file, compared strictly as the image ones are.
fn video_extension(file: &[u8]) -> bool {
    ["mp4", "m4v", "webm", "ogv", "flv"]
        .iter()
        .any(|e| extension(file) == Some(e.as_bytes()))
}

/// An image extension `wp_attachment_is( 'image' )` accepts for an
/// imported file: after a dot, in lower case, as `wp_check_filetype()`
/// keeps the case it matched and `in_array()` compares it strictly.
fn image_extension(file: &[u8]) -> bool {
    ["jpg", "jpeg", "jpe", "gif", "png", "webp", "avif", "heic"]
        .iter()
        .any(|e| extension(file) == Some(e.as_bytes()))
}

pub mod prepend;

#[cfg(test)]
mod tests;
