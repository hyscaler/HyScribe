// SPDX-License-Identifier: AGPL-3.0-or-later

//! An extension's own action in the admin (`admin_action_{$action}`, SDK
//! 0.10), the row link of a duplicator, against PHP's
//! (`reference/row-actions/golden.sh`): the link's nonce and the person's
//! capability, on the posts list and on `admin.php`; and that the host lets
//! it neither write nor redirect before both passed.

use axum::http::StatusCode;

use super::asked_live;
use super::duplicates::{COPIED, open, rows};
use crate::admin::tests::{SAVES, nonce_of, page_of, session_nonce};

/// The golden's people, by the IDs of `reference/rest/users.sql`.
fn id_of(jar: &str) -> u64 {
    match jar {
        "administrator" => 1,
        "editor" => 701,
        "author" => 702,
        "contributor" => 703,
        _ => 704,
    }
}

/// PHP's URLs as HyScribe's.
fn ours(php: &str) -> String {
    php.replace("/wp-admin/", "/hs-admin/")
        .replace("%2Fwp-admin%2F", "%2Fhs-admin%2F")
        .replace("edit.php", "edit")
        .replace("admin.php", "admin")
        .replace("/wp-login.php", "/hs-login")
}

/// Every line of `reference/row-actions/cases.list`: PHP's status, redirect,
/// message and rows.
#[tokio::test(flavor = "multi_thread")]
async fn a_row_action_is_php_s() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins, config, jars) = open(dir.path()).await;
    let golden = include_str!("../../../../../tests/golden/extension-row-actions.tsv");
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let [jar, path, status, location, message, stored] = fields.try_into().unwrap();
        let cookies = &jars[jar];
        let mut asked = ours(path);
        if path.contains("%nonce%") {
            let post = path.split("&post=").nth(1).unwrap();
            let post = post.split('&').next().unwrap();
            let action = format!("ext-copy_{post}");
            let nonce = nonce_of(&site, cookies, id_of(jar), &action).await;
            asked = asked.replace("%nonce%", &nonce);
        }
        let response = asked_live(&site, &format!("/hs-admin/{asked}"), cookies, None).await;
        assert_eq!(response.status().as_str(), status, "{jar} {path}");
        let sent = response.headers().get(axum::http::header::LOCATION);
        let sent = sent.map_or("", |sent| sent.to_str().unwrap());
        assert_eq!(sent, ours(location), "{jar} {path}");
        let page = page_of(response).await;
        match message {
            "blank" => assert_eq!(page, "", "{jar} {path}"),
            _ => assert!(page.contains(message), "{jar} {path}: {page}"),
        }
        assert_eq!(rows(&config, COPIED).await, stored, "{jar} {path}");
    }
    assert_eq!(golden.lines().count(), 17);
}

/// An action that checks no nonce, or no capability, writes nothing and
/// sends no one on; one of core's own is core's alone, and a page of a
/// plugin's takes none.
#[tokio::test(flavor = "multi_thread")]
async fn a_row_action_acts_after_both_checks_only() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins, config, jars) = open(dir.path()).await;
    let admin = &jars["administrator"];
    let nonce = session_nonce(&site, admin, "ext-unchecked").await;
    let left = "SELECT COUNT(*) FROM wp_options WHERE option_name = 'ext_unchecked'";
    for query in [
        "edit?action=ext_unchecked".to_string(),
        "admin?action=ext_unchecked".to_string(),
        format!("admin?action=ext_unchecked&only=nonce&_wpnonce={nonce}"),
        "admin?action=ext_unchecked&only=capability".to_string(),
        "admin?action=ext_unchecked&only=own%20nonce".to_string(),
        "admin?action=ext_unchecked&only=nonce&_wpnonce=0123456789".to_string(),
    ] {
        let response = asked_live(&site, &format!("/hs-admin/{query}"), admin, None).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{query}");
        let page = page_of(response).await;
        assert!(
            page.contains(crate::extensions::UNCHECKED),
            "{query}: {page}"
        );
        assert!(
            page.contains("an admin action redirects once a nonce and a capability passed"),
            "{query}: {page}"
        );
        assert_eq!(rows(&config, left).await, "0", "{query}");
    }
    // The posts list's own action, whose hook the extension names too, and
    // the action beside a `page`.
    let trash = asked_live(&site, "/hs-admin/edit?action=trash&post[]=1", admin, None).await;
    assert_eq!(trash.status(), StatusCode::FORBIDDEN);
    let page = page_of(trash).await;
    assert!(
        page.contains("The link you followed has expired."),
        "{page}"
    );
    let beside = "/hs-admin/admin?page=none&action=ext_quiet";
    let beside = asked_live(&site, beside, admin, None).await;
    assert_ne!(beside.status(), StatusCode::OK);
    // A screen that is neither, and an action no extension has.
    let other = asked_live(&site, "/hs-admin/index?action=ext_unchecked", admin, None).await;
    assert_eq!(other.status(), StatusCode::OK);
    let unknown = asked_live(&site, "/hs-admin/admin?action=ext_none", admin, None).await;
    assert_ne!(unknown.status(), StatusCode::OK);
}
