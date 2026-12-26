// SPDX-License-Identifier: AGPL-3.0-or-later

//! A check an extension adds to the login, lost password and comment forms
//! (the test extension's `checks` state), against PHP's
//! (`reference/form-checks/golden.sh`): the field each form prints, and the
//! refusal of a missing or a wrong answer.

use std::sync::Arc;

use axum::http::header;
use hyscribe_config::{Database, LoginLimits};

use super::headers::{active, hooks};
use super::*;
use crate::Site;
use crate::admin::tests::{SAVES, page_of};

const GOLDEN: &str = include_str!("../../../../../tests/golden/form-checks.tsv");

/// The install with the test extension active and the check on, the limits
/// lifted as the oracle has none, and a mail transport that sends.
pub(super) async fn checking(dir: &Path) -> (Arc<Site>, tempfile::TempDir, Database) {
    let (site, _, plugins, config) = active(dir, false).await;
    hooks(&config, "checks").await;
    let limits = LoginLimits {
        address: 1000,
        account: 1000,
        registrations: None,
        ..LoginLimits::default()
    };
    let site = Arc::try_unwrap(site)
        .ok()
        .unwrap()
        .with_login_limits(limits);
    let recorder = Arc::new(crate::mail::tests::Recorder::default());
    let (site, _) = site.with_mail(&Default::default(), recorder);
    (Arc::new(site), plugins, config)
}

/// The text of `tag` from `at` to its `>`, and where it ends.
fn tag_at(page: &str, at: usize) -> &str {
    let end = page.get(at..).and_then(|rest| rest.find('>')).unwrap_or(0);
    page.get(at..at + end).unwrap_or_default()
}

/// The value of the first of the attributes `names` of `tag`, a word with
/// hyphens, as `tokens.php` reads it.
fn attribute(tag: &str, names: &[&str]) -> String {
    let mut best: Option<(usize, String)> = None;
    for name in names {
        let key = format!("{name}=\"");
        let mut from = 0;
        while let Some(at) = tag.get(from..).and_then(|rest| rest.find(&key)) {
            let start = from + at + key.len();
            let value: String = tag
                .get(start..)
                .unwrap_or_default()
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .collect();
            if tag
                .get(start + value.len()..)
                .is_some_and(|rest| rest.starts_with('"'))
                && !value.is_empty()
            {
                if best.as_ref().is_none_or(|(known, _)| from + at < *known) {
                    best = Some((from + at, value));
                }
                break;
            }
            from = start;
        }
    }
    best.map(|(_, value)| value).unwrap_or_default()
}

/// What `reference/form-checks/tokens.php` prints for `page`, a token a
/// line, the last without its newline as the shell keeps it.
pub(super) fn tokens(page: &str) -> String {
    let mut out = Vec::new();
    for (at, _) in page.match_indices('<') {
        let rest = page.get(at..).unwrap_or_default();
        if rest.starts_with("<!--ext-") {
            let end = rest.find("-->").map_or(rest.len(), |end| end + 3);
            out.push(rest.get(..end).unwrap_or_default().to_string());
        } else if rest.starts_with("<p class=\"ext-check\">") {
            out.push("field".into());
        } else if rest.starts_with("<form") {
            out.push(format!(
                "form:{}",
                attribute(tag_at(page, at), &["name", "id"])
            ));
        } else if rest.starts_with("<input") || rest.starts_with("<textarea") {
            // A name in single quotes, as core's hidden fields have, is not read.
            let name = attribute(tag_at(page, at), &["name"]);
            if !name.is_empty() {
                let kind = if rest.starts_with("<input") {
                    "input"
                } else {
                    "textarea"
                };
                out.push(format!("{kind}:{name}"));
            }
        } else if rest.starts_with("</form>") {
            out.push("/form".into());
        } else if rest.starts_with("<div") && tag_at(page, at).contains("id=\"login_error\"") {
            let end = rest.find("</div>").map_or(rest.len(), |end| end + 6);
            let div = rest.get(..end).unwrap_or_default();
            out.push(format!(
                "error:{}",
                div.split_whitespace().collect::<Vec<_>>().join(" ")
            ));
        }
    }
    out.join("\n")
}

/// `text` with the value after each `marker`, up to a `&`, a `#` or the
/// end, replaced by `mask`.
fn masked(text: &str, marker: &str, mask: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(marker) {
        let from = at + marker.len();
        out.push_str(rest.get(..from).unwrap_or_default());
        out.push_str(mask);
        let tail = rest.get(from..).unwrap_or_default();
        let end = tail.find(['&', '#']).unwrap_or(tail.len());
        rest = tail.get(end..).unwrap_or_default();
    }
    out.push_str(rest);
    out
}

/// A `Location`, as the oracle writes it: its path and query under the
/// names PHP gives the screens, the comment's number and hash masked.
fn location(value: &str) -> String {
    let path = match value.split_once("://") {
        Some((_, rest)) => rest.find('/').map_or("/", |at| rest.get(at..).unwrap()),
        None => value,
    };
    let path = path.replace("/hs-admin/", "/wp-admin/");
    let path = path.replace("hs-login", "wp-login.php");
    let path = masked(&path, "unapproved=", "%id%");
    let path = masked(&path, "moderation-hash=", "%hash%");
    masked(&path, "#comment-", "%id%")
}

/// Every request of `form-checks.tsv` in turn: the status, where it goes,
/// the field and the marks of the forms and the login error, as PHP's.
#[tokio::test(flavor = "multi_thread")]
async fn a_check_in_the_forms_is_php_s() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins, config) = checking(dir.path()).await;
    let cookie = "hyscribe_test_cookie=WP%20Cookie%20check";
    let admin_key = "UPDATE wp_users SET user_activation_key = \
        '4102444800:$generic$Yu79T6tn6ak4fFir9NQwWuuq_AgGQlEIAtzovkd_' WHERE ID = 1";
    let reset = format!(
        "hyscribe-resetpass-{}=admin%3Afreshkey0123456789AB",
        hyscribe_phpser::md5(b"http://127.0.0.1:8081")
    );
    let mut seen = 0;
    for line in GOLDEN.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let [
            name,
            method,
            path,
            body,
            status,
            php_location,
            php_tokens,
            php_page,
        ] = fields.try_into().unwrap();
        let uri = path.replace("/wp-login.php", "/hs-login");
        if name == "held-reset" {
            hooks(&config, "checks-user").await;
            hyscribe_testkit::writes::run_sql(&config, admin_key.into())
                .await
                .unwrap();
        }
        let cookies = match name {
            name if name.starts_with("held-reset") => reset.as_str(),
            name if path.contains("lostpassword") || name.starts_with("comment-") => "",
            _ => cookie,
        };
        let response = match method {
            "GET" => live(&site, &uri, cookies).await,
            _ => posted(&site, &uri, cookies, body.into()).await,
        };
        let ours = response.status().as_u16().to_string();
        let moved = response
            .headers()
            .get(header::LOCATION)
            .map(|value| value.to_str().unwrap().to_string())
            .unwrap_or_default();
        let page = page_of(response).await;
        assert_eq!(ours, status, "{name}: {page}");
        assert_eq!(location(&moved), php_location, "{name}");
        let php_tokens = String::from_utf8(hyscribe_testkit::unhex(php_tokens)).unwrap();
        let php_tokens = php_tokens.replace("wp-login.php", "hs-login");
        assert_eq!(tokens(&page), php_tokens, "{name}");
        if !php_page.is_empty() {
            assert_eq!(
                page,
                String::from_utf8(hyscribe_testkit::unhex(php_page)).unwrap(),
                "{name}"
            );
        }
        seen += 1;
    }
    assert_eq!(seen, 41);
}

const TEST_COOKIE: &str = "hyscribe_test_cookie=WP%20Cookie%20check";

/// A sign in posted to the login screen: its status, where it goes and
/// its page.
async fn signed_in(site: &Arc<Site>, body: &str) -> (u16, String, String) {
    let response = posted(site, "/hs-login", TEST_COOKIE, body.into()).await;
    let status = response.status().as_u16();
    let moved = response
        .headers()
        .get(header::LOCATION)
        .map(|value| value.to_str().unwrap().to_string())
        .unwrap_or_default();
    (status, moved, page_of(response).await)
}

fn error_of(page: &str) -> String {
    let tokens = tokens(page);
    tokens
        .lines()
        .find(|line| line.starts_with("error:"))
        .unwrap_or_default()
        .to_string()
}

/// A callback that faults refuses nobody and locks nobody out: the sign
/// in goes on as core decides, and a wrong password stays refused by core.
#[tokio::test(flavor = "multi_thread")]
async fn a_faulting_check_does_not_lock_the_administrator_out() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins, config) = checking(dir.path()).await;
    hooks(&config, "checks-fault").await;
    let right = "log=admin&pwd=reference-only-password&testcookie=1";
    for _ in 0..4 {
        let (status, moved, _) = signed_in(&site, right).await;
        assert_eq!((status, location(&moved).as_str()), (302, "/wp-admin/"));
    }
    let (status, _, page) = signed_in(&site, "log=admin&pwd=wrong&testcookie=1").await;
    assert_eq!(status, 200);
    assert!(error_of(&page).contains("is incorrect"), "{page}");
}

/// A form the extension cannot be given, not UTF-8 or larger than its
/// limits leave room for, is a missing answer, with the answer in it or not.
#[tokio::test(flavor = "multi_thread")]
async fn a_form_that_does_not_reach_a_check_is_refused() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins, _config) = checking(dir.path()).await;
    let right = "log=admin&pwd=reference-only-password&testcookie=1&ext_check=ok";
    let large = format!("&x={}", "%01".repeat(500_000));
    for more in ["&x=%FF", &large] {
        for _ in 0..3 {
            let (status, _, page) = signed_in(&site, &format!("{right}{more}")).await;
            assert_eq!(status, 200);
            assert!(error_of(&page).contains("The check is missing."), "{page}");
        }
    }
    // None of them was a fault of the extension.
    let (status, moved, _) = signed_in(&site, right).await;
    assert_eq!((status, location(&moved).as_str()), (302, "/wp-admin/"));
    let (_, _, page) = signed_in(&site, &right.replace("&ext_check=ok", "")).await;
    assert!(error_of(&page).contains("The check is missing."), "{page}");
}

/// A refusal by an extension counts for no one: it is no failure for the
/// address or the account, and no trust either. Failures core finds count
/// as before, and lock the account even with the answer right.
#[tokio::test(flavor = "multi_thread")]
async fn a_refusal_by_an_extension_leaves_the_limits_as_they_were() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins, _config) = checking(dir.path()).await;
    let site = Arc::try_unwrap(site).ok().unwrap();
    let limits = LoginLimits {
        address: 3,
        account: 3,
        registrations: None,
        ..LoginLimits::default()
    };
    let site = Arc::new(site.with_login_limits(limits));
    let right = "log=admin&pwd=reference-only-password&testcookie=1";
    for _ in 0..8 {
        let (status, _, page) = signed_in(&site, right).await;
        assert_eq!(status, 200);
        assert!(error_of(&page).contains("The check is missing."), "{page}");
    }
    let wrong = "log=admin&pwd=wrong&testcookie=1&ext_check=ok";
    for _ in 0..3 {
        let (_, _, page) = signed_in(&site, wrong).await;
        assert!(error_of(&page).contains("is incorrect"), "{page}");
    }
    // The limit is reached: the right password and answer are refused.
    let (status, _, page) = signed_in(&site, &format!("{right}&ext_check=ok")).await;
    assert_eq!(status, 200);
    assert!(error_of(&page).contains("is incorrect"), "{page}");
}

/// A refused check shows the same whatever core decided: a right password,
/// a wrong one and an unknown user get the same page apart from the typed
/// name, with the same status and cookies, so a bot learns nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_refusal_shows_the_same_for_a_right_wrong_and_unknown_login() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins, config) = checking(dir.path()).await;
    hooks(&config, "checks-first").await;
    let mut seen = Vec::new();
    for (login, password) in [
        ("admin", "reference-only-password"),
        ("admin", "wrong"),
        ("nobody", "wrong"),
    ] {
        let body = format!("log={login}&pwd={password}&testcookie=1");
        let response = posted(&site, "/hs-login", TEST_COOKIE, body).await;
        let status = response.status().as_u16();
        let mut cookies: Vec<String> = response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .map(|value| value.to_str().unwrap().to_string())
            .collect();
        cookies.sort();
        let page = page_of(response)
            .await
            .replace(&format!("value=\"{login}\""), "value=\"%login%\"");
        seen.push((status, cookies, page));
    }
    assert!(seen[0].2.contains("The check is missing."), "{}", seen[0].2);
    assert_eq!(seen[0], seen[1]);
    assert_eq!(seen[0], seen[2]);
}

/// What an extension reads of the login and lost password requests, and of
/// the address and referer: the fields it needs, never a password, a login
/// or a key, by any name.
#[tokio::test(flavor = "multi_thread")]
async fn a_check_reads_its_field_and_never_a_password() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins, config) = checking(dir.path()).await;
    hooks(&config, "checks-read").await;
    let body =
        "log=admin&pwd=reference-only-password&testcookie=1&ext_check=ok&user_pass=s3cret&key=k3y";
    let (_, _, page) = signed_in(&site, body).await;
    let seen = error_of(&page);
    assert!(seen.contains("ext_check"), "{page}");
    // No other superglobal carries the fields: the raw body, the query
    // string and the cookies are not readable.
    assert!(seen.contains("body=none query=none cookie=none"), "{seen}");
    for secret in [
        "reference-only-password",
        "s3cret",
        "k3y",
        "pwd",
        "user_pass",
        "\"log\"",
        "key",
    ] {
        assert!(!seen.contains(secret), "{secret} in {seen}");
    }
    // The username as typed is handed, the password empty.
    assert!(
        seen.contains("args=Some(Text(\"admin\")) Some(Text(\"\"))"),
        "{seen}"
    );
    let request = posted(
        &site,
        "/hs-login?action=lostpassword&rp_key=querykey&pwd=querypass&log=admin",
        "",
        "user_login=admin&user_email=a%40b.test&ext_check=ok&pass1=x".into(),
    )
    .await;
    let status = request.status();
    let page = page_of(request).await;
    let seen = error_of(&page);
    assert!(seen.contains("ext_check"), "{status} {page}");
    for secret in [
        "user_login",
        "user_email",
        "pass1",
        "querykey",
        "querypass",
        "rp_key",
    ] {
        assert!(!seen.contains(secret), "{secret} in {seen}");
    }
}

/// A refusal with a status below 400 is no refusal: the comment is saved
/// and the extension has faulted.
#[tokio::test(flavor = "multi_thread")]
async fn a_comment_is_refused_with_a_status_of_400_or_more_only() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins, config) = checking(dir.path()).await;
    hooks(&config, "checks-low").await;
    let body =
        "comment_post_ID=1&comment=Gentle&author=Ann&email=ann%40example.test&comment_parent=0";
    let response = posted(&site, "/wp-comments-post.php", "", body.into()).await;
    assert_eq!(response.status().as_u16(), 302);
}
