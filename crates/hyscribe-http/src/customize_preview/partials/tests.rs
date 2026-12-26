// SPDX-License-Identifier: AGPL-3.0-or-later

//! What a partial keeps of its arguments, and how much one request asks.

use super::*;

fn args(json: &str) -> Value {
    json_decode(json.as_bytes()).unwrap()
}

fn json(value: &Value) -> String {
    String::from_utf8(json_encode_localized(value).unwrap()).unwrap()
}

/// `WP_Customize_Partial::__construct()`: a null argument is one not given,
/// one setting may be a text, and the primary setting is the first.
#[test]
fn a_partial_takes_its_arguments_as_php_does() {
    let of = |given: &str| Partial::new("p", &args(given), Render::Nothing);
    assert_eq!(
        json(&of("{}").exported()),
        r#"{"settings":["p"],"primarySetting":"p","selector":null,"type":"default","fallbackRefresh":true,"containerInclusive":false}"#
    );
    let nulls =
        r#"{"settings":null,"primary_setting":"","selector":null,"type":null,"capability":""}"#;
    assert_eq!(json(&of(nulls).exported()), json(&of("{}").exported()));
    assert_eq!(of(nulls).capability, None);
    let given = r#"{"settings":["a","b"],"primary_setting":"b","selector":".x","type":"t","capability":"c","fallback_refresh":0,"container_inclusive":1}"#;
    assert_eq!(
        json(&of(given).handed()),
        r#"{"id":"p","type":"t","selector":".x","settings":["a","b"],"primary_setting":"b","capability":"c","container_inclusive":true,"fallback_refresh":false}"#
    );
    assert!(json(&of("{}").handed()).contains(r#""capability":null"#));
    let none = of(r#"{"settings":[]}"#);
    assert!(json(&none.exported()).starts_with(r#"{"settings":[],"primarySetting":false,"#));
}

/// The JSON of a request is an array of at most so many partials and
/// containers, in at most so many bytes.
#[test]
fn a_request_asks_for_a_bounded_number_of_renders() {
    let of = |partials: usize, containers: usize| {
        let list = vec!["1"; containers].join(",");
        let partials =
            (0..partials).map(|at| format!("\"p{at}\":[{}]", if at == 0 { &list } else { "" }));
        let json = format!("{{{}}}", partials.collect::<Vec<_>>().join(","));
        asked(json.as_bytes()).map(|asked| asked.len())
    };
    assert_eq!(of(100, 200), Some(100));
    assert_eq!(of(101, 0), None);
    assert_eq!(of(1, 201), None);
    assert_eq!(asked(b"5"), None);
    assert_eq!(asked(b"{"), None);
    let padded = |bytes: usize| format!("{{{}}}", " ".repeat(bytes - 2));
    assert_eq!(asked(padded(MAX_JSON).as_bytes()), Some(Vec::new()));
    assert_eq!(asked(padded(MAX_JSON + 1).as_bytes()), None);
}

/// The fuzz target counts what a request asks for.
#[test]
fn a_request_s_partials_are_counted() {
    assert_eq!(asked_partials(br#"{"a":[1],"b":[],"c":[]}"#), 3);
    assert_eq!(asked_partials(b"5"), 0);
}

/// A menu's partial is named by the 32 hexadecimal digits of its arguments.
#[test]
fn a_menu_s_partial_is_named_by_its_hash() {
    let named = |hmac: &str| is_menu(&format!("nav_menu_instance[{hmac}]"));
    assert!(named(&"0f".repeat(16)));
    assert!(!named(&"0g".repeat(16)));
    assert!(!named(&"0F".repeat(16)));
    assert!(!named(&"0f".repeat(15)));
    assert!(!named(""));
    assert!(!is_menu(&"0f".repeat(16)));
}
