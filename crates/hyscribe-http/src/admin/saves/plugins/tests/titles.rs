// SPDX-License-Identifier: AGPL-3.0-or-later

//! The test extension's `the_title` wherever WordPress shows a title,
//! against PHP's (`reference/plugins/titles-golden.sh`).

use super::headers::{active, asked_with, hooks};
use super::*;
use crate::admin::tests::SAVES;

/// The runs of text of `page` with a marked title, between tags or quotes,
/// as the golden keeps them.
fn marked(page: &str) -> Vec<String> {
    let runs = page.split(['<', '>', '"', '\n']);
    let runs = runs.filter(|run| run.contains("[t:"));
    runs.map(|run| run.trim().to_string()).collect()
}

/// `run` without the secrets of an embed, drawn for each view.
fn settled(run: &str) -> String {
    let mut parts = run.split("secret=");
    let mut out = parts.next().unwrap().to_string();
    for part in parts {
        let quote = if part.starts_with("&quot;") { 6 } else { 0 };
        out.push_str("secret=");
        out.push_str(part.get(quote + 10..).unwrap());
    }
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn the_title_is_filtered_wherever_php_shows_one() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins, config) = active(dir.path(), false).await;
    raw_sql(&config, "DELETE FROM wp_posts WHERE ID = 7501").await;
    hooks(&config, "titles").await;
    let golden = include_str!("../../../../../tests/golden/extension-titles.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let [who, path, php] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let php = String::from_utf8(hyscribe_testkit::unhex(php)).unwrap();
        let mut php: Vec<String> = php.lines().map(settled).collect();
        let uri = path.replace("/wp-admin/", "/hs-admin/").replace(".php", "");
        let cookies = if who == "visitor" {
            ""
        } else {
            cookies.as_str()
        };
        let (status, _, page) = asked_with(&site, "GET", &uri, &[("cookie", cookies)]).await;
        assert_eq!(status, 200, "{path}");
        let mut ours: Vec<String> = marked(&page).iter().map(|run| settled(run)).collect();
        // Posts of one second come in any order, which MySQL and MariaDB differ in.
        if path.ends_with("/search") {
            php.sort();
            ours.sort();
        }
        if ours != php {
            failures.push(format!("{path}\nPHP:  {php:#?}\nours: {ours:#?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), 17);
}
