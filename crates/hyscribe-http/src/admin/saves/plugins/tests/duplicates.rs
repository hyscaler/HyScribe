// SPDX-License-Identifier: AGPL-3.0-or-later

//! A post duplicated for the person using the test extension (`other_posts`,
//! ADR 0036), against PHP's (`reference/duplicate/golden.sh`): the source
//! read only where the person may edit it, the copy written as that person
//! with what they may do, and each refusal; and the post itself updated,
//! trashed, restored and deleted (`change_posts`), with another extension's
//! type and its terms.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::http::{StatusCode, header};
use hyscribe_phpser::rawurlencode;
use tower::ServiceExt;

use super::headers::{active, second};
use super::*;
use crate::Site;
use crate::admin::tests::{SAVES, nonce_of, page_of};

const AJAX: &str = "/hs-admin/admin-ajax";

/// The login names of the golden's jars.
const LOGINS: [(&str, &str); 5] = [
    ("administrator", "admin"),
    ("editor", "editor"),
    ("author", "author"),
    ("contributor", "contributor"),
    ("subscriber", "subscriber"),
];

/// The cookies of `login`, signed in at `/hs-login`.
pub(super) async fn logged_in(site: &Arc<Site>, login: &str) -> String {
    let form = format!("log={login}&pwd=reference-only-password");
    let request = axum::http::Request::builder()
        .method("POST")
        .uri("/hs-login")
        .header(header::HOST, "127.0.0.1:8081")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(axum::body::Body::from(form))
        .unwrap();
    let response = crate::live(Arc::clone(site)).oneshot(request).await;
    let response = response.unwrap();
    let pairs = response.headers().get_all(header::SET_COOKIE).iter();
    let pairs = pairs.map(|c| c.to_str().unwrap().split(';').next().unwrap().to_string());
    let cookies: Vec<String> = pairs.collect();
    assert!(cookies.len() > 1, "{login} signed in");
    cookies.join("; ")
}

/// `form`, its fields ` & ` apart, posted to `action` with `cookie`.
pub(super) async fn post(
    site: &Arc<Site>,
    cookie: &str,
    (action, form): (&str, &str),
) -> (StatusCode, String) {
    let fields = form.split(" & ").map(|field| {
        let (name, value) = field.split_once('=').unwrap();
        let value = String::from_utf8(rawurlencode(value.as_bytes())).unwrap();
        format!("{name}={value}")
    });
    // As PHP reads a name sent twice, a form's own `action` counts.
    let body = format!("action={action}&{}", fields.collect::<Vec<_>>().join("&"));
    let request = axum::http::Request::builder()
        .method("POST")
        .uri(AJAX)
        .header(header::HOST, "127.0.0.1:8081")
        .header(header::COOKIE, cookie)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(axum::body::Body::from(body))
        .unwrap();
    let response = crate::live(Arc::clone(site)).oneshot(request).await;
    let response = response.unwrap();
    let status = response.status();
    (status, page_of(response).await)
}

pub(super) const COPIED: &str = include_str!("../../../../../../../reference/duplicate/rows.sql");
const MADE: &str = include_str!("../../../../../../../reference/setup-pages/rows.sql");
const CHANGED: &str = include_str!("../../../../../../../reference/duplicate/changes.sql");

pub(super) async fn rows(config: &hyscribe_config::Database, sql: &'static str) -> String {
    let rows = hyscribe_testkit::writes::read_sql(config, sql.into());
    rows.await.unwrap().join(" ~ ")
}

/// The shop's site with the golden's people and posts, and each person's cookies.
pub(super) async fn open(dir: &std::path::Path) -> Opened {
    let content = include_str!("../../../../../../../reference/duplicate/content.sql");
    with_people(dir, content).await
}

/// The site, its plugins folder, its database and the cookies of each jar.
pub(super) type Opened = (
    Arc<Site>,
    tempfile::TempDir,
    hyscribe_config::Database,
    BTreeMap<&'static str, String>,
);

/// The test extension's site with a person of each role and `content`.
pub(super) async fn with_people(dir: &std::path::Path, content: &'static str) -> Opened {
    let (site, _, plugins, config) = active(dir, false).await;
    for sql in [
        include_str!("../../../../../../../reference/rest/users.sql"),
        content,
    ] {
        raw_sql(&config, sql).await;
    }
    hyscribe_db::cache::flush(&config);
    let site = Arc::try_unwrap(site).ok().unwrap();
    let limits = hyscribe_config::LoginLimits {
        address: 100,
        registrations: None,
        ..hyscribe_config::LoginLimits::default()
    };
    let site = Arc::new(site.with_login_limits(limits));
    let mut jars = BTreeMap::new();
    jars.insert("-", String::new());
    for (jar, login) in LOGINS {
        jars.insert(jar, logged_in(&site, login).await);
    }
    (site, plugins, config, jars)
}

/// Every line of `reference/duplicate/cases.list`: PHP's status, answer and
/// rows, for the person who made the request.
#[tokio::test(flavor = "multi_thread")]
async fn a_duplicate_is_php_s() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins, config, jars) = open(dir.path()).await;
    let golden = include_str!("../../../../../tests/golden/extension-duplicates.tsv");
    let seen = played(&site, &config, &jars, ("ext_duplicate", golden, COPIED)).await;
    assert_eq!(seen, 28);
}

/// Each line of `golden` asked of `action`, with PHP's status, answer and rows after it:
/// how many there were.
pub(super) async fn played(
    site: &Arc<Site>,
    config: &hyscribe_config::Database,
    jars: &BTreeMap<&'static str, String>,
    (action, golden, sql): (&str, &str, &'static str),
) -> usize {
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let [jar, form, status, answer, stored] = fields.try_into().unwrap();
        // The host makes a page only once the plugin checked its person's nonce.
        let user = LOGINS.iter().zip([1, 701, 702, 703, 704]);
        let user = user.filter(|((of, _), _)| *of == jar && action == "ext_duplicate");
        let mut sent = form.to_string();
        for (_, user) in user {
            let nonce = nonce_of(site, &jars[jar], user, "ext_staff").await;
            sent += &format!(" & _ajax_nonce={nonce}");
        }
        let (ours, body) = post(site, &jars[jar], (action, &sent)).await;
        assert_eq!(
            (ours.as_str(), body.as_str()),
            (status, answer),
            "{jar} {form}"
        );
        assert_eq!(rows(config, sql).await, stored, "{jar} {form}");
    }
    golden.lines().count()
}

/// Every line of `reference/duplicate/changes.list`: posts and pages updated,
/// trashed, restored and deleted for the person who made the request.
#[tokio::test(flavor = "multi_thread")]
async fn a_changed_post_is_php_s() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins, config, jars) = open(dir.path()).await;
    let golden = include_str!("../../../../../tests/golden/extension-changes.tsv");
    let seen = played(&site, &config, &jars, ("ext_duplicate", golden, CHANGED)).await;
    assert_eq!(seen, 44);
}

/// `extension-product-changes.tsv`: the products of one extension copied,
/// changed and deleted by another, whose manifest names their type and
/// taxonomies, with the terms PHP gives them.
#[tokio::test(flavor = "multi_thread")]
async fn a_product_of_another_extension_is_changed_as_php_changes_it() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, plugins, config, jars) = open(dir.path()).await;
    let products = include_str!("../../../../../../../reference/duplicate/products.sql");
    raw_sql(&config, products).await;
    let taxonomies = r#"["ext_product_cat", "ext_product_tag"]"#;
    let duplicator = MANIFEST
        .replace("\"ext_catalog\", ", "")
        .replace(
            r#"other_posts = ["post", "page"]"#,
            r#"other_posts = ["ext_product"]"#,
        )
        .replace(
            r#"change_posts = ["post", "page"]"#,
            r#"change_posts = ["ext_product"]"#,
        )
        .replace("\"ext_product\", \"ext_gadget\", ", "")
        .replace("\"ext_product_cat\", \"ext_product_tag\", ", "")
        .replace(
            r#"read = ["category", "post_tag"]"#,
            &format!("read = {taxonomies}\nassign = {taxonomies}"),
        );
    second(plugins.path(), &config, (&duplicator, true)).await;
    hyscribe_db::cache::flush(&config);
    let golden = include_str!("../../../../../tests/golden/extension-product-changes.tsv");
    let seen = played(&site, &config, &jars, ("ext_duplicate", golden, CHANGED)).await;
    assert_eq!(seen, 16);
}

/// The shop page an administrator's own form makes on the extension's screen,
/// with PHP's rows (`reference/setup-pages/golden.sh`): once, again after it
/// went to the trash, and never without the nonce.
#[tokio::test(flavor = "multi_thread")]
async fn a_form_makes_the_missing_page_as_php() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins, config) = active(dir.path(), false).await;
    super::headers::hooks(&config, "forms").await;
    let uri = "/hs-admin/admin?page=hyscribe-test-top";
    let golden = include_str!("../../../../../tests/golden/setup-pages.tsv");
    for line in golden.lines() {
        let [case, status, location, stored] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        if case == "trashed" {
            let trash = "UPDATE wp_posts SET post_status = 'trash', post_name = 'shop__trashed' WHERE post_name = 'shop'";
            raw_sql(&config, trash).await;
            hyscribe_db::cache::flush(&config);
        }
        let nonce = match case {
            "expired" => "0123456789".to_string(),
            _ => nonce_of(&site, &cookies, 1, "ext-form").await,
        };
        let form = format!("ext_form=1&ext_pages=1&ext_note=n&_wpnonce={nonce}");
        let response = posted(&site, uri, &cookies, form).await;
        assert_eq!(response.status().as_str(), status, "{case}");
        let to = response.headers().get(header::LOCATION);
        let to = to.map_or("-", |to| to.to_str().unwrap());
        assert_eq!(
            to,
            location.replace("/wp-admin/admin.php", "/hs-admin/admin"),
            "{case}"
        );
        assert_eq!(rows(&config, MADE).await, stored, "{case}");
    }
    assert_eq!(golden.lines().count(), 4);
}

/// An Ajax request is served where `post_writes` names `page`, and not where
/// it names the hs-admin screens alone, whoever sends it.
#[tokio::test(flavor = "multi_thread")]
async fn an_ajax_request_writes_posts_as_a_page_does() {
    let _saves = SAVES.lock().await;
    let people = include_str!("../../../../../../../reference/rest/users.sql");
    let content = include_str!("../../../../../../../reference/duplicate/content.sql");
    let content = format!("{people}\n{content}");
    for (kind, answer) in [("admin", "denied"), ("page", "done")] {
        let dir = tempfile::tempdir().unwrap();
        let named = format!("post_writes = [\"{kind}\"]");
        let every = r#"post_writes = ["rest", "page", "admin"]"#;
        let manifest = MANIFEST.replacen(every, &named, 1);
        let (site, admin, _plugins, _) =
            super::user_lists::shop(dir.path(), &manifest, &content).await;
        let (status, said) = post(&site, &admin, ("ext_duplicate", "id=8001")).await;
        assert_eq!(status, 200);
        assert_eq!(said, format!("{{\"answer\":\"{answer}\"}}"), "{kind}");
    }
}
