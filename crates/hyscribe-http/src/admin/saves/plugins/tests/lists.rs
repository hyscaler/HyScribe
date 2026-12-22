// SPDX-License-Identifier: AGPL-3.0-or-later

//! The list screens of the test extension's post types against PHP's
//! (`reference/admin-lists/golden.sh`): core's lists of its types, and the
//! columns, cells, actions, views and filters its hooks change.

use super::*;
use crate::admin::tests::{SAVES, page_of, session_nonce};

/// Each screen of `extension-lists.tsv` in its state, as the administrator.
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_lists_are_php_s() {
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
        include_str!("../../../../../../../reference/admin-lists/content.sql"),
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
    update_option(&mut write, "ext_catalog", &on, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let golden = include_str!("../../../../../tests/golden/extension-lists.tsv");
    let mut seen = 0;
    for line in golden.lines() {
        let [state, path, status, page] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let mut write = writer.begin().await.unwrap();
        match state {
            "plain" => delete_option(&mut write, "ext_hooks").await.map(drop),
            state => {
                let state = Value::String(state.as_bytes().to_vec());
                update_option(&mut write, "ext_hooks", &state, None)
                    .await
                    .map(drop)
            }
        }
        .unwrap();
        write.commit().await.unwrap();
        let php = String::from_utf8(hyscribe_testkit::unhex(page)).unwrap();
        let php = hyscribe_testkit::hs_admin_page(&php);
        let asked = format!("/hs-admin/{}", path.replacen(".php", "", 1));
        let response = live(&site, &asked, &cookies).await;
        assert_eq!(response.status().as_str(), status, "{state} {path}");
        same(&compared(&php), &compared(&page_of(response).await), path);
        seen += 1;
    }
    assert_eq!(seen, 10);
}
