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
    let (served, _plugins) = site(writer, dir.path()).await;
    assert_eq!(asked(&served, "/").await, StatusCode::OK);
    assert_eq!(rows().await, ["posts|1|1"]);
    // The term goes in, and its taxonomy is refused.
    let refuses = "CREATE TRIGGER no_term BEFORE INSERT ON wp_term_taxonomy FOR EACH ROW \
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'refused'";
    load(GENERAL, refuses).await;
    let writer = Writer::open(&saves(), hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (served, _plugins) = site(writer, dir.path()).await;
    assert_eq!(asked(&served, "/").await, StatusCode::OK);
    assert_eq!(rows().await, ["posts|1|1"]);
    load("{}", "-").await;
}

/// The site of `writer`'s database as a request of its own reads it.
async fn read_again(site: &crate::Site) -> crate::Site {
    site.reloaded().await.unwrap()
}

/// A request that finds the default terms as another left them writes nothing
/// and does not read the site again, whatever their names and however the
/// option is stored: PHP inserts a term named with slashes on each.
#[tokio::test(flavor = "multi_thread")]
async fn a_default_term_is_written_once_whatever_its_name() {
    let _saves = SAVES.lock().await;
    let of = |default: &str| {
        format!(r#"{{"@core":[["ext_topic",["post"],{{"default_term":{default}}}]]}}"#)
    };
    for default in [
        r#""General""#,
        r#"{"name":"C:\\\\Temp","slug":"drive"}"#,
        r#""!!""#,
    ] {
        load(&of(default), "-").await;
        let writer = Writer::open(&saves(), hyscribe_config::Mode::Primary)
            .await
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let (served, _plugins) = site(writer, dir.path()).await;
        let site = read_again(&served).await;
        let created = async |site: &crate::Site| {
            let running = crate::extensions::request(site, "/").unwrap();
            crate::extensions::default_terms(site, &running)
                .await
                .is_some()
        };
        assert!(created(&site).await, "{default}");
        let kept = rows().await;
        let terms = kept.iter().filter(|row| row.starts_with("term|"));
        assert_eq!(terms.count(), 1, "{default}");
        // What the site read before it is looked at again in the write.
        assert!(!created(&site).await, "{default}");
        for autoload in ["auto", "off", "no"] {
            let set = format!(
                "UPDATE wp_options SET autoload = '{autoload}' WHERE option_name = 'default_term_ext_topic';"
            );
            raw_sql(&saves(), &set).await;
            let site = read_again(&served).await;
            let option = site.options.get("default_term_ext_topic");
            assert!(option.is_some(), "{default} {autoload}");
            // Kept without asking for the turn to create one.
            let _turn = crate::extensions::CREATING.lock().await;
            assert!(!created(&site).await, "{default} {autoload}");
        }
    }
    load("{}", "-").await;
}

/// A request creates a few default terms, and the next ones the rest.
#[tokio::test(flavor = "multi_thread")]
async fn many_default_terms_are_created_over_several_requests() {
    let _saves = SAVES.lock().await;
    let most = crate::extensions::CREATED_AT_ONCE;
    let own =
        (0..most + 2).map(|at| format!(r#"["ext_pa_{at}",["post"],{{"default_term":"General"}}]"#));
    let own: Vec<String> = own.collect();
    load(&format!(r#"{{"@core":[{}]}}"#, own.join(",")), "-").await;
    let writer = Writer::open(&saves(), hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins) = site(writer, dir.path()).await;
    for expected in [most, most + 2, most + 2] {
        assert_eq!(asked(&site, "/").await, StatusCode::OK);
        let rows = rows().await;
        let terms = rows.iter().filter(|row| row.starts_with("term|"));
        assert_eq!(terms.count(), expected);
    }
    load("{}", "-").await;
}

/// A request waits for its turn to create a default term no longer than its
/// time limit.
#[tokio::test(flavor = "multi_thread")]
async fn the_wait_for_a_default_term_ends_with_the_time_limit() {
    let _saves = SAVES.lock().await;
    load(GENERAL, "-").await;
    let writer = Writer::open(&saves(), hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (served, _plugins) = site(writer, dir.path()).await;
    // Compiled and loaded before the time counts.
    let site = read_again(&served).await;
    let site = std::sync::Arc::new(site.with_time_limit(std::time::Duration::from_secs(3)));
    let turn = crate::extensions::CREATING.lock().await;
    let asking = tokio::spawn({
        let site = site.clone();
        async move { asked(&site, "/").await }
    });
    let answered = tokio::time::timeout(std::time::Duration::from_secs(60), asking).await;
    drop(turn);
    assert_eq!(answered.unwrap().unwrap(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(rows().await, ["posts|1|1"]);
    assert_eq!(asked(&site, "/").await, StatusCode::OK);
    load("{}", "-").await;
}
