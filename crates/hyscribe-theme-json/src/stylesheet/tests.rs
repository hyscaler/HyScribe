// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::Key;

use super::*;
use crate::tests::{blocks, check, resolved};
use crate::theme_json::{ORIGINS, Origin, new};

const BLOCKS: Options = Options {
    blocks: true,
    scope: None,
    base_layout: false,
};

const ALL: Types = Types {
    variables: true,
    styles: true,
    presets: true,
    custom_css: false,
};
const CUSTOM: Types = Types {
    variables: false,
    styles: false,
    presets: false,
    custom_css: true,
};

/// `stylesheet_of()` in cases.php: the stylesheet of one theme.json, its
/// custom CSS, and the CSS of each block node.
pub(crate) fn stylesheet_of(tree: &Tree<'_>) -> Value {
    let blocks = tree
        .block_nodes(false)
        .iter()
        .enumerate()
        .map(|(i, node)| {
            let name = node
                .name
                .clone()
                .unwrap_or_else(|| crate::block_name_from_path(&node.path));
            let pair = vec![
                (Key::Int(0), string(&name)),
                (Key::Int(1), string(&tree.styles_for_block(node))),
            ];
            (Key::Int(i as i64), Value::Array(pair))
        })
        .collect();
    Value::Array(vec![
        (
            php::key("sheet"),
            string(&tree.stylesheet(ALL, &ORIGINS, BLOCKS)),
        ),
        (
            php::key("custom"),
            string(&tree.stylesheet(CUSTOM, &ORIGINS, BLOCKS)),
        ),
        (php::key("blocks"), Value::Array(blocks)),
    ])
}

fn json(text: &str) -> Value {
    hyscribe_phpser::json_decode(text.as_bytes()).unwrap()
}

/// The CSS of one theme.json with a single made-up block registered.
fn block_css(block: &str, metadata: &str, theme_json: &str) -> Vec<String> {
    block_css_with(block, metadata, theme_json, false)
}

fn block_css_with(block: &str, metadata: &str, theme_json: &str, variations: bool) -> Vec<String> {
    let styles = [(block.to_owned(), "v".to_owned())];
    let blocks = Blocks::new(
        &[crate::BlockType {
            name: block.to_owned(),
            metadata: json(metadata),
        }],
        &styles,
    );
    let data = new(json(theme_json), Origin::Theme, &blocks);
    let tree = Tree {
        data: &data,
        blocks: &blocks,
        global: &Value::Null,
        unlaid: false,
    };
    tree.block_nodes(variations)
        .iter()
        .map(|n| tree.styles_for_block(n))
        .collect()
}

#[test]
fn custom_css_selectors() {
    let theme = r#"{"version": 3, "styles": {"blocks": {"test/a": {"css": "color: red"}}}}"#;
    assert_eq!(
        block_css("test/a", r#"{"selectors": {"css": ".x"}}"#, theme),
        [":root :where(.x){color: red}"]
    );
    assert_eq!(
        block_css("test/a", r#"{"selectors": {"css": {"root": ".y"}}}"#, theme),
        [":root :where(.y){color: red}"]
    );
    assert_eq!(
        block_css("test/a", r#"{"selectors": {"css": {"x": ".y"}}}"#, theme),
        [":root :where(.wp-block-test-a){color: red}"]
    );
}

#[test]
fn variation_custom_css_follows_the_css_selector() {
    let theme = r#"{"version": 3, "styles": {"blocks": {"test/a": {"variations": {"v": {"color": {"text": "red"}, "css": "color: red", "@mobile": {"css": "color: blue"}}}}}}}"#;
    let own = block_css_with("test/a", r#"{"styles": [{"name": "v"}]}"#, theme, true).concat();
    assert!(
        own.contains(":root :where(.wp-block-test-a.is-style-v){color: red}"),
        "{own}"
    );
    let styled = block_css_with(
        "test/a",
        r#"{"styles": [{"name": "v"}], "selectors": {"css": ".x"}}"#,
        theme,
        true,
    )
    .concat();
    assert!(
        styled.contains(":root :where(.x.is-style-v){color: red}"),
        "{styled}"
    );
    assert!(
        styled.contains("{:root :where(.x.is-style-v){color: blue}}"),
        "{styled}"
    );
    let nested = block_css_with(
        "test/a",
        r#"{"styles": [{"name": "v"}], "selectors": {"css": ".is-style-v .y, .z"}}"#,
        theme,
        true,
    )
    .concat();
    assert!(
        nested.contains(":root :where(.y.is-style-v, .z.is-style-v){color: red}"),
        "{nested}"
    );
}

#[test]
fn paragraph_indent_replaces_its_selector() {
    // The renamed rule takes the place of one already under the new selector.
    let metadata = r#"{"selectors": {"root": "p", "color": ".wp-block-paragraph", "typography": {"textIndent": ".wp-block-paragraph + .wp-block-paragraph"}}}"#;
    let theme = r#"{"version": 3, "settings": {"typography": {"textIndent": "all"}}, "styles": {"blocks": {"core/paragraph": {"color": {"text": "red"}, "typography": {"textIndent": "1em"}}}}}"#;
    assert_eq!(
        block_css("core/paragraph", metadata, theme),
        [":root :where(.wp-block-paragraph){text-indent: 1em;}"]
    );
    let theme = r#"{"version": 3, "settings": {"typography": {"textIndent": "all"}}, "styles": {"blocks": {"core/paragraph": {"color": {"text": "red"}}}}}"#;
    assert_eq!(
        block_css("core/paragraph", metadata, theme),
        [":root :where(.wp-block-paragraph){color: red;}"]
    );
}

#[test]
fn duotone_rules_skip_breakpoints() {
    let theme = r#"{"version": 3, "styles": {"blocks": {"test/a": {"filter": {"duotone": "x"}, "@mobile": {"filter": {"duotone": "y"}}}}}}"#;
    let metadata = r#"{"supports": {"color": {"__experimentalDuotone": "img"}}}"#;
    assert_eq!(
        block_css("test/a", metadata, theme),
        [".wp-block-test-a img{filter: x;}", ""]
    );
    let theme =
        r#"{"version": 3, "styles": {"blocks": {"test/a": {"filter": {"duotone": "unset"}}}}}"#;
    assert_eq!(block_css("test/a", metadata, theme), [""]);
    // Pseudo-class nodes keep it; their breakpoint nodes do not.
    let theme = r#"{"version": 3, "styles": {"blocks": {"core/button": {":hover": {"filter": {"duotone": "x"}}, "@mobile": {":hover": {"filter": {"duotone": "y"}}}}}}}"#;
    assert_eq!(
        block_css("core/button", metadata, theme),
        ["", "", ".wp-block-button img{filter: x;}", ""]
    );
}

#[test]
fn empty_feature_roots_are_ignored() {
    let theme =
        r#"{"version": 3, "styles": {"blocks": {"test/a": {"typography": {"fontSize": "2px"}}}}}"#;
    let metadata = r#"{"selectors": {"root": ".a", "typography": {"root": ""}}}"#;
    assert_eq!(
        block_css("test/a", metadata, theme),
        [":root :where(.a){font-size: 2px;}"]
    );
}

#[test]
fn background_urls_stay_in_their_string() {
    let image = json(r#"{"url": "a').b"}"#);
    assert_eq!(background_image(Some(&image), None), None);
    let image = json(r#"{"url": "a.png"}"#);
    assert_eq!(
        background_image(Some(&image), None),
        Some(string("url('a.png')"))
    );
    assert_eq!(background_image(None, Some(&json("[1]"))), None);
}

/// The style engine takes a background image only from a non-empty string
/// `url`.
#[test]
fn background_urls_must_be_non_empty_strings() {
    for url in [r#""""#, "5", "true", r#"["a.png"]"#, "null"] {
        let image = json(&format!(r#"{{"url": {url}}}"#));
        assert_eq!(background_image(Some(&image), None), None, "{url}");
    }
}

#[test]
fn matches_wp_theme_json() {
    check("stylesheet", |a| {
        let data = new(a[0].clone(), Origin::Theme, blocks());
        stylesheet_of(&Tree {
            data: &data,
            blocks: blocks(),
            global: resolved().settings(),
            unlaid: false,
        })
    });
}

fn plain_tree(data: &Value) -> Tree<'_> {
    Tree {
        data,
        blocks: blocks(),
        global: resolved().settings(),
        unlaid: false,
    }
}

/// A `ref` that is no string is not followed, and the value stands.
#[test]
fn a_reference_that_is_no_string_is_kept_as_it_is() {
    let styles = json(r#"{"color": {"text": {"ref": 5}}}"#);
    let data = Value::Null;
    let value = plain_tree(&data).property_value(&styles, &["color", "text"], true);
    assert_eq!(value, json(r#"{"ref": 5}"#));
}

/// A state's base layers are those found with its state key dropped: none
/// where the base has not the node.
#[test]
fn a_state_base_layer_is_the_node_without_the_state_key() {
    let path: Vec<String> = ["styles", "@mobile", "blocks", "core/button"]
        .map(String::from)
        .into();
    let without =
        json(r#"{"styles": {"@mobile": {"blocks": {"core/button": {"color": {"text": "red"}}}}}}"#);
    assert!(plain_tree(&without).state_base_styles(&path).is_empty());
    let with = json(
        r#"{"styles": {"blocks": {"core/button": {"color": {"text": "blue"}}}, "@mobile": {"blocks": {"core/button": {}}}}}"#,
    );
    assert_eq!(
        plain_tree(&with).state_base_styles(&path),
        [json(r#"{"color": {"text": "blue"}}"#)]
    );
}

/// A box `background-clip` only resets the text fill, to cancel a clip that
/// is inherited.
#[test]
fn a_box_background_clip_resets_the_text_fill() {
    let data = Value::Null;
    for clip in ["border-box", "padding-box", "content-box"] {
        let styles = json(&format!(
            r#"{{"background": {{"backgroundClip": "{clip}"}}}}"#
        ));
        let names: Vec<(String, String)> = plain_tree(&data)
            .compute(&styles, None, false)
            .into_iter()
            .map(|d| (d.name, php_string(&d.value)))
            .collect();
        assert_eq!(
            names,
            [
                ("background-clip".to_string(), clip.to_string()),
                (
                    "-webkit-text-fill-color".to_string(),
                    "currentColor".to_string()
                )
            ]
        );
    }
}
