// SPDX-License-Identifier: AGPL-3.0-or-later

//! Where the comment form's post, the REST API, the feeds, the front end and
//! hs-admin ask `post_password_required()`, against
//! `reference/password-required/golden.sh`.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};

use super::discussion::{answered, commented, cuts, extended, page, stored_with};
use super::private_views::logged_in;
use crate::Site;
use crate::admin::tests::{SAVES, nonce_of};

const CONTENT: &str = concat!(
    include_str!("../../../../reference/password-required/content.sql"),
    include_str!("../../../../reference/rest/users.sql"),
);

/// What `reference/password-required/parts.py` keeps of `text`.
fn parts(text: &str) -> String {
    let text = &text.replace("/hs-admin/edit-comments?", "/wp-admin/edit-comments.php?");
    [
        ("<main", ("</main>", true)),
        ("<div class=\"wp-embed ", (">", true)),
        ("<div class=\"wp-embed-excerpt\">", ("</div>", true)),
        ("<description>", ("</description>", true)),
        ("<content:encoded>", ("</content:encoded>", true)),
        ("<summary", ("</summary>", true)),
        ("<content ", ("</content>", true)),
        ("<tr id=", (">", true)),
        ("<div class=\"post-com-count-wrapper\">", ("</div>", true)),
        ("<span class=\"protected-post-excerpt\">", ("</span>", true)),
        ("<blockquote><p>", ("</p>", true)),
    ]
    .map(|(start, end)| cuts(text, start, &[""], end))
    .concat()
    .join("\n")
}

/// The REST answer to `asked` as `user`, a form posted where one is given.
async fn rest(
    site: &Arc<Site>,
    (login, user): (&str, u64),
    asked: &str,
    form: Option<&str>,
) -> (StatusCode, String) {
    let cookie = logged_in(site, login).await;
    let nonce = nonce_of(site, &cookie, user, "wp_rest").await;
    let method = if form.is_some() { "POST" } else { "GET" };
    let asked = Request::builder()
        .method(method)
        .uri(asked)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(header::COOKIE, cookie)
        .header("x-wp-nonce", nonce);
    let body = Body::from(form.unwrap_or_default().to_string());
    answered(site, asked.body(body).unwrap()).await
}

/// The option `ext_ran`, where the extension keeps the actions it saw.
async fn ran(db: &hyscribe_config::Database) -> String {
    let reader = hyscribe_db::Db::connect(db).await.unwrap();
    let ran = reader.option("ext_ran").await.unwrap();
    String::from_utf8(ran.unwrap_or_default()).unwrap()
}

/// The `post_password_required` callbacks decide wherever PHP asks: a posted
/// comment, the REST API's contents, excerpts, classes and comments, the
/// stickiness of a post, the content abilities, pages, embeds and feeds, and
/// hs-admin's counts, comments and excerpts.
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_asks_for_passwords_as_php_s_plugin_does() {
    let _saves = SAVES.lock().await;
    let golden = include_str!("../../tests/golden/extension-password.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let [state, way, asked, status, kept] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let db = stored_with(CONTENT, state, "-").await;
        let dir = tempfile::tempdir().unwrap();
        let site = Arc::new(extended(&db, dir.path()).await);
        let who = match way {
            "contributor" => ("contributor", 703),
            _ => ("admin", 1),
        };
        let is_rest = asked.contains("rest_route");
        let (code, body) = match way {
            "visitor" => page(&site, asked, "").await,
            "form" => commented(&site, asked).await,
            "sticky" => {
                let asked =
                    format!("/?rest_route=/wp/v2/posts/{asked}&_fields=sticky,content.rendered");
                rest(&site, who, &asked, Some("sticky=1")).await
            }
            _ if is_rest => rest(&site, who, asked, None).await,
            _ => {
                let cookie = logged_in(&site, who.0).await;
                let asked = asked
                    .replace("/wp-admin/index.php", "/hs-admin/")
                    .replace("/wp-admin/", "/hs-admin/")
                    .replace(".php", "");
                page(&site, &asked, &cookie).await
            }
        };
        let ours = match way {
            "form" => ran(&db).await,
            "sticky" => body,
            _ if is_rest => body,
            _ => parts(&body),
        };
        let php = String::from_utf8(hyscribe_testkit::unhex(kept)).unwrap();
        if code.as_str() != status || ours != php {
            failures.push(format!(
                "{state} {way} {asked}: {code}\n  php:  {php}\n  ours: {ours}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), 104);
}

/// A callback that does not run to its end has the post ask for a password
/// even of who gave it or may edit it, and one that answers an error leaves
/// core's own answer.
#[tokio::test(flavor = "multi_thread")]
async fn a_filter_that_did_not_run_to_its_end_asks_for_the_password() {
    let _saves = SAVES.lock().await;
    let read = "/?rest_route=/wp/v2/posts/1&_fields=content.rendered";
    let given = "/?rest_route=/wp/v2/posts/7701&password=secret&_fields=content.rendered";
    let edited = "/?rest_route=/wp/v2/posts/7701&context=edit&_fields=content.rendered";
    let said = "/?rest_route=/wp/v2/comments/1&_fields=content";
    let closed = "{\"content\":{\"rendered\":\"\"}}";
    for (state, asks) in [("pass-traps", true), ("pass-fails", false)] {
        let db = stored_with(CONTENT, state, "-").await;
        let dir = tempfile::tempdir().unwrap();
        let site = async || Arc::new(extended(&db, dir.path()).await);
        assert_eq!(page(&site().await, read, "").await.1 == closed, asks);
        assert_eq!(page(&site().await, given, "").await.1 == closed, asks);
        let (_, shown) = rest(&site().await, ("admin", 1), edited, None).await;
        assert_eq!(shown == closed, asks, "{shown}");
        let status = match asks {
            true => StatusCode::UNAUTHORIZED,
            false => StatusCode::OK,
        };
        assert_eq!(page(&site().await, said, "").await.0, status);
        let status = match asks {
            true => StatusCode::OK,
            false => StatusCode::FOUND,
        };
        assert_eq!(commented(&site().await, "1").await.0, status);
        let (code, body) = commented(&site().await, "7701").await;
        assert_eq!((code, body.as_str()), (StatusCode::OK, ""));
    }
}
