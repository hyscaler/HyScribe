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
        let mut assets = Assets::new(f[0] == "1");
        for handle in f[1].split(',').filter(|h| !h.is_empty()) {
            assets.enqueue_style(handle);
        }
        for handle in f[2].split(',').filter(|h| !h.is_empty()) {
            assets.enqueue_script(handle);
        }
        let mut out = assets.print_admin_styles(&Oracle::default());
        out.extend(assets.print_head_scripts(&Oracle::default()));
        out.extend_from_slice(b"<!-- footer -->\n");
        out.extend(assets.print_footer_scripts(&Oracle::default()));
        let ours = placeholders(&String::from_utf8(out).unwrap());
        let php = String::from_utf8(unhex(f[3])).unwrap();
        if ours != php {
            let difference = first_difference(&php, &ours);
            failures.push(format!("{} {} {}{difference}", f[0], f[1], f[2]));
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

/// With `can_compress_scripts` at 1 the loaders are asked for `c=1`, as
/// PHP's dashboard asks for them (`page-1` of
/// `crates/hyscribe-http/tests/golden/compression-test.tsv`).
#[test]
fn compressed_scripts_ask_the_loaders_for_c_1() {
    let golden = include_str!("../../tests/golden/assets.tsv");
    let print = |f: &[&str], site: &Oracle| {
        let mut assets = Assets::new(f[0] == "1");
        for handle in f[1].split(',').filter(|h| !h.is_empty()) {
            assets.enqueue_style(handle);
        }
        for handle in f[2].split(',').filter(|h| !h.is_empty()) {
            assets.enqueue_script(handle);
        }
        let mut out = assets.print_admin_styles(site);
        out.extend(assets.print_head_scripts(site));
        out.extend(assets.print_footer_scripts(site));
        String::from_utf8(out).unwrap()
    };
    let both = golden
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .find(|f| {
            let plain = print(f, &Oracle::default());
            plain.contains("load-styles.php?c=0") && plain.contains("load-scripts.php?c=0")
        })
        .unwrap();
    let compress = Oracle {
        compress: true,
        ..Oracle::default()
    };
    let plain = print(&both, &Oracle::default());
    assert_eq!(print(&both, &compress), plain.replace("?c=0", "?c=1"));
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
    let mut assets = Assets::new(false);
    assets.set_style_data("added", "after", Value::Null);
    assets.set_script_data("script", "data", Value::Null);
    assert!(assets.styles.item("added").is_some());
    assert!(assets.styles.item("other").is_none());
    assert!(assets.scripts.item("script").is_none());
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
        let mut assets = Assets::new(false);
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
    let mut assets = Assets::default();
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
    let mut assets = Assets::new(false);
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

/// An extension's helpers over the screen's queues (SDK 0.8): `jquery`'s
/// data goes to `jquery-core`, localizing twice keeps the first data first,
/// an unregistered script is refused, a registered handle of the request is
/// deregistered and core's stays, a style is dequeued, and a status that
/// WordPress has none for answers nothing.
#[test]
fn helpers_answer_over_the_screen_s_queues() {
    let mut assets = Assets::new(false);
    assert!(!assets.localize_script("unregistered", "o", &[]));
    assert!(assets.localize_script("jquery", "first", &[]));
    assert!(assets.localize_script("jquery", "second", &[]));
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
    assets
        .scripts
        .all_deps(&["jquery".to_string()], false, None);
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
    let mut assets = Assets::new(false);
    assets.register_script("dep", "d.js", &[], "1");
    assets.register_script("top", "t.js", &["dep".to_string()], "1");
    assets.enqueue_script("top");
    assert_eq!(assets.is(true, "top", "enqueued"), Some(true));
    assert_eq!(assets.is(true, "dep", "enqueued"), Some(true));
    assert_eq!(assets.is(true, "absent", "enqueued"), Some(false));
    assert_eq!(assets.is(true, "absent", "queue"), Some(false));
    assets.scripts.all_deps(&["top".to_string()], false, None);
    assert_eq!(assets.is(true, "dep", "to_do"), Some(true));
    assert_eq!(assets.is(true, "absent", "to_do"), Some(false));
    assets.scripts_done(&["top".to_string()]);
    assert_eq!(assets.is(true, "top", "done"), Some(true));
    assert_eq!(assets.is(true, "absent", "done"), Some(false));
}
