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
        let ours = themes(role, &request(&canonical, path, &BROWSER), asked);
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
    assert!(shown.ends_with("\">Activate HyScribe Classic Fixture Child again</a></p></div>"));
    let message = auto_update_message(&options()["cron"], 1_794_500_000);
    let php = php.replace("%auto-update%", &message);
    let without = format!("{before}{after}");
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

/// The grid, its JSON and both templates leave out Live Preview for a theme
/// that has no link, where PHP prints an empty `href`.
#[test]
fn live_preview_needs_a_link() {
    let path = "/hs-admin/themes";
    let canonical = format!("{SITE}{path}");
    let Answer::Page(page) = themes(
        &Role("x36:administrator"),
        &request(&canonical, path, &BROWSER),
        Notice::None,
    ) else {
        panic!("themes");
    };
    let settings = page.split_once("var _wpThemeSettings = ").unwrap().1;
    let settings = settings.split_once(";\n").unwrap().0;
    let settings = hyscribe_phpser::json_decode(settings.as_bytes()).unwrap();
    let listed = settings.get_str("themes").unwrap().as_array().unwrap();
    let omitted = listed
        .iter()
        .filter(|(_, entry)| entry.get_path(&["actions", "customize"]) == Some(&Value::Null))
        .count();
    assert!(omitted > 0);
    let grid = page.split_once("id=\"tmpl-theme\"").unwrap().0;
    assert_eq!(
        grid.matches(">Live Preview</a>").count() + grid.matches(">Customize</a>").count(),
        listed.len() - omitted
    );
    assert!(!grid.contains("href=\"\"\n\t\t\t\t\taria-label=\"Live Preview"));
    for template in ["tmpl-theme", "tmpl-theme-single"] {
        let body = page.split_once(&format!("id=\"{template}\"")).unwrap().1;
        let body = body.split_once("</script>").unwrap().0;
        let (before, after) = body.split_once(">Live Preview</a>").unwrap();
        let guard = before.rsplit_once("<#").unwrap().1;
        assert!(guard.starts_with(" if ( data.actions.customize ) { #>"));
        assert!(after.trim_start().starts_with("<# } #>"));
    }
}
