// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::Arc;

use hyscribe_model::hooks::{Dispatch, within};
use hyscribe_phpser::Key;

use super::*;
use crate::posts::tests::{Keeping, rolled_back};
use crate::tests::{ONE_AT_A_TIME, admin};

const UUID: &str = "c0ffee00-0000-4000-8000-000000000001";

/// A title is filtered as a post's is, unless the user may post unfiltered
/// HTML.
#[tokio::test]
async fn a_title_is_filtered_unless_the_user_may_not_be() {
    let _one = ONE_AT_A_TIME.lock().await;
    let title = b"  <script>alert(1)</script>Name ".as_slice();
    let titles = rolled_back(async |w, _| {
        let mut titles = Vec::new();
        for unfiltered_html in [false, true] {
            let ctx = Context {
                unfiltered_html,
                ..admin()
            };
            let uuid = format!("{UUID}{unfiltered_html}");
            let id = insert(w, &ctx, "publish", (&uuid, title, b"{}")).await?;
            let post = w.post(id).await?.unwrap();
            assert_eq!(post.post_type, "customize_changeset");
            assert_eq!(post.status, "publish");
            titles.push(post.title);
        }
        Ok(titles)
    })
    .await
    .unwrap();
    assert_eq!(titles[0], b"Name");
    assert_eq!(titles[1], b"<script>alert(1)</script>Name");
}

/// A publish ends the site being fresh, unless an extension took core's
/// callback off `customize_save_after`.
#[tokio::test(flavor = "multi_thread")]
async fn publishing_ends_a_fresh_site_unless_its_callback_is_off() {
    let _one = ONE_AT_A_TIME.lock().await;
    for (off, ends) in [(&[][..], true), (&["customize_save_after"][..], false)] {
        let dispatch: Arc<dyn Dispatch> = Arc::new(Keeping(off));
        let kept = rolled_back(async |w, _| {
            assert_eq!(w.option_value("fresh_site").await?, Some(b"1".to_vec()));
            within(Some(dispatch), saved_after(w)).await?;
            Ok(w.option_value("fresh_site").await?)
        })
        .await
        .unwrap();
        let expected = if ends { b"0" } else { b"1" };
        assert_eq!(kept, Some(expected.to_vec()), "{off:?}");
    }
}

/// The posts and meta of changesets, as a test reads them.
async fn row(w: &mut Write<'_>, id: u64) -> PostFields {
    w.post(id).await.unwrap().unwrap()
}

/// A new changeset is dated now, and a published one has a GMT date while a
/// draft, a pending one and an auto-draft float. Its link is a plain one until
/// it is published on a site with a permalink structure.
#[tokio::test]
async fn a_new_changeset_is_dated_and_linked_as_a_post_is() {
    let _one = ONE_AT_A_TIME.lock().await;
    let rows = rolled_back(async |w, ctx| {
        let mut rows = Vec::new();
        for structure in ["", "/%postname%/"] {
            let structure = Value::String(structure.as_bytes().to_vec());
            update_option(w, "permalink_structure", &structure, None).await?;
            for status in ["publish", "draft", "pending", "auto-draft"] {
                let uuid = format!("{UUID}{status}{}", rows.len());
                let id = insert(w, ctx, status, (&uuid, b"", b"{}")).await?;
                let post = row(w, id).await;
                rows.push((status, post, uuid));
            }
        }
        Ok(rows)
    })
    .await
    .unwrap();
    for (n, (status, post, uuid)) in rows.iter().enumerate() {
        let floats = *status != "publish";
        assert_eq!(post.date_gmt == "0000-00-00 00:00:00", floats, "{status}");
        assert_eq!(post.modified_gmt, post.date_gmt, "{status}");
        assert_eq!(post.name, uuid.as_bytes());
        let home = "http://127.0.0.1:8081";
        let id = post.guid.rsplit(|&b| b == b'=').next().unwrap();
        let pretty = n >= 4 && !floats;
        let expected = if pretty {
            format!("{home}/{uuid}/").into_bytes()
        } else {
            format!("{home}/?p={}", String::from_utf8_lossy(id)).into_bytes()
        };
        assert_eq!(post.guid, expected, "{status}");
    }
}

/// An update keeps the date of a draft, dates an auto-draft now and leaves
/// it floating, and dates a publish now; it keeps the title unless it is
/// given one, and the author and the name always.
#[tokio::test]
async fn an_update_dates_a_changeset_as_wp_update_post_does() {
    let _one = ONE_AT_A_TIME.lock().await;
    let old = "2020-01-02 03:04:05";
    let rows = rolled_back(async |w, ctx| {
        let mut rows = Vec::new();
        for (from, to) in [
            ("draft", None),
            ("auto-draft", None),
            ("auto-draft", Some("draft")),
            ("draft", Some("pending")),
            ("draft", Some("publish")),
        ] {
            let uuid = format!("{UUID}{from}{}", rows.len());
            let id = insert(w, ctx, from, (&uuid, b" Kept ", b"{}")).await?;
            let mut post = row(w, id).await;
            post.date = old.into();
            post.author = 7;
            w.update_post(id, &post).await?;
            update(w, ctx, id, to, (b"0", b"[]")).await?;
            rows.push(row(w, id).await);
        }
        let id = insert(w, ctx, "draft", (UUID, b"Old", b"{}")).await?;
        update(w, ctx, id, None, (b" New <b>title</b> ", b"[]")).await?;
        rows.push(row(w, id).await);
        Ok(rows)
    })
    .await
    .unwrap();
    let floating = "0000-00-00 00:00:00";
    let statuses = ["draft", "auto-draft", "draft", "pending", "publish"];
    for (post, status) in rows.iter().zip(statuses) {
        assert_eq!(post.status, status);
        assert_eq!(post.title, b"Kept");
        assert_eq!(post.content, b"[]");
        assert_eq!(post.author, 7);
        assert_ne!(post.modified_gmt, floating);
    }
    assert_eq!(rows[0].date, old);
    assert_eq!(rows[0].date_gmt, floating);
    assert_ne!(rows[1].date, old);
    assert_eq!(rows[1].date_gmt, floating);
    assert_ne!(rows[2].date, old);
    assert_eq!(rows[2].date_gmt, floating);
    assert_eq!(rows[3].date, old);
    assert_ne!(rows[4].date, old);
    assert_ne!(rows[4].date_gmt, floating);
    assert_eq!(rows[5].title, b"New <b>title</b>");
}

/// A changeset's lock is taken when nobody has it and refreshed when it is
/// the user's, and another user's is left as it is.
#[tokio::test]
async fn a_lock_is_taken_when_free_and_refreshed_when_ours() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (now, locks) = rolled_back(async |w, ctx| {
        let id = insert(w, ctx, "draft", (UUID, b"", b"{}")).await?;
        let key = "_edit_lock";
        let lock = async |w: &mut Write<'_>| {
            let meta = get_metadata(w, Meta::Post, id, key).await?;
            Ok::<_, Error>(meta.first().map(Value::to_php_string))
        };
        let mut locks = vec![lock(w).await?];
        set_lock(w, ctx, id).await?;
        locks.push(lock(w).await?);
        for held in ["1000:1", "1000:99", "1000"] {
            let held = Value::String(held.as_bytes().to_vec());
            update_metadata(w, Meta::Post, id, key, &held, &Value::Null).await?;
            set_lock(w, ctx, id).await?;
            locks.push(lock(w).await?);
        }
        clear_lock(w, id).await?;
        locks.push(lock(w).await?);
        clear_lock(w, id).await?;
        locks.push(lock(w).await?);
        Ok((format!("{}:1", ctx.now).into_bytes(), locks))
    })
    .await
    .unwrap();
    assert_eq!(locks[0], None);
    assert_eq!(locks[1], Some(now.clone()));
    assert_eq!(locks[2], Some(now));
    assert_eq!(locks[3], Some(b"1000:99".to_vec()));
    assert_eq!(locks[4], Some(b"1000".to_vec()));
    assert_eq!(locks[5], None);
    assert_eq!(locks[6], None);
}

/// What a save reads of a changeset: its status and content, its autosaves
/// and whether another user holds it.
#[tokio::test]
async fn a_changeset_is_read_for_a_save() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (read, autosaves, locks) = rolled_back(async |w, ctx| {
        let id = insert(w, ctx, "draft", (UUID, b"", b"{\"a\":1}")).await?;
        let read = stored(w, id).await?;
        assert_eq!(read.0, ctx.user);
        let read = (read.1, read.2);
        let mut autosaves = vec![has_autosaves(w, id).await?];
        let mut revision = row(w, id).await;
        revision.post_type = "revision".into();
        revision.status = "inherit".into();
        revision.parent = id;
        revision.name = format!("{id}-autosave-v1").into_bytes();
        w.insert_post(&revision).await?;
        autosaves.push(has_autosaves(w, id).await?);
        let mut locks = vec![locked_by_another(w, ctx, id).await?];
        let held = Value::String(format!("{}:1", ctx.now).into_bytes());
        update_metadata(w, Meta::Post, id, "_edit_lock", &held, &Value::Null).await?;
        locks.push(locked_by_another(w, ctx, id).await?);
        let other = Context {
            user: 2,
            ..ctx.clone()
        };
        locks.push(locked_by_another(w, &other, id).await?);
        Ok((read, autosaves, locks))
    })
    .await
    .unwrap();
    assert_eq!(read, ("draft".to_string(), b"{\"a\":1}".to_vec()));
    assert_eq!(autosaves, [false, true]);
    assert_eq!(locks, [false, false, true]);
}

/// A title PHP cannot store is refused before the row is written, and a
/// changeset that is gone is not read.
#[tokio::test]
async fn a_title_that_is_no_text_is_refused() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (inserted, updated, title, gone) = rolled_back(async |w, ctx| {
        let ctx = Context {
            unfiltered_html: true,
            ..ctx.clone()
        };
        let inserted = insert(w, &ctx, "draft", (UUID, b"\xff", b"{}")).await;
        let id = insert(w, &ctx, "draft", (UUID, b"Kept", b"{}")).await?;
        let updated = update(w, &ctx, id, None, (b"\xff", b"{}")).await;
        let title = row(w, id).await.title;
        let gone = stored(w, crate::tests::MISSING).await;
        Ok((inserted, updated, title, gone))
    })
    .await
    .unwrap();
    assert!(matches!(inserted, Err(Error::InvalidText(_))));
    assert!(matches!(updated, Err(Error::InvalidText(_))));
    assert_eq!(title, b"Kept");
    assert!(matches!(gone, Err(Error::Refused("invalid_post"))));
}

/// The auto-drafts made for a changeset become drafts with it; one deleted
/// since is passed over.
#[tokio::test]
async fn a_changeset_keeps_the_posts_still_there() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (kept, gone) = rolled_back(async |w, ctx| {
        let stub = async |w: &mut Write<'_>| create_post(w, ctx, UUID, ("page", b"Stub")).await;
        let (gone, kept) = (stub(w).await?, stub(w).await?);
        w.delete_post(gone).await?;
        let id = insert(w, ctx, "draft", (UUID, b"", b"{}")).await?;
        keep_created(w, ctx, id, &[gone, kept]).await?;
        Ok((row(w, kept).await.status, w.post(gone).await?.is_none()))
    })
    .await
    .unwrap();
    assert_eq!((kept.as_str(), gone), ("draft", true));
}

/// The posts made for a changeset follow what it becomes: dated as its
/// auto-draft is, left alone by a publish, and its drafts trashed with it.
#[tokio::test]
async fn created_posts_follow_their_changeset() {
    let _one = ONE_AT_A_TIME.lock().await;
    let date = "2020-01-02 03:04:05";
    for (changeset, created, expected) in [
        ("auto-draft", "auto-draft", ("auto-draft", true)),
        ("publish", "auto-draft", ("auto-draft", false)),
        ("trash", "draft", ("trash", false)),
        ("trash", "auto-draft", ("auto-draft", false)),
        ("draft", "publish", ("publish", false)),
    ] {
        let post = rolled_back(async |w, ctx| {
            let stub = create_post(w, ctx, UUID, ("page", b"Stub")).await?;
            let mut post = w.post(stub).await?.unwrap();
            post.status = created.into();
            w.update_post(stub, &post).await?;
            let id = insert(w, ctx, "draft", (UUID, b"", b"{}")).await?;
            let mut post = w.post(id).await?.unwrap();
            post.status = changeset.into();
            post.date = date.into();
            w.update_post(id, &post).await?;
            keep_created(w, ctx, id, &[stub]).await?;
            Ok(w.post(stub).await?.unwrap())
        })
        .await
        .unwrap();
        let ours = (post.status.as_str(), post.date == date);
        assert_eq!(ours, expected, "{created} of a {changeset}");
    }
}

/// Every database call for the posts made for a changeset can fail.
#[tokio::test]
async fn database_errors_end_keeping_the_created_posts() {
    for status in ["draft", "trash"] {
        crate::tests::fails_at_each_step(
            async |w| {
                let ctx = admin();
                let stub = create_post(w, &ctx, UUID, ("page", b"Stub")).await.unwrap();
                let id = insert(w, &ctx, "draft", (UUID, b"", b"{}")).await.unwrap();
                if status == "trash" {
                    keep_created(w, &ctx, id, &[stub]).await.unwrap();
                    let mut post = w.post(id).await.unwrap().unwrap();
                    post.status = status.into();
                    w.update_post(id, &post).await.unwrap();
                }
                (id, stub)
            },
            async |w, (id, stub)| keep_created(w, &admin(), id, &[stub]).await,
        )
        .await;
    }
}

/// A database error at any statement ends the insert.
#[tokio::test]
async fn database_errors_end_an_insert() {
    crate::tests::fails_at_each_step(
        async |_: &mut Write<'_>| (),
        async |w: &mut Write<'_>, ()| {
            let inserted = insert(w, &admin(), "draft", (UUID, b"", b"{}")).await;
            inserted.map(drop)
        },
    )
    .await;
}

/// The auto-drafts of the user that were not dismissed are, the newest
/// first and not the one just saved; another user's are left.
#[tokio::test]
async fn the_users_other_auto_drafts_are_dismissed_newest_first() {
    let _one = ONE_AT_A_TIME.lock().await;
    let key = "_customize_restore_dismissed";
    let (ids, metas, kept) = rolled_back(async |w, ctx| {
        let mut ids = Vec::new();
        for (n, (author, date)) in [
            (1, "2020-01-01 00:00:00"),
            (1, "2021-01-01 00:00:00"),
            (1, "2022-01-01 00:00:00"),
            (7, "2023-01-01 00:00:00"),
        ]
        .into_iter()
        .enumerate()
        {
            let uuid = format!("{UUID}{n}");
            let id = insert(w, ctx, "auto-draft", (&uuid, b"", b"{}")).await?;
            let mut post = row(w, id).await;
            (post.date, post.author) = (date.into(), author);
            w.update_post(id, &post).await?;
            ids.push(id);
        }
        let first = dismiss_auto_drafts(w, 1, ids[2]).await?;
        let second = dismiss_auto_drafts(w, 1, ids[2]).await?;
        assert_eq!((first, second), (2, 0));
        let mut metas = Vec::new();
        for id in &ids {
            metas.push(w.object_meta_ids(Meta::Post, *id).await?);
        }
        let kept = get_metadata(w, Meta::Post, ids[0], key).await?;
        Ok((ids, metas, kept))
    })
    .await
    .unwrap();
    let ours = |n: usize| metas[n].iter().copied().max();
    assert!(ours(1) < ours(0), "{metas:?}");
    assert!(ours(0).is_some() && ours(1).is_some());
    assert!(metas[2].is_empty() && metas[3].is_empty(), "{ids:?}");
    assert_eq!(kept, [Value::String(b"1".to_vec())]);
}

/// Trashing a changeset keeps its previous status and time in meta, and
/// leaves its row's name as it was.
#[tokio::test]
async fn a_published_changeset_is_trashed_with_its_meta() {
    let _one = ONE_AT_A_TIME.lock().await;
    for previous in ["publish", "draft"] {
        let (post, status, time, now) = rolled_back(async |w, ctx| {
            let id = insert(w, ctx, previous, (UUID, b"", b"{}")).await?;
            trash(w, ctx, id, previous).await?;
            let status = get_metadata(w, Meta::Post, id, "_wp_trash_meta_status").await?;
            let time = get_metadata(w, Meta::Post, id, "_wp_trash_meta_time").await?;
            Ok((row(w, id).await, status, time, ctx.now))
        })
        .await
        .unwrap();
        assert_eq!(post.status, "trash");
        assert_eq!(post.name, UUID.as_bytes());
        assert_eq!(status, [Value::String(previous.as_bytes().to_vec())]);
        assert_eq!(time, [Value::String(now.to_string().into_bytes())]);
    }
}

/// An option setting's value is stored as its option; the GMT clock reads
/// as a MySQL date.
#[tokio::test]
async fn an_option_is_stored_and_the_gmt_clock_is_a_date() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (stored, gmt) = rolled_back(async |w, ctx| {
        let new = (Value::String(b"A tagline".to_vec()), Autoload::On);
        store_option(w, "blogdescription", new).await?;
        let stored = crate::options::get_option(w, "blogdescription").await?;
        Ok((stored, gmt_now(w, ctx).await?))
    })
    .await
    .unwrap();
    assert_eq!(stored, Value::String(b"A tagline".to_vec()));
    assert_eq!(gmt.len(), 19);
    assert_eq!(gmt.as_bytes()[10], b' ');
}

/// Every database call of a changeset's read, its update and an option
/// setting's save can fail, and ends the step.
#[tokio::test]
async fn database_errors_end_every_changeset_step() {
    crate::tests::fails_at_each_step(
        async |w| {
            insert(w, &admin(), "draft", (UUID, b"", b"{}"))
                .await
                .unwrap()
        },
        async |w, id| {
            stored(w, id).await?;
            clear_lock(w, id).await?;
            update(w, &admin(), id, Some("publish"), (b"Title", b"{}")).await?;
            let name = (Value::String(b"Name".to_vec()), Autoload::On);
            store_option(w, "blogname", name).await?;
            // One that is no address reads the stored one instead.
            let none = (Value::String(b"none".to_vec()), Autoload::On);
            store_option(w, "admin_email", none).await
        },
    )
    .await;
}

/// An option setting an extension's check did not run to its end on keeps the
/// value its option has.
#[tokio::test(flavor = "multi_thread")]
async fn an_option_setting_that_was_not_checked_is_kept() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (before, after) = rolled_back(async |w, _| {
        let before = crate::options::get_option(w, "blogdescription").await?;
        let checks = hyscribe_testkit::hooks::unrun(&["pre_update_option"], None);
        let new = Value::String(b"A tagline".to_vec());
        let store = store_option(w, "blogdescription", (new, Autoload::On));
        hyscribe_model::hooks::within(Some(checks), store).await?;
        Ok((
            before,
            crate::options::get_option(w, "blogdescription").await?,
        ))
    })
    .await
    .unwrap();
    assert_eq!(after, before);
}

/// Every database call after a publish can fail.
#[tokio::test]
async fn database_errors_end_what_follows_a_publish() {
    crate::tests::fails_at_each_step(async |_| (), async |w, ()| saved_after(w).await).await;
}

/// A value put at its keys makes the arrays on its way, whatever was there,
/// and keeps the rest of the root.
#[test]
fn a_value_is_replaced_inside_its_root() {
    let array = |entries: &[(&str, Value)]| {
        let entries = entries.iter();
        let entries =
            entries.map(|(key, value)| (Key::String(key.as_bytes().to_vec()), value.clone()));
        Value::Array(entries.collect())
    };
    let new = || Value::String(b"new".to_vec());
    let keys = |keys: &[&str]| keys.iter().map(|key| key.to_string()).collect::<Vec<_>>();
    let root = array(&[("kept", Value::Int(1)), ("a", Value::Int(2))]);
    assert_eq!(
        replaced(root, &keys(&["a", "b"]), new()),
        array(&[("kept", Value::Int(1)), ("a", array(&[("b", new())]))])
    );
    assert_eq!(
        replaced(Value::Bool(false), &keys(&["a"]), new()),
        array(&[("a", new())])
    );
    assert_eq!(replaced(Value::Int(1), &[], new()), new());
    // A null changes nothing, whatever the keys.
    assert_eq!(replaced(Value::Int(1), &[], Value::Null), Value::Int(1));
    let root = array(&[("a", Value::Int(2))]);
    assert_eq!(replaced(root.clone(), &keys(&["a"]), Value::Null), root);
}

/// A post made for a menu is an auto-draft of the type and title asked for;
/// its publish gives it the slug kept for it and drops the note of that slug.
#[tokio::test]
async fn a_created_post_is_published_under_its_kept_slug() {
    let _one = ONE_AT_A_TIME.lock().await;
    rolled_back(async |w, ctx| {
        let id = create_post(w, ctx, UUID, ("page", b"A Stub")).await?;
        let made = row(w, id).await;
        assert_eq!((&*made.post_type, &*made.status), ("page", "auto-draft"));
        assert_eq!(made.title, b"A Stub");
        assert_eq!(made.name, b"");
        publish_created(w, ctx, id).await?;
        let post = row(w, id).await;
        assert_eq!((&*post.status, &*post.name), ("publish", &b"a-stub"[..]));
        assert!(
            get_metadata(w, Meta::Post, id, DRAFT_NAME)
                .await?
                .is_empty()
        );
        Ok(())
    })
    .await
    .unwrap();
}

/// A changeset put in the trash takes the drafts made for it along, but no
/// file's: `get_post_status()` of one is no draft.
#[tokio::test]
async fn the_trash_leaves_a_file_s_draft() {
    let _one = ONE_AT_A_TIME.lock().await;
    rolled_back(async |w, ctx| {
        let mut drafts = Vec::new();
        for post_type in ["page", "attachment"] {
            let id = create_post(w, ctx, UUID, ("page", b"Stub")).await?;
            let mut post = row(w, id).await;
            post.post_type = post_type.into();
            post.status = "draft".into();
            w.update_post(id, &post).await?;
            drafts.push(id);
        }
        let changeset = insert(w, ctx, "draft", (UUID, b"", b"{}")).await?;
        let mut post = row(w, changeset).await;
        post.status = "trash".into();
        w.update_post(changeset, &post).await?;
        keep_created(w, ctx, changeset, &drafts).await?;
        assert_eq!(row(w, drafts[0]).await.status, "trash");
        assert_eq!(row(w, drafts[1]).await.status, "draft");
        Ok(())
    })
    .await
    .unwrap();
}
