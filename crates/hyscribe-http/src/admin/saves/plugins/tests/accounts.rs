// SPDX-License-Identifier: AGPL-3.0-or-later

//! A visitor's account through the test extension (the SDK's `users`), as
//! a shop's checkout and account pages change it, against PHP's
//! (`reference/accounts/golden.sh`): the answers, the login cookies and the
//! rows of `wp_users` and `wp_usermeta`.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::http::{HeaderMap, StatusCode, header};
use hyscribe_config::{Database, LoginLimits, PageCache};
use hyscribe_phpser::{rawurlencode, unserialize};
use tower::ServiceExt;

use super::headers::{active, asked_with, hooks, public};
use super::*;
use crate::Site;
use crate::admin::tests::{SAVES, page_of};
use crate::login::Names;

const AJAX: &str = "/hs-admin/admin-ajax";

/// The visitors, by name, with the cookies each keeps.
type Jars = BTreeMap<String, BTreeMap<String, String>>;

/// `form`'s fields, ` & ` between them, posted by the visitor `jar`, whose
/// cookies the answer changes; `-` keeps none.
async fn post(
    site: &Arc<Site>,
    jars: &mut Jars,
    jar: &str,
    form: &str,
) -> (StatusCode, HeaderMap, String) {
    let fields = form.split(" & ").map(|field| {
        let (name, value) = field.split_once('=').unwrap();
        format!(
            "{name}={}",
            String::from_utf8(rawurlencode(value.as_bytes())).unwrap()
        )
    });
    let body = format!(
        "action=ext_account&{}",
        fields.collect::<Vec<_>>().join("&")
    );
    let kept = jars.entry(jar.into()).or_default();
    let cookies: Vec<_> = kept.iter().map(|(n, v)| format!("{n}={v}")).collect();
    let request = axum::http::Request::builder()
        .method("POST")
        .uri(AJAX)
        .header(header::HOST, "127.0.0.1:8081")
        .header(header::COOKIE, cookies.join("; "))
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(axum::body::Body::from(body))
        .unwrap();
    let response = crate::live(Arc::clone(site)).oneshot(request).await;
    let response = response.unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    for line in headers.get_all(header::SET_COOKIE) {
        let line = line.to_str().unwrap();
        let (name, value) = line.split(';').next().unwrap().split_once('=').unwrap();
        match line.contains("Max-Age=0") {
            _ if jar == "-" => {}
            true => drop(kept.remove(name)),
            false => drop(kept.insert(name.into(), value.into())),
        }
    }
    (status, headers, page_of(response).await)
}

/// What the login cookies end as, as the oracle writes it.
fn cookies(site: &Site, headers: &HeaderMap) -> String {
    let names = Names::new(site);
    let mut ends: BTreeMap<&str, &str> = BTreeMap::new();
    for line in headers.get_all(header::SET_COOKIE) {
        let line = line.to_str().unwrap();
        assert!(line.contains("; HttpOnly"), "{line}");
        let name = line.split('=').next().unwrap();
        let kind = match name {
            name if name == names.logged_in() => "logged_in",
            name if name == names.auth(false) || name == names.auth(true) => "auth",
            other => panic!("{other} is no login cookie"),
        };
        let age = line.split_once("Max-Age=").map(|(_, age)| {
            let age = age.split(';').next().unwrap();
            age.parse::<u64>().unwrap()
        });
        let life = match age {
            None => "session",
            Some(0) => "cleared",
            Some(1_209_600..) => "kept",
            Some(age) => panic!("{age}"),
        };
        ends.insert(kind, life);
    }
    let ends: Vec<_> = ends.iter().map(|(k, life)| format!("{k} {life}")).collect();
    ends.join(" ")
}

async fn rows(config: &Database) -> String {
    let sql = include_str!("../../../../../../../reference/accounts/rows.sql");
    let rows = hyscribe_testkit::writes::read_sql(config, sql.into());
    rows.await.unwrap().join(" ~ ")
}

/// The shop's site with the limits lifted, as the oracle has none.
async fn open(dir: &Path) -> (Arc<Site>, tempfile::TempDir, Database) {
    let (site, _, plugins, config) = active(dir, false).await;
    let limits = LoginLimits {
        address: 100,
        registrations: None,
        ..LoginLimits::default()
    };
    let site = Arc::try_unwrap(site).ok().unwrap();
    (Arc::new(site.with_login_limits(limits)), plugins, config)
}

/// Every line of `reference/accounts/cases.list`: PHP's answer, login
/// cookies and rows. A visitor who logs out is sent no cookie to clear, as
/// they have none.
#[tokio::test(flavor = "multi_thread")]
async fn a_shop_s_accounts_are_php_s() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins, config) = open(dir.path()).await;
    let golden = include_str!("../../../../../tests/golden/extension-accounts.tsv");
    let mut jars = Jars::new();
    let mut seen = 0;
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        if let ["SQL", sql] = fields[..] {
            raw_sql(&config, sql).await;
            continue;
        }
        let [jar, form, status, answer, php, stored] = fields.try_into().unwrap();
        let (ours, headers, body) = post(&site, &mut jars, jar, form).await;
        assert_eq!((ours.as_str(), body.as_str()), (status, answer), "{form}");
        let php = if (jar, form) == ("-", "op=logout") {
            ""
        } else {
            php
        };
        assert_eq!(cookies(&site, &headers), php, "{form}");
        assert_eq!(rows(&config).await, stored, "{form}");
        for secret in ["$wp$", "$2y$"] {
            assert!(!body.contains(secret), "{form}");
        }
        seen += 1;
    }
    assert_eq!(seen, 31);
    // The password as typed at checkout is the login screen's.
    let form = "log=ann&pwd=Third";
    let login = crate::login::tests::send(&site, "POST", "/hs-login", "", form).await;
    assert_eq!(login.status, StatusCode::FOUND);
}

/// A session starts for no one the request names: not for the
/// administrator, nor for an account created in a request before.
#[tokio::test(flavor = "multi_thread")]
async fn no_session_starts_for_an_account_named() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins, config) = open(dir.path()).await;
    let mut jars = Jars::new();
    post(&site, &mut jars, "-", "op=role").await;
    let ann = "op=create & user_login=ann & user_pass=x & user_email=ann@shop.test";
    let (_, _, created) = post(&site, &mut jars, "-", ann).await;
    assert_eq!(created, r#"{"answer":"done"}"#);
    let sql = "SELECT ID FROM wp_users WHERE user_login = 'ann'";
    let ids = hyscribe_testkit::writes::read_sql(&config, sql.into());
    let ann = ids.await.unwrap().remove(0);
    for id in ["1", "0", ann.as_str()] {
        let (_, headers, said) =
            post(&site, &mut jars, "bob", &format!("op=session & id={id}")).await;
        assert!(said.contains("Denied"), "{id}: {said}");
        assert!(!headers.contains_key(header::SET_COOKIE), "{id}");
    }
    let (_, _, who) = post(&site, &mut jars, "bob", "op=who").await;
    assert_eq!(who, r#"{"answer":"nobody"}"#);
    // Nor does an account take a role of WordPress's the manifest leaves out.
    let boss = "op=create & role=administrator & user_login=boss & user_pass=x";
    let (_, _, said) = post(&site, &mut jars, "-", boss).await;
    assert_eq!(said, "0", "the callback fails");
    let sql = "SELECT COUNT(*) FROM wp_users";
    let users = hyscribe_testkit::writes::read_sql(&config, sql.into());
    assert_eq!(users.await.unwrap(), ["2"]);
}

/// A page that signs its visitor in is sent to them alone, though the
/// extension would have every cache keep it: neither the page cache nor one
/// in front keeps it, and the next visitor has a session of their own.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_that_signs_in_is_never_kept() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins, config) = open(dir.path()).await;
    let site = Arc::try_unwrap(site).ok().unwrap();
    let on = PageCache {
        on: true,
        ttl: 600,
        max_size: 1 << 30,
        cdn_ttl: Some(300),
    };
    let site = site
        .with_page_cache_in(&dir.path().join("cache"), on)
        .unwrap();
    let site = Arc::new(site);
    let mut jars = Jars::new();
    post(&site, &mut jars, "-", "op=role").await;
    let ann = "op=create & user_login=ann & user_pass=secret & user_email=ann@shop.test";
    post(&site, &mut jars, "-", ann).await;
    hooks(&config, "signon").await;
    let mut sent = Vec::new();
    for _ in 0..2 {
        let (status, headers, _) = asked_with(&site, "GET", "/", &[]).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(cookies(&site, &headers), "auth session logged_in session");
        assert!(!public(&headers), "{headers:?}");
        let control = headers.get(header::CACHE_CONTROL).unwrap();
        assert!(control.to_str().unwrap().contains("no-store"));
        sent.push(headers.get(header::SET_COOKIE).unwrap().clone());
    }
    assert_ne!(sent[0], sent[1]);
    hooks(&config, "-").await;
    let (_, headers, _) = asked_with(&site, "GET", "/", &[]).await;
    assert!(!headers.contains_key(header::SET_COOKIE));
}

/// The new account's role is the one asked for, whatever `default_role` is.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_never_takes_the_default_role() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins, config) = open(dir.path()).await;
    raw_sql(
        &config,
        "UPDATE wp_options SET option_value = 'administrator' WHERE option_name = 'default_role'",
    )
    .await;
    let mut jars = Jars::new();
    post(&site, &mut jars, "-", "op=role").await;
    let ann = "op=create & user_login=ann & user_pass=x & user_email=ann@shop.test";
    post(&site, &mut jars, "-", ann).await;
    let sql =
        "SELECT meta_value FROM wp_usermeta WHERE meta_key = 'wp_capabilities' AND user_id > 1";
    let held = hyscribe_testkit::writes::read_sql(&config, sql.into());
    let held = unserialize(held.await.unwrap()[0].as_bytes()).unwrap();
    assert!(held.get_str("ext_customer").is_some());
    assert_eq!(held.as_array().unwrap().len(), 1);
}
