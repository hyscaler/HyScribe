// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Media screens: the library, `upload.php`, in its grid and list
//! modes, Add New Media, `media-new.php`, and an attachment's edit screen;
//! with the media library `wp_enqueue_media()` brings to a screen.

use hyscribe_image::subsizes::{Crop, registered_image_subsizes};
use hyscribe_model::hooks::apply_filters;
use hyscribe_phpser::{Key, Value};
use hyscribe_render::date::MONTHS;

use crate::admin_bar::{BarSite, Browser};
use crate::assets::{cookie_path, registered_script_data};
use crate::editor::settings::allowed_mime_types;
use crate::list_table::fill;
use crate::own_types::Labels;
use crate::page::{esc_js, json, object, text};
use crate::posts::PostsSite;

pub(crate) mod attachment;
pub use attachment::EDITABLE;
mod fetch_item;
pub(crate) mod image;
pub mod image_editor;
mod library;
mod query;
mod upload_new;

pub use attachment::{AttachmentArgs, AttachmentSite, attachment_edit, human_readable_duration};
pub use fetch_item::{Item, media_item};
pub use image::site_icon_url;
pub use library::{LibraryArgs, get_media_states, library_mode, upload};
pub use query::{attachments_query, posts_per_page};
pub use upload_new::{NewArgs, media_new};

/// What the Media screens ask of the site beyond the posts list's.
pub trait MediaSite: PostsSite {
    /// `get_available_post_mime_types( 'attachment' )`: the types of the
    /// attachments, each once.
    fn attachment_mime_types(&self) -> Vec<String>;
    /// Whether a post other than `id` has the slug `slug`.
    fn slug_taken(&self, slug: &[u8], id: u64) -> bool;
    /// `wp_filesize()` of an attachment's `_wp_attached_file` when it is
    /// readable, else none: also for a file outside the uploads, which is
    /// never read, and for a site without them.
    fn attached_file_size(&self, file: &[u8]) -> Option<u64>;
}

const MEDIA_TEMPLATES: &str = include_str!("media/media.html");
const MEDIA_VIEWS: &str = include_str!("media/media-views.js");

/// The uploader's buttons and limits, for a browser that can upload.
const UPLOAD: &str = "\t\t\t\t<h2 class=\"upload-instructions drop-instructions\">Drop files to upload</h2>\n\t\t\t\t<p class=\"upload-instructions drop-instructions\">or</p>\n\t\t\t\t<button type=\"button\" class=\"browser button button-hero\" aria-describedby=\"post-upload-info\">Select Files</button>\n\t\t\t</div>\n\n\t\t\t<div class=\"upload-inline-status\"></div>\n\n\t\t\t<div class=\"post-upload-ui\" id=\"post-upload-info\">\n\t\t\t\t\n\t\t\t\t<p class=\"max-upload-size\">\n\t\t\t\t%max_upload%\t\t\t\t</p>\n\n\t\t\t\t<# if ( data.suggestedWidth && data.suggestedHeight ) { #>\n\t\t\t\t\t<p class=\"suggested-dimensions\">\n\t\t\t\t\t\tSuggested image dimensions: {{data.suggestedWidth}} by {{data.suggestedHeight}} pixels.\t\t\t\t\t</p>\n\t\t\t\t<# } #>\n\n\t\t\t\t\t\t\t</div>\n";

/// What the uploader says to a browser that cannot upload.
const NO_UPLOAD: &str = "\t\t\t\t<h2 class=\"upload-instructions\">Your browser cannot upload files</h2>\n\t\t\t\t<p>\n\t\t\t\tThe web browser on your device cannot be used to upload files. You may be able to use the <a href=\"https://apps.wordpress.org/\">native app for your device</a> instead.\t\t\t\t</p>\n\t\t\t</div>\n";

/// The extensions `get_allowed_mime_types()` gives a user who may not post
/// unfiltered HTML.
const EXTENSIONS: &str = "jpg,jpeg,jpe,gif,png,bmp,tiff,tif,webp,avif,ico,heic,heif,heics,heifs,asf,asx,wmv,wmx,wm,avi,divx,flv,mov,qt,mpeg,mpg,mpe,mp4,m4v,ogv,webm,mkv,3gp,3gpp,3g2,3gp2,txt,asc,c,cc,h,srt,csv,tsv,ics,rtx,css,vtt,dfxp,mp3,m4a,m4b,aac,ra,ram,wav,x-wav,ogg,oga,flac,mid,midi,wma,wax,mka,rtf,pdf,class,tar,zip,gz,gzip,rar,7z,psd,xcf,doc,pot,pps,ppt,wri,xla,xls,xlt,xlw,mdb,mpp,docx,docm,dotx,dotm,xlsx,xlsm,xlsb,xltx,xltm,xlam,pptx,pptm,ppsx,ppsm,potx,potm,ppam,sldx,sldm,onetoc,onetoc2,onetmp,onepkg,oxps,xps,odt,odp,ods,odg,odc,odb,odf,wp,wpd,key,numbers,pages";

/// `get_allowed_mime_types()`'s extensions for the current user: `htm`,
/// `html` and `js` too when they may post unfiltered HTML.
fn extensions(site: &dyn PostsSite) -> String {
    if !site.can("unfiltered_html") {
        return EXTENSIONS.into();
    }
    EXTENSIONS
        .replace(",css,", ",css,htm,html,")
        .replace(",rtf,", ",rtf,js,")
}

/// `size_format( $bytes )`, from bytes to exabytes, as far as `i64` goes,
/// comparing as PHP does, in floats.
pub fn size_format(bytes: i64) -> String {
    let units = [
        ("EB", 1i64 << 60),
        ("PB", 1 << 50),
        ("TB", 1 << 40),
        ("GB", 1 << 30),
        ("MB", 1 << 20),
        ("KB", 1 << 10),
    ];
    let (unit, magnitude) = units
        .into_iter()
        .find(|(_, magnitude)| bytes as f64 >= *magnitude as f64)
        .unwrap_or(("B", 1));
    let rounded = (bytes as f64 / magnitude as f64).round() as i64;
    format!("{} {unit}", hyscribe_render::number_format(rounded))
}

/// `wp_max_upload_size()`: `UPLOAD_MAX_SIZE`.
pub(crate) fn max_upload(site: &dyn PostsSite) -> i64 {
    i64::try_from(site.max_upload_size()).unwrap_or(i64::MAX)
}

/// `max_file_size` of plupload's settings: `wp_max_upload_size()` in bytes.
fn max_file_size(site: &dyn PostsSite) -> Value {
    text(&format!("{}b", max_upload(site)))
}

/// The uploader's "Maximum upload file size" line, as
/// `media_upload_form()` and the media templates print it.
fn max_upload_line(site: &dyn PostsSite) -> String {
    format!(
        "Maximum upload file size: {}.",
        size_format(max_upload(site))
    )
}

/// `_device_can_upload()`: not on iOS before 6.
pub(crate) fn can_upload(browser: &Browser) -> bool {
    let agent = String::from_utf8_lossy(browser.user_agent);
    if !browser.is_mobile() || !["iPhone", "iPad", "iPod"].iter().any(|d| agent.contains(d)) {
        return true;
    }
    agent
        .split_once("OS ")
        .filter(|(_, rest)| rest.contains(" like Mac OS X"))
        .and_then(|(_, rest)| {
            rest.split(['_', ' '])
                .next()
                .unwrap_or_default()
                .parse::<u32>()
                .ok()
        })
        .is_some_and(|major| major >= 6)
}

/// Whether plupload must pick one file at a time: iOS 7 in Safari.
fn single_file(browser: &Browser) -> bool {
    let agent = String::from_utf8_lossy(browser.user_agent);
    browser.is_mobile() && agent.contains("OS 7_") && agent.contains("like Mac OS X")
}

/// `wp_plupload_default_settings()`'s data after the registered strings.
fn plupload(site: &dyn PostsSite, browser: &Browser) -> String {
    let ajax = cookie_path(&BarSite::admin_url(site, "async-upload.php"));
    let mut defaults = vec![
        ("file_data_name", text("async-upload")),
        ("url", text(ajax.strip_suffix('/').unwrap_or(&ajax))),
        (
            "filters",
            object(vec![
                ("max_file_size", max_file_size(site)),
                (
                    "mime_types",
                    Value::Array(vec![(
                        Key::Int(0),
                        object(vec![("extensions", text(&extensions(site)))]),
                    )]),
                ),
            ]),
        ),
    ];
    if single_file(browser) {
        defaults.push(("multi_selection", Value::Bool(false)));
    }
    defaults.push((
        "multipart_params",
        object(vec![
            ("action", text("upload-attachment")),
            ("_wpnonce", text(&site.nonce("media-form"))),
        ]),
    ));
    let settings = object(vec![
        ("defaults", object(defaults)),
        (
            "browser",
            object(vec![
                ("mobile", Value::Bool(browser.is_mobile())),
                ("supported", Value::Bool(can_upload(browser))),
            ]),
        ),
        ("limitExceeded", Value::Bool(false)),
    ]);
    format!(
        "{}\nvar _wpPluploadSettings = {};",
        registered_script_data("wp-plupload", "data"),
        json(&settings)
    )
}

/// `get_option( $name )` as text, empty when unset.
fn option(site: &dyn PostsSite, name: &str) -> String {
    String::from_utf8_lossy(&site.option(name).unwrap_or_default()).into_owned()
}

/// `wp_enqueue_media()`'s `_wpMediaViewsL10n`, its settings from the
/// site: the months with attachments newest first among them, and the
/// `post` it is given.
fn media_views(site: &dyn PostsSite, post: Option<(u64, Option<Value>)>) -> String {
    let mut months = site.months("attachment", false);
    months.extend(site.months("attachment", true));
    months.sort_by(|a, b| b.cmp(a));
    months.dedup();
    let months = Value::Array(
        months
            .into_iter()
            .enumerate()
            .map(|(i, (year, month))| {
                let name = MONTHS.get((month as usize).wrapping_sub(1)).copied();
                let name = name.unwrap_or_default();
                let entry = object(vec![
                    ("year", text(&year.to_string())),
                    ("month", text(&month.to_string())),
                    ("text", text(&format!("{name} {year}"))),
                ]);
                (Key::Int(i as i64), entry)
            })
            .collect(),
    );
    let props = object(vec![
        ("link", text(&option(site, "image_default_link_type"))),
        ("align", text(&option(site, "image_default_align"))),
        ("size", text(&option(site, "image_default_size"))),
    ]);
    let scrolling = site.user_option("infinite_scrolling").as_deref() != Some(b"false");
    let post = match post {
        None => object(vec![("id", Value::Int(0))]),
        Some((id, featured)) => {
            let nonce = text(&site.nonce(&format!("update-post_{id}")));
            let mut data = vec![("id", Value::Int(id.cast_signed())), ("nonce", nonce)];
            data.extend(featured.map(|image| ("featuredImageId", image)));
            object(data)
        }
    };
    fill(
        MEDIA_VIEWS,
        &[
            (
                "tab_url",
                json(&text(&BarSite::admin_url(
                    site,
                    "media-upload.php?chromeless=1",
                ))),
            ),
            (
                "nonce:media-send-to-editor",
                site.nonce("media-send-to-editor"),
            ),
            (
                "nonce:set-attachment-thumbnail",
                site.nonce("set-attachment-thumbnail"),
            ),
            ("props", json(&props)),
            (
                "proxy",
                json(&text(&site.fill("%rest_url%oembed/1.0/proxy"))),
            ),
            ("months", json(&months)),
            ("post", json(&post)),
            ("scrolling", u8::from(scrolling).to_string()),
        ],
    )
}

/// A size's `crop` as `wp_get_registered_image_subsizes()` holds it: `true`
/// for a centred crop, else the two positions.
pub(crate) fn crop_value(crop: Crop) -> Value {
    match crop {
        Crop::No => Value::Bool(false),
        Crop::At(x, y) if x == "center" && y == "center" => Value::Bool(true),
        Crop::At(x, y) => Value::Array(vec![(Key::Int(0), text(&x)), (Key::Int(1), text(&y))]),
        Crop::Other(positions) => positions,
    }
}

/// The script `_wp_enqueue_media_upload_pipeline_script()` adds before
/// `media-upload-pipeline`: `wp_get_media_library_upload_settings()` and
/// whether the screen is a block editor.
pub(crate) fn upload_pipeline_script(site: &dyn PostsSite, block_editor: bool) -> String {
    let sizes = registered_image_subsizes(
        &|name| site.option(name).unwrap_or_default(),
        &site.added_image_sizes(),
    );
    let sizes = sizes.into_iter().map(|size| {
        let crop = crop_value(size.crop);
        let entry = object(vec![
            ("width", Value::Int(size.width.into())),
            ("height", Value::Int(size.height.into())),
            ("crop", crop),
        ]);
        (Key::String(size.name.into_bytes()), entry)
    });
    let zero = Value::Array(vec![
        (Key::Int(0), Value::Int(0)),
        (Key::Int(1), Value::Int(0)),
    ]);
    let threshold = apply_filters(
        "big_image_size_threshold",
        2560i64,
        &[&zero, &String::new(), &0i64],
    );
    let depth = apply_filters("image_max_bit_depth", 16i64, &[&16i64]);
    let settings = object(vec![
        ("maxUploadFileSize", Value::Int(max_upload(site).max(0))),
        (
            "allowedMimeTypes",
            allowed_mime_types(site.can("unfiltered_html")),
        ),
        ("allImageSizes", Value::Array(sizes.collect())),
        ("bigImageSizeThreshold", Value::Int(threshold.max(0))),
        (
            "imageStripMeta",
            Value::Bool(apply_filters("image_strip_meta", true, &[])),
        ),
        ("imageMaxBitDepth", Value::Int(depth.max(0))),
        (
            "generateAnimatedImageSubsizes",
            Value::Bool(apply_filters(
                "wp_generate_animated_image_subsizes",
                true,
                &[],
            )),
        ),
        ("isBlockEditor", Value::Bool(block_editor)),
    ]);
    format!(
        "( ( settings ) => {{\n\twindow._wpMediaUploadPipelineSettings = settings;\n}} )( {} );",
        json(&settings)
    )
}

/// `scripts` with the script `wp_enqueue_media_frame_upload()` adds after
/// `media-editor`, on a page answered with the isolation header.
pub(crate) fn with_frame_upload(browser: &Browser, scripts: &[&'static str]) -> Vec<&'static str> {
    let mut out = Vec::with_capacity(scripts.len() + 1);
    for script in scripts {
        out.push(*script);
        if browser.isolated && *script == "media-editor" {
            out.push("media-frame-upload");
        }
    }
    out
}

/// The scripts `wp_enqueue_media()` adds, in its order.
pub const MEDIA_SCRIPTS: [&str; 4] = ["media-editor", "media-audiovideo", "mce-view", "image-edit"];

/// The styles `wp_enqueue_media()` adds.
pub const MEDIA_STYLES: [&str; 2] = ["media-views", "imgareaselect"];

/// `wp_enqueue_media()` for a `post` (ID, and image where it may have one):
/// the footer's media templates and the data of the scripts it adds.
pub fn enqueue_media(
    site: &dyn PostsSite,
    browser: &Browser,
    post: Option<(u64, Option<Value>)>,
) -> (String, [(&'static str, String); 3]) {
    let blogname = option(site, "blogname");
    enqueue_media_titled(site, browser, post, &blogname)
}

/// `wp_enqueue_media()` with `blogname` as the site icon's preview prints
/// the title: the Customizer's, which previews a changeset's.
pub fn enqueue_media_titled(
    site: &dyn PostsSite,
    browser: &Browser,
    post: Option<(u64, Option<Value>)>,
    blogname: &str,
) -> (String, [(&'static str, String); 3]) {
    let upload = if can_upload(browser) {
        UPLOAD.replace("%max_upload%", &max_upload_line(site))
    } else {
        NO_UPLOAD.into()
    };
    let templates = site.fill(&fill(
        MEDIA_TEMPLATES,
        &[("title", esc_js(blogname)), ("upload", upload)],
    ));
    let script_data = [
        ("media-views", media_views(site, post)),
        ("wp-plupload", plupload(site, browser)),
        ("mce-view", mce_view_data()),
    ];
    (templates, script_data)
}

/// What `array_keys()` answers for a key `tag`: PHP stores a canonical
/// decimal integer string as an integer key.
fn array_key(tag: &str) -> Value {
    let digits = tag.strip_prefix('-').unwrap_or(tag);
    let decimal = !digits.is_empty()
        && digits.bytes().all(|byte| byte.is_ascii_digit())
        && (!digits.starts_with('0') || tag == "0");
    match tag.parse::<i64>() {
        Ok(number) if decimal => Value::Int(number),
        _ => text(tag),
    }
}

/// `mceViewL10n` with the registered shortcodes' tags.
fn mce_view_data() -> String {
    let data = json(&object(vec![("shortcodes", shortcode_keys())]));
    format!("var mceViewL10n = {data};")
}

/// `array_keys( $shortcode_tags )`: the shortcodes core adds, then an
/// extension's.
fn shortcode_keys() -> Value {
    let core = [
        "wp_caption",
        "caption",
        "gallery",
        "playlist",
        "audio",
        "video",
        "embed",
    ];
    let own = hyscribe_model::hooks::shortcode_tags();
    let mut keys: Vec<Value> = Vec::new();
    for tag in core.into_iter().chain(own.iter().map(String::as_str)) {
        let key = array_key(tag);
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    let numbered = keys.into_iter().enumerate();
    Value::Array(numbered.map(|(i, key)| (Key::Int(i as i64), key)).collect())
}

/// `wordCountL10n`, of the site's language, which counts words.
pub(crate) fn word_count_data() -> String {
    let data = json(&object(vec![
        ("type", text("words")),
        ("shortcodes", shortcode_keys()),
    ]));
    format!("var wordCountL10n = {data};")
}

/// `data` of [`enqueue_media`] with the `labels` of the post's type.
pub(crate) fn labelled(
    data: [(&'static str, String); 3],
    labels: &Labels,
) -> [(&'static str, String); 3] {
    let posts = Labels::defaults(false);
    let named = |labels: &Labels| {
        [
            ("insertIntoPost", &labels.insert_into_item),
            ("uploadedToThisPost", &labels.uploaded_to_this_item),
            ("setFeaturedImageTitle", &labels.featured_image),
            ("setFeaturedImage", &labels.set_featured_image),
        ]
        .map(|(key, label)| format!("\"{key}\":{}", json(&text(label))))
    };
    let pairs: Vec<_> = named(&posts).into_iter().zip(named(labels)).collect();
    data.map(|(handle, data)| {
        let fill = |data: String, (from, to): &(String, String)| data.replace(from, to);
        (handle, pairs.iter().fold(data, fill))
    })
}

#[cfg(test)]
pub(crate) mod content;
#[cfg(test)]
pub(crate) mod tests;
