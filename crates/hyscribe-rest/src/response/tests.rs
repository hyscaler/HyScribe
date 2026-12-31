// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::json_decode;

use super::*;

fn value(json: &str) -> Value {
    json_decode(json.as_bytes()).unwrap()
}

/// An item with a link that has hints, an embeddable one and a header.
fn item() -> Response {
    let mut response = Response::new(value(r#"{"id":1}"#), 200);
    response.header("X-Own", "1");
    response.add_link_attributes(
        "self",
        value(r#"{"href":"http://a/1","targetHints":{"allow":["GET"]}}"#),
    );
    let embeddable = vec![("embeddable", Value::Bool(true))];
    response.add_link_with("wp:term", "http://a/t".into(), embeddable);
    response.add_link("wp:term", "http://a/u".into());
    response
}

/// What a callback is handed: the links under their relations, without the
/// hints, which come back with a link left as it was.
#[test]
fn a_response_crosses_and_comes_back() {
    let response = item();
    let object = response.as_object(value(r#"{"id":1}"#));
    let expected = value(
        r#"{"data":{"id":1},"headers":{"X-Own":"1"},"status":200,"links":{"self":[{"href":"http://a/1","attributes":[]}],"wp:term":[{"href":"http://a/t","attributes":{"embeddable":true}},{"href":"http://a/u","attributes":[]}]}}"#,
    );
    let Value::Object { class, properties } = object else {
        panic!("an object is handed");
    };
    assert_eq!(class, b"WP_REST_Response");
    assert_eq!(Value::Array(properties), expected);
    let same = item().answered(expected, &|data| data);
    assert_eq!(same, response);
    assert!(!same.replaced());
}

/// A status that is no answer's leaves the item's, and what is not a
/// response's or an error's four parts is data alone.
#[test]
fn an_answer_is_read_as_what_it_is() {
    let answered = |json: &str| item().answered(value(json), &|data| data);
    let with = |status: &str| {
        let json = format!(r#"{{"data":{{"id":2}},"headers":[],"status":{status},"links":[]}}"#);
        answered(&json)
    };
    for (status, sent) in [
        ("200", 200),
        ("299", 299),
        ("300", 200),
        ("302", 200),
        ("399", 200),
        ("400", 400),
        ("599", 599),
        ("600", 200),
        ("199", 200),
        ("-1", 200),
        ("99999999", 200),
    ] {
        assert_eq!(with(status).status, sent, "{status}");
    }
    let changed = with("404");
    assert_eq!(changed.data, value(r#"{"id":2}"#));
    assert_eq!(changed.headers, item().headers);
    assert!(changed.links.is_empty() && changed.is_error() && !changed.replaced());
    for data in [
        r#"{"title":"x"}"#,
        r#"{"data":1,"headers":[],"status":404}"#,
        "null",
    ] {
        assert_eq!(answered(data), Response::new(value(data), 200), "{data}");
    }
    let error = r#"{"errors":{"kept":["No."]},"error_data":{"kept":{"status":403}}}"#;
    let refused = answered(error);
    assert!(refused.replaced());
    assert_eq!(refused.status, 403);
    assert_eq!(refused.data.get_str("code"), Some(&text("kept")));
    assert_eq!(refused.into_data(), value(error));
}

/// A link the callback gives another address has no hints of the old one's.
#[test]
fn a_changed_link_has_no_hints() {
    let answer = value(
        r#"{"data":1,"headers":[],"status":200,"links":{"self":[{"href":"http://b/1","attributes":{"title":"t"}}],"up":[{"href":"http://a/1","attributes":[]}]}}"#,
    );
    let made = item().answered(answer, &|data| data);
    let links = [
        (
            "self".to_string(),
            value(r#"{"title":"t","href":"http://b/1"}"#),
        ),
        ("up".to_string(), value(r#"{"href":"http://a/1"}"#)),
    ];
    assert_eq!(made.links, links);
}
