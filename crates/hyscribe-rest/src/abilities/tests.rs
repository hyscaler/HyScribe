// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::{Key, Value, json_decode};

use super::*;
use crate::request::Params;
use crate::tests::{Oracle, content};

fn json(text: &str) -> Value {
    json_decode(text.as_bytes()).unwrap()
}

fn context(oracle: &Oracle, user: u64) -> Context<'_> {
    Context {
        catalog: Default::default(),
        site: oracle,
        user,
        head: false,
        uri: b"/",
        parameters: false,
        remote_addr: b"",
        postpass: None,
        postpass_checks: Default::default(),
        user_agent: None,
        host: b"",
        now: 0,
        given: (None, None),
        endpoint_nonce: None,
    }
}

/// `WP_Ability::prepare_input()` of an ability with no input schema, one
/// with a schema this port does not read, input that sanitizes to
/// duplicates, and a schema that takes null.
#[test]
fn input_is_prepared_as_wp_ability_does() {
    let ability = |schema: &str| json(&format!(r#"{{"name":"x/y","input_schema":{schema}}}"#));
    let refused = |schema: &str, input: Value| prepare_input(&ability(schema), input).unwrap_err();
    let none = ability("[]");
    assert_eq!(prepare_input(&none, Value::Null).unwrap(), Value::Null);
    let error = prepare_input(&none, json(r#"{"a":1}"#)).unwrap_err();
    assert_eq!(error.code, "ability_missing_input_schema");
    assert!(
        error
            .message
            .contains(r#"Ability "x/y" does not define an input schema"#)
    );
    // A keyword not ported is not answered.
    let error = refused(r#"{"type":"object","patternProperties":{}}"#, json("[]"));
    assert_eq!(error.code, crate::response::NOT_PORTED);
    // `1` and `01` differ, then sanitize to the same integer.
    let unique = r#"{"type":"array","uniqueItems":true,"items":{"type":"integer"}}"#;
    let error = refused(unique, json(r#"["1","01"]"#));
    assert_eq!(error.code, "ability_invalid_input");
    assert!(
        error.message.contains("has duplicate items"),
        "{}",
        error.message
    );
    // Null is taken by a schema that has it, and by none else.
    let nullable = ability(r#"{"type":["object","null"]}"#);
    assert_eq!(prepare_input(&nullable, Value::Null).unwrap(), Value::Null);
    let error = refused(r#"{"type":"object"}"#, Value::Null);
    assert_eq!(error.code, "ability_invalid_input");
}

/// `validate_request_method()` by an ability's annotations.
#[test]
fn the_method_follows_the_annotations() {
    let check = |annotations: &str, method: &str| method_permission(method, &json(annotations));
    assert!(check(r#"{"readonly":true}"#, "GET").is_ok());
    let error = check(r#"{"readonly":true}"#, "POST").unwrap_err();
    assert_eq!(error.message, "Read-only abilities require GET method.");
    let destructive = r#"{"readonly":false,"destructive":true,"idempotent":true}"#;
    assert!(check(destructive, "DELETE").is_ok());
    let error = check(destructive, "GET").unwrap_err();
    assert_eq!(
        (error.code, error.message.as_str()),
        (
            "rest_ability_invalid_method",
            "Abilities that perform destructive actions require DELETE method."
        )
    );
    let updating = r#"{"destructive":true}"#;
    assert!(check(updating, "POST").is_ok());
    let error = check("[]", "DELETE").unwrap_err();
    assert_eq!(
        error.message,
        "Abilities that perform updates require POST method."
    );
}

/// The `input` of a request: the query's for a GET or DELETE, the JSON
/// body's for a POST.
#[test]
fn the_input_comes_from_where_the_method_reads() {
    let named = |name: &str, value: &str| {
        vec![(
            Key::String(name.as_bytes().to_vec()),
            Value::String(value.into()),
        )]
    };
    let params = |method: &str| Params {
        method: method.into(),
        get: named("input", "query"),
        json: named("input", "body"),
        ..Params::default()
    };
    for (method, expected) in [("GET", "query"), ("DELETE", "query"), ("POST", "body")] {
        let input = request_input(&params(method));
        assert_eq!(input, Value::String(expected.into()), "{method}");
    }
}

/// `execute_ability()` checks again what the permission callback did: the
/// ability is there, its input is right and its caller may run it.
#[test]
fn running_an_ability_checks_it_again() {
    let oracle = Oracle::over(content::default_install(), false);
    let run = |user: u64, name: &str, input: Option<Value>| {
        let mut params = Params {
            method: "GET".into(),
            url: vec![(Key::String(b"name".to_vec()), Value::String(name.into()))],
            ..Params::default()
        };
        params
            .get
            .extend(input.map(|input| (Key::String(b"input".to_vec()), input)));
        run(&context(&oracle, user), &params)
    };
    let error = run(1, "core/nope", None).unwrap_err();
    assert_eq!(error.code, "rest_ability_not_found");
    let error = run(1, "core/get-site-info", Some(json(r#"{"extra":1}"#))).unwrap_err();
    assert_eq!(error.code, "ability_invalid_input");
    let error = run(701, "core/get-site-info", None).unwrap_err();
    assert_eq!(error.code, "ability_invalid_permissions");
    assert_eq!(
        error.message,
        r#"Ability "core/get-site-info" does not have necessary permission."#
    );
    assert_eq!(run(1, "core/get-site-info", None).unwrap().status, 200);
}

/// An output is prepared for the client as `wp_prepare_json_value_for_client()`
/// does: an empty array an object schema types is an object, a schema with
/// several types or none leaves what has no member schema as it is.
#[test]
fn outputs_are_prepared_for_the_client() {
    let prepared = |value: &str, schema: &str| prepared(json(value), &json(schema));
    let empty_object = object_of(Vec::new());
    assert_eq!(
        prepared("[]", r#"{"type":["object","null"]}"#),
        empty_object
    );
    // No type, or an array and an object type of a list, change nothing.
    assert_eq!(prepared("[1,[]]", "[]"), json("[1,[]]"));
    assert_eq!(
        prepared("[1,[]]", r#"{"type":["array","object"]}"#),
        json("[1,[]]")
    );
    // A member the schema does not name stays as it is, one it names is prepared.
    let schema = r#"{"type":"object","properties":{"a":{"type":"object"}}}"#;
    assert_eq!(
        prepared(r#"{"a":[],"b":[]}"#, schema),
        Value::Array(vec![
            (Key::String(b"a".to_vec()), empty_object),
            (Key::String(b"b".to_vec()), Value::Array(Vec::new())),
        ])
    );
}
