// SPDX-License-Identifier: AGPL-3.0-or-later

//! The heartbeat of `reference/heartbeat/golden.sh`, sent to hs-admin over
//! `reference/revisions/content.sql` on `wordpress_saves`, with a writer.

use std::sync::Arc;

use axum::response::Response;
use hyscribe_config::Mode;
use hyscribe_db::Writer;
use sqlx::{Connection as _, Executor as _};
use tokio::runtime::Handle;

use crate::Site;
use crate::admin::tests::{SAVES, logged_in, page_of, send, with_values};
use crate::login::{LoginReads, Names};

const GOLDEN: &str = include_str!("../../../../tests/golden/heartbeat.tsv");

/// `wordpress_saves` with the fixture, the revisions' content and `sql`.
async fn loaded(sql: &str) -> hyscribe_config::Database {
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let content = include_str!("../../../../../../reference/revisions/content.sql");
    for statement in [content, sql].into_iter().filter(|sql| !sql.is_empty()) {
        let statement = sqlx::AssertSqlSafe(statement.to_string());
        conn.execute(sqlx::raw_sql(statement)).await.unwrap();
    }
    db
}

/// The site on `db` with a writer, and its login cookies.
async fn writing(db: &hyscribe_config::Database, dir: &std::path::Path) -> (Arc<Site>, String) {
    let (site, cookies) = logged_in(hyscribe_testkit::saves::name(), dir).await;
    let writer = Writer::open(db, Mode::Primary).await.unwrap();
    (
        Arc::new(Arc::try_unwrap(site).ok().unwrap().with_writer(writer)),
        cookies,
    )
}

/// The session token of the logged in cookie in `cookies`.
fn token(cookies: &str) -> Vec<u8> {
    let cookie = cookies
        .split("; ")
        .find(|c| c.starts_with("hyscribe_logged_in_"));
    let value = hyscribe_phpser::urldecode(cookie.unwrap().split_once('=').unwrap().1.as_bytes());
    let parsed = hyscribe_auth::cookie::parse_auth_cookie(&value).unwrap();
    parsed.token.to_vec()
}

/// The heartbeat nonce of `cookies`' session at `now`.
async fn nonce(site: &Arc<Site>, cookies: &str, now: i64) -> String {
    let (site, token) = (Arc::clone(site), token(cookies));
    tokio::task::spawn_blocking(move || {
        let mut reads = LoginReads::new(&site, Handle::current(), now);
        reads.act_as(1, token);
        hyscribe_admin::login::Site::nonce(&reads, "heartbeat-nonce")
    })
    .await
    .unwrap()
}

/// `body` sent to `admin-ajax`.
async fn beat(site: &Arc<Site>, cookies: &str, body: &str) -> Response {
    let form = ("application/x-www-form-urlencoded", body);
    send(site, "POST", "/hs-admin/admin-ajax", cookies, Some(form)).await
}

/// Each role's heartbeats answer as PHP's: the nonces refreshed, the locks
/// checked and renewed, the visitor's; what PHP fails on is not ported.
#[tokio::test(flavor = "multi_thread")]
async fn heartbeats_answer_as_php() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let mut compared = 0;
    // `noavatars`: the administrator, with avatars turned off.
    for role in ["-", "administrator", "author", "contributor", "noavatars"] {
        let sql = match role {
            "-" | "administrator" => String::new(),
            "noavatars" => {
                "UPDATE wp_options SET option_value = '' WHERE option_name = 'show_avatars'".into()
            }
            role => format!(
                "UPDATE wp_usermeta SET meta_value = 'a:1:{{s:{}:\"{role}\";b:1;}}' WHERE user_id = 1 AND meta_key = 'wp_capabilities'",
                role.len()
            ),
        };
        let db = loaded(&sql).await;
        let (site, cookies) = writing(&db, dir.path()).await;
        let now = crate::now();
        let (fresh, old) = (
            nonce(&site, &cookies, now).await,
            nonce(&site, &cookies, now - 43_200).await,
        );
        for line in GOLDEN
            .lines()
            .filter(|line| line.starts_with(&format!("{role}\t")))
        {
            let [_, body, status, php] = line.split('\t').collect::<Vec<_>>()[..] else {
                panic!("{line}");
            };
            let sent = body.replace("%nonce%", &fresh).replace("%old_nonce%", &old);
            let cookies = if role == "-" { "" } else { cookies.as_str() };
            let response = beat(&site, cookies, &sent).await;
            if status == "500" {
                assert_eq!(response.status().as_u16(), 501, "{body}");
                compared += 1;
                continue;
            }
            assert_eq!(response.status().as_str(), status, "{role} {body}");
            let ours = page_of(response).await;
            assert_eq!(with_values(php, &ours), ours, "{role} {body}");
            compared += 1;
        }
    }
    assert_eq!(compared, 26);
}

/// A logged in user whose auth cookie expired within its grace is told
/// to log in again. Without a writer the heartbeat refuses a write.
#[tokio::test(flavor = "multi_thread")]
async fn heartbeat_edges() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let db = loaded("").await;
    let (site, cookies) = writing(&db, dir.path()).await;
    let now = crate::now();
    let fresh = nonce(&site, &cookies, now).await;
    let body = format!("action=heartbeat&_nonce={fresh}");
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let query = sqlx::query_scalar("SELECT user_pass FROM wp_users WHERE ID = 1");
    let pass: String = query.fetch_one(&mut conn).await.unwrap();
    // The lock renewed is written as PHP writes it.
    let renew = format!("{body}&data[wp-refresh-post-lock][post_id]=1309");
    let held = async || site.db.post_meta(1309, "_edit_lock").await.unwrap();
    let before = hyscribe_testkit::cache::cached(&site.db, &held).await;
    let answer = page_of(beat(&site, &cookies, &renew).await).await;
    assert_ne!(held().await, before);
    let lock =
        "SELECT meta_value FROM wp_postmeta WHERE post_id = 1309 AND meta_key = '_edit_lock'";
    let lock: String = sqlx::query_scalar(lock).fetch_one(&mut conn).await.unwrap();
    assert!(
        answer.contains(&format!("\"new_lock\":\"{lock}\"")),
        "{answer}"
    );
    assert!(lock.ends_with(":1"));
    let salt = site.salt("auth", |_| None).unwrap();
    let expired = hyscribe_auth::cookie::generate_auth_cookie(
        b"admin",
        pass.as_bytes(),
        now - 60,
        &token(&cookies),
        &salt,
    );
    let expired = String::from_utf8(hyscribe_phpser::urlencode(&expired)).unwrap();
    let auth = format!("{}={expired}", Names::new(&site).auth(false));
    let answer = page_of(beat(&site, &auth, &body).await).await;
    assert!(answer.starts_with("{\"wp-auth-check\":false,"), "{answer}");
    // An autosave is refused without its nonce, and not ported for what is
    // no array.
    let autosave = format!("{body}&data[wp_autosave][post_id]=1");
    let answer = page_of(beat(&site, &cookies, &autosave).await).await;
    let refused = "{\"wp_autosave\":{\"success\":false,\"message\":\"Error while saving.\"}";
    assert!(answer.starts_with(refused), "{answer}");
    let nonce = crate::admin::tests::session_nonce(&site, &cookies, "update-post_1").await;
    let autosave = format!("{autosave}&data[wp_autosave][_wpnonce]={nonce}");
    let answer = page_of(beat(&site, &cookies, &autosave).await).await;
    let saved = "{\"wp_autosave\":{\"success\":true,\"message\":\"Draft saved at ";
    assert!(answer.starts_with(saved), "{answer}");
    let response = beat(&site, &cookies, &format!("{body}&data[wp_autosave]=1")).await;
    assert_eq!(response.status().as_u16(), 501);
    let unwritten = Arc::new(Arc::try_unwrap(site).ok().unwrap().with_writer(None));
    let response = beat(&unwritten, &cookies, &body).await;
    assert_eq!(response.status().as_u16(), 403);
}

/// A date error dies in edit_post() but comes back as a WP_Error
/// from the revision path of wp_autosave().
#[tokio::test(flavor = "multi_thread")]
async fn the_same_invalid_date_ends_only_the_own_draft_heartbeat() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let db = loaded("").await;
    let (site, cookies) = writing(&db, dir.path()).await;
    let fresh = nonce(&site, &cookies, crate::now()).await;
    for id in [1314, 1301] {
        let action = format!("update-post_{id}");
        let token = crate::admin::tests::session_nonce(&site, &cookies, &action).await;
        let mut form = format!("action=heartbeat&_nonce={fresh}");
        let date = "edit_date=1&aa=2026&mm=02&jj=31&hh=1&mn=1&ss=1";
        let fields = format!("post_id={id}&post_type=post&_wpnonce={token}&{date}");
        for pair in fields.split('&') {
            let (key, value) = pair.split_once('=').unwrap();
            form.push_str(&format!("&data[wp_autosave][{key}]={value}"));
        }
        let answer = page_of(beat(&site, &cookies, &form).await).await;
        if id == 1314 {
            assert_eq!(answer, "Invalid date.");
        } else {
            let start = r#"{"wp_autosave":{"success":false,"message":"Invalid date."},"wp-auth-check":true,"server_time":"#;
            assert!(answer.starts_with(start), "{answer}");
        }
    }
}

/// A heartbeat on the fixture past each statement budget, rolled back:
/// the lock renewed and the posts' locks read stop at a database error;
/// a holder whose name JSON cannot encode, and a post ID given as a string,
/// are not ported.
#[tokio::test(flavor = "multi_thread")]
async fn heartbeats_past_database_errors() {
    use crate::admin::saves::tests::{acted, admin, asked, fields, turn, writer};
    use sqlx::Acquire as _;
    let _turn = turn().await;
    let site = crate::tests::oracle_site().await;
    let site = crate::admin::tests::salted(Arc::try_unwrap(site).ok().unwrap());
    let reads = LoginReads::new(&site, Handle::current(), 0);
    let admin = admin(&site, &reads);
    let nonce = super::read(|| super::Acting::create_nonce(&admin, "heartbeat-nonce"));
    let fixture = hyscribe_testkit::fixture_database();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&fixture.host)
        .port(fixture.port)
        .database(&fixture.name)
        .username(&fixture.user)
        .password(fixture.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let outer = sqlx::Connection::begin(&mut conn).await;
    let mut outer = outer.unwrap();
    let conn = outer.acquire().await.unwrap();
    let writer = writer().await;
    let mut beat = async |body: &str| {
        let post = fields(&format!("action=heartbeat&{body}"));
        let asked = asked("/hs-admin/admin-ajax", &[], &post);
        let handler = super::heartbeat;
        acted(&writer, conn, (handler, &admin), &asked).await
    };
    let fresh = |data: &str| format!("_nonce={nonce}&{data}");
    let renew = fresh("data[wp-check-locked-posts][]=post-1&data[wp-refresh-post-lock][post_id]=1");
    let renewed = beat(&renew).await;
    match renewed {
        Ok(super::Ajax::Json(json)) => assert!(json.contains("new_lock"), "{json}"),
        other => panic!("{:?}", other.err()),
    }
    let string = beat("_nonce=bad&data[wp-refresh-metabox-loader-nonces]=2").await;
    assert!(matches!(string, Err(hyscribe_write::Error::Unported(_))));
}

/// `heartbeat_received` gets the response so far, the data sent and the
/// screen, answers that are arrays are taken, and no one else's.
#[test]
fn extensions_filter_the_response() {
    use hyscribe_phpser::{Key, Value};
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let response = vec![(key("a"), Value::Int(1))];
    let data = vec![(key("wc-refresh-order-lock"), Value::Int(5))];
    let ask = |answers: &[(&str, Value)]| {
        hyscribe_testkit::hooks::recorded(answers, || {
            super::received(response.clone(), &data, b"edit-post")
        })
    };
    let (kept, fired) = ask(&[]);
    assert_eq!(kept, response);
    let given = vec![
        Value::Array(data.clone()),
        Value::String(b"edit-post".to_vec()),
    ];
    let hook = "heartbeat_received".to_string();
    assert_eq!(fired, [(hook, Value::Array(response.clone()), given)]);
    let answer = vec![(key("a"), Value::Int(2)), (key("b"), Value::Bool(true))];
    let (taken, _) = ask(&[("heartbeat_received", Value::Array(answer.clone()))]);
    assert_eq!(taken, answer);
    let (refused, _) = ask(&[("heartbeat_received", Value::Int(3))]);
    assert_eq!(refused, response);
}

/// `$screen_id` is the key of the screen sent, `front` when none was.
#[test]
fn the_screen_is_a_key_or_front() {
    use hyscribe_phpser::{Key, Value};
    let post = |screen: Option<&[u8]>| -> Vec<(Key, Value)> {
        screen
            .map(|screen| {
                (
                    Key::String(b"screen_id".to_vec()),
                    Value::String(screen.to_vec()),
                )
            })
            .into_iter()
            .collect()
    };
    assert_eq!(super::screen_id(&post(None)), b"front");
    assert_eq!(super::screen_id(&post(Some(b""))), b"front");
    assert_eq!(super::screen_id(&post(Some(b"0"))), b"front");
    assert_eq!(
        super::screen_id(&post(Some(b"Edit-Post<b>"))),
        b"edit-postb"
    );
}

/// The nonces `refresh_nonces` made are not given to extensions, and the
/// answer an extension sends keeps them as they were: it neither replaces
/// them, nor adds one of its own, nor leaves one out.
#[test]
fn extensions_do_not_see_or_change_the_fresh_nonces() {
    use hyscribe_phpser::{Key, Value};
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let replace = Value::Array(vec![(key("_wpnonce"), text("fresh"))]);
    let response = vec![
        (key("wp-refresh-post-nonces"), replace.clone()),
        (
            key("wp-refresh-metabox-loader-nonces"),
            Value::Array(vec![(key("replace"), replace)]),
        ),
        (key("rest_nonce"), text("rest")),
        (key("heartbeat_nonce"), text("beat")),
        (key("a"), Value::Int(1)),
    ];
    let data = vec![(key("wc-refresh-order-lock"), Value::Int(5))];
    let ask = |answers: &[(&str, Value)]| {
        hyscribe_testkit::hooks::recorded(answers, || {
            super::received(response.clone(), &data, b"edit-post")
        })
    };
    let (kept, fired) = ask(&[]);
    assert_eq!(kept, response);
    let shown = vec![(key("a"), Value::Int(1))];
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].1, Value::Array(shown));
    // An answer that forges them, or holds none, changes none.
    let forged = vec![
        (key("rest_nonce"), text("forged")),
        (key("wp-refresh-post-nonces"), text("forged")),
        (key("b"), Value::Bool(true)),
    ];
    let (taken, _) = ask(&[("heartbeat_received", Value::Array(forged))]);
    let mut expected = response[..4].to_vec();
    expected.push((key("b"), Value::Bool(true)));
    assert_eq!(taken, expected);
    let (emptied, _) = ask(&[("heartbeat_received", Value::Array(Vec::new()))]);
    assert_eq!(emptied, response[..4].to_vec());
}

/// Extensions get at most 64 KiB, 64 keys and 3 levels of the data the page
/// sent, and what they send back is taken only within the same bounds.
#[test]
fn what_extensions_get_and_send_is_bounded() {
    use hyscribe_phpser::{Key, Value};
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let text = |len: usize| Value::String(vec![b'x'; len]);
    let response = vec![(key("a"), Value::Int(1))];
    let run = |data: Vec<(Key, Value)>, answer: Value| {
        let answers = [("heartbeat_received", answer)];
        let ran = hyscribe_testkit::hooks::recorded(&answers, || {
            super::received(response.clone(), &data, b"front")
        });
        (ran.0, ran.1.len())
    };
    let one = |value: Value| vec![(key("d"), value)];
    let small = Value::Array(vec![(key("b"), Value::Int(2))]);
    let taken = vec![(key("b"), Value::Int(2))];
    // The data at its bounds is given, past them it is not.
    let deep = |levels: usize| {
        (1..levels).fold(Value::Int(1), |inner, _| {
            Value::Array(vec![(key("k"), inner)])
        })
    };
    let many = |n: usize| -> Vec<(Key, Value)> {
        (0..n)
            .map(|n| (Key::Int(n as i64), Value::Int(1)))
            .collect()
    };
    let fits = [one(text(65_528)), one(deep(3)), many(64)];
    for data in fits {
        assert_eq!(run(data, small.clone()), (taken.clone(), 1));
    }
    let past = [one(text(65_529)), one(deep(4)), many(65)];
    for data in past {
        assert_eq!(run(data, small.clone()), (response.clone(), 0));
    }
    // An answer past the bounds is not taken.
    let big = Value::Array(vec![(key("b"), text(65_529))]);
    assert_eq!(run(one(Value::Int(1)), big), (response.clone(), 1));
    let nested = Value::Array(vec![(key("b"), deep(4))]);
    assert_eq!(run(one(Value::Int(1)), nested), (response, 1));
}

/// The avatar callbacks of a post's holder are told the user's ID, and
/// initials come from the name shown.
#[tokio::test(flavor = "multi_thread")]
async fn the_holder_s_avatars_are_asked_for_by_id_and_name() {
    let _saves = SAVES.lock().await;
    let initials =
        "UPDATE wp_options SET option_value = 'initials' WHERE option_name = 'avatar_default'";
    let db = loaded(initials).await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = logged_in(&db.name, dir.path()).await;
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let mut reads = LoginReads::new(&site, handle, crate::now());
        reads.act_as(1, Vec::new());
        let user = reads.reads.wait(site.db.user(1)).unwrap();
        let admin = crate::admin::Admin::new(&reads, &site, user);
        let holder = (
            77,
            hyscribe_db::UserFields {
                display_name: b"Zoe Quill".to_vec(),
                ..Default::default()
            },
        );
        let made = || super::holder(&admin, &holder, "%s", [18, 36]);
        let shown = made().get_str("avatar_src").unwrap().to_php_string();
        let shown = String::from_utf8(shown).unwrap();
        assert!(shown.contains("initials=ZQ"), "{shown}");
        let (_, fired) = hyscribe_testkit::hooks::recorded(&[], made);
        let asked = fired
            .iter()
            .filter(|(hook, ..)| hook == "pre_get_avatar_data");
        let told: Vec<_> = asked.map(|(.., args)| args[0].clone()).collect();
        assert_eq!(told, vec![hyscribe_phpser::Value::Int(77); 2]);
    })
    .await
    .unwrap();
}

/// The session expiry dialog opens and closes: a heartbeat of a session
/// past its cookie's expiry answers `wp-auth-check` false, which opens the
/// dialog; the dialog's login gives the session's new cookies, and the next
/// heartbeat answers true, which closes it; a visitor's always opens it.
#[tokio::test(flavor = "multi_thread")]
async fn the_dialog_opens_when_the_session_expires_and_closes_on_login() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let db = loaded("").await;
    let (site, cookies) = writing(&db, dir.path()).await;
    let now = crate::now();
    let fresh = nonce(&site, &cookies, now).await;
    let body = format!("action=heartbeat&_nonce={fresh}");
    let answer = page_of(beat(&site, &cookies, &body).await).await;
    assert!(answer.starts_with("{\"wp-auth-check\":true,"), "{answer}");
    // The auth cookie past its expiry, within the hour a heartbeat is given.
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let query = sqlx::query_scalar("SELECT user_pass FROM wp_users WHERE ID = 1");
    let pass: String = query.fetch_one(&mut conn).await.unwrap();
    let salt = site.salt("auth", |_| None).unwrap();
    let expired = hyscribe_auth::cookie::generate_auth_cookie(
        b"admin",
        pass.as_bytes(),
        now - 60,
        &token(&cookies),
        &salt,
    );
    let expired = String::from_utf8(hyscribe_phpser::urlencode(&expired)).unwrap();
    let auth = format!("{}={expired}", Names::new(&site).auth(false));
    let answer = page_of(beat(&site, &auth, &body).await).await;
    assert!(answer.starts_with("{\"wp-auth-check\":false,"), "{answer}");
    // The dialog: its form, then the login of its form.
    let form = crate::login::tests::send(
        &site,
        "GET",
        "/hs-login?interim-login=1&wp_lang=en_US",
        "",
        "",
    )
    .await;
    assert!(form.body.contains("name=\"interim-login\" value=\"1\""));
    let login = "log=admin&pwd=reference-only-password&testcookie=1&interim-login=1";
    let test = "hyscribe_test_cookie=WP%20Cookie%20check";
    let sent = crate::login::tests::send(&site, "POST", "/hs-login", test, login).await;
    assert!(sent.body.contains("interim-login-success"));
    let renewed: Vec<String> = sent
        .headers
        .get_all(axum::http::header::SET_COOKIE)
        .iter()
        .skip(1)
        .map(|cookie| {
            cookie
                .to_str()
                .unwrap()
                .split(';')
                .next()
                .unwrap()
                .to_string()
        })
        .collect();
    let renewed = renewed.join("; ");
    let fresh = nonce(&site, &renewed, now).await;
    let body = format!("action=heartbeat&_nonce={fresh}");
    let answer = page_of(beat(&site, &renewed, &body).await).await;
    assert!(answer.starts_with("{\"wp-auth-check\":true,"), "{answer}");
}
