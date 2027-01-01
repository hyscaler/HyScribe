// SPDX-License-Identifier: AGPL-3.0-or-later

//! `reference/comment-post/golden.sh`'s cases, each in a transaction on the
//! fixture database that is rolled back: the answer compared with PHP's,
//! and the rows with the write oracle's; then the route itself.

use axum::body::Body;
use hyscribe_config::Mode;
use hyscribe_db::{Connection, Writer};
use hyscribe_testkit::fixture_database;
use hyscribe_testkit::writes::check_writes;
use sqlx::Connection as _;
use tower::ServiceExt;

use super::*;
use crate::admin::tests::{logged_in, page_of, salted, send, session_nonce, unwritable};
use crate::{Peer, router};

const GOLDEN: &str = include_str!("../../tests/golden/comment-post.tsv");
const CASES: &str = include_str!("../../../../reference/comment-post/cases.list");
const FORM: &str = "application/x-www-form-urlencoded";
const BOUNDARY: &str = "----HyScribeBoundary";

/// A case of `cases.list`.
pub(super) struct Case {
    pub(super) name: &'static str,
    pub(super) method: &'static str,
    pub(super) admin: bool,
    pub(super) cookie: &'static str,
    pub(super) setup: &'static str,
    pub(super) first: &'static str,
    pub(super) body: &'static str,
}

pub(super) fn cases() -> Vec<Case> {
    let lines = CASES.lines().filter(|line| !line.starts_with('#'));
    lines
        .map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            let [name, method, user, cookie, setup, _, first, body] = fields[..] else {
                panic!("{line}");
            };
            Case {
                name,
                method,
                admin: user == "1",
                cookie,
                setup,
                first,
                body,
            }
        })
        .collect()
}

/// PHP's answer to `case`: status, `Location`, cookies and body.
pub(super) fn php(case: &str) -> (u16, String, String, Vec<u8>) {
    let row = GOLDEN
        .lines()
        .find(|row| row.starts_with(&format!("{case}\t")));
    let fields: Vec<&str> = row.unwrap().split('\t').collect();
    let [_, status, to, cookies, body] = fields[..] else {
        panic!("{case}");
    };
    let body = hyscribe_testkit::unhex(body);
    (status.parse().unwrap(), to.into(), cookies.into(), body)
}

/// The body of a `MULTIPART` case: its pairs as `multipart/form-data`
/// parts, a name starting with `@` a file.
fn multipart(body: &str) -> String {
    let mut out = String::new();
    for pair in body.split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let decode = |text: &str| String::from_utf8(hyscribe_phpser::urldecode(text.as_bytes()));
        let (name, value) = (decode(name).unwrap(), decode(value).unwrap());
        let disposition = match name.strip_prefix('@') {
            Some(file) => {
                format!("name=\"{file}\"; filename=\"picture.txt\"\r\nContent-Type: text/plain")
            }
            None => format!("name=\"{name}\""),
        };
        out += &format!(
            "--{BOUNDARY}\r\nContent-Disposition: form-data; {disposition}\r\n\r\n{value}\r\n"
        );
    }
    out + &format!("--{BOUNDARY}--\r\n")
}

/// The content type of a body made by [`multipart`] or a form.
fn kind_of(body: &str) -> String {
    match body.starts_with("--") {
        true => format!("multipart/form-data; boundary={BOUNDARY}"),
        false => FORM.into(),
    }
}

/// A body with `%aN%` as N letters a and `%nonce%` as `nonce`.
fn expand(body: &str, nonce: &str) -> String {
    let mut out = String::new();
    let mut rest = body.replace("%nonce%", nonce);
    while let Some((before, tail)) = rest.split_once("%a") {
        let (digits, after) = tail.split_once('%').unwrap();
        out = out + before + &"a".repeat(digits.parse().unwrap());
        rest = after.to_string();
    }
    out + &rest
}

/// A response as the golden records it: the new comment's ID as `%id%`,
/// `hash` as `%hash%`, hs-admin as wp-admin, cookies' expiry as `%expires%`
/// and without the attributes HyScribe adds.
pub(super) async fn recorded(
    response: Response,
    id: u64,
    hash: &str,
) -> (u16, String, String, Vec<u8>) {
    let status = response.status().as_u16();
    let to = response
        .headers()
        .get(header::LOCATION)
        .map_or("", |to| to.to_str().unwrap());
    let to = to
        .replace(&format!("comment-{id}"), "comment-%id%")
        .replace(&format!("unapproved={id}"), "unapproved=%id%")
        .replace(&format!("moderation-hash={hash}"), "moderation-hash=%hash%")
        .replace("/hs-admin/", "/wp-admin/");
    let cookies: Vec<String> = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|cookie| {
            let cookie = cookie
                .to_str()
                .unwrap()
                .replace("; HttpOnly; SameSite=Lax", "");
            let (name, rest) = cookie.split_once("expires=").unwrap();
            let (_, path) = rest.split_once("; path=").unwrap();
            format!("{name}%expires%; path={path}")
        })
        .collect();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX).await;
    (status, to, cookies.join("|"), body.unwrap().to_vec())
}

/// The request of `body` from 192.0.2.1 with `cookie`, and its form.
fn asked_of(body: &str, cookie: &str) -> (Asked, Value) {
    let mut headers = HeaderMap::new();
    let kind = kind_of(body);
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_str(&kind).unwrap());
    headers.insert(
        header::USER_AGENT,
        HeaderValue::from_static("HyScribe oracle"),
    );
    headers.insert(header::COOKIE, HeaderValue::from_str(cookie).unwrap());
    let asked = Asked {
        post: true,
        headers,
        body: body.to_string().into(),
        peer: Some([192, 0, 2, 1].into()),
    };
    let form = read_form(kind.as_bytes(), body.as_bytes()).unwrap();
    (asked, form)
}

/// The answer to `body` as one action on `conn`, whose statements after
/// `budget` fail, from 192.0.2.1 with `cookie`.
pub(super) async fn post(
    (site, writer): (&Site, &Writer),
    conn: &mut Connection,
    (body, cookie): (&str, &str),
    budget: Option<usize>,
) -> Response {
    let (asked, form) = asked_of(body, cookie);
    tokio::task::block_in_place(|| {
        let begin: Begin<'_> = Box::pin(async move {
            let mut write = writer.begin_on(conn).await?;
            if let Some(budget) = budget {
                write.fail_after(budget);
            }
            Ok(write)
        });
        answer(site, &asked, &form, (now(), Handle::current()), begin)
    })
}

/// The last comment's ID and moderation hash under the test salts.
pub(super) async fn last_comment(conn: &mut Connection) -> (u64, String) {
    let sql = "SELECT comment_ID, CAST(comment_date_gmt AS CHAR) FROM wp_comments ORDER BY comment_ID DESC LIMIT 1";
    let (id, date): (u64, String) = sqlx::query_as(sql).fetch_one(conn).await.unwrap();
    let hash = hyscribe_phpser::hash_hmac_md5(date.as_bytes(), b"AUTH_KEYAUTH_SALT");
    (id, hash)
}

pub(super) async fn comment_count(conn: &mut Connection) -> i64 {
    let sql = "SELECT COUNT(*) FROM wp_comments";
    sqlx::query_scalar(sql).fetch_one(conn).await.unwrap()
}

/// Every POST of `cases.list` answers as PHP answered it, and writes the
/// rows PHP wrote, from the state its setup SQL and first body leave, the
/// page of a comment on paged comments and a multipart body included.
#[tokio::test(flavor = "multi_thread")]
async fn posts_answer_and_write_as_php() {
    // The admin saves' content shares the users' meta rows, which deadlock.
    let _turn = crate::admin::saves::tests::turn().await;
    let _writes = crate::admin::tests::COMMENT_ROWS.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, logged_in) = logged_in("wordpress", dir.path()).await;
    let nonce = session_nonce(&site, &logged_in, "unfiltered-html-comment_1").await;
    let writer = Writer::open(&fixture_database(), Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let mut pretty = salted(Arc::into_inner(crate::tests::oracle_site().await).unwrap());
    // The site reads its options once, so a case that sets the permalink
    // structure is served by a site that has it set.
    Arc::make_mut(&mut pretty.options)
        .insert("permalink_structure".into(), b"/%postname%/".to_vec());
    pretty.build_rewriter();
    let mut failures = Vec::new();
    for case in cases().iter().filter(|case| case.method != "GET") {
        let on = match case.setup.contains("permalink_structure") {
            true => (&pretty, &writer),
            false => (&*site, &writer),
        };
        let mut cookie: Vec<&str> = Vec::new();
        if case.admin {
            cookie.push(&logged_in);
        }
        if case.cookie != "-" {
            cookie.push(case.cookie);
        }
        let cookie = cookie.join("; ");
        let mut body = expand(case.body, &nonce);
        if case.method == "MULTIPART" {
            body = multipart(&body);
        }
        let setup = async |conn: &mut Connection| {
            for query in case.setup.split("; ").filter(|_| case.setup != "-") {
                sqlx::query(query).execute(&mut *conn).await.unwrap();
            }
            if case.first != "-" {
                post(on, conn, (&expand(case.first, &nonce), &cookie), None).await;
            }
            Ok::<_, String>(())
        };
        let php = php(case.name);
        let mut action = async |conn: &mut Connection, ()| {
            let response = post(on, conn, (&body, &cookie), None).await;
            let (id, hash) = last_comment(conn).await;
            let ours = recorded(response, id, &hash).await;
            if ours != php {
                failures.push(format!("{}: {:?}\n  php {:?}", case.name, ours.0, php.0));
                failures.push(format!(
                    "  {}\n  {}\n  {}\n  {}",
                    ours.1, php.1, ours.2, php.2
                ));
            }
            Ok(())
        };
        if php.0 == 302 {
            let golden = format!("comment-post-{}", case.name);
            let rows = check_writes(&fixture_database(), &golden, setup, action).await;
            if let Err(rows) = rows {
                failures.push(rows);
            }
            continue;
        }
        // A refusal writes nothing.
        let mut conn = connect().await;
        let mut tx = conn.begin().await.unwrap();
        setup(&mut tx).await.unwrap();
        let before = comment_count(&mut tx).await;
        action(&mut tx, ()).await.unwrap();
        assert_eq!(comment_count(&mut tx).await, before, "{}", case.name);
        tx.rollback().await.unwrap();
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

pub(super) async fn connect() -> sqlx::MySqlConnection {
    connect_to(&fixture_database()).await
}

async fn connect_to(db: &hyscribe_config::Database) -> sqlx::MySqlConnection {
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose())
        .charset(&db.charset);
    sqlx::MySqlConnection::connect_with(&options).await.unwrap()
}

/// A statement that fails part way keeps nothing and shows the database
/// error page: a visitor's reply, on paged comments too, and an
/// administrator's comment, under every budget short of success.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_statement_keeps_nothing() {
    let _writes = crate::admin::tests::COMMENT_ROWS.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, logged_in) = logged_in("wordpress", dir.path()).await;
    let writer = Writer::open(&fixture_database(), Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let held =
        "comment_post_ID=1&author=Ann&email=ann%40example.test&comment=A+reply.&comment_parent=1";
    let admin = "comment_post_ID=1&comment=An+administrator%27s+comment.";
    let paged = [
        "UPDATE wp_options SET option_value = '1' WHERE option_name = 'page_comments'",
        "UPDATE wp_options SET option_value = '2' WHERE option_name = 'comments_per_page'",
    ];
    let posts = [
        (held, "", false),
        (admin, logged_in.as_str(), false),
        (held, "", true),
    ];
    for (body, cookie, on) in posts {
        let mut conn = connect().await;
        let mut tx = conn.begin().await.unwrap();
        for sql in paged.iter().filter(|_| on) {
            sqlx::query(*sql).execute(&mut *tx).await.unwrap();
        }
        let before = comment_count(&mut tx).await;
        let mut budget = 0;
        loop {
            let response = post((&site, &writer), &mut tx, (body, cookie), Some(budget)).await;
            if response.status() == StatusCode::FOUND {
                break;
            }
            assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
            assert_eq!(comment_count(&mut tx).await, before, "{body} {budget}");
            budget += 1;
        }
        assert_eq!(comment_count(&mut tx).await, before + 1);
        tx.rollback().await.unwrap();
    }
}

fn request(body: &str, kind: &str) -> axum::http::Request<Body> {
    axum::http::Request::builder()
        .method("POST")
        .uri(PATH)
        .header(header::CONTENT_TYPE, kind)
        .body(Body::from(body.to_string()))
        .unwrap()
}

/// The route: any other method is not allowed; shadow mode refuses every
/// post as read only; a body only PHP reads, or an array to redirect to,
/// is not ported; a refusal is PHP's page; and a comment the database
/// refuses, or a database HyScribe does not write to, is its error page.
#[tokio::test(flavor = "multi_thread")]
async fn the_route_answers_as_php() {
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = logged_in("wordpress", dir.path()).await;
    for method in ["GET", "HEAD", "PUT"] {
        let response = send(&site, method, PATH, "", None).await;
        assert_eq!(response.status().as_u16(), php("get").0);
        assert_eq!(response.headers()[header::ALLOW], "POST");
        assert_eq!(response.headers()[header::CONTENT_TYPE], "text/plain");
        assert_eq!(page_of(response).await, "");
    }
    let closed = cases()
        .into_iter()
        .find(|case| case.name == "closed")
        .unwrap();
    let response = send(&site, "POST", PATH, "", Some((FORM, closed.body))).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert!(page_of(response).await.contains(READ_ONLY));
    let site = unwritable(site, "wp_").await;
    let response = send(&site, "POST", PATH, "", Some((FORM, closed.body))).await;
    let (status, _, _, body) = php("closed");
    assert_eq!(response.status().as_u16(), status);
    let headers = response.headers();
    assert_eq!(headers[header::CONTENT_TYPE], "text/html; charset=UTF-8");
    assert!(
        headers[header::CACHE_CONTROL]
            .to_str()
            .unwrap()
            .contains("no-store")
    );
    assert_eq!(page_of(response).await.into_bytes(), body);
    let multipart_kind = "multipart/form-data; boundary=x";
    // `get_post( -1 )` finds nothing, and PHP exits.
    let negative = "comment_post_ID=-1&author=Ann&email=ann%40example.test&comment=Hi.";
    let response = send(&site, "POST", PATH, "", Some((FORM, negative))).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(page_of(response).await, "");
    for (body, kind) in [("garbage", multipart_kind), ("redirect_to[]=x", FORM)] {
        let response = send(&site, "POST", PATH, "", Some((kind, body))).await;
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED, "{body}");
    }
    // The connection's address is the comment's, which the database refuses.
    let held = cases()
        .into_iter()
        .find(|case| case.name == "held")
        .unwrap();
    let mut held = request(held.body, FORM);
    held.extensions_mut().insert(Peer([192, 0, 2, 1].into()));
    let response = router(Arc::clone(&site)).oneshot(held).await.unwrap();
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let site = unwritable(site, "missing_").await;
    let response = send(&site, "POST", PATH, "", Some((FORM, closed.body))).await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let page = page_of(response).await;
    assert!(
        page.contains("Error establishing a database connection"),
        "{page}"
    );
}

/// `REMOTE_ADDR` is the connection's address, or behind a proxy the last
/// entry of every `X-Forwarded-For` line, with or without a port; none,
/// never the proxy's, where that entry names no address.
#[tokio::test(flavor = "multi_thread")]
async fn the_client_is_the_proxy_s_last_hop() {
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = logged_in("wordpress", dir.path()).await;
    let asked = |lines: &[&[u8]], peer: Option<IpAddr>| {
        let mut headers = HeaderMap::new();
        for line in lines {
            headers.append("x-forwarded-for", HeaderValue::from_bytes(line).unwrap());
        }
        Asked {
            post: true,
            headers,
            body: axum::body::Bytes::new(),
            peer,
        }
    };
    let peer = Some([192, 0, 2, 1].into());
    let direct = asked(&[b"198.51.100.7"], peer);
    assert_eq!(remote_addr(&site, &direct), b"192.0.2.1");
    assert_eq!(remote_addr(&site, &asked(&[], None)), b"");
    let site = Arc::try_unwrap(site)
        .ok()
        .unwrap()
        .with_proxy(crate::tests::trusted("192.0.2.0/24"));
    assert_eq!(remote_addr(&site, &direct), b"198.51.100.7");
    assert_eq!(remote_addr(&site, &asked(&[], peer)), b"192.0.2.1");
    // A peer outside `TRUSTED_PROXIES`, or none, names itself, not the header.
    let stranger = Some([203, 0, 113, 50].into());
    let forged = asked(&[b"198.51.100.7"], stranger);
    assert_eq!(remote_addr(&site, &forged), b"203.0.113.50");
    assert_eq!(remote_addr(&site, &asked(&[b"198.51.100.7"], None)), b"");
    let mapped = Some("::ffff:192.0.2.9".parse().unwrap());
    assert_eq!(
        remote_addr(&site, &asked(&[b"198.51.100.7"], mapped)),
        b"198.51.100.7"
    );
    let cases: [(&[&str], &str); 8] = [
        (&["203.0.113.9, 2001:db8::1 "], "2001:db8::1"),
        (
            &["203.0.113.9", "198.51.100.2, 198.51.100.3"],
            "198.51.100.3",
        ),
        (&["198.51.100.4:5678"], "198.51.100.4"),
        (&["[2001:db8::2]"], "2001:db8::2"),
        (&["x, [2001:db8::3]:443"], "2001:db8::3"),
        (&["198.51.100.5", "unknown"], ""),
        (&["198.51.100.6", ""], ""),
        (&["[198.51.100.7"], ""),
    ];
    for (lines, client) in cases {
        let lines: Vec<&[u8]> = lines.iter().map(|line| line.as_bytes()).collect();
        let found = remote_addr(&site, &asked(&lines, peer));
        assert_eq!(found, client.as_bytes(), "{lines:?}");
    }
    let not_text = asked(&[&b"198.51.100.8"[..], b"\xff"], peer);
    assert_eq!(remote_addr(&site, &not_text), b"");
    let unnamed = client_ip(&site, &asked(&[b"a, unknown "], peer).headers, peer);
    assert_eq!(unnamed, Err(Unnamed("unknown".into())));
}

/// A content type no header can carry reads as none, and a body without a
/// form as only PHP reads it.
#[test]
fn a_form_needs_its_content_type() {
    assert_eq!(read_form(b"\n", b"author=Ann"), None);
    assert_eq!(
        read_form(b"text/plain", b""),
        Some(Value::Array(Vec::new()))
    );
}

/// A read that fails on the way, here the current user's, shows the
/// database error page.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_read_is_the_database_error_page() {
    let mut config = crate::tests::fixture_config();
    config.prefix = hyscribe_config::Prefix::new("missing_").unwrap();
    let db = hyscribe_db::Db::connect(&config).await.unwrap();
    let writer = Writer::open(&fixture_database(), Mode::Primary).await;
    let dir = tempfile::tempdir().unwrap();
    let site = Arc::new(Site {
        db,
        options: Arc::default(),
        home: String::new(),
        theme: Arc::new(hyscribe_render::theme::twentytwentyfive()),
        classic_styled: Arc::default(),
        styled: Arc::new(tokio::sync::Mutex::new((
            "twentytwentyfive".to_owned(),
            None,
            Arc::new(hyscribe_render::theme::twentytwentyfive()),
        ))),
        rewriter: Arc::default(),
        compiled: Arc::default(),
        salts: Vec::new(),
        salt_warning: Arc::default(),
        settings_return: Arc::default(),
        sessions: Some(Arc::new(hyscribe_auth::sessions::Sessions::new(dir.path()))),
        writer: writer.unwrap().map(Arc::new),
        accounts: None,
        defined: Vec::new(),
        urls: Vec::new(),
        public_users: true,
        author_archives: false,
        random_pools: crate::random::Pools::default(),
        proxies: None,
        time_limit: crate::DEFAULT_TIME_LIMIT,
        constants: hyscribe_config::Constants::default(),
        limiter: Arc::new(crate::login::limits::Limiter::new(Default::default())),
        uploads: None,
        extensions: None,
        registry: None,
        browser_install: None,
        running: None,
        install: crate::unconfigured(),
        fetch: None,
        feed_hosts: Arc::default(),
        embed_hosts: Arc::default(),
        oembeds: Arc::default(),
        mailer: Arc::new(crate::mail_off()),
        hooks: Arc::new(()),
        page_cache: None,
        cdn_ttl: None,
        overlay: Arc::default(),
        fetches: Arc::default(),
        waits: Arc::default(),
        switches: Arc::default(),
        user_switching: false,
        write_budget: Arc::new((usize::MAX.into(), 0.into())),
    });
    let cookie = format!(
        "hyscribe_logged_in_{}=admin%7C9999999999%7Ctoken%7Chmac",
        hyscribe_phpser::md5(b"")
    );
    let closed = cases()
        .into_iter()
        .find(|case| case.name == "closed")
        .unwrap();
    let response = send(&site, "POST", PATH, &cookie, Some((FORM, closed.body))).await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let page = page_of(response).await;
    assert!(
        page.contains("Error establishing a database connection"),
        "{page}"
    );
}

/// The link a held comment's author is sent to shows nothing held while
/// its comment is not held (`hyscribe-render` renders a held one).
#[tokio::test(flavor = "multi_thread")]
async fn only_a_held_comment_is_previewed() {
    let site = crate::tests::oracle_site().await;
    let uri = "/?p=1&unapproved=1&moderation-hash=x";
    let response = send(&site, "GET", uri, "", None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let page = page_of(response).await;
    assert!(page.contains("id=\"comment-1\""), "{page}");
    assert!(!page.contains("awaiting moderation"));
}

/// A visitor who does not agree to cookies has them removed, else kept a
/// year; a `redirect_to` of `0` is empty, so the comment's link is used.
#[tokio::test(flavor = "multi_thread")]
async fn cookies_last_a_year_or_go() {
    let _writes = crate::admin::tests::COMMENT_ROWS.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = logged_in("wordpress", dir.path()).await;
    let writer = Writer::open(&fixture_database(), Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let body = "comment_post_ID=1&author=Ann&email=ann%40example.test&comment=Here.&redirect_to=0";
    let consent = format!("{body}&wp-comment-cookies-consent=yes");
    for (body, age) in [(body, "Max-Age=0;"), (&consent, "Max-Age=31536000;")] {
        let mut conn = connect().await;
        let mut tx = conn.begin().await.unwrap();
        let response = post((&site, &writer), &mut tx, (body, ""), None).await;
        let to = response.headers()[header::LOCATION].to_str().unwrap();
        assert!(to.starts_with("http://127.0.0.1:8081/?p=1"), "{to}");
        // The author's cookie: an empty URL's is deleted either way.
        let author = response.headers().get(header::SET_COOKIE).unwrap();
        assert!(author.to_str().unwrap().contains(age), "{author:?}");
        // Removed a year back, as PHP's `time() - YEAR_IN_SECONDS`.
        assert!(!author.to_str().unwrap().contains(" 1970 "), "{author:?}");
        tx.rollback().await.unwrap();
    }
}

/// Capability checks see the post the action read in place of the site's.
#[tokio::test(flavor = "multi_thread")]
async fn capability_checks_see_the_action_s_post() {
    let site = crate::tests::oracle_site().await;
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let mut reads = LoginReads::new(&site, handle, now());
        reads.action_post = Some(CapPost {
            id: 1,
            author: 1,
            status: "private".into(),
            post_type: "post".into(),
            parent: 0,
        });
        let status = |id| hyscribe_auth::caps::CapabilityData::post(&reads, id).map(|p| p.status);
        assert_eq!(status(1).as_deref(), Some("private"));
        assert_eq!(status(2).as_deref(), Some("publish"));
    })
    .await
    .unwrap();
}

/// The front end reads a held comment, here the Theme Test Data's.
#[tokio::test(flavor = "multi_thread")]
async fn held_comments_are_read() {
    let config = hyscribe_config::Database {
        name: "wordpress_ttd".into(),
        ..fixture_database()
    };
    let db = hyscribe_db::Db::connect(&config).await.unwrap();
    let site = Arc::new(Site::load(db, None, None).await.unwrap());
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let reads = crate::reads::Reads::new(&site, handle);
        assert_eq!(reads.held_comment(27).map(|c| c.post_id), Some(1148));
        assert!(reads.held_comment(1).is_none());
    })
    .await
    .unwrap();
}

/// Unpaged, a comment's link is its post's, with the trailing slash of a
/// pretty permalink structure that has one.
#[tokio::test(flavor = "multi_thread")]
async fn a_comment_links_to_its_post() {
    let _writes = crate::admin::tests::COMMENT_ROWS.lock().await;
    let writer = Writer::open(&fixture_database(), Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let mut conn = connect().await;
    let mut tx = conn.begin().await.unwrap();
    let sql = "UPDATE wp_options SET option_value = '/%postname%/' WHERE option_name = 'permalink_structure'";
    sqlx::query(sql).execute(&mut *tx).await.unwrap();
    let mut write = writer.begin_on(&mut tx).await.unwrap();
    let permalink = b"http://127.0.0.1:8081/hello-world";
    let link = comment_link(&mut write, permalink, 5, None).await.unwrap();
    assert_eq!(link, "http://127.0.0.1:8081/hello-world/#comment-5");
}

/// A comment whose thread has no top, as it or a parent is missing, has no
/// page, as PHP's `get_page_of_comment()` finds none; a page size below 1
/// puts every comment on page 1.
#[tokio::test(flavor = "multi_thread")]
async fn a_comment_without_a_thread_top_has_no_page() {
    let _writes = crate::admin::tests::COMMENT_ROWS.lock().await;
    let writer = Writer::open(&fixture_database(), Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let mut conn = connect().await;
    let mut tx = conn.begin().await.unwrap();
    let mut write = writer.begin_on(&mut tx).await.unwrap();
    let orphan = hyscribe_db::CommentFields {
        post_id: 1,
        parent: 999_999,
        date: "2026-10-27 09:00:00".into(),
        date_gmt: "2026-10-27 09:00:00".into(),
        approved: "1".into(),
        comment_type: "comment".into(),
        ..Default::default()
    };
    let id = write.insert_comment(&orphan).await.unwrap();
    let mut page = async |id, size, threaded| {
        page_of_comment(&mut write, id, (size, threaded), None)
            .await
            .unwrap()
    };
    assert_eq!(page(999_998, 2, true).await, None);
    assert_eq!(page(id, 2, true).await, None);
    // Unthreaded, the orphan counts from its own date: one older comment.
    assert_eq!(page(id, 1, false).await, Some(2));
    assert_eq!(page(id, 0, true).await, Some(1));
}

/// Comments whose parents form a loop, as a REST update can leave them, end
/// the walk up the thread at the first comment seen twice instead of running
/// until the request's time limit.
#[tokio::test(flavor = "multi_thread")]
async fn a_loop_of_parents_ends_the_walk() {
    let _writes = crate::admin::tests::COMMENT_ROWS.lock().await;
    let writer = Writer::open(&fixture_database(), Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let mut conn = connect().await;
    let mut tx = conn.begin().await.unwrap();
    let insert = "INSERT INTO wp_comments (comment_post_ID, comment_author, \
        comment_author_email, comment_author_url, comment_author_IP, comment_content, \
        comment_agent, comment_date, comment_date_gmt, comment_approved, comment_type, \
        comment_parent) VALUES (1, '', '', '', '', '', '', '2026-10-27 09:00:00', \
        '2026-10-27 09:00:00', '1', 'comment', 0)";
    let first = sqlx::query(insert).execute(&mut *tx).await.unwrap();
    let first = first.last_insert_id();
    let second = sqlx::query(insert).execute(&mut *tx).await.unwrap();
    let second = second.last_insert_id();
    for (id, parent) in [(first, second), (second, first)] {
        sqlx::query("UPDATE wp_comments SET comment_parent = ? WHERE comment_ID = ?")
            .bind(parent)
            .bind(id)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    let mut write = writer.begin_on(&mut tx).await.unwrap();
    let walk = page_of_comment(&mut write, first, (2, true), None);
    let page = tokio::time::timeout(std::time::Duration::from_secs(20), walk)
        .await
        .expect("the walk ends")
        .unwrap();
    assert!(page.is_some());
}

/// Once saved, a held comment is mailed to its moderator and an approved
/// one to the post's author (ADR 0016).
#[tokio::test(flavor = "multi_thread")]
async fn saved_comments_are_mailed() {
    let _writes = crate::admin::tests::COMMENT_ROWS.lock().await;
    let db = hyscribe_db::Db::connect(&fixture_database()).await.unwrap();
    let home = Some("http://127.0.0.1:8081".to_string());
    let site = Site::load(db, home.clone(), home).await.unwrap();
    let recorder = Arc::new(crate::mail::tests::Recorder::default());
    let (site, _) = site.with_mail(&hyscribe_config::Mail::default(), recorder.clone());
    let writer = Writer::open(&fixture_database(), Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let mut conn = connect().await;
    let mut tx = conn.begin().await.unwrap();
    let held = "comment_post_ID=1&author=Ann&email=ann%40example.test&comment=Held.";
    post((&site, &writer), &mut tx, (held, ""), None).await;
    // Past the flood check, a commenter approved before is approved again.
    let sql = "UPDATE wp_comments SET comment_date_gmt = '2000-01-01 00:00:00'";
    sqlx::query(sql).execute(&mut *tx).await.unwrap();
    let known = "comment_post_ID=1&author=A+WordPress+Commenter\
                 &email=wapuu%40wordpress.example&comment=Approved.";
    post((&site, &writer), &mut tx, (known, ""), None).await;
    let subjects: Vec<String> = recorder
        .taken()
        .into_iter()
        .map(|mail| String::from_utf8(mail.subject).unwrap())
        .collect();
    let title = "[HyScribe Default Install]";
    assert_eq!(
        subjects,
        [
            format!("{title} Please moderate: \"Hello world!\""),
            format!("{title} Comment: \"Hello world!\""),
        ]
    );
    tx.rollback().await.unwrap();
}

/// A comment that cannot be saved, its browser's name no UTF-8, is
/// `wp_handle_comment_submission()`'s `comment_save_error`, and no row.
#[tokio::test(flavor = "multi_thread")]
async fn a_comment_that_is_not_saved_is_an_error_page() {
    let _writes = crate::admin::tests::COMMENT_ROWS.lock().await;
    let site = crate::tests::oracle_site().await;
    let writer = Writer::open(&fixture_database(), Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let mut conn = connect().await;
    let mut tx = conn.begin().await.unwrap();
    let before = comment_count(&mut tx).await;
    let body = "comment_post_ID=1&author=Ann&email=ann%40example.test&comment=Text.";
    let (mut asked, form) = asked_of(body, "");
    let agent = HeaderValue::from_bytes(b"Agent \xff").unwrap();
    asked.headers.insert(header::USER_AGENT, agent);
    let begin: Begin<'_> = Box::pin(writer.begin_on(&mut tx));
    let at = (now(), Handle::current());
    let response = tokio::task::block_in_place(|| answer(&site, &asked, &form, at, begin));
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let page = axum::body::to_bytes(response.into_body(), usize::MAX).await;
    let page = String::from_utf8(page.unwrap().to_vec()).unwrap();
    let message = "<strong>Error:</strong> The comment could not be saved. \
                   Please try again later.";
    assert!(page.contains(message), "{page}");
    assert_eq!(comment_count(&mut tx).await, before);
    tx.rollback().await.unwrap();
}

/// A posted comment commits as an action of its own, so the next read of
/// the post's comments shows it.
#[tokio::test(flavor = "multi_thread")]
async fn a_posted_comment_shows_to_the_next_read() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookie) = logged_in(hyscribe_testkit::saves::name(), dir.path()).await;
    let writer = Writer::open(&db, Mode::Primary).await.unwrap().unwrap();
    let comments = async || site.db.comments(1).await.unwrap().len();
    let (asked, form) = asked_of(
        "comment_post_ID=1&comment=An+administrator%27s+comment.",
        &cookie,
    );
    let posting = async {
        let begin: Begin<'_> = Box::pin(writer.begin());
        let at = (now(), Handle::current());
        let response = tokio::task::block_in_place(|| answer(&site, &asked, &form, at, begin));
        assert_eq!(response.status(), StatusCode::FOUND);
    };
    let (was, now) = hyscribe_testkit::cache::through(&site.db, comments, posting).await;
    assert_eq!(now, was + 1);
}

/// The site over the default install in the scratch database the test holds, with the test
/// extension running in its `reviews` state, and its writer.
async fn reviewing(dir: &std::path::Path) -> (Arc<Site>, Writer) {
    reviewing_in(dir, "reviews").await
}

/// [`reviewing`] with `ext_hooks` set to `state`.
async fn reviewing_in(dir: &std::path::Path, state: &str) -> (Arc<Site>, Writer) {
    reviewing_as(dir, state, crate::extensions::tests::MANIFEST).await
}

/// [`reviewing_in`] with the test extension's manifest `manifest`.
async fn reviewing_as(dir: &std::path::Path, state: &str, manifest: &str) -> (Arc<Site>, Writer) {
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let file = crate::extensions::tests::FILE;
    let sql = format!(
        "UPDATE wp_options SET option_value = 'a:1:{{i:0;s:{}:\"{file}\";}}' \
         WHERE option_name = 'active_plugins'; \
         INSERT INTO wp_options (option_name, option_value, autoload) \
         VALUES ('ext_hooks', '{state}', 'auto');",
        file.len()
    );
    crate::tests::private_views::execute(&db, &sql).await;
    crate::extensions::tests::install_as(dir, manifest);
    let open = async || Writer::open(&db, Mode::Primary).await.unwrap();
    let (site, _) = logged_in(hyscribe_testkit::saves::name(), dir).await;
    let site = Arc::into_inner(site).unwrap();
    let site = site.with_writer(open().await).with_extensions(dir, dir);
    (Arc::new(site), open().await.unwrap())
}

/// A visitor's form with a rating is saved as PHP saves it with the plugin
/// the test extension stands in for: `preprocess_comment` makes the comment
/// a review and `comment_post` keeps the rating of `$_POST`.
#[tokio::test(flavor = "multi_thread")]
async fn a_posted_review_is_kept_as_php_s_plugin_keeps_it() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, writer) = reviewing(dir.path()).await;
    let form = "comment_post_ID=1&author=Ann+O%27Neil&email=ann%40example.test&url=\
                &comment=It%27s+a+good+one.&rating=4";
    let running = crate::extensions::request(&site, "/").unwrap();
    let site = Site {
        running: Some(running.clone()),
        ..Arc::into_inner(site).unwrap()
    };
    let (asked, _) = asked_of(form, "");
    let read = (&asked.headers, &asked.body, asked.peer);
    crate::extensions::hold_superglobals(&site, read, (PATH, &axum::http::Method::POST));
    let action = async |conn: &mut Connection, ()| {
        let posting = post((&site, &writer), conn, (form, ""), None);
        let reply =
            hyscribe_model::hooks::within(Some(crate::extensions::dispatch(&running)), posting);
        assert_eq!(reply.await.status(), StatusCode::FOUND);
        assert_eq!(running.request.reports(), []);
        Ok(())
    };
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    let nothing = async |_: &mut Connection| Ok::<_, String>(());
    check_writes(&db, "comment-post-review", nothing, action)
        .await
        .unwrap();
}

/// The cookies `login` gets from the login form of `site`.
async fn cookies_of(site: &Arc<Site>, login: &str) -> String {
    let form = format!("log={login}&pwd=reference-only-password");
    let asked = axum::http::Request::post("/hs-login")
        .header(header::CONTENT_TYPE, FORM)
        .body(Body::from(form))
        .unwrap();
    let reply = crate::live(Arc::clone(site)).oneshot(asked).await.unwrap();
    let cookies = reply.headers().get_all(header::SET_COOKIE).iter();
    let cookies = cookies.map(|cookie| cookie.to_str().unwrap().split(';').next().unwrap());
    cookies.collect::<Vec<_>>().join("; ")
}

/// An extension's comment hooks run as the person who posts the comment, by
/// the form or the REST API, with what that person may do, as in PHP. The
/// extension has no hook of the REST API's start, which sets the user too.
#[tokio::test(flavor = "multi_thread")]
async fn comment_hooks_run_as_the_person_who_comments() {
    let mut manifest = crate::extensions::tests::MANIFEST.to_string();
    for hook in ["parse_request", "wp_loaded", "rest_api_init"] {
        let listed = format!("\"{hook}\", ");
        assert!(manifest.contains(&listed), "{hook}");
        manifest = manifest.replace(&listed, "");
    }
    let _saves = crate::admin::tests::SAVES.lock().await;
    for line in include_str!("../../tests/golden/extension-commenter.tsv").lines() {
        let [way, user, ran] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let dir = tempfile::tempdir().unwrap();
        let (site, writer) = reviewing_as(dir.path(), "commenter", &manifest).await;
        let db = hyscribe_config::Database {
            name: hyscribe_testkit::saves::name().into(),
            ..fixture_database()
        };
        let users = include_str!("../../../../reference/rest/users.sql");
        crate::tests::private_views::execute(&db, users).await;
        let cookies = match user {
            "1" => cookies_of(&site, "admin").await,
            "704" => cookies_of(&site, "subscriber").await,
            _ => String::new(),
        };
        let mut asked = axum::http::Request::builder()
            .method("POST")
            .header(header::CONTENT_TYPE, FORM)
            .header(header::COOKIE, &cookies);
        let body = if way == "form" {
            asked = asked.uri(PATH);
            format!("comment_post_ID=1&author=Ann&email=ann%40example.test&url=&comment=By+{user}.")
        } else {
            if user != "0" {
                let id = user.parse().unwrap();
                let nonce = crate::admin::tests::nonce_of(&site, &cookies, id, "wp_rest").await;
                asked = asked.header("x-wp-nonce", nonce);
            }
            asked = asked.uri("/?rest_route=/wp/v2/comments");
            format!("post=1&content=By+{user}.")
        };
        let mut asked = asked.body(Body::from(body)).unwrap();
        let peer = Peer([192, 0, 2, 1].into());
        asked.extensions_mut().insert(peer);
        let reply = crate::live(site).oneshot(asked).await.unwrap();
        let status = reply.status().as_u16();
        let body = axum::body::to_bytes(reply.into_body(), usize::MAX).await;
        let body = String::from_utf8_lossy(&body.unwrap()).into_owned();
        let expected = match (way, user) {
            ("form", _) => 302,
            (_, "0") => 401,
            _ => 201,
        };
        assert_eq!(status, expected, "{line}: {body}");
        let mut write = writer.begin().await.unwrap();
        let ours = write.option_value("ext_ran").await.unwrap();
        assert_eq!(
            String::from_utf8(ours.unwrap_or_default()).unwrap(),
            ran,
            "{line}"
        );
    }
}

/// A byte that is not UTF-8 in a comment's text, name or URL is no way
/// around `preprocess_comment`: its callback makes the comment a review. The
/// texts are stored without the byte, and such a name is empty, which is
/// `sanitize_text_field()`'s answer.
#[tokio::test(flavor = "multi_thread")]
async fn a_comment_s_bytes_skip_no_extension() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, writer) = reviewing(dir.path()).await;
    let running = crate::extensions::request(&site, "/").unwrap();
    let site = Site {
        running: Some(running.clone()),
        ..Arc::into_inner(site).unwrap()
    };
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    let mut conn = connect_to(&db).await;
    let sent = "comment_post_ID=1&email=ann%40example.test";
    for (more, author) in [
        (
            "&author=Ann&url=http%3A%2F%2Fa.test%2F&comment=Bad+%FFtext",
            "Ann",
        ),
        (
            "&author=An%FFn&url=http%3A%2F%2Fa.test%2F&comment=Bad+text",
            "",
        ),
        (
            "&author=Ann&url=http%3A%2F%2Fa.test%2F%FF&comment=Bad+text",
            "Ann",
        ),
    ] {
        let form = format!("{sent}{more}");
        let mut tx = conn.begin().await.unwrap();
        let posting = post((&site, &writer), &mut tx, (&form, ""), None);
        let within = Some(crate::extensions::dispatch(&running));
        let reply = hyscribe_model::hooks::within(within, posting).await;
        assert_eq!(reply.status(), StatusCode::FOUND, "{more}");
        let row: (String, String, String, String) = sqlx::query_as(
            "SELECT comment_type, comment_author, comment_author_url, comment_content \
             FROM wp_comments ORDER BY comment_ID DESC LIMIT 1",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let stored = ["review", author, "http://a.test/", "Bad text"].map(String::from);
        assert_eq!(<[String; 4]>::from(row), stored, "{more}");
        tx.rollback().await.unwrap();
    }
    assert_eq!(running.request.reports(), []);
}

/// The lines of a log of the mail hooks: the hook and its arguments.
fn mail_log(log: &str) -> Vec<(String, hyscribe_phpser::Value)> {
    let line = |line: &str| {
        let (hook, args) = line.split_once('\t').unwrap();
        let args = hyscribe_phpser::json_decode(args.as_bytes()).unwrap();
        (hook.to_string(), args)
    };
    log.lines().map(line).collect()
}

/// The `n`th argument a hook was handed.
fn arg(args: &hyscribe_phpser::Value, n: usize) -> &hyscribe_phpser::Value {
    &args.as_array().unwrap()[n].1
}

/// The member `name` of an object or array.
fn field<'a>(value: &'a hyscribe_phpser::Value, name: &str) -> &'a hyscribe_phpser::Value {
    hyscribe_phpser::lookup(value.as_array().unwrap(), name).unwrap()
}

/// The keys of an object or array, in order.
fn keys(value: &hyscribe_phpser::Value) -> Vec<String> {
    let key = |key: &hyscribe_phpser::Key| match key {
        hyscribe_phpser::Key::Int(n) => n.to_string(),
        hyscribe_phpser::Key::String(name) => String::from_utf8_lossy(name).into_owned(),
    };
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|(k, _)| key(k))
        .collect()
}

/// A text value.
fn text_of(value: &hyscribe_phpser::Value) -> String {
    match value {
        hyscribe_phpser::Value::String(bytes) => String::from_utf8(bytes.clone()).unwrap(),
        other => panic!("{other:?}"),
    }
}

/// The notice of a held comment, mailed from the request that saved it,
/// fires the mail hooks of the extensions the request runs as PHP fires them
/// for `wp_mail()` (`reference/mail/hooks-golden.sh`): the same hooks in the
/// same order, the sender's filters with the same values, the array of
/// `wp_mail` and the data of the actions in the same shapes; what a callback
/// answers goes back in: an edited message is what is sent, `pre_wp_mail` ends
/// the call and a refusal tells `wp_mail_failed`.
#[tokio::test(flavor = "multi_thread")]
async fn a_comment_notice_fires_the_mail_hooks_of_its_request() {
    use std::sync::atomic::Ordering;
    let golden = include_str!("../../tests/golden/extension-mail-hooks.tsv");
    let golden = |state: &str| {
        let row = golden
            .lines()
            .find(|row| row.starts_with(&format!("{state}\t")));
        let log = row.unwrap().rsplit('\t').next().unwrap();
        String::from_utf8(hyscribe_testkit::unhex(log)).unwrap()
    };
    let _saves = crate::admin::tests::SAVES.lock().await;
    let form = "comment_post_ID=1&author=Ann&email=ann%40example.test&comment=Held.";
    for state in [
        "mail-hooks",
        "mail-hooks-fail",
        "mail-hooks-edit",
        "mail-hooks-pre",
        "mail-hooks-pre-false",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (site, writer) = reviewing_in(dir.path(), state).await;
        let transport = Arc::new(crate::mail::tests::Transport::default());
        let takes = state != "mail-hooks-fail";
        transport.takes.store(takes, Ordering::SeqCst);
        let site = Arc::into_inner(site).unwrap();
        let (site, _) = site.with_mail(&hyscribe_config::Mail::default(), transport.clone());
        let reply = crate::live(Arc::new(site))
            .oneshot(request(form, FORM))
            .await
            .unwrap();
        assert_eq!(reply.status(), StatusCode::FOUND, "{state}");
        let mut write = writer.begin().await.unwrap();
        let log = write.option_value("ext_mail_log").await.unwrap();
        let ours = mail_log(&String::from_utf8(log.unwrap_or_default()).unwrap());
        let php = mail_log(&golden(state));
        let names = |log: &[(String, hyscribe_phpser::Value)]| -> Vec<String> {
            log.iter().map(|(hook, _)| hook.clone()).collect()
        };
        assert_eq!(names(&ours), names(&php), "{state}");
        for ((hook, ours), (_, php)) in ours.iter().zip(&php) {
            let what = format!("{state} {hook}");
            match hook.as_str() {
                "wp_mail_from"
                | "wp_mail_from_name"
                | "wp_mail_charset"
                | "wp_mail_content_type" => assert_eq!(ours, php, "{what}"),
                "wp_mail" | "wp_mail_succeeded" => {
                    assert_eq!(keys(arg(ours, 0)), keys(arg(php, 0)), "{what}");
                }
                "pre_wp_mail" => {
                    assert_eq!(arg(ours, 0), arg(php, 0), "{what}");
                    assert_eq!(keys(arg(ours, 1)), keys(arg(php, 1)), "{what}");
                }
                "wp_mail_failed" => {
                    assert_eq!(keys(arg(ours, 0)), keys(arg(php, 0)), "{what}");
                }
                _ => unreachable!("{hook}"),
            }
        }
        let stopped = state.contains("-pre");
        assert_eq!(
            transport.sent.load(Ordering::SeqCst),
            usize::from(!stopped),
            "{state}"
        );
        // The message's own: the moderation notice to the site's address.
        let named = |hook: &str| ours.iter().find(|(name, _)| name == hook);
        let notice = arg(&named("wp_mail").unwrap().1, 0);
        assert!(text_of(field(notice, "subject")).contains("Please moderate"));
        assert_eq!(text_of(field(notice, "to")), "admin@default-install.test");
        if state == "mail-hooks-edit" {
            // What the extension edited is what the next hook is handed.
            let next = arg(&named("pre_wp_mail").unwrap().1, 1);
            assert!(
                text_of(field(next, "subject")).starts_with("(edited) "),
                "{:?} {:?}",
                text_of(field(next, "subject")),
                field(next, "to")
            );
            let to = field(next, "to").as_array().unwrap();
            assert_eq!(to.len(), 2);
        }
        // PHP tells `wp_mail_succeeded` of a message it sent only.
        let told = named("wp_mail_succeeded").is_none();
        assert_eq!(told, state == "mail-hooks-fail" || stopped, "{state}");
    }
}

/// A callback of the mail hooks that faults leaves the notice as it was and
/// sent, the extension off for the rest of the request; one that mails from its own `wp_mail` filter does not loop, its
/// message going out with no hooks of its own (the stand-in counts only the
/// messages that reach `phpmailer_init`).
#[tokio::test(flavor = "multi_thread")]
async fn a_mail_hook_that_faults_or_mails_leaves_the_notice_sent_once() {
    use std::sync::atomic::Ordering;
    let _saves = crate::admin::tests::SAVES.lock().await;
    let form = "comment_post_ID=1&author=Ann&email=ann%40example.test&comment=Held.";
    // The extension that faulted is off for the rest of the request, so it is not
    // told the message was sent.
    for (state, sent, told) in [("mail-hooks-fault", 1, 0), ("mail-hooks-loop", 1, 1)] {
        let dir = tempfile::tempdir().unwrap();
        let (site, writer) = reviewing_in(dir.path(), state).await;
        let transport = Arc::new(crate::mail::tests::Transport::default());
        let site = Arc::into_inner(site).unwrap();
        let (site, _) = site.with_mail(&hyscribe_config::Mail::default(), transport.clone());
        let reply = crate::live(Arc::new(site))
            .oneshot(request(form, FORM))
            .await
            .unwrap();
        assert_eq!(reply.status(), StatusCode::FOUND, "{state}");
        assert_eq!(transport.sent.load(Ordering::SeqCst), sent, "{state}");
        let mut write = writer.begin().await.unwrap();
        let log = write.option_value("ext_mail_log").await.unwrap();
        let log = String::from_utf8(log.unwrap_or_default()).unwrap();
        let calls = |hook: &str| {
            mail_log(&log)
                .iter()
                .filter(|(name, _)| name == hook)
                .count()
        };
        // Each hook fired once: the message of the loop's callback fired none.
        assert_eq!(calls("wp_mail"), 1, "{state}");
        assert_eq!(calls("wp_mail_succeeded"), told, "{state}");
    }
}

/// The route hands the form's `$_POST` to the extensions of its request.
#[tokio::test(flavor = "multi_thread")]
async fn a_review_s_rating_is_read_from_the_posted_form() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, writer) = reviewing(dir.path()).await;
    let form = "comment_post_ID=1&author=Ann&email=ann%40example.test&comment=Good.&rating=5";
    let reply = crate::live(site)
        .oneshot(request(form, FORM))
        .await
        .unwrap();
    assert_eq!(reply.status(), StatusCode::FOUND);
    let mut write = writer.begin().await.unwrap();
    let id = reply.headers()[header::LOCATION].to_str().unwrap();
    let id = id.rsplit_once("comment-").unwrap().1.parse().unwrap();
    let saved = write.comment(id).await.unwrap().unwrap();
    assert_eq!(saved.comment_type, "review");
    let kind = hyscribe_write::options::Meta::Comment;
    let rating = hyscribe_write::options::get_metadata(&mut write, kind, id, "_ext_rating").await;
    assert_eq!(rating.unwrap(), [Value::String(b"5".to_vec())]);
}

/// With `TRUSTED_PROXIES=private` (ADR 0031) a loopback or private peer,
/// mapped or not, names the client with the last entry it appended; any
/// other peer, a link-local one or one just past a range's edge, is its
/// own address whatever it sends.
#[tokio::test(flavor = "multi_thread")]
async fn private_peers_name_the_client_and_others_name_themselves() {
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = logged_in("wordpress", dir.path()).await;
    let site = Arc::try_unwrap(site)
        .ok()
        .unwrap()
        .with_proxy(crate::tests::trusted("private"));
    let asked = |lines: &[&[u8]], peer: &str| {
        let mut headers = HeaderMap::new();
        for line in lines {
            headers.append("x-forwarded-for", HeaderValue::from_bytes(line).unwrap());
        }
        let peer = Some(peer.parse().unwrap());
        Asked {
            post: true,
            headers,
            body: axum::body::Bytes::new(),
            peer,
        }
    };
    let trusted = [
        "127.0.0.1",
        "::1",
        "10.0.0.1",
        "172.16.0.1",
        "172.31.255.254",
        "192.168.1.1",
        "100.64.0.0",
        "100.127.255.255",
        "fc00::1",
        "fd12:3456::1",
        "::ffff:10.1.2.3",
        "::ffff:100.64.0.1",
    ];
    for peer in trusted {
        let found = remote_addr(&site, &asked(&[b"198.51.100.7"], peer));
        assert_eq!(found, b"198.51.100.7", "{peer}");
    }
    let untrusted = [
        "203.0.113.50",
        "2001:db8::50",
        "100.63.255.255",
        "100.128.0.0",
        "172.32.0.1",
        "169.254.1.1",
        "fe80::1",
        "::ffff:203.0.113.50",
        "::7f00:1",
    ];
    for peer in untrusted {
        let forged = asked(&[b"10.0.0.9", b"127.0.0.1, 198.51.100.7"], peer);
        let found = String::from_utf8(remote_addr(&site, &forged)).unwrap();
        assert_eq!(
            found.parse::<IpAddr>().unwrap(),
            peer.parse::<IpAddr>().unwrap()
        );
    }
    let peer = "10.0.0.1";
    let chains: [(&[&str], &str); 10] = [
        // A client's own entry on the left never names it past the proxy's.
        (&["10.0.0.9, 203.0.113.7"], "203.0.113.7"),
        (&["203.0.113.7, 10.0.0.9"], "10.0.0.9"),
        (&["198.51.100.1", "203.0.113.7"], "203.0.113.7"),
        (&["[fd00::9]:443, [2001:db8::7]:8443"], "2001:db8::7"),
        (&["::ffff:203.0.113.7"], "::ffff:203.0.113.7"),
        (&["203.0.113.7:1234"], "203.0.113.7"),
        (&["203.0.113.7, unknown"], ""),
        (&["203.0.113.7", ""], ""),
        (&["[fd00::9"], ""),
        (&["203.0.113.7,"], ""),
    ];
    for (lines, client) in chains {
        let lines: Vec<&[u8]> = lines.iter().map(|line| line.as_bytes()).collect();
        let found = remote_addr(&site, &asked(&lines, peer));
        assert_eq!(found, client.as_bytes(), "{lines:?}");
    }
    let not_text = asked(&[&b"203.0.113.7"[..], b"\xff"], peer);
    assert_eq!(remote_addr(&site, &not_text), b"");
    assert_eq!(remote_addr(&site, &asked(&[], peer)), b"10.0.0.1");
}

#[test]
fn multipart_fields_survive_line_endings_and_an_unfinished_last_part() {
    let kind = b"multipart/form-data; boundary=\"B\"";
    let body = "--B\nContent-Disposition: form-data; name=comment_post_ID\n\n1\n\
                --B\r\nContent-Disposition: form-data; name=comment; filename=a\n\nfile\r\n\
                --B\nContent-Disposition: form-data; name=comment\r\n\nfirst\r\nsecond";
    let wanted = read_form(
        FORM.as_bytes(),
        b"comment_post_ID=1&comment=first%0D%0Asecond",
    );
    for end in ["", "\n--B", "\r\n--B--\n", "\n--B\nBad header"] {
        let sent = format!("preamble --B\n{body}{end}");
        assert_eq!(read_form(kind, sent.as_bytes()), wanted, "{end:?}");
    }
    assert_eq!(read_form(kind, b"--Bjunk"), None);
    assert_eq!(read_form(kind, b"--B\nBad header"), None);
    let empty = b"--B\nContent-Disposition: form-data; name=comment\n\n\n--B--";
    assert_eq!(
        read_form(kind, empty),
        read_form(FORM.as_bytes(), b"comment=")
    );
    let array = b"--B\nContent-Disposition: form-data; name=redirect_to[]\n\nx\n--B--";
    assert_eq!(read_form(kind, array), None);
}

#[test]
fn multipart_parts_without_a_disposition_are_skipped_and_nameless_ones_end_the_form() {
    let kind = b"multipart/form-data; boundary=B";
    let field = |name: &str| format!("Content-Disposition: form-data; name={name}");
    let body = format!(
        "--B\n{}\n\n1\n--B\nX-A: 1\n\nskipped\n--B\n{}\n\n2\n--B\n\
         Content-Disposition: form-data\n\nends\n--B\n{}\n\n3\n--B--\n",
        field("a"),
        field("b"),
        field("c")
    );
    assert_eq!(
        read_form(kind, body.as_bytes()),
        read_form(FORM.as_bytes(), b"a=1&b=2")
    );
}

#[derive(Default)]
struct FormHooks {
    seen: std::sync::Mutex<Vec<(String, Vec<Value>)>>,
    remove: bool,
    location: Vec<u8>,
}

impl hyscribe_model::hooks::Dispatch for FormHooks {
    fn attached(&self, hook: &str) -> bool {
        matches!(
            hook,
            "comment_reply_to_unapproved_comment"
                | "comment_id_not_found"
                | "comment_closed"
                | "comment_on_draft"
                | "comment_on_trash"
                | "comment_on_password_protected"
                | "allow_empty_comment"
                | "set_comment_cookies"
                | "comment_post_redirect"
        )
    }

    fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        let mut all = vec![value];
        all.extend_from_slice(args);
        self.action(hook, &all);
        match hook {
            "allow_empty_comment" => Value::Bool(true),
            "comment_post_redirect" => Value::String(self.location.clone()),
            _ => unreachable!(),
        }
    }

    fn action(&self, hook: &str, args: &[Value]) {
        self.seen.lock().unwrap().push((hook.into(), args.to_vec()));
    }

    fn core_removed(&self, hook: &str, name: &str, priority: i32) -> bool {
        self.remove
            && (hook, name, priority) == ("set_comment_cookies", "wp_set_comment_cookies", 10)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn submission_actions_stop_at_the_first_refusal() {
    let _turn = crate::admin::saves::tests::turn().await;
    let _writes = crate::admin::tests::COMMENT_ROWS.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = logged_in("wordpress", dir.path()).await;
    let writer = Writer::open(&fixture_database(), Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let mut conn = connect().await;
    for (name, action, ids) in [
        (
            "reply-missing",
            "comment_reply_to_unapproved_comment",
            vec![1, 999],
        ),
        ("not-found", "comment_id_not_found", vec![999]),
        ("closed", "comment_closed", vec![2]),
        ("draft", "comment_on_draft", vec![3]),
        ("trash", "comment_on_trash", vec![1]),
        ("password", "comment_on_password_protected", vec![1]),
        ("private", "", vec![]),
        ("invalid-email", "", vec![]),
    ] {
        let case = cases().into_iter().find(|case| case.name == name).unwrap();
        let mut tx = conn.begin().await.unwrap();
        if case.setup != "-" {
            sqlx::query(case.setup).execute(&mut *tx).await.unwrap();
        }
        let hooks = Arc::new(FormHooks::default());
        let save = post((&site, &writer), &mut tx, (case.body, ""), None);
        let response = hyscribe_model::hooks::within(Some(hooks.clone()), save).await;
        assert_eq!(response.status().as_u16(), php(name).0);
        tx.rollback().await.unwrap();
        let seen = hooks.seen.lock().unwrap();
        if action.is_empty() {
            assert!(seen.is_empty(), "{name}");
        } else {
            let args: Vec<_> = ids.into_iter().map(Value::Int).collect();
            assert_eq!(*seen, [(action.to_string(), args)], "{name}");
        }
    }
}

/// With an extension on `set_comment_cookies`, the read of the commenter it
/// is handed is in the action too: a statement that fails keeps nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_read_for_the_cookie_action_keeps_nothing() {
    let _turn = crate::admin::saves::tests::turn().await;
    let _writes = crate::admin::tests::COMMENT_ROWS.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = logged_in("wordpress", dir.path()).await;
    let writer = Writer::open(&fixture_database(), Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let body = "comment_post_ID=1&author=Ann&email=ann%40example.test&comment=Hello";
    let mut conn = connect().await;
    let mut tx = conn.begin().await.unwrap();
    let before = comment_count(&mut tx).await;
    let mut budget = 0;
    loop {
        let hooks = Arc::new(FormHooks {
            location: b"/done".to_vec(),
            ..FormHooks::default()
        });
        let save = post((&site, &writer), &mut tx, (body, ""), Some(budget));
        let response = hyscribe_model::hooks::within(Some(hooks.clone()), save).await;
        if response.status() == StatusCode::FOUND {
            let seen = hooks.seen.lock().unwrap();
            assert!(seen.iter().any(|(name, _)| name == "set_comment_cookies"));
            break;
        }
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(comment_count(&mut tx).await, before, "{budget}");
        budget += 1;
    }
    assert_eq!(comment_count(&mut tx).await, before + 1);
    tx.rollback().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn cookie_action_precedes_the_redirect_and_the_destination_is_checked_last() {
    let _turn = crate::admin::saves::tests::turn().await;
    let _writes = crate::admin::tests::COMMENT_ROWS.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, login) = logged_in("wordpress", dir.path()).await;
    let writer = Writer::open(&fixture_database(), Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let mut conn = connect().await;
    for (user, consent, remove, location) in [
        (0, false, true, "https://other.example/".to_string()),
        (0, true, false, "/thanks here".into()),
        (1, true, false, "x".repeat(8193)),
    ] {
        let hooks = Arc::new(FormHooks {
            remove,
            location: location.into_bytes(),
            ..FormHooks::default()
        });
        let mut tx = conn.begin().await.unwrap();
        let mut body = "comment_post_ID=1&author=O%27Neil&email=o%40example.test&redirect_to=/done"
            .to_string();
        if consent {
            body.push_str("&wp-comment-cookies-consent=0&comment=It%27s+here");
        }
        let cookie = if user == 0 { "" } else { &login };
        let save = post((&site, &writer), &mut tx, (&body, cookie), None);
        let response = hyscribe_model::hooks::within(Some(hooks.clone()), save).await;
        let (id, hash) = last_comment(&mut tx).await;
        tx.rollback().await.unwrap();
        assert_eq!(response.status(), StatusCode::FOUND);
        let headers = response.headers();
        assert_eq!(
            headers.contains_key(header::SET_COOKIE),
            user == 0 && !remove
        );
        let to = headers[header::LOCATION].to_str().unwrap();
        let original = format!("/done#comment-{id}");
        if remove {
            assert!(to.ends_with("/hs-admin/"), "{to}");
        } else if user == 0 {
            assert_eq!(to, "/thanks%20here");
        } else {
            assert_eq!(to, original);
        }
        let seen = hooks.seen.lock().unwrap();
        let names: Vec<_> = seen.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            [
                "allow_empty_comment",
                "set_comment_cookies",
                "comment_post_redirect"
            ]
        );
        let data = &seen[0].1[1];
        assert_eq!(seen[0].1[0], Value::Bool(false));
        assert_eq!(
            keys(data),
            [
                "comment_post_ID",
                "comment_author",
                "comment_author_url",
                "comment_content",
                "comment_type",
                "comment_parent",
                "user_id"
            ]
        );
        assert_eq!(data.get_str("user_id"), Some(&Value::Int(user)));
        if user == 0 {
            assert_eq!(text_of(field(data, "comment_author")), "O'Neil");
        }
        assert_eq!(
            text_of(field(data, "comment_content")),
            if consent { "It's here" } else { "" }
        );
        let [comment, account, agreed] = &seen[1].1[..] else {
            panic!()
        };
        assert_eq!(agreed, &Value::Bool(consent));
        let Value::Object { class, properties } = account else {
            panic!()
        };
        assert_eq!(class, b"WP_User");
        assert_eq!(
            hyscribe_phpser::lookup(properties, "ID"),
            Some(&Value::Int(user))
        );
        let Some(Value::Object {
            properties: row, ..
        }) = hyscribe_phpser::lookup(properties, "data")
        else {
            panic!()
        };
        assert_eq!(
            hyscribe_phpser::lookup(row, "user_login").is_some(),
            user != 0,
            "a signed in account is read, not named by its ID alone"
        );
        let Value::Object { class, properties } = comment else {
            panic!()
        };
        assert_eq!(class, b"WP_Comment");
        assert_eq!(
            hyscribe_phpser::lookup(properties, "comment_author_email"),
            None
        );
        assert_eq!(
            hyscribe_phpser::lookup(properties, "comment_author_IP"),
            None
        );
        assert_eq!(seen[2].1[1], *comment);
        let given = if consent {
            original
        } else {
            format!("/done?unapproved={id}&moderation-hash={hash}#comment-{id}")
        };
        assert_eq!(text_of(&seen[2].1[0]), given);
    }
}

#[tokio::test]
async fn comment_extensions_read_the_same_multipart_fields() {
    let site = crate::tests::oracle_site().await;
    let kind = "multipart/form-data; boundary=B";
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
    let body = axum::body::Bytes::from_static(
        b"--B\nContent-Disposition: form-data; name=comment\n\nhello\n--B\nNo name\n\nignored\n--B--\n",
    );
    let post = &axum::http::Method::POST;
    let read = |uri| crate::extensions::superglobals(&site, (&headers, &body, None), (uri, post));
    let (held, uploads) = read("/sub/wp-comments-post.php?x=y");
    assert!(uploads.is_empty());
    assert_eq!(held.post, read_form(kind.as_bytes(), &body).unwrap());
    assert_eq!(
        held.post,
        read_form(FORM.as_bytes(), b"comment=hello").unwrap()
    );
    assert_eq!(read("/other").0.post, Value::Array(Vec::new()));
}

#[test]
fn duplicate_and_flood_messages_keep_only_allowed_markup() {
    use hyscribe_write::comments::Refused;
    let message = "<strong>Stop</strong><script>x</script>";
    let clean = "<strong>Stop</strong>".to_string();
    assert_eq!(
        submit::refusal(Refused::DuplicateMessage(message.into())),
        (409, clean.clone())
    );
    assert_eq!(
        submit::refusal(Refused::FloodMessage(message.into())),
        (429, clean)
    );
}

/// A held comment's preview URL (`?unapproved=<id>&moderation-hash=<hash>`)
/// shows the comment and its moderation notice for ten minutes with private
/// ten-minute caching headers, never enters the page cache or a shared cache,
/// and shows nothing without the matching hash or once ten minutes pass.
#[tokio::test(flavor = "multi_thread")]
async fn a_held_comment_preview_shows_for_ten_minutes_and_never_caches() {
    use hyscribe_config::{Database, PageCache};
    use hyscribe_render::date::{Zone, format_unix};

    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    hyscribe_db::cache::flush(&db);
    let dir = tempfile::tempdir().unwrap();
    let writer = Writer::open(&db, Mode::Primary).await.unwrap();
    let (site, admin) = logged_in(hyscribe_testkit::saves::name(), dir.path()).await;
    let cache_cfg = PageCache {
        on: true,
        ttl: 600,
        max_size: 1 << 30,
        cdn_ttl: Some(300),
    };
    let site = Arc::into_inner(site)
        .unwrap()
        .with_writer(writer)
        .with_page_cache_in(&dir.path().join("cache"), cache_cfg)
        .unwrap();
    let site = Arc::new(site);
    let cache = site.page_cache().unwrap();

    let posted = crate::now();
    let form = "comment_post_ID=1&author=Ann&email=ann%40example.test&comment=Only+Ann+sees+this.";
    let reply = crate::tests::PINNED_NOW
        .scope(
            posted,
            crate::live(Arc::clone(&site)).oneshot(request(form, FORM)),
        )
        .await
        .unwrap();
    assert_eq!(reply.status(), StatusCode::FOUND);
    let location = reply.headers()[header::LOCATION].to_str().unwrap();
    let (_, tail) = location.split_once("/?").unwrap();
    let preview = format!("/?{}", tail.split('#').next().unwrap());
    assert!(
        preview.contains("unapproved=") && preview.contains("moderation-hash="),
        "{preview}"
    );
    cache.settle();

    let ask = async |uri: &str, cookie: &str, at: i64| {
        let mut req = axum::http::Request::builder().method("GET").uri(uri);
        if !cookie.is_empty() {
            req = req.header(header::COOKIE, cookie);
        }
        let req = req.body(Body::empty()).unwrap();
        let response = crate::tests::PINNED_NOW
            .scope(at, crate::live(Arc::clone(&site)).oneshot(req))
            .await
            .unwrap();
        let (status, headers) = (response.status(), response.headers().clone());
        (status, headers, page_of(response).await)
    };

    // Visible within ten minutes, with private ten-minute headers and no caching.
    let private = "private, max-age=600, must-revalidate";
    for at in [posted, posted + 599] {
        let (status, headers, body) = ask(&preview, "", at).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("Only Ann sees this."), "{body}");
        assert!(
            body.contains("Your comment is awaiting moderation."),
            "{body}"
        );
        assert_eq!(headers[header::CACHE_CONTROL], private);
        let expires = format_unix("D, d M Y H:i:s", at + 600, Zone::Utc);
        assert_eq!(headers[header::EXPIRES], expires.as_str());
        assert!(!headers.contains_key("cdn-cache-control"));
        assert_eq!(cache.held().0, 0);
    }

    // Expired at ten minutes: comment no longer shown.
    let (status, _, body) = ask(&preview, "", posted + 600).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!body.contains("Only Ann sees this."));
    assert_eq!(cache.held().0, 0);

    // Wrong moderation hash: comment not shown and still never cached.
    let (prefix, _) = preview.split_once("moderation-hash=").unwrap();
    let wrong = format!("{prefix}moderation-hash=deadbeef");
    let (_, headers, body) = ask(&wrong, "", posted).await;
    assert!(!body.contains("Only Ann sees this."));
    assert_eq!(headers[header::CACHE_CONTROL], private);
    assert_eq!(cache.held().0, 0);

    // Plain post without preview parameters never shows the held comment.
    let (_, headers, body) = ask("/?p=1", "", posted).await;
    assert!(!body.contains("Only Ann sees this."));
    assert!(!headers.contains_key(header::EXPIRES));
    assert!(headers.contains_key("cdn-cache-control"));

    // Missing or empty preview parameters: neither the held comment nor preview headers.
    for uri in [
        "/?p=1&unapproved=2",
        "/?p=1&moderation-hash=x",
        "/?p=1&unapproved=0&moderation-hash=x",
        "/?p=1&unapproved=2&moderation-hash=0",
    ] {
        let (_, headers, body) = ask(uri, "", posted).await;
        assert!(!body.contains("Only Ann sees this."), "{uri}");
        assert!(!headers.contains_key(header::EXPIRES), "{uri}");
        assert!(!headers.contains_key(header::CACHE_CONTROL), "{uri}");
    }

    // Logged in users and 404 responses still send `nocache_headers()`.
    for (uri, cookie) in [
        (preview.as_str(), admin.as_str()),
        ("/?p=99999&unapproved=2&moderation-hash=x", ""),
    ] {
        let (_, headers, _) = ask(uri, cookie, posted).await;
        assert_eq!(
            headers[header::CACHE_CONTROL],
            "no-cache, must-revalidate, max-age=0, no-store, private",
            "{uri}"
        );
        assert_eq!(
            headers[header::EXPIRES],
            "Wed, 11 Jan 1984 05:00:00 GMT",
            "{uri}"
        );
    }
}
