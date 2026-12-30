// SPDX-License-Identifier: AGPL-3.0-or-later

//! The jobs against the write oracle's goldens
//! (`reference/writes/actions-cron.php`): each setup writes what PHP's
//! does, and the job, run with no user, must write PHP's rows.

use std::sync::Arc;

use super::*;
use hyscribe_db::{Connection, Writer};
use hyscribe_model::hooks::{Dispatch, within};
use hyscribe_testkit::hooks::Recorder;
use std::result::Result as StdResult;

use crate::options::{Autoload, add_metadata, add_option, set_transient, update_metadata};
use crate::posts::tests::{act, check, future_post, insert_post, oracle_post, shown};
use crate::posts::{PostArgs, wp_delete_post, wp_publish_post, wp_trash_post};
use crate::tests::{MISSING, ONE_AT_A_TIME, admin, fails_at_each_step, rolled_back, text, writer};

/// PHP's `HYSCRIBE_CRON_OLD`: a time long past.
pub(crate) const OLD: i64 = 1_000_000_000;

/// Cron's request: no user, now.
pub(crate) fn cron() -> Context {
    Context { user: 0, ..admin() }
}

/// Runs `sql` with `binds` on the oracle's connection.
async fn raw(conn: &mut Connection, sql: &str, binds: &[&str]) -> StdResult<(), String> {
    let query = binds
        .iter()
        .fold(sqlx::query(sqlx::AssertSqlSafe(sql)), |q, b| q.bind(*b));
    query.execute(&mut *conn).await.map(drop).map_err(shown)
}

/// `$cron_missed()`: a post scheduled for 2030 moved to 2026-01-01, with
/// its event.
pub(crate) async fn missed(writer: &Writer, conn: &mut Connection) -> StdResult<u64, String> {
    let id = insert_post(writer, conn, future_post()).await?;
    let date = "2026-01-01 10:00:00";
    let sql = "UPDATE wp_posts SET post_date = ?, post_date_gmt = ? WHERE ID = ?";
    raw(conn, sql, &[date, date, &id.to_string()]).await?;
    act(writer, conn, &admin(), async |w, ctx| {
        wp_clear_scheduled_hook(w, "publish_future_post", &args(Some(id))).await?;
        wp_schedule_single_event(
            w,
            (ctx.now, 1_767_261_600),
            "publish_future_post",
            &args(Some(id)),
        )
        .await
    })
    .await?;
    Ok(id)
}

/// `$cron_comment( $id, $approved, $trashed )`.
async fn comment(
    conn: &mut Connection,
    id: u64,
    approved: &str,
    trashed: i64,
) -> StdResult<(), String> {
    let sql = "INSERT INTO wp_comments (comment_ID, comment_post_ID, comment_author, \
               comment_date, comment_date_gmt, comment_content, comment_approved) VALUES \
               (?, 1, 'A reader', '2026-01-01 00:00:00', '2026-01-01 00:00:00', 'A comment.', ?)";
    raw(conn, sql, &[&id.to_string(), approved]).await?;
    let meta = "INSERT INTO wp_commentmeta (comment_id, meta_key, meta_value) VALUES (?, ?, ?)";
    let id = id.to_string();
    raw(conn, meta, &[&id, "_wp_trash_meta_status", "1"]).await?;
    raw(
        conn,
        meta,
        &[&id, "_wp_trash_meta_time", &trashed.to_string()],
    )
    .await
}

/// `$cron_trash()`.
pub(crate) async fn trash(writer: &Writer, conn: &mut Connection) -> StdResult<(), String> {
    let ctx = admin();
    let old = insert_post(writer, conn, oracle_post("publish")).await?;
    act(writer, conn, &ctx, async |w, ctx| {
        wp_trash_post(w, ctx, old).await?;
        let (time, any) = (Value::Int(OLD), Value::String(Vec::new()));
        update_metadata(w, Meta::Post, old, "_wp_trash_meta_time", &time, &any).await?;
        Ok(())
    })
    .await?;
    let recent = insert_post(writer, conn, oracle_post("publish")).await?;
    act(writer, conn, &ctx, async |w, ctx| {
        wp_trash_post(w, ctx, recent).await
    })
    .await?;
    let restored = insert_post(writer, conn, oracle_post("publish")).await?;
    act(writer, conn, &ctx, async |w, _| {
        let time = Value::Int(OLD);
        add_metadata(
            w,
            Meta::Post,
            restored,
            "_wp_trash_meta_status",
            &text("publish"),
            false,
        )
        .await?;
        add_metadata(w, Meta::Post, restored, "_wp_trash_meta_time", &time, false).await?;
        add_metadata(w, Meta::Post, MISSING, "_wp_trash_meta_time", &time, false).await?;
        Ok(())
    })
    .await?;
    comment(conn, 901, "trash", OLD).await?;
    comment(conn, 902, "1", OLD).await?;
    comment(conn, 903, "trash", crate::now()).await
}

/// `$cron_transients()`.
pub(crate) async fn transients(writer: &Writer, conn: &mut Connection) -> StdResult<(), String> {
    act(writer, conn, &admin(), async |w, _| {
        set_transient(w, "oracle_old", &text("old"), 3_600).await?;
        set_transient(w, "oracle_fresh", &text("fresh"), 3_600).await?;
        // set_site_transient() on a single site: the timeout, then the value.
        let off = Some(Autoload::Off);
        let timeout = Value::Int(crate::now() + 3_600);
        add_option(w, "_site_transient_timeout_oracle_site_old", &timeout, off).await?;
        add_option(w, "_site_transient_oracle_site_old", &text("old"), off).await?;
        add_option(w, "_transient_oracle_lone", &text("lone"), None).await?;
        Ok(())
    })
    .await?;
    let sql = "UPDATE wp_options SET option_value = '1000000000' WHERE option_name IN \
               ('_transient_timeout_oracle_old', '_site_transient_timeout_oracle_site_old')";
    raw(conn, sql, &[]).await
}

#[tokio::test]
async fn posts_are_published_as_php_publishes_them() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = &writer().await;
    // These goldens were recorded as user 1.
    let publish = async |conn: &mut Connection, id: u64| {
        act(writer, conn, &admin(), async |w, ctx| {
            wp_publish_post(w, ctx, id, None).await
        })
        .await
    };
    let future = async |conn: &mut Connection| insert_post(writer, conn, future_post()).await;
    check("publish-future-post", future, publish).await;
    let uncategorized = async |conn: &mut Connection| {
        let id = insert_post(writer, conn, oracle_post("draft")).await?;
        act(writer, conn, &admin(), async |w, _| {
            Ok(w.remove_relationships(id, &[1]).await?)
        })
        .await?;
        Ok(id)
    };
    check("publish-uncategorized-draft", uncategorized, publish).await;
    let page = PostArgs {
        post_type: "page".into(),
        ..oracle_post("draft")
    };
    let page = async |conn: &mut Connection| insert_post(writer, conn, page).await;
    check("publish-draft-page", page, publish).await;
}

#[tokio::test]
async fn publishing_what_is_missing_published_or_unported_writes_nothing() {
    rolled_back(async |w| {
        let ctx = cron();
        wp_publish_post(w, &ctx, MISSING, None).await.unwrap();
        wp_publish_post(w, &ctx, 1, None).await.unwrap();
        // No default category: a published draft stays without one.
        let zero = text("0");
        crate::options::update_option(w, "default_category", &zero, None)
            .await
            .unwrap();
        let admin = admin();
        let id = crate::posts::wp_insert_post(w, &admin, oracle_post("draft"));
        let id = id.await.unwrap();
        w.remove_relationships(id, &[1]).await.unwrap();
        wp_publish_post(w, &ctx, id, None).await.unwrap();
        assert_eq!(
            w.object_terms(id, "category").await.unwrap(),
            [] as [(u64, u64); 0]
        );
        // An attachment is not a ported type.
        let post = w.post(1).await.unwrap().unwrap();
        let attachment = hyscribe_db::PostFields {
            post_type: "attachment".into(),
            status: "inherit".into(),
            ..post
        };
        let id = w.insert_post(&attachment).await.unwrap();
        let refused = wp_publish_post(w, &ctx, id, None).await;
        assert!(matches!(refused, Err(crate::Error::Unported(_))));
    })
    .await;
}

#[tokio::test]
async fn missed_posts_are_published_and_early_events_moved_as_php_does() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = &writer().await;
    let publish = async |conn: &mut Connection, id: u64| {
        act(writer, conn, &cron(), async |w, ctx| {
            check_and_publish_future_post(w, ctx, id, &[]).await
        })
        .await
    };
    check(
        "cron-publish-missed",
        async |conn| missed(writer, conn).await,
        publish,
    )
    .await;
    let early = async |conn: &mut Connection| {
        let id = insert_post(writer, conn, future_post()).await?;
        act(writer, conn, &admin(), async |w, ctx| {
            wp_clear_scheduled_hook(w, "publish_future_post", &args(Some(id))).await?;
            wp_schedule_single_event(w, (ctx.now, OLD), "publish_future_post", &args(Some(id)))
                .await
        })
        .await?;
        Ok(id)
    };
    check("cron-publish-early", early, publish).await;
}

#[tokio::test]
async fn posts_not_scheduled_are_left_alone() {
    rolled_back(async |w| {
        let ctx = cron();
        check_and_publish_future_post(w, &ctx, MISSING, &[])
            .await
            .unwrap();
        // The sample page is published.
        check_and_publish_future_post(w, &ctx, 2, &[])
            .await
            .unwrap();
        assert_eq!(w.post(2).await.unwrap().unwrap().status, "publish");
    })
    .await;
}

#[tokio::test]
async fn the_trash_is_emptied_as_php_does() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = &writer().await;
    check(
        "cron-scheduled-delete",
        async |conn| trash(writer, conn).await,
        async |conn, ()| {
            act(writer, conn, &cron(), async |w, ctx| {
                wp_scheduled_delete(w, ctx, None, &[]).await
            })
            .await
        },
    )
    .await;
}

#[tokio::test]
async fn expired_transients_are_deleted_as_php_does() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = &writer().await;
    check(
        "cron-expired-transients",
        async |conn| transients(writer, conn).await,
        async |conn, ()| {
            act(writer, conn, &cron(), async |w, ctx| {
                Ok(w.delete_expired_transients(ctx.now).await?)
            })
            .await
        },
    )
    .await;
}

#[tokio::test]
async fn old_auto_drafts_are_deleted_as_php_does() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = &writer().await;
    let setup = async |conn: &mut Connection| {
        let old = insert_post(writer, conn, oracle_post("auto-draft")).await?;
        insert_post(writer, conn, oracle_post("auto-draft")).await?;
        let sql = "UPDATE wp_posts SET post_date = '2020-01-01 00:00:00' WHERE ID = ?";
        raw(conn, sql, &[&old.to_string()]).await
    };
    check("cron-auto-drafts", setup, async |conn, ()| {
        act(writer, conn, &cron(), async |w, ctx| {
            wp_delete_auto_drafts(w, ctx, &[]).await
        })
        .await
    })
    .await;
}

#[tokio::test]
async fn stale_privacy_requests_fail_as_php_s_do() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = &writer().await;
    let setup = async |conn: &mut Connection| {
        let requests = [
            (
                "export_personal_data",
                "request-pending",
                "2020-01-01 00:00:00",
            ),
            (
                "remove_personal_data",
                "request-pending",
                "2999-01-01 00:00:00",
            ),
            (
                "remove_personal_data-2",
                "request-confirmed",
                "2020-01-01 00:00:00",
            ),
        ];
        for (name, status, modified) in requests {
            let sql = "INSERT INTO wp_posts (post_author, post_date, post_date_gmt, \
                       post_content, post_title, post_excerpt, post_status, post_password, \
                       post_name, to_ping, pinged, post_modified, post_modified_gmt, \
                       post_content_filtered, post_type, comment_status, ping_status) VALUES \
                       (0, '2020-01-01 00:00:00', '2020-01-01 00:00:00', '[]', \
                       'reader@example.test', '', ?, 'a-request-key', ?, '', '', ?, ?, '', \
                       'user_request', 'closed', 'closed')";
            raw(conn, sql, &[status, name, modified, modified]).await?;
        }
        Ok(())
    };
    check("cron-privacy-requests", setup, async |conn, ()| {
        act(writer, conn, &cron(), async |w, ctx| {
            wp_privacy_personal_data_cleanup_requests(w, ctx).await
        })
        .await
    })
    .await;
}

/// `user_request_key_expiration` sets how long a pending request may wait,
/// read as `(int)` reads it.
#[tokio::test(flavor = "multi_thread")]
async fn the_key_expiration_filter_sets_when_a_request_fails() {
    rolled_back(async |w| {
        let ctx = cron();
        let request = PostArgs {
            title: b"reader@example.test".to_vec(),
            content: b"[]".to_vec(),
            status: "request-pending".into(),
            post_type: "user_request".into(),
            ..PostArgs::default()
        };
        let id = crate::posts::wp_insert_post(w, &ctx, request)
            .await
            .unwrap();
        wp_privacy_personal_data_cleanup_requests(w, &ctx)
            .await
            .unwrap();
        let status = async |w: &mut Write<'_>| w.post(id).await.unwrap().unwrap().status;
        assert_eq!(status(w).await, "request-pending");
        let recorder = Recorder::new(&[("user_request_key_expiration", text("-3600"))], &[]);
        let dispatch: Arc<dyn Dispatch> = recorder.clone();
        let cleaned = wp_privacy_personal_data_cleanup_requests(w, &ctx);
        within(Some(dispatch), cleaned).await.unwrap();
        assert_eq!(status(w).await, "request-failed");
        let asked = recorder.fired();
        assert_eq!(asked[0].0, "user_request_key_expiration");
        assert_eq!(asked[0].1, Value::Int(DAY));
    })
    .await;
}

/// `wp_privacy_export_expiration` sets how old an export file may be.
#[test]
fn the_export_expiration_filter_sets_how_long_files_are_kept() {
    let uploads = folder("expiration");
    let exports = uploads.join("wp-personal-data-exports");
    let now = crate::now();
    file(&exports.join("older.zip"), now, 11);
    file(&exports.join("newer.zip"), now, 9);
    let answers = [("wp_privacy_export_expiration", Value::Int(10))];
    let (_, asked) = hyscribe_testkit::hooks::recorded(&answers, || {
        wp_privacy_delete_old_export_files(&uploads, now);
    });
    assert!(!exports.join("older.zip").exists() && exports.join("newer.zip").exists());
    assert_eq!(asked[0].1, Value::Int(3 * DAY));
    std::fs::remove_dir_all(&uploads).unwrap();
}

#[tokio::test]
async fn each_job_stops_at_a_database_error() {
    let any = Value::String(Vec::new());
    let ctx = cron();
    let auto_draft = PostArgs {
        date: "2020-01-01 00:00:00".into(),
        ..oracle_post("auto-draft")
    };
    let request = PostArgs {
        title: b"reader@example.test".to_vec(),
        content: b"[]".to_vec(),
        status: "request-pending".into(),
        post_type: "user_request".into(),
        date: "2020-01-01 00:00:00".into(),
        ..PostArgs::default()
    };
    fails_at_each_step(
        async |w| {
            let ctx = admin();
            let old = crate::posts::wp_insert_post(w, &ctx, oracle_post("publish")).await;
            let old = old.unwrap();
            wp_trash_post(w, &ctx, old).await.unwrap();
            let time = Value::Int(OLD);
            let key = "_wp_trash_meta_time";
            update_metadata(w, Meta::Post, old, key, &time, &any)
                .await
                .unwrap();
            add_metadata(w, Meta::Post, MISSING, key, &time, false)
                .await
                .unwrap();
            let comments = comments::Context {
                now: ctx.now,
                home: &ctx.home,
                empty_trash_days: ctx.constants.empty_trash_days,
            };
            comments::trash_comment(w, comments, 1).await.unwrap();
            update_metadata(w, Meta::Comment, 1, key, &time, &any)
                .await
                .unwrap();
            add_metadata(w, Meta::Comment, MISSING, key, &time, false)
                .await
                .unwrap();
            for args in [auto_draft.clone(), request.clone()] {
                crate::posts::wp_insert_post(w, &ctx, args).await.unwrap();
            }
        },
        async |w, ()| {
            wp_scheduled_delete(w, &ctx, None, &[]).await?;
            w.delete_expired_transients(ctx.now).await?;
            wp_delete_auto_drafts(w, &ctx, &[]).await?;
            wp_privacy_personal_data_cleanup_requests(w, &ctx).await
        },
    )
    .await;
    fails_at_each_step(
        async |w| {
            let id = crate::posts::wp_insert_post(w, &admin(), future_post()).await;
            id.unwrap()
        },
        async |w, id| check_and_publish_future_post(w, &ctx, id, &[]).await,
    )
    .await;
    fails_at_each_step(
        async |w| {
            let id = crate::posts::wp_insert_post(w, &admin(), oracle_post("draft")).await;
            let id = id.unwrap();
            w.remove_relationships(id, &[1]).await.unwrap();
            id
        },
        async |w, id| wp_publish_post(w, &ctx, id, None).await,
    )
    .await;
}

/// A new folder of `name` in the system's temporary folder.
fn folder(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("hyscribe-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

/// A file at `path` last changed `age` seconds before `now`.
fn file(path: &Path, now: i64, age: i64) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let file = std::fs::File::create(path).unwrap();
    let time = UNIX_EPOCH + std::time::Duration::from_secs((now - age) as u64);
    file.set_modified(time).unwrap();
}

#[test]
fn export_files_older_than_three_days_are_deleted() {
    let uploads = folder("exports");
    let exports = uploads.join("wp-personal-data-exports");
    let now = crate::now();
    let old = 3 * DAY + 1;
    for name in [
        "old.zip",
        "index.php",
        ".hidden",
        "nested/old.html",
        "nested/index.php",
        "nested/.hidden/old.zip",
    ] {
        file(&exports.join(name), now, old);
    }
    file(&exports.join("new.zip"), now, 3 * DAY);
    file(&uploads.join("outside.zip"), now, old);
    #[cfg(unix)]
    std::os::unix::fs::symlink(&uploads, exports.join("link")).unwrap();
    wp_privacy_delete_old_export_files(&uploads, now);
    let left = |name: &str| exports.join(name).exists();
    assert!(!left("old.zip") && !left("nested/old.html") && !left("nested/index.php"));
    assert!(left("index.php") && left(".hidden") && left("nested/.hidden/old.zip"));
    assert!(left("new.zip") && uploads.join("outside.zip").exists());
    // A missing folder deletes nothing.
    wp_privacy_delete_old_export_files(&uploads.join("missing"), now);
    std::fs::remove_dir_all(&uploads).unwrap();
}

#[test]
fn files_are_listed_a_hundred_folders_deep() {
    let top = folder("deep");
    let mut deepest = top.clone();
    for _ in 0..100 {
        deepest = deepest.join("d");
    }
    file(&top.join("a/b.zip"), 0, 0);
    file(&deepest.join("lost.zip"), 0, 0);
    assert_eq!(list_files(&top, 100, &[]), [top.join("a/b.zip")]);
    assert_eq!(list_files(&top, 0, &[]), Vec::<PathBuf>::new());
    std::fs::remove_dir_all(&top).unwrap();
}

#[tokio::test]
async fn the_jobs_keep_to_php_s_ages() {
    rolled_back(async |w| {
        let ctx = cron();
        // A post is published at its very time.
        let admin = admin();
        let id = crate::posts::wp_insert_post(w, &admin, future_post());
        let id = id.await.unwrap();
        let at = Context {
            now: 1_893_492_000,
            ..cron()
        };
        check_and_publish_future_post(w, &at, id, &[])
            .await
            .unwrap();
        assert_eq!(w.post(id).await.unwrap().unwrap().status, "publish");
        // A comment two days in the trash stays; one past thirty days goes.
        let comments = comments::Context {
            now: ctx.now,
            home: &ctx.home,
            empty_trash_days: ctx.constants.empty_trash_days,
        };
        comments::trash_comment(w, comments, 1).await.unwrap();
        let key = "_wp_trash_meta_time";
        let any = Value::String(Vec::new());
        for (age, kept) in [(2 * DAY, true), (30 * DAY + 1, false)] {
            let time = Value::Int(ctx.now - age);
            update_metadata(w, Meta::Comment, 1, key, &time, &any)
                .await
                .unwrap();
            wp_scheduled_delete(w, &ctx, None, &[]).await.unwrap();
            assert_eq!(w.comment(1).await.unwrap().is_some(), kept);
        }
        // A request changed two hours ago stays pending; a day and more fails.
        let zone = wp_timezone(w).await.unwrap();
        for (age, status) in [(7_200, "request-pending"), (DAY + 10, "request-failed")] {
            let request = PostArgs {
                title: b"reader@example.test".to_vec(),
                status: "request-pending".into(),
                post_type: "user_request".into(),
                date: format_unix(MYSQL, ctx.now - age, zone),
                ..PostArgs::default()
            };
            let id = crate::posts::wp_insert_post(w, &admin, request)
                .await
                .unwrap();
            wp_privacy_personal_data_cleanup_requests(w, &ctx)
                .await
                .unwrap();
            assert_eq!(w.post(id).await.unwrap().unwrap().status, status);
            // wp_delete_post() trashes only posts and pages.
            assert!(wp_delete_post(w, &ctx, id, false).await.unwrap());
            assert!(w.post(id).await.unwrap().is_none());
        }
    })
    .await;
}

/// A store of files that records what it is given and what it deletes.
#[derive(Default)]
pub(crate) struct Recorded {
    pub(crate) kept: std::sync::Mutex<Vec<(Vec<u8>, Vec<u8>)>>,
    pub(crate) deleted: std::sync::Mutex<Vec<(Vec<u8>, Vec<u8>)>>,
}

impl Files for Recorded {
    fn keep(&self, files: Vec<(Vec<u8>, Vec<u8>)>) {
        self.kept.lock().unwrap().extend(files);
    }

    fn settle(&self, committed: bool) {
        let kept = std::mem::take(&mut *self.kept.lock().unwrap());
        if committed {
            self.deleted.lock().unwrap().extend(kept);
        }
    }
}

/// `wp_delete_post()` hands a trashed attachment to `wp_delete_attachment()`
/// when the trash is emptied, and a comment in the trash goes as well; the
/// next run finds nothing, and with no store of files the job stops.
#[tokio::test]
async fn an_expired_trashed_attachment_is_deleted_with_its_files() {
    rolled_back(async |w| {
        let ctx = cron();
        let args = PostArgs {
            title: b"A file".to_vec(),
            mime_type: "image/png".into(),
            ..PostArgs::default()
        };
        let id = crate::posts::wp_insert_attachment(w, &ctx, args, "2026/05/a.png")
            .await
            .unwrap();
        assert!(wp_trash_post(w, &ctx, id).await.unwrap());
        let (time, any) = (Value::Int(OLD), Value::String(Vec::new()));
        update_metadata(w, Meta::Post, id, "_wp_trash_meta_time", &time, &any)
            .await
            .unwrap();
        // The fixture's first comment, trashed and expired.
        let comment = comments::Context {
            now: ctx.now,
            home: &ctx.home,
            empty_trash_days: ctx.constants.empty_trash_days,
        };
        comments::trash_comment(w, comment, 1).await.unwrap();
        update_metadata(w, Meta::Comment, 1, "_wp_trash_meta_time", &time, &any)
            .await
            .unwrap();
        // No store to take the files: the job stops, and its action rolls back.
        let refused = wp_scheduled_delete(w, &ctx, None, &[]).await;
        assert!(matches!(refused, Err(Error::Unported(_))), "{refused:?}");
        let files = Recorded::default();
        wp_scheduled_delete(w, &ctx, Some(&files), &[])
            .await
            .unwrap();
        assert!(w.post(id).await.unwrap().is_none());
        assert!(w.comment(1).await.unwrap().is_none());
        let kept = files.kept.lock().unwrap().clone();
        assert_eq!(kept.last(), Some(&(b"2026/05/a.png".to_vec(), Vec::new())));
        // Another run has nothing left to delete.
        files.kept.lock().unwrap().clear();
        wp_scheduled_delete(w, &ctx, Some(&files), &[])
            .await
            .unwrap();
        assert!(files.kept.lock().unwrap().is_empty());
    })
    .await;
}

/// An attachment whose files cannot be listed stops the job, and nothing is
/// given to the store.
#[tokio::test]
async fn an_attachment_whose_files_are_not_ported_stops_the_job() {
    rolled_back(async |w| {
        let ctx = cron();
        let args = PostArgs {
            title: b"A file".to_vec(),
            mime_type: "image/png".into(),
            ..PostArgs::default()
        };
        let id = crate::posts::wp_insert_attachment(w, &ctx, args, "2026/05/a.png")
            .await
            .unwrap();
        assert!(wp_trash_post(w, &ctx, id).await.unwrap());
        let (time, any) = (Value::Int(OLD), Value::String(Vec::new()));
        update_metadata(w, Meta::Post, id, "_wp_trash_meta_time", &time, &any)
            .await
            .unwrap();
        let absolute = Value::String(b"/srv/a.png".to_vec());
        update_metadata(w, Meta::Post, id, "_wp_attached_file", &absolute, &any)
            .await
            .unwrap();
        let files = Recorded::default();
        let stopped = wp_scheduled_delete(w, &ctx, Some(&files), &[]).await;
        assert!(matches!(stopped, Err(Error::Unported(_))), "{stopped:?}");
        assert!(files.kept.lock().unwrap().is_empty());
    })
    .await;
}

/// A due post of an extension's type whose posts are not written is not
/// published, and the job says why.
#[tokio::test]
async fn a_due_post_of_a_type_not_ported_is_refused() {
    use crate::posts::{wp_insert_post_data, wp_insert_registered_post};
    rolled_back(async |w| {
        let kind = PostType::registered("ext_refused", &Value::Array(Vec::new())).unwrap();
        let given = PostArgs {
            post_type: "ext_refused".into(),
            ..future_post()
        };
        let prepared = wp_insert_post_data(w, &admin(), given, &kind).await;
        let inserted = wp_insert_registered_post(w, &admin(), prepared.unwrap(), &[]).await;
        let (id, _) = inserted.unwrap();
        let due = Context {
            now: 1_893_492_000,
            ..cron()
        };
        let own = [("ext_refused".to_string(), Err(Error::Unported("a type")))];
        let refused = check_and_publish_future_post(w, &due, id, &own).await;
        assert!(matches!(refused, Err(Error::Unported(_))), "{refused:?}");
        assert_eq!(w.post(id).await.unwrap().unwrap().status, "future");
        let own = [("ext_refused".to_string(), Ok(kind))];
        let published = check_and_publish_future_post(w, &due, id, &own).await;
        assert!(published.is_ok(), "{published:?}");
        assert_eq!(w.post(id).await.unwrap().unwrap().status, "publish");
    })
    .await;
}

/// A core type is no extension's, and one nobody registers, or whose posts
/// are not written, is refused.
#[test]
fn a_post_s_type_is_core_s_an_extension_s_or_refused() {
    let of = |name: &str| PostType::registered(name, &Value::Array(Vec::new()));
    let own = [
        ("ext_first".to_string(), of("ext_first")),
        ("ext_ticket".to_string(), of("ext_ticket")),
        ("ext_refused".to_string(), Err(Error::Unported("refused"))),
    ];
    for core in ["post", "page"] {
        assert!(registered(&own, core).unwrap().is_none(), "{core}");
    }
    for (name, its) in &own[..2] {
        let found = registered(&own, name).unwrap().unwrap();
        assert!(std::ptr::eq(found, its.as_ref().unwrap()), "{name}");
    }
    for name in ["ext_refused", "ext_gone", ""] {
        assert!(registered(&own, name).is_err(), "{name}");
    }
}

/// Posts of a type nobody registers stay, trashed or never saved.
#[tokio::test]
async fn posts_of_an_unknown_type_are_not_deleted() {
    rolled_back(async |w| {
        let old = Context {
            now: OLD,
            ..admin()
        };
        let mut ids = Vec::new();
        for status in ["publish", "auto-draft"] {
            let id = crate::posts::wp_insert_post(w, &old, oracle_post(status));
            let id = id.await.unwrap();
            if status == "publish" {
                wp_trash_post(w, &old, id).await.unwrap();
            }
            let mut post = w.post(id).await.unwrap().unwrap();
            post.post_type = "ext_gone".into();
            post.date = "2001-01-01 00:00:00".into();
            w.update_post(id, &post).await.unwrap();
            ids.push(id);
        }
        let trashed = w.posts_trashed_before(OLD + 1).await.unwrap();
        assert!(trashed.contains(&ids[0]), "{trashed:?}");
        let drafts = w.old_auto_draft_ids(crate::now()).await.unwrap();
        assert!(drafts.contains(&ids[1]), "{drafts:?}");
        wp_scheduled_delete(w, &cron(), None, &[]).await.unwrap();
        wp_delete_auto_drafts(w, &cron(), &[]).await.unwrap();
        for id in ids {
            assert!(w.post(id).await.unwrap().is_some(), "{id}");
        }
    })
    .await;
}
