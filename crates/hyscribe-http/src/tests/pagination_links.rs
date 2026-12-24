// SPDX-License-Identifier: AGPL-3.0-or-later

//! The page links of `reference/pagination-links/golden.sh`: the query
//! pagination block's links and the canonical, next and prev link tags on
//! the archives of the Theme Test Data under pretty permalinks, by hash.

use std::collections::HashMap;
use std::sync::Arc;

use super::{answer_with, kept_pages, site_with_options};
use crate::admin::tests::{SAVES, sha256};
use crate::{Site, router};

/// A page's page links as `reference/pagination-links/links.py` reads them:
/// the anchors of the page numbers and the query pagination block and the
/// canonical, next and prev link tags, in the order the page has them.
fn page_links(page: &str) -> String {
    let mut out = Vec::new();
    for chunk in page.split('<').skip(1) {
        let tag = chunk.split('>').next().unwrap_or_default();
        let attribute = |name: &str| {
            let key = format!(" {name}=\"");
            let (_, value) = tag.split_once(key.as_str())?;
            value.split('"').next()
        };
        let Some(href) = attribute("href") else {
            continue;
        };
        if tag.starts_with("a ") {
            let class = attribute("class").unwrap_or_default();
            if class.contains("page-numbers") || class.contains("wp-block-query-pagination") {
                out.push(href.to_string());
            }
        } else if tag.starts_with("link ")
            && let Some(rel @ ("canonical" | "next" | "prev")) = attribute("rel")
        {
            out.push(format!("{rel} {href}"));
        }
    }
    out.join("\n")
}

#[tokio::test(flavor = "multi_thread")]
async fn page_links_match_php() {
    let golden = include_str!("../../tests/golden/pagination-links.tsv");
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..super::fixture_config()
    };
    let dump = std::fs::read_to_string(hyscribe_testkit::writes::THEME_TEST_DATA).unwrap();
    hyscribe_testkit::writes::load_theme_test_data(&db, &dump)
        .await
        .unwrap();
    let content = include_str!("../../../../reference/pagination-links/content.sql");
    hyscribe_testkit::writes::run_sql(&db, content.to_string())
        .await
        .unwrap();
    let mut sites: HashMap<&str, Arc<Site>> = HashMap::new();
    let (mut failures, mut kept) = (Vec::new(), None);
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        if !sites.contains_key(fields[0]) {
            let site = site_with_options(hyscribe_testkit::saves::name(), fields[0]).await;
            sites.insert(fields[0], Arc::new(site));
        }
        let path = String::from_utf8(hyscribe_testkit::unhex(fields[1])).unwrap();
        let reply = answer_with(router(sites[fields[0]].clone()), "GET", &path, "").await;
        let location = reply
            .headers
            .get("location")
            .map_or("", |v| v.to_str().unwrap());
        let links = page_links(&reply.body);
        let same = sha256(&format!("{links}\n")) == fields[4]
            && reply.status.as_str() == fields[2]
            && location == fields[3];
        if !same {
            let kept: &String = kept.get_or_insert_with(|| {
                std::fs::read_to_string(kept_pages("pagination-links")).unwrap_or_default()
            });
            let key = format!("{}\t{path}\t", fields[0]);
            let php = kept
                .lines()
                .find_map(|l| l.strip_prefix(&key))
                .unwrap_or_default();
            failures.push(format!(
                "{} {path} {}/{} {:?}/{location:?}\n  php:  {php}\n  ours: {}",
                fields[0],
                fields[2],
                reply.status.as_str(),
                fields[3],
                links.replace('\n', " ")
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(golden.lines().count(), 2100);
}
