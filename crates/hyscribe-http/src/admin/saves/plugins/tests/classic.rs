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

/// The same of core's posts and pages (`golden.sh posts`).
const POSTS: Oracle = Oracle {
    cases: include_str!("../../../../../../../reference/classic-editor/posts.list"),
    content: concat!(
        include_str!("../../../../../../../reference/classic-editor/content.sql"),
        "\n",
        include_str!("../../../../../../../reference/classic-editor/posts.sql")
    ),
    answers: include_str!("../../../../../tests/golden/classic-posts.tsv"),
    left: include_str!("../../../../../tests/golden/classic-posts-rows.tsv"),
};

/// Requests, the SQL they are asked over, and PHP's answers and rows.
#[derive(Clone, Copy)]
struct Oracle<'a> {
    cases: &'a str,
    content: &'a str,
    answers: &'a str,
    left: &'a str,
}

const RECORDS: Oracle = Oracle {
    cases: CASES,
    content: CONTENT,
    answers: ANSWERS,
    left: LEFT,
};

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
        let end = rest.find(&start).filter(|end| *end < 26).unwrap_or(0);
        out.push_str(rest.get(..end).unwrap_or_default());
        out.push_str(part);
    }
    out
}

/// `text` as the goldens hold a page.
fn hex(text: &str) -> String {
    text.bytes().map(|b| format!("{b:02x}")).collect()
}

/// The parts of a page `mask.php` keeps of the cases named so.
const PARTS: [(&str, &[(&str, &str)]); 5] = [
    ("mce-", &[EDITOR, FOOTER]),
    ("editor-", &[EDITOR]),
    (
        "hooked-shortlink",
        &[("<div id=\"titlediv\"", "<div id=\"postdivrich\"")],
    ),
    ("hooked-pages", &[ATTRIBUTES]),
    (
        "hooked-template-title",
        &[ATTRIBUTES, ("<select name=\"page_template\">", "</select>")],
    ),
];
const EDITOR: (&str, &str) = ("<div id=\"postdivrich\"", "<!-- /post-body-content -->");
const FOOTER: (&str, &str) = (
    "</script>\n\n\t\t<script>\n\t\t",
    "<div id=\"wp-link-backdrop\"",
);
const ATTRIBUTES: (&str, &str) = ("<div id=\"pageparentdiv\"", "<div id=\"postimagediv\"");

/// The parts of `page` kept of `case`, and the scripts of the footer.
fn parts(case: &str, page: &str) -> String {
    let named = PARTS.iter().filter(|(prefix, _)| case.starts_with(prefix));
    let mut kept = String::new();
    for (prefix, places) in named {
        for (start, end) in *places {
            if let Some(at) = page.find(start) {
                let part = page.get(at..).unwrap();
                kept.push_str(part.split(end).next().unwrap());
            }
        }
        if *prefix == "mce-" {
            let (_, footer) = page.split_once("<!-- wpbody-content -->").unwrap();
            let tags = footer.split("<script").skip(1);
            let tags = tags.filter_map(|tag| tag.split('>').next());
            let ids = tags.filter_map(|tag| tag.split_once(" id=\"")?.1.split('"').next());
            kept.push_str(&ids.collect::<Vec<_>>().join("\n"));
        }
    }
    kept
}

/// `page` of `case` as `mask.php` keeps it: the part from the screen options
/// on, and no month chosen where the post is published immediately.
fn kept(page: &str, case: &str) -> String {
    let whole = case.starts_with("page-");
    let (from, to) = (
        page.find("<div id=\"screen-meta\""),
        page.find("<div class=\"clear\"></div></div><!-- wpbody-content -->"),
    );
    let parts = parts(case, page);
    let page = match (from, to) {
        _ if !parts.is_empty() => &parts,
        (Some(from), Some(to)) if !whole => page.get(from..to).unwrap(),
        _ => page,
    };
    // The pages list's form has the time now, as `mask.php` says.
    if !page.contains("Publish <b>immediately</b>") && !case.starts_with("taxes-list-pages") {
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

/// The cases of `cases.list` that `chosen` takes by name and address.
async fn checked(chosen: impl Fn(&str, &str) -> bool) -> usize {
    compared(RECORDS, chosen).await
}

/// The cases of `oracle` that `chosen` takes against its answers, each over
/// the default install, its content, its options and its SQL. A few that
/// differ end it.
async fn compared(oracle: Oracle<'_>, chosen: impl Fn(&str, &str) -> bool) -> usize {
    compared_as(oracle, MANIFEST, chosen).await
}

/// [`compared`] with the test extension's manifest replaced by `manifest`.
async fn compared_as(
    oracle: Oracle<'_>,
    manifest: &str,
    chosen: impl Fn(&str, &str) -> bool,
) -> usize {
    let (cases, answers) = (oracle.cases, oracle.answers);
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
    let name = hyscribe_testkit::saves::name();
    let (site, cookies, _plugins) = served_with(name, writer, dir.path(), manifest).await;
    let answers: BTreeMap<&str, Vec<&str>> = answers
        .lines()
        .map(|line| line.split_once('\t').unwrap())
        .map(|(case, rest)| (case, rest.split('\t').collect()))
        .collect();
    let mut words = Vec::new();
    let mut wrong = String::new();
    let mut seen = 0;
    let mut differing = 0;
    for line in cases.lines().filter(|line| !line.starts_with('#')) {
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
        raw_sql(&config, oracle.content).await;
        let worded = |text: &str| {
            let words = words.iter();
            words.fold(text.to_string(), |text, (word, with)| {
                text.replace(word, with)
            })
        };
        let mut sql = String::from(
            "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';\n",
        );
        for option in options.split(',') {
            let (name, value) = option.split_once('=').unwrap();
            writeln!(sql, "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('{name}', '{value}', 'auto');").unwrap();
        }
        if *setup != "-" {
            writeln!(sql, "{};", worded(setup)).unwrap();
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
        let body = worded(body);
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
        let rows = async || {
            let rows = hyscribe_testkit::writes::read_sql(&config, ROWS.to_string());
            rows.await.unwrap()
        };
        let foreign = |row: &&String| FOREIGN(case, row);
        let before: Vec<String> = if case.starts_with(OTHERS) {
            rows().await.iter().filter(foreign).cloned().collect()
        } else {
            Vec::new()
        };
        let response = tower::ServiceExt::oneshot(crate::live(site.clone()), request)
            .await
            .unwrap();
        let [status, location, cookie, page] = answers[case][..] else {
            panic!("{case}");
        };
        // PHP's critical error page: a request it fails on is not ported.
        if page.contains(&hex("troubleshooting HyScribe")) {
            assert_eq!(
                response.status(),
                axum::http::StatusCode::NOT_IMPLEMENTED,
                "{case}"
            );
            continue;
        }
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
        // The address of a callback; the site sends it on to hs-admin.
        let ours = ours.replace("/wp-admin/edit.php", "/hs-admin/edit");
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
            let ours = settled(&kept(&ours, case));
            let php = settled(&hyscribe_testkit::hs_admin_page(&php));
            let php = match case.starts_with("new-arguments") {
                true => kept_text(&php),
                false => php,
            };
            let php = timed(&php, &ours);
            note("page", &php, &ours);
        }
        if case.starts_with("save-") {
            let start = format!("{case}\t");
            let php: Vec<&str> = oracle
                .left
                .lines()
                .filter_map(|row| row.strip_prefix(&start))
                // An action that dies keeps nothing it wrote.
                .filter(|row| status != "500" || !row.contains("|1003|_wp_trash_meta_"))
                .filter(|row| !FOREIGN(case, row))
                .collect();
            let mut ours = rows().await;
            let left: Vec<String> = ours.iter().filter(foreign).cloned().collect();
            assert_eq!(left, before, "{case}");
            ours.retain(|row| !FOREIGN(case, row));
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

/// `page` of PHP's with the address's tags still text in its plain fields and
/// no date of a revision of another post (docs/COMPATIBILITY.md).
fn kept_text(page: &str) -> String {
    let mut page = page.to_string();
    for sent in ["A &lt;b&gt;bold&lt;/b&gt; ", "Sum &lt;i&gt;1&lt;/i&gt;"] {
        page = page.replace(sent, &sent.replace('&', "&amp;"));
    }
    page = page.replace(
        "/b&amp;gt; &amp; &quot;name&quot;",
        "/b&amp;gt; &amp;amp; &amp;quot;name&amp;quot;",
    );
    let Some((before, rest)) = page.split_once("restored to revision from ") else {
        return page;
    };
    let (_, after) = rest.split_once(".</p>").unwrap();
    format!("{before}restored to revision from .</p>{after}")
}

/// The cases that send the terms of core's other taxonomies.
const OTHERS: &str = "save-others-";
/// A row of one that is of a taxonomy not registered for posts and pages,
/// whose terms PHP sets and HyScribe leaves (docs/COMPATIBILITY.md).
const FOREIGN: fn(&str, &str) -> bool = |case, row| {
    let foreign = [
        "|nav_menu|",
        "|link_category|",
        "|wp_theme|",
        "|wp_template_part_area|",
        "|wp_pattern_category|",
    ];
    case.starts_with(OTHERS) && foreign.iter().any(|name| row.contains(name))
};
const SAVED: fn(&str) -> bool = |case| case.starts_with("save-");
const NEW: fn(&str) -> bool = |target| target.starts_with("post-new.php");
const AJAX: fn(&str) -> bool = |target| target.starts_with("admin-ajax.php");
/// The cases of autosaves and revisions.
const REVISED: fn(&str) -> bool = |case| {
    ["autosave", "revision", "preview"]
        .iter()
        .any(|part| case.contains(part))
};

/// The cases of the hooks of the screen, and of the editor among them.
const HOOKED: fn(&str) -> bool = |case| {
    let named = ["hooked-", "formats-", "label-"];
    EDITORS(case) || named.iter().any(|part| case.starts_with(part))
};
const EDITORS: fn(&str) -> bool = |case| case.starts_with("mce-") || case.starts_with("editor-");

#[tokio::test(flavor = "multi_thread")]
async fn the_hooked_classic_screens_are_php_s() {
    let of = |case: &str, _: &str| HOOKED(case) && !EDITORS(case);
    assert_eq!(checked(of).await, 40);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_hooked_classic_editors_are_php_s() {
    let of = |case: &str, _: &str| EDITORS(case);
    assert_eq!(checked(of).await, 35);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_new_classic_screens_are_php_s() {
    let of = |case: &str, target: &str| !SAVED(case) && !HOOKED(case) && NEW(target);
    assert_eq!(checked(of).await, 13);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_classic_screens_with_messages_are_php_s() {
    let of = |case: &str, _: &str| case.starts_with("message");
    assert_eq!(checked(of).await, 16);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_classic_screens_of_revised_posts_are_php_s() {
    let of = |case: &str, _: &str| {
        !SAVED(case) && !HOOKED(case) && !case.starts_with("message") && REVISED(case)
    };
    assert_eq!(checked(of).await, 12);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_classic_screens_are_php_s() {
    let of = |case: &str, target: &str| {
        !SAVED(case)
            && !HOOKED(case)
            && !NEW(target)
            && !case.starts_with("message")
            && !REVISED(case)
    };
    assert_eq!(checked(of).await, 65);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_classic_editor_s_ajax_saves_as_php_s() {
    let of = |case: &str, target: &str| SAVED(case) && AJAX(target);
    assert_eq!(checked(of).await, 77);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_classic_autosaves_and_previews_are_php_s() {
    let of = |case: &str, target: &str| SAVED(case) && !AJAX(target) && REVISED(case);
    assert_eq!(checked(of).await, 31);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_classic_form_saves_as_php_s() {
    let of = |case: &str, target: &str| SAVED(case) && !AJAX(target) && !REVISED(case);
    assert_eq!(checked(of).await, 95);
}

/// The cases of the taxonomies the plugin registers for posts and pages.
const TAXES: fn(&str) -> bool = |case| case.contains("taxes-");

/// The test extension's manifest with posts and pages among its own types,
/// whose taxonomies `register_taxonomy()` then takes.
pub(crate) fn core_types() -> String {
    let manifest = MANIFEST
        .replace(
            "post_types = [\"ext_item\",",
            "post_types = [\"post\", \"page\", \"ext_item\",",
        )
        .replace(
            "write = [\"ext_pa_*\",",
            "write = [\"ext_topic\", \"ext_mark\", \"ext_plain\", \"ext_kept\", \"ext_held\", \"ext_shelf\", \"ext_pa_*\",",
        )
        .replace("other_posts = [\"post\", \"page\"]\n", "")
        .replace("change_posts = [\"post\", \"page\"]\n", "");
    assert!(!manifest.contains("other_posts") && manifest.contains("\"page\", \"ext_item\""));
    assert!(manifest.contains("\"ext_topic\""));
    manifest
}

#[tokio::test(flavor = "multi_thread")]
async fn the_classic_screens_of_posts_and_pages_are_php_s() {
    let of = |case: &str, _: &str| !SAVED(case) && !TAXES(case);
    assert_eq!(compared(POSTS, of).await, 119);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_classic_form_of_posts_and_pages_saves_as_php_s() {
    let of = |case: &str, target: &str| SAVED(case) && !AJAX(target) && !TAXES(case);
    assert_eq!(compared(POSTS, of).await, 207);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_ajax_saves_of_posts_and_pages_are_php_s() {
    let of = |case: &str, target: &str| SAVED(case) && AJAX(target) && !TAXES(case);
    assert_eq!(compared(POSTS, of).await, 43);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_screens_of_taxonomies_on_core_s_types_are_php_s() {
    let of = |case: &str, _: &str| !SAVED(case) && TAXES(case);
    assert_eq!(compared_as(POSTS, &core_types(), of).await, 27);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_forms_save_taxonomies_on_core_s_types_as_php_s() {
    let of = |case: &str, target: &str| SAVED(case) && !AJAX(target) && TAXES(case);
    assert_eq!(compared_as(POSTS, &core_types(), of).await, 32);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_ajax_actions_of_taxonomies_on_core_s_types_are_php_s() {
    let of = |case: &str, target: &str| SAVED(case) && AJAX(target) && TAXES(case);
    assert_eq!(compared_as(POSTS, &core_types(), of).await, 22);
}

/// A case of the plugin's answers `classic`, asked with `body`.
fn hooked(case: &str, classic: &str, target: &str, body: &str) -> String {
    let words = CASES.lines().filter_map(|line| line.strip_prefix('@'));
    let mut body = body.to_string();
    for (word, text) in words.filter_map(|line| line.split_once('\t')) {
        body = body.replace(&format!("{{{word}}}"), text);
    }
    format!(
        "{case}\tadministrator\text_screens=classic\tINSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_classic', '{classic}', 'auto')\tPOST\t{target}\t{body}\n"
    )
}

/// Where PHP does what a callback says and HyScribe does not: a redirect
/// stays on the site, and the link dialog lists what it lists without one.
#[tokio::test(flavor = "multi_thread")]
async fn the_classic_editor_s_hooks_widen_nothing() {
    let dialog = "action=wp-link-ajax&_ajax_linking_nonce=%nonce:internal-linking%";
    let away = "https://evil.test/";
    let cases = [
        hooked(
            "redirect-away",
            &format!(r#"{{"redirect_post_location":"{away}"}}"#),
            "post.php",
            "{full}&save=Update",
        ),
        hooked(
            "preview-away",
            &format!(r#"{{"preview_post_link":"{away}"}}"#),
            "post.php",
            "{draft}&wp-preview=dopreview",
        ),
        hooked(
            "links-revisions",
            r#"{"wp_link_query_args":{"post_type":"revision","post_status":"any"}}"#,
            "admin-ajax.php",
            dialog,
        ),
        hooked(
            "links-private",
            r#"{"wp_link_query_args":{"post__in":[1003,1006],"post_status":"any"}}"#,
            "admin-ajax.php",
            dialog,
        ),
        hooked(
            "links-script",
            r#"{"wp_link_query_args":{"post__in":[1002]},"wp_link_query":[{"ID":"7x","title":"<b>","permalink":"javascript:x","info":"<i>"},"x"]}"#,
            "admin-ajax.php",
            dialog,
        ),
    ];
    let none: String = hex("false\n");
    let plain = r#"[{"ID":1002,"title":"Parent record","permalink":"http:\/\/127.0.0.1:8081\/?ext_record=parent-record","info":"Record"},{"ID":7,"title":"&lt;b&gt;","permalink":"","info":"&lt;i&gt;"}]"#;
    let plain = hex(&format!("{plain}\n"));
    let answers = [
        "redirect-away\t302\thttp://127.0.0.1:8081/wp-admin/post.php?post=1001&action=edit&message=1\twp-saving-post=1001-saved\t".to_string(),
        "preview-away\t302\thttp://127.0.0.1:8081/?post_type=ext_record&p=1003&preview=true\t\t".into(),
        format!("links-revisions\t200\t\t\t{none}"),
        format!("links-private\t200\t\t\t{none}"),
        format!("links-script\t200\t\t\t{plain}"),
    ];
    let given = Oracle {
        cases: &cases.concat(),
        answers: &answers.join("\n"),
        ..RECORDS
    };
    assert_eq!(compared(given, |_, _| true).await, 5);
}

/// Without a Trash the form deletes the post, and a featured file that is no
/// image shows none in its box.
#[tokio::test(flavor = "multi_thread")]
async fn the_classic_form_follows_the_site_s_files_and_trash() {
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
    raw_sql(&config, CONTENT).await;
    raw_sql(&config, "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins'; INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_catalog', '1', 'auto'); UPDATE wp_posts SET post_mime_type = 'application/pdf' WHERE ID = 1010; INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES (1012, '_thumbnail_id', '1010'); UPDATE wp_posts SET post_type = 'ext_product' WHERE ID = 1012;").await;
    let writer = Writer::open(&config, hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), writer, dir.path()).await;
    let constants = hyscribe_config::Constants {
        empty_trash_days: 0,
        ..hyscribe_config::Constants::default()
    };
    let site = Arc::into_inner(site).unwrap().with_constants(constants);
    let site = Arc::new(site);
    let ask = async |target: &str, body: String| {
        let request = axum::http::Request::builder()
            .method(if body.is_empty() { "GET" } else { "POST" })
            .uri(format!("/hs-admin/{target}"))
            .header(header::HOST, "127.0.0.1:8081")
            .header(header::COOKIE, &cookies)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(axum::body::Body::from(body))
            .unwrap();
        let live = crate::live(site.clone());
        let response = tower::ServiceExt::oneshot(live, request).await.unwrap();
        (response.status().as_u16(), page_of(response).await)
    };
    let (status, page) = ask("post?post=1011&action=edit", String::new()).await;
    assert_eq!(status, 200, "{page}");
    assert!(page.contains("post=1011&amp;action=delete&amp;_wpnonce="));
    assert!(page.contains(">Delete permanently</a>"));
    let (status, page) = ask("post?post=1012&action=edit", String::new()).await;
    assert_eq!(status, 200, "{page}");
    assert!(page.contains("name=\"_thumbnail_id\" value=\"1010\""));
    let nonce = session_nonce(&site, &cookies, "update-post_1011").await;
    let body = format!(
        "action=get-post-thumbnail-html&post_id=1011&thumbnail_id=1010&_ajax_nonce={nonce}"
    );
    let (status, page) = ask("admin-ajax.php", body).await;
    assert_eq!(status, 200, "{page}");
    assert!(!page.contains("<img"), "{page}");
    load().await;
}

/// A custom field whose name only the database takes for one of core's is
/// read as core's nowhere: an author's is no embed of the post.
#[tokio::test(flavor = "multi_thread")]
async fn a_custom_field_is_no_other_by_the_collation() {
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let url = "https://vimeo.com/22439234";
    raw_sql(&config, &format!("UPDATE wp_posts SET post_content = '<!-- wp:paragraph --><p>Seen</p><!-- /wp:paragraph -->\n\n{url}\n' WHERE ID = 1")).await;
    let writer = Writer::open(&config, hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), writer, dir.path()).await;
    as_role(&config, "author").await;
    let sizes = r#"a:2:{s:5:"width";i:500;s:6:"height";i:750;}"#;
    let suffix = hyscribe_phpser::md5(format!("{url}{sizes}").as_bytes());
    let nonce = session_nonce(&site, &cookies, "add-meta").await;
    let add = async |key: &str, value: &str| {
        let value = String::from_utf8(hyscribe_phpser::urlencode(value.as_bytes())).unwrap();
        let body = format!(
            "action=add-meta&_ajax_nonce-add-meta={nonce}&post_id=1&metakeyinput={key}&metavalue={value}"
        );
        let answer = posted(&site, "/hs-admin/admin-ajax.php", &cookies, body).await;
        page_of(answer).await
    };
    let kept = add(
        &format!("%E2%80%8B_oembed_{suffix}"),
        "<script>x()</script>",
    )
    .await;
    assert!(kept.contains("position='1'"), "{kept}");
    for uri in ["/?p=1", "/?rest_route=/wp/v2/posts/1", "/?feed=rss2", "/"] {
        let page = page_of(live(&site, uri, "").await).await;
        assert!(page.contains("Seen"), "{uri}: {page}");
        assert!(!page.contains("x()"), "{uri}");
    }
}

/// `sanitize_post_meta_footnotes`: the footnotes of a user without
/// `unfiltered_html` are filtered in a custom field too, added or changed.
#[tokio::test(flavor = "multi_thread")]
async fn footnotes_in_a_custom_field_are_filtered() {
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    raw_sql(&config, "INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) VALUES (900, 1, 'size', '1'), (901, 1, 'size', '1')").await;
    let writer = Writer::open(&config, hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), writer, dir.path()).await;
    as_role(&config, "author").await;
    let raw = r#"[{"content":"A \"b\"<script>x()</script>","id":"AB 1"}]"#;
    let sent = String::from_utf8(hyscribe_phpser::urlencode(raw.as_bytes())).unwrap();
    let nonce = session_nonce(&site, &cookies, "add-meta").await;
    let ajax = format!("action=add-meta&_ajax_nonce-add-meta={nonce}");
    let update = session_nonce(&site, &cookies, "update-post_1").await;
    let form = format!(
        "_wpnonce={update}&action=editpost&post_type=post&post_ID=1&post_author=1&post_title=T&content=C"
    );
    for (uri, body) in [
        (
            "admin-ajax.php",
            format!("{ajax}&post_id=1&metakeyinput=footnotes&metavalue={sent}"),
        ),
        (
            "admin-ajax.php",
            format!("{ajax}&meta[900][key]=footnotes&meta[900][value]={sent}"),
        ),
        (
            "post.php",
            format!("{form}&meta[901][key]=footnotes&meta[901][value]={sent}"),
        ),
        (
            "post.php",
            format!("{form}&metakeyinput=footnotes&metavalue={sent}"),
        ),
    ] {
        let status = posted(&site, &format!("/hs-admin/{uri}"), &cookies, body)
            .await
            .status();
        assert!([200, 302].contains(&status.as_u16()), "{uri}: {status}");
    }
    let kept = "SELECT meta_value FROM wp_postmeta WHERE post_id = 1 AND meta_key = 'footnotes'";
    let kept: Vec<_> = rows_of(&config, kept).await.concat();
    let filtered = r#"[{"id":"ab1","content":"A \"b\""}]"#;
    assert_eq!(kept, vec![Some(filtered.to_string()); 4]);
    // Footnotes that are no text are no field's value.
    for (uri, body) in [
        (
            "admin-ajax.php",
            format!("{ajax}&post_id=1&metakeyinput=footnotes&metavalue[]=1"),
        ),
        (
            "admin-ajax.php",
            format!("{ajax}&meta[900][key]=footnotes&meta[900][value][]=1"),
        ),
        (
            "post.php",
            format!("{form}&meta[901][key]=footnotes&meta[901][value][]=1"),
        ),
    ] {
        let refused = posted(&site, &format!("/hs-admin/{uri}"), &cookies, body).await;
        assert_eq!(refused.status(), 501, "{uri}");
    }
    let stored = "SELECT meta_value FROM wp_postmeta WHERE post_id = 1 AND meta_key = 'footnotes'";
    assert_eq!(rows_of(&config, stored).await.concat(), kept);
}
