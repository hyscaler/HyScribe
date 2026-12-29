// SPDX-License-Identifier: AGPL-3.0-or-later

//! Default terms; what a request writes of them is held to PHP's rows in
//! hyscribe-http (`reference/default-terms/golden.sh`).

use hyscribe_phpser::Key;

use super::*;
use crate::tests::{fails_at_each_step, nothing, rolled_back, text};
use hyscribe_testkit::fixture_database;

fn array(entries: &[(&str, Value)]) -> Value {
    let entries = entries.iter();
    let entries = entries.map(|(key, value)| (Key::String(key.as_bytes().to_vec()), value.clone()));
    Value::Array(entries.collect())
}

fn of(default: Value) -> Option<DefaultTerm> {
    DefaultTerm::of(&array(&[("default_term", default)]))
}

fn named(name: &str) -> DefaultTerm {
    DefaultTerm {
        name: name.into(),
        ..DefaultTerm::default()
    }
}

fn topics() -> Registered {
    Registered {
        name: "ext_topic".into(),
        hierarchical: false,
        object_types: vec!["post".into()],
        default_term: true,
        counter: None,
    }
}

#[test]
fn the_argument_is_a_name_or_three_texts() {
    assert_eq!(DefaultTerm::of(&Value::Null), None);
    assert_eq!(DefaultTerm::of(&array(&[])), None);
    assert_eq!(of(text("General")), Some(named("General")));
    assert_eq!(of(Value::Int(7)), Some(named("7")));
    for empty in [
        text(""),
        text("0"),
        Value::Null,
        array(&[]),
        array(&[("slug", text("a"))]),
    ] {
        assert_eq!(of(empty), None);
    }
    let texts = [
        ("name", text("General")),
        ("slug", text("any")),
        ("description", text("The rest.")),
    ];
    let given = DefaultTerm {
        name: b"General".to_vec(),
        slug: b"any".to_vec(),
        description: b"The rest.".to_vec(),
    };
    assert_eq!(of(array(&texts)), Some(given));
}

/// A name that is blank once sanitized, or too long for its column.
#[test]
fn a_name_no_term_can_have_is_no_default_term() {
    assert_eq!(of(text("  ")), None);
    assert_eq!(of(text("<b></b>")), None);
    // Characters count, not bytes.
    assert!(of(text(&"é".repeat(200))).is_some());
    assert_eq!(of(text(&"é".repeat(201))), None);
}

/// The stored option is kept only where it is the found term's ID.
#[tokio::test]
async fn a_default_term_is_kept_where_the_option_names_the_term_found() {
    let db = Db::connect(&fixture_database()).await.unwrap();
    let kept = async |name: &str, stored: Option<&[u8]>| {
        named(name).is_kept(&db, "category", stored).await.unwrap()
    };
    for name in ["Uncategorized", " uncategorized ", "Un\\categorized"] {
        assert!(kept(name, Some(b"1")).await, "{name}");
    }
    assert!(!kept("Uncategorized", None).await);
    assert!(!kept("Uncategorized", Some(b"2")).await);
    assert!(!kept("Uncategorized", Some(b"")).await);
    assert!(!kept("Elsewhere", Some(b"1")).await);
    assert!(!kept("Elsewhere", Some(b"")).await);
    let default = named("Uncategorized");
    let of_tags = default.is_kept(&db, "post_tag", Some(b"1"));
    assert!(!of_tags.await.unwrap());
    // A name with no slug finds the taxonomy's first term.
    assert!(kept("!!", Some(b"1")).await);
    assert!(!kept("!!", Some(b"2")).await);
}

/// Without an option nothing is read, and a read that fails says so.
#[tokio::test]
async fn a_default_term_without_an_option_is_not_looked_for() {
    let mut config = fixture_database();
    config.prefix = hyscribe_config::Prefix::new("missing_").unwrap();
    let db = Db::connect(&config).await.unwrap();
    let kept = async |stored| named("General").is_kept(&db, "ext_topic", stored).await;
    assert!(!kept(None).await.unwrap());
    assert!(kept(Some(b"1")).await.is_err());
}

#[tokio::test]
async fn a_default_term_is_created_once() {
    rolled_back(async |write| {
        let option = async |write: &mut Write<'_>| {
            write.option_value("default_term_ext_topic").await.unwrap()
        };
        let default = DefaultTerm {
            slug: b"Any Thing".to_vec(),
            description: b"The rest.".to_vec(),
            ..named("General")
        };
        assert!(default.keep(write, &topics()).await.unwrap());
        let first = option(write).await.unwrap();
        let id = String::from_utf8(first.clone()).unwrap().parse().unwrap();
        let term = write.term_in("ext_topic", id).await.unwrap().unwrap();
        assert_eq!(
            (term.name, term.slug, term.description),
            (
                b"General".to_vec(),
                b"any-thing".to_vec(),
                b"The rest.".to_vec()
            )
        );
        assert!(!default.keep(write, &topics()).await.unwrap());
        assert_eq!(option(write).await, Some(first));
        // Another name is another term.
        assert!(named("Other").keep(write, &topics()).await.unwrap());
        assert_ne!(option(write).await, Some(id.to_string().into_bytes()));
        // The option is written where only it is wrong.
        assert!(default.keep(write, &topics()).await.unwrap());
        assert_eq!(option(write).await, Some(id.to_string().into_bytes()));
    })
    .await;
}

/// Among other terms: a name without a slug is kept by the term of the lowest
/// ID, wherever its row is, and one its own search misses by its own.
#[tokio::test]
async fn the_kept_term_is_the_one_registering_finds() {
    let _saves = crate::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let terms = r"INSERT INTO wp_terms (term_id, name, slug, term_group) VALUES (9801, 'B', 'b', 0), (9802, 'A', 'a', 0), (9803, 'C:\\Temp', 'drive', 0);
        INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent, count) VALUES (9901, 9803, 'ext_topic', '', 0, 0), (9902, 9802, 'ext_topic', '', 0, 0), (9903, 9801, 'ext_topic', '', 0, 0);";
    hyscribe_testkit::writes::run_sql(&db, terms.into())
        .await
        .unwrap();
    let db = Db::connect(&db).await.unwrap();
    let kept = async |name: &str, stored: &[u8]| {
        let default = named(name);
        let kept = default.is_kept(&db, "ext_topic", Some(stored));
        kept.await.unwrap()
    };
    for (name, id) in [("!!", b"9801"), ("A", b"9802"), (r"C:\\Temp", b"9803")] {
        for stored in [b"9801", b"9802", b"9803"] {
            assert_eq!(kept(name, stored).await, stored == id, "{name}");
        }
    }
    assert!(!kept(r"D:\\Temp", b"9803").await);
}

/// The terms of `ext_topic`, by name and slug.
async fn listed(write: &mut Write<'_>) -> Vec<(Vec<u8>, Vec<u8>)> {
    let terms = write.terms_under("ext_topic", 0, None).await.unwrap();
    terms
        .into_iter()
        .map(|term| (term.name, term.slug))
        .collect()
}

/// `term_exists()` misses the term a name with slashes was inserted as, on
/// which PHP inserts another each time: here the option keeps it.
#[tokio::test]
async fn a_default_term_its_name_does_not_find_is_created_once() {
    rolled_back(async |write| {
        let default = DefaultTerm {
            slug: b"drive".to_vec(),
            ..named(r"C:\\Temp")
        };
        assert!(default.keep(write, &topics()).await.unwrap());
        assert!(!default.keep(write, &topics()).await.unwrap());
        let one = (br"C:\Temp".to_vec(), b"drive".to_vec());
        assert_eq!(listed(write).await, [one]);
        // A term by another name is not the one inserted.
        let other = named(r"D:\\Temp");
        assert!(other.keep(write, &topics()).await.unwrap());
        assert_eq!(listed(write).await.len(), 2);
    })
    .await;
}

#[tokio::test]
async fn a_default_term_fails_with_each_of_its_statements() {
    fails_at_each_step(nothing, async |write, ()| {
        named("General").keep(write, &topics()).await?;
        Ok(())
    })
    .await;
}
