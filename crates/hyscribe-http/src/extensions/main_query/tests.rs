// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::{Key, json_decode};

use super::*;

fn json(text: &str) -> Value {
    json_decode(text.as_bytes()).unwrap()
}

fn text(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

/// Whether `$query->set( $name, $value )` is served with no var set yet.
fn served(name: &str, value: &Value) -> Result<(), String> {
    served_with(name, value, &BTreeMap::new())
}

/// [`served`] with the vars the query holds already, the page size 10.
fn served_with(name: &str, value: &Value, vars: &BTreeMap<String, Value>) -> Result<(), String> {
    super::served(name, value, vars, b"10")
}

/// The vars and the conditional tags of a list screen's query, by what the
/// list is asked for.
#[test]
fn a_list_screen_tells_its_query_as_the_main_one() {
    let told = |archive: bool, page: u64, query: PostQuery| {
        let args = ListArgs {
            status: "draft".into(),
            ..ListArgs::default()
        };
        let page = ScreenQuery {
            query,
            page,
            per_page: 20,
            order: ("title".into(), "asc".into()),
        };
        screen_vars("ext-coupon", archive, &args, &page)
    };
    let vars = |per_page: i64| {
        [
            ("post_type", text("ext-coupon")),
            ("post_status", text("draft")),
            ("orderby", text("title")),
            ("order", text("asc")),
            ("posts_per_page", Value::Int(per_page)),
        ]
        .map(|(name, value)| (name.to_owned(), value))
        .to_vec()
    };
    let plain = told(false, 1, PostQuery::default());
    assert_eq!(
        plain,
        (vars(20), BTreeSet::from(["is_main_query".to_owned()]))
    );
    let tree = PostQuery {
        limit: u32::MAX,
        ..PostQuery::default()
    };
    let archive = ["is_main_query", "is_post_type_archive", "is_archive"];
    let archive = BTreeSet::from(archive.map(str::to_owned));
    assert_eq!(told(true, 1, tree), (vars(-1), archive));
    let filtered = PostQuery {
        search: vec![Default::default()],
        terms: vec![TermFilter {
            taxonomy: "ext_kind".into(),
            terms: vec![1],
            exclude: false,
        }],
        ..PostQuery::default()
    };
    let flags = [
        "is_main_query",
        "is_search",
        "is_paged",
        "is_tax",
        "is_archive",
    ];
    let flags = BTreeSet::from(flags.map(str::to_owned));
    assert_eq!(told(false, 2, filtered), (vars(20), flags));
}

#[test]
fn a_page_size_is_read_against_the_stored_option() {
    let size = |value: Value, stored: &[u8]| {
        super::served("posts_per_page", &value, &BTreeMap::new(), stored)
    };
    assert_eq!(size(text(""), b"10"), Ok(()));
    assert_eq!(size(text(""), b"5"), Ok(()));
    assert_eq!(size(text(""), b"0"), Ok(()));
    assert!(size(text(""), b"-1").is_err());
    assert!(size(text(""), b"500").is_err());
    assert_eq!(size(Value::Int(3), b"500"), Ok(()));
}

#[test]
fn an_order_and_a_meta_query_are_served_whichever_comes_first() {
    let meta = json(r#"[{"key":"_ext","compare":"NOT EXISTS"}]"#);
    let held = |name: &str, value: Value| BTreeMap::from([(name.to_owned(), value)]);
    // The database's order is not served, set or already set.
    for none in [text("none"), Value::Bool(false), json("[]")] {
        assert!(served("orderby", &none).is_err(), "{none:?}");
    }
    // A clause that does not sort, with a meta query set before or after it.
    let outside = text("meta_value");
    assert_eq!(served("orderby", &outside), Ok(()));
    let after = served_with("orderby", &outside, &held("meta_query", meta.clone()));
    assert!(after.is_err());
    let before = served_with("meta_query", &meta, &held("orderby", outside.clone()));
    assert!(before.is_err());
    // Core's keys stay served, and so does a meta query that names none.
    let core = text("date title");
    assert_eq!(
        served_with("orderby", &core, &held("meta_query", meta.clone())),
        Ok(())
    );
    assert_eq!(
        served_with("meta_query", &meta, &held("orderby", core)),
        Ok(())
    );
    let empty = json("[]");
    assert_eq!(
        served_with("orderby", &outside, &held("meta_query", empty)),
        Ok(())
    );
    assert_eq!(
        served_with("meta_query", &meta, &held("order", text("ASC"))),
        Ok(())
    );
}

/// A meta key and its value are a clause the order may name, the value once
/// the key is set.
#[test]
fn a_meta_key_is_served_with_its_value_and_order() {
    let price = || ("meta_key".to_owned(), text("_price"));
    let keyed = BTreeMap::from([price()]);
    assert!(served("meta_value", &text("5")).is_err());
    assert_eq!(served("meta_value", &text("")), Ok(()));
    for (name, value) in [
        ("meta_value", text("5")),
        ("meta_compare", text(">=")),
        ("meta_type", text("NUMERIC")),
        ("meta_compare_key", text("=")),
        ("meta_type_key", text("")),
        ("orderby", text("meta_value_num date")),
        ("orderby", text("_price")),
    ] {
        assert_eq!(served_with(name, &value, &keyed), Ok(()), "{name}");
    }
    assert!(served_with("meta_type", &text("BINARY"), &keyed).is_err());
    assert!(served_with("meta_compare_key", &text("LIKE"), &keyed).is_err());
    assert!(served_with("meta_type_key", &text("BINARY"), &keyed).is_err());
    assert!(served("meta_compare_key", &text("LIKE")).is_err());
    assert!(served("meta_type_key", &text("BINARY")).is_err());
    assert_eq!(served("meta_compare_key", &text("=")), Ok(()));
    assert_eq!(served_with("orderby", &text("_other"), &keyed), Ok(()));
    let missing = BTreeMap::from([price(), ("meta_compare".into(), text("NOT EXISTS"))]);
    assert!(served_with("orderby", &text("meta_value"), &missing).is_err());
    let sorted = BTreeMap::from([("orderby".to_owned(), text("meta_value"))]);
    assert_eq!(served_with("meta_key", &text("_price"), &sorted), Ok(()));
}

/// What the vars set make of the query: the clauses and the order by them.
#[test]
fn the_meta_vars_change_the_query() {
    use hyscribe_model::{MetaTest, OrderBy};
    let vars = BTreeMap::from([
        ("meta_key".to_owned(), text("_price")),
        ("orderby".to_owned(), text("meta_value_num")),
        ("order".to_owned(), text("ASC")),
    ]);
    let changed = Changed {
        vars,
        ..Changed::default()
    };
    let mut query = PostQuery::default();
    apply(&changed, &mut query, (false, false));
    let meta = query.meta.unwrap();
    let clause = meta.first_order()[0];
    assert_eq!(
        (clause.key.as_str(), &clause.test),
        ("_price", &MetaTest::Exists)
    );
    assert_eq!(query.order, [(OrderBy::MetaNumber(0), true)]);
}

/// Hooks that set the column or the direction alone leave the other as it was
/// asked, and hooks that set neither leave the query's own order.
#[test]
fn half_an_order_keeps_the_other_as_asked() {
    let kept = |set: &[(&str, &str)]| {
        let vars = |of: &[(&str, &str)]| {
            let vars = of.iter().map(|(name, to)| (name.to_string(), text(to)));
            vars.collect::<BTreeMap<_, _>>()
        };
        let mut set = vars(set);
        keep_asked(&mut set, Some(text("title")), Some(text("asc")));
        move |expected: &[(&str, &str)]| assert_eq!(set, vars(expected))
    };
    kept(&[("order", "DESC")])(&[("order", "DESC"), ("orderby", "title")]);
    kept(&[("orderby", "date")])(&[("order", "asc"), ("orderby", "date")]);
    let both = [("order", "DESC"), ("orderby", "date")];
    kept(&both)(&both);
    kept(&[("ext", "1")])(&[("ext", "1")]);
    let mut set = BTreeMap::from([("order".to_owned(), text("DESC"))]);
    keep_asked(&mut set, None, None);
    assert_eq!(set.len(), 1);
}

/// A search stays ordered by relevance first unless the vars name another
/// order, but in a feed or an exact search only when they name relevance.
#[test]
fn a_search_keeps_its_relevance_unless_the_order_is_named() {
    use hyscribe_model::OrderBy;
    let order = |vars: &[(&str, &str)], feed: bool, query: &PostQuery| {
        let vars = vars.iter().map(|(name, to)| (name.to_string(), text(to)));
        let changed = Changed {
            vars: vars.collect(),
            ..Changed::default()
        };
        let mut query = query.clone();
        apply(&changed, &mut query, (false, feed));
        query.order
    };
    let search = PostQuery {
        search: vec!["item".into()],
        sentence: "item".into(),
        ..PostQuery::default()
    };
    let ranked = |ascending| vec![(OrderBy::Relevance, false), (OrderBy::Date, ascending)];
    let unset = [("orderby", ""), ("order", "")];
    assert_eq!(order(&unset, false, &search), ranked(false));
    assert_eq!(order(&[("order", "ASC")], false, &search), ranked(true));
    let named = [("orderby", "relevance")];
    assert_eq!(order(&named, false, &search), ranked(false));
    assert_eq!(order(&named, true, &search), ranked(false));
    let by_date = vec![(OrderBy::Date, false)];
    assert_eq!(order(&unset, true, &search), by_date);
    assert_eq!(order(&[("orderby", "date")], false, &search), by_date);
    let exact = PostQuery {
        exact: true,
        ..search
    };
    assert_eq!(order(&unset, false, &exact), by_date);
    assert_eq!(order(&unset, false, &PostQuery::default()), by_date);
}

#[test]
fn the_vars_served_are_read_as_get_posts_reads_them() {
    let refused = |name: &str, value: Value| served(name, &value).unwrap_err();
    assert_eq!(served("posts_per_page", &Value::Int(100)), Ok(()));
    assert_eq!(served("posts_per_page", &text("")), Ok(()));
    assert_eq!(
        refused("posts_per_page", Value::Int(101)),
        "posts_per_page is 1 to 100"
    );
    assert!(served("posts_per_page", &Value::Int(-1)).is_err());
    assert!(served("posts_per_page", &json("[1]")).is_err());
    assert_eq!(served("orderby", &text("menu_order title")), Ok(()));
    assert_eq!(served("orderby", &json(r#"{"title":"ASC"}"#)), Ok(()));
    assert!(served("orderby", &text("date relevance")).is_err());
    assert!(served("orderby", &json(r#"{"relevance":"DESC"}"#)).is_err());
    assert!(served("orderby", &Value::Int(1)).is_err());
    assert_eq!(served("order", &text("ASC")), Ok(()));
    assert!(served("order", &Value::Int(1)).is_err());
    assert_eq!(served("meta_key", &text("")), Ok(()));
    assert_eq!(served("meta_key", &text("_price")), Ok(()));
    assert!(served("meta_key", &json(r#"["_price"]"#)).is_err());
    assert_eq!(
        served("meta_query", &json(r#"[{"key":"_ext","value":"a"}]"#)),
        Ok(())
    );
    assert!(
        served(
            "meta_query",
            &json(r#"[{"key":"_ext","compare_key":"LIKE"}]"#)
        )
        .is_err()
    );
    assert_eq!(served("post__in", &json("[]")), Ok(()));
    assert_eq!(served("post__in", &json("[1,2]")), Ok(()));
    assert!(served("post__in", &json(r#"["a"]"#)).is_err());
    assert!(served("post__in", &Value::Int(1)).is_err());
    assert_eq!(refused("s", text("a")), "s is not served on the main query");
    assert_eq!(served("wc_query", &text("product_query")), Ok(()));
}

#[test]
fn a_tax_query_is_a_list_of_first_order_clauses() {
    let parsed = tax_query(&json(
        r#"{"relation":"and","0":{"taxonomy":"post_tag","field":"term_taxonomy_id","terms":[3],"operator":"NOT IN"},
            "1":{"taxonomy":"category","field":"slug","terms":"news"},
            "2":{"taxonomy":"ext_kind","terms":[1],"include_children":false},
            "3":{"taxonomy":"category","field":"ID","terms":7,"include_children":false}}"#,
    ))
    .unwrap();
    let clause = |taxonomy: &str, field, terms, exclude, children| TaxClause {
        taxonomy: taxonomy.into(),
        field,
        terms,
        exclude,
        children,
    };
    assert_eq!(
        parsed,
        [
            clause(
                "post_tag",
                Field::TermTaxonomyId,
                vec![Value::Int(3)],
                true,
                false
            ),
            clause("category", Field::Slug, vec![text("news")], false, true),
            clause("ext_kind", Field::TermId, vec![Value::Int(1)], false, false),
            clause("category", Field::TermId, vec![Value::Int(7)], false, false),
        ]
    );
    for refused in [
        r#"{"relation":"OR","0":{"taxonomy":"post_tag","terms":[1]}}"#,
        r#"[[{"taxonomy":"post_tag","terms":[1]}]]"#,
        r#"[1]"#,
        r#"[{"taxonomy":"post_tag","field":"name","terms":["a"]}]"#,
        r#"[{"taxonomy":"post_tag","operator":"AND","terms":[1]}]"#,
        r#"[{"taxonomy":"post_tag","terms":null}]"#,
        r#"[{"taxonomy":"ext_kind","terms":[1]}]"#,
        r#"[{"taxonomy":"category","field":"term_taxonomy_id","terms":[1]}]"#,
    ] {
        assert!(tax_query(&json(refused)).is_err(), "{refused}");
        // `grouped` reads them.
        assert_eq!(served("tax_query", &json(refused)), Ok(()), "{refused}");
    }
    for refused in [
        r#"[{"terms":[1]}]"#,
        r#"[{"taxonomy":"post_tag","terms":[1],"field":"x"}]"#,
        r#"[{"taxonomy":"post_tag","terms":[1],"operator":"LIKE"}]"#,
        r#"[[[[[{"taxonomy":"post_tag","terms":[1]}]]]]]"#,
    ] {
        let why =
            "a tax_query is clauses of a taxonomy and its terms, under AND or OR, at most 4 deep";
        assert_eq!(
            served("tax_query", &json(refused)),
            Err(why.into()),
            "{refused}"
        );
    }
    assert!(tax_query(&Value::Int(1)).is_err());
    let flat = Value::Array(vec![(
        Key::Int(0),
        json(r#"{"taxonomy":"post_format","terms":"post-format-aside","field":"slug"}"#),
    )]);
    assert_eq!(served("tax_query", &flat), Ok(()));
}

#[test]
fn the_flags_are_the_conditional_tags_that_hold() {
    let flags = |feed, search, date, archive, kinds: Vec<&'static str>| {
        let flags = Flags {
            feed,
            posts_page: false,
            search,
            paged: false,
            front: true,
            date,
            archive,
            kinds,
        };
        flags.names().into_iter().collect::<Vec<_>>()
    };
    assert_eq!(
        flags(false, false, false, false, vec![]),
        ["is_front_page", "is_home", "is_main_query"]
    );
    assert_eq!(
        flags(true, true, false, false, vec![]),
        ["is_feed", "is_main_query", "is_search"]
    );
    assert_eq!(
        flags(false, false, true, false, vec!["is_month"]),
        ["is_archive", "is_date", "is_main_query", "is_month"]
    );
    assert_eq!(
        flags(false, false, false, true, vec!["is_tag"]),
        ["is_archive", "is_main_query", "is_tag"]
    );
}

#[test]
fn an_archive_holds_the_tags_of_its_kind() {
    use hyscribe_render::site::{Archive, Taxonomy};
    let kinds = |term: Option<Archive>, date: Option<Archive>| {
        crate::archive_kinds(term.as_ref(), date.as_ref())
    };
    assert_eq!(
        kinds(Some(Archive::Term(Taxonomy::Category, None)), None),
        ["is_category"]
    );
    assert_eq!(
        kinds(Some(Archive::Term(Taxonomy::Tag, None)), None),
        ["is_tag"]
    );
    assert_eq!(
        kinds(Some(Archive::Term(Taxonomy::Format, None)), None),
        ["is_tax"]
    );
    assert_eq!(
        kinds(Some(Archive::Author(1, None)), Some(Archive::Year)),
        ["is_author", "is_year"]
    );
    let object = hyscribe_render::site::PostTypeObject {
        label: Vec::new(),
        has_archive: Vec::new(),
        hierarchical: false,
        public: true,
    };
    assert_eq!(
        kinds(Some(Archive::PostType("ext_item".into(), object)), None),
        ["is_post_type_archive"]
    );
    assert_eq!(
        kinds(
            Some(Archive::Custom("ext_kind".into(), Vec::new(), None)),
            None
        ),
        ["is_tax"]
    );
    assert_eq!(kinds(None, Some(Archive::Month)), ["is_month"]);
    assert_eq!(kinds(None, Some(Archive::Day)), ["is_day"]);
    assert_eq!(kinds(None, Some(Archive::Date)), Vec::<&str>::new());
    assert_eq!(kinds(None, None), Vec::<&str>::new());
}

/// A `tax_query` of groups is the query's own condition; under `OR` the
/// archive's term is one more of its clauses, a taxonomy no one registered
/// matches nothing, and past the terms a query takes it finds nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_grouped_tax_query_stands_beside_the_archive_s() {
    use hyscribe_model::{Group, TermTest};
    let site = crate::tests::oracle_site().await;
    let asked = async |vars: &str| {
        let archive = TermFilter {
            taxonomy: "category".into(),
            terms: vec![1],
            exclude: false,
        };
        let mut query = PostQuery {
            terms: vec![archive],
            ..PostQuery::default()
        };
        grouped(&site, &json(vars), &mut query).await.unwrap();
        query
    };
    let or = |clauses: Vec<TermTest>, any| {
        let clauses = clauses.into_iter().map(Clause::One).collect();
        Some(Group { any, clauses })
    };
    let one = || TermTest::In(vec![1]);
    let query = asked(r#"{"relation":"OR","0":{"taxonomy":"ext_none","terms":[1]}}"#).await;
    assert_eq!(query.tax, or(vec![TermTest::In(Vec::new()), one()], true));
    assert!(query.terms.is_empty() && query.include.is_none());
    let formats = r#"[{"taxonomy":"post_format","operator":"EXISTS"}]"#;
    let query = asked(formats).await;
    let exists = TermTest::Exists("post_format".into(), true);
    assert_eq!(query.tax, or(vec![exists], false));
    assert_eq!(query.terms.len(), 1);
    let empty = asked(r#"{"relation":"OR"}"#).await;
    assert_eq!((empty.tax, empty.terms.len()), (None, 1));
    let ids = |from: usize| {
        let ids: Vec<String> = (from..from + 200).map(|id| id.to_string()).collect();
        format!(r#"{{"taxonomy":"post_tag","terms":[{}]}}"#, ids.join(","))
    };
    let many = format!(r#"[{{"relation":"OR","0":{},"1":{}}}]"#, ids(1), ids(300));
    assert_eq!(asked(&many).await.include, Some(Vec::new()));
}

/// A `term_taxonomy_id` counts in the clause's own taxonomy alone, as the
/// grant is for that one.
#[tokio::test(flavor = "multi_thread")]
async fn a_term_taxonomy_id_is_of_the_taxonomy_named() {
    let site = crate::tests::oracle_site().await;
    for (taxonomy, terms, operator, expected) in [
        ("category", "[1]", "IN", (vec![1], false)),
        ("category", "[999]", "IN", (vec![], false)),
        ("post_tag", "[1]", "IN", (vec![], false)),
        ("post_tag", "[1]", "NOT IN", (vec![], true)),
        ("category", "[]", "IN", (vec![], false)),
    ] {
        let clause = format!(
            r#"[{{"taxonomy":"{taxonomy}","field":"term_taxonomy_id","terms":{terms},"operator":"{operator}","include_children":false}}]"#
        );
        let changed = Changed {
            vars: BTreeMap::from([("tax_query".to_owned(), json(&clause))]),
            ..Changed::default()
        };
        let mut query = PostQuery::default();
        apply_tax(&site, &changed, &mut query).await.unwrap();
        assert_eq!(query.term_taxonomy_ids, [expected], "{clause}");
    }
}

/// A `term_taxonomy_id` the database cannot be asked for fails the query.
#[tokio::test(flavor = "multi_thread")]
async fn a_term_taxonomy_id_the_database_cannot_answer_is_an_error() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let config = crate::extensions::tests::saves();
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let db = hyscribe_db::Db::connect(&config).await.unwrap();
    let home = Some("http://127.0.0.1:8081".to_string());
    let site = Site::load(db, home.clone(), home).await.unwrap();
    let clause = r#"[{"taxonomy":"category","field":"term_taxonomy_id","terms":[1]}]"#;
    let changed = Changed {
        vars: BTreeMap::from([("tax_query".to_owned(), json(clause))]),
        ..Changed::default()
    };
    let flat = json(
        r#"{"taxonomy":"category","field":"term_taxonomy_id","terms":[1],"include_children":false}"#,
    );
    let clause = tax_clause(&flat).unwrap();
    let mut query = PostQuery::default();
    let move_table = "RENAME TABLE wp_term_taxonomy TO wp_term_taxonomy_moved";
    let restore = "RENAME TABLE wp_term_taxonomy_moved TO wp_term_taxonomy";
    hyscribe_testkit::writes::run_sql(&config, move_table.into())
        .await
        .unwrap();
    let failed = apply_tax(&site, &changed, &mut PostQuery::default()).await;
    let lookup = terms(&site, clause, &mut query).await;
    hyscribe_testkit::writes::run_sql(&config, restore.into())
        .await
        .unwrap();
    assert!(failed.is_err());
    let error = lookup.unwrap_err().to_string();
    assert!(error.contains("wp_term_taxonomy"), "{error}");
    assert!(query.term_taxonomy_ids.is_empty());
}

/// A comment feed is named one, asked for with comments, or is a single
/// item's without `withoutcomments`.
#[test]
fn a_comment_feed_is_told_by_its_vars() {
    let told = |vars: &[(&str, &str)], feed: bool, singular: bool| {
        let asked = vars.iter().map(|(k, v)| (k.to_string(), v.to_string()));
        comment_feed(&asked.collect(), feed, singular)
    };
    let named = [("feed", "comments-rss2")];
    assert!(told(&named, true, false));
    assert!(!told(&named, false, false));
    assert!(!told(&[("feed", "rss2")], true, false));
    assert!(told(
        &[("feed", "rss2"), ("withcomments", "1")],
        true,
        false
    ));
    assert!(!told(&[("withcomments", "0")], true, false));
    assert!(!told(&[("withcomments", "1")], false, true));
    assert!(told(&[("feed", "rss2")], true, true));
    assert!(!told(&[("withoutcomments", "1")], true, true));
    assert!(told(&[("withoutcomments", "0")], true, true));
    assert!(told(
        &[("withoutcomments", "1"), ("withcomments", "1")],
        true,
        true
    ));
}

/// Core's taxonomies are told apart, and one that is not registered is none.
#[tokio::test(flavor = "multi_thread")]
async fn a_taxonomy_is_hierarchical_flat_or_unknown() {
    let site = crate::tests::oracle_site().await;
    let names = ["category", "post_tag", "post_format", "nothing"];
    let told = names.map(|name| hierarchical(&site, name));
    assert_eq!(told, [Some(true), Some(false), Some(false), None]);
}

/// `s` set on a list screen takes the search and its order out of the query,
/// and takes no words of its own.
#[test]
fn a_list_s_search_is_taken_out_whole() {
    use hyscribe_model::OrderBy;
    assert_eq!(unsearched(&text("")), Ok(()));
    for refused in [text("hat"), Value::Null, Value::Bool(false)] {
        assert!(unsearched(&refused).is_err(), "{refused:?}");
    }
    let searched = PostQuery {
        search: vec!["item".into()],
        sentence: "item".into(),
        order: vec![(OrderBy::Relevance, false), (OrderBy::Date, false)],
        ..PostQuery::default()
    };
    let changed = Changed {
        vars: BTreeMap::from([("s".to_owned(), text(""))]),
        ..Changed::default()
    };
    let mut query = searched.clone();
    apply(&changed, &mut query, (false, false));
    assert!(query.search.is_empty() && query.sentence.is_empty());
    assert_eq!(query.order, [(OrderBy::Date, false)]);
    let mut query = searched.clone();
    apply(&Changed::default(), &mut query, (false, false));
    assert_eq!(query, searched);
}
