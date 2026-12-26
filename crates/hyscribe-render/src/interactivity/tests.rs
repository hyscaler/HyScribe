// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_testkit::unhex;

use super::*;

/// `process_directives()` over no state of extensions'.
fn process_directives(html: &[u8]) -> Directed {
    process_directives_with(html, &[])
}

/// Every case of `reference/interactivity/golden.sh`.
#[test]
fn matches_php() {
    let golden = include_str!("../../tests/golden/interactivity.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let (markup, php) = line.split_once('\t').unwrap();
        let (markup, php) = (unhex(markup), unhex(php));
        let ours = process_directives(&markup).html;
        if ours != php {
            failures.push(format!(
                "{}\n  php:  {}\n  ours: {}",
                String::from_utf8_lossy(&markup),
                String::from_utf8_lossy(&php),
                String::from_utf8_lossy(&ours)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(6)].join("\n")
    );
    assert!(golden.lines().count() > 100);
}

/// An `each` on an element that is not a template does nothing, so its
/// own context still ends with it and the next sibling reads the outer one.
#[test]
fn each_on_other_elements_leaves_the_context_exit_to_run() {
    let markup = br#"<div data-wp-interactive="t" data-wp-context='{"n":"outer"}'><p data-wp-each="context.n" data-wp-context='{"n":"inner"}'>a</p><br data-wp-each="context.n" data-wp-context='{"n":"inner"}'><b data-wp-text="context.n">x</b></div>"#;
    let html = String::from_utf8(process_directives(markup).html).unwrap();
    assert!(
        html.contains(r#"<b data-wp-text="context.n">outer</b>"#),
        "{html}"
    );
}

/// A `data-wp-router-region` is reported, even where the markup then proves
/// unbalanced and is left as rendered; other markup does not report one.
#[test]
fn router_regions_are_reported() {
    let region = br#"<div data-wp-interactive="t" data-wp-router-region="r"><b data-wp-bind--title="!state.x">x</b></div>"#;
    let directed = process_directives(region);
    assert!(directed.router_region);
    assert!(String::from_utf8(directed.html).unwrap().contains("title"));
    let unbalanced = br#"<div data-wp-router-region="r"><i></div>"#;
    let directed = process_directives(unbalanced);
    assert!(directed.router_region);
    assert_eq!(directed.html, unbalanced);
    for markup in [
        &br#"<div data-wp-interactive="t"><b data-wp-bind--title="!state.x">x</b></div>"#[..],
        b"<p>no directives</p>",
    ] {
        assert!(!process_directives(markup).router_region);
    }
    // Any suffix is still the directive's prefix.
    assert!(process_directives(br#"<div data-wp-router-region--x="r">x</div>"#).router_region);
}

/// `kebab_to_camel_case()`: lower case, dashes before a letter dropped and
/// the letter capitalised, trailing dashes cut.
#[test]
fn kebab_names_become_camel_case() {
    for (kebab, camel) in [
        ("post", "post"),
        ("my-post-item", "myPostItem"),
        ("My-Post-", "myPost"),
        ("a--b", "a-B"),
        ("-a", "a"),
        ("a-1", "a-1"),
        ("--", ""),
        ("", ""),
    ] {
        assert_eq!(kebab_to_camel_case(kebab.as_bytes()), camel.as_bytes());
    }
}

/// A text directive whose tag never closes leaves the markup as rendered.
#[test]
fn text_needs_a_closer() {
    let markup = br#"<div data-wp-interactive="t"><b data-wp-text="state.y">x"#;
    assert_eq!(process_directives(markup).html, markup);
}

/// Each nested context copies its parent, which PHP shares until it is
/// written; once the copies pass [`MAX_COPIED_BYTES`] the markup is left
/// as rendered, where PHP would run out of memory. A large value and a
/// large key both count.
#[test]
fn copying_past_the_budget_leaves_the_markup_alone() {
    let large = "a".repeat(100_000);
    for context in [
        format!(r#"{{"large":"{large}"}}"#),
        format!(r#"{{"{large}":""}}"#),
    ] {
        let markup = [
            format!(r#"<div data-wp-interactive="t" data-wp-context='{context}'>"#),
            r#"<i data-wp-context='{"n":1}'>"#.repeat(1_000),
            r#"<b data-wp-bind--title="context.n">x</b>"#.into(),
            "</i>".repeat(1_000),
            "</div>".into(),
        ]
        .concat();
        assert_eq!(
            process_directives(markup.as_bytes()).html,
            markup.as_bytes()
        );
        // Below the budget the same markup is processed.
        let few = markup
            .replace(r#"<i data-wp-context='{"n":1}'>"#, "")
            .replace("</i>", "");
        let few = few
            .replace(
                r#"<b data-wp-bind"#,
                r#"<i data-wp-context='{"n":1}'><b data-wp-bind"#,
            )
            .replace("</b>", "</b></i>");
        let processed = String::from_utf8(process_directives(few.as_bytes()).html).unwrap();
        assert!(processed.contains(r#"title="1""#));
    }
}

/// `data-wp-each` templates inside one another, each over `items` numbers.
fn nested_lists(depth: usize, items: usize) -> String {
    let list = vec!["1"; items].join(",");
    [
        format!(r#"<div data-wp-interactive="t" data-wp-context='{{"a":[{list}]}}'>"#),
        r#"<template data-wp-each="context.a">"#.repeat(depth),
        "<i>x</i>".into(),
        "</template>".repeat(depth),
        "</div>".into(),
    ]
    .concat()
}

/// Templates nested past [`MAX_NESTED`] are left as they are, before they
/// take the stack.
#[test]
fn templates_nested_too_deep_are_left_alone() {
    let shown = |depth| {
        let html = process_directives(nested_lists(depth, 1).as_bytes()).html;
        String::from_utf8(html).unwrap().matches("<i").count()
    };
    assert_eq!(shown(1), 2);
    assert_eq!(shown(MAX_NESTED) - 1, shown(MAX_NESTED - 1));
    assert_eq!(shown(MAX_NESTED + 1), 1);
    assert_eq!(shown(2_000), 1);
    // Items beside one another are not deeper.
    let beside = process_directives(nested_lists(1, 2 * MAX_NESTED).as_bytes()).html;
    let shown = String::from_utf8(beside).unwrap().matches(">x</i>").count();
    assert_eq!(shown, 2 * MAX_NESTED + 1);
}

/// Lists inside lists stop at the budget, where they would double for each.
#[test]
fn lists_inside_lists_stop_at_the_budget() {
    let few = process_directives(nested_lists(4, 2).as_bytes()).html;
    assert_eq!(
        String::from_utf8(few).unwrap().matches(">x</i>").count(),
        31
    );
    let many = nested_lists(40, 2);
    let html = process_directives(many.as_bytes()).html;
    assert!(html.len() < 4 * MAX_COPIED_BYTES, "{}", html.len());
}

/// A child context copies its parent's: `"t"`, `"s"` and the string.
#[test]
fn processing_stops_just_past_the_budget() {
    for (length, processed) in [
        (super::MAX_COPIED_BYTES - 2, true),
        (super::MAX_COPIED_BYTES - 1, false),
    ] {
        let markup = [
            r#"<div data-wp-interactive="t" data-wp-context='{"s":""#,
            &"a".repeat(length),
            r#""}'><i data-wp-context='{}'></i><b data-wp-bind--hidden="!context.x">x</b></div>"#,
        ]
        .concat();
        let out = process_directives(markup.as_bytes()).html;
        assert_eq!(out != markup.as_bytes(), processed, "{length}");
    }
}

/// The value a directive ends on is copied, and counts.
#[test]
fn values_directives_copy_count_against_the_budget() {
    let large = "a".repeat(1 << 20);
    let markup = [
        format!(r#"<div data-wp-interactive="t" data-wp-context='{{"s":"{large}"}}'>"#),
        r#"<b data-wp-bind--title="context.s">x</b>"#.repeat(70),
        "</div>".into(),
    ]
    .concat();
    assert_eq!(
        process_directives(markup.as_bytes()).html,
        markup.as_bytes()
    );
}

/// A directive reads its path in place, copying only the value it ends on,
/// so many directives over a large context stay well within the budget.
#[test]
fn directives_read_a_large_context_in_place() {
    let large = "a".repeat(100_000);
    let markup = [
        format!(r#"<div data-wp-interactive="t" data-wp-context='{{"large":"{large}","n":1}}'>"#),
        r#"<b data-wp-bind--title="context.n">x</b>"#.repeat(1_000),
        "</div>".into(),
    ]
    .concat();
    let html = String::from_utf8(process_directives(markup.as_bytes()).html).unwrap();
    assert_eq!(html.matches(r#"title="1""#).count(), 1_000);
}

/// Contexts with many keys merge in linear time, each key found through an
/// index rather than a scan.
#[test]
fn contexts_with_many_keys_merge_in_linear_time() {
    let keys = |prefix: &str| {
        (0..50_000)
            .map(|n| format!(r#""{prefix}{n}":{n}"#))
            .collect::<Vec<_>>()
            .join(",")
    };
    let markup = format!(
        r#"<div data-wp-interactive="t" data-wp-context='{{{}}}'><i data-wp-context='{{{}}}'><b data-wp-bind--title="context.a7" data-wp-bind--lang="context.b9">x</b></i></div>"#,
        keys("a"),
        keys("b")
    );
    let html = String::from_utf8(process_directives(markup.as_bytes()).html).unwrap();
    assert!(html.contains(r#"<b lang="9" title="7" "#));
}

/// An attribute that merely starts like a directive is no directive: the
/// others are still read.
#[test]
fn an_attribute_that_is_not_a_directive_is_passed_over() {
    let plain = br#"<div data-wp-interactive="t" data-wp-html="state.x">c</div>"#;
    let marked = br#"<div data-wp-interactive="t" data-wp-html="state.x" data-wp-a.b="1">c</div>"#;
    let expected = String::from_utf8(process_directives(plain).html).unwrap();
    let ours = String::from_utf8(process_directives(marked).html).unwrap();
    assert_eq!(ours.replace(" data-wp-a.b=\"1\"", ""), expected);
}

/// The state extensions seeded answers `state.` paths of its namespace, and
/// an unseeded namespace or path answers nothing; `merge_store()` merges as
/// `array_replace_recursive()` does.
#[test]
fn seeded_state_answers_the_directives() {
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let entry = |name: &str, value: Value| (key(name), value);
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let first = vec![
        entry("label", text("Cart")),
        entry(
            "items",
            Value::Array(vec![(Key::Int(0), text("a")), (Key::Int(1), text("b"))]),
        ),
    ];
    let more = vec![entry("items", Value::Array(vec![(Key::Int(1), text("c"))]))];
    let store = merge_store(Vec::new(), "x/store", first);
    let store = merge_store(store, "x/store", more);
    let store = merge_store(store, "y/other", vec![entry("label", text("Other"))]);
    let markup = br#"<div data-wp-interactive="x/store"><b data-wp-text="state.label">z</b><i data-wp-text="state.items.1">z</i><u data-wp-text="state.none">z</u></div><div data-wp-interactive="y/other"><b data-wp-text="state.label">z</b></div><div data-wp-interactive="n/none"><b data-wp-text="state.label">z</b></div>"#;
    let html = String::from_utf8(process_directives_with(markup, &store).html).unwrap();
    assert_eq!(
        html,
        r#"<div data-wp-interactive="x/store"><b data-wp-text="state.label">Cart</b><i data-wp-text="state.items.1">c</i><u data-wp-text="state.none"></u></div><div data-wp-interactive="y/other"><b data-wp-text="state.label">Other</b></div><div data-wp-interactive="n/none"><b data-wp-text="state.label"></b></div>"#
    );
    // Core's derived state wins over a seeded store of the accordion.
    let seeded = merge_store(
        Vec::new(),
        "core/accordion",
        vec![entry("isOpen", Value::Bool(false))],
    );
    let markup = br#"<div data-wp-interactive="core/accordion" data-wp-context='{"openByDefault":true}'><b data-wp-class--open="state.isOpen">z</b></div>"#;
    let html = String::from_utf8(process_directives_with(markup, &seeded).html).unwrap();
    assert!(html.contains("open"), "{html}");
}
