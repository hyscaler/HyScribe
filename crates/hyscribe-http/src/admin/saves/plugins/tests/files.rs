// SPDX-License-Identifier: AGPL-3.0-or-later

//! The files the test extension keeps, sends and takes from its admin
//! screens (the SDK's `files` calls) against the plugin it stands in for in
//! PHP (`reference/admin-files/golden.sh`): the answers of its Ajax action
//! over several requests, a download's status, headers and bytes, and an
//! upload kept from a form; and what the host adds to a download.

use super::*;
use crate::admin::tests::{SAVES, session_nonce};

/// The upload form `body` (`upload:<name>:<content>`) posted to the page.
fn form(nonce: &str, body: &str) -> Vec<u8> {
    let [_, name, content] = body.splitn(3, ':').collect::<Vec<_>>()[..] else {
        panic!("{body}");
    };
    let field = |name: &str, value: &str| {
        format!("--B\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
    };
    let file = format!(
        "--B\r\nContent-Disposition: form-data; name=\"ext_csv\"; filename=\"{name}\"\r\nContent-Type: text/csv\r\n\r\n{}\r\n--B--\r\n",
        content.replace("\\n", "\n")
    );
    let form = field("ext_upload", "1") + &field("_wpnonce", nonce) + &field("name", name) + &file;
    form.into_bytes()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_files_are_php_s() {
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), open().await, dir.path()).await;
    let activate = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={activate}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let writer = open().await.unwrap();
    let mut write = writer.begin().await.unwrap();
    let files = Value::String(b"files".to_vec());
    update_option(&mut write, "ext_hooks", &files, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let nonce = session_nonce(&site, &cookies, "ext-files").await;
    let golden = include_str!("../../../../../tests/golden/extension-files.tsv");
    let requests = include_str!("../../../../../../../reference/admin-files/requests.list");
    let mut seen = 0;
    for line in requests.lines().filter(|line| !line.starts_with('#')) {
        let [case, method, path, role, body] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let row = golden
            .lines()
            .map(|row| row.split('\t').collect::<Vec<_>>())
            .find(|row| row[0] == case)
            .unwrap();
        let [_, status, kind, disposition, cache, location, php] = row[..] else {
            panic!("{case}");
        };
        crate::admin::media::tests::as_role(&config, role).await;
        let uri = format!(
            "/hs-admin/{}",
            path.replacen(".php", "", 1).replace("%nonce%", &nonce)
        );
        let response = match method {
            "GET" => live(&site, &uri, &cookies).await,
            _ => {
                let kind = "multipart/form-data; boundary=B";
                posted_as(&site, &uri, &cookies, (kind, form(&nonce, body))).await
            }
        };
        let header = |name: &str| {
            let value = response.headers().get(name);
            value
                .map_or("", |value| value.to_str().unwrap())
                .to_string()
        };
        assert_eq!(response.status().as_str(), status, "{case}");
        // A page of `wp_die()` is compared by its status alone.
        if status == "200" {
            assert_eq!(header("content-type"), kind, "{case}");
            assert_eq!(header("content-disposition"), disposition, "{case}");
            assert_eq!(header("cache-control"), cache, "{case}");
        }
        let at = header("location");
        let at = at.split_once("-admin/").map_or(at.as_str(), |(_, at)| at);
        assert_eq!(at.replacen(".php", "", 1), location, "{case}");
        assert_eq!(header("x-content-type-options"), "nosniff", "{case}");
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        if status == "200" {
            assert_eq!(hex(&bytes), php, "{case}");
        }
        seen += 1;
    }
    crate::admin::media::tests::as_role(&config, "administrator").await;
    assert_eq!(seen, golden.lines().count());
    // The folder is kept from the web, and what is left is what the steps
    // left: the export started over and the log.
    let kept = dir.path().join("uploads/ext_uploads");
    let held = |name: &str| std::fs::read(kept.join(name)).unwrap();
    assert_eq!(held(".htaccess"), b"deny from all");
    assert_eq!(held("export.csv"), b"new\n");
    assert_eq!(held("wc.log"), b"line one\nline two\n");
    assert!(!kept.join("import.csv").exists() && !kept.join("sub.csv").exists());
}

/// A browser that leaves an editor sends `wp-remove-post-lock` as multipart,
/// which is read as any form is; one with a file is not.
#[tokio::test(flavor = "multi_thread")]
async fn a_beacon_lets_go_of_the_lock() {
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let writer = Writer::open(&config, hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), writer, dir.path()).await;
    let writer = Writer::open(&config, hyscribe_config::Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let held = format!("{}:1", crate::now());
    let mut write = writer.begin().await.unwrap();
    crate::admin::saves::posts::update_post_meta(
        &mut write,
        1,
        "_edit_lock",
        Value::String(held.clone().into_bytes()),
    )
    .await
    .unwrap();
    write.commit().await.unwrap();
    let nonce = session_nonce(&site, &cookies, "update-post_1").await;
    let field = |(name, value): (&str, &str)| {
        format!("--B\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
    };
    let fields = [
        ("action", "wp-remove-post-lock"),
        ("_wpnonce", &nonce),
        ("post_ID", "1"),
        ("active_post_lock", &held),
    ];
    let form = fields.map(field).concat();
    let file = "--B\r\nContent-Disposition: form-data; name=\"f\"; filename=\"a.txt\"\r\n\r\nx\r\n";
    let sent = async |body: String| {
        let kind = "multipart/form-data; boundary=B";
        let uri = "/hs-admin/admin-ajax";
        let answer = posted_as(&site, uri, &cookies, (kind, body.into_bytes())).await;
        let status = answer.status().as_u16();
        let bytes = axum::body::to_bytes(answer.into_body(), usize::MAX).await;
        (status, bytes.unwrap())
    };
    let lock = async || {
        let mut write = writer.begin().await.unwrap();
        write
            .meta_value(hyscribe_db::Meta::Post, 1, "_edit_lock")
            .await
    };
    assert_eq!(sent(format!("{form}{file}--B--\r\n")).await.0, 501);
    assert_eq!(lock().await.unwrap().unwrap(), held.as_bytes());
    assert_eq!(sent(form + "--B--\r\n").await, (200, "1".into()));
    assert_ne!(lock().await.unwrap().unwrap(), held.as_bytes());
}
