// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_testkit::{hs_admin_page, unhex};

use super::*;
use crate::tests::{BROWSER, Role, SITE, first_difference, options, request};

pub(crate) const GOLDEN: &str = include_str!("../../tests/golden/appearance.tsv");

/// The rows of `reference/appearance/golden.sh` for `file`: the test site,
/// and the page or `None` for a refusal.
pub(crate) fn rows(file: &str) -> Vec<(Role, Option<String>)> {
    GOLDEN
        .lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.split('\t').collect();
            (f[1] == file).then(|| {
                let role: &'static str = match f[0] {
                    "default" => Box::leak(f[2].to_string().into_boxed_str()),
                    variant => Box::leak(format!("{variant}:{}", f[2]).into_boxed_str()),
                };
                let recorded = String::from_utf8(unhex(f[3])).unwrap();
                let page = if let Some(refusal) = recorded.strip_prefix("403\t") {
                    assert!(refusal.contains("Sorry, you are not allowed to access this page."));
                    None
                } else {
                    Some(hs_admin_page(&recorded))
                };
                (Role(role), page)
            })
        })
        .collect()
}

/// `ours` against the recorded page, or the refusal.
pub(crate) fn check(role: &Role, ours: Answer, php: Option<&String>) -> Option<String> {
    match (ours, php) {
        (Answer::Page(ours), Some(php)) if &ours == php => None,
        (Answer::Page(ours), Some(php)) => {
            Some(format!("{}: {}", role.0, first_difference(php, &ours)))
        }
        (Answer::Denied("Sorry, you are not allowed to access this page."), None) => None,
        _ => Some(format!("{}: not the recorded answer", role.0)),
    }
}

/// `page` with links that approve no package, as PHP's links have none.
fn unapproving(page: &str) -> String {
    ["&amp;", "&#038;", "&"]
        .iter()
        .fold(page.to_string(), |page, and| {
            page.replace(&format!("{and}package=0a1b"), "")
        })
}

#[test]
fn themes_are_php_s() {
    let message = auto_update_message(&options()["cron"], 1_794_500_000);
    let mut failures = Vec::new();
    let rows = rows("themes.php");
    for (role, php) in &rows {
        let php = php
            .as_ref()
            .map(|php| php.replace("%auto-update%", &message));
        let (path, asked) = match role.variant() {
            "g9broken" => ("/hs-admin/themes?broken=1", Notice::Broken),
            "a5activated" => ("/hs-admin/themes?activated=true", Notice::Activated),
            "a5previewed" => (
                "/hs-admin/themes?activated=true&previewed=true",
                Notice::Previewed,
            ),
            _ => ("/hs-admin/themes", Notice::None),
        };
        // `activated` is a removable query argument, `previewed` is not.
        let canonical = match asked {
            Notice::Activated => format!("{SITE}/hs-admin/themes"),
            Notice::Previewed => format!("{SITE}/hs-admin/themes?previewed=true"),
            _ => format!("{SITE}{path}"),
        };
        let ours = match themes(role, &request(&canonical, path, &BROWSER), asked) {
            Answer::Page(page) => Answer::Page(unapproving(&page)),
            other => other,
        };
        failures.extend(check(role, ours, php.as_ref()));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(rows.len(), 28);
}

/// An active installed theme whose grants wait for approval is shown as
/// PHP shows it active, with a notice of what activating it again allows,
/// which PHP, approving nothing, has not.
#[test]
fn an_unapproved_theme_waits_on_the_themes_screen() {
    let rows = rows("themes.php");
    let php = rows.iter().find(|(role, _)| role.variant() == "x36child");
    let php = php.and_then(|(_, php)| php.as_ref()).unwrap();
    let path = "/hs-admin/themes";
    let canonical = format!("{SITE}{path}");
    let role = Role("x36wait:administrator");
    let Answer::Page(ours) = themes(&role, &request(&canonical, path, &BROWSER), Notice::None)
    else {
        panic!("no page");
    };
    let notice = "<div class=\"hyscribe-grants notice notice-warning notice-alt inline\"><p><strong>The theme HyScribe Classic Fixture Child asks for more than was approved, and does not run until it is approved: the site is served with Twenty Twenty-Five.</strong> Activating it again approves it to:</p><ul class=\"ul-disc\"><li>Options: <code>theme_mods_hyscribe-classic-fixture-child</code></li></ul><p><a class=\"button\" href=\"http://127.0.0.1:8081/hs-admin/themes?action=activate&amp;stylesheet=hyscribe-classic-fixture-child&amp;_wpnonce=";
    let at = ours.find(notice).expect("the notice");
    let (before, from) = ours.split_at(at);
    let end = from.find("</div>").unwrap() + 6;
    let (shown, after) = from.split_at(end);
    // It approves the manifest shown, by its hash.
    assert!(shown.ends_with(
        "&amp;package=0a1b\">Activate HyScribe Classic Fixture Child again</a></p></div>"
    ));
    let message = auto_update_message(&options()["cron"], 1_794_500_000);
    let php = php.replace("%auto-update%", &message);
    let without = unapproving(&format!("{before}{after}"));
    assert_eq!(check(&role, Answer::Page(without), Some(&php)), None);
}

/// An installed theme that is not active and not approved says where its
/// package came from and what activating it allows, before it is activated.
#[test]
fn an_unapproved_theme_says_what_activating_it_allows() {
    let path = "/hs-admin/themes";
    let canonical = format!("{SITE}{path}");
    let role = Role("x36pending:administrator");
    let Answer::Page(ours) = themes(&role, &request(&canonical, path, &BROWSER), Notice::None)
    else {
        panic!("no page");
    };
    // Only what is installed and not decided is approved by its link.
    assert!(ours.contains("stylesheet=hyscribe-classic-fixture&amp;_wpnonce="));
    let approving = ours.split("action=activate").filter(|link| {
        let link = link.split('"').next().unwrap_or_default();
        link.contains("&amp;package=0a1b")
    });
    assert_eq!(approving.count(), 2);
    for name in [
        "HyScribe <em>Classic</em> Fixture",
        "HyScribe Classic Fixture Child",
    ] {
        let notice = format!(
            "<div class=\"hyscribe-grants notice notice-warning notice-alt inline\"><p>Unsigned package, installed from a local file by the server&#8217;s operator.</p><p><strong>Activating the theme {name} allows it:</strong></p><ul class=\"ul-disc\"><li>Options: <code>theme_mods_hyscribe-classic-fixture-child</code></li></ul></div>"
        );
        assert_eq!(ours.matches(&notice).count(), 1, "{name}");
    }
    // An approved theme says nothing.
    let role = Role("x36child:administrator");
    let Answer::Page(page) = themes(&role, &request(&canonical, path, &BROWSER), Notice::None)
    else {
        panic!("no page");
    };
    assert!(!page.contains("Activating the theme"));
}

/// A theme with a permission undecided links to its permissions screen, the
/// active one and one that is not.
#[test]
fn a_theme_with_a_permission_undecided_links_to_its_screen() {
    let path = "/hs-admin/themes";
    let canonical = format!("{SITE}{path}");
    let role = Role("x36decided:administrator");
    let Answer::Page(ours) = themes(&role, &request(&canonical, path, &BROWSER), Notice::None)
    else {
        panic!("no page");
    };
    assert!(!ours.contains("package="));
    for (slug, label) in [
        ("hyscribe-classic-fixture-child", "Decide its permissions"),
        ("hyscribe-classic-fixture", "Review its permissions"),
    ] {
        let link =
            format!("<a href=\"{SITE}/hs-admin/theme-permissions?theme={slug}\">{label}</a>");
        assert_eq!(ours.matches(&link).count(), 1, "{link}\n{ours}");
    }
}

/// The dashboard with an active theme or parent the site does not have.
#[test]
fn the_dashboard_of_a_missing_theme_is_php_s() {
    let mut failures = Vec::new();
    let rows = rows("index.php");
    let canonical = format!("{SITE}/hs-admin/index");
    let request = request(&canonical, "/hs-admin/index", &BROWSER);
    for (role, php) in &rows {
        let php = php.as_ref().map(|php| php.replace("%auto-draft%", "4"));
        let ours = Answer::from_page(crate::dashboard::dashboard(role, &request));
        failures.extend(check(role, ours, php.as_ref()));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(rows.len(), 17);
}

/// The Tools screen's frame with a missing child or parent of the bundled
/// theme: Design and the variations' fonts, or the block theme's frame.
#[test]
fn tools_of_a_missing_child_or_parent_are_php_s() {
    let mut failures = Vec::new();
    let rows = rows("tools.php");
    let canonical = format!("{SITE}/hs-admin/tools");
    let request = request(&canonical, "/hs-admin/tools", &BROWSER);
    for (role, php) in &rows {
        let ours = Answer::from_page(crate::tools::tools(role, &request));
        failures.extend(check(role, ours, php.as_ref()));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(rows.len(), 4);
}

/// The message PHP made at the time it recorded, and the other schedules.
#[test]
fn the_automatic_update_message_is_php_s() {
    let line = GOLDEN.lines().last().unwrap();
    let f: Vec<&str> = line.split('\t').collect();
    assert_eq!(f[0], "auto-update");
    let now = f[1].parse().unwrap();
    assert_eq!(auto_update_message(&options()["cron"], now), f[2]);
    assert_eq!(
        auto_update_message(b"a:1:{s:7:\"version\";i:2;}", now),
        "Automatic update not scheduled. There may be a problem with WP-Cron."
    );
    let cron = "a:2:{s:10:\"1794600000\";a:1:{s:16:\"wp_version_check\";a:1:{s:32:\"40cd750bba9870f18aada2478b24840a\";a:0:{}}}s:7:\"version\";i:2;}";
    assert_eq!(
        auto_update_message(cron.as_bytes(), 1_794_500_000),
        "Automatic update scheduled in 1 day."
    );
    assert_eq!(
        auto_update_message(cron.as_bytes(), 1_794_600_000),
        "Automatic update scheduled in 1 second."
    );
    assert_eq!(
        auto_update_message(cron.replace("40cd", "50cd").as_bytes(), now),
        "Automatic update not scheduled. There may be a problem with WP-Cron."
    );
    assert_eq!(
        auto_update_message(b"", now),
        "Automatic update not scheduled. There may be a problem with WP-Cron."
    );
}

/// A child theme whose parent is not installed is not listed, as
/// `wp_get_themes()` leaves out a broken theme.
#[test]
fn a_child_without_its_parent_is_not_listed() {
    let orphan = InstalledTheme {
        slug: "orphan".into(),
        style: b"/*\nTheme Name: Orphan\nTemplate: gone\n*/".to_vec(),
        screenshot: None,
        package: crate::plugins::Plugin::default(),
    };
    assert!(listed_installed(std::slice::from_ref(&orphan)).is_empty());
}

/// With the browser switch on, an installed theme's details carry the link
/// that deletes it, with its own nonce; a theme built into the binary, a
/// site without the switch and a user who may not delete carry none.
#[test]
fn an_installed_theme_carries_its_delete_link_with_the_switch() {
    let path = "/hs-admin/themes";
    let canonical = format!("{SITE}{path}");
    let page = |role: &'static str| {
        let answer = themes(
            &Role(role),
            &request(&canonical, path, &BROWSER),
            Notice::None,
        );
        let Answer::Page(page) = answer else {
            panic!("no page");
        };
        page
    };
    let on = page("x30themes:administrator");
    let link = "\"delete\":\"http://127.0.0.1:8081/hs-admin/themes?action=delete&amp;stylesheet=hyscribe-classic-fixture&amp;_wpnonce=%nonce:delete-theme_hyscribe-classic-fixture%\",";
    assert!(on.contains(link), "{on}");
    assert!(on.contains("\"id\":\"twentytwentyfive\""));
    let built_in = on.split("\"id\":\"twentytwentyfive\"").nth(1).unwrap();
    let built_in = built_in.split("\"id\":").next().unwrap();
    assert!(built_in.contains("\"delete\":null,"), "{built_in}");
    // The form that updates one, where PHP links to Add Themes.
    let update = "\t</h1>\n\t<a href=\"http://127.0.0.1:8081/hs-admin/update?action=upgrade-theme&#038;_wpnonce=%nonce:upgrade-theme%\" class=\"page-title-action\">Update Theme</a>\n";
    assert!(on.contains(update), "{on}");
    // Not offered without the switch.
    let off = page("x36child:administrator");
    assert!(!off.contains("action=delete") && !off.contains("upgrade-theme"));
    // Nor without a theme that was installed.
    let none = page("x30on:administrator");
    assert!(!none.contains("upgrade-theme"), "{none}");
}

/// `deleted` and `delete-active-child` have PHP's notices, after the
/// activation's.
#[test]
fn the_delete_notices_are_php_s() {
    let path = "/hs-admin/themes";
    let canonical = format!("{SITE}{path}");
    let notice = |asked| {
        let site = Role("x36child:administrator");
        let Answer::Page(page) = themes(&site, &request(&canonical, path, &BROWSER), asked) else {
            panic!("no page");
        };
        page
    };
    let deleted = notice(Notice::Deleted);
    assert!(deleted.contains(
        "<div class=\"notice is-dismissible updated\" id=\"message3\"><p>Theme deleted.</p></div>"
    ));
    let child = notice(Notice::ActiveChild);
    assert!(child.contains(
        "<div class=\"notice error\" id=\"message4\"><p>You cannot delete a theme while it has an active child theme.</p></div>"
    ));
    assert!(!child.contains("Theme deleted."));
}

#[test]
fn a_package_with_an_embedded_parent_shows_its_name() {
    let child = InstalledTheme {
        slug: "local-child".into(),
        style: b"Theme Name: Local\nTemplate: twentytwentyfive".to_vec(),
        screenshot: None,
        package: crate::plugins::Plugin::default(),
    };
    let listed = listed_installed(std::slice::from_ref(&child));
    assert_eq!(listed[0].parent.as_deref(), Some("Twenty Twenty-Five"));
    assert!(listed[0].block);
}

/// The grid is rebuilt from _wpThemeSettings. Both it and the details
/// dialog must leave out the same links as the server's grid.
#[test]
fn live_preview_needs_a_link() {
    assert_eq!(customize_link(b"javascript:alert(1)"), None);
    let path = "/hs-admin/themes";
    let canonical = format!("{SITE}{path}");
    for (variant, active) in [
        ("x36:administrator", "twentytwentyfive"),
        ("x36active:administrator", "hyscribe-classic-fixture"),
        ("x36child:administrator", "hyscribe-classic-fixture-child"),
        ("e5pkchild:administrator", "hs-json-child"),
    ] {
        let role = Role(variant);
        let Answer::Page(page) = themes(&role, &request(&canonical, path, &BROWSER), Notice::None)
        else {
            panic!("{variant}");
        };
        let settings = page.split_once("var _wpThemeSettings = ").unwrap().1;
        let settings = settings.split_once(";\n").unwrap().0;
        let settings = hyscribe_phpser::json_decode(settings.as_bytes()).unwrap();
        let listed = settings.get_str("themes").unwrap().as_array().unwrap();
        let grid = page.split_once("id=\"tmpl-theme\"").unwrap().0;
        let mut previews = 0;
        let mut omitted = 0;
        for (_, entry) in listed {
            let slug = entry.get_str("id").unwrap().as_bytes().unwrap();
            let slug = std::str::from_utf8(slug).unwrap();
            let url = entry.get_path(&["actions", "customize"]).unwrap();
            if slug == active {
                let file = if slug == "twentytwentyfive" {
                    "site-editor?return="
                } else {
                    "customize?theme="
                };
                assert!(
                    std::str::from_utf8(url.as_bytes().unwrap())
                        .unwrap()
                        .contains(file)
                );
            } else if entry.get_str("blockTheme") == Some(&Value::Bool(true)) {
                let url = std::str::from_utf8(url.as_bytes().unwrap()).unwrap();
                assert_eq!(
                    url,
                    format!(
                        "{SITE}/hs-admin/site-editor?wp_theme_preview={slug}&#038;return=%2Fhs-admin%2Fthemes"
                    )
                );
                assert!(grid.contains(&format!("href=\"{url}\"")));
                previews += 1;
            } else {
                assert_eq!(url, &Value::Null, "{variant} {slug}");
                omitted += 1;
            }
        }
        assert!(omitted > 0 && previews > 0);
        assert_eq!(grid.matches(">Live Preview</a>").count(), previews);
        assert!(!grid.contains("href=\"\"\n\t\t\t\t\taria-label=\"Live Preview"));
        for template in ["tmpl-theme", "tmpl-theme-single"] {
            let body = page.split_once(&format!("id=\"{template}\"")).unwrap().1;
            let body = body.split_once("</script>").unwrap().0;
            let (before, after) = body.split_once(">Live Preview</a>").unwrap();
            assert!(
                before
                    .rsplit_once("<#")
                    .unwrap()
                    .1
                    .starts_with(" if ( data.actions.customize ) { #>")
            );
            assert!(after.trim_start().starts_with("<# } #>"));
        }
    }
}
