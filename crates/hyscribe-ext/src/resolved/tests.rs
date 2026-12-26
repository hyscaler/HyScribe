// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::json_decode;

use super::*;
use crate::Rule;

fn args(json: &str) -> Value {
    json_decode(json.as_bytes()).unwrap()
}

fn json(value: &Value) -> String {
    String::from_utf8(json_encode(value).unwrap()).unwrap()
}

fn taxonomy(name: &str, types: &[&str]) -> Taxonomy {
    Taxonomy {
        name: name.into(),
        object_types: types.iter().map(|name| (*name).into()).collect(),
        args: args("[]"),
    }
}

/// Grants of the taxonomies named, and nothing else.
fn grants(taxonomies: &[&str]) -> Grants {
    Grants {
        taxonomies: taxonomies.iter().map(|name| (*name).into()).collect(),
        ..Grants::default()
    }
}

/// `resolved`'s arguments of the type `name`.
fn type_args(resolved: &Resolved, name: &str) -> String {
    let mut types = resolved.post_types();
    json(types.find(|(own, _)| *own == name).unwrap().1)
}

fn types_of<'a>(resolved: &'a Resolved, name: &str) -> &'a [String] {
    &resolved.owned_taxonomy(name).unwrap().1.object_types
}

#[test]
fn a_name_registered_again_keeps_its_place() {
    let own = grants(&[]);
    let rule = Rule {
        regex: "a".into(),
        query: "b".into(),
        top: true,
    };
    let mut resolved = Resolved::default();
    let events = [
        (0, Event::PostType("ext_a", &args(r#"{"label":"One"}"#))),
        (0, Event::Other(Rewritten::Rule(rule.clone()))),
        (0, Event::Taxonomy(&taxonomy("ext_a", &["ext_a"]))),
        (0, Event::PostType("ext_b", &args("{}"))),
        (1, Event::PostType("ext_a", &args(r#"{"label":"Two"}"#))),
        (1, Event::Taxonomy(&taxonomy("ext_a", &[]))),
        (1, Event::Other(Rewritten::Rule(rule.clone()))),
    ];
    for (ext, event) in events {
        resolved.take((ext, &own), event, None);
    }
    assert_eq!(
        resolved.list,
        [
            Rewritten::PostType("ext_a".into(), args(r#"{"label":"Two"}"#)),
            Rewritten::Rule(rule.clone()),
            Rewritten::Taxonomy(taxonomy("ext_a", &[])),
            Rewritten::PostType("ext_b".into(), args("{}")),
            Rewritten::Rule(rule),
        ]
    );
    // The extension that registered it last counts its terms.
    assert_eq!(resolved.owned_taxonomy("ext_a").unwrap().0, 1);
    assert!(resolved.owned_taxonomy("ext_b").is_none());
    let names: Vec<_> = resolved.taxonomies().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["ext_a"]);
    assert_eq!(resolved.own_type("ext_c", Vec::new()), None);
}

/// The features and core's taxonomies of each registration add up, whatever
/// extension made it.
#[test]
fn a_type_keeps_what_it_supports_and_core_s_taxonomies() {
    let own = grants(&[]);
    let mut resolved = Resolved::default();
    let first = args(r#"{"supports":["title","revisions"],"taxonomies":["post_tag","ext_x"]}"#);
    resolved.take((0, &own), Event::PostType("ext_a", &first), None);
    let changes = [("revisions", Change::Remove), ("excerpt", Change::Add)];
    for (feature, change) in changes {
        let event = Event::Support("ext_a", feature, change);
        resolved.take((0, &own), event, None);
    }
    let unknown = Event::Support("ext_z", "title", Change::Add);
    resolved.take((0, &own), unknown, None);
    let second = args(r#"{"supports":["author"],"taxonomies":["category","post_tag"]}"#);
    resolved.take((1, &own), Event::PostType("ext_a", &second), None);
    assert_eq!(
        type_args(&resolved, "ext_a"),
        r#"{"supports":["title","excerpt","author"],"taxonomies":["post_tag","category"]}"#
    );
    let third = args(r#"{"supports":false}"#);
    resolved.take((1, &own), Event::PostType("ext_a", &third), None);
    assert_eq!(
        type_args(&resolved, "ext_a"),
        r#"{"supports":["title","excerpt","author"],"taxonomies":["post_tag","category"]}"#
    );
}

/// Core's taxonomies list their types in the order these were linked.
#[test]
fn core_s_links_are_in_the_order_made() {
    let own = grants(&[]);
    let mut resolved = Resolved::default();
    let tagged = args(r#"{"taxonomies":["post_tag","ext_x"]}"#);
    for (name, given) in [
        ("ext_a", args("{}")),
        ("ext_b", tagged.clone()),
        ("ext_a", tagged),
    ] {
        resolved.take((0, &own), Event::PostType(name, &given), None);
    }
    let link = |name: &str| ("post_tag".to_string(), name.to_string());
    assert_eq!(resolved.core_links, [link("ext_b"), link("ext_a")]);
}

/// A type is linked to a taxonomy registered before it that its extension
/// may register, and the link lasts until the taxonomy is registered again.
#[test]
fn a_type_is_linked_to_taxonomies_granted_and_registered() {
    let (own, none) = (grants(&["ext_kind", "ext_late"]), grants(&[]));
    let mut resolved = Resolved::default();
    let kind = taxonomy("ext_kind", &["ext_b"]);
    resolved.take((0, &own), Event::Taxonomy(&kind), None);
    let named = args(r#"{"taxonomies":["ext_kind","ext_late","nav_menu"]}"#);
    resolved.take((1, &none), Event::PostType("ext_c", &named), None);
    assert_eq!(types_of(&resolved, "ext_kind"), ["ext_b"]);
    for _ in 0..2 {
        resolved.take((0, &own), Event::PostType("ext_a", &named), None);
    }
    let late = taxonomy("ext_late", &[]);
    resolved.take((0, &own), Event::Taxonomy(&late), None);
    assert_eq!(types_of(&resolved, "ext_kind"), ["ext_b", "ext_a"]);
    assert!(types_of(&resolved, "ext_late").is_empty());
    let linked = resolved.own_type("ext_a", Vec::new()).unwrap();
    assert_eq!(linked.taxonomies.len(), 1);
    assert_eq!(linked.taxonomies[0].name, "ext_kind");
    // Core's are named in the argument alone.
    assert_eq!(
        type_args(&resolved, "ext_a"),
        r#"{"taxonomies":["nav_menu"]}"#
    );
    resolved.take((0, &own), Event::Taxonomy(&kind), None);
    assert_eq!(types_of(&resolved, "ext_kind"), ["ext_b"]);
}

#[test]
fn the_filtered_arguments_take_the_place_of_those_given() {
    let own = grants(&["ext_kind"]);
    let mut resolved = Resolved::default();
    let kind = taxonomy("ext_kind", &[]);
    let answer = || Some(args(r#"{"label":"Kinds"}"#));
    resolved.take((0, &own), Event::Taxonomy(&kind), answer());
    let given = args(r#"{"label":"A"}"#);
    let named = Some(args(r#"{"label":"B","taxonomies":["ext_kind"]}"#));
    resolved.take((0, &own), Event::PostType("ext_a", &given), named);
    assert_eq!(types_of(&resolved, "ext_kind"), ["ext_a"]);
    let (_, kind) = resolved.owned_taxonomy("ext_kind").unwrap();
    assert_eq!(json(&kind.args), r#"{"label":"Kinds"}"#);
    assert_eq!(
        type_args(&resolved, "ext_a"),
        r#"{"label":"B","taxonomies":[]}"#
    );
    // Arguments that are no array are kept as they are.
    let text = Value::String(b"x".to_vec());
    resolved.take((0, &own), Event::PostType("ext_b", &text), None);
    assert_eq!(type_args(&resolved, "ext_b"), r#""x""#);
}

/// Each filter in turn, a value `init` would refuse left out.
#[test]
fn an_answer_a_registration_would_be_refused_for_changes_nothing() {
    let given = args(r#"{"label":"A"}"#);
    let asked = std::cell::RefCell::new(Vec::new());
    let ask = |general: &str, named: &str| {
        let answers = [args(general), args(named)];
        let filter = |hook: &str, value: Value, more: &[Value]| {
            let more = more.iter().map(json).collect::<Vec<_>>().join(" ");
            let mut asked = asked.borrow_mut();
            asked.push(format!("{hook} {} {more}", json(&value)));
            answers[(asked.len() - 1) % 2].clone()
        };
        let more = [text("ext_a")];
        json(&filtered(&filter, "post_type", "ext_a", &given, &more))
    };
    assert_eq!(
        ask(r#"{"label":"B"}"#, r#"{"label":"C"}"#),
        r#"{"label":"C"}"#
    );
    assert_eq!(
        asked.borrow().as_slice(),
        [
            r#"register_post_type_args {"label":"A"} "ext_a""#,
            r#"register_ext_a_post_type_args {"label":"B"} "ext_a""#,
        ]
    );
    let slug = r#"{"rewrite":{"slug":"a b"}}"#;
    assert_eq!(ask(slug, "null"), r#"{"label":"A"}"#);
    assert_eq!(ask(r#"{"label":"B"}"#, slug), r#"{"label":"B"}"#);
    let long = format!(r#"{{"label":"{}"}}"#, "x".repeat(33 << 10));
    assert_eq!(ask(&long, "[]"), "[]");
}

#[test]
fn the_filters_of_registrations_are_known_by_name() {
    for (hook, of) in [
        ("register_post_type_args", Some(true)),
        ("register_ext_item_post_type_args", Some(true)),
        ("register_taxonomy_args", Some(false)),
        ("register_ext_kind_taxonomy_args", Some(false)),
        ("register_sidebar_args", None),
        ("post_type_args", None),
    ] {
        assert_eq!(registration_filter(hook), of, "{hook}");
    }
}
