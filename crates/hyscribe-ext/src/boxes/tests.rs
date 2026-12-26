// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

fn make(id: &str, context: &str, priority: &str) -> MetaBox {
    MetaBox {
        id: id.into(),
        title: id.into(),
        callback: 1,
        screen: "post".into(),
        context: context.into(),
        priority: priority.into(),
        early: false,
    }
}

fn add_event(ext: usize, id: &str, context: &str, priority: &str) -> (usize, BoxEvent) {
    (ext, BoxEvent::Add(make(id, context, priority)))
}

fn remove_event(ext: usize, id: &str, context: &str) -> (usize, BoxEvent) {
    let event = BoxEvent::Remove {
        id: id.into(),
        screen: "post".into(),
        context: context.into(),
    };
    (ext, event)
}

fn ids(events: Vec<(usize, BoxEvent)>) -> Vec<String> {
    resolve(events, "post")
        .into_iter()
        .map(|(_, bx)| bx.id)
        .collect()
}

/// A box stays where it was added, in the order added.
#[test]
fn boxes_keep_the_order_added() {
    let events = vec![
        add_event(0, "a", "side", "default"),
        add_event(0, "b", "side", "high"),
    ];
    assert_eq!(ids(events), ["a", "b"]);
}

/// Another screen's events are none of this one's.
#[test]
fn other_screens_are_left_out() {
    let mut other = make("c", "side", "default");
    other.screen = "page".into();
    let events = vec![
        (0, BoxEvent::Add(other)),
        remove_event(0, "a", "side"),
        (
            0,
            BoxEvent::Remove {
                id: "a".into(),
                screen: "page".into(),
                context: "side".into(),
            },
        ),
        add_event(0, "a", "side", "default"),
    ];
    assert_eq!(ids(events), ["a"]);
}

/// A removal on another screen takes down nothing here.
#[test]
fn a_removal_on_another_screen_leaves_the_box() {
    let events = vec![
        add_event(0, "a", "side", "default"),
        (
            0,
            BoxEvent::Remove {
                id: "a".into(),
                screen: "page".into(),
                context: "side".into(),
            },
        ),
    ];
    assert_eq!(ids(events), ["a"]);
}

/// An ID added again in the same place replaces the box where it stood.
#[test]
fn an_id_added_again_is_replaced_in_place() {
    let mut later = make("a", "side", "default");
    later.title = "Later".into();
    let events = vec![
        add_event(0, "a", "side", "default"),
        add_event(0, "b", "side", "default"),
        (1, BoxEvent::Add(later)),
    ];
    let boxes = resolve(events, "post");
    let titles: Vec<_> = boxes
        .iter()
        .map(|(ext, bx)| (*ext, bx.title.as_str()))
        .collect();
    assert_eq!(titles, [(1, "Later"), (0, "b")]);
}

/// An ID is in one context and priority: adding it elsewhere moves it.
#[test]
fn an_id_added_elsewhere_moves() {
    let events = vec![
        add_event(0, "a", "side", "default"),
        add_event(0, "b", "side", "default"),
        add_event(0, "a", "normal", "low"),
    ];
    let boxes = resolve(events, "post");
    let seen: Vec<_> = boxes
        .iter()
        .map(|(_, bx)| (bx.id.as_str(), bx.context.as_str()))
        .collect();
    assert_eq!(seen, [("b", "side"), ("a", "normal")]);
}

/// A box added at `core` priority over one that is there moves the default
/// one up and adds nothing; a box that was removed stays removed.
#[test]
fn core_priority_moves_the_default_one() {
    let events = vec![
        add_event(0, "a", "side", "default"),
        add_event(0, "b", "side", "default"),
        add_event(0, "a", "side", "core"),
    ];
    let boxes = resolve(events, "post");
    let seen: Vec<_> = boxes
        .iter()
        .map(|(_, bx)| (bx.id.as_str(), bx.priority.as_str()))
        .collect();
    assert_eq!(seen, [("b", "default"), ("a", "core")]);
    let events = vec![
        add_event(0, "a", "side", "default"),
        remove_event(0, "a", "side"),
        add_event(0, "a", "side", "core"),
    ];
    assert!(ids(events).is_empty());
    // Not at the default priority, it stays.
    let events = vec![
        add_event(0, "a", "side", "low"),
        add_event(0, "a", "side", "core"),
    ];
    let boxes = resolve(events, "post");
    let seen: Vec<_> = boxes.iter().map(|(_, bx)| bx.priority.as_str()).collect();
    assert_eq!(seen, ["low"]);
}

/// An ID added again with another priority only, or another context only,
/// leaves one box.
#[test]
fn an_id_moves_by_priority_or_by_context_alone() {
    let events = vec![
        add_event(0, "a", "side", "high"),
        add_event(0, "a", "side", "low"),
    ];
    let boxes = resolve(events, "post");
    let seen: Vec<_> = boxes
        .iter()
        .map(|(_, bx)| (bx.context.as_str(), bx.priority.as_str()))
        .collect();
    assert_eq!(seen, [("side", "low")]);
    let events = vec![
        add_event(0, "a", "side", "high"),
        add_event(0, "a", "normal", "high"),
    ];
    let boxes = resolve(events, "post");
    let seen: Vec<_> = boxes.iter().map(|(_, bx)| bx.context.as_str()).collect();
    assert_eq!(seen, ["normal"]);
}

/// An extension takes down its own boxes only.
#[test]
fn a_removal_is_the_extensions_own() {
    let events = vec![
        add_event(0, "a", "side", "default"),
        remove_event(1, "a", "side"),
        add_event(0, "b", "side", "high"),
        remove_event(0, "b", "side"),
    ];
    assert_eq!(ids(events), ["a"]);
    // A box added after its removal stands: the mark is the same place.
    let events = vec![
        remove_event(0, "a", "side"),
        add_event(0, "a", "side", "default"),
    ];
    assert_eq!(ids(events), ["a"]);
    // Another extension's box of that ID is added beside the first one's mark.
    let events = vec![
        remove_event(0, "a", "side"),
        add_event(1, "a", "side", "default"),
    ];
    assert_eq!(ids(events), ["a"]);
}

/// A removal marks the place of each priority it walks, where another
/// extension's box added later takes that place in the order.
#[test]
fn a_removal_marks_every_priority() {
    let events = vec![
        remove_event(0, "a", "side"),
        add_event(1, "b", "side", "default"),
        add_event(1, "a", "side", "default"),
    ];
    assert_eq!(ids(events), ["a", "b"]);
}
