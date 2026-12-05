// SPDX-License-Identifier: AGPL-3.0-or-later

//! The front end's toolbar as each role shows it, against
//! `reference/admin-bar/front-golden.sh`.

use std::collections::HashMap;
use std::sync::Arc;

use super::private_views::{database, execute, logged_in, site};
use super::{answer_with, as_wordpress, fixture_config};
use crate::admin::tests::{SAVES, sha256};
use crate::router;

/// Our page as PHP's: hs-admin's screens and login under WordPress's
/// files, and the logout link's nonce as the golden masks it.
pub(crate) fn as_php(page: &str) -> String {
    let mut out = String::new();
    let mut rest = page;
    while let Some((head, tail)) = rest.split_once("/hs-admin/") {
        out.push_str(head);
        out.push_str("/wp-admin/");
        let end = tail
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
            .unwrap_or(tail.len());
        let (file, tail) = tail.split_at(end);
        out.push_str(file);
        if !file.is_empty() && !tail.starts_with(['.', '/']) {
            out.push_str(".php");
        }
        rest = tail;
    }
    out.push_str(rest);
    let out = out.replace("/hs-login", "/wp-login.php");
    let mut masked = String::new();
    let mut rest = out.as_str();
    while let Some((head, tail)) = rest.split_once("_wpnonce=") {
        masked.push_str(head);
        masked.push_str("_wpnonce=%nonce%");
        rest = tail.get(10..).unwrap();
    }
    masked.push_str(rest);
    masked
}

/// Each role's page of each path of `reference/admin-bar/front.list`, with
/// the toolbar on, is PHP's, as is the status.
#[tokio::test(flavor = "multi_thread")]
async fn the_toolbar_is_php_s() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    execute(
        &db,
        include_str!("../../../../reference/admin-bar/front.sql"),
    )
    .await;
    let dir = tempfile::tempdir().unwrap();
    let golden = include_str!("../../tests/golden/admin-bar-front.tsv");
    // PHP's pages, when recorded here, to show where ours differ.
    let raw = std::fs::read_to_string("../../target/pages/admin-bar-front.tsv").unwrap_or_default();
    let mut sites = HashMap::new();
    let mut jars = HashMap::new();
    let mut failures = Vec::new();
    for (at, line) in golden.lines().enumerate() {
        let fields: Vec<&str> = line.split('\t').collect();
        let login = match fields[0] {
            "administrator" => "admin",
            role => role,
        };
        let options = fields[1];
        if !sites.contains_key(options) {
            sites.insert(options, site(&db, dir.path(), options).await);
        }
        let site = &sites[options];
        if !jars.contains_key(login) {
            jars.insert(login, logged_in(site, login).await);
        }
        let path = String::from_utf8(hyscribe_testkit::unhex(fields[2])).unwrap();
        let reply = answer_with(router(Arc::clone(site)), "GET", &path, &jars[login]).await;
        let page = as_php(&as_wordpress(reply.body));
        if reply.status.as_str() != fields[3] || sha256(&page) != fields[4] {
            let php = raw.lines().nth(at).and_then(|l| l.split('\t').nth(4));
            let php = php.map(|hex| String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap());
            let differ = php.map(|php| super::first_difference(&php, &page));
            failures.push(format!(
                "{login} {options} {path}: {} {differ:?}",
                reply.status
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), 80);
    let site = &sites[""];
    // An embed, whose sharing dialog differs on every view, shows none.
    let embed = "/?p=908&embed=true";
    let reply = answer_with(router(Arc::clone(site)), "GET", embed, &jars["admin"]).await;
    assert_eq!(reply.status, axum::http::StatusCode::OK);
    assert!(!reply.body.contains("wpadminbar") && !reply.body.contains("admin-bar"));
    // A phone's toolbar has the `mobile` class, by its user agent or its
    // hint.
    for (name, value) in [
        ("user-agent", "Mozilla/5.0 (iPhone) Mobile/15E148"),
        ("sec-ch-ua-mobile", "?1"),
    ] {
        let asked = axum::http::Request::builder()
            .uri("/")
            .header(axum::http::header::COOKIE, &jars["admin"])
            .header(name, value)
            .body(axum::body::Body::empty())
            .unwrap();
        let response = tower::ServiceExt::oneshot(router(Arc::clone(site)), asked)
            .await
            .unwrap();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body = String::from_utf8(body.to_vec()).unwrap();
        assert!(
            body.contains("<div id=\"wpadminbar\" class=\"nojq nojs mobile\">"),
            "{name}"
        );
    }
}

/// A failed read of the logged in user leaves the request a visitor's.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_user_read_is_a_visitor() {
    let mut config = fixture_config();
    config.prefix = hyscribe_config::Prefix::new("missing_").unwrap();
    let ok = hyscribe_db::Db::connect(&fixture_config()).await.unwrap();
    let mut site = crate::Site::load(ok, None, None).await.unwrap();
    site.db = hyscribe_db::Db::connect(&config).await.unwrap();
    let site = Arc::new(site);
    assert!(crate::viewer::of_user(&site, 1).await.is_none());
}

/// A classic page's toolbar is empty for a user who turns it off, and a
/// failed read of the user leaves it empty and fails the page.
#[tokio::test(flavor = "multi_thread")]
async fn a_classic_toolbar_needs_the_user_and_a_read() {
    use hyscribe_render::site::{ClassicBar, Request, Site as _};
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(&db, dir.path(), "").await;
    let off = crate::viewer::of_user(&site, 704).await.unwrap();
    assert!(!off.toolbar);
    execute(
        &db,
        include_str!("../../../../reference/admin-bar/front.sql"),
    )
    .await;
    let on = crate::viewer::of_user(&site, 1).await.unwrap();
    assert!(on.toolbar);
    let mut config = fixture_config();
    config.prefix = hyscribe_config::Prefix::new("missing_").unwrap();
    let mut broken = crate::Site::load(
        hyscribe_db::Db::connect(&fixture_config()).await.unwrap(),
        None,
        None,
    )
    .await
    .unwrap();
    broken.db = hyscribe_db::Db::connect(&config).await.unwrap();
    let broken = Arc::new(broken);
    let answers = tokio::task::spawn_blocking(move || {
        let handle = tokio::runtime::Handle::current();
        let bar = |site: &Arc<crate::Site>, viewer: &Arc<crate::viewer::Viewer>| {
            let mut reads = crate::reads::Reads::new(site, handle.clone());
            reads.read_page_as(Some(viewer.clone()));
            let bar = reads.toolbar(&Request::default(), &ClassicBar::default());
            (bar, reads.finish().is_err())
        };
        [bar(&site, &off), bar(&site, &on), bar(&broken, &on)]
    })
    .await
    .unwrap();
    assert_eq!(answers[0], (String::new(), false));
    assert!(answers[1].0.contains("wpadminbar") && !answers[1].1);
    assert_eq!(answers[2], (String::new(), true));
}

/// The Customizer's address is the page's, on the scheme of a site served
/// over HTTPS.
#[tokio::test(flavor = "multi_thread")]
async fn the_customizer_opens_the_page_on_an_https_site() {
    use hyscribe_render::site::{ClassicBar, Request, Site as _};
    let _saves = SAVES.lock().await;
    let db = database().await;
    execute(
        &db,
        include_str!("../../../../reference/admin-bar/front.sql"),
    )
    .await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(&db, dir.path(), "siteurl=https%3A%2F%2Fexample.test").await;
    let viewer = crate::viewer::of_user(&site, 1).await.unwrap();
    let bar = tokio::task::spawn_blocking(move || {
        let mut reads = crate::reads::Reads::new(&site, tokio::runtime::Handle::current());
        reads.read_page_as(Some(viewer));
        let request = Request {
            uri: b"/?p=1".to_vec(),
            ..Request::default()
        };
        reads.toolbar(&request, &ClassicBar::default())
    })
    .await
    .unwrap();
    assert!(
        bar.contains("customize?url=https%3A%2F%2F127.0.0.1%3A8081%2F%3Fp%3D1"),
        "{bar}"
    );
}
