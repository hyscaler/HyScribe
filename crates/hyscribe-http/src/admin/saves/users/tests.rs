// SPDX-License-Identifier: AGPL-3.0-or-later

//! The users list's deletion and password reset links against the write
//! oracle.

use hyscribe_db::{Connection, UserFields};
use hyscribe_testkit::fixture_database;
use hyscribe_testkit::writes::check_writes;
use hyscribe_write::posts::{PostArgs, wp_insert_post};
use hyscribe_write::users::{UserData, wp_insert_user};

use super::super::tests::{
    Request, SITE, answered, new_user, php_answer, redirected, turn, writer,
};
use super::*;
use crate::mail::tests::{failing, mailed};

fn dodelete(post: &str) -> Request<'_> {
    Request {
        screen: "users",
        action: b"dodelete",
        get: "",
        post,
        user: 1,
    }
}

/// `users.php`'s deletion writes PHP's rows and answers as PHP: a user
/// deleted with their post, another whose post passes to user 1, and user
/// 1 kept; a request with no option chosen goes back to the confirmation
/// page with its error and nonce, one that passes content to no user is
/// not ported, and an option PHP knows not deletes no one.
#[tokio::test(flavor = "multi_thread")]
async fn deletions_are_php_s() {
    let _turn = turn().await;
    let writer = writer().await;
    let setup = async |conn: &mut Connection| {
        let deleted = new_user(&writer, conn, "oracle-deleted", "author").await;
        let heir = new_user(&writer, conn, "oracle-heir", "author").await;
        let mut write = writer.begin_on(conn).await.unwrap();
        let ctx = hyscribe_write::posts::Context {
            can_publish: true,
            ..context(1, SITE, SITE, Default::default())
        };
        for (title, author) in [("Deleted post", deleted), ("Passed post", heir)] {
            let post = PostArgs {
                author: Some(author),
                title: title.into(),
                content: b"Text.".to_vec(),
                status: "publish".into(),
                ..PostArgs::default()
            };
            wp_insert_post(&mut write, &ctx, post).await.unwrap();
        }
        write.commit().await.unwrap();
        Ok::<_, String>((deleted, heir))
    };
    let action = async |conn: &mut Connection, (deleted, heir): (u64, u64)| {
        for post in [
            format!("users[]={deleted}"),
            format!("users[]={deleted}&delete_option="),
        ] {
            let to = redirected(&writer, conn, &dodelete(&post)).await;
            let expected = format!(
                "{SITE}/hs-admin/users?action=delete\
                 &users%5B0%5D={deleted}&error=true&_wpnonce=nonce-bulk-users"
            );
            assert_eq!(to, expected, "{post}");
        }
        let both = format!("users[]={deleted}&users[]={heir}");
        let to = redirected(&writer, conn, &dodelete(&both)).await;
        let expected = format!(
            "{SITE}/hs-admin/users?action=delete\
             &users%5B0%5D={deleted}&users%5B1%5D={heir}&error=true&_wpnonce=nonce-bulk-users"
        );
        assert_eq!(to, expected);
        for post in [
            format!("users[]={deleted}&wp_http_referer[]=x"),
            format!("users[]={deleted}&delete_option=delete"),
            format!("users[]={heir}&delete_option[{heir}]=reassign&reassign_user[{heir}]=-1"),
            format!("users[]={heir}&delete_option[{heir}]=reassign&reassign_user[{heir}]=x"),
        ] {
            let unported = answered(&writer, conn, &dodelete(&post)).await;
            assert!(matches!(unported, Err(Error::Unported(_))), "{post}");
        }
        let kept = format!("users[]={deleted}&delete_option[{deleted}]=keep");
        let to = redirected(&writer, conn, &dodelete(&kept)).await;
        assert_eq!(to, "users?delete_count=1&update=del");
        let post = format!(
            "users[]={deleted}&users[]={heir}&users[]=1&delete_option[{deleted}]=delete\
             &delete_option[{heir}]=reassign&reassign_user[{heir}]=1&delete_option[1]=delete"
        );
        let to = redirected(&writer, conn, &dodelete(&post)).await;
        let php = php_answer("users-dodelete-delete").1;
        assert_eq!(to, php.replace("delete_count=1", "delete_count=2"));
        Ok(())
    };
    let report = check_writes(&fixture_database(), "admin-users-dodelete", setup, action).await;
    report.unwrap();
}

/// `users.php`'s password reset links write PHP's rows and answer as PHP:
/// a key for each user but user 1, one found by its email, which its
/// login is, and none for a login not found once sanitized.
#[tokio::test]
async fn password_reset_links_are_php_s() {
    let _turn = turn().await;
    let writer = writer().await;
    let setup = async |conn: &mut Connection| {
        let mut write = writer.begin_on(conn).await.unwrap();
        let odd = UserFields {
            pass: String::new(),
            nicename: Vec::new(),
            email: b"odd@example.test".to_vec(),
            url: Vec::new(),
            registered: "2026-01-01 00:00:00".into(),
            activation_key: String::new(),
            display_name: b"odd".to_vec(),
        };
        let odd = write.insert_user(b"oracle <i>", &odd).await.unwrap();
        let some = |text: &str| Some(text.as_bytes().to_vec());
        let at = UserData {
            user_login: some("oracle@reset.test"),
            user_pass: some("A pass phrase"),
            user_email: some("oracle@reset.test"),
            role: some("author"),
            ..UserData::default()
        };
        let at = wp_insert_user(&mut write, &at).await.unwrap();
        write.commit().await.unwrap();
        let reset = new_user(&writer, conn, "oracle-reset", "author").await;
        Ok::<_, String>([reset, at, odd])
    };
    let action = async |conn: &mut Connection, [reset, at, odd]: [u64; 3]| {
        let get = format!("users[]={reset}&users[]={at}&users[]={odd}&users[]=1");
        let request = Request {
            screen: "users",
            action: b"resetpassword",
            get: &get,
            post: "",
            user: 1,
        };
        // `remove_query_arg()` of an array is a fatal error.
        let array = Request {
            get: "users[]=1&wp_http_referer[]=x",
            ..request
        };
        let unported = answered(&writer, conn, &array).await;
        assert!(matches!(unported, Err(Error::Unported(_))));
        let php = php_answer("users-resetpassword").1;
        // A mail not sent is not counted, as `retrieve_password()` fails.
        failing(true);
        let to = redirected(&writer, conn, &request).await;
        assert_eq!(to, php.replace("reset_count=1", "reset_count=0"));
        failing(false);
        assert_eq!(mailed().len(), 2);
        let to = redirected(&writer, conn, &request).await;
        assert_eq!(to, php.replace("reset_count=1", "reset_count=2"));
        let mails = mailed();
        let to: Vec<&[u8]> = mails.iter().map(|mail| &mail.to[..]).collect();
        assert_eq!(
            to,
            [&b"oracle-reset@example.test"[..], b"oracle@reset.test"]
        );
        for (mail, login) in mails.iter().zip(["oracle-reset", "oracle%40reset.test"]) {
            assert_eq!(mail.subject, b"[HyScribe Default Install] Password Reset");
            let link = format!("/wp-login.php?login={login}&key=");
            let message = String::from_utf8(mail.message.clone()).unwrap();
            assert!(
                message.contains(&link) && message.contains("&wp_lang=en_US"),
                "{message}"
            );
        }
        Ok(())
    };
    let golden = "admin-users-resetpassword";
    let report = check_writes(&fixture_database(), golden, setup, action).await;
    report.unwrap();
}

/// A role change and a deletion show to the next read of the user.
#[tokio::test(flavor = "multi_thread")]
async fn user_actions_show_to_the_next_read() {
    use hyscribe_testkit::cache::through;
    let saves = super::super::tests::Scratch::load().await;
    let id = saves.user("cached-user").await;
    let site = &super::super::tests::unread::Unread::default();
    let caps = async || saves.db.user_meta(id, "wp_capabilities").await.unwrap();
    let (role, gone) = (
        format!("new_role=editor&users[]={id}"),
        format!("users[]={id}&delete_option[{id}]=delete"),
    );
    let promote = saves.run(
        (
            crate::admin::saves::handler("users", b"promote").unwrap(),
            site,
        ),
        (&role, ""),
    );
    // A role is never cached (ADR 0026), so each read goes to the database.
    let on = hyscribe_testkit::cache::on(&saves.db).await;
    let hits = saves.db.cache_stats().hits;
    let was = caps().await;
    promote.await;
    let now = caps().await;
    assert_eq!(saves.db.cache_stats().hits, hits);
    drop(on);
    assert_ne!(was, now);
    assert!(now.is_some_and(|caps| caps.windows(6).any(|w| w == b"editor")));
    let user = async || saves.db.user(id).await.unwrap().is_some();
    let delete = crate::admin::saves::handler("users", b"dodelete").unwrap();
    let deleted = saves.run((delete, site), ("", &gone));
    assert_eq!(through(&saves.db, user, deleted).await, (true, false));
}

/// When `send_retrieve_password_email` returns false for a user, `users.php`
/// stores no key and queues no mail for them while still counting the true
/// return of `retrieve_password()`, and only failed queued mails reduce
/// `reset_count`.
#[tokio::test]
async fn suppressed_reset_email_counts_without_mailing() {
    use std::sync::Arc;

    struct Suppress(Vec<u8>);

    impl hyscribe_model::hooks::Dispatch for Suppress {
        fn attached(&self, hook: &str) -> bool {
            hook == "send_retrieve_password_email"
        }
        fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
            if hook == "send_retrieve_password_email"
                && args.first().and_then(Value::as_bytes) == Some(self.0.as_slice())
            {
                return Value::Bool(false);
            }
            value
        }
        fn action(&self, _: &str, _: &[Value]) {}
    }

    assert_eq!(
        Answer::Redirect("users?reset_count=3&update=resetpassword".into()).mailed(2, 1),
        Answer::Redirect("users?reset_count=2&update=resetpassword".into())
    );
    assert_eq!(
        Answer::Redirect("users?reset_count=2&update=resetpassword".into()).mailed(1, 1),
        Answer::Redirect("users?reset_count=2&update=resetpassword".into())
    );
    assert_eq!(
        Answer::Redirect("users".into()).mailed(0, 0),
        Answer::Redirect("users".into())
    );

    let saves = super::super::tests::Scratch::load().await;
    let quiet = saves.user("quiet-reset").await;
    let loud = saves.user("loud-reset").await;
    let site = &super::super::tests::unread::Unread::default();
    let reset = crate::admin::saves::handler("users", b"resetpassword").unwrap();
    let query = format!("users[]={quiet}&users[]={loud}");
    let dispatch: Arc<dyn hyscribe_model::hooks::Dispatch> =
        Arc::new(Suppress(b"quiet-reset".to_vec()));

    let _ = mailed();
    failing(false);
    let ok = hyscribe_model::hooks::within(Some(Arc::clone(&dispatch)), async {
        saves.run((reset, site), (&query, "")).await
    })
    .await;
    assert_eq!(
        ok,
        Answer::Redirect("users?reset_count=2&update=resetpassword".into())
    );
    let sent = mailed();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].to, b"loud-reset@example.test");
    let mut write = saves.writer.begin().await.unwrap();
    let key_of = async |write: &mut Write<'_>, id: u64| {
        write.user(id).await.unwrap().unwrap().1.activation_key
    };
    assert_eq!(key_of(&mut write, quiet).await, "");
    assert!(!key_of(&mut write, loud).await.is_empty());
    drop(write);

    failing(true);
    let failed = hyscribe_model::hooks::within(Some(dispatch), async {
        saves.run((reset, site), (&query, "")).await
    })
    .await;
    failing(false);
    assert_eq!(mailed().len(), 1);
    assert_eq!(
        failed,
        Answer::Redirect("users?reset_count=1&update=resetpassword".into())
    );
}
