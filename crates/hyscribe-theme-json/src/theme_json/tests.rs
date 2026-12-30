// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::schema::tests::origin;
use crate::tests::{arg, blocks, check};

#[test]
fn matches_wp_theme_json() {
    check("new", |a| new(a[0].clone(), origin(arg(a, 1)), blocks()));
    check("merge", |a| {
        let mut data = new(a[0].clone(), origin(arg(a, 1)), blocks());
        merge(&mut data, &new(a[2].clone(), origin(arg(a, 3)), blocks()));
        data
    });
}

#[test]
fn origins() {
    let names: Vec<&str> = [
        Origin::Default,
        Origin::Blocks,
        Origin::Theme,
        Origin::Custom,
    ]
    .iter()
    .map(|o| o.name())
    .collect();
    assert_eq!(names, ORIGINS);
}

/// `unwrap_shared_block_style_variations()` returns early and keeps
/// `styles.variations` when none are given or no block registers variations,
/// and skips non-array variation entries when unwrapping.
#[test]
fn unwrap_shared_variations_matches_php_early_returns() {
    let parse = |json: &str| hyscribe_phpser::json_decode(json.as_bytes()).unwrap();
    // Empty `styles.variations`: kept untouched.
    let empty_vars = parse(r#"{"version":3,"styles":{"variations":{}}}"#);
    assert_eq!(
        unwrap_shared_variations(empty_vars.clone(), blocks()),
        empty_vars
    );
    // Missing `styles.variations`: kept untouched.
    let none = parse(r#"{"version":3,"styles":{"color":{"text":"red"}}}"#);
    assert_eq!(unwrap_shared_variations(none.clone(), blocks()), none);
    // Non-empty `styles.variations` with no registered block variations: kept untouched.
    let shared =
        parse(r#"{"version":3,"styles":{"variations":{"section-a":{"color":{"text":"red"}}}}}"#);
    let no_variations = Blocks::default();
    assert_eq!(
        unwrap_shared_variations(shared.clone(), &no_variations),
        shared
    );
    // Unwrapping merges block-level over top-level, skips non-array entries,
    // and unsets `styles.variations`.
    let registered = Blocks::new(
        &[crate::BlockType {
            name: "core/group".into(),
            metadata: parse(r#"{"name":"core/group"}"#),
        }],
        &[
            ("core/group".into(), "section-a".into()),
            ("core/group".into(), "bad-top".into()),
            ("core/group".into(), "bad-block".into()),
        ],
    );
    let input = parse(
        r#"{"version":3,"styles":{"variations":{"section-a":{"color":{"text":"red","background":"blue"}},"bad-top":"nope","bad-block":{"color":{"text":"red"}}},"blocks":{"core/group":{"variations":{"section-a":{"color":{"text":"green"}},"bad-block":"nope"}}}}}"#,
    );
    let unwrapped = unwrap_shared_variations(input, &registered);
    assert_eq!(php::get(&unwrapped, &["styles", "variations"]), None);
    assert_eq!(
        php::get(
            &unwrapped,
            &[
                "styles",
                "blocks",
                "core/group",
                "variations",
                "section-a",
                "color",
                "text"
            ]
        ),
        Some(&php::string("green"))
    );
    assert_eq!(
        php::get(
            &unwrapped,
            &[
                "styles",
                "blocks",
                "core/group",
                "variations",
                "section-a",
                "color",
                "background"
            ]
        ),
        Some(&php::string("blue"))
    );
    assert_eq!(
        php::get(
            &unwrapped,
            &["styles", "blocks", "core/group", "variations", "bad-top"]
        ),
        None
    );
    assert_eq!(
        php::get(
            &unwrapped,
            &["styles", "blocks", "core/group", "variations", "bad-block"]
        ),
        Some(&php::string("nope"))
    );
}
