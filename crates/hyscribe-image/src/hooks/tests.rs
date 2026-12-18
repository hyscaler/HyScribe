// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

#[test]
fn returns_each_value_unchanged_with_nothing_attached() {
    assert_eq!(NoHooks.big_image_size_threshold(7, (1, 2), "f", 3), 7);
    assert_eq!(NoHooks.wp_editor_set_quality(55, "image/png", (1, 2)), 55);
    assert_eq!(NoHooks.jpeg_quality(56, "image_resize"), 56);
    assert_eq!(
        NoHooks.image_make_intermediate_size("a/b.jpg".into()),
        "a/b.jpg"
    );
    let meta = Value::Int(4);
    assert_eq!(
        NoHooks.wp_generate_attachment_metadata(meta.clone(), 1, "create"),
        meta
    );
    assert_eq!(NoHooks.wp_edited_image_metadata(meta.clone(), 2, 1), meta);
    assert_eq!(
        NoHooks.intermediate_image_sizes_advanced(Vec::new(), &meta, 1),
        [] as [SubSize; 0]
    );
    assert_eq!(NoHooks.wp_read_audio_metadata(meta.clone(), None), meta);
    assert_eq!(
        NoHooks.wp_read_video_metadata(meta.clone(), Some("mp4")),
        meta
    );
}

#[test]
fn the_filters_whose_values_cross_reach_the_extensions() {
    use hyscribe_phpser::Key;
    use hyscribe_testkit::hooks::recorded;
    let text = |s: &str| Value::String(s.as_bytes().to_vec());
    let answers = [
        ("wp_editor_set_quality", Value::Int(70)),
        ("jpeg_quality", Value::Int(80)),
        ("image_make_intermediate_size", text("b.jpg")),
        ("wp_generate_attachment_metadata", Value::Int(5)),
        ("wp_edited_image_metadata", Value::Int(6)),
    ];
    let (got, fired) = recorded(&answers, || {
        (
            NoHooks.wp_editor_set_quality(55, "image/png", (1, 2)),
            NoHooks.jpeg_quality(56, "image_resize"),
            NoHooks.image_make_intermediate_size("a.jpg".into()),
            NoHooks.wp_generate_attachment_metadata(Value::Int(4), 7, "create"),
            NoHooks.wp_edited_image_metadata(Value::Int(4), 8, 7),
        )
    });
    assert_eq!(
        got,
        (70, 80, "b.jpg".to_string(), Value::Int(5), Value::Int(6))
    );
    let size = Value::Array(vec![
        (Key::String(b"width".to_vec()), Value::Int(1)),
        (Key::String(b"height".to_vec()), Value::Int(2)),
    ]);
    let fire = |hook: &str, value: Value, args: Vec<Value>| (hook.to_string(), value, args);
    let expected = vec![
        fire(
            "wp_editor_set_quality",
            Value::Int(55),
            vec![text("image/png"), size],
        ),
        fire("jpeg_quality", Value::Int(56), vec![text("image_resize")]),
        fire("image_make_intermediate_size", text("a.jpg"), vec![]),
        fire(
            "wp_generate_attachment_metadata",
            Value::Int(4),
            vec![Value::Int(7), text("create")],
        ),
        fire(
            "wp_edited_image_metadata",
            Value::Int(4),
            vec![Value::Int(8), Value::Int(7)],
        ),
    ];
    assert_eq!(fired, expected);
}

#[test]
fn an_extension_sets_the_sizes_an_upload_makes() {
    use crate::subsizes::{Crop, sizes_value};
    use hyscribe_phpser::Key;
    use hyscribe_testkit::hooks::recorded;
    let size = |name: &str, width, height, crop| SubSize {
        name: name.into(),
        width,
        height,
        crop,
    };
    let given = vec![
        size("thumbnail", 150, 150, Crop::centre()),
        size("medium", 300, 300, Crop::No),
    ];
    let entry = |width: i64, height: i64| {
        Value::Array(vec![
            (Key::String(b"width".to_vec()), Value::Int(width)),
            (Key::String(b"height".to_vec()), Value::Int(height)),
            (Key::String(b"crop".to_vec()), Value::Bool(true)),
        ])
    };
    let answer = Value::Array(vec![
        (Key::String(b"huge".to_vec()), entry(1 << 40, -5)),
        (Key::String(b"kept".to_vec()), entry(10, -5)),
        (Key::Int(3), entry(1, 1)),
        (Key::String(b"empty".to_vec()), Value::Int(1)),
    ]);
    let (got, fired) = recorded(&[("intermediate_image_sizes_advanced", answer)], || {
        NoHooks.intermediate_image_sizes_advanced(given.clone(), &Value::Null, 9)
    });
    // A side past the bound leaves its size out; a negative one is 0.
    assert_eq!(got, [size("kept", 10, 0, Crop::centre())]);
    assert_eq!(fired[0].1, sizes_value(&given));
    assert_eq!(fired[0].2, vec![Value::Null, Value::Int(9)]);
    // An answer that is the array it was given keeps the sizes as they are.
    let (same, _) = recorded(
        &[("intermediate_image_sizes_advanced", sizes_value(&given))],
        || NoHooks.intermediate_image_sizes_advanced(given.clone(), &Value::Null, 9),
    );
    assert_eq!(same, given);
}

/// An answer from an extension is JSON, which holds a name once: the last
/// value at the first one's place, as a PHP array does.
#[test]
fn a_size_named_twice_in_an_answer_is_one_size() {
    let twice =
        r#"{"a":{"width":1,"height":1},"b":{"width":3,"height":3},"a":{"width":2,"height":2}}"#;
    let answer = hyscribe_phpser::json_decode(twice.as_bytes()).unwrap();
    let sizes = crate::subsizes::sizes_from_value(&answer, 9);
    let named: Vec<(&str, u32)> = sizes.iter().map(|s| (s.name.as_str(), s.width)).collect();
    assert_eq!(named, [("a", 2), ("b", 3)]);
}

/// An answer may hold the sizes given and the 32 an extension can add: no
/// more.
#[test]
fn an_answer_keeps_at_most_the_core_sizes_and_the_added_ones() {
    use hyscribe_phpser::Key;
    let entry = |n: i64| {
        Value::Array(vec![
            (Key::String(b"width".to_vec()), Value::Int(n)),
            (Key::String(b"height".to_vec()), Value::Int(n)),
        ])
    };
    let many: Vec<(Key, Value)> = (1..=60)
        .map(|n| (Key::String(format!("s{n}").into_bytes()), entry(n)))
        .collect();
    let (got, _) = hyscribe_testkit::hooks::recorded(
        &[("intermediate_image_sizes_advanced", Value::Array(many))],
        || NoHooks.intermediate_image_sizes_advanced(Vec::new(), &Value::Null, 9),
    );
    assert_eq!(got.len(), 6 + 32);
}
