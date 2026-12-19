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
/// whole: a site over tables of its own that hold terms and no posts.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_listing_of_a_term_archive_fails_the_request() {
    let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
    let taxonomies = vec![Taxonomy::registered(
        "ext_group",
        &["post".to_string()],
        &json(r#"{"public":true}"#),
    )];
    let mut config = crate::tests::fixture_config();
    for table in ["terms", "term_taxonomy"] {
        let sql = format!("CREATE TABLE IF NOT EXISTS ptx_{table} LIKE wp_{table}");
        crate::tests::private_views::execute(&config, &sql).await;
    }
    config.prefix = hyscribe_config::Prefix::new("ptx_").unwrap();
    let site =
        crate::tests::site_over(Rewriter::of_types(Vec::new(), taxonomies), config.clone()).await;
    let query = HashMap::from([("ext_group".to_string(), "red".to_string())]);
    let answered = outcome(&site, (&query, None), None, (None, None), "").await;
    for table in ["terms", "term_taxonomy"] {
        let sql = format!("DROP TABLE ptx_{table}");
        crate::tests::private_views::execute(&config, &sql).await;
    }
    assert!(answered.is_err());
}

/// A post of an extension's type is linked by its query var under plain
/// permalinks, which takes the reads, and a post of core's type is not.
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_s_post_is_linked_by_its_query_var() {
    let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
    let types = vec![PostType::registered(
        "ext_item",
        &json(r#"{"public":true}"#),
    )];
    let site = crate::tests::site_over(
        Rewriter::of_types(types, Vec::new()),
        crate::tests::fixture_config(),
    )
    .await;
    let post = |post_type: &str| hyscribe_model::Post {
        id: 7,
        post_type: post_type.into(),
        status: "publish".into(),
        name: b"one".to_vec(),
        ..hyscribe_model::Post::default()
    };
    assert_eq!(site.links(vec![post("ext_item")]).await, ["/?ext_item=one"]);
    assert_eq!(site.links(vec![post("post")]).await, ["/?p=7"]);
}
