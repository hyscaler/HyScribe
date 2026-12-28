// SPDX-License-Identifier: AGPL-3.0-or-later

//! What an extension's content filter and block read of the request while the
//! REST API renders them, against `reference/rest-content/golden.sh`.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, header};

use super::discussion::{answered, extended, stored};
use super::private_views::{execute, logged_in};
use crate::admin::tests::{SAVES, nonce_of};

/// The filter's comments in `text`.
fn comments(text: &str) -> String {
    let marks = text.split("<!-- ext ").skip(1);
    let marks = marks.filter_map(|rest| rest.split_once(" -->"));
    marks
        .map(|(mark, _)| format!("<!-- ext {mark} -->\n"))
        .collect()
}

/// The interactive block in `text`, JSON.
fn section(text: &str) -> String {
    let from = text
        .find("<section class=\\\"ext-live")
        .unwrap_or(text.len());
    let rest = text.get(from..).unwrap();
    let rest = rest
        .rsplit_once("<\\/section>")
        .map_or("", |(rest, _)| rest);
    format!("{rest}<\\/section>\n")
}

#[tokio::test(flavor = "multi_thread")]
async fn rest_content_reads_the_request_as_php() {
    let _saves = SAVES.lock().await;
    let golden = include_str!("../../tests/golden/rest-content.tsv");
    let dir = tempfile::tempdir().unwrap();
    let mut failures = Vec::new();
    for line in golden.lines() {
        let columns = line.split('\t').collect::<Vec<_>>();
        let [state, method, path, form, status, kept] = columns[..] else {
            panic!("{line}");
        };
        let db = stored(state, "-").await;
        // The next post's ID is the golden's.
        let sql = "DELETE FROM wp_posts WHERE ID = 7601; ALTER TABLE wp_posts AUTO_INCREMENT = 4;";
        execute(&db, sql).await;
        if state == "interactivity" {
            let sql = "UPDATE wp_posts SET post_content = '<!-- wp:hyscribe-test/live /-->' WHERE ID = 2;";
            execute(&db, sql).await;
        }
        let live = dir.path().join("plugins/hyscribe-test/blocks/live");
        if !live.exists() {
            crate::extensions::tests::install(&dir.path().join("plugins"));
            std::fs::create_dir_all(&live).unwrap();
            let block =
                include_str!("../../../../reference/plugins/hyscribe-test/blocks/live/block.json");
            std::fs::write(live.join("block.json"), block).unwrap();
        }
        let site = Arc::new(extended(&db, dir.path()).await);
        let cookie = logged_in(&site, "admin").await;
        let nonce = nonce_of(&site, &cookie, 1, "wp_rest").await;
        let asked = Request::builder()
            .method(method)
            .uri(path)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header(header::COOKIE, cookie)
            .header("x-wp-nonce", nonce);
        let form = if form == "-" { "" } else { form };
        let asked = asked.body(Body::from(form.to_string())).unwrap();
        let (code, body) = answered(&site, asked).await;
        let ours = match state {
            "interactivity" => section(&body),
            _ => comments(&body),
        };
        let php = String::from_utf8(hyscribe_testkit::unhex(kept)).unwrap();
        if code.as_str() != status || ours != php {
            let read = |text: &str| {
                let mark = text.split(' ').nth(2).unwrap_or_default();
                let mark = hyscribe_testkit::unhex(mark);
                String::from_utf8_lossy(&mark).into_owned()
            };
            let (php, ours) = match state {
                "rest-content" => (read(&php), read(&ours)),
                _ => (php, ours),
            };
            failures.push(format!(
                "{method} {path}: {code}\n  php:  {php}\n  ours: {ours}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), 8);
}
