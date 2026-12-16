// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_testkit::{about_copy, hs_admin_page, unhex};

use super::*;
use crate::tests::{BROWSER, Role, SITE, first_difference, request};

/// The rows of `reference/about/golden.sh`: role, request, status, location
/// and page.
pub(crate) fn rows() -> Vec<(&'static str, String, u16, String)> {
    let golden = include_str!("../../tests/golden/about.tsv");
    golden
        .lines()
        .map(|line| {
            let f: Vec<&str> = line.split('\t').collect();
            let role: &'static str = Box::leak(f[0].to_string().into_boxed_str());
            let page = String::from_utf8(unhex(f[4])).unwrap();
            (role, f[1].to_string(), f[2].parse().unwrap(), page)
        })
        .collect()
}

/// The tab a recorded file is.
fn tab_of(screen: &str) -> Option<Tab> {
    Some(match screen {
        "about" => Tab::About,
        "credits" => Tab::Credits,
        "freedoms" => Tab::Freedoms,
        "privacy" => Tab::Privacy,
        "contribute" => Tab::Contribute,
        _ => return None,
    })
}

/// Every About tab as each role that may see it.
#[test]
fn the_about_screens_are_php_s() {
    let mut failures = Vec::new();
    let mut seen = 0;
    for (role, file, status, php) in rows() {
        let screen = file.split('?').next().unwrap().trim_end_matches(".php");
        let Some(tab) = tab_of(screen).filter(|_| status == 200) else {
            continue;
        };
        seen += 1;
        let path = format!("/hs-admin/{screen}");
        let canonical = format!("{SITE}{path}");
        let ours = about(&Role(role), tab, &request(&canonical, &path, &BROWSER)).unwrap();
        let php = about_copy(&hs_admin_page(&php), tab == Tab::About);
        let php = if tab == Tab::Privacy {
            hyscribe_testkit::privacy_copy(&php, &ours)
        } else {
            php
        };
        if ours != php {
            failures.push(format!("{role} {file}{}", first_difference(&php, &ours)));
        }
    }
    assert_eq!(seen, 13);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// What the tabs no longer say: no release badge, no speed claim, and
/// WordPress's release copy under WordPress's name. Only the Privacy tab
/// breaks that rule: its copy is HyScribe's own, stated here and in
/// `hyscribe_testkit::privacy_copy`.
#[test]
fn the_about_screens_keep_wordpress_s_copy_as_its_own() {
    let path = "/hs-admin/about";
    let canonical = format!("{SITE}{path}");
    let page = |tab| {
        about(
            &Role("administrator"),
            tab,
            &request(&canonical, path, &BROWSER),
        )
        .unwrap()
    };
    let main = page(Tab::About);
    assert!(main.contains("<h1>WordPress 7.2</h1>"));
    assert!(main.contains("HyScribe serves WordPress 7.2."));
    assert!(!main.contains("about-release-badge"));
    assert!(!main.contains("faster"));
    for tab in [Tab::Credits, Tab::Freedoms, Tab::Contribute] {
        let page = page(tab);
        let (_, content) = page
            .split_once("<div class=\"wrap about__container\">")
            .unwrap();
        let (content, _) = content.split_once("<!-- wpbody-content -->").unwrap();
        assert!(content.contains("WordPress"), "{tab:?}");
        assert!(!content.contains("HyScribe"), "{tab:?}");
    }
    // The Privacy tab says what this server really sends, not PHP's claim
    // that the site may send data to WordPress.org.
    let privacy = page(Tab::Privacy);
    for said in [
        "HyScribe does not report on your site",
        "sends no list of your plugins and themes",
        "unless the server is set up with HTTP_OUTBOUND=on",
        "can include your site&#8217;s address",
        "by the commands that install and update plugins",
        "unless it is set up with STORAGE=s3 or STORAGE=azure",
        "with STORAGE_PUBLIC_URL set the browsers of your visitors load them",
        "Email leaves through the mail server",
        "loaded from Gravatar by the browser",
    ] {
        assert!(privacy.contains(said), "{said}");
    }
    assert!(!privacy.contains("may send data to WordPress.org"));
    assert!(!privacy.contains("https://wordpress.org/about/"));
}
