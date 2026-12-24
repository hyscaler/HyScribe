// SPDX-License-Identifier: AGPL-3.0-or-later

//! The comment form as a visitor and each role logged in see it, against
//! `reference/comment-form/golden.sh`.

use std::collections::HashMap;
use std::sync::Arc;

use tokio::runtime::Handle;

use super::answer_with;
use super::private_views::{database, logged_in, site};
use crate::admin::tests::SAVES;
use crate::login::LoginReads;
use crate::{Site, now, router};

/// A line of the golden: role, options, path, status and PHP's form.
pub(crate) struct Line {
    pub(crate) role: &'static str,
    pub(crate) options: &'static str,
    pub(crate) path: String,
    pub(crate) status: &'static str,
    pub(crate) form: String,
}

/// PHP's forms; those of a classic theme name it in their options.
pub(crate) fn golden(classic: bool) -> Vec<Line> {
    let golden = include_str!("../../tests/golden/comment-form.tsv");
    let lines = golden.lines().map(|line| {
        let fields: Vec<&str> = line.split('\t').collect();
        let text = |hex: &str| String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap();
        Line {
            role: fields[0],
            options: fields[1],
            path: text(fields[2]),
            status: fields[3],
            form: text(fields[4]),
        }
    });
    let lines: Vec<Line> = lines.collect();
    assert_eq!(lines.len(), 42);
    let classic_line = |line: &Line| line.options.contains("template=");
    lines
        .into_iter()
        .filter(|line| classic_line(line) == classic)
        .collect()
}

/// The site of a golden line's options; `_unfiltered=1` is an owner's
/// `.env` that allows unfiltered HTML.
pub(crate) async fn form_site(
    db: &hyscribe_config::Database,
    dir: &std::path::Path,
    options: &str,
) -> Arc<Site> {
    let unfiltered = options.contains("_unfiltered=1");
    let site = site(db, dir, &options.replace("_unfiltered=1", "")).await;
    let constants = hyscribe_config::Constants {
        disallow_unfiltered_html: !unfiltered,
        ..hyscribe_config::Constants::default()
    };
    Arc::new(Arc::into_inner(site).unwrap().with_constants(constants))
}

/// The cookies of a golden line's role, none for a visitor.
pub(crate) async fn cookies(site: &Arc<Site>, role: &str) -> String {
    match role {
        "visitor" => String::new(),
        "administrator" => logged_in(site, "admin").await,
        role => logged_in(site, role).await,
    }
}

/// `comment_form()`'s markup in `page`, from `<div id="respond"` to
/// `<!-- #respond -->`, empty without one.
pub(crate) fn form_of(page: &str) -> &str {
    let end = "<!-- #respond -->";
    let from = page
        .find("<div id=\"respond\"")
        .map_or("", |at| page.get(at..).unwrap());
    from.find(end)
        .and_then(|at| from.get(..at + end.len()))
        .unwrap_or_default()
}

/// Our form as PHP's, hs-admin and the login page under WordPress's files
/// and the nonces masked; and each nonce with its action.
pub(crate) fn as_php(form: &str) -> (String, Vec<(String, String)>) {
    let form = form
        .replace("/hs-admin/profile\"", "/wp-admin/profile.php\"")
        .replace("/hs-admin/comment?", "/wp-admin/comment.php?")
        .replace("/hs-login?action=logout", "/wp-login.php?action=logout");
    let mut nonces = Vec::new();
    let mut masked = String::new();
    let mut rest = form.as_str();
    let marks = [
        ("_wpnonce=", "log-out"),
        (
            "name=\"_wp_unfiltered_html_comment_disabled\" value=\"",
            "unfiltered-html-comment_1",
        ),
    ];
    while let Some((at, mark, action)) = marks
        .iter()
        .filter_map(|(mark, action)| Some((rest.find(mark)?, *mark, *action)))
        .min()
    {
        let (head, tail) = rest.split_at(at + mark.len());
        masked.push_str(head);
        masked.push_str("%nonce%");
        let (nonce, after) = tail.split_at_checked(10).unwrap();
        nonces.push((nonce.to_string(), action.to_string()));
        rest = after;
    }
    masked.push_str(rest);
    (masked, nonces)
}

/// Whether `nonce` is the current one for `action` of the user `cookie`
/// logs in.
pub(crate) async fn verifies(site: &Arc<Site>, cookie: &str, nonce: &str, action: &str) -> bool {
    let (site, cookie) = (Arc::clone(site), cookie.to_string());
    let (nonce, action) = (nonce.to_string(), action.to_string());
    tokio::task::spawn_blocking(move || {
        let mut reads = LoginReads::new(&site, Handle::current(), now());
        let jar = crate::login::cookies([cookie.as_bytes()]);
        let (user, token) = reads.current_user(&jar, false).unwrap();
        reads.act_as(user, token);
        reads.verify_nonce(nonce.as_bytes(), &action)
    })
    .await
    .unwrap()
}

/// Each role's form on a block theme is PHP's, registration required or
/// not and unfiltered HTML allowed or not; the nonces are the user's own.
#[tokio::test(flavor = "multi_thread")]
async fn the_comment_form_is_php_s() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    let mut sites = HashMap::new();
    let mut jars = HashMap::new();
    let mut failures = Vec::new();
    let lines = golden(false);
    for line in &lines {
        if !sites.contains_key(line.options) {
            let site = form_site(&db, dir.path(), line.options).await;
            sites.insert(line.options, site);
        }
        let site = &sites[line.options];
        if !jars.contains_key(line.role) {
            jars.insert(line.role, cookies(site, line.role).await);
        }
        let cookie = &jars[line.role];
        let reply = answer_with(router(Arc::clone(site)), "GET", &line.path, cookie).await;
        let (ours, nonces) = as_php(form_of(&reply.body));
        for (nonce, action) in &nonces {
            assert!(verifies(site, cookie, nonce, action).await, "{action}");
        }
        if reply.status.as_str() != line.status || ours != line.form {
            failures.push(format!(
                "{} {} {}: {}\n  php:  {}\n  ours: {ours}",
                line.role, line.options, line.path, reply.status, line.form
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(lines.len(), 24);
}

/// The marks of `reference/plugins/comment-form-golden.sh` in `page`: from
/// the mark before the form to the one after it, else the marks alone.
fn extension_cut(page: &str) -> String {
    let (first, last) = (
        "<!--ext-cf:comment_form_before-->",
        "<!--ext-cf:comment_form_after-->",
    );
    let form = page
        .find(first)
        .zip(page.find(last))
        .and_then(|(at, end)| page.get(at..end + last.len()));
    form.map_or_else(
        || {
            let marks = page.split("<!--ext-cf:").skip(1);
            let each = marks.map(|mark| mark.split("-->").next().unwrap_or_default());
            each.map(|mark| format!("<!--ext-cf:{mark}-->"))
                .collect::<Vec<_>>()
                .join("\n")
        },
        str::to_string,
    )
}

/// The extension's callbacks on the comment form's actions and filters
/// change a visitor's and the administrator's form as the plugin it stands
/// in for changes PHP's, whichever the options (each stored in the
/// database, which the live router reads for every request).
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_changes_the_comment_form_as_php_s_plugin_does() {
    let _saves = SAVES.lock().await;
    let golden = include_str!("../../tests/golden/extension-comment-form.tsv");
    let mut failures = Vec::new();
    let mut groups: Vec<&str> = Vec::new();
    for line in golden.lines() {
        let options = line.split('\t').nth(1).unwrap();
        if !groups.contains(&options) {
            groups.push(options);
        }
    }
    for options in groups {
        let db = database().await;
        let mut sql = String::from(
            "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' \
             WHERE option_name = 'active_plugins'; \
             INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'cform', 'auto');",
        );
        for pair in options
            .split('&')
            .filter(|pair| !pair.starts_with("_unfiltered"))
        {
            if let Some((name, value)) = pair.split_once('=') {
                sql.push_str(&format!(
                    "UPDATE wp_options SET option_value = '{value}' WHERE option_name = '{name}';"
                ));
            }
        }
        super::private_views::execute(&db, &sql).await;
        let dir = tempfile::tempdir().unwrap();
        let plugins = dir.path().join("plugins");
        crate::extensions::tests::install(&plugins);
        let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary)
            .await
            .unwrap();
        // The oracle's site allows unfiltered HTML, as `php.sh` has it.
        let site = super::private_views::site(&db, dir.path(), "").await;
        let site = Arc::into_inner(site)
            .unwrap()
            .with_constants(hyscribe_config::Constants {
                disallow_unfiltered_html: false,
                ..hyscribe_config::Constants::default()
            })
            .with_writer(writer)
            .with_extensions(&plugins, &plugins);
        let site = Arc::new(site);
        let mut jars = HashMap::new();
        for line in golden
            .lines()
            .filter(|line| line.split('\t').nth(1) == Some(options))
        {
            let fields: Vec<&str> = line.split('\t').collect();
            let text = |hex: &str| String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap();
            let (role, path) = (fields[0], text(fields[2]));
            if !jars.contains_key(role) {
                jars.insert(role, cookies(&site, role).await);
            }
            let reply =
                answer_with(crate::live(Arc::clone(&site)), "GET", &path, &jars[role]).await;
            let (ours, _) = as_php(&extension_cut(&reply.body));
            if reply.status.as_str() != fields[3] || ours != text(fields[4]) {
                failures.push(format!(
                    "{role} {options} {path}\n  php:  {}\n  ours: {ours}",
                    text(fields[4])
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), 10);
}

/// The comment list of `page`, from `<ol class="wp-block-comment-template`
/// to its `</ol>`, empty without one.
fn list_of(page: &str) -> &str {
    let start = page.find("<ol class=\"wp-block-comment-template");
    let end = start.and_then(|start| Some(start + page.get(start..)?.find("</ol>")? + 5));
    start.zip(end).map_or("", |(a, b)| page.get(a..b).unwrap())
}

/// A visitor and each role see each comment's Edit link as PHP prints it,
/// for the roles who may edit the comment only
/// (`reference/comment-edit-link/golden.sh`).
#[tokio::test(flavor = "multi_thread")]
async fn the_edit_link_is_php_s() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    let site = form_site(&db, dir.path(), "").await;
    let mut jars = HashMap::new();
    let mut failures = Vec::new();
    let golden = include_str!("../../tests/golden/comment-edit-link.tsv");
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let text = |hex: &str| String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap();
        let (role, path) = (fields[0], text(fields[1]));
        if !jars.contains_key(role) {
            jars.insert(role, cookies(&site, role).await);
        }
        let reply = answer_with(router(Arc::clone(&site)), "GET", &path, &jars[role]).await;
        let (ours, _) = as_php(list_of(&reply.body));
        if reply.status.as_str() != fields[2] || ours != text(fields[3]) {
            failures.push(format!(
                "{role} {path}: {}\n  php:  {}\n  ours: {ours}",
                reply.status,
                text(fields[3])
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), 12);
}

/// The database of `reference/comment-form/pages-golden.sh`: the default
/// install with the users and the comments of its pages.
async fn pages_database() -> hyscribe_config::Database {
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..super::fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    for sql in [
        include_str!("../../../../reference/rest/users.sql"),
        include_str!("../../../../reference/comment-form/pages.sql"),
    ] {
        super::private_views::execute(&db, sql).await;
    }
    db
}

/// [`form_site`] with the theme the options' `stylesheet` names, as every
/// request's reload picks it.
async fn pages_site(
    db: &hyscribe_config::Database,
    dir: &std::path::Path,
    options: &str,
) -> Arc<Site> {
    let mut site = Arc::into_inner(form_site(db, dir, options).await).unwrap();
    if let Some(stylesheet) = site.options.get("stylesheet") {
        let slug = hyscribe_render::theme::resolve(&String::from_utf8_lossy(stylesheet));
        site.theme = site.styled_theme(slug).await.unwrap();
    }
    Arc::new(site)
}

/// A visitor's and each role's whole page of each path of
/// `reference/comment-form/pages.list`, with its comments, their Edit and
/// reply links, its form and the toolbar, is PHP's.
#[tokio::test(flavor = "multi_thread")]
async fn the_pages_of_users_with_comments_are_php_s() {
    let _saves = SAVES.lock().await;
    let db = pages_database().await;
    let dir = tempfile::tempdir().unwrap();
    let golden = include_str!("../../tests/golden/comment-pages.tsv");
    // PHP's pages, when recorded here, to show where ours differ.
    let raw = std::fs::read_to_string("../../target/pages/comment-pages.tsv").unwrap_or_default();
    let mut sites = HashMap::new();
    let mut jars = HashMap::new();
    let mut failures = Vec::new();
    for (at, line) in golden.lines().enumerate() {
        let fields: Vec<&str> = line.split('\t').collect();
        let (role, options) = (fields[0], fields[1]);
        if !sites.contains_key(options) {
            sites.insert(options, pages_site(&db, dir.path(), options).await);
        }
        let site = &sites[options];
        if !jars.contains_key(role) {
            jars.insert(role, cookies(site, role).await);
        }
        let path = String::from_utf8(hyscribe_testkit::unhex(fields[2])).unwrap();
        let reply = answer_with(router(Arc::clone(site)), "GET", &path, &jars[role]).await;
        let page = super::toolbar::as_php(&super::as_wordpress(reply.body));
        let (page, nonces) = unfiltered_nonce(&page);
        for nonce in &nonces {
            let action = "unfiltered-html-comment_1";
            assert!(verifies(site, &jars[role], nonce, action).await, "{action}");
        }
        if reply.status.as_str() != fields[3] || crate::admin::tests::sha256(&page) != fields[4] {
            let php = raw.lines().nth(at).and_then(|l| l.split('\t').nth(4));
            let php = php.map(|hex| String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap());
            let differ = php.map(|php| super::first_difference(&php, &page));
            failures.push(format!(
                "{role} {options} {path}: {} {differ:?}",
                reply.status
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), 6 * 20);
}

/// `page` with the unfiltered HTML comment nonce masked, and the nonces.
fn unfiltered_nonce(page: &str) -> (String, Vec<String>) {
    let mark = "name=\"_wp_unfiltered_html_comment_disabled\" value=\"";
    let mut nonces = Vec::new();
    let mut masked = String::new();
    let mut rest = page;
    while let Some((head, tail)) = rest.split_once(mark) {
        masked.push_str(head);
        masked.push_str(mark);
        masked.push_str("%nonce%");
        let (nonce, after) = tail.split_at_checked(10).unwrap();
        nonces.push(nonce.to_string());
        rest = after;
    }
    masked.push_str(rest);
    (masked, nonces)
}

/// A page shown to a logged in user, with the user's form, comments and
/// links, is never stored in the page cache or told to a shared cache, and a
/// visitor and another user asking after are shown their own: no user's
/// name, nonce or held comment reaches them.
#[tokio::test(flavor = "multi_thread")]
async fn a_logged_in_users_page_is_never_cached_or_shared() {
    let _saves = SAVES.lock().await;
    let db = pages_database().await;
    let dir = tempfile::tempdir().unwrap();
    let site = form_site(&db, dir.path(), "").await;
    let cache_dir = tempfile::tempdir().unwrap();
    let (app, cache) = super::postpass::cached_routes(&site, cache_dir.path());
    let subscriber = cookies(&site, "subscriber").await;
    let contributor = cookies(&site, "contributor").await;
    let admin = cookies(&site, "administrator").await;
    let held = "Held by the subscriber.";
    let others = "Held by the contributor.";
    for cookie in [&subscriber, &admin, &subscriber, &contributor] {
        let reply = answer_with(app.clone(), "GET", "/?p=1", cookie).await;
        assert_eq!(reply.status, axum::http::StatusCode::OK);
        let control = reply
            .headers
            .get("cache-control")
            .map_or("", |v| v.to_str().unwrap());
        assert!(
            !control.contains("public") && !control.contains("s-maxage"),
            "{control}"
        );
        assert!(reply.headers.get("cdn-cache-control").is_none());
        assert!(
            reply.body.contains("Logged in as"),
            "the form greets the user"
        );
        if cookie == &subscriber {
            assert!(reply.body.contains(held) && !reply.body.contains(others));
        } else if cookie == &contributor {
            assert!(reply.body.contains(others) && !reply.body.contains(held));
        } else {
            // A moderator is not shown others' held comments here, as PHP.
            assert!(!reply.body.contains(held) && !reply.body.contains(others));
        }
        assert_eq!(cache.held().0, 0, "a logged in page was stored");
    }
    // A visitor is then shown the form to log in, and no held comment.
    for _ in 0..2 {
        let reply = answer_with(app.clone(), "GET", "/?p=1", "").await;
        assert_eq!(reply.status, axum::http::StatusCode::OK);
        assert!(!reply.body.contains("Logged in as"));
        assert!(!reply.body.contains(held) && !reply.body.contains(others));
        assert!(!reply.body.contains("wpadminbar"));
        assert!(!reply.body.contains("_wp_unfiltered_html_comment"));
    }
}
