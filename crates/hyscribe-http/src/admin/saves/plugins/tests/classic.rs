// SPDX-License-Identifier: AGPL-3.0-or-later

//! The classic editor of the test extension's post types against PHP's, and
//! what its form and Ajax actions answer and write
//! (`reference/classic-editor/golden.sh`).

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::fmt::Write as _;

use axum::http::header;

use super::*;
use crate::admin::media::tests::as_role;
use crate::admin::tests::{SAVES, page_of, session_nonce};

const CASES: &str = include_str!("../../../../../../../reference/classic-editor/cases.list");
const CONTENT: &str = include_str!("../../../../../../../reference/classic-editor/content.sql");
const ROWS: &str = include_str!("../../../../../../../reference/classic-editor/rows.sql");
const ANSWERS: &str = include_str!("../../../../../tests/golden/classic-editor.tsv");
const LEFT: &str = include_str!("../../../../../tests/golden/classic-editor-rows.tsv");

const DESKTOP: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";
const PHONE: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Mobile/15E148 Safari/604.1";

/// The nonces `%nonce:<action>%` of `text` as the session's own.
async fn nonced(site: &Arc<crate::Site>, cookies: &str, text: &str) -> String {
    let mut text = text.to_string();
    let mut found: BTreeMap<String, String> = BTreeMap::new();
    for part in text.split("%nonce:").skip(1) {
        let action = part.split('%').next().unwrap().to_string();
        if let Entry::Vacant(new) = found.entry(action) {
            let nonce = session_nonce(site, cookies, new.key()).await;
            new.insert(nonce);
        }
    }
    for (action, nonce) in found {
        text = text.replace(&format!("%nonce:{action}%"), &nonce);
    }
    text
}

/// `php` with what `ours` has at each `%now%`, where that is short text.
fn timed(php: &str, ours: &str) -> String {
    let mut parts = php.split("%now%");
    let mut out = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let start: String = part.chars().take(12).collect();
        let rest = ours.get(out.len()..).unwrap_or_default();
        let end = rest.find(&start).filter(|end| *end < 24).unwrap_or(0);
        out.push_str(rest.get(..end).unwrap_or_default());
        out.push_str(part);
    }
    out
}

/// `page` as `mask.php` keeps it: the part from the screen options on, and
/// no month chosen where the post is published immediately.
fn kept(page: &str, whole: bool) -> String {
    let (from, to) = (
        page.find("<div id=\"screen-meta\""),
        page.find("<div class=\"clear\"></div></div><!-- wpbody-content -->"),
    );
    let page = match (from, to) {
        (Some(from), Some(to)) if !whole => page.get(from..to).unwrap(),
        _ => page,
    };
    if !page.contains("Publish <b>immediately</b>") {
        return page.to_string();
    }
    let mut out = String::new();
    for part in page.split_inclusive("</option>") {
        if part.contains("data-text=\"") {
            out.push_str(&part.replacen("  selected='selected'", " ", 1));
        } else {
            out.push_str(part);
        }
    }
    out
}

/// Where `php` and `ours` first differ, if they do.
fn difference(php: &str, ours: &str) -> Option<String> {
    let at = php.bytes().zip(ours.bytes()).position(|(a, b)| a != b);
    let at = at.unwrap_or(php.len().min(ours.len()));
    let near = |text: &str| {
        let from = (0..=at.saturating_sub(100))
            .rev()
            .find(|at| text.is_char_boundary(*at));
        let text = text.get(from.unwrap_or(0)..).unwrap_or_default();
        text.chars().take(320).collect::<String>()
    };
    (php != ours).then(|| format!("  php:  {:?}\n  ours: {:?}\n", near(php), near(ours)))
}

/// The cases of `cases.list` that `chosen` takes by name and address, each over
/// the default install, `content.sql`, its options and its SQL. A few that
/// differ end it.
async fn checked(chosen: impl Fn(&str, &str) -> bool) -> usize {
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    let load = async || {
        hyscribe_testkit::writes::load_default_install(&config)
            .await
            .unwrap();
    };
    load().await;
    let writer = Writer::open(&config, hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), writer, dir.path()).await;
    let answers: BTreeMap<&str, Vec<&str>> = ANSWERS
        .lines()
        .map(|line| line.split_once('\t').unwrap())
        .map(|(case, rest)| (case, rest.split('\t').collect()))
        .collect();
    let mut words = Vec::new();
    let mut wrong = String::new();
    let mut seen = 0;
    let mut differing = 0;
    for line in CASES.lines().filter(|line| !line.starts_with('#')) {
        let [case, rest @ ..] = &line.split('\t').collect::<Vec<_>>()[..] else {
            continue;
        };
        if let Some(word) = case.strip_prefix('@') {
            words.push((format!("{{{word}}}"), rest[0]));
            continue;
        }
        let [role, options, setup, method, target, body] = rest else {
            panic!("{line}");
        };
        if !chosen(case, target) {
            continue;
        }
        seen += 1;
        load().await;
        raw_sql(&config, CONTENT).await;
        let mut sql = String::from(
            "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';\n",
        );
        for option in options.split(',') {
            let (name, value) = option.split_once('=').unwrap();
            writeln!(sql, "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('{name}', '{value}', 'auto');").unwrap();
        }
        if *setup != "-" {
            writeln!(sql, "{setup};").unwrap();
        }
        raw_sql(&config, &sql).await;
        if options.starts_with("ext_screens") && ["administrator", "editor"].contains(role) {
            // What the plugin's `user_has_cap` filter gives in PHP.
            let caps = crate::admin::saves::tests::types::TICKET_CAPS;
            let held = [*role].into_iter().chain(caps);
            let held: String = held
                .map(|cap| format!("s:{}:\"{cap}\";b:1;", cap.len()))
                .collect();
            let held = format!("a:{}:{{{held}}}", caps.len() + 1);
            raw_sql(&config, &format!("UPDATE wp_usermeta SET meta_value = '{held}' WHERE user_id = 1 AND meta_key = 'wp_capabilities';")).await;
        } else {
            as_role(&config, role).await;
        }
        let body = words
            .iter()
            .fold((*body).to_string(), |body, (word, text)| {
                body.replace(word, text)
            });
        // The form as hs-admin prints it sends its own address.
        let body = body.replace("%2Fwp-admin%2Fpost.php", "%2Fhs-admin%2Fpost");
        let body = nonced(&site, &cookies, &body).await;
        let target = nonced(&site, &cookies, target)
            .await
            .replacen(".php", "", 1);
        let agent = if case.contains("mobile") {
            PHONE
        } else {
            DESKTOP
        };
        let from = if case.contains("from-dashboard") {
            "http://127.0.0.1:8081/hs-admin/index"
        } else {
            ""
        };
        let request = axum::http::Request::builder()
            .method(*method)
            .header(header::REFERER, from)
            .uri(format!("/hs-admin/{target}"))
            .header(header::HOST, "127.0.0.1:8081")
            .header(header::USER_AGENT, agent)
            .header(
                header::COOKIE,
                format!("{cookies}; wp-saving-post=1001-check"),
            )
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(axum::body::Body::from(if *method == "POST" {
                body
            } else {
                String::new()
            }))
            .unwrap();
        let response = tower::ServiceExt::oneshot(crate::live(site.clone()), request)
            .await
            .unwrap();
        let [status, location, cookie, page] = answers[case][..] else {
            panic!("{case}");
        };
        let mut differs = String::new();
        let mut note = |what: &str, php: &str, ours: &str| {
            if let Some(found) = difference(php, ours) {
                writeln!(differs, " {what}\n{found}").unwrap();
            }
        };
        note("status", status, response.status().as_str());
        let ours = response.headers().get(header::LOCATION);
        let ours = ours.map_or("", |value| value.to_str().unwrap()).to_string();
        let php = nonced(&site, &cookies, location).await;
        let php = php
            .replace("/wp-admin/", "/hs-admin/")
            .replacen(".php", "", 1);
        note("location", &php, &ours);
        let sent = response.headers().get_all(header::SET_COOKIE).iter();
        let sent: Vec<&str> = sent
            .filter_map(|value| value.to_str().ok()?.split(';').next())
            .filter(|value| value.starts_with("wp-saving-post="))
            .collect();
        note("cookie", cookie, &sent.join(" "));
        let shown = response.status() != 302;
        let ours = page_of(response).await;
        if shown {
            let php = String::from_utf8(hyscribe_testkit::unhex(page)).unwrap();
            let php = nonced(&site, &cookies, &php).await;
            let settled = hyscribe_testkit::settled_page;
            let ours = settled(&kept(&ours, case.starts_with("page-")));
            let php = settled(&hyscribe_testkit::hs_admin_page(&php));
            let php = timed(&php, &ours);
            note("page", &php, &ours);
        }
        if case.starts_with("save-") {
            let start = format!("{case}\t");
            let php: Vec<&str> = LEFT
                .lines()
                .filter_map(|row| row.strip_prefix(&start))
                .collect();
            let ours = hyscribe_testkit::writes::read_sql(&config, ROWS.to_string());
            let ours = ours.await.unwrap();
            for row in php
                .iter()
                .filter(|row| !ours.iter().any(|ours| ours == *row))
            {
                writeln!(differs, "  - {row}").unwrap();
            }
            for row in ours.iter().filter(|row| !php.contains(&row.as_str())) {
                writeln!(differs, "  + {row}").unwrap();
            }
        }
        if !differs.is_empty() {
            writeln!(wrong, "== {case}\n{differs}").unwrap();
            differing += 1;
            if differing == 4 {
                break;
            }
        }
    }
    load().await;
    assert!(wrong.is_empty(), "\n{wrong}");
    seen
}

const SAVED: fn(&str) -> bool = |case| case.starts_with("save-");
const NEW: fn(&str) -> bool = |target| target.starts_with("post-new.php");
const AJAX: fn(&str) -> bool = |target| target.starts_with("admin-ajax.php");
/// The cases of autosaves and revisions.
const REVISED: fn(&str) -> bool = |case| {
    ["autosave", "revision", "preview"]
        .iter()
        .any(|part| case.contains(part))
};

#[tokio::test(flavor = "multi_thread")]
async fn the_new_classic_screens_are_php_s() {
    let of = |case: &str, target: &str| !SAVED(case) && NEW(target);
    assert_eq!(checked(of).await, 13);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_classic_screens_with_messages_are_php_s() {
    let of = |case: &str, _: &str| case.starts_with("message");
    assert_eq!(checked(of).await, 16);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_classic_screens_of_revised_posts_are_php_s() {
    let of = |case: &str, _: &str| !SAVED(case) && !case.starts_with("message") && REVISED(case);
    assert_eq!(checked(of).await, 11);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_classic_screens_are_php_s() {
    let of = |case: &str, target: &str| {
        !SAVED(case) && !NEW(target) && !case.starts_with("message") && !REVISED(case)
    };
    assert_eq!(checked(of).await, 57);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_classic_editor_s_ajax_saves_as_php_s() {
    let of = |case: &str, target: &str| SAVED(case) && AJAX(target);
    assert_eq!(checked(of).await, 63);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_classic_autosaves_and_previews_are_php_s() {
    let of = |case: &str, target: &str| SAVED(case) && !AJAX(target) && REVISED(case);
    assert_eq!(checked(of).await, 18);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_classic_form_saves_as_php_s() {
    let of = |case: &str, target: &str| SAVED(case) && !AJAX(target) && !REVISED(case);
    assert_eq!(checked(of).await, 76);
}
