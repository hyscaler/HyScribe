// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

fn text(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

fn map(pairs: &[(&str, Value)]) -> Value {
    let pairs = pairs
        .iter()
        .map(|(key, value)| (Key::String(key.as_bytes().to_vec()), value.clone()));
    Value::Array(pairs.collect())
}

/// A site whose theme supports what `features` lists.
struct Site {
    features: Vec<(&'static str, &'static str, Value)>,
}

impl Site {
    fn with(features: Vec<(&'static str, &'static str, Value)>) -> Site {
        Site { features }
    }
}

impl Reads for Site {
    fn option(&self, name: &str) -> Value {
        text(&format!("<{name}>"))
    }

    fn supports(&self, args: &[&str]) -> bool {
        let found = self
            .features
            .iter()
            .find(|(feature, key, _)| args[0] == *feature && args.get(1).is_none_or(|k| k == key));
        found.is_some_and(|(.., value)| !value.is_empty())
    }

    fn support(&self, feature: &str, key: &str) -> Value {
        let found = self
            .features
            .iter()
            .find(|(f, k, _)| *f == feature && *k == key);
        found.map_or(Value::Bool(false), |(.., value)| value.clone())
    }

    fn directory_uris(&self) -> (String, String) {
        ("http://t/parent".into(), "http://t/child".into())
    }

    fn attachment(&self, id: u64) -> Option<Attachment> {
        let (mime, file, size) = match id {
            7 => ("image/png", "/up/a.png", 10),
            8 => ("video/mp4", "/up/a.mp4", 9 * 1024 * 1024),
            9 => ("video/ogg", "/up/a.ogv", 5),
            10 => ("video/mp4", "/up/b.mp4", 8 * 1024 * 1024),
            _ => return None,
        };
        Some(Attachment {
            mime: mime.into(),
            file: file.into(),
            size,
        })
    }
}

fn plain() -> Site {
    Site::with(Vec::new())
}

fn setting(id: &str) -> &'static Core {
    core(id, "theme").unwrap()
}

fn value(sanitized: Sanitized) -> Value {
    match sanitized {
        Sanitized::Value(value) => value,
        other => panic!("{other:?}"),
    }
}

/// The ids, storage and capabilities `register_controls()` gives.
#[test]
fn the_table_is_registers_controls() {
    let ids: Vec<&str> = CORE.iter().map(|setting| setting.id).collect();
    assert_eq!(ids.len(), 23);
    assert_eq!(ids[0], "active_theme");
    assert_eq!(setting("blogname").kind_name(), "option");
    assert_eq!(setting("blogname").capability, "manage_options");
    assert_eq!(setting("custom_logo").kind_name(), "theme_mod");
    assert_eq!(setting("custom_logo").capability, "edit_theme_options");
    assert_eq!(setting("active_theme").capability, "switch_themes");
    assert_eq!(setting("page_on_front").kind, Kind::Option);
    assert_eq!(setting("header_image").update, Update::Nothing);
    assert_eq!(setting("header_image_data").update, Update::HeaderImage);
    assert_eq!(setting("background_image_thumb").update, Update::RemoveMod);
    assert_eq!(setting("blogname").update, Update::Store);
    let css = core("custom_css[theme]", "theme").unwrap();
    assert_eq!(css.kind_name(), "custom_css");
    assert_eq!(css.capability, "edit_css");
    assert_eq!(custom_css_id("theme"), "custom_css[theme]");
    assert!(core("custom_css[other]", "theme").is_none());
    assert!(core("nope", "theme").is_none());
    assert_eq!(Kind::Option.name(), "option");
}

/// A setting for a feature the theme lacks is not supported, and the
/// header text setting exists only for a theme without header text.
#[test]
fn support_and_registration_follow_the_theme() {
    let header = Site::with(vec![("custom-header", "header-text", Value::Bool(true))]);
    assert!(setting("blogname").supported(&plain()));
    assert!(!setting("custom_logo").supported(&plain()));
    assert!(!setting("header_textcolor").supported(&plain()));
    assert!(setting("header_textcolor").supported(&header));
    assert!(setting("header_text").registered(&plain()));
    assert!(!setting("header_text").registered(&header));
    assert!(setting("blogname").registered(&header));
}

/// A postMessage transport is fixed for some settings, and for others
/// depends on the theme's video and background callback.
#[test]
fn the_transport_is_what_the_theme_leaves() {
    assert_eq!(setting("blogname").transport(&plain()), "refresh");
    assert_eq!(setting("site_icon").transport(&plain()), "postMessage");
    assert_eq!(setting("header_image").transport(&plain()), "refresh");
    assert_eq!(setting("background_color").transport(&plain()), "refresh");
    let video = Site::with(vec![("custom-header", "video", Value::Bool(true))]);
    assert_eq!(setting("header_image").transport(&video), "postMessage");
    let core_callback = text("_custom_background_cb");
    let site = Site::with(vec![(
        "custom-background",
        "wp-head-callback",
        core_callback,
    )]);
    assert_eq!(setting("background_size").transport(&site), "postMessage");
    assert_eq!(setting("background_color").transport(&site), "postMessage");
    // The thumbnail is stored and never previewed, and has no default.
    assert_eq!(
        setting("background_image_thumb").transport(&site),
        "refresh"
    );
    assert_eq!(
        setting("background_image_thumb").default_value(&site),
        text("")
    );
    let own = Site::with(vec![(
        "custom-background",
        "wp-head-callback",
        text("mine"),
    )]);
    assert_eq!(setting("background_size").transport(&own), "refresh");
}

/// Defaults come from the site's options and the theme's supports.
#[test]
fn the_defaults_are_the_sites() {
    assert_eq!(
        setting("blogname").default_value(&plain()),
        text("<blogname>")
    );
    assert_eq!(
        setting("header_text").default_value(&plain()),
        Value::Int(1)
    );
    assert_eq!(setting("custom_logo").default_value(&plain()), text(""));
    assert_eq!(
        setting("background_color").default_value(&plain()),
        Value::Bool(false)
    );
    let site = Site::with(vec![
        ("custom-background", "default-color", text("fff")),
        (
            "custom-header",
            "default-image",
            text("%s/a.png?%2$s&%1$s&%%&%d&100%"),
        ),
    ]);
    assert_eq!(
        setting("background_color").default_value(&site),
        text("fff")
    );
    assert_eq!(
        setting("header_image").default_value(&site),
        text("http://t/parent/a.png?http://t/child&http://t/parent&%&%d&100%")
    );
    assert_eq!(setting("header_image").default_value(&plain()), text(""));
}

/// `sprintf()` leaves a missing argument empty.
#[test]
fn a_missing_format_argument_is_empty() {
    assert_eq!(fill(b"a%sb%3$sc%s", &["x".into()]), b"axbc");
}

/// Hex colors as `sanitize_hex_color_no_hash()` and `maybe_hash_hex_color()`
/// take them, down to the newline `$` lets through.
#[test]
fn hex_colors() {
    assert_eq!(hex_no_hash(b"#abc"), Some(b"abc".to_vec()));
    assert_eq!(hex_no_hash(b"##A1b2C3"), Some(b"A1b2C3".to_vec()));
    assert_eq!(hex_no_hash(b""), Some(Vec::new()));
    assert_eq!(hex_no_hash(b"#"), Some(Vec::new()));
    assert_eq!(hex_no_hash(b"abc\n"), Some(b"abc\n".to_vec()));
    for bad in [&b"ab"[..], b"abcd", b"abcdefg", b"ggg", b"abc\n\n"] {
        assert_eq!(hex_no_hash(bad), None, "{bad:?}");
    }
    assert_eq!(maybe_hash(&text("abc")), text("#abc"));
    assert_eq!(maybe_hash(&text("")), text(""));
    assert_eq!(maybe_hash(&text("zz")), text("zz"));
    assert_eq!(
        setting("background_color").for_js(text("abc")),
        text("#abc")
    );
    assert_eq!(setting("blogname").for_js(text("abc")), text("abc"));
}

/// The callbacks of the simple settings.
#[test]
fn the_simple_callbacks() {
    let site = plain();
    let run = |id: &str, given: Value| setting(id).sanitize(&site, &given);
    assert_eq!(value(run("custom_logo", text("12abc"))), Value::Int(12));
    assert_eq!(value(run("custom_logo", Value::Int(-5))), Value::Int(5));
    assert_eq!(value(run("blogname", text("x"))), text("x"));
    assert_eq!(value(run("background_color", text("#fff"))), text("fff"));
    assert_eq!(run("background_color", text("nope")), Sanitized::Null);
    assert_eq!(
        value(run("external_header_video", text(" http://y.test/a b \n"))),
        text("http://y.test/a%20b")
    );
    let site = Site::with(vec![("custom-header", "default-text-color", text("333"))]);
    let color = |given| value(setting("header_textcolor").sanitize(&site, &text(given)));
    assert_eq!(color("blank"), text("blank"));
    assert_eq!(color("#ABC"), text("ABC"));
    assert_eq!(color("nope"), text("333"));
    assert_eq!(color(""), text("333"));
}

/// The background settings' allowed values and their messages.
#[test]
fn the_background_callbacks() {
    let site = plain();
    let run = |id: &str, given: Value| setting(id).sanitize(&site, &given);
    let invalid = |id: &str, message: &str| {
        let wanted = Sanitized::Invalid(vec![("invalid_value".into(), message.into())]);
        assert_eq!(run(id, text("bogus")), wanted, "{id}");
        assert_eq!(run(id, Value::Int(1)), wanted, "{id}");
    };
    invalid("background_repeat", "Invalid value for background repeat.");
    invalid(
        "background_attachment",
        "Invalid value for background attachment.",
    );
    invalid(
        "background_position_x",
        "Invalid value for background position X.",
    );
    invalid(
        "background_position_y",
        "Invalid value for background position Y.",
    );
    invalid("background_size", "Invalid value for background size.");
    invalid("background_preset", "Invalid value for background size.");
    assert_eq!(
        value(run("background_repeat", text("no-repeat"))),
        text("no-repeat")
    );
    assert_eq!(
        value(run("background_attachment", text("fixed"))),
        text("fixed")
    );
    assert_eq!(
        value(run("background_position_x", text("left"))),
        text("left")
    );
    assert_eq!(
        value(run("background_position_y", text("bottom"))),
        text("bottom")
    );
    assert_eq!(value(run("background_size", text("cover"))), text("cover"));
    assert_eq!(value(run("background_preset", text("fit"))), text("fit"));
    assert_eq!(value(run("background_image", text(""))), text(""));
    assert_eq!(value(run("background_image", Value::Int(0))), text(""));
    assert_eq!(
        value(run("background_image_thumb", text("http://a.test/b c.png"))),
        text("http://a.test/b%20c.png")
    );
    let mut unknown = *setting("background_size");
    unknown.id = "background_other";
    let wanted = Sanitized::Invalid(vec![(
        "unrecognized_setting".into(),
        "Unrecognized background setting.".into(),
    )]);
    assert_eq!(unknown.sanitize(&site, &text("x")), wanted);
}

/// The header image's choice: a text, or a list of fields each checked.
#[test]
fn the_header_image_choice() {
    let site = plain();
    let run = |given: Value| setting("header_image_data").sanitize(&site, &given);
    assert_eq!(
        value(run(text("<b>remove-header</b>"))),
        text("remove-header")
    );
    assert_eq!(run(Value::Int(3)), Sanitized::Null);
    assert_eq!(run(Value::Null), Sanitized::Null);
    assert_eq!(
        value(run(map(&[("choice", text(" random-default-image "))]))),
        map(&[("choice", text("random-default-image"))])
    );
    assert_eq!(run(map(&[("choice", Value::Int(1))])), Sanitized::Null);
    let all = map(&[
        ("attachment_id", text("7x")),
        ("url", text("http://a.test/x y.png")),
        ("thumbnail_url", text("http://a.test/t.png")),
        ("timestamp", Value::Int(-4)),
        ("width", text("20")),
        (
            "height",
            Value::Float(hyscribe_phpser::Float::parse(b"30.5").unwrap()),
        ),
        ("alt_text", text("<i>alt</i>")),
        ("attachment_parent", Value::Bool(true)),
        ("other", Value::Int(1)),
    ]);
    assert_eq!(
        value(run(all.clone())),
        map(&[
            ("attachment_id", Value::Int(7)),
            ("url", text("http://a.test/x%20y.png")),
            ("thumbnail_url", text("http://a.test/t.png")),
            ("timestamp", Value::Int(4)),
            ("width", Value::Int(20)),
            ("height", Value::Int(30)),
            ("alt_text", text("alt")),
            ("attachment_parent", Value::Int(1)),
        ])
    );
    assert_eq!(
        value(run(map(&[("choice", all)])))
            .get_str("choice")
            .unwrap()
            .get_str("width"),
        Some(&Value::Int(20))
    );
    assert_eq!(
        value(run(map(&[("attachment_id", Value::Int(0))]))),
        map(&[("attachment_id", Value::Int(0))])
    );
    for bad in [
        map(&[("attachment_id", map(&[]))]),
        map(&[("attachment_id", Value::Int(8))]),
        map(&[("attachment_id", Value::Int(99))]),
        map(&[("url", Value::Int(1))]),
        map(&[("thumbnail_url", map(&[]))]),
        map(&[("timestamp", map(&[]))]),
        map(&[("alt_text", Value::Int(1))]),
        map(&[("attachment_parent", map(&[]))]),
    ] {
        assert_eq!(run(bad.clone()), Sanitized::Null, "{bad:?}");
    }
    let invalid = Sanitized::Invalid(vec![("invalid_url".into(), "Invalid URL.".into())]);
    assert_eq!(run(map(&[("url", text("javascript:alert(1)"))])), invalid);
    assert_eq!(
        run(map(&[("thumbnail_url", text("javascript:alert(1)"))])),
        invalid
    );
}

/// The header video's size and type, and the external one's host.
#[test]
fn the_header_video_validation() {
    let site = plain();
    let run = |id: &str, given: Value| setting(id).validate(&site, &given);
    let codes = |problems: Vec<Problem>| -> Vec<String> {
        problems.into_iter().map(|(code, _)| code).collect()
    };
    assert!(run("header_video", Value::Int(0)).is_empty());
    assert!(run("header_video", Value::Int(99)).is_empty());
    assert_eq!(
        codes(run("header_video", Value::Int(8))),
        ["size_too_large"]
    );
    assert_eq!(
        codes(run("header_video", Value::Int(9))),
        ["invalid_file_type"]
    );
    assert_eq!(
        codes(run("header_video", Value::Int(7))),
        ["invalid_file_type"]
    );
    assert!(run("external_header_video", text("")).is_empty());
    for good in [
        "https://www.youtube.com/watch?v=1",
        "http://youtu.be/1",
        "https://youtube.com/watch",
    ] {
        assert!(
            run("external_header_video", text(good)).is_empty(),
            "{good}"
        );
    }
    for bad in [
        "http://vimeo.com/1",
        "https://www.youtube.com/embed/1",
        "ftp://youtu.be/1",
    ] {
        assert_eq!(
            run("external_header_video", text(bad)),
            [(
                "invalid_url".into(),
                "Please enter a valid YouTube URL.".into()
            )],
            "{bad}"
        );
    }
    assert!(run("blogname", text("x")).is_empty());
}

/// Additional CSS refuses a closing style tag, however it is cased or ended.
#[test]
fn the_css_may_not_close_the_style_tag() {
    let css = core("custom_css[theme]", "theme").unwrap();
    let site = plain();
    let run = |given: &str| css.validate(&site, &text(given));
    for fine in [
        "a { color: red }",
        "a > b {}",
        "</styled>",
        "</style3>",
        "1 < 2 </stylx",
    ] {
        assert!(run(fine).is_empty(), "{fine}");
    }
    let message = |given: &str| run(given).remove(0).1;
    assert_eq!(
        message("a</style"),
        "The CSS must not end in \"&lt;/style\"."
    );
    assert_eq!(
        message("a</STYLE"),
        "The CSS must not end in \"&lt;/STYLE\"."
    );
    for ender in [" ", "\t", "\u{c}", "\r", "\n", "/", ">"] {
        let given = format!("a{{}}</style{ender}b");
        let shown = if ender == ">" { "&gt;" } else { ender };
        assert_eq!(
            message(&given),
            format!("The CSS must not contain \"&lt;/style{shown}\"."),
        );
    }
    assert_eq!(message("a<"), "The CSS must not end in \"&lt;\".");
    assert_eq!(message("x</sty"), "The CSS must not end in \"&lt;/sty\".");
    assert_eq!(run("a</style>").len(), 1);
    assert_eq!(run("<<//style </StYlE\n")[0].0, "illegal_markup");
}

/// `sprintf()`'s `%s`, its numbered form and what it leaves alone.
#[test]
fn a_format_is_filled_as_sprintf_fills_it() {
    let args = ["A".to_string(), "B".to_string()];
    let cases: [(&[u8], &[u8]); 13] = [
        (b"%s-%s", b"A-B"),
        (b"%s-%s-%s", b"A-B-"),
        (b"%2$s-%1$s", b"B-A"),
        (b"%1$s%1$s", b"AA"),
        (b"100%%", b"100%"),
        (b"%$s", b"%$s"),
        (b"%1$%", b"%1$%"),
        (b"%1$", b"%1$"),
        (b"%0$s", b"A"),
        (b"%9$s.", b"."),
        (b"50%", b"50%"),
        (b"%d", b"%d"),
        (b"%12", b"%12"),
    ];
    for (format, filled) in cases {
        assert_eq!(fill(format, &args), filled, "{}", string(format));
    }
}

/// Every setting has the arguments `register_controls()` of WordPress 7.2
/// gives it, no more and no fewer.
#[test]
fn each_setting_has_php_s_arguments() {
    use super::Default::{Empty, Number, Support};
    let mods = "edit_theme_options";
    let feature = "custom-background";
    let named = |id: &'static str| Core {
        id,
        kind: Kind::ThemeMod,
        update: Update::Store,
        capability: mods,
        supports: &[],
        default: Empty,
        sanitize: Sanitize::None,
        validate: Validate::None,
        hashed_for_js: false,
        registered: Registered::Always,
        transport: Transport::Refresh,
    };
    let option = |id, default| {
        let mut option = named(id);
        option.kind = Kind::Option;
        option.capability = "manage_options";
        option.default = default;
        option
    };
    let supported = |id, supports, sanitize| {
        let mut setting = named(id);
        setting.supports = supports;
        setting.sanitize = sanitize;
        setting
    };
    let background = |id, key| {
        let mut setting = supported(id, &["custom-background"], Sanitize::Background);
        setting.default = Support(feature, key);
        setting.transport = Transport::Background;
        setting
    };

    let mut active = named("active_theme");
    active.capability = "switch_themes";
    active.update = Update::Nothing;
    let mut text = supported(
        "header_text",
        &["custom-logo", "header-text"],
        Sanitize::Absint,
    );
    text.default = Number(1);
    text.registered = Registered::NoHeaderText;
    let mut icon = option("site_icon", Empty);
    icon.transport = Transport::PostMessage;
    let mut logo = supported("custom_logo", &["custom-logo"], Sanitize::Absint);
    logo.transport = Transport::PostMessage;
    let header = &["custom-header", "header-text"];
    let mut color = supported("header_textcolor", header, Sanitize::HeaderTextcolor);
    color.default = Support("custom-header", "default-text-color");
    color.hashed_for_js = true;
    let mut behind = background("background_color", "default-color");
    behind.sanitize = Sanitize::HexNoHash;
    behind.hashed_for_js = true;
    let video = &["custom-header", "video"];
    let mut file = supported("header_video", video, Sanitize::Absint);
    file.validate = Validate::HeaderVideo;
    file.transport = Transport::PostMessage;
    let mut linked = supported("external_header_video", video, Sanitize::ExternalVideo);
    linked.validate = Validate::ExternalHeaderVideo;
    linked.transport = Transport::PostMessage;
    let mut image = supported("header_image", &["custom-header"], Sanitize::None);
    image.default = Default::HeaderImage;
    image.update = Update::Nothing;
    image.transport = Transport::HeaderVideo;
    let data = Sanitize::HeaderImageData;
    let mut data = supported("header_image_data", &["custom-header"], data);
    data.update = Update::HeaderImage;
    data.transport = Transport::HeaderVideo;
    let mut thumb = background("background_image_thumb", "");
    thumb.default = Empty;
    thumb.update = Update::RemoveMod;
    thumb.transport = Transport::Refresh;

    let expected = [
        active,
        option("blogname", Default::Option("blogname")),
        option("blogdescription", Default::Option("blogdescription")),
        text,
        icon,
        logo,
        color,
        behind,
        file,
        linked,
        image,
        data,
        background("background_image", "default-image"),
        thumb,
        background("background_preset", "default-preset"),
        background("background_position_x", "default-position-x"),
        background("background_position_y", "default-position-y"),
        background("background_size", "default-size"),
        background("background_repeat", "default-repeat"),
        background("background_attachment", "default-attachment"),
        option("show_on_front", Default::Option("show_on_front")),
        option("page_on_front", Empty),
        option("page_for_posts", Empty),
    ];
    assert_eq!(format!("{CORE:#?}"), format!("{expected:#?}"));
    let mut css = named("custom_css");
    css.kind = Kind::CustomCss;
    css.capability = "edit_css";
    css.validate = Validate::CustomCss;
    css.transport = Transport::PostMessage;
    assert_eq!(format!("{CUSTOM_CSS:?}"), format!("{css:?}"));
}

/// A header video of exactly 8 MB is not too large.
#[test]
fn a_header_video_may_be_8_mb() {
    let video = setting("header_video").validate(&plain(), &Value::Int(10));
    assert!(video.is_empty(), "{video:?}");
}

/// The helpers that build the table of core's settings, run outside its
/// constant: a theme mod with the defaults, an option kept under
/// `manage_options`, and a background setting's support and default.
#[test]
fn the_helpers_of_core_s_settings_build_their_kinds() {
    use std::hint::black_box;
    let base = base(black_box("any_mod"));
    assert_eq!(base.id, "any_mod");
    assert!(matches!(base.kind, Kind::ThemeMod));
    assert_eq!(base.capability, "edit_theme_options");
    assert!(base.supports.is_empty());
    let option = option(black_box("any_option"), Default::Option("any_option"));
    assert!(matches!(option.kind, Kind::Option));
    assert_eq!(option.capability, "manage_options");
    assert!(matches!(option.default, Default::Option("any_option")));
    let background = background(black_box("background_x"), black_box("default-x"));
    assert_eq!(background.supports, ["custom-background"]);
    assert!(matches!(
        background.default,
        Default::Support("custom-background", "default-x")
    ));
    assert!(matches!(background.sanitize, Sanitize::Background));
    assert!(matches!(background.kind, Kind::ThemeMod));
}
