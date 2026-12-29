// SPDX-License-Identifier: AGPL-3.0-or-later

//! What `WP_Customize_Manager::register_controls()` registers and
//! `customize_pane_settings()` prints (ADR 0037): core's panel, sections,
//! settings and controls over the site's reads, as the pane's script.

use hyscribe_admin::customize::Enqueue;
use hyscribe_admin::nav_menus::customize::Templates;
use hyscribe_kses::esc_html;
use hyscribe_phpser::{Key, Value, wp_array_set};
use hyscribe_render::formatting::html_entity_decode_quotes;
use hyscribe_render::head::json_hex_tag;

use hyscribe_ext::CustomizeKind;

use super::controls::{self, Attrs, Field};
use super::env::{Env, Fetched};
use super::menus;
use super::own;
use super::preview::{Preview, Previewed};
use super::widgets::{self, Panel};
use crate::customize::settings::{self, Core, Kind as Storage, Reads as _};
use crate::extensions::customize::Entry;

/// What a request gives the pane.
pub(super) struct Inputs {
    pub(super) uuid: String,
    pub(super) preview_url: String,
    pub(super) return_url: String,
    /// The request's URI, which the widgets' forms link to.
    pub(super) uri: String,
    /// Whether the user edits in the visual editor.
    pub(super) rich: bool,
    /// `autofocus[panel|section|control]`, the strings of them.
    pub(super) autofocus: Vec<(&'static str, String)>,
    /// `current_time( 'mysql' )`.
    pub(super) date: String,
    /// `floor( microtime( true ) * 1000 )`.
    pub(super) millis: i64,
    /// `wp_is_mobile()` and `$wp_customize->is_ios()`.
    pub(super) mobile: bool,
    pub(super) ios: bool,
    /// The changeset the screen opens, and else the auto-draft it offers to restore.
    pub(super) changeset: Option<super::env::Changeset>,
    pub(super) restorable: Option<String>,
}

/// The page's pane.
pub(super) struct Pane {
    /// `customize_pane_settings()`'s output.
    pub(super) script: String,
    /// What the controls' `enqueue()` adds.
    pub(super) enqueues: Vec<Enqueue>,
    /// The Widgets panel's data, as JSON, and the markup of the widgets to
    /// add.
    pub(super) widgets: Option<(String, String)>,
    /// The Menus panel's data, as JSON, and what its templates are filled
    /// with.
    pub(super) menus: String,
    pub(super) menu_templates: Templates,
    /// The number of the last control made.
    pub(super) controls: i64,
    /// Whether the header image templates are printed.
    pub(super) header_templates: bool,
    /// `get_option( 'blogname' )`, as the changeset previews it.
    pub(super) title: String,
    /// Whether the changeset previews the site icon, which the page's head
    /// would print.
    pub(super) icon_previewed: bool,
}

/// How a control draws.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Text,
    Url,
    Checkbox,
    Radio,
    Select,
    DropdownPages,
    SiteIcon,
    Cropped,
    Color,
    Media,
    Header,
    Background,
    BackgroundPosition,
    CodeEditor,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Text => "text",
            Kind::Url => "url",
            Kind::Checkbox => "checkbox",
            Kind::Radio => "radio",
            Kind::Select => "select",
            Kind::DropdownPages => "dropdown-pages",
            Kind::SiteIcon => "site_icon",
            Kind::Cropped => "cropped_image",
            Kind::Color => "color",
            Kind::Media => "media",
            Kind::Header => "header",
            Kind::Background => "background",
            Kind::BackgroundPosition => "background_position",
            Kind::CodeEditor => "code_editor",
        }
    }
}

struct Control {
    id: &'static str,
    kind: Kind,
    section: String,
    priority: i64,
    label: String,
    description: String,
    settings: Vec<(&'static str, String)>,
    choices: &'static [(&'static str, &'static str)],
    instance: usize,
    active: bool,
    /// What a theme adds to its `to_json()`.
    extra: Value,
}

struct Section {
    id: &'static str,
    /// The panel it is in, empty for none.
    panel: String,
    priority: i64,
    title: String,
    description: String,
    hidden_description: bool,
    supports: &'static [&'static str],
    active: bool,
    instance: usize,
}

const PRESETS: &[(&str, &str)] = &[
    ("default", "Default"),
    ("fill", "Fill Screen"),
    ("fit", "Fit to Screen"),
    ("repeat", "Repeat"),
    ("custom", "Custom"),
];
const SIZES: &[(&str, &str)] = &[
    ("auto", "Original"),
    ("contain", "Fit to Screen"),
    ("cover", "Fill Screen"),
];
const FRONT: &[(&str, &str)] = &[("posts", "Your latest posts"), ("page", "A static page")];
const NONE: &[(&str, &str)] = &[];
const CSS_DESCRIBED_BY: &str = "editor-keyboard-trap-help-1 editor-keyboard-trap-help-2 editor-keyboard-trap-help-3 editor-keyboard-trap-help-4";

const FRONT_DESCRIPTION: &str = "You can choose what&#8217;s displayed on the homepage of your site. It can be posts in reverse chronological order (classic blog), or a fixed/static page. To set a static homepage, you first need to create two Pages. One will become the homepage, and the other will be where your posts are displayed.";
const SITE_ICON_DESCRIPTION: &str = "<p>The Site Icon is what you see in browser tabs, bookmark bars, and within mobile apps. It should be square and at least <strong>512 by 512</strong> pixels.</p>";
const THEMES_DESCRIPTION: &str = "<p>Looking for a theme? You can search or browse the WordPress.org theme directory, install and preview themes, then activate them right here.</p><p>While previewing a new theme, you can continue to tailor things like widgets and menus, and explore theme-specific options.</p>";

pub(super) fn s(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

pub(super) fn int(number: i64) -> Value {
    Value::Int(number)
}

pub(super) fn object(entries: Vec<(&str, Value)>) -> Value {
    Value::Array(
        entries
            .into_iter()
            .map(|(key, value)| (Key::String(key.as_bytes().to_vec()), value))
            .collect(),
    )
}

fn list(items: Vec<Value>) -> Value {
    Value::Array(
        items
            .into_iter()
            .enumerate()
            .map(|(at, value)| (Key::Int(at as i64), value))
            .collect(),
    )
}

pub(super) fn text(value: &Value) -> String {
    String::from_utf8_lossy(&value.to_php_string()).into_owned()
}

fn json(value: &Value) -> String {
    String::from_utf8_lossy(&json_hex_tag(value)).into_owned()
}

/// `absint( get_theme_support( ... ) )`.
fn absint(env: &dyn Env, feature: &str, key: &str) -> i64 {
    let value = env.support(feature, key);
    value.to_int().max(0)
}

/// The sections `register_controls()` adds, whether the site shows them or
/// not.
fn sections(env: &dyn Env, video: bool) -> Vec<Section> {
    let mut css = String::from(
        "<p>Add your own CSS code here to customize the appearance and layout of your site. <a href=\"https://developer.wordpress.org/advanced-administration/wordpress/css/\" class=\"external-link\" target=\"_blank\">Learn more about CSS<span class=\"screen-reader-text\"> (opens in a new tab)</span></a></p><p id=\"editor-keyboard-trap-help-1\">When using a keyboard to navigate:</p><ul><li id=\"editor-keyboard-trap-help-2\">In the editing area, the Tab key enters a tab character.</li><li id=\"editor-keyboard-trap-help-3\">To move away from this area, press the Esc key followed by the Tab key.</li><li id=\"editor-keyboard-trap-help-4\">Screen reader users: when in forms mode, you may need to press the Esc key twice.</li></ul>",
    );
    if env.syntax_highlighting() {
        let profile = hyscribe_kses::esc_url(env.profile_url().as_bytes());
        css.push_str(&format!(
            "<p>The edit field automatically highlights code syntax. You can disable this in your <a href=\"{}\" class=\"external-link\" target=\"_blank\">user profile<span class=\"screen-reader-text\"> (opens in a new tab)</span></a> to work in plain text mode.</p>",
            String::from_utf8_lossy(&profile)
        ));
    }
    css.push_str("<p class=\"section-description-buttons\"><button type=\"button\" class=\"button-link section-description-close\">Close</button></p>");
    let plain = |id, priority, title: &str, instance| Section {
        id,
        panel: String::new(),
        priority,
        title: title.into(),
        description: String::new(),
        hidden_description: false,
        supports: &[],
        active: true,
        instance,
    };
    vec![
        plain("title_tagline", 20, "Site Identity", 3),
        plain("colors", 40, "Colors", 4),
        Section {
            title: if video {
                "Header Media"
            } else {
                "Header Image"
            }
            .into(),
            description: if video {
                "<p>If you add a video, the image will be used as a fallback while the video loads.</p>".into()
            } else {
                String::new()
            },
            supports: &["custom-header"],
            ..plain("header_image", 60, "", 5)
        },
        Section {
            supports: &["custom-background"],
            ..plain("background_image", 80, "Background Image", 6)
        },
        Section {
            description: FRONT_DESCRIPTION.into(),
            active: env.has_pages(),
            ..plain("static_front_page", 120, "Homepage Settings", 7)
        },
        Section {
            description: css,
            hidden_description: true,
            ..plain("custom_css", 200, "Additional CSS", 8)
        },
    ]
}

/// The theme's recommended video size, `<strong>` marked.
fn video_description(width: i64, height: i64) -> String {
    let prefix = "Upload your video in <code>.mp4</code> format and minimize its file size for best results. Your theme recommends";
    if width > 0 && height > 0 {
        format!("{prefix} dimensions of <strong>{width} &times; {height}</strong> pixels.")
    } else if width > 0 {
        format!("{prefix} a width of <strong>{width}</strong> pixels.")
    } else {
        format!("{prefix} a height of <strong>{height}</strong> pixels.")
    }
}

/// The controls `register_controls()` adds, in its order, numbered as
/// `WP_Customize_Control` counts its instances.
fn controls(env: &dyn Env, video: bool, stylesheet: &str) -> Vec<Control> {
    let mut all: Vec<Control> = Vec::new();
    let mut add = |id,
                   kind,
                   section: &'static str,
                   priority,
                   label: &'static str,
                   description: String,
                   settings: Vec<(&'static str, String)>,
                   choices,
                   active| {
        let instance = all.len() + 1;
        all.push(Control {
            id,
            kind,
            section: String::from(section),
            priority,
            label: String::from(label),
            description,
            settings,
            choices,
            instance,
            active,
            extra: Value::Null,
        });
    };
    let one = |id: &str| vec![("default", id.to_string())];
    add(
        "blogname",
        Kind::Text,
        "title_tagline",
        10,
        "Site Title",
        String::new(),
        one("blogname"),
        NONE,
        true,
    );
    add(
        "blogdescription",
        Kind::Text,
        "title_tagline",
        10,
        "Tagline",
        String::new(),
        one("blogdescription"),
        NONE,
        true,
    );
    if !env.supports(&["custom-header", "header-text"]) {
        add(
            "header_text",
            Kind::Checkbox,
            "title_tagline",
            10,
            "Display Site Title and Tagline",
            String::new(),
            one("header_text"),
            NONE,
            true,
        );
    }
    add(
        "site_icon",
        Kind::SiteIcon,
        "title_tagline",
        60,
        "Site Icon",
        SITE_ICON_DESCRIPTION.into(),
        one("site_icon"),
        NONE,
        true,
    );
    add(
        "custom_logo",
        Kind::Cropped,
        "title_tagline",
        8,
        "Logo",
        String::new(),
        one("custom_logo"),
        NONE,
        true,
    );
    add(
        "display_header_text",
        Kind::Checkbox,
        "title_tagline",
        40,
        "Display Site Title and Tagline",
        String::new(),
        one("header_textcolor"),
        NONE,
        true,
    );
    add(
        "header_textcolor",
        Kind::Color,
        "colors",
        10,
        "Header Text Color",
        String::new(),
        one("header_textcolor"),
        NONE,
        true,
    );
    add(
        "background_color",
        Kind::Color,
        "colors",
        10,
        "Background Color",
        String::new(),
        one("background_color"),
        NONE,
        true,
    );
    let description = if video {
        video_description(
            absint(env, "custom-header", "width"),
            absint(env, "custom-header", "height"),
        )
    } else {
        String::new()
    };
    add(
        "header_video",
        Kind::Media,
        "header_image",
        10,
        "Header Video",
        description,
        one("header_video"),
        NONE,
        video_active(env),
    );
    add(
        "external_header_video",
        Kind::Url,
        "header_image",
        10,
        "",
        "Or, enter a YouTube URL:".into(),
        one("external_header_video"),
        NONE,
        video_active(env),
    );
    add(
        "header_image",
        Kind::Header,
        "header_image",
        10,
        "Header Image",
        String::new(),
        vec![
            ("default", "header_image".to_string()),
            ("data", "header_image_data".to_string()),
        ],
        NONE,
        true,
    );
    add(
        "background_image",
        Kind::Background,
        "background_image",
        10,
        "Background Image",
        String::new(),
        one("background_image"),
        NONE,
        true,
    );
    add(
        "background_preset",
        Kind::Select,
        "background_image",
        10,
        "Preset",
        String::new(),
        one("background_preset"),
        PRESETS,
        true,
    );
    add(
        "background_position",
        Kind::BackgroundPosition,
        "background_image",
        10,
        "Image Position",
        String::new(),
        vec![
            ("x", "background_position_x".to_string()),
            ("y", "background_position_y".to_string()),
        ],
        NONE,
        true,
    );
    add(
        "background_size",
        Kind::Select,
        "background_image",
        10,
        "Image Size",
        String::new(),
        one("background_size"),
        SIZES,
        true,
    );
    add(
        "background_repeat",
        Kind::Checkbox,
        "background_image",
        10,
        "Repeat Background Image",
        String::new(),
        one("background_repeat"),
        NONE,
        true,
    );
    add(
        "background_attachment",
        Kind::Checkbox,
        "background_image",
        10,
        "Scroll with Page",
        String::new(),
        one("background_attachment"),
        NONE,
        true,
    );
    add(
        "show_on_front",
        Kind::Radio,
        "static_front_page",
        10,
        "Your homepage displays",
        String::new(),
        one("show_on_front"),
        FRONT,
        true,
    );
    add(
        "page_on_front",
        Kind::DropdownPages,
        "static_front_page",
        10,
        "Homepage",
        String::new(),
        one("page_on_front"),
        NONE,
        true,
    );
    add(
        "page_for_posts",
        Kind::DropdownPages,
        "static_front_page",
        10,
        "Posts page",
        String::new(),
        one("page_for_posts"),
        NONE,
        true,
    );
    add(
        "custom_css",
        Kind::CodeEditor,
        "custom_css",
        10,
        "CSS code",
        String::new(),
        one(&settings::custom_css_id(stylesheet)),
        NONE,
        true,
    );
    all
}

/// `is_header_video_active()` as the Customizer's own page asks it, which is
/// no front page: not where the theme's callback is core's `is_front_page`.
fn video_active(env: &dyn Env) -> bool {
    let callback = env.support("custom-header", "video-active-callback");
    let name = text(&callback);
    name.is_empty() || name != "is_front_page"
}

/// The value of a core setting as the pane holds it: stored, else its
/// default. Additional CSS is a post, which the pane does not print.
pub(super) fn value(env: &dyn Env, core: &Core) -> Value {
    match core.kind {
        Storage::ThemeMod => env
            .theme_mod(core.id)
            .unwrap_or_else(|| core.default_value(env)),
        Storage::Option => match env.option(core.id) {
            Value::Bool(false) => core.default_value(env),
            stored => stored,
        },
        Storage::CustomCss => Value::String(Vec::new()),
    }
}

/// `WP_Customize_Setting::js_value()`.
fn js_value(core: &Core, value: Value) -> Value {
    match core.for_js(value) {
        Value::String(bytes) => Value::String(html_entity_decode_quotes(&bytes)),
        other => other,
    }
}

/// Whether the user and the theme let the setting be.
fn available(env: &dyn Env, core: &Core) -> bool {
    core.registered(env) && core.supported(env) && env.can(core.capability)
}

fn section_json(
    section: &Section,
    (panel, kind): (Option<&str>, &str),
    action: &str,
    extra: Vec<(&str, Value)>,
) -> Value {
    let mut entries = vec![
        ("id", s(section.id)),
        ("description", s(&section.description)),
        ("priority", int(section.priority)),
        ("panel", s(panel.unwrap_or(&section.panel))),
        ("type", s(kind)),
        (
            "description_hidden",
            Value::Bool(section.hidden_description),
        ),
        ("title", s(&own::decoded(&section.title))),
        ("content", s("")),
        ("active", Value::Bool(section.active)),
        ("instanceNumber", int(section.instance as i64)),
        ("customizeAction", s(action)),
    ];
    entries.extend(extra);
    object(entries)
}

const BUTTONS: [(&str, &str); 7] = [
    ("select", "Select image"),
    ("change", "Change image"),
    ("default", "Default"),
    ("remove", "Remove"),
    ("placeholder", "No image selected"),
    ("frame_title", "Select image"),
    ("frame_button", "Choose image"),
];

fn button_labels(kind: Kind, mime: &str) -> Value {
    let mut entries: Vec<(&str, Value)> = Vec::new();
    let logo = kind == Kind::Cropped;
    for (key, label) in BUTTONS {
        let label = match (mime, logo) {
            ("video" | "audio", _) => label.replace("image", mime),
            ("", _) => label.replace("image", "file"),
            (_, true) => label.replace("image", "logo"),
            _ => label.to_string(),
        };
        entries.push((key, s(&label)));
        if key == "select" && mime == "image" {
            entries.push(("site_icon", s("Select Site Icon")));
        }
    }
    object(entries)
}

/// What `WP_Customize_Media_Control::to_json()` of a theme's control adds
/// before the attachment.
pub(super) fn media(
    env: &dyn Env,
    entries: &mut Vec<(&'static str, Value)>,
    mime: &str,
    labels: Option<&Value>,
) {
    let labelled = entries.iter_mut().filter(|(name, _)| *name == "label");
    labelled.for_each(|(_, label)| *label = s(&own::decoded(&text(label))));
    entries.push(("mime_type", s(mime)));
    let mut buttons = button_labels(Kind::Media, mime.split('/').next().unwrap_or_default());
    lay(&mut buttons, labels.unwrap_or(&Value::Null));
    entries.push(("button_labels", buttons));
    entries.push(("canUpload", Value::Bool(env.can("upload_files"))));
}

/// The attachment of a theme's media control; `url` where its setting keeps
/// an address, as an upload's does. One whose model is not ported is left
/// out.
pub(super) fn attached(
    env: &dyn Env,
    entries: &mut Vec<(&'static str, Value)>,
    values: (&Value, &Value),
    url: bool,
) {
    let kind = if url { Kind::Background } else { Kind::Media };
    attachment(env, entries, values, kind).unwrap_or(());
}

const IMAGE_EXTENSIONS: [&str; 12] = [
    "jpg", "jpeg", "jpe", "gif", "png", "bmp", "tif", "tiff", "ico", "heic", "heif", "webp",
];

/// What `WP_Customize_Media_Control::to_json()` and
/// `WP_Customize_Upload_Control::to_json()` add for a stored value: the
/// default as a faked attachment and the attachment of the value. A control
/// of several settings (the header image) has no default of its own.
fn attachment(
    env: &dyn Env,
    entries: &mut Vec<(&'static str, Value)>,
    (current, default): (&Value, &Value),
    kind: Kind,
) -> Option<()> {
    let default = text(default);
    let shown = text(current);
    let wanted = !default.is_empty() && default != "0";
    let mut put =
        |key: &'static str, value: Value| match entries.iter_mut().find(|(name, _)| *name == key) {
            Some(entry) => entry.1 = value,
            None => entries.push((key, value)),
        };
    if kind != Kind::Header {
        let faked = wanted.then(|| default_attachment(&env.home_url(), &default));
        if let Some(faked) = &faked {
            put("defaultAttachment", faked.clone());
        }
        if !current.is_empty() {
            let found = match faked {
                Some(faked) if shown == default => faked,
                _ => match env.attachment_js(current) {
                    Fetched::Found(found) => found,
                    Fetched::Missing => Value::Null,
                    Fetched::Unported => return None,
                },
            };
            put("attachment", found);
        }
    }
    if matches!(kind, Kind::Header | Kind::Background) && !current.is_empty() {
        let id = env.attachment_id(&shown);
        if id != 0 {
            match env.attachment_js(&Value::Int(id.cast_signed())) {
                Fetched::Found(found) => put("attachment", found),
                Fetched::Missing => {}
                Fetched::Unported => return None,
            }
        }
    }
    Some(())
}

/// The attachment a control fakes for a default, which is a URL.
fn default_attachment(home: &str, url: &str) -> Value {
    let extension = url
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase());
    let image = extension.is_some_and(|extension| IMAGE_EXTENSIONS.contains(&extension.as_str()));
    let kind = if image { "image" } else { "document" };
    let icon = format!(
        "{home}wp-includes/images/media/{}.svg",
        if image { "default" } else { "document" }
    );
    let mut entries = vec![
        ("id", int(1)),
        ("url", s(url)),
        ("type", s(kind)),
        ("icon", s(&icon)),
        ("title", s(url.rsplit('/').next().unwrap_or_default())),
    ];
    if image {
        entries.push((
            "sizes",
            object(vec![("full", object(vec![("url", s(url))]))]),
        ));
    }
    object(entries)
}

/// What a control adds to the page when it is enqueued.
fn enqueued(env: &dyn Env, control: &Control, stylesheet: &str) -> Vec<Enqueue> {
    match control.kind {
        Kind::SiteIcon | Kind::Cropped => vec![Enqueue::Script("customize-views"), Enqueue::Media],
        Kind::Background => {
            let defaults = env.support_args("custom-background");
            let data = object(vec![
                ("defaults", defaults),
                (
                    "nonces",
                    object(vec![("add", s(&env.nonce("background-add")))]),
                ),
            ]);
            vec![
                Enqueue::Media,
                Enqueue::Localize("customize-controls", "_wpCustomizeBackground", json(&data)),
            ]
        }
        Kind::Header => {
            let default = settings::core("header_image", stylesheet)
                .map(|image| text(&image.default_value(env)))
                .unwrap_or_default();
            let defaults = if default.is_empty() {
                Value::Array(Vec::new())
            } else {
                object(vec![(
                    "default",
                    object(vec![
                        ("url", s(&default)),
                        ("thumbnail_url", s(&default)),
                        ("description", s("Default")),
                    ]),
                )])
            };
            let data = object(vec![
                (
                    "data",
                    object(vec![
                        ("width", int(absint(env, "custom-header", "width"))),
                        ("height", int(absint(env, "custom-header", "height"))),
                        (
                            "flex-width",
                            int(absint(env, "custom-header", "flex-width")),
                        ),
                        (
                            "flex-height",
                            int(absint(env, "custom-header", "flex-height")),
                        ),
                        ("currentImgSrc", Value::Null),
                    ]),
                ),
                (
                    "nonces",
                    object(vec![
                        ("add", s(&env.nonce("header-add"))),
                        ("remove", s(&env.nonce("header-remove"))),
                    ]),
                ),
                (
                    "uploads",
                    Value::Array(
                        env.uploaded_headers()
                            .into_iter()
                            .map(|(id, image)| (Key::Int(id.cast_signed()), image))
                            .collect(),
                    ),
                ),
                ("defaults", defaults),
            ]);
            vec![
                Enqueue::Media,
                Enqueue::Script("customize-views"),
                Enqueue::Localize("customize-views", "_wpCustomizeHeader", json(&data)),
            ]
        }
        Kind::CodeEditor if env.syntax_highlighting() => vec![Enqueue::CodeEditor],
        _ => Vec::new(),
    }
}

/// The intro of the header image control.
fn header_intro(env: &dyn Env, video: bool) -> String {
    let lead = "Click &#8220;Add Image&#8221; to upload an image file from your computer.";
    let tail =
        "&#8212; you&#8217;ll be able to crop your image once you upload it for a perfect fit.";
    let (width, height) = (
        absint(env, "custom-header", "width"),
        absint(env, "custom-header", "height"),
    );
    if video {
        format!(
            "{lead} Your theme works best with an image that matches the size of your video {tail}"
        )
    } else if width > 0 && height > 0 {
        format!(
            "{lead} Your theme works best with an image with a header size of <strong>{width} &times; {height}</strong> pixels {tail}"
        )
    } else if width > 0 {
        format!(
            "{lead} Your theme works best with an image with a header width of <strong>{width}</strong> pixels {tail}"
        )
    } else {
        format!(
            "{lead} Your theme works best with an image with a header height of <strong>{height}</strong> pixels {tail}"
        )
    }
}

/// A control's JSON, or none where the pane cannot print it yet.
fn control_json(env: &dyn Env, (control, first): (&Control, &Core), video: bool) -> Option<Value> {
    let current = value(env, first);
    let shown = text(&current);
    let field = Field {
        id: control.id,
        kind: control.kind.name(),
        label: &control.label,
        description: &control.description,
        value: &shown,
        link: Some(first.id),
        attrs: &Attrs::default(),
    };
    let content = match control.kind {
        Kind::Text | Kind::Url => controls::input(&field),
        Kind::Checkbox => controls::checkbox(&field),
        Kind::Radio => controls::radio(&field, control.choices),
        Kind::Select => controls::select(&field, control.choices),
        Kind::DropdownPages => {
            let name = format!("_customize-dropdown-pages-{}", control.id);
            controls::dropdown_pages(&field, &env.dropdown_pages(&name, &shown), true)
        }
        Kind::Header => {
            let intro = header_intro(env, video);
            controls::header(&field, &intro, video, env.can("upload_files"))
        }
        _ => controls::empty(&field),
    };
    let settings_json = object(
        control
            .settings
            .iter()
            .map(|(key, id)| (*key, s(id)))
            .collect(),
    );
    let mut entries = vec![
        ("settings", settings_json),
        ("type", s(control.kind.name())),
        ("priority", int(control.priority)),
        ("active", Value::Bool(control.active)),
        ("section", s(&control.section)),
        ("content", s(&content)),
        ("label", s(&control.label)),
        ("description", s(&control.description)),
        ("instanceNumber", int(control.instance as i64)),
    ];
    let media = |entries: &mut Vec<(&'static str, Value)>, mime: &str, kind: Kind| -> Option<()> {
        entries.push(("mime_type", s(mime)));
        entries.push(("button_labels", button_labels(kind, mime)));
        entries.push(("canUpload", Value::Bool(env.can("upload_files"))));
        attachment(env, entries, (&current, &first.default_value(env)), kind)
    };
    match control.kind {
        Kind::DropdownPages => entries.push(("allow_addition", Value::Bool(true))),
        Kind::Color => {
            entries.push(("statuses", object(vec![("", s("Default"))])));
            entries.push(("defaultValue", first.default_value(env)));
            entries.push(("mode", s("full")));
        }
        Kind::Media => media(&mut entries, "video", control.kind)?,
        Kind::SiteIcon | Kind::Cropped => {
            media(&mut entries, "image", control.kind)?;
            let (width, height, flex_width, flex_height) = if control.kind == Kind::SiteIcon {
                (int(512), int(512), int(0), int(0))
            } else {
                // The control keeps its own 150 by 150 where the theme gives none.
                let logo = |key, default| match env.support("custom-logo", key) {
                    Value::Null => int(default),
                    value => int(value.to_int().max(0)),
                };
                (
                    logo("width", 150),
                    logo("height", 150),
                    logo("flex-width", 0),
                    logo("flex-height", 0),
                )
            };
            entries.push(("width", width));
            entries.push(("height", height));
            entries.push(("flex_width", flex_width));
            entries.push(("flex_height", flex_height));
        }
        Kind::Header | Kind::Background => media(&mut entries, "image", control.kind)?,
        Kind::CodeEditor => {
            // Highlighting off leaves `wp_enqueue_code_editor()` false.
            let editor = hyscribe_admin::customize::css_editor_settings(&env.site_url());
            let editor = hyscribe_phpser::json_decode(editor.as_bytes()).unwrap_or(Value::Null);
            entries.push((
                "editor_settings",
                if env.syntax_highlighting() {
                    editor
                } else {
                    Value::Bool(false)
                },
            ));
            entries.push((
                "input_attrs",
                object(vec![("aria-describedby", s(CSS_DESCRIBED_BY))]),
            ));
        }
        _ => {}
    }
    let mut entries = object(entries);
    lay(&mut entries, &control.extra);
    Some(entries)
}

/// Lays the entries of `extra` over `json`, as `$this->json[ $key ]` is set
/// after the parent's `to_json()`.
pub(super) fn lay(json: &mut Value, extra: &Value) {
    for (key, value) in extra.as_array().into_iter().flatten() {
        let key = String::from_utf8_lossy(&key.to_php_string()).into_owned();
        wp_array_set(json, &[&key], value.clone());
    }
}

/// What a theme set of core's entry `id` of `kind`: the property `name`, and
/// nothing where it gave none.
struct Changes(Vec<Entry>);

impl Changes {
    /// Those of core's entries of `kind`: what a theme registers under an id
    /// of core's presents core's entry, which stays the one that is saved.
    fn of(env: &dyn Env, kind: CustomizeKind) -> Changes {
        let mut all = env.registered(kind);
        all.extend(env.changed(kind));
        Changes(all)
    }

    fn get(&self, id: &str, name: &str) -> Option<&Value> {
        let of_id = self.0.iter().rev().filter(|entry| entry.id == id);
        let mut set = of_id.filter_map(|entry| entry.args.get_str(name));
        set.next().filter(|value| **value != Value::Null)
    }

    fn text(&self, id: &str, name: &str, held: &mut String) {
        if let Some(value) = self.get(id, name) {
            *held = text(value);
        }
    }

    fn number(&self, id: &str, name: &str, held: &mut i64) {
        if let Some(value) = self.get(id, name) {
            *held = value.to_int();
        }
    }

    fn sections(&self, sections: &mut [Section]) {
        for section in sections {
            let id = section.id;
            self.text(id, "title", &mut section.title);
            self.text(id, "description", &mut section.description);
            self.text(id, "panel", &mut section.panel);
            self.number(id, "priority", &mut section.priority);
            if let Some(hidden) = self.get(id, "description_hidden") {
                section.hidden_description = !hidden.is_empty();
            }
        }
    }

    fn controls(&self, controls: &mut [Control]) {
        for control in controls {
            let id = control.id;
            self.text(id, "label", &mut control.label);
            self.text(id, "description", &mut control.description);
            self.text(id, "section", &mut control.section);
            self.number(id, "priority", &mut control.priority);
            if let Some(extra) = self.get(id, "json") {
                control.extra = extra.clone();
            }
        }
    }

    fn transport(&self, env: &dyn Env, core: &Core) -> Value {
        let mut transport = core.transport(env).to_string();
        self.text(core.id, "transport", &mut transport);
        s(&transport)
    }
}

/// `customize_pane_settings()`'s script for the site, or none where it
/// shows something that is not ported.
pub(super) fn pane(env: &dyn Env, inputs: &Inputs) -> Option<Pane> {
    let preview = match &inputs.changeset {
        Some(changeset) => Preview::of(env, &changeset.values)?,
        None => Preview::default(),
    };
    let icon_previewed = preview.options.contains_key("site_icon");
    let customized = match env.can("edit_theme_options") {
        true => env.widgets(&preview.widgets, (&inputs.uri, inputs.rich)),
        false => None,
    };
    if customized.is_none() && !preview.widgets.is_empty() {
        return None;
    }
    let widgets = customized.as_ref();
    let panel = widgets.map(|shown| widgets::panel(env, shown, &preview.widgets));
    let menus = env.menus(&preview.options, &preview.menus);
    let previewed = Previewed {
        inner: env,
        preview,
    };
    let mut pane = shown(&previewed, inputs, (panel.unwrap_or_default(), &menus))?;
    pane.menus = menus.data;
    pane.menu_templates = menus.templates;
    pane.widgets = customized.map(|shown| (shown.settings, shown.templates));
    pane.title = text(&previewed.option("blogname"));
    pane.icon_previewed = icon_previewed;
    Some(pane)
}

/// The pane with the Widgets panel's entries, which come before core's, and
/// the Menus panel's, which come last.
fn shown(
    env: &dyn Env,
    inputs: &Inputs,
    (first, menus): (Panel, &menus::Customized),
) -> Option<Pane> {
    let stylesheet = env.stylesheet();
    let video = env.supports(&["custom-header", "video"]);
    // Installing themes is the WordPress.org section, which is not ported.
    if env.can("install_themes") {
        return None;
    }
    let mut sections = sections(env, video);
    Changes::of(env, CustomizeKind::Section).sections(&mut sections);
    for section in &mut sections {
        section.instance += first.sections.len();
    }
    let mut all = controls(env, video, &stylesheet);
    Changes::of(env, CustomizeKind::Control).controls(&mut all);
    let changes = Changes(env.changed(CustomizeKind::Setting));
    for control in &mut all {
        control.instance += first.controls.len();
    }
    let section_ready =
        |section: &Section| section.supports.is_empty() || env.supports(section.supports);
    let mut shown: Vec<(&Control, &Core)> = all
        .iter()
        .filter_map(|control| {
            let ready = control.settings.iter().all(|(_, id)| {
                settings::core(id, &stylesheet).is_some_and(|core| available(env, core))
            });
            let first = control
                .settings
                .first()
                .and_then(|(_, id)| settings::core(id, &stylesheet));
            first.filter(|_| ready).map(|core| (control, core))
        })
        .collect();
    shown.sort_by_key(|(control, _)| (control.priority, control.instance));
    let custom_css = settings::custom_css_id(&stylesheet);
    let css_core = settings::core(&custom_css, &stylesheet).filter(|core| available(env, core));
    // The lookup refuses a post that is not ported.
    let css = match css_core {
        Some(core) => Some((core, env.custom_css(&stylesheet)?)),
        None => None,
    };
    let has_widgets = !first.panels.is_empty();
    let mut settings_json = first.settings;
    for core in settings::CORE {
        if !available(env, core) {
            continue;
        }
        let current = value(env, core);
        settings_json.push((
            core.id.to_string(),
            object(vec![
                ("value", js_value(core, current)),
                ("transport", changes.transport(env, core)),
                ("dirty", Value::Bool(env.dirty(core.id))),
                ("type", s(core.kind_name())),
            ]),
        ));
    }
    if let Some((core, post)) = css {
        settings_json.push((
            custom_css.clone(),
            object(vec![
                ("value", js_value(core, Value::String(post))),
                ("transport", changes.transport(env, core)),
                ("dirty", Value::Bool(env.dirty(&custom_css))),
                ("type", s(core.kind_name())),
            ]),
        ));
    }
    let theme_name = env.theme_name();
    let core_settings = settings::CORE.iter().filter(|core| available(env, core));
    let core_settings = core_settings.map(|core| own::Setting {
        id: core.id.to_string(),
        value: value(env, core),
        default: core.default_value(env),
    });
    let own = own::collect(
        env,
        &own::Core {
            setting_ids: settings::CORE
                .iter()
                .map(|core| core.id.to_string())
                .chain([custom_css.clone()])
                .chain(settings_json.iter().map(|(id, _)| id.clone()))
                .collect(),
            settings: core_settings.collect(),
            panel_titles: [
                ("themes", theme_name.clone()),
                ("nav_menus", "Menus".into()),
            ]
            .into_iter()
            .chain(first.panels.iter().map(|item| {
                let title = item.json.get_str("title").map(text);
                (item.id.as_str(), title.unwrap_or_default())
            }))
            .collect(),
            shown_sections: sections
                .iter()
                .filter(|section| section_ready(section))
                .map(|section| section.id)
                .chain(first.sections.iter().map(|placed| placed.item.id.as_str()))
                .collect(),
            panels: 1 + first.panels.len().cast_signed() as i64,
            sections: sections
                .iter()
                .map(|section| section.instance as i64)
                .max()
                .unwrap_or(0),
            controls: all
                .iter()
                .map(|control| control.instance as i64)
                .max()
                .unwrap_or(0),
            section_ids: sections
                .iter()
                .map(|section| section.id)
                .chain(["installed_themes"])
                .chain(first.sections.iter().map(|placed| placed.item.id.as_str()))
                .collect(),
            control_ids: all
                .iter()
                .map(|control| control.id)
                .chain(first.controls.iter().map(|item| item.id.as_str()))
                .collect(),
        },
    );
    // A core control a theme moved to a section that is not there is not shown.
    shown.retain(|(control, _)| {
        sections.iter().any(|section| section.id == control.section)
            || own.section_ids.contains(&control.section)
    });
    let menus = menus::panel(env, menus, &own.last);
    let last_control = own.last.controls + menus.controls.len() as i64;
    settings_json.extend(own.settings);
    settings_json.extend(menus.settings);
    let mut sorted: Vec<(i64, i64, String, Value)> = Vec::new();
    let mut enqueues: Vec<Enqueue> = Vec::new();
    let title_of = |panel: &str| {
        let mut titles = own.panel_titles.iter();
        let found = titles.find(|(id, _)| id == panel);
        found.map(|(_, title)| title.clone())
    };
    for (control, core) in &shown {
        sorted.push((
            control.priority,
            control.instance as i64,
            control.id.to_string(),
            control_json(env, (control, core), video)?,
        ));
        enqueues.extend(enqueued(env, control, &stylesheet));
    }
    for enqueue in own.enqueues {
        if !enqueues.contains(&enqueue) {
            enqueues.push(enqueue);
        }
    }
    sorted.extend(
        first
            .controls
            .into_iter()
            .chain(own.controls)
            .chain(menus.controls)
            .map(|item| (item.priority, item.instance, item.id, item.json)),
    );
    sorted.sort_by_key(|(priority, instance, ..)| (*priority, *instance));
    let controls_json: Vec<(String, Value)> = sorted
        .into_iter()
        .map(|(_, _, id, json)| (id, json))
        .collect();
    let header_templates = shown
        .iter()
        .any(|(control, _)| control.kind == Kind::Header);
    let title = esc_html(theme_name.as_bytes());
    let action = format!("Customizing &#9656; {title}");
    let core_sections = sections.iter().filter(|section| section_ready(section));
    let core_sections = core_sections.map(|section| {
        let action = own::action(title_of(&section.panel).as_deref());
        own::Placed {
            panel: section.panel.clone(),
            item: own::Item {
                priority: section.priority,
                instance: section.instance as i64,
                id: section.id.to_string(),
                json: section_json(section, (None, "default"), &action, Vec::new()),
            },
        }
    });
    let core_sections: Vec<own::Placed> = core_sections.collect();
    let themes = 1 + first.panels.len();
    let installed = 1 + first.sections.len();
    let placed = core_sections.into_iter().chain(first.sections);
    let placed = placed.chain(own.sections).chain(menus.sections);
    let (nested, plain): (Vec<_>, Vec<_>) = placed.partition(|placed| !placed.panel.is_empty());
    let mut top: Vec<(i64, i64, Value)> = plain
        .into_iter()
        .map(|placed| (placed.item.priority, placed.item.instance, placed.item.json))
        .collect();
    top.sort_by_key(|(priority, instance, _)| (*priority, *instance));
    let mut sections_json: Vec<Value> = top.into_iter().map(|(_, _, json)| json).collect();
    let installed = section_json(
        &Section {
            id: "installed_themes",
            panel: String::new(),
            priority: 0,
            title: "Installed themes".into(),
            description: String::new(),
            hidden_description: false,
            supports: &[],
            active: true,
            instance: installed,
        },
        (Some("themes"), "themes"),
        &action,
        vec![("action", s("installed")), ("filter_type", s("local"))],
    );
    let themes_panel = object(vec![
        ("id", s("themes")),
        ("description", s(THEMES_DESCRIPTION)),
        ("priority", int(0)),
        ("type", s("themes")),
        ("title", s(&theme_name)),
        ("content", s("")),
        ("active", Value::Bool(true)),
        ("instanceNumber", int(themes.cast_signed() as i64)),
        ("autoExpandSoleSection", Value::Bool(false)),
    ]);
    let mut panels: Vec<(i64, i64, String, Value)> = vec![(0, 1, "themes".into(), themes_panel)];
    panels.extend(
        first
            .panels
            .into_iter()
            .chain(own.panels)
            .chain(menus.panels)
            .map(|item| (item.priority, item.instance, item.id, item.json)),
    );
    panels.sort_by_key(|(priority, instance, ..)| (*priority, *instance));
    let mut panels_json: Vec<(String, Value)> = Vec::new();
    for (_, _, id, json) in panels {
        if id == "themes" {
            sections_json.push(installed.clone());
        }
        let mut inside: Vec<_> = nested.iter().filter(|placed| placed.panel == id).collect();
        inside.sort_by_key(|placed| (placed.item.priority, placed.item.instance));
        sections_json.extend(inside.into_iter().map(|placed| placed.item.json.clone()));
        panels_json.push((id, json));
    }
    let sections_object = Value::Array(
        sections_json
            .into_iter()
            .map(|section| {
                let id = section
                    .get_str("id")
                    .map(Value::to_php_string)
                    .unwrap_or_default();
                (Key::String(id), section)
            })
            .collect(),
    );
    let panels_object = Value::Array(
        panels_json
            .into_iter()
            .map(|(id, json)| (Key::String(id.into_bytes()), json))
            .collect(),
    );
    let mut main = main_settings(env, inputs, &stylesheet, panels_object, sections_object);
    if has_widgets {
        let nonce = s(&env.nonce("update-widget"));
        wp_array_set(&mut main, &["nonce", "update-widget"], nonce);
    }
    let nonce = s(&env.nonce("customize-menus"));
    wp_array_set(&mut main, &["nonce", "customize-menus"], nonce);
    let mut script = format!(
        "<script>\n\t\t\tvar _wpCustomizeSettings = {};\n\t\t\t_wpCustomizeSettings.initialClientTimestamp = _.now();\n\t\t\t_wpCustomizeSettings.controls = {{}};\n\t\t\t_wpCustomizeSettings.settings = {{}};\n\t\t\t(function ( s ){{\n",
        json(&main)
    );
    for (id, setting) in &settings_json {
        script.push_str(&format!("s[{}] = {};\n", json(&s(id)), json(setting)));
    }
    script.push_str("})( _wpCustomizeSettings.settings );\n(function ( c ){\n");
    for (id, control) in &controls_json {
        script.push_str(&format!("c[{}] = {};\n", json(&s(id)), json(control)));
    }
    script.push_str("})( _wpCustomizeSettings.controls );\n\t\t\n//# sourceURL=WP_Customize_Manager%3A%3Acustomize_pane_settings\n</script>\n");
    Some(Pane {
        script,
        enqueues,
        controls: last_control,
        header_templates,
        title: String::new(),
        widgets: None,
        menus: String::new(),
        menu_templates: Templates::default(),
        icon_previewed: false,
    })
}

/// The date the schedule starts at: the changeset's, where it is yet to come,
/// else now.
fn publish_date(inputs: &Inputs) -> &str {
    match &inputs.changeset {
        Some(changeset) if changeset.date >= inputs.date => &changeset.date,
        _ => &inputs.date,
    }
}

/// The pane's own settings, `$settings` of `customize_pane_settings()`
/// before the controls and settings.
fn main_settings(
    env: &dyn Env,
    inputs: &Inputs,
    stylesheet: &str,
    panels: Value,
    sections: Value,
) -> Value {
    let home = env.home_url();
    let login = format!("{}?interim-login=1&customize-login=1", env.login_url());
    let date_format = option_text(env, "date_format", "F j, Y");
    let time_format = option_text(env, "time_format", "g:i a");
    let autofocus = if inputs.autofocus.is_empty() {
        Value::Array(Vec::new())
    } else {
        object(
            inputs
                .autofocus
                .iter()
                .map(|(key, id)| (*key, s(id)))
                .collect(),
        )
    };
    let choice =
        |status: &str, label: &str| object(vec![("status", s(status)), ("label", s(label))]);
    object(vec![
        (
            "changeset",
            object(vec![
                ("uuid", s(&inputs.uuid)),
                ("branching", Value::Bool(false)),
                ("autosaved", Value::Bool(false)),
                (
                    "hasAutosaveRevision",
                    Value::Bool(inputs.changeset.as_ref().is_some_and(|c| c.autosaved)),
                ),
                (
                    "latestAutoDraftUuid",
                    inputs.restorable.as_deref().map_or(Value::Null, s),
                ),
                (
                    "status",
                    s(inputs.changeset.as_ref().map_or("", |c| &c.status)),
                ),
                ("currentUserCanPublish", Value::Bool(env.can("customize"))),
                ("publishDate", s(publish_date(inputs))),
                (
                    "statusChoices",
                    list(vec![
                        choice("publish", "Publish"),
                        choice("draft", "Save Draft"),
                        choice("future", "Schedule"),
                    ]),
                ),
                (
                    "lockUser",
                    inputs
                        .changeset
                        .as_ref()
                        .and_then(|c| c.lock_user.clone())
                        .unwrap_or(Value::Null),
                ),
            ]),
        ),
        ("initialServerDate", s(&inputs.date)),
        ("dateFormat", s(&date_format)),
        ("timeFormat", s(&time_format)),
        ("initialServerTimestamp", int(inputs.millis)),
        ("initialClientTimestamp", int(-1)),
        (
            "timeouts",
            object(vec![
                ("windowRefresh", int(250)),
                ("changesetAutoSave", int(60000)),
                ("keepAliveCheck", int(2500)),
                ("reflowPaneContents", int(100)),
                ("previewFrameSensitivity", int(2000)),
            ]),
        ),
        (
            "theme",
            object(vec![
                ("stylesheet", s(stylesheet)),
                ("active", Value::Bool(true)),
                ("_canInstall", Value::Bool(false)),
            ]),
        ),
        (
            "url",
            object(vec![
                ("preview", s(&inputs.preview_url)),
                ("return", s(&inputs.return_url)),
                ("parent", s(&env.admin_url(""))),
                ("activated", s(&home)),
                ("ajax", s(&ajax_path(env))),
                ("allowed", list(vec![s(&home)])),
                ("isCrossDomain", Value::Bool(false)),
                ("home", s(&home)),
                ("login", s(&login)),
            ]),
        ),
        (
            "browser",
            object(vec![
                ("mobile", Value::Bool(inputs.mobile)),
                ("ios", Value::Bool(inputs.ios)),
            ]),
        ),
        ("panels", panels),
        ("sections", sections),
        (
            "nonce",
            object(vec![
                (
                    "save",
                    s(&env.nonce(&format!("save-customize_{stylesheet}"))),
                ),
                (
                    "preview",
                    s(&env.nonce(&format!("preview-customize_{stylesheet}"))),
                ),
                ("switch_themes", s(&env.nonce("switch_themes"))),
                (
                    "dismiss_autosave_or_lock",
                    s(&env.nonce("customize_dismiss_autosave_or_lock")),
                ),
                (
                    "override_lock",
                    s(&env.nonce("customize_override_changeset_lock")),
                ),
                ("trash", s(&env.nonce("trash_customize_changeset"))),
            ]),
        ),
        ("autofocus", autofocus),
        ("documentTitleTmpl", s("Customize: %s")),
        (
            "previewableDevices",
            object(vec![
                (
                    "desktop",
                    object(vec![
                        ("label", s("Desktop")),
                        ("default", Value::Bool(true)),
                    ]),
                ),
                ("tablet", object(vec![("label", s("Tablet"))])),
                ("mobile", object(vec![("label", s("Mobile"))])),
            ]),
        ),
        (
            "l10n",
            object(vec![
                (
                    "confirmDeleteTheme",
                    s("Are you sure you want to delete this theme?"),
                ),
                ("themeSearchResults", s("%d themes found")),
                ("announceThemeCount", s("Displaying %d themes")),
                ("announceThemeDetails", s("Theme details: %s")),
            ]),
        ),
    ])
}

fn option_text(env: &dyn Env, name: &str, default: &str) -> String {
    match env.option(name) {
        Value::Bool(false) => default.to_string(),
        stored => text(&stored),
    }
}

/// The path of `admin-ajax.php`, as a relative URL.
fn ajax_path(env: &dyn Env) -> String {
    let url = env.admin_url("admin-ajax.php");
    hyscribe_admin::assets::cookie_path(&url)
        .trim_end_matches('/')
        .to_string()
}
