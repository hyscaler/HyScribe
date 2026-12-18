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
        // No term to look up: the listing of its posts is what fails.
        ("ext_group", ","),
    ] {
        let query = HashMap::from([(var.to_string(), value.to_string())]);
        let answered = outcome(&site, (&query, None), None, (None, None), "").await;
        assert!(answered.is_err(), "{var}");
    }
}
