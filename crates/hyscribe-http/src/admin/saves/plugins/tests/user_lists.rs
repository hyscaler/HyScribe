// SPDX-License-Identifier: AGPL-3.0-or-later

//! The users an extension lists beyond those the site shows its visitors
//! (`[users] queries`): as PHP's `WP_User_Query` answers
//! (`reference/user-query/golden.sh`), and only for a person who may list
//! users, whose answer no shared cache keeps.

use std::sync::Arc;

use axum::http::header;
use hyscribe_config::{Database, Mode, PageCache};
use hyscribe_phpser::json_decode;

use super::headers::{NOCACHE, asked_with, hooks};
use super::*;
use crate::Site;
use crate::admin::tests::{SAVES, nonce_of, page_of, session_nonce};
use crate::tests::private_views;

/// The test extension's manifest with `[database] personal` too, and the
/// most time its limits allow: 103 queries in a row on a busy machine
/// otherwise run past the default.
fn personal() -> String {
    format!("{MANIFEST}personal = true\n\n[limits]\ncall_ms = 500\nrequest_ms = 2000\n")
}

/// The scratch database with the shop's users of the golden and `more`, and
/// the test extension active with `manifest`: the site, user 1's cookies,
/// the plugins folder and the database.
async fn shop(
    dir: &Path,
    manifest: &str,
    more: &str,
) -> (Arc<Site>, String, tempfile::TempDir, Database) {
    let content = include_str!("../../../../../../../reference/user-query/content.sql");
    let config = crate::extensions::tests::content_reads(content).await;
    if !more.is_empty() {
        raw_sql(&config, more).await;
    }
    hyscribe_db::cache::flush(&config);
    let writer = Writer::open(&config, Mode::Primary).await.unwrap();
    let (site, cookies, plugins) =
        served_with(hyscribe_testkit::saves::name(), writer, dir, manifest).await;
    assert_eq!(act(&site, &cookies, "activate").await, 302);
    (site, cookies, plugins, config)
}

/// The test extension activated or deactivated by user 1.
async fn act(site: &Arc<Site>, cookies: &str, action: &str) -> axum::http::StatusCode {
    let nonce = session_nonce(site, cookies, &format!("{action}-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action={action}&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    live(site, &uri, cookies).await.status()
}

/// The REST request whose route lists the users `args` ask for.
fn target(args: &str) -> String {
    let hex: String = args.bytes().map(|b| format!("{b:02x}")).collect();
    format!("/?rest_route=/ext/v1/query/scoped&kind=list&key={hex}")
}

/// PHP's answer to each case, over either database.
#[tokio::test(flavor = "multi_thread")]
async fn users_are_listed_as_wp_user_query_lists_them() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, admin, _plugins, _) = shop(dir.path(), &personal(), "").await;
    let nonce = nonce_of(&site, &admin, 1, "wp_rest").await;
    let golden = include_str!("../../../../../tests/golden/user-query.tsv");
    let mut seen = 0;
    for line in golden.lines() {
        let (args, php) = line.split_once('\t').unwrap();
        let ours = rest_body(&site, &target(args), (&admin, &nonce)).await;
        assert!(!ours.contains("secret"), "{args}: {ours}");
        let (ours, php) = (json_decode(ours.as_bytes()), json_decode(php.as_bytes()));
        assert!(php.is_some());
        assert_eq!(ours, php, "{args}");
        seen += 1;
    }
    assert_eq!(seen, 118);
}

/// Who acts decides: only a user who may list users is answered, whatever
/// was approved, in a REST route or on an hs-admin screen; no one on the
/// front end, in an activation, in a cron event, and no visitor.
#[tokio::test(flavor = "multi_thread")]
async fn users_are_listed_only_for_who_may_list_them() {
    use hyscribe_write::cron::Extensions as _;
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let users = include_str!("../../../../../../../reference/rest/users.sql");
    let (site, admin, plugins, config) = shop(dir.path(), &personal(), users).await;
    let customers = target(r#"{"role":"customer","orderby":"ID","number":2}"#);
    let refused = r#""Err(SdkError::Denied(\"no person who may list users is acting\"))""#;
    let visitor = rest_body(&site, &customers, ("", "")).await;
    assert_eq!(visitor, refused);
    // A cookie without the REST nonce is no one's request, as in PHP.
    let (_, _, body) = asked_with(&site, "GET", &customers, &[("cookie", &admin)]).await;
    assert_eq!(body, refused);
    let mut cookies = vec![("administrator", admin.clone())];
    for (role, user) in [("editor", 701), ("author", 702), ("subscriber", 704)] {
        let session = private_views::logged_in(&site, role).await;
        let nonce = nonce_of(&site, &session, user, "wp_rest").await;
        let body = rest_body(&site, &customers, (&session, &nonce)).await;
        assert_eq!(body, refused, "{role}");
        cookies.push((role, session));
    }
    let nonce = nonce_of(&site, &admin, 1, "wp_rest").await;
    let body = rest_body(&site, &customers, (&admin, &nonce)).await;
    assert!(body.contains(r#""total_users":4"#), "{body}");
    hooks(&config, "userlist").await;
    for (role, session) in &cookies {
        let page = page_of(live(&site, "/hs-admin/", session).await).await;
        let lists = match *role {
            "administrator" => "listed",
            _ => "denied",
        };
        let span = format!("<span id=\"ext-list\">{lists}</span>");
        assert!(page.contains(&span), "{role}");
        let page = page_of(live(&site, "/", session).await).await;
        assert!(body_tag(&page).contains("ext-list-denied"), "{role}");
    }
    // An activation is no one's list either, though an administrator asks.
    let writer = Writer::open(&config, Mode::Primary).await.unwrap().unwrap();
    let ran = async || {
        let mut write = writer.begin().await.unwrap();
        let ran = write.option_value("ext_ran").await.unwrap();
        delete_option(&mut write, "ext_ran").await.unwrap();
        write.commit().await.unwrap();
        ran.map(|ran| String::from_utf8(ran).unwrap())
    };
    assert_eq!(act(&site, &admin, "deactivate").await, 302);
    assert_eq!(act(&site, &admin, "activate").await, 302);
    assert_eq!(ran().await.as_deref(), Some("denied"), "an activation");
    let folder = plugins.path();
    let runtime = Arc::new(hyscribe_ext::Runtime::new(folder, folder));
    let mut write = writer.begin().await.unwrap();
    let given = (hyscribe_config::Constants::default(), None, None);
    let cron = crate::extensions::cron_extensions(&mut write, runtime, given);
    let cron = cron.await.unwrap();
    cron.fire(&mut write, "ext_event", Vec::new())
        .await
        .unwrap();
    write.commit().await.unwrap();
    assert_eq!(ran().await.as_deref(), Some("denied"), "a cron event");
}

/// Each permission tells what it names and nothing more: without
/// `[database] personal` no address, without `[users] logins` no sign in
/// name, in the answer, a search or an order; without `[users] queries` no
/// list.
#[tokio::test(flavor = "multi_thread")]
async fn a_list_tells_only_what_was_granted() {
    let _saves = SAVES.lock().await;
    let by_id = |more: &str| format!(r#"{{"orderby":"ID","number":10{more}}}"#);
    let answers = async |manifest: &str, cases: &[String]| {
        let dir = tempfile::tempdir().unwrap();
        let (site, admin, _plugins, _) = shop(dir.path(), manifest, "").await;
        let nonce = nonce_of(&site, &admin, 1, "wp_rest").await;
        let mut bodies = Vec::new();
        for case in cases {
            bodies.push(rest_body(&site, &target(case), (&admin, &nonce)).await);
        }
        bodies
    };
    let denied = |why: &str| format!(r#""Err(SdkError::Denied(\"{why}\"))""#);
    let email = denied("user_email needs [database] personal");
    let cases = [
        by_id(""),
        by_id(r#","search":"*zed@*""#),
        by_id(r#","search":"*zed*","search_columns":["user_email"]"#),
        by_id(r#","search":"*zed*""#),
        r#"{"orderby":"email","number":10}"#.to_string(),
    ];
    let bodies = answers(MANIFEST, &cases).await;
    assert!(bodies[0].contains(r#""user_login":"ann.smith""#));
    assert!(!bodies[0].contains("user_email") && !bodies[0].contains("shop.test"));
    assert_eq!(bodies[1..], vec![email; 4]);
    let login = denied("[users] logins is not in the manifest");
    let cases = [
        by_id(""),
        by_id(r#","search":"*bob_99*","search_columns":["user_login"]"#),
        by_id(r#","search":"12345""#),
        r#"{"number":10}"#.to_string(),
    ];
    let no_logins = personal().replacen("logins = true\n", "", 1);
    let bodies = answers(&no_logins, &cases).await;
    assert!(bodies[0].contains(r#""user_email":"zed@shop.test""#));
    assert!(!bodies[0].contains("user_login") && !bodies[0].contains("ann.smith"));
    assert_eq!(bodies[1..], vec![login; 3]);
    let none = "queries = true\nserved = [\"ext_customer:ext_manage\"]\n";
    let no_queries = personal().replacen(none, "", 1);
    let bodies = answers(&no_queries, &[by_id("")]).await;
    assert_eq!(bodies, [denied("[users] queries is not in the manifest")]);
}

/// `[users] served`: who holds the extension's capability lists the users
/// whose only role is its own, without the right to list users, and no one
/// else; who may list users is shown no more without `[users] queries`.
#[tokio::test(flavor = "multi_thread")]
async fn staff_list_the_customers_they_serve() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let served = personal()
        .replacen(
            "queries = true\nserved = [\"ext_customer:ext_manage\"]\n",
            "served = [\"customer:ext_cap\"]\n",
            1,
        )
        .replacen(
            "names = [\"ext_base\"",
            "names = [\"customer\", \"ext_base\"",
            1,
        );
    let users = include_str!("../../../../../../../reference/rest/users.sql");
    let staff = r#"UPDATE wp_usermeta SET meta_value = 'a:2:{s:6:"editor";b:1;s:7:"ext_cap";b:1;}' WHERE user_id = 701 AND meta_key = 'wp_capabilities';
INSERT INTO wp_usermeta (user_id, meta_key, meta_value) VALUES (901, '_ext_bio', 'known'), (902, '_ext_bio', 'known');"#;
    let (site, _, _plugins, _) = shop(dir.path(), &served, &format!("{users}\n{staff}")).await;
    // Author archives show every user's meta to anyone.
    let site = Arc::try_unwrap(site).ok().unwrap();
    let site = Arc::new(site.with_author_archives(false));
    let staff = private_views::logged_in(&site, "editor").await;
    let nonce = nonce_of(&site, &staff, 701, "wp_rest").await;
    let every = target(r#"{"orderby":"ID","number":10}"#);
    let body = rest_body(&site, &every, (&staff, &nonce)).await;
    assert!(body.contains(r#""user_email":"zed@shop.test""#), "{body}");
    assert!(body.contains(r#""total_users":1"#), "{body}");
    let editors = target(r#"{"role":"editor","orderby":"ID","number":10}"#);
    let body = rest_body(&site, &editors, (&staff, &nonce)).await;
    assert!(body.contains(r#""total_users":0"#), "{body}");
    let refused = r#""Err(SdkError::Denied(\"no person who may list users is acting\"))""#;
    let author = private_views::logged_in(&site, "author").await;
    let author = (&*author, &*nonce_of(&site, &author, 702, "wp_rest").await);
    assert_eq!(rest_body(&site, &every, author).await, refused);
    assert_eq!(rest_body(&site, &every, ("", "")).await, refused);
    // A customer with a second role is not shown by ID either.
    let one = target(r#"{"include":[902],"number":10}"#);
    let body = rest_body(&site, &one, (&staff, &nonce)).await;
    assert!(body.contains(r#""total_users":0"#), "{body}");
    // The meta of those users reads as they are listed.
    let bio = |id: u64| format!("/?rest_route=/ext/v1/user-meta/{id}");
    let known = r#"{"values":["known"]}"#;
    let cases = [
        (901, (&*staff, &*nonce), known),
        (902, (&*staff, &*nonce), NO_VALUES),
        (901, author, NO_VALUES),
        (901, ("", ""), NO_VALUES),
    ];
    for (id, who, told) in cases {
        assert_eq!(rest_body(&site, &bio(id), who).await, told, "{id}");
    }
}

/// Neither the page cache nor a shared cache in front keeps an answer made
/// from such a list, or one refused for want of a person: a REST answer and
/// a page say so in their headers. The same page without the list is kept.
#[tokio::test(flavor = "multi_thread")]
async fn no_cache_keeps_an_answer_made_from_a_list() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, admin, _plugins, config) = shop(dir.path(), &personal(), "").await;
    let nonce = nonce_of(&site, &admin, 1, "wp_rest").await;
    let on = PageCache {
        on: true,
        ttl: 600,
        max_size: 1 << 30,
        cdn_ttl: Some(300),
    };
    let site = Arc::try_unwrap(site).ok().unwrap();
    let site = site.with_page_cache_in(&dir.path().join("cache"), on);
    let site = Arc::new(site.unwrap());
    let own = NOCACHE[0].split_once(": ").unwrap().1;
    let customers = target(r#"{"role":"customer","orderby":"ID","number":2}"#);
    let session = [("cookie", admin.as_str()), ("x-wp-nonce", nonce.as_str())];
    for sent in [&session[..], &[]] {
        let (status, headers, body) = asked_with(&site, "GET", &customers, sent).await;
        assert_eq!(status, 200);
        assert_eq!(body.contains("ann.smith"), !sent.is_empty(), "{body}");
        assert_eq!(headers[header::CACHE_CONTROL], own, "{sent:?}");
        assert!(!headers.contains_key("cdn-cache-control"), "{sent:?}");
    }
    let held = || site.page_cache().unwrap().held().0;
    assert_eq!(held(), 0);
    hooks(&config, "userlist").await;
    let (_, headers, page) = asked_with(&site, "GET", "/", &[]).await;
    assert!(body_tag(&page).contains("ext-list-denied"));
    assert_eq!(headers[header::CACHE_CONTROL], own);
    assert_eq!(held(), 0);
    hooks(&config, "headers").await;
    // A write of another test to the shared database empties the cache, so
    // the page is asked for again until it stays.
    let mut kept = 0;
    for _ in 0..20 {
        let (_, headers, _) = asked_with(&site, "GET", "/", &[]).await;
        assert!(headers.contains_key("cdn-cache-control"));
        kept = held();
        if kept == 1 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    assert_eq!(kept, 1);
}
