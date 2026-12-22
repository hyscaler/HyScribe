// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::Arc;

use super::*;
use crate::Grants;
use crate::host::Phase;
use crate::value::Kind;

/// A store in `init` of an extension with `grants`.
fn store(grants: Grants) -> wasmtime::Store<State> {
    let engine = wasmtime::Engine::default();
    let (grants, slug) = (Arc::new(grants), Arc::from("ext"));
    let clock = crate::clock::machine();
    State::store(&engine, (&grants, &slug), Phase::Init, 1 << 20, &clock)
}

fn invalid<T>(why: &str) -> Result<T, SdkError> {
    Err(SdkError::Invalid(why.into()))
}

/// The calls check their grant, then the files' and the fields, before
/// they reach the site, which `init` has none of.
#[test]
fn edits_are_checked_before_the_site() {
    let own = |file: &str| (Kind::Text, 0, 0.0, file.to_string());
    let seventh = || (Kind::Int, 7, 0.0, String::new());
    let without = store(Grants {
        upload_files: ["a.png".to_string()].into(),
        ..Grants::default()
    });
    let state = without.data();
    let no: SdkError = denied("editing images is not in the manifest".into());
    let saved = save(state, (seventh(), vec![], "a.png".into()));
    assert_eq!(saved, Err(no));
    let no: SdkError = denied("editing images is not in the manifest".into());
    let attached = (own("a.png"), vec![], "{}".into(), None);
    assert_eq!(save_attachment(state, attached), Err(no));
    let with = store(Grants {
        images: true,
        upload_files: ["a.png".to_string()].into(),
        ..Grants::default()
    });
    let state = with.data();
    let why = |file: &str| format!("{file} is not a file the manifest's [uploads] grants");
    let saved = save(state, (seventh(), vec![], "b.png".into()));
    assert_eq!(saved, Err(denied(why("b.png"))));
    let saved = save(state, (own("../c.png"), vec![], "a.png".into()));
    assert_eq!(saved, Err(denied(why("../c.png"))));
    let guid = (own("a.png"), vec![], r#"{"guid":"x"}"#.into(), None);
    assert_eq!(save_attachment(state, guid), invalid("guid is not served"));
    let unlive = |answer: SdkError| assert!(matches!(answer, SdkError::Failed(_)), "{answer:?}");
    unlive(save(state, (own("a.png"), vec![], "a.png".into())).unwrap_err());
    let fields =
        r#"{"post_title":"t","post_content":"","post_excerpt":"","post_status":"inherit"}"#;
    unlive(save_attachment(state, (own("a.png"), vec![], fields.into(), None)).unwrap_err());
    // None of these was taken for a write.
    assert!(!state.wrote.load(std::sync::atomic::Ordering::Relaxed));
}

/// A call makes at most 32 steps, a request's calls 16 of them and 64 steps
/// in all, and none is made once their time is spent.
#[test]
fn a_request_s_edits_are_bounded() {
    let full = || Err(failed("the request edits no more images".into()));
    let mut used = Used::default();
    assert_eq!(used.take(33), invalid("an edit makes at most 32 steps"));
    assert_eq!(used.take(32), Ok(TIME));
    used.time = Duration::from_secs(19);
    assert_eq!(used.take(31), Ok(Duration::from_secs(1)));
    assert_eq!(used.take(2), full());
    assert_eq!(used.take(1), Ok(Duration::from_secs(1)));
    assert_eq!(used.take(1), full());
    assert_eq!((used.calls, used.steps), (3, 64));
    let mut used = Used::default();
    for _ in 0..16 {
        assert_eq!(used.take(0), Ok(TIME));
    }
    assert_eq!(used.take(0), full());
    let mut used = Used {
        time: TIME,
        ..Used::default()
    };
    assert_eq!(used.take(0), full());
}

/// What the site answers crosses as the interface says, and a step's crop
/// that does not decode is refused.
#[test]
fn the_site_s_answers_cross() {
    let why = || "why".to_string();
    assert_eq!(answered(Ok(Value::Int(1))), Ok(Ok(Value::Int(1))));
    assert_eq!(answered(Err(Unedited::Error(why()))), Ok(Err(why())));
    assert_eq!(answered(Err(Unedited::Hidden(why()))), Err(denied(why())));
    assert_eq!(answered(Err(Unedited::Invalid(why()))), invalid("why"));
    assert_eq!(answered(Err(Unedited::Failed(why()))), Err(failed(why())));
    assert_eq!(json(&Value::Int(9)), Ok("9".into()));
    let cut = Value::String(vec![0xff]);
    assert_eq!(
        json(&cut),
        Err(failed("not UTF-8, which cannot cross".into()))
    );
}

/// A call's arguments are read as PHP reads them, one left out `null`, and
/// a picture is an ID or a file, nothing else.
#[test]
fn arguments_are_read_as_php_reads_them() {
    let int = |n: i64| (Kind::Int, n, 0.0, String::new());
    let words = |text: &str| (Kind::Text, 0, 0.0, text.to_string());
    let json = |text: &str| (Kind::Json, 0, 0.0, text.to_string());
    let list = Value::Array(vec![(hyscribe_phpser::Key::Int(0), Value::Int(1))]);
    let cases = [
        (
            (Call::Resize, vec![int(300), words("20"), json("[1]")]),
            Step::Resize {
                width: 300,
                height: 20,
                crop: list,
            },
        ),
        (
            (Call::Resize, vec![int(-4), int(i64::MAX)]),
            Step::Resize {
                width: 0,
                height: i32::MAX.unsigned_abs(),
                crop: Value::Null,
            },
        ),
        (
            (Call::Crop, [-1, i64::MIN, 3, 4, 5, -6].map(int).into()),
            Step::Crop {
                from: (-1, i32::MIN),
                size: (3, 4),
                to: (5, 0),
            },
        ),
        ((Call::Rotate, vec![words("7.5")]), Step::Rotate(7.5)),
        (
            (Call::Flip, vec![int(1), words("0")]),
            Step::Flip(true, false),
        ),
        ((Call::Flip, vec![int(0), int(1)]), Step::Flip(false, true)),
        ((Call::SetQuality, vec![int(60)]), Step::Quality(60)),
        ((Call::MaybeExifRotate, vec![]), Step::ExifRotate),
    ];
    for (asked, expected) in cases {
        assert_eq!(step(asked), Ok(expected));
    }
    let undecodable = "a value that does not decode";
    assert_eq!(step((Call::Rotate, vec![json("{")])), invalid(undecodable));
    let without = store(Grants::default());
    let state = without.data();
    assert_eq!(picture(state, int(7)), Ok(ImageSource::Attachment(7)));
    let why = "a.png is not a file the manifest's [uploads] grants";
    assert_eq!(picture(state, words("a.png")), Err(denied(why.into())));
    assert_eq!(picture(state, json("{")), invalid(undecodable));
    let other = "a picture is an attachment's ID or a file";
    assert_eq!(picture(state, json("[7]")), invalid(other));
    // A picture and a step that do not decode, before the site is asked.
    let with = store(Grants {
        images: true,
        upload_files: ["a.png".to_string()].into(),
        ..Grants::default()
    });
    let steps = vec![(Call::Rotate, vec![json("{")])];
    let saved = save(with.data(), (int(7), steps, "a.png".into()));
    assert_eq!(saved, invalid(undecodable));
    let saved = save(with.data(), (json("{"), vec![], "a.png".into()));
    assert_eq!(saved, invalid(undecodable));
}
