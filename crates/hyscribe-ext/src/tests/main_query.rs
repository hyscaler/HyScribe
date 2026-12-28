// SPDX-License-Identifier: AGPL-3.0-or-later

//! The `main-query` interface (SDK 0.9, ADR 0033) over the test extension:
//! `pre_get_posts` and the clause filters fire in `WP_Query`'s order, and
//! each call is served on its own hooks, its grants and the checker first.

use std::collections::{BTreeMap, BTreeSet};

use hyscribe_sqlcheck::clauses::{Compare, JoinKind, Operand, Ref, Scalar};

use super::*;

/// What the probe's callbacks recorded, one hook a part.
fn ran(site: &TestSite) -> Vec<String> {
    let kept = site.option("ext_ran").map(|ran| ran.to_php_string());
    let kept = String::from_utf8_lossy(&kept.unwrap_or_default()).into_owned();
    kept.split_terminator('|').map(str::to_owned).collect()
}

#[test]
fn the_main_query_s_hooks_change_it_through_typed_calls() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    site.set_option("ext_catalog", "probe");
    let request = loaded.request(&site);
    let vars = BTreeMap::from([
        ("paged".to_owned(), Value::Int(2)),
        ("post_type".to_owned(), Value::String(b"ext_item".to_vec())),
    ]);
    let flags = BTreeSet::from(["is_home".to_owned(), "is_main_query".to_owned()]);
    let changed = request.main_query(vars, flags);
    let ran = ran(&site);
    let refused = |kind: &str, why: &str| format!("Err(SdkError::{kind}(\"{why}\"))");
    let invalid = |why: &str| refused("Invalid", why);
    let pre_get_posts = [
        "Ok(Int(2)) Ok(Text(\"\")) Ok(true) Ok(false)".to_owned(),
        invalid("is_nothing is not a conditional tag served"),
        invalid("not served"),
        invalid("a var's name is 1 to 64 bytes and its value at most 64 KiB"),
        refused("Denied", "meta key _secret is not in the manifest"),
        refused(
            "Denied",
            "taxonomy ext_none is not in the manifest's [taxonomies] read",
        ),
        refused(
            "Denied",
            "taxonomy ext_none is not in the manifest's [taxonomies] read",
        ),
        "Ok(()) Ok(Int(3)) Ok(()) Ok(())".to_owned(),
        invalid("a var's name is 1 to 64 bytes and its value at most 64 KiB"),
        "Ok(())".to_owned(),
        invalid("a value that does not decode"),
        refused("Denied", "answered on posts_join or posts_clauses only"),
    ];
    let posts_where = [
        "Ok(()) Ok(())".to_owned(),
        invalid("a column is a posts column or alias.column"),
        invalid("an unknown comparison"),
        invalid("IN takes a list"),
        invalid("a value that does not decode"),
        refused("Denied", "answered on pre_get_posts only"),
    ];
    let children = [
        "Ok(())".to_owned(),
        refused("Denied", "post type post is not in the manifest"),
        invalid("a post type the extension registered"),
        invalid("a join reads 1 to 16 columns, each once"),
        invalid("ext_lookup has no column nothing"),
        invalid("an unknown comparison"),
        invalid("IN takes a list"),
        invalid("a value that does not decode"),
        refused("Denied", "wp_ext_none is not a table [database] grants"),
    ];
    let posts_join = [
        "Ok(())".to_owned(),
        invalid("the alias names another join"),
        invalid("ext_lookup has no column nothing"),
        invalid("a table, alias or column name breaks the name rule"),
        refused("Denied", "wp_ext_none is not a table [database] grants"),
        refused("Denied", "comment_author_email needs [database] personal"),
    ];
    let posts_orderby = [
        "Ok(())".to_owned(),
        invalid("an order sorts by 1 to 16 columns"),
        invalid("the join reads no such column"),
        invalid("a column is a posts column or alias.column"),
    ];
    let expected = [
        pre_get_posts.join(" "),
        "60 Ok(())".to_owned(),
        posts_where.join(" "),
        children.join(" "),
        posts_join.join(" "),
        posts_orderby.join(" "),
        "Ok(Int(3)) Ok(Text(\"\"))".to_owned(),
    ];
    assert_eq!(ran, expected);
    let big = Value::String(vec![b'a'; 64 << 10]);
    let mut vars = BTreeMap::from([
        ("ext_big".to_owned(), big),
        ("posts_per_page".to_owned(), Value::Int(3)),
        ("s".to_owned(), Value::String(b"x".to_vec())),
        ("v".repeat(64), Value::Int(1)),
    ]);
    vars.extend((0..60).map(|i| (format!("ext_{i}"), Value::Int(1))));
    vars.insert("ext_0".to_owned(), Value::Int(2));
    assert_eq!(changed.vars, vars);
    let clauses = changed.clauses.unwrap();
    assert_eq!(clauses.joins().len(), 1);
    assert_eq!(clauses.joins()[0].0, JoinKind::Left);
    assert_eq!(
        clauses.joins()[0].1.sql(),
        "SELECT `product_id` AS `hs_k`, `product_id` AS `hs_c0`, `min_price` AS `hs_c1`, \
         `max_price` AS `hs_c2`, `total_sales` AS `hs_c3`, `average_rating` AS `hs_c4`, \
         `rating_count` AS `hs_c5` FROM `wp_ext_lookup`"
    );
    let listed = Operand::List(vec![Scalar::Int(1), Scalar::Int(2)]);
    assert_eq!(
        clauses.conditions(),
        [
            (
                Ref::Joined(0, 1),
                Compare::GreaterOrEqual,
                Operand::One(Scalar::Float(1.5))
            ),
            (Ref::Post("ID"), Compare::In, listed)
        ]
    );
    let [(children, derived)] = clauses.children() else {
        panic!("one condition on children");
    };
    assert_eq!(children.child_type(), "ext_item");
    assert_eq!(
        derived.sql(),
        "SELECT `product_id` AS `hs_k`, `min_price` AS `hs_c0` FROM `wp_ext_lookup`"
    );
    let range = [
        (0, Compare::GreaterOrEqual, Operand::One(Scalar::Float(1.5))),
        (0, Compare::Less, Operand::One(Scalar::Int(9))),
    ];
    assert_eq!(children.conditions(), range);
    assert_eq!(
        clauses.order(),
        Some(&[(Ref::Joined(0, 1), false), (Ref::Post("ID"), true)][..])
    );
    assert_eq!(request.reports(), []);
    Ok(())
}

/// The conditions and the order another extension gave the query are left as
/// they are or taken out, never changed without a grant for what they name.
#[test]
fn the_conditions_of_others_are_left_or_granted() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    site.set_option("ext_catalog", "others");
    let request = loaded.request(&site);
    let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
    let terms = json(r#"[{"taxonomy":"ext_none","terms":[1]}]"#);
    let vars = BTreeMap::from([
        ("meta_key".to_owned(), text("_secret")),
        ("tax_query".to_owned(), terms.clone()),
    ]);
    let changed = request.main_query(vars, BTreeSet::new());
    let denied = |why: &str| format!("Err(SdkError::Denied(\"{why}\"))");
    let meta = denied("meta key _secret is not in the manifest");
    let taxonomy = denied("taxonomy ext_none is not in the manifest's [taxonomies] read");
    let expected = [vec![meta; 5], vec![taxonomy], vec!["Ok(())".to_owned(); 5]];
    assert_eq!(ran(&site), [expected.concat().join(" ")]);
    let set = BTreeMap::from([
        ("meta_key".to_owned(), text("")),
        ("orderby".to_owned(), text("title")),
        ("post__in".to_owned(), json("[1]")),
        ("tax_query".to_owned(), terms),
    ]);
    assert_eq!(changed.vars, set);
    Ok(())
}

/// Nothing fires without a callback on one of the hooks; one fired outside
/// a main query finds none.
#[test]
fn the_hooks_fire_for_a_main_query_only() -> Result<(), Fault> {
    let loaded = load(&[], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    assert!(!request.has_main_query_hooks());
    let changed = request.main_query(BTreeMap::new(), BTreeSet::new());
    assert!(changed.vars.is_empty() && changed.clauses.is_none());
    let loaded = load(&["ext"], Limits::default())?;
    site.set_option("ext_catalog", "probe");
    let request = loaded.request(&site);
    assert!(request.has_main_query_hooks());
    request.action("pre_get_posts", &[]);
    let ran = ran(&site);
    let none = "Err(SdkError::Failed(\"no main query is running\"))";
    assert!(ran[0].starts_with(&format!("{none} {none}")), "{ran:?}");
    let changed = request.main_query(BTreeMap::new(), BTreeSet::new());
    assert!(changed.clauses.is_some());
    site.set_option("ext_catalog", "dangling");
    let changed = request.main_query(BTreeMap::new(), BTreeSet::new());
    assert!(changed.refused && changed.clauses.is_none());
    let report = Report {
        extension: "ext".into(),
        hook: "posts_clauses".into(),
        callback: None,
        fault: Fault::Guest("its clauses: no join of its own has the alias".into()),
    };
    assert_eq!(request.reports(), [report]);
    Ok(())
}

/// At most `MAX_VARS` vars are set by each extension, and one set already
/// may be set again; the hooks' arguments are the vars with those set and
/// the empty clauses.
#[test]
fn the_query_holds_its_vars_and_its_hooks_arguments() {
    use crate::main_query::MainQuery;
    let vars = BTreeMap::from([("paged".to_owned(), Value::Int(2))]);
    let mut query = MainQuery::new(vars, BTreeSet::new(), Default::default());
    assert!(query.room_for(0, "a", 1));
    query.set(0, "a", Value::Int(1));
    query.set(0, "paged", Value::Int(3));
    assert!(query.room_for(0, "a", 2) && query.room_for(0, "paged", 2));
    assert!(!query.room_for(0, "b", 2) && query.room_for(0, "b", 3));
    // One extension's vars do not use up another's.
    assert!(query.room_for(1, "b", 1));
    query.set(1, "b", Value::Int(1));
    assert!(!query.room_for(1, "c", 1) && query.room_for(1, "b", 1));
    assert!(query.room_for(0, "c", 3));
    // The query's own vars are those given, typed as `WP_Query` holds them
    // (`INTS`, `LISTS`), with those set.
    assert_eq!(query.current().len(), 3 + 7 + 15);
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let Value::Array(argument) = query.argument() else {
        panic!("the argument is the vars");
    };
    let held = |name: &str| {
        argument
            .iter()
            .find(|(k, _)| *k == key(name))
            .map(|(_, v)| v)
    };
    assert_eq!(held("a"), Some(&Value::Int(1)));
    assert_eq!(held("b"), Some(&Value::Int(1)));
    assert_eq!(held("paged"), Some(&Value::Int(3)));
    assert_eq!(held("year"), Some(&Value::Int(0)));
    assert_eq!(held("post__in"), Some(&Value::Array(Vec::new())));
    assert_eq!(held("hour"), None);
    let clauses = MainQuery::clause_texts();
    let names = [
        "where", "groupby", "join", "orderby", "distinct", "fields", "limits",
    ];
    let empty = names.map(|name| (key(name), Value::String(Vec::new())));
    assert_eq!(clauses, Value::Array(empty.to_vec()));
}

/// A query takes at most 256 conditions, typed ones and the clauses of the
/// queries it sets, and a request at most 1024 over its main queries.
#[test]
fn conditions_are_capped_for_a_query_and_for_a_request() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    site.set_option("ext_catalog", "caps");
    let request = loaded.request(&site);
    let clean = |text: &str| text.replace("Ok(())", "ok");
    for _ in 0..4 {
        request.main_query(BTreeMap::new(), BTreeSet::new());
    }
    let first = ran(&site);
    // Each of the four runs: 250 clauses, then ten more refused; of the
    // eight conditions after them six fit.
    let query = "Err(SdkError::Invalid(\"at most 256 conditions are added to a query\"))";
    for run in 0..4 {
        let (set, add) = (&first[run * 2], &first[run * 2 + 1]);
        assert_eq!(clean(set), format!("ok {query}"), "{first:?}");
        assert_eq!(
            clean(add),
            format!("ok ok ok ok ok ok {query} {query}"),
            "{first:?}"
        );
    }
    // The request's 1024 are spent: the fifth query takes none.
    request.main_query(BTreeMap::new(), BTreeSet::new());
    let last = ran(&site);
    let request_cap = "Err(SdkError::Invalid(\"at most 1024 conditions are added in a request\"))";
    assert!(last[8].starts_with(request_cap), "{last:?}");
    Ok(())
}

#[test]
fn a_query_s_budget_is_taken_from_the_request_s() {
    use crate::main_query::MainQuery;
    let request = std::sync::Arc::<std::sync::atomic::AtomicUsize>::default();
    let mut first = MainQuery::new(BTreeMap::new(), BTreeSet::new(), request.clone());
    assert_eq!(first.spend(256), Ok(()));
    assert!(first.spend(1).is_err());
    for _ in 0..3 {
        let mut next = MainQuery::new(BTreeMap::new(), BTreeSet::new(), request.clone());
        assert_eq!(next.spend(256), Ok(()));
    }
    let mut last = MainQuery::new(BTreeMap::new(), BTreeSet::new(), request.clone());
    assert_eq!(
        last.spend(1),
        Err("at most 1024 conditions are added in a request")
    );
    // A refusal takes nothing from the request.
    assert_eq!(request.load(std::sync::atomic::Ordering::Relaxed), 1024);
}

/// The vars the request gives are held as `WP_Query` holds them: integers
/// by `absint()`, those that are integers only when given left '' when
/// empty, lists empty, and `cat` with its digits, commas and minus signs.
#[test]
fn the_request_s_vars_are_typed_as_wp_query_holds_them() {
    use crate::main_query::MainQuery;
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let vars = BTreeMap::from([
        ("year".to_owned(), text("-2024")),
        ("paged".to_owned(), text("abc")),
        ("hour".to_owned(), text("")),
        ("minute".to_owned(), text("7")),
        ("cat".to_owned(), text("1,x-2")),
    ]);
    let query = MainQuery::new(vars, BTreeSet::new(), Default::default());
    let held = query.current();
    assert_eq!(held["year"], Value::Int(2024));
    assert_eq!(held["paged"], Value::Int(0));
    assert_eq!(held["hour"], text(""));
    assert_eq!(held["minute"], Value::Int(7));
    assert_eq!(held["cat"], text("1,-2"));
    assert_eq!(held["day"], Value::Int(0));
    assert_eq!(held["post__in"], Value::Array(Vec::new()));
}
