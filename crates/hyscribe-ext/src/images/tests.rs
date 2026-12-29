// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;
use crate::clock::Clock;
use crate::host::{Host, Phase, begin};
use crate::limits::bounded;
use crate::long_calls;
use crate::tests::TestSite;
use crate::value::Kind;
use crate::{Extensions, Grants, Request, Superglobals};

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
/// in all, and none is made once their time or a longer call's time is spent.
#[test]
fn a_request_s_edits_are_bounded() {
    let full = || Err(failed("the request edits no more images".into()));
    let mut used = Used::default();
    assert_eq!(
        used.take(33, None),
        invalid("an edit makes at most 32 steps")
    );
    assert_eq!(used.take(32, None), Ok(TIME));
    used.time = Duration::from_secs(19);
    assert_eq!(used.take(31, None), Ok(Duration::from_secs(1)));
    assert_eq!(used.take(2, None), full());
    assert_eq!(used.take(1, None), Ok(Duration::from_secs(1)));
    assert_eq!(used.take(1, None), full());
    assert_eq!((used.calls, used.steps), (3, 64));
    let mut used = Used::default();
    let half = Duration::from_millis(500);
    assert_eq!(used.take(0, Some(half)), Ok(half));
    used.time = Duration::from_secs(19);
    let two = Duration::from_secs(2);
    let one = Duration::from_secs(1);
    assert_eq!(used.take(0, Some(two)), Ok(one));
    assert_eq!(used.take(1, Some(Duration::ZERO)), full());
    assert_eq!((used.calls, used.steps), (2, 0));
    let mut used = Used::default();
    for _ in 0..16 {
        assert_eq!(used.take(0, None), Ok(TIME));
    }
    assert_eq!(used.take(0, None), full());
    let mut used = Used {
        time: TIME,
        ..Used::default()
    };
    assert_eq!(used.take(0, None), full());
}

/// In a longer call `images::save` and `images::save_attachment` pass the
/// smaller of their 20 second limit and the call's remaining time, and refuse
/// with their own out of time error when none is left.
#[test]
fn edits_in_a_longer_call_take_the_time_left() {
    #[derive(Default)]
    struct Manual(AtomicU64);
    impl Clock for Manual {
        fn wall(&self) -> Duration {
            Duration::from_millis(self.0.load(Ordering::Relaxed))
        }
        fn ran(&self) -> Duration {
            self.wall()
        }
    }

    let host = Host::new().unwrap();
    let clock = Arc::new(Manual::default());
    let site = TestSite::new();
    let extensions = Arc::new(Extensions::new(Vec::new()));
    let request = Request::new(&host, &extensions, site.clone());
    let grants = Arc::new(Grants {
        images: true,
        upload_files: ["a.png".to_string()].into(),
        ..Grants::default()
    });
    let slug: Arc<str> = Arc::from("ext");
    let dyn_clock: Arc<dyn Clock> = clock.clone();
    let info = (&grants, &slug);
    let mut store = State::store(&host.engine, info, Phase::Init, 1 << 20, &dyn_clock);
    store.data_mut().phase = Phase::Live {
        site: site.clone(),
        shared: Arc::downgrade(&request.0),
        me: 0,
    };
    begin(&mut store, bounded(Duration::from_millis(500)));

    let own = |file: &str| (Kind::Text, 0, 0.0, file.to_string());
    let file = || (own("a.png"), vec![], "a.png".into());
    let attach = || (own("a.png"), vec![], "{}".into(), None);
    // Ordinary call keeps the 20 second image limit.
    assert!(save(store.data(), file()).is_ok());
    assert_eq!(*site.image_times.lock().unwrap(), [TIME]);
    site.image_times.lock().unwrap().clear();

    // Longer call takes the smaller of 20 s and the call's time left.
    let sent = Superglobals {
        server: vec![("REMOTE_ADDR".into(), b"192.0.2.1".to_vec())],
        ..Superglobals::default()
    };
    store.data_mut().long_call = long_calls::Call::new(&host.long_calls, &sent);
    assert_eq!(store.data_mut().deadline(true).unwrap(), 2000);
    store.data_mut().meter.host_entered();
    clock.0.store(1200, Ordering::Relaxed);
    assert!(save(store.data(), file()).is_ok());
    assert!(save_attachment(store.data(), attach()).is_ok());
    let expected = [Duration::from_millis(800); 2];
    assert_eq!(*site.image_times.lock().unwrap(), expected);
    site.image_times.lock().unwrap().clear();

    // With no time left in the longer call, both refuse with their own error
    // and never reach the site.
    store.data().wrote.store(false, Ordering::Relaxed);
    clock.0.store(2000, Ordering::Relaxed);
    let full = failed("the request edits no more images".into());
    assert_eq!(save(store.data(), file()), Err(full.clone()));
    assert_eq!(save_attachment(store.data(), attach()), Err(full));
    assert!(site.image_times.lock().unwrap().is_empty());
    assert!(!store.data().wrote.load(Ordering::Relaxed));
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
