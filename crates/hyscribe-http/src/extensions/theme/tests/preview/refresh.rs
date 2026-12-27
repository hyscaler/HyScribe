// SPDX-License-Identifier: AGPL-3.0-or-later

//! Selective refresh in the Customizer's preview, held to what PHP answers
//! the same requests: `reference/customize-refresh/golden.sh`.

use super::*;

/// The site of `reference/customize-refresh/golden.sh`, the test theme with
/// the features and partials of its `refresh.php`.
async fn refresh_world(extra: &str) -> World {
    let tags = include_str!("../../../../../../../reference/theme-tags/content.sql");
    let media = include_str!("../../../../../../../reference/customize-refresh/content.sql");
    let note = "INSERT INTO wp_options (option_name, option_value, autoload) \
        VALUES ('ext_note', 'refresh', 'auto');";
    world_over(&format!("{tags}{media}{note}{extra}"), true).await
}

pub(super) fn form(customized: &str, partials: Option<&str>, nonce: &str) -> String {
    let customized = encoded(customized.as_bytes());
    let partials = partials.map_or_else(String::new, |json| {
        format!("&partials={}", encoded(json.as_bytes()))
    });
    format!("customized={customized}&nonce={nonce}&wp_customize_render_partials=1{partials}")
}

/// The part of `page` from `start` to the end of its first `end`.
fn part(page: &str, start: &str, end: &str) -> String {
    let found = page.split_once(start);
    let kept = found.and_then(|(_, rest)| rest.split_once(end));
    kept.map_or_else(String::new, |(kept, _)| format!("{start}{kept}{end}"))
}

/// What the golden keeps of a page. The scripts are taken in the order
/// printed.
fn kept(page: &str) -> String {
    let ids = page.split("<script").skip(1).filter_map(|tag| {
        let (_, rest) = tag.split('>').next()?.split_once("id=\"")?;
        rest.split('"').next()
    });
    let ours = ["wp-custom-header", "customize-", "wp-util", "wp-a11y"];
    let ids: Vec<&str> = ids
        .filter(|id| ours.iter().any(|start| id.starts_with(start)))
        .collect();
    let flat = page.replace(['\n'], "~").replace('\t', " ");
    format!(
        "{}|{}|{}|{}",
        part(&flat, "<!--hs-->", "<!--/hs-->"),
        part(&flat, "var _wpCustomHeaderSettings = ", ";~"),
        part(&flat, "var _customizePartialRefreshExports = ", "</script>"),
        ids.join(" ")
    )
}

/// Each case answers as PHP recorded it, but for a request without a verified nonce,
/// which PHP renders with the stored values and which is refused here.
#[tokio::test(flavor = "multi_thread")]
async fn partials_are_answered_as_php_answers_them() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = refresh_world("").await;
    let mut cookies = std::collections::HashMap::new();
    for (role, login, user) in [
        ("administrator", "admin", 1),
        ("editor", "editor", 0),
        ("subscriber", "subscriber", 0),
    ] {
        let jar = world.login(login).await;
        let nonce = match user {
            0 => String::new(),
            user => world.nonce(&jar, user).await,
        };
        cookies.insert(role, (jar, nonce));
    }
    let cases = include_str!("../../../../../../../reference/customize-refresh/cases.list");
    let golden = include_str!("../../../../../tests/golden/customize-refresh.tsv");
    let mut golden = golden.lines();
    let mut wrong = Vec::new();
    for case in cases
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
    {
        let case: Vec<&str> = case.split('\t').collect();
        let seen: Vec<&str> = golden.next().unwrap().splitn(5, '\t').collect();
        assert_eq!(case[0], seen[0]);
        let (jar, preview) = cookies.get(case[1]).cloned().unwrap_or_default();
        let token = match case[5] {
            "valid" => preview,
            "save" => nonce_of(&world.site, &jar, 1, "save-customize_hyscribe-theme").await,
            "wrong" => "0000000000".to_string(),
            _ => String::new(),
        };
        let page = case[3] == "page";
        let body = match page {
            true => format!("customized={}&nonce={token}", encoded(case[4].as_bytes())),
            false => form(case[4], Some(case[3]).filter(|json| *json != "-"), &token),
        };
        let uri = format!("/?{}&customize_changeset_uuid={UUID}", case[2]);
        let response = world.ask(Method::POST, &uri, &jar, body).await;
        let status = response.status().as_u16().to_string();
        let kind = header_of(&response, "content-type").to_string();
        let store = header_of(&response, "cache-control").contains("no-store");
        assert!(
            response
                .extensions()
                .get::<crate::page_cache::Cacheable>()
                .is_none()
        );
        let body = page_of(response).await;
        let body = match (page, body.contains("wp-die-message")) {
            (true, _) => kept(&body),
            (false, true) => "die".to_string(),
            (false, false) => body,
        };
        let store = if store { "yes" } else { "no" };
        // PHP's run has a block theme, whose blocks render before the logo and
        // may take the page's one high priority, and which has no widgets.
        let loaded = |body: &str| match page {
            true => body
                .replace(" fetchpriority=\"high\"", "")
                .replace(" customize-preview-widgets-js", ""),
            false => body.to_string(),
        };
        let (body, expected) = (loaded(&body), loaded(seen[4]));
        let ours = [status.as_str(), &kind, store, &body];
        let mut expected = [seen[1], seen[2], seen[3], &expected];
        if matches!(case[5], "none" | "wrong") {
            expected[0] = "403";
            expected[3] = r#"{"success":false,"data":"expected_customize_preview"}"#;
        }
        if ours != expected {
            wrong.push(format!("{}\n  ours {ours:?}\n  php  {expected:?}", case[0]));
        }
    }
    assert_eq!(golden.next(), None);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let world_mods = world.stored("theme_mods_hyscribe-theme").await;
    assert!(
        world_mods
            .iter()
            .all(|mods| !mods.contains("hyscribe_text"))
    );
}

/// The answer to `partials` with the values `customized`, its status first.
async fn refreshed(
    world: &World,
    cookies: &str,
    (query, customized, partials): (&str, &str, &str),
) -> (u16, String) {
    let nonce = world.nonce(cookies, 1).await;
    let body = form(customized, Some(partials), &nonce);
    let response = world.ask(Method::POST, query, cookies, body).await;
    (response.status().as_u16(), page_of(response).await)
}

fn at(uuid: &str) -> String {
    format!("/?page_id=2&customize_changeset_uuid={uuid}")
}

/// Partials render over the user's own changeset, and never while another
/// author's is named.
#[tokio::test(flavor = "multi_thread")]
async fn partials_render_over_the_users_own_changeset_alone() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let other = "22222222-2222-4333-8444-555555555555";
    let mine = r#"{"hyscribe-theme::hyscribe_text":{"value":"mine","type":"theme_mod"}}"#;
    let posts = [
        post(9801, UUID, 1, mine, "draft"),
        post(9802, other, 701, mine, "draft"),
    ];
    let world = refresh_world(&posts.concat()).await;
    let admin = world.login("admin").await;
    let asked = |uuid| (at(uuid), "{}", r#"{"hyscribe_mod":[]}"#);
    let (query, customized, partials) = asked(UUID);
    let (status, body) = refreshed(&world, &admin, (&query, customized, partials)).await;
    assert_eq!(status, 200);
    assert!(body.contains("<p>mine51020|hyscribe_mod|null"), "{body}");
    let (query, customized, partials) = asked(other);
    let answer = refreshed(&world, &admin, (&query, customized, partials)).await;
    let refusal = r#"{"success":false,"data":"expected_customize_preview"}"#;
    assert_eq!(answer, (403, refusal.to_string()));
}

/// Once a request has rendered all it may, its other partials answer
/// `false`, for which the frame reloads the page.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_renders_a_bounded_output() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = refresh_world("").await;
    let admin = world.login("admin").await;
    let customized = format!(r#"{{"hyscribe_text":"{}"}}"#, "a".repeat(1_000_000));
    let partials = r#"{"hyscribe_mod":[1,2,3,4,5,6,7],"hyscribe_silent":[]}"#;
    let (status, body) = refreshed(&world, &admin, (&at(UUID), &customized, partials)).await;
    assert_eq!(status, 200);
    assert_eq!(body.matches("<!--filtered-->").count(), 5);
    assert!(body.contains(r#"-->",false,false],"hyscribe_silent":[false]}"#));
}

/// A request that rendered just as many bytes as it may renders its next
/// partial, and one byte more answers `false`.
#[tokio::test(flavor = "multi_thread")]
async fn the_last_byte_a_request_may_render_is_the_limit() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = refresh_world("").await;
    let admin = world.login("admin").await;
    let rendered = async |text: usize, contexts: &str| {
        let customized = format!(r#"{{"hyscribe_text":"{}"}}"#, "a".repeat(text));
        let partials = format!(r#"{{"hyscribe_mod":[{contexts}]}}"#);
        let (status, body) = refreshed(&world, &admin, (&at(UUID), &customized, &partials)).await;
        assert_eq!(status, 200);
        let answer = hyscribe_phpser::json_decode(body.as_bytes()).unwrap();
        let contents = answer
            .get_str("data")
            .and_then(|data| data.get_str("contents"));
        let ours = contents.and_then(|contents| contents.get_str("hyscribe_mod"));
        let ours = ours.and_then(Value::as_array).unwrap();
        let bytes = |html: &Value| html.as_bytes().map(<[u8]>::len);
        ours.iter().map(|(_, html)| bytes(html)).collect::<Vec<_>>()
    };
    let around = rendered(1, r#""a""#).await[0].unwrap() - 1;
    let quarter = 1 << 20;
    let full = rendered(quarter - around, r#""a","a","a","a","a""#).await;
    assert_eq!(full, [Some(quarter); 5]);
    let over = rendered(quarter - around, r#""a","a","a","ab","a""#).await;
    assert_eq!(over[3..], [Some(quarter + 1), None]);
}

/// A value the setting's callback makes null is invalid, and a header video
/// is measured by its file.
#[tokio::test(flavor = "multi_thread")]
async fn a_refresh_tells_what_each_value_s_validation_found() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let mut world = refresh_world("").await;
    let folder = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(folder.path().join("2026/11")).unwrap();
    let clip = std::fs::File::create(folder.path().join("2026/11/clip.mp4")).unwrap();
    clip.set_len(8 * 1024 * 1024 + 1).unwrap();
    let limits = hyscribe_config::ImageLimits::default();
    let uploads = crate::Uploads::new(folder.path().into(), 1 << 20, limits);
    let site = Arc::try_unwrap(world.site).ok().unwrap();
    world.site = Arc::new(site.with_uploads(uploads));
    let admin = world.login("admin").await;
    let customized =
        r#"{"header_video":980,"hyscribe_null":"x","blogname":null,"hyscribe_text":"a"}"#;
    let (_, body) = refreshed(&world, &admin, (&at(UUID), customized, "{}")).await;
    let null = r#""hyscribe_null":{"invalid_value":{"message":"Invalid value.","data":null}},"hyscribe_text":true}"#;
    assert!(body.contains(null), "{body}");
    let large = r#""setting_validities":{"header_video":{"size_too_large":{"message":"This video file is too large"#;
    assert!(body.contains(large), "{body}");
}

/// A database that fails while partials render is a failed page, not an answer.
#[tokio::test(flavor = "multi_thread")]
async fn a_refresh_the_database_fails_is_an_error() {
    use sqlx::Connection as _;
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = refresh_world("").await;
    let admin = world.login("admin").await;
    let nonce = world.nonce(&admin, 1).await;
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&world.db.host)
        .port(world.db.port)
        .database(&world.db.name)
        .username(&world.db.user)
        .password(world.db.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let drop = sqlx::raw_sql("DROP TABLE wp_postmeta");
    drop.execute(&mut conn).await.unwrap();
    let uri = format!("/?page_id=99999&customize_changeset_uuid={UUID}");
    let customized = r#"{"custom_logo":961}"#;
    let body = form(customized, Some(r#"{"custom_logo":[]}"#), &nonce);
    let response = world.ask(Method::POST, &uri, &admin, body).await;
    assert_eq!(response.status(), 500);
    let store = header_of(&response, "cache-control").contains("no-store");
    assert!(store);
    let page = page_of(response).await;
    assert!(page.contains("Error establishing a database connection"));
}

/// A block theme has no partials of core's: those asked for are none, with
/// an extension active and without one.
#[tokio::test(flavor = "multi_thread")]
async fn a_block_theme_has_no_partials_of_its_own() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let plugin = "UPDATE wp_options SET \
        option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' \
        WHERE option_name = 'active_plugins';";
    for sql in ["", plugin] {
        let mut world = block_world_over(sql).await;
        if !sql.is_empty() {
            let plugins = world._dir.path().join("plugins");
            crate::extensions::tests::install_wide(&plugins);
            let themes = world._dir.path().join("themes");
            let site = Arc::try_unwrap(world.site).ok().unwrap();
            world.site = Arc::new(site.with_extensions(&plugins, &themes));
        }
        let admin = world.login("admin").await;
        let action = "preview-customize_twentytwentyfive";
        let nonce = nonce_of(&world.site, &admin, 1, action).await;
        let partials = r#"{"custom_logo":[],"custom_header":[],"nope":[]}"#;
        let form = form(r#"{"blogname":"B"}"#, Some(partials), &nonce);
        let query = at(UUID);
        let response = world.ask(Method::POST, &query, &admin, form).await;
        let body = page_of(response).await;
        let answer = r#"{"success":true,"data":{"contents":{"custom_logo":null,"custom_header":null,"nope":null},"errors":[],"setting_validities":{"blogname":true}"#;
        assert!(body.starts_with(answer), "{body}");
        let page = page_of(world.get(&query, &admin).await).await;
        assert!(page.contains(r#"_customizePartialRefreshExports = {"partials":[],"#));
        for script in [
            "customize-preview",
            "customize-selective-refresh",
            "wp-util",
        ] {
            let tag = format!("id=\"{script}-js\"");
            assert_eq!(page.matches(&tag).count(), 1, "{script}");
        }
    }
}

/// A theme's partial of the id of one of core's stands in its place, and a
/// callback that does not answer renders `false`.
#[tokio::test(flavor = "multi_thread")]
async fn a_theme_s_partial_replaces_core_s() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let own = "UPDATE wp_options SET option_value = 'refresh-own' WHERE option_name = 'ext_note';";
    let world = refresh_world(own).await;
    let admin = world.login("admin").await;
    let asked = (&*at(UUID), "{}", r#"{"custom_logo":[]}"#);
    let (status, body) = refreshed(&world, &admin, asked).await;
    assert_eq!(status, 200);
    assert!(
        body.contains(r#"{"contents":{"custom_logo":[false]}"#),
        "{body}"
    );
    let page = page_of(world.get(&at(UUID), &admin).await).await;
    let first = r#"{"partials":{"custom_logo":{"settings":["custom_logo"],"primarySetting":"custom_logo","selector":null,"#;
    assert!(page.contains(first), "{page}");
}

/// A stored header video shows with its script and settings on the site
/// itself, where the video is active and there is one.
#[tokio::test(flavor = "multi_thread")]
async fn a_stored_header_video_shows_with_its_script() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let mods = "INSERT INTO wp_options (option_name, option_value, autoload) VALUES \
        ('theme_mods_hyscribe-theme', 'a:1:{s:21:\"external_header_video\";s:20:\"https://youtu.be/abc\";}', 'auto');";
    let world = refresh_world(mods).await;
    let bare = refresh_page(&world, "/?x=1").await;
    assert!(bare.contains(
        "<!--hs--><div id=\"wp-custom-header\" class=\"wp-custom-header\"></div><!--/hs-->"
    ));
    assert!(bare.contains("var _wpCustomHeaderSettings = {\"mimeType\":\"video/x-youtube\","));
    assert_eq!(bare.matches("id=\"wp-custom-header-js\"").count(), 1);
    let inactive = refresh_page(&world, "/?page_id=2").await;
    assert!(inactive.contains("<!--hs--><!--/hs-->"));
    assert!(!inactive.contains("wp-custom-header"));
    let world = refresh_world("").await;
    let without = refresh_page(&world, "/?x=1").await;
    assert!(without.contains("<!--hs--><!--/hs-->"));
    assert!(!without.contains("wp-custom-header"));
}

async fn refresh_page(world: &World, uri: &str) -> String {
    page_of(world.get(uri, "").await).await
}
