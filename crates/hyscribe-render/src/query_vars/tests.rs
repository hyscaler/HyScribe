// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::{Arc, Mutex};

use hyscribe_model::hooks::{Dispatch, scoped};
use hyscribe_model::{Post, PostQuery, Term};
use hyscribe_phpser::{json_decode, json_encode};

use super::*;
use crate::core_blocks::QueryContext;
use crate::site::{Request, Site};
use crate::template::Renderer;
use crate::theme::twentytwentyfive;
use crate::types::{PostType, Taxonomy};

/// A shop with sticky posts as stored, keeping the arguments it is asked.
struct Shop {
    sticky: &'static str,
    types: Vec<PostType>,
    taxonomies: Vec<Taxonomy>,
    asked: Mutex<Vec<String>>,
}

impl Shop {
    fn new(sticky: &'static str) -> Shop {
        let kind = |name: &str, args: &str| {
            PostType::registered(name, &json_decode(args.as_bytes()).unwrap())
        };
        Shop {
            sticky,
            types: vec![
                kind("ext_book", r#"{"public":true,"hierarchical":true}"#),
                kind("ext_flat", r#"{"public":true}"#),
                kind("ext_kept", r#"{"hierarchical":true}"#),
            ],
            taxonomies: vec![
                Taxonomy::registered("ext_open", &[], &Value::Null),
                Taxonomy::registered(
                    "ext_shut",
                    &[],
                    &array(vec![("public", Value::Bool(false))]),
                ),
            ],
            asked: Mutex::default(),
        }
    }
}

impl Site for Shop {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        (name == "sticky_posts").then(|| self.sticky.as_bytes().to_vec())
    }

    fn home_url(&self) -> Vec<u8> {
        Vec::new()
    }

    fn post(&self, _: u64) -> Option<Post> {
        None
    }

    fn post_terms(&self, _: u64, _: &str) -> Vec<Term> {
        Vec::new()
    }

    fn post_meta(&self, _: u64, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn query(&self, _: &PostQuery) -> Vec<Post> {
        Vec::new()
    }

    fn post_types(&self) -> &[PostType] {
        &self.types
    }

    fn taxonomies(&self) -> &[Taxonomy] {
        &self.taxonomies
    }

    fn loop_query(&self, args: &Value) -> LoopFound {
        self.asked.lock().unwrap().push(json(args));
        LoopFound {
            found: 3,
            ..LoopFound::default()
        }
    }
}

fn json(value: &Value) -> String {
    String::from_utf8(json_encode(value).unwrap()).unwrap()
}

/// The arguments PHP makes of `query` on its page `page`, in post 9.
fn vars(sticky: &'static str, query: &str, page: i64) -> String {
    let (theme, site) = (twentytwentyfive(), Shop::new(sticky));
    let request = Request::default();
    let mut context = Renderer::new(&theme, &site, &request).context.clone();
    context.post_id = Some(9);
    let query = json_decode(query.as_bytes()).unwrap();
    json(&php_vars(&context, &query, page))
}

const STUCK: &str = "a:2:{i:0;i:7;i:1;i:8;}";

/// What follows `order` and `orderby` for each field of a block's query.
#[test]
fn a_query_s_fields_are_php_s_arguments() {
    for (query, rest) in [
        ("{}", r#""post__not_in":[],"tax_query":[]"#),
        (
            r#"{"sticky":"only"}"#,
            r#""post__not_in":[],"tax_query":[],"post__in":[7,8],"ignore_sticky_posts":1"#,
        ),
        (
            r#"{"sticky":"exclude","exclude":[5,0,"6"],"excludeCurrent":true}"#,
            r#""post__not_in":[7,8,5,6,9],"tax_query":[]"#,
        ),
        (
            r#"{"sticky":"ignore","excludeCurrent":false}"#,
            r#""post__not_in":[],"tax_query":[],"ignore_sticky_posts":1"#,
        ),
        (
            r#"{"perPage":4,"offset":-2}"#,
            r#""post__not_in":[],"tax_query":[],"offset":10,"posts_per_page":4"#,
        ),
        (
            r#"{"perPage":"4","offset":"x"}"#,
            r#""post__not_in":[],"tax_query":[],"offset":8,"posts_per_page":4"#,
        ),
        (
            r#"{"perPage":"x","offset":1}"#,
            r#""post__not_in":[],"tax_query":[]"#,
        ),
        (
            r#"{"author":[3,0,"4"],"search":"0"}"#,
            r#""post__not_in":[],"tax_query":[],"author__in":{"0":3,"2":4}"#,
        ),
        (
            r#"{"author":"x,3","search":"tea"}"#,
            r#""post__not_in":[],"tax_query":[],"author__in":{"1":3},"s":"tea""#,
        ),
        (
            r#"{"author":3}"#,
            r#""post__not_in":[],"tax_query":[],"author":3"#,
        ),
        (
            r#"{"author":0,"parents":[1]}"#,
            r#""post__not_in":[],"tax_query":[]"#,
        ),
    ] {
        let expected = format!(r#"{{"post_type":"post","order":"DESC","orderby":"date",{rest}}}"#);
        assert_eq!(vars(STUCK, query, 3), expected, "{query}");
    }
    let none = vars("a:0:{}", r#"{"sticky":"only"}"#, 1);
    assert!(none.contains(r#""post__in":[0]"#), "{none}");
}

/// A type without pages of its own is not listed, only a hierarchical one
/// has parents, and an order that is none stays the default.
#[test]
fn types_parents_and_orders() {
    let start = |query: &str| {
        let vars = vars(STUCK, query, 1);
        let (start, rest) = vars
            .split_once(r#","post__not_in":[],"tax_query":[]"#)
            .unwrap();
        (start.to_owned(), rest.to_owned())
    };
    let parents = r#","post_parent__in":{"0":2,"2":3}}"#;
    for (name, shown, rest) in [
        ("page", "page", parents),
        ("ext_book", "ext_book", parents),
        ("ext_flat", "ext_flat", "}"),
        ("attachment", "attachment", "}"),
        ("ext_kept", "post", "}"),
        ("none", "post", "}"),
    ] {
        let query = format!(
            r#"{{"postType":"{name}","parents":[2,"2",3],"order":"asc","orderBy":"title"}}"#
        );
        let expected = format!(r#"{{"post_type":"{shown}","order":"ASC","orderby":"title""#);
        assert_eq!(start(&query), (expected, rest.to_owned()), "{name}");
    }
    let (odd, _) = start(r#"{"order":"up"}"#);
    assert_eq!(
        odd,
        r#"{"post_type":"post","order":"DESC","orderby":"date""#
    );
}

/// The old and the new form of `taxQuery` after the older lists of IDs, and
/// the post formats beside them.
#[test]
fn terms_and_formats_are_php_s_clauses() {
    let tax = |query: &str| {
        let vars = json_decode(vars(STUCK, query, 1).as_bytes()).unwrap();
        json(vars.get_str("tax_query").unwrap())
    };
    let ids = tax(
        r#"{"categoryIds":[1,0],"tagIds":[2],"taxQuery":{"post_tag":[3],"none":[4],"ext_shut":[5],"ext_open":[6],"category":[]}}"#,
    );
    assert_eq!(
        ids,
        concat!(
            r#"[{"taxonomy":"category","terms":[1],"include_children":false},"#,
            r#"{"taxonomy":"post_tag","terms":[2],"include_children":false},"#,
            r#"{"taxonomy":"post_tag","terms":[3],"include_children":false},"#,
            r#"{"taxonomy":"ext_open","terms":[6],"include_children":false}]"#
        )
    );
    let parts = tax(r#"{"taxQuery":{"exclude":{"category":[1]},"include":{"post_tag":[2]}}}"#);
    assert_eq!(
        parts,
        concat!(
            r#"[{"taxonomy":"post_tag","terms":[2],"operator":"IN","include_children":false},"#,
            r#"{"taxonomy":"category","terms":[1],"operator":"NOT IN","include_children":false}]"#
        )
    );
    let missing = r#"{"taxonomy":"post_format","field":"slug","operator":"NOT EXISTS"}"#;
    let aside = r#"{"taxonomy":"post_format","field":"slug","terms":["post-format-aside"],"operator":"IN"}"#;
    assert_eq!(
        tax(r#"{"format":["aside","standard","bogus"]}"#),
        format!(r#"{{"relation":"OR","0":{missing},"1":{aside}}}"#)
    );
    assert_eq!(
        tax(r#"{"format":["aside"]}"#),
        format!(r#"{{"relation":"OR","0":{aside}}}"#)
    );
    assert_eq!(tax(r#"{"format":["bogus"]}"#), "[]");
    assert_eq!(
        tax(r#"{"categoryIds":[1],"format":["standard"]}"#),
        format!(
            r#"{{"relation":"AND","0":[{{"taxonomy":"category","terms":[1],"include_children":false}}],"1":{{"relation":"OR","0":{missing}}}}}"#
        )
    );
}

/// An extension whose callback puts its page in the arguments, but on page 1.
struct Pages;

impl Dispatch for Pages {
    fn attached(&self, hook: &str) -> bool {
        hook == QUERY_VARS
    }

    fn filter(&self, _: &str, value: Value, args: &[Value]) -> Value {
        match args {
            [_, Value::Int(1)] => value,
            args => list(args.iter().cloned()),
        }
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// Only arguments the callback changed are a query of the site's own, and a
/// query without a `$block` to hand over asks no one.
#[test]
fn only_changed_arguments_are_looked_up() {
    let (theme, site) = (twentytwentyfive(), Shop::new(STUCK));
    let request = Request::default();
    let mut context = Renderer::new(&theme, &site, &request).context.clone();
    let pages: Arc<dyn Dispatch> = Arc::new(Pages);
    let found = |context: &Context<'_>, page: i64| {
        scoped(&pages, || changed(context, page)).map(|found| found.found)
    };
    assert_eq!(found(&context, 2), None);
    context.query = Some(QueryContext::default());
    assert_eq!(found(&context, 2), None);
    context.query = Some(QueryContext {
        block: Some(text(b"block")),
        ..QueryContext::default()
    });
    assert_eq!(found(&context, 1), None);
    assert_eq!(found(&context, 2), Some(3));
    assert_eq!(*site.asked.lock().unwrap(), [r#"["block",2]"#]);
}

/// An extension that keeps what its callback is handed.
struct Kept(Mutex<Vec<Value>>);

impl Dispatch for Kept {
    fn attached(&self, hook: &str) -> bool {
        hook == QUERY_VARS
    }

    fn filter(&self, _: &str, value: Value, args: &[Value]) -> Value {
        self.0.lock().unwrap().extend_from_slice(args);
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// The callback is handed the block of the loop that asks, with its
/// attributes and the context it uses.
#[test]
fn the_callback_is_handed_the_block() {
    let (theme, site) = (twentytwentyfive(), Shop::new(STUCK));
    let request = Request::default();
    let kept = Arc::new(Kept(Mutex::default()));
    let dispatch: Arc<dyn Dispatch> = kept.clone();
    let markup = r#"<!-- wp:query {"queryId":4,"query":{"perPage":2,"inherit":false}} --><!-- wp:post-template {"className":"own"} --><!-- wp:post-title /--><!-- /wp:post-template --><!-- /wp:query -->"#;
    scoped(&dispatch, || {
        Renderer::new(&theme, &site, &request).render(markup.as_bytes())
    });
    let kept = kept.0.lock().unwrap();
    let [block, Value::Int(1)] = &kept[..] else {
        panic!("{kept:?}")
    };
    let name = |path: &[&str]| json(block.get_path(path).unwrap());
    assert_eq!(name(&["name"]), r#""core\/post-template""#);
    assert_eq!(name(&["attributes", "className"]), r#""own""#);
    assert_eq!(
        name(&["parsed_block", "innerBlocks", "0", "blockName"]),
        r#""core\/post-title""#
    );
    assert_eq!(
        name(&["context", "query"]),
        r#"{"perPage":2,"inherit":false}"#
    );
    assert_eq!(name(&["context", "queryId"]), "4");
}
