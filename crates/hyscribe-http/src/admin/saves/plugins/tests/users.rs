// SPDX-License-Identifier: AGPL-3.0-or-later

//! What the test extension does to the Users screen (`restrict_manage_users`,
//! `views_users`, `user_row_actions`) and to a new login
//! (`illegal_user_logins`), against PHP's, as
//! `reference/plugins/users-golden.sh` recorded them.

use axum::http::{Method, Request, header};
use hyscribe_config::{Database, Mode};
use sqlx::Connection as _;
use tower::ServiceExt;

use super::*;
use crate::Site;
use crate::admin::tests::{SAVES, page_of, session_nonce};

const GOLDEN: &str = include_str!("../../../../../tests/golden/extension-users.tsv");

/// What a request is answered: the status, the `Location` header and the page.
struct Answered {
    status: u16,
    location: String,
    page: String,
}

/// `uri` asked with `cookies` (a POST of `sent`, a content type and a body,
/// when given) and `nonce` as `X-WP-Nonce`.
async fn ask(
    site: &Arc<Site>,
    uri: &str,
    cookies: &str,
    sent: Option<(&str, &str)>,
    nonce: Option<&str>,
) -> Answered {
    let mut request = Request::builder()
        .method(if sent.is_some() {
            Method::POST
        } else {
            Method::GET
        })
        .uri(uri)
        .header(header::HOST, "127.0.0.1:8081");
    if !cookies.is_empty() {
        request = request.header(header::COOKIE, cookies);
    }
    if let Some(nonce) = nonce {
        request = request.header("x-wp-nonce", nonce);
    }
    let body = match sent {
        Some((kind, body)) => {
            request = request.header(header::CONTENT_TYPE, kind);
            body.to_string()
        }
        None => String::new(),
    };
    let request = request.body(axum::body::Body::from(body)).unwrap();
    let response = crate::live(Arc::clone(site)).oneshot(request).await;
    let response = response.unwrap();
    let status = response.status().as_u16();
    let location = response.headers().get(header::LOCATION);
    let location = location.map_or(String::new(), |to| to.to_str().unwrap().to_string());
    Answered {
        status,
        location,
        page: page_of(response).await,
    }
}

/// The page between the heading of the screen and the end of its form.
fn list_of(page: &str) -> &str {
    let start = page.find("<div class=\"wrap\">").unwrap();
    let rest = page.get(start..).unwrap();
    rest.get(..rest.find("</form>").unwrap()).unwrap()
}

/// The first `<div>` of `page` that is an error: `login_error`, or of the
/// class `error` or `notice-error`, up to the first `</div>`; empty for none.
fn error_of(page: &str) -> String {
    let mut rest = page;
    while let Some(at) = rest.find("<div") {
        let tag_end = rest.get(at..).unwrap().find('>').unwrap() + at;
        let tag = rest.get(at..tag_end).unwrap();
        let class = tag
            .split_once("class=\"")
            .map_or("", |(_, after)| after.split('"').next().unwrap());
        let wanted = tag.contains("id=\"login_error\"")
            || class
                .split_whitespace()
                .any(|word| word == "error" || word == "notice-error");
        if wanted {
            let end = rest.get(at..).unwrap().find("</div>").unwrap() + at + 6;
            return rest.get(at..end).unwrap().to_string();
        }
        rest = rest.get(at + 4..).unwrap();
    }
    String::new()
}

/// A REST answer's JSON as an error, or `created`; a page's error block.
fn shown(page: &str) -> String {
    if page.starts_with('{') {
        if page.starts_with("{\"code\":") {
            page.to_string()
        } else {
            "created".into()
        }
    } else {
        error_of(page)
    }
}

/// Where a `Location` points, as the oracle's is written, ends with.
fn place(location: &str) -> String {
    location
        .replace("http://127.0.0.1:8081", "")
        .replace("/wp-login.php", "/hs-login")
        .replace("/wp-admin/", "/hs-admin/")
        .replace(".php", "")
}

/// The users made and the first names set, as the script reads them.
async fn users(config: &Database) -> String {
    let sql = "SELECT CONCAT( IFNULL( ( SELECT GROUP_CONCAT( CONCAT_WS( '|', user_login, user_email ) ORDER BY user_login SEPARATOR ';' ) FROM wp_users WHERE ID > 1 ), '' ), \
        '/', IFNULL( ( SELECT GROUP_CONCAT( meta_value ORDER BY user_id ) FROM wp_usermeta WHERE meta_key = 'first_name' AND user_id IN ( 611, 612 ) ), '' ) )";
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&config.host)
        .port(config.port)
        .database(&config.name)
        .username(&config.user)
        .password(config.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    sqlx::query_scalar(sql).fetch_one(&mut conn).await.unwrap()
}

/// An option written as the plugin's states are.
async fn option(config: &Database, name: &str, value: &str) {
    let writer = Writer::open(config, Mode::Primary).await.unwrap().unwrap();
    let mut write = writer.begin().await.unwrap();
    let value = Value::String(value.as_bytes().to_vec());
    update_option(&mut write, name, &value, None).await.unwrap();
    write.commit().await.unwrap();
}

/// The install with the test extension active, user 1 logged in, and the
/// users of `reference/users-list/content.sql` added and deleted, as the
/// script leaves the next user's ID.
async fn active(dir: &Path) -> (Arc<Site>, String, tempfile::TempDir, Database) {
    let config = Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let writer = Writer::open(&config, Mode::Primary).await.unwrap();
    let (site, cookies, plugins) = served(hyscribe_testkit::saves::name(), writer, dir).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    (site, cookies, plugins, config)
}

const CONTENT: &str = include_str!("../../../../../../../reference/users-list/content.sql");
const REMOVE: &str = "DELETE FROM wp_users WHERE ID BETWEEN 601 AND 607; \
    DELETE FROM wp_usermeta WHERE umeta_id BETWEEN 601 AND 629; \
    DELETE FROM wp_posts WHERE ID BETWEEN 601 AND 604;";

/// The Users list with the hooks on, as PHP prints it: a mark above and
/// below the table, a view of its own, and the links under each row.
#[tokio::test(flavor = "multi_thread")]
async fn the_users_list_hooks_are_php_s() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins, config) = active(dir.path()).await;
    option(&config, "ext_hooks", "admin").await;
    raw_sql(&config, CONTENT).await;
    let mut seen = 0;
    for line in GOLDEN.lines().filter(|line| line.starts_with("list\t")) {
        let [_, path, page] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let php = String::from_utf8(hyscribe_testkit::unhex(page)).unwrap();
        let php = hyscribe_testkit::hs_admin_page(&php);
        let asked = format!("/hs-admin/{}", path.replacen(".php", "", 1));
        let ours = ask(&site, &asked, &cookies, None, None).await;
        assert_eq!(ours.status, 200, "{path}");
        same(
            &compared(list_of(&php)),
            &compared(list_of(&ours.page)),
            path,
        );
        seen += 1;
    }
    assert_eq!(seen, 3);
    raw_sql(&config, REMOVE).await;
}

/// A login `illegal_user_logins` lists is refused, in any case, where it is
/// registered, added, created through the REST API and saved in a profile,
/// as PHP refuses it, and an allowed one is made.
#[tokio::test(flavor = "multi_thread")]
async fn a_listed_login_is_refused_as_php_refuses_it() {
    const FORM: &str = "application/x-www-form-urlencoded";
    // The script's cases in its order: the case, how it is asked, the login
    // or user ID, the address and, for a profile, the nickname.
    const CASES: [(&str, &str, &str, &str, &str); 12] = [
        (
            "register-lower",
            "register",
            "blocked",
            "blocked@example.test",
            "",
        ),
        (
            "register-upper",
            "register",
            "BLOCKED",
            "upper@example.test",
            "",
        ),
        (
            "register-allowed",
            "register",
            "reg-fine",
            "reg-fine@example.test",
            "",
        ),
        (
            "add-lower",
            "add",
            "blocked",
            "add-blocked@example.test",
            "",
        ),
        ("add-upper", "add", "BLOCKED", "add-upper@example.test", ""),
        (
            "add-allowed",
            "add",
            "add-fine",
            "add-fine@example.test",
            "",
        ),
        (
            "rest-lower",
            "rest",
            "blocked",
            "rest-blocked@example.test",
            "",
        ),
        (
            "rest-upper",
            "rest",
            "BLOCKED",
            "rest-upper@example.test",
            "",
        ),
        (
            "rest-allowed",
            "rest",
            "rest-fine",
            "rest-fine@example.test",
            "",
        ),
        (
            "edit-lower",
            "edit",
            "611",
            "blocked@example.test",
            "blocked",
        ),
        (
            "edit-upper",
            "edit",
            "611",
            "blocked@example.test",
            "BLOCKED",
        ),
        (
            "edit-allowed",
            "edit",
            "612",
            "edited@example.test",
            "edited",
        ),
    ];
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins, config) = active(dir.path()).await;
    raw_sql(&config, CONTENT).await;
    raw_sql(&config, REMOVE).await;
    option(&config, "ext_hooks", "illegal").await;
    option(&config, "users_can_register", "1").await;
    let rest_nonce = session_nonce(&site, &cookies, "wp_rest").await;
    let encoded = |text: &str| text.replace('@', "%40");
    let mut seen = 0;
    for (case, kind, who, email, nickname) in CASES {
        match case {
            "edit-lower" => {
                raw_sql(
                    &config,
                    include_str!("../../../../../../../reference/plugins/users.sql"),
                )
                .await
            }
            "edit-upper" => {
                raw_sql(
                    &config,
                    "UPDATE wp_users SET user_login = 'BLOCKED' WHERE ID = 611",
                )
                .await
            }
            _ => {}
        }
        let ours = match kind {
            "register" => {
                let form = format!("user_login={who}&user_email={}", encoded(email));
                ask(
                    &site,
                    "/hs-login?action=register",
                    "",
                    Some((FORM, &form)),
                    None,
                )
                .await
            }
            "add" => {
                let nonce = session_nonce(&site, &cookies, "create-user").await;
                let form = format!(
                    "action=createuser&_wpnonce_create-user={nonce}&user_login={who}&email={}&pass1=Pass+1&pass2=Pass+1&role=subscriber&createuser=Add+User",
                    encoded(email)
                );
                ask(
                    &site,
                    "/hs-admin/user-new",
                    &cookies,
                    Some((FORM, &form)),
                    None,
                )
                .await
            }
            "rest" => {
                let body = format!(
                    "{{\"username\":\"{who}\",\"email\":\"{email}\",\"password\":\"secret-pass\"}}"
                );
                let sent = Some(("application/json", body.as_str()));
                ask(
                    &site,
                    "/?rest_route=/wp/v2/users",
                    &cookies,
                    sent,
                    Some(&rest_nonce),
                )
                .await
            }
            _ => {
                let nonce = session_nonce(&site, &cookies, &format!("update-user_{who}")).await;
                let form = format!(
                    "action=update&user_id={who}&_wpnonce={nonce}&email={}&nickname={nickname}&display_name={nickname}&first_name=Changed&role=subscriber&pass1=&pass2=",
                    encoded(email)
                );
                ask(
                    &site,
                    "/hs-admin/user-edit",
                    &cookies,
                    Some((FORM, &form)),
                    None,
                )
                .await
            }
        };
        let row = GOLDEN
            .lines()
            .find(|line| line.starts_with(&format!("login\t{case}\t")));
        let [_, _, status, location, error, made] =
            row.unwrap().split('\t').collect::<Vec<_>>()[..]
        else {
            panic!("{case}");
        };
        // The user forms shown again with their errors answer PHP's status
        // (the page itself is the user form goldens'), the rows as PHP leaves.
        if !error.is_empty() && matches!(kind, "add" | "edit") {
            assert_eq!(ours.status.to_string(), status, "{case}");
            assert_eq!(users(&config).await, made, "{case}");
            seen += 1;
            continue;
        }
        assert_eq!(ours.status.to_string(), status, "{case}");
        assert_eq!(ours.location.is_empty(), location.is_empty(), "{case}");
        // A REST answer's own address is not compared, only that it has one.
        if kind != "rest" {
            assert!(
                place(&ours.location).ends_with(&place(location)),
                "{case}: {}",
                ours.location
            );
        }
        let php = String::from_utf8(hyscribe_testkit::unhex(error)).unwrap();
        same(&php, &shown(&ours.page), case);
        assert_eq!(users(&config).await, made, "{case}");
        seen += 1;
    }
    assert_eq!(seen, 12);
}
