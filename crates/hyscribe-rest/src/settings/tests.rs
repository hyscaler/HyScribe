// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

fn json(text: &str) -> Value {
    json_decode(text.as_bytes()).unwrap()
}

/// The settings with each `args` registered for its option.
fn with(own: &[(&str, &str)]) -> Vec<Shown> {
    let own = own
        .iter()
        .map(|(option, args)| (option.to_string(), json(args)));
    let request = hyscribe_testkit::hooks::settings(own.collect());
    hooks::scoped(&request, settings)
}

/// The settings with `args` registered as `ext_a`, before WordPress's.
fn own(args: &str) -> Vec<Shown> {
    let mut all = with(&[("ext_a", args)]);
    all.truncate(all.len() - core().len());
    all
}

/// WordPress's settings come after the extensions' and take the place of
/// one that has their name or their option, as they are registered later.
#[test]
fn a_later_setting_takes_the_name() {
    let named = r#"{"show_in_rest":{"name":"b"}}"#;
    let all = with(&[
        ("ext_a", named),
        ("ext_b", named),
        ("ext_c", r#"{"show_in_rest":true}"#),
    ]);
    assert_eq!((all[0].name, all[0].option.as_str()), ("b", "ext_b"));
    assert_eq!((all[1].name, all.len()), ("ext_c", core().len() + 2));
    let taken = with(&[("ext_a", r#"{"show_in_rest":{"name":"title"}}"#)]);
    assert_eq!(
        (taken[0].name, taken[0].option.as_str()),
        ("title", "blogname")
    );
    assert_eq!(taken.len(), core().len());
    let same = with(&[("blogname", named)]);
    assert!(same.iter().all(|setting| setting.name != "b"));
    assert_eq!(same.len(), core().len());
}

/// `show_in_rest` shows a setting under its option's name or its own, with
/// the type, label, description and default it was registered with, which
/// its schema replaces.
#[test]
fn a_setting_is_shown_as_it_was_registered() {
    let named = |args: &str| {
        own(args)
            .into_iter()
            .map(|shown| shown.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(core().len(), settings().len());
    for args in ["{}", r#"{"show_in_rest":false}"#, r#"{"show_in_rest":[]}"#] {
        assert!(named(args).is_empty(), "{args}");
    }
    assert_eq!(named(r#"{"show_in_rest":true}"#), ["ext_a"]);
    assert_eq!(
        named(r#"{"show_in_rest":{"name":""},"type":"number"}"#),
        ["ext_a"]
    );
    assert_eq!(
        named(r#"{"show_in_rest":{"name":"","schema":[]}}"#),
        ["ext_a"]
    );
    assert_eq!(named(r#"{"show_in_rest":{"name":"b"}}"#), ["b"]);
    for kind in ["\"null\"", "[\"string\"]", "5"] {
        let args = format!(r#"{{"show_in_rest":true,"type":{kind}}}"#);
        assert!(named(&args).is_empty(), "{kind}");
    }
    let shown = own(
        r#"{"label":"A","description":"About","default":3,"show_in_rest":{"schema":{"type":"integer","title":"B","minimum":1}}}"#,
    );
    let [shown] = &shown[..] else {
        panic!("{}", shown.len());
    };
    assert_eq!(shown.option, "ext_a");
    assert_eq!(
        shown.schema,
        json(r#"{"type":"integer","title":"B","description":"About","default":3,"minimum":1}"#)
    );
    let bare = own(r#"{"show_in_rest":true}"#);
    assert_eq!(
        bare[0].schema,
        json(r#"{"type":"string","title":"","description":"","default":null}"#)
    );
}

/// Every object of a schema refuses the properties it does not name, unless
/// it says otherwise.
#[test]
fn a_schema_s_objects_are_closed() {
    let same =
        r#"{"type":"string","properties":{"a":{"type":"object"}},"items":{"type":"object"}}"#;
    for (given, expected) in [
        (same, same),
        (r#"{}"#, r#"{}"#),
        (
            r#"{"type":"object"}"#,
            r#"{"type":"object","additionalProperties":false}"#,
        ),
        (
            r#"{"type":"object","additionalProperties":null}"#,
            r#"{"type":"object","additionalProperties":false}"#,
        ),
        (
            r#"{"type":"object","additionalProperties":true}"#,
            r#"{"type":"object","additionalProperties":true}"#,
        ),
        (
            r#"{"type":["null","object"],"properties":{"a":{"type":"object"}},"patternProperties":{"^x":{"type":"object"}}}"#,
            r#"{"type":["null","object"],"properties":{"a":{"type":"object","additionalProperties":false}},"patternProperties":{"^x":{"type":"object","additionalProperties":false}},"additionalProperties":false}"#,
        ),
        (
            r#"{"type":"array","items":{"type":"object"}}"#,
            r#"{"type":"array","items":{"type":"object","additionalProperties":false}}"#,
        ),
        (r#"{"type":"array"}"#, r#"{"type":"array"}"#),
        (
            r#"{"type":["string","null"]}"#,
            r#"{"type":["string","null"]}"#,
        ),
    ] {
        assert_eq!(closed(json(given)), json(expected), "{given}");
    }
}

/// An update takes each setting by its schema, but for its default.
#[test]
fn an_update_s_arguments_leave_out_the_default() {
    let args_of = r#"{"type":"integer","default":3,"show_in_rest":true}"#;
    let own = vec![("ext_a".to_string(), json(args_of))];
    let all = hooks::scoped(&hyscribe_testkit::hooks::settings(own), args);
    assert_eq!(all.len(), core().len() + 1);
    assert_eq!(all[0].name, "ext_a");
    assert_eq!(
        all[0].schema,
        json(r#"{"type":"integer","title":"","description":""}"#)
    );
    assert!(all[0].validate);
}

/// Only a setting of WordPress's with a default hands one to the write.
#[test]
fn core_s_defaults_go_with_the_write() {
    let schema = json(r#"{"default":10}"#);
    assert_eq!(
        core_default("posts_per_page", &schema),
        Some(Value::Int(10))
    );
    assert_eq!(core_default("ext_a", &schema), None);
    let none = json(r#"{"default":null}"#);
    assert_eq!(core_default("posts_per_page", &none), None);
    assert_eq!(core_default("posts_per_page", &json("{}")), None);
}

/// A name is kept once for the process, up to its bound.
#[test]
fn names_are_kept_once() {
    let mut names = vec!["ext_a"];
    assert_eq!(kept(&mut names, "ext_a", 2), Some("ext_a"));
    assert_eq!(kept(&mut names, "ext_b", 2), Some("ext_b"));
    assert_eq!(kept(&mut names, "ext_c", 2), None);
    assert_eq!(kept(&mut names, "ext_b", 2), Some("ext_b"));
    assert_eq!(names, ["ext_a", "ext_b"]);
}
