// SPDX-License-Identifier: AGPL-3.0-or-later

//! How a `tax_query` is read and its terms looked up in the default
//! install; the posts it finds are PHP's in `reference/reads/golden.sh`.

use hyscribe_testkit::fixture_database;

use super::*;

fn registered(name: &str) -> Option<bool> {
    match name {
        "category" => Some(true),
        "post_tag" => Some(false),
        _ => None,
    }
}

fn read(tax_query: &str) -> Option<Option<Group<Asked>>> {
    let value = hyscribe_phpser::json_decode(tax_query.as_bytes()).unwrap();
    super::tax_query(Some(&value), &registered)
}

fn one(clause: &str) -> Asked {
    let group = read(&format!("[{clause}]")).unwrap().unwrap();
    match group.clauses.into_iter().next() {
        Some(Clause::One(asked)) => asked,
        _ => panic!("{clause} is no first order clause"),
    }
}

#[test]
fn a_clause_as_asked() {
    let asked = one(r#"{"taxonomy":"category","terms":["3",-3,4]}"#);
    let plain = Asked {
        taxonomy: "category".into(),
        hierarchical: Some(true),
        operator: Operator::In,
        terms: Terms::Ids(vec![3, 4]),
        children: true,
    };
    assert_eq!(asked, plain);
    let named = one(
        r#"{"taxonomy":"x","field":"name","terms":"A b","operator":"NOT IN","include_children":0}"#,
    );
    assert_eq!(
        named,
        Asked {
            taxonomy: "x".into(),
            hierarchical: None,
            operator: Operator::NotIn(true),
            terms: Terms::Names(vec![b"A b".to_vec()]),
            children: false,
        }
    );
    for (field, terms) in [
        ("term_id", Terms::Ids(vec![0])),
        ("term_taxonomy_id", Terms::TaxonomyIds(vec![0])),
        ("slug", Terms::Slugs(vec![b"a-b".to_vec()])),
    ] {
        let clause = format!(r#"{{"taxonomy":"x","field":"{field}","terms":"A b"}}"#);
        assert_eq!(one(&clause).terms, terms);
    }
    for (operator, read) in [
        ("IN", Operator::In),
        ("in", Operator::In),
        ("not in", Operator::NotIn(false)),
        ("AND", Operator::And(true)),
        ("and", Operator::And(false)),
        ("EXISTS", Operator::Exists),
        ("exists", Operator::Exists),
        ("NOT EXISTS", Operator::NotExists),
        ("not exists", Operator::NotExists),
    ] {
        let clause = format!(r#"{{"taxonomy":"x","operator":"{operator}"}}"#);
        assert_eq!(one(&clause).operator, read);
        assert_eq!(one(&clause).terms, Terms::Ids(Vec::new()));
        assert_eq!(one(&clause).archive(), Some(true));
    }
    assert_eq!(plain.archive(), Some(false));
    assert_eq!(named.archive(), None);
}

#[test]
fn queries_nest() {
    let tag = r#"{"taxonomy":"post_tag","terms":1}"#;
    let group = read(&format!(
        r#"{{"relation":"or","a":{tag},"b":[{tag},{tag}],"c":3}}"#
    ));
    let group = group.unwrap().unwrap();
    assert!(group.any);
    assert_eq!((group.clauses.len(), count(&group)), (2, 3));
    assert!(matches!(&group.clauses[1], Clause::Group(inner) if !inner.any));
    for none in ["[]", "0", "[1]", "[[1]]"] {
        assert_eq!(read(none), Some(None), "{none}");
    }
    assert_eq!(super::tax_query(None, &registered), Some(None));
    let deep = |n: usize| read(&format!("{}{tag}{}", "[".repeat(n), "]".repeat(n)));
    assert!(deep(MAX_DEPTH).is_some());
    assert_eq!(deep(MAX_DEPTH + 1), None);
    let clauses = |n: usize| read(&format!("[{}]", vec![tag; n].join(",")));
    assert!(clauses(MAX_TERM_CLAUSES).is_some());
    assert_eq!(clauses(MAX_TERM_CLAUSES + 1), None);
    let entries = |n: usize| read(&format!("[{}]", vec!["1"; n].join(",")));
    assert!(entries(hyscribe_ext::MAX_QUERY_LIST).is_some());
    assert_eq!(entries(hyscribe_ext::MAX_QUERY_LIST + 1), None);
}

#[test]
fn what_is_not_served() {
    for other in [
        "1",
        r#"[[]]"#,
        r#"[{"terms":[1]}]"#,
        r#"[{"terms":[1],"field":"term_taxonomy_id"}]"#,
        r#"[{"taxonomy":["category"],"terms":[1]}]"#,
        r#"[{"taxonomy":"nav_menu","terms":[1]}]"#,
        r#"[{"taxonomy":"category","terms":[1],"field":"id"}]"#,
        r#"[{"taxonomy":"category","terms":[1],"operator":"LIKE"}]"#,
        r#"[{"taxonomy":"category","terms":[[1]]}]"#,
        r#"[{"taxonomy":"category","terms":"a <b>","field":"name"}]"#,
    ] {
        assert_eq!(read(other), None, "{other}");
    }
    let terms = |n: usize| {
        let ids = vec!["1"; n].join(",");
        read(&format!(r#"[{{"taxonomy":"category","terms":[{ids}]}}]"#))
    };
    assert!(terms(MAX_TERMS).is_some());
    assert_eq!(terms(MAX_TERMS + 1), None);
    let invalid = Value::Array(vec![(
        Key::Int(0),
        Value::Array(vec![(
            Key::String(b"taxonomy".to_vec()),
            Value::String(vec![0xff]),
        )]),
    )]);
    assert_eq!(super::tax_query(Some(&invalid), &registered), None);
}

/// The default install has the category 1 with one post and no tag; its
/// term and `term_taxonomy_id` are both 1.
#[tokio::test]
async fn terms_are_looked_up() {
    let db = hyscribe_db::Db::connect(&fixture_database()).await.unwrap();
    let mut read_of = Read::Shadow(&db);
    let mut found = async |tax_query: &str, mut left: usize| {
        let group = read(tax_query).unwrap().unwrap();
        let found = looked_up(&mut read_of, &group, &mut left).await.unwrap();
        found.map(|group| (group, left))
    };
    let group = |any, tests: Vec<TermTest>| Group {
        any,
        clauses: tests.into_iter().map(Clause::One).collect(),
    };
    let category = r#"{"taxonomy":"category","terms":[1,2]}"#;
    let one = group(false, vec![TermTest::In(vec![1])]);
    let asked = format!("[{category}]");
    assert_eq!(found(&asked, 2).await, Some((Some(one.clone()), 0)));
    assert_eq!(found(&asked, 1).await, None);
    let nested = format!(r#"{{"relation":"OR","0":{asked},"1":{category}}}"#);
    assert_eq!(found(&nested, 3).await, None);
    let both = Group {
        any: true,
        clauses: vec![Clause::Group(one), Clause::One(TermTest::In(vec![1]))],
    };
    assert_eq!(found(&nested, 4).await, Some((Some(both), 0)));

    for (clause, test) in [
        (
            r#""terms":[1],"operator":"NOT IN""#,
            Some(TermTest::NotIn(vec![1])),
        ),
        (
            r#""terms":[1],"operator":"AND""#,
            Some(TermTest::All(vec![1])),
        ),
        (
            r#""terms":[1,2],"operator":"AND""#,
            Some(TermTest::In(Vec::new())),
        ),
        (
            r#""terms":[1,2],"operator":"and""#,
            Some(TermTest::All(vec![1])),
        ),
        (
            r#""terms":[1,2],"field":"term_taxonomy_id","include_children":false,"operator":"and""#,
            Some(TermTest::In(Vec::new())),
        ),
        (
            r#""terms":[1,2],"field":"term_taxonomy_id","operator":"and""#,
            Some(TermTest::All(vec![1])),
        ),
        (
            r#""terms":[1],"operator":"not in""#,
            Some(TermTest::NotIn(vec![1])),
        ),
        (r#""terms":[2]"#, Some(TermTest::In(Vec::new()))),
        (r#""terms":[2],"operator":"NOT IN""#, None),
        (r#""terms":[0]"#, Some(TermTest::In(Vec::new()))),
        (r#""terms":[0],"operator":"AND""#, None),
        (r#""terms":["","0"],"field":"slug","operator":"AND""#, None),
        (r#""terms":[""],"field":"name","operator":"NOT IN""#, None),
        (
            r#""terms":[0],"field":"term_taxonomy_id","operator":"AND""#,
            None,
        ),
        (
            r#""terms":"Uncategorized","field":"slug""#,
            Some(TermTest::In(vec![1])),
        ),
        (
            r#""terms":"Uncategorized","field":"name""#,
            Some(TermTest::In(vec![1])),
        ),
        (
            r#""terms":1,"field":"term_taxonomy_id""#,
            Some(TermTest::In(vec![1])),
        ),
        (
            r#""terms":2,"field":"term_taxonomy_id""#,
            Some(TermTest::In(Vec::new())),
        ),
        (
            r#""operator":"EXISTS""#,
            Some(TermTest::Exists("category".into(), true)),
        ),
        (
            r#""operator":"NOT EXISTS""#,
            Some(TermTest::Exists("category".into(), false)),
        ),
    ] {
        let asked = format!(r#"[{{"taxonomy":"category",{clause}}}]"#);
        let (found, _) = found(&asked, MAX_TERMS).await.unwrap();
        assert_eq!(found, test.map(|test| group(false, vec![test])), "{clause}");
    }
    let unknown = found(r#"[{"taxonomy":"x","operator":"EXISTS"}]"#, 0).await;
    assert_eq!(
        unknown.unwrap().0,
        Some(group(false, vec![TermTest::In(Vec::new())]))
    );
    // Flat taxonomy `term_taxonomy_id` with lowercase `and` skips `transform_query()`.
    let flat_tt = found(
        r#"[{"taxonomy":"post_tag","terms":[1],"field":"term_taxonomy_id","operator":"and"}]"#,
        MAX_TERMS,
    )
    .await;
    assert_eq!(
        flat_tt.unwrap().0,
        Some(group(false, vec![TermTest::In(Vec::new())]))
    );
}

/// A category brings its children, which count to the bound; `AND` of a
/// category given with its child finds nothing, as PHP counts it twice.
#[tokio::test]
async fn children_are_looked_up() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let db = hyscribe_db::Db::connect(&config).await.unwrap();
    let sql = "INSERT INTO wp_terms (term_id, name, slug) \
        VALUES (811, 'Up', 'up'), (812, 'In', 'in'), \
        (813, 'Same', 'same-1'), (814, 'Same', 'same-2');\n\
        INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent) \
        VALUES (911, 811, 'category', '', 0), (912, 812, 'category', '', 811), \
        (913, 813, 'category', '', 0), (914, 814, 'category', '', 0), \
        (915, 813, 'post_tag', '', 0), (916, 814, 'post_tag', '', 0);\n\
        INSERT INTO wp_options (option_name, option_value) \
        VALUES ('category_children', 'a:1:{i:811;a:1:{i:0;i:812;}}');";
    hyscribe_testkit::writes::run_sql(&config, sql.into())
        .await
        .unwrap();
    let mut read_of = Read::Shadow(&db);
    let mut found = async |clause: &str, mut left: usize| {
        let group = read(&format!(r#"[{{"taxonomy":"category",{clause}}}]"#));
        let group = group.unwrap().unwrap();
        let found = looked_up(&mut read_of, &group, &mut left).await.unwrap()?;
        match found?.clauses.into_iter().next() {
            Some(Clause::One(test)) => Some((test, left)),
            _ => None,
        }
    };
    let both = TermTest::In(vec![911, 912]);
    assert_eq!(found(r#""terms":811"#, 2).await, Some((both, 0)));
    assert_eq!(found(r#""terms":811"#, 1).await, None);
    let flat = r#""terms":811,"include_children":false"#;
    assert_eq!(found(flat, 1).await, Some((TermTest::In(vec![911]), 0)));
    let all = r#""terms":811,"operator":"AND""#;
    assert_eq!(
        found(all, 2).await,
        Some((TermTest::All(vec![911, 912]), 0))
    );
    let twice = r#""terms":[811,812],"operator":"AND""#;
    assert_eq!(found(twice, 4).await, Some((TermTest::In(Vec::new()), 2)));
    let twice_lower = r#""terms":[811,812],"operator":"and""#;
    assert_eq!(
        found(twice_lower, 4).await,
        Some((TermTest::All(vec![911, 912]), 2))
    );
    // Flat taxonomies cap a lookup by name to the count given; hierarchical
    // ones take every matching term (`WP_Tax_Query::transform_query()`).
    let mut by_name = Read::Shadow(&db);
    for (taxonomy, expected) in [("category", 2), ("post_tag", 1)] {
        let asked = format!(r#"[{{"taxonomy":"{taxonomy}","field":"name","terms":"Same"}}]"#);
        let group = read(&asked).unwrap().unwrap();
        let mut left = MAX_TERMS;
        let found = looked_up(&mut by_name, &group, &mut left).await;
        let found = found.unwrap().unwrap().unwrap();
        let [Clause::One(TermTest::In(ids))] = found.clauses.as_slice() else {
            panic!("{found:?}");
        };
        assert_eq!(ids.len(), expected, "{taxonomy}: {ids:?}");
    }
    // Every lookup statement inside a nested query propagates a database error.
    let writer = hyscribe_db::Writer::open(&config, hyscribe_config::Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let nested = read(r#"[[{"taxonomy":"category","terms":[811]}]]"#)
        .unwrap()
        .unwrap();
    let mut failed = 0;
    for budget in 0.. {
        let mut write = writer.begin().await.unwrap();
        write.fail_after(budget);
        let mut read_of = Read::Action(&mut write);
        let mut left = MAX_TERMS;
        match looked_up(&mut read_of, &nested, &mut left).await {
            Ok(found) => {
                assert!(found.is_some());
                break;
            }
            Err(_) => failed += 1,
        }
    }
    assert!(failed >= 3, "{failed}");
}

/// Of the taxonomies the main query's own variables name, the categories
/// alone are hierarchical.
#[test]
fn the_main_query_s_terms_know_their_taxonomy() {
    for (taxonomy, hierarchical) in [("category", true), ("post_tag", false)] {
        let asked = Asked::listed(hyscribe_model::TermFilter {
            taxonomy: taxonomy.into(),
            terms: vec![1],
            exclude: false,
        });
        assert_eq!(asked.hierarchical, Some(hierarchical), "{taxonomy}");
    }
}

/// `parse_tax_query()`: a `tag` is met in all its parts when it holds `+` or
/// white space, or when `cat` is asked too, and in any when it holds a comma.
#[test]
fn a_tag_is_all_or_any_as_php_reads_it() {
    let operator = |vars: &str| {
        let vars = hyscribe_phpser::json_decode(vars.as_bytes()).unwrap();
        let found = super::named(vars.as_array().unwrap()).unwrap();
        found
            .iter()
            .find(|asked| asked.taxonomy == "post_tag")
            .map(|asked| asked.operator)
    };
    assert_eq!(operator(r#"{"tag":"a"}"#), Some(Operator::In));
    assert_eq!(operator(r#"{"tag":"a+b"}"#), Some(Operator::And(true)));
    assert_eq!(operator(r#"{"tag":"a b"}"#), Some(Operator::And(true)));
    assert_eq!(
        operator(r#"{"tag":"a","cat":"3"}"#),
        Some(Operator::And(true))
    );
    assert_eq!(operator(r#"{"tag":"a","cat":""}"#), Some(Operator::In));
    assert_eq!(operator(r#"{"tag":"a,b","cat":"3"}"#), Some(Operator::In));
}
