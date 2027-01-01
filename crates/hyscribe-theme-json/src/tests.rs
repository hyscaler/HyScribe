// SPDX-License-Identifier: AGPL-3.0-or-later

use std::fs;
use std::path::{Path, PathBuf};

use hyscribe_phpser::{encode, json_decode};

use super::*;
use hyscribe_testkit::unhex;

/// The inputs of the default install, owned.
pub(crate) struct Fixture {
    pub(crate) core: Vec<u8>,
    pub(crate) blocks: Vec<BlockType>,
    pub(crate) styles: Vec<(String, String)>,
    pub(crate) theme: Vec<u8>,
    pub(crate) theme_styles: Vec<(String, Vec<u8>)>,
}

impl Fixture {
    pub(crate) fn sources(&self) -> Sources<'_> {
        Sources {
            core: &self.core,
            blocks: &self.blocks,
            block_styles: &self.styles,
            theme: Some(&self.theme),
            theme_styles: &self.theme_styles,
            parent_theme: None,
            user: None,
        }
    }
}

pub(crate) fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A golden file of `reference/theme-json/golden.sh`.
pub(crate) fn golden(name: &str) -> Vec<u8> {
    fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/golden")
            .join(name),
    )
    .unwrap()
}

fn lines(name: &str) -> Vec<String> {
    String::from_utf8(golden(name))
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

/// Twenty Twenty-Five on WordPress 7.1.5, as the oracle has it.
pub(crate) fn fixture() -> Fixture {
    let blocks = lines("registry.txt")
        .into_iter()
        .map(|name| {
            let dir = root()
                .join("wordpress/wp-includes/blocks")
                .join(name.trim_start_matches("core/"));
            let json =
                fs::read(dir.join("block.json")).unwrap_or_else(|_| golden("post-comments.json"));
            BlockType {
                name,
                metadata: json_decode(&json).unwrap(),
            }
        })
        .collect();
    let styles = lines("registered-styles.tsv")
        .iter()
        .map(|l| {
            let (block, style) = l.split_once('\t').unwrap();
            (block.to_owned(), style.to_owned())
        })
        .collect();
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/theme-styles");
    let mut theme_styles = Vec::new();
    for dir in ["blocks", "sections"] {
        for file in fs::read_dir(base.join(dir)).unwrap() {
            let file = file.unwrap().path();
            let name = format!("{dir}/{}", file.file_name().unwrap().to_string_lossy());
            theme_styles.push((name, fs::read(&file).unwrap()));
        }
    }
    Fixture {
        core: fs::read(root().join("wordpress/wp-includes/theme.json")).unwrap(),
        blocks,
        styles,
        theme: fs::read(root().join("themes/twentytwentyfive/theme.json")).unwrap(),
        theme_styles,
    }
}

/// The default install, resolved once.
pub(crate) fn resolved() -> &'static GlobalStyles {
    static RESOLVED: std::sync::OnceLock<GlobalStyles> = std::sync::OnceLock::new();
    RESOLVED.get_or_init(|| GlobalStyles::resolve(&fixture().sources()))
}

/// The default install's block metadata.
pub(crate) fn blocks() -> &'static blocks::Blocks {
    &resolved().blocks
}

/// Checks `ours` against every case of `kind` in `cases.tsv`: PHP's
/// `serialize()` of its result for the same JSON arguments.
pub(crate) fn check(kind: &str, ours: impl Fn(&[Value]) -> Value) {
    check_except(kind, ours, |_, expected| expected);
}

/// [`check`] where `meant` turns PHP's answer for the arguments into the
/// one HyScribe means to give, for the deliberate differences.
pub(crate) fn check_except(
    kind: &str,
    ours: impl Fn(&[Value]) -> Value,
    meant: impl Fn(&[Value], Vec<u8>) -> Vec<u8>,
) {
    let golden = String::from_utf8(golden("cases.tsv")).unwrap();
    let mut count = 0;
    let mut failures = Vec::new();
    for line in golden.lines() {
        let mut fields = line.split('\t');
        if fields.next() != Some(kind) {
            continue;
        }
        let json = unhex(fields.next().unwrap());
        let expected = unhex(fields.next().unwrap());
        let args: Vec<Value> = php::entries(&json_decode(&json).unwrap())
            .iter()
            .map(|(_, v)| v.clone())
            .collect();
        let got = encode(&ours(&args));
        let expected = meant(&args, expected);
        if got != expected {
            failures.push(format!(
                "{}\n  php:  {}\n  ours: {}",
                String::from_utf8_lossy(&json),
                String::from_utf8_lossy(&expected),
                String::from_utf8_lossy(&got)
            ));
        }
        count += 1;
    }
    assert!(count > 0, "no {kind} cases");
    assert!(
        failures.is_empty(),
        "{} of {count} {kind} cases differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// A string result as PHP has it.
pub(crate) fn text(s: &str) -> Value {
    php::string(s)
}

/// A string argument.
pub(crate) fn arg(args: &[Value], i: usize) -> &str {
    php::as_str(&args[i]).unwrap()
}

/// The front page's blocks.
const ON_PAGE: [&str; 13] = [
    "core/site-title",
    "core/page-list",
    "core/navigation",
    "core/group",
    "core/heading",
    "core/post-title",
    "core/paragraph",
    "core/post-content",
    "core/post-date",
    "core/post-template",
    "core/spacer",
    "core/columns",
    "core/navigation-link",
];

/// A classic theme without a `theme.json` has only the base layout styles:
/// no alignment rules, the flex layout kept.
#[test]
fn a_theme_without_theme_json_has_base_layout_styles() {
    let fixture = fixture();
    let sources = Sources {
        theme: None,
        theme_styles: &[],
        ..fixture.sources()
    };
    let none = |_: &str| Value::Bool(false);
    let css = GlobalStyles::resolve_classic(&sources, &none).stylesheet();
    assert!(!css.contains(".is-layout-flow > .alignleft"));
    assert!(!css.contains(".is-layout-constrained > .alignleft"));
    assert!(css.contains("body .is-layout-flex{display: flex;}"));
    let with_json = GlobalStyles::resolve_classic(&fixture.sources(), &none).stylesheet();
    assert!(with_json.contains(".is-layout-flow > .alignleft"));
}

/// A style's variables have the values of the presets and of the custom
/// settings, where they are asked for.
#[test]
fn styles_are_read_with_their_variables_values() {
    let fixture = fixture();
    let own = br##"{"version":3,"settings":{"custom":{"shop":{"gap":"3px"}},"color":{"palette":[{"slug":"ink","name":"Ink","color":"#012"}]}},"styles":{"color":{"text":"var(--wp--preset--color--ink)"},"spacing":{"margin":{"top":"var(--wp--custom--shop--gap)"}}}}"##;
    let sources = Sources {
        theme: Some(own),
        theme_styles: &[],
        ..fixture.sources()
    };
    let styles = GlobalStyles::resolve(&sources);
    let at = |styles: &Value, path: &[&str]| php::get(styles, path).map(Value::to_php_string);
    let resolved = styles.resolved_styles();
    assert_eq!(at(&resolved, &["color", "text"]), Some(b"#012".to_vec()));
    let gap = at(&resolved, &["spacing", "margin", "top"]);
    assert_eq!(gap, Some(b"3px".to_vec()));
    let kept = Some(b"var(--wp--preset--color--ink)".to_vec());
    assert_eq!(at(styles.styles(), &["color", "text"]), kept);
}

/// A theme that supports `disable-layout-styles` has no layout styles, with
/// the other root rules kept.
#[test]
fn a_theme_disables_the_layout_styles() {
    let fixture = fixture();
    let unlaid = |feature: &str| Value::Bool(feature == "disable-layout-styles");
    let styles = GlobalStyles::resolve_classic(&fixture.sources(), &unlaid);
    for css in [styles.stylesheet(), styles.stylesheet_of("styles")] {
        assert!(!css.contains(".is-layout-flow > "));
        assert!(!css.contains(".is-layout-flex{"));
        assert!(css.contains(":where(body) { margin: 0; }"));
        assert!(css.contains(".wp-site-blocks > .alignleft"));
    }
    // A caller tells the themes apart by these features.
    assert!(resolver::THEME_SUPPORTS.contains(&"disable-layout-styles"));
}

/// The admin's stylesheet of a theme without a `theme.json` has no
/// alignment rules either.
#[test]
fn a_part_of_the_stylesheet_has_the_base_layout_styles_too() {
    let fixture = fixture();
    let sources = Sources {
        theme: None,
        theme_styles: &[],
        ..fixture.sources()
    };
    let none = |_: &str| Value::Bool(false);
    let css = GlobalStyles::resolve_classic(&sources, &none).stylesheet_of("styles");
    assert!(!css.contains(".wp-site-blocks > .alignleft"));
    assert!(css.contains("body .is-layout-flex{display: flex;}"));
}

#[test]
fn default_install_matches_php() {
    let fixture = fixture();
    let styles = GlobalStyles::resolve(&fixture.sources());
    assert!(encode(styles.settings()) == golden("settings.ser"));
    assert!(encode(styles.styles()) == golden("styles.ser"));
    assert!(styles.stylesheet().into_bytes() == golden("stylesheet-all.css"));
    let blocks: String = styles
        .block_css()
        .iter()
        .map(|(n, c)| format!("{n}\t{c}\n"))
        .collect();
    assert!(blocks.into_bytes() == golden("blocks.tsv"));
    let mut page = styles.inline_css(&|b| ON_PAGE.contains(&b)).into_bytes();
    page.push(b'\n');
    assert!(page == golden("page.css"));
}

/// A style variation is sanitized as the theme's own data: what the schema
/// does not know goes, and a registered block style's variation stays.
#[test]
fn style_variations_are_sanitized() {
    let fixture = fixture();
    let styles = GlobalStyles::resolve(&fixture.sources());
    let raw = br#"{"version": 3, "title": "T", "nope": 1, "styles": {"blocks": {"core/group": {"variations": {"section-1": {"color": {"text": "red"}}}}}}}"#;
    let data = styles.theme_json(json_decode(raw).unwrap());
    let kept = br#"{"version":3,"title":"T","styles":{"blocks":{"core\/group":{"variations":{"section-1":{"color":{"text":"red"}}}}}}}"#;
    assert_eq!(hyscribe_phpser::json_encode(&data).unwrap(), kept);
}

/// A block style variation partial allows its blocks' pseudo-classes, each
/// once however often the block is named.
#[test]
fn a_partial_s_pseudo_classes_are_not_doubled() {
    let fixture = fixture();
    let styles = GlobalStyles::resolve(&fixture.sources());
    let sanitized = |types: &str| {
        let raw = format!(
            r#"{{"version": 3, "title": "T", "blockTypes": {types}, "styles": {{":hover": {{"color": {{"text": "red"}}}}}}}}"#
        );
        let data = styles.theme_json(json_decode(raw.as_bytes()).unwrap());
        hyscribe_phpser::json_encode(&data).unwrap()
    };
    let once = sanitized(r#"["core/button"]"#);
    assert!(String::from_utf8_lossy(&once).contains(":hover"));
    let twice = sanitized(r#"["core/button", "core/button"]"#);
    assert!(String::from_utf8_lossy(&twice).contains(":hover"));
}

/// A site's global styles post is sanitized as the user's data: its
/// presets are keyed by the `custom` origin (REST `templates-custom.tsv`).
#[test]
fn user_global_styles_are_sanitized() {
    let fixture = fixture();
    let styles = GlobalStyles::resolve(&fixture.sources());
    let raw = br#"{"version": 3, "nope": 1, "settings": {"color": {"palette": [{"slug": "b", "color": "red", "name": "B"}]}}}"#;
    let data = styles.user_theme_json(json_decode(raw).unwrap());
    let kept = br#"{"version":3,"settings":{"color":{"palette":{"custom":[{"slug":"b","color":"red","name":"B"}]}}}}"#;
    assert_eq!(hyscribe_phpser::json_encode(&data).unwrap(), kept);
}

#[test]
fn lookups() {
    let fixture = fixture();
    let styles = GlobalStyles::resolve(&fixture.sources());
    assert!(styles.use_root_padding_aware_alignments());
    assert!(styles.has_block_gap_support());
    assert_eq!(
        styles.style(&["spacing", "blockGap"]),
        Some(&php::string("1.2rem"))
    );
    assert_eq!(
        styles.block_style("core/columns", &["spacing", "blockGap"]),
        Some(&php::string("var(--wp--preset--spacing--50)"))
    );
    assert_eq!(styles.block_style("core/nothing", &["x"]), None);
    assert!(styles.block_selectors("core/nothing").is_none());
    assert!(styles.block_selectors("core/button").is_some());
    let sizes = styles.presets(&["typography", "fontSizes"]);
    let origins: Vec<_> = sizes.iter().map(|(o, list)| (*o, list.len())).collect();
    assert_eq!(origins, [("default", 4), ("theme", 5)]);
    assert_eq!(styles.presets(&["nothing"]), []);
    let size = |size: &str| json_decode(format!(r#"{{"size":{size}}}"#).as_bytes()).unwrap();
    // Twenty Twenty-Five turns fluid typography on.
    assert_eq!(
        styles.font_size_value(&size(r#""2rem""#)),
        Some(text(
            "clamp(1.25rem, 1.25rem + ((1vw - 0.2rem) * 1.176), 2rem)"
        ))
    );
    assert_eq!(styles.font_size_value(&size("null")), None);
    let odd = GlobalStyles {
        data: json_decode(br#"{"settings": {"color": {"palette": {"theme": "x", "custom": []}}}}"#)
            .unwrap(),
        blocks: blocks::Blocks::default(),
        base_layout: false,
        unlaid: false,
        memo: Memo::default(),
    };
    assert_eq!(odd.presets(&["color", "palette"]), [("custom", &[][..])]);
}

#[test]
fn empty_sources() {
    let styles = GlobalStyles::resolve(&Sources {
        core: b"",
        blocks: &[],
        block_styles: &[],
        theme: None,
        theme_styles: &[],
        parent_theme: None,
        user: None,
    });
    assert!(!styles.use_root_padding_aware_alignments());
    assert!(!styles.has_block_gap_support());
    // Theme supports give settings, but nothing to print.
    assert_eq!(
        styles.setting(&["color", "custom"]),
        Some(&Value::Bool(true))
    );
    assert_eq!(styles.styles(), &Value::Null);
    assert_eq!(styles.inline_css(&|_| true), "");
    // The Additional CSS alone is a sheet.
    assert_eq!(styles.inline_css_with(&|_| true, "x{}"), "\nx{}");
    assert_eq!(styles.block_css(), []);
    let empty = GlobalStyles {
        data: php::array(),
        blocks: blocks::Blocks::default(),
        base_layout: false,
        unlaid: false,
        memo: Memo::default(),
    };
    assert_eq!(empty.settings(), &Value::Null);
}

/// The derived values are built once, and a copy builds its own.
#[test]
fn derived_css_is_built_once() {
    let fixture = fixture();
    let styles = GlobalStyles::resolve(&fixture.sources());
    let first = styles.inline_css(&|_| true);
    assert!(std::ptr::eq(styles.block_css(), styles.block_css()));
    assert_eq!(styles.inline_css(&|_| true), first);
    let copy = styles.clone();
    assert!(copy.memo.inline_base.get().is_none());
    assert!(copy == styles);
    assert_eq!(copy.inline_css(&|_| true), first);
}

#[test]
fn inline_css_picks_blocks() {
    let fixture = fixture();
    let styles = GlobalStyles::resolve(&fixture.sources());
    let none = styles.inline_css(&|_| false);
    assert_eq!(none.lines().count(), 1);
    let all = styles.inline_css(&|_| true);
    assert!(all.lines().count() > 13);
}

#[test]
fn block_names_from_paths() {
    let path = |p: &[&str]| p.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        block_name_from_path(&path(&["styles", "blocks", "a/b", "x"])),
        "a/b"
    );
    assert_eq!(block_name_from_path(&path(&["styles", "blocks", "ab"])), "");
    assert_eq!(
        block_name_from_path(&path(&["x", "core/quote"])),
        "core/quote"
    );
    assert_eq!(
        block_name_from_path(&path(&["styles", "elements", "a/b"])),
        ""
    );
    assert_eq!(block_name_from_path(&path(&["styles", "x", "a/b"])), "");
}

/// `wp_get_global_stylesheet()` of one type at a time, as the block
/// editor's settings take them: together the whole stylesheet.
#[test]
fn stylesheets_by_type() {
    let fixture = fixture();
    let styles = GlobalStyles::resolve(&fixture.sources());
    let parts = ["variables", "styles", "presets"].map(|kind| styles.stylesheet_of(kind));
    assert!(parts.iter().all(|part| !part.is_empty()));
    assert_eq!(parts.concat(), styles.stylesheet());
    assert_eq!(styles.stylesheet_of("custom-css"), "");
    // `wp_get_global_stylesheet( $types )`: none is the three, the variables
    // come first whatever the order, several of the rest make one sheet, and
    // a name that is no type makes nothing.
    assert_eq!(styles.stylesheet_for(&[]), styles.stylesheet());
    let [variables, rules, presets] = parts;
    assert_eq!(
        styles.stylesheet_for(&["presets", "variables"]),
        format!("{variables}{presets}")
    );
    let both = styles.stylesheet_for(&["styles", "presets"]);
    assert_eq!(both, format!("{rules}{presets}"));
    assert_eq!(
        styles.stylesheet_for(&["variables", "variables"]),
        variables
    );
    assert_eq!(styles.stylesheet_for(&["nothing"]), "");
    assert_eq!(styles.stylesheet_for(&["nothing", "variables"]), variables);
    let user =
        br#"{"version":3,"isGlobalStylesUserThemeJSON":true,"styles":{"css":"p{color:red}"}}"#;
    let sources = Sources {
        user: Some(user),
        ..fixture.sources()
    };
    let custom = GlobalStyles::resolve(&sources).stylesheet_of("custom-css");
    assert_eq!(custom, "p{color:red}");
}

/// `WP_Theme_JSON::VALID_BLOCK_PSEUDO_SELECTORS` and
/// `VALID_ELEMENT_PSEUDO_SELECTORS`, `?? array()` for any other name.
#[test]
fn pseudo_selectors_by_name() {
    let states = [":hover", ":focus", ":focus-visible", ":active"];
    let link = [
        ":link",
        ":any-link",
        ":visited",
        ":hover",
        ":focus",
        ":focus-visible",
        ":active",
    ];
    assert_eq!(block_pseudo_selectors("core/button"), states);
    assert_eq!(block_pseudo_selectors("core/navigation-link"), states);
    assert!(block_pseudo_selectors("core/paragraph").is_empty());
    assert_eq!(element_pseudo_selectors("link"), link);
    assert_eq!(element_pseudo_selectors("button"), link);
    assert_eq!(element_pseudo_selectors("select"), states);
    assert_eq!(
        element_pseudo_selectors("textInput"),
        [
            ":required",
            ":user-valid",
            ":user-invalid",
            ":focus",
            ":focus-visible",
            "::placeholder"
        ]
    );
    assert!(element_pseudo_selectors("h1").is_empty());
}

/// `WP_Theme_JSON::ELEMENTS`.
#[test]
fn elements_and_their_selectors() {
    let all = elements();
    let names: Vec<_> = all.iter().map(|(name, _)| *name).collect();
    assert_eq!(
        names,
        [
            "link",
            "heading",
            "h1",
            "h2",
            "h3",
            "h4",
            "h5",
            "h6",
            "button",
            "caption",
            "cite",
            "label",
            "textInput",
            "select"
        ]
    );
    let selector = |name: &str| all.iter().find(|(n, _)| *n == name).unwrap().1;
    assert_eq!(selector("link"), "a:where(:not(.wp-element-button))");
    assert_eq!(selector("heading"), "h1, h2, h3, h4, h5, h6");
    assert_eq!(
        selector("button"),
        ".wp-element-button, .wp-block-button__link"
    );
    assert_eq!(selector("cite"), "cite");
    assert_eq!(selector("select"), "select");
}

/// `process_blocks_custom_css()`: plain declarations and nested `&` rules,
/// each at 0-1-0 specificity.
#[test]
fn block_custom_css_is_nested_under_the_selector() {
    assert_eq!(
        process_blocks_custom_css("color: red", ".x"),
        ":root :where(.x){color: red}"
    );
    assert_eq!(
        process_blocks_custom_css("&:hover{color: blue}", ".x"),
        ":root :where(.x:hover){color: blue}"
    );
}

/// `get_viewport_media_queries()` with the default breakpoints, and with the
/// ones a theme sets.
#[test]
fn viewport_media_queries_follow_the_settings() {
    let queries = |styles: &GlobalStyles| styles.viewport_media_queries();
    let default = [
        ("@mobile".to_owned(), "@media (width <= 480px)".to_owned()),
        (
            "@tablet".to_owned(),
            "@media (480px < width <= 782px)".to_owned(),
        ),
    ];
    assert_eq!(queries(resolved()), default);
    let theme = br#"{"version":3,"settings":{"viewport":{"mobile":"600px","tablet":"900px"}}}"#;
    let fixture = fixture();
    let sources = Sources {
        theme: Some(theme),
        ..fixture.sources()
    };
    assert_eq!(
        queries(&GlobalStyles::resolve(&sources)),
        [
            ("@mobile".to_owned(), "@media (width <= 600px)".to_owned()),
            (
                "@tablet".to_owned(),
                "@media (600px < width <= 900px)".to_owned()
            ),
        ]
    );
}

/// The site's Additional CSS goes on a line of its own between the
/// stylesheet and the global custom CSS, and makes a sheet of its own where
/// there is none.
#[test]
fn additional_css_goes_before_the_global_custom_css() {
    let fixture = fixture();
    let user =
        br#"{"version":3,"isGlobalStylesUserThemeJSON":true,"styles":{"css":"p{color:red}"}}"#;
    let sources = Sources {
        user: Some(user),
        ..fixture.sources()
    };
    let styles = GlobalStyles::resolve(&sources);
    let none = styles.inline_css_with(&|_| false, "");
    let with = styles.inline_css_with(&|_| false, "a{b:c}");
    let (main, custom) = none.rsplit_once("p{color:red}").unwrap();
    assert!(custom.is_empty());
    // A classic theme prints neither.
    assert_eq!(styles.inline_css(&|_| false), main);
    assert_eq!(with, format!("{main}\na{{b:c}}p{{color:red}}"));
    let bare = GlobalStyles::resolve(&fixture.sources());
    assert_eq!(
        bare.inline_css_with(&|_| false, "a{b:c}").lines().last(),
        Some("a{b:c}")
    );
    // PHP's `if ( $custom_css )` is false for "0": appended without a line.
    let zero = bare.inline_css_with(&|_| false, "0");
    assert_eq!(zero, format!("{}0", bare.inline_css(&|_| false)));
}
