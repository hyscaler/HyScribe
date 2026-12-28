// SPDX-License-Identifier: AGPL-3.0-or-later

//! The settings `WP_Customize_Manager::register_controls()` registers
//! (ADR 0037): each one's storage, capability, theme support, default,
//! transport, and the sanitize and validate callbacks core attaches to it.
//! A setting a theme registers is kept by `extensions::customize`; this
//! table is the part that is the same on every site, over the site's own
//! reads ([`Reads`]).

use hyscribe_config::Constants;
use hyscribe_kses::{esc_html, esc_url_raw};
use hyscribe_phpser::{Key, Value, absint, php_trim};
use hyscribe_render::formatting::sanitize_text_field;
use hyscribe_write::posts::Context;

/// A setting's id as `WP_Customize_Setting` takes it apart: its base, the
/// option or mod it is stored in, and the keys between its brackets.
pub(crate) fn split_id(id: &str) -> (String, Vec<String>) {
    let flat = id.replace(']', "");
    let mut parts = flat.split('[').map(str::to_string);
    let base = parts.next().unwrap_or_default();
    (base, parts.collect())
}

/// `multidimensional_get( $root, $keys )`: what a stored value holds at
/// `keys`, none where a step is not set.
pub(crate) fn nested(root: Value, keys: &[String]) -> Option<Value> {
    let held = keys.iter().try_fold(root, |node, key| {
        let next = node.get_str(key)?;
        (*next != Value::Null).then(|| next.clone())
    })?;
    (held != Value::Null).then_some(held)
}

/// Where a setting's value is stored: its `type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// `set_theme_mod()` of the active theme.
    ThemeMod,
    /// `update_option()`.
    Option,
    /// The `custom_css` post of the stylesheet, `WP_Customize_Custom_CSS_Setting`.
    CustomCss,
}

impl Kind {
    /// `$setting->type`, as the changeset stores it.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Kind::ThemeMod => "theme_mod",
            Kind::Option => "option",
            Kind::CustomCss => "custom_css",
        }
    }
}

/// What a setting's `update()` does with a value besides storing it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Update {
    /// `WP_Customize_Setting::update()`: the mod, the option or the post.
    Store,
    /// `WP_Customize_Filter_Setting::update()`: nothing is stored.
    Nothing,
    /// `WP_Customize_Header_Image_Setting::update()`: the header image mods.
    HeaderImage,
    /// `WP_Customize_Background_Image_Setting::update()`: removes its own mod.
    RemoveMod,
}

/// A setting's registered default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Default {
    /// `''`, where none is given.
    Empty,
    /// A number.
    Number(i64),
    /// `get_option( $name )` when the setting is registered.
    Option(&'static str),
    /// `get_theme_support( $feature, $key )`: false where not supported.
    Support(&'static str, &'static str),
    /// The custom header's `default-image` with the theme folders' URLs.
    HeaderImage,
}

/// The callback a setting's `sanitize_callback` is, or its `sanitize()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sanitize {
    /// None.
    None,
    /// `absint`.
    Absint,
    /// `WP_Customize_Manager::_sanitize_header_textcolor()`.
    HeaderTextcolor,
    /// `sanitize_hex_color_no_hash()`.
    HexNoHash,
    /// `WP_Customize_Manager::_sanitize_background_setting()`.
    Background,
    /// `WP_Customize_Manager::_sanitize_external_header_video()`.
    ExternalVideo,
    /// `WP_Customize_Header_Image_Setting::sanitize()`, which runs before
    /// the filters rather than among them.
    HeaderImageData,
}

/// A setting's `validate_callback`, or its `validate()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Validate {
    /// None.
    None,
    /// `WP_Customize_Manager::_validate_header_video()`.
    HeaderVideo,
    /// `WP_Customize_Manager::_validate_external_header_video()`.
    ExternalHeaderVideo,
    /// `WP_Customize_Custom_CSS_Setting::validate()`, before the filters.
    CustomCss,
}

/// When `register_controls()` adds a setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Registered {
    Always,
    /// Only for a theme that does not support the header text.
    NoHeaderText,
}

/// The transport `register_controls()` leaves a setting at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Transport {
    Refresh,
    PostMessage,
    /// `postMessage` for a theme with `custom-header` video support.
    HeaderVideo,
    /// `postMessage` for a theme whose background callback is core's.
    Background,
}

/// A setting of core, as `register_controls()` adds it.
#[derive(Clone, Copy, Debug)]
pub struct Core {
    /// Its id.
    pub id: &'static str,
    /// Where it is stored.
    pub(crate) kind: Kind,
    /// What `update()` does.
    pub(crate) update: Update,
    /// The capability a user needs to change it.
    pub(crate) capability: &'static str,
    /// The arguments of `current_theme_supports()` it needs, none for all.
    pub(crate) supports: &'static [&'static str],
    /// Its registered default.
    pub(crate) default: Default,
    /// Its sanitize callback.
    pub(crate) sanitize: Sanitize,
    /// Its validate callback.
    pub(crate) validate: Validate,
    /// Whether `sanitize_js_callback` is `maybe_hash_hex_color`.
    pub(crate) hashed_for_js: bool,
    registered: Registered,
    transport: Transport,
}

const ANY: &[&str] = &[];
const HEADER: &[&str] = &["custom-header"];
const HEADER_TEXT: &[&str] = &["custom-header", "header-text"];
const HEADER_VIDEO: &[&str] = &["custom-header", "video"];
const BACKGROUND: &[&str] = &["custom-background"];
const LOGO: &[&str] = &["custom-logo"];
const LOGO_TEXT: &[&str] = &["custom-logo", "header-text"];

/// A theme mod with the defaults of `WP_Customize_Setting`.
const fn base(id: &'static str) -> Core {
    Core {
        id,
        kind: Kind::ThemeMod,
        update: Update::Store,
        capability: "edit_theme_options",
        supports: ANY,
        default: Default::Empty,
        sanitize: Sanitize::None,
        validate: Validate::None,
        hashed_for_js: false,
        registered: Registered::Always,
        transport: Transport::Refresh,
    }
}

const fn option(id: &'static str, default: Default) -> Core {
    Core {
        kind: Kind::Option,
        capability: "manage_options",
        default,
        ..base(id)
    }
}

const fn background(id: &'static str, key: &'static str) -> Core {
    Core {
        supports: BACKGROUND,
        default: Default::Support("custom-background", key),
        sanitize: Sanitize::Background,
        transport: Transport::Background,
        ..base(id)
    }
}

/// Core's settings, in the order `register_controls()` adds them. The
/// Menus and Widgets panels' settings are registered by their own
/// components and are not here.
pub(crate) const CORE: &[Core] = &[
    Core {
        capability: "switch_themes",
        update: Update::Nothing,
        ..base("active_theme")
    },
    option("blogname", Default::Option("blogname")),
    option("blogdescription", Default::Option("blogdescription")),
    Core {
        supports: LOGO_TEXT,
        default: Default::Number(1),
        sanitize: Sanitize::Absint,
        registered: Registered::NoHeaderText,
        ..base("header_text")
    },
    Core {
        transport: Transport::PostMessage,
        ..option("site_icon", Default::Empty)
    },
    Core {
        supports: LOGO,
        sanitize: Sanitize::Absint,
        transport: Transport::PostMessage,
        ..base("custom_logo")
    },
    Core {
        supports: HEADER_TEXT,
        default: Default::Support("custom-header", "default-text-color"),
        sanitize: Sanitize::HeaderTextcolor,
        hashed_for_js: true,
        ..base("header_textcolor")
    },
    Core {
        default: Default::Support("custom-background", "default-color"),
        sanitize: Sanitize::HexNoHash,
        hashed_for_js: true,
        supports: BACKGROUND,
        transport: Transport::Background,
        ..base("background_color")
    },
    Core {
        supports: HEADER_VIDEO,
        sanitize: Sanitize::Absint,
        validate: Validate::HeaderVideo,
        transport: Transport::PostMessage,
        ..base("header_video")
    },
    Core {
        supports: HEADER_VIDEO,
        sanitize: Sanitize::ExternalVideo,
        validate: Validate::ExternalHeaderVideo,
        transport: Transport::PostMessage,
        ..base("external_header_video")
    },
    Core {
        supports: HEADER,
        default: Default::HeaderImage,
        update: Update::Nothing,
        transport: Transport::HeaderVideo,
        ..base("header_image")
    },
    Core {
        supports: HEADER,
        update: Update::HeaderImage,
        sanitize: Sanitize::HeaderImageData,
        transport: Transport::HeaderVideo,
        ..base("header_image_data")
    },
    background("background_image", "default-image"),
    Core {
        update: Update::RemoveMod,
        default: Default::Empty,
        transport: Transport::Refresh,
        ..background("background_image_thumb", "")
    },
    background("background_preset", "default-preset"),
    background("background_position_x", "default-position-x"),
    background("background_position_y", "default-position-y"),
    background("background_size", "default-size"),
    background("background_repeat", "default-repeat"),
    background("background_attachment", "default-attachment"),
    option("show_on_front", Default::Option("show_on_front")),
    option("page_on_front", Default::Empty),
    option("page_for_posts", Default::Empty),
];

/// The Additional CSS setting, whose id `custom_css[<stylesheet>]` carries
/// the stylesheet it is for.
const CUSTOM_CSS: Core = Core {
    kind: Kind::CustomCss,
    capability: "edit_css",
    validate: Validate::CustomCss,
    transport: Transport::PostMessage,
    ..base("custom_css")
};

/// The id of the Additional CSS setting of `stylesheet`.
pub(crate) fn custom_css_id(stylesheet: &str) -> String {
    format!("custom_css[{stylesheet}]")
}

/// What the site answers to the reads a core setting makes.
pub trait Reads {
    /// `get_option( $name )`.
    fn option(&self, name: &str) -> Value;
    /// `current_theme_supports( ...$args )`.
    fn supports(&self, args: &[&str]) -> bool;
    /// `get_theme_support( $feature, $key )`: false where not given.
    fn support(&self, feature: &str, key: &str) -> Value;
    /// `get_template_directory_uri()` and `get_stylesheet_directory_uri()`.
    fn directory_uris(&self) -> (String, String);
    /// The attachment `id`, if it is one.
    fn attachment(&self, id: u64) -> Option<Attachment>;
    /// Who saves the texts of a menu's item: no user, without unfiltered
    /// HTML, unless the site says who.
    fn context(&self) -> Context {
        Context {
            user: 0,
            can_publish: false,
            home: Vec::new(),
            upload_host: Vec::new(),
            unfiltered_html: false,
            is_admin: false,
            constants: Constants::default(),
            now: 0,
        }
    }
    /// Whether the active theme is a classic one, the only kind PHP gives the
    /// Widgets panel.
    fn classic_theme(&self) -> bool {
        false
    }
    /// `wp_hash( $data )`, none where nothing can be signed or checked.
    fn wp_hash(&self, _data: &[u8]) -> Option<String> {
        None
    }
    /// `current_user_can( 'unfiltered_html' )`.
    fn unfiltered_html(&self) -> bool {
        false
    }
    /// Whether the post `id` is a draft or an auto-draft of a type the user
    /// may publish, and one the user may edit.
    fn created_post(&self, _id: u64) -> bool {
        false
    }
    /// `get_intermediate_image_sizes()`.
    fn image_sizes(&self) -> Vec<String> {
        hyscribe_render::IMAGE_SIZES.map(String::from).to_vec()
    }
}

/// The parts of an attachment the settings read.
#[derive(Clone, Debug)]
pub struct Attachment {
    /// `get_post_mime_type()`.
    pub mime: String,
    /// `get_attached_file()`.
    pub file: String,
    /// `filesize()` of it.
    pub size: u64,
}

/// A message with its `WP_Error` code.
pub type Problem = (String, String);

/// What a sanitize callback answers.
#[derive(Clone, Debug, PartialEq)]
pub enum Sanitized {
    /// The value, as it is to be stored.
    Value(Value),
    /// `null`: the value is invalid and never applied.
    Null,
    /// A `WP_Error`.
    Invalid(Vec<Problem>),
}

impl Sanitized {
    /// The value, none where it is invalid.
    pub(crate) fn value(self) -> Option<Value> {
        match self {
            Sanitized::Value(value) => Some(value),
            Sanitized::Null | Sanitized::Invalid(_) => None,
        }
    }
}

/// The core setting `id`, with the Additional CSS of the active
/// `stylesheet`.
pub fn core(id: &str, stylesheet: &str) -> Option<&'static Core> {
    if id == custom_css_id(stylesheet) {
        return Some(&CUSTOM_CSS);
    }
    CORE.iter().find(|setting| setting.id == id)
}

/// `$value` as text, as PHP's string functions take it.
fn text(value: &Value) -> Vec<u8> {
    value.to_php_string()
}

fn string(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn problem(code: &str, message: &str) -> Problem {
    (code.into(), message.into())
}

/// `sanitize_hex_color_no_hash()`: none for a color that is not 3 or 6
/// hexadecimal digits. PHP's `$` lets one newline follow them.
pub(crate) fn hex_no_hash(color: &[u8]) -> Option<Vec<u8>> {
    let digits: Vec<u8> = color
        .iter()
        .skip_while(|byte| **byte == b'#')
        .copied()
        .collect();
    let body = digits.strip_suffix(b"\n").unwrap_or(&digits);
    let valid = matches!(body.len(), 3 | 6) && body.iter().all(u8::is_ascii_hexdigit);
    (digits.is_empty() || valid).then_some(digits)
}

/// `maybe_hash_hex_color()`.
pub(crate) fn maybe_hash(color: &Value) -> Value {
    match hex_no_hash(&text(color)) {
        Some(digits) if !digits.is_empty() => Value::String([b"#".as_slice(), &digits].concat()),
        _ => color.clone(),
    }
}

/// `sanitize_url( $url )`.
fn sanitize_url(url: &[u8]) -> Vec<u8> {
    esc_url_raw(url)
}

impl Core {
    /// `$setting->type`.
    pub(crate) fn kind_name(&self) -> &'static str {
        self.kind.name()
    }

    /// Whether `register_controls()` adds the setting for this site.
    pub(crate) fn registered(&self, reads: &dyn Reads) -> bool {
        match self.registered {
            Registered::Always => true,
            Registered::NoHeaderText => !reads.supports(HEADER_TEXT),
        }
    }

    /// `$setting->check_capabilities()`'s theme support half; the
    /// capability half belongs to the user.
    pub(crate) fn supported(&self, reads: &dyn Reads) -> bool {
        self.supports.is_empty() || reads.supports(self.supports)
    }

    /// `$setting->transport`.
    pub(crate) fn transport(&self, reads: &dyn Reads) -> &'static str {
        let post_message = match self.transport {
            Transport::Refresh => false,
            Transport::PostMessage => true,
            Transport::HeaderVideo => reads.supports(HEADER_VIDEO),
            Transport::Background => {
                let callback = reads.support("custom-background", "wp-head-callback");
                callback == Value::String(b"_custom_background_cb".to_vec())
            }
        };
        if post_message {
            "postMessage"
        } else {
            "refresh"
        }
    }

    /// `$setting->default`, as the site gives it.
    pub(crate) fn default_value(&self, reads: &dyn Reads) -> Value {
        let empty = || Value::String(Vec::new());
        match self.default {
            Default::Empty => empty(),
            Default::Number(number) => Value::Int(number),
            Default::Option(name) => reads.option(name),
            Default::Support(feature, key) => reads.support(feature, key),
            Default::HeaderImage => {
                let image = reads.support("custom-header", "default-image");
                let (template, stylesheet) = reads.directory_uris();
                Value::String(fill(&text(&image), &[template, stylesheet]))
            }
        }
    }

    /// The callback `sanitize_callback` names, applied to `value`; for
    /// [`Sanitize::HeaderImageData`] the check that runs before the filters.
    pub fn sanitize(&self, reads: &dyn Reads, value: &Value) -> Sanitized {
        let value = value.clone();
        match self.sanitize {
            Sanitize::None => Sanitized::Value(value),
            Sanitize::Absint => Sanitized::Value(Value::Int(absint(&value).cast_signed())),
            Sanitize::HeaderTextcolor => header_textcolor(reads, &value),
            Sanitize::HexNoHash => match hex_no_hash(&text(&value)) {
                Some(color) => Sanitized::Value(Value::String(color)),
                None => Sanitized::Null,
            },
            Sanitize::Background => background_setting(self.id, value),
            Sanitize::ExternalVideo => {
                let url = sanitize_url(php_trim(&text(&value)));
                Sanitized::Value(Value::String(url))
            }
            Sanitize::HeaderImageData => header_image_data(reads, &value),
        }
    }

    /// The messages of the validate callback for `value`, none where valid.
    pub fn validate(&self, reads: &dyn Reads, value: &Value) -> Vec<Problem> {
        match self.validate {
            Validate::None => Vec::new(),
            Validate::HeaderVideo => header_video(reads, value),
            Validate::ExternalHeaderVideo => external_header_video(value),
            Validate::CustomCss => css_markup(&text(value)),
        }
    }

    /// `sanitize_js_callback`: the value the controls show.
    pub(crate) fn for_js(&self, value: Value) -> Value {
        if self.hashed_for_js {
            maybe_hash(&value)
        } else {
            value
        }
    }
}

/// `sprintf( $format, ...$args )` with `%s`, `%N$s` and `%%`, as the custom
/// header's `default-image` uses it. A conversion it does not know stays.
fn fill(format: &[u8], args: &[String]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut next = 0;
    let mut at = 0;
    while let Some(&byte) = format.get(at) {
        at += 1;
        if byte != b'%' {
            out.push(byte);
            continue;
        }
        let digits: Vec<u8> = format
            .get(at..)
            .unwrap_or_default()
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .copied()
            .collect();
        let numbered = format.get(at + digits.len()) == Some(&b'$') && !digits.is_empty();
        let lead = if numbered { digits.len() + 1 } else { 0 };
        match format.get(at + lead) {
            Some(b'%') if lead == 0 => {
                out.push(b'%');
                at += 1;
            }
            Some(b's') => {
                let index = if numbered {
                    string(&digits)
                        .parse::<usize>()
                        .unwrap_or(0)
                        .saturating_sub(1)
                } else {
                    next += 1;
                    next - 1
                };
                out.extend(args.get(index).map(String::as_bytes).unwrap_or_default());
                at += lead + 1;
            }
            _ => out.push(b'%'),
        }
    }
    out
}

/// `_sanitize_header_textcolor()`.
fn header_textcolor(reads: &dyn Reads, value: &Value) -> Sanitized {
    let color = text(value);
    if color == b"blank" {
        return Sanitized::Value(Value::String(color));
    }
    match hex_no_hash(&color).filter(|color| !color.is_empty()) {
        Some(color) => Sanitized::Value(Value::String(color)),
        None => Sanitized::Value(reads.support("custom-header", "default-text-color")),
    }
}

/// `_sanitize_background_setting()` of the setting `id`.
fn background_setting(id: &str, value: Value) -> Sanitized {
    let allowed = |list: &[&str]| match &value {
        Value::String(text) => list.iter().any(|known| known.as_bytes() == text),
        _ => false,
    };
    let (list, message): (&[&str], &str) = match id {
        "background_repeat" => (
            &["repeat-x", "repeat-y", "repeat", "no-repeat"],
            "Invalid value for background repeat.",
        ),
        "background_attachment" => (
            &["fixed", "scroll"],
            "Invalid value for background attachment.",
        ),
        "background_position_x" => (
            &["left", "center", "right"],
            "Invalid value for background position X.",
        ),
        "background_position_y" => (
            &["top", "center", "bottom"],
            "Invalid value for background position Y.",
        ),
        "background_size" => (
            &["auto", "contain", "cover"],
            "Invalid value for background size.",
        ),
        "background_preset" => (
            &["default", "fill", "fit", "repeat", "custom"],
            "Invalid value for background size.",
        ),
        _ => {
            return if matches!(id, "background_image" | "background_image_thumb") {
                let empty = value.is_empty();
                let url = if empty {
                    Vec::new()
                } else {
                    sanitize_url(&text(&value))
                };
                Sanitized::Value(Value::String(url))
            } else {
                Sanitized::Invalid(vec![problem(
                    "unrecognized_setting",
                    "Unrecognized background setting.",
                )])
            };
        }
    };
    if allowed(list) {
        Sanitized::Value(value)
    } else {
        Sanitized::Invalid(vec![problem("invalid_value", message)])
    }
}

/// `_validate_header_video()`.
fn header_video(reads: &dyn Reads, value: &Value) -> Vec<Problem> {
    let Some(video) = reads
        .attachment(absint(value))
        .filter(|video| !video.file.is_empty())
    else {
        return Vec::new();
    };
    let mut problems = Vec::new();
    if video.size > 8 * 1024 * 1024 {
        problems.push(problem(
            "size_too_large",
            "This video file is too large to use as a header video. Try a shorter video or optimize the compression settings and re-upload a file that is less than 8MB. Or, upload your video to YouTube and link it with the option below.",
        ));
    }
    if !video.file.ends_with(".mp4") && !video.file.ends_with(".mov") {
        problems.push(problem(
            "invalid_file_type",
            "Only <code>.mp4</code> or <code>.mov</code> files may be used for header video. Please convert your video file and try again, or, upload your video to YouTube and link it with the option below.",
        ));
    }
    problems
}

/// `_validate_external_header_video()`.
fn external_header_video(value: &Value) -> Vec<Problem> {
    let url = sanitize_url(&text(value));
    let rest = url
        .strip_prefix(b"https://")
        .or_else(|| url.strip_prefix(b"http://"));
    let rest = rest.map(|rest| rest.strip_prefix(b"www.").unwrap_or(rest));
    let youtube = rest.is_some_and(|rest| {
        rest.starts_with(b"youtube.com/watch") || rest.starts_with(b"youtu.be/")
    });
    if url.is_empty() || youtube {
        return Vec::new();
    }
    vec![problem("invalid_url", "Please enter a valid YouTube URL.")]
}

/// `WP_Customize_Custom_CSS_Setting::validate()`'s check for a closing
/// `</style` tag.
fn css_markup(css: &[u8]) -> Vec<Problem> {
    let angles = css.iter().enumerate().filter(|(_, byte)| **byte == b'<');
    for (at, _) in angles {
        let remaining = css.get(at..).unwrap_or_default();
        let tag = remaining.iter().zip(b"</style");
        if !tag
            .into_iter()
            .all(|(byte, tag)| byte.eq_ignore_ascii_case(tag))
        {
            continue;
        }
        match remaining.get(7) {
            None => {
                let text = esc_html(remaining);
                return vec![problem(
                    "illegal_markup",
                    &format!("The CSS must not end in \"{text}\"."),
                )];
            }
            Some(byte) if b" \t\x0c\r\n/>".contains(byte) => {
                let text = esc_html(remaining.get(..8).unwrap_or_default());
                return vec![problem(
                    "illegal_markup",
                    &format!("The CSS must not contain \"{text}\"."),
                )];
            }
            Some(_) => {}
        }
    }
    Vec::new()
}

/// `$value['key']` where `isset()`.
fn set<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.get_str(key).filter(|found| **found != Value::Null)
}

fn scalar(value: &Value) -> bool {
    matches!(
        value,
        Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::String(_)
    )
}

/// `WP_Customize_Header_Image_Setting::sanitize()`, before the filters.
fn header_image_data(reads: &dyn Reads, value: &Value) -> Sanitized {
    let choice = match value {
        Value::Array(_) => set(value, "choice"),
        _ => None,
    };
    match choice {
        Some(choice) => match header_choice(reads, choice) {
            Sanitized::Value(choice) => Sanitized::Value(Value::Array(vec![(
                Key::String(b"choice".to_vec()),
                choice,
            )])),
            other => other,
        },
        None => header_choice(reads, value),
    }
}

/// `WP_Customize_Header_Image_Setting::sanitize_choice()`.
fn header_choice(reads: &dyn Reads, value: &Value) -> Sanitized {
    let Value::Array(_) = value else {
        return match value {
            Value::String(text) => Sanitized::Value(Value::String(sanitize_text_field(text))),
            _ => Sanitized::Null,
        };
    };
    let mut kept: Vec<(Key, Value)> = Vec::new();
    let mut put =
        |key: &str, value: Value| kept.push((Key::String(key.as_bytes().to_vec()), value));
    let int = |value: &Value| Value::Int(absint(value).cast_signed());
    if let Some(id) = set(value, "attachment_id") {
        if !scalar(id) {
            return Sanitized::Null;
        }
        let id = absint(id);
        if id > 0 {
            let image = reads
                .attachment(id)
                .is_some_and(|post| post.mime.starts_with("image/"));
            if !image {
                return Sanitized::Null;
            }
        }
        put("attachment_id", Value::Int(id.cast_signed()));
    }
    for key in ["url", "thumbnail_url"] {
        if let Some(url) = set(value, key) {
            let Value::String(url) = url else {
                return Sanitized::Null;
            };
            let url = sanitize_url(url);
            if url.is_empty() {
                return Sanitized::Invalid(vec![problem("invalid_url", "Invalid URL.")]);
            }
            put(key, Value::String(url));
        }
    }
    for key in ["timestamp", "width", "height"] {
        if let Some(number) = set(value, key) {
            if !scalar(number) {
                return Sanitized::Null;
            }
            put(key, int(number));
        }
    }
    if let Some(alt) = set(value, "alt_text") {
        let Value::String(alt) = alt else {
            return Sanitized::Null;
        };
        put("alt_text", Value::String(sanitize_text_field(alt)));
    }
    if let Some(parent) = set(value, "attachment_parent") {
        if !scalar(parent) {
            return Sanitized::Null;
        }
        put("attachment_parent", int(parent));
    }
    Sanitized::Value(Value::Array(kept))
}

#[cfg(test)]
mod tests;
