// SPDX-License-Identifier: AGPL-3.0-or-later

//! A post duplicated for the person using the test extension (`other_posts`,
//! ADR 0036), against PHP's (`reference/duplicate/golden.sh`): the source
//! read only where the person may edit it, the copy written as that person
//! with what they may do, and each refusal.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::http::{StatusCode, header};
use hyscribe_phpser::rawurlencode;
use tower::ServiceExt;

use super::headers::active;
use super::*;
use crate::Site;
use crate::admin::tests::{SAVES, page_of};

const AJAX: &str = "/hs-admin/admin-ajax";

/// The login names of the golden's jars.
const LOGINS: [(&str, &str); 5] = [
    ("administrator", "admin"),
    ("editor", "editor"),
    ("author", "author"),
    ("contributor", "contributor"),
    ("subscriber", "subscriber"),
];

/// The cookies of `login`, signed in at `/hs-login`.
pub(super) async fn logged_in(site: &Arc<Site>, login: &str) -> String {
    let form = format!("log={login}&pwd=reference-only-password");
    let request = axum::http::Request::builder()
        .method("POST")
        .uri("/hs-login")
        .header(header::HOST, "127.0.0.1:8081")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(axum::body::Body::from(form))
        .unwrap();
    let response = crate::live(Arc::clone(site)).oneshot(request).await;
    let response = response.unwrap();
    let pairs = response.headers().get_all(header::SET_COOKIE).iter();
    let pairs = pairs.map(|c| c.to_str().unwrap().split(';').next().unwrap().to_string());
    let cookies: Vec<String> = pairs.collect();
    assert!(cookies.len() > 1, "{login} signed in");
    cookies.join("; ")
}

/// `form`, its fields ` & ` apart, posted with `cookie`.
async fn post(site: &Arc<Site>, cookie: &str, form: &str) -> (StatusCode, String) {
    let fields = form.split(" & ").map(|field| {
        let (name, value) = field.split_once('=').unwrap();
        let value = String::from_utf8(rawurlencode(value.as_bytes())).unwrap();
        format!("{name}={value}")
    });
    let body = format!(
        "action=ext_duplicate&{}",
        fields.collect::<Vec<_>>().join("&")
    );
    let request = axum::http::Request::builder()
        .method("POST")
        .uri(AJAX)
        .header(header::HOST, "127.0.0.1:8081")
        .header(header::COOKIE, cookie)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(axum::body::Body::from(body))
        .unwrap();
    let response = crate::live(Arc::clone(site)).oneshot(request).await;
    let response = response.unwrap();
    let status = response.status();
    (status, page_of(response).await)
}

async fn rows(config: &hyscribe_config::Database) -> String {
    let sql = include_str!("../../../../../../../reference/duplicate/rows.sql");
    let rows = hyscribe_testkit::writes::read_sql(config, sql.into());
    rows.await.unwrap().join(" ~ ")
}

/// The shop's site with the golden's people and posts, and each person's cookies.
async fn open(
    dir: &std::path::Path,
) -> (
    Arc<Site>,
    tempfile::TempDir,
    hyscribe_config::Database,
    BTreeMap<&'static str, String>,
) {
    let (site, _, plugins, config) = active(dir, false).await;
    for sql in [
        include_str!("../../../../../../../reference/rest/users.sql"),
        include_str!("../../../../../../../reference/duplicate/content.sql"),
    ] {
        raw_sql(&config, sql).await;
    }
    hyscribe_db::cache::flush(&config);
    let site = Arc::try_unwrap(site).ok().unwrap();
    let limits = hyscribe_config::LoginLimits {
        address: 100,
        registrations: None,
        ..hyscribe_config::LoginLimits::default()
    };
    let site = Arc::new(site.with_login_limits(limits));
    let mut jars = BTreeMap::new();
    jars.insert("-", String::new());
    for (jar, login) in LOGINS {
        jars.insert(jar, logged_in(&site, login).await);
    }
    (site, plugins, config, jars)
}

/// Every line of `reference/duplicate/cases.list`: PHP's status, answer and
/// rows, for the person who made the request.
#[tokio::test(flavor = "multi_thread")]
async fn a_duplicate_is_php_s() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins, config, jars) = open(dir.path()).await;
    let golden = include_str!("../../../../../tests/golden/extension-duplicates.tsv");
    let mut seen = 0;
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let [jar, form, status, answer, stored] = fields.try_into().unwrap();
        let (ours, body) = post(&site, &jars[jar], form).await;
        assert_eq!(
            (ours.as_str(), body.as_str()),
            (status, answer),
            "{jar} {form}"
        );
        assert_eq!(rows(&config).await, stored, "{jar} {form}");
        seen += 1;
    }
    assert_eq!(seen, 28);
}
