// SPDX-License-Identifier: AGPL-3.0-or-later

//! These tests read the default install fixture from a live MariaDB:
//! start it with `reference/default-install/db.sh up`.

use axum::body::Body;
use axum::http::StatusCode;
use hyscribe_auth::cookie::parse_auth_cookie;
use hyscribe_auth::sessions::Sessions;
use hyscribe_config::Secret;
use hyscribe_phpser::urldecode;
use hyscribe_testkit::unhex;
use tower::ServiceExt;

use super::*;

mod golden;
mod media_edit;
pub(crate) mod packages;
mod uploads;
pub(crate) mod url_details;
mod writes;
use crate::router;
use crate::tests::oracle_site;

/// The oracle's site, with its keys and salts and sessions in `dir`, under
/// `/%postname%/` permalinks when `pretty`.
async fn site(pretty: bool, dir: &std::path::Path) -> Arc<Site> {
    on(oracle_site().await, pretty, dir)
}

/// The oracle's site over the Theme Test Data fixture's database.
async fn ttd_site(pretty: bool, dir: &std::path::Path) -> Arc<Site> {
    let mut config = crate::tests::fixture_config();
    config.name = "wordpress_ttd".into();
    let db = crate::Db::connect(&config)
        .await
        .expect(hyscribe_testkit::NO_FIXTURE_DATABASE);
    let home = Some("http://127.0.0.1:8081".to_string());
    on(
        Arc::new(Site::load(db, home.clone(), home).await.unwrap()),
        pretty,
        dir,
    )
}

/// `site` with keys and salts, sessions in `dir`, pretty permalinks when
/// `pretty`.
fn on(site: Arc<Site>, pretty: bool, dir: &std::path::Path) -> Arc<Site> {
    let mut site = Arc::into_inner(site).unwrap();
    if pretty {
        Arc::make_mut(&mut site.options)
            .insert("permalink_structure".into(), b"/%postname%/".to_vec());
        site.build_rewriter();
    }
    let salts = [
        "AUTH_KEY",
        "AUTH_SALT",
        "LOGGED_IN_KEY",
        "LOGGED_IN_SALT",
        "NONCE_KEY",
        "NONCE_SALT",
    ];
    let salts = salts
        .iter()
        .map(|name| (*name, Secret::new(*name)))
        .collect();
    Arc::new(site.with_salts(salts).with_sessions(Sessions::new(dir)))
}

async fn send(site: &Arc<Site>, request: axum::http::request::Builder, body: &str) -> Response {
    let request = request.body(Body::from(body.to_string())).unwrap();
    router(Arc::clone(site)).oneshot(request).await.unwrap()
}

async fn body(response: Response) -> String {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// The REST nonce of `user` with the session `token`.
async fn nonce(site: &Arc<Site>, user: u64, token: Vec<u8>) -> String {
    nonce_at(site, user, token, now()).await
}

/// [`nonce`] in the tick of `at`.
async fn nonce_at(site: &Arc<Site>, user: u64, token: Vec<u8>, at: i64) -> String {
    let (site, handle) = (Arc::clone(site), Handle::current());
    tokio::task::spawn_blocking(move || {
        let mut reads = LoginReads::new(&site, handle, at);
        reads.act_as(user, token);
        reads.nonce("wp_rest")
    })
    .await
    .unwrap()
}

/// The REST nonces a response may carry for the user `user` logged in with
/// the `cookie` header (a visitor with none), who sent `sent`: it, and the
/// next tick's, which a response sends once that tick begins while the one
/// sent still verifies.
pub(crate) async fn sent_nonces(
    site: &Arc<Site>,
    user: u64,
    cookie: &str,
    sent: &str,
) -> Vec<String> {
    let token = match cookie
        .split("; ")
        .find(|cookie| cookie.starts_with("hyscribe_logged_in_"))
    {
        Some(auth) => parse_auth_cookie(&urldecode(auth.split_once('=').unwrap().1.as_bytes()))
            .unwrap()
            .token
            .to_vec(),
        None => Vec::new(),
    };
    let at = now();
    let mut nonces = vec![sent.to_string()];
    for at in [at, at + 43_200] {
        nonces.push(nonce_at(site, user, token.clone(), at).await);
    }
    nonces.dedup();
    nonces
}

/// `text` with each of `nonces` as `%nonce%`.
pub(crate) fn unnonced(text: &str, nonces: &[String]) -> String {
    nonces.iter().fold(text.to_string(), |text, nonce| {
        text.replace(nonce.as_str(), "%nonce%")
    })
}

/// The administrator's logged in cookie, from logging in at `/hs-login`,
/// and their REST nonce.
async fn log_in(site: &Arc<Site>) -> (String, String) {
    log_in_as(site, "admin", 1).await
}

/// [`log_in`] as the user `id`, whose login is `login`.
async fn log_in_as(site: &Arc<Site>, login: &str, id: u64) -> (String, String) {
    let request = axum::http::Request::builder()
        .method("POST")
        .uri("/hs-login")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    let form = format!("log={login}&pwd=reference-only-password");
    let response = send(site, request, &form).await;
    let cookie = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|cookie| {
            cookie
                .to_str()
                .unwrap()
                .split(';')
                .next()
                .unwrap()
                .to_string()
        })
        .find(|cookie| cookie.starts_with("hyscribe_logged_in_"))
        .unwrap();
    let value = urldecode(cookie.split_once('=').unwrap().1.as_bytes());
    let token = parse_auth_cookie(&value).unwrap().token.to_vec();
    (cookie, nonce(site, id, token).await)
}

/// The headers the golden keeps, sorted, `nonces` masked; no header holds
/// a control byte.
fn kept(headers: &HeaderMap, nonces: &[String]) -> Vec<String> {
    let control = |value: &HeaderValue| value.as_bytes().iter().any(|&b| b < 0x20 || b == 0x7f);
    assert!(!headers.values().any(control));
    let kept = |name: &str| {
        [
            "content-type",
            "x-robots-tag",
            "link",
            "location",
            "allow",
            "vary",
            "expires",
            "cache-control",
        ]
        .contains(&name)
            || name.starts_with("access-control-")
            || name.starts_with("x-wp-")
    };
    let mut headers: Vec<String> = headers
        .iter()
        .filter(|(name, _)| kept(name.as_str()))
        .map(|(name, value)| unnonced(&format!("{name}: {}", value.to_str().unwrap()), nonces))
        .collect();
    headers.sort();
    headers
}

/// The theme footer's credit, which names HyScribe, as JSON.
const CREDIT: [&str; 2] = [
    "Designed with <a href=\\\"https:\\/\\/wordpress.org\\\" rel=\\\"nofollow\\\">WordPress<\\/a>",
    "Designed with <a href=\\\"https:\\/\\/github.com\\/hyscaler\\/HyScribe\\\" rel=\\\"nofollow\\\">HyScribe<\\/a>",
];

/// The PHP oracle's answers to a visitor and the administrator, served
/// over HTTP; routes not ported answer 501.
#[tokio::test(flavor = "multi_thread")]
async fn answers_match_php() {
    let dir = tempfile::tempdir().unwrap();
    let sites = (site(false, dir.path()).await, site(true, dir.path()).await);
    let golden = include_str!("../../../hyscribe-rest/tests/golden/rest.tsv");
    assert_eq!(replay(&sites, golden, false).await, (2 * 72, 2));
    let golden = include_str!("../../../hyscribe-rest/tests/golden/content.tsv");
    assert_eq!(replay(&sites, golden, false).await, (2 * 93 + 6, 0));
    let golden = include_str!("../../../hyscribe-rest/tests/golden/templates.tsv");
    assert_eq!(replay(&sites, golden, false).await, (2 * 85, 0));
    let golden = fixture_users(include_str!(
        "../../../hyscribe-rest/tests/golden/embed.tsv"
    ));
    assert_eq!(replay(&sites, &golden, false).await, (64, 0));
    let golden = include_str!("../../../hyscribe-rest/tests/golden/search.tsv");
    assert_eq!(replay(&sites, golden, false).await, (2 * 63, 2));
    let golden = include_str!("../../../hyscribe-rest/tests/golden/namespaces.tsv");
    assert_eq!(replay(&sites, golden, false).await, (2 * 33, 2));
    let golden = include_str!("../../../hyscribe-rest/tests/golden/widgets-default.tsv");
    // PHP's 401 to the visitor; the administrator's four would store.
    assert_eq!(replay(&sites, golden, false).await, (2 * 2 + 4, 4));
}

/// The API signs with the site's `wp_hash()` and draws an embed's secret
/// as the embed page does.
#[tokio::test(flavor = "multi_thread")]
async fn the_api_signs_and_draws_as_the_site_does() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(false, dir.path()).await;
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let rest = Rest {
            reads: LoginReads::new(&site, handle, now()),
            site: &site,
            user: 0,
            caps: OnceCell::new(),
            plugins: None,
        };
        let signed = RenderSite::wp_hash(&rest.reads.reads, b"x");
        assert!(signed.is_some());
        assert_eq!(hyscribe_rest::Site::wp_hash(&rest, b"x"), signed);
        let secret = hyscribe_rest::Site::embed_secret(&rest);
        assert!(secret.len() == 10 && secret.bytes().all(|b| b.is_ascii_alphanumeric()));
    })
    .await
    .unwrap();
}

/// The API reads the size of an uploads file as `wp_filesize()` does: its
/// size, and none for a file that is not there, a name outside the uploads
/// or a site without them.
#[tokio::test(flavor = "multi_thread")]
async fn the_api_reads_file_sizes_from_the_uploads() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("uploads/2026/07")).unwrap();
    std::fs::write(dir.path().join("uploads/2026/07/a.png"), b"12345").unwrap();
    let uploads = crate::uploads::Uploads::new(
        dir.path().join("uploads"),
        1 << 20,
        hyscribe_config::ImageLimits::default(),
    );
    let bare = site(false, dir.path()).await;
    let mut with = Arc::into_inner(site(false, dir.path()).await).unwrap();
    with = with.with_uploads(uploads);
    let with = Arc::new(with);
    let handle = Handle::current();
    let sizes = tokio::task::spawn_blocking(move || {
        let size = |site: &Arc<Site>, file: &str| {
            let rest = Rest {
                reads: LoginReads::new(site, handle.clone(), now()),
                site,
                user: 0,
                caps: OnceCell::new(),
                plugins: None,
            };
            hyscribe_rest::Site::file_size(&rest, file)
        };
        [
            size(&with, "2026/07/a.png"),
            size(&with, "2026/07/none.png"),
            size(&with, "/etc/passwd"),
            size(&bare, "2026/07/a.png"),
        ]
    })
    .await
    .unwrap();
    assert_eq!(sizes, [Some(5), None, None, None]);
}

/// A visitor has the capability `exist`, as `WP_User::has_cap()` gives
/// everyone, and no other.
#[tokio::test(flavor = "multi_thread")]
async fn a_visitor_exists_and_can_do_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(false, dir.path()).await;
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let rest = Rest {
            reads: LoginReads::new(&site, handle, now()),
            site: &site,
            user: 0,
            caps: OnceCell::new(),
            plugins: None,
        };
        assert!(hyscribe_rest::Site::can(&rest, 0, "exist", &[]));
        for cap in ["read", "edit_posts", "do_not_allow", "Exist"] {
            assert!(!hyscribe_rest::Site::can(&rest, 0, cap, &[]), "{cap}");
        }
    })
    .await
    .unwrap();
}

/// With `REST_PUBLIC_USERS=off`, a visitor sees no user as having
/// published posts.
#[tokio::test(flavor = "multi_thread")]
async fn public_users_off_match_php() {
    let dir = tempfile::tempdir().unwrap();
    let off = |site: Arc<Site>| Arc::new(Arc::into_inner(site).unwrap().with_public_users(false));
    let sites = (
        off(site(false, dir.path()).await),
        off(site(true, dir.path()).await),
    );
    let golden = fixture_users(include_str!(
        "../../../hyscribe-rest/tests/golden/people-off.tsv"
    ));
    assert_eq!(replay(&sites, &golden, false).await, (14, 0));
}

/// With `EMPTY_TRASH_DAYS=0`, deletes must be forced.
#[tokio::test(flavor = "multi_thread")]
async fn trash_off_matches_php() {
    let dir = tempfile::tempdir().unwrap();
    let constants = hyscribe_config::Constants {
        empty_trash_days: 0,
        ..hyscribe_config::Constants::default()
    };
    let off = |site: Arc<Site>| Arc::new(Arc::into_inner(site).unwrap().with_constants(constants));
    let sites = (
        off(site(false, dir.path()).await),
        off(site(true, dir.path()).await),
    );
    let golden = include_str!("../../../hyscribe-rest/tests/golden/trash-off.tsv");
    assert_eq!(replay(&sites, golden, false).await, (2 * 7, 0));
}

/// The content routes over the Theme Test Data fixture, by hash.
#[tokio::test(flavor = "multi_thread")]
async fn content_matches_php() {
    let dir = tempfile::tempdir().unwrap();
    let sites = (
        ttd_site(false, dir.path()).await,
        ttd_site(true, dir.path()).await,
    );
    let golden = include_str!("../../../hyscribe-rest/tests/golden/content-ttd.tsv");
    assert_eq!(replay(&sites, golden, true).await, (2 * 93 + 6, 0));
    let golden = fixture_users(include_str!(
        "../../../hyscribe-rest/tests/golden/embed-ttd.tsv"
    ));
    assert_eq!(replay(&sites, &golden, true).await, (74, 0));
    let golden = include_str!("../../../hyscribe-rest/tests/golden/search-ttd.tsv");
    assert_eq!(replay(&sites, golden, true).await, (2 * 63, 2));
}

/// `golden` but for the requests of the users `reference/rest/users.sql`
/// adds, which the fixtures leave out.
fn fixture_users(golden: &str) -> String {
    let lines = golden.lines().filter(|line| {
        let target = String::from_utf8(unhex(line.split('\t').nth(2).unwrap())).unwrap();
        let users = target.contains("/wp/v2/users");
        let own = target.contains("/users/1&") || target.ends_with("/users/1");
        let fixture = ["include=1", "slug=admin", "exclude=701,702,703,704"];
        let listed = target.split('&').any(|arg| fixture.contains(&arg));
        !users || own || listed || target.contains("/users/me")
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// The comments and users routes over both fixtures, but for the users
/// `reference/rest/users.sql` adds.
#[tokio::test(flavor = "multi_thread")]
async fn people_match_php() {
    let dir = tempfile::tempdir().unwrap();
    let sites = (site(false, dir.path()).await, site(true, dir.path()).await);
    let golden = fixture_users(include_str!(
        "../../../hyscribe-rest/tests/golden/people.tsv"
    ));
    // Three visitor comment searches of each golden are left to
    // `hyscribe_rest`'s replay, which checks their deliberate difference.
    assert_eq!(replay(&sites, &golden, false).await, (229, 0));
    let sites = (
        ttd_site(false, dir.path()).await,
        ttd_site(true, dir.path()).await,
    );
    let golden = fixture_users(include_str!(
        "../../../hyscribe-rest/tests/golden/people-ttd.tsv"
    ));
    assert_eq!(replay(&sites, &golden, true).await, (243, 0));
}

/// The media, revisions and autosaves routes over both fixtures, but for
/// what `reference/rest/media.sql` adds, which the fixtures leave out.
#[tokio::test(flavor = "multi_thread")]
async fn media_match_php() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = |golden: &str, kept: &[&str]| {
        let lines = golden.lines().filter(|line| {
            let target = String::from_utf8(unhex(line.split('\t').nth(2).unwrap())).unwrap();
            let route = target
                .split(['&', '?'])
                .nth(usize::from(target.starts_with("/?")));
            route.is_some_and(|route| kept.iter().any(|kept| route.ends_with(kept)))
        });
        lines.collect::<Vec<_>>().join("\n")
    };
    let sites = (site(false, dir.path()).await, site(true, dir.path()).await);
    let golden = include_str!("../../../hyscribe-rest/tests/golden/media.tsv");
    let kept = [
        "/media/1",
        "/media/99999",
        "/posts/2/revisions",
        "/posts/99999/revisions",
        "/posts/0/revisions/9111",
        "/posts/2/autosaves",
        "/posts/2/autosaves/1",
        "/pages/3/revisions",
        "/pages/3/autosaves",
        "/pages/3/autosaves/1",
        "/posts/0/autosaves",
    ];
    assert_eq!(
        replay(&sites, &fixture(golden, &kept), false).await,
        (22, 0)
    );
    let sites = (
        ttd_site(false, dir.path()).await,
        ttd_site(true, dir.path()).await,
    );
    let golden = include_str!("../../../hyscribe-rest/tests/golden/media-ttd.tsv");
    let kept = ["/611", "/821", "/1029", "/1690", "/1692", "/1023"];
    assert_eq!(replay(&sites, &fixture(golden, &kept), true).await, (16, 0));
}

/// Whether `ours` is the index `php` is but for the routes not served: its
/// `routes` are some of PHP's, in order, and nothing else differs.
pub(crate) fn listed_like(php: &str, ours: &str) -> bool {
    use hyscribe_phpser::{Key, Value, json_decode};
    let (Some(Value::Array(mut php)), Some(Value::Array(ours))) =
        (json_decode(php.as_bytes()), json_decode(ours.as_bytes()))
    else {
        return false;
    };
    let routes = Key::String(b"routes".to_vec());
    let listed = ours.iter().find(|(key, _)| *key == routes);
    for (key, value) in &mut php {
        if let (true, Value::Array(all), Some((_, Value::Array(served)))) =
            (*key == routes, &mut *value, listed)
        {
            all.retain(|(route, _)| served.iter().any(|(known, _)| known == route));
        }
    }
    php == ours
}

/// `golden`'s requests of a visitor and the administrator served on the
/// plain and pretty `sites`, bodies compared by SHA-256 when `hashed`: how
/// many matched and how many answered 501.
async fn replay(sites: &(Arc<Site>, Arc<Site>), golden: &str, hashed: bool) -> (usize, usize) {
    use sha2::Digest;
    let (plain, pretty) = sites;
    let (cookie, nonce) = log_in(plain).await;
    let visitor = self::nonce(plain, 0, Vec::new()).await;
    let masks = (
        sent_nonces(plain, 0, "", &visitor).await,
        sent_nonces(plain, 1, &cookie, &nonce).await,
    );
    let (mut served, mut unported) = (0, 0);
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let text = |i: usize| String::from_utf8(unhex(fields[i])).unwrap();
        let (who, method, target, flags) = (fields[0], fields[1], text(2), fields[3]);
        // A visitor's comment search, which matches less than PHP's, is
        // checked by `hyscribe_rest`'s own replay (`RestCase::kept_private`).
        let held_back = hyscribe_testkit::rest_cases(line)
            .iter()
            .any(|case| case.kept_private());
        if who != "visitor" && who != "administrator" || held_back {
            continue;
        }
        let flag = |name: &str| flags.split(',').any(|flag| flag == name);
        let site = if flag("pretty") { pretty } else { plain };
        let (nonce, masks) = match who {
            "visitor" => (&visitor, &masks.0),
            _ => (&nonce, &masks.1),
        };
        let mut request = axum::http::Request::builder()
            .method(method)
            .uri(target.replace("%nonce%", nonce).replace("[]", "%5B%5D"))
            .header(header::HOST, "127.0.0.1:8081");
        if who == "administrator" {
            request = request.header(header::COOKIE, &cookie);
            if !flag("nononce") {
                request = request.header("x-wp-nonce", nonce);
            }
        }
        for (name, value, set) in [
            ("origin", "http://example.test", flag("origin")),
            ("origin", "null", flag("originnull")),
            ("x-http-method-override", "DELETE", flag("override")),
        ] {
            if set {
                request = request.header(name, value);
            }
        }
        let response = send(site, request, "").await;
        let what = format!("{who} {method} {target} {flags}");
        // PHP answers 501 too where a type does not support the Trash.
        if response.status() == StatusCode::NOT_IMPLEMENTED && fields[4] != "501" {
            assert!(
                !String::from_utf8(unhex(fields[6]))
                    .unwrap()
                    .contains("rest_no_route"),
                "{what}"
            );
            unported += 1;
            continue;
        }
        assert_eq!(response.status().as_u16().to_string(), fields[4], "{what}");
        let mut php: Vec<String> = text(5).lines().map(String::from).collect();
        php.sort();
        assert_eq!(kept(response.headers(), masks), php, "{what}");
        let mut ours = unnonced(&body(response).await, masks);
        if hashed || flag("hash") {
            let digest = sha2::Sha256::digest(ours.as_bytes());
            ours = digest.iter().map(|b| format!("{b:02x}")).collect();
        }
        let php = text(6).replace(CREDIT[0], CREDIT[1]);
        assert!(ours == php || listed_like(&php, &ours), "{what}");
        served += 1;
    }
    (served, unported)
}

/// A response in the tick after the login's sends that tick's nonce, which
/// the replays mask as they mask the one sent.
#[tokio::test(flavor = "multi_thread")]
async fn a_nonce_sent_back_in_the_next_tick_is_masked() {
    use crate::tests::PINNED_NOW;
    let dir = tempfile::tempdir().unwrap();
    let plain = site(false, dir.path()).await;
    let at = now();
    let (cookie, nonce) = PINNED_NOW.scope(at, log_in(&plain)).await;
    let masks = PINNED_NOW
        .scope(at, sent_nonces(&plain, 1, &cookie, &nonce))
        .await;
    let request = axum::http::Request::builder()
        .uri("/?rest_route=/wp/v2/users/me")
        .header(header::HOST, "127.0.0.1:8081")
        .header(header::COOKIE, &cookie)
        .header("x-wp-nonce", &nonce);
    let response = PINNED_NOW
        .scope(at + 43_200, send(&plain, request, ""))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let sent = response.headers().get("x-wp-nonce").unwrap();
    assert_ne!(sent.to_str().unwrap(), nonce);
    let kept = kept(response.headers(), &masks);
    assert!(
        kept.contains(&"x-wp-nonce: %nonce%".to_string()),
        "{kept:?}"
    );
}

/// What WordPress serves as a page stays a page, and a `rest_route` that is
/// not a string is not ported.
#[tokio::test(flavor = "multi_thread")]
async fn only_rest_routes_reach_the_api() {
    let dir = tempfile::tempdir().unwrap();
    let plain = site(false, dir.path()).await;
    let get = |uri: &str| axum::http::Request::builder().uri(uri.to_string());
    let response = send(&plain, get("/?rest_route%5B%5D=/x"), "").await;
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    // Plain permalinks have no `/wp-json/` rule.
    for page in ["/?rest_route=", "/?rest_route=0", "/wp-json/"] {
        let response = send(&plain, get(page), "").await;
        assert_eq!(response.status(), StatusCode::OK, "{page}");
        assert!(
            body(response).await.starts_with("<!DOCTYPE html>"),
            "{page}"
        );
    }
    let put = axum::http::Request::builder().method("PUT").uri("/");
    assert_eq!(
        send(&plain, put, "").await.status(),
        StatusCode::METHOD_NOT_ALLOWED
    );
    // A form's nonce is checked before the query's.
    let visitor = nonce(&plain, 0, Vec::new()).await;
    let post = |uri: String| {
        axum::http::Request::builder()
            .method("POST")
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
    };
    let uri = format!("/?rest_route=/wp/v2/types/post&_wpnonce={visitor}");
    let response = send(&plain, post(uri.clone()), "").await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let response = send(&plain, post(uri), "_wpnonce=abc").await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    // A cookie that does not validate is a visitor's.
    let name = Names::new(&plain).logged_in();
    let stranger = get("/?rest_route=/wp/v2/types&context=edit")
        .header(header::COOKIE, format!("{name}=admin%7C1%7Ct%7Ch"))
        .header("x-wp-nonce", "x");
    assert_eq!(
        send(&plain, stranger, "").await.status(),
        StatusCode::FORBIDDEN
    );
}

/// A control byte in a parameter's name reaches a collection's `Link`
/// header, whose whitespace `send_header()` collapses (search.tsv). One of
/// the others, which Apache answers 500 for, leaves that header out: the
/// status, the other headers and the body are those of the plain request.
#[tokio::test(flavor = "multi_thread")]
async fn a_header_http_cannot_carry_is_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let plain = site(false, dir.path()).await;
    let search = "/?rest_route=/wp/v2/search&per_page=1";
    let get = |uri: String| axum::http::Request::builder().uri(uri);
    let link = |response: &Response| response.headers().get(header::LINK).cloned();
    let normal = send(&plain, get(format!("{search}&v=1")), "").await;
    let next = "<http://127.0.0.1:8081/index.php?rest_route=%2Fwp%2Fv2%2Fsearch&per_page=1&v=1&page=2>; rel=\"next\"";
    assert_eq!(link(&normal).unwrap(), next);
    let normal = (kept(normal.headers(), &[]), body(normal).await);
    let others = (1..0x20).filter(|b| !(9..=13).contains(b)).chain([0x7f]);
    for byte in others {
        for query in [format!("&a%{byte:02X}=1"), format!("&v%5B%{byte:02X}%5D=1")] {
            let response = send(&plain, get(format!("{search}{query}")), "").await;
            assert_eq!(response.status(), StatusCode::OK, "{query}");
            assert_eq!(link(&response), None, "{query}");
            let headers = kept(response.headers(), &[]);
            let without: Vec<_> = normal
                .0
                .iter()
                .filter(|h| !h.starts_with("link:"))
                .collect();
            assert_eq!(headers.iter().collect::<Vec<_>>(), without, "{query}");
            assert_eq!(body(response).await, normal.1, "{query}");
        }
    }
}

/// A database failure reading the cookie's user shows the error page.
#[tokio::test(flavor = "multi_thread")]
async fn database_errors_show_the_error_page() {
    let dir = tempfile::tempdir().unwrap();
    let plain = site(false, dir.path()).await;
    let (cookie, _) = log_in(&plain).await;
    let mut broken = Arc::into_inner(plain).unwrap();
    let mut config = crate::tests::fixture_config();
    config.prefix = hyscribe_config::Prefix::new("missing_").unwrap();
    broken.db = hyscribe_db::Db::connect(&config).await.unwrap();
    let request = axum::http::Request::builder()
        .uri("/?rest_route=/wp/v2/types")
        .header(header::COOKIE, cookie);
    let response = send(&Arc::new(broken), request, "").await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
}

/// Whether a user has posts, which the users route asks of those who may
/// not list users, and users by slug are read from the database.
#[tokio::test(flavor = "multi_thread")]
async fn authors_posts_are_read() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(false, dir.path()).await;
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let rest = Rest {
            reads: LoginReads::new(&site, handle, now()),
            site: &site,
            user: 0,
            caps: OnceCell::new(),
            plugins: None,
        };
        let types = [("post".to_string(), false)];
        assert!(hyscribe_rest::Site::has_posts(&rest, 1, &types));
        assert!(!hyscribe_rest::Site::has_posts(&rest, 2, &types));
        // `FIELD()` of no slugs, as PHP writes it, orders nothing.
        let slugs = UserQuery {
            order: (hyscribe_model::UserOrder::Nicenames, false),
            ..UserQuery::default()
        };
        let users = hyscribe_rest::Site::users(&rest, &slugs);
        assert_eq!(users.iter().map(|user| user.id).collect::<Vec<_>>(), [1]);
    })
    .await
    .unwrap();
}

/// The reads a site's own templates and global styles posts need, which
/// the default install has none of, over `reference/default-install/terms.sql`.
#[tokio::test(flavor = "multi_thread")]
async fn posts_are_read_for_the_routes() {
    let mut config = crate::tests::fixture_config();
    config.name = "wordpress_terms".into();
    let db = crate::Db::connect(&config)
        .await
        .expect(hyscribe_testkit::NO_FIXTURE_DATABASE);
    let home = Some("http://127.0.0.1:8081".to_string());
    let plain = Site::load(db, home.clone(), home).await.unwrap();
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let mut reads = LoginReads::new(&plain, handle, now());
        reads.act_as(1, Vec::new());
        let rest = Rest {
            reads,
            site: &plain,
            user: 1,
            caps: OnceCell::new(),
            plugins: None,
        };
        let site: &dyn hyscribe_rest::Site = &rest;
        assert_eq!(site.revisions(1), [105, 104]);
        assert_eq!(site.nonce("wp_rest"), site.create_nonce());
        let blocks = site.posts_of_type("wp_block");
        assert_eq!(blocks.iter().map(|post| post.id).collect::<Vec<_>>(), [102]);
        assert_eq!(site.post_terms(1, "category")[0].name, b"Uncategorized");
        assert_eq!(site.post_meta(2, "_wp_page_template").unwrap(), b"default");
        assert_eq!(site.user(1).unwrap().display_name, b"admin");
        assert!(rest.reads.reads.finish().is_ok());
    })
    .await
    .unwrap();
}

/// A write's body is read as a form, JSON or a multipart form, as PHP
/// reads it into `$_POST`.
#[tokio::test(flavor = "multi_thread")]
async fn write_bodies_are_read() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(false, dir.path()).await;
    let post = |kind: &'static str| {
        axum::http::Request::builder()
            .method("POST")
            .uri("/?rest_route=/wp/v2/posts/1")
            .header(header::CONTENT_TYPE, kind)
    };
    let form = "application/x-www-form-urlencoded";
    let response = send(&site, post(form), "").await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let response = send(&site, post(form), "_wpnonce=x").await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let response = send(&site, post(form), "title=x").await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let response = send(&site, post("application/json"), "{}").await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let multipart = "multipart/form-data; boundary=x";
    let titled = "--x\r\nContent-Disposition: form-data; name=\"title\"\r\n\r\nx\r\n--x--";
    for body in ["--x--", titled] {
        let response = send(&site, post(multipart), body).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
}

/// A form's fields reach a route that takes no upload, a file reaches the one
/// that takes it, and a GET has no form, as `$_POST` and `$_FILES` have it.
#[tokio::test(flavor = "multi_thread")]
async fn forms_and_files_reach_the_routes_that_read_them() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(false, dir.path()).await;
    let request = |method: &str, route: &str, kind: &'static str| {
        axum::http::Request::builder()
            .method(method)
            .uri(format!("/?rest_route=/wp/v2/{route}"))
            .header(header::CONTENT_TYPE, kind)
    };
    let multipart = "multipart/form-data; boundary=x";
    let part = |name: &str| {
        format!("--x\r\nContent-Disposition: form-data; name={name}\r\n\r\nx\r\n--x--")
    };
    let nonce = part("_wpnonce");
    let response = send(&site, request("POST", "posts/1", multipart), &nonce).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let file = part("file; filename=a.jpg");
    let response = send(&site, request("POST", "media", multipart), &file).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let form = "application/x-www-form-urlencoded";
    let response = send(&site, request("GET", "posts", form), "_wpnonce=x").await;
    assert_eq!(response.status(), StatusCode::OK);
}

/// The block editor's preloads for a post and a page as the administrator
/// on the default install, which has no global styles post for the active
/// theme to link: each is answered.
#[tokio::test(flavor = "multi_thread")]
async fn the_editor_s_preloads_are_answered() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(false, dir.path()).await;
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let mut reads = LoginReads::new(&site, handle, now());
        reads.act_as(1, Vec::new());
        let rest = Rest {
            reads,
            site: &site,
            user: 1,
            caps: OnceCell::new(),
            plugins: None,
        };
        for (id, kind) in [(1, "post"), (2, "page")] {
            let post = Post {
                id,
                author: 1,
                post_type: kind.into(),
                ..Post::default()
            };
            let paths =
                hyscribe_admin::editor::page::preload_paths(&post, 0, true, "twentytwentyfive");
            let missing: Vec<&str> = paths
                .iter()
                .filter(|(method, path)| {
                    preload(
                        &rest,
                        (1, b"127.0.0.1:8081", now()),
                        method,
                        path.as_bytes(),
                    ) == Preloaded::NotPorted
                })
                .map(|(_, path)| path.as_str())
                .collect();
            // The active theme links the global styles post the view writes.
            assert_eq!(missing, ["/wp/v2/themes?context=edit&status=active"]);
        }
        // Another answer is left out of the memo; an embedded one is kept.
        let paths = [
            ("GET", "/wp/v2/posts/999".to_string()),
            ("GET", "/wp/v2/types".to_string()),
        ];
        let unported = [("GET", "/wp/v2/plugins".to_string())];
        assert_eq!(
            preloads(&rest.reads, (1, "127.0.0.1:8081"), &unported),
            None
        );
        let memo = preloads(&rest.reads, (1, "127.0.0.1:8081"), &paths).unwrap();
        let keys: Vec<Vec<u8>> = memo
            .as_array()
            .unwrap()
            .iter()
            .map(|(k, _)| k.to_php_string())
            .collect();
        assert_eq!(keys, [b"/wp/v2/types".to_vec()]);
        assert_eq!(
            preload(
                &rest,
                (1, b"127.0.0.1:8081", now()),
                "GET",
                b"/wp/v2/posts/999"
            ),
            Preloaded::Left
        );
        let embedded = preload(
            &rest,
            (1, b"127.0.0.1:8081", now()),
            "GET",
            b"/wp/v2/posts/1?_embed=author",
        );
        assert!(
            matches!(embedded, Preloaded::Kept(data, _) if data.get_str("_embedded").is_some())
        );
        // The query reaches the request: `_fields` keeps the ID alone.
        let fields = preload(
            &rest,
            (1, b"127.0.0.1:8081", now()),
            "GET",
            b"/wp/v2/posts/1?_fields=id",
        );
        assert!(
            matches!(fields, Preloaded::Kept(data, _) if data.get_str("id").is_some() && data.get_str("title").is_none())
        );
    })
    .await
    .unwrap();
}

/// Every callback given a batch's request, a route's own or an argument's,
/// reads the headers of the manifest and no other; an argument's value keeps
/// its keys.
#[test]
fn callbacks_read_the_headers_of_the_manifest_only() {
    use hyscribe_phpser::{Key, Value};
    let text = |text: &str| Value::String(text.into());
    let array = |entries: &[(&str, Value)]| {
        let entries = entries.iter().cloned();
        Value::Array(
            entries
                .map(|(key, value)| (Key::String(key.into()), value))
                .collect(),
        )
    };
    let nonce = ("nonce", text("n"));
    let request = |headers: &[(&str, Value)]| {
        array(&[("headers", array(headers)), ("route", text("/ext/v1/x"))])
    };
    let sent = request(&[nonce.clone(), ("cookie", text("c"))]);
    let read = request(&[nonce]);
    let cut = |args: &[Value]| with_read_headers(args, &|name| name == "nonce");
    let cut_sent = cut(std::slice::from_ref(&sent));
    assert_eq!(cut_sent.as_slice(), std::slice::from_ref(&read));
    let given = [sent.clone(), sent.clone(), text("name")];
    assert_eq!(cut(&given), [sent, read, text("name")]);
    assert_eq!(cut(&[]), []);
}
