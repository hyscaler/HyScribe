// SPDX-License-Identifier: AGPL-3.0-or-later

//! API clients with WooCommerce's REST API keys, which the host checks for
//! the test extension granted `[rest] api_keys`, against PHP's answers with
//! WooCommerce's own authentication (`reference/clients/golden.sh`): the
//! status, headers and answer of each request and the keys' nonces and last
//! access after it.

use std::sync::Arc;

use axum::http::{HeaderMap, Method, Request, header};
use hyscribe_config::Mode;
use tower::ServiceExt;

use super::*;
use crate::admin::tests::{SAVES, page_of, session_nonce};

/// The headers the oracle keeps, by name.
fn kept(headers: &HeaderMap) -> String {
    const KEPT: [&str; 4] = ["allow", "cache-control", "www-authenticate", "x-wp-nonce"];
    let mut lines: Vec<String> = Vec::new();
    for name in KEPT {
        for value in headers.get_all(name) {
            lines.push(format!("{name}: {}", value.to_str().unwrap()));
        }
    }
    lines.join(" | ")
}

/// Each key's ID, nonces and last access, as the oracle writes them.
async fn keys(config: &hyscribe_config::Database) -> String {
    let rows = rows_of(
        config,
        "SELECT key_id, nonces, last_access FROM wp_woocommerce_api_keys ORDER BY key_id",
    )
    .await;
    let row = |row: Vec<Option<String>>| {
        let fields = row
            .into_iter()
            .map(|value| value.unwrap_or_else(|| "-".into()));
        fields.collect::<Vec<_>>().join(" ~ ")
    };
    rows.into_iter().map(row).collect::<Vec<_>>().join(" | ")
}

/// Every request of `reference/clients/requests.list` answers as PHP's,
/// at the time PHP checked its key, and leaves the keys as PHP left them.
#[tokio::test(flavor = "multi_thread")]
async fn api_clients_are_answered_as_php_answers_them() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    raw_sql(
        &config,
        include_str!("../../../../../../../reference/clients/content.sql"),
    )
    .await;
    let writer = || async { Writer::open(&config, Mode::Primary).await.unwrap() };
    let manifest = MANIFEST
        .replace(
            "namespaces = [\"ext/v1\", \"ext/store\", \"ext-batch/v1\"]",
            "namespaces = [\"ext/v1\", \"ext/store\", \"ext-batch/v1\", \"wc-test/v1\"]\napi_keys = true",
        )
        .replace(
            "own = [\"ext_log\", \"ext_lookup\"]",
            "own = [\"ext_log\", \"ext_lookup\", \"woocommerce_api_keys\"]",
        );
    assert!(manifest.contains("api_keys = true") && manifest.contains("woocommerce_api_keys"));
    let (site, cookies, plugins) = served_with(
        hyscribe_testkit::saves::name(),
        writer().await,
        dir.path(),
        &manifest,
    )
    .await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    // The same site as an HTTPS one, whose keys may come as they are.
    let url = "https://127.0.0.1:8081";
    let (secure, _) =
        crate::admin::tests::logged_in_at(hyscribe_testkit::saves::name(), dir.path(), url).await;
    let secure = Arc::try_unwrap(secure).ok().unwrap();
    let secure = secure
        .with_extensions(plugins.path(), plugins.path())
        .with_writer(writer().await);
    let secure = Arc::new(secure);
    let golden = include_str!("../../../../../tests/golden/clients.tsv");
    let mut seen = 0;
    for line in golden.lines() {
        let [
            scheme,
            method,
            path,
            authorization,
            body,
            time,
            status,
            headers,
            answer,
            after,
        ] = line.split('\t').collect::<Vec<_>>().try_into().unwrap();
        let site = if scheme == "https" { &secure } else { &site };
        raw_sql(
            &config,
            include_str!("../../../../../../../reference/clients/keys.sql"),
        )
        .await;
        let mut request = Request::builder()
            .method(Method::from_bytes(method.as_bytes()).unwrap())
            .uri(path)
            .header(header::HOST, "127.0.0.1:8081");
        if authorization != "-" {
            request = request.header(header::AUTHORIZATION, authorization);
        }
        let body = match body {
            "-" => axum::body::Body::empty(),
            form => {
                let kind = "application/x-www-form-urlencoded";
                request = request.header(header::CONTENT_TYPE, kind);
                axum::body::Body::from(form.to_string())
            }
        };
        let request = request.body(body).unwrap();
        // No time where PHP answers before it checks a key.
        let now = time.parse().unwrap_or(1_797_902_608);
        let sent = crate::live(Arc::clone(site)).oneshot(request);
        let response = crate::tests::PINNED_NOW.scope(now, sent).await.unwrap();
        let got = (
            response.status().as_str().to_owned(),
            kept(response.headers()),
            page_of(response).await,
            keys(&config).await,
        );
        let wanted = [status, headers, answer, after].map(String::from);
        assert_eq!(<[String; 4]>::from(got), wanted, "{scheme} {method} {path}");
        seen += 1;
    }
    assert_eq!(seen, 32);
    raw_sql(&config, "DROP TABLE wp_woocommerce_api_keys").await;
}
