// SPDX-License-Identifier: AGPL-3.0-or-later

//! Add User, Edit User, the profile and the user's Ajax writes against the
//! write oracle, answering as `reference/admin-saves/golden.sh` recorded.

use axum::http::StatusCode;
use hyscribe_db::Connection;
use hyscribe_testkit::fixture_database;
use hyscribe_testkit::writes::check_writes;

use super::super::tests::unread::Unread;
use super::super::tests::{
    Request, acted, answered, asked, fields, new_user, password_is, php_answer, redirected, turn,
    writer,
};
use super::super::{Ajax, ajax_handler};
use super::*;
use crate::admin::tests::{
    SAVES, logged_in, masked, page_of, send_host, session_nonce, with_values,
};
use crate::mail::tests::{failing, mailed, php_mails, printed};

fn request<'q>(screen: &'q str, action: &'q [u8], post: &'q str) -> Request<'q> {
    Request {
        screen,
        action,
        get: "",
        post,
        user: 1,
    }
}

/// What user 1's Ajax action `action` answers `post`, as [`acted`].
async fn ajax(
    writer: &hyscribe_db::Writer,
    conn: &mut Connection,
    action: &[u8],
    post: &str,
) -> Ajax {
    let (handler, post) = (ajax_handler(action).unwrap(), fields(post));
    let asked = asked("/hs-admin/admin-ajax", &[], &post);
    acted(writer, conn, (handler, &Unread::default()), &asked)
        .await
        .unwrap()
}

/// What PHP cannot go on with: not ported.
async fn unported(writer: &hyscribe_db::Writer, conn: &mut Connection, request: &Request<'_>) {
    let answer = answered(writer, conn, request).await;
    assert!(
        matches!(answer, Err(Error::Unported(_))),
        "{}",
        request.post
    );
}

/// A form with errors as `user-new.php` and `user-edit.php` leave it: the
/// errors, to be shown again, writing nothing.
async fn shown_again(writer: &hyscribe_db::Writer, conn: &mut Connection, request: &Request<'_>) {
    let answer = answered(writer, conn, request).await;
    assert!(matches!(answer, Ok(Answer::Again(_))), "{}", request.post);
}

/// `user-new.php` makes PHP's users, told of their account or not, and
/// sends one who may list users to the list; a login PHP refuses answers
/// with the errors, an array as a field is not ported.
#[tokio::test]
async fn new_users_are_php_s() {
    let _turn = turn().await;
    let writer = writer().await;
    let action = async |conn: &mut Connection, ()| {
        let long = format!(
            "user_login={}&email=long%40example.test&pass1=a&pass2=a",
            "a".repeat(61)
        );
        unported(
            &writer,
            conn,
            &request(
                "user-new",
                b"createuser",
                "user_login[]=x&email=x%40example.test&pass1=a&pass2=a",
            ),
        )
        .await;
        for post in [
            long.as_str(),
            "user_login=&email=x%40example.test&pass1=a&pass2=a",
            "email=x%40example.test&pass1=a&pass2=a",
            "user_login=bad%21login&email=x%40example.test&pass1=a&pass2=a",
            "user_login=x&email=x%40example.test&pass1=a&pass2=b",
            "user_login=x&email=bad&pass1=a&pass2=a",
            "user_login=x&pass1=a&pass2=a",
            "user_login=x&email=admin%40default-install.test&pass1=a&pass2=a",
            "user_login=admin&email=x%40example.test&pass1=a&pass2=a",
        ] {
            shown_again(&writer, conn, &request("user-new", b"createuser", post)).await;
        }
        let php = php_answer("user-new-create").1;
        let php = php.rsplit_once('=').unwrap().0;
        // The password is hashed trimmed and slashed, as PHP hashes it.
        for (post, password) in [
            (
                "user_login=oracle-new&email=oracle-new%40example.test&first_name=O%27New\
                 &last_name=User&url=%2Fhome&pass1=+It%27s+a+pass+&pass2=+It%27s+a+pass+\
                 &role=editor&send_user_notification=1&createuser=Add+User",
                &b"It\\'s a pass"[..],
            ),
            (
                "user_login=oracle-quiet&email=oracle-quiet%40example.test&url=example.test%2Fhome\
                 &pass1=Quiet&pass2=Quiet&role=&createuser=Add+User",
                b"Quiet",
            ),
        ] {
            let to = redirected(&writer, conn, &request("user-new", b"createuser", post)).await;
            let (to, id) = to.rsplit_once('=').unwrap();
            assert_eq!(to, php);
            assert!(password_is(&writer, conn, id.parse().unwrap(), password).await);
        }
        // The admin is told of each new user, a user only when asked to be.
        let mails = mailed();
        let to: Vec<&[u8]> = mails.iter().map(|mail| &mail.to[..]).collect();
        let admin = &b"admin@default-install.test"[..];
        assert_eq!(to, [admin, b"oracle-new@example.test", admin]);
        let subjects: Vec<&[u8]> = mails.iter().map(|mail| &mail.subject[..]).collect();
        let registered = &b"[HyScribe Default Install] New User Registration"[..];
        let login_details = &b"[HyScribe Default Install] Login Details"[..];
        assert_eq!(subjects, [registered, login_details, registered]);
        let message = String::from_utf8(mails[1].message.clone()).unwrap();
        assert!(
            message.contains("/wp-login.php?login=oracle-new&key="),
            "{message}"
        );
        Ok(())
    };
    let nothing = async |_: &mut Connection| Ok::<_, String>(());
    let report = check_writes(&fixture_database(), "admin-user-new", nothing, action).await;
    report.unwrap();
}

/// One who may create users but not list them, nor give roles, makes a
/// user of the default role and is sent back to the form.
#[tokio::test]
async fn new_users_of_one_who_cannot_list_them_are_php_s() {
    let _turn = turn().await;
    let writer = writer().await;
    let setup = async |conn: &mut Connection| {
        let id = new_user(&writer, conn, "oracle-creator", "subscriber").await;
        let mut write = writer.begin_on(conn).await.unwrap();
        let caps = hyscribe_phpser::unserialize(
            b"a:2:{s:10:\"subscriber\";b:1;s:12:\"create_users\";b:1;}",
        );
        update_user_meta(&mut write, id, "wp_capabilities", &caps.unwrap())
            .await
            .unwrap();
        write.commit().await.unwrap();
        Ok::<_, String>(id)
    };
    let action = async |conn: &mut Connection, id: u64| {
        let post = "user_login=oracle-created&email=oracle-created%40example.test\
                    &pass1=Created&pass2=Created&role=editor";
        let request = Request {
            user: id,
            ..request("user-new", b"createuser", post)
        };
        assert_eq!(
            redirected(&writer, conn, &request).await,
            "user-new?update=add"
        );
        Ok(())
    };
    let golden = "admin-user-new-unlisted";
    let report = check_writes(&fixture_database(), golden, setup, action).await;
    report.unwrap();
}

/// `user-edit.php` saves every field of another user as PHP does, and
/// sends them back to the user's screen with the referer; a role no one
/// may give dies, a form with errors answers with them, and an array as a
/// field is not ported.
#[tokio::test]
async fn edited_users_are_php_s() {
    let _turn = turn().await;
    let writer = writer().await;
    let setup = async |conn: &mut Connection| {
        Ok::<_, String>(new_user(&writer, conn, "oracle-edited", "author").await)
    };
    let action = async |conn: &mut Connection, id: u64| {
        let user = format!("user_id={id}&email=e%40example.test&nickname=Nick&pass1=&pass2=");
        for post in [
            format!("{user}&first_name[]=x"),
            format!("{user}&wp_http_referer[]=x"),
        ] {
            unported(&writer, conn, &request("user-edit", b"update", &post)).await;
        }
        for post in [
            format!("user_id={id}&email=e%40example.test&nickname=&pass1=&pass2="),
            format!("{user}&pass1=a"),
        ] {
            shown_again(&writer, conn, &request("user-edit", b"update", &post)).await;
        }
        let died = answered(
            &writer,
            conn,
            &request("user-edit", b"update", &format!("{user}&role=bogus")),
        )
        .await;
        let message = "Sorry, you are not allowed to give users that role.";
        assert!(matches!(died, Ok(Answer::Denied(died)) if died == message));
        // A plugin's `editable_roles` that leaves no role, or that fails,
        // refuses a role the site has.
        let post = format!("{user}&role=editor");
        let editor = request("user-edit", b"update", &post);
        let recorder = hyscribe_testkit::hooks::Recorder::new(
            &[("editable_roles", hyscribe_phpser::Value::Array(Vec::new()))],
            &[],
        );
        let none: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = recorder;
        let filtered = answered(&writer, conn, &editor);
        let filtered = hyscribe_model::hooks::within(Some(none), filtered).await;
        assert!(matches!(filtered, Ok(Answer::Denied(died)) if died == message));
        let failing = hyscribe_testkit::hooks::unrun(&["editable_roles"], None);
        let filtered = answered(&writer, conn, &editor);
        let filtered = hyscribe_model::hooks::within(Some(failing), filtered).await;
        assert!(matches!(filtered, Ok(Answer::Denied(died)) if died == message));
        let post = format!(
            "user_id={id}&wp_http_referer=%2Fhs-admin%2Fusers%3Frole%3Dauthor%26update%3Dx\
             &email=oracle-edited-2%40example.test&url=https%3A%2F%2Fexample.test%2F%22me%22\
             &first_name=+First+%3Cb%3EName%3C%2Fb%3E+&last_name=Last&nickname=Nick&display_name=Nick\
             &description=+About+%3Cscript%3Ex%3C%2Fscript%3E+me+%0A&role=editor&locale=site-default\
             &rich_editing=false&syntax_highlighting=false&admin_color=ocean&comment_shortcuts=true\
             &use_ssl=1&pass1=A+new+pass&pass2=A+new+pass"
        );
        let to = redirected(&writer, conn, &request("user-edit", b"update", &post)).await;
        let php = php_answer("user-edit-update")
            .1
            .replace("801", &id.to_string());
        assert_eq!(to, php);
        assert!(password_is(&writer, conn, id, b"A new pass").await);
        Ok(())
    };
    let report = check_writes(&fixture_database(), "admin-user-edit", setup, action).await;
    report.unwrap();
}

/// The profile saves user 1 as PHP does: unchanged from each of its forms,
/// an address of their own or not an address left as it is, and then a new
/// password and an address that waits for its confirmation; the role asked
/// for is not given, as it cannot promote users.
#[tokio::test]
async fn profiles_are_php_s() {
    let _turn = turn().await;
    let writer = writer().await;
    let action = async |conn: &mut Connection, ()| {
        for case in [
            "profile-no-id",
            "user-edit-self",
            "profile-update",
            "profile-email-taken",
        ] {
            let line = include_str!("../../../../../../reference/admin-saves/cases.list")
                .lines()
                .find(|line| line.starts_with(&format!("{case}\t")))
                .unwrap();
            let fields: Vec<&str> = line.split('\t').collect();
            let screen = fields[2].trim_end_matches(".php");
            let post = fields[3].replace("other%40example.test", "ADMIN%40default-install.test");
            let to = redirected(&writer, conn, &request(screen, b"update", &post)).await;
            assert_eq!(to, php_answer(case).1, "{case}");
        }
        let post = "user_id=1&email=not-an-email&nickname=admin&display_name=admin&pass1=&pass2=";
        let to = redirected(&writer, conn, &request("profile", b"update", post)).await;
        assert_eq!(to, php_answer("profile-email").1);
        let post = "user_id=1&email=new-admin%40example.test&url=&nickname=admin&display_name=admin\
                    &admin_color=fresh&role=editor&admin_bar_front=1&locale=\
                    &pass1=Another+pass&pass2=Another+pass";
        mailed();
        let to = redirected(&writer, conn, &request("profile", b"update", post)).await;
        assert_eq!(to, php_answer("profile-password").1);
        assert!(password_is(&writer, conn, 1, b"Another pass").await);
        // The new address is asked to confirm the change, and the user is
        // told of the new password.
        let mails = mailed();
        assert_eq!(
            printed("profile-admin", &mails[1..]),
            php_mails("profile-admin")
        );
        assert_eq!(mails[0].to, b"new-admin@example.test");
        let subject = &b"[HyScribe Default Install] Email Change Request"[..];
        assert_eq!(mails[0].subject, subject);
        let message = String::from_utf8(mails[0].message.clone()).unwrap();
        assert!(
            message.contains("/hs-admin/profile.php?newuseremail="),
            "{message}"
        );
        Ok(())
    };
    let nothing = async |_: &mut Connection| Ok::<_, String>(());
    let report = check_writes(&fixture_database(), "admin-profile", nothing, action).await;
    report.unwrap();
}

/// `wp_update_user()` tells the user of a new password and address, as
/// `reference/mail/run.php`'s saves of another user and of one's own
/// profile: an address with a quote is told of, as PHP compares it slashed.
#[tokio::test]
async fn changes_are_told_as_php_tells_them() {
    use sqlx::Connection as _;
    let _turn = turn().await;
    let writer = writer().await;
    let db = fixture_database();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = Connection::connect_with(&options).await.unwrap();
    let mut tx = conn.begin().await.unwrap();
    let mut write = writer.begin_on(&mut tx).await.unwrap();
    let mut user = async |login: &[u8], email: &[u8]| {
        let user = UserData {
            user_login: Some(login.to_vec()),
            user_email: Some(addslashes(email)),
            user_pass: Some(b"a password".to_vec()),
            role: Some(b"subscriber".to_vec()),
            ..UserData::default()
        };
        wp_insert_user(&mut write, &user).await.unwrap()
    };
    let odd = user(b"Tom O. Neil.", b"o'neil@example.test").await;
    let plain = user(b"an-subscriber", b"subscriber@example.test").await;
    write.commit().await.unwrap();
    let form = |id: u64, email: &str, pass: &str| {
        format!(
            "user_id={id}&email={email}&nickname=nick&display_name=nick&pass1={pass}&pass2={pass}"
        )
    };
    let odd_email = "o%27neil%40example.test";
    let pass = "another+password";
    for (case, screen, user, post) in [
        (
            "edit-user-password",
            "user-edit",
            1,
            form(odd, odd_email, pass),
        ),
        (
            "edit-user-nothing",
            "user-edit",
            1,
            form(plain, "subscriber%40example.test", ""),
        ),
        (
            "edit-user-email",
            "user-edit",
            1,
            form(plain, "new%27address%40example.test", ""),
        ),
        (
            "profile-password",
            "profile",
            odd,
            form(odd, odd_email, pass),
        ),
    ] {
        mailed();
        let request = Request {
            user,
            ..request(screen, b"update", &post)
        };
        redirected(&writer, &mut tx, &request).await;
        assert_eq!(printed(case, &mailed()), php_mails(case), "{case}");
    }
    tx.rollback().await.unwrap();
}

/// The color scheme is saved as PHP saves it and answered with PHP's JSON.
#[tokio::test]
async fn color_schemes_are_php_s() {
    let _turn = turn().await;
    let writer = writer().await;
    let action = async |conn: &mut Connection, ()| {
        let json = ajax(
            &writer,
            conn,
            b"save-user-color-scheme",
            "color_scheme=ocean",
        )
        .await;
        assert_eq!(json, Ajax::Json(php_answer("color-scheme").2));
        Ok(())
    };
    let golden = "admin-color-scheme";
    let nothing = async |_: &mut Connection| Ok::<_, String>(());
    let report = check_writes(&fixture_database(), golden, nothing, action).await;
    report.unwrap();
}

/// Edit User's password reset link keeps PHP's key and answers PHP's JSON.
#[tokio::test]
async fn password_reset_links_are_php_s() {
    let _turn = turn().await;
    let writer = writer().await;
    let setup = async |conn: &mut Connection| {
        Ok::<_, String>(new_user(&writer, conn, "oracle-link", "author").await)
    };
    let action = async |conn: &mut Connection, id: u64| {
        let post = format!("user_id={id}");
        let json = ajax(&writer, conn, b"send-password-reset", &post).await;
        let php = php_answer("send-password-reset").2;
        assert_eq!(json, Ajax::Json(php.replace("other", "oracle-link")));
        let mails = mailed();
        assert_eq!(mails.len(), 1);
        assert_eq!(mails[0].to, b"oracle-link@example.test");
        // A mail not sent is PHP's error.
        failing(true);
        let json = ajax(&writer, conn, b"send-password-reset", &post).await;
        failing(false);
        let failed = json_body(false, Value::String(EMAIL_FAILURE.into()));
        assert_eq!(json, Ajax::Json(text(&failed)));
        assert!(text(&failed).contains("The email could not be sent."));
        Ok(())
    };
    let golden = "admin-send-password-reset";
    let report = check_writes(&fixture_database(), golden, setup, action).await;
    report.unwrap();
}

/// Edit User shows to the next read of the user.
#[tokio::test(flavor = "multi_thread")]
async fn a_profile_save_shows_to_the_next_read() {
    let saves = super::super::tests::Scratch::load().await;
    let name = async || saves.db.user(1).await.unwrap().unwrap().display_name;
    let post = "action=update&user_id=1&email=admin%40default-install.test\
        &nickname=admin&display_name=Renamed&pass1=&pass2=";
    let handler = crate::admin::saves::handler("user-edit", b"update").unwrap();
    let site = Unread::default();
    let save = saves.run((handler, &site), ("", post));
    let (was, now) = hyscribe_testkit::cache::through(&saves.db, name, save).await;
    assert_eq!(
        (was.as_slice(), now.as_slice()),
        (&b"admin"[..], &b"Renamed"[..])
    );
}

/// `personal_options_update` fires before a save of one's own profile, from
/// either screen, and `edit_user_profile_update` before another user's, each
/// with the user's ID, as `user-edit.php` fires them.
#[tokio::test(flavor = "multi_thread")]
async fn the_profile_save_hooks_fire_with_the_user() {
    let _turn = turn().await;
    let writer = writer().await;
    use sqlx::Connection as _;
    let db = fixture_database();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = Connection::connect_with(&options).await.unwrap();
    let mut tx = conn.begin().await.unwrap();
    {
        let conn = &mut tx;
        let id = new_user(&writer, conn, "oracle-hooked", "author").await;
        let recorder = hyscribe_testkit::hooks::Recorder::new(&[], &[]);
        let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = recorder.clone();
        let own = "user_id=1&email=not-an-email&nickname=admin&display_name=admin&pass1=&pass2=";
        let other = format!(
            "user_id={id}&email=hooked%40example.test&nickname=Nick&display_name=Nick&role=editor&pass1=&pass2="
        );
        for (screen, post, hook, user) in [
            ("profile", own.to_string(), "personal_options_update", 1),
            ("user-edit", own.to_string(), "personal_options_update", 1),
            ("profile", other.clone(), "personal_options_update", id),
            ("user-edit", other, "edit_user_profile_update", id),
        ] {
            let before = recorder.fired().len();
            let request = request(screen, b"update", &post);
            hyscribe_model::hooks::within(
                Some(dispatch.clone()),
                redirected(&writer, conn, &request),
            )
            .await;
            let fired = recorder.fired();
            // The save may run again with each budget, firing it each time.
            let ours: Vec<_> = fired[before..]
                .iter()
                .filter(|(name, ..)| name == hook)
                .collect();
            assert!(!ours.is_empty(), "{screen} {hook}");
            for (_, _, args) in &ours {
                assert_eq!(
                    args,
                    &[hyscribe_phpser::Value::Int(i64::try_from(user).unwrap())],
                    "{hook}"
                );
            }
            let other = ["personal_options_update", "edit_user_profile_update"];
            let others = fired[before..]
                .iter()
                .filter(|(name, ..)| other.contains(&name.as_str()) && name != hook);
            assert_eq!(others.count(), 0, "{screen} {hook}");
        }
    }
    tx.rollback().await.unwrap();
}

/// A dispatch for the recorded Edit User pages: the recording ran with
/// `reference/admin-menu/as-role.php`, whose `user_has_cap` filter answers
/// with the administrator's capabilities for every user queried, so the
/// form of the editor it edited holds the rows such capabilities grant.
/// `map_meta_cap`, the filter `has_cap()` consults, grants the same to
/// every user but the current one, which keeps every check on the current
/// user as it is. Everything else is `inner`'s.
struct AsRole {
    inner: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch>,
}

impl hyscribe_model::hooks::Dispatch for AsRole {
    /// `map_meta_cap`, and whatever `inner` is attached to.
    fn attached(&self, hook: &str) -> bool {
        hook == "map_meta_cap" || self.inner.attached(hook)
    }

    /// Every capability of a user other than the current one is granted.
    fn filter(
        &self,
        hook: &str,
        value: hyscribe_phpser::Value,
        args: &[hyscribe_phpser::Value],
    ) -> hyscribe_phpser::Value {
        let other = matches!(args.get(1), Some(hyscribe_phpser::Value::Int(id)) if *id != 1);
        if hook == "map_meta_cap" && other {
            return hyscribe_phpser::Value::Array(vec![(
                hyscribe_phpser::Key::Int(0),
                hyscribe_phpser::Value::String(b"exist".to_vec()),
            )]);
        }
        self.inner.filter(hook, value, args)
    }

    /// `inner`'s action.
    fn action(&self, hook: &str, args: &[hyscribe_phpser::Value]) {
        self.inner.action(hook, args);
    }

    /// `inner`'s printing of an action.
    fn printing(
        &self,
        hook: &str,
        args: &[hyscribe_phpser::Value],
        core: &mut dyn FnMut(Option<i32>) -> Vec<u8>,
    ) -> Vec<u8> {
        self.inner.printing(hook, args, core)
    }
}

/// The page with the profile's own Sessions row and its leading tabs
/// taken out, as the Profile cases below were recorded with no session
/// to list. Panics when the row is not there: the replay's real login
/// always renders it.
fn without_sessions_row(page: String) -> String {
    const ROW: &str = "<tr class=\"user-sessions-wrap hide-if-no-js\">";
    let (before, after) = page.split_once(ROW).expect("the profile's Sessions row");
    let (_, after) = after.split_once("</tr>\n").expect("the Sessions row's end");
    format!("{}{}", before.trim_end_matches('\t'), after)
}

/// A refused Add User, Edit User and Profile save as
/// `reference/user-form-errors/golden.sh` recorded it over the users of
/// `reference/users-list/content.sql`: the form again with its typed values
/// and the errors, writing nothing. The `banned` variant answers
/// `illegal_user_logins` with the list the must-use plugin gives PHP.
#[tokio::test(flavor = "multi_thread")]
async fn refused_user_forms_are_shown_again_as_php() {
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    use sqlx::Connection as _;
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&config.host)
        .port(config.port)
        .database(&config.name)
        .username(&config.user)
        .password(config.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    // The users the Edit cases write against, 601 among them.
    sqlx::raw_sql(sqlx::AssertSqlSafe(include_str!(
        "../../../../../../reference/users-list/content.sql"
    )))
    .execute(&mut conn)
    .await
    .unwrap();
    drop(conn);
    for prefix in ["wp_", "broken_"] {
        hyscribe_db::cache::flush(&hyscribe_config::Database {
            name: hyscribe_testkit::saves::name().into(),
            prefix: hyscribe_config::Prefix::new(prefix).unwrap(),
            ..fixture_database()
        });
    }
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in(hyscribe_testkit::saves::name(), dir.path()).await;
    let site_writer = hyscribe_db::Writer::open(&config, hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let site = std::sync::Arc::new(
        std::sync::Arc::try_unwrap(site)
            .ok()
            .unwrap()
            .with_writer(site_writer)
            // The golden's pages hold the bar's View User item, which
            // author archives answer.
            .with_author_archives(true),
    );
    let banned = hyscribe_phpser::Value::Array(vec![
        (
            hyscribe_phpser::Key::Int(0),
            hyscribe_phpser::Value::String(b"banned".to_vec()),
        ),
        (
            hyscribe_phpser::Key::Int(1),
            hyscribe_phpser::Value::String(b"EDITOR1".to_vec()),
        ),
    ]);
    let recorder = hyscribe_testkit::hooks::Recorder::new(&[("illegal_user_logins", banned)], &[]);
    let hooks: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = recorder.clone();
    // The Edit pages were recorded under [`AsRole`]'s rule, the recording's
    // must-use plugin: the form of the editor 601 holds the Syntax
    // Highlighting row. The other screens show user 1, whose own
    // capabilities the rule leaves as they are.
    let as_role = |inner: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch>| {
        let role = AsRole { inner };
        std::sync::Arc::new(role) as std::sync::Arc<dyn hyscribe_model::hooks::Dispatch>
    };
    let role = as_role(hyscribe_testkit::hooks::Recorder::new(&[], &[]));
    let role_banned = as_role(hooks.clone());
    let golden = include_str!("../../../../../hyscribe-admin/tests/golden/user-form-errors.tsv");
    assert_eq!(golden.lines().count(), 34);
    let mut differences = Vec::new();
    for row in golden.lines() {
        let f: Vec<&str> = row.split('\t').collect();
        let (case, file, body, variant, status) = (f[0], f[1], f[2], f[3], f[4]);
        // The screen's URL and the nonce's action and field, as its form
        // sends them: the user id travels in the body, as PHP received it.
        let (path, action, field) = match file {
            "user-new.php" => ("/hs-admin/user-new", "create-user", "_wpnonce_create-user"),
            "user-edit.php" => ("/hs-admin/user-edit", "update-user_601", "_wpnonce"),
            _ => ("/hs-admin/profile", "update-user_1", "_wpnonce"),
        };
        let nonce = session_nonce(&site, &cookies, action).await;
        let body = format!("{body}&{field}={nonce}");
        // The page was recorded through a port forward answering as this
        // Host, which `wp_admin_canonical_url()` prints into the canonical
        // link while every other URL follows the site's own 8081.
        let posted = send_host(
            &site,
            "POST",
            path,
            &cookies,
            Some(("application/x-www-form-urlencoded", &body)),
            "127.0.0.1:8845",
        );
        let response = match (file, variant) {
            ("user-edit.php", "banned") => {
                hyscribe_model::hooks::within(Some(role_banned.clone()), posted).await
            }
            ("user-edit.php", _) => hyscribe_model::hooks::within(Some(role.clone()), posted).await,
            (_, "banned") => hyscribe_model::hooks::within(Some(hooks.clone()), posted).await,
            _ => posted.await,
        };
        if response.status().as_u16().to_string() != status {
            differences.push(format!(
                "{case} status left: {status} right: {}",
                response.status()
            ));
            continue;
        }
        let php = String::from_utf8(hyscribe_testkit::unhex(f[5])).unwrap();
        let php = hyscribe_testkit::hs_admin_page(&php);
        let page = masked(&page_of(response).await);
        // The Profile rows (profile-mismatch, profile-no-id-no-nickname,
        // profile-backslash, profile-several, profile-referer) were
        // recorded through the sessionless magic cookie, so PHP had no
        // session to list. The replay is logged in for real, and its one
        // live session renders the Sessions row PHP shows a user in this
        // state: that row is ours, so it is taken out for these cases
        // and everything else stays byte for byte.
        let page = if file == "profile.php" {
            without_sessions_row(page)
        } else {
            page
        };
        let shown = with_values(&php, &page);
        if shown != page {
            let at = shown.bytes().zip(page.bytes()).position(|(a, b)| a != b);
            let near = |s: &str| match at {
                Some(from) => String::from_utf8_lossy(
                    s.as_bytes()
                        .get(from.saturating_sub(90)..(from + 90).min(s.len()))
                        .unwrap_or_default(),
                )
                .to_string(),
                None => String::new(),
            };
            differences.push(format!("{case} page at {at:?} left: {:?}", near(&shown)));
            differences.push(format!("{case} ours right: {:?}", near(&page)));
        }
    }
    assert!(differences.is_empty(), "\n{}", differences.join("\n"));
}

/// How many of the users the listed-login test makes exist.
async fn made(conn: &mut Connection) -> i64 {
    let count = "SELECT COUNT(*) FROM wp_users WHERE user_login IN ('Blocked', 'allowed')";
    sqlx::query_scalar(count).fetch_one(conn).await.unwrap()
}

/// Add User refuses a login `illegal_user_logins` lists, in any case, as
/// it does a login its form shows again with an error: nothing is written;
/// a login not listed is added.
#[tokio::test(flavor = "multi_thread")]
async fn a_listed_login_is_not_added() {
    let _turn = turn().await;
    let writer = writer().await;
    use sqlx::Connection as _;
    let db = fixture_database();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = Connection::connect_with(&options).await.unwrap();
    let mut tx = conn.begin().await.unwrap();
    {
        let conn = &mut tx;
        let list = Value::Array(vec![(Key::Int(0), Value::String(b"blocked".to_vec()))]);
        let answers = [("illegal_user_logins", list)];
        let recorder = hyscribe_testkit::hooks::Recorder::new(&answers, &[]);
        let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = recorder.clone();
        let post = |login: &str| {
            format!(
                "user_login={login}&email={login}%40example.test&pass1=a&pass2=a&createuser=Add+User"
            )
        };
        let (blocked, allowed) = (post("Blocked"), post("allowed"));
        let refuse = async {
            let request = request("user-new", b"createuser", &blocked);
            shown_again(&writer, conn, &request).await;
        };
        hyscribe_model::hooks::within(Some(dispatch.clone()), refuse).await;
        assert_eq!(made(conn).await, 0);
        let add = async {
            let request = request("user-new", b"createuser", &allowed);
            redirected(&writer, conn, &request).await;
        };
        hyscribe_model::hooks::within(Some(dispatch), add).await;
        assert_eq!(made(conn).await, 1);
        let fired = recorder.fired();
        assert!(fired.iter().any(|(hook, ..)| hook == "illegal_user_logins"));
    }
    tx.rollback().await.unwrap();
}

/// `wordpress_saves` loaded with the fixture, `reference/users-list/content.sql`
/// and `sql`, a site over it answering as `url` with a writer, and the
/// administrator's cookies.
async fn refusing_site(
    sql: &str,
    url: &str,
    dir: &std::path::Path,
) -> (std::sync::Arc<crate::Site>, String) {
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    use sqlx::Connection as _;
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&config.host)
        .port(config.port)
        .database(&config.name)
        .username(&config.user)
        .password(config.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let users = include_str!("../../../../../../reference/users-list/content.sql");
    for statement in [users, sql].into_iter().filter(|sql| !sql.is_empty()) {
        sqlx::raw_sql(sqlx::AssertSqlSafe(statement.to_string()))
            .execute(&mut conn)
            .await
            .unwrap();
    }
    drop(conn);
    hyscribe_db::cache::flush(&config);
    let (site, cookies) =
        crate::admin::tests::logged_in_at(hyscribe_testkit::saves::name(), dir, url).await;
    let writer = hyscribe_db::Writer::open(&config, hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let site = std::sync::Arc::try_unwrap(site).ok().unwrap();
    (std::sync::Arc::new(site.with_writer(writer)), cookies)
}

/// A refused save answers the form again whatever else its request carries:
/// the action and nonce in the address, an unknown argument there, and
/// `user_id` as an array, which `absint()` reads as 1.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_form_is_shown_with_the_whole_request() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = refusing_site("", "http://127.0.0.1:8081", dir.path()).await;
    let host = "127.0.0.1:8081";
    let kind = "application/x-www-form-urlencoded";
    let post = async |path: &str, action: &str, field: &str, body: &str| {
        let nonce = session_nonce(&site, &cookies, action).await;
        let body = format!("{body}&{field}={nonce}");
        let response = send_host(&site, "POST", path, &cookies, Some((kind, &body)), host);
        let response = response.await;
        (response.status(), page_of(response).await)
    };
    let edit = "action=update&email=ed%40example.test&nickname=&display_name=Ed&pass1=&pass2=";
    let new = "user_login=n05&email=bad&pass1=a&pass2=a&action=createuser&role=author&createuser=Add+User";
    let nickname = "<strong>Error:</strong> Please enter a nickname.";
    let email = "<strong>Error:</strong> The email address is not correct.";
    let cases = [
        (
            "/hs-admin/user-edit?action=update",
            "update-user_601",
            "_wpnonce",
            format!("user_id=601&{edit}"),
            nickname,
        ),
        (
            "/hs-admin/user-edit?_wpnonce=x&other=1",
            "update-user_601",
            "_wpnonce",
            format!("user_id=601&{edit}"),
            nickname,
        ),
        (
            "/hs-admin/profile?action=update",
            "update-user_1",
            "_wpnonce",
            format!("user_id=1&{edit}"),
            nickname,
        ),
        (
            "/hs-admin/user-new?action=createuser",
            "create-user",
            "_wpnonce_create-user",
            new.to_string(),
            email,
        ),
        (
            "/hs-admin/user-new?_wpnonce_create-user=x&other=1",
            "create-user",
            "_wpnonce_create-user",
            new.to_string(),
            email,
        ),
        // An array reads as user 1, whose form the errors are shown in.
        (
            "/hs-admin/user-edit",
            "update-user_1",
            "_wpnonce",
            format!("user_id[]=601&{edit}"),
            nickname,
        ),
    ];
    for (path, action, field, body, error) in cases {
        let (status, page) = post(path, action, field, &body).await;
        assert_eq!(status, StatusCode::OK, "{path} {body}");
        assert!(page.contains(error), "{path} {body}");
    }
    let (_, page) = post(
        "/hs-admin/user-edit",
        "update-user_1",
        "_wpnonce",
        &format!("user_id[]=601&{edit}"),
    )
    .await;
    assert!(
        page.contains("name=\"user_id\" id=\"user_id\" value=\"1\""),
        "{page}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_current_users_pending_address_is_confirmed_or_dismissed() {
    use super::super::tests::{SITE, Scratch, settled};
    use super::super::{act, handler};

    let saves = Scratch::load().await;
    let other = saves.user("pending").await;
    let mut write = saves.writer.begin().await.unwrap();
    let pending = async |write: &mut Write<'_>, id, email: &[u8]| {
        let hash = request_email_change(write, id, email)
            .await
            .unwrap()
            .unwrap();
        String::from_utf8(hash).unwrap()
    };
    let theirs = pending(&mut write, other, b"theirs@example.test").await;
    let hash = pending(&mut write, 1, b"mine@example.test").await;
    write.commit().await.unwrap();
    let link = async |screen: &str, query: &str, redirect: &str| {
        let handle = handler(screen, b"profile-email").unwrap();
        let get = fields(query);
        let asked = asked("/hs-admin/profile", &get, &[]);
        let answer = settled(async |budget| {
            let mut write = saves.writer.begin().await?;
            write.fail_after(budget);
            act(Ok(write), handle, &asked, &Unread::default()).await
        })
        .await
        .unwrap();
        let Answer::Redirect(to) = answer else {
            panic!("no redirect");
        };
        assert_eq!(to, format!("{SITE}/hs-admin/profile?{redirect}"));
    };
    let bad = "error=new-email";
    let good = "updated=true";
    link("profile", "newuseremail[]=x", bad).await;
    link("profile", &format!("newuseremail={theirs}"), bad).await;
    let query = format!("user_id={other}&newuseremail={hash}");
    link("profile", &query, good).await;
    link("profile", &query, bad).await;
    let mut write = saves.writer.begin().await.unwrap();
    let (_, user) = write.user(1).await.unwrap().unwrap();
    assert_eq!(user.email, b"mine@example.test");
    assert!(
        write
            .meta_value(Meta::User, 1, "_new_email")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        write
            .meta_value(Meta::User, other, "_new_email")
            .await
            .unwrap()
            .is_some()
    );
    let hash = pending(&mut write, 1, b"cancel@example.test").await;
    write.commit().await.unwrap();
    link("user-edit", "user_id=1&dismiss=1_new_email", good).await;
    link("profile", &format!("newuseremail={hash}"), bad).await;
    let mut write = saves.writer.begin().await.unwrap();
    let hash = pending(&mut write, 1, b"taken@example.test").await;
    write.commit().await.unwrap();
    saves.user("taken").await;
    link("profile", &format!("newuseremail={hash}"), good).await;
    let mut write = saves.writer.begin().await.unwrap();
    assert_eq!(write.user(1).await.unwrap().unwrap().1.email, user.email);
    assert!(
        write
            .meta_value(Meta::User, 1, "_new_email")
            .await
            .unwrap()
            .is_none()
    );
    // A pending address stored as no array has no hash to match.
    let plain = Value::String(b"plain".to_vec());
    add_metadata(&mut write, Meta::User, 1, "_new_email", &plain, true)
        .await
        .unwrap();
    write.commit().await.unwrap();
    link("profile", "newuseremail=plain", bad).await;
    let mut write = saves.writer.begin().await.unwrap();
    assert_eq!(write.user(1).await.unwrap().unwrap().1.email, user.email);
}

/// A form that cannot be shown again writes and mails nothing: the address
/// change of a user's own save is not kept where stored application
/// passwords PHP would repair stop the profile, on an HTTPS site.
#[tokio::test(flavor = "multi_thread")]
async fn an_unshowable_refused_form_writes_nothing() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let broken = "INSERT INTO wp_usermeta (user_id, meta_key, meta_value) \
                  VALUES (1, '_application_passwords', 'a:1:{i:0;a:0:{}}')";
    let url = "https://127.0.0.1:8081";
    let (site, cookies) = refusing_site(broken, url, dir.path()).await;
    let nonce = session_nonce(&site, &cookies, "update-user_1").await;
    let body = format!(
        "action=update&user_id=1&email=new%40example.test&nickname=&display_name=admin\
         &pass1=&pass2=&_wpnonce={nonce}"
    );
    let kind = "application/x-www-form-urlencoded";
    let sent = send_host(
        &site,
        "POST",
        "/hs-admin/profile",
        &cookies,
        Some((kind, &body)),
        "127.0.0.1:8081",
    );
    assert_eq!(sent.await.status(), StatusCode::NOT_IMPLEMENTED);
    let kept: Option<String> = {
        let config = fixture_database();
        let config = hyscribe_config::Database {
            name: hyscribe_testkit::saves::name().into(),
            ..config
        };
        let writer = hyscribe_db::Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
            .unwrap();
        let mut write = writer.begin().await.unwrap();
        let value = write
            .meta_value(hyscribe_db::Meta::User, 1, "_new_email")
            .await
            .unwrap();
        value.map(|value| String::from_utf8_lossy(&value).into_owned())
    };
    assert_eq!(kept, None);
}

/// Whether a refused form can be shown again is decided for the user
/// `user_id` names, the current user's where it is empty: stored application
/// passwords PHP would repair stop the form of that user alone, on an HTTPS
/// site.
#[tokio::test(flavor = "multi_thread")]
async fn the_form_that_must_show_again_is_the_one_user_id_names() {
    let _saves = SAVES.lock().await;
    let url = "https://127.0.0.1:8081";
    let kind = "application/x-www-form-urlencoded";
    let edit = "action=update&email=ed%40example.test&nickname=&display_name=Ed&pass1=&pass2=";
    let nickname = "<strong>Error:</strong> Please enter a nickname.";
    // Who the administrator, user 1, edits, and whose form is the broken one.
    for broken_user in [601, 1] {
        let dir = tempfile::tempdir().unwrap();
        let broken = format!(
            "INSERT INTO wp_usermeta (user_id, meta_key, meta_value) \
             VALUES ({broken_user}, '_application_passwords', 'a:1:{{i:0;a:0:{{}}}}')"
        );
        let (site, cookies) = refusing_site(&broken, url, dir.path()).await;
        let post = async |path: &str, action: &str, body: &str| {
            let nonce = session_nonce(&site, &cookies, action).await;
            let body = format!("{body}&_wpnonce={nonce}");
            let sent = send_host(
                &site,
                "POST",
                path,
                &cookies,
                Some((kind, &body)),
                "127.0.0.1:8081",
            );
            let response = sent.await;
            (response.status(), page_of(response).await)
        };
        let named = post(
            "/hs-admin/user-edit",
            "update-user_601",
            &format!("user_id=601&{edit}"),
        )
        .await;
        let empty = post(
            "/hs-admin/profile",
            "update-user_1",
            &format!("user_id=&{edit}"),
        )
        .await;
        // The form of user 601 where they are named, the current user's where
        // `user_id` is empty.
        let (named_broken, empty_broken) = (broken_user == 601, broken_user == 1);
        for (what, (status, page), broken) in [
            ("named", named, named_broken),
            ("empty", empty, empty_broken),
        ] {
            if broken {
                assert_eq!(status, StatusCode::NOT_IMPLEMENTED, "{broken_user} {what}");
            } else {
                assert_eq!(status, StatusCode::OK, "{broken_user} {what}");
                assert!(page.contains(nickname), "{broken_user} {what}");
            }
        }
    }
}
