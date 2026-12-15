// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::{Key, json_decode};

use super::*;

fn json(text: &str) -> Value {
    json_decode(text.as_bytes()).unwrap()
}

fn text(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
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
    assert_eq!(kinds(None, Some(Archive::Month)), ["is_month"]);
    assert_eq!(kinds(None, Some(Archive::Day)), ["is_day"]);
    assert_eq!(kinds(None, Some(Archive::Date)), Vec::<&str>::new());
    assert_eq!(kinds(None, None), Vec::<&str>::new());
}
