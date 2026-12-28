// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_testkit::{hs_admin_page, unhex};

use super::*;
use crate::site_editor::tests::{differences, golden_cases};
use crate::tests::{BROWSER, Role, SITE, request};
use crate::widgets::{blocks_screen, classic_screen, widgets};

const CHROME: crate::admin_bar::Browser = crate::admin_bar::Browser {
    user_agent: b"Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36",
    ..BROWSER
};

/// The page PHP prints with two sidebars registered and its refusals of the
/// roles that may not edit the theme.
#[test]
fn the_pages_are_php_s() {
    let mut failures = Vec::new();
    let cases = golden_cases(include_str!("../../../tests/golden/block-widgets.tsv"));
    for case in &cases {
        let query = if case.0 == "widgets-access" {
            "?widgets-access=on"
        } else {
            ""
        };
        let role = match case.0 {
            "widgets-editor" => "e5pkwidgets:editor",
            "widgets-subscriber" => "e5pkwidgets:subscriber",
            _ => "e5pkwidgets:administrator",
        };
        let browser = if case.0 == "widgets-chrome" {
            &CHROME
        } else {
            &BROWSER
        };
        let site = Role(role);
        let uri = format!("/hs-admin/widgets{query}");
        let canonical = format!("{SITE}{uri}");
        let request = request(&canonical, &uri, browser);
        assert!(!classic_screen(&site));
        if let [("refused", php)] = case.1[..] {
            assert!(!blocks_screen(&site));
            let php = String::from_utf8(unhex(php)).unwrap();
            let (status, php) = php.split_once('\t').unwrap();
            assert_eq!(status, "403");
            let Some(Answer::Denied(message)) = widgets(&site, "", &request) else {
                panic!("{role} is not refused");
            };
            assert!(
                hs_admin_page(php)
                    .contains(&format!("<div class=\"wp-die-message\">{message}</div>"))
            );
            continue;
        }
        assert!(blocks_screen(&site));
        let Answer::Page(page) = block_widgets(&site, &Value::Null, &request) else {
            panic!("{} has no page", case.0);
        };
        let marker = "wp.editWidgets.initialize( \"widgets-editor\", ";
        let settings = settings(&site);
        let printed = (marker, &settings);
        failures.extend(differences(case, &site, &page, printed, &preload_paths()));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(cases.len(), 5);
}
