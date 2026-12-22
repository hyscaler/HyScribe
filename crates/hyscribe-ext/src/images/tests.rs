// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::Arc;

use super::*;
use crate::Grants;
use crate::host::Phase;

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
    let own = |file: &str| Source::File(file.into());
    let without = store(Grants {
        upload_files: ["a.png".to_string()].into(),
        ..Grants::default()
    });
    let state = without.data();
    let no: SdkError = denied("editing images is not in the manifest".into());
    let saved = save(state, (Source::Attachment(1), vec![], "a.png".into()));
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
    let saved = save(state, (Source::Attachment(1), vec![], "b.png".into()));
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
    let crop = |text: &str| (crate::value::Kind::Json, 0, 0.0, text.to_string());
    assert!(step(Asked::Resize((1, 2, crop("{")))).is_err());
}
