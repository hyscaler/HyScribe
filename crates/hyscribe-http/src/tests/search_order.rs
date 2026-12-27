// SPDX-License-Identifier: AGPL-3.0-or-later

//! The posts a visitor's search lists, in the order of
//! `reference/search-order/golden.sh`.

use super::{listed_ids, request};
use crate::admin::tests::SAVES;

#[tokio::test(flavor = "multi_thread")]
async fn searches_are_ordered_as_php_orders_them() {
    let _saves = SAVES.lock().await;
    let content = include_str!("../../../../reference/search-order/content.sql");
    let config = crate::extensions::tests::content_reads(content).await;
    let dir = tempfile::tempdir().unwrap();
    let site = super::private_views::site(&config, dir.path(), "").await;
    let golden = include_str!("../../tests/golden/search-order.tsv");
    let mut found = String::new();
    for line in golden.lines() {
        let url = line.split('\t').next().unwrap();
        let reply = request(&site, "GET", url).await;
        let ids = listed_ids(url, &reply.body);
        found += &format!("{url}\t{}\t{ids}\n", reply.status.as_str());
    }
    assert_eq!(found, golden);
}
