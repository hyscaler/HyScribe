// SPDX-License-Identifier: AGPL-3.0-or-later

//! The upgrade screen and the admin's redirect to it against what PHP 7.2
//! answers (`reference/upgrade/golden.sh`), over the plain 7.1.3 install,
//! and the next admin page after the upgrade
//! (`reference/writes/actions-upgrade.php`).

use std::sync::Arc;

use hyscribe_config::{Database, Mode};
use hyscribe_db::Writer;
use hyscribe_testkit::writes::{check_writes, load_install, run_sql};
use hyscribe_testkit::{fixture_database, hs_admin_page, unhex};

use super::{needed, upgraded};
use crate::Site;
use crate::admin::saves::tests::hs;
use crate::admin::tests::{SAVES, location, page_of, send};

const GOLDEN: &str = include_str!("../../../tests/golden/upgrade.tsv");

/// `wordpress_saves`, holding the install `version` afresh.
async fn saves(version: &str) -> Database {
    let db = Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    load_install(&db, version).await.unwrap();
    db
}

/// The default install again, as the tests that follow expect to find it.
async fn restore() {
    let db = Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
}

/// A site over `db`, with a writer in primary mode or without one.
async fn site_over(db: &Database, writer: bool) -> Arc<Site> {
    let url = Some("http://127.0.0.1:8081".to_string());
    let reads = hyscribe_db::Db::connect(db).await.unwrap();
    let site = Site::load(reads, url.clone(), url).await.unwrap();
    let writer = match writer {
        true => Writer::open(db, Mode::Primary).await.unwrap(),
        false => None,
    };
    Arc::new(site.with_writer(writer))
}

/// hs-admin's mark over the WordPress logo `install.css` draws.
const LOGO: &str = "<style>#logo{background-image:url(http://127.0.0.1:8081/hs-admin/images/hyscribe-mark.svg);}</style>\n";

/// PHP's page of the upgrade screen under hs-admin's look: its names and
/// links, and the version the assets print.
fn php_page(body: &str) -> String {
    let version = include_str!("../../../../../wordpress/VERSION").trim();
    let page = body
        .replace("WordPress", "HyScribe")
        .replace("admin-color-modern", "admin-color-hyscribe")
        .replace("?ver=7.2", &format!("?ver={version}"))
        .replacen("</head>", &format!("{LOGO}</head>"), 1);
    hs_admin_page(&hs(&page))
}

/// The request of a golden row under hs-admin's names.
fn request(path: &str) -> String {
    hs(path)
}

/// Each request of the golden, in its order and over the install it began
/// with, answers as PHP 7.2 does: the redirects, the steps, the upgrade.
#[tokio::test(flavor = "multi_thread")]
async fn the_screens_answer_as_php() {
    let _saves = SAVES.lock().await;
    let db = saves("7.1.3").await;
    let mut site = site_over(&db, true).await;
    for line in GOLDEN.lines() {
        let [name, path, status, to, body] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        // Each request begins from the database as the last left it.
        site = Arc::new(site.reloaded().await.unwrap());
        let response = send(&site, "GET", &request(path), "", None).await;
        assert_eq!(response.status().as_str(), status, "{name}");
        if !to.is_empty() {
            let php = hs(to);
            assert_eq!(location(&response), php, "{name}");
            continue;
        }
        let ours = page_of(response).await;
        let php = String::from_utf8(unhex(body)).unwrap();
        let php = if php == "0" { php } else { php_page(&php) };
        assert_eq!(ours, php, "{name}");
    }
    assert!(!needed(&site.reloaded().await.unwrap()));
    restore().await;
}

/// Whether `response` redirects to the upgrade screen.
fn to_upgrade(response: &axum::response::Response) -> bool {
    response
        .headers()
        .get(axum::http::header::LOCATION)
        .is_some_and(|to| to.to_str().unwrap().contains("/hs-admin/upgrade"))
}

/// The redirect waits for no user and leaves a request that posts alone.
#[tokio::test(flavor = "multi_thread")]
async fn only_a_request_posting_nothing_is_redirected() {
    let _saves = SAVES.lock().await;
    let db = saves("7.1.3").await;
    let site = site_over(&db, false).await;
    let form = Some(("application/x-www-form-urlencoded", "a=1"));
    let posted = send(&site, "POST", "/hs-admin/index", "", form).await;
    assert!(!to_upgrade(&posted));
    let empty = Some(("application/x-www-form-urlencoded", ""));
    let nothing = send(&site, "POST", "/hs-admin/index", "", empty).await;
    assert!(location(&nothing).contains("/hs-admin/upgrade?_wp_http_referer="));
    // admin-ajax.php does not load admin.php.
    let ajax = send(&site, "GET", "/hs-admin/admin-ajax", "", None).await;
    assert!(!to_upgrade(&ajax));
    // Nothing is written without a writer: the screen is not ported.
    let screen = send(&site, "GET", "/hs-admin/upgrade", "", None).await;
    assert_eq!(screen.status().as_u16(), 501);
    restore().await;
}

/// A site at 7.2's version is not redirected, and one at another is.
#[tokio::test(flavor = "multi_thread")]
async fn the_version_decides() {
    let _saves = SAVES.lock().await;
    let db = saves("7.1.3-upgraded-7.2").await;
    let site = site_over(&db, false).await;
    assert!(!needed(&site));
    assert!(!upgraded(&site));
    let db = saves("7.1.3").await;
    let site = site_over(&db, false).await;
    assert!(needed(&site));
    restore().await;
}

/// A `Referer` stands in for `_wp_http_referer`, unless it is the request.
#[tokio::test(flavor = "multi_thread")]
async fn the_referer_header_is_the_way_back() {
    let _saves = SAVES.lock().await;
    let db = saves("7.1.3").await;
    let site = site_over(&db, true).await;
    let ask = async |referer: &str| {
        let request = axum::http::Request::builder()
            .uri("/hs-admin/upgrade")
            .header(axum::http::header::HOST, "127.0.0.1:8081")
            .header(axum::http::header::REFERER, referer)
            .body(axum::body::Body::empty())
            .unwrap();
        let response = tower::ServiceExt::oneshot(crate::router(Arc::clone(&site)), request).await;
        page_of(response.unwrap()).await
    };
    let page = ask("http://127.0.0.1:8081/hs-admin/edit?a=1").await;
    assert!(page.contains("backto=http%3A%2F%2F127.0.0.1%3A8081%2Fhs-admin%2Fedit%3Fa%3D1"));
    let page = ask("http://127.0.0.1:8081/hs-admin/upgrade").await;
    assert!(page.contains("backto=\""));
    let page = ask("http://evil.test/x").await;
    assert!(page.contains("backto=\""));
    restore().await;
}

/// The first admin page after the upgrade does what PHP's `admin.php` does:
/// `db_upgraded` set back, to a value that is empty, and autoloaded.
#[tokio::test(flavor = "multi_thread")]
async fn the_next_admin_page_follows_up() {
    let _saves = SAVES.lock().await;
    let db = saves("7.1.3").await;
    let site = site_over(&db, true).await;
    let upgrade = send(&site, "GET", "/hs-admin/upgrade?step=1", "", None).await;
    assert_eq!(upgrade.status().as_u16(), 200);
    let after = site.reloaded().await.unwrap();
    assert!(upgraded(&after));
    // The rows PHP's `admin.php` writes, from the upgraded database.
    check_writes(
        &db,
        "admin-upgrade-next-load",
        async |_| Ok(()),
        async |conn, ()| {
            let writer = Writer::open(&db, Mode::Primary).await.unwrap().unwrap();
            let mut write = writer.begin_on(conn).await.map_err(|e| e.to_string())?;
            let flushed = super::flushed(&mut write).await;
            flushed.map_err(|e| format!("{e:?}"))?;
            write.commit().await.map_err(|e| e.to_string())
        },
    )
    .await
    .unwrap();
    // A page of the admin does it for real, once.
    let now = super::next_load(after).await;
    assert!(!upgraded(&now));
    assert_eq!(
        now.options.get("db_upgraded").map(Vec::as_slice),
        Some(&b""[..])
    );
    let again = super::next_load(now).await;
    assert!(!upgraded(&again));
    restore().await;
}

/// Without a writer the site stays as it is.
#[tokio::test(flavor = "multi_thread")]
async fn a_site_without_a_writer_waits() {
    let _saves = SAVES.lock().await;
    let db = saves("7.1.3-upgraded-7.2").await;
    let set = "UPDATE wp_options SET option_value = '1' WHERE option_name = 'db_upgraded'";
    hyscribe_testkit::writes::run_sql(&db, set.into())
        .await
        .unwrap();
    let site = Arc::try_unwrap(site_over(&db, false).await).ok().unwrap();
    assert!(upgraded(&site));
    assert!(upgraded(&super::next_load(site).await));
    restore().await;
}

/// A database the writer refuses is answered with an error page by the
/// screen, and left as it is by the next admin page's follow-up.
#[tokio::test(flavor = "multi_thread")]
async fn a_database_that_refuses_writes_changes_nothing() {
    let _saves = SAVES.lock().await;
    let db = saves("7.1.3").await;
    let site = site_over(&db, true).await;
    let version = |value: &str| {
        format!("UPDATE wp_options SET option_value = '{value}' WHERE option_name = 'db_version'")
    };
    run_sql(&db, version("1")).await.unwrap();
    let broken = send(&site, "GET", "/hs-admin/upgrade?step=1", "", None).await;
    assert_eq!(broken.status().as_u16(), 500);
    // A statement of the view that fails answers with the error page too.
    let check = "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('_site_transient_update_core', 'x', 'off')";
    let trigger = "CREATE TRIGGER hs_refuse BEFORE DELETE ON wp_options FOR EACH ROW \
                   SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'refused'";
    run_sql(&db, version("64486")).await.unwrap();
    run_sql(&db, check.into()).await.unwrap();
    run_sql(&db, trigger.into()).await.unwrap();
    let refused = send(&site, "GET", "/hs-admin/upgrade", "", None).await;
    assert_eq!(refused.status().as_u16(), 500);
    run_sql(&db, "DROP TRIGGER hs_refuse".into()).await.unwrap();
    let marked = "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('db_upgraded', '1', 'on')";
    run_sql(&db, format!("{}; {marked}", version("64486")))
        .await
        .unwrap();
    let waiting = site.reloaded().await.unwrap();
    assert!(upgraded(&waiting));
    run_sql(&db, version("1")).await.unwrap();
    let after = super::next_load(waiting).await;
    assert!(upgraded(&after));
    restore().await;
}

/// An error at any statement of a view or of the follow-up is returned, and
/// the action is rolled back.
#[tokio::test(flavor = "multi_thread")]
async fn a_failure_at_each_statement_stops_the_action() {
    let _saves = SAVES.lock().await;
    let db = saves("7.1.3").await;
    let writer = Writer::open(&db, Mode::Primary).await.unwrap().unwrap();
    for budget in 0.. {
        let mut write = writer.begin().await.unwrap();
        write.fail_after(budget);
        if super::view(&mut write, true).await.is_ok() {
            break;
        }
    }
    for budget in 0.. {
        let mut write = writer.begin().await.unwrap();
        write.fail_after(budget);
        if super::flushed(&mut write).await.is_ok() {
            break;
        }
    }
    restore().await;
}
