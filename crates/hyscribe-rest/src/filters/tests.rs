// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::{Key, Value, json_decode};

use super::*;

fn array(json: &str) -> Vec<(Key, Value)> {
    let value = json_decode(json.as_bytes()).unwrap();
    value.as_array().unwrap().to_vec()
}

fn args(json: &str) -> Args {
    Args::of(array(json), &[])
}

/// A list or a number that is not one is not read as another.
#[test]
fn an_argument_is_read_only_as_what_it_is() {
    let given = args(
        r#"{"ids":[3,"4",-5],"none":[],"off":false,"one":7,"bad":[1,"x"],"names":["a","b"],"name":"c","mixed":["a",1],"n":"12","minus":-1,"text":"x","order":"DESC"}"#,
    );
    assert_eq!(given.ids("ids"), Some(vec![3, 4, 5]));
    assert_eq!(given.ids("none"), Some(Vec::new()));
    assert_eq!(given.ids("off"), Some(Vec::new()));
    assert_eq!(given.ids("gone"), Some(Vec::new()));
    assert_eq!(given.ids("one"), None);
    assert_eq!(given.ids("bad"), None);
    let texts = |names: &[&str]| Some(names.iter().map(|n| n.to_string()).collect::<Vec<_>>());
    assert_eq!(given.texts("names"), texts(&["a", "b"]));
    assert_eq!(given.texts("name"), texts(&["c"]));
    assert_eq!(given.texts("mixed"), None);
    assert_eq!(given.texts("n"), texts(&["12"]));
    assert_eq!(given.texts("one"), None);
    assert_eq!(given.texts("gone"), None);
    assert_eq!(given.number("n"), Some(12));
    assert_eq!(given.number("minus"), None);
    assert_eq!(given.number("text"), None);
    assert_eq!(given.descending(), Some(true));
    assert_eq!(args(r#"{"order":"asc"}"#).descending(), Some(false));
    assert_eq!(args(r#"{"order":"rand"}"#).descending(), None);
    assert_eq!(args("{}").descending(), None);
}

/// A page has 1 to 100 items, and a list at most a thousand entries.
#[test]
fn an_argument_is_bounded() {
    for (n, read) in [(0, None), (1, Some(1)), (100, Some(100)), (101, None)] {
        assert_eq!(args(&format!(r#"{{"n":{n}}}"#)).per_page("n"), read);
    }
    let list = |n: usize| format!(r#"{{"l":[{}]}}"#, vec!["\"1\""; n].join(","));
    assert_eq!(args(&list(1000)).ids("l").map(|l| l.len()), Some(1000));
    assert_eq!(args(&list(1001)).ids("l"), None);
    assert_eq!(args(&list(1000)).texts("l").map(|l| l.len()), Some(1000));
    assert_eq!(args(&list(1001)).texts("l"), None);
}

#[test]
fn what_is_added_changed_or_taken_out_is_named_once() {
    let before = array(r#"{"a":1,"b":[1],"c":2,"fields":"ids"}"#);
    let after = array(r#"{"a":1,"b":[2],"d":3,"fields":"all"}"#);
    assert_eq!(changed(&before, &after), ["b", "c", "d"]);
    assert_eq!(changed(&before, &before), Vec::<String>::new());
}

/// What is withheld goes back after the entry it followed, unless the answer
/// has one of its name or is no item.
#[test]
fn what_is_withheld_goes_back_where_it_was() {
    let own = Value::Array(array(
        r#"{"email":"e","id":1,"name":"n","username":"u","first_name":"f","link":"l"}"#,
    ));
    let (held, shown) = split("user", own.clone());
    assert_eq!(
        shown,
        Value::Array(array(r#"{"id":1,"name":"n","link":"l"}"#))
    );
    assert_eq!(restored(shown, &held, &own), own);
    let answer = Value::Array(array(r#"{"id":1,"link":"l","email":"own"}"#));
    let kept = Value::Array(array(
        r#"{"username":"u","first_name":"f","id":1,"link":"l","email":"own"}"#,
    ));
    let made = restored(answer, &held, &own);
    let names = |value: &Value| {
        let mut names: Vec<_> = value.as_array().unwrap().to_vec();
        names.sort_by_key(|(key, _)| key.to_php_string());
        names
    };
    assert_eq!(names(&made), names(&kept));
    let other = Value::Array(array(r#"{"code":"kept"}"#));
    assert_eq!(restored(other.clone(), &held, &own), other);
    assert_eq!(restored(Value::Int(1), &held, &own), Value::Int(1));
    assert_eq!(split("post", Value::Null), (Vec::new(), Value::Null));
}

/// A user's meta and roles are withheld from a callback, and the meta of
/// anything else is not.
#[test]
fn what_only_an_administrator_reads_of_a_user_is_withheld() {
    let user =
        r#"{"id":1,"name":"n","nickname":"k","locale":"","roles":["editor"],"meta":{"a":1}}"#;
    let shown = |name: &str| split(name, Value::Array(array(user))).1;
    assert_eq!(shown("user"), Value::Array(array(r#"{"id":1,"name":"n"}"#)));
    let post = shown("post");
    assert!(post.get_str("meta").is_some());
}

#[test]
fn an_unchanged_object_of_the_item_is_an_object_again() {
    let object = Value::Object {
        class: b"stdClass".to_vec(),
        properties: array(r#"{"a":1}"#),
    };
    let own = Value::Array(vec![entry("id", Value::Int(1)), entry("meta", object)]);
    let answer = crossed(&own);
    assert_ne!(answer, own);
    assert_eq!(restored(answer, &[], &own), own);
    let changed = Value::Array(array(r#"{"id":1,"meta":{"a":2}}"#));
    assert_eq!(restored(changed.clone(), &[], &own), changed);
}

/// A `WP_Error`'s first code, its message and its status, 500 where it names
/// no error status.
#[test]
fn an_error_is_sent_with_its_status() {
    let sent = |json: &str| {
        let (response, listed) = error_of(&array(json));
        assert_eq!(listed, Value::Array(array(json)));
        (response.status, response.data)
    };
    let (status, data) = sent(
        r#"{"errors":{"kept":["No.","Never."],"b":["x"]},"error_data":{"b":1,"kept":{"status":403}}}"#,
    );
    assert_eq!(status, 403);
    assert_eq!(data.get_str("code"), Some(&text("kept")));
    assert_eq!(data.get_str("message"), Some(&text("No.")));
    let status = |status: &str| {
        let json =
            format!(r#"{{"errors":{{"k":["m"]}},"error_data":{{"k":{{"status":{status}}}}}}}"#);
        sent(&json).0
    };
    assert_eq!(
        ["400", "599", "399", "600", "200", "-1", "\"404\"", "\"x\""].map(status),
        [400, 599, 500, 500, 500, 500, 404, 500]
    );
    let (status, data) = sent("{}");
    assert_eq!((status, data.get_str("message")), (500, Some(&text(""))));
}
