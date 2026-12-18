// SPDX-License-Identifier: AGPL-3.0-or-later

use std::collections::HashMap;

use super::*;
use crate::rewrite::Rewriter;

/// Over a database without its tables, each kind of request for an
/// extension's pages fails as a whole, with the read that failed.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_read_fails_the_request() {
    let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
    let types = vec![
        PostType::registered("ext_doc", &json(r#"{"public":true,"hierarchical":true}"#)),
        PostType::registered("ext_item", &json(r#"{"public":true}"#)),
    ];
    let taxonomies = vec![Taxonomy::registered(
        "ext_group",
        &["ext_item".to_string()],
        &json(r#"{"public":true}"#),
    )];
    let rewriter = Rewriter::of_types(types, taxonomies);
    let site = crate::tests::missing_tables(rewriter).await;
    for (var, value) in [
        ("ext_doc", "guide/intro"),
        ("ext_item", "one"),
        ("post_type", "ext_item"),
        ("ext_group", "red"),
    ] {
        let query = HashMap::from([(var.to_string(), value.to_string())]);
        let answered = outcome(&site, (&query, None), None, (None, None), "").await;
        assert!(answered.is_err(), "{var}");
    }
}

/// A term archive whose terms are read, and whose posts are not, fails as a
/// whole.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_listing_of_a_term_archive_fails_the_request() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
    let taxonomies = vec![Taxonomy::registered(
        "ext_group",
        &["post".to_string()],
        &json(r#"{"public":true}"#),
    )];
    let config = crate::tests::fixture_config();
    let site =
        crate::tests::site_over(Rewriter::of_types(Vec::new(), taxonomies), config.clone()).await;
    let execute = |sql: &'static str| crate::tests::private_views::execute(&config, sql);
    execute("RENAME TABLE wp_posts TO wp_posts_away").await;
    hyscribe_db::cache::flush(&config);
    let query = HashMap::from([("ext_group".to_string(), "red".to_string())]);
    let answered = outcome(&site, (&query, None), None, (None, None), "").await;
    execute("RENAME TABLE wp_posts_away TO wp_posts").await;
    hyscribe_db::cache::flush(&config);
    assert!(answered.is_err());
}
