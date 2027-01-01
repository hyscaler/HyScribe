// SPDX-License-Identifier: AGPL-3.0-or-later

//! A confirmation link's writes against the write oracle's golden
//! (`reference/writes/actions-privacy.php`).

use std::result::Result as StdResult;
use std::sync::Mutex;

use hyscribe_db::Connection;

use super::*;
use crate::posts::tests::{act, check, shown};
use crate::posts::{PostArgs, wp_insert_post};
use crate::tests::{ONE_AT_A_TIME, admin, fails_at_each_step, writer};

fn ctx() -> Context {
    Context { user: 0, ..admin() }
}

/// `$privacy_requests()`: seven requests written raw and the notice the
/// confirmed erasure was told of; their IDs.
async fn requests(conn: &mut Connection) -> StdResult<Vec<u64>, String> {
    let rows = [
        ("export_personal_data", "request-pending"),
        ("remove_personal_data", "request-pending"),
        ("export_personal_data", "request-failed"),
        ("export_personal_data", "request-confirmed"),
        ("remove_personal_data", "request-confirmed"),
        ("export_personal_data", "request-completed"),
        ("export_personal_data", "request-pending"),
    ];
    let mut ids = Vec::new();
    for (name, status) in rows {
        let sql = "INSERT INTO wp_posts (post_author, post_date, post_date_gmt, \
                   post_content, post_title, post_excerpt, post_status, post_password, \
                   post_name, to_ping, pinged, post_modified, post_modified_gmt, \
                   post_content_filtered, post_type, comment_status, ping_status) VALUES \
                   (0, '2020-01-01 00:00:00', '2020-01-01 00:00:00', '[]', \
                   'reader@example.test', '', ?, 'a-request-key', ?, '', '', \
                   '2020-01-01 00:00:00', '2020-01-01 00:00:00', '', \
                   'user_request', 'closed', 'closed')";
        let done = sqlx::query(sql).bind(status).bind(name);
        ids.push(
            done.execute(&mut *conn)
                .await
                .map_err(shown)?
                .last_insert_id(),
        );
    }
    let meta = "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) \
                VALUES (?, '_wp_admin_notified', '1')";
    let told = sqlx::query(meta).bind(ids[4]);
    told.execute(&mut *conn).await.map_err(shown)?;
    Ok(ids)
}

/// Each request confirmed as PHP confirms it: pending and failed ones
/// become confirmed at the time of the link, and the admin is to be told of
/// every confirmed one they were not told of; the rest, and a post that is
/// no request, are left alone.
#[tokio::test]
async fn confirms_requests_as_php_does() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = &writer().await;
    let (told, ctx) = (Mutex::new(Vec::new()), ctx());
    check("login-confirm-request", requests, async |conn, ids| {
        let negative = -ids[6].cast_signed();
        let asked = ids
            .into_iter()
            .take(6)
            .map(u64::cast_signed)
            .chain([1, negative]);
        for id in asked {
            let asked = act(writer, conn, &ctx, async |w, ctx| {
                let asked = user_request_action_confirmed(w, ctx, id).await?;
                if asked.is_some() {
                    admin_notified(w, id.unsigned_abs()).await?;
                }
                Ok(asked)
            });
            let asked = asked.await?;
            told.lock().unwrap().push(asked);
        }
        Ok(())
    })
    .await;
    let export = || Confirmed {
        email: b"reader@example.test".to_vec(),
        action_name: b"export_personal_data".to_vec(),
    };
    let erase = Confirmed {
        action_name: b"remove_personal_data".to_vec(),
        ..export()
    };
    let told = told.into_inner().unwrap();
    assert_eq!(
        told,
        [
            Some(export()),
            Some(erase),
            Some(export()),
            Some(export()),
            None,
            None,
            None,
            None
        ]
    );
}

/// Every failed statement of a confirmation fails it, for a request, for a
/// post that is none and for a post that is no request.
#[tokio::test]
async fn confirmations_return_each_database_error() {
    let request = PostArgs {
        title: b"reader@example.test".to_vec(),
        content: b"[]".to_vec(),
        status: "request-pending".into(),
        post_type: "user_request".into(),
        ..PostArgs::default()
    };
    let setup = async |write: &mut Write<'_>| {
        wp_insert_post(write, &ctx(), request.clone())
            .await
            .unwrap()
    };
    fails_at_each_step(setup, async |write, id| {
        let id = id.cast_signed();
        let asked = user_request_action_confirmed(write, &ctx(), id).await?;
        assert!(asked.is_some());
        admin_notified(write, id.cast_unsigned()).await?;
        for other in [1, 999_999_999, -1] {
            let asked = user_request_action_confirmed(write, &ctx(), other).await?;
            assert!(asked.is_none());
        }
        let again = user_request_action_confirmed(write, &ctx(), id).await?;
        assert!(again.is_none());
        Ok(())
    })
    .await;
}

/// `wp_privacy_anonymize_ip()` of each address of `reference/privacy/ip.list`,
/// none where PHP stops with an error.
#[test]
fn addresses_are_anonymized_as_php_does() {
    let golden = include_str!("../../tests/golden/anonymize-ip.tsv");
    for line in golden.lines() {
        let (ip, php) = line.split_once('\t').unwrap();
        let php = if php == "error" { "::" } else { php };
        let ours = wp_privacy_anonymize_ip(ip.as_bytes());
        assert_eq!(String::from_utf8(ours).unwrap(), php, "{ip}");
    }
    assert_eq!(golden.lines().count(), 57);
    assert_eq!(wp_privacy_anonymize_ip(b"]a:b:["), b"::");
    assert_eq!(wp_privacy_anonymize_ip(b"[a:b:\xff]"), b"::");
}

/// The pages of an export are put together over what the pages before
/// kept, from the start on the first page, and the last takes them away.
#[tokio::test]
async fn an_export_s_pages_are_put_together() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let page = |item: &str| vec![(Key::Int(0), Value::String(item.into()))];
    let held = |items: &[&str]| {
        let items = items.iter().map(|item| Value::String((*item).into()));
        Value::Array((0..).map(Key::Int).zip(items).collect())
    };
    let raw = "_export_data_raw";
    for (first, item, kept) in [
        (true, "a", &["a"][..]),
        (false, "b", &["a", "b"]),
        (true, "c", &["c"]),
    ] {
        let given = add_export_page(&mut write, 1, (first, false), page(item)).await;
        assert_eq!(given.unwrap(), None);
        assert_eq!(meta(&mut write, 1, raw).await.unwrap(), held(kept));
    }
    let given = add_export_page(&mut write, 1, (false, true), page("d")).await;
    assert_eq!(given.unwrap(), Some(held(&["c", "d"])));
    assert_eq!(meta(&mut write, 1, raw).await.unwrap(), Value::Null);
}

/// The export file keeps the name a request holds when it ends in the 32
/// random characters of WordPress's, of its meta or of the path kept before
/// 5.5, and takes a fresh one otherwise; without randomness, none.
#[tokio::test]
async fn an_export_file_keeps_only_a_random_name() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let fresh = || Ok("wp-personal-data-file-fresh.zip".to_string());
    let random = |middle: &str| {
        format!("wp-personal-data-file-{middle}abcdefghijklmnopqrstuvwxyzABCD19.zip")
    };
    let (key, path) = ("_export_file_name", "_export_file_path");
    for (stored, kept) in [
        (random(""), true),
        (random("a-at-b_c-"), true),
        (random("a.b-"), false),
        (random("").replace("BCD", "B-D"), false),
        (random("").replace("abc", "ab"), false),
        (random("").replace(".zip", ".html"), false),
        (random("").replace("wp-", ""), false),
        ("index.html".into(), false),
        (String::new(), false),
    ] {
        let value = Value::String(stored.clone().into_bytes());
        set(&mut write, 1, key, &value).await.unwrap();
        let name = export_file_name(&mut write, 1, fresh).await.unwrap();
        let ours = if kept { stored } else { fresh().unwrap() };
        assert_eq!(name, ours);
        let held = meta(&mut write, 1, key).await.unwrap();
        assert_eq!(held, Value::String(ours.into_bytes()));
    }
    for (middle, kept) in [("old-", true), ("o.d-", false)] {
        unset(&mut write, 1, key).await.unwrap();
        let stored = format!("/srv/exports/{}", random(middle));
        set(&mut write, 1, path, &Value::String(stored.into_bytes()))
            .await
            .unwrap();
        let url = Value::String(b"http://a.test/x.zip".to_vec());
        set(&mut write, 1, "_export_file_url", &url).await.unwrap();
        let name = export_file_name(&mut write, 1, fresh).await.unwrap();
        assert_eq!(
            name,
            if kept {
                random(middle)
            } else {
                fresh().unwrap()
            }
        );
        for gone in [path, "_export_file_url"] {
            assert_eq!(meta(&mut write, 1, gone).await.unwrap(), Value::Null);
        }
    }
    unset(&mut write, 1, key).await.unwrap();
    let none = || Err(std::io::Error::other("no randomness"));
    let failed = export_file_name(&mut write, 1, none).await;
    assert!(matches!(failed, Err(Error::Random(_))));
}

/// A request completed at the time given, whose person is told once.
#[tokio::test]
async fn a_completed_request_tells_its_person_once() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let ctx = Context {
        now: 1_800_000_000,
        ..ctx()
    };
    completed_request(&mut write, &ctx, 1).await.unwrap();
    let at = meta(&mut write, 1, "_wp_user_request_completed_timestamp").await;
    assert_eq!(at.unwrap(), Value::String(b"1800000000".to_vec()));
    let post = write.post(1).await.unwrap().unwrap();
    assert_eq!(post.status, "request-completed");
    assert!(!was_user_notified(&mut write, 1).await.unwrap());
    user_notified(&mut write, 1).await.unwrap();
    assert!(was_user_notified(&mut write, 1).await.unwrap());
}

/// The comments erased, and how many there were to change.
#[tokio::test]
async fn erased_comments_keep_nothing_of_their_author() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let before = write.comment(1).await.unwrap().unwrap();
    let comments = [
        (1, b"203.0.113.7".to_vec()),
        (crate::tests::MISSING, Vec::new()),
    ];
    assert_eq!(erase_comments(&mut write, &comments).await.unwrap(), 1);
    let after = write.comment(1).await.unwrap().unwrap();
    assert_eq!(after.author, b"Anonymous");
    assert_eq!(after.author_ip, b"203.0.113.0");
    assert!(after.author_email.is_empty() && after.author_url.is_empty());
    assert!(after.agent.is_empty() && after.user_id == 0);
    assert_eq!(after.content, before.content);
}

/// Every failed statement of an export's pages, file name, completion and
/// erasure fails it.
#[tokio::test]
async fn an_export_and_an_erasure_return_each_database_error() {
    let request = PostArgs {
        title: b"reader@example.test".to_vec(),
        content: b"[]".to_vec(),
        status: "request-confirmed".into(),
        post_type: "user_request".into(),
        ..PostArgs::default()
    };
    let setup = async |write: &mut Write<'_>| {
        let id = wp_insert_post(write, &ctx(), request.clone())
            .await
            .unwrap();
        let path = Value::String(b"/srv/exports/index.html".to_vec());
        set(write, id, "_export_file_path", &path).await.unwrap();
        id
    };
    fails_at_each_step(setup, async |write, id| {
        let page = |item: &str| vec![(Key::Int(0), Value::String(item.into()))];
        add_export_page(write, id, (true, false), page("a")).await?;
        add_export_page(write, id, (false, false), page("b")).await?;
        add_export_page(write, id, (false, true), page("c")).await?;
        let fresh = || Ok("wp-personal-data-file-fresh.zip".to_string());
        export_file_name(write, id, fresh).await?;
        completed_request(write, &ctx(), id).await?;
        was_user_notified(write, id).await?;
        user_notified(write, id).await?;
        erase_comments(write, &[(1, b"203.0.113.7".to_vec())]).await?;
        Ok(())
    })
    .await;
}

/// wp-includes/user.php:4846 and 5100: what a request is stored as, who it
/// belongs to, what refuses it, and the key only its hash is kept of.
#[tokio::test]
async fn a_request_is_created_and_keyed_as_php_does() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let ctx = Context {
        now: 1_800_000_000,
        ..ctx()
    };
    let export: &[u8] = b"export_personal_data";
    let refused = |result: Result<u64, Error>| match result {
        Err(Error::Refused(message)) => message,
        other => panic!("{other:?}"),
    };
    let visitor = b"Visitor@example.test";
    let id = create_user_request(&mut write, &ctx, visitor, export, true)
        .await
        .unwrap();
    let post = write.post(id).await.unwrap().unwrap();
    assert_eq!(post.status, "request-pending");
    assert_eq!(post.post_type, "user_request");
    assert_eq!((post.author, &post.title[..]), (0, &visitor[..]));
    assert_eq!((&post.name[..], &post.content[..]), (export, &b"[]"[..]));
    assert_eq!(post.date, "2027-01-15 08:00:00");
    assert_eq!(post.date_gmt, "2027-01-15 08:00:00");
    assert!(post.password.is_empty());
    let duplicate = "An incomplete personal data request for this email address already exists.";
    for (email, action, pending) in [
        (&b"visitor@example.test"[..], export, true),
        (visitor, export, false),
    ] {
        let again = create_user_request(&mut write, &ctx, email, action, pending).await;
        assert_eq!(refused(again), duplicate);
    }
    // A post of another type with the same name, title and status is no request.
    let decoy = PostArgs {
        title: b"decoy@example.test".to_vec(),
        name: Some(export.to_vec()),
        status: "request-pending".into(),
        post_type: "post".into(),
        ..PostArgs::default()
    };
    wp_insert_post(&mut write, &ctx, decoy).await.unwrap();
    let made = create_user_request(&mut write, &ctx, b"decoy@example.test", export, true).await;
    assert_eq!(
        write.post(made.unwrap()).await.unwrap().unwrap().post_type,
        "user_request"
    );
    let erase: &[u8] = b"remove_personal_data";
    let other = create_user_request(&mut write, &ctx, visitor, erase, true).await;
    assert!(other.unwrap() > id);
    let invalid = create_user_request(&mut write, &ctx, b"bad@", export, true).await;
    assert_eq!(refused(invalid), "Invalid email address.");
    let invalid = create_user_request(&mut write, &ctx, visitor, b"other", true).await;
    assert_eq!(refused(invalid), "Invalid action name.");
    let key = generate_user_request_key(&mut write, &ctx, id)
        .await
        .unwrap();
    assert_eq!(key.len(), 20);
    assert!(key.bytes().all(|byte| byte.is_ascii_alphanumeric()));
    let keyed = write.post(id).await.unwrap().unwrap();
    assert_eq!(keyed.status, "request-pending");
    assert_eq!(
        keyed.password,
        hyscribe_auth::wp_fast_hash(key.as_bytes()).as_bytes()
    );
    // A key that cannot be drawn leaves the request as it was.
    let none = || Err(std::io::Error::other("no randomness"));
    let failed = request_key(&mut write, &ctx, id, none).await;
    assert!(matches!(failed, Err(Error::Random(_))));
    assert_eq!(
        write.post(id).await.unwrap().unwrap().password,
        keyed.password
    );
    completed_request(&mut write, &ctx, id).await.unwrap();
    let admin = b"admin@default-install.test";
    let owned = create_user_request(&mut write, &ctx, admin, export, false)
        .await
        .unwrap();
    let owned = write.post(owned).await.unwrap().unwrap();
    assert_eq!(
        (owned.author, owned.status.as_str()),
        (1, "request-confirmed")
    );
    let completed = create_user_request(&mut write, &ctx, visitor, export, true).await;
    assert!(completed.unwrap() > id);
}

/// Every failed statement of creating and keying a request fails it.
#[tokio::test]
async fn creating_and_keying_a_request_return_each_database_error() {
    let request = b"reader@example.test";
    fails_at_each_step(
        async |_: &mut Write<'_>| (),
        async |write, ()| {
            let id =
                create_user_request(write, &ctx(), request, b"export_personal_data", true).await?;
            generate_user_request_key(write, &ctx(), id).await?;
            Ok(())
        },
    )
    .await;
}
