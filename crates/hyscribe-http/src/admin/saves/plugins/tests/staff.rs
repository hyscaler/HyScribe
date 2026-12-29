// SPDX-License-Identifier: AGPL-3.0-or-later

//! What a shop's staff asks of the test extension, against PHP's
//! (`reference/shop-staff/golden.sh`): reviews marked as spam, trashed and
//! put back by who may edit them, and customers' accounts
//! changed and deleted.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::duplicates::{Opened, logged_in, played, post, with_people};
use super::{raw_sql, rest_body};
use crate::Site;
use crate::admin::tests::{SAVES, nonce_of, page_of, session_nonce};

const COMMENT_ROWS: &str =
    include_str!("../../../../../../../reference/shop-staff/comment-rows.sql");

const CUSTOMER_ROWS: &str =
    include_str!("../../../../../../../reference/shop-staff/customer-rows.sql");

const DELETE_ROWS: &str = include_str!("../../../../../../../reference/shop-staff/delete-rows.sql");

/// The site, its database and the cookies of each jar.
type Asked<'a> = (
    &'a Arc<Site>,
    &'a hyscribe_config::Database,
    &'a BTreeMap<&'static str, String>,
);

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

/// Each line of `golden` asked by the people of `customers.sql`, `sql` its
/// rows: how many there were. `nonce=own` is a nonce of the line's person.
async fn staffed((site, config, jars): Asked<'_>, golden: &str, sql: &'static str) -> usize {
    let mut jars = jars.clone();
    for who in ["ann", "bob", "dan", "lead"] {
        jars.insert(who, logged_in(site, who).await);
    }
    let mut seen = 0;
    for line in golden.lines() {
        let jar = line.split('\t').next().unwrap();
        let line = if line.contains("nonce=own") {
            let (_, said) = post(site, &jars[jar], ("ext_staff", "op=nonce")).await;
            let nonce = said.split('"').nth(3).unwrap();
            line.replacen("nonce=own", &format!("nonce={nonce}"), 1)
        } else {
            line.to_string()
        };
        let one = ("ext_staff", line.as_str(), sql);
        seen += played(site, config, &jars, one).await;
    }
    seen
}

/// Every line of `reference/shop-staff/customers.list`: who gives a customer
/// a new address or password, whom they may not, and what the customer signs
/// in with after.
#[tokio::test(flavor = "multi_thread")]
async fn a_customer_is_changed_as_php_changes_them() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins, config, jars) = with_customers(dir.path()).await;
    let golden = include_str!("../../../../../tests/golden/extension-staff-customers.tsv");
    let seen = staffed((&site, &config, &jars), golden, CUSTOMER_ROWS).await;
    assert_eq!(seen, 31);
}

/// Every line of `reference/shop-staff/deletes.list`: a customer deleted, with
/// what they wrote trashed or left to someone, and whom no one deletes.
#[tokio::test(flavor = "multi_thread")]
async fn a_customer_is_deleted_as_php_deletes_them() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins, config, jars) = with_customers(dir.path()).await;
    let wrote = include_str!("../../../../../../../reference/shop-staff/deletes.sql");
    raw_sql(&config, wrote).await;
    let golden = include_str!("../../../../../tests/golden/extension-staff-deletes.tsv");
    let seen = staffed((&site, &config, &jars), golden, DELETE_ROWS).await;
    assert_eq!(seen, 26);
}

/// Every line of `reference/shop-staff/registered.list`: a deleted customer's
/// posts of an extension's types, one with authors and one without.
#[tokio::test(flavor = "multi_thread")]
async fn a_customer_s_registered_posts_go_as_php_deletes_them() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins, config, jars) = with_customers(dir.path()).await;
    let wrote = include_str!("../../../../../../../reference/shop-staff/registered.sql");
    raw_sql(&config, wrote).await;
    hyscribe_db::cache::flush(&config);
    let golden = include_str!("../../../../../tests/golden/extension-staff-registered.tsv");
    let seen = staffed((&site, &config, &jars), golden, DELETE_ROWS).await;
    assert_eq!(seen, 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn user_deletions_take_registered_posts_from_every_entry_point() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins, config, jars) = with_customers(dir.path()).await;
    let wrote = include_str!("../../../../../../../reference/shop-staff/registered.sql");
    raw_sql(&config, wrote).await;
    hyscribe_db::cache::flush(&config);
    let admin = jars["administrator"].as_str();

    let nonce = session_nonce(&site, admin, "ext_staff").await;
    for fields in ["id=8601", "id=8604 & heir=1"] {
        let form = format!("op=delete & {fields} & nonce={nonce}");
        let (status, answer) = post(&site, admin, ("ext_staff", &form)).await;
        assert_eq!(status, 200);
        assert_eq!(answer, r#"{"answer":"done"}"#);
    }

    let nonce = session_nonce(&site, admin, "wp_rest").await;
    let target = "/?rest_route=/wp/v2/users/702&force=true&reassign=false";
    let headers = [("cookie", admin), ("x-wp-nonce", nonce.as_str())];
    let (status, _, body) = super::headers::asked_with(&site, "DELETE", target, &headers).await;
    assert_eq!(status, 200, "{body}");

    let nonce = session_nonce(&site, admin, "bulk-users").await;
    let url = format!("/hs-admin/users?action=delete&user=704&_wpnonce={nonce}");
    let page = page_of(super::live(&site, &url, admin).await).await;
    assert!(page.contains("name='reassign_user[704]'"), "{page}");
    let nonce = session_nonce(&site, admin, "delete-users").await;
    for fields in [
        "users[]=703&delete_option[703]=delete",
        "users[]=704&delete_option[704]=delete&users[]=8606&delete_option[8606]=reassign&reassign_user[8606]=1",
    ] {
        let form = format!("action=dodelete&_wpnonce={nonce}&{fields}");
        let response = super::posted(&site, "/hs-admin/users", admin, form).await;
        assert_eq!(response.status(), 302);
    }

    let sql = "SELECT CONCAT_WS('|', ID, post_author, post_status) FROM wp_posts \
               WHERE post_type IN ('ext_ticket', 'ext_lease') ORDER BY ID";
    let rows = hyscribe_testkit::writes::read_sql(&config, sql.into()).await;
    assert_eq!(
        rows.unwrap(),
        [
            "7023|702|private",
            "7033|703|private",
            "7043|704|private",
            "86013|8601|private",
            "86041|1|publish",
            "86042|1|draft",
            "86043|1|private",
            "86061|1|publish",
            "86062|1|draft",
            "86063|1|private",
        ]
    );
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

/// The hooks before a REST request's nonce is checked run as the cookie's
/// user and make no page for them; the hooks of core's own routes run as the
/// user the check left.
#[tokio::test(flavor = "multi_thread")]
async fn a_rest_request_s_hooks_have_the_user_its_nonce_left() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins, config, jars) = with_people(dir.path(), "SELECT 1").await;
    let read = |sql: &str| hyscribe_testkit::writes::read_sql(&config, sql.to_string());
    let admin = jars["administrator"].as_str();
    let nonce = session_nonce(&site, admin, "wp_rest").await;
    let early = "/?rest_route=/wp/v2/types/post&ext_life=page";
    assert_eq!(super::live(&site, early, admin).await.status(), 200);
    rest_body(&site, early, (admin, &nonce)).await;
    let log = "SELECT option_value FROM wp_options WHERE option_name = 'ext_life'";
    let log = read(log).await.unwrap().join("\n");
    assert_eq!(log, "wp_loaded denied\nrest_api_init denied\n".repeat(2));
    let pages = "SELECT ID FROM wp_posts WHERE post_title = 'Early'";
    assert!(read(pages).await.unwrap().is_empty());
    let post = "/?rest_route=/wp/v2/posts/1&ext_life=user";
    let unchecked = page_of(super::live(&site, post, admin).await).await;
    assert!(unchecked.contains("<!-- user 0 -->"), "{unchecked}");
    let checked = rest_body(&site, post, (admin, &nonce)).await;
    assert!(checked.contains("<!-- user 1 -->"), "{checked}");
}
