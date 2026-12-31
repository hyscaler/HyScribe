// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Customizer's preview (ADR 0037) over the test theme: who is
//! previewed, what the page shows and what it never reaches.

use axum::body::Body;
use axum::http::{Method, Request, header};
use axum::response::Response;
use tower::ServiceExt;

use super::*;
use crate::admin::tests::{nonce_of, oracle_install, page_of, salted};
use crate::tests::classic::site_on;

mod panels;
mod refresh;

const UUID: &str = "11111111-2222-4333-8444-555555555555";
const ACTIVE: &str = "UPDATE wp_options SET option_value = 'hyscribe-theme' \
    WHERE option_name IN ('template', 'stylesheet');";

/// A signed in user and the site over the scratch database.
struct World {
    db: Database,
    site: Arc<Site>,
    _dir: tempfile::TempDir,
}

async fn world(extra: &str) -> World {
    let theme_tags = include_str!("../../../../../../reference/theme-tags/content.sql");
    world_over(&format!("{theme_tags}{extra}"), true).await
}

/// The world over `sql`, where the administrator may edit CSS or not.
async fn world_over(sql: &str, unfiltered: bool) -> World {
    let users = include_str!("../../../../../../reference/rest/users.sql");
    let db = content_db(&format!("{ACTIVE}{users}{sql}")).await;
    let dir = tempfile::tempdir().unwrap();
    let (site, folder) = with_test_theme(&db, dir.path()).await;
    let public = folder.join("public");
    std::fs::create_dir_all(&public).unwrap();
    std::fs::write(public.join("theme.json"), HELLO_THEME_JSON).unwrap();
    let site = Arc::try_unwrap(site).ok().unwrap();
    let mut site = salted(site).with_install(oracle_install());
    site.constants.disallow_unfiltered_html = !unfiltered;
    let sessions = hyscribe_auth::sessions::Sessions::new(dir.path());
    let site = Arc::new(site.with_sessions(sessions));
    World {
        db,
        site,
        _dir: dir,
    }
}

/// The default install as it is, Twenty Twenty-Five active; the administrator
/// may edit CSS as in PHP's run.
async fn block_world() -> World {
    block_world_over("").await
}

/// The same over `sql`.
async fn block_world_over(sql: &str) -> World {
    let users = include_str!("../../../../../../reference/rest/users.sql");
    let db = content_db(&format!("{users}{sql}")).await;
    let dir = tempfile::tempdir().unwrap();
    let site = Arc::try_unwrap(site_on(&db, "").await).ok().unwrap();
    let mut site = salted(site).with_install(oracle_install());
    site.constants.disallow_unfiltered_html = false;
    let sessions = hyscribe_auth::sessions::Sessions::new(dir.path());
    let site = Arc::new(site.with_sessions(sessions));
    World {
        db,
        site,
        _dir: dir,
    }
}

impl World {
    async fn login(&self, who: &str) -> String {
        let body = format!("log={who}&pwd=reference-only-password");
        let request = Request::builder()
            .method(Method::POST)
            .uri("/hs-login")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(body))
            .unwrap();
        let response = crate::live(self.site.clone())
            .oneshot(request)
            .await
            .unwrap();
        let cookies = response.headers().get_all(header::SET_COOKIE).iter();
        let cookies: Vec<String> = cookies
            .map(|c| c.to_str().unwrap().split(';').next().unwrap().to_string())
            .collect();
        assert!(!cookies.is_empty(), "no login for {who}");
        cookies.join("; ")
    }

    async fn ask(&self, method: Method, uri: &str, cookies: &str, body: String) -> Response {
        let mut request = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, "127.0.0.1:8081")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
        if !cookies.is_empty() {
            request = request.header(header::COOKIE, cookies);
        }
        let request = request.body(Body::from(body)).unwrap();
        crate::live(self.site.clone())
            .oneshot(request)
            .await
            .unwrap()
    }

    async fn get(&self, uri: &str, cookies: &str) -> Response {
        self.ask(Method::GET, uri, cookies, String::new()).await
    }

    /// A POST of the form the Customizer's frame sends.
    async fn preview(&self, cookies: &str, customized: &str, nonce: &str) -> Response {
        self.preview_at("page_id=2", cookies, customized, nonce)
            .await
    }

    /// The same for the page `query` asks for.
    async fn preview_at(
        &self,
        query: &str,
        cookies: &str,
        customized: &str,
        nonce: &str,
    ) -> Response {
        let body = format!(
            "customized={}&nonce={nonce}",
            encoded(customized.as_bytes())
        );
        let uri = format!("/?{query}&customize_changeset_uuid={UUID}");
        self.ask(Method::POST, &uri, cookies, body).await
    }

    async fn nonce(&self, cookies: &str, user: u64) -> String {
        nonce_of(
            &self.site,
            cookies,
            user,
            "preview-customize_hyscribe-theme",
        )
        .await
    }

    async fn stored(&self, name: &str) -> Vec<String> {
        let options = sqlx::mysql::MySqlConnectOptions::new()
            .host(&self.db.host)
            .port(self.db.port)
            .database(&self.db.name)
            .username(&self.db.user)
            .password(self.db.password.expose());
        let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
        let query = "SELECT option_value FROM wp_options WHERE option_name = ?";
        let found = sqlx::query_scalar(query).bind(name);
        found.fetch_all(&mut conn).await.unwrap()
    }
}

fn encoded(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => char::from(*byte).to_string(),
            other => format!("%{other:02X}"),
        })
        .collect()
}

fn header_of<'a>(response: &'a Response, name: &str) -> &'a str {
    response
        .headers()
        .get(name)
        .map_or("", |value| value.to_str().unwrap())
}

const META: &str = "<meta name=\"hyscribe-text\" content=\"";

/// A user with `edit_theme_options` and a nonce sees the posted values
/// through the setting's callbacks, on a page that is not kept anywhere.
#[tokio::test(flavor = "multi_thread")]
async fn a_posted_preview_shows_the_values_for_that_request_alone() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = world("").await;
    let admin = world.login("admin").await;
    let nonce = world.nonce(&admin, 1).await;
    let response = world
        .preview(&admin, r#"{"hyscribe_text":"hi"}"#, &nonce)
        .await;
    assert_eq!(response.status(), 200);
    assert!(header_of(&response, "cache-control").contains("no-store"));
    assert_eq!(
        header_of(&response, "x-robots-tag"),
        "noindex, nofollow, noarchive"
    );
    assert_eq!(header_of(&response, "x-frame-options"), "SAMEORIGIN");
    assert_eq!(
        header_of(&response, "content-security-policy"),
        "frame-ancestors 'self'"
    );
    assert!(
        response
            .extensions()
            .get::<crate::page_cache::Cacheable>()
            .is_none()
    );
    let page = page_of(response).await;
    // The filter at 5, the callback at 10, the filter at 20.
    assert!(page.contains(&format!("{META}hi51020\">")), "{page}");
    assert!(page.contains("noindex, follow"), "{page}");
    assert!(
        page.contains("v[\"hyscribe_text\"] = \"hi51020\";"),
        "{page}"
    );
    assert!(page.contains("\"_dirty\":[\"hyscribe_text\"]"), "{page}");
    assert!(page.contains(&format!("\"uuid\":\"{UUID}\"")), "{page}");
    assert!(page.contains("customize-preview-js"), "{page}");
    // The script that takes the messenger channel out of a page's own address.
    let frameless = "remove_frameless_preview_messenger_channel\n</script>";
    assert!(!page.contains(frameless), "{page}");
    let framed = "page_id=2&customize_messenger_channel=preview-0";
    let framed = world.preview_at(framed, &admin, "{}", &nonce).await;
    let framed = page_of(framed).await;
    assert!(framed.contains(frameless), "{framed}");
    // `show_admin_bar( false )`: no toolbar in the frame, where the user's
    // own view of the page has it.
    assert!(!page.contains("wpadminbar"), "{page}");
    // The next visitor, and the user themselves, see the stored page.
    for cookies in ["", admin.as_str()] {
        let response = world.get("/?page_id=2", cookies).await;
        let cacheable = response
            .extensions()
            .get::<crate::page_cache::Cacheable>()
            .is_some();
        assert_eq!(cacheable, cookies.is_empty());
        let page = page_of(response).await;
        assert!(!page.contains(META) && !page.contains("hi51020"), "{page}");
        assert_eq!(page.contains("id=\"wpadminbar\""), !cookies.is_empty());
    }
    for mods in world.stored("theme_mods_hyscribe-theme").await {
        assert!(!mods.contains("hyscribe_text"), "{mods}");
    }
}

/// Visitors and users without the capability get PHP's refusal, never the
/// values; the frame is told through its messenger channel.
#[tokio::test(flavor = "multi_thread")]
async fn visitors_and_users_without_the_capability_get_no_values() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = world("").await;
    let admin = world.login("admin").await;
    let nonce = world.nonce(&admin, 1).await;
    let subscriber = world.login("subscriber").await;
    let editor = world.login("editor").await;
    let form = format!(
        "customized={}&nonce={nonce}",
        encoded(br#"{"hyscribe_text":"hi"}"#)
    );
    for cookies in ["", subscriber.as_str(), editor.as_str()] {
        let uri = format!("/?customize_changeset_uuid={UUID}");
        let response = world.ask(Method::POST, &uri, cookies, form.clone()).await;
        assert_eq!(response.status(), 500);
        assert!(
            response
                .extensions()
                .get::<crate::page_cache::Cacheable>()
                .is_none()
        );
        let page = page_of(response).await;
        assert!(
            page.contains("Non-existent changeset UUID.</div></body>"),
            "{page}"
        );
        assert!(!page.contains("hi51020"), "{page}");
        let uri = format!("/?customize_changeset_uuid={UUID}&customize_messenger_channel=abc");
        let page = page_of(world.get(&uri, cookies).await).await;
        assert!(page.contains("iframe-loading-error"), "{page}");
        assert!(page.contains("\"channel\":\"abc\""), "{page}");
        let response = world
            .get("/?customize_changeset_uuid=not-a-uuid", cookies)
            .await;
        assert_eq!(response.status(), 500);
        let page = page_of(response).await;
        assert!(page.contains("Invalid changeset UUID</div>"), "{page}");
    }
    // Not even the administrator's own nonce on a visitor's request.
    let seen = world
        .get(&format!("/?page_id=2&customize_changeset_uuid={UUID}"), "")
        .await;
    assert_eq!(seen.status(), 500);
}

/// A missing or wrong nonce, or values in the query, take nothing.
#[tokio::test(flavor = "multi_thread")]
async fn values_without_the_nonce_are_not_taken() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = world("").await;
    let admin = world.login("admin").await;
    let customized = r#"{"hyscribe_text":"hi"}"#;
    let nonce = world.nonce(&admin, 1).await;
    let other = nonce_of(&world.site, &admin, 1, "save-customize_other").await;
    let wrong = world.preview(&admin, customized, &other).await;
    let missing = world.preview(&admin, customized, "").await;
    let query = format!("customized={}", encoded(customized.as_bytes()));
    let uri = format!("/?page_id=2&customize_changeset_uuid={UUID}&{query}&nonce={nonce}");
    let in_query = world.get(&uri, &admin).await;
    // The nonce of another user's session.
    let editor = world.login("editor").await;
    let theirs = world.preview(&editor, customized, &nonce).await;
    assert_eq!(theirs.status(), 500);
    for response in [wrong, missing, in_query] {
        assert_eq!(response.status(), 200);
        assert!(header_of(&response, "cache-control").contains("no-store"));
        let page = page_of(response).await;
        // Nothing stored: the setting previews as its default.
        assert!(page.contains(&format!("{META}hello\">")), "{page}");
        assert!(!page.contains("hi51020"), "{page}");
        assert!(page.contains("_wpCustomizeSettings"), "{page}");
        assert!(page.contains("\"_dirty\":[]"), "{page}");
    }
    // The nonce of saving this theme serves as well.
    let save = nonce_of(&world.site, &admin, 1, "save-customize_hyscribe-theme").await;
    let page = page_of(world.preview(&admin, customized, &save).await).await;
    assert!(page.contains(&format!("{META}hi51020\">")), "{page}");
}

/// Each setting's validate and sanitize callbacks decide, and the request
/// is bounded.
#[tokio::test(flavor = "multi_thread")]
async fn each_value_is_validated_sanitized_and_bounded() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = world("").await;
    let admin = world.login("admin").await;
    let nonce = world.nonce(&admin, 1).await;
    let shown = |page: &str| page.contains("hi51020");
    for invalid in [r#"{"hyscribe_text":"bad"}"#, r#"{"hyscribe_text":"worse"}"#] {
        let page = page_of(world.preview(&admin, invalid, &nonce).await).await;
        assert!(!shown(&page), "{page}");
        assert!(
            page.contains("\"settingValidities\":{\"hyscribe_text\":"),
            "{page}"
        );
        assert!(page.contains("v[\"hyscribe_text\"] = \"hello\";"), "{page}");
    }
    // A callback that answers nothing, an unknown setting, a value that is
    // not an array and a nested one.
    let broken = r#"{"hyscribe_broken]":"x","unknown":"y","hyscribe_nested[a]":"z"}"#;
    let page = page_of(world.preview(&admin, broken, &nonce).await).await;
    assert!(!shown(&page) && !page.contains("v[\"unknown\"]"), "{page}");
    for junk in ["[1,2]", "\"text\"", "{", ""] {
        let page = page_of(world.preview(&admin, junk, &nonce).await).await;
        assert!(!shown(&page), "{page}");
    }
    // At most 1,000 settings and 1 MiB of JSON.
    let many: Vec<String> = (0..1001).map(|at| format!("\"s{at}\":1")).collect();
    let many = format!("{{{},\"hyscribe_text\":\"hi\"}}", many.join(","));
    let page = page_of(world.preview(&admin, &many, &nonce).await).await;
    assert!(!shown(&page), "{page}");
    let big = format!("{{\"hyscribe_text\":\"{}\"}}", "a".repeat(1 << 20));
    let page = page_of(world.preview(&admin, &big, &nonce).await).await;
    assert!(!shown(&page), "{page}");
}

/// The SQL of a changeset's post.
fn post(id: u32, uuid: &str, author: u32, content: &str, status: &str) -> String {
    format!(
        "INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, \
         post_excerpt, post_status, comment_status, ping_status, post_password, post_name, to_ping, \
         pinged, post_modified, post_modified_gmt, post_content_filtered, post_parent, guid, \
         menu_order, post_type, post_mime_type, comment_count) VALUES ({id}, {author}, \
         '2026-11-01 10:00:00', '2026-11-01 10:00:00', '{content}', '', '', '{status}', 'closed', \
         'closed', '', '{uuid}', '', '', '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 0, '', 0, \
         'customize_changeset', '', 0);"
    )
}

/// A changeset's values apply to the user who wrote it, for this theme.
#[tokio::test(flavor = "multi_thread")]
async fn a_changeset_is_previewed_for_its_author_alone() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let mine = r#"{"hyscribe-theme::hyscribe_text":{"value":"mine","type":"theme_mod"}}"#;
    let foreign = r#"{"other::hyscribe_text":{"value":"foreign","type":"theme_mod"}}"#;
    let extra = [
        post(9801, UUID, 1, mine, "draft"),
        post(
            9802,
            "22222222-2222-4333-8444-555555555555",
            701,
            mine,
            "draft",
        ),
        post(
            9803,
            "33333333-2222-4333-8444-555555555555",
            1,
            foreign,
            "draft",
        ),
        post(
            9804,
            "44444444-2222-4333-8444-555555555555",
            1,
            mine,
            "trash",
        ),
    ]
    .concat();
    let world = world(&extra).await;
    let admin = world.login("admin").await;
    let at = |uuid: &str| format!("/?page_id=2&customize_changeset_uuid={uuid}");
    let page = page_of(world.get(&at(UUID), &admin).await).await;
    assert!(page.contains(&format!("{META}mine51020\">")), "{page}");
    assert!(page.contains("\"_dirty\":[]"), "{page}");
    for uuid in [
        "22222222-2222-4333-8444-555555555555",
        "33333333-2222-4333-8444-555555555555",
        "44444444-2222-4333-8444-555555555555",
    ] {
        let page = page_of(world.get(&at(uuid), &admin).await).await;
        assert!(
            page.contains(&format!("{META}hello\">")) && page.contains("_wpCustomizeSettings"),
            "{page}"
        );
    }
    // A visitor naming an existing changeset gets the stored page, as an
    // ordinary visit, and the user without the capability too.
    let editor = world.login("editor").await;
    for cookies in ["", editor.as_str()] {
        let response = world.get(&at(UUID), cookies).await;
        assert_eq!(response.status(), 200);
        let page = page_of(response).await;
        assert!(
            !page.contains(META) && !page.contains("_wpCustomizeSettings"),
            "{page}"
        );
    }
}

/// Another theme's preview is refused.
#[tokio::test(flavor = "multi_thread")]
async fn the_preview_of_another_theme_is_refused() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = world("").await;
    let admin = world.login("admin").await;
    let uri = format!("/?customize_changeset_uuid={UUID}&customize_theme=twentytwentyfive");
    let response = world.get(&uri, &admin).await;
    assert_eq!(response.status(), 501);
    assert!(page_of(response).await.contains("another theme"));
    let uri = format!("/?customize_changeset_uuid={UUID}&customize_theme=hyscribe-theme");
    assert_eq!(world.get(&uri, &admin).await.status(), 200);
}

/// What a preview never reaches: feeds, the REST API and the files that are
/// no page are answered as without the keys.
#[tokio::test(flavor = "multi_thread")]
async fn a_preview_is_a_page_and_no_other_answer() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = world("").await;
    let admin = world.login("admin").await;
    let nonce = world.nonce(&admin, 1).await;
    let keys = format!("customize_changeset_uuid={UUID}");
    for plain in [
        "/?feed=rss2",
        "/?rest_route=/wp/v2/types",
        "/?sitemap=index",
        "/robots.txt",
        "/wp-trackback.php?p=1",
    ] {
        let joined = if plain.contains('?') { '&' } else { '?' };
        let with = format!("{plain}{joined}{keys}");
        let (kept, previewed) = (
            world.get(plain, &admin).await,
            world.get(&with, &admin).await,
        );
        assert_eq!(kept.status(), previewed.status(), "{plain}");
        assert_eq!(
            header_of(&kept, "x-robots-tag"),
            header_of(&previewed, "x-robots-tag"),
            "{plain}"
        );
        let (kept, previewed) = (page_of(kept).await, page_of(previewed).await);
        assert!(
            kept.len().abs_diff(previewed.len()) <= keys.len() * 2,
            "{plain}"
        );
        for page in [&kept, &previewed] {
            assert!(
                !page.contains("_wpCustomizeSettings") && !page.contains(META),
                "{plain}"
            );
        }
    }
    // A feed named by its pretty path is not previewed either: the render
    // of anything but a page never sees the values.
    let customized = encoded(br#"{"hyscribe_text":"hi"}"#);
    let body = format!("customized={customized}&nonce={nonce}");
    let uri = format!("/?feed=rss2&{keys}");
    let response = world.ask(Method::POST, &uri, &admin, body).await;
    assert_ne!(response.status(), 200, "a feed has no POST");
}

/// The keys the manager adds are no keys of the page cache, which never
/// keeps a response with them either.
#[test]
fn the_manager_s_keys_are_no_cache_keys() {
    let key = |query: &str| {
        let uri = axum::http::Uri::try_from(format!("/?{query}")).unwrap();
        let headers = axum::http::HeaderMap::new();
        crate::page_cache::key("http://127.0.0.1:8081", &Method::GET, &uri, &headers)
    };
    assert!(key("p=1").is_some());
    for query in [
        "customize_changeset_uuid=x",
        "p=1&customize_changeset_uuid=11111111-2222-4333-8444-555555555555",
        "customized=x",
        "customize_theme=x",
        "customize_messenger_channel=x",
        "customize_autosaved=on",
        "wp_customize=on",
    ] {
        assert!(key(query).is_none(), "{query}");
    }
}

/// `customize_changeset_uuid` of the query alone is the manager's, and
/// `wp_customize=on` is not served.
#[test]
fn only_a_changeset_uuid_makes_the_manager() {
    let query = |pairs: &[(&str, &str)]| {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect::<HashMap<String, String>>()
    };
    let headers = axum::http::HeaderMap::new();
    let uri = axum::http::Uri::from_static("/?p=1&customize_changeset_uuid=x&customize_theme=t");
    let pairs = [("customize_changeset_uuid", "x")];
    let wanted = |pairs: &[(&str, &str)], post: bool| {
        crate::customize_preview::wanted(&query(pairs), (&headers, b"", post), &uri)
    };
    assert!(wanted(&pairs, false).is_some());
    assert!(wanted(&[("wp_customize", "on")], false).is_none());
    assert!(wanted(&[("customize_changeset_uuid", "")], false).is_none());
    assert!(
        wanted(
            &[("customize_changeset_uuid", "x"), ("feed", "rss2")],
            false
        )
        .is_none()
    );
    assert!(
        wanted(
            &[("customize_changeset_uuid", "x"), ("rest_route", "/")],
            false
        )
        .is_none()
    );
}

/// An extension that stores a mod while a preview shows other values
/// writes the mods as stored, as it does on any page view.
#[tokio::test(flavor = "multi_thread")]
async fn a_theme_that_stores_during_a_preview_stores_what_was_stored() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let asked = "INSERT INTO wp_options (option_name, option_value, autoload) VALUES \
        ('theme_mods_hyscribe-theme', \
        'a:2:{s:18:\"custom_css_post_id\";i:-1;s:12:\"oracle_write\";b:1;}', 'auto') \
        ON DUPLICATE KEY UPDATE option_value = VALUES(option_value);";
    let world = world(asked).await;
    let admin = world.login("admin").await;
    let nonce = world.nonce(&admin, 1).await;
    let body = format!(
        "customized={}&nonce={nonce}",
        encoded(br#"{"hyscribe_text":"hi"}"#)
    );
    let uri = format!("/?customize_changeset_uuid={UUID}");
    let response = world.ask(Method::POST, &uri, &admin, body).await;
    assert_eq!(response.status(), 200);
    let page = page_of(response).await;
    assert!(
        page.contains(" (Ok(true), Ok(true), Ok(Some(Text(\"red\"))))"),
        "{page}"
    );
    let stored = world.stored("theme_mods_hyscribe-theme").await;
    let red = "a:2:{s:18:\"custom_css_post_id\";i:-1;s:5:\"color\";s:3:\"red\";}";
    assert_eq!(stored, [red]);
}

/// The options an extension owns take the previewed value for the page's
/// reads, its own `get_option()` included; the others never do.
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_s_option_is_previewed_for_the_page_only() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = world("").await;
    let admin = world.login("admin").await;
    let nonce = world.nonce(&admin, 1).await;
    let customized = r#"{"ext_note":"opt","hyscribe_plain":"core-ish","blogname":"Mine"}"#;
    let page = page_of(world.preview(&admin, customized, &nonce).await).await;
    assert!(
        page.contains("<meta name=\"ext-note\" content=\"opt\">"),
        "{page}"
    );
    assert!(page.contains("v[\"ext_note\"] = \"opt\";"), "{page}");
    // A theme mod is the theme's own, whatever its name.
    assert!(
        page.contains("v[\"hyscribe_plain\"] = \"core-ish\";"),
        "{page}"
    );
    // `blogname` is core's setting, and the page reads it as stored.
    assert!(page.contains("title=\"Mine &raquo; Feed\""), "{page}");
    assert!(world.stored("ext_note").await.is_empty());
    let page = page_of(world.get("/?page_id=2", "").await).await;
    assert!(!page.contains("ext-note"), "{page}");
}

/// Core's settings are previewed for the page as they are saved: the site's
/// title, the colors, the Additional CSS with its milestones, the homepage
/// settings reaching the query, and never a stored row.
#[tokio::test(flavor = "multi_thread")]
async fn core_settings_are_previewed_for_the_page_only() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = world("").await;
    let admin = world.login("admin").await;
    let nonce = world.nonce(&admin, 1).await;
    let customized = r#"{"blogname":"Mine","header_textcolor":"abcdef","custom_css[hyscribe-theme]":"p{color:red}","bogus":"x"}"#;
    let page = page_of(world.preview(&admin, customized, &nonce).await).await;
    assert!(page.contains("title=\"Mine &raquo; Feed\""), "{page}");
    assert!(
        page.contains("<style id=\"wp-custom-css\">\np{color:red}"),
        "{page}"
    );
    // The test theme supports no custom header, so its color is no setting.
    assert!(!page.contains("v[\"header_textcolor\"]"), "{page}");
    assert!(!page.contains("v[\"bogus\"]"), "{page}");
    // The homepage settings choose the query of this request alone.
    let homepage = r#"{"show_on_front":"page","page_on_front":"2"}"#;
    let page = page_of(world.preview_at("x=1", &admin, homepage, &nonce).await).await;
    assert!(page.contains("page-id-2"), "{page}");
    assert!(world.stored("blogname").await.iter().all(|v| v != "Mine"));
    assert!(
        world
            .stored("show_on_front")
            .await
            .iter()
            .all(|v| v == "posts")
    );
    let page = page_of(world.get("/", "").await).await;
    assert!(!page.contains("Mine &raquo;"), "{page}");
    assert!(!page.contains("wp-custom-css"), "{page}");
    assert!(!page.contains("page-id-2"), "{page}");
    // Without the capability to manage options, the title stays.
    let editor = world.login("editor").await;
    let nonce = world.nonce(&editor, 701).await;
    let page = page_of(world.preview(&editor, customized, &nonce).await).await;
    assert!(!page.contains("Mine &raquo;"), "{page}");
}

/// The whole path: the Customizer's screen is opened, a value is changed
/// and shown in the preview while a visitor sees the old one, and once it is
/// saved the visitor sees the new one.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_is_seen_in_the_preview_and_by_visitors_once_saved() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = world_over("", false).await;
    let admin = world.login("admin").await;
    let screen = page_of(world.get("/hs-admin/customize", &admin).await).await;
    assert!(screen.contains("_wpCustomizeSettings"), "{screen}");
    let preview = world.nonce(&admin, 1).await;
    let save = nonce_of(&world.site, &admin, 1, "save-customize_hyscribe-theme").await;
    // The pane carries the nonces the frame and the save are made with.
    assert!(
        screen.contains(&preview) && screen.contains(&save),
        "{screen}"
    );
    let customized = r#"{"blogname":"Mine"}"#;
    let shown = page_of(world.preview(&admin, customized, &preview).await).await;
    assert!(shown.contains("title=\"Mine &raquo; Feed\""), "{shown}");
    let seen = |visitor: String| visitor.contains("Mine &raquo;");
    assert!(!seen(page_of(world.get("/?page_id=2", "").await).await));
    assert!(!seen(page_of(world.get("/?page_id=2", &admin).await).await));
    let body = format!(
        "action=customize_save&wp_customize=on&theme=hyscribe-theme&nonce={save}\
         &customize_changeset_uuid={UUID}&customize_changeset_status=publish\
         &customized={}",
        encoded(customized.as_bytes())
    );
    let saved = world
        .ask(Method::POST, "/hs-admin/admin-ajax", &admin, body)
        .await;
    let saved = page_of(saved).await;
    assert!(saved.contains("\"success\":true"), "{saved}");
    assert!(seen(page_of(world.get("/?page_id=2", "").await).await));
    assert_eq!(world.stored("blogname").await, ["Mine"]);
}

/// A theme that supports a custom header, background and logo has core's
/// settings for them previewed: the colors with their callbacks, nothing
/// stored.
#[tokio::test(flavor = "multi_thread")]
async fn the_settings_of_a_themes_features_are_previewed() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let supports = "INSERT INTO wp_options (option_name, option_value, autoload) \
        VALUES ('ext_note', 'supports', 'on');";
    let world = world_over(supports, false).await;
    let admin = world.login("admin").await;
    let nonce = world.nonce(&admin, 1).await;
    let customized = r##"{"header_textcolor":"abcdef","background_color":"zzz","background_repeat":"bogus","background_size":"cover"}"##;
    let page = page_of(world.preview(&admin, customized, &nonce).await).await;
    for shown in [
        // The frame is shown the color with its hash.
        "v[\"header_textcolor\"] = \"#abcdef\";",
        // A color that is none gives the theme's default.
        "v[\"background_color\"] = \"\";",
        "v[\"background_repeat\"] = \"repeat\";",
        "v[\"background_size\"] = \"cover\";",
    ] {
        assert!(page.contains(shown), "{shown}: {page}");
    }
    assert!(world.stored("theme_mods_hyscribe-theme").await.is_empty());
}

/// What the page shows of the settings, as `core-golden.sh` reads it: the
/// site title of its feed link, the values the preview prints for the
/// frame and the body classes that tell what the query chose.
fn probe_of(page: &str) -> String {
    let between = |from: &str, to: &str| {
        let (_, rest) = page.split_once(from).unwrap_or_default();
        rest.split(to).next().unwrap_or_default().to_string()
    };
    let feed = "<link rel=\"alternate\" type=\"application/rss+xml\" title=\"";
    let mut probe = format!("title={}", between(feed, " &raquo; Feed\""));
    for key in [
        "blogname",
        "blogdescription",
        "show_on_front",
        "page_on_front",
        "page_for_posts",
    ] {
        let value = between(&format!("v[\"{key}\"] = "), ";");
        probe.push_str(&format!("|{key}={value}"));
    }
    let classes = between("<body class=\"", "\"");
    let kept: Vec<&str> = classes
        .split(' ')
        .filter(|class| {
            matches!(*class, "home" | "blog" | "error404") || class.starts_with("page-id-")
        })
        .collect();
    probe.push_str(&format!("|class={}", kept.join(" ")));
    probe
}

/// What PHP's preview of core's settings shows for each request of
/// `reference/customize-preview/core.list` over a block theme, the site's
/// title and tagline, the homepage settings and the query they choose, and the
/// Additional CSS between its milestone comments,
/// `reference/customize-preview/core-golden.sh`.
#[tokio::test(flavor = "multi_thread")]
async fn core_previews_are_php_s() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = block_world().await;
    let admin = world.login("admin").await;
    let nonce = nonce_of(&world.site, &admin, 1, "preview-customize_twentytwentyfive").await;
    let cases = include_str!("../../../../../../reference/customize-preview/core.list");
    let golden = include_str!("../../../../tests/golden/customize-preview-core.tsv");
    let mut compared = 0;
    for line in golden.lines() {
        let seen: Vec<&str> = line.split('\t').collect();
        let case = cases
            .lines()
            .find(|case| case.starts_with(&format!("{}\t", seen[0])))
            .unwrap();
        let case: Vec<&str> = case.split('\t').collect();
        let response = world.preview_at(case[1], &admin, case[2], &nonce).await;
        let status = response.status().as_u16().to_string();
        let page = page_of(response).await;
        let probe = probe_of(&page);
        let flat = page.replace('\n', "~");
        let begin = "/*BEGIN_CUSTOMIZER_CUSTOM_CSS*/";
        let end = "/*END_CUSTOMIZER_CUSTOM_CSS*/";
        let css = flat
            .split_once(begin)
            .map_or(String::from("-"), |(_, rest)| {
                format!("{begin}{}{end}", rest.split(end).next().unwrap())
            });
        assert_eq!([seen[0], &status, &probe, &css], seen[..4], "{}", seen[0]);
        compared += 1;
    }
    assert_eq!(
        compared,
        cases
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
            .count()
    );
}

/// A menu's markup without what selective refresh adds to its container,
/// which the golden leaves out.
fn without_refresh(menu: &str) -> String {
    let Some((tag, rest)) = menu.split_once("  data-customize-partial-id=\"") else {
        return menu.into();
    };
    let (_, rest) = rest.split_once("-placement-context=\"").unwrap();
    let (_, rest) = rest.split_once('"').unwrap();
    format!("{tag}{rest}")
}

/// The menus the preview shows for each request of
/// `reference/customize-preview/menus.list`: those at the theme's locations
/// and the first with items, `reference/customize-preview/menus-golden.sh`.
#[tokio::test(flavor = "multi_thread")]
async fn menu_previews_are_php_s() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let menus = include_str!("../../../../../../reference/writes/customize-menus.sql");
    // The oracle's: a term's two IDs are the same.
    let menus = menus
        .replace("(811, 80", "(801, 80")
        .replace("(812, 80", "(802, 80");
    let menus = menus
        .replace(", 811, 0)", ", 801, 0)")
        .replace(", 812, 0)", ", 802, 0)");
    let note = "INSERT INTO wp_options (option_name, option_value, autoload) \
        VALUES ('ext_note', 'menus', 'on');";
    let world = world_over(&format!("{menus}{note}"), true).await;
    let admin = world.login("admin").await;
    let nonce = world.nonce(&admin, 1).await;
    let cases = include_str!("../../../../../../reference/customize-preview/menus.list");
    let golden = include_str!("../../../../tests/golden/customize-preview-menus.tsv");
    let cases = cases.lines().filter(|line| !line.starts_with('#'));
    let shown = |page: &str| {
        let flat = page.replace('\n', "~");
        let menus = flat.split("<!--menu-->").skip(1);
        let menus = menus.map(|menu| match menu.split("<!--/menu-->").next().unwrap() {
            "" => "-".to_string(),
            menu => without_refresh(menu),
        });
        menus.collect::<Vec<_>>().join("\t")
    };
    let mut stored = String::new();
    let mut failures = Vec::new();
    assert_eq!(cases.clone().count(), golden.lines().count());
    for (case, line) in cases.zip(golden.lines()) {
        let (name, customized) = case.split_once('\t').unwrap();
        let response = world.preview_at("x=1", &admin, customized, &nonce).await;
        let ours = format!("{name}\t{}", shown(&page_of(response).await));
        if name == "none" {
            stored = line.to_string();
        }
        if ours != line {
            failures.push(format!("{ours}\n{line}\n"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    // Nobody else sees them, and nothing is stored.
    let page = page_of(world.get("/", "").await).await;
    assert_eq!(format!("none\t{}", shown(&page)), stored);
}

/// A block theme's navigation shows the previewed menu where the site has no
/// navigation post, and the post it would make of it is not stored.
#[tokio::test(flavor = "multi_thread")]
async fn a_previewed_menu_makes_no_navigation_post() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = block_world().await;
    let writer = hyscribe_db::Writer::open(&world.db, hyscribe_config::Mode::Primary).await;
    let mut site = (*world.site).clone().with_writer(writer.unwrap());
    // The oracle's pages decline the fallback this is about.
    site.hooks = Arc::new(());
    let world = World {
        site: Arc::new(site),
        ..world
    };
    let admin = world.login("admin").await;
    let nonce = nonce_of(&world.site, &admin, 1, "preview-customize_twentytwentyfive").await;
    let unsaved = r#"{"nav_menu[-5]":{"name":"Unsaved"},"nav_menu_item[-6]":{"type":"custom","title":"Unsaved link","url":"http://example.test/unsaved","nav_menu_term_id":-5}}"#;
    let label = "<span class=\"wp-block-navigation-item__label\">Unsaved link</span>";
    let page = page_of(world.preview_at("x=1", &admin, unsaved, &nonce).await).await;
    assert!(page.contains(label), "{page}");
    let db = hyscribe_db::Db::connect(&world.db).await.unwrap();
    let posts = hyscribe_model::PostQuery {
        post_types: vec!["wp_navigation".into()],
        limit: 5,
        ..Default::default()
    };
    assert_eq!(db.posts(&posts).await.unwrap(), []);
    let page = page_of(world.get("/", "").await).await;
    assert!(!page.contains(label), "{page}");
    let made = db.posts(&posts).await.unwrap();
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].title, b"Main");
}

/// What the sidebar prints of the previewed widgets and the settings the
/// frame is given, for each request of `reference/customize-preview/widgets.list`,
/// `reference/customize-preview/widgets-golden.sh`.
#[tokio::test(flavor = "multi_thread")]
async fn widget_previews_are_php_s() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let sql = include_str!("../../../../../../reference/customize-preview/widgets.sql");
    let world = world_over(sql, false).await;
    let admin = world.login("admin").await;
    let nonce = world.nonce(&admin, 1).await;
    let cases = include_str!("../../../../../../reference/customize-preview/widgets.list");
    let golden = include_str!("../../../../tests/golden/customize-preview-widgets.tsv");
    let cases: Vec<_> = cases.lines().filter(|l| !l.starts_with('#')).collect();
    assert_eq!(cases.len(), golden.lines().count());
    for (case, seen) in cases.iter().zip(golden.lines()) {
        let (name, customized) = case.split_once('\t').unwrap();
        let seen: Vec<&str> = seen.split('\t').collect();
        assert_eq!(name, seen[0]);
        let response = world.preview_at("x=1", &admin, customized, &nonce).await;
        let status = response.status().as_u16().to_string();
        let page = page_of(response).await;
        let (_, sidebar) = page.split_once(">front").unwrap();
        let sidebar = sidebar.split("<script ").next().unwrap().trim_end();
        let sidebar = sidebar.replace('\n', "~").replace('\t', " ");
        let mut values: Vec<&str> = page
            .lines()
            .filter(|line| line.starts_with("v[\"widget_") || line.starts_with("v[\"sidebars_"))
            .map(|line| line.trim_end_matches(';'))
            .collect();
        values.sort_unstable();
        let shown = if sidebar.is_empty() { "-" } else { &sidebar };
        assert_eq!([name, &status, shown], seen[..3], "{page}");
        let php: Vec<&str> = seen[3].split(" v[").collect();
        let ours = values.join(" ");
        assert_eq!(ours.split(" v[").collect::<Vec<_>>(), php, "{name}");
    }
    let stored = world.stored("widget_text").await;
    assert!(stored[0].contains("First") && !stored[0].contains("Changed"));
}

/// What PHP answers each request of `reference/customize-preview/cases.list`
/// with: the status, the preview's headers, the refusal, the value the page
/// prints and `is_customize_preview()`, `reference/customize-preview/golden.sh`.
#[tokio::test(flavor = "multi_thread")]
async fn previews_are_php_s() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = world("").await;
    let mut cookies = HashMap::new();
    for (role, login, user) in [
        ("administrator", "admin", 1),
        ("editor", "editor", 701),
        ("subscriber", "subscriber", 704),
    ] {
        let jar = world.login(login).await;
        cookies.insert(role, (jar.clone(), world.nonce(&jar, user).await));
    }
    let cases = include_str!("../../../../../../reference/customize-preview/cases.list");
    let golden = include_str!("../../../../tests/golden/customize-preview.tsv");
    let mut compared = 0;
    for line in golden.lines() {
        let seen: Vec<&str> = line.split('\t').collect();
        let case = cases
            .lines()
            .find(|case| case.starts_with(&format!("{}\t", seen[0])));
        let case: Vec<&str> = case.unwrap().split('\t').collect();
        let (jar, nonce) = cookies.get(case[1]).cloned().unwrap_or_default();
        let uri = format!("/?{}", case[3]);
        let response = match case[2] {
            "GET" => world.get(&uri, &jar).await,
            _ => {
                let customized = if case[4] == "-" { "" } else { case[4] };
                let token = match case[5] {
                    "valid" => nonce,
                    "save" => nonce_of(&world.site, &jar, 1, "save-customize_hyscribe-theme").await,
                    "wrong" => "0000000000".to_string(),
                    _ => String::new(),
                };
                let body = format!(
                    "customized={}&nonce={token}",
                    encoded(customized.as_bytes())
                );
                world.ask(Method::POST, &uri, &jar, body).await
            }
        };
        let status = response.status().as_u16().to_string();
        let robots = header_of(&response, "x-robots-tag").to_string();
        let frame = header_of(&response, "x-frame-options").to_string();
        let store = header_of(&response, "cache-control").contains("no-store");
        let page = page_of(response).await;
        let refusal = page
            .split_once("<div class=\"wp-die-message\">")
            .map_or("none", |(_, rest)| rest.split('<').next().unwrap());
        let text = page
            .split_once(META)
            .map_or("-", |(_, rest)| rest.split('"').next().unwrap());
        let ours = [
            seen[0],
            &status,
            &robots,
            &frame,
            if store { "yes" } else { "no" },
            refusal,
            text,
        ];
        assert_eq!(ours, seen[..7], "{}", seen[0]);
        let previewed = page.contains("<meta name=\"hyscribe-preview\">");
        assert_eq!(previewed, seen[8] == "yes", "{}", seen[0]);
        compared += 1;
    }
    assert_eq!(
        compared,
        cases
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
            .count()
    );
}

/// The readers of the JSON a request carries take what is a list of
/// entries, for this theme, and little else.
#[test]
fn the_json_readers_take_bounded_entries_of_this_theme() {
    use crate::customize_preview::{changeset_values, posted_values};
    let text = |value: &str| Value::String(value.as_bytes().to_vec());
    let json = br#"{
        "t::a":{"value":"mine","type":"theme_mod"},
        "other::b":{"value":"foreign","type":"theme_mod"},
        "t::":{"value":"unnamed","type":"theme_mod"},
        "nocolons":{"value":"bare","type":"theme_mod"},
        "o":{"value":"opt","type":"option"},
        "n":{"value":"typeless"},
        "gone":{"type":"option"}
    }"#;
    let taken = changeset_values(json, "t");
    let expected = [("a", "mine"), ("o", "opt"), ("n", "typeless")];
    let expected: Vec<(String, Value)> = expected
        .iter()
        .map(|(id, value)| ((*id).to_string(), text(value)))
        .collect();
    assert_eq!(taken, expected);
    for junk in [&b"[1,2]"[..], b"\"x\"", b"{", b"", b"null", b"{\"a\":1}"] {
        assert!(changeset_values(junk, "t").is_empty(), "{junk:?}");
    }
    assert_eq!(posted_values(br#"{"a":"x","7":"y"}"#).len(), 2);
    assert!(posted_values(b"[1]").len() == 1);
    assert!(posted_values(b"3").is_empty() && posted_values(b"{").is_empty());
    let many: Vec<String> = (0..1500).map(|at| format!("\"s{at}\":1")).collect();
    let many = format!("{{{}}}", many.join(","));
    assert_eq!(posted_values(many.as_bytes()).len(), 1000);
    let big = vec![b' '; (1 << 20) + 1];
    assert!(posted_values(&big).is_empty() && changeset_values(&big, "t").is_empty());
}

/// The frame is given the manager's keys: the page's own address without
/// them, the nonces, and what is active.
#[tokio::test(flavor = "multi_thread")]
async fn the_frame_is_given_the_manager_s_data() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = world("").await;
    let admin = world.login("admin").await;
    let nonce = world.nonce(&admin, 1).await;
    let body = format!(
        "customized={}&nonce={nonce}",
        encoded(br#"{"hyscribe_text":"hi"}"#)
    );
    let manager = format!(
        "customize_theme=hyscribe-theme&customize_changeset_uuid={UUID}\
         &customize_messenger_channel=ch1"
    );
    let settings = |page: &str| {
        let (_, rest) = page.split_once("var _wpCustomizeSettings = ").unwrap();
        rest.split_once(";\n").unwrap().0.to_string()
    };
    let uri = format!("/?page_id=2&foo=1&{manager}&customize_autosaved=1&bar=2");
    let page = page_of(world.ask(Method::POST, &uri, &admin, body.clone()).await).await;
    let json = settings(&page);
    let own = json.split("\"self\":\"").nth(1).unwrap();
    let own = own.split('"').next().unwrap();
    assert!(own.ends_with("page_id=2&foo=1&bar=2"), "{json}");
    assert!(!own.contains("customize_"), "{json}");
    for expected in [
        "\"autosaved\":true",
        "\"isBlockTheme\":false",
        "\"channel\":\"ch1\"",
        "\"activePanels\":{\"hyscribe_panel\":true,\"themes\":true,\"nav_menus\":true,\"widgets\":true}",
        "\"activeSections\":{\"hyscribe_links\":false,\"hyscribe_hidden\":false,\"hyscribe_shown\":true,\"title_tagline\":true,",
        "\"static_front_page\":true,",
        "\"activeControls\":{\"hyscribe_text\":true,\"blogname\":true,",
        "\"header_video\":true,",
    ] {
        assert!(json.contains(expected), "{expected} in {json}");
    }
    for name in [
        "save",
        "preview",
        "switch_themes",
        "dismiss_autosave_or_lock",
        "override_lock",
        "trash",
    ] {
        let (_, value) = json.split_once(&format!("\"{name}\":\"")).unwrap();
        let value = value.split('"').next().unwrap();
        assert!(
            value.len() == 10 && value.bytes().all(|b| b.is_ascii_hexdigit()),
            "{name} {value}"
        );
    }
    for (query, flag) in [("&customize_autosaved=0", false), ("", false)] {
        let uri = format!("/?page_id=2&{manager}{query}");
        let page = page_of(world.ask(Method::POST, &uri, &admin, body.clone()).await).await;
        assert!(
            settings(&page).contains(&format!("\"autosaved\":{flag}")),
            "{query}"
        );
    }
}

/// What an unposted setting shows is what is stored, as a theme mod or an
/// option, and an unserialized value where it was kept serialized.
#[tokio::test(flavor = "multi_thread")]
async fn an_unposted_setting_keeps_what_is_stored() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let stored = "INSERT INTO wp_options (option_name, option_value, autoload) VALUES \
        ('theme_mods_hyscribe-theme', 'a:1:{s:13:\"hyscribe_text\";s:6:\"stored\";}', 'on'), \
        ('ext_note', 's:4:\"mine\";', 'on') \
        ON DUPLICATE KEY UPDATE option_value = VALUES(option_value);";
    let world = world(stored).await;
    let admin = world.login("admin").await;
    let nonce = world.nonce(&admin, 1).await;
    let page = page_of(world.preview(&admin, r#"{"unknown":"x"}"#, &nonce).await).await;
    assert!(page.contains(&format!("{META}stored\">")), "{page}");
    assert!(
        page.contains("v[\"hyscribe_text\"] = \"stored\";"),
        "{page}"
    );
    assert!(page.contains("v[\"ext_note\"] = \"mine\";"), "{page}");
    assert!(page.contains("content=\"mine\">"), "{page}");
}

/// A setting the user may not change, or that the theme lacks the support
/// for, takes no value and shows no default.
#[tokio::test(flavor = "multi_thread")]
async fn a_setting_without_the_capability_or_support_is_not_previewed() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = world("").await;
    let admin = world.login("admin").await;
    let nonce = world.nonce(&admin, 1).await;
    let customized = r#"{"hyscribe_gated":"x","hyscribe_denied":"y"}"#;
    let page = page_of(world.preview(&admin, customized, &nonce).await).await;
    assert!(page.contains("_wpCustomizeSettings"), "{page}");
    for name in ["gated", "denied"] {
        assert!(!page.contains(&format!("hyscribe-{name}")), "{page}");
        assert!(!page.contains(&format!("v[\"hyscribe_{name}\"]")), "{page}");
    }
}

/// An overlay holds its values back until the render begins.
#[tokio::test(flavor = "multi_thread")]
async fn an_overlay_applies_once_live() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = world("").await;
    let name = "ext_note".to_string();
    let laid = HashMap::from([(name.clone(), b"laid".to_vec())]);
    let path = vec!["hyscribe_text".to_string()];
    let overlay = crate::customize_preview::Overlay::laid(
        laid.clone(),
        vec![(path.clone(), Value::Bool(true))],
    );
    assert!(overlay.get(&name).is_none() && !overlay.is_live());
    assert!(overlay.patched_mods(&[]).is_none());
    overlay.go_live();
    assert_eq!(overlay.get(&name), Some(&b"laid"[..]));
    assert!(overlay.is_live());
    let patched = overlay.patched_mods(&[]).unwrap();
    assert_eq!(patched.len(), 1);
    let bare = crate::customize_preview::Overlay::laid(laid.clone(), Vec::new());
    bare.go_live();
    assert!(bare.patched_mods(&[]).is_none());

    let site = &world.site;
    assert_eq!(site.option_by_name(&name).await.unwrap(), None);
    let held = crate::customize_preview::Overlay::laid(laid, Vec::new());
    let previewing = || {
        let reads = crate::reads::Reads::new(site, tokio::runtime::Handle::current());
        hyscribe_render::site::Site::previewing(&reads).is_some()
    };
    assert!(!previewing());
    assert!(site.overlay.set(held).is_ok());
    assert_eq!(site.option_by_name(&name).await.unwrap(), None);
    assert!(!site.previewed_live());
    site.overlay.get().unwrap().go_live();
    assert!(site.previewed_live());
    // It holds values alone, no page the frame is told of.
    assert!(!previewing());
    assert_eq!(
        site.option_by_name(&name).await.unwrap(),
        Some(b"laid".to_vec())
    );
}

/// The theme says whether it is a classic one: an extension that registers
/// templates is.
#[tokio::test(flavor = "multi_thread")]
async fn a_theme_knows_it_is_classic() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = world("").await;
    let running = crate::extensions::request(&world.site, "/hs-admin/").unwrap();
    assert!(running.theme.is_classic());
    let fresh = Theme::new(false);
    assert!(!fresh.is_classic());
    fresh.classic();
    assert!(fresh.is_classic());
}

/// An option laid over by a preview reaches the theme unserialized.
#[tokio::test(flavor = "multi_thread")]
async fn a_previewed_option_reaches_the_theme_as_php_reads_it() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = world("").await;
    let admin = world.login("admin").await;
    let nonce = world.nonce(&admin, 1).await;
    let page = page_of(
        world
            .preview(&admin, r#"{"ext_note":"a:0:{}"}"#, &nonce)
            .await,
    )
    .await;
    assert!(
        page.contains("<meta name=\"ext-note\" content=\"a:0:{}\">"),
        "{page}"
    );
}

/// An option the theme's sanitizing refuses with a settings error is not
/// applied to the preview.
#[tokio::test(flavor = "multi_thread")]
async fn a_previewed_option_the_theme_refuses_is_not_applied() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = world("").await;
    let admin = world.login("admin").await;
    let nonce = world.nonce(&admin, 1).await;
    let customized = r#"{"ext_note":{"size":"refused"}}"#;
    let page = page_of(world.preview(&admin, customized, &nonce).await).await;
    assert!(page.contains("_wpCustomizeSettings"), "{page}");
    assert!(page.contains("That size is refused."), "{page}");
}

/// The Customizer's links in hs-admin, for who may customize, open it at the
/// active theme; an editor has none.
#[tokio::test(flavor = "multi_thread")]
async fn the_customizer_s_links_open_it() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = world("").await;
    let (admin, editor) = (world.login("admin").await, world.login("editor").await);
    let links = |page: &str| -> Vec<String> {
        let found = page.split(['"', '\'']).filter(|part| {
            let (link, _) = part.split_once('?').unwrap_or((part, ""));
            link == "customize" || link.ends_with("/hs-admin/customize")
        });
        found.map(|link| link.replace("&#038;", "&")).collect()
    };
    let home = "http://127.0.0.1:8081";
    for (path, expected) in [
        (
            "/hs-admin/themes",
            format!("{home}/hs-admin/customize?theme=hyscribe-theme&return=%2Fhs-admin%2Fthemes"),
        ),
        ("/hs-admin/index", format!("{home}/hs-admin/customize")),
        (
            "/hs-admin/tools?updated=1&x=y",
            "customize?return=%2Fhs-admin%2Ftools%3Fx%3Dy".into(),
        ),
    ] {
        let page = page_of(world.get(path, &admin).await).await;
        let found = links(&page);
        assert!(found.contains(&expected), "{path}: {found:?}");
        for link in &found {
            let to = link.strip_prefix(home).map(String::from);
            let to = to.unwrap_or_else(|| format!("/hs-admin/{link}"));
            assert_eq!(world.get(&to, &admin).await.status(), 200, "{to}");
        }
    }
    let page = page_of(world.get("/hs-admin/index", &editor).await).await;
    assert_eq!(links(&page), [""; 0]);
}

/// Posted values reach no setting the user may not change, that the theme
/// leaves out, or that nobody registered: a title without `manage_options`,
/// the header text of a theme with a custom header, and a menu location the
/// theme does not have.
#[tokio::test(flavor = "multi_thread")]
async fn a_value_reaches_only_a_setting_its_user_may_change() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let designer = "UPDATE wp_usermeta SET \
        meta_value = 'a:2:{s:6:\"editor\";b:1;s:18:\"edit_theme_options\";b:1;}' \
        WHERE user_id = 701 AND meta_key = 'wp_capabilities'; \
        INSERT INTO wp_options (option_name, option_value, autoload) \
        VALUES ('ext_note', 'supports', 'on');";
    let world = world_over(designer, false).await;
    let editor = world.login("editor").await;
    let nonce = world.nonce(&editor, 701).await;
    let customized = r#"{"blogname":"Mine","background_size":"cover","header_text":"1","nav_menu_locations[nowhere]":2}"#;
    let page = page_of(world.preview(&editor, customized, &nonce).await).await;
    assert!(
        page.contains("v[\"background_size\"] = \"cover\";"),
        "{page}"
    );
    assert!(!page.contains("Mine &raquo;"), "{page}");
    for hidden in ["v[\"blogname\"]", "v[\"nav_menu_locations[nowhere]\"]"] {
        assert!(!page.contains(hidden), "{hidden}: {page}");
    }
    // Named among the controls and not among the settings judged.
    assert_eq!(page.matches("\"header_text\":true").count(), 1, "{page}");
}

/// A setting of a type of the theme's own is shown as its default, since
/// nothing here stores it.
#[tokio::test(flavor = "multi_thread")]
async fn a_setting_of_a_theme_s_own_type_is_shown_as_its_default() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let note = "INSERT INTO wp_options (option_name, option_value, autoload) \
        VALUES ('ext_note', 'typed', 'on');";
    let world = world_over(note, false).await;
    let admin = world.login("admin").await;
    let nonce = world.nonce(&admin, 1).await;
    let customized = r#"{"hyscribe_typed":"set"}"#;
    let page = page_of(world.preview(&admin, customized, &nonce).await).await;
    assert!(
        page.contains("v[\"hyscribe_typed\"] = \"typed\";"),
        "{page}"
    );
}

/// The posted values, taken with the nonce under either of its names, win
/// over the changeset's.
#[tokio::test(flavor = "multi_thread")]
async fn posted_values_win_over_the_changeset_s() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = world(&changeset_of(1)).await;
    let admin = world.login("admin").await;
    let nonce = world.nonce(&admin, 1).await;
    let uri = format!("/?page_id=2&customize_changeset_uuid={UUID}");
    let posted = encoded(br#"{"hyscribe_text":"hi"}"#);
    for name in ["nonce", "customize_preview_nonce"] {
        let body = format!("customized={posted}&{name}={nonce}");
        let page = page_of(world.ask(Method::POST, &uri, &admin, body).await).await;
        assert!(page.contains(&format!("{META}hi51020\">")), "{page}");
        assert!(!page.contains("mine51020"), "{page}");
        assert!(page.contains("\"_dirty\":[\"hyscribe_text\"]"), "{page}");
    }
}

/// A draft changeset [`UUID`] of `author` that sets the theme's text.
fn changeset_of(author: u32) -> String {
    let mine = r#"{"hyscribe-theme::hyscribe_text":{"value":"mine","type":"theme_mod"}}"#;
    format!(
        "INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, \
         post_excerpt, post_status, post_name, to_ping, pinged, post_modified, post_modified_gmt, \
         post_content_filtered, post_type) VALUES (9801, {author}, '2026-11-01 10:00:00', \
         '2026-11-01 10:00:00', '{mine}', '', '', 'draft', '{UUID}', '', '', \
         '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 'customize_changeset');"
    )
}

/// A preview whose changeset cannot be read answers the database error page,
/// never the stored page as if it were the preview.
#[tokio::test(flavor = "multi_thread")]
async fn a_changeset_that_cannot_be_read_is_an_error() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = world(&changeset_of(1)).await;
    let admin = world.login("admin").await;
    let uri = format!("/?page_id=2&customize_changeset_uuid={UUID}");
    for broken in [
        // The changeset is found, but not read whole, then not found out.
        "ALTER TABLE wp_posts MODIFY post_excerpt TEXT NULL; \
         UPDATE wp_posts SET post_excerpt = NULL WHERE ID = 9801",
        "ALTER TABLE wp_posts MODIFY post_status VARCHAR(20) NULL; \
         UPDATE wp_posts SET post_status = NULL WHERE ID = 9801",
    ] {
        hyscribe_testkit::writes::run_sql(&world.db, broken.into())
            .await
            .unwrap();
        let response = world.get(&uri, &admin).await;
        assert_eq!(response.status(), 500, "{broken}");
        let page = page_of(response).await;
        assert!(
            page.contains("Error establishing a database connection"),
            "{page}"
        );
        assert!(!page.contains(META), "{page}");
    }
}

/// Moves two tables of the database away as the page's footer runs.
struct FailingAfterFooter(Database);

impl hyscribe_model::hooks::Dispatch for FailingAfterFooter {
    fn attached(&self, hook: &str) -> bool {
        hook == "wp_footer"
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {
        let db = self.0.clone();
        let moved = std::thread::spawn(move || {
            let runtime = tokio::runtime::Runtime::new().unwrap();
            let away = "RENAME TABLE wp_users TO wp_users_away, \
                wp_term_taxonomy TO wp_term_taxonomy_away";
            runtime.block_on(hyscribe_testkit::writes::run_sql(&db, away.into()))
        });
        moved.join().unwrap().unwrap();
    }
}

/// A preview whose panels cannot be read is the database error page, not a
/// page without them.
#[tokio::test(flavor = "multi_thread")]
async fn a_preview_whose_panels_cannot_be_read_fails() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = block_world().await;
    let admin = world.login("admin").await;
    let uri = format!("/?page_id=2&customize_changeset_uuid={UUID}");
    let whole = world.get(&uri, &admin).await;
    assert_eq!(whole.status(), 200);
    assert!(page_of(whole).await.contains("_wpCustomizeSettings"));
    let failing: Arc<dyn hyscribe_model::hooks::Dispatch> =
        Arc::new(FailingAfterFooter(world.db.clone()));
    let asked = world.get(&uri, &admin);
    let failed = hyscribe_model::hooks::within(Some(failing), asked).await;
    let back = "RENAME TABLE wp_users_away TO wp_users, \
        wp_term_taxonomy_away TO wp_term_taxonomy";
    let back = hyscribe_testkit::writes::run_sql(&world.db, back.into()).await;
    back.unwrap();
    assert_eq!(failed.status(), 500);
    assert!(!page_of(failed).await.contains("_wpCustomizeSettings"));
}

/// Only the tags wp_site_icon() prints, in head order.
fn icon_tags(page: &str) -> String {
    let head = page.split_once("</head>").unwrap().0;
    let tags = head
        .split_inclusive('>')
        .filter_map(|part| part.rsplit_once('<'))
        .map(|(_, tag)| format!("<{tag}"))
        .filter(|line| {
            line.starts_with("<link rel=\"icon\"")
                || line.starts_with("<link rel=\"apple-touch-icon\"")
                || line.starts_with("<meta name=\"msapplication-TileImage\"")
        });
    tags.collect::<Vec<_>>().join("|")
}

/// general-template.php:3919 and functions.php:1782, also recorded by
/// reference/site-icon/golden.sh with the same attachments.
#[tokio::test(flavor = "multi_thread")]
async fn front_site_icons_match_php() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let content = include_str!("../../../../../../reference/site-icon/content.sql");
    let base = "http://127.0.0.1:8081";
    let file = format!("{base}/wp-content/uploads/2026/11/icon");
    let tags = format!(
        r#"<link rel="icon" href="{file}-32x32.png" sizes="32x32" />|<link rel="icon" href="{file}-192x192.png" sizes="192x192" />|<link rel="apple-touch-icon" href="{file}-180x180.png" />|<meta name="msapplication-TileImage" content="{file}-270x270.png" />"#
    );
    let mut recorded = String::new();
    for id in [951, 0, 9999] {
        let sql = format!("{content}
            INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('site_icon', '{id}', 'yes') ON DUPLICATE KEY UPDATE option_value = '{id}';
            UPDATE wp_options SET option_value = '/%postname%/' WHERE option_name = 'permalink_structure';");
        let world = block_world_over(&sql).await;
        let page = world.get("/", "").await;
        assert_eq!(page.status().as_u16(), 200);
        let icons = icon_tags(&page_of(page).await);
        assert_eq!(icons, if id == 951 { tags.as_str() } else { "" });
        recorded.push_str(&format!("block\t{id}\t{icons}\n"));
        let reply = world.get("/favicon.ico", "").await;
        let location = header_of(&reply, "location");
        let by = header_of(&reply, "x-redirect-by");
        let kind = header_of(&reply, "content-type");
        assert_eq!(reply.status().as_u16(), 302);
        assert_eq!((by, kind), ("WordPress", "text/html; charset=UTF-8"));
        let expected = if id == 951 {
            format!("{file}-32x32.png")
        } else {
            format!("{base}/wp-includes/images/w-logo-gray-white-bg.png")
        };
        assert_eq!(location, expected);
        recorded.push_str(&format!("favicon\t{id}\t302\t{location}\t{by}\t{kind}\n"));
        assert_eq!(page_of(reply).await, "");
    }
    let sql = format!("{content}
        INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('site_icon', '951', 'yes') ON DUPLICATE KEY UPDATE option_value = '951';
        INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_note', 'refresh', 'auto');");
    let world = world_over(&sql, true).await;
    let page = page_of(world.get("/", "").await).await;
    let icons = icon_tags(&page);
    assert_eq!(icons, tags);
    recorded.push_str(&format!("classic\t951\t{icons}\n"));
    let golden = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/golden/site-icon-front.tsv"
    );
    assert_eq!(recorded, std::fs::read_to_string(golden).unwrap());

    // A preview can replace or clear the stored icon without saving it.
    let admin = world.login("admin").await;
    let nonce = world.nonce(&admin, 1).await;
    let cleared = world.preview(&admin, r#"{"site_icon":0}"#, &nonce).await;
    let page = page_of(cleared).await;
    let fallback = r#"<link rel="icon" href="/favicon.ico" sizes="32x32" />"#;
    assert_eq!(icon_tags(&page), fallback);
    assert!(page.find(fallback).unwrap() < page.find("id=\"wp-custom-css\"").unwrap());
    let changed = world.preview(&admin, r#"{"site_icon":952}"#, &nonce).await;
    let icons = icon_tags(&page_of(changed).await);
    assert_eq!(
        icons
            .matches("/wp-content/uploads/2026/11/tiny.png")
            .count(),
        4
    );
    assert_eq!(world.stored("site_icon").await, ["951"]);
}
