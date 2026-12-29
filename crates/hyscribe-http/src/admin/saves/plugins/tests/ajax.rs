// SPDX-License-Identifier: AGPL-3.0-or-later

//! What an extension's Ajax action reads, signs and answers with: the
//! `context` calls, `wp_hash()`, a visitor's nonces and a redirect, against
//! PHP's (`reference/rest/ajax.list`), and a visitor's session signed there
//! and read on a page.

use std::sync::Arc;

use super::duplicates::logged_in;
use super::headers::{active, active_with, asked_with, hooks};
use super::*;
use crate::admin::tests::{SAVES, page_of};

const AJAX: &str = "/hs-admin/admin-ajax";

/// The value `name` among the page context the test extension adds to `body`.
fn value(body: &str, name: &str) -> Option<String> {
    let lead = format!("ext-{name}-");
    let (_, rest) = body.split_once(&lead)?;
    let hex = rest.split(['"', ' ']).next().unwrap();
    Some(String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap())
}

/// `form` posted to `admin-ajax.php` with `cookies`.
async fn posted(site: &Arc<crate::Site>, cookies: &str, form: &str) -> axum::response::Response {
    let kind = ("application/x-www-form-urlencoded", form.into());
    posted_as(site, AJAX, cookies, kind).await
}

#[tokio::test(flavor = "multi_thread")]
async fn an_ajax_action_reads_and_redirects_as_in_php() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, admin, _plugins, config) = active(dir.path(), false).await;
    let state = include_str!("../../../../../../../reference/rest/ajax.sql");
    for sql in [
        include_str!("../../../../../../../reference/rest/users.sql"),
        state.split("\n-- cleanup\n").next().unwrap(),
    ] {
        raw_sql(&config, sql).await;
    }
    hyscribe_db::cache::flush(&config);
    let site = Arc::try_unwrap(site).ok().unwrap();
    let limits = hyscribe_config::LoginLimits {
        address: 100,
        ..hyscribe_config::LoginLimits::default()
    };
    let site = Arc::new(site.with_login_limits(limits));
    let mut who = std::collections::BTreeMap::from([
        ("visitor", (0, String::new())),
        ("administrator", (1, admin)),
    ]);
    for (login, user) in [
        ("editor", 701),
        ("author", 702),
        ("contributor", 703),
        ("subscriber", 704),
    ] {
        who.insert(login, (user, logged_in(&site, login).await));
    }
    let hex = |text: &str| -> String { text.bytes().map(|b| format!("{b:02x}")).collect() };
    let golden = include_str!("../../../../../../hyscribe-rest/tests/golden/ajax.tsv");
    let mut seen = 0;
    for mut case in hyscribe_testkit::rest_cases(golden) {
        let (user, cookies) = &who[case.who.as_str()];
        let mut body = String::from_utf8(case.body.clone()).unwrap();
        body = body.replace(&hex("/wp-admin/admin-ajax.php"), &hex(AJAX));
        case.body = body.into_bytes();
        for line in &mut case.headers {
            *line = hyscribe_testkit::hs_admin_page(line);
        }
        basics_are_php_s(&site, &case, (*user, cookies, ""), dir.path()).await;
        seen += 1;
    }
    assert_eq!(seen, 6 * 5);
    // On a page the locale is the site's, whatever the user's own.
    hooks(&config, "context").await;
    let page = page_of(live(&site, "/", &who["author"].1).await).await;
    let locales = value(&page, "locales").unwrap();
    assert!(locales.ends_with(" en_US"), "{locales}");
}

/// A visitor's session as a shop keeps it: the cookie an Ajax action set and
/// the hash it signed are what a page reads and signs; the redirect carries
/// the cookie too.
#[tokio::test(flavor = "multi_thread")]
async fn a_visitor_s_session_signed_in_ajax_holds_on_a_page() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, admin, _plugins, config) = active(dir.path(), false).await;
    hooks(&config, "context").await;
    let answer = page_of(posted(&site, "", "action=ext_context").await).await;
    let (_, _, page) = asked_with(&site, "GET", "/", &[]).await;
    let signed = value(&answer, "hash").unwrap();
    assert_eq!(value(&page, "hash"), Some(signed));
    let moved = posted(&site, "", "action=ext_context&to=/cart/").await;
    let headers = moved.headers();
    let cookie = headers["set-cookie"].to_str().unwrap();
    assert!(cookie.starts_with("ext_c_1=moved;"), "{cookie}");
    assert_eq!(headers["x-redirect-by"], "HyScribe Test");
    // A host of the manifest's `redirect_hosts` the site's owner approved.
    let pay = "https://pay.example.com/x";
    let away = posted(&site, "", &format!("action=ext_context&to={pay}")).await;
    assert_eq!(away.headers()["location"], pay);
    for cookies in ["", &admin] {
        let form = "action=ext_context&safe=1&status=307&to=https://evil.example/cart/";
        let refused = posted(&site, cookies, form).await;
        assert_eq!(refused.status(), 307);
        let headers = refused.headers();
        assert_eq!(headers["location"], "http://127.0.0.1:8081/hs-admin/");
        assert_eq!(headers["x-redirect-by"], "WordPress");
        assert_eq!(headers["x-robots-tag"], "noindex");
        assert_eq!(headers["x-content-type-options"], "nosniff");
        assert_eq!(headers["content-type"], "text/html; charset=UTF-8");
        assert!(page_of(refused).await.is_empty());
    }
}

/// The limits of a page hold in Ajax: no hash under a scheme the manifest
/// does not name, and no token without `salt_hmac`.
#[tokio::test(flavor = "multi_thread")]
async fn an_ajax_action_has_a_page_s_permissions() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let manifest = MANIFEST.replace("hash_schemes = [\"ext_scheme\"]\n", "");
    assert_ne!(manifest, MANIFEST);
    let (site, _, _plugins, _) = active_with(dir.path(), false, &manifest).await;
    let answer = page_of(posted(&site, "", "action=ext_context").await).await;
    assert!(value(&answer, "hash").is_some());
    let own = value(&answer, "hash_scheme").unwrap();
    assert!(own.contains("Denied("), "{own}");
    let manifest = MANIFEST.replace("salt_hmac = true\n", "");
    assert_ne!(manifest, MANIFEST);
    let dir = tempfile::tempdir().unwrap();
    let (site, _, _plugins, _) = active_with(dir.path(), false, &manifest).await;
    let refused = posted(&site, "", "action=ext_context").await;
    // The call's error ends the callback, which answers nothing.
    assert_eq!(page_of(refused).await, "0");
}
