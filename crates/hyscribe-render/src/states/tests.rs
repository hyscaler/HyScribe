// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::json_decode;
use hyscribe_testkit::unhex;

use super::*;
use crate::layout::stylesheet;
use crate::registry::block_type;
use crate::theme::twentytwentyfive;

/// Every case of `reference/states/golden.sh`.
#[test]
fn matches_php() {
    let global = twentytwentyfive().global;
    let golden = include_str!("../../tests/golden/states.tsv");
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
        let attributes = json_decode(&attrs).unwrap();
        let (html, css) = match block_type(&name) {
            Some(block_type) => {
                let (html, rules) =
                    render(content.clone(), &attributes, &name, block_type, &global);
                (html, stylesheet(&rules))
            }
            None => (content.clone(), String::new()),
        };
        if html != php || css.as_bytes() != php_css {
            failures.push(format!(
                "{name} {}\n  php:  {}\n  ours: {}\n  php css:  {}\n  ours css: {css}",
                String::from_utf8_lossy(&attrs),
                String::from_utf8_lossy(&php),
                String::from_utf8_lossy(&html),
                String::from_utf8_lossy(&php_css)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(6)].join("\n")
    );
    assert!(golden.lines().count() > 80);
}

fn json(text: &str) -> Value {
    json_decode(text.as_bytes()).unwrap()
}

/// A block type outside `theme.json`'s metadata, an extension's, has its state
/// under the selector its own registration names.
#[test]
fn a_block_type_theme_json_does_not_know_uses_its_own_selector() {
    let global = twentytwentyfive().global;
    let own = json(r#"{"selectors":{"root":".wp-block-ext-card .in"}}"#);
    let own = BlockType::from_metadata(&own);
    let attributes = json(r#"{"style":{"@mobile":{"color":{"text":"red"}}}}"#);
    let html = b"<div class=\"wp-block-ext-card\"><p class=\"in\">x</p></div>".to_vec();
    let (html, rules) = render(html, &attributes, "ext/card", &own, &global);
    let html = String::from_utf8(html).unwrap();
    let class = html.split('"').nth(1).unwrap();
    let class = class.strip_prefix("wp-block-ext-card ").unwrap();
    assert_eq!(
        stylesheet(&rules),
        format!("@media (width <= 480px){{.{class} .in{{color:red !important;}}}}")
    );
}

/// `wp_get_block_state_element_selectors()` gives none for a blank root and
/// skips a blank member of a list; a member that is an element itself is the
/// whole selector.
#[test]
fn element_selectors_of_odd_roots() {
    assert!(element_selectors("").is_empty());
    assert!(element_selectors(" , ").is_empty());
    assert!(element_selectors(" \t").is_empty());
    let found = element_selectors("p, ,cite");
    let find = |name: &str| {
        found
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, s)| s.as_str())
    };
    assert_eq!(find("cite"), Some("cite"));
    assert_eq!(find("select"), Some("p select,cite select"));
    assert_eq!(find("h1"), Some("p h1,cite h1"));
    assert_eq!(
        find("button"),
        Some(
            "p .wp-element-button,p  .wp-block-button__link,cite .wp-element-button,cite  .wp-block-button__link"
        )
    );
}

/// `wp_build_state_selector()`: blank members are skipped, a member that
/// starts with no compound is replaced whole, and an attribute compound is
/// replaced up to its bracket.
#[test]
fn state_selectors_of_odd_blocks() {
    let build = |block: &str| state_selector(".c", Some(block), ":hover", "core/x");
    assert_eq!(build(" , "), ".c:hover");
    assert_eq!(build("a, ,b"), ".c:hover, .c:hover");
    assert_eq!(build("*"), ".c:hover");
    assert_eq!(build(":where(a) b"), ".c:hover");
    assert_eq!(build("[data-x] b"), ".c b:hover");
    assert_eq!(build("[data-x=y]z"), ".cz:hover");
    assert_eq!(build("[] b"), ".c:hover");
    assert_eq!(build("[x"), ".c:hover");
    assert_eq!(leading_compound(".a-b c"), Some(4));
    assert_eq!(leading_compound("#id"), Some(3));
    assert_eq!(leading_compound("."), None);
    assert_eq!(leading_compound(""), None);
}

/// `wp_get_state_style_groups()`: a feature whose sub-selector is no string
/// or not among the feature's own styles, or whose key is no string, goes to
/// the root group.
#[test]
fn style_groups_skip_what_has_no_selector_of_its_own() {
    let selectors = json(
        r#"{"root":".r","typography":{"textIndent":["x"],"0":"y","root":".t","letterSpacing":".l"}}"#,
    );
    let style =
        json(r#"{"typography":{"textIndent":"1em","fontSize":"2em"},"color":{"text":"red"}}"#);
    let groups = style_groups(&style, &selectors);
    let shown: Vec<(Option<&str>, String)> = groups
        .iter()
        .map(|(s, v)| {
            (
                s.as_deref(),
                String::from_utf8(hyscribe_phpser::json_encode(v).unwrap()).unwrap(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            (
                Some(".t"),
                r#"{"typography":{"textIndent":"1em","fontSize":"2em"}}"#.to_owned()
            ),
            (Some(".r"), r#"{"color":{"text":"red"}}"#.to_owned()),
        ]
    );
    let listed = Value::Array(vec![(Key::Int(0), json(r#"{"text":"red"}"#))]);
    let groups = style_groups(&listed, &selectors);
    assert!(groups.is_empty());
}

/// `wp_get_state_selector_ancestor()`: only a leading ancestor of another
/// block that has a plain element after it is kept.
#[test]
fn ancestors_of_selectors() {
    let ancestor = |selector: &str| selector_ancestor(selector, "core/list-item");
    assert_eq!(ancestor(".wp-block-list > li"), ".wp-block-list > ");
    assert_eq!(ancestor(".wp-block-list > "), "");
    assert_eq!(ancestor(".wp-block-list .wp-block-list__x"), "");
    assert_eq!(ancestor(".wp-block-list-item li"), "");
    assert_eq!(ancestor("li"), "");
    assert_eq!(selector_ancestor(".wp-block-list > li", ""), "");
}

/// `array_replace_recursive()`: a scalar of the source replaces an array of
/// the target, and an array a scalar.
#[test]
fn replacing_recursively_keeps_the_sources_shape() {
    let (target, source) = (
        json(r#"{"a":{"x":1},"b":2}"#),
        json(r#"{"a":"s","b":{"y":3}}"#),
    );
    let merged = replace_recursive(
        target.as_array().unwrap().to_vec(),
        source.as_array().unwrap(),
    );
    assert_eq!(Value::Array(merged), source);
}

/// `wp_merge_state_style_objects()`: nested arrays merge, anything else of
/// the source wins and keys only the source has are added.
#[test]
fn state_style_objects_merge_nested_arrays() {
    let target = json(r#"{"color":{"text":"red","gradient":"g"},"shadow":"s","only":1}"#);
    let source = json(r#"{"color":{"text":"blue","background":"b"},"shadow":{"x":1},"new":2}"#);
    let merged = merge_objects(Some(&target), Some(&source));
    assert_eq!(
        merged,
        json(
            r#"{"color":{"text":"blue","gradient":"g","background":"b"},"shadow":{"x":1},"only":1,"new":2}"#
        )
    );
    assert_eq!(merge_objects(None, Some(&source)), source);
    assert_eq!(merge_objects(Some(&target), None), target);
    assert_eq!(
        merge_objects(
            Some(&json(r#"{"a":null}"#)),
            Some(&json(r#"{"a":{"b":1}}"#))
        ),
        json(r#"{"a":{"b":1}}"#)
    );
}
