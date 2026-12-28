// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::{Key, encode};

use super::*;
use crate::GlobalStyles;
use crate::tests::{arg, check, fixture, golden};

#[test]
fn layers_match_the_resolver() {
    let fixture = fixture();
    let sources = fixture.sources();
    let mut blocks = Blocks::new(sources.blocks, sources.block_styles);
    assert!(encode(&core_data(sources.core, &blocks)) == golden("raw-core.ser"));
    assert!(encode(&block_data(sources.blocks, &blocks)) == golden("raw-blocks.ser"));
    assert!(
        encode(&theme_data(
            &sources,
            (&|_| Value::Bool(false), true),
            &mut blocks
        )) == golden("raw-theme.ser")
    );
    assert!(encode(&user_data(None, &blocks)) == golden("raw-user.ser"));
    assert!(
        encode(&merged(&sources, (&|_| Value::Bool(false), true)).0) == golden("raw-merged.ser")
    );
}

#[test]
fn matches_user_global_styles() {
    let fixture = fixture();
    check("user", |a| {
        let sources = Sources {
            user: Some(arg(a, 0).as_bytes()),
            ..fixture.sources()
        };
        let styles = GlobalStyles::resolve(&sources);
        let blocks = crate::stylesheet::tests::stylesheet_of(&styles.tree());
        let parts = [
            styles.settings().clone(),
            styles.styles().clone(),
            string(&styles.stylesheet()),
            string(&styles.inline_css_with(&|_| false, "")),
            php::get(&blocks, &["blocks"]).unwrap().clone(),
        ];
        Value::Array(
            parts
                .into_iter()
                .enumerate()
                .map(|(i, v)| (Key::Int(i as i64), v))
                .collect(),
        )
    });
}

#[test]
fn themes_without_theme_json() {
    let fixture = fixture();
    let sources = Sources {
        theme: None,
        theme_styles: &[],
        ..fixture.sources()
    };
    let styles = GlobalStyles::resolve(&sources);
    assert_eq!(
        styles.setting(&["color", "defaultPalette"]),
        Some(&Value::Bool(true))
    );
    assert_eq!(
        styles.setting(&["shadow", "defaultPresets"]),
        Some(&Value::Bool(false))
    );
}

#[test]
fn block_style_partials() {
    let mut blocks = Blocks::new(&[], &[]);
    let files = [
        ("b/untitled.json".to_owned(), br#"{"version": 3, "blockTypes": ["core/x"], "styles": {"color": {"text": "a"}}}"#.to_vec()),
        ("a/titled.json".to_owned(), br#"{"version": 3, "blockTypes": ["core/x"], "title": "My Style", "styles": {"color": {"text": "b"}}}"#.to_vec()),
        ("c/none.json".to_owned(), br#"{"version": 3, "title": "Theme variation"}"#.to_vec()),
        ("d/empty.json".to_owned(), br#"{"version": 3, "blockTypes": [], "styles": {"color": {"text": "c"}}}"#.to_vec()),
        ("e/bad.json".to_owned(), b"{".to_vec()),
        ("f/unstyled.json".to_owned(), br#"{"version": 3, "blockTypes": ["core/x"], "title": "Unstyled"}"#.to_vec()),
    ];
    let theme = br#"{"version": 3, "styles": {"variations": {"my-style": {"color": {"background": "v"}}}, "blocks": {"core/x": {"variations": {"untitled": {"color": {"background": "w"}}}}}}}"#;
    let sources = Sources {
        core: b"",
        blocks: &[],
        block_styles: &[],
        theme: Some(theme),
        theme_styles: &files,
        parent_theme: None,
        user: None,
    };
    let names: Vec<String> = super::partials(&files, &blocks)
        .iter()
        .map(variation_name)
        .collect();
    assert_eq!(names, ["my-style", "untitled", "empty", "unstyled"]);
    let data = inject(decode(theme), &super::partials(&files, &blocks));
    let variations = php::get(&data, &["styles", "blocks", "core/x", "variations"]).unwrap();
    let expected = json_decode(
        br#"{"untitled": {"color": {"text": "a", "background": "w"}}, "my-style": {"color": {"text": "b", "background": "v"}}}"#,
    )
    .unwrap();
    assert_eq!(variations, &expected);
    // Unregistered blocks keep nothing.
    let raw = theme_data(&sources, (&|_| Value::Bool(false), true), &mut blocks);
    assert_eq!(php::get(&raw, &["styles"]), None);
}

/// A child theme's `theme.json` is merged over its parent's: what only the
/// parent has stays, a list the child sets replaces a preset list, and the
/// top level lists merge by position, as `array_replace_recursive()` does.
#[test]
fn a_child_theme_s_theme_json_is_merged_over_its_parent_s() {
    let fixture = fixture();
    let child = br##"{"version":3,"settings":{"color":{"palette":[{"slug":"c","color":"#111111","name":"C"}]}},"templateParts":[{"name":"a","area":"footer"}],"customTemplates":[{"name":"x","title":"X"}]}"##;
    let parent = br#"{"version":3,"settings":{"layout":{"contentSize":"500px"}},"templateParts":[{"name":"p","area":"header","title":"P"},{"name":"q","area":"header"}]}"#;
    let sources = Sources {
        theme: Some(child),
        parent_theme: Some(parent),
        theme_styles: &[],
        ..fixture.sources()
    };
    let styles = GlobalStyles::resolve(&sources);
    let size = styles.setting(&["layout", "contentSize"]).unwrap();
    assert_eq!(size.to_php_string(), b"500px");
    let palette = styles.setting(&["color", "palette", "theme"]).unwrap();
    assert_eq!(palette.as_array().unwrap().len(), 1);
    let parts = styles.list("templateParts");
    assert_eq!(parts.len(), 2);
    let first = &parts[0].1;
    let field = |name| first.get_str(name).unwrap().to_php_string();
    assert_eq!(field("name"), b"a");
    assert_eq!(field("area"), b"footer");
    assert_eq!(field("title"), b"P");
    assert_eq!(styles.list("customTemplates").len(), 1);
    assert_eq!(styles.list("nothing"), []);
    // Without a parent's file, only the child's own is read.
    let alone = Sources {
        parent_theme: None,
        ..sources
    };
    assert_eq!(GlobalStyles::resolve(&alone).list("templateParts").len(), 1);
}

/// A classic theme's settings without a `theme.json`, from the theme
/// supports of each case of `reference/theme-json/supports-golden.php`.
#[test]
fn classic_theme_supports_give_settings() {
    let fixture = fixture();
    let json = |text: &str| json_decode(text.as_bytes()).unwrap();
    let list = |items: &[Value]| {
        let entries = items.iter().enumerate();
        Value::Array(
            entries
                .map(|(at, item)| (Key::Int(at as i64), item.clone()))
                .collect(),
        )
    };
    let palette = json(r##"[{"name":"Ink","slug":"ink","color":"#111111"}]"##);
    let gradient =
        json(r#"[{"name":"Dusk","slug":"dusk","gradient":"linear-gradient(#000,#fff)"}]"#);
    let sizes = json(
        r#"[{"name":"S","slug":"s","size":12},{"name":"M","slug":"m","size":"1.5rem"},{"name":"L","slug":"l","size":"20"}]"#,
    );
    let spacing = json(r#"[{"name":"One","slug":"1","size":"1rem"}]"#);
    let on = Value::Bool(true);
    let cases: [(&str, Vec<(&str, Value)>); 4] = [
        ("none", Vec::new()),
        (
            "presets",
            vec![
                ("editor-color-palette", list(std::slice::from_ref(&palette))),
                ("editor-gradient-presets", list(&[gradient])),
                ("editor-font-sizes", list(std::slice::from_ref(&sizes))),
                ("custom-line-height", on.clone()),
                ("custom-spacing", on.clone()),
                ("custom-units", on.clone()),
                ("link-color", on.clone()),
            ],
        ),
        (
            "defaults",
            vec![
                ("disable-custom-colors", on.clone()),
                ("disable-custom-font-sizes", on.clone()),
                ("disable-custom-gradients", on.clone()),
                ("custom-units", list(&[string("rem"), string("em")])),
                ("editor-color-palette", list(&[palette])),
                ("editor-font-sizes", list(&[sizes])),
                ("editor-spacing-sizes", list(&[spacing])),
                ("default-color-palette", on.clone()),
                ("default-gradient-presets", on.clone()),
                ("default-font-sizes", on.clone()),
                ("default-spacing-sizes", on.clone()),
                ("border", on.clone()),
                ("appearance-tools", on.clone()),
            ],
        ),
        (
            "null",
            vec![
                ("editor-color-palette", list(&[Value::Null])),
                ("editor-font-sizes", list(&[Value::Bool(false)])),
            ],
        ),
    ];
    let golden = String::from_utf8(golden("classic-supports.tsv")).unwrap();
    for ((case, supports), line) in cases.iter().zip(golden.lines()) {
        let (name, settings) = line.split_once('\t').unwrap();
        assert_eq!(name, *case);
        let support = |feature: &str| {
            let found = supports.iter().find(|(known, _)| *known == feature);
            found.map_or(Value::Bool(false), |(_, value)| value.clone())
        };
        let sources = Sources {
            theme: None,
            theme_styles: &[],
            ..fixture.sources()
        };
        let mut blocks = Blocks::new(sources.blocks, sources.block_styles);
        let raw = theme_data(&sources, (&support, true), &mut blocks);
        let ours = encode(php::get(&raw, &["settings"]).unwrap());
        assert!(ours == hyscribe_testkit::unhex(settings), "{case}");
    }
    assert_eq!(golden.lines().count(), cases.len());
}

/// PHP's `foreach` over font sizes that are no array changes nothing.
#[test]
fn font_sizes_that_are_no_list_stay() {
    assert_eq!(with_px(Value::Bool(true)), Value::Bool(true));
}

/// `wp_theme_json_data_theme` and `wp_theme_json_data_user` are handed the
/// layer as an array and use the array they answer; an answer that is no
/// array leaves the layer as it was.
#[test]
fn the_theme_json_data_filters_replace_a_layer() {
    let fixture = fixture();
    let sources = fixture.sources();
    let blocks = Blocks::new(sources.blocks, sources.block_styles);
    let changed = Value::Array(vec![
        (Key::String(b"version".to_vec()), Value::Int(3)),
        (
            Key::String(b"styles".to_vec()),
            Value::Array(vec![(
                Key::String(b"color".to_vec()),
                Value::Array(vec![(
                    Key::String(b"text".to_vec()),
                    Value::String(b"#123456".to_vec()),
                )]),
            )]),
        ),
    ]);
    let (hook, run) = (
        "wp_theme_json_data_user",
        (|blocks: &Blocks| user_data(None, blocks)) as fn(&Blocks) -> Value,
    );
    {
        let before = run(&blocks);
        let (after, fired) =
            hyscribe_testkit::hooks::recorded(&[(hook, changed.clone())], || run(&blocks));
        assert_eq!(fired.len(), 1);
        assert_eq!(fired[0].1, before);
        assert_ne!(after, before);
        assert_eq!(
            php::get(&after, &["styles", "color", "text"]),
            Some(&Value::String(b"#123456".to_vec()))
        );
        let (kept, _) =
            hyscribe_testkit::hooks::recorded(&[(hook, Value::Bool(false))], || run(&blocks));
        assert_eq!(kept, before);
    }
    let mut blocks = Blocks::new(sources.blocks, sources.block_styles);
    let before = theme_data(&sources, (&|_| Value::Bool(false), true), &mut blocks);
    let (after, fired) =
        hyscribe_testkit::hooks::recorded(&[("wp_theme_json_data_theme", changed.clone())], || {
            theme_data(&sources, (&|_| Value::Bool(false), true), &mut blocks)
        });
    // `get_theme_data()` asks twice, over the theme's own data each time.
    assert_eq!(fired.len(), 2);
    assert_eq!(fired[0].1, fired[1].1);
    assert_ne!(after, before);
    // A classic theme's page asks once.
    let (classic, fired) =
        hyscribe_testkit::hooks::recorded(&[("wp_theme_json_data_theme", changed.clone())], || {
            theme_data(&sources, (&|_| Value::Bool(false), false), &mut blocks)
        });
    assert_eq!(fired.len(), 1);
    assert_eq!(classic, after);
}

/// Each call for a child theme is also handed its parent's own data.
#[test]
fn a_child_theme_s_filter_is_handed_its_parent_s_file() {
    let fixture = fixture();
    let parent = br#"{"version":3,"settings":{"typography":{"fontFamilies":[{"slug":"own"}]}}}"#;
    let sources = Sources {
        parent_theme: Some(parent),
        ..fixture.sources()
    };
    let mut blocks = Blocks::new(sources.blocks, sources.block_styles);
    let hook = ("wp_theme_json_data_theme", Value::Null);
    let (_, fired) = hyscribe_testkit::hooks::recorded(&[hook], || {
        theme_data(&sources, (&|_| Value::Bool(false), true), &mut blocks)
    });
    let handed: Vec<_> = fired.iter().map(|call| call.2.clone()).collect();
    assert_eq!(handed, [vec![decode(parent)], vec![decode(parent)]]);
}
