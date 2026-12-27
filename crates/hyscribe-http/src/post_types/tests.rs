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

/// A list has posts, a search every type not `exclude_from_search`, in the
/// order registered, and `post_type` a queryable one, over which
/// `_post_format_request()` sets the post formats' own.
#[tokio::test(flavor = "multi_thread")]
async fn a_main_query_lists_the_types_asked() {
    let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
    let hidden = r#"{"public":true,"exclude_from_search":true}"#;
    let types = vec![
        PostType::registered("ext_item", &json(r#"{"public":true}"#)),
        PostType::registered("ext_hidden", &json(hidden)),
    ];
    let site = crate::tests::missing_tables(Rewriter::of_types(types, Vec::new())).await;
    let searched = &["post", "page", "attachment", "ext_item"][..];
    for (asked, types) in [
        ("", &["post"][..]),
        ("s=red", searched),
        ("s=red&post_type=attachment", &["attachment"]),
        ("s=red&post_format=aside", &["post"]),
        ("post_type=attachment", &["attachment"]),
        ("post_type=attachment&post_format=aside", &["post"]),
        // A page is not publicly queryable.
        ("post_type=page", &["post"]),
    ] {
        let pairs = asked.split('&').filter_map(|pair| pair.split_once('='));
        let query = pairs.map(|(name, value)| (name.to_string(), value.to_string()));
        let listed = post_query(&site, &query.collect(), false, Vec::new(), false);
        assert_eq!(listed.post_types, types, "{asked}");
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

/// A hierarchical taxonomy's tree is an option, and a read of it that fails
/// fails the request: a site over tables of its own that hold terms and no
/// options.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_read_of_a_taxonomy_s_tree_fails_the_request() {
    let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
    let taxonomies = vec![Taxonomy::registered(
        "ext_group",
        &["post".to_string()],
        &json(r#"{"public":true,"hierarchical":true}"#),
    )];
    let mut config = crate::tests::fixture_config();
    for table in ["terms", "term_taxonomy"] {
        let sql = format!("CREATE TABLE IF NOT EXISTS ptt_{table} LIKE wp_{table}");
        crate::tests::private_views::execute(&config, &sql).await;
    }
    config.prefix = hyscribe_config::Prefix::new("ptt_").unwrap();
    let site =
        crate::tests::site_over(Rewriter::of_types(Vec::new(), taxonomies), config.clone()).await;
    let query = HashMap::from([("ext_group".to_string(), "red".to_string())]);
    let answered = outcome(&site, (&query, None), None, (None, None), "").await;
    for table in ["terms", "term_taxonomy"] {
        let sql = format!("DROP TABLE ptt_{table}");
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

/// A classic theme's template for an extension's archives: the type's
/// own, then the taxonomy's, before the general archive.
#[test]
fn an_extension_s_archives_try_their_own_templates_first() {
    let object = PostTypeObject {
        label: b"Items".to_vec(),
        has_archive: b"items".to_vec(),
        hierarchical: false,
        public: true,
    };
    let archive = Archive::PostType("ext_item".into(), object);
    let templates = crate::list_templates(&[], Some(&archive), false, false, false);
    assert_eq!(templates, ["archive-ext_item", "archive", "index"]);
    let term = hyscribe_model::Term {
        id: 4,
        slug: b"red".to_vec(),
        ..hyscribe_model::Term::default()
    };
    let custom = Archive::Custom("ext_group".into(), b"Group".to_vec(), Some(term));
    let templates = crate::list_templates(&[], Some(&custom), false, false, false);
    assert_eq!(
        templates,
        [
            "taxonomy-ext_group-red",
            "taxonomy-ext_group",
            "taxonomy",
            "archive",
            "index"
        ]
    );
}

/// A post of core's type answers to no extension type's name or ID: the
/// request for it is a 404.
#[tokio::test(flavor = "multi_thread")]
async fn a_post_of_another_type_is_not_found_under_an_extension_s_type() {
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
    // The default install's first post is `hello-world`, ID 1.
    for pairs in [
        vec![("ext_item", "hello-world")],
        vec![("post_type", "ext_item"), ("p", "1")],
    ] {
        let query: HashMap<String, String> = pairs
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let answered = outcome(&site, (&query, None), None, (None, None), "").await;
        match (query.contains_key("p"), answered) {
            (false, Ok(Some(crate::Outcome::Page(page)))) => {
                assert_eq!(page.status, axum::http::StatusCode::NOT_FOUND);
            }
            // `redirect_canonical()` sends a 404's `p` to the post's own link.
            (true, Ok(Some(crate::Outcome::Redirect(location)))) => {
                assert!(location.ends_with("/?p=1"), "{location}");
            }
            _ => panic!("a page or a redirect"),
        }
    }
}

/// The types a term archive lists: core's `post` and `page`, an
/// extension's that is not excluded from search, and no other.
#[test]
fn a_term_archive_lists_the_types_searched() {
    let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
    let types = [
        PostType::registered("ext_open", &json(r#"{"public":true}"#)),
        PostType::registered("ext_hidden", &json(r#"{"public":false}"#)),
    ];
    assert!(searched(&types, "post"));
    assert!(searched(&types, "page"));
    assert!(searched(&types, "ext_open"));
    assert!(!searched(&types, "ext_hidden"));
    assert!(!searched(&types, "attachment"));
    assert!(!searched(&[], "unknown"));
}

/// The feed of an extension's archive with no posts on its first page is
/// an empty feed, not a 404's: only a page past the first is missing.
#[tokio::test(flavor = "multi_thread")]
async fn an_empty_archive_s_first_feed_page_is_not_missing() {
    let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
    let types = vec![PostType::registered(
        "ext_item",
        &json(r#"{"public":true,"has_archive":true}"#),
    )];
    let site = crate::tests::site_over(
        Rewriter::of_types(types, Vec::new()),
        crate::tests::fixture_config(),
    )
    .await;
    let feed_of = |pairs: &[(&str, &str)]| {
        let query: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let site = site.clone();
        async move {
            let format = Some(crate::feed::Format::Rss2);
            match outcome(&site, (&query, None), None, (format, None), "").await {
                Ok(Some(crate::Outcome::Feed(_, feed))) => feed.not_found,
                _ => panic!("a feed"),
            }
        }
    };
    assert!(!feed_of(&[("post_type", "ext_item")]).await);
    assert!(feed_of(&[("post_type", "ext_item"), ("paged", "2")]).await);
}

/// Only a page past the first with no posts is missing.
#[test]
fn a_feed_page_is_missing_only_past_the_first_and_empty() {
    assert!(past_the_end(true, true));
    assert!(!past_the_end(true, false));
    assert!(!past_the_end(false, true));
    assert!(!past_the_end(false, false));
}

/// A viewable type with no query var is passed over for the next one that
/// has it, and a guess for no name finds nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_type_without_a_query_var_is_passed_over() {
    let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
    let types = vec![
        PostType::registered("ext_bare", &json(r#"{"public":true,"query_var":false}"#)),
        PostType::registered("ext_item", &json(r#"{"public":true}"#)),
    ];
    let site = crate::tests::site_over(
        Rewriter::of_types(types, Vec::new()),
        crate::tests::fixture_config(),
    )
    .await;
    let query = HashMap::from([("ext_item".to_string(), "one".to_string())]);
    let (kind, slug) = named_type(&site, &query).unwrap();
    assert_eq!((kind.name.as_str(), slug), ("ext_item", "one"));
    let bare = HashMap::from([("ext_bare".to_string(), "one".to_string())]);
    assert!(named_type(&site, &bare).is_none());
    assert_eq!(guess(&site, kind, b"", None).await, None);
}
