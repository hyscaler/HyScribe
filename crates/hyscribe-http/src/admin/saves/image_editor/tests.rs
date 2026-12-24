// SPDX-License-Identifier: AGPL-3.0-or-later

//! The classic image editor's rows against the write oracle
//! (`reference/writes/actions-image-editor.php`): the metadata, the backups
//! and the attachment a save, a scale or a crop writes, over real files in
//! an uploads folder. What the requests answer and the files they leave are
//! checked in `admin/media/image_edits.rs`.

use std::sync::Arc;

use hyscribe_admin::actions::Asked;
use hyscribe_config::{Constants, ImageLimits};
use hyscribe_db::Connection;
use hyscribe_phpser::Value;
use hyscribe_testkit::fixture_database;
use hyscribe_testkit::writes::check_writes;
use sqlx::Executor as _;

use crate::admin::media::image_edits::{Case, cases, listing, seed_files, seed_sql};
use crate::admin::saves::tests::unread::Unread;
use crate::admin::saves::tests::{asked, fields, settled, turn, writer};
use crate::admin::saves::{Ajax, act, ajax_handler};

/// What the handler of `case` answers, as text, once each statement budget
/// short of it has failed: a failed action leaves no file in `dir`.
async fn answered(
    writer: &hyscribe_db::Writer,
    conn: &mut Connection,
    (site, dir): (&Unread, &std::path::Path),
    case: &Case,
) -> Result<String, String> {
    let (get, post) = (fields(""), fields(&case.body));
    let uri = "/hs-admin/admin-ajax";
    let asked = Asked {
        now: crate::now(),
        form: None,
        ..asked(uri, &get, &post)
    };
    let handler = ajax_handler(case.action.as_bytes()).unwrap();
    let kept = listing(dir);
    let answer = settled(async |budget| {
        let mut write = writer.begin_on(conn).await;
        if let Ok(write) = &mut write {
            write.fail_after(budget);
        }
        let answer = act(write, handler, &asked, site).await;
        if answer.is_err() {
            assert_eq!(
                listing(dir),
                kept,
                "{} after {budget} statements",
                case.name
            );
        }
        answer
    })
    .await;
    match answer {
        Ok(Ajax::Json(text)) => Ok(text),
        Ok(other) => Ok(format!("{other:?}")),
        Err(err) => Err(format!("{}: {err:?}", case.name)),
    }
}

/// What PHP's answer of each case comes to in this port's `Ajax`.
fn expected(name: &str) -> String {
    let saved = |size: &str, thumbnail: &str| {
        format!(
            "ImageSaved(Saved {{ id: 9301, scale: false, size: {size}, thumbnail: {thumbnail} }})"
        )
    };
    let said = |text: &str| text.to_string();
    match name {
        "image-editor-save" | "image-editor-save-twice" | "image-editor-save-kept-backup" => {
            saved("Some((480, 640))", "Some(false)")
        }
        "image-editor-save-full" => saved("Some((200, 160))", "Some(true)"),
        "image-editor-save-nothumb" | "image-editor-save-nothumb-separate" => {
            saved("Some((480, 640))", "None")
        }
        "image-editor-save-no-target" => saved("None", "None"),
        "image-editor-save-empty-history" => saved("Some((640, 480))", "Some(false)"),
        "image-editor-save-thumbnail-only" => saved("None", "Some(false)"),
        "image-editor-save-nothing" => said(
            r#"{"success":false,"data":{"error":"Nothing to save, the image has not changed."}}"#,
        ),
        "image-editor-scale" => said(
            "ImageSaved(Saved { id: 9301, scale: true, size: Some((320, 240)), thumbnail: None })",
        ),
        "image-editor-scale-none" => {
            said("ImageSaved(Saved { id: 9301, scale: true, size: None, thumbnail: None })")
        }
        "image-editor-scale-larger" => said(
            "ImageEditor(9301, Error(\"Images cannot be scaled to a size larger than the original.\"))",
        ),
        "image-editor-scale-ratio" => said(
            "ImageEditor(9301, Error(\"Error while saving the scaled image. Please reload the page and try again.\"))",
        ),
        "crop-image-site-icon" | "crop-image-site-icon-again" => said("SiteIcon"),
        _ => said("Attachment"),
    }
}

/// Each case writes PHP's rows, and answers as PHP's.
#[tokio::test(flavor = "multi_thread")]
async fn the_editor_s_saves_write_the_rows_php_does() {
    let _turn = turn().await;
    let writer = &writer().await;
    for case in cases() {
        let dir = tempfile::tempdir().unwrap();
        let limits = ImageLimits::default();
        let uploads = crate::Uploads::new(dir.path().into(), 8 << 20, limits);
        let site = Unread(Constants::default(), false, None, Some(Arc::new(uploads)));
        let setup = async |conn: &mut Connection| {
            seed_files(case.seed, dir.path());
            // The address PHP answers as under the oracle's constants.
            let sql = format!(
                "UPDATE wp_options SET option_value = 'http://127.0.0.1:8081' \
                 WHERE option_name IN ('siteurl', 'home');\n{}",
                seed_sql(case.seed)
            );
            let sql = sqlx::AssertSqlSafe(sql);
            let done = conn.execute(sqlx::raw_sql(sql)).await;
            done.map(|_| ()).map_err(|err| err.to_string())
        };
        let act = async |conn: &mut Connection, ()| {
            let answer = answered(writer, conn, (&site, dir.path()), &case).await?;
            let wanted = expected(case.name);
            match answer.starts_with(&wanted) {
                true => Ok(()),
                false => Err(format!("{}: {answer} is not {wanted}", case.name)),
            }
        };
        let checked = match case.separately {
            true => {
                within_separately(check_writes(&fixture_database(), case.name, setup, act)).await
            }
            false => check_writes(&fixture_database(), case.name, setup, act).await,
        };
        checked.unwrap_or_else(|differences| panic!("{differences}"));
    }
}

/// `future` with a filter that turns the editor's thumbnail settings on.
async fn within_separately<T>(future: impl Future<Output = T>) -> T {
    struct Separately;
    impl hyscribe_model::hooks::Dispatch for Separately {
        fn attached(&self, hook: &str) -> bool {
            hook == "image_edit_thumbnails_separately"
        }
        fn filter(&self, _: &str, _: Value, _: &[Value]) -> Value {
            Value::Bool(true)
        }
        fn action(&self, _: &str, _: &[Value]) {}
    }
    let dispatch: Arc<dyn hyscribe_model::hooks::Dispatch> = Arc::new(Separately);
    hyscribe_model::hooks::within(Some(dispatch), future).await
}
