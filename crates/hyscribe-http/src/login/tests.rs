// SPDX-License-Identifier: AGPL-3.0-or-later

//! These tests read the default install fixture from a live MariaDB:
//! start it with `reference/default-install/db.sh up`.

use axum::body::Body;
use hyscribe_config::Secret;
use hyscribe_testkit::unhex;
use tower::ServiceExt;

use super::*;
use crate::router;
use crate::tests::{first_difference, oracle_site};

const SALTS: [&str; 8] = [
    "AUTH_KEY",
    "SECURE_AUTH_KEY",
    "LOGGED_IN_KEY",
    "NONCE_KEY",
    "AUTH_SALT",
    "SECURE_AUTH_SALT",
    "LOGGED_IN_SALT",
    "NONCE_SALT",
];

/// The oracle's site with salts, in primary mode with sessions in `dir`,
/// or in shadow mode without.
async fn login_site(dir: Option<&std::path::Path>) -> Arc<Site> {
    let site = Arc::try_unwrap(oracle_site().await).unwrap();
    let site = site.with_salts(
        SALTS
            .iter()
            .map(|name| (*name, Secret::new(format!("{name} value"))))
            .collect(),
    );
    Arc::new(match dir {
        Some(dir) => site.with_sessions(hyscribe_auth::sessions::Sessions::new(dir)),
        None => site,
    })
}

pub(crate) struct Reply {
    pub(crate) status: StatusCode,
    pub(crate) headers: HeaderMap,
    pub(crate) body: String,
}

pub(crate) async fn send(
    site: &Arc<Site>,
    method: &str,
    uri: &str,
    cookie: &str,
    form: &str,
) -> Reply {
    let mut request = axum::http::Request::builder().method(method).uri(uri);
    if !cookie.is_empty() {
        request = request.header(header::COOKIE, cookie);
    }
    if method == "POST" {
        request = request.header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    }
    let request = request
        .header(header::USER_AGENT, "Agent/1.0")
        .body(Body::from(form.to_string()))
        .unwrap();
    reply(site, request).await
}

/// A login form posted from the connection `peer`, through a proxy that
/// names `forwarded` as the client, each of its lines a header line.
async fn post_from(site: &Arc<Site>, peer: &str, forwarded: &str, form: &str) -> Reply {
    let mut request = axum::http::Request::builder()
        .method("POST")
        .uri("/hs-login")
        .header(header::COOKIE, "hyscribe_test_cookie=WP%20Cookie%20check")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    for line in forwarded.split('\n').filter(|line| !line.is_empty()) {
        request = request.header("x-forwarded-for", line);
    }
    let request = request
        .extension(crate::Peer(peer.parse().unwrap()))
        .body(Body::from(form.to_string()))
        .unwrap();
    reply(site, request).await
}

async fn reply(site: &Arc<Site>, request: axum::http::Request<Body>) -> Reply {
    let response = router(Arc::clone(site)).oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    Reply {
        status,
        headers,
        body: String::from_utf8(bytes.to_vec()).unwrap(),
    }
}

pub(super) fn all(headers: &HeaderMap, name: header::HeaderName) -> Vec<String> {
    headers
        .get_all(name)
        .iter()
        .map(|v| v.to_str().unwrap().to_string())
        .collect()
}

/// A page of `reference/login/golden.sh` under HyScribe's URLs, with the
/// request's nonce for its placeholder.
fn golden_page(method: &str, body: &str, state: &str, nonce: &str) -> String {
    let golden = include_str!("../../../hyscribe-admin/tests/golden/login.tsv");
    let line = golden
        .lines()
        .find(|line| line.starts_with(&format!("{method}\t\t{body}\t{state}\t")))
        .unwrap();
    let page = String::from_utf8(unhex(line.rsplit('\t').next().unwrap())).unwrap();
    hs_login(&page).replace("%nonce:reset-password-for-user%", nonce)
}

/// A PHP login page under HyScribe's URLs.
pub(super) fn hs_login(page: &str) -> String {
    page.replace("/wp-login.php", "/hs-login")
        .replace("/wp-admin/load-styles.php", "/hs-admin/load-styles")
        .replace("/wp-admin/load-scripts.php", "/hs-admin/load-scripts")
        .replace("/wp-admin/admin-ajax.php", "/hs-admin/admin-ajax")
        .replace("/wp-admin/", "/hs-admin/")
}

pub(super) fn nonce(page: &str) -> String {
    let at = page.find("\"nonce\":\"").unwrap() + 9;
    page.get(at..at + 10).unwrap().to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_screen_is_php_s_under_hyscribe_s_urls() {
    let dir = tempfile::tempdir().unwrap();
    let site = login_site(Some(dir.path())).await;
    let reply = send(&site, "GET", "/hs-login", "", "").await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.body, golden_page("GET", "", "0", &nonce(&reply.body)));
    let header = |name| reply.headers.get(name).unwrap().to_str().unwrap();
    assert_eq!(header(header::EXPIRES), "Wed, 11 Jan 1984 05:00:00 GMT");
    assert_eq!(
        header(header::CACHE_CONTROL),
        "no-cache, must-revalidate, max-age=0, no-store, private"
    );
    assert_eq!(header(header::X_FRAME_OPTIONS), "SAMEORIGIN");
    assert_eq!(header(header::CONTENT_TYPE), "text/html; charset=UTF-8");
    assert_eq!(
        all(&reply.headers, header::SET_COOKIE),
        ["hyscribe_test_cookie=WP%20Cookie%20check; path=/; HttpOnly; SameSite=Lax"]
    );
    // A wrong password, with the test cookie back.
    let failed = send(
        &site,
        "POST",
        "/hs-login",
        "hyscribe_test_cookie=WP%20Cookie%20check",
        "log=admin&pwd=wrong&testcookie=1",
    )
    .await;
    let expected = golden_page(
        "POST",
        "log=admin&pwd=wrong&testcookie=1",
        "1",
        &nonce(&failed.body),
    );
    assert_eq!(failed.body, expected);
    // The nonce is the visitor's for the request's tick.
    let salt = site.salt("nonce", |_| None).unwrap();
    let tick = nonce_tick(now());
    let fresh = |tick| create_nonce(&salt, tick, "reset-password-for-0", 0, b"");
    assert!([fresh(tick), fresh(tick - 1)].contains(&nonce(&reply.body)));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_login_keeps_a_session_and_sets_its_cookies() {
    let dir = tempfile::tempdir().unwrap();
    let site = login_site(Some(dir.path())).await;
    let form = "log=admin&pwd=reference-only-password&rememberme=forever&testcookie=1";
    let reply = send(&site, "POST", "/hs-login", "hyscribe_test_cookie=1", form).await;
    assert_eq!(reply.status, StatusCode::FOUND);
    let header = |name| {
        reply
            .headers
            .get(name)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(header(header::LOCATION), "http://127.0.0.1:8081/hs-admin/");
    assert_eq!(
        header(header::HeaderName::from_static("x-redirect-by")),
        "WordPress"
    );
    let cookies = all(&reply.headers, header::SET_COOKIE);
    let hash = md5(b"http://127.0.0.1:8081");
    assert_eq!(cookies.len(), 3);
    assert!(cookies[1].starts_with(&format!("hyscribe_{hash}=admin%7C")));
    assert!(cookies[1].ends_with("; path=/hs-admin; HttpOnly; SameSite=Lax"));
    assert!(cookies[2].starts_with(&format!("hyscribe_logged_in_{hash}=admin%7C")));
    assert!(
        cookies[2].contains("; expires=")
            && cookies[2].ends_with("; path=/; HttpOnly; SameSite=Lax")
    );
    // Remembered for 14 days, the cookies for half a day more.
    assert!(cookies[2].contains("; Max-Age=1252800;"), "{}", cookies[2]);
    assert!(dir.path().join("1").exists());
    // The auth cookie comes back: its session logs in again.
    let auth = cookies[1].split(';').next().unwrap();
    let again = send(&site, "GET", "/hs-login?redirect_to=%2Fx", auth, "").await;
    assert_eq!(again.status, StatusCode::FOUND);
    assert_eq!(again.headers.get(header::LOCATION).unwrap(), "/x");
    // The reset password cookie fills in its login.
    let reset = format!("hyscribe-resetpass-{hash}=admin%3Akey");
    let screen = send(&site, "GET", "/hs-login", &reset, "").await;
    assert!(screen.body.contains("class=\"input ltr\" value=\"admin\""));
    // A forged one does not.
    let forged = auth.replace("admin%7C", "admin%7C1");
    let expired = send(&site, "GET", "/hs-login", &forged, "").await;
    assert!(expired.body.contains("<p>Please log in again.</p>"));
    // An email address logs in too.
    let reply = send(
        &site,
        "POST",
        "/hs-login",
        "",
        "log=admin%40default-install.test&pwd=reference-only-password",
    )
    .await;
    assert_eq!(reply.status, StatusCode::FOUND);
    // Without "Remember Me", session cookies.
    let reply = send(
        &site,
        "POST",
        "/hs-login",
        "",
        "log=admin&pwd=reference-only-password&redirect_to=",
    )
    .await;
    assert_eq!((reply.status, reply.body.as_str()), (StatusCode::OK, ""));
    let cookies = all(&reply.headers, header::SET_COOKIE);
    assert!(!cookies[2].contains("expires="));
}

const WRONG: &str = "log=admin&pwd=wrong&testcookie=1";
const RIGHT: &str = "log=admin&pwd=reference-only-password&testcookie=1";

/// Past its limit an address's guesses, the right one too, are answered as
/// PHP answers a wrong password, and an unknown account as always.
#[tokio::test(flavor = "multi_thread")]
async fn a_limited_address_is_answered_as_a_wrong_password() {
    let dir = tempfile::tempdir().unwrap();
    let site = login_site(Some(dir.path())).await;
    for _ in 0..5 {
        let wrong = post_from(&site, "192.0.2.1", "", WRONG).await;
        assert_eq!(wrong.status, StatusCode::OK);
    }
    let limited = post_from(&site, "192.0.2.1", "", RIGHT).await;
    let expected = golden_page("POST", WRONG, "1", &nonce(&limited.body));
    assert_eq!((limited.status, limited.body), (StatusCode::OK, expected));
    let unknown = "log=nobody&pwd=x&testcookie=1";
    let limited = post_from(&site, "192.0.2.1", "", unknown).await;
    let fresh = post_from(&site, "192.0.2.2", "", unknown).await;
    assert!(
        limited
            .body
            .contains("The username <strong>nobody</strong> is not registered")
    );
    assert_eq!(limited.body, fresh.body);
    // A blank password is no guess.
    for pwd in ["", "%20", "0", "%200"] {
        let form = format!("log=admin&pwd={pwd}&testcookie=1");
        post_from(&site, "192.0.2.3", "", &form).await;
    }
    post_from(&site, "192.0.2.3", "", "log=admin&testcookie=1").await;
    let other = post_from(&site, "192.0.2.3", "", RIGHT).await;
    assert_eq!(other.status, StatusCode::FOUND);
}

/// An account guessed at from many addresses is refused from new ones, but
/// still logs in from an address it logged in from before.
#[tokio::test(flavor = "multi_thread")]
async fn a_limited_account_logs_in_where_it_did_before() {
    let dir = tempfile::tempdir().unwrap();
    let site = login_site(Some(dir.path())).await;
    let home = post_from(&site, "198.51.100.1", "", RIGHT).await;
    assert_eq!(home.status, StatusCode::FOUND);
    for n in 0..10 {
        post_from(&site, &format!("192.0.2.{n}"), "", WRONG).await;
    }
    let limited = post_from(&site, "203.0.113.1", "", RIGHT).await;
    let expected = golden_page("POST", WRONG, "1", &nonce(&limited.body));
    assert_eq!((limited.status, limited.body), (StatusCode::OK, expected));
    let home = post_from(&site, "198.51.100.1", "", RIGHT).await;
    assert_eq!(home.status, StatusCode::FOUND);
}

/// A guess that waited for its check while others failed is refused by the
/// account's limit, though it arrived under it.
#[tokio::test(flavor = "multi_thread")]
async fn a_guess_that_waited_is_limited_by_the_ones_before_it() {
    let dir = tempfile::tempdir().unwrap();
    let site = login_site(Some(dir.path())).await;
    let cpus = std::thread::available_parallelism().unwrap().get();
    let held: Vec<_> = (0..cpus).map(|_| site.limiter.checks.start()).collect();
    assert!(held.iter().all(Option::is_some));
    let (waiting, start) = (Arc::clone(&site), std::time::Instant::now());
    let guess = tokio::spawn(async move { post_from(&waiting, "203.0.113.1", "", RIGHT).await });
    while site.limiter.checks.waiting() == 0 {
        assert!(start.elapsed().as_secs() < 60, "never waited");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    for n in 0..10 {
        let client = Some(IpAddr::from([198, 51, 100, n]));
        site.limiter.record(client, &[(1, false)], now());
    }
    drop(held);
    let limited = guess.await.unwrap();
    assert_eq!(limited.status, StatusCode::OK);
    let expected = golden_page("POST", WRONG, "1", &nonce(&limited.body));
    assert_eq!(limited.body, expected);
}

/// `X-Forwarded-For` names the client only under `BEHIND_PROXY`.
#[tokio::test(flavor = "multi_thread")]
async fn the_forwarded_client_is_counted_only_behind_a_proxy() {
    let dir = tempfile::tempdir().unwrap();
    let site = login_site(Some(dir.path())).await;
    for _ in 0..5 {
        post_from(&site, "192.0.2.1", "203.0.113.9", WRONG).await;
    }
    let other_peer = post_from(&site, "192.0.2.2", "203.0.113.9", RIGHT).await;
    assert_eq!(other_peer.status, StatusCode::FOUND);
    let same_peer = post_from(&site, "192.0.2.1", "203.0.113.8", RIGHT).await;
    assert_eq!(same_peer.status, StatusCode::OK);
    let site = login_site(Some(dir.path())).await;
    let site = Arc::new(
        Arc::try_unwrap(site)
            .unwrap()
            .with_proxy(crate::tests::trusted("192.0.2.0/24")),
    );
    for _ in 0..5 {
        post_from(&site, "192.0.2.1", "198.51.100.1, 203.0.113.9", WRONG).await;
    }
    let same_client = post_from(&site, "192.0.2.2", "203.0.113.9", RIGHT).await;
    assert_eq!(same_client.status, StatusCode::OK);
    let other_client = post_from(&site, "192.0.2.1", "203.0.113.8", RIGHT).await;
    assert_eq!(other_client.status, StatusCode::FOUND);
}

/// A peer outside `TRUSTED_PROXIES` cannot name its client: its guesses
/// count against its own address however many addresses it names.
#[tokio::test(flavor = "multi_thread")]
async fn an_untrusted_peer_cannot_name_its_client() {
    let dir = tempfile::tempdir().unwrap();
    let site = login_site(Some(dir.path())).await;
    let site = Arc::new(
        Arc::try_unwrap(site)
            .unwrap()
            .with_proxy(crate::tests::trusted("192.0.2.0/24")),
    );
    for forged in 0..5 {
        let named = format!("198.51.100.{forged}");
        post_from(&site, "203.0.113.50", &named, WRONG).await;
    }
    let limited = post_from(&site, "203.0.113.50", "198.51.100.99", RIGHT).await;
    assert_eq!(limited.status, StatusCode::OK);
    let trusted = post_from(&site, "192.0.2.1", "198.51.100.99", RIGHT).await;
    assert_eq!(trusted.status, StatusCode::FOUND);
}

/// With `TRUSTED_PROXIES=private` a public peer that names a new client
/// each guess is limited as itself, and a private peer's entry is the
/// client the limits count.
#[tokio::test(flavor = "multi_thread")]
async fn a_public_peer_cannot_name_its_client_to_private_proxies() {
    let dir = tempfile::tempdir().unwrap();
    let site = login_site(Some(dir.path())).await;
    let site = Arc::new(
        Arc::try_unwrap(site)
            .unwrap()
            .with_proxy(crate::tests::trusted("private")),
    );
    for forged in 0..5 {
        let named = format!("10.0.0.{forged}, 198.51.100.{forged}");
        post_from(&site, "203.0.113.50", &named, WRONG).await;
    }
    let limited = post_from(&site, "203.0.113.50", "198.51.100.99", RIGHT).await;
    assert_eq!(limited.status, StatusCode::OK);
    let mapped = post_from(&site, "::ffff:203.0.113.50", "198.51.100.98", RIGHT).await;
    assert_eq!(mapped.status, StatusCode::OK);
    let site = login_site(Some(dir.path())).await;
    let site = Arc::new(
        Arc::try_unwrap(site)
            .unwrap()
            .with_proxy(crate::tests::trusted("private")),
    );
    for _ in 0..5 {
        post_from(&site, "100.64.0.1", "198.51.100.1, 203.0.113.9", WRONG).await;
    }
    let same_client = post_from(&site, "fd00::1", "203.0.113.9", RIGHT).await;
    assert_eq!(same_client.status, StatusCode::OK);
    let other_client = post_from(&site, "100.64.0.1", "203.0.113.8", RIGHT).await;
    assert_eq!(other_client.status, StatusCode::FOUND);
}

/// Behind a proxy that appends its own `X-Forwarded-For` line, a line the
/// client forged names no new address; an entry that names none refuses
/// the guess, without counting it against the proxy every client shares.
#[tokio::test(flavor = "multi_thread")]
async fn the_proxy_s_own_line_names_the_client() {
    let dir = tempfile::tempdir().unwrap();
    let site = login_site(Some(dir.path())).await;
    let site = Arc::new(
        Arc::try_unwrap(site)
            .unwrap()
            .with_proxy(crate::tests::trusted("192.0.2.0/24")),
    );
    for forged in 0..5 {
        let lines = format!("198.51.100.{forged}\n203.0.113.9:4321");
        post_from(&site, "192.0.2.1", &lines, WRONG).await;
    }
    let limited = post_from(&site, "192.0.2.1", "198.51.100.9\n203.0.113.9", RIGHT).await;
    assert_eq!(limited.status, StatusCode::OK);
    for _ in 0..5 {
        let unnamed = post_from(&site, "192.0.2.1", "unknown", RIGHT).await;
        assert_eq!(unnamed.status, StatusCode::OK);
    }
    let other = post_from(&site, "192.0.2.1", "[2001:db8::1]:443", RIGHT).await;
    assert_eq!(other.status, StatusCode::FOUND);
}

/// The configured limits replace the defaults.
#[tokio::test(flavor = "multi_thread")]
async fn the_site_takes_the_configured_limits() {
    let site = Arc::try_unwrap(login_site(None).await).unwrap();
    let limits = hyscribe_config::LoginLimits {
        address: 1,
        ..Default::default()
    };
    let site = site.with_login_limits(limits);
    let client = Some("192.0.2.1".parse().unwrap());
    site.limiter.record(client, &[], now());
    assert!(!site.limiter.allows(client, 1, now()));
}

/// A refused guess is never checked: even the right password fails.
#[tokio::test(flavor = "multi_thread")]
async fn a_limited_guess_never_reaches_the_hash() {
    let site = login_site(None).await;
    let client = Some("192.0.2.1".parse().unwrap());
    for _ in 0..5 {
        site.limiter.record(client, &[], now());
    }
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let user = User {
            id: 1,
            login: b"admin".to_vec(),
            pass: md5(b"right").into_bytes(),
            use_ssl: false,
            activation_key: Vec::new(),
        };
        // A request whose guess took its turn, as the limits' callback does.
        let reads_from = |client| {
            let mut reads = LoginReads::new(&site, handle.clone(), now());
            reads.client = Ok(client);
            *reads.turn.borrow_mut() = site.limiter.turn(client);
            reads
        };
        let refused = reads_from(client);
        assert!(!LoginSite::check_password(&refused, &user, b"right"));
        assert!(refused.checked.borrow().is_empty());
        // One request checks twice; another of its address meanwhile none.
        let other = Some("192.0.2.2".parse().unwrap());
        let reads = reads_from(other);
        assert!(LoginSite::check_password(&reads, &user, b"right"));
        assert!(!LoginSite::check_password(&reads, &user, b"wrong"));
        assert_eq!(*reads.checked.borrow(), [(1, true), (1, false)]);
        let meanwhile = reads_from(other);
        assert!(!LoginSite::check_password(&meanwhile, &user, b"right"));
        drop(reads);
        let after = reads_from(other);
        assert!(LoginSite::check_password(&after, &user, b"right"));
        assert!(meanwhile.checked.borrow().is_empty());
    })
    .await
    .unwrap();
}

/// A clock that moves on by the whole wait each time it is read, so that a
/// check waits for none.
pub(crate) fn hurried() -> std::time::Instant {
    static READS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    static EPOCH: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let reads = READS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    *EPOCH.get_or_init(std::time::Instant::now) + limits::checks::WAIT * reads
}

/// With every check of the site taken past the wait, a guess fails as a
/// wrong password: the right one too, so its hash was never checked. Such
/// a guess is not counted against its address.
#[tokio::test(flavor = "multi_thread")]
async fn a_capped_guess_fails_without_its_hash_checked() {
    let dir = tempfile::tempdir().unwrap();
    let mut site = Arc::try_unwrap(login_site(Some(dir.path())).await).unwrap();
    let limiter = Arc::get_mut(&mut site.limiter).unwrap();
    limiter.checks = limits::checks::Checks::new(1, hurried);
    let site = Arc::new(site);
    let held = site.limiter.checks.start();
    assert!(held.is_some());
    for _ in 0..5 {
        let capped = post_from(&site, "192.0.2.1", "", RIGHT).await;
        let expected = golden_page("POST", WRONG, "1", &nonce(&capped.body));
        assert_eq!((capped.status, capped.body), (StatusCode::OK, expected));
    }
    drop(held);
    let free = post_from(&site, "192.0.2.1", "", RIGHT).await;
    assert_eq!(free.status, StatusCode::FOUND);
}

/// Neither a guess with no name, answered before any account is looked
/// up, nor an expired session, which also fires `wp_login_failed`, counts.
#[tokio::test(flavor = "multi_thread")]
async fn only_a_guess_is_counted() {
    let dir = tempfile::tempdir().unwrap();
    let site = login_site(Some(dir.path())).await;
    let expired = format!(
        "hyscribe_{}=admin%7C1%7Cx%7Cy",
        md5(b"http://127.0.0.1:8081")
    );
    for _ in 0..5 {
        send(&site, "POST", "/hs-login", "", "log=&pwd=x").await;
        let reply = send(&site, "GET", "/hs-login", &expired, "").await;
        assert!(reply.body.contains("<p>Please log in again.</p>"));
    }
    let form = "log=admin&pwd=reference-only-password";
    let reply = send(&site, "POST", "/hs-login", "", form).await;
    assert_eq!(reply.status, StatusCode::FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn shadow_mode_shows_the_screen_but_logs_nobody_in() {
    let site = login_site(None).await;
    let form = "log=admin&pwd=reference-only-password";
    let reply = send(&site, "POST", "/hs-login", "", form).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(reply.body.contains("This site is read only"));
    // With no sessions, no auth or logged in cookie is valid.
    let hash = md5(b"http://127.0.0.1:8081");
    let logged_in = format!("hyscribe_logged_in_{hash}=admin%7C9999999999%7Cx%7Cy");
    let asked = send(&site, "GET", "/hs-login?action=logout", &logged_in, "").await;
    let visitor = send(&site, "GET", "/hs-login?action=logout", "", "").await;
    assert_eq!(logout_nonce(&asked.body), logout_nonce(&visitor.body));
    // Logging out needs no session store.
    let uri = format!(
        "/hs-login?action=logout&_wpnonce={}",
        logout_nonce(&visitor.body)
    );
    assert_eq!(
        send(&site, "GET", &uri, "", "").await.status,
        StatusCode::FOUND
    );
    let cookie = format!(
        "hyscribe_{}=admin%7C1%7Cx%7Cy",
        md5(b"http://127.0.0.1:8081")
    );
    let reply = send(&site, "GET", "/hs-login", &cookie, "").await;
    assert!(reply.body.contains("<p>Please log in again.</p>"));
}

/// A site anyone may register on shows the form; a post that is no personal
/// data request is none.
#[tokio::test(flavor = "multi_thread")]
async fn registration_and_user_requests_are_read() {
    let mut site = Arc::try_unwrap(login_site(None).await).unwrap();
    Arc::make_mut(&mut site.options).insert("users_can_register".into(), b"1".to_vec());
    let site = Arc::new(site);
    let reply = send(&site, "GET", "/hs-login?action=register", "", "").await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(reply.body.contains("id=\"registerform\""));
    let handle = Handle::current();
    let types = tokio::task::spawn_blocking(move || {
        let reads = LoginReads::new(&site, handle, now());
        (reads.user_request(1), reads.user_request(999))
    })
    .await
    .unwrap();
    assert_eq!(types, (None, None));
}

#[tokio::test(flavor = "multi_thread")]
async fn other_actions_show_their_forms_and_links() {
    let site = login_site(None).await;
    let golden = |query: &str| {
        let golden = include_str!("../../../hyscribe-admin/tests/golden/login-actions.tsv");
        let line = golden
            .lines()
            .find(|line| line.starts_with(&format!("{query}\t0\t")))
            .unwrap();
        let page = String::from_utf8(unhex(line.rsplit('\t').next().unwrap())).unwrap();
        hs_login(&page)
    };
    for (query, status) in [
        ("action=lostpassword", StatusCode::OK),
        ("checkemail=confirm", StatusCode::OK),
        (
            "action=confirmaction&request_id=1&confirm_key=x",
            StatusCode::INTERNAL_SERVER_ERROR,
        ),
    ] {
        let reply = send(&site, "GET", &format!("/hs-login?{query}"), "", "").await;
        assert_eq!(
            (reply.status, reply.body),
            (status, golden(query)),
            "{query}"
        );
    }
    let reset = format!("hyscribe-resetpass-{}", md5(b"http://127.0.0.1:8081"));
    // Location and the reset password cookie, then the cookie sent.
    for (uri, cookie, location, set) in [
        (
            "/hs-login?action=register",
            "",
            "http://127.0.0.1:8081/hs-login?registration=disabled",
            None,
        ),
        (
            "/hs-login?action=rp&key=abc&login=a%20b",
            "",
            "/hs-login?action=rp",
            Some("=a%20b%3Aabc; path=/hs-login; HttpOnly; SameSite=Lax"),
        ),
        (
            "/hs-login?action=rp",
            "x=y",
            "http://127.0.0.1:8081/hs-login?action=lostpassword&error=invalidkey",
            Some("=%20; expires="),
        ),
    ] {
        let reply = send(&site, "GET", uri, cookie, "").await;
        assert_eq!(reply.status, StatusCode::FOUND, "{uri}");
        assert_eq!(reply.headers[header::LOCATION], location, "{uri}");
        let cookies = all(&reply.headers, header::SET_COOKIE);
        let ours = cookies.iter().find(|c| c.starts_with(&reset));
        match set {
            Some(set) => assert!(ours.unwrap().starts_with(&format!("{reset}{set}")), "{uri}"),
            None => assert!(ours.is_none(), "{uri}"),
        }
    }
    let expired = format!("{reset}=admin:abc");
    let before = now();
    let reply = send(&site, "GET", "/hs-login?action=rp", &expired, "").await;
    let cookies = all(&reply.headers, header::SET_COOKIE);
    // Expired a year before the request.
    let dates: Vec<String> = (before..=now())
        .map(|at| {
            let at = UNIX_EPOCH + Duration::from_secs((at - YEAR).unsigned_abs());
            format!(
                "expires={}; Max-Age=0; path=/hs-login; HttpOnly",
                httpdate::fmt_http_date(at)
            )
        })
        .collect();
    assert!(cookies.iter().any(|c| dates.iter().any(|d| c.contains(d))));
    // A registration nobody may make is turned away as when asked for; the
    // post password form is not ported.
    let disabled = send(
        &site,
        "POST",
        "/hs-login?action=register",
        "",
        "user_login=a",
    )
    .await;
    assert_eq!(disabled.status, StatusCode::FOUND);
    assert_eq!(
        disabled.headers[header::LOCATION],
        "http://127.0.0.1:8081/hs-login?registration=disabled"
    );
    for (method, uri) in [
        ("POST", "/hs-login?action=checkemail&checkemail=confirm"),
        (
            "POST",
            "/hs-login?action=confirmaction&request_id=1&confirm_key=x",
        ),
    ] {
        let reply = send(&site, method, uri, "", "user_login=admin").await;
        assert_eq!(reply.status, StatusCode::NOT_IMPLEMENTED, "{uri}");
    }
    assert_eq!(
        send(
            &site,
            "GET",
            "/hs-login?action=entered_recovery_mode",
            "",
            ""
        )
        .await
        .status,
        StatusCode::OK
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn failures_are_server_errors() {
    // Sessions cannot be written where a file stands.
    let file = tempfile::NamedTempFile::new().unwrap();
    let site = login_site(Some(file.path())).await;
    let reply = send(
        &site,
        "POST",
        "/hs-login",
        "",
        "log=admin&pwd=reference-only-password",
    )
    .await;
    assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR);
    // A database that fails.
    let mut config = hyscribe_testkit::fixture_database();
    config.prefix = hyscribe_config::Prefix::new("missing_").unwrap();
    let mut broken = Arc::try_unwrap(login_site(None).await).unwrap();
    broken.db = hyscribe_db::Db::connect(&config).await.unwrap();
    let reply = send(
        &Arc::new(broken),
        "POST",
        "/hs-login",
        "",
        "log=admin&pwd=x",
    )
    .await;
    assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(!reply.body.contains("missing_"));
    // A panic while answering.
    let panicked = tokio::spawn(async { panic!("login bug") })
        .await
        .unwrap_err();
    assert_eq!(
        joined(Err(panicked)).status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
}

/// A user's capability check.
type Can = dyn Fn(&str) -> bool;

/// The capability constants come from the configuration. By default
/// an administrator may not post unfiltered HTML, as in the goldens recorded
/// with HyScribe's `DISALLOW_UNFILTERED_HTML`; set to false, PHP's default
/// install answers, as `reference/capabilities/golden.sh` recorded it.
#[tokio::test(flavor = "multi_thread")]
async fn the_configuration_sets_the_capability_constants() {
    let golden = include_str!("../../../hyscribe-auth/tests/golden/capabilities.tsv");
    let names = ["unfiltered_html", "edit_css", "unfiltered_upload"];
    let php: Vec<(&str, bool)> = golden
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .filter(|f| f[0] == "can" && f[1] == "1" && f[3] == "613a303a7b7d")
        .filter(|f| names.contains(&f[2]))
        .map(|f| (f[2], f[4] == "1"))
        .collect();
    let php: Vec<bool> = names
        .iter()
        .map(|name| php.iter().any(|(cap, can)| cap == name && *can))
        .collect();
    assert_eq!(php, [true, true, false]);
    let configured = |disallow_unfiltered_html, allow_unfiltered_uploads| async move {
        let site = Arc::try_unwrap(login_site(None).await).unwrap();
        let constants = hyscribe_config::Constants {
            disallow_unfiltered_html,
            allow_unfiltered_uploads,
            ..hyscribe_config::Constants::default()
        };
        site.with_constants(constants)
    };
    let sites = [
        (login_site(None).await, [false, false, false]),
        (
            Arc::new(configured(false, false).await),
            [true, true, false],
        ),
        (Arc::new(configured(true, true).await), [false, false, true]),
    ];
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        for (site, expected) in sites {
            let reads = LoginReads::new(&site, handle.clone(), 1_900_000_000);
            let admin = Capabilities::load(&reads, "wp_", 1);
            let ours: Vec<bool> = names
                .iter()
                .map(|cap| admin.has_cap(&reads, cap, &[]))
                .collect();
            assert_eq!(ours, expected);
        }
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn logged_in_users_go_where_they_may() {
    let site = login_site(None).await;
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let reads = LoginReads::new(&site, handle, 1_900_000_000);
        let admin = "http://127.0.0.1:8081/hs-admin/";
        let everything = |_: &str| true;
        let reader = |cap: &str| cap == "read";
        let nothing = |_: &str| false;
        let https = "https://127.0.0.1:8081/hs-admin/";
        let cases: [(&Can, bool, &str, &str); 12] = [
            // Past the admin email's lifespan, an administrator confirms it.
            (&everything, false, admin, "http://127.0.0.1:8081/hs-login?redirect_to=http%3A%2F%2F127.0.0.1%3A8081%2Fhs-admin%2F&action=confirm_admin_email&wp_lang=en_US"),
            (&everything, false, "", "http://127.0.0.1:8081/hs-login?action=confirm_admin_email&wp_lang=en_US"),
            (&everything, true, "0", "https://127.0.0.1:8081/hs-login?action=confirm_admin_email&wp_lang=en_US"),
            (&reader, false, admin, "http://127.0.0.1:8081/hs-admin/profile"),
            (&reader, false, "wp-admin/", "http://127.0.0.1:8081/hs-admin/profile"),
            (&reader, true, https, "https://127.0.0.1:8081/hs-admin/profile"),
            (&nothing, false, "", "http://127.0.0.1:8081/"),
            (&nothing, false, "0", "http://127.0.0.1:8081/"),
            (&nothing, false, "http://example.test/x", admin),
            (&nothing, true, "http://example.test/x", https),
            (&nothing, false, "/hs-admin/edit?post_type=page", "/hs-admin/edit?post_type=page"),
            // Into hs-admin by its clean URLs (ADR 0008).
            (&nothing, false, "/hs-admin/edit.php?post_type=page", "/hs-admin/edit?post_type=page"),
        ];
        for (can, secure, to, expected) in cases {
            assert_eq!(location(&reads, can, (1, secure), to.as_bytes()), expected, "{to}");
        }
        // The capability data the login and the REST API read, and what they
        // never ask.
        assert!(reads.user_exists(1) && !reads.user_exists(999));
        assert_eq!(reads.post(1).map(|post| post.post_type).as_deref(), Some("post"));
        assert!(reads.post(999).is_none() && reads.post_meta(1, "x").is_none());
        assert_eq!(reads.comment_post(1), Some(1));
        assert!(reads.comment_post(999).is_none());
        assert_eq!(reads.term_taxonomy(1).as_deref(), Some("category"));
        assert!(reads.constant("DISALLOW_UNFILTERED_HTML") && !reads.constant("MULTISITE"));
        // `get_user_option()` reads the site's prefixed meta first.
        assert_eq!(reads.user_option(1, "use_ssl").as_deref(), Some(&b"0"[..]));
        let caps = reads.user_option(1, "capabilities");
        assert_eq!(caps.as_deref(), Some(&b"a:1:{s:13:\"administrator\";b:1;}"[..]));
        assert_eq!(reads.admin_url("edit.php?post_type=page"), "http://127.0.0.1:8081/hs-admin/edit?post_type=page");
        let filled = reads.fill("%rest_url% \"%admin_path% %user_id% %time% %site_url%");
        assert_eq!(filled, "http://127.0.0.1:8081/index.php?rest_route=/ \"/hs-admin/ 0 1900000000 http://127.0.0.1:8081");
        assert_eq!(reads.fill("%nonce:wp_rest%").len(), 10);
        // At the lifespan's last second, no confirmation yet.
        let lifespan = reads.reads.option("admin_email_lifespan").unwrap();
        let edge = LoginReads::new(&site, Handle::current(), Value::String(lifespan).to_int());
        assert_eq!(location(&edge, &everything, (1, false), b""), "");
    })
    .await
    .unwrap();
    // Under pretty permalinks the REST root is `wp-json`.
    let mut pretty = Arc::try_unwrap(login_site(None).await).unwrap();
    Arc::make_mut(&mut pretty.options)
        .insert("permalink_structure".into(), b"/%postname%/".to_vec());
    Arc::make_mut(&mut pretty.options).insert("WPLANG".into(), b"de_DE".to_vec());
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let reads = LoginReads::new(&pretty, handle, 1_900_000_000);
        assert_eq!(reads.fill("%rest_url%"), "http://127.0.0.1:8081/wp-json/");
        // A user without a locale of their own confirms in the site's.
        let confirm = location(&reads, &|_: &str| true, (1, false), b"");
        assert!(confirm.ends_with("&wp_lang=de_DE"), "{confirm}");
    })
    .await
    .unwrap();
}

#[test]
fn cookies_are_set_as_php_sets_them_and_same_site() {
    let found = cookies([&b"a=1; b=%7C; a=2"[..], b"=x;c"]);
    assert_eq!(cookie(&found, "a"), Some(&b"1"[..]));
    assert_eq!(cookie(&found, "b"), Some(&b"|"[..]));
    assert_eq!(cookie(&found, "c"), Some(&b""[..]));
    assert_eq!(cookie(&found, "d"), None);
    assert_eq!(cookie(&found, ""), None);
    assert_eq!(
        set_cookie("n", b"v w", (5, 2), "/p", true),
        "n=v%20w; expires=Thu, 01 Jan 1970 00:00:05 GMT; Max-Age=3; path=/p; secure; HttpOnly; SameSite=Lax"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_site_in_a_subfolder_sets_cookies_on_both_paths() {
    let db = hyscribe_db::Db::connect(&hyscribe_testkit::fixture_database())
        .await
        .unwrap();
    let site = Site::load(
        db,
        Some("http://127.0.0.1:8081".into()),
        Some("http://127.0.0.1:8081/wp".into()),
    )
    .await
    .unwrap();
    let names = Names::new(&site);
    assert_eq!(names.site_paths(), ["/", "/wp/"]);
    let site = Arc::new(site);
    let reply = send(&site, "GET", "/wp/hs-login", "", "").await;
    assert_eq!(all(&reply.headers, header::SET_COOKIE).len(), 2);
}

/// A primary site without salts cannot sign cookies: no auth cookie is
/// valid and a login is a server error.
#[tokio::test(flavor = "multi_thread")]
async fn without_salts_nobody_logs_in() {
    let dir = tempfile::tempdir().unwrap();
    let bare = Arc::try_unwrap(oracle_site().await).unwrap();
    let site = Arc::new(bare.with_sessions(hyscribe_auth::sessions::Sessions::new(dir.path())));
    let form = "log=admin&pwd=reference-only-password";
    let reply = send(&site, "POST", "/hs-login", "", form).await;
    assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR);
    // The reason of the refusal went to the log with the first try; the
    // next one is refused the same way without logging it again.
    let again = send(&site, "POST", "/hs-login", "", form).await;
    assert_eq!(again.status, StatusCode::INTERNAL_SERVER_ERROR);
    let hash = md5(b"http://127.0.0.1:8081");
    for user in ["admin", "nobody"] {
        let cookie = format!("hyscribe_{hash}={user}%7C9999999999%7Cx%7Cy");
        let reply = send(&site, "GET", "/hs-login", &cookie, "").await;
        assert!(reply.body.contains("<p>Please log in again.</p>"), "{user}");
    }
    // Nor is a logged in cookie, without the salt to check it by.
    let cookie = format!("hyscribe_logged_in_{hash}=admin%7C9999999999%7Cx%7Cy");
    let asked = send(&site, "GET", "/hs-login?action=logout", &cookie, "").await;
    assert_eq!(asked.status, StatusCode::FORBIDDEN);
    // A logged in cookie stands in for the test cookie.
    let cookie = format!("hyscribe_logged_in_{hash}=x");
    let reply = send(
        &site,
        "POST",
        "/hs-login",
        &cookie,
        "log=admin&pwd=wrong&testcookie=1",
    )
    .await;
    assert!(!reply.body.contains("Cookies are blocked"));
    assert!(reply.body.contains("is incorrect"));
}

/// A user with `use_ssl` gets the secure auth cookie.
#[tokio::test(flavor = "multi_thread")]
async fn use_ssl_users_get_the_secure_cookie() {
    let dir = tempfile::tempdir().unwrap();
    let site = login_site(Some(dir.path())).await;
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let reads = LoginReads::new(&site, handle, now());
        reads.credentials(UserField::Login, b"admin").unwrap();
        let names = Names::new(&site);
        let request = Request {
            query: &Value::Null,
            form: None,
            test_cookie: false,
            logged_in_cookie: false,
            session: Session::None,
            reset_cookie: None,
            current_login: b"",
            lang_cookie: b"",
            read_only: false,
        };
        let (cookies, location) = logged_in(
            &reads,
            &names,
            &HeaderMap::new(),
            (1, false, true),
            (b"/".to_vec(), &request),
        )
        .unwrap();
        assert_eq!(location, "/");
        let hash = md5(b"http://127.0.0.1:8081");
        let expiration = reads.now + 2 * 86_400;
        assert!(cookies[0].starts_with(&format!("hyscribe_sec_{hash}=admin%7C{expiration}%7C")));
        assert!(cookies[0].contains("; secure;"));
        // The home URL is http: the logged in cookie is not secure.
        assert!(!cookies[1].contains("secure"));
    })
    .await
    .unwrap();
}

/// A site whose URL is https is behind a TLS proxy: its cookies are secure,
/// the auth cookie the secure one, and that is the one checked.
#[tokio::test(flavor = "multi_thread")]
async fn an_https_site_keeps_its_cookies_on_https() {
    let dir = tempfile::tempdir().unwrap();
    let db = hyscribe_db::Db::connect(&hyscribe_testkit::fixture_database())
        .await
        .unwrap();
    let url = "https://127.0.0.1:8081";
    let site = Site::load(db, Some(url.into()), Some(url.into()))
        .await
        .unwrap();
    let salts = SALTS
        .iter()
        .map(|name| (*name, Secret::new(*name)))
        .collect();
    let site = Arc::new(
        site.with_salts(salts)
            .with_sessions(hyscribe_auth::sessions::Sessions::new(dir.path())),
    );
    let reply = send(
        &site,
        "POST",
        "/hs-login",
        "",
        "log=admin&pwd=reference-only-password",
    )
    .await;
    assert_eq!(
        reply.headers.get(header::LOCATION).unwrap(),
        "https://127.0.0.1:8081/hs-admin/"
    );
    let cookies = all(&reply.headers, header::SET_COOKIE);
    let hash = md5(url.as_bytes());
    assert!(cookies[0].starts_with("hyscribe_test_cookie=") && cookies[0].contains("; secure;"));
    assert!(
        cookies[1].starts_with(&format!("hyscribe_sec_{hash}="))
            && cookies[1].contains("; secure;")
    );
    assert!(cookies[2].contains("; secure;"));
    let auth = cookies[1].split(';').next().unwrap();
    let again = send(&site, "GET", "/hs-login", auth, "").await;
    assert_eq!(again.status, StatusCode::FOUND);
}

/// The logout link's nonce on a page.
fn logout_nonce(page: &str) -> String {
    let at = page.find("_wpnonce=").unwrap() + 9;
    page.get(at..at + 10).unwrap().to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn logging_out_asks_without_a_nonce_and_ends_the_session_with_one() {
    let dir = tempfile::tempdir().unwrap();
    let site = login_site(Some(dir.path())).await;
    // Without a nonce, PHP's page asking first, under HyScribe's URLs.
    let asked = send(
        &site,
        "GET",
        "/hs-login?action=logout&redirect_to=%2Fx%22",
        "",
        "",
    )
    .await;
    assert_eq!(asked.status, StatusCode::FORBIDDEN);
    let golden = include_str!("../../../hyscribe-admin/tests/golden/login.tsv");
    let line = golden
        .lines()
        .find(|l| l.starts_with("GET\taction=logout&redirect_to=%2Fx%22\t"))
        .unwrap();
    let php = String::from_utf8(unhex(line.rsplit('\t').next().unwrap())).unwrap();
    let expected = hs_login(&php).replace("%nonce:log-out%", &logout_nonce(&asked.body));
    assert_eq!(asked.body, expected);
    // A visitor with their own nonce logs out, which ends no session.
    let nonce = logout_nonce(&asked.body);
    let out = send(
        &site,
        "GET",
        &format!("/hs-login?action=logout&_wpnonce={nonce}"),
        "",
        "",
    )
    .await;
    assert_eq!(out.status, StatusCode::FOUND);
    assert_eq!(
        out.headers.get(header::LOCATION).unwrap(),
        "http://127.0.0.1:8081/hs-login?loggedout=true&wp_lang=en_US"
    );
    let hash = md5(b"http://127.0.0.1:8081");
    let cookies = all(&out.headers, header::SET_COOKIE);
    assert_eq!(cookies.len(), 4);
    assert!(cookies[1].starts_with(&format!("hyscribe_{hash}=%20; expires=")));
    assert!(cookies[1].ends_with("; Max-Age=0; path=/hs-admin; HttpOnly; SameSite=Lax"));
    // They expired a year ago.
    let date = cookies[1]
        .split("expires=")
        .nth(1)
        .unwrap()
        .split(';')
        .next()
        .unwrap();
    let expired = httpdate::parse_http_date(date).unwrap();
    let ago = std::time::SystemTime::now()
        .duration_since(expired)
        .unwrap()
        .as_secs();
    assert!(
        (365 * 86_400 - 60..=365 * 86_400 + 60).contains(&ago),
        "{ago}"
    );
    assert!(cookies[2].starts_with(&format!("hyscribe_sec_{hash}=%20;")));
    assert!(
        cookies[3].starts_with(&format!("hyscribe_logged_in_{hash}=%20;"))
            && cookies[3].contains("; path=/;")
    );
    // A logged in user's link carries their own nonce, and ends their session.
    let form = "log=admin&pwd=reference-only-password";
    let login = send(&site, "POST", "/hs-login", "", form).await;
    let set = all(&login.headers, header::SET_COOKIE);
    let auth = set[1].split(';').next().unwrap().to_string();
    let logged_in = set[2].split(';').next().unwrap().to_string();
    let asked = send(&site, "GET", "/hs-login?action=logout", &logged_in, "").await;
    let theirs = logout_nonce(&asked.body);
    // A logged in cookie for nobody is a visitor's.
    let nobody = logged_in.replacen("admin%7C", "nobody%7C", 1);
    let visitor = send(&site, "GET", "/hs-login?action=logout", &nobody, "").await;
    assert_eq!(logout_nonce(&visitor.body), nonce);
    assert_ne!(theirs, nonce);
    let uri = format!("/hs-login?action=logout&_wpnonce={theirs}&redirect_to=%2Fy");
    let out = send(&site, "GET", &uri, &logged_in, "").await;
    assert_eq!(out.headers.get(header::LOCATION).unwrap(), "/y");
    let after = send(&site, "GET", "/hs-login", &auth, "").await;
    assert!(after.body.contains("<p>Please log in again.</p>"));
    // Its logged in cookie is a visitor's now.
    let asked = send(&site, "GET", "/hs-login?action=logout", &logged_in, "").await;
    assert_eq!(logout_nonce(&asked.body), nonce);
    // A wrong nonce asks again.
    let wrong = send(
        &site,
        "GET",
        "/hs-login?action=logout&_wpnonce=0123456789",
        "",
        "",
    )
    .await;
    assert_eq!(wrong.status, StatusCode::FORBIDDEN);
    // A redirect off the site goes to the admin instead; the form counts.
    let form = format!("_wpnonce={nonce}&redirect_to=http%3A%2F%2Fexample.test%2F");
    let out = send(&site, "POST", "/hs-login?action=logout", "", &form).await;
    assert_eq!(
        out.headers.get(header::LOCATION).unwrap(),
        "http://127.0.0.1:8081/hs-admin/"
    );
}

/// The request's `user_id` goes to user-profile's data; a site that asks not
/// to be indexed says so to robots; logging out of a site whose login is on
/// another host than its home goes to the admin, as `wp_safe_redirect()`
/// keeps it.
#[tokio::test(flavor = "multi_thread")]
async fn the_request_and_the_site_shape_the_screens() {
    let site = login_site(None).await;
    let page = send(&site, "GET", "/hs-login?user_id=7x", "", "").await;
    assert!(page.body.contains("\"user_id\":\"7\""));
    let mut private = Arc::try_unwrap(login_site(None).await).unwrap();
    Arc::make_mut(&mut private.options).insert("blog_public".into(), b"0".to_vec());
    let private = Arc::new(private);
    let page = send(&private, "GET", "/hs-login", "", "").await;
    assert!(
        page.body
            .contains("<meta name='robots' content='noindex, nofollow, noarchive' />")
    );
    let asked = send(&private, "GET", "/hs-login?action=logout", "", "").await;
    assert!(
        asked
            .body
            .contains("<meta name='robots' content='noindex, nofollow' />")
    );
    let db = hyscribe_db::Db::connect(&hyscribe_testkit::fixture_database())
        .await
        .unwrap();
    let split = Site::load(
        db,
        Some("http://home.test".into()),
        Some("http://login.test".into()),
    )
    .await
    .unwrap();
    let salts = SALTS
        .iter()
        .map(|name| (*name, Secret::new(*name)))
        .collect();
    let split = Arc::new(split.with_salts(salts));
    let asked = send(&split, "GET", "/hs-login?action=logout", "", "").await;
    let uri = format!(
        "/hs-login?action=logout&_wpnonce={}",
        logout_nonce(&asked.body)
    );
    let out = send(&split, "GET", &uri, "", "").await;
    assert_eq!(
        out.headers.get(header::LOCATION).unwrap(),
        "http://login.test/hs-admin/"
    );
}

/// Keeps the arguments of `wp_login` and `wp_logout`, as JSON.
#[derive(Default)]
struct Heard(std::sync::Mutex<Vec<String>>);

impl hooks::Dispatch for Heard {
    fn attached(&self, hook: &str) -> bool {
        ["wp_login", "wp_logout"].contains(&hook)
    }
    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }
    fn action(&self, hook: &str, args: &[Value]) {
        let args = args.iter().map(hyscribe_phpser::json_encode);
        let args = args.map(|json| String::from_utf8(json.unwrap()).unwrap());
        let said = format!("{hook} {}", args.collect::<Vec<_>>().join(" "));
        self.0.lock().unwrap().push(said);
    }
}

/// A login fires `wp_login` with the name and the user, and a logout
/// `wp_logout` with their ID; no hash, key, address, role, cookie or token
/// is among what they are handed. A login that fails fires neither.
#[tokio::test(flavor = "multi_thread")]
async fn logging_in_and_out_fires_their_actions() {
    let dir = tempfile::tempdir().unwrap();
    let site = login_site(Some(dir.path())).await;
    let heard = Arc::new(Heard::default());
    hooks::within(Some(heard.clone()), async {
        let form = "log=admin&pwd=wrong";
        send(&site, "POST", "/hs-login", "", form).await;
        assert!(heard.0.lock().unwrap().is_empty());
        let form = "log=admin&pwd=reference-only-password";
        let reply = send(&site, "POST", "/hs-login", "", form).await;
        let cookies = all(&reply.headers, header::SET_COOKIE);
        let cookies: Vec<&str> = cookies
            .iter()
            .map(|cookie| cookie.split(';').next().unwrap())
            .collect();
        let cookies = cookies.join("; ");
        let asked = send(&site, "GET", "/hs-login?action=logout", &cookies, "").await;
        let nonce = logout_nonce(&asked.body);
        let uri = format!("/hs-login?action=logout&_wpnonce={nonce}");
        assert_eq!(
            send(&site, "GET", &uri, &cookies, "").await.status,
            StatusCode::FOUND
        );
    })
    .await;
    let registered = r#""user_registered":"2026-10-27 08:08:15""#;
    let user = format!(
        r#"{{"data":{{"ID":"1","user_login":"admin","user_nicename":"admin","user_url":"http:\/\/default-install.test",{registered},"user_status":"0","display_name":"admin"}},"ID":1,"filter":null}}"#
    );
    let expected = [format!("wp_login \"admin\" {user}"), "wp_logout 1".into()];
    assert_eq!(*heard.0.lock().unwrap(), expected);
}

/// `wp_update_user()` sets the cookies again, on the same session, when an
/// action changed the current user's password: remembered when the logged
/// in cookie outlasts two days; none when the password stands. The old ones
/// are cleared first, which fires `clear_auth_cookie`, as in PHP.
#[tokio::test(flavor = "multi_thread")]
async fn a_changed_password_renews_the_cookies() {
    let site = login_site(None).await;
    let names = Names::new(&site);
    let (site, handle) = (Arc::clone(&site), Handle::current());
    tokio::task::spawn_blocking(move || {
        let mut reads = LoginReads::new(&site, handle, now());
        reads.act_as(1, b"token".to_vec());
        let renewed = || {
            let (cookies, fired) = hyscribe_testkit::hooks::recorded(&[], || {
                renewed_cookies(&reads, &names, None, false)
            });
            let fired: Vec<String> = fired.into_iter().map(|(hook, ..)| hook).collect();
            (cookies, fired.join(" "))
        };
        assert_eq!(renewed(), (Vec::new(), String::new()));
        let user = reads.credentials(UserField::Login, b"admin").unwrap();
        assert_eq!(renewed(), (Vec::new(), String::new()));
        reads.found.borrow_mut()[0].pass = b"the hash before".to_vec();
        let (cookies, fired) = renewed();
        let php = include_str!("../../../hyscribe-auth/tests/golden/user-has-cap.tsv");
        let line = format!("fired\town-password\t{fired}");
        assert!(php.lines().any(|recorded| recorded == line), "{fired}");
        assert_eq!(cookies.len(), 2);
        let value = cookies[1]
            .split(';')
            .next()
            .unwrap()
            .split_once('=')
            .unwrap()
            .1;
        let value = urldecode(value.as_bytes());
        let parsed = parse_auth_cookie(&value).unwrap();
        assert_eq!(parsed.token, b"token");
        let salt = reads.salt("logged_in").unwrap();
        assert!(parsed.is_valid(&user.pass, &salt, reads.now, false));
        assert!(!cookies[0].contains("expires="));
        let far = format!("admin|{}|token|x", reads.now + 3 * DAY);
        let remembered = renewed_cookies(&reads, &names, Some(far.as_bytes()), true);
        assert!(remembered[0].contains("expires=") && remembered[0].contains("secure"));
        let near = format!("admin|{}|token|x", reads.now + 2 * DAY);
        let kept = renewed_cookies(&reads, &names, Some(near.as_bytes()), false);
        assert!(!kept[0].contains("expires="));
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn login_redirect_sees_the_signon_and_cannot_bypass_the_host_check() {
    let dir = tempfile::tempdir().unwrap();
    let site = login_site(Some(dir.path())).await;
    let admin = "http://127.0.0.1:8081/hs-admin/";
    let form = "log=admin&pwd=reference-only-password";
    for (asked, answer, expected) in [
        ("", "/welcome", "/welcome"),
        ("/before", "https://other.test/away", admin),
        ("0", "//other.test/away", admin),
        ("/it's", "/after", "/after"),
    ] {
        let filters = [("login_redirect", Value::String(answer.into()))];
        let recorder = hyscribe_testkit::hooks::Recorder::new(&filters, &[]);
        let mut form = form.to_string();
        if !asked.is_empty() {
            form.push_str(&format!("&redirect_to={asked}"));
        }
        let login = send(&site, "POST", "/hs-login", "", &form);
        let reply = hooks::within(Some(recorder.clone()), login).await;
        assert_eq!(reply.status, StatusCode::FOUND);
        assert_eq!(reply.headers[header::LOCATION], expected);
        let fired = recorder.fired();
        let at = |name: &str| fired.iter().position(|(hook, ..)| hook == name).unwrap();
        let login = at("wp_login");
        let redirect = at("login_redirect");
        assert!(login < redirect);
        let requested = addslashes(asked.as_bytes());
        let to = if asked.is_empty() {
            admin.as_bytes().to_vec()
        } else {
            requested.clone()
        };
        assert_eq!(fired[redirect].1, Value::String(to));
        assert_eq!(
            fired[redirect].2,
            [Value::String(requested), fired[login].2[1].clone()]
        );
    }
    for extra in ["&testcookie=1", "&reauth=1", "&interim-login=1"] {
        let form = format!("{form}{extra}");
        let filters = [("login_redirect", Value::String(b"/ignored".to_vec()))];
        let recorder = hyscribe_testkit::hooks::Recorder::new(&filters, &[]);
        let login = send(&site, "POST", "/hs-login", "", &form);
        let reply = hooks::within(Some(recorder.clone()), login).await;
        assert_eq!(reply.status, StatusCode::OK);
        assert!(!reply.headers.contains_key(header::LOCATION));
        let fired = recorder.fired();
        let mut redirects = fired.iter().filter(|(name, ..)| name == "login_redirect");
        let args = &redirects.next().unwrap().2;
        assert!(redirects.next().is_none());
        let at = |name: &str| fired.iter().position(|(hook, ..)| hook == name).unwrap();
        assert!(at("login_redirect") < at("login_head"));
        if extra == "&interim-login=1" {
            assert!(at("wp_login") < at("login_redirect"));
        }
        if extra == "&testcookie=1" {
            assert!(args[1].get_path(&["errors", "test_cookie"]).is_some());
        } else {
            assert!(matches!(&args[1], Value::Object { class, .. } if class == b"WP_User"));
        }
    }
}

/// A dispatcher keeping the user actions it is given.
#[derive(Default)]
struct Seen(std::sync::Mutex<Vec<(String, Vec<Value>)>>);

impl hyscribe_model::hooks::Dispatch for Seen {
    fn attached(&self, hook: &str) -> bool {
        let logins = ["wp_login", "wp_logout"];
        let cookies = ["set_auth_cookie", "set_logged_in_cookie"];
        logins.contains(&hook) || cookies.contains(&hook)
    }
    fn filter(&self, _hook: &str, value: Value, _args: &[Value]) -> Value {
        value
    }
    fn action(&self, hook: &str, args: &[Value]) {
        let mut seen = self.0.lock().unwrap();
        seen.push((hook.to_string(), args.to_vec()));
    }
}

/// A login gives `set_auth_cookie` and `set_logged_in_cookie` the expiry,
/// the user and the scheme, with an empty cookie and session token, either
/// of which signs in as the user, then `wp_login` the login and the user; a
/// logout gives `wp_logout` the user's ID, which is 0 for a visitor. No
/// cookie, token, hash, key, address or role is in anything they are given.
#[tokio::test(flavor = "multi_thread")]
async fn logging_in_and_out_fire_the_user_actions() {
    let dir = tempfile::tempdir().unwrap();
    let site = login_site(Some(dir.path())).await;
    let seen = Arc::new(Seen::default());
    let reply = hyscribe_model::hooks::within(
        Some(seen.clone() as Arc<_>),
        post_from(&site, "192.0.2.1", "", RIGHT),
    )
    .await;
    assert_eq!(reply.status, StatusCode::FOUND);
    let given = std::mem::take(&mut *seen.0.lock().unwrap());
    let json = |args: &[Value]| {
        let args = args.iter().map(hyscribe_phpser::json_encode);
        let args = args.map(|json| String::from_utf8(json.unwrap()).unwrap());
        args.collect::<Vec<_>>().join(" ")
    };
    let said = given.iter().map(|(hook, args)| (hook.as_str(), json(args)));
    let said: Vec<(&str, String)> = said.collect();
    let Value::Int(expiration) = given[0].1[2] else {
        panic!("{given:?}");
    };
    assert!(expiration > now());
    let registered = r#""user_registered":"2026-10-27 08:08:15""#;
    let user = format!(
        r#"{{"data":{{"ID":"1","user_login":"admin","user_nicename":"admin","user_url":"http:\/\/default-install.test",{registered},"user_status":"0","display_name":"admin"}},"ID":1,"filter":null}}"#
    );
    assert_eq!(
        said,
        [
            (
                "set_auth_cookie",
                format!(r#""" 0 {expiration} 1 "auth" """#)
            ),
            (
                "set_logged_in_cookie",
                format!(r#""" 0 {expiration} 1 "logged_in" """#)
            ),
            ("wp_login", format!(r#""admin" {user}"#)),
        ]
    );
    // The session the login started is the one its logout is told of.
    let cookies = all(&reply.headers, header::SET_COOKIE);
    let cookies: Vec<&str> = cookies
        .iter()
        .map(|cookie| cookie.split(';').next().unwrap())
        .collect();
    for (cookies, id) in [(cookies.join("; "), 1), (String::new(), 0)] {
        let asked = send(&site, "GET", "/hs-login?action=logout", &cookies, "").await;
        let nonce = logout_nonce(&asked.body);
        let uri = format!("/hs-login?action=logout&_wpnonce={nonce}");
        let out = hyscribe_model::hooks::within(
            Some(seen.clone() as Arc<_>),
            send(&site, "GET", &uri, &cookies, ""),
        );
        assert_eq!(out.await.status, StatusCode::FOUND);
        let given = std::mem::take(&mut *seen.0.lock().unwrap());
        assert_eq!(given, [("wp_logout".to_string(), vec![Value::Int(id)])]);
    }
}

/// A password form's hash takes a turn of the client's network and a permit
/// of the site: without either it is turned away with a 503 and sets no
/// cookie, while a form with no password, which hashes nothing, still
/// redirects.
#[tokio::test(flavor = "multi_thread")]
async fn a_password_form_waits_for_its_turn_and_permit() {
    let dir = tempfile::tempdir().unwrap();
    let mut site = Arc::try_unwrap(login_site(Some(dir.path())).await).unwrap();
    let limiter = Arc::get_mut(&mut site.limiter).unwrap();
    limiter.checks = limits::checks::Checks::new(1, hurried);
    let site = Arc::new(site);
    let send_form = |form: &'static str| {
        let site = Arc::clone(&site);
        async move {
            let uri = "/hs-login?action=postpass";
            let request = axum::http::Request::builder()
                .method("POST")
                .uri(uri)
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .extension(crate::Peer("192.0.2.1".parse().unwrap()))
                .body(Body::from(form))
                .unwrap();
            reply(&site, request).await
        }
    };
    let held = site.limiter.checks.start();
    assert!(held.is_some());
    let capped = send_form("post_password=pw&redirect_to=%2F%3Fp%3D1").await;
    assert_eq!(capped.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(capped.headers[header::RETRY_AFTER], "1");
    assert!(capped.body.contains("Please try again in a moment."));
    assert!(
        capped
            .headers
            .get_all(header::SET_COOKIE)
            .iter()
            .all(|c| !c.to_str().unwrap().starts_with("wp-postpass_"))
    );
    let unhashed = send_form("redirect_to=%2F%3Fp%3D1").await;
    assert_eq!(unhashed.status, StatusCode::FOUND);
    drop(held);
    let turn = site.limiter.turn(Some("192.0.2.1".parse().unwrap()));
    assert!(turn.is_some());
    let waiting = send_form("post_password=pw&redirect_to=%2F%3Fp%3D1").await;
    assert_eq!(waiting.status, StatusCode::SERVICE_UNAVAILABLE);
    drop(turn);
    let free = send_form("post_password=pw&redirect_to=%2F%3Fp%3D1").await;
    assert_eq!(free.status, StatusCode::FOUND);
}

/// A PHP page of `reference/login/golden.sh` for a request of the session
/// expiry dialog, under HyScribe's URLs, with the request's nonce.
fn dialog_page(php: &str, ours: &str) -> String {
    // hs-admin's links go without `.php` (ADR 0008).
    let page = hs_login(php).replace("/hs-admin/customize.php", "/hs-admin/customize");
    match ours.contains("\"nonce\":\"") {
        true => page.replace("%nonce:reset-password-for-user%", &nonce(ours)),
        false => page,
    }
}

/// A request of the golden as a URL: PHP's `[]` is percent-encoded.
fn golden_uri(query: &str) -> String {
    let query = query.replace('[', "%5B").replace(']', "%5D");
    format!(
        "/hs-login{}{query}",
        if query.is_empty() { "" } else { "?" }
    )
}

/// The dialog's screens, its success page and its refusals are PHP's: the
/// rows of `reference/login/golden.sh` that name `interim-login`, over the
/// visitor, the session of a user already logged in and a logged in cookie
/// without its session.
#[tokio::test(flavor = "multi_thread")]
async fn the_dialog_s_pages_are_php_s_under_hyscribe_s_urls() {
    let dir = tempfile::tempdir().unwrap();
    let site = login_site(Some(dir.path())).await;
    let test = "hyscribe_test_cookie=WP%20Cookie%20check";
    let logged = send(&site, "POST", "/hs-login", test, RIGHT).await;
    let cookies = all(&logged.headers, header::SET_COOKIE);
    let auth = cookies[1].split(';').next().unwrap();
    let logged_in = cookies[2].split(';').next().unwrap();
    let golden = include_str!("../../../hyscribe-admin/tests/golden/login.tsv");
    let (mut compared, mut successes) = (0, 0);
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let named = f[1].contains("interim-login") || f[2].contains("interim-login");
        if !named || f[4] != "200" {
            continue;
        }
        let cookie = match f[3] {
            "1" => "hyscribe_test_cookie=WP%20Cookie%20check".to_string(),
            // A browser sends the auth cookie to wp-admin only: the logged in
            // cookie alone is what the dialog's frame has.
            "jar" => format!("hyscribe_test_cookie=WP%20Cookie%20check; {logged_in}"),
            "all" => format!("hyscribe_test_cookie=WP%20Cookie%20check; {auth}; {logged_in}"),
            "resetpass" => format!(
                "hyscribe_test_cookie=WP%20Cookie%20check; hyscribe-resetpass-{}=%3A%3A%3Cb%3EAd%20%20min%3Akey",
                md5(b"http://127.0.0.1:8081")
            ),
            _ => String::new(),
        };
        let php = String::from_utf8(unhex(f[5])).unwrap();
        let method = if f[0] == "POST" { "POST" } else { "GET" };
        let reply = send(&site, method, &golden_uri(f[1]), &cookie, f[2]).await;
        assert_eq!(reply.status, StatusCode::OK, "{line}");
        let expected = dialog_page(&php, &reply.body);
        assert!(
            reply.body == expected,
            "{} {} {}{}",
            f[0],
            f[1],
            f[2],
            first_difference(&expected, &reply.body)
        );
        successes += usize::from(reply.body.contains("interim-login-success"));
        compared += 1;
    }
    assert_eq!((compared, successes), (42, 19));
}

/// What a response's cookies are without their values, as the golden of
/// headers masks PHP's: the name with HyScribe's prefix and hash made
/// PHP's, the attributes in order, `SameSite` (HyScribe's addition) left out.
fn cookie_shapes(headers: &HeaderMap) -> Vec<String> {
    all(headers, header::SET_COOKIE)
        .iter()
        .map(|cookie| {
            let mut parts = cookie.split("; ");
            let name = parts.next().unwrap().split('=').next().unwrap();
            let rest: Vec<String> = parts
                .filter(|part| !part.starts_with("SameSite"))
                .map(|part| match part.split_once('=') {
                    Some(("expires", _)) => "expires=%t".to_string(),
                    Some(("Max-Age", _)) => "Max-Age=%n".to_string(),
                    _ => part.to_string(),
                })
                .collect();
            format!("{name}=%v; {}", rest.join("; "))
        })
        .collect()
}

/// The headers of a response other than its cookies, `Content-Length` and the
/// ones every response of the host carries.
fn page_headers(headers: &HeaderMap) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = headers
        .iter()
        .filter(|(name, _)| *name != header::SET_COOKIE && *name != header::CONTENT_LENGTH)
        .map(|(name, value)| (name.to_string(), value.to_str().unwrap().to_string()))
        .collect();
    found.sort();
    found
}

/// The dialog's pages carry the headers of the ordinary login page, the
/// success page too (frames of the same origin only), and the dialog's
/// session is the ordinary form's: its cookies, its session on disk and the
/// auth cookie it gives log in.
#[tokio::test(flavor = "multi_thread")]
async fn the_dialog_sends_the_login_screen_s_headers_and_keeps_its_session() {
    let dir = tempfile::tempdir().unwrap();
    let site = login_site(Some(dir.path())).await;
    let test = "hyscribe_test_cookie=WP%20Cookie%20check";
    let ordinary = send(&site, "GET", "/hs-login", "", "").await;
    let form = send(&site, "GET", "/hs-login?interim-login=1", "", "").await;
    let refused = send(
        &site,
        "POST",
        "/hs-login?interim-login=1",
        test,
        "log=admin&pwd=wrong&testcookie=1",
    )
    .await;
    let signed = format!("{RIGHT}&interim-login=1");
    let success = send(&site, "POST", "/hs-login", test, &signed).await;
    let customizing = send(
        &site,
        "POST",
        "/hs-login?customize-login=1&interim-login=1",
        test,
        RIGHT,
    )
    .await;
    let plain = send(&site, "POST", "/hs-login", test, RIGHT).await;
    for page in [&form, &refused, &success, &customizing] {
        assert_eq!(page.status, StatusCode::OK);
        assert_eq!(page_headers(&page.headers), page_headers(&ordinary.headers));
    }
    let header = |name| ordinary.headers.get(name).unwrap().to_str().unwrap();
    assert_eq!(header(header::X_FRAME_OPTIONS), "SAMEORIGIN");
    assert_eq!(
        header(header::CONTENT_SECURITY_POLICY),
        "frame-ancestors 'self'"
    );
    assert_eq!(
        header(header::REFERRER_POLICY),
        "strict-origin-when-cross-origin"
    );
    assert_eq!(header(header::CONTENT_TYPE), "text/html; charset=UTF-8");
    assert!(header(header::CACHE_CONTROL).contains("no-store"));
    // The same cookies as the ordinary form's, which sends the user on.
    assert_eq!(plain.status, StatusCode::FOUND);
    assert_eq!(
        cookie_shapes(&success.headers),
        cookie_shapes(&plain.headers)
    );
    let cookies = all(&success.headers, header::SET_COOKIE);
    assert_eq!(cookies.len(), 3, "{cookies:?}");
    assert!(cookies.iter().all(|cookie| cookie.contains("; HttpOnly")));
    assert!(success.body.contains("interim-login-success"));
    assert!(!success.body.contains("loginform"));
    assert!(success.headers.get(header::LOCATION).is_none());
    // A session for the user, and the dialog's cookie opens it again.
    assert!(dir.path().join("1").exists());
    let auth = cookies[1].split(';').next().unwrap();
    let again = send(&site, "GET", "/hs-login?redirect_to=%2Fx", auth, "").await;
    assert_eq!(again.status, StatusCode::FOUND);
    // The customizer's message goes to the customizer of this site.
    assert!(customizing.body.contains(
        "url: 'http://127.0.0.1:8081/hs-admin/customize', channel: 'login' }).send('login')"
    ));
    assert!(!success.body.contains("wp.customize.Messenger"));
    // The wp_lang the dialog asks for is kept as PHP keeps it.
    let lang = send(
        &site,
        "GET",
        "/hs-login?interim-login=1&wp_lang=de_DE",
        "",
        "",
    )
    .await;
    let cookies = all(&lang.headers, header::SET_COOKIE);
    assert_eq!(cookies[1], "wp_lang=de_DE; path=/; HttpOnly; SameSite=Lax");
    let lang = send(
        &site,
        "GET",
        "/hs-login?wp_lang=%3Cb%3Ex%3C%2Fb%3E%C3%A9",
        "",
        "",
    )
    .await;
    let cookies = all(&lang.headers, header::SET_COOKIE);
    assert_eq!(
        cookies[1],
        "wp_lang=x%C3%A9; path=/; HttpOnly; SameSite=Lax"
    );
    // And the language of the page is the one it names, or its cookie did.
    let kept = send(&site, "GET", "/hs-login", "wp_lang=fr_FR", "").await;
    assert!(
        kept.body
            .starts_with("<!DOCTYPE html>\n\t<html lang=\"fr-FR\">")
    );
    let kept = send(&site, "GET", "/hs-login?wp_lang=de_DE", "wp_lang=fr_FR", "").await;
    assert!(
        kept.body
            .starts_with("<!DOCTYPE html>\n\t<html lang=\"de-DE\">")
    );
    let lang = send(&site, "GET", "/hs-login?wp_lang%5B%5D=x", "", "").await;
    let cookies = all(&lang.headers, header::SET_COOKIE);
    assert!(
        cookies[1]
            .starts_with("wp_lang=deleted; expires=Thu, 01 Jan 1970 00:00:01 GMT; Max-Age=0;"),
        "{cookies:?}"
    );
}

/// What the dialog's form gets is what the ordinary form's gets: whatever the
/// ordinary form turns away, the dialog turns away, whatever it lets in the
/// dialog lets in, and the dialog's parameters never reach the page.
#[tokio::test(flavor = "multi_thread")]
async fn the_dialog_accepts_nothing_the_ordinary_form_refuses() {
    let dir = tempfile::tempdir().unwrap();
    let site = login_site(Some(dir.path())).await;
    let test = "hyscribe_test_cookie=WP%20Cookie%20check";
    let forms = [
        (
            "log=admin&pwd=reference-only-password&testcookie=1",
            test,
            true,
        ),
        (
            "log=admin%40default-install.test&pwd=reference-only-password",
            "",
            true,
        ),
        ("log=admin&pwd=+reference-only-password+", "", true),
        ("log=admin&pwd=wrong&testcookie=1", test, false),
        ("log=admin&pwd=&testcookie=1", test, false),
        ("log=&pwd=reference-only-password", "", false),
        ("log=nobody&pwd=reference-only-password", "", false),
        ("pwd=reference-only-password", "", false),
        ("log=admin&pwd%5B%5D=reference-only-password", "", false),
        ("log%5B%5D=admin&pwd=reference-only-password", "", false),
        ("log=admin%00&pwd=reference-only-password", "", false),
        // Cookies blocked: the user cannot log in even with the password.
        (
            "log=admin&pwd=reference-only-password&testcookie=1",
            "",
            false,
        ),
    ];
    for (form, cookie, logs_in) in forms {
        let ordinary = send(&site, "POST", "/hs-login", cookie, form).await;
        let dialog = send(&site, "POST", "/hs-login?interim-login=1", cookie, form).await;
        let in_body = send(
            &site,
            "POST",
            "/hs-login",
            cookie,
            &format!("{form}&interim-login=1"),
        )
        .await;
        assert_eq!(ordinary.status == StatusCode::FOUND, logs_in, "{form}");
        for reply in [&dialog, &in_body] {
            let success = reply.body.contains("interim-login-success");
            assert_eq!(success, logs_in, "{form}");
            assert_eq!(reply.status, StatusCode::OK, "{form}");
            let cookies = all(&reply.headers, header::SET_COOKIE).len();
            assert_eq!(cookies, if logs_in { 3 } else { 1 }, "{form}");
        }
    }
    // A guess in the dialog is the same guess: every wrong one counts for the
    // address, and then the right one is answered as a wrong one, in the
    // dialog and in the ordinary form.
    let wrong = format!("{WRONG}&interim-login=1");
    for _ in 0..5 {
        let reply = post_from(&site, "192.0.2.77", "", &wrong).await;
        assert!(reply.body.contains("incorrect"), "{}", reply.body);
    }
    let right = format!("{RIGHT}&interim-login=1");
    for form in [right.as_str(), RIGHT] {
        let limited = post_from(&site, "192.0.2.77", "", form).await;
        assert_eq!(limited.status, StatusCode::OK);
        assert!(!limited.body.contains("interim-login-success"));
        assert!(limited.body.contains("incorrect"));
        assert_eq!(all(&limited.headers, header::SET_COOKIE).len(), 1);
    }
    // A proxy's header counts only from a trusted peer: naming other clients
    // does not spread the dialog's guesses.
    for n in 0..5 {
        let named = format!("203.0.113.{n}");
        post_from(&site, "192.0.2.78", &named, &wrong).await;
    }
    let spread = post_from(&site, "192.0.2.78", "203.0.113.99", &right).await;
    assert!(!spread.body.contains("interim-login-success"));
    // Nothing of a parameter reaches the page as markup.
    let hostile = "interim-login=%3Cscript%3Ealert(1)%3C/script%3E&customize-login=%22%3E%3Cscript%3E\
        &wp_lang=%3Cscript%3E&redirect_to=%22%3E%3Cscript%3Ealert(2)%3C/script%3E&loggedout=%3Cb%3E\
        &action=%3Cscript%3E&reauth=%3Cb%3E";
    for (method, uri, body) in [
        ("GET", format!("/hs-login?{hostile}"), String::new()),
        (
            "POST",
            format!("/hs-login?{hostile}"),
            format!("{RIGHT}&{hostile}"),
        ),
        (
            "POST",
            format!("/hs-login?{hostile}"),
            format!("{WRONG}&{hostile}"),
        ),
    ] {
        let reply = send(&site, method, &uri, test, &body).await;
        let marked = reply
            .body
            .replace("<script>\n", "")
            .replace("<script id=", "");
        assert!(!marked.contains("<script>alert"), "{uri}");
        assert!(!marked.contains("\"><script"), "{uri}");
        assert!(!marked.contains("<b>"), "{uri}");
        for cookie in all(&reply.headers, header::SET_COOKIE) {
            assert!(!cookie.contains('<') && !cookie.contains('"'), "{cookie}");
        }
    }
}

/// In shadow mode nobody logs in, in the dialog either; on an https site the
/// dialog's cookies are secure, as the ordinary form's.
#[tokio::test(flavor = "multi_thread")]
async fn the_dialog_is_read_only_in_shadow_mode_and_secure_on_https() {
    let site = login_site(None).await;
    let form = "log=admin&pwd=reference-only-password&interim-login=1";
    let reply = send(&site, "POST", "/hs-login", "hyscribe_test_cookie=1", form).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(reply.body.contains("This site is read only"));
    assert!(!reply.body.contains("interim-login-success"));
    assert_eq!(all(&reply.headers, header::SET_COOKIE).len(), 1);
    let dir = tempfile::tempdir().unwrap();
    let db = hyscribe_db::Db::connect(&hyscribe_testkit::fixture_database())
        .await
        .unwrap();
    let url = "https://127.0.0.1:8081";
    let site = Site::load(db, Some(url.into()), Some(url.into()))
        .await
        .unwrap();
    let salts = SALTS
        .iter()
        .map(|name| (*name, Secret::new(*name)))
        .collect();
    let site = Arc::new(
        site.with_salts(salts)
            .with_sessions(hyscribe_auth::sessions::Sessions::new(dir.path())),
    );
    let reply = send(&site, "POST", "/hs-login", "", form).await;
    assert!(reply.body.contains("interim-login-success"));
    let cookies = all(&reply.headers, header::SET_COOKIE);
    assert_eq!(cookies.len(), 3);
    assert!(cookies.iter().all(|cookie| cookie.contains("; secure;")));
    assert!(cookies[1].starts_with(&format!("hyscribe_sec_{}=", md5(url.as_bytes()))));
    assert!(reply.body.contains("https://127.0.0.1:8081/hs-admin/"));
}

/// The cookies the login form's page ends are the ones PHP ends, of those
/// HyScribe sets: the reset password cookie, which holds a key, and with
/// `reauth` the login's.
#[tokio::test(flavor = "multi_thread")]
async fn the_login_form_ends_the_cookies_php_ends() {
    let dir = tempfile::tempdir().unwrap();
    let site = login_site(Some(dir.path())).await;
    let hash = md5(b"http://127.0.0.1:8081");
    let test = "hyscribe_test_cookie=WP%20Cookie%20check";
    let ended = |name: &str| {
        let own = name
            .replace("wordpress_", "hyscribe_")
            .replace("wp-resetpass-", "hyscribe-resetpass-");
        own.starts_with("hyscribe") && !own.contains("test_cookie")
    };
    let golden = include_str!("../../../hyscribe-admin/tests/golden/login-headers.tsv");
    let (mut reset, mut login) = (0, 0);
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let form = f[4].starts_with("HTTP/1.1 200") && !f[2].contains("pwd=reference");
        if !form || !["1", "jar", "resetpass"].contains(&f[3]) {
            continue;
        }
        let cookie = match f[3] {
            "resetpass" => format!("{test}; hyscribe-resetpass-{hash}=admin%3Akey"),
            _ => test.to_string(),
        };
        // PHP ends each on every path it may have been set for.
        let mut wanted: Vec<String> = f[4]
            .split(" || ")
            .filter_map(|header| header.strip_prefix("Set-Cookie: "))
            .filter(|cookie| cookie.contains("Max-Age"))
            .map(|cookie| cookie.split('=').next().unwrap())
            .filter(|name| ended(name))
            .map(|name| {
                name.replace("wordpress_", "hyscribe_")
                    .replace("wp-resetpass-", "hyscribe-resetpass-")
            })
            .collect();
        wanted.sort();
        wanted.dedup();
        let reply = send(&site, f[0], &golden_uri(f[1]), &cookie, f[2]).await;
        let sent = all(&reply.headers, header::SET_COOKIE);
        let gone = sent.iter().filter(|cookie| cookie.contains("; Max-Age=0;"));
        let mut found: Vec<String> = gone
            .map(|cookie| cookie.split('=').next().unwrap().to_string())
            .filter(|name| name != "wp_lang")
            .collect();
        found.sort();
        assert_eq!(found, wanted, "{line}");
        reset += usize::from(f[3] == "resetpass");
        login += usize::from(f[1].contains("reauth"));
        if f[3] == "resetpass" {
            let cookie = sent.iter().find(|c| c.contains("resetpass")).unwrap();
            assert!(cookie.starts_with(&format!("hyscribe-resetpass-{hash}=%20; expires=")));
            assert!(cookie.ends_with("; Max-Age=0; path=/hs-login; HttpOnly; SameSite=Lax"));
        }
    }
    assert_eq!((reset, login), (4, 2));
    // A login that succeeds keeps it, as PHP's redirect does.
    let cookie = format!("{test}; hyscribe-resetpass-{hash}=admin%3Akey");
    let reply = send(&site, "POST", "/hs-login", &cookie, RIGHT).await;
    assert_eq!(reply.status, StatusCode::FOUND);
    let php = golden
        .lines()
        .find(|line| line.contains("pwd=reference") && line.contains("\tresetpass\t"));
    let sent = all(&reply.headers, header::SET_COOKIE).concat();
    assert!(!php.unwrap().contains("wp-resetpass") && !sent.contains("resetpass"));
}

/// On a site below a folder the reset password cookie goes to the login
/// screen's own path, and its link back to the same screen.
#[tokio::test(flavor = "multi_thread")]
async fn a_reset_link_stays_in_the_site_s_folder() {
    let mut site = Arc::into_inner(login_site(None).await).unwrap();
    site.urls.retain(|(name, _)| *name != "siteurl");
    let siteurl = b"http://127.0.0.1:8081/blog";
    Arc::make_mut(&mut site.options).insert("siteurl".into(), siteurl.to_vec());
    let (site, hash) = (Arc::new(site), md5(siteurl));
    let uri = "/blog/hs-login?action=rp&key=abc&login=admin";
    let reply = send(&site, "GET", uri, "", "").await;
    assert_eq!(reply.status, StatusCode::FOUND);
    assert_eq!(reply.headers[header::LOCATION], "/blog/hs-login?action=rp");
    let reset = format!("hyscribe-resetpass-{hash}=admin%3Aabc; path=/blog/hs-login; HttpOnly");
    let sent = all(&reply.headers, header::SET_COOKIE);
    assert!(sent.iter().any(|c| c.starts_with(&reset)), "{sent:?}");
    // The form ends it on the same path.
    let cookie = format!("hyscribe-resetpass-{hash}=admin%3Aabc");
    let reply = send(&site, "GET", "/blog/hs-login", &cookie, "").await;
    let sent = all(&reply.headers, header::SET_COOKIE);
    let gone = sent.iter().find(|c| c.contains("resetpass")).unwrap();
    assert!(gone.contains("; Max-Age=0; path=/blog/hs-login;"), "{gone}");
}

/// The headers of the dialog's pages are PHP's, as `reference/login/golden.sh`
/// records them for each request that names `interim-login`: what PHP sends
/// is sent, with `X-Content-Type-Options` added by HyScribe and `SameSite`
/// on its cookies, and the test cookie and the `wp_lang` cookie are PHP's.
#[tokio::test(flavor = "multi_thread")]
async fn the_dialog_s_headers_are_php_s() {
    let dir = tempfile::tempdir().unwrap();
    let site = login_site(Some(dir.path())).await;
    let test = "hyscribe_test_cookie=WP%20Cookie%20check";
    let logged = send(&site, "POST", "/hs-login", test, RIGHT).await;
    let cookies = all(&logged.headers, header::SET_COOKIE);
    let (auth, logged_in) = (
        cookies[1].split(';').next().unwrap(),
        cookies[2].split(';').next().unwrap(),
    );
    let golden = include_str!("../../../hyscribe-admin/tests/golden/login-headers.tsv");
    let mut compared = 0;
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let php: Vec<&str> = f[4].split(" || ").collect();
        if !(f[1].contains("interim-login") || f[2].contains("interim-login"))
            || php[0] != "HTTP/1.1 200 OK"
        {
            continue;
        }
        let cookie = match f[3] {
            "1" => test.to_string(),
            "jar" => format!("{test}; {logged_in}"),
            "all" => format!("{test}; {auth}; {logged_in}"),
            _ => String::new(),
        };
        let reply = send(&site, f[0], &golden_uri(f[1]), &cookie, f[2]).await;
        let lower = |text: &str| text.to_ascii_lowercase().replace("max-age=%n", "max-age=0");
        let mut expected: Vec<String> = php[1..]
            .iter()
            .filter(|header| !header.starts_with("Set-Cookie") && !header.starts_with("Vary"))
            .filter(|header| !header.starts_with("Transfer-Encoding"))
            .map(|header| lower(header).trim_end_matches(';').to_string())
            .collect();
        let mut ours: Vec<String> = reply
            .headers
            .iter()
            .filter(|(name, _)| *name != header::SET_COOKIE && *name != header::CONTENT_LENGTH)
            .filter(|(name, _)| *name != header::X_CONTENT_TYPE_OPTIONS)
            .map(|(name, value)| format!("{name}: {}", value.to_str().unwrap()))
            .map(|header| lower(&header).trim_end_matches(';').to_string())
            .collect();
        expected.sort();
        ours.sort();
        assert_eq!(ours, expected, "{line}");
        // The cookies that are not a session's.
        let kept = |shape: &&str| {
            shape.starts_with("wordpress_test_cookie") || shape.starts_with("wp_lang")
        };
        let wanted: Vec<&str> = php[1..]
            .iter()
            .filter_map(|header| header.strip_prefix("Set-Cookie: "))
            .filter(kept)
            .collect();
        let shapes: Vec<String> = cookie_shapes(&reply.headers)
            .iter()
            .map(|shape| shape.replace("hyscribe_test_cookie", "wordpress_test_cookie"))
            .collect();
        let found: Vec<&str> = shapes.iter().map(String::as_str).filter(kept).collect();
        assert_eq!(found, wanted, "{line}");
        compared += 1;
    }
    assert_eq!(compared, 39);
}
