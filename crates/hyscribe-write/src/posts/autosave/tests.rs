// SPDX-License-Identifier: AGPL-3.0-or-later

//! Autosaves past what the REST goldens send (`reference/rest/autosaves.list`):
//! every form of a post lock, and an autosave that copies its post's
//! footnotes.

use hyscribe_phpser::Value;

use super::*;
use crate::Error;
use crate::options::add_metadata;
use crate::posts::{Context, wp_insert_post};
use crate::tests::{admin, rolled_back};

fn text(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

/// The time the lock tests run at, fixed so no second passes between.
const NOW: i64 = 1_800_000_000;

/// A context for user 2, who does not exist, so the fixture's
/// administrator can hold a lock against them.
fn other() -> Context {
    Context {
        user: 2,
        now: NOW,
        ..admin()
    }
}

/// What user 2's autosave of their own draft writes with the `_edit_lock`
/// `lock` and the `_edit_last` `last`: whether the draft itself.
async fn in_place(lock: Option<String>, last: Option<&str>) -> Result<bool> {
    let mut found = Err(Error::Refused("not run"));
    rolled_back(async |w| {
        found = async {
            let ctx = other();
            let draft = PostArgs {
                title: b"Draft".to_vec(),
                status: "draft".into(),
                author: Some(2),
                ..PostArgs::default()
            };
            let id = wp_insert_post(w, &ctx, draft).await?;
            for (key, value) in [("_edit_lock", lock.as_deref()), ("_edit_last", last)] {
                if let Some(value) = value {
                    add_metadata(w, Meta::Post, id, key, &text(value), false).await?;
                }
            }
            let fields = Revisioned {
                title: Some(b"Changed".to_vec()),
                ..Revisioned::default()
            };
            let change = |args: &mut PostArgs| fields.set(args);
            let written = wp_create_post_autosave(w, &ctx, id, &fields, &change, None).await?;
            Ok(written == id)
        }
        .await;
    })
    .await;
    found
}

/// `wp_check_post_lock()`: only another existing user's lock taken within
/// 150 seconds holds, the user from `_edit_last` when the lock names none;
/// PHP compares a nonnumeric time as text against the cutoff.
#[tokio::test]
async fn locks_are_checked_as_php_checks_them() {
    let now = NOW;
    let lock = |time: i64, user: &str| Some(format!("{time}:{user}"));
    assert!(in_place(None, None).await.unwrap());
    assert!(in_place(Some(String::new()), None).await.unwrap());
    assert!(!in_place(lock(now, "1"), None).await.unwrap());
    assert!(!in_place(lock(now - 149, "1"), None).await.unwrap());
    assert!(in_place(lock(now - 150, "1"), None).await.unwrap());
    assert!(in_place(lock(now, "2"), None).await.unwrap());
    assert!(in_place(lock(now, "3"), None).await.unwrap());
    assert!(in_place(lock(now, "x"), None).await.unwrap());
    assert!(in_place(lock(now, "0"), None).await.unwrap());
    assert!(in_place(Some("0:1".into()), None).await.unwrap());
    assert!(!in_place(Some(now.to_string()), Some("1")).await.unwrap());
    assert!(in_place(Some(now.to_string()), None).await.unwrap());
    assert!(!in_place(Some("soon:1".into()), None).await.unwrap());
    assert!(in_place(Some("!soon:1".into()), None).await.unwrap());
    assert!(!in_place(Some("1.8e9:1extra:2".into()), None).await.unwrap());
    assert!(in_place(Some(":1".into()), None).await.unwrap());
    assert!(in_place(lock(now, ""), Some("1")).await.unwrap());
    assert!(in_place(Some("0".into()), Some("1")).await.unwrap());
}

/// `wp_check_post_lock_window` changes how long a lock holds, for the
/// heartbeat and the autosaves as for the screens.
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_changes_how_long_a_lock_holds() {
    use hyscribe_model::hooks::within;
    let hook = "wp_check_post_lock_window";
    let held = async |age: i64, window: Value| {
        let answers = hyscribe_testkit::hooks::Recorder::new(&[(hook, window)], &[]);
        let lock = Some(format!("{}:1", NOW - age));
        let own = within(Some(answers.clone()), in_place(lock, None)).await;
        let fired = answers.fired();
        let asked = fired.iter().find(|call| call.0 == hook).unwrap();
        assert_eq!((&asked.1, asked.2.len()), (&Value::Int(150), 0));
        !own.unwrap()
    };
    assert!(held(299, Value::Int(300)).await);
    assert!(!held(300, Value::Int(300)).await);
    assert!(!held(20, text("20")).await);
}

/// Another user's autosave of a published post: a new revision with the
/// post's footnotes, left as it is while nothing changes, then updated.
#[tokio::test]
async fn autosaves_are_one_per_user() {
    rolled_back(async |w| {
        let ctx = other();
        let post = PostArgs {
            title: b"Published".to_vec(),
            content: b"First words".to_vec(),
            status: "publish".into(),
            author: Some(1),
            ..PostArgs::default()
        };
        let id = wp_insert_post(w, &admin(), post).await.unwrap();
        // A revision of the post, which is no one's autosave.
        let edited = |args: &mut PostArgs| args.content = b"Words".to_vec();
        crate::posts::wp_update_post(w, &admin(), id, &edited)
            .await
            .unwrap();
        // The administrator's own autosave, which is not user 2's.
        let theirs = Revisioned {
            title: Some(b"Theirs".to_vec()),
            ..Revisioned::default()
        };
        let change = |args: &mut PostArgs| theirs.set(args);
        let theirs = wp_create_post_autosave(w, &admin(), id, &theirs, &change, None).await;
        let theirs = theirs.unwrap();
        let notes = text(r#"[{"content":"A note","id":"1"}]"#);
        add_metadata(w, Meta::Post, id, "footnotes", &notes, false)
            .await
            .unwrap();
        let mut save = async |title: &str, content: Option<&str>| {
            let fields = Revisioned {
                title: Some(title.as_bytes().to_vec()),
                content: content.map(|content| content.as_bytes().to_vec()),
                excerpt: None,
            };
            let change = |args: &mut PostArgs| fields.set(args);
            wp_create_post_autosave(w, &ctx, id, &fields, &change, None)
                .await
                .unwrap()
        };
        let autosave = save("Published", Some("Words")).await;
        assert!(autosave != id && autosave != theirs);
        assert_eq!(save("Published", Some("  Words ")).await, autosave);
        assert_eq!(save("Published", None).await, autosave);
        assert_eq!(save("Renamed", None).await, autosave);
        let saved = w.post(autosave).await.unwrap().unwrap();
        assert_eq!(
            (saved.title, saved.content, saved.name, saved.author),
            (
                b"Renamed".to_vec(),
                b"Words".to_vec(),
                format!("{id}-autosave-v1").into_bytes(),
                2
            )
        );
        let copied = get_metadata(w, Meta::Post, autosave, "footnotes").await;
        // As the filter of a user without `unfiltered_html` writes them.
        let filtered = text(r#"[{"id":"1","content":"A note"}]"#);
        assert_eq!(copied.unwrap(), vec![filtered]);
    })
    .await;
}

/// NULL footnotes are copied as they are for a user who may post unfiltered
/// HTML, and as an empty text for any other.
#[tokio::test]
async fn null_footnotes_are_copied_by_who_saves() {
    rolled_back(async |w| {
        let post = PostArgs {
            title: b"Published".to_vec(),
            status: "publish".into(),
            ..PostArgs::default()
        };
        let id = wp_insert_post(w, &admin(), post).await.unwrap();
        for (unfiltered_html, copy) in [(true, Value::Null), (false, text(""))] {
            let ctx = Context {
                unfiltered_html,
                ..admin()
            };
            crate::posts::hooks::copy_footnotes(w, &ctx, vec![Value::Null], id)
                .await
                .unwrap();
            let kept = get_metadata(w, Meta::Post, id, "footnotes").await.unwrap();
            assert_eq!(kept.last(), Some(&copy));
        }
    })
    .await;
}

/// A statement that fails stops the autosave there, whichever it is: of a
/// post whose footnotes the new autosave copies, then that autosave
/// updated, of a draft whose lock names its user in `_edit_last`, and of
/// the user's own draft.
#[tokio::test]
async fn a_failed_statement_stops_the_autosave() {
    let mut budget = 0;
    loop {
        let mut done = false;
        rolled_back(async |w| {
            let ctx = other();
            let post = |author: u64, status: &str| PostArgs {
                title: b"Post".to_vec(),
                content: b"Words".to_vec(),
                status: status.into(),
                author: Some(author),
                ..PostArgs::default()
            };
            let published = wp_insert_post(w, &admin(), post(1, "publish"))
                .await
                .unwrap();
            let draft = wp_insert_post(w, &ctx, post(2, "draft")).await.unwrap();
            let own = wp_insert_post(w, &ctx, post(2, "draft")).await.unwrap();
            let notes = text("[]");
            for (id, key, value) in [
                (published, "footnotes", notes),
                (draft, "_edit_lock", text(&NOW.to_string())),
                (draft, "_edit_last", text("1")),
            ] {
                add_metadata(w, Meta::Post, id, key, &value, false)
                    .await
                    .unwrap();
            }
            let titled = |title: &str| Revisioned {
                title: Some(title.as_bytes().to_vec()),
                ..Revisioned::default()
            };
            w.fail_after(budget);
            let mut saved = Vec::new();
            // A new autosave, the same updated, a locked draft's, and the
            // user's own draft.
            for (id, title) in [
                (published, "Changed"),
                (published, "Again"),
                (draft, "Changed"),
                (own, "Changed"),
            ] {
                let fields = titled(title);
                let change = |args: &mut PostArgs| fields.set(args);
                saved.push(wp_create_post_autosave(w, &ctx, id, &fields, &change, None).await);
            }
            done = saved.iter().all(Result::is_ok);
            if !done {
                assert!(saved.iter().any(|saved| matches!(saved, Err(Error::Db(_)))));
            }
        })
        .await;
        if done {
            break;
        }
        budget += 1;
    }
    assert!(budget > 10);
}

/// The classic editor's autosave is written over the user's own, which goes
/// once its fields are the post's; the first is written whatever they are,
/// and a quote always differs, as PHP compares it slashed.
#[tokio::test]
async fn the_classic_editor_s_autosave_goes_when_it_equals_its_post() {
    rolled_back(async |w| {
        let post = PostArgs {
            title: b"It's".to_vec(),
            content: b"Words".to_vec(),
            status: "publish".into(),
            author: Some(1),
            ..PostArgs::default()
        };
        let id = wp_insert_post(w, &admin(), post).await.unwrap();
        let mut save = async |title: Option<&str>, content: &str| {
            let fields = Revisioned {
                title: title.map(|title| title.as_bytes().to_vec()),
                content: Some(content.as_bytes().to_vec()),
                excerpt: None,
            };
            wp_create_editor_autosave(w, &admin(), id, &fields)
                .await
                .unwrap()
        };
        let first = save(None, "Words").await.unwrap();
        assert!(first > id);
        assert_eq!(save(None, "Other").await, Some(first));
        assert_eq!(save(Some("It's"), "Words").await, Some(first));
        assert_eq!(save(None, "Words").await, None);
        assert!(w.post(first).await.unwrap().is_none());
    })
    .await;
}
