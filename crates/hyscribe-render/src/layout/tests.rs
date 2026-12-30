// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::json_decode;
use hyscribe_testkit::unhex;

use super::*;
use crate::registry::{block_type, load};
use crate::theme::twentytwentyfive;

/// Every case of `reference/layout/golden.sh`.
#[test]
fn matches_php() {
    let global = twentytwentyfive().global;
    let types = load(include_bytes!("../../tests/golden/layout-types.json"));
    let golden = include_str!("../../tests/golden/layout.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        if let Some(rest) = line.strip_prefix("style\t") {
            let (arguments, php) = rest.split_once('\t').unwrap();
            let arguments = json_decode(&unhex(arguments)).unwrap();
            let argument = |i| arguments.get(&Key::Int(i)).unwrap().clone();
            let layout = Value::Array(vec![(Key::String(b"type".to_vec()), argument(0))]);
            let (gap_value, fallback) = (argument(1), argument(2));
            let flag = |i| argument(i) == Value::Bool(true);
            let gap = Gap {
                supported: flag(3),
                value: &gap_value,
                skip: flag(4),
                fallback: &fallback,
                spacing: None,
            };
            assert_eq!(
                stylesheet(&layout_style(".c", &layout, &gap)).as_bytes(),
                unhex(php),
                "{arguments:?}"
            );
            continue;
        }
        let mut fields = line.split('\t').map(unhex);
        let mut field = || fields.next().unwrap();
        let (name, attrs, parent, first, content, php, php_css) = (
            field(),
            field(),
            field(),
            field(),
            field(),
            field(),
            field(),
        );
        let name = String::from_utf8(name).unwrap();
        let attributes = json_decode(&attrs).unwrap();
        let parent = json_decode(&parent).filter(|p| *p != Value::Null);
        let block = LayoutBlock {
            name: &name,
            block_type: types
                .get(name.as_bytes())
                .or_else(|| block_type(&name))
                .unwrap(),
            attributes: &attributes,
            parent_layout: parent.as_ref(),
            first_chunk: (!first.is_empty()).then_some(first.as_slice()),
            disable_styles: false,
        };
        let (html, rules) = render_layout(&block, &global, content.clone());
        let css = stylesheet(&rules);
        if html != php || css.as_bytes() != php_css {
            failures.push(format!(
                "{name} {}\n  parent {:?}\n  php:  {}\n  ours: {}\n  php css:  {}\n  ours css: {css}",
                String::from_utf8_lossy(&attrs),
                parent,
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
        failures[..failures.len().min(5)].join("\n")
    );
    assert!(golden.lines().count() > 1000);
}

#[test]
fn rules_without_safe_declarations_print_nothing() {
    let unsafe_rule = rule(".x".into(), &[("color", string("expression(alert(1))"))]);
    assert_eq!(stylesheet(&[unsafe_rule]), "");
}

/// `wp_restore_group_inner_container()` leaves a flex group, one with its
/// inner container and markup its expressions do not match as they are,
/// and wraps the content of a group of any tag, up to its last closing tag
/// at a line's end.
#[test]
fn group_inner_containers_are_restored() {
    let restore = |html: &str, attrs: &str| {
        let attributes = json_decode(attrs.as_bytes()).unwrap();
        String::from_utf8(restore_group_inner_container(html.into(), &attributes)).unwrap()
    };
    let flex = r#"{"layout":{"type":"flex"}}"#;
    let plain = r#"<div class="wp-block-group">x</div>"#;
    assert_eq!(restore(plain, flex), plain);
    let held = "<div class=\"wp-block-group\"> <div class=\"wp-block-group__inner-container\">x</div></div>";
    assert_eq!(restore(held, "{}"), held);
    for kept in [
        "<p>x</p>",
        "<div class=\"wp-block-group\">a</div>b",
        "<divx class=\"wp-block-group\">a</div>\n",
        "<div class=\"wp-block-group\"",
        "<section class=\"wp-block-group\">x</section>\n",
        "<div_x class=\"wp-block-group\">a</div>\n",
        "<section class=\"wp-block-group\">x</div>\n",
        "<p>a</p><div class=\"wp-block-group\">x</div>\n",
    ] {
        assert_eq!(restore(kept, "{}"), kept);
    }
    let held = "<div class=\"wp-block-group x\">\n<div class=\"wp-block-group__inner-container y\">x</div></div>";
    assert_eq!(restore(held, "{}"), held);
    // An inner `div` that is no container is wrapped too.
    let other = "<div class=\"a-class-name-that-is-long-enough x\">a</div>";
    assert_eq!(
        restore(
            &format!("<div class=\"wp-block-group\">{other}</div>"),
            "{}"
        ),
        format!(
            "<div class=\"wp-block-group\"><div class=\"wp-block-group__inner-container\">{other}</div></div>"
        )
    );
    // After spaces, on the first line or a later one.
    let inner = "<div class=\"wp-block-group__inner-container\">x</div>";
    for before in [" ", "<p>a</p>\n  "] {
        let group = format!("{before}<div class=\"wp-block-group\">x</div>");
        let restored = format!("{before}<div class=\"wp-block-group\">{inner}</div>");
        assert_eq!(restore(&group, "{}"), restored);
    }
    assert_eq!(
        restore(
            "<section class=\"wp-block-group\">x</section>\n",
            r#"{"tagName":"section"}"#
        ),
        "<section class=\"wp-block-group\"><div class=\"wp-block-group__inner-container\">x</div></section>\n"
    );
    assert_eq!(
        restore(
            "<div class=\"wp-block-group is-layout-flow\">a</div>\n</div>x",
            "{}"
        ),
        "<div class=\"wp-block-group\"><div class=\"wp-block-group__inner-container is-layout-flow\">a</div></div>\n</div>x"
    );
    assert_eq!(
        restore("<p>a</p>\n<div class=\"wp-block-group\">x</div>", "{}"),
        "<p>a</p>\n<div class=\"wp-block-group\"><div class=\"wp-block-group__inner-container\">x</div></div>"
    );
    // A theme without `theme.json` gets it on its groups as they render.
    let site = crate::fixture::Fake {
        options: Vec::new(),
        posts: Vec::new(),
        meta: Vec::new(),
        sizes: Vec::new(),
        content_width: 0,
        admin: false,
        files: Vec::new(),
    };
    let (theme, request) = (twentytwentyfive(), crate::site::Request::default());
    let mut renderer = crate::template::Renderer::new(&theme, &site, &request);
    let markup = b"<!-- wp:group --><div class=\"wp-block-group\">x</div><!-- /wp:group -->";
    let block_theme = String::from_utf8(renderer.render(markup)).unwrap();
    assert!(!block_theme.contains("inner-container"), "{block_theme}");
    renderer.without_theme_json = true;
    let group = String::from_utf8(renderer.render(markup)).unwrap();
    assert!(
        group.contains("<div class=\"wp-block-group__inner-container"),
        "{group}"
    );
}

/// Layouts under a theme without a `theme.json` render as PHP's under
/// Twenty Twenty-One (`reference/block-styles/golden.sh`): no root padding,
/// the gap of a theme that sets none, and no instance of a block style.
#[test]
fn layouts_follow_the_classic_theme_s_own_global_styles() {
    let golden = include_str!("../../../hyscribe-http/tests/golden/block-styles.tsv");
    let site = crate::fixture::Fake {
        options: Vec::new(),
        posts: Vec::new(),
        meta: Vec::new(),
        sizes: Vec::new(),
        content_width: 0,
        admin: false,
        files: Vec::new(),
    };
    let (theme, request) = (twentytwentyfive(), crate::site::Request::default());
    let none = |_: &str| Value::Bool(false);
    let classic = crate::theme::classic_global_styles((None, None), None, &none);
    let decoded = |json: &str| json_decode(json.as_bytes()).unwrap().to_php_string();
    let mut layouts = 0;
    for line in golden
        .lines()
        .filter_map(|line| line.strip_prefix("layout\t"))
    {
        let (markup, php) = line.split_once('\t').unwrap();
        let mut renderer = crate::template::Renderer::new(&theme, &site, &request);
        renderer.without_theme_json = true;
        renderer.classic_global = Some(&classic);
        let rendered = renderer.render(&decoded(markup));
        assert_eq!(
            String::from_utf8_lossy(&rendered),
            String::from_utf8_lossy(&decoded(php)),
            "{markup}"
        );
        // The block theme's own global styles give another layout.
        let mut renderer = crate::template::Renderer::new(&theme, &site, &request);
        renderer.without_theme_json = true;
        assert_ne!(renderer.render(&decoded(markup)), rendered, "{markup}");
        layouts += 1;
    }
    assert_eq!(layouts, 5);
}

/// `wp_sanitize_block_gap_value()`: a float zero is `'0'` as an integer one
/// is, any other number is rejected.
#[test]
fn float_gaps_are_zero_or_rejected() {
    use hyscribe_phpser::Float;
    let gap = |f: f64| sanitize_gap(Some(&Value::Float(Float::from_f64(f))));
    assert_eq!(gap(0.0), string("0"));
    assert_eq!(gap(-0.0), string("0"));
    assert_eq!(gap(1.5), Value::Null);
}

/// `core/columns` under a classic theme without `theme.json` hashes the same
/// inputs as `wp_render_layout_support_flag()` (`8f761849`) and emits
/// `flex-wrap:nowrap;`.
#[test]
fn columns_and_layout_fallbacks_match_php() {
    let none = |_: &str| Value::Bool(false);
    let classic = crate::theme::classic_global_styles((None, None), None, &none);
    let attrs = Value::Array(Vec::new());
    let columns = LayoutBlock {
        name: "core/columns",
        block_type: block_type("core/columns").unwrap(),
        attributes: &attrs,
        parent_layout: None,
        first_chunk: None,
        disable_styles: false,
    };
    let (html, rules) = render_layout(
        &columns,
        &classic,
        b"<div class=\"wp-block-columns\"></div>".to_vec(),
    );
    let html = String::from_utf8(html).unwrap();
    assert!(
        html.contains("wp-container-core-columns-is-layout-8f761849"),
        "{html}"
    );
    assert_eq!(
        stylesheet(&rules),
        ".wp-container-core-columns-is-layout-8f761849{flex-wrap:nowrap;}"
    );
}

#[test]
fn grid_numbers_are_cast_only_for_css() {
    let css = |json: &str| {
        let layout = json_decode(json.as_bytes()).unwrap();
        let gap = Gap {
            supported: false,
            value: &Value::Null,
            skip: false,
            fallback: &Value::Null,
            spacing: None,
        };
        stylesheet(&layout_style(".g", &layout, &gap))
    };
    assert_eq!(
        css(r#"{"type":"grid","columnCount":" 2.9 ","rowCount":3.7}"#),
        ".g{grid-template-columns:repeat(2, minmax(0, 1fr));grid-template-rows:repeat(3, minmax(1rem, auto));}"
    );
    for bad in ["true", "[]", r#""2px""#, "0.8", r#""0.0""#] {
        let layout = format!(r#"{{"type":"grid","columnCount":{bad},"rowCount":5}}"#);
        assert_eq!(css(&layout), css(r#"{"type":"grid"}"#));
        let layout = format!(r#"{{"type":"grid","columnCount":2,"rowCount":{bad}}}"#);
        assert_eq!(css(&layout), css(r#"{"type":"grid","columnCount":2}"#));
    }
    assert_eq!(
        css(r#"{"type":"constrained","contentSize":12,"wideSize":true,"justifyContent":[]}"#),
        ""
    );
    let child = |json: &str| {
        let values = child_values(json_decode(json.as_bytes()).as_ref());
        stylesheet(&child_layout_style(".x", &values, None))
    };
    assert_eq!(
        child(r#"{"columnSpan":"2px","columnStart":0.9,"rowStart":true,"rowSpan":[]}"#),
        ""
    );
    assert_eq!(
        child(r#"{"columnStart":"2e0","columnSpan":3.7,"rowStart":-2.5,"rowSpan":"4.2"}"#),
        child(r#"{"columnStart":2,"columnSpan":3,"rowStart":-2,"rowSpan":4}"#)
    );
    assert_eq!(
        child(r#"{"rowSpan":"4.2","rowStart":"0.1"}"#),
        ".x{grid-row:span 4;}"
    );
}

#[test]
fn layouts_use_the_first_safe_registered_gap() {
    let user = br#"{"version":3,"isGlobalStylesUserThemeJSON":true,"styles":{"spacing":{"blockGap":"7px"},"blocks":{"core/group":{"spacing":{"blockGap":"5px"},"variations":{"airy":{"spacing":{"blockGap":{"left":0,"top":"bad("}}},"bad":{"spacing":{"blockGap":"bad("}}}}}}}"#;
    let styles = ["airy", "bad", "plain"].map(|name| ("core/group".into(), name.into()));
    let global = crate::theme::twentytwentyfive_with(user, &styles).global;
    let types = load(br#"{"x":{"supports":{"layout":{"default":{}},"__experimentalLayout":{"default":{"type":"flex"}},"spacing":{"blockGap":{"__experimentalDefault":"bad("}}}}}"#);
    let render = |global: &GlobalStyles, json: &str| {
        let attributes = json_decode(json.as_bytes()).unwrap();
        let block = LayoutBlock {
            name: "core/group",
            block_type: &types[b"x".as_slice()],
            attributes: &attributes,
            parent_layout: None,
            first_chunk: None,
            disable_styles: false,
        };
        let (html, rules) = render_layout(&block, global, b"<div></div>".to_vec());
        (String::from_utf8(html).unwrap(), stylesheet(&rules))
    };
    let gap = |global: &GlobalStyles, classes: &str| {
        let attrs = format!(
            r#"{{"className":"{classes}","style":{{"spacing":{{"blockGap":{{"top":"2px"}}}}}}}}"#
        );
        let (html, css) = render(global, &attrs);
        assert!(html.contains("is-layout-flex"), "{html}");
        css
    };
    assert!(
        gap(
            &global,
            "x-is-style-plain is-style-default is-style-unknown is-style-airy"
        )
        .ends_with("{gap:2px 0;}")
    );
    for classes in [
        "is-style-bad is-style-airy",
        "is-style-plain is-style-airy",
        "is-style-airy\\tother",
        "",
    ] {
        assert!(
            gap(&global, classes).ends_with("{gap:2px 5px;}"),
            "{classes}"
        );
    }
    let classic = |root: &str| {
        let json = format!(
            r#"{{"version":3,"settings":{{"spacing":{{"blockGap":true}}}},"styles":{{"spacing":{{"blockGap":"{root}"}},"blocks":{{"core/group":{{"spacing":{{"blockGap":"bad("}}}}}}}}}}"#
        );
        crate::theme::classic_global_styles((Some(json.as_bytes()), None), None, &|_| {
            Value::Bool(false)
        })
    };
    assert!(gap(&classic("7px"), "").ends_with("{gap:2px 7px;}"));
    assert!(gap(&classic("bad("), "").ends_with("{gap:2px 0.5em;}"));
    let (html, _) = render(
        &global,
        r#"{"className":1,"layout":{"type":"flex","orientation":true,"justifyContent":42}}"#,
    );
    assert!(
        !html.contains("is-1") && !html.contains("is-content-justification"),
        "{html}"
    );
}

/// Every case of `reference/layout/extra.sh`: grid values and sizes of
/// other types, and the gap of a registered style variation.
#[test]
fn extra_cases_match_php() {
    let user = br#"{"version":3,"isGlobalStylesUserThemeJSON":true,"styles":{"spacing":{"blockGap":"7px"},"blocks":{"core/group":{"spacing":{"blockGap":"5px"},"variations":{"airy":{"spacing":{"blockGap":"3px"}},"plain":{"spacing":{"blockGap":"bad("}}}}}}}"#;
    let styles = ["airy", "plain"].map(|name| ("core/group".into(), name.into()));
    let global = crate::theme::twentytwentyfive_with(user, &styles).global;
    let golden = include_str!("../../tests/golden/layout-extra.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let mut fields = line.split('\t').map(unhex);
        let mut field = || fields.next().unwrap();
        let (name, attrs, parent, content, php, php_css) =
            (field(), field(), field(), field(), field(), field());
        let name = String::from_utf8(name).unwrap();
        let attributes = json_decode(&attrs).unwrap();
        let parent = json_decode(&parent).filter(|p| *p != Value::Null);
        let block = LayoutBlock {
            name: &name,
            block_type: block_type(&name).unwrap(),
            attributes: &attributes,
            parent_layout: parent.as_ref(),
            first_chunk: None,
            disable_styles: false,
        };
        let (html, rules) = render_layout(&block, &global, content.clone());
        let css = stylesheet(&rules);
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
        failures[..failures.len().min(5)].join("\n")
    );
    assert_eq!(golden.lines().count(), 30);
}
