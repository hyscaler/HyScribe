// SPDX-License-Identifier: AGPL-3.0-or-later

//! What the test extension changes around the admin screens while
//! `ext_hooks` is `frame` (SDK 0.10, `reference/plugins/frame-golden.sh`),
//! and its settings on `/wp/v2/settings`
//! (`reference/rest/own-settings.list`), against PHP's.

use std::collections::BTreeMap;

use super::*;
use crate::admin::tests::{SAVES, logged_in, nonce_of, page_of, session_nonce};
use crate::tests::private_views;

/// The test site with the extension active, its administrator's cookies and
/// the plugins folder.
async fn active(
    config: &hyscribe_config::Database,
    dir: &Path,
) -> (std::sync::Arc<crate::Site>, String, tempfile::TempDir) {
    hyscribe_testkit::writes::load_default_install(config)
        .await
        .unwrap();
    let writer = Writer::open(config, hyscribe_config::Mode::Primary).await;
    let name = hyscribe_testkit::saves::name();
    let (site, cookies, plugins) = served(name, writer.unwrap(), dir).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    (site, cookies, plugins)
}

fn saves_database() -> hyscribe_config::Database {
    hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    }
}

/// The parts of a screen `frame-golden.sh` keeps: the menu, the header, the
/// stylesheet's tag and the editor's settings.
fn parts(page: &str) -> String {
    let pieces = [
        ("<ul id=\"adminmenu\">", "</ul>\n</div>"),
        ("<div id=\"ext-header\">", "</div>"),
        ("<link rel='stylesheet' id='ext-admin-css'", ">"),
        ("\"extFrame\":\"", "\""),
        ("\"bodyPlaceholder\":\"", "\""),
    ];
    let mut found = Vec::new();
    for (from, to) in pieces {
        for (start, _) in page.match_indices(from) {
            let (_, piece) = page.split_at(start);
            let (_, inside) = piece.split_once(from).unwrap();
            let (inside, _) = inside.split_once(to).unwrap();
            found.push((start, format!("{from}{inside}{to}")));
        }
    }
    found.sort_by_key(|(start, _)| *start);
    let found: Vec<String> = found.into_iter().map(|(_, piece)| piece).collect();
    found.join("\n")
}

/// Menus between two of core's, entries taken out, output before the
/// screen, a stylesheet that needs core's, and the block editor's settings
/// with the post. A page taken out of the extension's menu opens as before,
/// which PHP refuses.
#[tokio::test(flavor = "multi_thread")]
async fn the_frame_the_extension_changes_is_php_s() {
    let _saves = SAVES.lock().await;
    let config = saves_database();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) = active(&config, dir.path()).await;
    let writer = Writer::open(&config, hyscribe_config::Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let mut write = writer.begin().await.unwrap();
    let frame = Value::String(b"frame".to_vec());
    update_option(&mut write, "ext_hooks", &frame, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let golden = include_str!("../../../../../tests/golden/extension-frame.tsv");
    let mut seen = 0;
    for asked_as in ["administrator", "editor"] {
        crate::admin::media::tests::as_role(&config, asked_as).await;
        for line in golden.lines() {
            let [path, role, status, page] = line.split('\t').collect::<Vec<_>>()[..] else {
                panic!("{line}");
            };
            if role != asked_as {
                continue;
            }
            seen += 1;
            let php = String::from_utf8(hyscribe_testkit::unhex(page)).unwrap();
            let php = hyscribe_testkit::hs_admin_page(&php);
            let asked = format!("/hs-admin/{}", path.replacen(".php", "", 1));
            let response = live(&site, &asked, &cookies).await;
            let ours = response.status();
            let answer = page_of(response).await;
            if path.ends_with("ext-frame-more") {
                assert_eq!((status, ours.as_u16()), ("404", 200));
                assert!(answer.contains("<p id=\"ext-frame\">ext-frame</p>"));
                continue;
            }
            assert_eq!(ours.as_str(), status, "{role} {path}");
            match path.starts_with("admin.php") {
                true => same(&compared(&php), &compared(&answer), path),
                false => same(&compared(&php), &compared(&parts(&answer)), path),
            }
        }
    }
    crate::admin::media::tests::as_role(&config, "administrator").await;
    assert_eq!(seen, golden.lines().count());
}

/// The settings registered with `show_in_rest` answer and are written as
/// PHP's, for the visitor and each role: by the option's name or their own,
/// their defaults, what their schema refuses, and one reset to null.
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_settings_in_rest_are_php_s() {
    let _saves = SAVES.lock().await;
    let config = saves_database();
    let dir = tempfile::tempdir().unwrap();
    let (_, admin, plugins) = active(&config, dir.path()).await;
    let users = include_str!("../../../../../../../reference/rest/users.sql");
    hyscribe_testkit::writes::run_sql(&config, users.to_string())
        .await
        .unwrap();
    hyscribe_db::cache::flush(&config);
    let (site, _) = logged_in(hyscribe_testkit::saves::name(), dir.path()).await;
    let site = std::sync::Arc::try_unwrap(site).ok().unwrap();
    let writer = Writer::open(&config, hyscribe_config::Mode::Primary).await;
    let site = site
        .with_extensions(plugins.path(), plugins.path())
        .with_writer(writer.unwrap());
    let site = std::sync::Arc::new(site);
    let mut who = BTreeMap::from([("visitor", (0, String::new(), String::new()))]);
    for (role, user) in [
        ("administrator", 1),
        ("editor", 701),
        ("author", 702),
        ("contributor", 703),
        ("subscriber", 704),
    ] {
        let cookies = match user {
            1 => admin.clone(),
            _ => private_views::logged_in(&site, role).await,
        };
        let nonce = nonce_of(&site, &cookies, user, "wp_rest").await;
        who.insert(role, (user, cookies, nonce));
    }
    let state = include_str!("../../../../../../../reference/rest/own-settings.sql");
    let (set, clean) = state.split_once("-- cleanup").unwrap();
    let title = "UPDATE wp_options SET option_value = 'HyScribe Default Install' WHERE option_name = 'blogname';";
    let reset = format!("{clean}\n{set}\n{title}");
    let golden = include_str!("../../../../../../hyscribe-rest/tests/golden/own-settings.tsv");
    let cases = hyscribe_testkit::rest_cases(golden);
    assert_eq!(cases.len(), 6 * 13);
    for case in &cases {
        hyscribe_testkit::writes::run_sql(&config, reset.clone())
            .await
            .unwrap();
        hyscribe_db::cache::flush(&config);
        let (user, cookies, nonce) = &who[case.who.as_str()];
        basics_are_php_s(&site, case, (*user, cookies, nonce), dir.path()).await;
    }
}
