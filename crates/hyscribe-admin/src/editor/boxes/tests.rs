// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_model::Post;

use super::*;
use crate::tests::Role;

fn ext(id: &str, context: &str, priority: &str) -> ExtBox {
    ExtBox {
        id: id.into(),
        title: id.into(),
        context: context.into(),
        priority: priority.into(),
        early: false,
    }
}

fn places(boxes: &[ExtBox]) -> Vec<(&str, &str, &str)> {
    let mut found = Vec::new();
    for b in boxes {
        found.push((b.id.as_str(), b.context.as_str(), b.priority.as_str()));
    }
    found
}

/// A box the user ordered moves to the end of its context's `sorted`
/// priority, which comes after `high` and before `core`.
#[test]
fn an_ordered_box_moves_to_sorted() {
    let mut boxes = vec![ext("a", "side", "high"), ext("b", "normal", "low")];
    sort_into(&mut boxes, "b", "side");
    sort_into(&mut boxes, "a", "side");
    assert_eq!(
        places(&boxes),
        [("b", "side", "sorted"), ("a", "side", "sorted")]
    );
}

/// An ID the user ordered that no box has is left alone.
#[test]
fn an_unknown_id_is_left_alone() {
    let mut boxes = vec![ext("a", "side", "high")];
    sort_into(&mut boxes, "submitdiv", "side");
    sort_into(&mut boxes, "", "side");
    assert_eq!(places(&boxes), [("a", "side", "high")]);
}

/// Sorted twice into one context, a box is left without a title, so it is
/// not printed; into another context it stays where it was put first.
#[test]
fn sorted_twice_into_a_context_loses_the_box() {
    let mut boxes = vec![ext("a", "side", "high"), ext("b", "side", "low")];
    sort_into(&mut boxes, "a", "normal");
    sort_into(&mut boxes, "a", "side");
    assert_eq!(
        places(&boxes),
        [("b", "side", "low"), ("a", "normal", "sorted")]
    );
    sort_into(&mut boxes, "a", "normal");
    assert_eq!(places(&boxes), [("b", "side", "low")]);
}

/// The boxes print by location, then priority, and the script lists them
/// in that order.
#[test]
fn boxes_print_in_priority_order() {
    let post = Post {
        id: 1,
        post_type: "post".into(),
        ..Post::default()
    };
    let placed = place(&Role("e5boxes:administrator"), &post);
    let ids: Vec<&str> = placed.iter().map(|b| b.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "ext_box_side",
            "ext_box_normal_core",
            "ext_box_normal",
            "ext_box_adv",
            "ext_box_late"
        ]
    );
    let script = available_script(&placed);
    assert!(script.contains(
        r#"{"side":[{"id":"ext_box_side","title":"Ext \u003Cem\u003ESide\u003C/em\u003E Box"}]"#
    ));
    assert!(
        sortables(&placed, "advanced").starts_with("<div id=\"ext_box_adv\" class=\"postbox \"")
    );
}

/// A box whose callback failed stays in the markup and the script with an
/// empty body, as PHP lists it; no extension box leaves the script's lists
/// empty.
#[test]
fn a_failed_box_keeps_an_empty_body() {
    let post = Post {
        id: 1,
        post_type: "post".into(),
        ..Post::default()
    };
    let placed = place(&Role("e5boxesgone:administrator"), &post);
    let gone = placed.iter().find(|b| b.id == "ext_box_gone").unwrap();
    assert!(gone.inside.is_empty());
    assert!(available_script(&placed).contains(r#"{"id":"ext_box_gone","title":"Ext Gone Box"}"#));
    assert!(sortables(&placed, "side").contains(r#"id="ext_box_gone""#));
    assert!(place(&Role("administrator"), &post).is_empty());
    let none = available_script(&[]);
    assert!(none.contains(r#"{"side":[],"normal":[],"advanced":[]}"#));
    assert_eq!(sortables(&[], "side"), "");
}

/// The user's order and closed boxes come from the options of the type; a
/// box ordered twice into one context is not printed.
#[test]
fn the_users_order_and_closed_boxes_apply() {
    let post = Post {
        id: 2,
        post_type: "page".into(),
        ..Post::default()
    };
    let placed = place(&Role("e5boxesorder:editor"), &post);
    let ids: Vec<(&str, &str, bool)> = placed
        .iter()
        .map(|b| (b.location.as_str(), b.id.as_str(), b.closed))
        .collect();
    assert_eq!(
        ids,
        [
            ("side", "ext_box_late", false),
            ("side", "ext_box_page_side", false),
            ("normal", "ext_box_adv", true),
            ("normal", "ext_box_normal_core", false),
        ]
    );
}

/// A box in a place or of a priority `do_meta_boxes()` does not know is not
/// printed.
#[test]
fn a_box_in_no_known_place_is_dropped() {
    let mut boxes = vec![
        ext("a", "footer", "high"),
        ext("b", "side", "urgent"),
        ext("c", "normal", "low"),
        ext("d", "side", "high"),
    ];
    arrange(&Role("administrator"), "post", &mut boxes);
    assert_eq!(
        places(&boxes),
        [("d", "side", "high"), ("c", "normal", "low")]
    );
}
