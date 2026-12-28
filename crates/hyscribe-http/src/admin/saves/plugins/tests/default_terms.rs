// SPDX-License-Identifier: AGPL-3.0-or-later

//! What a request writes of the default terms of taxonomies an extension
//! registers, against PHP's rows (`reference/default-terms/golden.sh`).

use std::fmt::Write as _;

use super::*;
use crate::admin::tests::{SAVES, page_of};
use axum::http::{StatusCode, header};
use axum::response::Response;

const CASES: &str = include_str!("../../../../../../../reference/default-terms/cases.list");
const ROWS: &str = include_str!("../../../../../../../reference/default-terms/rows.sql");
const LEFT: &str = include_str!("../../../../../tests/golden/default-terms.tsv");

fn saves() -> hyscribe_config::Database {
    hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    }
}

/// The default install with the test extension active, `classic` as its
/// `ext_classic` and `setup` run.
async fn load(classic: &str, setup: &str) {
    let config = saves();
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let classic = classic.replace('\\', "\\\\").replace('\'', "''");
    let mut sql = format!(
        "UPDATE wp_options SET option_value = 'a:1:{{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}}' WHERE option_name = 'active_plugins';\n\
         INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_classic', '{classic}', 'auto');\n"
    );
    if setup != "-" {
        writeln!(sql, "{setup};").unwrap();
    }
    raw_sql(&config, &sql).await;
}

async fn rows() -> Vec<String> {
    let config = saves();
    let rows = hyscribe_testkit::writes::read_sql(&config, ROWS.to_string());
    rows.await.unwrap()
}

/// `target` as a visitor asks for it, or posts `form` to it.
async fn answered(site: &std::sync::Arc<crate::Site>, target: &str, form: &str) -> Response {
    let method = if form.is_empty() { "GET" } else { "POST" };
    let request = axum::http::Request::builder()
        .method(method)
        .uri(target.replace("/wp-admin/admin-ajax.php", "/hs-admin/admin-ajax"))
        .header(header::HOST, "127.0.0.1:8081")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(axum::body::Body::from(form.to_string()))
        .unwrap();
    let response = tower::ServiceExt::oneshot(crate::live(site.clone()), request);
    response.await.unwrap()
}

/// The status of [`answered`] without a form.
async fn asked(site: &std::sync::Arc<crate::Site>, target: &str) -> StatusCode {
    answered(site, target, "").await.status()
}

async fn site(
    writer: Option<Writer>,
    dir: &Path,
) -> (std::sync::Arc<crate::Site>, tempfile::TempDir) {
    let name = hyscribe_testkit::saves::name();
    let (site, _, plugins) = served_with(name, writer, dir, &classic::core_types()).await;
    (site, plugins)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_creates_the_default_terms_php_creates() {
    let _saves = SAVES.lock().await;
    let mut wrong = String::new();
    let mut seen = 0;
    load("{}", "-").await;
    let writer = Writer::open(&saves(), hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins) = site(writer, dir.path()).await;
    // Two terms for one taxonomy: PHP creates both on every request, and
    // HyScribe that of the taxonomy as it was registered last.
    let twice = |line: &str| line.starts_with("two-names\t");
    let cases = CASES
        .lines()
        .filter(|line| !line.starts_with('#') && !twice(line));
    for line in cases {
        let fields: Vec<&str> = line.split('\t').collect();
        let [case, classic, setup, target, ref form @ ..] = fields[..] else {
            panic!("{line}");
        };
        let form = form.first().copied().unwrap_or_default();
        seen += 1;
        load(classic, setup).await;
        let start = format!("{case}\t");
        let php = LEFT.lines().filter_map(|row| row.strip_prefix(&start));
        let (again, first): (Vec<&str>, Vec<&str>) =
            php.partition(|row| row.starts_with("again\t"));
        let again = again.iter().filter_map(|row| row.strip_prefix("again\t"));
        let again: Vec<&str> = again.collect();
        // The second finds a default term and writes none.
        let again = if again.is_empty() { &first } else { &again };
        for (time, php) in [("first", &first), ("again", again)] {
            let answer = answered(&site, target, form).await;
            let mut ours = rows().await;
            if !form.is_empty() {
                ours.insert(0, format!("answer|{}", page_of(answer).await));
            }
            if ours != *php {
                writeln!(
                    wrong,
                    "== {case} {time}\n  php:  {php:#?}\n  ours: {ours:#?}"
                )
                .unwrap();
            }
        }
    }
    load("{}", "-").await;
    assert!(wrong.is_empty(), "\n{wrong}");
    assert_eq!(seen, 43);
}

const GENERAL: &str = r#"{"@core":[["ext_topic",["post"],{"default_term":"General"}]]}"#;

/// Requests at the same time create one term, and shadow mode none.
#[tokio::test(flavor = "multi_thread")]
async fn a_default_term_is_created_by_one_request() {
    let _saves = SAVES.lock().await;
    load(GENERAL, "-").await;
    let dir = tempfile::tempdir().unwrap();
    let (shadow, _plugins) = site(None, dir.path()).await;
    asked(&shadow, "/").await;
    assert_eq!(rows().await, ["posts|1|1"]);
    let writer = Writer::open(&saves(), hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins) = site(writer, dir.path()).await;
    let asking = (0..4).map(|_| {
        let site = site.clone();
        tokio::spawn(async move { asked(&site, "/").await })
    });
    for asked in asking.collect::<Vec<_>>() {
        assert_eq!(asked.await.unwrap(), StatusCode::OK);
    }
    let terms = rows().await;
    let terms = terms.iter().filter(|row| row.starts_with("term|"));
    assert_eq!(terms.count(), 1);
    load("{}", "-").await;
}

/// A term that cannot be written leaves the page served and nothing written.
#[tokio::test(flavor = "multi_thread")]
async fn a_default_term_that_fails_leaves_the_page() {
    let _saves = SAVES.lock().await;
    load(GENERAL, "-").await;
    let missing = hyscribe_config::Database {
        prefix: hyscribe_config::Prefix::new("missing_").unwrap(),
        ..saves()
    };
    let writer = Writer::open(&missing, hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins) = site(writer, dir.path()).await;
    assert_eq!(asked(&site, "/").await, StatusCode::OK);
    assert_eq!(rows().await, ["posts|1|1"]);
    load("{}", "-").await;
}
