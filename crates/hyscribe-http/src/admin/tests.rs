// SPDX-License-Identifier: AGPL-3.0-or-later

//! These tests read the default install fixture from a live MariaDB:
//! start it with `reference/default-install/db.sh up`.

use axum::body::Body;
use hyscribe_config::Secret;
use tower::ServiceExt;

use super::saves::tests::{AFTER, ANSWERS, CASES, asked, case_row, hs};
use super::*;
use crate::router;
use crate::tests::{oracle_site, saves_changed};

async fn get(site: &Arc<Site>, uri: &str, host: &str, cookie: &str) -> Response {
    let mut request = axum::http::Request::builder()
        .uri(uri)
        .header(header::HOST, host);
    if !cookie.is_empty() {
        request = request.header(header::COOKIE, cookie);
    }
    router(Arc::clone(site))
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

pub(super) fn location(response: &Response) -> &str {
    response
        .headers()
        .get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap()
}

pub(crate) fn salted(site: Site) -> Site {
    let names = [
        "AUTH_KEY",
        "AUTH_SALT",
        "SECURE_AUTH_KEY",
        "SECURE_AUTH_SALT",
        "LOGGED_IN_KEY",
        "LOGGED_IN_SALT",
        "NONCE_KEY",
        "NONCE_SALT",
    ];
    site.with_salts(
        names
            .iter()
            .map(|name| (*name, Secret::new(*name)))
            .collect(),
    )
}

/// A visitor is sent to log in and back, as PHP sends them (here under
/// HyScribe's URLs).
#[tokio::test(flavor = "multi_thread")]
async fn visitors_are_sent_to_log_in() {
    let site = oracle_site().await;
    let login = "http://127.0.0.1:8081/hs-login?redirect_to=";
    for (uri, host, back) in [
        (
            "/hs-admin/",
            "127.0.0.1:8081",
            "http%3A%2F%2F127.0.0.1%3A8081%2Fhs-admin%2F",
        ),
        (
            "/hs-admin/edit?post_type=page&x=%22a%20b",
            "127.0.0.1:8081",
            "http%3A%2F%2F127.0.0.1%3A8081%2Fhs-admin%2Fedit%3Fpost_type%3Dpage%26x%3D%2522a%2520b",
        ),
        (
            "/hs-admin/",
            "other.test:9",
            "http%3A%2F%2Fother.test%3A9%2Fhs-admin%2F",
        ),
    ] {
        let response = get(&site, uri, host, "").await;
        assert_eq!(response.status(), StatusCode::FOUND, "{uri}");
        assert_eq!(location(&response), format!("{login}{back}&reauth=1"));
        let headers = response.headers();
        assert_eq!(headers.get("x-redirect-by").unwrap(), "WordPress");
        assert_eq!(
            headers.get(header::EXPIRES).unwrap(),
            "Wed, 11 Jan 1984 05:00:00 GMT"
        );
    }
}

/// The dashboard `php` recorded in 2026, whose post of that year
/// `wp_dashboard_recent_posts()` dates with the year in any later one.
fn of_last_year(php: &str) -> String {
    php.replace("<span>Oct 27th, ", "<span>Oct 27th 2026, ")
}

/// A logged in user sees the ported screens, and a 501 for the others; an
/// https site asks for its secure cookie and sends visitors back over HTTPS.
#[tokio::test(flavor = "multi_thread")]
async fn logged_in_users_are_let_in() {
    let dir = tempfile::tempdir().unwrap();
    let site = Arc::try_unwrap(oracle_site().await).unwrap();
    let site =
        Arc::new(salted(site).with_sessions(hyscribe_auth::sessions::Sessions::new(dir.path())));
    let login = axum::http::Request::builder()
        .method("POST")
        .uri("/hs-login")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from("log=admin&pwd=reference-only-password"))
        .unwrap();
    let response = router(Arc::clone(&site)).oneshot(login).await.unwrap();
    let all: Vec<String> = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|c| c.to_str().unwrap().split(';').next().unwrap().to_string())
        .collect();
    let auth = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .nth(1)
        .unwrap();
    let auth = auth
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let response = get(&site, "/hs-admin/edit?detached=1", "127.0.0.1:8081", &auth).await;
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    let response = get(
        &site,
        "/hs-admin/edit-tags?taxonomy=nav_menu",
        "127.0.0.1:8081",
        &auth,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    // A page past the last goes to the last.
    let response = get(&site, "/hs-admin/edit?paged=9", "127.0.0.1:8081", &auth).await;
    assert_eq!(response.status(), StatusCode::FOUND);
    assert_eq!(location(&response), "/hs-admin/edit?paged=1");
    let response = get(&site, "/hs-admin/site-editor", "127.0.0.1:8081", &auth).await;
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    let cookies = all.join("; ");
    let page = page_of(get(&site, "/hs-admin/edit", "127.0.0.1:8081", &cookies).await).await;
    let php = golden("administrator\tedit.php\t");
    assert_eq!(with_values(&php, &page), page);
    // A page of categories past the last goes to the last.
    let response = get(
        &site,
        "/hs-admin/edit-tags?taxonomy=category&paged=4",
        "127.0.0.1:8081",
        &auth,
    )
    .await;
    assert_eq!(response.status(), StatusCode::FOUND);
    assert_eq!(
        location(&response),
        "/hs-admin/edit-tags?taxonomy=category&paged=1"
    );
    // The comments, and their arguments not ported yet.
    let page =
        page_of(get(&site, "/hs-admin/edit-comments", "127.0.0.1:8081", &cookies).await).await;
    let list = include_str!("../../../hyscribe-admin/tests/golden/comments-list.tsv");
    let row = list
        .lines()
        .find(|l| l.starts_with("default\tadministrator\t"))
        .unwrap();
    let php = hyscribe_testkit::unhex(row.rsplit('\t').next().unwrap());
    let php = hyscribe_testkit::hs_admin_page(&String::from_utf8(php).unwrap());
    let (php, page) = (
        hyscribe_testkit::settled_page(&php),
        hyscribe_testkit::settled_page(&page),
    );
    assert_eq!(with_values(&php, &page), page);
    // A view and a post's comments, as PHP lists them.
    for query in ["comment_status=moderated", "p=1"] {
        let path = format!("/hs-admin/edit-comments?{query}");
        let page = page_of(get(&site, &path, "127.0.0.1:8081", &cookies).await).await;
        let row = list
            .lines()
            .find(|l| l.starts_with(&format!("default?{query}\tadministrator\t")))
            .unwrap();
        let php = hyscribe_testkit::unhex(row.rsplit('\t').next().unwrap());
        let php = hyscribe_testkit::hs_admin_page(&String::from_utf8(php).unwrap());
        let (php, page) = (
            hyscribe_testkit::settled_page(&php),
            hyscribe_testkit::settled_page(&page),
        );
        assert_eq!(with_values(&php, &page), page, "{query}");
    }
    let path = "/hs-admin/edit-comments?comment_status=trash&user_id=1&paged=1";
    let page = page_of(get(&site, path, "127.0.0.1:8081", &cookies).await).await;
    assert!(page.contains("No comments found in Trash."));
    // A page past the last goes to the last.
    let path = "/hs-admin/edit-comments?paged=5";
    let response = get(&site, path, "127.0.0.1:8081", &cookies).await;
    assert_eq!(response.status(), StatusCode::FOUND);
    assert_eq!(
        response.headers()[header::LOCATION],
        "/hs-admin/edit-comments?paged=1"
    );
    // Searched, filtered by type and sorted in the extended view.
    let path = "/hs-admin/edit-comments?s=WordPress&comment_type=comment&orderby=comment_author&order=asc&mode=excerpt";
    let page = page_of(get(&site, path, "127.0.0.1:8081", &cookies).await).await;
    assert!(page.contains("Search results for: <strong>WordPress</strong>"));
    assert!(page.contains("id='comment-1'") && page.contains("row-actions visible"));
    for path in [
        "/hs-admin/edit-comments?same=999",
        "/hs-admin/edit-comments?approved[]=1",
        "/hs-admin/edit-comments?x=1",
        "/hs-admin/edit-comments?orderby=meta_value",
        "/hs-admin/edit-comments?comment_status[]=x",
        "/hs-admin/edit-comments?comment_status=%FF",
    ] {
        let response = get(&site, path, "127.0.0.1:8081", &auth).await;
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED, "{path}");
    }
    // The users.
    let page = page_of(get(&site, "/hs-admin/users", "127.0.0.1:8081", &cookies).await).await;
    let list = include_str!("../../../hyscribe-admin/tests/golden/users-list.tsv");
    let row = list
        .lines()
        .find(|l| l.starts_with("default\tadministrator\t"))
        .unwrap();
    let php = hyscribe_testkit::unhex(row.rsplit('\t').next().unwrap());
    let php = unviewed(&hyscribe_testkit::hs_admin_page(
        &String::from_utf8(php).unwrap(),
    ));
    assert_eq!(with_values(&php, &page), page);
    let path = "/hs-admin/users?role=editor&s=admin&orderby=post_count&order=desc";
    let page = page_of(get(&site, path, "127.0.0.1:8081", &cookies).await).await;
    assert!(page.contains("No users found.") && page.contains("<strong>admin</strong>"));
    let path = "/hs-admin/users?role=none";
    let page = page_of(get(&site, path, "127.0.0.1:8081", &cookies).await).await;
    assert!(page.contains("id='user-1'"));
    // Only a role filter names its meta clauses.
    let path = "/hs-admin/users?role=none&orderby=mt1";
    let response = get(&site, path, "127.0.0.1:8081", &cookies).await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = get(&site, "/hs-admin/users?paged=5", "127.0.0.1:8081", &cookies).await;
    assert_eq!(location(&response), "/hs-admin/users?paged=1");
    for path in [
        "/hs-admin/users?orderby=meta_value",
        "/hs-admin/users?role=editor&orderby=mt1",
        "/hs-admin/users?s=%FF",
        "/hs-admin/users?role[]=editor",
        "/hs-admin/users?update[]=add",
        "/hs-admin/users?x=1",
    ] {
        let response = get(&site, path, "127.0.0.1:8081", &auth).await;
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED, "{path}");
    }
    // The profile, with the session this request has.
    let page = page_of(get(&site, "/hs-admin/profile", "127.0.0.1:8081", &cookies).await).await;
    let list = include_str!("../../../hyscribe-admin/tests/golden/profile.tsv");
    let row = list
        .lines()
        .find(|l| l.starts_with("sessions1\tadministrator\t"))
        .unwrap();
    let php = hyscribe_testkit::unhex(row.rsplit('\t').next().unwrap());
    let php = hyscribe_testkit::hs_admin_page(&String::from_utf8(php).unwrap());
    let page = masked(&page);
    assert_eq!(with_values(&php, &page), page);
    // A second session offers to end the others.
    let origin = hyscribe_auth::sessions::Origin {
        ip: b"",
        ua: b"",
        login: now(),
    };
    let sessions = site.sessions.as_ref().unwrap();
    sessions.create(1, now() + 3600, &origin).unwrap();
    let page = page_of(get(&site, "/hs-admin/profile", "127.0.0.1:8081", &cookies).await).await;
    assert!(page.contains(
        "id=\"destroy-sessions\" aria-describedby=\"sessions-description\">Log Out Everywhere Else"
    ));
    // After a save; a profile's referer is not ported.
    let page = page_of(
        get(
            &site,
            "/hs-admin/profile?updated=1&error=x",
            "127.0.0.1:8081",
            &cookies,
        )
        .await,
    )
    .await;
    assert!(page.contains("<p><strong>Profile updated.</strong></p></div><div class=\"notice notice-error\"><p></p></div>"));
    let path = "/hs-admin/user-new?update=add&user_id=1";
    let page = page_of(get(&site, path, "127.0.0.1:8081", &cookies).await).await;
    assert!(page.contains(
        "class=\"notice is-dismissible updated\" id=\"message\"><p>User added.</p></div>"
    ));
    assert!(page.contains("var userProfileL10n = {\"user_id\":\"1\""));
    // The profile of the user asked for, with the referer kept.
    let path = "/hs-admin/profile?user_id=1&wp_http_referer=%2Fhs-admin%2Fusers";
    let page = page_of(get(&site, path, "127.0.0.1:8081", &cookies).await).await;
    assert!(page.contains("name=\"wp_http_referer\" value=\"/hs-admin/users\""));
    assert!(page.contains("\t\t\t\tProfile\t\t\t</h1>"));
    // The Discussion, Media, Permalinks and Privacy settings, without
    // their arguments and actions.
    let list = include_str!("../../../hyscribe-admin/tests/golden/settings-more.tsv");
    let today = |format| hyscribe_render::date::format_unix(format, now(), Zone::Utc);
    for file in [
        "options-discussion",
        "options-media",
        "options-permalink",
        "options-privacy",
    ] {
        let path = format!("/hs-admin/{file}");
        let page = page_of(get(&site, &path, "127.0.0.1:8081", &cookies).await).await;
        let row = list
            .lines()
            .find(|l| l.starts_with(&format!("default\t{file}.php\tadministrator\t")))
            .unwrap();
        let php = hyscribe_testkit::unhex(row.rsplit('\t').next().unwrap());
        let php = hyscribe_testkit::hs_admin_page(&String::from_utf8(php).unwrap())
            .replace("%ymd%", &today("Y/m/d"))
            .replace("%ym%", &today("Y/m"));
        assert_eq!(with_values(&php, &page), page, "{file}");
        if file == "options-privacy" {
            // The Privacy screen's Policy Guide tab is ported.
            let page = page_of(
                get(
                    &site,
                    &format!("{path}?tab=policyguide"),
                    "127.0.0.1:8081",
                    &cookies,
                )
                .await,
            )
            .await;
            assert!(page.contains("<title>Privacy Policy Guide"), "{file}");
            assert!(
                page.contains("Copy suggested policy text from WordPress."),
                "{file}"
            );
        } else {
            let response = get(
                &site,
                &format!("{path}?tab=policyguide"),
                "127.0.0.1:8081",
                &auth,
            )
            .await;
            assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED, "{file}");
        }
        let form = axum::http::Request::builder()
            .method("POST")
            .uri(&path)
            .header(header::HOST, "127.0.0.1:8081")
            .header(header::COOKIE, &cookies)
            .body(Body::from("action=create-privacy-page"))
            .unwrap();
        let response = router(Arc::clone(&site)).oneshot(form).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED, "{file}");
    }
    // Themes and the Tools screens, without their arguments and actions;
    // Plugins, Site Health and the site editor are not ported.
    let list = include_str!("../../../hyscribe-admin/tests/golden/appearance.tsv");
    let cron = site.option("cron");
    let message = hyscribe_admin::appearance::auto_update_message(cron.as_bytes(), now());
    for file in [
        "themes",
        "import",
        "export",
        "export-personal-data",
        "erase-personal-data",
    ] {
        let path = format!("/hs-admin/{file}");
        let page = page_of(get(&site, &path, "127.0.0.1:8081", &cookies).await).await;
        let row = list
            .lines()
            .find(|l| l.starts_with(&format!("default\t{file}.php\tadministrator\t")))
            .unwrap();
        let php = hyscribe_testkit::unhex(row.rsplit('\t').next().unwrap());
        let php = hyscribe_testkit::hs_admin_page(&String::from_utf8(php).unwrap())
            .replace("%auto-update%", &message);
        assert_eq!(with_values(&php, &page), page, "{file}");
        let response = get(&site, &format!("{path}?x=1"), "127.0.0.1:8081", &auth).await;
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED, "{file}");
    }
    // The request lists searched, which finds none here.
    for file in ["export-personal-data", "erase-personal-data"] {
        let path = format!(
            "/hs-admin/{file}?s=nobody&filter-status=request-pending&orderby=requester&order=asc&paged=1"
        );
        let page = page_of(get(&site, &path, "127.0.0.1:8081", &cookies).await).await;
        assert!(page.contains("name=\"s\" value=\"nobody\""), "{file}");
        let path = format!("/hs-admin/{file}?s[]=nobody");
        let response = get(&site, &path, "127.0.0.1:8081", &cookies).await;
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED, "{file}");
    }
    for path in [
        "/hs-admin/plugins?s=x",
        "/hs-admin/site-health?tab=status",
        "/hs-admin/site-editor",
        "/hs-admin/site-editor?p=%2Fpage",
    ] {
        let response = get(&site, path, "127.0.0.1:8081", &auth).await;
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED, "{path}");
    }
    // A link to a screen not ported shows a page saying so, which a browser
    // does not save as a file: the editors.
    for path in ["/hs-admin/theme-editor", "/hs-admin/plugin-editor"] {
        let response = get(&site, path, "127.0.0.1:8081", &cookies).await;
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED, "{path}");
        let kind = &response.headers()[header::CONTENT_TYPE];
        assert_eq!(kind, "text/html; charset=UTF-8", "{path}");
        let page = page_of(response).await;
        assert!(
            page.contains("<title>Not handled by HyScribe</title>"),
            "{path}"
        );
    }
    // Updates is refused as PHP refuses it where no one may update, with or
    // without an action.
    for path in [
        "/hs-admin/update-core",
        "/hs-admin/update-core?action=upgrade-core",
    ] {
        let response = get(&site, path, "127.0.0.1:8081", &cookies).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{path}");
        let page = page_of(response).await;
        let row = list
            .lines()
            .find(|l| l.starts_with("default\tupdate-core.php\tadministrator\t"))
            .unwrap();
        let php = hyscribe_testkit::unhex(row.rsplit('\t').next().unwrap());
        let php = String::from_utf8(php).unwrap();
        assert_eq!(page, php.strip_prefix("403\t").unwrap(), "{path}");
    }
    // Add User, as PHP showed it.
    let page = page_of(get(&site, "/hs-admin/user-new", "127.0.0.1:8081", &cookies).await).await;
    let php = edit_golden("u3\tuser-new.php\tadministrator\t");
    let page = masked(&page);
    assert_eq!(with_values(&php, &page), page);
    // The administrator's own profile through `user-edit.php`.
    let path = "/hs-admin/user-edit?user_id=1&wp_http_referer=%2Fhs-admin%2Fusers";
    let page = page_of(get(&site, path, "127.0.0.1:8081", &cookies).await).await;
    assert!(page.contains("name=\"wp_http_referer\" value=\"/hs-admin/users\""));
    assert!(page.contains("var userProfileL10n = {\"user_id\":\"1\""));
    // Author archives are off in the fixture, so no View User node.
    assert!(!page.contains("id='wp-admin-bar-view'"));
    let response = get(
        &site,
        "/hs-admin/user-edit?user_id=9",
        "127.0.0.1:8081",
        &auth,
    )
    .await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert!(page_of(response).await.contains("Invalid user ID."));
    // The Settings screens; General, whose dates are now's, by its parts.
    let settings = include_str!("../../../hyscribe-admin/tests/golden/settings.tsv");
    for screen in ["writing", "reading"] {
        let path = format!("/hs-admin/options-{screen}");
        let page = page_of(get(&site, &path, "127.0.0.1:8081", &cookies).await).await;
        let start = format!("default\tadministrator\t{screen}\t");
        let row = settings.lines().find(|l| l.starts_with(&start)).unwrap();
        let php = hyscribe_testkit::unhex(row.rsplit('\t').next().unwrap());
        let php = hyscribe_testkit::hs_admin_page(&String::from_utf8(php).unwrap());
        assert_eq!(with_values(&php, &page), page, "{screen}");
    }
    let page = page_of(
        get(
            &site,
            "/hs-admin/options-general",
            "127.0.0.1:8081",
            &cookies,
        )
        .await,
    )
    .await;
    assert!(page.contains("<h1>General Settings</h1>"));
    assert!(page.contains(
        "value=\"http://127.0.0.1:8081\" disabled='disabled' class=\"regular-text code disabled\""
    ));
    for path in [
        "/hs-admin/user-edit?user_id=1&updated[]=1",
        "/hs-admin/user-edit?user_id=1&x=1",
        "/hs-admin/user-edit?user_id[]=1",
        "/hs-admin/user-edit?user_id=%FF",
        "/hs-admin/profile?x=1",
        "/hs-admin/user-new?update=add&x=1",
        "/hs-admin/user-new?update[]=add",
        "/hs-admin/user-new?update=%FF",
        "/hs-admin/options-writing?x",
        "/hs-admin/options-reading?settings-updated=1&x",
    ] {
        let response = get(&site, path, "127.0.0.1:8081", &auth).await;
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED, "{path}");
    }
    // No form is saved yet.
    let post = axum::http::Request::builder()
        .method("POST")
        .uri("/hs-admin/user-edit?user_id=1")
        .header(header::HOST, "127.0.0.1:8081")
        .header(header::COOKIE, &cookies)
        .body(Body::from("action=update"))
        .unwrap();
    let response = router(Arc::clone(&site)).oneshot(post).await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    // The categories.
    let path = "/hs-admin/edit-tags?taxonomy=category";
    let page = page_of(get(&site, path, "127.0.0.1:8081", &cookies).await).await;
    let list = include_str!("../../../hyscribe-admin/tests/golden/terms-list.tsv");
    let row = list
        .lines()
        .find(|l| l.starts_with("default?taxonomy=category\tadministrator\t"))
        .unwrap();
    let php = hyscribe_testkit::unhex(row.rsplit('\t').next().unwrap());
    let php = hyscribe_testkit::hs_admin_page(&String::from_utf8(php).unwrap());
    assert_eq!(with_values(&php, &page), page);
    // The pages, as a tree.
    let path = "/hs-admin/edit?post_type=page";
    let page = page_of(get(&site, path, "127.0.0.1:8081", &cookies).await).await;
    let list = include_str!("../../../hyscribe-admin/tests/golden/posts-list.tsv");
    let row = list
        .lines()
        .find(|l| l.starts_with("default?post_type=page\tadministrator\t"))
        .unwrap();
    let php = hyscribe_testkit::unhex(row.rsplit('\t').next().unwrap());
    let php = hyscribe_testkit::hs_admin_page(&String::from_utf8(php).unwrap());
    assert_eq!(with_values(&php, &page), page);
    // The lists as an action sends users back to them, with its notices; a
    // request that makes PHP fail part way is not ported.
    let notices = include_str!("../../../hyscribe-admin/tests/golden/notices.tsv");
    for row in notices.lines() {
        let f: Vec<&str> = row.split('\t').collect();
        let file = f[1].split('?').next().unwrap();
        let lists = [
            "edit.php",
            "edit-tags.php",
            "edit-comments.php",
            "users.php",
        ];
        if f[0] != "default" || f[2] != "administrator" || !lists.contains(&file) {
            continue;
        }
        let path = hyscribe_testkit::hs_admin_page(&format!("/wp-admin/{}", f[1]));
        let response = get(&site, &path, "127.0.0.1:8081", &cookies).await;
        let php = String::from_utf8(hyscribe_testkit::unhex(f[3])).unwrap();
        if php.contains("There has been a critical error") {
            assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED, "{path}");
            continue;
        }
        let page = hyscribe_testkit::settled_page(&page_of(response).await);
        let php = unviewed(&hyscribe_testkit::hs_admin_page(&php));
        let php = hyscribe_testkit::settled_page(&php);
        assert_eq!(with_values(&php, &page), page, "{path}");
    }
    // The settings cookie the admin's scripts keep chooses the view.
    let extended = format!("{cookies}; wp-settings-1=posts_list_mode%3Dexcerpt");
    let page = page_of(get(&site, "/hs-admin/edit", "127.0.0.1:8081", &extended).await).await;
    assert!(page.contains("table-view-excerpt"));
    // The dashboard, as PHP showed it to a user who had no auto-draft yet.
    for path in ["/hs-admin/", "/hs-admin/index"] {
        let page = page_of(get(&site, path, "127.0.0.1:8081", &cookies).await).await;
        let php = golden("administrator\tindex.php\t").replace("%auto-draft%", "");
        let php = of_last_year(&php);
        let php = php.replace("/hs-admin/index\"", &format!("{path}\""));
        assert_eq!(with_values(&php, &page), page, "{path}");
    }
    let response = get(
        &site,
        "/hs-admin/tools?message=1&x=2",
        "127.0.0.1:8081",
        &auth,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let headers = response.headers().clone();
    assert_eq!(headers.get(header::X_FRAME_OPTIONS).unwrap(), "SAMEORIGIN");
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    let page =
        page_of(get(&site, "/hs-admin/tools", "127.0.0.1:8081", &all.join("; ")).await).await;
    assert_eq!(
        with_values(&golden("administrator\ttools.php\t"), &page),
        page
    );
    // The page's nonces are the user's: its log out link logs them out.
    let at = page.find("action=logout&#038;_wpnonce=").unwrap() + 28;
    let nonce = page.get(at..at + 10).unwrap();
    let logout = format!("/hs-login?action=logout&_wpnonce={nonce}");
    let out = get(&site, &logout, "127.0.0.1:8081", &all.join("; ")).await;
    assert_eq!(out.status(), StatusCode::FOUND);
    assert!(body.contains("href=\"http://127.0.0.1:8081/hs-admin/tools?x=2\""));
    assert!(body.contains("<h2 class=\"title\">Categories and Tags Converter</h2>"));
    assert!(body.contains("/hs-login?action=logout&#038;_wpnonce="));
    let db = hyscribe_db::Db::connect(&hyscribe_testkit::fixture_database())
        .await
        .unwrap();
    let url = "https://127.0.0.1:8081";
    let secure = Arc::new(
        Site::load(db, Some(url.into()), Some(url.into()))
            .await
            .unwrap(),
    );
    let response = get(&secure, "/hs-admin/", "127.0.0.1:8081", &auth).await;
    assert_eq!(
        location(&response),
        "https://127.0.0.1:8081/hs-login?redirect_to=https%3A%2F%2F127.0.0.1%3A8081%2Fhs-admin%2F&reauth=1"
    );
    // A user whose `use_ssl` is on goes over HTTPS.
    let teapot = || crate::login::response(StatusCode::IM_A_TEAPOT, Vec::new(), Vec::new());
    let response = admitted(false, true, b"example.test/hs-admin/", teapot);
    assert_eq!(location(&response), "https://example.test/hs-admin/");
    assert_eq!(
        admitted(true, true, b"x", teapot).status(),
        StatusCode::IM_A_TEAPOT
    );
    assert_eq!(
        admitted(false, false, b"x", teapot).status(),
        StatusCode::IM_A_TEAPOT
    );
}

/// The fixture's installation, with the oracle's upload limit, 2 MB, which
/// the goldens print.
pub(crate) fn oracle_install() -> Install {
    Install {
        binary: "/srv/hyscribe/hyscribe".into(),
        upload_max_size: 2 << 20,
        database_user: "wordpress".into(),
        database_name: "wordpress".into(),
        charset: "utf8mb4".into(),
    }
}

/// `database` seen from the oracle's address, with a login for `admin`:
/// the site and its cookies.
pub(crate) async fn logged_in(database: &str, dir: &std::path::Path) -> (Arc<Site>, String) {
    logged_in_at(database, dir, "http://127.0.0.1:8081").await
}

/// [`logged_in`] with `url` as the home and site URLs, a folder's included.
pub(crate) async fn logged_in_at(
    database: &str,
    dir: &std::path::Path,
    url: &str,
) -> (Arc<Site>, String) {
    logged_in_with(database, dir, url, None).await
}

/// [`logged_in_at`] for an owner whose `.env` gives administrators unfiltered
/// HTML where `open` is set.
pub(crate) async fn logged_in_with(
    database: &str,
    dir: &std::path::Path,
    url: &str,
    open: Option<hyscribe_config::Constants>,
) -> (Arc<Site>, String) {
    let config = hyscribe_config::Database {
        name: database.into(),
        ..hyscribe_testkit::fixture_database()
    };
    let db = hyscribe_db::Db::connect(&config).await.unwrap();
    let path = format!(
        "{}/hs-login",
        url.split_once("8081").map_or("", |(_, path)| path)
    );
    let url = Some(url.to_string());
    let site = Site::load(db, url.clone(), url).await.unwrap();
    let site = site.with_install(oracle_install());
    let site = match open {
        Some(constants) => site.with_constants(constants),
        None => site,
    };
    let site = Arc::new(salted(site).with_sessions(hyscribe_auth::sessions::Sessions::new(dir)));
    let login = axum::http::Request::builder()
        .method("POST")
        .uri(path)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from("log=admin&pwd=reference-only-password"))
        .unwrap();
    let response = router(Arc::clone(&site)).oneshot(login).await.unwrap();
    let cookies: Vec<String> = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|c| c.to_str().unwrap().split(';').next().unwrap().to_string())
        .collect();
    (site, cookies.join("; "))
}

/// The administrator's Media screens of `reference/media/golden.sh` over
/// the default install and the Theme Test Data, as the database gives
/// them; a POST or an action answers 501.
#[tokio::test(flavor = "multi_thread")]
async fn media_screens_are_php_s() {
    let dir = tempfile::tempdir().unwrap();
    let mut pages = 0;
    for (database, golden) in [
        (
            "wordpress",
            include_str!("../../../hyscribe-admin/tests/golden/media.tsv"),
        ),
        (
            "wordpress_ttd",
            include_str!("../../../hyscribe-admin/tests/golden/media-ttd.tsv"),
        ),
    ] {
        let (site, cookies) = logged_in(database, dir.path()).await;
        for line in golden.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            if f[0] != "default" || f[2] != "administrator" {
                continue;
            }
            let (file, query) = f[1].split_once('?').unwrap_or((f[1], ""));
            let path = format!("/hs-admin/{}?{query}", file.trim_end_matches(".php"));
            let path = path.trim_end_matches('?');
            let response = get(&site, path, "127.0.0.1:8081", &cookies).await;
            let page = match response.status() {
                StatusCode::FOUND => format!("302\t{}", location(&response)),
                _ => page_of(response).await,
            };
            pages += 1;
            // The fixture's pages are kept as hashes, every nonce masked;
            // the database breaks the ties of sorts by author or parent, and
            // of the search for jpg's dates, as it goes, so their rows are left out.
            if let [_, _, _, _, hash] = f[..] {
                let page = masked_nonces(&page);
                let tied = ["orderby=author", "orderby=parent", "s=jpg"];
                let page = if tied.iter().any(|tie| query.contains(tie)) {
                    let start = page.find("<tbody id=\"the-list\"").unwrap();
                    let end = page.find("\t</tbody>").unwrap();
                    format!("{}{}", page.get(..start).unwrap(), page.get(end..).unwrap())
                } else {
                    page
                };
                assert_eq!(sha256(&page), hash, "{database} {path}");
                continue;
            }
            let php = hyscribe_testkit::unhex(f[3]);
            let php = hyscribe_testkit::hs_admin_page(&String::from_utf8(php).unwrap());
            assert_eq!(with_values(&php, &page), page, "{database} {path}");
        }
        for path in [
            "/hs-admin/upload?mode=list&p=1",
            "/hs-admin/upload?mode=list&cat=1",
            "/hs-admin/upload?x[]=1",
            "/hs-admin/media-new?post_id[]=1",
        ] {
            let response = get(&site, path, "127.0.0.1:8081", &cookies).await;
            assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED, "{path}");
        }
        let post = axum::http::Request::builder()
            .method("POST")
            .uri("/hs-admin/media-new")
            .header(header::HOST, "127.0.0.1:8081")
            .header(header::COOKIE, &cookies)
            .body(Body::from("html-upload=Upload"))
            .unwrap();
        let response = router(Arc::clone(&site)).oneshot(post).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    }
    assert_eq!(pages, 64);
}

/// Searches of the Theme Test Data's posts in `reference/posts-list/golden.sh`,
/// which find its password protected post for a logged in user.
#[tokio::test(flavor = "multi_thread")]
async fn searches_find_protected_posts() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress_ttd", dir.path()).await;
    let golden = include_str!("../../../hyscribe-admin/tests/golden/posts-list-ttd.tsv");
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let path = format!("/hs-admin/edit{}", f[0].trim_start_matches("default"));
        let page = page_of(get(&site, &path, "127.0.0.1:8081", &cookies).await).await;
        assert!(page.contains("id=\"post-1168\""), "{path}");
        assert_eq!(sha256(&masked_nonces(&page)), f[3], "{path}");
    }
}

/// The attachment edit screen of `reference/attachment-edit/golden.sh`
/// where the database holds no edit lock: a missing post is PHP's `404`;
/// an attachment, whose view would write the user's lock, another post
/// and any other argument answer 501, with a referer sent or not, but for
/// taking the lock over, which PHP refuses without its nonce.
#[tokio::test(flavor = "multi_thread")]
async fn attachment_edit_screen_is_php_s() {
    let dir = tempfile::tempdir().unwrap();
    let golden = include_str!("../../../hyscribe-admin/tests/golden/attachment-edit.tsv");
    let missing = golden.lines().next().unwrap().split('\t').nth(3).unwrap();
    let missing = String::from_utf8(hyscribe_testkit::unhex(missing)).unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let response = get(
        &site,
        "/hs-admin/post?post=9999&action=edit",
        "127.0.0.1:8081",
        &cookies,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(format!("404\t{}", page_of(response).await), missing);
    let (site, cookies) = logged_in("wordpress_ttd", dir.path()).await;
    for path in [
        "/hs-admin/post?post=611&action=edit",
        "/hs-admin/post?post=555&action=edit",
        "/hs-admin/post?post=0&action=edit",
        "/hs-admin/post?post=611",
        "/hs-admin/post?post[]=611&action=edit",
    ] {
        let response = get(&site, path, "127.0.0.1:8081", &cookies).await;
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED, "{path}");
    }
    let taking = "/hs-admin/post?post=611&action=edit&get-post-lock=1";
    let response = get(&site, taking, "127.0.0.1:8081", &cookies).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let request = axum::http::Request::builder()
        .uri("/hs-admin/post?post=611&action=edit")
        .header(header::HOST, "127.0.0.1:8081")
        .header(header::COOKIE, &cookies)
        .header(header::REFERER, "http://127.0.0.1:8081/hs-admin/upload")
        .body(Body::empty())
        .unwrap();
    let response = router(Arc::clone(&site)).oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
}

/// The block editor's screens of `reference/post-edit/golden.sh`: PHP's
/// refusals and the redirect of attachments; the editor's page, which
/// writes the auto-draft or the edit lock, answers 501.
#[tokio::test(flavor = "multi_thread")]
async fn the_block_editor_s_refusals() {
    let dir = tempfile::tempdir().unwrap();
    let golden = include_str!("../../../hyscribe-admin/tests/golden/post-edit.tsv");
    let invalid = golden
        .lines()
        .find(|line| line.starts_with("default\tpost-new.php?post_type=nope\tadministrator\t"))
        .unwrap();
    let invalid = hyscribe_testkit::unhex(invalid.rsplit('\t').next().unwrap());
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let response = get(
        &site,
        "/hs-admin/post-new?post_type=nope",
        "127.0.0.1:8081",
        &cookies,
    )
    .await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let page = page_of(response).await;
    assert_eq!(format!("500\t{page}").into_bytes(), invalid);
    let response = get(
        &site,
        "/hs-admin/post-new?post_type=attachment",
        "127.0.0.1:8081",
        &cookies,
    )
    .await;
    assert_eq!(response.status(), StatusCode::FOUND);
    let location = &response.headers()[header::LOCATION];
    assert_eq!(location, "http://127.0.0.1:8081/hs-admin/media-new");
    for path in [
        "/hs-admin/post-new",
        "/hs-admin/post-new?post_type=page",
        "/hs-admin/post?post=1&action=edit",
        "/hs-admin/post?post=2&action=edit",
    ] {
        let response = get(&site, path, "127.0.0.1:8081", &cookies).await;
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED, "{path}");
    }
}

/// `page` with its nonces, ten hexadecimal digits standing alone, its time
/// and each HyScribe version it prints masked, as the hashed goldens hold them.
pub(super) fn masked_nonces(page: &str) -> String {
    let page = hyscribe_testkit::hyscribe_version(page, "%version%");
    let mut out = String::new();
    let mut word = String::new();
    for c in page.chars().chain(['\0']) {
        if c.is_ascii_alphanumeric() || c == '_' {
            word.push(c);
            continue;
        }
        let nonce = word.len() == 10 && word.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'));
        out.push_str(if nonce { "%nonce%" } else { &word });
        word.clear();
        out.push(c);
    }
    out.pop();
    let at = out.find("\"time\":\"").unwrap() + 8;
    let end = at + out.get(at..).unwrap().find('"').unwrap();
    format!(
        "{}%time%{}",
        out.get(..at).unwrap(),
        out.get(end..).unwrap()
    )
}

pub(crate) fn sha256(text: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A page of `reference/admin-page/golden.sh`, by its row's start, under
/// hs-admin's URLs.
fn golden(row: &str) -> String {
    let golden = include_str!("../../../hyscribe-admin/tests/golden/pages.tsv");
    let row = golden.lines().find(|l| l.starts_with(row)).unwrap();
    let page = hyscribe_testkit::unhex(row.rsplit('\t').next().unwrap());
    hyscribe_testkit::hs_admin_page(&String::from_utf8(page).unwrap())
}

/// A page of `reference/user-edit/golden.sh`, by its row's start, under
/// hs-admin's URLs.
fn edit_golden(row: &str) -> String {
    let golden = include_str!("../../../hyscribe-admin/tests/golden/user-edit.tsv");
    let row = golden.lines().find(|l| l.starts_with(row)).unwrap();
    let page = hyscribe_testkit::unhex(row.rsplit('\t').next().unwrap());
    hyscribe_testkit::hs_admin_page(&String::from_utf8(page).unwrap())
}

/// `page` with its generated password, escaped and the attribute's whole
/// value, masked as the goldens mask it.
pub(crate) fn masked(page: &str) -> String {
    let at = page.find("data-pw=\"").unwrap() + 9;
    let end = at + page.get(at..).unwrap().find('"').unwrap();
    assert!(end - at >= 24);
    format!(
        "{}%password%{}",
        page.get(..at).unwrap(),
        page.get(end..).unwrap()
    )
}

pub(crate) async fn page_of(response: Response) -> String {
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    String::from_utf8(body.to_vec()).unwrap()
}

/// `golden` with the ten characters `page` has where it has a nonce or time
/// placeholder: equal to `page` when the rest is.
pub(crate) fn with_values(golden: &str, page: &str) -> String {
    let mut out = String::new();
    let (mut golden, mut page) = (golden, page);
    let next = |golden: &str| {
        [golden.find("%nonce:"), golden.find("%time%")]
            .into_iter()
            .flatten()
            .min()
    };
    while let Some(at) = next(golden) {
        out.push_str(golden.get(..at).unwrap());
        let rest = golden.get(at + 1..).unwrap();
        out.push_str(page.get(at..at + 10).unwrap_or_default());
        golden = rest.get(rest.find('%').unwrap() + 1..).unwrap();
        page = page.get(at + 10..).unwrap_or_default();
    }
    out.push_str(golden);
    out
}

/// The site editor of `reference/site-editor/golden.sh`: the other roles'
/// refusals whatever the arguments, and the administrator's redirects and
/// refusals.
#[tokio::test(flavor = "multi_thread")]
async fn the_site_editor_s_redirects_and_refusals() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let handle = Handle::current();
    let golden = include_str!("../../tests/golden/site-editor.tsv");
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let path = format!("/hs-admin/site-editor{}", f[0]);
        let response = if f[1] == "administrator" {
            get(&site, &path, "127.0.0.1:8081", &cookies).await
        } else {
            let (site, handle) = (Arc::clone(&site), handle.clone());
            tokio::task::spawn_blocking(move || {
                let reads = LoginReads::new(&site, handle, now());
                let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
                let url = format!("http://h{path}");
                screen(
                    &admin,
                    "/hs-admin/site-editor",
                    &path,
                    &url,
                    "http://h",
                    &Browser::default(),
                )
                .unwrap()
            })
            .await
            .unwrap()
        };
        assert_eq!(response.status().as_str(), f[2], "{line}");
        let ours = response.headers().get(header::LOCATION);
        assert_eq!(
            ours.map_or("", |to| to.to_str().unwrap()),
            hs(f[3]),
            "{}",
            f[0]
        );
        let php = String::from_utf8(hyscribe_testkit::unhex(f[4])).unwrap();
        assert_eq!(page_of(response).await, php, "{}", f[0]);
    }
    assert_eq!(golden.lines().count(), 44);
}

/// The Customizer of `reference/customize/golden.sh`: the refusals of the
/// roles that cannot customize and of a changeset UUID that is none.
#[tokio::test(flavor = "multi_thread")]
async fn the_customizer_s_refusals() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let golden = include_str!("../../tests/golden/customize.tsv");
    let handle = Handle::current();
    let refused: Vec<&str> = golden
        .lines()
        .filter(|l| !l.contains("\t200\t") && !l.starts_with("c48cs"))
        .collect();
    for line in &refused {
        let f: Vec<&str> = line.split('\t').collect();
        let query = String::from_utf8(hyscribe_testkit::unhex(f[2])).unwrap();
        let path = format!("/hs-admin/customize{query}");
        let response = if f[1] == "administrator" {
            get(&site, &path, "127.0.0.1:8081", &cookies).await
        } else {
            let (site, handle) = (Arc::clone(&site), handle.clone());
            tokio::task::spawn_blocking(move || {
                let reads = LoginReads::new(&site, handle, now());
                let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
                let url = format!("http://h{path}");
                screen(
                    &admin,
                    "/hs-admin/customize",
                    &path,
                    &url,
                    "http://h",
                    &Browser::default(),
                )
                .unwrap()
            })
            .await
            .unwrap()
        };
        assert_eq!(response.status().as_str(), f[4], "{line}");
        let php = String::from_utf8(hyscribe_testkit::unhex(f[5])).unwrap();
        assert_eq!(page_of(response).await, php, "{}", f[1]);
    }
    assert_eq!(refused.len(), 5);
    // Another shape of the argument: a key is sanitized first, an array is none.
    for (query, status) in [
        ("?changeset_uuid=00000000-0000-4000-8000-00000000000G", 500),
        ("?changeset_uuid[]=1", 500),
        ("?changeset_uuid=", 500),
        ("?changeset_uuid=00000000-0000-4000-8000-0000000000012", 500),
        ("?changeset_uuid=00000000-0000-4000-8000", 500),
        ("?changeset_uuid=ABCDEF01-0000-4000-8000-000000000001", 200),
    ] {
        let path = format!("/hs-admin/customize{query}");
        let response = get(&site, &path, "127.0.0.1:8081", &cookies).await;
        assert_eq!(response.status().as_u16(), status, "{query}");
    }
}

/// `page` as `reference/customize/mask.php` masks PHP's: its nonces and time
/// as `masked_nonces` has them, a changeset UUID PHP made, the server's date
/// and its clock.
pub(crate) fn customize_masked(page: &str, query: &str) -> String {
    let mut page = masked_nonces(page);
    let key = "\"initialServerDate\":\"";
    let now = page
        .split_once(key)
        .map(|(_, tail)| tail.get(..19).unwrap().to_string());
    let mut mask = |key: &str, value: &dyn Fn(&str) -> bool, put: &str| {
        let mut out = String::new();
        let mut rest = page.as_str();
        while let Some(at) = rest.find(key) {
            let start = at + key.len();
            let tail = rest.get(start..).unwrap();
            let end = tail.find(['"', ',', '}']).unwrap();
            out.push_str(rest.get(..start).unwrap());
            let found = tail.get(..end).unwrap();
            out.push_str(if value(found) { put } else { found });
            rest = tail.get(end..).unwrap();
        }
        out.push_str(rest);
        page = out;
    };
    if !query.contains("changeset_uuid=0") {
        mask(
            "\"uuid\":\"",
            &|v| v.len() == 36 && !v.starts_with("aaaaaaaa-"),
            "%uuid%",
        );
    }
    // The schedule starts now unless the changeset's date is yet to come.
    mask(
        "\"publishDate\":\"",
        &|v| Some(v) == now.as_deref(),
        "%date%",
    );
    mask(key, &|_| true, "%date%");
    mask("\"initialServerTimestamp\":", &|_| true, "0");
    page
}

/// The pages of `reference/customize/golden.sh` for the default variant,
/// Twenty Twenty-Five over the fixture, as hashes of the masked pages. A
/// page that differs from PHP's, kept in `target/pages/customize` by the
/// script, is reported where it first differs.
#[tokio::test(flavor = "multi_thread")]
async fn the_customizer_s_pages() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let golden = include_str!("../../tests/golden/customize.tsv");
    let mut served = 0;
    for (n, line) in golden.lines().enumerate() {
        let f: Vec<&str> = line.split('\t').collect();
        if f[0] != "c48" || f[1] != "administrator" || f[4] != "200" {
            continue;
        }
        customizer_row(&site, &cookies, n, &f).await;
        served += 1;
    }
    assert_eq!(served, 13);
}

/// One row of `customize.tsv` against the page the site answers.
async fn customizer_row(site: &Arc<Site>, cookies: &str, n: usize, f: &[&str]) {
    let query = String::from_utf8(hyscribe_testkit::unhex(f[2])).unwrap();
    // The returned address is an admin screen under hs-admin's name.
    let asked = query.replace("wp-admin%2Fthemes.php", "hs-admin%2Fthemes");
    let path = format!("/hs-admin/customize{asked}");
    let referer = String::from_utf8(hyscribe_testkit::unhex(f[3])).unwrap();
    let referer = referer
        .replace("/wp-admin/", "/hs-admin/")
        .replace("wp-login.php", "hs-login")
        .replace(".php", "");
    let mut request = axum::http::Request::builder()
        .uri(&path)
        .header(header::HOST, "127.0.0.1:8081")
        .header(header::COOKIE, cookies);
    if !referer.is_empty() {
        request = request.header(header::REFERER, &referer);
    }
    let response = router(Arc::clone(site))
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status().as_u16(), 200, "{query} {referer}");
    let page = customize_masked(&page_of(response).await, &query);
    let php = f[5].strip_prefix("sha256:").unwrap();
    if let Some(differs) = page_differs(("customize", &(n + 1).to_string()), &page, php) {
        panic!("{query}: {differs}");
    }
}

/// Where `page` first differs from PHP's of the hash `php`, kept as `name`
/// in `target/pages/<folder>` by the golden's script; ours is kept beside it.
pub(crate) fn page_differs((folder, name): (&str, &str), page: &str, php: &str) -> Option<String> {
    if sha256(page) == php {
        return None;
    }
    let pages = format!("{}/../../target/pages", env!("CARGO_MANIFEST_DIR"));
    let kept = format!("{pages}/{folder}/{name}.html");
    let php = std::fs::read_to_string(&kept).unwrap_or_default();
    let mine = format!("{pages}/{folder}-hyscribe");
    std::fs::create_dir_all(&mine).unwrap();
    std::fs::write(format!("{mine}/{name}.html"), page).unwrap();
    let at = page.bytes().zip(php.bytes()).position(|(a, b)| a != b);
    let at = at.unwrap_or_default();
    let around = |text: &str| {
        let shown = at.saturating_sub(120)..(at + 240).min(text.len());
        text.get(shown).unwrap_or_default().to_string()
    };
    Some(format!(
        "differs from {kept} at byte {at}\nHyScribe: {}\nPHP: {}",
        around(page),
        around(&php)
    ))
}

/// `php` and `page` are the same but for their preloads, of which `page`
/// has those it serves: the REST API has no plugins route.
fn only_served_preloads(php: &str, page: &str) {
    let split = |html: &'_ str| {
        let (head, rest) = html.split_once("createPreloadingMiddleware( ").unwrap();
        let (json, tail) = rest.split_once(" ) );\n").unwrap();
        (
            head.to_string(),
            hyscribe_phpser::json_decode(json.as_bytes()).unwrap(),
            tail.to_string(),
        )
    };
    let (php_head, php_json, php_tail) = split(php);
    let (head, json, tail) = split(page);
    assert_eq!((head, tail), (php_head, php_tail));
    let kept = |key: &str, ours: &hyscribe_phpser::Value, php: &hyscribe_phpser::Value| {
        assert_eq!(Some(ours), php.get_str(key), "{key}");
    };
    let served: Vec<_> = json.as_array().unwrap().iter().collect();
    // The root, the OPTIONS of the settings and the settings.
    assert_eq!(served.len(), 3);
    for (key, value) in served {
        let name = String::from_utf8_lossy(&key.to_php_string()).into_owned();
        if name == "OPTIONS" {
            let (_, options) = value.as_array().unwrap().first().unwrap();
            let settings = php_json
                .get_str("OPTIONS")
                .unwrap()
                .get_str("/wp/v2/settings");
            assert_eq!(Some(options), settings);
        } else {
            kept(&name, value, &php_json);
        }
    }
}

/// `page` without what hs-admin adds to PHP's boot screens (ADR 0008): the
/// wording of the title the boot module sets, ending in HyScribe, and on
/// Connectors the style that hides the logos. Each is there once.
fn without_boot_look(page: &str, connectors: bool) -> String {
    let slug = if connectors {
        "options-connectors"
    } else {
        "font-library"
    };
    let open = format!("<script id=\"{slug}-wp-admin-prerequisites-js-before\">");
    assert_eq!(page.matches(&open).count(), 1);
    let (head, rest) = page.split_once(&open).unwrap();
    let (script, tail) = rest.split_once("</script>\n").unwrap();
    assert!(script.contains("\\u2014 HyScribe"));
    let page = format!("{head}{tail}");
    let style = "<style>.connectors-page ";
    assert_eq!(page.matches(style).count(), usize::from(connectors));
    match page.split_once(style) {
        Some((head, rest)) => {
            let (_, tail) = rest.split_once("</style>\n").unwrap();
            format!("{head}{tail}")
        }
        None => page,
    }
}

/// The About screens, the Font Library and Connectors as the administrator
/// gets them over HTTP, and the refusals and the redirect of `freedoms.php`.
#[tokio::test(flavor = "multi_thread")]
async fn the_about_and_boot_screens_are_php_s() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let golden = include_str!("../../../hyscribe-admin/tests/golden/about.tsv");
    let mut checked = 0;
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f[0] != "administrator" || f[1] == "update-core.php" {
            continue;
        }
        let path = hyscribe_testkit::hs_admin_page(&format!("/wp-admin/{}", f[1]));
        let response = get(&site, &path, "127.0.0.1:8081", &cookies).await;
        assert_eq!(response.status().as_str(), f[2], "{path}");
        let php = String::from_utf8(hyscribe_testkit::unhex(f[4])).unwrap();
        if f[2] == "301" {
            assert_eq!(location(&response), hs(f[3]), "{path}");
            continue;
        }
        let page = page_of(response).await;
        // The oracle's plugins folder has Akismet, which no extension stands in for here.
        let php = hyscribe_testkit::hs_admin_page(&php).replace(
            "akismet.php\",\"isInstalled\":true",
            "akismet.php\",\"isInstalled\":false",
        );
        let boot = matches!(f[1], "font-library.php" | "options-connectors.php");
        let (php, page) = if boot {
            (
                php,
                without_boot_look(&page, f[1] == "options-connectors.php"),
            )
        } else {
            let php = hyscribe_testkit::about_copy(&php, f[1].starts_with("about.php"));
            let php = match f[1] {
                "privacy.php" => hyscribe_testkit::privacy_copy(&php, &page),
                _ => php,
            };
            (php, page)
        };
        let php = with_values(&php, &page);
        if f[1] == "options-connectors.php" {
            only_served_preloads(&php, &page);
        } else {
            assert_eq!(php, page, "{path}");
        }
        checked += 1;
    }
    assert_eq!(checked, 8);
    // Core's refusal of the update screen, which file changes are off for.
    let response = get(&site, "/hs-admin/update-core", "127.0.0.1:8081", &cookies).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let page = page_of(response).await;
    assert!(page.contains("Sorry, you are not allowed to access this page."));
}

/// The files that only redirect or refuse, and a page nothing registered,
/// answer as PHP's for every role (`reference/admin-page/plain.sh`).
#[tokio::test(flavor = "multi_thread")]
async fn plain_screens_answer_as_php() {
    let _saves = SAVES.lock().await;
    let db = crate::tests::private_views::database().await;
    let dir = tempfile::tempdir().unwrap();
    let site = crate::tests::private_views::site(&db, dir.path(), "").await;
    let mut jars = std::collections::HashMap::new();
    let golden = include_str!("../../tests/golden/plain-screens.tsv");
    for row in golden.lines() {
        let f: Vec<&str> = row.split('\t').collect();
        if !jars.contains_key(f[1]) {
            jars.insert(f[1], crate::tests::comment_form::cookies(&site, f[1]).await);
        }
        let path = format!("/hs-admin/{}", f[0].replacen(".php", "", 1));
        let response = get(&site, &path, "127.0.0.1:8081", &jars[f[1]]).await;
        assert_eq!(response.status().as_u16().to_string(), f[2], "{path}");
        let location = response.headers().get(header::LOCATION);
        let location = location.map_or("", |to| to.to_str().unwrap());
        assert_eq!(location, hyscribe_testkit::hs_admin_page(f[3]), "{path}");
        let page = page_of(response).await;
        let php = String::from_utf8(hyscribe_testkit::unhex(f[4])).unwrap();
        assert_eq!(page, hyscribe_testkit::hs_admin_page(&php), "{path}");
    }
    assert_eq!(golden.lines().count(), 27);
}

/// The old Header and Background screens of a theme that has them are not
/// ported, which is said, and are pages of Appearance alone.
#[tokio::test(flavor = "multi_thread")]
async fn plain_screens_name_what_is_not_ported() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _) = themed_site(dir.path(), "").await;
    for slug in ["custom-background", "custom-header"] {
        let support = hyscribe_ext::ThemeCall::AddSupport(slug.into(), Vec::new());
        let running = site.running.as_ref().unwrap();
        running.theme.answer(&support).unwrap();
        for (screen, status) in [("themes", 501), ("tools", 404)] {
            let path = format!("/hs-admin/{screen}?page={slug}");
            let response = get(&site, &path, "127.0.0.1:8081", &cookies).await;
            assert_eq!(response.status().as_u16(), status, "{path}");
        }
    }
}

/// Who may not view Site Health is refused as PHP refuses, whatever the
/// theme: the refusal comes before the theme the Info tab needs.
#[tokio::test(flavor = "multi_thread")]
async fn site_health_refuses_before_it_checks_the_theme() {
    let mut site = Arc::try_unwrap(oracle_site().await).ok().unwrap();
    Arc::make_mut(&mut site.options).insert("template".into(), b"gone".to_vec());
    let site = Arc::new(site);
    let handle = Handle::current();
    let response = tokio::task::spawn_blocking(move || {
        let reads = LoginReads::new(&site, handle, now());
        let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
        let path = "/hs-admin/site-health";
        let uri = "/hs-admin/site-health?tab=debug";
        let url = format!("http://h{uri}");
        screen(&admin, path, uri, &url, "http://h", &Browser::default())
    })
    .await
    .unwrap();
    assert_eq!(response.map(|r| r.status()), Some(StatusCode::FORBIDDEN));
}

/// A post's custom field is its editor's to change, and no one else's.
#[tokio::test(flavor = "multi_thread")]
async fn a_custom_field_is_for_who_may_edit_its_post() {
    let site = oracle_site().await;
    let handle = Handle::current();
    let may = tokio::task::spawn_blocking(move || {
        let reads = LoginReads::new(&site, handle, now());
        let owner = reads.reads.wait(site.db.user(1)).unwrap();
        [owner, hyscribe_model::User::default()].map(|user| {
            let admin = Admin::new(&reads, &site, user);
            hyscribe_admin::classic::ClassicSite::can_meta(&admin, "edit_post_meta", 1, b"size")
        })
    })
    .await
    .unwrap();
    assert_eq!(may, [true, false]);
}

/// A type has a featured image where the active theme takes them, which one
/// that is not there does not.
#[tokio::test(flavor = "multi_thread")]
async fn a_featured_image_needs_the_theme_s_support() {
    let ours = oracle_site().await;
    let mut gone = (*ours).clone();
    Arc::make_mut(&mut gone.options).insert("stylesheet".into(), b"gone".to_vec());
    let handle = Handle::current();
    let shown = tokio::task::spawn_blocking(move || {
        [ours, Arc::new(gone)].map(|site| {
            let reads = LoginReads::new(&site, handle.clone(), now());
            let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
            hyscribe_admin::classic::ClassicSite::featured_images(&admin, "ext_record")
        })
    })
    .await
    .unwrap();
    assert_eq!(shown, [true, false]);
}

/// A user without the screen's capability gets `wp_die()`'s refusal.
#[tokio::test(flavor = "multi_thread")]
async fn refusals() {
    let site = oracle_site().await;
    let handle = Handle::current();
    let edit = tokio::task::spawn_blocking({
        let (site, handle) = (Arc::clone(&site), handle.clone());
        move || {
            let reads = LoginReads::new(&site, handle, now());
            let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
            let url = "http://h/hs-admin/edit";
            screen(
                &admin,
                "/hs-admin/edit",
                "/hs-admin/edit",
                url,
                "http://h",
                &Browser::default(),
            )
        }
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(edit.status(), StatusCode::FORBIDDEN);
    let response = tokio::task::spawn_blocking({
        let (site, handle) = (Arc::clone(&site), handle.clone());
        move || {
            let reads = LoginReads::new(&site, handle, now());
            let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
            let browser = Browser::default();
            screen(
                &admin,
                "/hs-admin/tools",
                "/hs-admin/tools",
                "http://h/hs-admin/tools",
                "http://h",
                &browser,
            )
        }
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    assert!(body.contains("Sorry, you are not allowed to access this page."));
    let comments = tokio::task::spawn_blocking({
        let (site, handle) = (Arc::clone(&site), handle.clone());
        move || {
            let reads = LoginReads::new(&site, handle, now());
            let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
            let path = "/hs-admin/edit-comments";
            screen(
                &admin,
                path,
                path,
                &format!("http://h{path}"),
                "http://h",
                &Browser::default(),
            )
        }
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(comments.status(), StatusCode::FORBIDDEN);
    let users = tokio::task::spawn_blocking({
        let (site, handle) = (Arc::clone(&site), handle.clone());
        move || {
            let reads = LoginReads::new(&site, handle, now());
            let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
            let path = "/hs-admin/users";
            screen(
                &admin,
                path,
                path,
                &format!("http://h{path}"),
                "http://h",
                &Browser::default(),
            )
        }
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(users.status(), StatusCode::FORBIDDEN);
    // Over HTTPS the profile is served as over HTTP.
    let profile = tokio::task::spawn_blocking({
        let (site, handle) = (Arc::clone(&site), handle.clone());
        move || {
            let reads = LoginReads::new(&site, handle, now());
            let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
            let path = "/hs-admin/profile";
            screen(
                &admin,
                path,
                path,
                "https://h/hs-admin/profile",
                "https://h",
                &Browser::default(),
            )
        }
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(profile.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let profile = tokio::task::spawn_blocking({
        let (site, handle) = (Arc::clone(&site), handle.clone());
        move || {
            let reads = LoginReads::new(&site, handle, now());
            let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
            let path = "/hs-admin/profile";
            screen(
                &admin,
                path,
                path,
                "http://h/hs-admin/profile",
                "http://h",
                &Browser::default(),
            )
        }
    })
    .await
    .unwrap()
    .unwrap();
    // No user may edit user 0's profile.
    assert_eq!(profile.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let privacy = tokio::task::spawn_blocking({
        let (site, handle) = (Arc::clone(&site), handle.clone());
        move || {
            let reads = LoginReads::new(&site, handle, now());
            let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
            let path = "/hs-admin/options-privacy";
            screen(
                &admin,
                path,
                path,
                "http://h/hs-admin/options-privacy",
                "http://h",
                &Browser::default(),
            )
        }
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(privacy.status(), StatusCode::FORBIDDEN);
    // An item in the Trash is PHP's `409`.
    let conflict = tokio::task::spawn_blocking({
        let (site, handle) = (Arc::clone(&site), handle.clone());
        move || {
            let reads = LoginReads::new(&site, handle, now());
            let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
            served(&admin, Answer::Conflict("In the Trash.")).status()
        }
    })
    .await
    .unwrap();
    assert_eq!(conflict, StatusCode::CONFLICT);
    // A refused user form is shown again by `save()`; one handed on to
    // `served()` is not ported.
    let again = tokio::task::spawn_blocking({
        let (site, handle) = (Arc::clone(&site), handle.clone());
        move || {
            let reads = LoginReads::new(&site, handle, now());
            let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
            served(&admin, Answer::Again(Vec::new())).status()
        }
    })
    .await
    .unwrap();
    assert_eq!(again, StatusCode::NOT_IMPLEMENTED);
    // Editing a user needs `edit_users`, adding one `create_users`; the
    // Updates screen is for those who may update, which no user may.
    for (path, https, status) in [
        (
            "/hs-admin/user-edit?user_id=1",
            false,
            Some(StatusCode::INTERNAL_SERVER_ERROR),
        ),
        (
            "/hs-admin/user-edit?user_id=1",
            true,
            Some(StatusCode::INTERNAL_SERVER_ERROR),
        ),
        ("/hs-admin/update-core", false, Some(StatusCode::FORBIDDEN)),
        (
            "/hs-admin/update-core?action=upgrade-core",
            false,
            Some(StatusCode::FORBIDDEN),
        ),
        ("/hs-admin/user-new", false, Some(StatusCode::FORBIDDEN)),
        ("/hs-admin/user-new?update[]=add", false, None),
        ("/hs-admin/themes?broken[]=1", false, None),
        ("/hs-admin/themes?x=1", false, None),
        ("/hs-admin/themes?activated=1&x=1", false, None),
        (
            "/hs-admin/themes?previewed=1",
            false,
            Some(StatusCode::FORBIDDEN),
        ),
        (
            "/hs-admin/themes?activated=1&previewed=1",
            false,
            Some(StatusCode::FORBIDDEN),
        ),
        (
            "/hs-admin/themes?broken=1&activated=1",
            false,
            Some(StatusCode::FORBIDDEN),
        ),
        ("/hs-admin/themes", false, Some(StatusCode::FORBIDDEN)),
        ("/hs-admin/import", false, Some(StatusCode::FORBIDDEN)),
        ("/hs-admin/export", false, Some(StatusCode::FORBIDDEN)),
        (
            "/hs-admin/export?download=1",
            false,
            Some(StatusCode::FORBIDDEN),
        ),
        (
            "/hs-admin/export?download[]=1",
            false,
            Some(StatusCode::FORBIDDEN),
        ),
        ("/hs-admin/export?x=1", false, None),
        ("/hs-admin/plugins", false, Some(StatusCode::FORBIDDEN)),
        ("/hs-admin/widgets", false, Some(StatusCode::FORBIDDEN)),
        ("/hs-admin/site-health", false, Some(StatusCode::FORBIDDEN)),
        (
            "/hs-admin/export-personal-data",
            false,
            Some(StatusCode::FORBIDDEN),
        ),
        (
            "/hs-admin/erase-personal-data",
            false,
            Some(StatusCode::FORBIDDEN),
        ),
    ] {
        let (site, handle) = (Arc::clone(&site), handle.clone());
        let response = tokio::task::spawn_blocking(move || {
            let reads = LoginReads::new(&site, handle, now());
            let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
            let origin = if https { "https://h" } else { "http://h" };
            let file = path.split_once('?').map_or(path, |(file, _)| file);
            let url = format!("{origin}{path}");
            screen(&admin, file, path, &url, origin, &Browser::default())
        })
        .await
        .unwrap();
        assert_eq!(response.map(|r| r.status()), status, "{path}");
    }
    let terms = tokio::task::spawn_blocking({
        let site = Arc::clone(&site);
        move || {
            let reads = LoginReads::new(&site, handle, now());
            let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
            let path = "/hs-admin/edit-tags?taxonomy=category";
            screen(
                &admin,
                "/hs-admin/edit-tags",
                path,
                &format!("http://h{path}"),
                "http://h",
                &Browser::default(),
            )
        }
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(terms.status(), StatusCode::FORBIDDEN);
    let body = axum::body::to_bytes(terms.into_body(), usize::MAX)
        .await
        .unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    assert!(body.contains("Sorry, you are not allowed to manage terms in this taxonomy."));
    // The Settings screens refuse those who may not manage options.
    for path in [
        "/hs-admin/options-general",
        "/hs-admin/options-writing",
        "/hs-admin/options-reading",
    ] {
        let site = Arc::clone(&site);
        let handle = Handle::current();
        let response = tokio::task::spawn_blocking(move || {
            let reads = LoginReads::new(&site, handle, now());
            let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
            let url = format!("http://h{path}");
            let browser = Browser::default();
            screen(&admin, path, path, &url, "http://h", &browser)
        })
        .await
        .unwrap();
        assert_eq!(
            response.map(|r| r.status()),
            Some(StatusCode::FORBIDDEN),
            "{path}"
        );
    }
}

/// The Themes screen with an active theme the site does not have, and with
/// `broken`, as `reference/appearance/golden.sh` recorded them, without the
/// write PHP makes.
#[tokio::test(flavor = "multi_thread")]
async fn a_missing_theme_is_php_s() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let host = "127.0.0.1:8081";
    let golden = include_str!("../../../hyscribe-admin/tests/golden/appearance.tsv");
    let cron = site.option("cron");
    let message = hyscribe_admin::appearance::auto_update_message(cron.as_bytes(), now());
    let php = |variant: &str| {
        let row = golden
            .lines()
            .find(|l| l.starts_with(&format!("{variant}\tthemes.php\tadministrator\t")))
            .unwrap();
        let php = hyscribe_testkit::unhex(row.rsplit('\t').next().unwrap());
        hyscribe_testkit::hs_admin_page(&String::from_utf8(php).unwrap())
            .replace("%auto-update%", &message)
    };
    let page = page_of(get(&site, "/hs-admin/themes?broken=1", host, &cookies).await).await;
    assert_eq!(with_values(&php("g9broken"), &page), page);
    let mut gone = Arc::try_unwrap(site).ok().unwrap();
    for name in ["stylesheet", "template"] {
        Arc::make_mut(&mut gone.options).insert(name.into(), b"gone".to_vec());
    }
    let gone = Arc::new(gone);
    let page = page_of(get(&gone, "/hs-admin/themes", host, &cookies).await).await;
    assert_eq!(with_values(&php("g9gone"), &page), page);
    let response = get(&gone, "/hs-admin/themes?broken=1&x=1", host, &cookies).await;
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    // A missing child of the bundled theme, with its parent's fonts.
    let mut kid = Arc::try_unwrap(gone).ok().unwrap();
    Arc::make_mut(&mut kid.options).insert("stylesheet".into(), b"kid".to_vec());
    Arc::make_mut(&mut kid.options).insert("template".into(), b"twentytwentyfive".to_vec());
    let kid = Arc::new(kid);
    let page = page_of(get(&kid, "/hs-admin/themes", host, &cookies).await).await;
    assert_eq!(with_values(&php("j9child"), &page), page);
}

/// The Plugins screen as PHP shows the default install, but for the
/// plugins folder, which it names relative to HyScribe's, and the empty
/// list's pointer to `hyscribe plugin install`.
#[tokio::test(flavor = "multi_thread")]
async fn the_plugins_screen_is_php_s() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let golden = include_str!("../../../hyscribe-admin/tests/golden/appearance.tsv");
    let row = golden
        .lines()
        .find(|l| l.starts_with("default\tplugins.php\tadministrator\t"))
        .unwrap();
    let php = hyscribe_testkit::unhex(row.rsplit('\t').next().unwrap());
    let php = hyscribe_testkit::hs_admin_page(&String::from_utf8(php).unwrap());
    // The default install's list is empty: PHP's message, once, which
    // hs-admin follows with where extensions come from.
    let none = "No plugins are currently available.";
    assert_eq!(php.matches(none).count(), 1);
    let php = php
        .replace("/var/www/html/wp-content/plugins", "hyscribe/plugins/")
        .replace(none, hyscribe_admin::plugins::NONE_INSTALLED);
    let page = page_of(get(&site, "/hs-admin/plugins", "127.0.0.1:8081", &cookies).await).await;
    assert_eq!(with_values(&php, &page), page);
    assert!(page.contains("<code>hyscribe plugin install</code>"));
    assert!(page.contains("<code>hyscribe/plugins/</code> directory"));
    // An activation error's reason shows with the nonce made for it, and
    // not under another's.
    let (file, why) = ("a/b.php", "it trapped: <boom>");
    let action = hyscribe_admin::plugins::reason_action(file, why);
    let nonce = session_nonce(&site, &cookies, &action).await;
    let other = session_nonce(&site, &cookies, "another").await;
    let enc = |text: &str| String::from_utf8(hyscribe_phpser::urlencode(text.as_bytes())).unwrap();
    let uri = |nonce: &str| {
        format!(
            "/hs-admin/plugins?error=true&plugin={}&_error_nonce=x&reason={}&_reason_nonce={nonce}",
            enc(file),
            enc(why)
        )
    };
    let shown = page_of(get(&site, &uri(&nonce), "127.0.0.1:8081", &cookies).await).await;
    assert!(shown.contains("fatal error</strong>. Reason: it trapped: &lt;boom&gt;"));
    let hidden = page_of(get(&site, &uri(&other), "127.0.0.1:8081", &cookies).await).await;
    assert!(hidden.contains("fatal error</strong>."));
    assert!(!hidden.contains("Reason:"));
    // An option PHP would repair by writing is not ported.
    let mut odd = Arc::try_unwrap(site).ok().unwrap();
    Arc::make_mut(&mut odd.options).insert("active_plugins".into(), b"abc".to_vec());
    let response = get(
        &Arc::new(odd),
        "/hs-admin/plugins",
        "127.0.0.1:8081",
        &cookies,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
}

/// Site Health's Status tab: PHP's page around HyScribe's checks, whatever
/// the theme, where the Info tab tells of a bundled one only.
#[tokio::test(flavor = "multi_thread")]
async fn the_site_health_status_tab() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let host = "127.0.0.1:8081";
    let path = "/hs-admin/site-health";
    let page = page_of(get(&site, path, host, &cookies).await).await;
    let golden = include_str!("../../../hyscribe-admin/tests/golden/site-health.tsv");
    let row = golden
        .lines()
        .find(|l| l.starts_with("site-health.php\tadministrator\t"))
        .unwrap();
    let php = hyscribe_testkit::unhex(row.rsplit('\t').next().unwrap());
    let php = hyscribe_testkit::hs_admin_page(&String::from_utf8(php).unwrap());
    let frame = |page: &str| {
        let (head, rest) = page.split_once("\"direct\":").unwrap();
        let (_, tail) = rest.split_once(",\"issues\":").unwrap();
        format!("{head}{tail}")
    };
    let (php, framed) = (frame(&php), frame(&page));
    assert_eq!(with_values(&php, &framed), framed);
    // The Status tab as the Info tab links it, `?tab`, and with `?tab=`:
    // the same page, its canonical URL `?tab` in both, as PHP's.
    for empty in ["site-health.php?tab", "site-health.php?tab="] {
        let row = golden
            .lines()
            .find(|l| l.starts_with(&format!("{empty}\tadministrator\t")))
            .unwrap();
        let php = hyscribe_testkit::unhex(row.rsplit('\t').next().unwrap());
        let php = frame(&hyscribe_testkit::hs_admin_page(
            &String::from_utf8(php).unwrap(),
        ));
        let path = format!("/hs-admin/{}", empty.replace(".php", ""));
        let response = get(&site, &path, host, &cookies).await;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        let page = frame(&page_of(response).await);
        assert_eq!(with_values(&php, &page), page, "{path}");
    }
    for test in [
        "hyscribe_version",
        "sql_server",
        "https_status",
        "hyscribe_env_permissions",
        "available_updates_disk_space",
        "hyscribe_service",
    ] {
        assert!(page.contains(&format!("\"test\":\"{test}\"")), "{test}");
    }
    // The fixture's MariaDB is current, and the Info tab sends no results.
    assert!(!page.contains("Outdated SQL server"));
    let info = page_of(get(&site, "/hs-admin/site-health?tab=debug", host, &cookies).await).await;
    assert!(info.contains("\"direct\":[]"));
    // The object cache's rows come from the site's own cache.
    let ttl = site.db.cache_stats().ttl.as_secs();
    let row = "Object cache time to live (OBJECT_CACHE_TTL)</th><td>";
    assert!(info.contains(&format!("{row}{ttl} seconds")), "{ttl}");
    assert!(ttl > 0);
    let mut gone = Arc::try_unwrap(site).ok().unwrap();
    Arc::make_mut(&mut gone.options).insert("template".into(), b"gone".to_vec());
    let gone = Arc::new(gone);
    let response = get(&gone, path, host, &cookies).await;
    assert_eq!(response.status(), StatusCode::OK);
    let info = get(&gone, "/hs-admin/site-health?tab=debug", host, &cookies).await;
    assert_eq!(info.status(), StatusCode::NOT_IMPLEMENTED);
}

/// The machine's facts: the `.env` beside the binary, the disk, and the
/// holder of the pid file.
#[cfg(unix)]
#[test]
fn the_environment_is_read_from_the_folder() {
    use hyscribe_admin::site_health::EnvFile;
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let binary = dir.path().join("hyscribe").display().to_string();
    let env = || super::environment(&binary);
    assert_eq!(env().env_file, EnvFile::Missing);
    assert_eq!(env().pid, std::process::id());
    assert!(env().disk_free.is_some());
    assert_eq!(env().service_pid, None);
    let file = dir.path().join(".env");
    std::fs::write(&file, "").unwrap();
    for mode in [0o600, 0o644] {
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).unwrap();
        assert_eq!(env().env_file, EnvFile::Mode(mode));
    }
    let lock = hyscribe_service::hold(&hyscribe_service::Paths::new(dir.path())).unwrap();
    // Starting, then listening.
    assert_eq!(env().service_pid, Some(std::process::id()));
    lock.listening();
    assert_eq!(env().service_pid, Some(std::process::id()));
    // A binary named alone is in the working folder, and a path through a
    // file cannot be read.
    assert!(super::environment("hyscribe").disk_free.is_some());
    let through = file.join("hyscribe").display().to_string();
    assert_eq!(super::environment(&through).env_file, EnvFile::Unreadable);
}

/// Paged comments link to their page, on the comments list and the
/// dashboard, as `reference/comments-list/golden.sh` and
/// `reference/dashboard/golden.sh` recorded them.
#[tokio::test(flavor = "multi_thread")]
async fn comment_links_name_their_page() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let mut paged = Arc::try_unwrap(site).ok().unwrap();
    for name in ["page_comments", "comments_per_page"] {
        Arc::make_mut(&mut paged.options).insert(name.into(), b"1".to_vec());
    }
    let paged = Arc::new(paged);
    let host = "127.0.0.1:8081";
    let page = page_of(get(&paged, "/hs-admin/edit-comments", host, &cookies).await).await;
    let list = include_str!("../../../hyscribe-admin/tests/golden/comments-list.tsv");
    let row = list
        .lines()
        .find(|l| l.starts_with("g9pages\tadministrator\t"))
        .unwrap();
    let php = hyscribe_testkit::unhex(row.rsplit('\t').next().unwrap());
    let php = hyscribe_testkit::hs_admin_page(&String::from_utf8(php).unwrap());
    let (php, page) = (
        hyscribe_testkit::settled_page(&php),
        hyscribe_testkit::settled_page(&page),
    );
    assert_eq!(with_values(&php, &page), page);
    let dashboard = page_of(get(&paged, "/hs-admin/", host, &cookies).await).await;
    assert!(dashboard.contains("href=\"http://127.0.0.1:8081/?p=1&#038;cpage=1#comment-1\""));
}

/// The dashboard's `welcome` saves for a user who may see the panel, so it
/// answers 501 only for them; the menu folds from the settings cookie.
#[tokio::test(flavor = "multi_thread")]
async fn dashboard_arguments_and_folding() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let host = "127.0.0.1:8081";
    let welcome = get(&site, "/hs-admin/?welcome=0", host, &cookies).await;
    assert_eq!(welcome.status(), StatusCode::NOT_IMPLEMENTED);
    let folded = format!("{cookies}; wp-settings-1=mfold%3Df");
    let edit = get(&site, "/hs-admin/?edit=dashboard_primary", host, &folded).await;
    assert_eq!(edit.status(), StatusCode::OK);
    assert!(
        page_of(edit)
            .await
            .contains(" index-php folded auto-fold admin-bar ")
    );
    let handle = Handle::current();
    let shown = tokio::task::spawn_blocking(move || {
        let reads = LoginReads::new(&site, handle, now());
        let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
        let (path, uri) = ("/hs-admin/", "/hs-admin/?welcome=0");
        let browser = Browser::default();
        screen(
            &admin,
            path,
            uri,
            "http://h/hs-admin/",
            "http://h",
            &browser,
        )
        .is_some()
    })
    .await
    .unwrap();
    assert!(shown);
}

/// `wp_filesize()` of an attachment's file: its size, none for a file that
/// is not there, and none, never read, for a name outside the uploads, one
/// that is not text, or a site without them.
#[tokio::test(flavor = "multi_thread")]
async fn attached_file_sizes_are_read_from_the_uploads() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("uploads/2026/07")).unwrap();
    std::fs::write(dir.path().join("uploads/2026/07/a.png"), b"12345").unwrap();
    let load = async || {
        let db = hyscribe_db::Db::connect(&hyscribe_testkit::fixture_database())
            .await
            .unwrap();
        Site::load(db, None, None).await.unwrap()
    };
    let uploads = crate::uploads::Uploads::new(
        dir.path().join("uploads"),
        1 << 20,
        hyscribe_config::ImageLimits::default(),
    );
    let bare = Arc::new(load().await);
    let site = Arc::new(load().await.with_uploads(uploads));
    let handle = Handle::current();
    let sizes = tokio::task::spawn_blocking(move || {
        let size = |site: &Arc<Site>, file: &[u8]| {
            let reads = LoginReads::new(site, handle.clone(), now());
            let admin = Admin::new(&reads, site, hyscribe_model::User::default());
            MediaSite::attached_file_size(&admin, file)
        };
        [
            size(&site, b"2026/07/a.png"),
            size(&site, b"2026/07/none.png"),
            size(&site, b"/etc/passwd"),
            size(&site, b"2026/07/\xff.png"),
            size(&bare, b"2026/07/a.png"),
        ]
    })
    .await
    .unwrap();
    assert_eq!(sizes, [Some(5), None, None, None, None]);
}

/// A static homepage with neither page chosen, which PHP saves as the
/// latest posts first, and a Site Icon whose attachment is gone are both
/// answered (`reference/settings/icon-golden.sh`).
#[tokio::test(flavor = "multi_thread")]
async fn settings_not_ported() {
    let db = hyscribe_db::Db::connect(&hyscribe_testkit::fixture_database())
        .await
        .unwrap();
    let mut site = Site::load(db, None, None).await.unwrap();
    Arc::make_mut(&mut site.options).insert("site_icon".into(), b"5".to_vec());
    Arc::make_mut(&mut site.options).insert("show_on_front".into(), b"page".to_vec());
    let site = Arc::new(site);
    for (path, ported) in [
        ("/hs-admin/options-general", true),
        ("/hs-admin/options-reading", true),
    ] {
        let site = Arc::clone(&site);
        let handle = Handle::current();
        let response = tokio::task::spawn_blocking(move || {
            let reads = LoginReads::new(&site, handle, now());
            let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
            let url = format!("http://h{path}");
            let browser = Browser::default();
            screen(&admin, path, path, &url, "http://h", &browser)
        })
        .await
        .unwrap();
        assert_eq!(response.is_some(), ported, "{path}");
    }
    // Without `WP_HOME` and `WP_SITEURL` configured, neither is defined.
    let handle = Handle::current();
    let defined = tokio::task::spawn_blocking(move || {
        let reads = LoginReads::new(&site, handle, now());
        let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
        SettingsSite::defined(&admin, "WP_HOME") || SettingsSite::defined(&admin, "WP_SITEURL")
    })
    .await
    .unwrap();
    assert!(!defined);
}

/// Over the Theme Test Data fixture's content: the Edit link to a restored
/// post of a type not ported (attachment 611), and another user's saves.
#[tokio::test(flavor = "multi_thread")]
async fn notices_over_more_content() {
    let mut config = hyscribe_testkit::fixture_database();
    config.name = "wordpress_ttd".into();
    let db = hyscribe_db::Db::connect(&config)
        .await
        .expect(hyscribe_testkit::NO_FIXTURE_DATABASE);
    let site = Arc::new(Site::load(db, None, None).await.unwrap());
    let handle = Handle::current();
    let (restored, saved) = tokio::task::spawn_blocking(move || {
        let reads = LoginReads::new(&site, handle, now());
        // Found as a login finds them, which loads their capabilities.
        let user = LoginSite::user_by_login(&reads, b"admin").unwrap();
        let user = reads.reads.wait(site.db.user(user.id)).unwrap();
        let admin = Admin::new(&reads, &site, user);
        let served = |path: &str, query: &str| {
            let uri = format!("{path}?{query}");
            let url = format!("http://h{uri}");
            screen(&admin, path, &uri, &url, "http://h", &Browser::default())
        };
        let restored = |id: u64| {
            let query = format!("untrashed=1&ids={id}");
            served("/hs-admin/edit", &query).map(|response| response.status())
        };
        let query = "user_id=2&updated=1&wp_http_referer=%2Fhs-admin%2Fusers%3Frole%3Deditor";
        (
            (restored(611), restored(1)),
            served("/hs-admin/user-edit", query).unwrap(),
        )
    })
    .await
    .unwrap();
    assert_eq!(restored, (None, Some(StatusCode::OK)));
    let page = page_of(saved).await;
    assert!(page.contains("<p><a href=\"/hs-admin/users?role=editor\">&larr; Go to Users</a></p>"));
}

/// A save sends the screen back with `settings-updated` (`updated` from
/// `options.php`'s email confirmation), which shows the notices it kept.
#[tokio::test(flavor = "multi_thread")]
async fn settings_after_a_save() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let mut site = Arc::try_unwrap(site).ok().unwrap();
    let kept = b"a:1:{i:0;a:4:{s:7:\"setting\";s:7:\"general\";s:4:\"code\";s:16:\"settings_updated\";s:7:\"message\";s:15:\"Settings saved.\";s:4:\"type\";s:7:\"success\";}}";
    Arc::make_mut(&mut site.options).insert("_transient_settings_errors".into(), kept.to_vec());
    let site = Arc::new(site);
    for (query, notice) in [
        ("?settings-updated=true", Some(true)),
        ("?settings-updated=0", Some(false)),
        ("?updated=true", Some(false)),
        ("", Some(false)),
        ("?settings-updated=true&x", None),
    ] {
        for file in ["options-writing", "options-media"] {
            let uri = format!("/hs-admin/{file}{query}");
            let response = send(&site, "GET", &uri, &cookies, None).await;
            let shown = match response.status() {
                StatusCode::OK => Some(page_of(response).await.contains("Settings saved.")),
                _ => None,
            };
            assert_eq!(shown, notice, "{file}{query}");
        }
    }
}

/// The terms list reads its taxonomy, page, search and order.
#[test]
fn the_terms_list_reads_its_taxonomy() {
    let term_args = |uri: &str| {
        let query = uri.split_once('?').map_or("", |(_, query)| query);
        term_args(query, &[])
    };
    let taxonomy = |uri| term_args(uri).map(|args| args.taxonomy);
    let args =
        term_args("/hs-admin/edit-tags?taxonomy=category&paged=2&s=a+b&orderby=slug&order=desc")
            .unwrap();
    assert_eq!(
        (
            args.paged.as_deref(),
            args.search.as_deref(),
            args.orderby.as_deref(),
            args.order.as_deref()
        ),
        (Some("2"), Some("a b"), Some("slug"), Some("desc"))
    );
    assert_eq!(
        taxonomy("/hs-admin/edit-tags?taxonomy=post_tag"),
        Terms::named(b"post_tag")
    );
    for refused in [
        "/hs-admin/edit-tags",
        "/hs-admin/edit-tags?taxonomy=nav_menu",
        "/hs-admin/edit-tags?taxonomy=category&x=1",
        "/hs-admin/edit-tags?taxonomy=category&post_type=page",
        "/hs-admin/edit-tags?taxonomy=category&s[]=x",
        "/hs-admin/edit-tags?taxonomy[]=category",
        "/hs-admin/edit-tags?taxonomy=category&paged=%FF",
    ] {
        assert!(taxonomy(refused).is_none(), "{refused}");
    }
}

/// The comments and users lists read the idle fields of their own forms and
/// the referer that sends them back; a chosen action is not theirs to read.
#[test]
fn the_lists_read_their_forms_idle_fields() {
    let sent = |query| comment_args(query).map(|args| args.sent_back);
    assert_eq!(
        sent(
            "s=a&action=-1&action2=-1&_wpnonce=n&filter_action=Filter&_total=1&_per_page=20&_page=1&pagegen_timestamp=t&_ajax_fetch_list_nonce=n"
        ),
        Some(false)
    );
    assert_eq!(
        sent("_wp_http_referer=%2Fhs-admin%2Fedit-comments"),
        Some(true)
    );
    assert_eq!(sent("_wp_http_referer=0"), Some(false));
    let sent = |query| user_args(query).map(|args| args.sent_back);
    assert_eq!(
        sent("s=a&action=-1&action2=-1&_wpnonce=n&new_role&new_role2="),
        Some(false)
    );
    assert_eq!(sent("_wp_http_referer=%2Fhs-admin%2Fusers"), Some(true));
    assert_eq!(sent("_wp_http_referer="), Some(false));
    for refused in [
        "action=trash",
        "action2=trash",
        "action[]=-1",
        "changeit=Change",
        "_wp_http_referer[]=x",
    ] {
        assert!(comment_args(refused).is_none(), "{refused}");
        assert!(user_args(refused).is_none(), "{refused}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn database_errors_show_no_details() {
    let mut config = hyscribe_testkit::fixture_database();
    config.prefix = hyscribe_config::Prefix::new("missing_").unwrap();
    let mut site = Arc::try_unwrap(oracle_site().await).unwrap();
    site.db = hyscribe_db::Db::connect(&config).await.unwrap();
    let site = Arc::new(
        salted(site).with_sessions(hyscribe_auth::sessions::Sessions::new("/nonexistent")),
    );
    let cookie = format!(
        "hyscribe_{}=admin%7C1%7Cx%7Cy",
        hyscribe_phpser::md5(b"http://127.0.0.1:8081")
    );
    for uri in ["/hs-admin/", "/hs-admin/admin-ajax?action=x"] {
        let response = get(&site, uri, "127.0.0.1:8081", &cookie).await;
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }
}

#[test]
fn screens_have_no_extension() {
    for (path, screen) in [
        ("/hs-admin", true),
        ("/hs-admin/", true),
        ("/hs-admin/edit", true),
        ("/hs-admin/css/missing.css", false),
        ("/hs-adminx", false),
        ("/hs-admin.d/x", false),
    ] {
        assert_eq!(is_admin(path), screen, "{path}");
    }
}

/// What the admin reads of a site and its user, over databases that hold it:
/// the terms fixture's stored editor preferences, and the Theme Test Data's
/// pending comments.
#[tokio::test(flavor = "multi_thread")]
async fn the_user_s_data() {
    let site = |name: &str| {
        let config = hyscribe_config::Database {
            name: name.into(),
            ..hyscribe_testkit::fixture_database()
        };
        async move {
            let db = hyscribe_db::Db::connect(&config).await.unwrap();
            Site::load(db, None, None).await.unwrap()
        }
    };
    let mut terms = site("wordpress_terms").await;
    Arc::make_mut(&mut terms.options).insert("_transient_x".into(), b"v".to_vec());
    let ttd = site("wordpress_ttd").await;
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let admin = |site, reads, id| {
            let user = hyscribe_model::User {
                id,
                ..hyscribe_model::User::default()
            };
            Admin::new(reads, site, user)
        };
        let reads = LoginReads::new(&terms, handle.clone(), now());
        let first = admin(&terms, &reads, 1);
        assert_eq!(first.post_authors("post"), [1]);
        assert!(first.post_authors("attachment").is_empty());
        // Another post's slug, in any case, as the database compares it.
        assert!(first.slug_taken(b"Hello-World", 2) && !first.slug_taken(b"hello-world", 1));
        let named = first.named_status_counts("post", "hello-world");
        assert_eq!(named, [("publish".to_string(), 1)]);
        assert_eq!(first.admin_color().as_deref(), Some(&b"modern"[..]));
        assert!(
            first
                .preferences()
                .unwrap()
                .starts_with(b"a:2:{s:4:\"core\"")
        );
        assert_eq!(first.transient("x").as_deref(), Some(&b"v"[..]));
        assert_eq!(admin(&terms, &reads, 7).user_id(), 7);
        // Another user's, though they did not log in.
        assert!(first.user_can(1, "edit_users") && !first.user_can(99, "read"));
        let nickname = first.user_option_of(1, "nickname");
        assert_eq!(nickname.as_deref(), Some(&b"admin"[..]));
        assert_eq!(first.profile_user(1).unwrap().login, b"admin");
        assert_eq!(first.sessions(1), 0);
        let reads = LoginReads::new(&ttd, handle, now());
        assert_eq!(admin(&ttd, &reads, 1).moderated_comments(), 3);
    })
    .await
    .unwrap();
}

/// The dashboard's reads for an administrator and a subscriber, over the
/// terms fixture and the Theme Test Data.
#[tokio::test(flavor = "multi_thread")]
async fn dashboard_data() {
    let load = |name: &str| {
        let config = hyscribe_config::Database {
            name: name.into(),
            ..hyscribe_testkit::fixture_database()
        };
        async move {
            let db = hyscribe_db::Db::connect(&config).await.unwrap();
            Site::load(db, None, None).await.unwrap()
        }
    };
    let (terms, ttd) = (load("wordpress_terms").await, load("wordpress_ttd").await);
    // An owner who lets administrators post unfiltered HTML.
    let open = hyscribe_config::Constants {
        disallow_unfiltered_html: false,
        allow_unfiltered_uploads: true,
        ..hyscribe_config::Constants::default()
    };
    let ttd = ttd.with_constants(open);
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let check = |site: &Site, (id, login): (u64, &[u8]), test: &dyn Fn(&Admin)| {
            let reads = LoginReads::new(site, handle.clone(), now());
            // As a session's check finds the user.
            LoginSite::user_by_login(&reads, login);
            let user = reads.reads.wait(site.db.user(id)).unwrap_or_default();
            test(&Admin::new(&reads, site, user));
        };
        check(&terms, (1, b"admin"), &|admin| {
            assert!(admin.can_for("edit_user", 2));
            assert_eq!(admin.quick_draft(), Some(103));
            let comments = admin.recent_comments(admin.recent_posts("publish").last());
            let postless = comments.iter().find(|c| c.comment.id == 2).unwrap();
            assert!(postless.post.is_none() && postless.can_edit);
            assert_eq!(postless.user.as_ref().unwrap().id, 1);
            assert!(postless.link.ends_with("#comment-2"));
            assert_eq!(admin.active_theme().name(), "Twenty Twenty-Five");
            assert_eq!(admin.user_email(), b"admin@default-install.test");
            assert_eq!(admin.show_welcome_panel().as_deref(), Some(&b"1"[..]));
            assert_eq!(admin.published("page"), 1);
            assert_eq!(admin.moderated_comments(), 0);
            assert!(admin.comment_editable(None));
            // What capability checks of other objects read.
            assert_eq!(admin.comment_post(2), Some(0));
            assert_eq!(admin.comment_post(99), None);
            assert_eq!(admin.term_taxonomy(1).as_deref(), Some("category"));
            assert_eq!(admin.count_terms("category", None), 1);
            let (link, author) = admin.parent_comment(1).unwrap();
            assert_eq!(
                (link.ends_with("#comment-1"), &author[..]),
                (true, &b"A WordPress Commenter"[..])
            );
            assert!(admin.parent_comment(999).is_none());
            // The spam comment was approved before.
            assert!(admin.approved_before(3) && !admin.approved_before(2));
            assert!(admin.has_comments(&["", "comment"]) && !admin.has_comments(&["pingback"]));
            assert_eq!(admin.count_terms("category", Some("zzz")), 0);
            assert!(admin.term_taxonomy(999_999).is_none());
            let term = admin.terms("category").remove(0);
            assert!(admin.can_for("edit_term", term.id) && !admin.can_for("delete_term", term.id));
            assert_eq!(
                admin.term_link(&term, "category"),
                "http://default-install.test/?cat=1"
            );
            assert!(admin.user_exists(1) && !admin.user_exists(999));
            assert_eq!(
                CapabilityData::user_meta(admin, 1, "wp_capabilities").as_deref(),
                Some(&b"a:1:{s:13:\"administrator\";b:1;}"[..])
            );
            assert_eq!(
                CapabilityData::option(admin, "blogname").as_deref(),
                Some(&b"HyScribe Default Install"[..])
            );
            assert!(admin.constant("DISALLOW_UNFILTERED_HTML"));
        });
        check(&ttd, (1, b"admin"), &|admin| {
            assert_eq!(saves::Acting::constants(admin), open);
            assert!(!admin.constant("DISALLOW_UNFILTERED_HTML"));
            assert_eq!(admin.users_without_role("administrator"), [2, 3]);
            // The one post draft is by another user.
            assert!(admin.drafts().is_empty());
            assert_eq!(admin.recent_posts("future").len(), 1);
            let comments = admin.recent_comments(admin.recent_posts("publish").last());
            assert_eq!(comments.len(), 5);
            assert!(admin.can_post("edit_post", &comments[0].post.clone().unwrap()));
            let mut counts = admin.status_counts("post", None);
            counts.sort();
            let counts: Vec<(&str, u64)> = counts.iter().map(|(s, n)| (s.as_str(), *n)).collect();
            assert_eq!(counts, [("draft", 1), ("future", 1), ("publish", 57)]);
            assert_eq!(admin.status_counts("page", Some(1)).len(), 2);
            assert_eq!(admin.sticky_count("post", &[1241, 155]), 1);
            assert_eq!(admin.sticky_count("post", &[155]), 0);
            // The menus with items: five of six.
            assert_eq!(admin.popular_terms("nav_menu").len(), 5);
            assert_eq!(admin.months("post", false).first(), Some(&(2030, 1)));
            let page = admin.full_post(155).unwrap();
            assert_eq!(admin.pending_comments(&page), 1);
            assert_eq!(admin.userdata(2).unwrap().display_name, b"Theme Buster");
            let authors: Vec<u64> = admin
                .authors("edit_pages")
                .iter()
                .map(|user| user.id)
                .collect();
            assert_eq!(authors, [1]);
            assert_eq!(PostsSite::post(admin, 155).map(|post| post.id), Some(155));
            let templates = admin.page_templates("page");
            assert_eq!(templates[0].0, "page-no-title");
            let popular = admin.popular_terms("category");
            assert_eq!((popular.len(), popular[0], popular[1]), (10, 16, 7));
            assert_eq!(admin.terms("category").len(), 68);
            let sticky = admin.full_post(1241).unwrap();
            assert!(
                admin
                    .post_class("iedit", &sticky)
                    .starts_with("iedit post-1241 type-post status-publish")
            );
            assert!(
                admin
                    .post_class("iedit", &sticky)
                    .contains(" status-sticky ")
            );
            // A callback finds the row's post, as the list sets it.
            let asks: Arc<dyn hyscribe_model::hooks::Dispatch> = Arc::new(AsksPost);
            let class = hyscribe_model::hooks::scoped(&asks, || admin.post_class("", &sticky));
            assert_eq!(class, "1241");
            let slugs: Vec<Vec<u8>> = admin
                .post_terms(&sticky, "category")
                .into_iter()
                .map(|t| t.slug)
                .collect();
            assert_eq!(slugs, [b"classic".to_vec(), b"uncategorized".to_vec()]);
            let about = admin.full_post(2).unwrap();
            assert_eq!(
                admin.meta(&about, "_wp_page_template").as_deref(),
                Some(&b"default"[..])
            );
            assert!(
                String::from_utf8_lossy(&admin.excerpt(&sticky))
                    .starts_with("This is a sticky post.")
            );
            assert_eq!(admin.post_formats().len(), 9);
            let drafts = PostQuery {
                post_types: vec!["post".into()],
                statuses: vec![hyscribe_model::StatusFilter {
                    status: "draft".into(),
                    author: None,
                    post_type: None,
                }],
                limit: 5,
                ..PostQuery::default()
            };
            let (posts, found) = admin.list_posts(&drafts);
            assert_eq!((posts.len(), found), (1, 1));
            assert_eq!(admin.comment_counts().moderated, 3);
            assert_eq!(admin.published("post"), 57);
            assert_eq!(
                admin.post_meta(2, "_wp_page_template").as_deref(),
                Some(&b"default"[..])
            );
            assert!(admin.quick_draft().is_none());
        });
        check(&ttd, (2, b"themedemos"), &|author| {
            let drafts: Vec<u64> = author.drafts().iter().map(|post| post.id).collect();
            assert_eq!(drafts, [1164]);
            assert_eq!(author.own_posts("post"), 39);
        });
        check(&ttd, (3, b"themereviewteam"), &|subscriber| {
            assert!(!subscriber.can_for("edit_user", 1));
            assert!(subscriber.recent_posts("future").is_empty());
            assert_eq!(
                PageSite::user_option(subscriber, "admin_color").as_deref(),
                Some(&b"modern"[..])
            );
            let comments = subscriber.recent_comments(None);
            assert_eq!(comments.len(), 5);
            assert!(
                comments
                    .iter()
                    .all(|c| c.status == "approved" && !c.can_edit)
            );
            assert!(comments.iter().all(|c| c.comment.post_id != 1168));
            assert!(!subscriber.can_post("edit_post", &comments[0].post.clone().unwrap()));
        });
    })
    .await
    .unwrap();
}

/// The posts list's arguments, and the filters the fixture's terms make.
#[tokio::test(flavor = "multi_thread")]
async fn the_posts_list_reads_its_arguments() {
    let site = oracle_site().await;
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let reads = LoginReads::new(&site, handle, now());
        let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
        let args = |uri| list_args(&admin, uri).map(|args| (args.status, args.base));
        assert_eq!(args("/hs-admin/edit"), Some((String::new(), true)));
        assert_eq!(
            args("/hs-admin/edit?post_type=post"),
            Some((String::new(), true))
        );
        let pages = list_args(&admin, "/hs-admin/edit?post_type=page").unwrap();
        assert_eq!(
            (pages.post_type, pages.base),
            (PostType::named(b"page", Vec::new()).unwrap(), true)
        );
        assert_eq!(
            args("/hs-admin/edit?post_status=draft&post_type=post&post_status=trash"),
            Some(("trash".into(), false))
        );
        for refused in [
            "/hs-admin/edit?post_status=%FF",
            "/hs-admin/edit?post_status[]=draft",
            "/hs-admin/edit?post_type=attachment",
            "/hs-admin/edit?post_status=draft&detached=1",
            "/hs-admin/edit?mode=%FF",
            "/hs-admin/edit?paged=%FF",
            "/hs-admin/edit?order=%FF",
            "/hs-admin/edit?author=%FF",
            "/hs-admin/edit?trashed=%FF",
            "/hs-admin/edit?action=trash",
            "/hs-admin/edit?action2=trash",
            "/hs-admin/edit?_wp_http_referer[]=x",
        ] {
            assert_eq!(args(refused), None, "{refused}");
        }
        let sorted = list_args(&admin, "/hs-admin/edit?orderby=title&order=desc&paged=2").unwrap();
        assert_eq!(
            (sorted.orderby, sorted.order, sorted.paged, sorted.base),
            (
                Some("title".into()),
                Some("desc".into()),
                Some("2".into()),
                false
            )
        );
        assert!(list_args(&admin, "/hs-admin/edit?paged=2").unwrap().base);
        // `skipped` is accepted and has no notice.
        let acted = list_args(&admin, "/hs-admin/edit?ids=2&skipped=1&trashed=3").unwrap();
        let trashed = acted.counts.get(3).cloned().flatten();
        assert_eq!((acted.ids, trashed), (Some("2".into()), Some("3".into())));
        // A view mode alone keeps the base request; with the post type, not.
        for (uri, base) in [
            ("/hs-admin/edit?mode=excerpt&paged=2", true),
            ("/hs-admin/edit?mode=", false),
            ("/hs-admin/edit?mode=list&post_type=post", false),
        ] {
            let args = list_args(&admin, uri).unwrap();
            assert_eq!(args.base, base, "{uri}");
        }
        let filtered = list_args(
            &admin,
            "/hs-admin/edit?author=2&all_posts=1&show_sticky=1&m=2026102708&post_format=aside",
        )
        .unwrap();
        assert_eq!(
            (
                filtered.author.as_deref(),
                filtered.all_posts.as_deref(),
                filtered.show_sticky
            ),
            (Some("2"), Some("1"), true)
        );
        assert_eq!(
            (filtered.m.as_str(), filtered.post_format.as_str()),
            ("2026102708", "aside")
        );
        assert_eq!(
            (
                filtered.filters.year,
                filtered.filters.month,
                filtered.filters.day
            ),
            (Some(2026), Some(10), Some(27))
        );
        assert_eq!(
            filtered.filters.time,
            [hyscribe_model::TimeCondition::Hour(8)]
        );
        assert_eq!(filtered.filters.terms.len(), 1);
        let searched = list_args(&admin, "/hs-admin/edit?s=hello+world&exact=1").unwrap();
        assert_eq!(searched.search.as_deref(), Some("hello world"));
        assert_eq!(searched.filters.search, ["hello", "world"]);
        assert_eq!(searched.filters.search_count, 2);
        assert_eq!(
            (searched.filters.exact, searched.filters.sentence.as_str()),
            (true, "hello world")
        );
        // `WP_Query` searches a text of any length, `0` too, which it ranks
        // by nothing; over 1600 bytes is none.
        let zero = list_args(&admin, "/hs-admin/edit?s=0").unwrap();
        assert_eq!(zero.filters.search, ["0"]);
        let long = list_args(&admin, &format!("/hs-admin/edit?s={}", "x".repeat(1601))).unwrap();
        assert!(long.filters.search.is_empty());
        // A category's slug chooses it in the filter, as `cat` does.
        let named = list_args(&admin, "/hs-admin/edit?category_name=uncategorized").unwrap();
        assert_eq!(named.cat, "1");
        let given = list_args(&admin, "/hs-admin/edit?cat=0&tag=nothing").unwrap();
        assert_eq!(given.cat, "0");
        // `WP_Query` keeps digits, commas and minus signs, then sorts.
        for (raw, cat) in [("00", "0"), ("abc", ""), ("3x,-1", "-1,3")] {
            let args = list_args(&admin, &format!("/hs-admin/edit?cat={raw}")).unwrap();
            assert_eq!(args.cat, cat, "{raw}");
        }
    })
    .await
    .unwrap();
}

/// The posts list filtered by a term of an extension's taxonomy takes the
/// term's children from `<taxonomy>_children` where the taxonomy is
/// hierarchical, and only the term where it is flat, whatever the option
/// holds for it.
#[tokio::test(flavor = "multi_thread")]
async fn the_posts_list_takes_the_children_of_a_hierarchical_taxonomy_only() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    // Term 9801 has the child 9802 in the hierarchical `ext_cat`, whose
    // tree is stored with autoload off and read by name; the flat
    // `ext_kind` holds a tree of its own for its term 9803.
    let mut sql = String::from(
        "INSERT INTO wp_terms (term_id, name, slug, term_group) VALUES
           (9801, 'Top', 'top', 0), (9802, 'Low', 'low', 0), (9803, 'Kind', 'kind', 0);
         INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent, count) VALUES
           (9801, 9801, 'ext_cat', '', 0, 0), (9802, 9802, 'ext_cat', '', 9801, 0),
           (9803, 9803, 'ext_kind', '', 0, 0);
         INSERT INTO wp_options (option_name, option_value, autoload) VALUES
           ('ext_cat_children', 'a:1:{i:9801;a:1:{i:0;i:9802;}}', 'off'),
           ('ext_kind_children', 'a:1:{i:9803;a:1:{i:0;i:9802;}}', 'auto');",
    );
    sql.push_str(TEST_PLUGIN_ACTIVE);
    hyscribe_testkit::writes::run_sql(&db, sql).await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = logged_in(&db.name, dir.path()).await;
    let site = with_test_extension(site, dir.path());
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let reads = LoginReads::new(&site, handle, now());
        let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
        let chosen = |taxonomy: &str, term: &str| {
            let uri = format!("/hs-admin/edit?taxonomy={taxonomy}&term={term}");
            let args = list_args(&admin, &uri).unwrap();
            let [filter] = &args.filters.terms[..] else {
                panic!("{taxonomy}: {:?}", args.filters.terms);
            };
            assert_eq!(filter.taxonomy, taxonomy);
            let mut terms = filter.terms.clone();
            terms.sort_unstable();
            terms
        };
        let running = site.running.as_ref().unwrap();
        hyscribe_model::hooks::scoped(&crate::extensions::dispatch(running), || {
            assert_eq!(chosen("ext_cat", "top"), [9801, 9802]);
            assert_eq!(chosen("ext_cat", "low"), [9802]);
            assert_eq!(chosen("ext_kind", "kind"), [9803]);
        });
    })
    .await
    .unwrap();
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
}

/// Answers the global post for a post's classes.
struct AsksPost;

impl hyscribe_model::hooks::Dispatch for AsksPost {
    fn attached(&self, hook: &str) -> bool {
        hook == "post_class"
    }

    fn filter(&self, _: &str, _: Value, _: &[Value]) -> Value {
        let post = hyscribe_render::global::global().and_then(|global| global.post);
        let post = post.unwrap().to_string();
        Value::Array(vec![(Key::Int(0), Value::String(post.into_bytes()))])
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// `method` on `uri` with `cookie` and a body of `content_type`.
pub(crate) async fn send(
    site: &Arc<Site>,
    method: &str,
    uri: &str,
    cookie: &str,
    form: Option<(&str, &str)>,
) -> Response {
    send_host(site, method, uri, cookie, form, "127.0.0.1:8081").await
}

/// [`send`] with the `Host` header `host`, which the screens' canonical URL
/// follows, as `wp_admin_canonical_url()` reads `$_SERVER['HTTP_HOST']`.
pub(crate) async fn send_host(
    site: &Arc<Site>,
    method: &str,
    uri: &str,
    cookie: &str,
    form: Option<(&str, &str)>,
    host: &str,
) -> Response {
    let mut request = axum::http::Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, host)
        .header(header::COOKIE, cookie);
    let body = match form {
        Some((kind, body)) => {
            request = request.header(header::CONTENT_TYPE, kind);
            body.to_string()
        }
        None => String::new(),
    };
    let request = request.body(Body::from(body)).unwrap();
    router(Arc::clone(site)).oneshot(request).await.unwrap()
}

/// The nonce of `action` for the session of the logged in cookie in `cookies`.
pub(crate) async fn session_nonce(site: &Arc<Site>, cookies: &str, action: &str) -> String {
    nonce_of(site, cookies, 1, action).await
}

/// [`session_nonce`] of the user `user` whom `cookies` log in.
pub(crate) async fn nonce_of(site: &Arc<Site>, cookies: &str, user: u64, action: &str) -> String {
    let auth = cookies
        .split("; ")
        .find(|cookie| cookie.starts_with("hyscribe_logged_in_"))
        .unwrap();
    let value = hyscribe_phpser::urldecode(auth.split_once('=').unwrap().1.as_bytes());
    let token = hyscribe_auth::cookie::parse_auth_cookie(&value)
        .unwrap()
        .token
        .to_vec();
    let (site, handle, action) = (Arc::clone(site), Handle::current(), action.to_string());
    tokio::task::spawn_blocking(move || {
        let mut reads = LoginReads::new(&site, handle, now());
        reads.act_as(user, token);
        LoginSite::nonce(&reads, &action)
    })
    .await
    .unwrap()
}

/// An action is refused as PHP refuses it until its checks pass, then
/// answered as shadow mode answers a write; a POST whose body only PHP
/// reads is not answered.
#[tokio::test(flavor = "multi_thread")]
async fn actions_are_checked_first() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let trash = "/hs-admin/edit?action=trash&post[]=1";
    let response = send(&site, "GET", trash, &cookies, None).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let page = page_of(response).await;
    assert!(page.contains("<title>An error occurred.</title>"), "{page}");
    assert!(page.contains("The link you followed has expired."));
    let nonce = session_nonce(&site, &cookies, "bulk-posts").await;
    let valid = format!("{trash}&_wpnonce={nonce}");
    let response = send(&site, "GET", &valid, &cookies, None).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let form = "application/x-www-form-urlencoded";
    let body = format!("action=trash&post[]=1&_wpnonce={nonce}");
    let response = send(
        &site,
        "POST",
        "/hs-admin/edit",
        &cookies,
        Some((form, &body)),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let response = send(
        &site,
        "POST",
        "/hs-admin/edit",
        &cookies,
        Some((form, "x=1")),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    let json = Some(("application/json", "{\"action\":\"trash\"}"));
    let response = send(&site, "POST", "/hs-admin/edit?action=trash", &cookies, json).await;
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    let empty = Some((form, ""));
    let response = send(&site, "POST", "/hs-admin/edit", &cookies, empty).await;
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    // An empty body is an empty `$_POST`: the query's action is checked.
    let response = send(&site, "POST", trash, &cookies, empty).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

/// `admin-ajax.php` answers who is not logged in itself, and reads the
/// logged in cookie as well as the auth cookie.
#[tokio::test(flavor = "multi_thread")]
async fn ajax_actions_are_checked_first() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let ajax = "/hs-admin/admin-ajax";
    let form = "application/x-www-form-urlencoded";
    let response = send(&site, "POST", ajax, "", Some((form, "action=delete-tag"))).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(page_of(response).await, "0");
    // A visitor's heartbeat: `wp_ajax_nopriv_heartbeat()`.
    let response = send(&site, "POST", ajax, "", Some((form, "action=heartbeat"))).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        page_of(response)
            .await
            .starts_with("{\"wp-auth-check\":false,")
    );
    // `wp_ajax_nopriv_generate_password()`, by either method, and
    // `wp_ajax_generate_password()`, by POST only: 24 characters of
    // `wp_generate_password()`'s, new each time.
    let generated = async |method: &str, cookies: &str| {
        let (path, body) = match method {
            "GET" => (format!("{ajax}?action=generate-password"), None),
            _ => (ajax.to_string(), Some((form, "action=generate-password"))),
        };
        let response = send(&site, method, &path, cookies, body).await;
        assert_eq!(response.status(), StatusCode::OK, "{method} {cookies}");
        let kind = response.headers().get(header::CONTENT_TYPE).unwrap();
        assert_eq!(kind, "application/json; charset=UTF-8");
        let json = page_of(response).await;
        let password = json
            .strip_prefix("{\"success\":true,\"data\":\"")
            .and_then(|rest| rest.strip_suffix("\"}"))
            .unwrap()
            .to_string();
        assert_eq!(password.len(), 24, "{json}");
        let chars = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789!@#$%^&*()";
        assert!(password.chars().all(|c| chars.contains(c)), "{json}");
        password
    };
    let first = generated("POST", "").await;
    assert_ne!(first, generated("GET", "").await);
    assert_ne!(first, generated("POST", &cookies).await);
    let get = format!("{ajax}?action=generate-password");
    let response = send(&site, "GET", &get, &cookies, None).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(page_of(response).await, "0");
    let logged_in = cookies
        .split("; ")
        .find(|cookie| cookie.contains("logged_in"))
        .unwrap();
    let response = send(
        &site,
        "POST",
        ajax,
        logged_in,
        Some((form, "action=delete-tag")),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(page_of(response).await, "-1");
    let nonce = session_nonce(&site, &cookies, "save-color-scheme").await;
    let body = format!("action=save-user-color-scheme&color_scheme=x&nonce={nonce}");
    let response = send(&site, "POST", ajax, &cookies, Some((form, &body))).await;
    assert_eq!(response.status(), StatusCode::OK);
    let kind = response
        .headers()
        .get(header::CONTENT_TYPE)
        .unwrap()
        .clone();
    assert_eq!(kind, "application/json; charset=UTF-8");
    assert_eq!(page_of(response).await, "{\"success\":false}");
    // Without a writer, the read only site's `wp_die()` of an Ajax request.
    let body = format!("action=save-user-color-scheme&color_scheme=ocean&nonce={nonce}");
    let response = send(&site, "POST", ajax, &cookies, Some((form, &body))).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(page_of(response).await, READ_ONLY);
}

/// The checks read the referer, comments and roles from the site.
#[tokio::test(flavor = "multi_thread")]
async fn actions_read_the_site() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let request = axum::http::Request::builder()
        .uri("/hs-admin/edit?action=trash")
        .header(header::HOST, "127.0.0.1:8081")
        .header(header::COOKIE, &cookies)
        .header(
            header::REFERER,
            "http://127.0.0.1:8081/hs-admin/edit?updated=1",
        );
    let response = router(Arc::clone(&site))
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let page = page_of(response).await;
    assert!(
        page.contains("<a href=\"http://127.0.0.1:8081/hs-admin/edit\">Please try again.</a>"),
        "{page}"
    );
    let nonce = session_nonce(&site, &cookies, "bulk-users").await;
    let promote = format!("/hs-admin/users?changeit=1&new_role=king&users[]=1&_wpnonce={nonce}");
    let response = send(&site, "GET", &promote, &cookies, None).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    // Past its checks, in shadow mode: the site is read only.
    let promote = promote.replace("king", "editor");
    let response = send(&site, "GET", &promote, &cookies, None).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let page = page_of(response).await;
    let read_only = hyscribe_admin::die::page(true, "HyScribe &rsaquo; Error", READ_ONLY);
    assert_eq!(page.into_bytes(), read_only);
    let form = Some((
        "application/x-www-form-urlencoded",
        "action=dim-comment&id=1",
    ));
    let response = send(&site, "POST", "/hs-admin/admin-ajax", &cookies, form).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let form = Some((
        "application/x-www-form-urlencoded",
        "action=dim-comment&id=99",
    ));
    let response = send(&site, "POST", "/hs-admin/admin-ajax", &cookies, form).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(page_of(response).await, READ_ONLY);
    // The Customizer is not ported, whatever the action.
    for body in [
        "action=customize_save&wp_customize=on",
        "action=delete-tag&tag_ID=1&wp_customize=on",
    ] {
        let form = Some(("application/x-www-form-urlencoded", body));
        let response = send(&site, "POST", "/hs-admin/admin-ajax", &cookies, form).await;
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED, "{body}");
        assert!(page_of(response).await.is_empty(), "{body}");
    }
    // The Customizer's save checks its nonce for the active theme, then
    // writes, which a read only site refuses.
    let uuid = "customize_changeset_uuid=11111111-1111-4111-8111-111111111111";
    let body = format!("action=customize_save&{uuid}");
    let form = Some(("application/x-www-form-urlencoded", body.as_str()));
    let response = send(&site, "POST", "/hs-admin/admin-ajax", &cookies, form).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        page_of(response).await,
        "{\"success\":false,\"data\":\"invalid_nonce\"}"
    );
    let saving = session_nonce(&site, &cookies, "save-customize_twentytwentyfive").await;
    let body = format!("action=customize_save&{uuid}&nonce={saving}");
    let form = Some(("application/x-www-form-urlencoded", body.as_str()));
    let response = send(&site, "POST", "/hs-admin/admin-ajax", &cookies, form).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(page_of(response).await, READ_ONLY);
    // An action past its checks with no handler.
    let ajax = "/hs-admin/admin-ajax?action=oembed-cache";
    let response = send(&site, "GET", ajax, &cookies, None).await;
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    // `wp_ajax_rest_nonce()`, which writes nothing, answers in shadow mode
    // too: the user's `wp_rest` nonce, as `reference/admin-saves/golden.sh`
    // recorded it.
    use crate::admin::saves::tests::{ANSWERS, case_row};
    let row = case_row(ANSWERS, "ajax-rest-nonce").unwrap();
    let (status, body) = (row[1], hyscribe_testkit::unhex(row[3]));
    let ajax = "/hs-admin/admin-ajax?action=rest-nonce&_ajax_nonce=x";
    let response = send(&site, "GET", ajax, &cookies, None).await;
    assert_eq!(response.status().as_str(), status);
    let kind = response
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .unwrap();
    assert_eq!(kind, "text/html; charset=UTF-8");
    let rest = session_nonce(&site, &cookies, "wp_rest").await;
    let ours = page_of(response).await.replace(&rest, "%nonce:wp_rest%");
    assert_eq!(ours.as_bytes(), body);
    // `customize_refresh_nonces` writes nothing and answers in shadow mode
    // too; `customize_override_changeset_lock` stays 501 (ADR 0037); and
    // `customize_dismiss_autosave_or_lock` refuses in shadow mode.
    let refresh = Some((
        "application/x-www-form-urlencoded",
        "action=customize_refresh_nonces&wp_customize=on",
    ));
    let response = send(&site, "POST", "/hs-admin/admin-ajax", &cookies, refresh).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(axum::http::header::CONTENT_TYPE)
            .unwrap(),
        "application/json; charset=UTF-8"
    );
    let refreshed = page_of(response).await;
    assert!(
        refreshed.contains(&format!("\"save\":\"{saving}\"")),
        "{refreshed}"
    );
    assert!(refreshed.contains("\"customize-menus\":"), "{refreshed}");
    assert!(!refreshed.contains("\"update-widget\":"), "{refreshed}");
    let take_lock = Some((
        "application/x-www-form-urlencoded",
        "action=customize_override_changeset_lock&wp_customize=on",
    ));
    let response = send(&site, "POST", "/hs-admin/admin-ajax", &cookies, take_lock).await;
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    let dismiss_nonce = session_nonce(&site, &cookies, "customize_dismiss_autosave_or_lock").await;
    let dismiss_body = format!(
        "action=customize_dismiss_autosave_or_lock&wp_customize=on&nonce={dismiss_nonce}&dismiss_autosave=1"
    );
    let form = Some(("application/x-www-form-urlencoded", dismiss_body.as_str()));
    let response = send(&site, "POST", "/hs-admin/admin-ajax", &cookies, form).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(page_of(response).await, READ_ONLY);
    let own = format!("/hs-admin/users?changeit=1&new_role=none&users[]=1&_wpnonce={nonce}");
    let response = send(&site, "GET", &own, &cookies, None).await;
    assert!(
        page_of(response)
            .await
            .contains("cannot remove your own role")
    );
    let response = send(&site, "GET", "/hs-admin/users", &cookies, None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let wrong = "/hs-admin/edit?action=trash&post[]=1&_wpnonce=0123456789";
    let response = send(&site, "GET", wrong, &cookies, None).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let posts = session_nonce(&site, &cookies, "bulk-posts").await;
    let missing = format!("/hs-admin/edit?action=trash&post[]=999&_wpnonce={posts}");
    let response = send(&site, "GET", &missing, &cookies, None).await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    // In primary mode (here unwritable, since no auto-draft exists to write),
    // `Ajax::JsonStatus` sends the explicit 404 JSON status.
    let primary = unwritable(site, "wp_").await;
    let response = send(&primary, "POST", "/hs-admin/admin-ajax", &cookies, form).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        page_of(response).await,
        r#"{"success":false,"data":"no_auto_draft_to_delete"}"#
    );
}

/// A site icon from the database: in the admin bar and head, and on the
/// login screen.
#[tokio::test(flavor = "multi_thread")]
async fn the_site_icon_is_read_from_the_database() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress_ttd", dir.path()).await;
    let mut icon = Arc::try_unwrap(site).ok().unwrap();
    Arc::make_mut(&mut icon.options).insert("site_icon".into(), b"611".to_vec());
    let icon = Arc::new(icon);
    let uploads = "http://127.0.0.1:8081/wp-content/uploads/";
    let page = page_of(get(&icon, "/hs-admin/tools", "127.0.0.1:8081", &cookies).await).await;
    assert!(page.contains(&format!("<img class=\"site-icon\" src=\"{uploads}")));
    assert!(page.contains(&format!("<link rel=\"icon\" href=\"{uploads}")));
    let page = page_of(get(&icon, "/hs-login", "127.0.0.1:8081", "").await).await;
    assert!(page.contains(&format!("<link rel=\"apple-touch-icon\" href=\"{uploads}")));
}

/// A writer as the fixture's read only user, with `prefix`: its actions
/// run, and a write would fail, so a test never changes the fixture.
pub(crate) async fn unwritable(site: Arc<Site>, prefix: &str) -> Arc<Site> {
    let config = hyscribe_config::Database {
        user: "wordpress_read".into(),
        password: Secret::new("reference-only"),
        prefix: hyscribe_config::Prefix::new(prefix).unwrap(),
        ..hyscribe_testkit::fixture_database()
    };
    let writer = hyscribe_db::Writer::open(&config, hyscribe_config::Mode::Primary).await;
    let site = Arc::try_unwrap(site).ok().unwrap();
    Arc::new(site.with_writer(writer.unwrap()))
}

/// The users list's cases of `reference/admin-saves/golden.sh` whose rows
/// and answers the write oracle compares, in `saves`: they write, or need
/// rows the fixture lacks.
const ORACLE_CASES: [&str; 4] = [
    "users-promote",
    "users-dodelete",
    "users-dodelete-delete",
    "users-resetpassword",
];

/// The other cases that write nothing the read only user cannot.
const HTTP_CASES: [&str; 6] = [
    "user-new-bad-role",
    "destroy-sessions-self",
    "destroy-sessions-missing",
    "send-password-reset-missing",
    "options-adminhash-bad",
    "options-dismiss",
];

/// Past their checks, the actions of `reference/admin-saves/golden.sh`
/// that write nothing answer as PHP's; what PHP cannot go on with is not
/// ported, and a failed write is the database error page.
#[tokio::test(flavor = "multi_thread")]
async fn actions_answer_as_php_once_checked() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let site = unwritable(site, "wp_").await;
    let nonce = session_nonce(&site, &cookies, "bulk-users").await;
    // The cases that write nothing the read only user cannot.
    let rows = ANSWERS.lines().filter(|row| {
        let case = row.split('\t').next().unwrap_or_default();
        case.starts_with("users-") && !ORACLE_CASES.contains(&case)
            || case.starts_with("comments-")
            || HTTP_CASES.contains(&case)
    });
    for row in rows {
        let [case, status, php_location, body] = row.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{row}");
        };
        let [_, method, target, data, action, field, ..] = case_row(CASES, case).unwrap()[..]
        else {
            panic!("{case}");
        };
        let nonce = session_nonce(&site, &cookies, action).await;
        let (data, uri) = (hs(data), format!("/hs-admin/{}", hs(target)));
        let response = if method == "POST" {
            let form = (
                "application/x-www-form-urlencoded",
                &*format!("{data}&{field}={nonce}"),
            );
            send(&site, "POST", &uri, &cookies, Some(form)).await
        } else {
            let uri = format!("{uri}&{field}={nonce}");
            send(&site, "GET", &uri, &cookies, None).await
        };
        assert_eq!(response.status().as_str(), status, "{case}");
        let ours = response.headers().get(header::LOCATION);
        let ours = ours.map_or("", |to| to.to_str().unwrap());
        assert_eq!(ours, hs(php_location), "{case}");
        let php = hyscribe_testkit::unhex(body);
        if php.starts_with(b"{") {
            let kind = response.headers().get(header::CONTENT_TYPE).unwrap();
            assert_eq!(kind, "application/json; charset=UTF-8", "{case}");
        }
        assert_eq!(page_of(response).await.into_bytes(), php, "{case}");
    }
    // The current session outlasts the others' end.
    let response = send(&site, "GET", "/hs-admin/profile", &cookies, None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let promote = format!("/hs-admin/users?changeit=1&new_role=editor&_wpnonce={nonce}");
    for users in [
        "users[]=1099511627776",
        "users[]=-1",
        "users[]=1&wp_http_referer[]=x",
    ] {
        let response = send(&site, "GET", &format!("{promote}&{users}"), &cookies, None).await;
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED, "{users}");
    }
    // Arrays PHP cannot read, and `comment_footer_die()`'s page.
    let comments = session_nonce(&site, &cookies, "bulk-comments").await;
    let missing = session_nonce(&site, &cookies, "approve-comment_999").await;
    let comment = session_nonce(&site, &cookies, "delete-comment_1").await;
    for uri in [
        format!(
            "edit-comments?delete_all=1&comment_status[]=trash&pagegen_timestamp=1&_wpnonce={comments}"
        ),
        format!("edit-comments?action=approve&ids[]=1&_wpnonce={comments}"),
        format!("edit-comments?delete_all=1&pagegen_timestamp[]=1&_wpnonce={comments}"),
        format!("comment?action=approvecomment&c=999&_wpnonce={missing}"),
        format!("comment?action=spamcomment&c=1&_wp_original_http_referer[]=x&_wpnonce={comment}"),
    ] {
        let response = send(&site, "GET", &format!("/hs-admin/{uri}"), &cookies, None).await;
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED, "{uri}");
    }
    // An action whose write has no handler.
    let nonce = session_nonce(&site, &cookies, "add-user").await;
    let add = format!("action=adduser&email=x%40example.test&_wpnonce_add-user={nonce}");
    let form = ("application/x-www-form-urlencoded", add.as_str());
    let response = send(&site, "POST", "/hs-admin/user-new", &cookies, Some(form)).await;
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    // A database whose `db_version` cannot be read takes no write.
    let site = unwritable(site, "missing_").await;
    let response = send(
        &site,
        "GET",
        &format!("{promote}&users[]=1"),
        &cookies,
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let page = page_of(response).await;
    assert!(
        page.contains("Error establishing a database connection"),
        "{page}"
    );
}

/// Past its checks, a deletion asks for its confirmation as PHP does (the
/// page of `reference/users-list/golden.sh`), or goes back to the list
/// with no user; arguments not ported, a referer PHP cannot read, a user
/// missing and a POST are not answered.
#[tokio::test(flavor = "multi_thread")]
async fn deletions_are_confirmed_first() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let nonce = session_nonce(&site, &cookies, "bulk-users").await;
    let base = format!("/hs-admin/users?action=delete&user=1&_wpnonce={nonce}");
    let response = send(&site, "GET", &base, &cookies, None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let golden = include_str!("../../../hyscribe-admin/tests/golden/users-delete.tsv");
    let row = golden
        .lines()
        .find(|row| row.starts_with("users?action=delete&user=1&"));
    let php = hyscribe_testkit::unhex(row.unwrap().split('\t').nth(2).unwrap());
    let php = hyscribe_testkit::hs_admin_page(&String::from_utf8(php).unwrap());
    let page = page_of(response).await;
    assert_eq!(with_values(&php, &page), page);
    let referer = format!("{base}&wp_http_referer=%2Fhs-admin%2Fusers%3Frole%3Dauthor");
    let page = page_of(send(&site, "GET", &referer, &cookies, None).await).await;
    assert!(page.contains("name=\"wp_http_referer\" value=\"/hs-admin/users?role=author\""));
    let back = format!("/hs-admin/users?action=delete&_wpnonce={nonce}");
    let response = send(&site, "GET", &back, &cookies, None).await;
    assert_eq!(location(&response), "users");
    for more in ["&bogus=1", "&wp_http_referer[]=x", "&users[]=999"] {
        let response = send(&site, "GET", &format!("{base}{more}"), &cookies, None).await;
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED, "{more}");
    }
    let form = ("application/x-www-form-urlencoded", "x=1");
    let response = send(&site, "POST", &base, &cookies, Some(form)).await;
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
}

/// Another user's sessions all end, and PHP's answer names them.
#[tokio::test(flavor = "multi_thread")]
async fn another_user_s_sessions_end() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress_ttd", dir.path()).await;
    let sessions = hyscribe_auth::sessions::Sessions::new(dir.path());
    let origin = hyscribe_auth::sessions::Origin {
        ip: b"",
        ua: b"",
        login: now(),
    };
    let token = sessions.create(2, now() + 60, &origin).unwrap();
    let nonce = session_nonce(&site, &cookies, "update-user_2").await;
    let body = format!("action=destroy-sessions&user_id=2&nonce={nonce}");
    let form = ("application/x-www-form-urlencoded", body.as_str());
    let response = send(&site, "POST", "/hs-admin/admin-ajax", &cookies, Some(form)).await;
    let php = hyscribe_testkit::unhex(case_row(ANSWERS, "destroy-sessions-other").unwrap()[3]);
    let php = String::from_utf8(php)
        .unwrap()
        .replace("other", "Theme Buster");
    assert_eq!(page_of(response).await, php);
    assert!(sessions.standing(2, token.as_bytes(), now()).is_none());
    // The confirmation of their deletion asks what becomes of their posts.
    let nonce = session_nonce(&site, &cookies, "bulk-users").await;
    let delete = format!("/hs-admin/users?action=delete&users=2&_wpnonce={nonce}");
    let page = page_of(send(&site, "GET", &delete, &cookies, None).await).await;
    assert!(page.contains("<strong>themedemos</strong> (ID #2): What should be done"));
}

/// The fixture's administrator owns content, and no other user does.
#[tokio::test(flavor = "multi_thread")]
async fn content_has_its_owners() {
    let site = oracle_site().await;
    let handle = Handle::current();
    let owns = tokio::task::spawn_blocking(move || {
        let reads = LoginReads::new(&site, handle, now());
        let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
        (admin.owns_content(1), admin.owns_content(2))
    });
    assert_eq!(owns.await.unwrap(), (true, false));
}

/// An answer sets the cookies given, a cookie no header can carry left out.
#[test]
fn answers_set_the_cookies_given() {
    let cookies = vec!["a=1; path=/".to_string(), "b=\n".to_string()];
    let response = with_cookies(not_ported(), cookies);
    let set: Vec<_> = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .collect();
    assert_eq!(set, ["a=1; path=/"]);
}

/// Past their checks, the categories and tags actions of
/// `reference/admin-saves/golden.sh` that write nothing answer as PHP's, and
/// the screens after them are PHP's; the others are the write oracle's, in
/// `saves`.
#[tokio::test(flavor = "multi_thread")]
async fn term_actions_answer_as_php_once_checked() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let mut nonces = Vec::new();
    for action in ["add-tag", "bulk-tags", "update-tag_1", "taxinlineeditnonce"] {
        nonces.push((action, session_nonce(&site, &cookies, action).await));
    }
    let site = unwritable(site, "wp_").await;
    for case in [
        "terms-add-exists",
        "terms-add-empty",
        "terms-bulk-missing",
        "terms-edited-empty",
        "ajax-add-exists",
        "ajax-add-empty",
        "ajax-add-missing-parent",
        "ajax-add-invalid-name",
        "ajax-inline-empty",
    ] {
        let [_, _, target, data, action, field, ..] = case_row(CASES, case).unwrap()[..] else {
            panic!("{case}");
        };
        let nonce = &nonces.iter().find(|(a, _)| *a == action).unwrap().1;
        let form = (
            "application/x-www-form-urlencoded",
            &*format!("{}&{field}={nonce}", hs(data)),
        );
        let uri = format!("/hs-admin/{}", hs(target));
        let response = send(&site, "POST", &uri, &cookies, Some(form)).await;
        let php = case_row(ANSWERS, case).unwrap();
        assert_eq!(response.status().as_str(), php[1], "{case}");
        let to = response.headers().get(header::LOCATION);
        let to = to.map_or(String::new(), |to| to.to_str().unwrap().to_string());
        assert_eq!(to, hyscribe_testkit::hs_admin_page(php[2]), "{case}");
        let body = String::from_utf8(hyscribe_testkit::unhex(php[3])).unwrap();
        assert_eq!(page_of(response).await, body, "{case}");
        let Some(screen) = case_row(AFTER, case) else {
            continue;
        };
        let response = send(&site, "GET", &to, &cookies, None).await;
        assert_eq!(response.status().as_str(), screen[1], "{case}");
        let page = page_of(response).await;
        let php = String::from_utf8(hyscribe_testkit::unhex(screen[2])).unwrap();
        let php = hyscribe_testkit::hs_admin_page(&php);
        assert_eq!(page, with_values(&php, &page), "{case}");
    }
    // Not ported: the edit screen's other arguments, and the terms of a
    // taxonomy hyscribe-write does not write.
    let response = send(
        &site,
        "GET",
        "/hs-admin/term?taxonomy=category&x=1",
        &cookies,
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    let add = &nonces[0].1;
    let menu = format!(
        "action=add-tag&taxonomy=nav_menu&screen=edit-nav_menu&tag-name=X&_wpnonce_add-tag={add}"
    );
    let form = ("application/x-www-form-urlencoded", &*menu);
    let response = send(&site, "POST", "/hs-admin/admin-ajax", &cookies, Some(form)).await;
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    // A database whose `db_version` cannot be read takes no write.
    let site = unwritable(site, "missing_").await;
    let tag = format!(
        "action=add-tag&taxonomy=post_tag&screen=edit-post_tag&tag-name=X&_wpnonce_add-tag={add}"
    );
    let form = ("application/x-www-form-urlencoded", &*tag);
    let response = send(&site, "POST", "/hs-admin/admin-ajax", &cookies, Some(form)).await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
}

/// Quick Edit's row is PHP's once committed, and the add form's answer is
/// the terms list's XML; in shadow mode the Ajax actions are read only.
#[tokio::test(flavor = "multi_thread")]
async fn term_ajax_answers_are_sent_once_committed() {
    let site = oracle_site().await;
    let php = hyscribe_testkit::unhex(case_row(ANSWERS, "ajax-inline-unchanged").unwrap()[3]);
    let php = hyscribe_testkit::hs_admin_page(&String::from_utf8(php).unwrap());
    let handle = Handle::current();
    let (row, added) = tokio::task::spawn_blocking(move || {
        let reads = LoginReads::new(&site, handle, now());
        let user = hyscribe_model::User {
            id: 1,
            ..hyscribe_model::User::default()
        };
        let admin = Admin::new(&reads, &site, user);
        let asked = Asked {
            home: &site.home,
            form: None,
            ..asked("/hs-admin/admin-ajax", &[], &[])
        };
        let category = Terms::named(b"category").unwrap();
        let term = admin.terms("category").into_iter().next().unwrap();
        let row = saves::Ajax::TermRow(category.clone(), term.clone());
        let row = saves::ajax_served(&admin, &asked, row);
        let added = hyscribe_admin::terms::Added {
            term,
            term_group: 0,
            term_taxonomy_id: 1,
        };
        let xml = hyscribe_admin::terms::term_added(&admin, &category, &added, "");
        let answer = saves::ajax_served(&admin, &asked, saves::Ajax::TermAdded(category, added));
        (row, (answer, xml))
    })
    .await
    .unwrap();
    assert_eq!(page_of(row).await, php);
    let (answer, xml) = added;
    let kind = answer.headers().get(header::CONTENT_TYPE).unwrap();
    assert_eq!(kind, "text/xml; charset=UTF-8");
    assert_eq!(page_of(answer).await, xml);
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let nonce = session_nonce(&site, &cookies, "taxinlineeditnonce").await;
    let form =
        format!("action=inline-save-tax&taxonomy=category&tax_ID=1&name=X&_inline_edit={nonce}");
    let form = Some(("application/x-www-form-urlencoded", &*form));
    let response = send(&site, "POST", "/hs-admin/admin-ajax", &cookies, form).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(page_of(response).await, READ_ONLY);
}

/// A page view whose writes fail, before the page or after it, is the
/// database error page; one with nothing to write sets the cookies alone.
#[tokio::test(flavor = "multi_thread")]
async fn page_view_writes_that_fail() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let site = unwritable(site, "wp_").await;
    let host = "127.0.0.1:8081";
    let newer = format!("{cookies}; wp-settings-1=a%3D1; wp-settings-time-1=9999999999");
    for (uri, cookie) in [
        ("/hs-admin/", &cookies),
        ("/hs-admin/?welcome=0", &cookies),
        ("/hs-admin/tools", &newer),
    ] {
        let response = get(&site, uri, host, cookie).await;
        assert_eq!(
            response.status(),
            StatusCode::INTERNAL_SERVER_ERROR,
            "{uri}"
        );
        let page = page_of(response).await;
        assert!(
            page.contains("Error establishing a database connection"),
            "{uri}"
        );
    }
    // Only a list's mode and the dashboard's `welcome` save.
    for uri in [
        "/hs-admin/tools",
        "/hs-admin/tools?mode=excerpt",
        "/hs-admin/tools?welcome=0",
        "/hs-admin/edit?mode=",
    ] {
        let response = get(&site, uri, host, &cookies).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        assert!(set_cookies(&response).starts_with("wp-settings-1=deleted;"));
    }
    // The Quick Draft: a field PHP cannot trim and a post that is not an
    // auto-draft are not ported; the form after a bad nonce writes an auto-draft.
    let nonce = session_nonce(&site, &cookies, "add-post").await;
    let form = "application/x-www-form-urlencoded";
    for (body, status) in [
        ("post_ID=1&content[]=x", StatusCode::NOT_IMPLEMENTED),
        ("post_ID=1&content=x", StatusCode::NOT_IMPLEMENTED),
        (
            "post_ID=1&content=x&_wpnonce=bad",
            StatusCode::INTERNAL_SERVER_ERROR,
        ),
    ] {
        let body = format!("action=post-quickdraft-save&_wpnonce={nonce}&{body}");
        let response = send(
            &site,
            "POST",
            "/hs-admin/post",
            &cookies,
            Some((form, &body)),
        )
        .await;
        assert_eq!(response.status(), status, "{body}");
    }
    // A list's mode is not saved with a page that is not ported.
    let unported = get(
        &site,
        "/hs-admin/edit?mode=excerpt&unknown=1",
        host,
        &cookies,
    )
    .await;
    assert_eq!(unported.status(), StatusCode::NOT_IMPLEMENTED);
    // A writer that refuses the database's version begins no view, and is
    // not asked to where there is nothing to write.
    let site = unwritable(site, "missing_").await;
    let response = get(&site, "/hs-admin/", host, &cookies).await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    for (uri, cookie, status) in [
        ("/hs-admin/tools", &cookies, StatusCode::OK),
        ("/hs-admin/edit?paged=9", &newer, StatusCode::FOUND),
    ] {
        assert_eq!(
            get(&site, uri, host, cookie).await.status(),
            status,
            "{uri}"
        );
    }
}

/// `text` with each run from `start` to the next `end` replaced by `with`.
fn replaced(text: &str, (start, end): (&str, &str), with: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((at, to)) = rest
        .find(start)
        .and_then(|at| Some((at, at + rest.get(at..)?.find(end)? + end.len())))
    {
        out.push_str(rest.get(..at).unwrap());
        out.push_str(with);
        rest = rest.get(to..).unwrap();
    }
    out + rest
}

/// The Set-Cookie headers of `response` as `reference/admin-views/golden.sh`
/// masks them.
fn set_cookies(response: &Response) -> String {
    let cookies = response.headers().get_all(header::SET_COOKIE).iter();
    let cookies: Vec<String> = cookies
        .map(|cookie| {
            let cookie = cookie.to_str().unwrap();
            let cookie = replaced(
                cookie,
                ("wp-settings-time-1=", ";"),
                "wp-settings-time-1=%now%;",
            );
            let year = ("expires=", "; Max-Age=31536000");
            replaced(&cookie, year, "expires=%expires%; Max-Age=31536000")
        })
        .collect();
    cookies.join(" | ")
}

/// The requests of `reference/admin-views/golden.sh`, in order, in primary
/// mode over a fresh copy of the default install, really writing: each
/// answer, cookie and page is PHP's.
#[tokio::test(flavor = "multi_thread")]
async fn page_views_and_screen_state_write_as_php() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in(&db.name, dir.path()).await;
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary).await;
    let site = Arc::new(
        Arc::try_unwrap(site)
            .ok()
            .unwrap()
            .with_writer(writer.unwrap()),
    );
    let golden = include_str!("../../../hyscribe-admin/tests/golden/admin-views.tsv");
    let cases = include_str!("../../../../reference/admin-views/cases.list");
    let cases = cases.lines().filter(|line| !line.starts_with('#'));
    for (row, line) in golden.lines().zip(cases) {
        let [case, status, php_location, php_cookies, body] =
            row.split('\t').collect::<Vec<_>>()[..]
        else {
            panic!("{row}");
        };
        let [_, method, target, data, action, field, cookie] =
            line.split('\t').collect::<Vec<_>>()[..]
        else {
            panic!("{line}");
        };
        let uri = format!("/hs-admin/{}", target.replace(".php", ""));
        let jar = match cookie {
            "-" => cookies.clone(),
            cookie => format!("{cookies}; {cookie}"),
        };
        let response = if method == "POST" {
            let nonce = match action {
                "-" => "bad".to_string(),
                action => session_nonce(&site, &cookies, action).await,
            };
            let form = format!("{data}&{field}={nonce}");
            let form = ("application/x-www-form-urlencoded", form.as_str());
            send(&site, "POST", &uri, &jar, Some(form)).await
        } else {
            send(&site, "GET", &uri, &jar, None).await
        };
        assert_eq!(response.status().as_str(), status, "{case}");
        let ours = response.headers().get(header::LOCATION);
        let php_location = php_location
            .replace("/wp-admin/", "/hs-admin/")
            .replace(".php", "");
        assert_eq!(
            ours.map_or("", |l| l.to_str().unwrap()),
            php_location,
            "{case}"
        );
        assert_eq!(set_cookies(&response), php_cookies, "{case}");
        // `admin-ajax.php`'s answers are not pages: JSON, or text.
        if target == "admin-ajax.php" {
            let kind = response.headers().get(header::CONTENT_TYPE).unwrap();
            // The body is hex: `{` is `7b`.
            let json = body.starts_with("7b");
            assert_eq!(
                kind.to_str().unwrap().starts_with("application/json"),
                json,
                "{case}"
            );
            assert!(response.headers().contains_key("x-robots-tag"), "{case}");
        }
        let dates = ("<time datetime=\"", "</time>");
        let page = replaced(
            &page_of(response).await,
            dates,
            "<time datetime=\"%date%\">%date%</time>",
        );
        let page = hyscribe_testkit::settled_page(&page);
        let php = String::from_utf8(hyscribe_testkit::unhex(body)).unwrap();
        // The draft an earlier case writes puts its month in the date filter;
        // the golden was recorded in December 2026.
        let this_month = |format| hyscribe_render::date::format_unix(format, now(), Zone::Utc);
        let php = hyscribe_testkit::hs_admin_page(&php).replace(
            "value='202612'>December 2026<",
            &format!("value='{}'>{}<", this_month("Ym"), this_month("F Y")),
        );
        let php = hyscribe_testkit::settled_page(&of_last_year(&php));
        assert_eq!(with_values(&php, &page), page, "{case}");
    }
    assert_eq!(golden.lines().count(), 21);
}

/// The scratch databases, `wordpress_saves` and the copies beside it, which
/// each test that takes one reloads: tests run side by side, one to a copy.
pub(crate) static SAVES: hyscribe_testkit::saves::Saves = hyscribe_testkit::saves::Saves::new();

/// One test at a time writing comments on the fixture database, whose rows
/// two transactions inserting at once can deadlock on.
pub(crate) static COMMENT_ROWS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// In primary mode a Settings save's notice shows on the screen it sends
/// back, which deletes it, so a reload shows none; shadow mode only reads.
#[tokio::test(flavor = "multi_thread")]
async fn a_saved_notice_shows_once() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in(&db.name, dir.path()).await;
    let nonce = session_nonce(&site, &cookies, "writing-options").await;
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary).await;
    let site = Arc::try_unwrap(site).ok().unwrap();
    let site = Arc::new(site.with_writer(writer.unwrap()));
    let form = format!(
        "option_page=writing&action=update&_wp_http_referer=%2Fhs-admin%2Foptions-writing&default_category=1&_wpnonce={nonce}"
    );
    let form = ("application/x-www-form-urlencoded", form.as_str());
    let saved = send(&site, "POST", "/hs-admin/options", &cookies, Some(form)).await;
    let back = location(&saved).to_string();
    assert_eq!(back, "/hs-admin/options-writing?settings-updated=true");
    let notice = "<p><strong>Settings saved.</strong></p>";
    // Other views leave the notice: a Settings screen not sent back, and a
    // page that writes for another reason.
    for other in ["/hs-admin/options-writing", "/hs-admin/edit?mode=excerpt"] {
        let viewed = send(&site, "GET", other, &cookies, None).await;
        assert_eq!(viewed.status(), StatusCode::OK, "{other}");
    }
    let first = page_of(send(&site, "GET", &back, &cookies, None).await).await;
    assert!(first.contains(notice));
    let again = page_of(send(&site, "GET", &back, &cookies, None).await).await;
    assert!(!again.contains(notice));
}

/// A list sent back by its own form is redirected before it reads the
/// mode, so its `mode` is not saved; the list asked for it is.
#[tokio::test(flavor = "multi_thread")]
async fn a_list_sent_back_saves_no_mode() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in(&db.name, dir.path()).await;
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary).await;
    let site = Arc::try_unwrap(site).ok().unwrap();
    let site = Arc::new(site.with_writer(writer.unwrap()));
    let sent = "/hs-admin/edit?mode=excerpt&_wp_http_referer=%2Fhs-admin%2Fedit";
    let back = send(&site, "GET", sent, &cookies, None).await;
    assert_eq!(back.status(), StatusCode::FOUND);
    let list = page_of(send(&site, "GET", "/hs-admin/edit", &cookies, None).await).await;
    assert!(list.contains("table-view-list"), "{list}");
    let asked = send(&site, "GET", "/hs-admin/edit?mode=excerpt", &cookies, None).await;
    assert_eq!(asked.status(), StatusCode::OK);
    let list = page_of(send(&site, "GET", "/hs-admin/edit", &cookies, None).await).await;
    assert!(list.contains("table-view-excerpt"), "{list}");
}

/// The General, Writing and Reading screens read an option stored with
/// autoload off, no or auto-off by name, as `get_option()` does: the same
/// values stored autoloaded and stored off make one page, which differs
/// from the default install's.
#[tokio::test(flavor = "multi_thread")]
async fn settings_screens_read_options_stored_with_autoload_off() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    let screens = async |flags: Option<[&str; 3]>| {
        hyscribe_testkit::writes::load_default_install(&db)
            .await
            .unwrap();
        if let Some([first, second, third]) = flags {
            let sql = format!(
                "INSERT INTO wp_options (option_name, option_value, autoload) VALUES \
                 ('show_on_front', 'page', '{first}'), ('page_on_front', '2', '{second}'), \
                 ('page_for_posts', '4', '{third}'), ('timezone_string', 'Asia/Kolkata', '{first}'), \
                 ('users_can_register', '1', '{second}'), ('default_comment_status', 'closed', '{third}'), \
                 ('posts_per_page', '3', '{first}'), ('blogdescription', 'Off tagline', '{second}') \
                 ON DUPLICATE KEY UPDATE option_value = VALUES(option_value), autoload = VALUES(autoload)"
            );
            hyscribe_testkit::writes::run_sql(&db, sql).await.unwrap();
        }
        saves_changed();
        let dir = tempfile::tempdir().unwrap();
        let (site, cookies) = logged_in(&db.name, dir.path()).await;
        let mut pages = Vec::new();
        for screen in ["general", "writing", "reading"] {
            let path = format!("/hs-admin/options-{screen}");
            let reply = send(&site, "GET", &path, &cookies, None).await;
            assert_eq!(reply.status(), StatusCode::OK, "{path}");
            pages.push(page_of(reply).await);
        }
        pages
    };
    let default = screens(None).await;
    let loaded = screens(Some(["on", "yes", "auto-on"])).await;
    let off = screens(Some(["off", "no", "auto-off"])).await;
    assert_ne!(loaded, default);
    assert!(loaded[0].contains("Off tagline"));
    // The nonces differ with each login.
    let masked = |page: &String| {
        let mut out = String::new();
        let mut token = String::new();
        for c in page.chars().chain(Some(' ')) {
            if c.is_ascii_alphanumeric() {
                token.push(c);
                continue;
            }
            let nonce = token.len() == 10 && token.bytes().all(|b| b.is_ascii_hexdigit());
            out.push_str(if nonce { "%nonce%" } else { &token });
            token.clear();
            out.push(c);
        }
        out
    };
    for (off, loaded) in off.iter().zip(&loaded) {
        let (off, loaded) = (masked(off), masked(loaded));
        let differ: Vec<_> = off
            .lines()
            .zip(loaded.lines())
            // The clock lines and the formats' samples tick.
            .filter(|(a, b)| a != b && !a.contains("time is <code>"))
            .filter(|(a, _)| !a.contains("date-time-text"))
            .collect();
        assert!(differ.is_empty(), "{differ:#?}");
        assert_eq!(off.lines().count(), loaded.lines().count());
    }
}

/// In primary mode a view of the Permalinks screen refreshes the rewrite
/// rules a structure change left stale; other screens' writes and
/// shadow mode leave them.
#[tokio::test(flavor = "multi_thread")]
async fn the_permalinks_screen_refreshes_the_rules() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let open = async || {
        let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary).await;
        writer.unwrap()
    };
    let writer = open().await.unwrap();
    let mut write = writer.begin().await.unwrap();
    let page = hyscribe_phpser::Value::String(b"page".to_vec());
    hyscribe_write::options::update_option(&mut write, "show_on_front", &page, None)
        .await
        .unwrap();
    let structure = hyscribe_phpser::Value::String(b"/%postname%/".to_vec());
    hyscribe_write::options::update_option(&mut write, "permalink_structure", &structure, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let rules = async || {
        let mut write = writer.begin().await.unwrap();
        let rules = write.option_value("rewrite_rules").await.unwrap().unwrap();
        String::from_utf8(rules).unwrap()
    };
    let dir = tempfile::tempdir().unwrap();
    let (shadow, cookies) = logged_in(&db.name, dir.path()).await;
    let front = async || {
        let mut write = writer.begin().await.unwrap();
        write.option_value("show_on_front").await.unwrap().unwrap()
    };
    let reading = "/hs-admin/options-reading";
    let page = page_of(send(&shadow, "GET", reading, &cookies, None).await).await;
    assert!(page.contains(r#"value="posts"  checked='checked'"#));
    assert_eq!(front().await, b"page");
    let permalinks = "/hs-admin/options-permalink";
    let viewed = send(&shadow, "GET", permalinks, &cookies, None).await;
    assert_eq!(viewed.status(), StatusCode::OK);
    assert_eq!(rules().await, "");
    let site = Arc::try_unwrap(shadow).ok().unwrap();
    let site = Arc::new(site.with_writer(open().await));
    // A view that writes for another reason: the notices a save left.
    let writing = "/hs-admin/options-writing?settings-updated=true";
    let viewed = send(&site, "GET", writing, &cookies, None).await;
    assert_eq!(viewed.status(), StatusCode::OK);
    assert_eq!(rules().await, "");
    let viewed = send(&site, "GET", permalinks, &cookies, None).await;
    assert_eq!(viewed.status(), StatusCode::OK);
    assert!(rules().await.starts_with("a:97:{"));
    assert_eq!(front().await, b"page");
    let page = page_of(send(&site, "GET", reading, &cookies, None).await).await;
    assert!(page.contains(r#"value="posts"  checked='checked'"#));
    assert_eq!(front().await, b"posts");
}

/// `page` from the heading of section `id` to its table's end.
fn health_section<'a>(page: &'a str, id: &str) -> &'a str {
    let start = page
        .find(&format!("<button id=\"health-check-section-{id}\""))
        .unwrap();
    let length = page.get(start..).unwrap().find("</table>").unwrap();
    page.get(start..start + length).unwrap()
}

/// Site Health's Info tab: WordPress's section as PHP shows the
/// fixture, the database server and HyScribe's own section as configured;
/// another tab, an argument, or a theme the site does not have is not
/// ported.
#[tokio::test(flavor = "multi_thread")]
async fn the_site_health_info_tab() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let host = "127.0.0.1:8081";
    let path = "/hs-admin/site-health?tab=debug";
    let page = page_of(get(&site, path, host, &cookies).await).await;
    let golden = include_str!("../../../hyscribe-admin/tests/golden/site-health.tsv");
    let row = golden.lines().next().unwrap();
    let php = hyscribe_testkit::unhex(row.rsplit('\t').next().unwrap());
    let php = hyscribe_testkit::hs_admin_page(&String::from_utf8(php).unwrap());
    assert_eq!(
        health_section(&page, "wp-core"),
        health_section(&php, "wp-core")
    );
    let copied = |page: &str| {
        let start = page.find("### wp-core ###").unwrap();
        let end = page.get(start..).unwrap().find("\n\n###").unwrap();
        page.get(start..start + end).unwrap().to_string()
    };
    assert_eq!(copied(&page), copied(&php));
    assert!(page.contains(
        "href=\"http://127.0.0.1:8081/hs-admin/site-health?tab=debug\" class=\"health-check-tab active\""
    ));
    let (server, _) = site.db.server().await.unwrap();
    let rows = [
        format!("<tr><th scope=\"row\">Server version</th><td>{server}</td></tr>"),
        "<tr><th scope=\"row\">Table prefix</th><td>wp_</td></tr>".into(),
        "<tr><th scope=\"row\">Database username</th><td>wordpress</td></tr>".into(),
        "<tr><th scope=\"row\">Binary location</th><td>/srv/hyscribe/hyscribe</td></tr>".into(),
        "<tr><th scope=\"row\">Mode</th><td>Shadow (read only)</td></tr>".into(),
        "(LOGIN_LIMIT_ADDRESS)</th><td>5</td></tr><tr><th scope=\"row\">Failed logins allowed per account (LOGIN_LIMIT_ACCOUNT)</th><td>10</td></tr><tr><th scope=\"row\">Login limit window (LOGIN_LIMIT_WINDOW)</th><td>900 seconds</td></tr><tr><th scope=\"row\">New accounts allowed per address in an hour (REGISTRATION_LIMIT_ADDRESS)</th><td>3</td></tr>".into(),
        "<tr><th scope=\"row\">Max effective file size</th><td>2 MB</td></tr>".into(),
    ];
    for row in rows {
        assert!(page.contains(&row), "{row}");
    }
    for path in [
        "/hs-admin/site-health?tab=status",
        "/hs-admin/site-health?tab=debug&x=1",
        "/hs-admin/site-health?tab[]=debug",
    ] {
        let response = get(&site, path, host, &cookies).await;
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED, "{path}");
    }
    // `UPLOAD_MAX_SIZE`'s default, and primary mode's writer.
    let mut configured = Arc::try_unwrap(site).ok().unwrap();
    configured.install = crate::unconfigured();
    let site = unwritable(Arc::new(configured), "wp_").await;
    let page = page_of(get(&site, path, host, &cookies).await).await;
    assert!(page.contains("<tr><th scope=\"row\">Max effective file size</th><td>64 MB</td></tr>"));
    assert!(page.contains("<tr><th scope=\"row\">Mode</th><td>Primary</td></tr>"));
    let mut gone = Arc::try_unwrap(site).ok().unwrap();
    for name in ["stylesheet", "template"] {
        Arc::make_mut(&mut gone.options).insert(name.into(), b"gone".to_vec());
        let site = Arc::new(gone);
        let response = get(&site, path, host, &cookies).await;
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED, "{name}");
        gone = Arc::try_unwrap(site).ok().unwrap();
        Arc::make_mut(&mut gone.options).insert("stylesheet".into(), b"twentytwentyfive".to_vec());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn site_health_lists_installed_extensions() {
    use crate::extensions::tests::{MANIFEST, install_as};

    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let plugins = dir.path().join("plugins");
    let manifest = MANIFEST
        .replace("HyScribe Test", "<em>Local</em> & Test")
        .replace("author = \"HyScribe\"", "author = \"A <B>\"");
    install_as(&plugins, &manifest);
    let site = Arc::into_inner(site).unwrap();
    let site = Arc::new(site.with_extensions(&plugins, &dir.path().join("themes")));
    let path = "/hs-admin/site-health?tab=debug";
    let page = page_of(get(&site, path, "127.0.0.1:8081", &cookies).await).await;
    let copied = "Local &amp; Test: version: 0.1.0, author: A &lt;B&gt;";
    assert!(page.contains(&format!("### wp-plugins-inactive (1) ###\n\n{copied}\n\n")));
    let section = health_section(&page, "wp-plugins-inactive");
    let label = "&lt;em&gt;Local&lt;/em&gt; &amp; Test";
    assert!(section.contains(&format!(
        "{label}</th><td>Version 0.1.0 by A &lt;B&gt;</td>"
    )));
}

/// The info tab's HyScribe section shows the page cache the site runs.
#[tokio::test(flavor = "multi_thread")]
async fn the_site_health_info_tab_shows_the_page_cache() {
    let dir = tempfile::tempdir().unwrap();
    let (_, cookies) = logged_in("wordpress", dir.path()).await;
    let site = Arc::try_unwrap(crate::tests::oracle_site().await).unwrap();
    let sessions = hyscribe_auth::sessions::Sessions::new(dir.path());
    let site = salted(site.with_install(oracle_install())).with_sessions(sessions);
    let on = hyscribe_config::PageCache {
        on: true,
        ttl: 600,
        max_size: 1 << 20,
        cdn_ttl: None,
    };
    let site = Arc::new(
        site.with_page_cache_in(&dir.path().join("cache"), on)
            .unwrap(),
    );
    let path = "/hs-admin/site-health?tab=debug";
    let page = page_of(get(&site, path, "127.0.0.1:8081", &cookies).await).await;
    assert!(
        page.contains("Page cache time to live (PAGE_CACHE_TTL)"),
        "{page}"
    );
}

/// With `CDN_CACHE_TTL`, the site tells a shared cache it may keep only
/// the visitors' pages, posts feeds and sitemaps the page cache keeps, with
/// the page cache on and off: never a logged in user's view, a search, a
/// preview, a commenter's view, a 404, login, the admin, the REST API or
/// `wp-cron.php`. Without the key, nothing is told.
#[tokio::test(flavor = "multi_thread")]
async fn only_kept_pages_are_shared_with_a_cdn() {
    let dir = tempfile::tempdir().unwrap();
    let (_, cookies) = logged_in("wordpress", dir.path()).await;
    let host = "127.0.0.1:8081";
    let told = |response: &Response| {
        let headers = response.headers();
        let control = headers.get(header::CACHE_CONTROL);
        let shared = control.is_some_and(|c| c == "public, max-age=0, s-maxage=120");
        let cdn = headers.get("cdn-cache-control");
        assert_eq!(shared, cdn.is_some_and(|c| c == "max-age=120"));
        shared
    };
    let names = crate::login::Names::new(&*crate::tests::oracle_site().await);
    let commenter = format!("comment_author_{}=Ann", names.hash);
    for on in [false, true] {
        let site = Arc::try_unwrap(crate::tests::oracle_site().await).unwrap();
        let sessions = hyscribe_auth::sessions::Sessions::new(dir.path());
        let site = salted(site.with_install(oracle_install())).with_sessions(sessions);
        let config = hyscribe_config::PageCache {
            on,
            ttl: 600,
            max_size: 1 << 20,
            cdn_ttl: Some(120),
        };
        let cache = dir.path().join("cache");
        let site = Arc::new(site.with_page_cache_in(&cache, config).unwrap());
        for target in [
            "/",
            "/?p=1",
            "/?page_id=2",
            "/?cat=1",
            "/?feed=rss2",
            "/?sitemap=index",
        ] {
            for round in ["miss", "hit"] {
                let response = get(&site, target, host, "").await;
                assert_eq!(response.status(), StatusCode::OK, "{target}");
                assert!(told(&response), "{target} {round} {on}");
            }
        }
        for target in ["/", "/?p=1", "/?feed=rss2"] {
            let response = get(&site, target, host, &cookies).await;
            assert!(!told(&response), "{target} logged in");
            let control = response.headers().get(header::CACHE_CONTROL).unwrap();
            assert_eq!(
                control,
                "no-cache, must-revalidate, max-age=0, no-store, private"
            );
        }
        let views = [
            ("/?p=1", commenter.as_str()),
            ("/?p=1", "wp-postpass_abc=x"),
            ("/?s=hello", ""),
            ("/?p=1&preview=true", ""),
            ("/?p=1&replytocom=1", ""),
            ("/?p=1&unapproved=1&moderation-hash=x", ""),
            ("/?p=999999", ""),
            ("/?feed=comments-rss2", ""),
            ("/robots.txt", ""),
            ("/hs-login", ""),
            ("/wp-login.php", ""),
            ("/hs-admin/", ""),
            ("/?rest_route=/", ""),
            ("/wp-json/wp/v2/posts", ""),
            ("/wp-cron.php", ""),
        ];
        for (target, cookie) in views {
            let response = get(&site, target, host, cookie).await;
            assert!(!told(&response), "{target} {cookie}");
        }
    }
    let plain = Arc::try_unwrap(crate::tests::oracle_site().await).unwrap();
    let config = hyscribe_config::PageCache {
        on: false,
        ttl: 600,
        max_size: 1 << 20,
        cdn_ttl: None,
    };
    let plain = Arc::new(plain.with_page_cache_in(dir.path(), config).unwrap());
    let response = get(&plain, "/", host, "").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers().get(header::CACHE_CONTROL), None);
    assert_eq!(response.headers().get("cdn-cache-control"), None);
}

mod clean_urls;
mod comment_saves;
mod folder;
mod isolation;
mod list_search;
mod passwords;
mod revisions;

/// The attachment edit screen of a post nobody else is editing takes the
/// user's edit lock in primary mode and answers 501 in shadow mode, which
/// writes nothing; another user's fresh lock stays, with the dialog.
#[tokio::test(flavor = "multi_thread")]
async fn an_attachment_edit_screen_takes_the_lock() {
    use hyscribe_db::Meta;
    use sqlx::{Connection as _, Executor as _};
    let _saves = SAVES.lock().await;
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
    let content = include_str!("../../../../reference/attachment-edit/content.sql");
    let content = content.split("-- cleanup").next().unwrap().to_string();
    conn.execute(sqlx::raw_sql(sqlx::AssertSqlSafe(content)))
        .await
        .unwrap();
    let held = format!("{}:2", crate::now() + 100);
    let held = format!(
        "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES (803, '_edit_lock', '{held}')"
    );
    conn.execute(sqlx::raw_sql(sqlx::AssertSqlSafe(held)))
        .await
        .unwrap();
    let open = async || {
        let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary).await;
        writer.unwrap()
    };
    let writer = open().await.unwrap();
    let lock = async |id: u64| {
        let mut write = writer.begin().await.unwrap();
        let lock = write
            .meta_value(Meta::Post, id, "_edit_lock")
            .await
            .unwrap();
        lock.map(|lock| String::from_utf8(lock).unwrap())
    };
    let dir = tempfile::tempdir().unwrap();
    let (shadow, cookies) = logged_in(&db.name, dir.path()).await;
    let view = |id: u64| format!("/hs-admin/post?post={id}&action=edit");
    let host = "127.0.0.1:8081";
    let shut = get(&shadow, &view(801), host, &cookies).await;
    assert_eq!(shut.status(), StatusCode::NOT_IMPLEMENTED);
    assert_eq!(lock(801).await, None);
    let site = Arc::try_unwrap(shadow).ok().unwrap();
    let site = Arc::new(site.with_writer(open().await));
    let page = page_of(get(&site, &view(801), host, &cookies).await).await;
    assert!(page.contains("id=\"active_post_lock\" value=\""));
    let stored = lock(801).await.unwrap();
    assert!(stored.ends_with(":1"), "{stored}");
    assert!(page.contains(&format!("id=\"active_post_lock\" value=\"{stored}\"")));
    // Another user's fresh lock is not taken over.
    let before = lock(803).await;
    let page = page_of(get(&site, &view(803), host, &cookies).await).await;
    assert!(!page.contains("id=\"active_post_lock\""));
    assert_eq!(lock(803).await, before);
    // A screen that is not served, or not an attachment's, writes no lock.
    let response = get(&site, &view(9999), host, &cookies).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(lock(9999).await, None);
    let response = get(&site, "/hs-admin/post?post=-5&action=edit", host, &cookies).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    // Nor does a query that does not ask to edit, or has an argument not ported.
    for query in ["post=801", "post=801&action=edit&other=1"] {
        let before = lock(801).await;
        get(&site, &format!("/hs-admin/post?{query}"), host, &cookies).await;
        assert_eq!(lock(801).await, before, "{query}");
    }
    // A post's lock is the block editor's to take.
    let response = get(&site, &view(1), host, &cookies).await;
    assert_eq!(response.status(), StatusCode::OK);
    // Nor does an attachment in the Trash.
    let trashed = "UPDATE wp_posts SET post_status = 'trash' WHERE ID = 805";
    conn.execute(sqlx::raw_sql(trashed)).await.unwrap();
    let response = get(&site, &view(805), host, &cookies).await;
    assert_ne!(response.status(), StatusCode::NOT_IMPLEMENTED);
    assert_eq!(lock(805).await, None);
}

/// A draft's comments are listed, the toolbar previewing the draft, as
/// `cdraft` of `comments-list.tsv`; a type no list shows is not ported.
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_s_comments_are_listed() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in(&db.name, dir.path()).await;
    let path = "/hs-admin/edit-comments?p=3";
    // The Privacy Policy page is a draft.
    let page = page_of(get(&site, path, "127.0.0.1:8081", &cookies).await).await;
    assert!(page.contains(
        "<li role='group' id='wp-admin-bar-preview'><a class='ab-item' role=\"menuitem\" href='http://127.0.0.1:8081/?page_id=3&#038;preview=true' target='wp-preview-3'>View Page</a></li>"
    ));
    assert!(!page.contains("id='wp-admin-bar-view'"));
    let block = "UPDATE wp_posts SET post_type = 'wp_block' WHERE ID = 3";
    hyscribe_testkit::writes::run_sql(&db, block.into())
        .await
        .unwrap();
    let response = get(&site, path, "127.0.0.1:8081", &cookies).await;
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
}

/// The Site Health checks over `admin-ajax.php`: the Status tab's counts
/// are kept as the transient the dashboard reads, the checks HyScribe has
/// no test for answer an error, and counts that PHP would repair are 501.
#[tokio::test(flavor = "multi_thread")]
async fn the_site_health_checks_answer_over_ajax() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in(&db.name, dir.path()).await;
    let result = session_nonce(&site, &cookies, "health-check-site-status-result").await;
    let status = session_nonce(&site, &cookies, "health-check-site-status").await;
    let open = async || {
        let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary).await;
        writer.unwrap()
    };
    let writer = open().await.unwrap();
    let site = Arc::try_unwrap(site).ok().unwrap();
    let site = Arc::new(site.with_writer(open().await));
    let ajax = async |body: String| {
        let form = Some(("application/x-www-form-urlencoded", body.as_str()));
        let response = send(&site, "POST", "/hs-admin/admin-ajax", &cookies, form).await;
        (response.status(), page_of(response).await)
    };
    let counts = "counts[good]=5&counts[recommended]=1&counts[critical]=0";
    let sent = ajax(format!(
        "action=health-check-site-status-result&_wpnonce={result}&{counts}"
    ));
    assert_eq!(sent.await, (StatusCode::OK, "{\"success\":true}".into()));
    let mut write = writer.begin().await.unwrap();
    let kept = write
        .option_value("_transient_health-check-site-status-result")
        .await;
    let kept = kept.unwrap().unwrap();
    assert_eq!(kept, br#"{"good":"5","recommended":"1","critical":"0"}"#);
    drop(write);
    for (action, nonce) in [
        ("health-check-dotorg-communication", &status),
        ("health-check-background-updates", &status),
        ("health-check-loopback-requests", &status),
        ("health-check-get-sizes", &result),
    ] {
        let sent = ajax(format!("action={action}&_wpnonce={nonce}")).await;
        assert_eq!(
            sent,
            (StatusCode::OK, "{\"success\":false}".into()),
            "{action}"
        );
        let sent = ajax(format!("action={action}&_wpnonce=0123456789")).await;
        assert_eq!(sent, (StatusCode::FORBIDDEN, "-1".into()), "{action}");
    }
    let bad = format!("action=health-check-site-status-result&_wpnonce={result}&counts=%FF");
    assert_eq!(ajax(bad).await.0, StatusCode::NOT_IMPLEMENTED);
}

/// The posts list reads its posts' meta, terms and held comments with the
/// list, and answers what a read of each post answers.
#[tokio::test(flavor = "multi_thread")]
async fn the_posts_list_reads_its_posts_at_once() {
    let mut config = crate::tests::fixture_config();
    config.name = "wordpress_ttd".into();
    let db = hyscribe_db::Db::connect(&config)
        .await
        .expect(hyscribe_testkit::NO_FIXTURE_DATABASE);
    let site = Arc::new(Site::load(db, None, None).await.unwrap());
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let reads = LoginReads::new(&site, handle, now());
        let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
        let query = PostQuery {
            post_types: vec!["post".into(), "page".into()],
            limit: 500,
            ..PostQuery::default()
        };
        let (posts, _) = PostsSite::list_posts(&admin, &query);
        assert!(posts.iter().any(|post| post.id == 155));
        let listed = site.waits.load(std::sync::atomic::Ordering::Relaxed);
        let mut authors = std::collections::BTreeSet::new();
        let mut answers = Vec::new();
        for post in &posts {
            authors.insert(post.author);
            answers.push((
                PostsSite::pending_comments(&admin, post),
                PostsSite::meta(&admin, post, "_thumbnail_id"),
                PostsSite::post_terms(&admin, post, "post_tag"),
                PostsSite::userdata(&admin, post.author),
            ));
            assert_eq!(
                CapabilityData::post(&admin, post.id).map(|p| p.id),
                Some(post.id)
            );
        }
        // One read for each author, none for the posts.
        assert_eq!(
            site.waits.load(std::sync::atomic::Ordering::Relaxed),
            listed + authors.len() as u32
        );
        for (post, answer) in posts.iter().zip(answers) {
            let db = &site.db;
            let one = (
                reads.reads.wait(db.pending_comments(post.id)),
                reads.reads.wait(db.post_meta(post.id, "_thumbnail_id")),
                reads.reads.wait(db.post_terms(post.id, "post_tag")),
                reads.reads.wait(db.user(post.author)),
            );
            assert_eq!(answer, one, "post {}", post.id);
        }
    })
    .await
    .unwrap();
}

/// The Users list links to each author's archive only while author
/// archives are served.
#[tokio::test(flavor = "multi_thread")]
async fn view_links_follow_author_archives() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let users = async |site: &Arc<Site>| {
        page_of(get(site, "/hs-admin/users", "127.0.0.1:8081", &cookies).await).await
    };
    let page = users(&site).await;
    assert!(page.contains("<strong><a href=") && !page.contains("View posts by"));
    let site = Arc::new(
        Arc::try_unwrap(site)
            .ok()
            .unwrap()
            .with_author_archives(true),
    );
    let page = users(&site).await;
    assert!(
        page.contains("aria-label=\"View posts by admin\">View</a>"),
        "{page}"
    );
}

/// PHP's users list without the administrator's View link, which a row
/// has only where HyScribe serves author archives, off in the fixture.
fn unviewed(php: &str) -> String {
    let view = " | </span><span class='view'><a href=\"http://127.0.0.1:8081/?author=1\" aria-label=\"View posts by admin\">View</a></span>";
    php.replacen(view, "</span>", 1)
}

/// A save's notice belongs to the user who saved and the extension that
/// registered its group, and to no other extension's page.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_s_notice_belongs_to_the_extension_of_its_group() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    hyscribe_testkit::writes::run_sql(&db, TEST_PLUGIN_ACTIVE.to_string())
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = logged_in(&db.name, dir.path()).await;
    let site = with_test_extension(site, dir.path());
    let request = &site.running.as_ref().unwrap().request;
    let group = b"hyscribe_test".to_vec();
    let owners = request.group_owners(&group);
    assert!(!owners.is_empty());
    let place = request.index(&owners[0]).unwrap();
    let saved = |group: &[u8], owners: Vec<String>| SettingsReturn {
        user: 1,
        until: 0,
        group: group.to_vec(),
        owners,
        errors: Vec::new(),
    };
    assert!(saved(&group, owners.clone()).owns(1, request, place));
    assert!(!saved(&group, owners.clone()).owns(2, request, place));
    assert!(!saved(&group, owners.clone()).owns(1, request, place + 1));
    assert!(!saved(&group, vec!["other".into()]).owns(1, request, place));
    assert!(!saved(b"hyscribe_other", owners).owns(1, request, place));
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
}

/// Site Health reads an installed theme's files from the themes folder of
/// the running extensions, and none where the site runs no extensions or
/// the folder is not there.
#[tokio::test(flavor = "multi_thread")]
async fn site_health_finds_an_installed_theme_in_the_themes_folder() {
    use hyscribe_admin::site_health::HealthSite;
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    hyscribe_testkit::writes::run_sql(&db, TEST_PLUGIN_ACTIVE.to_string())
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let (bare, _) = logged_in(&db.name, other.path()).await;
    let (site, _) = logged_in(&db.name, dir.path()).await;
    let site = with_test_extension(site, dir.path());
    let themes = dir.path().join("plugins");
    std::fs::create_dir(themes.join("a-theme")).unwrap();
    std::fs::write(themes.join("a-file"), "x").unwrap();
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let reads = LoginReads::new(&site, handle.clone(), now());
        let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
        let folder = themes.join("a-theme").display().to_string();
        assert_eq!(admin.theme_folder("a-theme"), Some(folder));
        assert_eq!(admin.theme_folder("a-file"), None);
        assert_eq!(admin.theme_folder("missing"), None);
        let reads = LoginReads::new(&bare, handle, now());
        let admin = Admin::new(&reads, &bare, hyscribe_model::User::default());
        assert_eq!(admin.theme_folder("a-theme"), None);
    })
    .await
    .unwrap();
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
}

#[test]
fn a_replaced_transient_is_not_the_saved_group_s_notice() {
    let saved = SettingsReturn {
        user: 1,
        until: 30,
        group: b"shop".to_vec(),
        owners: vec!["shop".into()],
        errors: vec![Value::Int(1)],
    };
    assert!(saved.matches(&[(Key::Int(0), Value::Int(1))]));
    assert!(!saved.matches(&[(Key::Int(0), Value::Int(2))]));
    assert!(!saved.matches(&[]));
}

/// `page` names an extension's page, and any other argument, a
/// `settings-updated` too, is the page's own to read.
#[test]
fn a_page_is_asked_with_any_other_argument() {
    let page = |query: &str| {
        let get = parse_str(query.as_bytes());
        page_argument(&get).map(String::from)
    };
    for query in [
        "page=ext",
        "page=ext&settings-updated=true",
        "page=ext&tab=general&list%5B%5D=1",
        "tab=general&page=ext",
    ] {
        assert_eq!(page(query).as_deref(), Some("ext"), "{query}");
    }
    // No page, one that is a list, or one that is not text, is no page.
    for query in ["tab=general", "page%5B%5D=ext", "page=%FF"] {
        assert_eq!(page(query), None, "{query}");
    }
}

/// A form is read for an admin screen asked with a page, as an extension's
/// own page may be; any other asks the screen's own actions.
#[test]
fn only_a_screen_asked_with_a_page_takes_a_form() {
    for (uri, takes) in [
        ("/hs-admin/admin?page=ext", true),
        ("/hs-admin/tools?page=ext&tab=a", true),
        ("/hs-admin/admin?page=", false),
        ("/hs-admin/admin?page%5B%5D=ext", false),
        ("/hs-admin/admin", false),
        ("/hs-admin/admin.php?page=ext", false),
        ("/elsewhere?page=ext", false),
    ] {
        let uri: Uri = uri.parse().unwrap();
        assert_eq!(takes_page_form(&uri), takes, "{uri}");
    }
}

/// The media settings' `featuredImageId`: the thumbnail, `-1` for none.
#[test]
fn the_featured_image_of_the_media_settings_is_the_thumbnail_or_minus_one() {
    assert_eq!(featured_image(None), Value::Int(-1));
    assert_eq!(featured_image(Some(Vec::new())), Value::Int(-1));
    assert_eq!(featured_image(Some(b"0".to_vec())), Value::Int(-1));
    assert_eq!(
        featured_image(Some(b"5".to_vec())),
        Value::String(b"5".to_vec())
    );
}

/// The export screen's download as the administrator: the headers
/// `export_wp()` sends, and the content and filters of `export.php` as it
/// reads them.
#[tokio::test(flavor = "multi_thread")]
async fn export_downloads() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress_ttd", dir.path()).await;
    let download = |query: &'static str| {
        let (site, cookies) = (Arc::clone(&site), cookies.clone());
        async move {
            let path = format!("/hs-admin/export?download=1{query}");
            let response = get(&site, &path, "127.0.0.1:8081", &cookies).await;
            let (parts, body) = response.into_parts();
            let body = axum::body::to_bytes(body, usize::MAX).await.unwrap();
            (parts, body)
        }
    };
    let count = |body: &[u8]| body.windows(8).filter(|w| *w == b"<item>\n\t").count();
    let (parts, all) = download("").await;
    assert_eq!(parts.status, StatusCode::OK);
    let name = parts.headers[header::CONTENT_DISPOSITION].to_str().unwrap();
    assert!(
        name.starts_with("attachment; filename=")
            && name.ends_with(".xml")
            && name.contains("WordPress."),
        "{name}"
    );
    let key = name.trim_start_matches("attachment; filename=");
    assert!(
        key.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)),
        "the name keeps only what `sanitize_key()` does: {key}"
    );
    assert_eq!(
        parts.headers[header::CONTENT_TYPE],
        "text/xml; charset=UTF-8"
    );
    assert_eq!(parts.headers["content-description"], "File Transfer");
    assert!(
        parts.headers[header::CACHE_CONTROL]
            .to_str()
            .unwrap()
            .contains("no-cache")
    );
    assert!(all.starts_with(b"<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n"));
    let every = count(&all);
    assert!(every > 100, "{every}");
    let (_, explicit) = download("&content=all").await;
    assert_eq!(count(&explicit), every);
    let (_, posts) = download("&content=posts").await;
    let (_, revisions) = download("&content=revision").await;
    assert_eq!(
        count(&revisions),
        count(&posts),
        "a type that cannot be exported exports the posts"
    );
    assert!(count(&posts) > 0 && count(&posts) < every);
    let (_, unknown) = download("&content=nothing-of-the-kind").await;
    assert_eq!(count(&unknown), every, "an unknown type exports every type");
    assert!(
        !String::from_utf8_lossy(&unknown).contains("<wp:category>"),
        "and no terms, which only `all` writes"
    );
    let (_, pages) = download("&content=pages").await;
    let (_, one_page) = download("&content=page").await;
    assert_eq!(count(&pages), count(&one_page));
    let (_, published) = download("&content=pages&page_status=publish&page_author=1").await;
    assert!(count(&published) > 0 && count(&published) <= count(&pages));
    let (_, nobody) = download("&content=posts&post_author=-3").await;
    assert_eq!(count(&nobody), 0, "a negative author is one no post has");
    let (_, zero) = download("&content=posts&post_author=0&post_status=0&cat=0").await;
    assert_eq!(count(&zero), count(&posts), "zero is no filter");
    let (_, drafts) = download("&content=posts&post_status=draft").await;
    assert!(count(&drafts) < count(&posts));
    let (_, later) = download("&content=attachment&attachment_start_date=2099-01").await;
    assert_eq!(count(&later), 0);
    let (_, before) = download("&content=attachment&attachment_end_date=2000-01").await;
    assert_eq!(count(&before), 0);
    let (_, filed) = download("&content=posts&cat=1").await;
    assert!(count(&filed) > 0 && count(&filed) < count(&posts));
    assert!(
        String::from_utf8_lossy(&filed).contains("<wp:category_nicename><![CDATA[uncategorized]")
    );
    assert!(
        !String::from_utf8_lossy(&filed).contains("<wp:tag>"),
        "a category's export holds that category alone"
    );
    // `isset( $_GET['download'] )` holds for a list, while a list where
    // `export.php` reads a text leaves the query to the screen, whose
    // arguments are not ported.
    let listed = get(
        &site,
        "/hs-admin/export?download[]=1&content=pages",
        "127.0.0.1:8081",
        &cookies,
    )
    .await;
    assert!(listed.headers().contains_key(header::CONTENT_DISPOSITION));
    let body = axum::body::to_bytes(listed.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(count(&body), count(&pages));
    let screen = get(
        &site,
        "/hs-admin/export?download=1&content[]=pages",
        "127.0.0.1:8081",
        &cookies,
    )
    .await;
    assert_eq!(screen.status(), StatusCode::NOT_IMPLEMENTED);
}

/// The post IDs a download's file holds, in ascending order: the order of
/// the file is the one the database's plan gives PHP's `SELECT ID`, which
/// two runs of the same statement need not repeat.
fn export_ids(file: &[u8]) -> String {
    let text = String::from_utf8_lossy(file);
    let mut ids: Vec<u64> = text
        .split("<wp:post_id>")
        .skip(1)
        .filter_map(|part| part.split_once("</wp:post_id>"))
        .map(|(id, _)| id.parse().unwrap())
        .collect();
    ids.sort_unstable();
    ids.iter().map(u64::to_string).collect::<Vec<_>>().join(",")
}

/// A download's file as the administrator gets it, as the server sends it.
async fn export_file(site: &Arc<Site>, cookies: &str, query: &str) -> Vec<u8> {
    let path = format!("/hs-admin/export?download=true&{query}");
    let response = get(site, &path, "127.0.0.1:8081", cookies).await;
    assert_eq!(response.status(), StatusCode::OK, "{query}");
    axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap()
        .to_vec()
}

/// The post IDs of each download of `reference/export/cases.list` (each
/// filter, the types that cannot be exported or are not known, a category
/// that is none and a negative author) against those of PHP's `export_wp()`
/// over the default install and the Theme Test Data.
#[tokio::test(flavor = "multi_thread")]
async fn export_ids_match_php() {
    let golden = include_str!("../../tests/golden/export.tsv");
    let dir = tempfile::tempdir().unwrap();
    let mut failures = Vec::new();
    let mut checked = 0;
    for database in ["wordpress", "wordpress_ttd"] {
        let (site, cookies) = logged_in(database, dir.path()).await;
        for line in golden.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            if f[0] != "ids" || f[1] != database {
                continue;
            }
            let file = export_file(&site, &cookies, f[2]).await;
            checked += 1;
            let ours = export_ids(&file);
            let mut theirs: Vec<u64> = f[4].split(',').filter_map(|id| id.parse().ok()).collect();
            theirs.sort_unstable();
            let theirs = theirs
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(",");
            if ours != theirs {
                failures.push(format!(
                    "{database} {}:\n ours: {ours}\n  php: {}",
                    f[2], f[4]
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(checked, 66);
}

/// A download ends: the stream gives the posts batch by batch and the
/// file's end after the last, so it is whole within seconds over the
/// default install instead of going on without end.
#[tokio::test(flavor = "multi_thread")]
async fn export_download_ends() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let file = tokio::time::timeout(
        std::time::Duration::from_secs(20),
        export_file(&site, &cookies, "content=all"),
    )
    .await
    .expect("the download ends");
    assert!(
        file.trim_ascii_end().ends_with(b"</rss>"),
        "the file's end follows the posts"
    );
    assert!(export_ids(&file).contains('1'));
}

/// The language the file names: the user's own locale, else the site's
/// `WPLANG`, else `en-US`, with the underscore a dash, as `determine_locale()`
/// answers in the admin.
#[tokio::test(flavor = "multi_thread")]
async fn export_language_matches_php() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    let golden = include_str!("../../tests/golden/export.tsv");
    let dir = tempfile::tempdir().unwrap();
    let mut seen = 0;
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f[0] != "language" {
            continue;
        }
        hyscribe_testkit::writes::load_default_install(&db)
            .await
            .unwrap();
        let mut sql = String::new();
        for part in f[3].split(',').filter(|part| !part.is_empty()) {
            let (kind, locale) = part.split_once('=').unwrap();
            sql.push_str(&match kind {
                "site" => format!(
                    "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('WPLANG', '{locale}', 'yes');"
                ),
                _ => format!(
                    "DELETE FROM wp_usermeta WHERE user_id = 1 AND meta_key = 'locale'; \
                     INSERT INTO wp_usermeta (user_id, meta_key, meta_value) VALUES (1, 'locale', '{locale}');"
                ),
            });
        }
        if !sql.is_empty() {
            hyscribe_testkit::writes::run_sql(&db, sql).await.unwrap();
        }
        let (site, cookies) = logged_in(&db.name, dir.path()).await;
        let file = export_file(&site, &cookies, f[2]).await;
        let text = String::from_utf8_lossy(&file);
        let language = text
            .split("<language>")
            .nth(1)
            .and_then(|rest| rest.split_once("</language>"))
            .map(|(language, _)| language)
            .unwrap();
        assert_eq!(language, f[4], "{}", f[3]);
        seen += 1;
    }
    assert_eq!(seen, 5);
}

/// A read that fails before the file's first byte is the 500 page: a
/// database that lacks the table the terms' meta is read from, which the
/// channel's categories need.
#[tokio::test(flavor = "multi_thread")]
async fn export_stops_at_a_failed_read() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in(&db.name, dir.path()).await;
    let whole = export_file(&site, &cookies, "content=all").await;
    assert!(export_ids(&whole).contains('1'));
    hyscribe_testkit::writes::run_sql(&db, "RENAME TABLE wp_termmeta TO wp_termmeta_gone".into())
        .await
        .unwrap();
    let path = "/hs-admin/export?download=true&content=all";
    let response = get(&site, path, "127.0.0.1:8081", &cookies).await;
    let status = response.status();
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
}

/// A read that fails after the first byte ends the body with an error
/// before the file's end, so the connection is cut and the browser keeps
/// no short file that looks whole: the posts' meta, read with their items,
/// gone once the channel's start was sent.
#[tokio::test(flavor = "multi_thread")]
async fn export_cut_short_by_a_failed_read() {
    use hyper::body::Body as _;
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in(&db.name, dir.path()).await;
    let path = "/hs-admin/export?download=true&content=all";
    let response = get(&site, path, "127.0.0.1:8081", &cookies).await;
    assert_eq!(response.status(), StatusCode::OK);
    hyscribe_testkit::writes::run_sql(&db, "RENAME TABLE wp_postmeta TO wp_postmeta_gone".into())
        .await
        .unwrap();
    let mut body = response.into_body();
    let mut sent = Vec::new();
    let failed = loop {
        match std::future::poll_fn(|cx| std::pin::Pin::new(&mut body).poll_frame(cx)).await {
            Some(Ok(frame)) => sent.extend(frame.into_data().unwrap_or_default()),
            Some(Err(_)) => break true,
            None => break false,
        }
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    assert!(failed, "the body ends with an error");
    let sent = String::from_utf8_lossy(&sent);
    assert!(sent.starts_with("<?xml") && sent.contains("<wp:base_blog_url>"));
    assert!(
        !sent.contains("<item>") && !sent.contains("</channel>"),
        "{sent}"
    );
}

/// A view the router did not start shares no site for a body to read
/// from after it returns, so it has no download to give: the query is
/// left to the screen.
#[tokio::test(flavor = "multi_thread")]
async fn export_download_needs_the_shared_site() {
    let site = oracle_site().await;
    let handle = Handle::current();
    let given = tokio::task::spawn_blocking(move || {
        let reads = LoginReads::new(&site, handle, now());
        let user = reads.reads.wait(site.db.user(1)).unwrap();
        let admin = Admin::new(&reads, &site, user);
        assert!(admin.can("export"));
        export_download(&admin, "download=true").is_some()
    })
    .await
    .unwrap();
    assert!(!given);
}

/// A site whose reads have the request's time limit, as the server runs
/// one, still gives the whole file: its headers, and the channel's end
/// after the items.
#[tokio::test(flavor = "multi_thread")]
async fn export_download_from_a_site_with_a_time_limit() {
    let dir = tempfile::tempdir().unwrap();
    let limit = std::time::Duration::from_secs(30);
    let config = hyscribe_testkit::fixture_database();
    let db = hyscribe_db::Db::connect_timed(&config, limit, 2)
        .await
        .unwrap();
    let url = Some("http://127.0.0.1:8081".to_string());
    let site = Site::load(db, url.clone(), url).await.unwrap();
    assert_eq!(site.db.time_limit(), Some(limit));
    let site = site.with_install(oracle_install());
    let sessions = hyscribe_auth::sessions::Sessions::new(dir.path());
    let site = Arc::new(salted(site).with_sessions(sessions));
    let login = axum::http::Request::builder()
        .method("POST")
        .uri("/hs-login")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from("log=admin&pwd=reference-only-password"))
        .unwrap();
    let response = router(Arc::clone(&site)).oneshot(login).await.unwrap();
    let cookies: Vec<String> = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|c| c.to_str().unwrap().split(';').next().unwrap().to_string())
        .collect();
    let cookies = cookies.join("; ");
    let path = "/hs-admin/export?download=true&content=pages";
    let response = get(&site, path, "127.0.0.1:8081", &cookies).await;
    assert_eq!(response.status(), StatusCode::OK);
    let name = response.headers()[header::CONTENT_DISPOSITION]
        .to_str()
        .unwrap()
        .to_string();
    assert!(name.starts_with("attachment; filename="), "{name}");
    let file = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    assert!(file.starts_with(b"<?xml"));
    assert!(file.trim_ascii_end().ends_with(b"</rss>"));
    assert!(export_ids(&file).contains('2'), "the sample page");
}

/// The meta of terms and comments is in the file as stored, and a site
/// without a name downloads a file whose name starts at `WordPress.`.
#[tokio::test(flavor = "multi_thread")]
async fn export_holds_term_and_comment_meta() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    hyscribe_testkit::writes::run_sql(
        &db,
        "INSERT INTO wp_termmeta (term_id, meta_key, meta_value) VALUES (1, 'term_key', 'term_value'); \
         INSERT INTO wp_commentmeta (comment_id, meta_key, meta_value) VALUES (1, 'comment_key', 'comment_value');"
            .into(),
    )
    .await
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in(&db.name, dir.path()).await;
    let file = export_file(&site, &cookies, "content=all").await;
    let text = String::from_utf8_lossy(&file);
    for stored in ["term_key", "term_value", "comment_key", "comment_value"] {
        assert!(text.contains(stored), "{stored}");
    }
    assert!(text.contains("<wp:termmeta>") && text.contains("<wp:commentmeta>"));
    hyscribe_testkit::writes::run_sql(
        &db,
        "UPDATE wp_options SET option_value = '' WHERE option_name = 'blogname';".into(),
    )
    .await
    .unwrap();
    let (site, cookies) = logged_in(&db.name, dir.path()).await;
    let path = "/hs-admin/export?download=true&content=pages";
    let response = get(&site, path, "127.0.0.1:8081", &cookies).await;
    let name = response.headers()[header::CONTENT_DISPOSITION]
        .to_str()
        .unwrap();
    assert!(
        name.starts_with("attachment; filename=WordPress."),
        "a site without a name has no key before `WordPress.`: {name}"
    );
}

/// `active_plugins` naming the plugin the test extension stands in for.
const TEST_PLUGIN_ACTIVE: &str = "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';";

/// `site` with the test extension installed under `dir` and running, its
/// plugin active in the database by [`TEST_PLUGIN_ACTIVE`].
fn with_test_extension(site: Arc<Site>, dir: &std::path::Path) -> Arc<Site> {
    let plugins = dir.join("plugins");
    let package = crate::extensions::tests::install(&plugins);
    let found =
        hyscribe_ext::installed::find(package.parent().unwrap(), crate::extensions::tests::FILE);
    hyscribe_ext::installed::approve(&found.unwrap()).unwrap();
    let extended = Arc::into_inner(site)
        .unwrap()
        .with_extensions(&plugins, &plugins);
    let running = crate::extensions::request(&extended, "/").unwrap();
    // A request builds its rewrite rules with the extensions' own.
    let mut site = Site {
        running: Some(running),
        ..extended
    };
    site.build_rewriter();
    Arc::new(site)
}

/// An export file as `reference/export/golden.php` records it: the
/// channel's date and the generators masked, the items apart from the
/// rest and sorted, as the order of the read of their ids is the server's.
fn export_parts(file: &[u8]) -> (String, Vec<String>) {
    let text = String::from_utf8_lossy(file).into_owned();
    let mask = |text: &str, open: &str, close: &str, with: &str| match text.split_once(open) {
        Some((before, after)) => {
            let rest = after.split_once(close).map_or("", |(_, rest)| rest);
            format!("{before}{with}{rest}")
        }
        None => text.to_string(),
    };
    let mut parts = text.split("\t<item>");
    let head = parts.next().unwrap_or_default();
    let head = mask(head, "<pubDate>", "</pubDate>", "<pubDate/>");
    let head = mask(&head, "<!-- generator=", " -->", "<!-- generator -->");
    let head = mask(&head, "<generator>", "</generator>", "<generator/>");
    let mut items: Vec<String> = parts.map(str::to_string).collect();
    items.sort();
    (head, items)
}

/// Whole files of `reference/export/cases.list` against PHP's over the
/// default install: the terms of a custom taxonomy, alone in `<wp:term>`
/// with the test extension that registers it running and among every
/// taxonomy's without, the site icon's `<image>`, and meta rows without a key
/// or a value.
#[tokio::test(flavor = "multi_thread")]
async fn export_files_match_php() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    let golden = include_str!("../../tests/golden/export.tsv");
    let mut seen = 0;
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f[0] != "file" {
            continue;
        }
        hyscribe_testkit::writes::load_default_install(&db)
            .await
            .unwrap();
        let parts: Vec<&str> = f[3].split(',').collect();
        let mut sql = String::new();
        for file in parts.iter().filter_map(|part| part.strip_prefix("sql=")) {
            let path = format!("{}/../../{file}", env!("CARGO_MANIFEST_DIR"));
            sql.push_str(&std::fs::read_to_string(path).unwrap());
        }
        let extension = parts.contains(&"taxonomy");
        if extension {
            sql.push_str(TEST_PLUGIN_ACTIVE);
        }
        hyscribe_testkit::writes::run_sql(&db, sql).await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let (mut site, cookies) = logged_in(&db.name, dir.path()).await;
        if extension {
            site = with_test_extension(site, dir.path());
        }
        let ours = export_parts(&export_file(&site, &cookies, f[2]).await);
        let theirs = export_parts(&hyscribe_testkit::unhex(f[4]));
        assert_eq!(ours.0, theirs.0, "{}", f[3]);
        assert_eq!(ours.1, theirs.1, "{}", f[3]);
        seen += 1;
    }
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    assert_eq!(seen, 5);
}

/// The post types a running extension registers are exported with core's:
/// by name alone, and with `all`.
#[tokio::test(flavor = "multi_thread")]
async fn export_holds_an_extension_s_post_types() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let post = "INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status, comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES (9903, 1, '2026-10-01 09:00:00', '2026-10-01 09:00:00', '', 'Item', '', 'publish', 'closed', 'closed', '', 'item', '', '', '2026-10-01 09:00:00', '2026-10-01 09:00:00', '', 0, '', 0, 'ext_item', '', 0);";
    hyscribe_testkit::writes::run_sql(&db, format!("{post}{TEST_PLUGIN_ACTIVE}"))
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in(&db.name, dir.path()).await;
    let plain = export_file(&site, &cookies, "content=ext_item").await;
    assert!(
        !export_ids(&plain).split(',').any(|id| id == "9903"),
        "without the extension the name is no type, and the posts are all"
    );
    let site = with_test_extension(site, dir.path());
    let one = export_file(&site, &cookies, "content=ext_item").await;
    assert_eq!(export_ids(&one), "9903");
    let every = export_file(&site, &cookies, "content=all").await;
    assert!(export_ids(&every).split(',').any(|id| id == "9903"));
}

/// The script modules an extension registered are what the admin's footer
/// is given, and none without a running extension.
#[tokio::test(flavor = "multi_thread")]
async fn the_admin_takes_the_modules_of_the_running_extension() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    hyscribe_testkit::writes::run_sql(&db, TEST_PLUGIN_ACTIVE.to_string())
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (bare, _) = logged_in(&db.name, dir.path()).await;
    let (site, _) = logged_in(&db.name, dir.path()).await;
    let site = with_test_extension(site, dir.path());
    let module = hyscribe_ext::ScriptModule {
        id: "ext/admin".into(),
        src: "a.js".into(),
        deps: Vec::new(),
        version: None,
        in_footer: true,
        fetchpriority: "auto".into(),
    };
    let handle = Handle::current();
    let seen = tokio::task::spawn_blocking(move || {
        let running = site.running.as_ref().unwrap();
        running
            .theme
            .register_module("hyscribe-test", &module)
            .unwrap();
        let reads = LoginReads::new(&site, handle.clone(), now());
        let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
        let (own, queue) = PageSite::extension_modules(&admin);
        let reads = LoginReads::new(&bare, handle, now());
        let admin = Admin::new(&reads, &bare, hyscribe_model::User::default());
        let none = PageSite::extension_modules(&admin);
        (
            own.len(),
            own.first().map(|own| own.id.clone()),
            queue,
            none,
        )
    })
    .await
    .unwrap();
    assert_eq!(seen.0, 1);
    assert_eq!(seen.1.as_deref(), Some("ext/admin"));
    assert!(seen.2.is_empty());
    assert_eq!((seen.3.0.len(), seen.3.1.len()), (0, 0));
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
}

/// What the screen does not serve answers 501: another theme to preview, a
/// `url` that is not text and a site icon the control would draw by script.
/// A phone's browser is told so.
#[tokio::test(flavor = "multi_thread")]
async fn the_customizer_s_unported_requests_answer_501() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in(&db.name, dir.path()).await;
    for query in ["?theme=twentytwentyone", "?url%5B%5D=x"] {
        let response = get(
            &site,
            &format!("/hs-admin/customize{query}"),
            "127.0.0.1:8081",
            &cookies,
        )
        .await;
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED, "{query}");
    }
    let phone =
        "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 Mobile/15E148";
    for (agent, browser) in [
        (phone, "{\"mobile\":true,\"ios\":true}"),
        (
            "Mozilla/5.0 (Linux; Android 14) Mobile",
            "{\"mobile\":true,\"ios\":false}",
        ),
        ("iPad", "{\"mobile\":false,\"ios\":false}"),
    ] {
        let request = axum::http::Request::builder()
            .uri("/hs-admin/customize")
            .header(header::HOST, "127.0.0.1:8081")
            .header(header::COOKIE, &cookies)
            .header(header::USER_AGENT, agent)
            .body(Body::empty())
            .unwrap();
        let response = router(Arc::clone(&site)).oneshot(request).await.unwrap();
        let page = page_of(response).await;
        assert!(page.contains(&format!("\"browser\":{browser}")), "{agent}");
        // The time in milliseconds, thirteen digits.
        let stamp = page.split("\"initialServerTimestamp\":").nth(1).unwrap();
        assert_eq!(stamp.chars().take_while(char::is_ascii_digit).count(), 13);
    }
}

/// A site icon of the site's own, as the media library holds it: the page
/// is PHP's, whose attachment model comes from `wp_prepare_attachment_for_js()`.
#[tokio::test(flavor = "multi_thread")]
async fn the_customizer_shows_a_stored_site_icon() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let media = include_str!("../../../../reference/customize/media.sql");
    let (add, _) = media.split_once("-- cleanup").unwrap();
    let icon = "UPDATE wp_options SET option_value = '901' WHERE option_name = 'site_icon';";
    hyscribe_testkit::writes::run_sql(&db, format!("{add}{icon}"))
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in(&db.name, dir.path()).await;
    let golden = include_str!("../../tests/golden/customize.tsv");
    let (n, line) = golden
        .lines()
        .enumerate()
        .find(|(_, line)| line.starts_with("c48icon\t"))
        .unwrap();
    let f: Vec<&str> = line.split('\t').collect();
    customizer_row(&site, &cookies, n, &f).await;
    // An icon of an attachment that is gone shows no attachment, as PHP's.
    let gone = "UPDATE wp_options SET option_value = '999' WHERE option_name = 'site_icon';";
    hyscribe_testkit::writes::run_sql(&db, gone.into())
        .await
        .unwrap();
    let (site, cookies) = logged_in(&db.name, dir.path()).await;
    let page = get(&site, "/hs-admin/customize", "127.0.0.1:8081", &cookies).await;
    assert_eq!(page.status(), StatusCode::OK);
}

/// The Customizer's Additional CSS for an administrator who may edit CSS:
/// without a post, with one, and with code highlighting off.
#[tokio::test(flavor = "multi_thread")]
async fn the_customizer_shows_additional_css() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let css = include_str!("../../../../reference/customize/css.sql");
    let (add, _) = css.split_once("-- cleanup").unwrap();
    let plain = "UPDATE wp_usermeta SET meta_value = 'false' \
        WHERE user_id = 1 AND meta_key = 'syntax_highlighting';";
    let golden = include_str!("../../tests/golden/customize.tsv");
    let dir = tempfile::tempdir().unwrap();
    let mods = |value: &str| {
        format!(
            "REPLACE INTO wp_options (option_name, option_value, autoload) VALUES \
            ('theme_mods_twentytwentyfive', '{value}', 'on');"
        )
    };
    let unmod = "DELETE FROM wp_options WHERE option_name = 'theme_mods_twentytwentyfive';";
    let draft = "UPDATE wp_posts SET post_status = 'draft' WHERE ID = 911;";
    let publish = "UPDATE wp_posts SET post_status = 'publish' WHERE ID = 911;";
    // The row of the golden each request is compared with, and its status.
    let steps = [
        ("c48css", "SELECT 1;".to_string(), 200),
        ("c48csscontent", add.to_string(), 200),
        // The kept post, a post that is gone, and none kept.
        (
            "c48csscontent",
            mods("a:1:{s:18:\"custom_css_post_id\";i:911;}"),
            200,
        ),
        (
            "c48csscontent",
            mods("a:1:{s:18:\"custom_css_post_id\";i:999;}"),
            200,
        ),
        (
            "c48css",
            mods("a:1:{s:18:\"custom_css_post_id\";i:-1;}"),
            200,
        ),
        ("c48css", format!("{unmod}{draft}"), 501),
        ("c48cssplain", format!("{publish}{plain}"), 200),
    ];
    for (variant, sql, status) in steps {
        hyscribe_testkit::writes::run_sql(&db, sql).await.unwrap();
        let open = hyscribe_config::Constants {
            disallow_unfiltered_html: false,
            ..hyscribe_config::Constants::default()
        };
        let (site, cookies) =
            logged_in_with(&db.name, dir.path(), "http://127.0.0.1:8081", Some(open)).await;
        if status == 501 {
            let page = get(&site, "/hs-admin/customize", "127.0.0.1:8081", &cookies).await;
            assert_eq!(page.status().as_u16(), 501, "{variant}");
            continue;
        }
        let (n, line) = golden
            .lines()
            .enumerate()
            .find(|(_, line)| line.starts_with(&format!("{variant}\t")))
            .unwrap();
        let f: Vec<&str> = line.split('\t').collect();
        customizer_row(&site, &cookies, n, &f).await;
    }
}

/// The Customizer opens the changesets of `changesets.sql` as PHP does:
/// previewing what they hold, refusing the published and trashed ones, and
/// adopting the latest unpublished one where none is named.
#[tokio::test(flavor = "multi_thread")]
async fn the_customizer_opens_changesets() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let changesets = include_str!("../../../../reference/customize/changesets.sql");
    let (add, _) = changesets.split_once("-- cleanup").unwrap();
    hyscribe_testkit::writes::run_sql(&db, add.into())
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in(&db.name, dir.path()).await;
    let golden = include_str!("../../tests/golden/customize.tsv");
    let mut opened = 0;
    for (n, line) in golden.lines().enumerate() {
        let f: Vec<&str> = line.split('\t').collect();
        if f[0] != "c48cs" {
            continue;
        }
        let query = String::from_utf8(hyscribe_testkit::unhex(f[2])).unwrap();
        match f[4] {
            "200" if query.ends_with("0005") => {
                // A schedule that is past publishes with a script of its own.
                let page = get(
                    &site,
                    &format!("/hs-admin/customize{query}"),
                    "127.0.0.1:8081",
                    &cookies,
                )
                .await;
                assert_eq!(page.status(), StatusCode::NOT_IMPLEMENTED);
            }
            "200" if query.ends_with("0003") => {
                // PHP opens another author's changeset; HyScribe refuses it (ADR 0037).
                let page = get(
                    &site,
                    &format!("/hs-admin/customize{query}"),
                    "127.0.0.1:8081",
                    &cookies,
                )
                .await;
                assert_eq!(page.status(), StatusCode::FORBIDDEN);
            }
            "200" => {
                customizer_row(&site, &cookies, n, &f).await;
                opened += 1;
            }
            _ => {
                let page = get(
                    &site,
                    &format!("/hs-admin/customize{query}"),
                    "127.0.0.1:8081",
                    &cookies,
                )
                .await;
                assert_eq!(page.status().as_u16(), 403, "{query}");
                let php = String::from_utf8(hyscribe_testkit::unhex(f[5])).unwrap();
                assert_eq!(page_of(page).await, php, "{query}");
            }
        }
    }
    assert_eq!(opened, 7);
}

/// The names a request gives its changeset, theme and autosave, as PHP
/// reads them: `changeset_uuid` before the preview's own, and the ones
/// that are not ported answer 501.
#[tokio::test(flavor = "multi_thread")]
async fn the_customizer_reads_its_request() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let changesets = include_str!("../../../../reference/customize/changesets.sql");
    let (add, _) = changesets.split_once("-- cleanup").unwrap();
    hyscribe_testkit::writes::run_sql(&db, add.into())
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in(&db.name, dir.path()).await;
    let one = "aaaaaaaa-0000-4000-8000-000000000001";
    let three = "aaaaaaaa-0000-4000-8000-000000000003";
    let ten = "aaaaaaaa-0000-4000-8000-000000000010";
    let asked = async |query: &str| {
        let response = get(
            &site,
            &format!("/hs-admin/customize{query}"),
            "127.0.0.1:8081",
            &cookies,
        )
        .await;
        (response.status().as_u16(), page_of(response).await)
    };
    // The preview's name for it stands in for the screen's, which wins.
    for (query, uuid) in [
        (format!("?customize_changeset_uuid={one}"), one),
        (
            format!("?changeset_uuid={ten}&customize_changeset_uuid={one}"),
            ten,
        ),
        (
            format!("?customize_changeset_uuid=&changeset_uuid={one}"),
            one,
        ),
    ] {
        let (status, page) = asked(&query).await;
        assert_eq!(status, 200, "{query}");
        assert!(page.contains(&format!("\"uuid\":\"{uuid}\"")), "{query}");
    }
    // Another user's changeset is not opened, by its UUID or by adoption.
    let (status, page) = asked(&format!("?changeset_uuid={three}")).await;
    assert_eq!(status, 403);
    assert!(page.contains("not allowed to edit this changeset"));
    // An empty preview name is none: the changeset PHP adopts is the latest.
    let (status, page) = asked("?customize_changeset_uuid=").await;
    assert_eq!(status, 200);
    assert!(page.contains("\"uuid\":\"aaaaaaaa-0000-4000-8000-000000000004\""));
    // One that is no UUID is refused, as is an empty one the screen names.
    for query in ["?changeset_uuid=", "?customize_changeset_uuid=bad"] {
        assert_eq!(asked(query).await.0, 500, "{query}");
    }
    // The theme to preview and an autosave to restore are not ported; an
    // autosave asked for with an empty or false value is none.
    for query in ["?customize_theme=twentytwentyone", "?customize_autosaved=1"] {
        assert_eq!(asked(query).await.0, 501, "{query}");
    }
    for query in ["?customize_autosaved=", "?customize_autosaved=0"] {
        assert_eq!(asked(query).await.0, 200, "{query}");
    }
}

/// Opening a changeset takes its edit lock as `customize.php` does, for
/// the answers that refuse it too, and leaves another user's fresh lock.
#[tokio::test(flavor = "multi_thread")]
async fn the_customizer_locks_the_changeset_it_opens() {
    use hyscribe_db::Meta;
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let changesets = include_str!("../../../../reference/customize/changesets.sql");
    let (add, _) = changesets.split_once("-- cleanup").unwrap();
    hyscribe_testkit::writes::run_sql(&db, add.into())
        .await
        .unwrap();
    let open = async || {
        let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary).await;
        writer.unwrap()
    };
    let writer = open().await.unwrap();
    let lock = async |id: u64| {
        let mut write = writer.begin().await.unwrap();
        let lock = write
            .meta_value(Meta::Post, id, "_edit_lock")
            .await
            .unwrap();
        lock.map(|lock| String::from_utf8(lock).unwrap())
    };
    let dir = tempfile::tempdir().unwrap();
    let (shadow, cookies) = logged_in(&db.name, dir.path()).await;
    let host = "127.0.0.1:8081";
    let view = |n: u32| {
        format!("/hs-admin/customize?changeset_uuid=aaaaaaaa-0000-4000-8000-0000000000{n:02}")
    };
    let page = get(&shadow, &view(1), host, &cookies).await;
    assert_eq!(page.status(), StatusCode::OK);
    assert_eq!(lock(921).await, None);
    let site = Arc::try_unwrap(shadow).ok().unwrap();
    let site = Arc::new(site.with_writer(open().await));
    for (n, id, status) in [(1, 921, 200), (6, 926, 403), (7, 927, 403)] {
        let page = get(&site, &view(n), host, &cookies).await;
        assert_eq!(page.status().as_u16(), status);
        assert!(lock(id).await.unwrap().ends_with(":1"), "{id}");
    }
    // A fresh lock of another user stays.
    let held = lock(929).await;
    let page = get(&site, &view(9), host, &cookies).await;
    assert_eq!(page.status(), StatusCode::OK);
    assert_eq!(lock(929).await, held);
    assert_eq!(held.as_deref(), Some("4102444800:2"));
    // The changeset the page adopts is locked as well.
    let page = get(&site, "/hs-admin/customize", host, &cookies).await;
    assert_eq!(page.status(), StatusCode::OK);
    assert!(lock(924).await.unwrap().ends_with(":1"));
}

/// The default install in `wordpress_saves` with the test theme active, a
/// site that runs its extension, and an administrator's cookies.
pub(crate) async fn themed_site(
    dir: &std::path::Path,
    sql: &str,
) -> (Arc<Site>, String, hyscribe_config::Database) {
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let active = "UPDATE wp_options SET option_value = 'hyscribe-theme' \
        WHERE option_name IN ('template', 'stylesheet');";
    hyscribe_testkit::writes::run_sql(&db, format!("{active}{sql}"))
        .await
        .unwrap();
    let (plugins, themes) = (dir.join("plugins"), dir.join("themes"));
    let folder = themes.join("hyscribe-theme");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all(&plugins).unwrap();
    let manifest = include_str!("../../../hyscribe-ext/guest/theme/hyscribe.ext.toml");
    std::fs::write(folder.join(hyscribe_ext::manifest::FILE), manifest).unwrap();
    let component = crate::extensions::tests::guest::theme();
    std::fs::write(folder.join(hyscribe_ext::hyx::COMPONENT), component).unwrap();
    let found = hyscribe_ext::installed::theme(&themes, "hyscribe-theme", "hyscribe-theme");
    hyscribe_ext::installed::approve(&found.unwrap()).unwrap();
    let url = "http://127.0.0.1:8081".to_string();
    let site = Site::load(
        hyscribe_db::Db::connect(&db).await.unwrap(),
        Some(url.clone()),
        Some(url),
    )
    .await
    .unwrap();
    let site = salted(site.with_install(oracle_install()))
        .with_sessions(hyscribe_auth::sessions::Sessions::new(dir))
        .with_extensions(&plugins, &themes);
    let running = crate::extensions::request(&site, "/hs-admin/").unwrap();
    let mut site = Site {
        running: Some(running),
        ..site
    };
    site.build_rewriter();
    let site = Arc::new(site);
    let cookies = administrator_s(&site).await;
    (site, cookies, db)
}

/// The cookies `site` gives its administrator at login.
pub(crate) async fn administrator_s(site: &Arc<Site>) -> String {
    let login = axum::http::Request::builder()
        .method("POST")
        .uri("/hs-login")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from("log=admin&pwd=reference-only-password"))
        .unwrap();
    let response = router(Arc::clone(site)).oneshot(login).await.unwrap();
    let cookies: Vec<String> = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|c| c.to_str().unwrap().split(';').next().unwrap().to_string())
        .collect();
    cookies.join("; ")
}

/// A changeset's values for a theme's own settings are previewed where each
/// keeps its value: a theme mod and an option, each shown dirty, and a
/// theme mod saved under another theme's name is not.
#[tokio::test(flavor = "multi_thread")]
async fn a_changeset_previews_a_theme_s_settings() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let data = r#"{"hyscribe-theme::hyscribe_text":{"value":"stored","type":"theme_mod","user_id":1},"hyscribe_plain":{"value":"plain!","type":"option","user_id":1}}"#;
    let sql = format!(
        "INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status, comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES (950, 1, '2026-05-06 07:08:09', '2026-05-06 07:08:09', '{}', '', '', 'draft', 'closed', 'closed', '', 'aaaaaaaa-0000-4000-8000-000000000050', '', '', '2026-05-06 07:08:09', '2026-05-06 07:08:09', '', 0, 'http://example.com/?p=950', 0, 'customize_changeset', '', 0);",
        data.replace('\'', "''")
    );
    let (site, cookies, _) = themed_site(dir.path(), &sql).await;
    let uri = "/hs-admin/customize?changeset_uuid=aaaaaaaa-0000-4000-8000-000000000050";
    let page = page_of(get(&site, uri, "127.0.0.1:8081", &cookies).await).await;
    let line = |id: &str| {
        let start = format!("s[\"{id}\"] = ");
        page.lines()
            .find(|line| line.starts_with(&start))
            .unwrap_or_default()
    };
    let plain = line("hyscribe_plain");
    assert!(
        plain.contains("\"value\":\"plain!\"") && plain.contains("\"dirty\":true"),
        "{plain}"
    );
    let text = line("hyscribe_text");
    assert!(
        text.contains("\"dirty\":true") && !text.contains("hello10"),
        "{text}"
    );
}

/// A theme's own registrations reach the pane with the callbacks of the
/// extension: the test theme's panel, section (whose callback answers an
/// empty list, so it is inactive), settings and control, over the database
/// that has it active.
#[tokio::test(flavor = "multi_thread")]
async fn a_theme_s_registrations_reach_the_customizer() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _) = themed_site(dir.path(), "").await;
    let response = get(&site, "/hs-admin/customize", "127.0.0.1:8081", &cookies).await;
    let page = page_of(response).await;
    let has = |part: &str| page.contains(part);
    assert!(
        has("\"hyscribe_panel\":{\"id\":\"hyscribe_panel\""),
        "{page}"
    );
    assert!(has("\"hyscribe_links\":{\"id\":\"hyscribe_links\""));
    assert!(has("\"panel\":\"hyscribe_panel\""));
    // The setting's script callback marks its value.
    assert!(has(
        "s[\"hyscribe_text\"] = {\"value\":\"hello10\",\"transport\":\"postMessage\""
    ));
    assert!(has(
        "c[\"hyscribe_text\"] = {\"settings\":{\"default\":\"hyscribe_text\"},\"type\":\"text\""
    ));
}

/// What a theme changes of core's entries and the templates of its own types
/// reach the page, each type's between core's.
#[tokio::test(flavor = "multi_thread")]
async fn a_theme_s_types_and_changes_reach_the_customizer() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let note = "INSERT INTO wp_options (option_name, option_value, autoload) \
        VALUES ('ext_note', 'types', 'on');";
    let (site, cookies, _) = themed_site(dir.path(), note).await;
    let response = get(&site, "/hs-admin/customize", "127.0.0.1:8081", &cookies).await;
    let page = page_of(response).await;
    for part in [
        "id=\"tmpl-customize-panel-own-panel-content\">\n\t\t\t<li>panel</li>\t\t</script>",
        "id=\"tmpl-customize-panel-own-panel\">\n\t\t\t<li>frame</li>\t\t</script>",
        "id=\"tmpl-customize-section-own-section\">\n\t\t\t<li>section</li>\t\t</script>",
        "id=\"tmpl-customize-control-own-control-content\">\n\t\t\t<li>control</li>\t\t</script>",
        "id=\"tmpl-customize-control-own-color-content\">",
        "\"type\":\"own-color\"",
        "\"palette\":[\"#000000\"]",
        "\"label\":\"Tint\"",
    ] {
        assert!(page.contains(part), "{part}");
    }
    let mut lines = page.lines().map(str::trim_start);
    let title = lines
        .find(|line| line.starts_with("s[\"blogname\"]"))
        .unwrap();
    assert!(title.contains("\"transport\":\"postMessage\""), "{title}");
}

/// The SQL of a changeset post of `author` that holds `data`.
fn changeset_sql(id: u32, author: u32, status: &str, (date, data): (&str, &str)) -> String {
    format!(
        "INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status, comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES ({id}, {author}, '{date}', '{date}', '{}', '', '', '{status}', 'closed', 'closed', '', 'aaaaaaaa-0000-4000-8000-{id:012}', '', '', '{date}', '{date}', '', 0, 'http://example.com/?p={id}', 0, 'customize_changeset', '', 0);",
        data.replace('\'', "''")
    )
}

/// A changeset that holds a value for the site icon is not served: the head's
/// icons would be made of the stored one.
#[tokio::test(flavor = "multi_thread")]
async fn a_changeset_that_previews_the_site_icon_is_not_served() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let data = r#"{"site_icon":{"value":905,"type":"option","user_id":1}}"#;
    let sql = changeset_sql(951, 1, "draft", ("2026-05-06 07:08:09", data));
    let (site, cookies, _) = themed_site(dir.path(), &sql).await;
    let uri = "/hs-admin/customize?changeset_uuid=aaaaaaaa-0000-4000-8000-000000000951";
    let response = get(&site, uri, "127.0.0.1:8081", &cookies).await;
    assert_eq!(response.status().as_u16(), 501);
}

/// The newest unpublished changeset is adopted only by its author: another
/// user's is not opened, and none of it is locked.
#[tokio::test(flavor = "multi_thread")]
async fn a_changeset_of_another_user_is_not_adopted() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let data = r#"{"blogname":{"value":"Theirs","type":"option","user_id":2}}"#;
    let sql = changeset_sql(952, 2, "draft", ("2099-05-06 07:08:09", data));
    let (site, cookies, _) = themed_site(dir.path(), &sql).await;
    let response = get(&site, "/hs-admin/customize", "127.0.0.1:8081", &cookies).await;
    assert_eq!(response.status(), StatusCode::OK);
    let page = page_of(response).await;
    assert!(
        !page.contains("aaaaaaaa-0000-4000-8000-000000000952"),
        "{page}"
    );
    assert!(!page.contains("Theirs"));
}

/// Where the site shows no avatars, the user who holds a changeset's lock is
/// named without one.
#[tokio::test(flavor = "multi_thread")]
async fn a_lock_holder_has_no_avatar_where_avatars_are_off() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let data = r#"{"blogname":{"value":"Locked","type":"option","user_id":1}}"#;
    let mut sql = changeset_sql(953, 1, "draft", ("2026-05-06 07:08:09", data));
    sql.push_str(
        "INSERT INTO wp_users (ID, user_login, user_pass, user_nicename, user_email, user_url, user_registered, user_activation_key, user_status, display_name) VALUES (2, 'second', '', 'second', 'second@example.com', '', '2026-05-06 07:08:09', '', 0, 'Second User');\
         INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES (953, '_edit_lock', '4102444800:2');\
         UPDATE wp_options SET option_value = '0' WHERE option_name = 'show_avatars';",
    );
    let (site, cookies, _) = themed_site(dir.path(), &sql).await;
    let uri = "/hs-admin/customize?changeset_uuid=aaaaaaaa-0000-4000-8000-000000000953";
    let response = get(&site, uri, "127.0.0.1:8081", &cookies).await;
    assert_eq!(response.status(), StatusCode::OK);
    let page = page_of(response).await;
    let (_, held) = page.split_once("\"lockUser\":").unwrap();
    let (held, _) = held.split_once('}').unwrap();
    assert!(
        held.contains("\"id\":2") && held.contains("Second User"),
        "{held}"
    );
    assert!(!held.contains("avatar"), "{held}");
}

/// A user who may not customize takes no lock on a changeset.
#[tokio::test(flavor = "multi_thread")]
async fn a_user_who_may_not_customize_locks_no_changeset() {
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = logged_in("wordpress", dir.path()).await;
    let handle = Handle::current();
    let locked = tokio::task::spawn_blocking(move || {
        let reads = LoginReads::new(&site, handle, now());
        let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
        super::customize::lock_target(&admin, &hyscribe_phpser::Value::Array(Vec::new()))
    })
    .await
    .unwrap();
    assert_eq!(locked, None);
}

/// A type the extensions did not register has no editor of its own, and a
/// box they did not add prints nothing, with or without extensions running.
#[tokio::test(flavor = "multi_thread")]
async fn unknown_types_and_boxes_have_no_editor_and_no_print() {
    let _saves = SAVES.lock().await;
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (plain, _) = logged_in("wordpress", one.path()).await;
    let (themed, _, _) = themed_site(two.path(), "").await;
    let handle = Handle::current();
    let seen = tokio::task::spawn_blocking(move || {
        let ask = |site: &Arc<Site>| {
            let reads = LoginReads::new(site, handle.clone(), now());
            let admin = Admin::new(&reads, site, hyscribe_model::User::default());
            let post = hyscribe_model::Post::default();
            (
                PageSite::own_editor(&admin, "ext_nothing"),
                PostsSite::extension_box(&admin, &post, "ext_no_such_box"),
            )
        };
        [ask(&plain), ask(&themed)]
    })
    .await
    .unwrap();
    assert_eq!(seen, [(None, None), (None, None)]);
}

/// A changeset named by what is no UUID is not locked.
#[tokio::test(flavor = "multi_thread")]
async fn a_changeset_without_a_uuid_is_not_locked() {
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = logged_in("wordpress", dir.path()).await;
    let user = site.db.user(1).await.unwrap().unwrap();
    let handle = Handle::current();
    let locked = tokio::task::spawn_blocking(move || {
        let reads = LoginReads::new(&site, handle, now());
        let admin = Admin::new(&reads, &site, user);
        assert!(hyscribe_admin::menu::MenuUser::can(&admin, "customize"));
        let get = hyscribe_phpser::parse_str(b"changeset_uuid=none");
        super::customize::lock_target(&admin, &get)
    })
    .await
    .unwrap();
    assert_eq!(locked, None);
}

/// The cookie that tells the editor's script the post was saved lives a day,
/// and answers only the script's own for that post.
#[tokio::test(flavor = "multi_thread")]
async fn the_saved_post_s_cookie_lives_a_day() {
    let names = crate::login::Names::new(&*oracle_site().await);
    let saved = |sent: &str| {
        let sent = [(b"wp-saving-post".to_vec(), sent.as_bytes().to_vec())];
        saved_cookie(&sent, 7, 1_000_000, (&names, false))
    };
    assert_eq!(
        saved("7-check").unwrap(),
        "wp-saving-post=7-saved; expires=Tue, 13 Jan 1970 13:46:40 GMT; Max-Age=86400; \
         path=/hs-admin"
    );
    assert_eq!(saved("8-check"), None);
}

/// `post` as `admin-ajax`'s form, the administrator's.
async fn ajax(site: &Arc<Site>, cookies: &str, post: &str) -> Response {
    let form = Some(("application/x-www-form-urlencoded", post));
    send(site, "POST", "/hs-admin/admin-ajax", cookies, form).await
}

/// The Ajax actions of what core's screens do not ask for answer 501 past
/// their checks: a theme's deletion on a site whose browser may not delete,
/// the cloud of a taxonomy without labels, and the items of a menu beside a
/// setting that is not ported.
#[tokio::test(flavor = "multi_thread")]
async fn ajax_requests_no_screen_makes_answer_501() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let nonce = async |action: &str| session_nonce(&site, &cookies, action).await;
    let (menus, preview) = (
        nonce("customize-menus").await,
        nonce("preview-customize_twentytwentyfive").await,
    );
    let items = format!(
        "action=load-available-menu-items-customizer&wp_customize=on&type=post_type&object=page\
         &customize-menus-nonce={menus}&nonce={preview}&customized="
    );
    let served = ajax(&site, &cookies, &format!("{items}{{}}")).await;
    assert_eq!(served.status(), StatusCode::OK);
    for post in [
        "action=delete-theme&slug=twentytwentyfour".to_string(),
        "action=get-tagcloud&tax=nav_menu".to_string(),
        format!("{items}{{\"nav_menu[01]\":\"x\"}}"),
    ] {
        let response = ajax(&site, &cookies, &post).await;
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED, "{post}");
        assert!(page_of(response).await.is_empty(), "{post}");
    }
}

/// What the saves read of a post that is gone, of a type no extension
/// registered and of a private attachment, and what a site that previews
/// nothing says of a setting.
#[tokio::test(flavor = "multi_thread")]
async fn the_saves_read_posts_that_are_not_there() {
    use super::saves::Acting as _;
    use hyscribe_admin::nav_menus::MenusSite as _;
    let _saves = SAVES.lock().await;
    let sql = "INSERT INTO wp_posts (ID, post_author, post_status, post_type, post_name, post_title, \
        post_content, post_excerpt, to_ping, pinged, post_content_filtered) VALUES \
        (980, 1, 'private', 'attachment', 'held', 'Held', '', '', '', '', ''), \
        (981, 1, 'publish', 'wp_block', 'pattern', 'Pattern', '', '', '', '', ''); \
        UPDATE wp_options SET option_value = '/%postname%/' WHERE option_name = 'permalink_structure';";
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _) = themed_site(dir.path(), sql).await;
    // A pattern has no box for a featured image.
    let nonce = session_nonce(&site, &cookies, "update-post_981").await;
    let image = format!("action=get-post-thumbnail-html&post_id=981&_ajax_nonce={nonce}");
    let image = ajax(&site, &cookies, &image).await;
    assert_eq!(image.status(), StatusCode::NOT_IMPLEMENTED);
    tokio::task::block_in_place(|| {
        let seen = |user: u64| {
            let mut reads = LoginReads::new(&site, Handle::current(), now());
            reads.act_as(user, Vec::new());
            let user = reads.reads.wait(site.db.user(user)).unwrap_or_default();
            let admin = Admin::new(&reads, &site, user);
            assert_eq!(admin.thumbnail("post", 980), None);
            assert_eq!(admin.preview_url(999, &[]), None);
            assert_eq!(admin.previewed_setting("blogname"), None);
            let gone = String::from_utf8(admin.attachment_page(999)).unwrap();
            assert_eq!(gone, "http://127.0.0.1:8081/");
            String::from_utf8(admin.attachment_page(980)).unwrap()
        };
        assert_eq!(seen(1), "http://127.0.0.1:8081/held/");
        assert_eq!(seen(0), "http://127.0.0.1:8081/?attachment_id=980");
    });
}

/// `edit.php` redirects `?p=`, `?attachment_id=` and `?page_id=` to
/// `edit-comments` without any bulk action, on GET and POST, while keeping
/// post type checks and 501 for unported core post types.
#[tokio::test(flavor = "multi_thread")]
async fn edit_screen_redirects_comment_queries_without_an_action() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    for (uri, expected) in [
        (
            "/hs-admin/edit?p=5",
            "http://127.0.0.1:8081/hs-admin/edit-comments?p=5",
        ),
        (
            "/hs-admin/edit?attachment_id=7",
            "http://127.0.0.1:8081/hs-admin/edit-comments?p=7",
        ),
        (
            "/hs-admin/edit?post_type=page&page_id=2",
            "http://127.0.0.1:8081/hs-admin/edit-comments?p=2",
        ),
        (
            "/hs-admin/edit?p=0&page_id=4",
            "http://127.0.0.1:8081/hs-admin/edit-comments?p=4",
        ),
    ] {
        let response = send(&site, "GET", uri, &cookies, None).await;
        assert_eq!(response.status(), StatusCode::FOUND, "{uri}");
        assert_eq!(location(&response), expected, "{uri}");
    }
    let form = Some(("application/x-www-form-urlencoded", "p=9"));
    let posted = send(&site, "POST", "/hs-admin/edit", &cookies, form).await;
    assert_eq!(posted.status(), StatusCode::FOUND);
    assert_eq!(
        location(&posted),
        "http://127.0.0.1:8081/hs-admin/edit-comments?p=9"
    );
    let attachment = "/hs-admin/edit?p=5&post_type=attachment";
    let response = send(&site, "GET", attachment, &cookies, None).await;
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    let unknown = "/hs-admin/edit?p=5&post_type=nope";
    let response = send(&site, "GET", unknown, &cookies, None).await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
}

/// "Use This Page" answers with the Privacy screen itself: the page saved
/// is chosen in its list, the notice is printed once with the link PHP
/// prints where the menus can be followed to, and no transient is kept.
#[tokio::test(flavor = "multi_thread")]
async fn using_a_page_shows_the_privacy_screen_with_its_notice() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in(&db.name, dir.path()).await;
    let nonce = session_nonce(&site, &cookies, "set-privacy-page").await;
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary).await;
    let site = Arc::try_unwrap(site).ok().unwrap();
    let site = Arc::new(site.with_writer(writer.unwrap()));
    let form = format!(
        "action=set-privacy-page&page_for_privacy_policy=2&_wpnonce={nonce}&submit=Use+This+Page"
    );
    let form = ("application/x-www-form-urlencoded", form.as_str());
    let shown = send(
        &site,
        "POST",
        "/hs-admin/options-privacy",
        &cookies,
        Some(form),
    )
    .await;
    assert_eq!(shown.status(), StatusCode::OK);
    let page = page_of(shown).await;
    assert!(page.contains("value=\"2\" selected=\"selected\""), "{page}");
    let notice = "<strong>Privacy Policy page updated successfully.</strong>";
    assert_eq!(page.matches(notice).count(), 1, "{page}");
    assert!(page.contains("id=\"setting-error-page_for_privacy_policy\""));
    let again = send(&site, "GET", "/hs-admin/options-privacy", &cookies, None).await;
    let again = page_of(again).await;
    assert!(!again.contains("Privacy Policy page updated"));
    let kept = site.db.option("_transient_settings_errors").await.unwrap();
    assert_eq!(kept, None);
}

#[test]
fn only_an_update_of_a_user_screen_saves_a_user_form() {
    for (screen, action, saves) in [
        ("profile", &b"update"[..], true),
        ("user-edit", b"update", true),
        ("profile", b"profile-email", false),
        ("user-edit", b"profile-email", false),
        ("users", b"update", false),
        ("options", b"update", false),
    ] {
        assert_eq!(
            saves_user_form(screen, action),
            saves,
            "{screen} {action:?}"
        );
    }
}
