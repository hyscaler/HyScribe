// SPDX-License-Identifier: AGPL-3.0-or-later

#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;

use super::*;
use crate::{Float, Policy, Scopes, check};
use hyscribe_phpser::Key;

fn names(list: &[&str]) -> BTreeSet<String> {
    list.iter().map(|name| (*name).to_owned()).collect()
}

/// The policy of an extension owning `lookup` and reading `posts`,
/// `postmeta` under `_price`, and comments without their personal columns.
fn policy<R>(run: impl FnOnce(Policy<'_>) -> R) -> R {
    let (own, read) = (
        names(&["lookup"]),
        names(&["posts", "postmeta", "comments"]),
    );
    let scopes = Scopes {
        meta_read: names(&["_price"]),
        ..Scopes::default()
    };
    run(Policy {
        prefix: "wp_",
        own: &own,
        read: &read,
        write: &BTreeSet::new(),
        personal: false,
        scopes: &scopes,
    })
}

/// `join`'s derived table as the checker passes it for [`policy`].
fn checked(join: &Join) -> Result<CheckedStatement, Refused> {
    policy(|policy| check(policy, &join.derived("wp_")?))
}

fn joined(alias: &str, column: &str) -> Column {
    Column::Joined(alias.into(), column.into())
}

fn text(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|name| (*name).to_owned()).collect()
}

fn lookup(alias: &str, kind: JoinKind) -> Join {
    let columns = strings(&["min_price", "total_sales"]);
    Join::new(("lookup", alias, "product_id"), &columns, kind).unwrap()
}

/// `spec` with `owner`'s `join` added, checked.
fn add(spec: &mut Spec, owner: usize, join: Join) -> Result<(), Refused> {
    let derived = checked(&join).unwrap();
    spec.join(owner, join, derived)
}

#[test]
fn names_follow_the_name_rule() {
    let left = JoinKind::Left;
    let x = strings(&["x"]);
    assert_eq!(lookup("l", left).table(), "lookup");
    assert_eq!(
        lookup("l", left).read().collect::<Vec<_>>(),
        ["product_id", "min_price", "total_sales"]
    );
    for (table, alias, on, columns) in [
        ("look up", "l", "id", &x),
        ("lookup", "l`", "id", &x),
        ("lookup", "l", "id) x", &x),
        ("", "l", "id", &x),
        ("lookup", "l", "id", &strings(&["a b"])),
        ("lookup", "l", "id", &strings(&[])),
        ("lookup", "l", "id", &strings(&["x", "X"])),
        ("lookup", "l", "id", &strings(&["c"; MAX_SORTS + 1])),
    ] {
        let refused = Join::new((table, alias, on), columns, left);
        assert!(
            matches!(refused, Err(Refused::Invalid(_))),
            "{table} {alias} {on} {columns:?}"
        );
    }
    let most: Vec<String> = (0..MAX_SORTS).map(|n| format!("c{n}")).collect();
    assert!(Join::new(("lookup", "l", "id"), &most, left).is_ok());
    assert_eq!(Column::parse("ID", "wp_"), Ok(Column::Post("ID")));
    assert_eq!(
        Column::parse("wp_posts.menu_order", "wp_"),
        Ok(Column::Post("menu_order"))
    );
    assert_eq!(
        Column::parse("l.min_price", "wp_"),
        Ok(joined("l", "min_price"))
    );
    assert_eq!(
        Column::parse("wp_posts.x", "wp_"),
        Ok(joined("wp_posts", "x"))
    );
    for refused in [
        "post_password",
        "id",
        "l.",
        ".x",
        "l.x.y",
        "l.m`",
        "l x.y",
        "a",
    ] {
        assert!(Column::parse(refused, "wp_").is_err(), "{refused}");
    }
}

#[test]
fn comparisons_and_values_are_typed() {
    let all = [
        ("=", Compare::Equal),
        ("!=", Compare::NotEqual),
        ("<>", Compare::NotEqual),
        ("<", Compare::Less),
        ("<=", Compare::LessOrEqual),
        (">", Compare::Greater),
        (">=", Compare::GreaterOrEqual),
        ("in", Compare::In),
        ("NOT IN", Compare::NotIn),
        ("like", Compare::Like),
        ("NOT LIKE", Compare::NotLike),
        ("is null", Compare::IsNull),
        ("IS NOT NULL", Compare::IsNotNull),
    ];
    for (text, compare) in all {
        assert_eq!(Compare::parse(text), Ok(compare));
    }
    for refused in ["==", "REGEXP", "NOT  IN", " =", ""] {
        assert!(Compare::parse(refused).is_err(), "{refused}");
    }
    let parse = Operand::parse;
    assert_eq!(parse(Compare::IsNull, &Value::Null), Ok(Operand::Nothing));
    assert!(parse(Compare::IsNotNull, &Value::Int(1)).is_err());
    assert_eq!(
        parse(Compare::Equal, &Value::Bool(true)),
        Ok(Operand::One(Scalar::Int(1)))
    );
    assert_eq!(
        parse(Compare::Less, &Value::Int(-3)),
        Ok(Operand::One(Scalar::Int(-3)))
    );
    let half = Value::Float(Float::from_f64(0.5));
    assert_eq!(
        parse(Compare::Greater, &half),
        Ok(Operand::One(Scalar::Float(0.5)))
    );
    let nan = Value::Float(Float::from_f64(f64::NAN));
    assert!(parse(Compare::Greater, &nan).is_err());
    assert_eq!(
        parse(Compare::Like, &text("%a%")),
        Ok(Operand::One(Scalar::Text("%a%".into())))
    );
    let long = Value::String(vec![b'a'; MAX_VALUE]);
    assert!(parse(Compare::Equal, &long).is_ok());
    let longer = Value::String(vec![b'a'; MAX_VALUE + 1]);
    assert!(parse(Compare::Equal, &longer).is_err());
    assert!(parse(Compare::Equal, &Value::String(vec![0xff])).is_err());
    assert!(parse(Compare::Equal, &Value::Null).is_err());
    let list = |n: i64| Value::Array((0..n).map(|i| (Key::Int(i), Value::Int(1))).collect());
    assert_eq!(
        parse(Compare::In, &list(2)),
        Ok(Operand::List(vec![Scalar::Int(1), Scalar::Int(1)]))
    );
    let most = i64::try_from(MAX_ITEMS).unwrap();
    assert!(parse(Compare::NotIn, &list(most)).is_ok());
    assert!(parse(Compare::NotIn, &list(most + 1)).is_err());
    assert!(parse(Compare::In, &list(0)).is_err());
    assert!(parse(Compare::In, &Value::Int(1)).is_err());
    let nested = Value::Array(vec![(Key::Int(0), list(1))]);
    assert!(parse(Compare::In, &nested).is_err());
    assert!(parse(Compare::Equal, &list(1)).is_err());
}

#[test]
fn joins_conditions_and_orders_are_bounded_and_named() {
    let mut spec = Spec::default();
    assert!(spec.is_empty());
    for n in 0..MAX_JOINS {
        add(&mut spec, 0, lookup(&format!("l{n}"), JoinKind::Inner)).unwrap();
    }
    assert!(!spec.is_empty());
    assert!(add(&mut spec, 0, lookup("more", JoinKind::Inner)).is_err());
    let mut spec = Spec::default();
    add(&mut spec, 0, lookup("look", JoinKind::Left)).unwrap();
    assert!(add(&mut spec, 0, lookup("LOOK", JoinKind::Left)).is_err());
    // Another extension's aliases are its own.
    add(&mut spec, 1, lookup("look", JoinKind::Left)).unwrap();
    let condition = |column| Condition {
        column,
        compare: Compare::Equal,
        operand: Operand::One(Scalar::Int(1)),
    };
    assert!(spec.condition(0, condition(joined("look", "x"))).is_err());
    for _ in 0..MAX_CONDITIONS {
        spec.condition(1, condition(joined("Look", "MIN_price")))
            .unwrap();
    }
    assert!(spec.condition(0, condition(Column::Post("ID"))).is_err());
    assert!(spec.order(0, Vec::new()).is_err());
    assert!(spec.order(0, vec![(joined("look", "x"), true)]).is_err());
    let sorts = vec![(Column::Post("ID"), true); MAX_SORTS];
    spec.order(0, sorts.clone()).unwrap();
    let mut more = sorts;
    more.push((Column::Post("ID"), true));
    assert!(spec.order(0, more).is_err());
    let clauses = spec.clauses().unwrap();
    assert_eq!(clauses.joins().len(), 2);
    assert_eq!(clauses.conditions()[0].0, Ref::Joined(1, 0));
}

/// A column may name a join its owner adds later, as `posts_where` runs
/// before `posts_join`; one that never comes, or is another's, refuses the
/// clauses with the owner.
#[test]
fn columns_resolve_when_the_clauses_are_taken() {
    let condition = |column| Condition {
        column,
        compare: Compare::IsNull,
        operand: Operand::Nothing,
    };
    let mut spec = Spec::default();
    spec.condition(2, condition(joined("later", "total_sales")))
        .unwrap();
    add(&mut spec, 2, lookup("later", JoinKind::Left)).unwrap();
    let clauses = spec.clauses().unwrap();
    assert_eq!(clauses.conditions()[0].0, Ref::Joined(0, 1));
    let mut spec = Spec::default();
    add(&mut spec, 0, lookup("theirs", JoinKind::Left)).unwrap();
    spec.condition(1, condition(joined("theirs", "min_price")))
        .unwrap();
    let refused = spec.clauses().unwrap_err();
    assert_eq!(refused, (1, "no join of its own has the alias"));
    let mut spec = Spec::default();
    spec.order(3, vec![(joined("never", "x"), true)]).unwrap();
    assert_eq!(
        spec.clauses().unwrap_err(),
        (3, "no join of its own has the alias")
    );
}

#[test]
fn joins_are_derived_tables_the_checker_passes() {
    let mut spec = Spec::default();
    let price = lookup("price", JoinKind::Left);
    let derived = checked(&price).unwrap();
    assert_eq!(
        derived.sql(),
        "SELECT `product_id` AS `hs_k`, `min_price` AS `hs_c0`, `total_sales` AS `hs_c1` FROM `wp_lookup`"
    );
    spec.join(0, price, derived.clone()).unwrap();
    let meta = Join::new(
        ("postmeta", "meta", "post_id"),
        &strings(&["meta_value"]),
        JoinKind::Inner,
    );
    let meta = meta.unwrap();
    let scoped = checked(&meta).unwrap();
    // The meta table is read in its scope: the keys granted.
    assert!(scoped.sql().contains("`meta_key`"), "{}", scoped.sql());
    assert_eq!(scoped.params()[0], "_price");
    spec.join(0, meta, scoped).unwrap();
    spec.condition(
        0,
        Condition {
            column: joined("PRICE", "min_price"),
            compare: Compare::GreaterOrEqual,
            operand: Operand::One(Scalar::Float(2.5)),
        },
    )
    .unwrap();
    spec.condition(
        0,
        Condition {
            column: Column::Post("post_type"),
            compare: Compare::Equal,
            operand: Operand::One(Scalar::Text("post".into())),
        },
    )
    .unwrap();
    spec.order(
        0,
        vec![
            (joined("price", "total_sales"), false),
            (joined("meta", "meta_value"), true),
            (Column::Post("ID"), false),
        ],
    )
    .unwrap();
    let clauses = spec.clauses().unwrap();
    assert_eq!(clauses.joins()[0], (JoinKind::Left, derived));
    assert_eq!(clauses.joins()[1].0, JoinKind::Inner);
    assert_eq!(
        clauses.conditions(),
        [
            (
                Ref::Joined(0, 0),
                Compare::GreaterOrEqual,
                Operand::One(Scalar::Float(2.5))
            ),
            (
                Ref::Post("post_type"),
                Compare::Equal,
                Operand::One(Scalar::Text("post".into()))
            ),
        ]
    );
    assert_eq!(
        clauses.order(),
        Some(
            &[
                (Ref::Joined(0, 1), false),
                (Ref::Joined(1, 0), true),
                (Ref::Post("ID"), false)
            ][..]
        )
    );
    assert_eq!(Spec::default().clauses().unwrap().order(), None);
}

#[test]
fn the_checker_refuses_what_the_grants_do_not_cover() {
    let refused = |table: &str, column: &str| {
        let join = Join::new((table, "j", "ID"), &strings(&[column]), JoinKind::Inner);
        checked(&join.unwrap()).unwrap_err()
    };
    assert!(matches!(refused("other", "x"), Refused::Table(_)));
    assert!(matches!(refused("users", "user_pass"), Refused::Table(_)));
    assert!(matches!(
        refused("posts", "post_password"),
        Refused::Personal(_)
    ));
    let written = policy(|policy| {
        let statement = Prepared::raw("DELETE FROM wp_lookup").unwrap();
        check(policy, &statement).unwrap()
    });
    let mut spec = Spec::default();
    assert!(spec.join(0, lookup("l", JoinKind::Inner), written).is_err());
    assert!(spec.is_empty());
}

#[test]
fn a_query_s_clauses_are_counted_at_any_depth() {
    let count = |json: &str| clause_count(&hyscribe_phpser::json_decode(json.as_bytes()).unwrap());
    assert_eq!(count("1"), 0);
    assert_eq!(count("[]"), 0);
    assert_eq!(count(r#"[{"taxonomy":"a"},{"taxonomy":"b"}]"#), 2);
    assert_eq!(
        count(r#"{"relation":"OR","x":[{"k":1},[{"k":2},{"k":3}]]}"#),
        5
    );
    let deep = format!("{}1{}", "[".repeat(100), "]".repeat(100));
    assert_eq!(count(&deep), 98);
    assert_eq!(count(r#"[{"taxonomy":"a","terms":[1,2]}]"#), 1);
}

#[test]
fn orders_of_two_owners_follow_each_other_and_an_owner_s_own_is_replaced() {
    let mut spec = Spec::default();
    let by = |name: &'static str, up| vec![(Column::Post(name), up)];
    spec.order(0, by("post_title", true)).unwrap();
    spec.order(1, by("menu_order", false)).unwrap();
    let order = |spec: &Spec| spec.clone().clauses().unwrap().order().unwrap().to_vec();
    assert_eq!(
        order(&spec),
        [
            (Ref::Post("post_title"), true),
            (Ref::Post("menu_order"), false)
        ]
    );
    // The first owner sets its own again: it replaces its own, after the other's.
    spec.order(0, by("post_date", false)).unwrap();
    assert_eq!(
        order(&spec),
        [
            (Ref::Post("menu_order"), false),
            (Ref::Post("post_date"), false)
        ]
    );
    // Together the orders sort by at most 16 columns.
    let many: Vec<_> = (0..MAX_SORTS).map(|_| (Column::Post("ID"), true)).collect();
    assert!(spec.order(2, many.clone()).is_err());
    assert_eq!(order(&spec).len(), 2);
    // One column of another owner's leaves room for 15 only.
    let mut spec = Spec::default();
    spec.order(0, by("ID", true)).unwrap();
    assert!(spec.order(1, many.clone()).is_err());
    assert!(spec.order(1, many[1..].to_vec()).is_ok());
}

/// A condition on comments names a served column, alone or after its table,
/// and none of a person's.
#[test]
fn a_comment_condition_names_a_served_column() {
    let parse = |text: &str| CommentColumn::parse(text, "wp_");
    assert_eq!(
        parse("comment_type"),
        Ok(CommentColumn::Comment("comment_type"))
    );
    let qualified = parse("wp_comments.comment_type");
    assert_eq!(qualified, Ok(CommentColumn::Comment("comment_type")));
    assert_eq!(
        parse("wp_posts.post_type"),
        Ok(CommentColumn::Post("post_type"))
    );
    assert_eq!(parse("post_status"), Ok(CommentColumn::Post("post_status")));
    for text in [
        "comment_author_email",
        "comment_author_IP",
        "comment_content",
        "post_password",
        "post_content",
        "wp_posts.comment_type",
        "wp_comments.post_type",
        "other.comment_type",
        "comment_type OR 1=1",
        "COMMENT_TYPE",
        "",
    ] {
        assert!(parse(text).is_err(), "{text}");
    }
}

#[test]
fn comment_limits_are_bounded_and_tell_whether_they_hold() {
    let mut limits = CommentLimits::default();
    assert!(limits.is_empty() && !limits.is_nothing());
    assert!(!CommentLimits::nothing().is_empty() && CommentLimits::nothing().is_nothing());
    let mut add = || {
        let one = Operand::One(Scalar::Int(1));
        limits.condition(CommentColumn::Comment("comment_ID"), Compare::Equal, one)
    };
    for _ in 0..MAX_CONDITIONS {
        assert_eq!(add(), Ok(()));
    }
    assert!(add().is_err());
    assert!(!limits.is_empty());
    assert_eq!(limits.conditions().len(), MAX_CONDITIONS);
}

/// A condition over a table's rows, one an extension's grants let it read.
#[test]
fn conditions_on_children_are_bounded_and_checked() {
    let equal = |column: &str, n: i64| {
        let operand = Operand::One(Scalar::Int(n));
        (column.to_owned(), Compare::Equal, operand)
    };
    let of = |conditions| Children::new(("lookup", "product_id"), conditions, "variation");
    let two = of(vec![equal("a", 1), equal("b", 2), equal("A", 3)]).unwrap();
    assert_eq!(two.child_type(), "variation");
    assert_eq!(
        two.join().derived("wp_").unwrap().text,
        "SELECT `product_id` AS `hs_k`, `a` AS `hs_c0`, `b` AS `hs_c1` FROM `wp_lookup`"
    );
    let places: Vec<usize> = two.conditions().iter().map(|(at, ..)| *at).collect();
    assert_eq!(places, [0, 1, 0]);
    assert!(of(Vec::new()).is_err());
    assert!(of(vec![equal("a b", 1)]).is_err());
    assert!(of(vec![equal("a", 1); 16]).is_ok());
    assert!(of(vec![equal("a", 1); 17]).is_err());

    let mut spec = Spec::default();
    let derived = checked(two.join()).unwrap();
    for _ in 0..4 {
        assert_eq!(spec.children(two.clone(), derived.clone()), Ok(()));
    }
    let more = spec.children(two.clone(), derived.clone());
    let why = "a main query takes at most 4 conditions on children";
    assert_eq!(more, Err(Refused::Invalid(why.into())));
    assert!(!spec.is_empty());
    let clauses = spec.clauses().unwrap();
    assert_eq!(clauses.children(), vec![(two.clone(), derived); 4]);
    assert_eq!(Spec::default().clauses().unwrap().children(), []);

    let write = Prepared::raw("DELETE FROM `wp_lookup`").unwrap();
    let write = policy(|policy| check(policy, &write)).unwrap();
    let why = "a condition on children reads a derived table";
    assert_eq!(
        Spec::default().children(two, write),
        Err(Refused::Invalid(why.into()))
    );
}
