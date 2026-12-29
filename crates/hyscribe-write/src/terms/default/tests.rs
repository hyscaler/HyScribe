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
        default.keep(write, &topics()).await.unwrap();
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
        default.keep(write, &topics()).await.unwrap();
        assert_eq!(option(write).await, Some(first));
        // Another name is another term.
        named("Other").keep(write, &topics()).await.unwrap();
        assert_ne!(option(write).await, Some(id.to_string().into_bytes()));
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
