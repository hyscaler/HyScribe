// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_testkit::hs_admin_page;

use super::*;
use crate::about::tests::rows;
use crate::tests::{BROWSER, Role, SITE, first_difference, request};

/// The screen a recorded file is.
fn boot_of(screen: &str) -> Option<Boot> {
    match screen {
        "font-library" => Some(Boot::FontLibrary),
        "options-connectors" => Some(Boot::Connectors),
        _ => None,
    }
}

/// The preloads a recorded page carries, as the memo `preloaded()` gives.
fn recorded_preloads(page: &str) -> Value {
    let (_, rest) = page.split_once("createPreloadingMiddleware( ").unwrap();
    let (json, _) = rest.split_once(" ) );\n").unwrap();
    json_decode(json.as_bytes()).unwrap()
}

/// `page` without what hs-admin adds to PHP's boot screen (ADR 0008): the
/// wording of the title the module sets, which ends in HyScribe, and on
/// Connectors the style that leaves providers named in plain text. Each is
/// there once, and only where it belongs.
fn without_look(page: &str, screen: Boot) -> String {
    let handle = format!("{}-wp-admin-prerequisites", screen.slug());
    let json = look::script_translations(look::BOOT).unwrap();
    assert!(json.contains("\\u2014 HyScribe"));
    let call = locale_data_call(&json);
    let title = format!(
        "<script id=\"{handle}-js-before\">\n{call}\n//# sourceURL={handle}-js-before\n</script>\n"
    );
    assert_eq!(page.matches(&title).count(), 1);
    let style = look::CONNECTORS_STYLE;
    assert_eq!(
        page.matches(style).count(),
        usize::from(screen == Boot::Connectors)
    );
    page.replace(&title, "").replace(style, "")
}

/// The Font Library and Connectors as the administrator sees them.
#[test]
fn the_boot_screens_are_php_s() {
    let mut seen = 0;
    for (role, file, status, php) in rows() {
        let screen = file.trim_end_matches(".php");
        let Some(boot) = boot_of(screen).filter(|_| status == 200) else {
            continue;
        };
        seen += 1;
        let path = format!("/hs-admin/{screen}");
        let canonical = format!("{SITE}{path}");
        let preloads = recorded_preloads(&php);
        let ours = boot_page(
            &Role(role),
            boot,
            &preloads,
            &request(&canonical, &path, &BROWSER),
        )
        .unwrap();
        let ours = without_look(&ours, boot);
        let php = hs_admin_page(&php);
        assert!(ours == php, "{file}{}", first_difference(&php, &ours));
    }
    assert_eq!(seen, 2);
}

/// Other users are turned away by the menu.
#[test]
fn the_boot_screens_turn_users_away() {
    for (role, file, status, _) in rows() {
        let screen = file.trim_end_matches(".php");
        let Some(boot) = boot_of(screen).filter(|_| status == 403) else {
            continue;
        };
        let path = format!("/hs-admin/{screen}");
        let canonical = format!("{SITE}{path}");
        let page = boot_page(
            &Role(role),
            boot,
            &Value::Null,
            &request(&canonical, &path, &BROWSER),
        );
        assert!(page.is_none(), "{role} {file}");
    }
}

#[test]
fn the_boot_screens_preload_their_paths() {
    let fonts = preload_paths(Boot::FontLibrary, true);
    assert_eq!(fonts.len(), 2);
    assert_eq!(fonts[1], ("OPTIONS", "/wp/v2/settings".to_string()));
    let without = preload_paths(Boot::Connectors, false);
    assert_eq!(without.len(), 3);
    assert_eq!(without[2], ("GET", "/wp/v2/settings".to_string()));
    let connectors: Vec<String> = preload_paths(Boot::Connectors, true)
        .into_iter()
        .skip(2)
        .map(|(method, path)| format!("{method} {path}"))
        .collect();
    assert_eq!(
        connectors,
        [
            "GET /wp/v2/settings",
            "OPTIONS /wp/v2/plugins",
            "GET /wp/v2/plugins/ai/ai?context=edit",
            "GET /wp/v2/plugins/akismet/akismet?context=edit",
            "GET /wp/v2/plugins/ai-provider-for-anthropic/plugin?context=edit",
            "GET /wp/v2/plugins/ai-provider-for-google/plugin?context=edit",
            "GET /wp/v2/plugins/ai-provider-for-openai/plugin?context=edit",
        ]
    );
}

/// The look names HyScribe in the descriptions of the preloaded `OPTIONS`
/// answer, and nowhere else.
#[test]
fn only_the_options_answers_are_branded() {
    let entry = |text: &str| Value::Array(vec![(Key::Int(0), page_text(text))]);
    let preloads = Value::Array(vec![
        (Key::String(b"/".to_vec()), entry("WordPress")),
        (
            Key::String(b"OPTIONS".to_vec()),
            Value::Array(vec![
                (
                    Key::Int(0),
                    Value::Array(vec![(
                        Key::Int(0),
                        page_text("WordPress core, WordPress.org and WordPress"),
                    )]),
                ),
                (Key::Int(1), Value::Int(3)),
            ]),
        ),
    ]);
    let shown = String::from_utf8(json_encode(&preloaded(&preloads)).unwrap()).unwrap();
    assert_eq!(
        shown,
        r#"{"\/":["WordPress"],"OPTIONS":[["HyScribe core, WordPress.org and HyScribe"],3]}"#
    );
    assert_eq!(preloaded(&Value::Null), Value::Null);
}

/// What the Connectors module is told of a connector: whether its plugin is
/// installed and active, and where its key is kept.
#[test]
fn connectors_report_their_plugins_and_keys() {
    let state = |role: &'static str, id: &str| {
        let data = connectors_data(&Role(role));
        let connector = data
            .get_str("connectors")
            .unwrap()
            .get_str(id)
            .unwrap()
            .clone();
        let flag = |value: &Value, key: &str| value.get_str(key).unwrap().clone();
        let plugin = connector.get_str("plugin").unwrap().clone();
        let authentication = connector.get_str("authentication").unwrap().clone();
        (
            flag(&plugin, "isInstalled"),
            flag(&plugin, "isActivated"),
            flag(&authentication, "isConnected"),
            String::from_utf8(flag(&authentication, "keySource").to_php_string()).unwrap(),
        )
    };
    let on = |installed, active, stored: bool, source: &str| {
        (
            Value::Bool(installed),
            Value::Bool(active),
            Value::Bool(stored),
            source.to_string(),
        )
    };
    assert_eq!(
        state("administrator", "akismet"),
        on(true, false, false, "none")
    );
    assert_eq!(
        state("c1on:administrator", "akismet"),
        on(true, true, true, "database")
    );
    assert_eq!(
        state("c1on:administrator", "google"),
        on(false, false, false, "none")
    );
}

/// The screens sit under the menu entries PHP's files name.
#[test]
fn the_boot_screens_have_their_parents() {
    assert_eq!(Boot::FontLibrary.parent_file(), "themes.php");
    assert_eq!(Boot::Connectors.parent_file(), "options-general.php");
}
