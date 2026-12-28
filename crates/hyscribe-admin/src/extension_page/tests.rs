// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_testkit::{hs_admin_page, unhex};

use super::*;
use crate::menu::{Look, admin_menu, plugin_page_hook};
use crate::tests::{BROWSER, Role, SITE, first_difference, request};

/// What a page's callback answers.
type Printed = Result<Vec<u8>, String>;

/// `reference/plugins/golden.sh`'s views of the test extension's pages.
const GOLDEN: &str = include_str!("../../../hyscribe-http/tests/golden/extension-admin.tsv");

const SUBMIT: &str = "<p class=\"submit\"><input type=\"submit\" name=\"submit\" id=\"submit\" class=\"button button-primary\" value=\"Save Changes\"  /></p>";

/// What the test extension's page `slug` prints on the page `uri` asked.
fn printed(site: &Role, slug: &str, uri: &str) -> String {
    match slug {
        "hyscribe-test-top" => format!(
            "<div class=\"wrap\"><h1>HyScribe Test</h1><p id=\"ext-top\">ext-top</p>{}</div>",
            wp_nonce_field(site, "hyscribe_test-options", "_wpnonce", uri)
        ),
        "hyscribe-test-sub" => {
            "<div class=\"wrap\"><h1>HyScribe Test Tools</h1><p id=\"ext-sub\">ext-sub</p></div>"
                .into()
        }
        "hyscribe-test-admin" => {
            "<div class=\"wrap\"><h1>HyScribe Test Admin</h1><p id=\"ext-admin\">true</p></div>"
                .into()
        }
        _ => format!(
            "<div class=\"wrap\"><h1>HyScribe Test Settings</h1><form action=\"options.php\" method=\"post\">{}\
             <h2 id=\"wp-settings-section-hyscribe_test_main-1\">Main</h2>\n<p id=\"ext-section\">ext-section</p>\
             <table class=\"form-table\" role=\"presentation\"><tr><th scope=\"row\"><label for=\"ext_title\">Title</label></th>\
             <td><input name=\"ext_title\" type=\"text\" id=\"ext_title\" value=\"Hello World\" class=\"regular-text\" /></td></tr></table>\
             <table class=\"form-table\" role=\"presentation\"><tr class=\"ext-row\"><th scope=\"row\">More</th>\
             <td><span id=\"ext-more\">ext-more</span></td></tr></table>\
             <h2 id=\"wp-settings-section-hyscribe_test_empty-2\">Empty</h2>\n{SUBMIT}</form></div>",
            settings_fields(site, "hyscribe_test", uri)
        ),
    }
}

/// Each recorded view of the test extension's pages: PHP's page for one
/// who may reach it, with the extension's output where its callback
/// prints, the refusal for one who may not, and no hook for one who
/// reaches a top level page under another menu without its capability.
#[test]
fn extension_pages_are_php_s() {
    let mut failures = Vec::new();
    // The admin hooks' views (SDK 0.8) are `hyscribe-http`'s to replay.
    for line in GOLDEN.lines().filter(|line| line.starts_with("x14page\t")) {
        let [variant, path, role, status, page] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        // A page asked under another menu (404) and one under a post type's
        // menu are `hyscribe-http`'s to replay.
        if status == "404" || path.contains("&post_type=") {
            continue;
        }
        let site = Role(Box::leak(format!("{variant}:{role}").into_boxed_str()));
        let (file, query) = path.split_once('?').unwrap();
        let slug = query.strip_prefix("page=").unwrap();
        let uri = format!("/hs-admin/{}?{query}", file.trim_end_matches(".php"));
        let canonical = format!("{SITE}{uri}");
        let request = request(&canonical, &uri, &BROWSER);
        let screen = Screen {
            pagenow: file,
            typenow: "",
            taxonomy: "",
            parent_file: None,
            submenu_file: None,
            plugin_page: Some(slug),
        };
        let reached = admin_menu(&site, &screen, Look::Block, "").is_some();
        assert_eq!(reached, status != "403", "{role} {path}");
        let hook = plugin_page_hook(&site, file, slug);
        assert_eq!(hook.is_some(), status == "200", "{role} {path}");
        let Some(hook) = hook else {
            continue;
        };
        let title = match slug {
            "hyscribe-test-top" => "HyScribe Test",
            "hyscribe-test-sub" => "HyScribe Test Tools",
            "hyscribe-test-admin" => "HyScribe Test Admin",
            _ => "HyScribe Test Settings",
        };
        let printed = printed(&site, slug, &uri);
        let callback = || Ok(printed.clone().into_bytes());
        let titles = (title, "", &callback as &dyn Fn() -> Printed);
        let ours =
            extension_page(&site, (file, "", slug, &hook), titles, (&[], ""), &request).unwrap();
        let php = hs_admin_page(&String::from_utf8(unhex(page)).unwrap());
        if ours != php {
            failures.push(format!("{role} {path}: {}", first_difference(&php, &ours)));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The Help tabs and sidebar the extension's load action sets (SDK 0.10),
/// in the order and markup PHP's `WP_Screen` prints them.
#[test]
fn extension_help_is_php_s() {
    let tabs = [
        ("extoverview", "Stripped id", "<p>Stripped</p>"),
        ("ext-early", "Early", "<p>Early</p>"),
        ("ext-overview", "Overview", "<p>Second overview</p>"),
        ("ext-late", "Late <b>Tab</b>", "<p>Late</p>"),
        ("ext-same", "Same priority", "<p>Same</p>"),
    ]
    .map(|(id, title, content)| crate::page::HelpTab { id, title, content });
    let sidebar = "<p><strong>For more information:</strong></p><p>Ext sidebar</p>";
    let mut seen = 0;
    for line in GOLDEN.lines().filter(|line| line.starts_with("x49help\t")) {
        let [variant, path, role, status, page] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        assert_eq!(status, "200");
        let site = Role(Box::leak(format!("{variant}:{role}").into_boxed_str()));
        let (file, query) = path.split_once('?').unwrap();
        let slug = query.strip_prefix("page=").unwrap();
        let uri = format!("/hs-admin/{}?{query}", file.trim_end_matches(".php"));
        let canonical = format!("{SITE}{uri}");
        let request = request(&canonical, &uri, &BROWSER);
        let hook = plugin_page_hook(&site, file, slug).unwrap();
        let printed = printed(&site, slug, &uri);
        let callback = || Ok(printed.clone().into_bytes());
        let titles = ("HyScribe Test", "", &callback as &dyn Fn() -> Printed);
        let ours = extension_page(
            &site,
            (file, "", slug, &hook),
            titles,
            (&tabs, sidebar),
            &request,
        );
        let php = hs_admin_page(&String::from_utf8(unhex(page)).unwrap());
        // The panel and its link; the admin hooks' footer is `hyscribe-http`'s to replay.
        let panel = |page: &str| {
            let from = page.find("<div id=\"screen-meta\"").unwrap();
            let to = page.find("<div class=\"wrap\">").unwrap();
            page.get(from..to).unwrap().to_string()
        };
        let (php, ours) = (panel(&php), panel(&ours.unwrap()));
        assert!(ours == php, "{role}: {}", first_difference(&php, &ours));
        seen += 1;
    }
    assert_eq!(seen, 2);
}

/// A callback that failed ends the page with its message, with no footer
/// after it.
#[test]
fn a_failed_callback_ends_the_page_with_its_message() {
    let site = Role("x14page:administrator");
    let uri = "/hs-admin/admin?page=hyscribe-test-top";
    let canonical = format!("{SITE}{uri}");
    let request = request(&canonical, uri, &BROWSER);
    let hook = plugin_page_hook(&site, "admin.php", "hyscribe-test-top").unwrap();
    let at = ("admin.php", "", "hyscribe-test-top", hook.as_str());
    let shown = |printed: Printed| {
        let callback = || printed.clone();
        let titles = ("HyScribe Test", "", &callback as &dyn Fn() -> Printed);
        extension_page(&site, at, titles, (&[], ""), &request).unwrap()
    };
    let failed = shown(Err("<p>Failed.</p>".into()));
    let end = "\t<div class=\"wp-die-message\"><p>Failed.</p></div></body>\n</html>\n\t";
    assert!(failed.ends_with(end), "{failed}");
    assert!(!failed.contains("id=\"wpfooter\""));
    assert!(shown(Ok(Vec::new())).contains("id=\"wpfooter\""));
}
