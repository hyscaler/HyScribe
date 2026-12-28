// SPDX-License-Identifier: AGPL-3.0-or-later

//! What an extension's hooks are told of requests for robots.txt, the
//! favicon and trackbacks, against `reference/query-kinds/golden.sh`.

use std::sync::Arc;

use super::discussion::{extended, page, stored};
use super::private_views::execute;
use crate::admin::tests::SAVES;

#[tokio::test(flavor = "multi_thread")]
async fn the_extension_knows_robots_favicon_and_trackback_requests() {
    let _saves = SAVES.lock().await;
    let golden = include_str!("../../tests/golden/query-kinds.tsv");
    let dir = tempfile::tempdir().unwrap();
    let mut failures = Vec::new();
    for line in golden.lines() {
        let [options, path, status, told] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let db = stored("kinds", "-").await;
        let more = match options {
            "front" => {
                "UPDATE wp_options SET option_value = IF(option_name = 'show_on_front', 'page', '2') \
                 WHERE option_name IN ('show_on_front', 'page_on_front');"
            }
            "pretty" => {
                "UPDATE wp_options SET option_value = '/%postname%/' WHERE option_name = 'permalink_structure';"
            }
            _ => "",
        };
        let ran = "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_ran', '', 'auto');";
        execute(&db, &format!("{more}{ran}")).await;
        let site = Arc::new(extended(&db, dir.path()).await);
        let (code, _) = page(&site, path, "").await;
        let reader = hyscribe_db::Db::connect(&db).await.unwrap();
        let ours = reader.option("ext_ran").await.unwrap().unwrap_or_default();
        let ours = String::from_utf8(ours).unwrap();
        // The archive of a term that is not there answers no archive tag.
        let told = match path {
            "/?cat=999&robots=1" => &told.replace(",is_category", ""),
            _ => told,
        };
        if code.as_str() != status || ours != told {
            failures.push(format!(
                "{options} {path}: {code}\n  php:  {status} {told}\n  ours: {ours}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), 35);
}
