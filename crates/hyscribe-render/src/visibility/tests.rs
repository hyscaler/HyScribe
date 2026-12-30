// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::json_decode;
use hyscribe_testkit::unhex;

use super::*;
use crate::layout::stylesheet;
use crate::registry::block_type;
use crate::theme::{classic_global_styles, twentytwentyfive};

fn block(name: &str, attrs: &[u8]) -> Block {
    let attrs = match json_decode(attrs) {
        Some(Value::Array(attrs)) => attrs,
        _ => Vec::new(),
    };
    Block {
        name: Some(name.to_owned()),
        attrs: Some(attrs),
        ..Block::default()
    }
}

fn run(global: &GlobalStyles, name: &str, attrs: &[u8], content: &[u8]) -> (Vec<u8>, String) {
    let Some(block_type) = block_type(name) else {
        return (content.to_vec(), String::new());
    };
    let (html, rules) = render(content.to_vec(), &block(name, attrs), block_type, global);
    (html, stylesheet(&rules))
}

/// Every case of `reference/visibility/golden.sh`.
#[test]
fn matches_php() {
    let global = twentytwentyfive().global;
    let golden = include_str!("../../tests/golden/visibility.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let mut fields = line.split('\t').map(unhex);
        let (name, attrs, content, php, php_css) = (
            fields.next().unwrap(),
            fields.next().unwrap(),
            fields.next().unwrap(),
            fields.next().unwrap(),
            fields.next().unwrap(),
        );
        let name = String::from_utf8(name).unwrap();
        let (html, css) = run(&global, &name, &attrs, &content);
        if html != php || css.as_bytes() != php_css {
            failures.push(format!(
                "{name} {}\n  php:  {}\n  ours: {}\n  php css:  {}\n  ours css: {css}",
                String::from_utf8_lossy(&attrs),
                String::from_utf8_lossy(&php),
                String::from_utf8_lossy(&html),
                String::from_utf8_lossy(&php_css),
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A classic theme has no `theme.json`, and the breakpoints are the defaults
/// all the same.
#[test]
fn a_classic_theme_hides_by_the_default_breakpoints() {
    let global = classic_global_styles((None, None), None, &|_| Value::Bool(false));
    let attrs =
        br#"{"metadata":{"blockVisibility":{"viewport":{"desktop":false,"mobile":false}}}}"#;
    let (html, css) = run(&global, "core/paragraph", attrs, b"<p>x</p>");
    assert_eq!(
        html,
        b"<p class=\"wp-block-hidden-desktop wp-block-hidden-mobile\">x</p>"
    );
    assert_eq!(
        css,
        "@media (width > 782px){.wp-block-hidden-desktop{display:none !important;}}@media (width <= 480px){.wp-block-hidden-mobile{display:none !important;}}"
    );
}
