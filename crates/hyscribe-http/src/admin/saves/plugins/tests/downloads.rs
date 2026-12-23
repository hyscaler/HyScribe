// SPDX-License-Identifier: AGPL-3.0-or-later

//! The files the test extension sends (the SDK's `files::serve`) against
//! the download handler's stand-in in PHP (`reference/downloads/golden.sh`):
//! their headers, the part of a file a `Range` asks for and the bytes.

use axum::http::{Request, header};
use hyscribe_config::{Database, Mode};
use sha2::{Digest, Sha256};
use tower::ServiceExt;

use super::*;
use crate::admin::tests::{SAVES, session_nonce};

/// The bytes of `big.bin`, as the golden script makes them.
fn big() -> Vec<u8> {
    (0..(9usize << 20) + 17)
        .map(|n| (n * 31 % 251) as u8)
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_downloads_are_php_s() {
    let _saves = SAVES.lock().await;
    let config = Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let writer = Writer::open(&config, Mode::Primary).await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), writer, dir.path()).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let folder = dir.path().join("uploads/ext_downloads");
    std::fs::create_dir_all(folder.join("2026/12")).unwrap();
    for (name, bytes) in [
        ("a.pdf", b"0123456789abcdefghij".to_vec()),
        ("a.unknown", b"x".to_vec()),
        ("manual.html", b"<p>Manual</p>".to_vec()),
        ("empty.txt", Vec::new()),
        ("2026/12/deep.txt", b"deep file\n".to_vec()),
        ("big.bin", big()),
    ] {
        std::fs::write(folder.join(name), bytes).unwrap();
    }
    let golden = include_str!("../../../../../tests/golden/extension-downloads.tsv");
    let names = [
        "content-type",
        "content-disposition",
        "content-length",
        "content-range",
        "accept-ranges",
        "cache-control",
        "expires",
        "x-robots-tag",
        "content-description",
        "content-transfer-encoding",
    ];
    let mut seen = 0;
    for row in golden
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
    {
        let what = format!("{} {}", row[0], row[1]);
        let mut request = Request::builder()
            .uri(format!("/?ext_file={}", row[0]))
            .header(header::HOST, "127.0.0.1:8081");
        if !row[1].is_empty() {
            request = request.header(header::RANGE, row[1]);
        }
        let response = crate::live(site.clone())
            .oneshot(request.body(axum::body::Body::empty()).unwrap())
            .await
            .unwrap();
        if row[0] == "gone" {
            // The SDK refuses a nonregular file before the call reports
            // success, rather than committing an answer that becomes a 404.
            assert_eq!(response.status(), 200);
            let kind = response.headers().get(header::CONTENT_TYPE).unwrap();
            assert_eq!(kind, "text/plain; charset=UTF-8");
            let body = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            let refused = br#"SdkError::Invalid("ext_downloads/gone.pdf is not a plain file in its granted folder")"#;
            assert_eq!(body.as_ref(), refused);
            seen += 1;
            continue;
        }
        assert_eq!(response.status().as_str(), row[2], "{what}");
        let ours: Vec<String> = names
            .iter()
            .map(|name| {
                let value = response.headers().get(*name);
                value
                    .map_or("", |value| value.to_str().unwrap())
                    .to_string()
            })
            .collect();
        if row[2] == "404" {
            seen += 1;
            continue;
        }
        assert_eq!(ours, row[3..13], "{what}");
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let sum: String = Sha256::digest(&body)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(sum, row[13], "{what}");
        seen += 1;
    }
    assert_eq!(seen, 35);

    // With unfiltered HTML allowed, the administrator's allowed types name
    // an HTML file, but its disposition still forces a download.
    let constants = hyscribe_config::Constants {
        disallow_unfiltered_html: false,
        ..hyscribe_config::Constants::default()
    };
    let site = std::sync::Arc::try_unwrap(site).ok().unwrap();
    let site = std::sync::Arc::new(site.with_constants(constants));
    let response = live(&site, "/?ext_file=html", &cookies).await;
    assert_eq!(response.status(), 200);
    let kind = response.headers().get(header::CONTENT_TYPE).unwrap();
    assert_eq!(kind, "text/html;charset=UTF-8");
    let disposition = response.headers().get(header::CONTENT_DISPOSITION).unwrap();
    assert_eq!(disposition, "attachment; filename=\"manual.html\";");

    // PHP has initialized the current user and their session before it
    // fires `parse_request`, including when the callback ends the request.
    let nonce = session_nonce(&site, &cookies, "ext-parse").await;
    let response = live(&site, "/?ext_early=user", &cookies).await;
    assert_eq!(response.status(), 200);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(body.as_ref(), format!("1 {nonce}").as_bytes());
}
