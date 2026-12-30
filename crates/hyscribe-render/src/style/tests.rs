// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use hyscribe_phpser::{encode, json_decode};
use hyscribe_testkit::unhex;

fn php(parsed: Parsed) -> Vec<u8> {
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    encode(&Value::Array(vec![
        (
            key("classnames"),
            Value::Array(
                parsed
                    .classnames
                    .into_iter()
                    .zip(0..)
                    .map(|(c, i)| (Key::Int(i), Value::String(c.into_bytes())))
                    .collect(),
            ),
        ),
        (
            key("declarations"),
            Value::Array(
                parsed
                    .declarations
                    .into_iter()
                    .map(|(p, v)| (key(&p), v))
                    .collect(),
            ),
        ),
    ]))
}

/// The PHP style engine on every style attribute in the theme and
/// synthetic ones (`reference/supports/style-golden.sh`).
#[test]
fn every_golden_case() {
    let golden = include_str!("../../tests/golden/style-engine.tsv");
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let style = json_decode(&unhex(fields[2])).unwrap();
        assert_eq!(
            php(parse_block_styles(&style, fields[1] == "1")),
            unhex(fields[3]),
            "{}",
            String::from_utf8_lossy(&unhex(fields[2]))
        );
    }
    assert!(golden.lines().count() > 300);
}

/// A clip that is no string, and a declaration whose value is none, give no
/// CSS.
#[test]
fn values_that_are_no_strings_give_no_declarations() {
    let style = json_decode(br#"{"background":{"backgroundClip":5}}"#).unwrap();
    assert!(parse_block_styles(&style, false).declarations.is_empty());
    let declarations = [
        ("color".to_string(), Value::Int(5)),
        ("margin".to_string(), Value::String(b"1px".to_vec())),
    ];
    assert_eq!(declarations_string(&declarations), b"margin:1px;");
}

/// A preset whose slug is `0` has its variable, but no class of its own, as
/// PHP tests the slug as a boolean where it tests the variable's for empty.
#[test]
fn a_preset_slug_of_zero_has_no_class() {
    let style = json_decode(br#"{"color":{"text":"var:preset|color|0"}}"#).unwrap();
    let parsed = parse_block_styles(&style, false);
    assert_eq!(parsed.classnames, ["has-text-color"]);
    assert_eq!(
        parsed.declarations,
        [(
            "color".to_string(),
            Value::String(b"var(--wp--preset--color--0)".to_vec())
        )]
    );
    let style = json_decode(br#"{"color":{"text":"var:preset|color|01"}}"#).unwrap();
    assert_eq!(
        parse_block_styles(&style, false).classnames,
        ["has-text-color", "has-01-color"]
    );
}
