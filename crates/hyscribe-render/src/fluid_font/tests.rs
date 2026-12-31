// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::json_decode;
use hyscribe_testkit::unhex;

use super::*;
use crate::theme::{classic_global_styles, twentytwentyfive};

fn block(attrs: &[u8]) -> Block {
    let attrs = match json_decode(attrs) {
        Some(Value::Array(attrs)) => attrs,
        _ => Vec::new(),
    };
    Block {
        attrs: Some(attrs),
        ..Block::default()
    }
}

/// Every case of `reference/typography/golden.sh` with the font size
/// settings of Twenty Twenty-Five; the fit text ones are in the renderer's
/// tests.
#[test]
fn matches_php() {
    let global = twentytwentyfive().global;
    let golden = include_str!("../../tests/golden/typography.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let mut fields = line.split('\t').map(unhex);
        let (_, attrs, content, php) = (
            fields.next().unwrap(),
            fields.next().unwrap(),
            fields.next().unwrap(),
            fields.next().unwrap(),
        );
        let block = block(&attrs);
        let fits = block
            .attrs
            .as_deref()
            .and_then(|attrs| hyscribe_phpser::lookup(attrs, "fitText"))
            .is_some_and(|fit| !fit.is_empty());
        if fits {
            continue;
        }
        let html = fluid_font_size(content.clone(), &block, &global);
        if html != php {
            failures.push(format!(
                "{}\n  in:   {}\n  php:  {}\n  ours: {}",
                String::from_utf8_lossy(&attrs),
                String::from_utf8_lossy(&content),
                String::from_utf8_lossy(&php),
                String::from_utf8_lossy(&html),
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Without fluid typography in the settings, the markup stays.
#[test]
fn a_theme_without_fluid_typography_keeps_the_size() {
    let global = classic_global_styles((None, None), None, &|_| Value::Bool(false));
    let html = b"<p style=\"font-size:2.5rem\">a</p>".to_vec();
    let block = block(br#"{"style":{"typography":{"fontSize":"2.5rem"}}}"#);
    assert_eq!(fluid_font_size(html.clone(), &block, &global), html);
}

/// A block with no attributes has no custom size, and a name that is the
/// start of another property is not the declaration.
#[test]
fn only_a_declared_size_is_replaced() {
    let global = twentytwentyfive().global;
    let html = b"<p style=\"font-size:2.5rem\">a</p>".to_vec();
    assert_eq!(
        fluid_font_size(html.clone(), &Block::default(), &global),
        html
    );
    let html = b"font-size-adjust:1;font-size: 2.5rem;";
    assert_eq!(find_declaration(html, b"2.5rem"), Some((19, 37)));
    assert_eq!(find_declaration(b"font-size-adjust:1;", b"2.5rem"), None);
}
