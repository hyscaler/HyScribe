// SPDX-License-Identifier: AGPL-3.0-or-later

//! The term screens of the test extension's taxonomies against PHP's
//! (`reference/admin-terms/golden.sh`): their labels, capabilities,
//! hierarchy and menus, listed, searched and edited, for each role.

use super::*;
use crate::admin::tests::{SAVES, page_of, session_nonce};
use axum::http::header::LOCATION;

/// User 1 as `role`, as `reference/admin-menu/as-role.php` makes them.
fn as_role(role: &str) -> String {
    format!(
        "UPDATE wp_usermeta SET meta_value = 'a:1:{{s:{}:\"{role}\";b:1;}}' WHERE user_id = 1 AND meta_key = 'wp_capabilities'",
        role.len()
    )
}

/// The path and query of `location`, from the screen it names.
fn screen_of(location: &str) -> String {
    let at = location
        .find("/hs-admin/")
        .or_else(|| location.find("/wp-admin/"));
    location[at.unwrap_or_default()..]
        .replace("/wp-admin/", "/hs-admin/")
        .replace(".php", "")
}

/// Each screen of `extension-terms.tsv` as its role.
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_term_screens_are_php_s() {
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: "wordpress_saves".into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    raw_sql(
        &config,
        include_str!("../../../../../../../reference/admin-terms/content.sql"),
    )
    .await;
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let writer = open().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) = served("wordpress_saves", open().await, dir.path()).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let mut write = writer.begin().await.unwrap();
    let on = Value::String(b"1".to_vec());
    for option in ["ext_catalog", "ext_term_screens"] {
        update_option(&mut write, option, &on, None).await.unwrap();
    }
    write.commit().await.unwrap();
    let golden = include_str!("../../../../../tests/golden/extension-terms.tsv");
    let mut seen = 0;
    for line in golden.lines() {
        let [role, path, status, location, page] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        raw_sql(&config, &as_role(role)).await;
        let asked = format!("/hs-admin/{}", path.replacen(".php", "", 1));
        let response = live(&site, &asked, &cookies).await;
        assert_eq!(response.status().as_str(), status, "{role} {path}");
        if !location.is_empty() {
            let ours = response.headers()[LOCATION].to_str().unwrap().to_string();
            assert_eq!(screen_of(&ours), screen_of(location), "{role} {path}");
        }
        let php = String::from_utf8(hyscribe_testkit::unhex(page)).unwrap();
        let php = hyscribe_testkit::hs_admin_page(&php);
        same(
            &compared(&php),
            &compared(&page_of(response).await),
            &format!("{role} {path}"),
        );
        seen += 1;
    }
    assert_eq!(seen, golden.lines().count());
    assert!(seen > 25);
}
