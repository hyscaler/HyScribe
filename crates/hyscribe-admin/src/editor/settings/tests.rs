// SPDX-License-Identifier: AGPL-3.0-or-later

//! What the editor's goldens do not reach: their site has no unfiltered
//! HTML, the bundled theme's duotone presets are all six-digit hex colors,
//! and its posts keep their default template.

use hyscribe_phpser::{Key, Value, json_decode};

use super::*;

fn keys(value: &Value) -> Vec<String> {
    let entries = value.as_array().unwrap_or_default();
    entries
        .iter()
        .map(|(k, _)| String::from_utf8_lossy(&k.to_php_string()).into_owned())
        .collect()
}

/// `get_allowed_mime_types()` keeps `htm|html` after `css` and `js` after
/// `rtf`, where `wp_get_mime_types()` lists them.
#[test]
fn unfiltered_html_allows_html_and_scripts() {
    let filtered = keys(&allowed_mime_types(false));
    let all = keys(&allowed_mime_types(true));
    assert_eq!(all.len(), filtered.len() + 2);
    let after = |key: &str| {
        all.get(all.iter().position(|k| k == key).unwrap() + 1)
            .cloned()
    };
    assert_eq!(after("css").as_deref(), Some("htm|html"));
    assert_eq!(after("rtf").as_deref(), Some("js"));
    assert!(!filtered.contains(&"js".to_string()));
}

/// `colord_parse_hex()` and PHP's printing of the shares, as `php -r`
/// prints `136/255` (0.53333333333333) and `round( 136/255, 2 )`.
#[test]
fn hex_colors_of_every_length() {
    let strings = |c: [&str; 4]| c.map(String::from);
    assert_eq!(channels(b"#fff"), Some(strings(["1", "1", "1", "1"])));
    assert_eq!(channels(b"#0008"), Some(strings(["0", "0", "0", "0.53"])));
    assert_eq!(
        channels(b"#88000088"),
        Some(strings(["0.53333333333333", "0", "0", "0.53"]))
    );
    for invalid in [&b"#12345"[..], b"red", b"#ggg", b"#1234567"] {
        assert_eq!(channels(invalid), None);
    }
}

/// A later origin's preset of a slug replaces an earlier one's in place,
/// and colors that are not hex are left out of the filter.
#[test]
fn duotone_presets_by_filter() {
    let settings = json_decode(
        br##"{"color":{"duotone":{"default":[{"slug":"a","colors":["#000","#fff"]},{"slug":"b","colors":["#000","#fff"]}],"theme":[{"slug":"a","colors":["#fff","hsl(0,0%,0%)"]}]}}}"##,
    )
    .unwrap();
    let presets = duotone_presets(&settings);
    let ids: Vec<&str> = presets.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids, ["wp-duotone-a", "wp-duotone-b"]);
    assert_eq!(presets[0].1.len(), 2);
    let styles = duotone_styles(&settings);
    let svgs = styles[0].get_str("assets").unwrap().to_php_string();
    assert!(String::from_utf8_lossy(&svgs).contains("tableValues=\"1\""));
    assert_eq!(
        duotone_styles(&Value::Null),
        Vec::<hyscribe_phpser::Value>::new()
    );
}

/// A feature path through what is not an array takes nothing.
#[test]
fn features_missing_are_left() {
    let mut features = json_decode(br#"{"color":{"custom":true},"spacing":1}"#).unwrap();
    assert_eq!(take(&mut features, &["spacing", "units"]), None);
    assert_eq!(take(&mut features, &["spacing", "units", "px"]), None);
    assert_eq!(take(&mut features, &["spacing"]), Some(Value::Int(1)));
    assert_eq!(take(&mut Value::Null, &["color"]), None);
    assert_eq!(take(&mut features, &[]), None);
    assert_eq!(
        take(&mut features, &["color", "custom"]),
        Some(Value::Bool(true))
    );
    assert_eq!(take(&mut features, &["nope", "x"]), None);
    assert_eq!(take(&mut features, &["color", "nope"]), None);
    assert_eq!(by_origin(&Value::Null, &["p"]), None);
    let by = json_decode(br#"{"p":{"default":[1]}}"#).unwrap();
    assert_eq!(
        by_origin(&by, &["p"]),
        Some(Value::Array(vec![(Key::Int(0), Value::Int(1))]))
    );
    assert_eq!(
        by_origin(&json_decode(br#"{"p":{}}"#).unwrap(), &["p"]),
        Some(Value::Null)
    );
}

#[test]
fn templates_by_slug() {
    assert_eq!(template_slug(b"", "page"), "page");
    assert_eq!(template_slug(b"default", "post"), "single");
    assert_eq!(template_slug(b"page-no-title", "page"), "page-no-title");
    let theme = hyscribe_render::theme::twentytwentyfive();
    assert!(content_attributes(&theme, "single").is_some());
    assert_eq!(content_attributes(&theme, "404"), None);
    assert_eq!(content_attributes(&theme, "nope"), None);
}

/// `imageDimensions` is `wp_get_registered_image_subsizes()` of the names
/// offered: a theme's own `thumbnail` is there as it registered it, and a
/// `medium` with no side is left out (`reference/image-sizes/golden.sh`,
/// its `dimensions` row).
#[test]
fn image_dimensions_are_the_registered_sizes() {
    let settings = defaults(&crate::tests::Role("sizes:administrator"));
    let key = Key::String(b"imageDimensions".to_vec());
    let dimensions = settings.0.iter().find(|(k, _)| *k == key).map(|(_, v)| v);
    let dimensions = dimensions.unwrap();
    assert_eq!(keys(dimensions), ["thumbnail", "large"]);
    let thumbnail = dimensions.get_str("thumbnail").unwrap();
    assert_eq!(thumbnail.get_str("width"), Some(&Value::Int(5)));
    assert_eq!(thumbnail.get_str("height"), Some(&Value::Int(5)));
    assert_eq!(thumbnail.get_str("crop"), Some(&Value::Bool(true)));
}

/// The stylesheets an extension theme's `add_editor_style()` named are the
/// editor's `theme` styles, each with its base URL and not marked global,
/// among the bundled theme's own.
#[test]
fn an_extension_theme_s_editor_styles_join_the_settings() {
    let styles = |role: &'static str| {
        let settings = styles(&crate::tests::Role(role));
        settings.as_array().unwrap_or_default().to_vec()
    };
    let plain = styles("default:administrator");
    let mut given = styles("estyle:administrator");
    let at = given
        .iter()
        .position(|(_, style)| {
            style
                .get_str("css")
                .is_some_and(|css| css.to_php_string() == b".x{}")
        })
        .unwrap();
    let (_, added) = given.remove(at);
    assert_eq!(added.get_str("css").unwrap().to_php_string(), b".x{}");
    let base = added.get_str("baseURL").unwrap().to_php_string();
    assert_eq!(base, b"http://wp.test/e.css");
    let kind = added.get_str("__unstableType").unwrap().to_php_string();
    assert_eq!(kind, b"theme");
    assert_eq!(added.get_str("isGlobalStyles"), Some(&Value::Bool(false)));
    assert_eq!(given.len(), plain.len());
}

/// The settings `block_editor_settings_all` is handed and what it leaves,
/// for `editor`.
fn asked(answers: &[(&str, Value)], editor: Editor) -> (Value, hyscribe_testkit::hooks::Fired) {
    let site = crate::tests::Role("default:administrator");
    let mut custom = Settings(Vec::new());
    custom.set("postLock", text("held"));
    custom.set("postLockUtils", text("nonces"));
    let ask = || get_block_editor_settings(&site, custom, editor);
    let (settings, fired) = hyscribe_testkit::hooks::recorded(answers, ask);
    let mut fired = fired.into_iter();
    let given = fired.find(|(hook, ..)| hook == "block_editor_settings_all");
    (settings, given.unwrap())
}

/// `block_categories_all` is handed the default categories and the context,
/// and an answer is kept as far as it has the shape the editor reads: no
/// array leaves the defaults, of an array the categories without text for a
/// slug and a title, or with an icon that is neither text nor null, go.
#[test]
fn block_categories_go_through_their_filter() {
    let post = Post {
        id: 7,
        ..Post::default()
    };
    let hook = "block_categories_all";
    let default = block_categories();
    let (plain, fired) =
        hyscribe_testkit::hooks::recorded(&[], || block_categories_for(Editor::Post(&post)));
    assert_eq!(plain, default);
    assert!(fired.iter().any(|(name, ..)| name == hook));

    let category = |slug: &str, title: &str, icon: Value| {
        object(vec![
            ("slug", text(slug)),
            ("title", text(title)),
            ("icon", icon),
        ])
    };
    let shop = category("shop", "Shop", Value::Null);
    let dash = category("dash", "Dash", text("admin-post"));
    let answer = Value::Array(vec![
        (Key::String(b"first".to_vec()), shop.clone()),
        (Key::Int(5), object(vec![("slug", text("untitled"))])),
        (Key::Int(6), category("blank", "", Value::Null)),
        (Key::Int(7), category("odd", "Odd", Value::Int(1))),
        (Key::Int(8), text("shop")),
        (Key::Int(9), Value::Array(Vec::new())),
        (Key::Int(10), dash.clone()),
        (
            Key::Int(11),
            object(vec![("slug", text("bare")), ("title", text("Bare"))]),
        ),
    ]);
    let kept = Value::Array(vec![
        (Key::Int(0), shop),
        (Key::Int(1), dash),
        (
            Key::Int(2),
            object(vec![("slug", text("bare")), ("title", text("Bare"))]),
        ),
    ]);
    let ask = || block_categories_for(Editor::Post(&post));
    let (got, fired) = hyscribe_testkit::hooks::recorded(&[(hook, answer.clone())], ask);
    assert_eq!(got, kept);
    let (name, given, args) = fired.into_iter().next().unwrap();
    assert_eq!(name, hook);
    assert_eq!(given, default);
    let context = object(vec![
        ("name", text("core/edit-post")),
        ("post", Value::Int(7)),
    ]);
    assert_eq!(args[..], [context]);
    let (got, _) = hyscribe_testkit::hooks::recorded(&[(hook, text("none"))], ask);
    assert_eq!(got, default);
    // An empty list is an answer too.
    let none = Value::Array(Vec::new());
    let (got, _) = hyscribe_testkit::hooks::recorded(&[(hook, none.clone())], ask);
    assert_eq!(got, none);

    // The editor's settings carry them, under what its caller sets.
    let site = crate::tests::Role("default:administrator");
    let settings = |custom: Settings| {
        let answers = [(hook, answer.clone())];
        let ask = || get_block_editor_settings(&site, custom, Editor::Site(None));
        hyscribe_testkit::hooks::recorded(&answers, ask).0
    };
    let settings_value = settings(Settings(Vec::new()));
    assert_eq!(settings_value.get_str("blockCategories"), Some(&kept));
    let mut custom = Settings(Vec::new());
    custom.set("blockCategories", text("mine"));
    assert_eq!(
        settings(custom).get_str("blockCategories"),
        Some(&text("mine"))
    );
}

/// The filter is handed the settings, null for who holds the post and its
/// nonces, and the context with the post's ID; those come back to what it
/// answers, `canEditCSS` after it. An answer that is no array changes
/// nothing.
#[test]
fn the_settings_go_through_their_filter() {
    let post = Post {
        id: 7,
        ..Post::default()
    };
    let plain = asked(&[], Editor::Post(&post));
    let (_, given, args) = &plain.1;
    for held in WITHHELD {
        assert_eq!(given.get_str(held), Some(&Value::Null), "{held}");
        assert_ne!(plain.0.get_str(held), Some(&Value::Null), "{held}");
    }
    assert_eq!(given.get_str("canEditCSS"), None);
    let context = |name: &str, post: Value| object(vec![("name", text(name)), ("post", post)]);
    assert_eq!(args[..], [context("core/edit-post", Value::Int(7))]);
    let site = asked(&[], Editor::Site(Some(&post))).1.2;
    assert_eq!(site[..], [context("core/edit-site", Value::Int(7))]);
    let site = asked(&[], Editor::Site(None)).1.2;
    assert_eq!(site[..], [context("core/edit-site", Value::Null)]);
    let widgets = asked(&[], Editor::Widgets).1.2;
    assert_eq!(widgets[..], [context("core/edit-widgets", Value::Null)]);
    let widgets = asked(&[], Editor::CustomizeWidgets).1.2;
    let panel = context("core/customize-widgets", Value::Null);
    assert_eq!(widgets[..], [panel]);

    let answer = object(vec![("a", text("b")), ("postLock", text("taken"))]);
    let hook = "block_editor_settings_all";
    let (settings, _) = asked(&[(hook, answer)], Editor::Post(&post));
    assert_eq!(
        keys(&settings),
        ["a", "postLock", "postLockUtils", "canEditCSS"]
    );
    assert_eq!(settings.get_str("postLock"), Some(&text("held")));
    let (settings, _) = asked(&[(hook, text("none"))], Editor::Post(&post));
    assert_eq!(settings, plain.0);
}
