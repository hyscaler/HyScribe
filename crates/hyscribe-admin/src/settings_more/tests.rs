// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_testkit::{hs_admin_page, unhex};

use super::*;
use crate::tests::{BROWSER, Role, SITE, first_difference, request};

/// Every page of `reference/settings-more/golden.sh`, the Privacy Policy
/// Guide's included, today's date the test site's.
#[test]
fn pages_are_php_s() {
    let golden = include_str!("../../tests/golden/settings-more.tsv");
    let now = 1_794_500_000;
    let (mut failures, mut pages) = (Vec::new(), 0);
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let role: &'static str = match f[0] {
            "default" => Box::leak(f[2].to_string().into_boxed_str()),
            variant => Box::leak(format!("{variant}:{}", f[2]).into_boxed_str()),
        };
        let file = f[1].replace(".php", "");
        let path = format!("/hs-admin/{file}");
        let screen = match file.as_str() {
            "options-discussion" => discussion,
            "options-media" => media,
            "options-permalink" => permalink,
            "options-privacy" => privacy,
            _ => policy_guide,
        };
        let canonical = format!("{SITE}{path}");
        let ours = screen(&Role(role), &request(&canonical, &path, &BROWSER));
        let recorded = String::from_utf8(unhex(f[3])).unwrap();
        let Answer::Page(ours) = ours else {
            let refusal = "Sorry, you are not allowed to access this page.";
            assert!(recorded.starts_with("403\t") && recorded.contains(refusal));
            continue;
        };
        let php = hs_admin_page(&recorded)
            .replace("%ymd%", &format_unix("Y/m/d", now, Zone::Utc))
            .replace("%ym%", &format_unix("Y/m", now, Zone::Utc));
        pages += 1;
        if ours != php {
            failures.push(format!("{role} {file}: {}", first_difference(&php, &ours)));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(pages, 22);
}

/// The guide is not a settings screen: PHP's `privacy-policy-guide.php`
/// does not include `options-head.php`, so a kept settings notice stays
/// for the screen it belongs to.
#[test]
fn the_guide_shows_no_settings_notice() {
    let site = Role("o5saved:administrator");
    let path = "/hs-admin/options-privacy?tab=policyguide&settings-updated=true";
    let canonical = format!("{SITE}{path}");
    let request = request(&canonical, path, &BROWSER);
    let notice = "id='setting-error-";
    let Answer::Page(privacy) = privacy(&site, &request) else {
        panic!("no privacy page");
    };
    assert!(privacy.contains(notice));
    let Answer::Page(guide) = policy_guide(&site, &request) else {
        panic!("no guide");
    };
    assert!(!guide.contains(notice));
}
