// SPDX-License-Identifier: AGPL-3.0-or-later

//! These tests write to `wordpress_saves`: start the fixture databases with
//! `reference/default-install/db.sh up`.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, header};
use hyscribe_testkit::unhex;
use tower::ServiceExt;

use crate::admin::tests::{SAVES, logged_in, page_of, session_nonce};
use crate::router;

/// The text of `body`, decoded as `encoding` says.
fn decoded(encoding: &str, body: &[u8]) -> Vec<u8> {
    match encoding {
        "deflate" => miniz_oxide::inflate::decompress_to_vec(body).unwrap(),
        // The member's header and its trailer around the deflated text.
        "gzip" => miniz_oxide::inflate::decompress_to_vec(&body[10..body.len() - 8]).unwrap(),
        _ => body.to_vec(),
    }
}

/// The loaders' `c=` arguments of `page`, named as PHP names them, then
/// `test` when it prints the compression test.
fn loaders(page: &str) -> String {
    let mut seen = Vec::new();
    for loader in ["load-scripts", "load-styles"] {
        let from = format!("/hs-admin/{loader}?c=");
        for (at, _) in page.match_indices(&from) {
            let value = page.get(at + from.len()..).unwrap();
            let value = value.split('&').next().unwrap();
            seen.push(format!("{loader}.php?c={value}"));
        }
    }
    seen.sort();
    seen.dedup();
    if page.contains("wp-compression-test") {
        seen.push("test".into());
    }
    seen.join(" ")
}

/// The administrator's cases of `reference/compression-test/golden.sh`
/// answer as PHP answered them: the status, the test's headers, the text
/// and the option kept after; and the dashboard prints the test while the
/// option is unset, and asks the loaders for `c=1` once it is truthy.
#[tokio::test(flavor = "multi_thread")]
async fn the_compression_test_answers_as_php() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: "wordpress_saves".into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in(&db.name, dir.path()).await;
    let nonce = session_nonce(&site, &cookies, "update_can_compress_scripts").await;
    let open = async || {
        let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary).await;
        writer.unwrap()
    };
    let site = Arc::new(
        Arc::try_unwrap(site)
            .ok()
            .unwrap()
            .with_writer(open().await),
    );
    let reader = open().await.unwrap();
    let stored = async || {
        let mut write = reader.begin().await.unwrap();
        let value = write.option_value("can_compress_scripts").await.unwrap();
        let autoload = write.option_autoload("can_compress_scripts").await.unwrap();
        value.map_or("-".into(), |value| {
            format!(
                "{} {}",
                String::from_utf8_lossy(&value),
                autoload.unwrap_or_default()
            )
        })
    };
    let set = async |value: &str| {
        let mut sql =
            "DELETE FROM wp_options WHERE option_name = 'can_compress_scripts';".to_string();
        if value != "-" {
            sql.push_str(&format!(
                "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('can_compress_scripts', '{value}', 'on');"
            ));
        }
        hyscribe_testkit::writes::run_sql(&db, sql).await.unwrap();
    };
    // `posted` is sent as a form; an `encoding` of `a|b` as a line each.
    let get = async |uri: &str, encoding: &str, posted: Option<&str>| {
        let mut request = Request::builder()
            .uri(uri)
            .header(header::HOST, "127.0.0.1:8081")
            .header(header::COOKIE, &cookies);
        for line in encoding.split('|').filter(|line| *line != "-") {
            request = request.header(header::ACCEPT_ENCODING, line);
        }
        let body = match posted {
            Some(posted) => {
                let form = "application/x-www-form-urlencoded";
                request = request.method("POST").header(header::CONTENT_TYPE, form);
                Body::from(posted.to_string())
            }
            None => Body::empty(),
        };
        let request = request.body(body).unwrap();
        router(Arc::clone(&site)).oneshot(request).await.unwrap()
    };
    let cases = include_str!("../../../../../reference/compression-test/cases.list");
    let golden = include_str!("../../../tests/golden/compression-test.tsv");
    let row = |name: &str| {
        let row = golden
            .lines()
            .find(|row| row.starts_with(&format!("{name}\t")));
        row.unwrap().split('\t').collect::<Vec<_>>()
    };
    let mut answered = 0;
    for case in cases.lines().filter(|line| !line.starts_with('#')) {
        let [name, who, query, encoding, sent, before] = case.split('\t').collect::<Vec<_>>()[..]
        else {
            panic!("{case}");
        };
        if who != "administrator" {
            continue;
        }
        set(before).await;
        let (query, posted) = match query.strip_prefix("post:") {
            Some(posted) => ("-", Some(posted)),
            None => (query, None),
        };
        let mut uri = "/hs-admin/admin-ajax?action=wp-compression-test".to_string();
        if query != "-" {
            uri = format!("{uri}&{query}");
        }
        match sent {
            "valid" => uri = format!("{uri}&_ajax_nonce={nonce}"),
            "wpnonce" => uri = format!("{uri}&_wpnonce={nonce}"),
            "wrong" => uri = format!("{uri}&_ajax_nonce=0123456789"),
            _ => {}
        }
        let response = get(&uri, encoding, posted).await;
        let status = response.status().as_u16().to_string();
        let shown = |name| {
            let value = response.headers().get(name);
            value
                .map_or("-", |value| value.to_str().unwrap())
                .to_string()
        };
        let names = [
            header::CONTENT_TYPE,
            header::CONTENT_ENCODING,
            header::CACHE_CONTROL,
            header::EXPIRES,
        ];
        let mut headers = names.map(shown).join("|");
        let modified = response.headers().contains_key(header::LAST_MODIFIED);
        headers.push_str(if modified { "|last-modified" } else { "|-" });
        let used = shown(header::CONTENT_ENCODING);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let ours = (status, headers, decoded(&used, &body), stored().await);
        let php = row(name);
        let php = (
            php[1].to_string(),
            php[2].to_string(),
            unhex(php[3]),
            php[4].to_string(),
        );
        assert_eq!(ours, php, "{name}");
        answered += 1;
    }
    assert_eq!(answered, 20);
    for value in ["-", "0", "1"] {
        set(value).await;
        let page = page_of(get("/hs-admin/", "-", None).await).await;
        let name = if value == "-" { "none" } else { value };
        assert_eq!(loaders(&page), row(&format!("page-{name}"))[3], "{name}");
    }
}
