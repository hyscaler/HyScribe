// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::OnceLock;

use hyscribe_phpser::json_decode;
use hyscribe_testkit::unhex;
use hyscribe_theme_json::Sources;

use super::*;
use crate::registry::load;

/// The default install's global settings: core and Twenty Twenty-Five
/// (the supports read none of the block level settings).
fn global() -> &'static GlobalStyles {
    static GLOBAL: OnceLock<GlobalStyles> = OnceLock::new();
    GLOBAL.get_or_init(|| {
        GlobalStyles::resolve(&Sources {
            core: include_bytes!("../../../../wordpress/wp-includes/theme.json"),
            blocks: &[],
            block_styles: &[],
            theme: Some(include_bytes!(
                "../../../../themes/twentytwentyfive/theme.json"
            )),
            theme_styles: &[],
            parent_theme: None,
            user: None,
        })
    })
}

fn entries(json: &[u8]) -> Vec<(Key, Value)> {
    match json_decode(json) {
        Some(Value::Array(entries)) => entries,
        other => panic!("not an object: {other:?}"),
    }
}

/// The PHP oracle's cases (`reference/supports/golden.sh`), on core blocks
/// and on the synthetic types it registers.
#[test]
fn every_golden_case() {
    let types = load(include_bytes!("../../tests/golden/wrapper-types.json"));
    let golden = include_str!("../../tests/golden/wrapper-attributes.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let name = String::from_utf8(unhex(fields[0])).unwrap();
        let attributes = entries(&unhex(fields[1]));
        let extra: Vec<(String, Value)> = entries(&unhex(fields[3]))
            .into_iter()
            .map(|(key, value)| match key {
                Key::String(key) => (String::from_utf8(key).unwrap(), value),
                Key::Int(n) => (n.to_string(), value),
            })
            .collect();
        let extra: Vec<(&str, Value)> =
            extra.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
        let block_type = types.get(name.as_bytes()).or_else(|| block_type(&name));
        let ours = wrapper_attributes(&name, block_type, &attributes, &extra, global());
        let php = String::from_utf8(unhex(fields[2])).unwrap();
        if ours != php {
            failures.push(format!(
                "{name} {} {}:\n  php:  {php}\n  ours: {ours}",
                String::from_utf8_lossy(&unhex(fields[1])),
                String::from_utf8_lossy(&unhex(fields[3])),
            ));
        }
    }
    assert!(golden.lines().count() > 1700);
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures
            .iter()
            .take(10)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn registered_blocks_are_looked_up() {
    let attributes = entries(br#"{"align":"wide","className":"x"}"#);
    let extra = [("data-x", string("1"))];
    assert_eq!(
        get_block_wrapper_attributes("core/group", &attributes, &extra, global()),
        r#"class="alignwide x wp-block-group" data-x="1""#
    );
    assert_eq!(
        get_block_wrapper_attributes("core/nope", &attributes, &extra, global()),
        r#"data-x="1""#
    );
}

/// Use the same metadata twice, once through PHP's registry export and
/// once through the registration path for an extension.
#[test]
fn the_supports_register_php_s_attributes_in_order() {
    let blocks = entries(include_bytes!(
        "../../../../wordpress/wp-includes/blocks/registered.json"
    ));
    for (_, row) in blocks {
        let name = row.get(&Key::Int(0)).unwrap().as_bytes().unwrap();
        let name = std::str::from_utf8(name).unwrap();
        let json = row.get(&Key::Int(1)).unwrap().as_bytes().unwrap();
        let mut metadata = json_decode(json).unwrap();
        if name == "core/post-comments" {
            // The legacy block supplies this attribute in PHP.
            let schema = array([("type", string("string"))]);
            hyscribe_phpser::wp_array_set(&mut metadata, &["attributes", "textAlign"], schema);
        }
        let registered = registered_type(&metadata);
        let php = block_type(name).unwrap();
        assert_eq!(registered.attributes, php.attributes, "{name}");
        assert_eq!(registered.supports, php.supports, "{name}");
    }
}

#[test]
fn registration_keeps_declared_schemas_and_marks_only_inspector_controls() {
    let metadata = json_decode(
        br#"{
        "supports":{"autoRegister":true,"align":true,"anchor":true},
        "attributes":{
            "label":{"type":"string","default":"A"},
            "level":{"type":"integer"},
            "amount":{"type":"number"},
            "active":{"type":"boolean"},
            "lock":{"type":"object","default":{"move":true}},
            "align":{"type":"string","source":"attribute"},
            "className":{"type":"string","role":"local"},
            "style":{"type":"array"}
        }
    }"#,
    )
    .unwrap();
    let expected = entries(
        br#"{
        "label":{"type":"string","default":"A","autoGenerateControl":true},
        "level":{"type":"integer","autoGenerateControl":true},
        "amount":{"type":"number","autoGenerateControl":true},
        "active":{"type":"boolean","autoGenerateControl":true},
        "lock":{"type":"object","default":{"move":true}},
        "align":{"type":"string","source":"attribute"},
        "className":{"type":"string","role":"local"},
        "style":{"type":"array"},
        "metadata":{"type":"object"},
        "anchor":{"type":"string"}
    }"#,
    );
    assert_eq!(registered_type(&metadata).attributes, expected);
}

#[test]
fn individual_supports_add_style_even_when_custom_css_is_off() {
    for flag in [
        r#""position":true"#,
        r#""spacing":{}"#,
        r#""dimensions":true"#,
        r#""background":true"#,
        r#""filter":{"duotone":true}"#,
        r#""typography":{"textAlign":true}"#,
        r#""typography":{"lineHeight":true}"#,
        r#""color":{"text":false,"background":false,"link":true}"#,
        r#""color":{"text":false,"background":false,"button":true}"#,
        r#""color":{"text":false,"background":false,"heading":true}"#,
        r#""__experimentalBorder":{"color":false}"#,
    ] {
        let json =
            format!(r#"{{"supports":{{"customCSS":false,"customClassName":false,{flag}}}}}"#);
        let block = registered_type(&json_decode(json.as_bytes()).unwrap());
        let expected = entries(
            br#"{"lock":{"type":"object"},"metadata":{"type":"object"},"style":{"type":"object"}}"#,
        );
        assert_eq!(block.attributes, expected, "{flag}");
    }
    let metadata = json_decode(br#"{"supports":{"customCSS":false,"__experimentalLayout":{},"color":{"text":false,"background":false}}}"#).unwrap();
    let expected = entries(br#"{"lock":{"type":"object"},"metadata":{"type":"object"},"className":{"type":"string"},"layout":{"type":"object"}}"#);
    assert_eq!(registered_type(&metadata).attributes, expected);
}

#[test]
fn old_flags_are_moved_to_the_new_supports() {
    let metadata = json_decode(br#"{"supports":{"fontSize":true,"lineHeight":false,"__experimentalFontFamily":true,"color":{"__experimentalDuotone":"img"},"typography":{"fontSize":false}}}"#).unwrap();
    let block = registered_type(&metadata);
    let expected = json_decode(br#"{"color":{"__experimentalDuotone":"img"},"typography":{"fontSize":true,"__experimentalFontFamily":true,"lineHeight":false},"filter":{"duotone":true}}"#).unwrap();
    assert_eq!(block.supports, expected);
    let metadata = json_decode(
        br#"{"supports":{"color":{"__experimentalDuotone":true},"filter":{"duotone":false}}}"#,
    )
    .unwrap();
    assert_eq!(
        registered_type(&metadata).supports,
        metadata.get_str("supports").unwrap().clone()
    );
}

#[test]
fn each_color_support_adds_its_own_attributes() {
    for (flag, extra) in [
        (
            r#""text":false,"background":true"#,
            r#""style":{"type":"object"},"backgroundColor":{"type":"string"}"#,
        ),
        (
            r#""text":true,"background":false"#,
            r#""style":{"type":"object"},"textColor":{"type":"string"}"#,
        ),
        (
            r#""text":false,"background":false,"gradients":true"#,
            r#""style":{"type":"object"},"gradient":{"type":"string"}"#,
        ),
    ] {
        let json = format!(
            r#"{{"supports":{{"customCSS":false,"customClassName":false,"color":{{{flag}}}}}}}"#
        );
        let block = registered_type(&json_decode(json.as_bytes()).unwrap());
        let expected = entries(
            format!(r#"{{"lock":{{"type":"object"}},"metadata":{{"type":"object"}},{extra}}}"#)
                .as_bytes(),
        );
        assert_eq!(block.attributes, expected, "{flag}");
    }
}
