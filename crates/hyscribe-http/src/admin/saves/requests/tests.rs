// SPDX-License-Identifier: AGPL-3.0-or-later

//! The personal data saves against reference/writes/actions-privacy.php
//! and the messages of reference/mail/run.php.

use hyscribe_db::Connection;
use hyscribe_testkit::{fixture_database, writes::check_writes};
use sqlx::Connection as _;

use super::*;
use crate::admin::saves::tests::unread::Unread;
use crate::admin::saves::tests::{SITE, acted, asked, fields, turn, writer};
use crate::mail::tests::{mailed, php_mails, printed};

const ADD: &str = "action=add_export_personal_data_request&type_of_action=export_personal_data&username_or_email_for_privacy_request=visitor%40example.test&send_confirmation_email=1";
const CONFIRMED: &str = "action=add_remove_personal_data_request&type_of_action=remove_personal_data&username_or_email_for_privacy_request=admin";

/// wp-includes/user.php:4846,4943,5100. Only a pending request has a key,
/// and a request added confirmed has no confirmation timestamp.
#[tokio::test(flavor = "multi_thread")]
async fn privacy_writes_match_php() {
    let _turn = turn().await;
    let writer = writer().await.with_urls(vec![("siteurl", SITE.into())]);
    let db = fixture_database();
    let site = Unread::default();
    for case in ["add", "confirmed", "retry", "resend", "complete", "delete"] {
        let setup = async |conn: &mut Connection| {
            if matches!(case, "add" | "confirmed") {
                return Ok::<_, String>(0);
            }
            let mut w = writer.begin_on(conn).await.unwrap();
            let ctx = super::super::dashboard::context(1, SITE, SITE, site.constants());
            let id = create_user_request(
                &mut w,
                &ctx,
                b"visitor@example.test",
                b"export_personal_data",
                false,
            )
            .await
            .unwrap();
            w.commit().await.unwrap();
            Ok(id)
        };
        let action = async |conn: &mut Connection, id: u64| {
            let body = match case {
                "add" => ADD.into(),
                "confirmed" => CONFIRMED.into(),
                "retry" => {
                    format!("privacy_action_email_retry[-{id}]=&privacy_action_email_retry[1]=")
                }
                _ => format!("action={case}&request_id[]={id}"),
            };
            let form = fields(&body);
            let request = asked("/hs-admin/export-personal-data", &[], &form);
            let answer = acted(&writer, conn, (handle, &site), &request)
                .await
                .unwrap();
            let answer = answer.delivered(&site.outbox().mailer).await;
            let message = match case {
                "add" => "Confirmation request initiated successfully.",
                "confirmed" => "Request added successfully.",
                "retry" => "Confirmation request sent again successfully.",
                "resend" => "1 confirmation request re-sent successfully.",
                "complete" => "1 request marked as complete.",
                _ => "1 request deleted successfully.",
            };
            assert_eq!(answer.notices.len(), 1);
            assert_eq!(answer.notices[0].2, message);
            let mails = mailed();
            let sends = matches!(case, "add" | "retry" | "resend");
            assert_eq!(mails.len(), usize::from(sends));
            let mut w = writer.begin_on(conn).await.unwrap();
            let found = w
                .query_posts(&hyscribe_model::PostQuery {
                    post_types: vec!["user_request".into()],
                    statuses: ["request-confirmed", "request-completed", "request-pending"]
                        .map(|status| hyscribe_model::StatusFilter {
                            status: status.into(),
                            post_type: None,
                            author: None,
                        })
                        .into(),
                    limit: 2,
                    ..Default::default()
                })
                .await
                .unwrap();
            if case == "delete" {
                assert!(found.is_empty());
                assert!(w.post(id).await.unwrap().is_none());
                return Ok::<_, String>(());
            }
            assert_eq!(found.len(), 1);
            let stored = found[0].id;
            let row = w.post(stored).await.unwrap().unwrap();
            assert_eq!(row.guid, format!("{SITE}/?p={stored}").as_bytes());
            assert_eq!(row.content, b"[]");
            assert_eq!(row.date, row.date_gmt);
            assert_eq!(row.modified, row.modified_gmt);
            assert_eq!(row.author, u64::from(case == "confirmed"));
            let meta = hyscribe_write::options::get_metadata;
            let at = meta(
                &mut w,
                hyscribe_db::Meta::Post,
                stored,
                "_wp_user_request_completed_timestamp",
            )
            .await
            .unwrap();
            if sends {
                assert_eq!(row.status, "request-pending");
                let mail = &mails[0];
                let message = std::str::from_utf8(&mail.message).unwrap();
                let prefix = format!(
                    "{SITE}/wp-login.php?action=confirmaction&request_id={stored}&confirm_key="
                );
                let key = message
                    .split_once(&prefix)
                    .unwrap()
                    .1
                    .lines()
                    .next()
                    .unwrap();
                assert_eq!(key.len(), 20);
                assert!(hyscribe_auth::wp_verify_fast_hash(
                    key.as_bytes(),
                    &row.password
                ));
                let name = if case == "add" {
                    "privacy-add"
                } else {
                    "privacy-resend"
                };
                let php = php_mails(name);
                let ours = printed(name, &mails)[0]
                    .replace(key, "%key%")
                    .replace(&format!("request_id={stored}"), "request_id=%request%");
                if php.is_empty() {
                    let oracle = include_str!("../../../../../hyscribe-mail/tests/golden/mail.tsv");
                    let expected = oracle
                        .lines()
                        .find(|line| line.starts_with("user-request-export/plain\t"))
                        .unwrap();
                    assert_eq!(
                        ours,
                        expected
                            .replace("user-request-export", name)
                            .replace("o'neil@", "visitor@")
                    );
                } else {
                    assert_eq!(php, [ours]);
                }
            } else {
                assert!(row.password.is_empty());
                assert_eq!(
                    row.status,
                    if case == "complete" {
                        "request-completed"
                    } else {
                        "request-confirmed"
                    }
                );
            }
            assert_eq!(at.len(), usize::from(case == "complete"));
            if let Some(time) = at.first() {
                assert!((crate::now() - time.to_int()).abs() < 60);
            }
            Ok(())
        };
        let golden = format!("admin-privacy-{case}");
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../hyscribe-testkit/tests/golden/writes/{golden}.tsv"
        ));
        if path.exists() {
            check_writes(&db, &golden, setup, action).await.unwrap();
        } else {
            let options = sqlx::mysql::MySqlConnectOptions::new()
                .host(&db.host)
                .port(db.port)
                .database(&db.name)
                .username(&db.user)
                .password(db.password.expose());
            let mut conn = Connection::connect_with(&options).await.unwrap();
            let mut tx = conn.begin().await.unwrap();
            let id = setup(&mut tx).await.unwrap();
            action(&mut tx, id).await.unwrap();
            tx.rollback().await.unwrap();
        }
    }
}

/// wp-admin/includes/privacy-tools.php:113,147. An account can have no
/// address, or one wp_create_user_request() refuses after sanitize_email().
#[tokio::test(flavor = "multi_thread")]
async fn the_add_form_keeps_php_s_errors() {
    let _turn = turn().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let site = Unread::default();
    let ctx = super::super::dashboard::context(1, SITE, SITE, site.constants());
    let mut result = Outcome::default();
    added(&mut write, &ctx, &site, &mut result, Ok(0), true)
        .await
        .unwrap();
    assert_eq!(
        result.notices[0].2,
        "Unable to initiate confirmation request."
    );
    let (_, mut user) = write.user(1).await.unwrap().unwrap();
    for (login, email, messages) in [("nobody-here", "", 0), ("bad-mail", "bad", 1)] {
        user.email = email.into();
        write.insert_user(login.as_bytes(), &user).await.unwrap();
        let form = fields(&CONFIRMED.replace("=admin", &format!("={login}")));
        let request = asked("/hs-admin/erase-personal-data", &[], &form);
        result.notices.clear();
        add(&mut write, &ctx, &request, &site, &mut result)
            .await
            .unwrap();
        assert_eq!(result.notices.len(), messages);
        if messages != 0 {
            assert_eq!(result.notices[0].2, "Invalid email address.");
        }
    }
    write.rollback().await;
}
