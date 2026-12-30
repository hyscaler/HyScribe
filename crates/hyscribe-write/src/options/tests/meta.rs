// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

#[tokio::test]
async fn adds_meta() {
    check(
        "meta-add",
        async |_| (),
        async |write, ()| {
            let mut add = async |meta, object, key, value: Value, unique| {
                add_metadata(write, meta, object, key, &value, unique)
                    .await
                    .unwrap()
            };
            assert!(
                add(Meta::Post, 1, "oracle_key", text("one"), false)
                    .await
                    .is_some()
            );
            assert!(
                add(Meta::Post, 1, "oracle_key", text("two"), false)
                    .await
                    .is_some()
            );
            assert!(
                add(Meta::Post, 1, "oracle_unique", text("u"), true)
                    .await
                    .is_some()
            );
            assert!(
                add(Meta::Post, 1, "oracle_unique", text("u2"), true)
                    .await
                    .is_none()
            );
            let value = entries(&[("a", text("b\\c"))]);
            assert!(
                add(Meta::Comment, 1, "oracle_list", value, false)
                    .await
                    .is_some()
            );
            assert!(
                add(Meta::Term, 1, "oracle_slash", text("a\\b"), false)
                    .await
                    .is_some()
            );
            assert!(
                add(Meta::User, 1, "oracle_int", Value::Int(5), false)
                    .await
                    .is_some()
            );
            let key = "oracle_\\key";
            assert!(
                add(Meta::User, 1, key, Value::Bool(false), false)
                    .await
                    .is_some()
            );
            assert!(
                add(Meta::Post, 0, "oracle_key", text("none"), false)
                    .await
                    .is_none()
            );
            assert!(add(Meta::Post, 1, "", text("none"), false).await.is_none());
            assert!(add(Meta::Post, 1, "0", text("none"), false).await.is_none());
        },
    )
    .await;
}

#[tokio::test]
async fn updates_meta() {
    let setup = async |write: &mut Write<'_>| {
        for (key, value) in [
            ("oracle_one", text("one")),
            ("oracle_two", text("a")),
            ("oracle_two", text("b")),
            ("oracle_both", text("a")),
            ("oracle_both", text("b")),
            ("oracle_list", list(&[Value::Int(1)])),
        ] {
            add_metadata(write, Meta::Post, 1, key, &value, false)
                .await
                .unwrap();
        }
        write
            .add_meta(Meta::Post, 1, "oracle_str", Some(b"s:3:\"abc\";"))
            .await
            .unwrap();
        write
            .add_meta(Meta::Post, 1, "oracle_num", Some(b"5"))
            .await
            .unwrap();
    };
    check("meta-update", setup, async |write, ()| {
        let mut update = async |meta, object, key, value: Value, previous: Value| {
            update_metadata(write, meta, object, key, &value, &previous)
                .await
                .unwrap()
        };
        let none = Value::Null;
        assert!(!update(Meta::Post, 1, "oracle_one", text("one"), none.clone()).await);
        let value = list(&[Value::Int(1)]);
        assert!(!update(Meta::Post, 1, "oracle_list", value, none.clone()).await);
        assert!(!update(Meta::Post, 1, "oracle_str", text("abc"), none.clone()).await);
        // Not the same value to PHP, the same bytes to the database.
        assert!(!update(Meta::Post, 1, "oracle_num", Value::Int(5), none.clone()).await);
        assert!(update(Meta::Post, 1, "oracle_two", text("c"), text("b")).await);
        assert!(!update(Meta::Post, 1, "oracle_two", text("d"), text("none")).await);
        assert!(update(Meta::Post, 1, "oracle_both", text("z"), none.clone()).await);
        assert!(update(Meta::Post, 1, "oracle_new", text("n"), none.clone()).await);
        let value = list(&[Value::Int(1), Value::Int(2)]);
        assert!(update(Meta::User, 1, "oracle_list", value, none.clone()).await);
        assert!(update(Meta::Term, 1, "oracle_new", text("n"), text("ignored")).await);
        assert!(!update(Meta::Post, 0, "oracle_one", text("none"), none.clone()).await);
        assert!(!update(Meta::Post, 1, "", text("none"), none).await);
    })
    .await;
}

#[tokio::test]
async fn stores_null_as_null() {
    let setup = async |write: &mut Write<'_>| {
        add_metadata(write, Meta::Post, 1, "oracle_was", &text("x"), false)
            .await
            .unwrap();
    };
    check("meta-null", setup, async |write, ()| {
        let none = Value::Null;
        assert!(
            add_metadata(write, Meta::Post, 1, "oracle_null", &none, false)
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            add_metadata(write, Meta::User, 1, "oracle_null", &none, false)
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            update_metadata(write, Meta::Post, 1, "oracle_was", &none, &none)
                .await
                .unwrap()
        );
        assert!(
            !update_metadata(write, Meta::Post, 1, "oracle_null", &none, &none)
                .await
                .unwrap()
        );
    })
    .await;
}

/// What the meta functions answer over rows whose value is NULL, kept as PHP
/// keeps it in a row of its own, and the rows they leave.
#[tokio::test]
async fn meta_functions_take_null_rows_as_php() {
    let setup = async |write: &mut Write<'_>| {
        let keys = ["to_x", "to_empty", "from", "gone", "kept", "every", "read"];
        let nulls = keys.map(|key| (1, key, Value::Null));
        let set = ["from", "read"].map(|key| (1, key, text("v")));
        let other = [(2, "every", text("v"))];
        for (post, key, value) in nulls.into_iter().chain(set).chain(other) {
            let key = format!("oracle_{key}");
            add_metadata(write, Meta::Post, post, &key, &value, false)
                .await
                .unwrap();
        }
    };
    check("meta-null-rows", setup, async |write, ()| {
        let (none, w, v) = (Value::Null, text("w"), text("v"));
        let single = write.meta_value(Meta::Post, 1, "oracle_read").await;
        let single = Value::String(single.unwrap().unwrap_or_default());
        let all = get_metadata(write, Meta::Post, 1, "oracle_read").await;
        let all = all.unwrap();
        let mut said = vec![single, list(&all), Value::Bool(!all.is_empty())];
        for (key, value, previous) in [
            ("to_x", text("x"), &none),
            ("to_empty", text(""), &none),
            ("from", w.clone(), &v),
            ("kept", w.clone(), &v),
        ] {
            let key = format!("oracle_{key}");
            let done = update_metadata(write, Meta::Post, 1, &key, &value, previous).await;
            said.push(Value::Bool(done.unwrap()));
        }
        let added = add_metadata(write, Meta::Post, 1, "oracle_kept", &w, true).await;
        said.push(Value::Bool(added.unwrap().is_some()));
        for (post, key, value, every) in [
            (1, "oracle_kept", &w, false),
            (1, "oracle_gone", &text(""), false),
            (0, "oracle_every", &none, true),
        ] {
            let done = delete_metadata(write, Meta::Post, post, key, value, every).await;
            said.push(Value::Bool(done.unwrap()));
        }
        add_metadata(write, Meta::Post, 1, "oracle_said", &list(&said), false)
            .await
            .unwrap();
    })
    .await;
}

#[tokio::test]
async fn deletes_meta() {
    let setup = async |write: &mut Write<'_>| {
        for (object, key, value) in [
            (1, "oracle_del", text("a")),
            (1, "oracle_del", text("b")),
            (1, "oracle_del", text("c")),
            (1, "oracle_all", text("x")),
            (2, "oracle_all", text("x")),
            (3, "oracle_all", text("y")),
            (1, "oracle_every", text("z")),
            (2, "oracle_every", text("z")),
            (1, "oracle_list", list(&[Value::Int(1)])),
            (2, "oracle_zero", text("0")),
        ] {
            add_metadata(write, Meta::Post, object, key, &value, false)
                .await
                .unwrap();
        }
    };
    check("meta-delete", setup, async |write, ()| {
        let mut delete = async |object, key, value: Value, all| {
            delete_metadata(write, Meta::Post, object, key, &value, all)
                .await
                .unwrap()
        };
        assert!(delete(1, "oracle_del", text("a"), false).await);
        assert!(delete(0, "oracle_all", text("x"), true).await);
        assert!(delete(0, "oracle_every", text(""), true).await);
        assert!(delete(1, "oracle_list", list(&[Value::Int(1)]), false).await);
        assert!(delete(2, "oracle_zero", Value::Int(0), false).await);
        assert!(!delete(1, "oracle_del", text("none"), false).await);
        assert!(delete(1, "oracle_del", Value::Null, false).await);
        assert!(!delete(0, "oracle_del", Value::Null, false).await);
        assert!(!delete(1, "", Value::Null, false).await);
    })
    .await;
}

#[tokio::test]
async fn meta_values_are_unslashed_as_php_unslashes_them() {
    let private = (Key::String(b"\0C\0secret".to_vec()), text("a\\'b"));
    let object = |name| Value::Object {
        class: b"C".to_vec(),
        properties: vec![(Key::String(b"name".to_vec()), name), private.clone()],
    };
    let unslashed = crate::options::meta::unslash(&object(text("a\\'b")));
    assert_eq!(unslashed, object(text("a'b")));
    assert_eq!(crate::options::meta::unslash(&Value::Int(3)), Value::Int(3));
}

#[tokio::test]
async fn meta_functions_return_each_database_error() {
    let setup = async |write: &mut Write<'_>| {
        add_metadata(write, Meta::Post, 1, "oracle_one", &text("one"), false)
            .await
            .unwrap();
    };
    fails_at_each_step(setup, async |write, ()| {
        let none = Value::Null;
        add_metadata(write, Meta::Post, 1, "oracle_one", &text("two"), true).await?;
        update_metadata(write, Meta::Post, 1, "oracle_one", &text("one"), &none).await?;
        update_metadata(write, Meta::Post, 1, "oracle_new", &text("n"), &none).await?;
        update_metadata(write, Meta::Post, 1, "oracle_new", &text("m"), &none).await?;
        update_metadata(write, Meta::Post, 1, "oracle_new", &text("o"), &text("m")).await?;
        delete_metadata(write, Meta::Post, 1, "oracle_one", &text("one"), false).await?;
        delete_metadata(write, Meta::Post, 0, "oracle_new", &text("o"), true).await?;
        delete_metadata(write, Meta::Post, 0, "oracle_new", &none, true).await?;
        delete_metadata(write, Meta::Post, 1, "oracle_new", &none, false).await?;
        let row = write.add_meta(Meta::Post, 1, "oracle_mid", None).await?;
        update_metadata_by_mid(write, Meta::Post, row, "oracle_mid", none).await?;
        delete_metadata_by_mid(write, Meta::Post, row).await?;
        Ok(())
    })
    .await;
}

/// A row changed by its own ID takes its key and value as given, slashes and
/// all, and one that is not there is not deleted.
#[tokio::test]
async fn a_row_changes_by_its_own_id() {
    rolled_back(async |write| {
        let (meta, key) = (Meta::Post, "oracle_mid");
        let row = write.add_meta(meta, 1, key, Some(b"x")).await.unwrap();
        let value = text("a\\'b");
        update_metadata_by_mid(write, meta, row, key, value.clone())
            .await
            .unwrap();
        assert_eq!(get_metadata(write, meta, 1, key).await.unwrap(), [value]);
        assert!(delete_metadata_by_mid(write, meta, row).await.unwrap());
        assert!(!delete_metadata_by_mid(write, meta, row).await.unwrap());
        assert!(get_metadata(write, meta, 1, key).await.unwrap().is_empty());
    })
    .await;
}

#[tokio::test]
async fn no_key_or_no_object_is_never_changed() {
    rolled_back(async |write| {
        write.add_meta(Meta::Post, 1, "", Some(b"x")).await.unwrap();
        write
            .add_meta(Meta::Post, 0, "oracle_zero", Some(b"x"))
            .await
            .unwrap();
        let none = Value::Null;
        let updated = update_metadata(write, Meta::Post, 1, "", &text("y"), &none).await;
        assert!(!updated.unwrap());
        let y = text("y");
        let updated = update_metadata(write, Meta::Post, 0, "oracle_zero", &y, &none).await;
        assert!(!updated.unwrap());
        assert_eq!(
            get_metadata(write, Meta::Post, 1, "").await.unwrap(),
            [text("x")]
        );
        let zero = get_metadata(write, Meta::Post, 0, "oracle_zero")
            .await
            .unwrap();
        assert_eq!(zero, [text("x")]);
        let deleted = delete_metadata(write, Meta::Post, 1, "", &none, false).await;
        assert!(!deleted.unwrap());
        assert_eq!(
            get_metadata(write, Meta::Post, 1, "").await.unwrap(),
            [text("x")]
        );
    })
    .await;
}

/// The names of the hooks `recorder` heard since `from`.
fn heard(recorder: &hyscribe_testkit::hooks::Recorder, from: usize) -> Vec<String> {
    let fired = recorder.fired();
    fired[from..]
        .iter()
        .map(|(hook, _, _)| hook.clone())
        .collect()
}

/// The meta actions as PHP fires them: the before action of each write,
/// `update_*` for each row of a key even when nothing is changed and
/// `updated_*` only when something is, the older `*_postmeta` actions for
/// posts alone, and by meta ID only for a row that is there.
#[tokio::test(flavor = "multi_thread")]
async fn meta_actions_follow_the_rows_that_change() {
    use hyscribe_model::hooks::{Dispatch, within};
    use hyscribe_testkit::hooks::Recorder;
    use std::sync::Arc;

    rolled_back(async |write| {
        let recorder = Recorder::new(&[], &[]);
        let dispatch: Arc<dyn Dispatch> = recorder.clone();
        within(Some(dispatch), async {
            let mut seen = 0;
            let mut next = |now: &Recorder| {
                let hooks = heard(now, seen);
                seen += hooks.len();
                hooks
            };
            let id = add_metadata(write, Meta::Post, 1, "oracle_key", &text("a"), false)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(next(&recorder), ["add_post_meta", "added_post_meta"]);
            let added = recorder.fired();
            assert_eq!(added[0].2, [Value::Int(1), text("oracle_key"), text("a")]);
            // A row's hooks name it by a string, the older one's value as stored.
            let value = entries(&[("k", Value::Int(1))]);
            assert!(
                update_metadata(write, Meta::Post, 1, "oracle_key", &value, &Value::Null)
                    .await
                    .unwrap()
            );
            assert_eq!(
                next(&recorder),
                [
                    "update_post_meta",
                    "update_postmeta",
                    "updated_post_meta",
                    "updated_postmeta"
                ]
            );
            let fired = recorder.fired();
            let row = Value::String(id.to_string().into_bytes());
            let stored = text("a:1:{s:1:\"k\";i:1;}");
            let object = Value::Int(1);
            assert_eq!(fired[2].2, [row, object, text("oracle_key"), value.clone()]);
            assert_eq!(fired[3].2[3], stored);
            assert_eq!(fired[4].2[3], value);
            assert_eq!(fired[5].2[3], stored);
            // The same value is no update at all, the same one with a
            // previous value that is not there is one that changes nothing.
            assert!(
                !update_metadata(write, Meta::Post, 1, "oracle_key", &value, &Value::Null)
                    .await
                    .unwrap()
            );
            assert!(next(&recorder).is_empty());
            let wrong = text("zz");
            assert!(
                !update_metadata(write, Meta::Post, 1, "oracle_key", &text("b"), &wrong)
                    .await
                    .unwrap()
            );
            assert_eq!(next(&recorder), ["update_post_meta", "update_postmeta"]);
            // A previous value that is the new one changes nothing either.
            assert!(
                !update_metadata(write, Meta::Post, 1, "oracle_key", &value, &value)
                    .await
                    .unwrap()
            );
            assert_eq!(next(&recorder), ["update_post_meta", "update_postmeta"]);
            // By ID: the same key and value is told before, not after.
            let same = update_metadata_by_mid(write, Meta::Post, id, "oracle_key", value.clone());
            assert!(!same.await.unwrap());
            assert_eq!(next(&recorder), ["update_post_meta", "update_postmeta"]);
            let renamed = update_metadata_by_mid(write, Meta::Post, id, "oracle_other", text("c"));
            assert!(renamed.await.unwrap());
            assert_eq!(
                next(&recorder),
                [
                    "update_post_meta",
                    "update_postmeta",
                    "updated_post_meta",
                    "updated_postmeta"
                ]
            );
            // Only the value, or only the key, changed is a change.
            let value_only =
                update_metadata_by_mid(write, Meta::Post, id, "oracle_other", text("d"));
            assert!(value_only.await.unwrap());
            assert_eq!(next(&recorder).len(), 4);
            let key_only = update_metadata_by_mid(write, Meta::Post, id, "oracle_third", text("d"));
            assert!(key_only.await.unwrap());
            assert_eq!(next(&recorder).len(), 4);
            let renamed = update_metadata_by_mid(write, Meta::Post, id, "oracle_other", text("c"));
            assert!(renamed.await.unwrap());
            next(&recorder);
            // The row's ID is an integer, its object's the row's, a string.
            let fired = recorder.fired();
            let last = &fired[fired.len() - 1].2;
            assert_eq!(
                (&last[0], &last[1]),
                (&Value::Int(id.cast_signed()), &text("1"))
            );
            let missing =
                update_metadata_by_mid(write, Meta::Post, crate::tests::MISSING, "k", text("v"));
            assert!(!missing.await.unwrap());
            assert!(next(&recorder).is_empty());
            // A term's meta has no older action.
            let a = text("a");
            let term = add_metadata(write, Meta::Term, 1, "oracle_key", &a, false);
            let term = term.await.unwrap().unwrap();
            assert_eq!(next(&recorder), ["add_term_meta", "added_term_meta"]);
            let b = text("b");
            let changed = update_metadata(write, Meta::Term, 1, "oracle_key", &b, &Value::Null);
            assert!(changed.await.unwrap());
            assert_eq!(next(&recorder), ["update_term_meta", "updated_term_meta"]);
            // A comment's row by ID has the older action, a term's has not.
            assert!(
                delete_metadata_by_mid(write, Meta::Term, term)
                    .await
                    .unwrap()
            );
            assert_eq!(next(&recorder), ["delete_term_meta", "deleted_term_meta"]);
            let comment = add_metadata(write, Meta::Comment, 1, "oracle_key", &a, false);
            let comment = comment.await.unwrap().unwrap();
            next(&recorder);
            assert!(
                delete_metadata_by_mid(write, Meta::Comment, comment)
                    .await
                    .unwrap()
            );
            assert_eq!(
                next(&recorder),
                [
                    "delete_comment_meta",
                    "delete_commentmeta",
                    "deleted_comment_meta",
                    "deleted_commentmeta"
                ]
            );
            assert!(
                !delete_metadata_by_mid(write, Meta::Comment, comment)
                    .await
                    .unwrap()
            );
            assert!(next(&recorder).is_empty());
            // Deleting by key tells the rows before, and a post's older action too.
            let gone = delete_metadata(write, Meta::Post, 1, "oracle_key", &Value::Null, false);
            assert!(!gone.await.unwrap());
            assert!(next(&recorder).is_empty());
            let gone = delete_metadata(write, Meta::Post, 1, "oracle_other", &Value::Null, false);
            assert!(gone.await.unwrap());
            assert_eq!(
                next(&recorder),
                [
                    "delete_post_meta",
                    "delete_postmeta",
                    "deleted_post_meta",
                    "deleted_postmeta"
                ]
            );
            // A post's meta that goes with it is told by its row, before and after.
            add_metadata(write, Meta::Post, 1, "oracle_gone", &text("a"), false)
                .await
                .unwrap();
            next(&recorder);
            delete_object_meta(write, Meta::Post, 1).await.unwrap();
            let hooks = next(&recorder);
            assert!(hooks.contains(&"delete_post_meta".to_string()), "{hooks:?}");
            assert!(hooks.contains(&"deleted_postmeta".to_string()), "{hooks:?}");
        })
        .await;
    })
    .await;
}

/// A callback on one meta action alone hears it, the older post action
/// too, and a term's meta has none of the older ones.
#[tokio::test(flavor = "multi_thread")]
async fn a_callback_on_one_meta_action_hears_it() {
    use super::Only;
    use hyscribe_model::hooks::{Dispatch, within};
    use hyscribe_testkit::hooks::Recorder;
    use std::sync::Arc;

    rolled_back(async |write| {
        let (a, b) = (text("a"), text("b"));
        let mut value = 0;
        for (meta, only) in [
            (Meta::Post, "update_post_meta"),
            (Meta::Post, "update_postmeta"),
            (Meta::Post, "updated_post_meta"),
            (Meta::Post, "updated_postmeta"),
            (Meta::Term, "update_term_meta"),
            (Meta::Term, "updated_term_meta"),
        ] {
            value += 1;
            let key = format!("oracle_only_{value}");
            add_metadata(write, meta, 1, &key, &a, false).await.unwrap();
            let recorder = Recorder::new(&[], &[]);
            let names: &'static [&'static str] = Box::leak(Box::new([only]));
            let dispatch: Arc<dyn Dispatch> = Arc::new(Only(names, recorder.clone()));
            within(Some(dispatch), async {
                update_metadata(write, meta, 1, &key, &b, &Value::Null)
                    .await
                    .unwrap();
            })
            .await;
            assert_eq!(heard(&recorder, 0), [only]);
        }
        // A post's or comment's meta that goes with it is heard by a callback
        // on either of the hooks of a row's deletion.
        for (meta, only) in [
            (Meta::Comment, "deleted_comment_meta"),
            (Meta::Comment, "delete_commentmeta"),
            (Meta::Post, "deleted_postmeta"),
            (Meta::Post, "delete_post_meta"),
        ] {
            add_metadata(write, meta, 1, "oracle_with", &a, false)
                .await
                .unwrap();
            let recorder = Recorder::new(&[], &[]);
            let names: &'static [&'static str] = Box::leak(Box::new([only]));
            let dispatch: Arc<dyn Dispatch> = Arc::new(Only(names, recorder.clone()));
            within(Some(dispatch), async {
                delete_object_meta(write, meta, 1).await.unwrap();
            })
            .await;
            assert!(heard(&recorder, 0).contains(&only.to_string()), "{only}");
        }
    })
    .await;
}
