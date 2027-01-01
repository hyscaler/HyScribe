// SPDX-License-Identifier: AGPL-3.0-or-later

//! The rules flush of `wp_random_content_flush_rewrite_rules_for_post()`,
//! against PHP's behaviour read from `wp-includes/query.php` and
//! `reference/random/golden.sh`'s requests.

use super::*;
use crate::posts::{Context, PostArgs, wp_delete_post, wp_insert_post, wp_update_post};
use crate::tests::{ONE_AT_A_TIME, admin, connection, writer};
use hyscribe_model::hooks::{Dispatch, scoped, within};
use hyscribe_phpser::Value;
use std::sync::Arc;

/// Runs `f` as an action on the fixture inside a transaction rolled back.
async fn rolled_back<T>(
    f: impl AsyncFnOnce(&mut Write<'_>, &Context) -> Result<T, Error>,
) -> Result<T, Error> {
    let writer = writer().await;
    let mut conn = connection().await;
    let mut outer = sqlx::Connection::begin(&mut conn).await.unwrap();
    let mut write = writer.begin_on(&mut outer).await.unwrap();
    f(&mut write, &admin()).await
}

async fn set(write: &mut Write<'_>, name: &str, value: &str) {
    let value = Value::String(value.as_bytes().to_vec());
    update_option(write, name, &value, None).await.unwrap();
}

/// Whether the stored rules have the rule of the random base.
async fn has_base_rule(write: &mut Write<'_>, regex: &str) -> bool {
    match get_option(write, "rewrite_rules").await.unwrap() {
        Value::Array(rules) => rules
            .iter()
            .any(|(key, _)| key.to_php_string() == regex.as_bytes()),
        _ => false,
    }
}

fn page(name: &str) -> PostArgs {
    PostArgs {
        title: name.as_bytes().to_vec(),
        name: Some(name.as_bytes().to_vec()),
        post_type: "page".into(),
        status: "publish".into(),
        author: Some(1),
        ..PostArgs::default()
    }
}

/// The sentinel a flush replaces: a stored value that is no rules.
const STALE: &str = "stale";

async fn start(write: &mut Write<'_>, structure: &str) {
    set(write, "permalink_structure", structure).await;
    set(write, "rewrite_rules", STALE).await;
}

async fn flushed(write: &mut Write<'_>) -> bool {
    get_option(write, "rewrite_rules").await.unwrap() != Value::String(STALE.into())
}

#[tokio::test]
async fn a_flush_stores_the_rules_without_a_taken_base() {
    let _one = ONE_AT_A_TIME.lock().await;
    rolled_back(async |w, _| {
        set(w, "permalink_structure", "/%postname%/").await;
        flush_rewrite_rules(w).await?;
        assert!(has_base_rule(w, "random/?$").await);
        assert!(has_base_rule(w, "random/author/([^/]+)/?$").await);
        // A published page of the base's name has the request.
        set(w, "wp_random_base", "sample-page").await;
        flush_rewrite_rules(w).await?;
        assert!(!has_base_rule(w, "sample-page/?$").await);
        assert!(has_base_rule(w, "sample-page/tag/([^/]+)/?$").await);
        // So does a post, where the structure is the post name alone.
        set(w, "wp_random_base", "hello-world").await;
        flush_rewrite_rules(w).await?;
        assert!(!has_base_rule(w, "hello-world/?$").await);
        set(w, "permalink_structure", "/%year%/%postname%/").await;
        flush_rewrite_rules(w).await?;
        assert!(has_base_rule(w, "hello-world/?$").await);
        // Plain permalinks have no rules.
        set(w, "permalink_structure", "").await;
        flush_rewrite_rules(w).await?;
        assert_eq!(
            get_option(w, "rewrite_rules").await?,
            Value::String(Vec::new())
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn the_rules_are_flushed_as_a_page_takes_or_leaves_the_base() {
    let _one = ONE_AT_A_TIME.lock().await;
    rolled_back(async |w, ctx| {
        set(w, "permalink_structure", "/%postname%/").await;
        flush_rewrite_rules(w).await?;
        assert!(has_base_rule(w, "random/?$").await);
        let id = wp_insert_post(w, ctx, page("random")).await?;
        assert!(!has_base_rule(w, "random/?$").await);
        // Renamed away, the page leaves the base.
        wp_update_post(w, ctx, id, &|args| args.name = Some(b"elsewhere".to_vec())).await?;
        assert!(has_base_rule(w, "random/?$").await);
        wp_update_post(w, ctx, id, &|args| args.name = Some(b"random".to_vec())).await?;
        assert!(!has_base_rule(w, "random/?$").await);
        // Deleted, it leaves the base too.
        wp_delete_post(w, ctx, id, true).await?;
        assert!(has_base_rule(w, "random/?$").await);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn a_post_flushes_only_where_posts_share_the_base() {
    let _one = ONE_AT_A_TIME.lock().await;
    let post = || PostArgs {
        post_type: "post".into(),
        ..page("random")
    };
    rolled_back(async |w, ctx| {
        start(w, "/%postname%/").await;
        let id = wp_insert_post(w, ctx, post()).await?;
        assert!(flushed(w).await);
        assert!(!has_base_rule(w, "random/?$").await);
        wp_delete_post(w, ctx, id, true).await?;
        assert!(has_base_rule(w, "random/?$").await);
        // With a date in the permalink a post has its own URLs.
        start(w, "/%year%/%postname%/").await;
        wp_insert_post(w, ctx, post()).await?;
        assert!(!flushed(w).await);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn other_posts_and_settings_leave_the_rules_alone() {
    let _one = ONE_AT_A_TIME.lock().await;
    rolled_back(async |w, ctx| {
        start(w, "/%postname%/").await;
        // Another name, a child page, another type.
        wp_insert_post(w, ctx, page("elsewhere")).await?;
        let child = PostArgs {
            parent: 2,
            ..page("random")
        };
        wp_insert_post(w, ctx, child).await?;
        let other = PostArgs {
            post_type: "wp_block".into(),
            ..page("random")
        };
        wp_insert_post(w, ctx, other).await?;
        assert!(!flushed(w).await);
        // Draft pages are saved, and flush for they may have been published.
        let draft = PostArgs {
            status: "draft".into(),
            ..page("random")
        };
        wp_insert_post(w, ctx, draft).await?;
        assert!(flushed(w).await);
        // No pretty permalinks, no flush.
        start(w, "").await;
        wp_insert_post(w, ctx, page("random")).await?;
        assert!(!flushed(w).await);
        Ok(())
    })
    .await
    .unwrap();
}

/// A dispatcher turning the redirect off.
struct Off;

impl Dispatch for Off {
    fn attached(&self, hook: &str) -> bool {
        hook == "wp_enable_random_content_redirect"
    }
    fn filter(&self, _hook: &str, _value: Value, _args: &[Value]) -> Value {
        Value::Bool(false)
    }
    fn action(&self, _hook: &str, _args: &[Value]) {}
}

#[tokio::test]
async fn a_turned_off_redirect_has_no_rules_and_no_flush() {
    let _one = ONE_AT_A_TIME.lock().await;
    let off: Arc<dyn Dispatch> = Arc::new(Off);
    assert!(!scoped(&off, random_enabled));
    let run = rolled_back(async |w, ctx| {
        start(w, "/%postname%/").await;
        wp_insert_post(w, ctx, page("random")).await?;
        assert!(!flushed(w).await);
        flush_rewrite_rules(w).await?;
        assert!(flushed(w).await);
        assert!(!has_base_rule(w, "random/?$").await);
        assert!(!has_base_rule(w, "random/author/([^/]+)/?$").await);
        Ok(())
    });
    within(Some(off), run).await.unwrap();
}

/// Each statement of a flush that fails fails the action, whichever it is.
#[tokio::test]
async fn a_failing_statement_fails_the_flush() {
    let _one = ONE_AT_A_TIME.lock().await;
    // A page at the base, flushed on the structure that shares it with
    // posts and on one that does not, and a post flushed on the first.
    let cases = [
        ("/%postname%/", "page"),
        ("/%year%/%postname%/", "page"),
        ("/%postname%/", "post"),
    ];
    for (structure, kind) in cases {
        let mut budget = 0;
        loop {
            let result = rolled_back(async |w, ctx| {
                set(w, "permalink_structure", structure).await;
                let args = PostArgs {
                    post_type: kind.into(),
                    ..page("random")
                };
                let id = wp_insert_post(w, ctx, args).await?;
                let post = w.post(id).await?;
                w.fail_after(budget);
                random_content_flush(w, id, post.as_ref(), None).await?;
                // A deletion has the post's fields at hand, not its row.
                random_content_flush(w, id, None, post.as_ref()).await?;
                flush_rewrite_rules(w).await
            })
            .await;
            match result {
                Err(Error::Db(_)) => budget += 1,
                done => {
                    done.unwrap();
                    break;
                }
            }
        }
        assert!(budget > 3, "{structure} {kind}");
    }
}

fn json(text: &str) -> Value {
    hyscribe_phpser::json_decode(text.as_bytes()).unwrap()
}

/// Whether a type is queryable and randomable, as PHP's rows say
/// (`reference/random`), and which randomable types have a rule, under which
/// slug.
#[test]
fn the_kind_of_a_type_follows_its_registration() {
    let golden = include_str!("../../../hyscribe-http/tests/golden/random-types.tsv");
    let mut rows = 0;
    for row in golden.lines().filter(|row| !row.starts_with("core:")) {
        let [args, queryable, randomable] = row.split('\t').collect::<Vec<_>>()[..] else {
            panic!("a row of three: {row}");
        };
        assert_eq!(
            kind_of(&json(args)),
            (queryable == "1", randomable == "1"),
            "{row}"
        );
        rows += 1;
    }
    assert!(rows > 0);
    let registered = |name: &str, args: &str| (name.to_string(), json(args));
    let types = vec![
        registered("rnd_note", r#"{"public":true,"has_archive":true}"#),
        registered(
            "rnd_off",
            r#"{"public":true,"has_archive":true,"randomable":false}"#,
        ),
        registered("rnd_plain", r#"{"public":true}"#),
        registered("rnd_pg", r#"{"public":true,"randomable":true}"#),
        registered("rnd_hidden", r#"{"randomable":true}"#),
        registered("rnd_slug", r#"{"public":true,"has_archive":"things"}"#),
        registered(
            "rnd_re",
            r#"{"public":true,"has_archive":true,"rewrite":{"slug":"notes"}}"#,
        ),
        registered(
            "rnd_no",
            r#"{"public":true,"has_archive":true,"rewrite":false}"#,
        ),
        registered(
            "rnd_x",
            r#"{"public":true,"has_archive":1,"rewrite":{"slug":5}}"#,
        ),
    ];
    let ruled: Vec<(String, String)> = [
        ("rnd_note", "rnd_note"),
        ("rnd_pg", "rnd_pg"),
        ("rnd_hidden", "rnd_hidden"),
        ("rnd_slug", "things"),
        ("rnd_re", "notes"),
        ("rnd_x", "rnd_x"),
    ]
    .map(|(name, slug)| (name.to_string(), slug.to_string()))
    .to_vec();
    assert_eq!(rule_types(types), ruled);
}

/// Each kind of item an extension registered is handed to the generator as
/// what it is.
#[test]
fn every_registered_item_reaches_the_generator_as_itself() {
    let items = shop_items()
        .into_iter()
        .chain(endpoint_items())
        .collect::<Vec<_>>();
    let made = registered(&items);
    assert_eq!(made.len(), items.len());
    let count = |kind: fn(&Registered) -> bool| made.iter().filter(|item| kind(item)).count();
    assert_eq!(count(|item| matches!(item, Registered::Rule(_))), 6);
    assert_eq!(count(|item| matches!(item, Registered::PostType(_))), 3);
    assert_eq!(count(|item| matches!(item, Registered::Taxonomy(_))), 5);
    assert_eq!(count(|item| matches!(item, Registered::Endpoint(_))), 7);
    assert_eq!(count(|item| matches!(item, Registered::Tag(_))), 5);
    let Registered::Endpoint(endpoint) = &made[14] else {
        panic!("the first endpoint follows the rules");
    };
    assert_eq!((endpoint.name.as_str(), endpoint.places), ("ext-api", 8191));
    assert_eq!(endpoint.query_var.as_deref(), Some("ext-api"));
}

/// The test extension's rules on `init` (`reference/front-routes`).
fn front_rules() -> Vec<RewriteItem> {
    let rule = |regex: &str, query: &str, top| RewriteItem::Rule(regex.into(), query.into(), top);
    vec![
        rule(
            "ext-([a-z]+?)([0-9]+)?\\.xml$",
            "index.php?ext_map=$matches[1]&ext_n=$matches[2]",
            true,
        ),
        rule("ext\\.css$", "index.php?ext_style=1", true),
        rule("ext-late/?$", "index.php?ext_late=1", true),
        rule("ext-early$", "index.php?ext_early=1", true),
        rule("wp-sitemap\\.xml$", "index.php?ext_map=core", true),
        rule("([^/]+)-ext$", "index.php?ext_map=$matches[1]", false),
    ]
}

/// The post types of the test extension's `ext_catalog` state.
fn shop_types() -> Vec<(String, Value)> {
    let types = [
        (
            "ext_product",
            r#"{"public":true,"has_archive":"ext-shop","rewrite":{"slug":"ext-product","with_front":false,"feeds":true}}"#,
        ),
        ("ext_gadget", r#"{"public":true,"has_archive":true}"#),
        (
            "ext_doc",
            r#"{"public":true,"hierarchical":true,"rewrite":{"slug":"ext-docs"}}"#,
        ),
    ];
    types
        .iter()
        .map(|(name, args)| (name.to_string(), json(args)))
        .collect()
}

/// The shop's taxonomies and types, then its rules, as `init` registers them.
fn shop_items() -> Vec<RewriteItem> {
    let taxonomy = |name: &str, args: &str| {
        RewriteItem::Taxonomy(hooks::RegisteredTaxonomy {
            name: name.into(),
            object_types: vec!["ext_product".into()],
            args: json(args),
        })
    };
    let mut items = vec![
        taxonomy(
            "ext_product_cat",
            r#"{"hierarchical":true,"rewrite":{"slug":"ext-product-category","with_front":false,"hierarchical":true}}"#,
        ),
        taxonomy(
            "ext_product_tag",
            r#"{"rewrite":{"slug":"ext-product-tag","with_front":false}}"#,
        ),
        taxonomy(
            "ext_cat_plain",
            r#"{"hierarchical":true,"rewrite":{"slug":"ext-cat-plain"}}"#,
        ),
        taxonomy("ext_cat_off", r#"{"hierarchical":true,"rewrite":false}"#),
        taxonomy(
            "ext_flat_path",
            r#"{"rewrite":{"slug":"ext-flat-path","hierarchical":true}}"#,
        ),
    ];
    items.extend(
        shop_types()
            .into_iter()
            .map(|(name, args)| RewriteItem::PostType(name, args)),
    );
    items.extend(front_rules());
    items
}

/// The endpoints and tags of the test extension's `ext_endpoints` state.
fn endpoint_items() -> Vec<RewriteItem> {
    let endpoint = |name: &str, places, var: Option<&str>| {
        RewriteItem::Endpoint(name.into(), places, var.map(String::from))
    };
    let tag = |tag: &str, regex: &str, query: &str| {
        RewriteItem::Tag(tag.into(), regex.into(), query.into())
    };
    vec![
        endpoint("ext-api", 8191, Some("ext-api")),
        endpoint("ext/file/x", 8191, Some("ext/file/x")),
        endpoint("ext-orders", 4096, Some("ext-orders")),
        endpoint("ext-pay", 4096 | 64, Some("ext_pay")),
        endpoint("ext-none", 64 | 1, None),
        endpoint("ext-year", 8 | 256 | 2048 | 128, Some("ext-year")),
        endpoint("ext-orders", 4096 | 2, Some("ext-orders")),
        tag("%ext_code%", "([a-z]{2})", "ext_code="),
        tag("%ext_num%", "([0-9]+)", "ext_num="),
        tag("%post_id%", "([0-9]{1,9})", "p="),
        tag("%author%", "([a-z0-9-]+)", "author_name="),
        tag("%ext_product_tag%", "([a-z-]+)", "ext_product_tag="),
    ]
}

/// A request's extensions: what they registered for the rules.
struct Registry {
    items: Vec<RewriteItem>,
    types: Vec<(String, Value)>,
}

impl Dispatch for Registry {
    fn attached(&self, _hook: &str) -> bool {
        false
    }
    fn filter(&self, _hook: &str, value: Value, _args: &[Value]) -> Value {
        value
    }
    fn action(&self, _hook: &str, _args: &[Value]) {}
    fn post_types(&self) -> Vec<(String, Value)> {
        self.types.clone()
    }
    fn rewritten(&self) -> Vec<RewriteItem> {
        self.items.clone()
    }
}

/// The stored `rewrite_rules` as the golden files print rules.
async fn stored(write: &mut Write<'_>) -> String {
    let Value::Array(rules) = get_option(write, "rewrite_rules").await.unwrap() else {
        panic!("no rules stored");
    };
    let text = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).into_owned();
    rules
        .iter()
        .map(|(regex, query)| {
            format!(
                "{}\t{}\n",
                text(regex.to_php_string()),
                text(query.to_php_string())
            )
        })
        .collect()
}

/// A flush under a request whose extensions registered a shop stores PHP's
/// rules for it, byte for byte, in PHP's order (`reference/catalog/golden.sh`).
#[tokio::test]
async fn the_stored_rules_hold_the_extensions_types_and_rules() {
    let _one = ONE_AT_A_TIME.lock().await;
    let golden = include_str!("../../../hyscribe-http/tests/golden/catalog-rules.tsv");
    let mut setups = 0;
    for setup in golden.split("setup\t").skip(1) {
        let (structure, expected) = setup.split_once('\n').unwrap();
        let run = rolled_back(async |w, _| {
            set(w, "permalink_structure", structure).await;
            flush_rewrite_rules(w).await?;
            Ok(stored(w).await)
        });
        let shop = Registry {
            items: shop_items(),
            types: shop_types(),
        };
        let dispatch: Arc<dyn Dispatch> = Arc::new(shop);
        let ours = within(Some(dispatch), run).await.unwrap();
        assert_eq!(ours, expected, "{structure}");
        setups += 1;
    }
    assert_eq!(setups, 2);
}

/// With endpoints and rewrite tags too, as `reference/endpoints/golden.sh`
/// records them under each structure and front page.
#[tokio::test]
async fn the_stored_rules_hold_endpoints_and_tags() {
    let _one = ONE_AT_A_TIME.lock().await;
    let golden = include_str!("../../../hyscribe-http/tests/golden/extension-endpoints.tsv");
    let mut setups = 0;
    for setup in golden.split("setup\t").skip(1) {
        let (head, expected) = setup.split_once('\n').unwrap();
        let [structure, shop, front]: [&str; 3] =
            head.split('\t').collect::<Vec<_>>().try_into().unwrap();
        let (mut items, types) = match shop {
            "1" => (shop_items(), shop_types()),
            _ => (front_rules(), Vec::new()),
        };
        items.extend(endpoint_items());
        let dispatch: Arc<dyn Dispatch> = Arc::new(Registry { items, types });
        let run = rolled_back(async |w, _| {
            set(w, "permalink_structure", structure).await;
            set(w, "page_on_front", front).await;
            flush_rewrite_rules(w).await?;
            Ok(stored(w).await)
        });
        let ours = within(Some(dispatch), run).await.unwrap();
        assert_eq!(ours, expected, "{head}");
        setups += 1;
    }
    assert_eq!(setups, 8);
}

/// Where no extension answers (the command line, cron) and a plugin is
/// active, the rules it adds are unknown: a stored list that has them is not
/// replaced by one without, the option is emptied for PHP to make again; with
/// no plugin active the list is stored as always.
#[tokio::test]
async fn a_flush_without_the_extensions_leaves_no_list_without_their_rules() {
    let _one = ONE_AT_A_TIME.lock().await;
    rolled_back(async |w, _| {
        set(w, "permalink_structure", "/%postname%/").await;
        flush_rewrite_rules(w).await?;
        assert!(has_base_rule(w, "random/?$").await);
        let active = Value::Array(vec![(
            Key::Int(0),
            Value::String(b"hyscribe-test/hyscribe-test.php".to_vec()),
        )]);
        update_option(w, "active_plugins", &active, None).await?;
        flush_rewrite_rules(w).await?;
        assert_eq!(get_option(w, "rewrite_rules").await?, Value::Bool(false));
        // Plain permalinks keep none either, as PHP would make it itself.
        set(w, "permalink_structure", "").await;
        flush_rewrite_rules(w).await?;
        assert_eq!(get_option(w, "rewrite_rules").await?, Value::Bool(false));
        Ok(())
    })
    .await
    .unwrap();
    // Extensions answering, none with rules, the list is stored.
    let none = Registry {
        items: Vec::new(),
        types: Vec::new(),
    };
    let dispatch: Arc<dyn Dispatch> = Arc::new(none);
    let run = rolled_back(async |w, _| {
        set(w, "permalink_structure", "/%postname%/").await;
        let active = Value::Array(vec![(Key::Int(0), Value::String(b"a/a.php".to_vec()))]);
        update_option(w, "active_plugins", &active, None).await?;
        flush_rewrite_rules(w).await?;
        assert!(has_base_rule(w, "random/?$").await);
        Ok(())
    });
    within(Some(dispatch), run).await.unwrap();
    // Each failed statement of the deletion fails the flush.
    let mut budget = 0;
    loop {
        let result = rolled_back(async |w, _| {
            set(w, "permalink_structure", "/%postname%/").await;
            flush_rewrite_rules(w).await?;
            let active = Value::Array(vec![(Key::Int(0), Value::String(b"a/a.php".to_vec()))]);
            update_option(w, "active_plugins", &active, None).await?;
            w.fail_after(budget);
            flush_rewrite_rules(w).await
        })
        .await;
        match result {
            Err(Error::Db(_)) => budget += 1,
            done => {
                done.unwrap();
                break;
            }
        }
    }
    assert!(budget > 1, "{budget}");
}
