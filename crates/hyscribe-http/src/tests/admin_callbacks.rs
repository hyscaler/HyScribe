// SPDX-License-Identifier: AGPL-3.0-or-later

//! The locale an extension reads on hs-admin, in Ajax and on the front end,
//! and its admin pages whose callback fails, against
//! `reference/admin-callbacks/golden.sh`.

use std::sync::Arc;

use super::discussion::{extended, page_accepting, stored};
use super::private_views::{execute, logged_in};
use crate::admin::tests::SAVES;

#[tokio::test(flavor = "multi_thread")]
async fn admin_callbacks_answer_as_php() {
    let _saves = SAVES.lock().await;
    let golden = include_str!("../../tests/golden/admin-callbacks.tsv");
    let dir = tempfile::tempdir().unwrap();
    let mut failures = Vec::new();
    for line in golden.lines() {
        let columns = line.split('\t').collect::<Vec<_>>();
        let [state, own, language, who, accept, path, status, kept] = columns[..] else {
            panic!("{line}");
        };
        let db = stored(state, "-").await;
        if own != "-" {
            let own = format!(
                "UPDATE wp_usermeta SET meta_value = '{own}' WHERE user_id = 1 AND meta_key = 'locale';"
            );
            execute(&db, &own).await;
        }
        if language != "-" {
            let language = format!(
                "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('WPLANG', '{language}', 'auto') \
                 ON DUPLICATE KEY UPDATE option_value = '{language}';"
            );
            execute(&db, &language).await;
        }
        let site = Arc::new(extended(&db, dir.path()).await);
        let cookie = match who {
            "admin" => logged_in(&site, "admin").await,
            _ => String::new(),
        };
        let asked = path.replace("/wp-admin/", "/hs-admin/").replace(".php", "");
        let accept = if accept == "json" {
            "application/json"
        } else {
            "*/*"
        };
        let (code, body) = page_accepting(&site, &asked, &cookie, accept).await;
        let (from, to) = match state {
            "locale" => ("<i class=\"ext-locale\">", "</i>"),
            _ => ("<div id=\"wpbody-content\">", ""),
        };
        let ours = body.split_once(from).map_or("", |(_, rest)| rest);
        let ours = match to {
            "" => ours,
            to => ours.split_once(to).map_or("", |(ours, _)| ours),
        };
        let php = String::from_utf8(hyscribe_testkit::unhex(kept)).unwrap();
        let php = php.trim_start_matches(from);
        let php = php.strip_suffix(&format!("{to}\n")).unwrap_or(php);
        if code.as_str() != status || ours != php {
            failures.push(format!("{line}\n  php:  {php:?}\n  ours: {code} {ours:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), 13);
}
