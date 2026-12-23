// SPDX-License-Identifier: AGPL-3.0-or-later

//! The block templates and template parts the test extension registers (the
//! SDK's `block_templates`) on a block theme's pages and in the template routes,
//! against PHP's of the plugin it stands in for
//! (`reference/block-templates/golden.sh`).

use sha2::{Digest, Sha256};

use super::*;
use crate::admin::tests::{SAVES, page_of, session_nonce};

/// The golden's rows of `state` that are `kind`, after those two fields.
fn rows<'a>(golden: &'a str, state: &str, kind: &str) -> Vec<Vec<&'a str>> {
    let rows = golden
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>());
    rows.filter(|row| row[0] == state && row[1] == kind)
        .map(|row| row[2..].to_vec())
        .collect()
}

/// A request as `cookies` and `nonce`'s user, or a visitor's for none.
async fn sent(
    site: &std::sync::Arc<crate::Site>,
    uri: &str,
    who: Option<(&str, &str)>,
) -> axum::response::Response {
    let mut request = axum::http::Request::builder()
        .uri(uri)
        .header(axum::http::header::HOST, "127.0.0.1:8081");
    if let Some((cookies, nonce)) = who {
        request = request
            .header(axum::http::header::COOKIE, cookies)
            .header("x-wp-nonce", nonce);
    }
    let request = request.body(axum::body::Body::empty()).unwrap();
    tower::ServiceExt::oneshot(crate::live(site.clone()), request)
        .await
        .unwrap()
}

/// The extension's templates serve the pages their slugs name, after the
/// site's saved template and the theme's file of a slug, and the template
/// routes list and answer them, as PHP does the plugin's.
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_block_templates_are_served_as_php_s() {
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    let golden = include_str!("../../../../../tests/golden/block-templates.tsv");
    let mut failures = Vec::new();
    for state in ["registered", "customised"] {
        hyscribe_testkit::writes::load_default_install(&config)
            .await
            .unwrap();
        let execute = |sql: &'static str| crate::tests::private_views::execute(&config, sql);
        execute(include_str!(
            "../../../../../../../reference/catalog/content.sql"
        ))
        .await;
        execute(include_str!(
            "../../../../../../../reference/block-templates/content.sql"
        ))
        .await;
        execute(include_str!(
            "../../../../../../../reference/block-templates/parts.sql"
        ))
        .await;
        if state == "customised" {
            execute(include_str!(
                "../../../../../../../reference/block-templates/customised.sql"
            ))
            .await;
        }
        execute("INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_templates', '1', 'auto'), ('ext_parts', '1', 'auto')").await;
        hyscribe_db::cache::flush(&config);
        let writer = Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let (site, cookies, _plugins) =
            served(hyscribe_testkit::saves::name(), writer, dir.path()).await;
        let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
        let uri = format!(
            "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
        );
        assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
        for (n, row) in rows(golden, state, "page").into_iter().enumerate() {
            let response = sent(&site, row[0], None).await;
            let what = format!("{state} {}", row[0]);
            let status = response.status().as_str().to_string();
            let header = response.headers().get("content-type");
            let kind = header
                .map_or("", |value| value.to_str().unwrap())
                .to_string();
            if [status.as_str(), kind.as_str()] != row[1..3] {
                failures.push(format!("{what}: {status} {kind}"));
            }
            let ours = crate::tests::as_wordpress(page_of(response).await);
            let digest: String = Sha256::digest(ours.as_bytes())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            if Some(digest.as_str()) != row[3].strip_prefix("sha256:") {
                // PHP's page, when recorded here, shows where ours differs.
                let kept = format!("../../target/pages/block-templates/{state}-{}.html", n + 1);
                let php = std::fs::read_to_string(kept).unwrap_or_default();
                let at = crate::tests::first_difference(&php, &ours);
                failures.push(format!("{what}: {at}"));
            }
        }
        let rest_nonce = session_nonce(&site, &cookies, "wp_rest").await;
        for row in rows(golden, state, "rest") {
            let target = row[0].replacen('?', "&", 1);
            let uri = format!("/?rest_route={target}");
            let response = sent(&site, &uri, Some((&cookies, &rest_nonce))).await;
            let what = format!("{state} {}", row[0]);
            let status = response.status().as_str().to_string();
            let body = page_of(response).await;
            if status != row[1] || body != row[2] {
                let at = crate::tests::first_difference(row[2], &body);
                failures.push(format!("{what}: {status} {at}"));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
