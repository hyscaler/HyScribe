// SPDX-License-Identifier: AGPL-3.0-or-later

//! A plugin's check that does not run to its end, over the whole site: what
//! it decides is refused, held or kept as it was, and nothing is written. The
//! administrator signs in and turns the plugin off all the same.

use std::sync::Arc;

use axum::http::{Request, header};
use hyscribe_config::{Database, LoginLimits};
use tower::ServiceExt;

use super::headers::{active_with, hooks};
use super::*;
use crate::Site;
use crate::admin::tests::{SAVES, page_of, session_nonce};

/// The checks the test extension's manifest does not ask for.
const MORE: &str = "sensitive = [\"rest_authentication_errors\", \"rest_pre_insert_comment\", \
    \"rest_pre_insert_page\", \"rest_pre_insert_category\", \"rest_pre_insert_user\", \
    \"rest_pre_insert_attachment\", \"user_registration_email\", \
    \"registration_errors\", \"lostpassword_user_data\", \"lostpassword_post\", \
    \"pre_comment_approved\", \"upload_mimes\", \"wp_check_filetype_and_ext\", \
    \"post_password_required\", \"sanitize_option_blogname\", \
    \"pre_update_option_blogname\", ";

/// The same of the hooks that are not sensitive.
const PLAIN: &str = "filters = [\"register_post\", \"rest_preprocess_comment\", \"wp_handle_upload_prefilter\", \"pre_update_option\", ";

/// The site with the test extension active and granted every check here.
struct Checked {
    site: Arc<Site>,
    cookies: String,
    config: Database,
    uploads: PathBuf,
    _plugins: tempfile::TempDir,
}

impl Checked {
    async fn new(dir: &Path) -> Checked {
        let manifest = MANIFEST.replacen("sensitive = [", MORE, 1);
        let manifest = manifest.replacen("filters = [", PLAIN, 1);
        let (site, cookies, plugins, config) = active_with(dir, false, &manifest).await;
        let limits = LoginLimits {
            address: 1000,
            account: 1000,
            registrations: None,
            ..LoginLimits::default()
        };
        let site = Arc::try_unwrap(site).ok().unwrap();
        let recorder = Arc::new(crate::mail::tests::Recorder::default());
        let (site, _) = site
            .with_login_limits(limits)
            .with_mail(&Default::default(), recorder);
        Checked {
            site: Arc::new(site),
            cookies,
            config,
            uploads: dir.join("uploads"),
            _plugins: plugins,
        }
    }

    /// The extension's callback `callback` alone on `hook`.
    async fn on(&self, callback: &str, hook: &str) {
        hooks(&self.config, &format!("on:{callback}:{hook}")).await;
    }

    /// A visitor's form posted to `uri`: the status and the page.
    async fn form(&self, uri: &str, body: &str) -> (u16, String) {
        let answer = posted(&self.site, uri, "", body.into()).await;
        (answer.status().as_u16(), page_of(answer).await)
    }

    /// `method` of the REST route `route` with the JSON `body`, as the
    /// administrator where `admin`.
    async fn rest(&self, admin: bool, (method, route, body): (&str, &str, &str)) -> (u16, String) {
        let mut request = Request::builder()
            .method(method)
            .uri(format!("/?rest_route={route}"))
            .header(header::HOST, "127.0.0.1:8081")
            .header(header::CONTENT_TYPE, "application/json")
            .extension(crate::Peer(std::net::Ipv4Addr::LOCALHOST.into()));
        if admin {
            let nonce = session_nonce(&self.site, &self.cookies, "wp_rest").await;
            request = request
                .header(header::COOKIE, &self.cookies)
                .header("x-wp-nonce", nonce);
        }
        let request = request
            .body(axum::body::Body::from(body.to_string()))
            .unwrap();
        let answer = crate::live(self.site.clone())
            .oneshot(request)
            .await
            .unwrap();
        (answer.status().as_u16(), page_of(answer).await)
    }

    /// The first value of `sql`'s first row.
    async fn one(&self, sql: &str) -> String {
        let mut rows = rows_of(&self.config, sql).await;
        rows.remove(0).remove(0).unwrap_or_default()
    }

    async fn set(&self, name: &str, value: &str) {
        let sql =
            format!("UPDATE wp_options SET option_value = '{value}' WHERE option_name = '{name}'");
        raw_sql(&self.config, &sql).await;
        hyscribe_db::cache::flush(&self.config);
    }
}

/// What a page says of a check that could not run, and nothing of the plugin.
fn told(page: &str, of: &str) {
    assert!(page.contains("could not be checked"), "{of}: {page}");
    for secret in ["hyscribe-test", "trap", "unreachable", "extension"] {
        assert!(!page.contains(secret), "{of} tells {secret}: {page}");
    }
}

/// A registration is refused on its form and makes no user, whichever of its
/// checks trapped or ran out of time; a check that ends with its own error
/// and one on another hook are no failure.
#[tokio::test(flavor = "multi_thread")]
async fn an_unchecked_registration_is_refused() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let checked = Checked::new(dir.path()).await;
    checked.set("users_can_register", "1").await;
    let users = "SELECT COUNT(*) FROM wp_users";
    let before = checked.one(users).await;
    let register = async |name: &str| {
        let form = format!("user_login={name}&user_email={name}%40example.test");
        checked.form("/hs-login?action=register", &form).await
    };
    for (callback, hook) in [
        ("trap", "user_registration_email"),
        ("trap", "register_post"),
        ("spin", "register_post"),
        // The errors do not cross to a callback.
        ("echo", "registration_errors"),
    ] {
        checked.on(callback, hook).await;
        let (status, page) = register("refused").await;
        assert_eq!(status, 200, "{callback} {hook}");
        told(&page, hook);
        assert_eq!(checked.one(users).await, before, "{callback} {hook}");
    }
    for (callback, hook) in [("error", "register_post"), ("trap", "login_form")] {
        checked.on(callback, hook).await;
        let (status, page) = register(callback).await;
        assert_eq!(status, 302, "{callback} {hook}: {page}");
    }
}

/// A lost password request is refused on its form and makes no key; core's
/// own refusal is the one shown where it has one.
#[tokio::test(flavor = "multi_thread")]
async fn an_unchecked_lost_password_request_is_refused() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let checked = Checked::new(dir.path()).await;
    let key = "SELECT user_activation_key FROM wp_users WHERE ID = 1";
    for hook in [
        "lostpassword_user_data",
        "lostpassword_post",
        "lostpassword_errors",
    ] {
        checked.on("trap", hook).await;
        let (status, page) = checked
            .form("/hs-login?action=lostpassword", "user_login=admin")
            .await;
        assert_eq!(status, 200, "{hook}");
        told(&page, hook);
        assert_eq!(checked.one(key).await, "", "{hook}");
        let (_, page) = checked
            .form("/hs-login?action=lostpassword", "user_login=")
            .await;
        assert!(!page.contains("could not be checked"), "{hook}: {page}");
    }
    checked
        .on("error", "lostpassword_post,lostpassword_errors")
        .await;
    let (status, page) = checked
        .form("/hs-login?action=lostpassword", "user_login=admin")
        .await;
    assert_eq!(status, 302, "{page}");
    assert_ne!(checked.one(key).await, "");
}

/// A comment is refused as `wp_die()` refuses one and leaves no row, and one
/// whose approval could not be asked waits for moderation.
#[tokio::test(flavor = "multi_thread")]
async fn an_unchecked_comment_is_refused_or_held() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let checked = Checked::new(dir.path()).await;
    checked.set("comment_previously_approved", "0").await;
    let comments = "SELECT COUNT(*) FROM wp_comments";
    let before = checked.one(comments).await;
    let comment = async |text: &str| {
        let form = format!(
            "comment={text}&author=Ann&email=ann%40example.test&url=&comment_post_ID=1&comment_parent=0"
        );
        checked.form("/wp-comments-post.php", &form).await
    };
    for hook in ["pre_comment_on_post", "preprocess_comment"] {
        checked.on("trap", hook).await;
        let (status, page) = comment("Refused").await;
        assert_eq!(status, 403, "{hook}: {page}");
        told(&page, hook);
        assert_eq!(checked.one(comments).await, before, "{hook}");
    }
    let last = "SELECT comment_approved FROM wp_comments ORDER BY comment_ID DESC LIMIT 1";
    for (callback, stored) in [("error", "1"), ("trap", "0")] {
        checked.on(callback, "pre_comment_approved").await;
        raw_sql(
            &checked.config,
            "DELETE FROM wp_comments WHERE comment_ID > 1",
        )
        .await;
        let (status, page) = comment(callback).await;
        assert_eq!(status, 302, "{callback}: {page}");
        assert_eq!(checked.one(last).await, stored, "{callback}");
    }
}

/// An upload is refused on its form and leaves neither a file nor a row.
#[tokio::test(flavor = "multi_thread")]
async fn an_unchecked_upload_is_refused() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let checked = Checked::new(dir.path()).await;
    // An administrator's third fault would turn the extension off.
    crate::admin::media::tests::as_role(&checked.config, "author").await;
    let nonce = session_nonce(&checked.site, &checked.cookies, "media-form").await;
    let rows = "SELECT COUNT(*) FROM wp_posts";
    let before = (checked.one(rows).await, files_under(&checked.uploads));
    let upload = async || {
        let fields = [
            ("_wpnonce", nonce.as_str()),
            ("action", "upload-attachment"),
        ];
        let answer = uploaded(&checked.site, &checked.cookies, &fields).await;
        page_of(answer).await
    };
    for hook in [
        "upload_mimes",
        "wp_check_filetype_and_ext",
        "wp_handle_upload_prefilter",
        "wp_handle_upload",
    ] {
        checked.on("trap", hook).await;
        let page = upload().await;
        assert!(page.contains(r#""success":false"#), "{hook}: {page}");
        told(&page.replace("async-upload", ""), hook);
        let after = (checked.one(rows).await, files_under(&checked.uploads));
        assert_eq!(after, before, "{hook}");
    }
    checked.on("error", "wp_handle_upload").await;
    let page = upload().await;
    assert!(page.contains(r#""success":true"#), "{page}");
}

/// A REST request is refused as one its user may not make: every request
/// where the check is of all of them, a save where it is of what it saves,
/// and a route where it is its permission callback. The rows stay as they were.
#[tokio::test(flavor = "multi_thread")]
async fn an_unchecked_rest_request_is_refused() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let checked = Checked::new(dir.path()).await;
    let rows = "SELECT CONCAT_WS('/', (SELECT COUNT(*) FROM wp_posts), \
        (SELECT COUNT(*) FROM wp_comments), (SELECT COUNT(*) FROM wp_terms), \
        (SELECT COUNT(*) FROM wp_users), (SELECT display_name FROM wp_users WHERE ID = 1), \
        (SELECT MD5(comment_content) FROM wp_comments WHERE comment_ID = 1))";
    let before = checked.one(rows).await;
    let post = ("POST", "/wp/v2/posts", r#"{"title":"New"}"#);
    let batched = r#"{"requests":[{"path":"/wp/v2/posts","body":{"title":"New"}}]}"#;
    let comment = ("POST", "/wp/v2/comments", r#"{"post":1,"content":"New"}"#);
    let edited = ("POST", "/wp/v2/comments/1", r#"{"content":"Edited"}"#);
    let term = ("POST", "/wp/v2/categories", r#"{"name":"New"}"#);
    let user = r#"{"username":"new","email":"new@example.test","password":"a b c d e f"}"#;
    let user = ("POST", "/wp/v2/users", user);
    let named = ("POST", "/wp/v2/users/1", r#"{"name":"Edited"}"#);
    for (hook, asked) in [
        ("rest_authentication_errors", ("GET", "/wp/v2/posts", "")),
        ("rest_pre_dispatch", ("GET", "/wp/v2/posts", "")),
        ("rest_pre_dispatch", post),
        ("rest_pre_dispatch", ("POST", "/batch/v1", batched)),
        ("rest_pre_insert_post", post),
        ("rest_pre_insert_comment", comment),
        ("rest_preprocess_comment", edited),
        ("rest_pre_insert_category", term),
        ("rest_pre_insert_user", user),
        ("rest_pre_insert_user", named),
    ] {
        checked.on("trap", hook).await;
        let (status, page) = checked.rest(true, asked).await;
        assert_eq!(status, 403, "{hook} {asked:?}: {page}");
        assert!(page.contains(r#""code":"rest_forbidden""#), "{page}");
        assert!(!page.contains("hyscribe-test"), "{page}");
        assert_eq!(checked.one(rows).await, before, "{hook} {asked:?}");
    }
    checked.on("trap", "rest_pre_dispatch").await;
    let (status, _) = checked.rest(false, ("GET", "/wp/v2/posts", "")).await;
    assert_eq!(status, 401);
    // Each is saved while no check of it fails.
    checked.on("trap", "rest_pre_insert_page").await;
    for (asked, saved) in [
        (post, 201),
        (edited, 200),
        (term, 201),
        (user, 201),
        (named, 200),
    ] {
        let (status, page) = checked.rest(true, asked).await;
        assert_eq!(status, saved, "{asked:?}: {page}");
    }
}

/// The two settings the General form and the REST API save here.
const NAMED: &str = "SELECT GROUP_CONCAT(option_value ORDER BY option_name SEPARATOR '/') \
    FROM wp_options WHERE option_name IN ('blogdescription', 'blogname')";

/// The General settings saved through the form with `name` as the title
/// and the tagline.
async fn general_saved(checked: &Checked, name: &str) {
    let nonce = session_nonce(&checked.site, &checked.cookies, "general-options").await;
    let body = format!(
        "option_page=general&action=update&_wpnonce={nonce}&_wp_http_referer=%2Fhs-admin%2Foptions-general&blogname={name}&blogdescription={name}&siteurl=http%3A%2F%2F127.0.0.1%3A8081&home=http%3A%2F%2F127.0.0.1%3A8081&new_admin_email=admin%40default-install.test&default_role=subscriber&timezone_string=UTC%2B0&date_format=F+j%2C+Y&time_format=g%3Ai+a&start_of_week=1"
    );
    let answer = posted(&checked.site, "/hs-admin/options", &checked.cookies, body).await;
    assert_eq!(answer.status(), 302, "{name}");
}

/// A setting keeps its value, in the Settings form and the REST API, and an
/// option that is missing is not added; the other settings are saved. Three
/// faults within ten minutes disable a plugin, which then decides nothing,
/// so each check that traps runs on a site of its own.
#[tokio::test(flavor = "multi_thread")]
async fn an_unchecked_setting_keeps_its_value() {
    let _saves = SAVES.lock().await;
    for (number, hook) in ["sanitize_option_blogname", "pre_update_option_blogname"]
        .into_iter()
        .enumerate()
    {
        let dir = tempfile::tempdir().unwrap();
        let checked = Checked::new(dir.path()).await;
        let old = "SELECT option_value FROM wp_options WHERE option_name = 'blogname'";
        let old = checked.one(old).await;
        checked.on("trap", hook).await;
        let name = format!("Form{number}");
        general_saved(&checked, &name).await;
        assert_eq!(checked.one(NAMED).await, format!("{name}/{old}"), "{hook}");
        let name = format!("Rest{number}");
        let body = format!(r#"{{"title":"{name}","description":"{name}"}}"#);
        let (status, page) = checked.rest(true, ("POST", "/wp/v2/settings", &body)).await;
        assert_eq!(status, 200, "{hook}: {page}");
        assert_eq!(checked.one(NAMED).await, format!("{name}/{old}"), "{hook}");
    }
    let dir = tempfile::tempdir().unwrap();
    let checked = Checked::new(dir.path()).await;
    let kept = checked.one(NAMED).await;
    checked.on("trap", "pre_update_option").await;
    general_saved(&checked, "Both").await;
    assert_eq!(checked.one(NAMED).await, kept);
    checked.on("error", "sanitize_option_blogname").await;
    general_saved(&checked, "Both").await;
    assert_eq!(checked.one(NAMED).await, "Both/Both");
}

/// A post whose password could not be asked about asks for its password.
#[tokio::test(flavor = "multi_thread")]
async fn a_post_whose_password_was_not_checked_asks_for_it() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let checked = Checked::new(dir.path()).await;
    let page = async || page_of(live(&checked.site, "/?p=1", "").await).await;
    checked.on("error", "post_password_required").await;
    assert!(!page().await.contains("name=\"post_password\""));
    checked.on("trap", "post_password_required").await;
    let refused = page().await;
    assert!(refused.contains("name=\"post_password\""), "{refused}");
    assert!(!refused.contains("Welcome to WordPress. This is your first post."));
}

/// With every check of the sign in and of the REST API failing, the
/// administrator signs in, sees the Plugins screen and deactivates the plugin,
/// which puts the site right.
#[tokio::test(flavor = "multi_thread")]
async fn the_administrator_turns_a_failing_plugin_off() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let checked = Checked::new(dir.path()).await;
    let every = "authenticate,wp_authenticate_user,wp_login_failed,login_errors,\
        rest_authentication_errors,rest_pre_dispatch,pre_update_option,registration_errors,\
        lostpassword_errors,upload_mimes,post_password_required";
    checked.on("trap", every).await;
    let form = "log=admin&pwd=reference-only-password&testcookie=1".to_string();
    let test = "hyscribe_test_cookie=WP%20Cookie%20check";
    let answer = posted(&checked.site, "/hs-login", test, form).await;
    assert_eq!(answer.status(), 302);
    let cookies: Vec<&str> = answer
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|cookie| cookie.to_str().unwrap().split(';').next())
        .collect();
    let cookies = cookies.join("; ");
    let (status, _) = checked.rest(false, ("GET", "/wp/v2/posts", "")).await;
    assert_eq!(status, 401);
    let screen = page_of(live(&checked.site, "/hs-admin/plugins", &cookies).await).await;
    let from = screen.find("plugins?action=deactivate").unwrap();
    let link = screen.get(from..).unwrap().split('"').next().unwrap();
    let link = format!(
        "/hs-admin/{}",
        link.replace("&amp;", "&").replace("&#038;", "&")
    );
    assert_eq!(live(&checked.site, &link, &cookies).await.status(), 302);
    let active = "SELECT option_value FROM wp_options WHERE option_name = 'active_plugins'";
    assert!(!checked.one(active).await.contains("hyscribe-test"));
    let (status, _) = checked.rest(false, ("GET", "/wp/v2/posts", "")).await;
    assert_eq!(status, 200);
}

/// A `user_has_cap` callback that traps or never ends refuses its own
/// capability to one who holds it, and no other: the site's screens open.
#[tokio::test(flavor = "multi_thread")]
async fn an_unchecked_capability_is_refused() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let checked = Checked::new(dir.path()).await;
    let caps = "UPDATE wp_usermeta SET meta_value = \
        'a:2:{s:13:\"administrator\";b:1;s:7:\"ext_cap\";b:1;}' \
        WHERE user_id = 1 AND meta_key = 'wp_capabilities'";
    raw_sql(&checked.config, caps).await;
    hyscribe_db::cache::flush(&checked.config);
    let may = async || {
        let form = "action=ext_may&id=7&caps=ext_cap,manage_options".to_string();
        let answer = posted(
            &checked.site,
            "/hs-admin/admin-ajax",
            &checked.cookies,
            form,
        )
        .await;
        page_of(answer).await
    };
    for (callback, has) in [("error", true), ("trap", false), ("spin", false)] {
        checked.on(callback, "user_has_cap").await;
        let expected = format!(r#"{{"ext_cap":{has},"manage_options":true}}"#);
        assert_eq!(may().await, expected, "{callback}");
        let screen = live(&checked.site, "/hs-admin/plugins", &checked.cookies).await;
        assert_eq!(screen.status(), 200, "{callback}");
    }
}

/// The block editor's filters run for who the menu lets in to the editor's
/// screen, and not for who it turns away.
#[tokio::test(flavor = "multi_thread")]
async fn the_editor_s_filters_wait_for_the_menu() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let checked = Checked::new(dir.path()).await;
    let users = include_str!("../../../../../../../reference/rest/users.sql");
    raw_sql(&checked.config, users).await;
    checked.on("trap", "use_block_editor_for_post_type").await;
    let faults = checked._plugins.path().join("hyscribe-test");
    let faults = faults.join(hyscribe_ext::faults::VISITORS);
    for (login, path, status) in [
        ("subscriber", "post-new", 403),
        ("contributor", "post-new", 200),
    ] {
        let cookies = super::duplicates::logged_in(&checked.site, login).await;
        let _ = std::fs::remove_file(&faults);
        let answer = live(&checked.site, &format!("/hs-admin/{path}"), &cookies).await;
        assert_eq!(answer.status(), status, "{login} {path}");
        assert_eq!(faults.exists(), status == 200, "{login} {path}");
    }
}

/// A plugin whose `init` traps, times out or runs out of memory refuses its
/// remembered deciding hooks across requests (the granted sensitive ones
/// before it ever started well, then only the deciding ones it attached),
/// keeps sign in open, shows the failure on the Plugins screen, and stops
/// refusing once deactivated.
#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_whose_start_fails_refuses_its_checks_and_keeps_sign_in_open() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let checked = Checked::new(dir.path()).await;
    checked.set("users_can_register", "1").await;
    let users = "SELECT COUNT(*) FROM wp_users";
    let comments = "SELECT COUNT(*) FROM wp_comments";
    let before = (checked.one(users).await, checked.one(comments).await);

    // Before the plugin has ever started well: trap, timeout and memory in
    // `init` refuse the deciding sensitive hooks its manifest was granted.
    for state in ["start:trap", "start:spin", "start:grow"] {
        hooks(&checked.config, state).await;
        let (status, _) = checked.rest(false, ("GET", "/wp/v2/posts", "")).await;
        assert_eq!(status, 401, "{state}");
        // Lasts across requests.
        let (status, _) = checked.rest(false, ("GET", "/wp/v2/posts", "")).await;
        assert_eq!(status, 401, "{state} again");
        let (status, page) = checked
            .form(
                "/hs-login?action=register",
                "user_login=refused&user_email=refused%40example.test",
            )
            .await;
        assert_eq!(status, 200, "{state}");
        told(&page, state);
        let (status, page) = checked
            .form("/hs-login?action=lostpassword", "user_login=admin")
            .await;
        assert_eq!(status, 200, "{state}");
        told(&page, state);
        // `post_password_required` is among the granted sensitive deciding
        // hooks and runs before `pre_comment_on_post`, refusing the comment
        // silently as password protected.
        let (status, page) = checked
            .form(
                "/wp-comments-post.php",
                "comment=Refused&author=Ann&email=ann%40example.test&url=&comment_post_ID=1&comment_parent=0",
            )
            .await;
        assert_eq!(status, 200, "{state}: {page}");
        assert!(page.is_empty(), "{state}: {page}");
        let post = page_of(live(&checked.site, "/?p=1", "").await).await;
        assert!(post.contains("name=\"post_password\""), "{state}: {post}");
        assert_eq!(
            (checked.one(users).await, checked.one(comments).await),
            before,
            "{state}"
        );
    }

    // Sign in stays open, and the Plugins screen shows the `init` failure.
    let form = "log=admin&pwd=reference-only-password&testcookie=1".to_string();
    let test = "hyscribe_test_cookie=WP%20Cookie%20check";
    let login = posted(&checked.site, "/hs-login", test, form).await;
    assert_eq!(login.status(), 302);
    let cookies: Vec<&str> = login
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|cookie| cookie.to_str().unwrap().split(';').next())
        .collect();
    let cookies = cookies.join("; ");
    let screen = page_of(live(&checked.site, "/hs-admin/plugins", &cookies).await).await;
    assert!(screen.contains("in <code>init</code>."), "{screen}");

    // Once it starts well on a fresh activation attaching only
    // `pre_comment_on_post`, a visitor reload with fewer hooks cannot shrink
    // what is remembered, a failed start refuses only that check, and
    // requests reaching no such hook are served as now.
    let from = screen.find("plugins?action=deactivate").unwrap();
    let link = screen.get(from..).unwrap().split('"').next().unwrap();
    let link = format!(
        "/hs-admin/{}",
        link.replace("&amp;", "&").replace("&#038;", "&")
    );
    assert_eq!(live(&checked.site, &link, &cookies).await.status(), 302);
    hooks(&checked.config, "start:only:pre_comment_on_post").await;
    let nonce = session_nonce(&checked.site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let link = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&checked.site, &link, &cookies).await.status(), 302);
    // Good start on the new version remembers `pre_comment_on_post` only.
    assert_eq!(live(&checked.site, "/?p=1", "").await.status(), 200);
    // A visitor's reload with no deciding hooks cannot narrow what is kept.
    hooks(&checked.config, "start:only:").await;
    assert_eq!(live(&checked.site, "/?p=1", "").await.status(), 200);
    // Failing after attaching another hook does not remember that hook.
    hooks(&checked.config, "start:trap:rest_pre_dispatch").await;
    let (status, page) = checked
        .form(
            "/wp-comments-post.php",
            "comment=Refused&author=Ann&email=ann%40example.test&url=&comment_post_ID=1&comment_parent=0",
        )
        .await;
    assert_eq!(status, 403, "{page}");
    told(&page, "pre_comment_on_post");
    assert_eq!(checked.one(comments).await, before.1);
    let post = page_of(live(&checked.site, "/?p=1", "").await).await;
    assert!(!post.contains("name=\"post_password\""), "{post}");
    assert!(
        post.contains("Welcome to WordPress. This is your first post."),
        "{post}"
    );
    let (status, _) = checked.rest(false, ("GET", "/wp/v2/posts", "")).await;
    assert_eq!(status, 200);

    // Turning the plugin off stops refusing its checks.
    let screen = page_of(live(&checked.site, "/hs-admin/plugins", &cookies).await).await;
    let from = screen.find("plugins?action=deactivate").unwrap();
    let link = screen.get(from..).unwrap().split('"').next().unwrap();
    let link = format!(
        "/hs-admin/{}",
        link.replace("&amp;", "&").replace("&#038;", "&")
    );
    assert_eq!(live(&checked.site, &link, &cookies).await.status(), 302);
    let (status, page) = checked
        .form(
            "/wp-comments-post.php",
            "comment=Allowed&author=Ann&email=ann%40example.test&url=&comment_post_ID=1&comment_parent=0",
        )
        .await;
    assert_eq!(status, 302, "{page}");
}
