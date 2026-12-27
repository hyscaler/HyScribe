// SPDX-License-Identifier: AGPL-3.0-or-later

//! What a shop's staff asks of the test extension, against PHP's
//! (`reference/shop-staff/golden.sh`): reviews marked as spam, trashed and
//! put back by who may edit them, and customers' accounts changed.

use super::duplicates::{Opened, logged_in, played, post, with_people};
use super::{raw_sql, rest_body};
use crate::admin::tests::{SAVES, nonce_of, page_of, session_nonce};

const COMMENT_ROWS: &str =
    include_str!("../../../../../../../reference/shop-staff/comment-rows.sql");

const CUSTOMER_ROWS: &str =
    include_str!("../../../../../../../reference/shop-staff/customer-rows.sql");

/// Every line of `reference/shop-staff/comments.list`: PHP's answer, and the
/// statuses, `_wp_trash_meta_*` and counts it leaves.
#[tokio::test(flavor = "multi_thread")]
async fn a_review_is_marked_as_php_marks_it() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let content = include_str!("../../../../../../../reference/shop-staff/comments.sql");
    let (site, _plugins, config, jars) = with_people(dir.path(), content).await;
    let golden = include_str!("../../../../../tests/golden/extension-staff-comments.tsv");
    let seen = played(&site, &config, &jars, ("ext_staff", golden, COMMENT_ROWS)).await;
    assert_eq!(seen, 28);
}

/// The shop's site with the people of `reference/shop-staff/customers.sql`.
async fn with_customers(dir: &std::path::Path) -> Opened {
    let opened = with_people(dir, "SELECT 1").await;
    let (site, _, config, jars) = &opened;
    post(site, &jars["administrator"], ("ext_account", "op=role")).await;
    let content = include_str!("../../../../../../../reference/shop-staff/customers.sql");
    raw_sql(config, content).await;
    hyscribe_db::cache::flush(config);
    opened
}

/// Every line of `reference/shop-staff/customers.list`: who gives a customer
/// a new address or password, whom they may not, and what the customer signs
/// in with after.
#[tokio::test(flavor = "multi_thread")]
async fn a_customer_is_changed_as_php_changes_them() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins, config, mut jars) = with_customers(dir.path()).await;
    for who in ["ann", "bob", "dan", "lead"] {
        jars.insert(who, logged_in(&site, who).await);
    }
    let golden = include_str!("../../../../../tests/golden/extension-staff-customers.tsv");
    let mut seen = 0;
    for line in golden.lines() {
        let jar = line.split('\t').next().unwrap();
        let line = if line.contains("nonce=own") {
            let (_, said) = post(&site, &jars[jar], ("ext_staff", "op=nonce")).await;
            let nonce = said.split('"').nth(3).unwrap();
            line.replacen("nonce=own", &format!("nonce={nonce}"), 1)
        } else {
            line.to_string()
        };
        let one = ("ext_staff", line.as_str(), CUSTOMER_ROWS);
        seen += played(&site, &config, &jars, one).await;
    }
    assert_eq!(seen, 31);
}

/// Over REST a customer changes in a route the nonce let its user into,
/// never in the hooks that run before the nonce is checked, nor on a page
/// the person's cookies alone open.
#[tokio::test(flavor = "multi_thread")]
async fn a_customer_is_changed_over_rest_by_its_nonce() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins, config, jars) = with_customers(dir.path()).await;
    let read = |sql: &str| hyscribe_testkit::writes::read_sql(&config, sql.to_string());
    let route = "/?rest_route=/ext/v1/query/staff";
    let early = "/?rest_route=/ext/v1/query/staff&ext_life=staff";
    let (admin, editor) = (jars["administrator"].as_str(), jars["editor"].as_str());
    let nonce = session_nonce(&site, admin, "wp_rest").await;
    let theirs = nonce_of(&site, editor, 701, "wp_rest").await;
    let denied = r#"{"answer":"denied"}"#;
    let unchecked = super::live(&site, early, admin).await;
    assert_eq!(page_of(unchecked).await, denied);
    assert_eq!(rest_body(&site, route, ("", "")).await, denied);
    assert_eq!(rest_body(&site, route, (editor, &theirs)).await, denied);
    let page = super::live(&site, "/?ext_life=staff", admin).await;
    assert_eq!(page.status(), 200);
    let email = "SELECT user_email FROM wp_users WHERE ID = 8606";
    assert_eq!(read(email).await.unwrap(), ["eve@shop.test"]);
    let done = r#"{"answer":"done"}"#;
    assert_eq!(rest_body(&site, early, (admin, &nonce)).await, done);
    assert_eq!(read(email).await.unwrap(), ["eve.rest@shop.test"]);
    let log = "SELECT option_value FROM wp_options WHERE option_name = 'ext_life'";
    let log = read(log).await.unwrap().join("\n");
    assert!(log.contains("wp_loaded denied") && log.contains("rest_api_init denied"));
    assert!(!log.contains("done"), "{log}");
}
