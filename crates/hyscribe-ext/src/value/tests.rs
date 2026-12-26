// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::Key;

use super::*;

fn owned((kind, int, float, text): Lowered<'_>) -> Lifted {
    (kind, int, float, text.to_owned())
}

fn round(value: &Value) -> Option<Value> {
    lower(value).and_then(|crossing| lift(owned(crossing.lowered())))
}

#[test]
fn scalars_and_text_cross_as_they_are() {
    let cases = [
        (Value::Null, (Kind::Null, 0, 0.0, "")),
        (Value::Bool(true), (Kind::Boolean, 1, 0.0, "")),
        (Value::Bool(false), (Kind::Boolean, 0, 0.0, "")),
        (Value::Int(-3), (Kind::Int, -3, 0.0, "")),
        (
            Value::Float(Float::from_f64(1.5)),
            (Kind::Float, 0, 1.5, ""),
        ),
        (Value::String("é".into()), (Kind::Text, 0, 0.0, "é")),
    ];
    for (value, lowered) in cases {
        let crossing = lower(&value);
        assert_eq!(crossing.as_ref().map(Crossing::lowered), Some(lowered));
        assert_eq!(round(&value), Some(value));
    }
}

#[test]
fn arrays_and_objects_cross_as_json() {
    let array = Value::Array(vec![
        (Key::Int(0), Value::Int(1)),
        (Key::String("a".into()), Value::String("b/c".into())),
    ]);
    let crossing = lower(&array);
    assert_eq!(
        crossing.as_ref().map(Crossing::lowered),
        Some((Kind::Json, 0, 0.0, r#"{"0":1,"a":"b\/c"}"#))
    );
    assert_eq!(round(&array), Some(array));
    let object = Value::Object {
        class: "WP_Post".into(),
        properties: vec![(Key::String("ID".into()), Value::Int(1))],
    };
    assert_eq!(
        round(&object),
        Some(Value::Array(vec![(
            Key::String("ID".into()),
            Value::Int(1)
        )]))
    );
}

#[test]
fn what_cannot_cross_does_not() {
    assert!(lower(&Value::String(vec![0xff])).is_none());
    assert!(lower(&Value::Enum("A:B".into())).is_none());
    let values = [Value::Int(1), Value::String(vec![0xff])];
    assert_eq!(lower_all(&values, 9).err(), Some(Uncrossed::Unencodable));
    let crossed = lower_all(&values[..1], 9).map(|all| all.len());
    assert_eq!(crossed, Ok(1));
    assert_eq!(lift((Kind::Json, 0, 0.0, "{".into())), None);
    assert_eq!(
        lift_all(vec![(Kind::Int, 2, 0.0, String::new())]),
        Some(vec![Value::Int(2)])
    );
    assert_eq!(
        lift_all(vec![
            (Kind::Int, 2, 0.0, String::new()),
            (Kind::Json, 0, 0.0, "x".into())
        ]),
        None
    );
}

/// The least room `value` crosses with, which its weight is.
fn weight(value: &Value) -> usize {
    let fits = |room| lower_within(value, room).is_ok();
    let least = (0..10_000).find(|room| fits(*room)).unwrap();
    assert_eq!(lower_within(value, least).map(|(_, left)| left), Ok(0));
    assert_eq!(lower_within(value, least + 7).map(|(_, left)| left), Ok(7));
    least
}

/// Text weighs its bytes twice, JSON three times, and each item, list and
/// object of it what a parser keeps for one.
#[test]
fn a_value_weighs_what_a_guest_may_hold_of_it() {
    let key = |name: &str| Key::String(name.into());
    let list = |items: Vec<Value>| Value::Array((0..).map(Key::Int).zip(items).collect());
    let long = Value::String("a".repeat(100).into());
    assert_eq!(weight(&Value::Null), 0);
    assert_eq!(weight(&Value::Int(7)), 0);
    assert_eq!(weight(&long), 200);
    assert_eq!(weight(&list(vec![])), 112 + 3 * "[]".len());
    let two = list(vec![Value::Int(1), Value::Null]);
    assert_eq!(weight(&two), 112 + 2 * 64 + 3 * "[1,null]".len());
    let named = Value::Array(vec![(key("a"), list(vec![Value::Bool(true)]))]);
    let own = 448 + 64 + 112 + 64;
    assert_eq!(weight(&named), own + 3 * r#"{"a":[true]}"#.len());
    let sparse = Value::Array(vec![(Key::Int(1), Value::Int(1))]);
    assert_eq!(weight(&sparse), 448 + 64 + 3 * r#"{"1":1}"#.len());
    let object = Value::Object {
        class: "WP_Post".into(),
        properties: vec![(key("ID"), Value::Int(1))],
    };
    assert_eq!(weight(&object), 448 + 64 + 3 * r#"{"ID":1}"#.len());
    // A control byte is six in JSON.
    let control = list(vec![Value::String(vec![1; 10])]);
    assert_eq!(weight(&control), 112 + 64 + 3 * (60 + r#"[""]"#.len()));
}

/// Text too long for the room is refused before it is encoded, its keys
/// with it, and all the values share one room.
#[test]
fn values_share_the_guest_s_room() {
    let unreadable = |name: &str| {
        let text = Value::String([&[b'a'; 50][..], &[0xff]].concat());
        Value::Array(vec![(Key::String(name.into()), text)])
    };
    let own = 448 + 64;
    let err = |value: &Value, room| lower_within(value, room).err();
    assert_eq!(err(&unreadable("k"), own + 155), Some(Uncrossed::TooLarge));
    assert_eq!(
        err(&unreadable("k"), own + 156),
        Some(Uncrossed::Unencodable)
    );
    assert_eq!(
        err(&unreadable("key"), own + 161),
        Some(Uncrossed::TooLarge)
    );
    assert_eq!(
        err(&unreadable("key"), own + 162),
        Some(Uncrossed::Unencodable)
    );
    let two = [Value::String("ab".into()), Value::String("abc".into())];
    assert_eq!(lower_all(&two, 9).err(), Some(Uncrossed::TooLarge));
    assert_eq!(lower_all(&two, 10).map(|all| all.len()), Ok(2));
}

/// A text is handed over without the bytes that are not UTF-8, a key with
/// U+FFFD for each, and what comes back as it was handed gets its bytes back.
#[test]
fn bytes_that_are_not_utf_8_are_left_out_and_put_back() {
    let text = |bytes: &[u8]| Value::String(bytes.to_vec());
    let key = |bytes: &[u8]| Key::String(bytes.to_vec());
    for whole in [Value::Null, Value::Int(1), text("a\u{e9}".as_bytes())] {
        assert_eq!(stored(&whole), None);
        assert_eq!(stored(&Value::Array(vec![(key(b"a"), whole)])), None);
    }
    assert_eq!(stored(&text(b"a\xffb\xc3")), Some(text(b"ab")));
    let given = Value::Array(vec![
        (key(b"a\xff"), text(b"one")),
        (key(b"a"), text(b"t\xffwo")),
        (key(b"in"), Value::Array(vec![(Key::Int(0), text(b"\xff"))])),
    ]);
    let told = stored(&given).unwrap();
    let handed = |a: &[u8], inner: &[u8]| {
        Value::Array(vec![
            (key("a\u{fffd}".as_bytes()), text(b"one")),
            (key(b"a"), text(a)),
            (key(b"in"), Value::Array(vec![(Key::Int(0), text(inner))])),
        ])
    };
    assert_eq!(told, handed(b"two", b""));
    assert_eq!(restored(&given, &told, told.clone()), given);
    let changed = |a: &[u8], inner: &[u8]| {
        Value::Array(vec![
            (key(b"a\xff"), text(b"one")),
            (key(b"a"), text(a)),
            (key(b"in"), Value::Array(vec![(Key::Int(0), text(inner))])),
        ])
    };
    let answer = restored(&given, &told, handed(b"new", b""));
    assert_eq!(answer, changed(b"new", b"\xff"));
    let answer = restored(&given, &told, handed(b"two", b"new"));
    assert_eq!(answer, changed(b"t\xffwo", b"new"));
    let added = Value::Array(vec![(key(b"b"), text(b"two"))]);
    assert_eq!(restored(&given, &told, added.clone()), added);
    assert_eq!(restored(&given, &told, Value::Int(2)), Value::Int(2));
    let (given, told) = (text(b"a\xff"), text(b"a"));
    assert_eq!(restored(&given, &told, text(b"b")), text(b"b"));
    assert_eq!(restored(&given, &told, added.clone()), added);

    let object = |name: &[u8], item: &[u8]| Value::Object {
        class: "stdClass".into(),
        properties: vec![(key(name), text(item))],
    };
    assert_eq!(stored(&object(b"a", b"b")), None);
    assert_eq!(stored(&object(b"a", b"b\xff")), Some(object(b"a", b"b")));

    assert_eq!(stored_all(&[Value::Int(1), text(b"a")]), None);
    let all = stored_all(&[Value::Int(1), text(b"a\xff")]);
    assert_eq!(all, Some(vec![Value::Int(1), text(b"a")]));
}
