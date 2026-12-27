// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::tests::Role;

/// An instance posted without a valid value is previewed as none where
/// nothing is stored, and as what is stored where something is.
#[test]
fn an_instance_without_a_valid_value_keeps_what_is_stored() {
    let site = Role("w84xplaced:administrator");
    let posted = [
        ("widget_text[2]".to_string(), None),
        ("widget_text[3]".to_string(), None),
        ("widget_search[4]".to_string(), Some(Value::Bool(true))),
    ];
    let shown = previewed(&site, "widget_text", &posted).unwrap();
    let Maybe::Value(shown) = maybe_unserialize(&shown) else {
        panic!("{shown:?}");
    };
    assert_eq!(shown.get_str("2"), Some(&Value::String(b"x".to_vec())));
    assert_eq!(shown.get_str("3"), Some(&Value::Array(Vec::new())));
    assert_eq!(shown.get_str("4"), None);
    // A widget nobody posted is as stored.
    let site: &dyn WidgetsSite = &site;
    assert_eq!(
        previewed(site, "widget_text", &[]),
        site.option("widget_text")
    );
}

/// Core's widgets are refreshed by themselves where the theme supports it.
#[test]
fn core_s_widgets_are_refreshed_by_themselves() {
    let listed = |base: &str| RegisteredWidget {
        id: format!("{base}-2").into_bytes(),
        base: base.into(),
        number: b"2".to_vec(),
        instance: None,
    };
    let widgets = [listed("text"), listed("text"), listed("my-pages")];
    let shown = refreshed(&Role("w84xrefresh:administrator"), &widgets);
    let expected = crate::page::object(vec![
        ("text", Value::Bool(true)),
        ("my-pages", Value::Bool(false)),
    ]);
    assert_eq!(shown, expected);
    let none = refreshed(&Role("w84xplaced:administrator"), &widgets);
    assert_eq!(none, Value::Array(Vec::new()));
}
