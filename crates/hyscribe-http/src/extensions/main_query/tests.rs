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
    let meta = json(r#"[{"key":"_ext","value":"a"}]"#);
    let held = |name: &str, value: Value| BTreeMap::from([(name.to_owned(), value)]);
    // The database's order is not served, set or already set.
    for none in [text("none"), Value::Bool(false), json("[]")] {
        assert!(served("orderby", &none).is_err(), "{none:?}");
    }
    // A key outside core's, with a meta query set before or after it.
    let outside = text("_price");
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
    assert!(served("meta_key", &text("_price")).is_err());
    assert_eq!(
        served("meta_query", &json(r#"[{"key":"_ext","value":"a"}]"#)),
        Ok(())
    );
    assert!(served("meta_query", &json(r#"[{"key":"_ext","compare":">"}]"#)).is_err());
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
        assert!(served("tax_query", &json(refused)).is_err(), "{refused}");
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
