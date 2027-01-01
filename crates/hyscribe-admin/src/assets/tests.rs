// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_testkit::unhex;

use super::*;
use crate::tests::{Oracle, SITE, first_difference};

/// The placeholders `reference/admin-assets/golden.php` writes over PHP's.
fn placeholders(text: &str) -> String {
    text.replace(&format!("{SITE}/index.php?rest_route=/"), "%rest_url%")
        .replace(&format!("{SITE}/wp-admin/"), "%admin_url%")
        .replace("\"/wp-admin/", "\"%admin_path%")
        .replace(SITE, "%site_url%")
        .replace("\"user_id\":\"0\"", "\"user_id\":\"%user_id%\"")
        .replace("\"uid\":\"0\"", "\"uid\":\"%user_id%\"")
}

/// Every case of `reference/admin-assets/golden.sh`.
#[test]
fn assets_print_as_php_prints_them() {
    let golden = include_str!("../../tests/golden/assets.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let mut assets = Assets::new();
        for handle in f[0].split(',').filter(|h| !h.is_empty()) {
            assets.enqueue_style(handle);
        }
        for handle in f[1].split(',').filter(|h| !h.is_empty()) {
            assets.enqueue_script(handle);
        }
        let mut out = assets.print_admin_styles(&Oracle::default());
        out.extend(assets.print_head_scripts(&Oracle::default()));
        out.extend_from_slice(b"<!-- footer -->\n");
        out.extend(assets.print_footer_scripts(&Oracle::default()));
        let ours = placeholders(&String::from_utf8(out).unwrap());
        let php = String::from_utf8(unhex(f[2])).unwrap();
        if ours != php {
            let difference = first_difference(&php, &ours);
            failures.push(format!("{} {}{difference}", f[0], f[1]));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} differ:\n{}",
        failures.len(),
        golden.lines().count(),
        failures.join("\n")
    );
}

/// What the printer leaves out of `WP_Styles` and `WP_Scripts`, because
/// core registers nothing that needs it.
#[test]
fn the_registry_needs_no_more_than_the_printer_ports() {
    let extra = |item: &Item, key: &str| item.extra.get_str(key).is_some_and(|v| !v.is_empty());
    for ((scripts, handle), item) in registry() {
        for dep in &item.deps {
            assert!(
                registry().contains_key(&(*scripts, dep.clone())),
                "{handle} needs {dep}"
            );
        }
        if *scripts {
            assert!(
                item.src.is_some() || !extra(item, "before") && !extra(item, "after"),
                "{handle}"
            );
            // WP_Scripts never concatenates these.
            let l10n = item
                .src
                .as_deref()
                .is_some_and(|src| src.starts_with("/wp-includes/js/l10n"));
            assert!(!l10n, "{handle}");
        } else {
            assert!(!extra(item, "alt") && !extra(item, "title"), "{handle}");
            assert!(item.src.is_none() || !extra(item, "after"), "{handle}");
        }
    }
    // Every style prints with media 'all'.
    let data = json_decode(REGISTRY).unwrap_or(Value::Null);
    let styles = data
        .get_str("styles")
        .and_then(Value::as_array)
        .unwrap_or_default();
    assert_ne!(styles, []);
    for (handle, item) in styles {
        assert_eq!(item.get_str("args"), Some(&Value::Null), "{handle:?}");
    }
}

#[test]
fn admin_files_as_hs_admin_links_them() {
    assert_eq!(
        admin_links("a %x%b.php?c %x%d-e_f.g \"%x%h.php", "%x%", "/base/"),
        "a /base/b?c /base/d-e_f.g \"/base/h"
    );
    assert_eq!(admin_links("none", "%x%", "/base/"), "none");
}

#[test]
fn a_site_url_has_its_path() {
    assert_eq!(cookie_path("http://example.test"), "/");
    assert_eq!(cookie_path("HTTPS://example.test/blog"), "/blog/");
    assert_eq!(cookie_path("/relative"), "/relative/");
    assert_eq!(cookie_path("http:example"), "http:example/");
}

/// Only a style set at runtime becomes an alias.
#[test]
fn runtime_aliases_are_styles() {
    let mut assets = Assets::new();
    assets.set_style_data("added", "after", Value::Null);
    assets.set_script_data("script", "data", Value::Null);
    assert!(assets.styles.item("added").is_some());
    assert!(assets.styles.item("other").is_none());
    assert!(assets.scripts.item("script").is_none());
}

/// `wp_add_inline_style()` adds to what the handle has, in order, without
/// its `style` tags and taking no empty code.
#[test]
fn inline_styles_add_up_in_order() {
    let mut assets = Assets::new();
    assets.add_inline_style("one", "<style>a{}</style>");
    assets.add_inline_style("one", "");
    assets.add_inline_style("one", "0");
    assets.add_inline_style("one", "b{}");
    let after = assets.styles.data("one", "after").unwrap();
    let texts: Vec<Vec<u8>> = after
        .as_array()
        .unwrap()
        .iter()
        .map(|(_, css)| css.to_php_string())
        .collect();
    assert_eq!(texts, [b"a{}".to_vec(), b"b{}".to_vec()]);
    // Nothing of the empty code makes an alias of another handle.
    assets.add_inline_style("two", "");
    assert!(assets.styles.item("two").is_none());
}

/// Every case of `reference/scripts/golden.php`, registered and enqueued
/// as `hyscribe-http` does for an extension.
#[test]
fn registered_scripts_print_as_php_prints_them() {
    let golden = include_str!("../../tests/golden/scripts.tsv");
    let text = |value: &Value| String::from_utf8_lossy(&value.to_php_string()).into_owned();
    let mut failures = Vec::new();
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let scripts = json_decode(f[1].as_bytes()).unwrap();
        let scripts: Vec<Vec<Value>> = scripts
            .as_array()
            .unwrap()
            .iter()
            .map(|(_, script)| {
                script
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|(_, v)| v.clone())
                    .collect()
            })
            .collect();
        let mut assets = Assets::new();
        for script in &scripts {
            let [
                handle,
                src,
                deps,
                ver,
                footer,
                strategy,
                priority,
                before,
                after,
                translated,
                _,
            ] = &script[..]
            else {
                panic!("{line}");
            };
            let handle = &text(handle);
            let deps: Vec<String> = deps
                .as_array()
                .unwrap()
                .iter()
                .map(|(_, d)| text(d))
                .collect();
            assets.register_script(handle, &text(src), &deps, &text(ver));
            if *footer == Value::Bool(true) {
                assets.add_script_data(handle, "group", "1");
            }
            for (key, value) in [("strategy", strategy), ("fetchpriority", priority)] {
                if !text(value).is_empty() {
                    assets.add_script_data(handle, key, &text(value));
                }
            }
            assets.add_inline_script(handle, "before", &text(before));
            assets.add_inline_script(handle, "after", &text(after));
            if *translated == Value::Bool(true) {
                assert_eq!(assets.set_script_translations(handle), Some(true));
            }
        }
        for script in scripts.iter().filter(|s| s[10] == Value::Bool(true)) {
            assets.enqueue_script(&text(&script[0]));
        }
        let head = String::from_utf8(assets.print_head_scripts(&Oracle::default())).unwrap();
        let footer = String::from_utf8(assets.print_footer_scripts(&Oracle::default())).unwrap();
        let php = |hex: &str| String::from_utf8(unhex(hex)).unwrap();
        for (ours, php) in [(head, php(f[2])), (footer, php(f[3]))] {
            if ours != php {
                failures.push(format!("{}{}", f[0], first_difference(&php, &ours)));
            }
        }
    }
    assert_eq!(golden.lines().count(), 25);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A registration that would need itself is refused; translations are an
/// own script's only, and inline code loses its tags as in PHP.
#[test]
fn scripts_never_need_themselves() {
    let mut assets = Assets::new();
    let deps = |list: &[&str]| list.iter().map(|d| (*d).to_string()).collect::<Vec<_>>();
    assets.register_script("a", "/a.js", &deps(&["b"]), "");
    assert!(assets.needs_itself("b", &deps(&["a"])));
    assets.register_script("b", "/b.js", &deps(&["a"]), "");
    assets.register_script("c", "/c.js", &deps(&["c"]), "");
    assets.register_script("jquery", "/j.js", &[], "");
    assert!(assets.scripts.item("a").is_some());
    assert!(assets.scripts.item("b").is_none() && assets.scripts.item("c").is_none());
    assert!(
        assets
            .scripts
            .item("jquery")
            .is_some_and(|item| item.src.is_none())
    );
    assert!(!assets.needs_itself("d", &deps(&["a", "jquery", "jquery-core"])));
    assert_eq!(assets.set_script_translations("jquery"), None);
    assert_eq!(assets.set_script_translations("b"), Some(false));
    assert_eq!(assets.set_script_translations("a"), Some(true));
    assert_eq!(assets.set_script_translations("a"), Some(true));
    assets.add_inline_script("b", "after", "x();");
    assert!(assets.scripts.data("b", "after").is_none());
    assert!(!assets.add_script_data("b", "strategy", "defer"));
    // `wp_script_add_data()`'s empty strategy is taken, an alias's too, and
    // its empty priority is `auto`.
    assets.register_script("alias", "", &[], "");
    assert!(assets.add_script_data("alias", "strategy", ""));
    assert!(!assets.add_script_data("alias", "strategy", "defer"));
    // Translations add `wp-i18n` beside what a script needs.
    assets.register_script("t", "/t.js", &deps(&["jquery"]), "");
    assert_eq!(assets.set_script_translations("t"), Some(true));
    let needs = assets.scripts.item("t").map(|item| item.deps.clone());
    assert_eq!(needs, Some(deps(&["jquery", "wp-i18n"])));
    // What the page printed itself, and what it needs, print no more.
    assets.enqueue_script("wp-mediaelement");
    assets.scripts_done(&deps(&["wp-mediaelement"]));
    assert_eq!(assets.print_footer_scripts(&Oracle::default()), b"");
    assert!(assets.add_script_data("a", "strategy", ""));
    assert!(assets.add_script_data("a", "fetchpriority", ""));
    assert_eq!(assets.scripts.text("a", "fetchpriority"), "auto");
    for (given, kept) in [
        ("x()", "x()"),
        (" <script>a</script> ", "a"),
        (" <script>a</script>b ", "ab"),
        ("<Script\ntype=x>a</SCRIPT>b</script>", "a</SCRIPT>b"),
        ("</script><script x>", "</script><script x>"),
        ("x</script> <script", "x</script> <script"),
        (" <script </script> ", "<script </script>"),
        ("<script x</script> <script>y</script>", "<script>y"),
    ] {
        assert_eq!(without_tags(given, "script"), kept, "{given:?}");
    }
}

/// `get_dependents()` finds every registered script that needs a handle,
/// sorted, and a script registered at run time among them.
#[test]
fn dependents_are_every_script_that_needs_a_handle() {
    let mut assets = Assets::new();
    assets.register_script("mine", "/mine.js", &["jquery".to_string()], "");
    for handle in ["jquery", "wp-polyfill", "react", "wp-element", "mine"] {
        let mut needing: Vec<String> = registry()
            .iter()
            .filter(|((scripts, _), item)| *scripts && item.deps.iter().any(|d| d == handle))
            .map(|((_, h), _)| h.clone())
            .collect();
        if handle == "jquery" {
            needing.push("mine".into());
        }
        needing.sort();
        assert_eq!(assets.scripts.dependents(handle), needing, "{handle}");
    }
    assert!(!assets.scripts.dependents("jquery").is_empty());
    // A style's needs are not a script's.
    assert!(assets.scripts.dependents("dashicons").is_empty());
}

#[test]
fn localized_objects_keep_their_keys_and_script_escaping() {
    let mut assets = Assets::new();
    for (name, json) in [
        ("nested", r#"{"0":{"0":null}}"#),
        ("empty", "{}"),
        ("list", r#"[{},[],{"0":"</script>"}]"#),
        ("data", r#"{"0":true,"1":2,"2":"&amp;","3":[false]}"#),
        ("nul", r#"{"\u0000k":"a&amp;b","a":{"\u0000k":"v"}}"#),
        ("nul_list", r#"[{"\u0000k":"v"}]"#),
    ] {
        assert!(assets.localize_script("jquery", name, json));
    }
    let data = assets.scripts.data("jquery-core", "data").unwrap();
    assert_eq!(
        data.to_php_string(),
        br#"var nested = {"0":{"0":null}};
var empty = {};
var list = [{},[],{"0":"\u003C/script\u003E"}];
var data = {"0":"1","1":"2","2":"&","3":[false]};
var nul = {"\u0000k":"a&b","a":{"\u0000k":"v"}};
var nul_list = [{"\u0000k":"v"}];"#
    );
}

/// An extension's helpers over the screen's queues (SDK 0.8): `jquery`'s
/// data goes to `jquery-core`, localizing twice keeps the first data first,
/// an unregistered script is refused, a registered handle of the request is
/// deregistered and core's stays, a style is dequeued, and a status that
/// WordPress has none for answers nothing.
#[test]
fn helpers_answer_over_the_screen_s_queues() {
    let mut assets = Assets::new();
    assert!(!assets.localize_script("unregistered", "o", "[]"));
    assert!(assets.localize_script("jquery", "first", "[]"));
    assert!(assets.localize_script("jquery", "second", "[]"));
    let data = assets.scripts.data("jquery-core", "data").unwrap();
    let data = String::from_utf8(data.to_php_string()).unwrap();
    assert!(data.starts_with("var first = "), "{data}");
    assert!(data.ends_with("var second = [];"), "{data}");
    assets.register_script("mine", "m.js", &[], "1");
    assert!(assets.deregister(true, "mine"));
    assert_eq!(assets.is(true, "mine", "registered"), Some(false));
    assert!(!assets.deregister(true, "jquery"));
    assets.register_style("plain", "p.css", "1");
    assets.enqueue_style("plain");
    assert_eq!(assets.is(false, "plain", "enqueued"), Some(true));
    assets.dequeue(false, "plain");
    assert_eq!(assets.is(false, "plain", "enqueued"), Some(false));
    assert_eq!(assets.is(false, "plain", "unknown"), None);
    assets.scripts.all_deps(&["jquery".to_string()], 0, None);
    assert_eq!(assets.is(true, "jquery", "to_do"), Some(true));
    assert_eq!(assets.is(true, "jquery", "done"), Some(false));
    assets.scripts_done(&["jquery".to_string()]);
    assert_eq!(assets.is(true, "jquery", "to_do"), Some(false));
    assert_eq!(assets.is(true, "jquery", "done"), Some(true));
    assert_eq!(assets.is(true, "jquery", "printed"), Some(true));
}

/// A status answers for the handle asked: a script is enqueued when it is
/// queued or a dependency of one that is, and a handle that is in none of
/// the lists is in none of them.
#[test]
fn a_status_is_the_handle_s_own() {
    let mut assets = Assets::new();
    assets.register_script("dep", "d.js", &[], "1");
    assets.register_script("top", "t.js", &["dep".to_string()], "1");
    assets.enqueue_script("top");
    assert_eq!(assets.is(true, "top", "enqueued"), Some(true));
    assert_eq!(assets.is(true, "dep", "enqueued"), Some(true));
    assert_eq!(assets.is(true, "absent", "enqueued"), Some(false));
    assert_eq!(assets.is(true, "absent", "queue"), Some(false));
    assets.scripts.all_deps(&["top".to_string()], 0, None);
    assert_eq!(assets.is(true, "dep", "to_do"), Some(true));
    assert_eq!(assets.is(true, "absent", "to_do"), Some(false));
    assets.scripts_done(&["top".to_string()]);
    assert_eq!(assets.is(true, "top", "done"), Some(true));
    assert_eq!(assets.is(true, "absent", "done"), Some(false));
}

fn list(entries: &[(&str, &str)]) -> Value {
    Value::Array(
        entries
            .iter()
            .enumerate()
            .map(|(at, (href, kind))| {
                let fields = vec![
                    (
                        Key::String(b"href".to_vec()),
                        Value::String(href.as_bytes().to_vec()),
                    ),
                    (
                        Key::String(b"as".to_vec()),
                        Value::String(kind.as_bytes().to_vec()),
                    ),
                ];
                (Key::Int(at as i64), Value::Array(fields))
            })
            .collect(),
    )
}

/// `wp_prefetch_admin_assets()` links each handle the roots need, once, roots
/// first, and skips what the page has, aliases, conditional handles and
/// handles nobody registered.
#[test]
fn prefetch_links_what_the_page_lacks() {
    let urls = Oracle::default();
    let mut assets = Assets::new();
    assets.enqueue_style("buttons");
    let out = String::from_utf8(assets.prefetch(
        &urls,
        (
            &["jquery", "no-such-script"],
            &["wp-edit-post", "buttons", "wp-embed-template-ie"],
        ),
        "next",
    ))
    .unwrap();
    let styles: Vec<&str> = out
        .lines()
        .filter(|line| line.ends_with("as='style' />"))
        .collect();
    assert!(styles[0].contains("edit-post"), "{out}");
    assert!(out.contains("as='script' />"));
    assert!(!out.contains("buttons.min.css"), "the page has it: {out}");
    assert!(!out.contains("embed-template-ie"), "conditional: {out}");
    assert!(out.contains("//# sourceURL=wp_prefetch_admin_assets\n</script>\n"));
    // Each link once.
    let mut seen = styles.clone();
    seen.dedup();
    assert_eq!(seen, styles);
}

#[test]
fn prefetch_has_nothing_without_roots() {
    let assets = Assets::new();
    assert!(
        assets
            .prefetch(&Oracle::default(), (&[], &[]), "x")
            .is_empty()
    );
    // Roots nobody registered give no links, so no fallback script either.
    assert!(
        assets
            .prefetch(&Oracle::default(), (&["nope"], &["nope"]), "x")
            .is_empty()
    );
}

/// The `wp_prefetch_admin_assets` filter gets the list and the next screen;
/// its answer prints with unsafe schemes, repeats and empty parts dropped.
#[test]
fn the_prefetch_filter_decides_the_links() {
    let assets = Assets::new();
    let mut answer = list(&[
        ("https://a.test/x.css", "style"),
        ("https://a.test/x.css", "style"),
        ("javascript:alert(1)", "script"),
        ("", "script"),
        ("https://a.test/y.js", ""),
        ("https://a.test/z.js", "script"),
    ]);
    if let Value::Array(entries) = &mut answer {
        entries.push((Key::Int(9), Value::String(b"not a resource".to_vec())));
    }
    let (out, fired) =
        hyscribe_testkit::hooks::recorded(&[("wp_prefetch_admin_assets", answer)], || {
            assets.prefetch(&Oracle::default(), (&["jquery"], &[]), "post-new.php")
        });
    let out = String::from_utf8(out).unwrap();
    assert!(out.starts_with(
        "<link rel='prefetch' href='https://a.test/x.css' as='style' />\n<link rel='prefetch' href='https://a.test/z.js' as='script' />\n<script>"
    ), "{out}");
    assert_eq!(out.matches("rel='prefetch'").count(), 2);
    let fired = fired
        .iter()
        .find(|f| f.0 == "wp_prefetch_admin_assets")
        .unwrap();
    assert_eq!(fired.2, vec![Value::String(b"post-new.php".to_vec())]);
    // A filter that empties the list prints nothing.
    let (out, _) = hyscribe_testkit::hooks::recorded(
        &[("wp_prefetch_admin_assets", Value::Array(Vec::new()))],
        || assets.prefetch(&Oracle::default(), (&["jquery"], &[]), "x"),
    );
    assert!(out.is_empty());
}

/// `_wp_add_entity_modules_to_editor_script()`: each module is added once,
/// dynamically, to what the script declares already.
#[test]
fn entity_modules_join_a_script_s_module_dependencies() {
    let mut assets = Assets::new();
    let modules = [
        "@wordpress/core-actions/page".to_string(),
        "@wordpress/route".into(),
    ];
    assets.add_module_dependencies("wp-editor", &modules);
    let declared = |assets: &Assets| -> Vec<String> {
        assets
            .scripts
            .data("wp-editor", "module_dependencies")
            .and_then(Value::as_array)
            .unwrap_or_default()
            .iter()
            .map(|(_, module)| {
                let id = module.get_str("id").unwrap().to_php_string();
                let import = module.get_str("import").unwrap().to_php_string();
                format!(
                    "{}:{}",
                    String::from_utf8_lossy(&id),
                    String::from_utf8_lossy(&import)
                )
            })
            .collect()
    };
    // `@wordpress/route` is the editor's own, static, import.
    assert_eq!(
        declared(&assets),
        [
            "@wordpress/route:static",
            "@wordpress/core-actions/page:dynamic"
        ]
    );
    // Added again, nothing changes.
    assets.add_module_dependencies("wp-editor", &modules);
    assert_eq!(declared(&assets).len(), 2);
    // A script that gains none keeps no list.
    assets.add_module_dependencies("other", &[]);
    assert!(
        assets
            .scripts
            .data("other", "module_dependencies")
            .is_none()
    );
}

/// `wp_script_add_data( $handle, 'module_dependencies', $list )`: only an id
/// or an array with an `id` text stays, renumbered; a value that is no list
/// and an unregistered handle are refused.
#[test]
fn a_script_s_module_dependencies_are_sanitized() {
    let mut assets = Assets::new();
    assets.register_script("mine", "/mine.js", &[], "1");
    let id = |id: &str| Value::String(id.as_bytes().to_vec());
    let entry = Value::Array(vec![(Key::String(b"id".to_vec()), id("b"))]);
    let no_id = Value::Array(vec![(Key::String(b"id".to_vec()), Value::Int(3))]);
    let list = |items: Vec<Value>| {
        Value::Array(
            (items.into_iter().enumerate())
                .map(|(at, item)| (Key::Int(at as i64), item))
                .collect(),
        )
    };
    let given = list(vec![id("a"), Value::Int(7), entry.clone(), no_id]);
    assert!(assets.set_module_dependencies("mine", &given));
    assert_eq!(
        assets.scripts.data("mine", "module_dependencies"),
        Some(&list(vec![id("a"), entry]))
    );
    assert!(!assets.set_module_dependencies("mine", &id("a")));
    assert!(!assets.set_module_dependencies("nope", &list(vec![id("a")])));
    assert!(assets.scripts.data("nope", "module_dependencies").is_none());
}

/// A chain of thousands of scripts is left out past [`MAX_DEPTH`] instead of
/// overflowing the stack, and the one within it prints with what it needs.
#[test]
fn a_long_chain_of_scripts_is_bounded() {
    let mut assets = Assets::new();
    assets.register_script("s0", "/s0.js", &[], "");
    for i in 1..5000 {
        let deps = [format!("s{}", i - 1)];
        assets.register_script(&format!("s{i}"), "/s.js", &deps, "");
    }
    assets.enqueue_script("s4999");
    let printed = assets.print_head_scripts(&Oracle::default());
    assert!(printed.is_empty());
    // The longest chain served has MAX_DEPTH scripts; one more is left out.
    for (length, served) in [(100, 100), (MAX_DEPTH, MAX_DEPTH), (MAX_DEPTH + 1, 0)] {
        let mut assets = Assets::new();
        assets.register_script("s0", "/s0.js", &[], "");
        for i in 1..length {
            let deps = [format!("s{}", i - 1)];
            assets.register_script(&format!("s{i}"), "/s.js", &deps, "");
        }
        assets.enqueue_script(&format!("s{}", length - 1));
        let printed = String::from_utf8(assets.print_head_scripts(&Oracle::default())).unwrap();
        assert_eq!(printed.matches("<script").count(), served, "{length}");
    }
}

/// `wp-data` keeps a user's preferences by their ID: the registry's is a
/// visitor's, and the viewer's replaces it once, leaving any inline script
/// added after it as it is.
#[test]
fn wp_data_persists_for_the_viewer() {
    let after = |assets: &Assets| -> Vec<String> {
        let list = assets.scripts.data("wp-data", "after").unwrap();
        let list = list.as_array().unwrap();
        list.iter()
            .map(|(_, script)| String::from_utf8_lossy(&script.to_php_string()).into_owned())
            .collect()
    };
    let mut assets = Assets::new();
    assets.set_current_user(0);
    assert!(after(&assets)[0].contains("var userId = 0;"));
    assets.add_inline_script("wp-data", "after", "extra();");
    assets.set_current_user(7);
    let scripts = after(&assets);
    assert!(scripts[0].contains("var userId = 7;\n\tvar storageKey"));
    assert_eq!(scripts[1], "extra();");
    assets.set_current_user(9);
    assert!(after(&assets)[0].contains("var userId = 7;"));
}

/// A script's tag, with its inline scripts around it, goes through the
/// `script_loader_tag` filter of the extensions once the page asks for it:
/// handed the tag, the handle and the source URL, never for an alias
/// that has no source.
#[test]
fn the_script_loader_tag_filter_is_applied_to_a_tag_with_a_source() {
    let answer = [("script_loader_tag", Value::String(b"<TAG>".to_vec()))];
    let print = |filtered: bool| {
        let mut assets = Assets::new();
        if filtered {
            assets.filter_tags();
        }
        assets.register_script("ext-one", "/x/one.js", &[], "1");
        assets.add_inline_script("ext-one", "after", "go();");
        assets.register_script("ext-alias", "", &["ext-one".to_string()], "");
        assets.enqueue_script("ext-alias");
        hyscribe_testkit::hooks::recorded(&answer, || {
            String::from_utf8(assets.print_head_scripts(&Oracle::default())).unwrap()
        })
    };
    let (plain, fired) = print(false);
    assert!(
        plain.contains("one.js?ver=1") && plain.contains("go();"),
        "{plain}"
    );
    assert!(fired.is_empty());
    let (marked, fired) = print(true);
    assert_eq!(marked, "<TAG>");
    let [(hook, _, args)] = &fired[..] else {
        panic!("{fired:?}");
    };
    assert_eq!(hook, "script_loader_tag");
    let text = |value: &Value| String::from_utf8_lossy(&value.to_php_string()).into_owned();
    assert_eq!(text(&args[0]), "ext-one");
    assert!(text(&args[1]).ends_with("/x/one.js?ver=1"), "{args:?}");
}

/// A plugin's stylesheet prints its medium as PHP prints it, after the
/// styles it needs; the first of a handle stays, and none needs itself.
#[test]
fn a_plugin_s_stylesheet_prints_its_medium() {
    let golden = include_str!("../../../hyscribe-http/tests/golden/style-media.tsv");
    let mut seen = 0;
    for line in golden.lines() {
        let [case, media, "", tag] = line.split('\t').collect::<Vec<_>>()[..] else {
            continue;
        };
        let (handle, media) = (format!("ext-{case}"), unhex(media));
        let media = String::from_utf8(media).unwrap();
        let file = format!("{SITE}/wp-content/plugins/hyscribe-test/a.css");
        let mut assets = Assets::new();
        assets.register_own_style((&handle, &file), (&[], "1.0"), &media);
        assets.register_own_style((&handle, "/other.css"), (&[], "2.0"), "all");
        assets.enqueue_style(&handle);
        let ours = String::from_utf8(assets.print_admin_styles(&Oracle::default())).unwrap();
        let php = String::from_utf8(unhex(tag)).unwrap();
        assert_eq!(ours, php.replace("http://127.0.0.1:8081", SITE), "{case}");
        seen += 1;
    }
    assert_eq!(seen, 2);
    let mut assets = Assets::new();
    let [base, itself] = [["base".to_string()], ["loop".to_string()]];
    assets.register_own_style(("base", "/b.css"), (&[], "1"), "");
    assets.register_own_style(("top", "/t.css"), (&base, "1"), "print");
    assets.register_own_style(("loop", "/l.css"), (&itself, "1"), "all");
    assets.enqueue_style("top");
    assets.enqueue_style("loop");
    let ours = String::from_utf8(assets.print_admin_styles(&Oracle::default())).unwrap();
    let of = |ours: &str| -> Vec<String> {
        let tags = ours.lines().map(|tag| tag.split("media=").nth(1).unwrap());
        tags.map(String::from).collect()
    };
    assert_eq!(of(&ours), ["'all' />", "'print' />"], "{ours}");
}

/// A style that needs others prints after them, and one that would need
/// itself is not registered.
#[test]
fn a_registered_style_prints_after_what_it_needs() {
    let mut assets = Assets::new();
    let deps = |handles: &[&str]| handles.iter().map(ToString::to_string).collect::<Vec<_>>();
    assets.register_own_style(("ext-a", "/a.css"), (&deps(&["wp-components"]), "1"), "all");
    assets.register_own_style(("ext-b", "/b.css"), (&deps(&["ext-b"]), "1"), "all");
    assert!(!assets.styles.added.contains_key("ext-b"));
    let held = &assets.styles.added["ext-a"];
    assert_eq!(held.deps, ["wp-components"]);
}

/// A copy that printed hands back what it printed: the scripts once each
/// and their groups, and the original keeps what it gained meanwhile.
#[test]
fn what_a_copy_printed_is_adopted_once() {
    let mut assets = Assets::new();
    assets.register_script("a", "/a.js", &[], "");
    assets.register_script("b", "/b.js", &[], "");
    assets.enqueue_script("a");
    assets.enqueue_script("b");
    let mut copy = assets.clone();
    let printed = String::from_utf8(copy.print_footer_scripts(&Oracle::default())).unwrap();
    assert!(
        printed.contains("/a.js") && printed.contains("/b.js"),
        "{printed}"
    );
    assets.register_script("late", "/late.js", &[], "");
    assets.enqueue_script("late");
    assets.scripts_done(&["a".to_string()]);
    assets.adopt_printed(&copy);
    assets.adopt_printed(&copy);
    assert_eq!(assets.scripts.done.iter().filter(|h| *h == "a").count(), 1);
    assert_eq!(assets.is(true, "b", "done"), Some(true));
    assert_eq!(assets.scripts.groups, copy.scripts.groups);
    let printed = String::from_utf8(assets.print_footer_scripts(&Oracle::default())).unwrap();
    assert!(
        printed.contains("/late.js") && !printed.contains("/a.js"),
        "{printed}"
    );
    assert!(!printed.contains("/b.js"), "{printed}");
}
