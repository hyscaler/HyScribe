// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

fn list(messages: &[&str]) -> Vec<Vec<u8>> {
    messages.iter().map(|m| m.as_bytes().to_vec()).collect()
}

#[test]
fn an_error_round_trips_its_messages_by_code() {
    let error = wp_error(&[("a", "one"), ("b", "two"), ("a", "three")]);
    assert_eq!(refusals(&error), list(&["one", "three", "two"]));
}

#[test]
fn an_error_with_no_messages_refuses_nothing() {
    assert!(refusals(&wp_error(&[])).is_empty());
    assert!(refusals(&wp_error(&[("a", "")])).is_empty());
}

#[test]
fn a_user_or_a_scalar_refuses_nothing() {
    assert!(refusals(&wp_user(3, Some(b"admin"))).is_empty());
    assert!(refusals(&wp_user(3, None)).is_empty());
    for other in [
        Value::Null,
        Value::Bool(true),
        Value::Int(1),
        Value::String(b"errors".to_vec()),
    ] {
        assert!(refusals(&other).is_empty());
    }
}

#[test]
fn an_object_error_and_a_bare_string_message_count() {
    let errors = Value::Array(vec![(
        Key::String(b"x".to_vec()),
        Value::String(b"bare".to_vec()),
    )]);
    let object = Value::Object {
        class: b"WP_Error".to_vec(),
        properties: vec![named("errors", errors)],
    };
    assert_eq!(refusals(&object), list(&["bare"]));
}

#[test]
fn the_count_and_the_length_of_messages_are_capped() {
    let many: Vec<(&str, String)> = (0..20).map(|n| ("c", n.to_string())).collect();
    let pairs: Vec<(&str, &str)> = many.iter().map(|(c, m)| (*c, m.as_str())).collect();
    assert_eq!(refusals(&wp_error(&pairs)).len(), MOST_MESSAGES);
    let long = format!("a{}", "é".repeat(MOST_BYTES));
    let cut = &refusals(&wp_error(&[("c", &long)]))[0];
    assert_eq!(cut.len(), MOST_BYTES - 1);
    assert!(std::str::from_utf8(cut).is_ok());
}

#[test]
fn a_user_carries_the_id_and_login_only() {
    let Value::Object { class, properties } = wp_user(7, Some(b"bo")) else {
        panic!("an object");
    };
    assert_eq!(class, b"WP_User");
    assert_eq!(properties.len(), 2);
    let Value::Object {
        properties: data, ..
    } = &properties[1].1
    else {
        panic!("data");
    };
    assert_eq!(data.len(), 2);
}
