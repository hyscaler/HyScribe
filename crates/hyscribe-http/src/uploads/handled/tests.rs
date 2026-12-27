// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use hyscribe_testkit::hooks::recorded;

fn upload() -> Handled {
    Handled {
        file: "2026/05/a.jpg".into(),
        url: b"http://x.test/2026/05/a.jpg".to_vec(),
        mime: "image/jpeg".into(),
        name: b"a.jpg".to_vec(),
        bytes: Bytes::from_static(b"0123456789"),
    }
}

/// The array PHP gives, and an answer read for its error and for a new name
/// in the file's own folder only.
#[test]
fn an_answer_is_read_for_an_error_and_a_name() {
    let text = |text: &str| Value::String(text.into());
    let array = |pairs: &[(&str, Value)]| {
        let pairs = pairs.iter();
        Value::Array(
            pairs
                .map(|(key, value)| (Key::String((*key).into()), value.clone()))
                .collect(),
        )
    };
    let (none, fired) = recorded(&[], || filtered(&upload(), b"/up", "upload"));
    assert_eq!(none, Answer::default());
    let given = array(&[
        ("file", text("/up/2026/05/a.jpg")),
        ("url", text("http://x.test/2026/05/a.jpg")),
        ("type", text("image/jpeg")),
    ]);
    let expected = ("wp_handle_upload", given, vec![text("upload")]);
    assert_eq!(fired.len(), 1);
    let (hook, value, args) = &fired[0];
    assert_eq!(
        (hook.as_ref(), value, args),
        (expected.0, &expected.1, &expected.2)
    );
    // No dispatcher on the thread.
    assert_eq!(filtered(&upload(), b"/up", "upload"), Answer::default());
    let answer = |answer: Value| {
        recorded(&[("wp_handle_upload", answer)], || {
            filtered(&upload(), b"/up", "upload")
        })
        .0
    };
    let named = |file: &str| answer(array(&[("file", text(file))])).name;
    assert_eq!(named("/up/2026/05/b.jpg").as_deref(), Some("b.jpg"));
    for file in [
        "/up/2026/05/a.jpg",
        "/up/2026/06/b.jpg",
        "/up/2026/05/x/b.jpg",
        "b.jpg",
        "/etc/passwd",
    ] {
        assert_eq!(named(file), None, "{file}");
    }
    let refused = answer(array(&[("error", text("Infected."))]));
    assert_eq!(refused.error.as_deref(), Some("Infected."));
    for nothing in [
        array(&[("error", text(""))]),
        array(&[
            ("error", Value::Bool(false)),
            ("url", text("http://y.test/")),
        ]),
        array(&[("type", text("text/html"))]),
        Value::Null,
        text("x"),
    ] {
        assert_eq!(answer(nothing.clone()), Answer::default(), "{nothing:?}");
    }
}

/// The bytes are read in parts while the filter runs, and by no one after.
#[test]
fn the_contents_are_read_while_the_filter_runs() {
    assert_eq!(contents(0, 4), None);
    let outer = Bytes::from_static(b"0123456789");
    let read = over(&outer, || {
        let inner = over(&Bytes::from_static(b"ab"), || contents(0, 4));
        assert_eq!(inner.as_deref(), Some(&b"ab"[..]));
        let parts = [
            (0, 4),
            (8, 4),
            (10, 4),
            (u64::MAX, 4),
            (3, 0),
            (1, usize::MAX),
        ];
        parts.map(|(offset, limit)| contents(offset, limit).unwrap())
    });
    let expected: [&[u8]; 6] = [b"0123", b"89", b"", b"", b"", b"123456789"];
    assert_eq!(read.each_ref().map(Vec::as_slice), expected);
    assert_eq!(contents(0, 4), None);
}

/// A file a filter did not run to its end on is refused, with a filter's own
/// error where one set it.
#[test]
fn an_upload_that_was_not_checked_is_refused() {
    let refused = |answer: Option<Value>| {
        let checks = hyscribe_testkit::hooks::unrun(&["wp_handle_upload"], answer);
        let filter = || filtered(&upload(), b"/up", "upload");
        hyscribe_model::hooks::scoped(&checks, filter).error
    };
    assert_eq!(refused(None).as_deref(), Some(NOT_CHECKED));
    let own = Value::Array(vec![(
        Key::String("error".into()),
        Value::String("No.".into()),
    )]);
    assert_eq!(refused(Some(own)).as_deref(), Some("No."));
}
