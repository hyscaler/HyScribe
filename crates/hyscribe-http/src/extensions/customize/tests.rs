// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_ext::CustomizeKind::{Control, Panel, Section, Setting};

use super::*;

fn args(pairs: &[(&str, Value)]) -> Value {
    let pairs = pairs
        .iter()
        .map(|(key, value)| (Key::String(key.as_bytes().to_vec()), value.clone()));
    Value::Array(pairs.collect())
}

fn text(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

fn add(registry: &mut Registry, kind: CustomizeKind, id: &str, args: &Value) {
    registry.add("theme", (kind, id, args, &[])).unwrap();
}

fn ids(registry: &Registry, kind: CustomizeKind) -> Vec<String> {
    let of_kind = registry.of(kind);
    of_kind.iter().map(|held| held.key().to_string()).collect()
}

/// An entry of the same kind and id replaces the earlier where it stood, as
/// an array key does, and the same id of another kind is another entry.
#[test]
fn an_entry_added_again_stays_where_it_was() {
    let mut registry = Registry::default();
    let none = args(&[]);
    for id in ["a", "b", "c"] {
        add(&mut registry, Section, id, &none);
    }
    add(&mut registry, Panel, "b", &none);
    add(
        &mut registry,
        Section,
        "a",
        &args(&[("default", text("new"))]),
    );
    assert_eq!(ids(&registry, Section), ["a", "b", "c"]);
    assert_eq!(ids(&registry, Panel), ["b"]);
    assert!(ids(&registry, Control).is_empty());
}

/// A setting is kept under the id `WP_Customize_Setting` rebuilds from its
/// base and its keys, and found by that id however it is asked for.
#[test]
fn a_setting_is_kept_under_its_rebuilt_id() {
    let mut registry = Registry::default();
    let none = args(&[]);
    for id in ["a[b][c]", "d]", "e[f", "g[]"] {
        add(&mut registry, Setting, id, &none);
    }
    add(&mut registry, Control, "h[i]", &none);
    assert_eq!(
        ids(&registry, Setting),
        ["a[b][c]", "d", "e[f]", "g[]"].map(String::from)
    );
    assert_eq!(ids(&registry, Control), ["h[i]"]);
    assert!(registry.setting("a[b]]").is_none());
    assert!(registry.setting("a[b][c]]").is_some());
    assert!(registry.setting("h[i]").is_none());
    assert!(registry.remove(Setting, "e[f"));
    assert!(!registry.remove(Setting, "e[f]"));
    assert!(registry.remove(Control, "h[i]"));
    assert!(!registry.remove(Panel, "a"));
    assert_eq!(ids(&registry, Setting).len(), 3);
}

/// The arguments are an array and the id is not empty; no more than a
/// thousand entries are kept, though one may still be replaced.
#[test]
fn what_cannot_be_kept_is_refused() {
    let mut registry = Registry::default();
    let refused = |registry: &mut Registry, id: &str, args: &Value| {
        registry.add("theme", (Setting, id, args, &[])).unwrap_err()
    };
    assert_eq!(
        refused(&mut registry, "a", &Value::Int(5)),
        "the arguments of a are not a JSON object"
    );
    assert_eq!(
        refused(&mut registry, "", &args(&[])),
        "an entry needs an id"
    );
    for at in 0..MAX_ENTRIES {
        add(&mut registry, Setting, &format!("s{at}"), &args(&[]));
    }
    assert_eq!(
        refused(&mut registry, "more", &args(&[])),
        "a request keeps at most 1000 entries"
    );
    add(
        &mut registry,
        Setting,
        "s7",
        &args(&[("type", text("option"))]),
    );
    assert_eq!(ids(&registry, Setting).len(), MAX_ENTRIES);
    assert_eq!(registry.setting("s7").unwrap().kind(), "option");
}

/// What a setting answers where its arguments leave it out, and where
/// they give null, which PHP's `isset()` takes for not given.
#[test]
fn a_setting_answers_the_defaults_of_php_s_class() {
    let mut registry = Registry::default();
    add(&mut registry, Setting, "plain", &args(&[]));
    add(
        &mut registry,
        Setting,
        "null",
        &args(&[
            ("type", Value::Null),
            ("capability", Value::Null),
            ("default", Value::Null),
        ]),
    );
    add(
        &mut registry,
        Setting,
        "given",
        &args(&[
            ("type", text("option")),
            ("capability", text("manage_options")),
            ("default", Value::Int(3)),
        ]),
    );
    for id in ["plain", "null"] {
        let setting = registry.setting(id).unwrap();
        assert_eq!(setting.kind(), "theme_mod", "{id}");
        assert_eq!(setting.capability(), "edit_theme_options", "{id}");
        assert_eq!(setting.default_value(), text(""), "{id}");
    }
    let setting = registry.setting("given").unwrap();
    assert_eq!(setting.kind(), "option");
    assert_eq!(setting.capability(), "manage_options");
    assert_eq!(setting.default_value(), Value::Int(3));
}

/// The last callback of a role is the one kept, as an argument given twice.
#[test]
fn the_last_callback_of_a_role_is_the_setting_s() {
    let mut registry = Registry::default();
    let callbacks = [
        ("sanitize_callback", 1),
        ("sanitize_callback", 2),
        ("validate_callback", 3),
    ]
    .map(|(role, number)| (role.to_string(), number));
    registry
        .add("theme", (Setting, "a", &args(&[]), &callbacks))
        .unwrap();
    let setting = registry.setting("a").unwrap();
    assert_eq!(setting.callback("sanitize_callback"), Some(2));
    assert_eq!(setting.callback("validate_callback"), Some(3));
    assert_eq!(setting.callback("sanitize_js_callback"), None);
}

/// Messages are an array's values or a text, and none otherwise.
#[test]
fn messages_are_an_array_s_values_or_a_text() {
    assert_eq!(
        messages(&args(&[("a", text("x")), ("b", text("y"))])),
        ["x", "y"]
    );
    assert_eq!(messages(&text("z")), ["z"]);
    for none in [Value::Null, Value::Bool(true), Value::Array(Vec::new())] {
        assert!(messages(&none).is_empty());
    }
}

/// `theme_supports` is one name or a list, and none where it is absent or
/// null.
#[test]
fn a_setting_names_the_features_it_needs() {
    let mut registry = Registry::default();
    add(&mut registry, Setting, "none", &args(&[]));
    add(
        &mut registry,
        Setting,
        "null",
        &args(&[("theme_supports", Value::Null)]),
    );
    add(
        &mut registry,
        Setting,
        "one",
        &args(&[("theme_supports", text("custom-logo"))]),
    );
    let list = Value::Array(vec![
        (Key::Int(0), text("custom-logo")),
        (Key::Int(1), text("widgets")),
    ]);
    add(
        &mut registry,
        Setting,
        "two",
        &args(&[("theme_supports", list)]),
    );
    let needs = |id: &str| registry.setting(id).unwrap().theme_supports();
    assert!(needs("none").is_empty() && needs("null").is_empty());
    assert_eq!(needs("one"), ["custom-logo"]);
    assert_eq!(needs("two"), ["custom-logo", "widgets"]);
}

/// The `autoload` a setting names, which its option is stored with.
#[test]
fn a_setting_names_how_its_option_loads() {
    let mut registry = Registry::default();
    let forms = [
        ("null", Value::Null, None),
        ("true", Value::Bool(true), Some(Autoload::On)),
        ("false", Value::Bool(false), Some(Autoload::Off)),
        ("on", text("on"), Some(Autoload::On)),
        ("yes", text("yes"), Some(Autoload::On)),
        ("off", text("off"), Some(Autoload::Off)),
        ("no", text("no"), Some(Autoload::Off)),
        ("other", text("maybe"), Some(Autoload::Auto)),
    ];
    for (id, given, wanted) in forms {
        add(&mut registry, Setting, id, &args(&[("autoload", given)]));
        assert_eq!(registry.setting(id).unwrap().autoload(), wanted, "{id}");
    }
    add(&mut registry, Setting, "none", &args(&[]));
    assert_eq!(registry.setting("none").unwrap().autoload(), None);
}
