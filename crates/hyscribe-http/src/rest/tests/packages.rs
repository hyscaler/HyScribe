// SPDX-License-Identifier: AGPL-3.0-or-later

//! What the block editor asks the REST API for under a classic theme served
//! as a package, against PHP's answers to `reference/rest/package.list` with
//! the same theme active (`reference/package-themes/golden.sh`).

use hyscribe_ext::ThemeCall;
use hyscribe_phpser::{json_decode, json_encode};
use hyscribe_testkit::{rest_cases, rest_headers};
use sha2::{Digest, Sha256};

use super::golden::serve_case;
use super::writes::{fresh_with, saves, saves_conn};
use super::*;
use crate::admin::tests::cookies_of;

/// A fixture's file, by its theme and its path there.
macro_rules! fixture {
    ($theme:literal, $path:literal) => {
        (
            $theme,
            $path,
            include_bytes!(concat!(
                "../../../../../reference/package-themes/themes/",
                $theme,
                "/",
                $path
            )),
        )
    };
}

/// The fixtures' files a package serves from `public/`.
const FILES: [(&str, &str, &[u8]); 10] = [
    fixture!("hs-plain", "style.css"),
    fixture!("hs-plain", "screenshot.png"),
    fixture!("hs-plain", "editor.css"),
    fixture!("hs-json", "style.css"),
    fixture!("hs-json", "theme.json"),
    fixture!("hs-json", "styles/dark.json"),
    fixture!("hs-json", "styles/plain.json"),
    fixture!("hs-json-child", "style.css"),
    fixture!("hs-json-child", "styles/dark.json"),
    ("twentytwentyone", "screenshot.png", b""),
];

/// `$_wp_theme_features` of Twenty Twenty-One and its `style.css`, as
/// `reference/package-themes/supports.php` records them.
const TWENTY_ONE: &str = include_str!("../../../tests/golden/package-supports.tsv");

/// The recorded value of `name` in [`TWENTY_ONE`].
fn recorded(name: &str) -> Value {
    let row = TWENTY_ONE.lines().find_map(|line| {
        let (known, value) = line.split_once('\t')?;
        (known == name).then_some(value)
    });
    let bytes = hyscribe_testkit::unhex(row.unwrap());
    hyscribe_phpser::unserialize(&bytes).unwrap()
}

/// The calls the setup of the fixture `theme` makes.
fn setup(theme: &str) -> Vec<ThemeCall> {
    let supports = |json: &[u8]| -> Vec<ThemeCall> {
        let calls = json_decode(json).unwrap();
        let calls = calls.as_array().unwrap().iter().map(|(_, call)| {
            let mut args = call.as_array().unwrap().iter().map(|(_, arg)| arg.clone());
            let feature = args.next().unwrap().to_php_string();
            ThemeCall::AddSupport(String::from_utf8(feature).unwrap(), args.collect())
        });
        calls.collect()
    };
    let menus = |list: &[(&str, &str)]| {
        let list = list
            .iter()
            .map(|(name, label)| (name.to_string(), label.to_string()));
        ThemeCall::NavMenus(list.collect())
    };
    let json =
        include_bytes!("../../../../../reference/package-themes/themes/hs-json/supports.json");
    match theme {
        "hs-plain" => {
            let own = include_bytes!(
                "../../../../../reference/package-themes/themes/hs-plain/supports.json"
            );
            let mut calls = supports(own);
            calls.push(ThemeCall::EditorStyle(vec!["editor.css".into()]));
            calls.push(menus(&[("primary", "Primary")]));
            calls
        }
        // A child theme's functions run before its parent's.
        "hs-json-child" => {
            let mut calls = vec![ThemeCall::AddSupport("align-wide".into(), Vec::new())];
            calls.extend(supports(json));
            calls
        }
        "hs-json" => supports(json),
        _ => {
            let rows = TWENTY_ONE
                .lines()
                .map(|line| line.split_once('\t').unwrap().0);
            let added = rows.filter(|name| *name != "style.css");
            let calls = added.map(|name| {
                let args = recorded(name);
                let args = args.as_array().unwrap_or_default().iter();
                ThemeCall::AddSupport(name.into(), args.map(|(_, arg)| arg.clone()).collect())
            });
            let mut calls: Vec<ThemeCall> = calls.collect();
            calls.push(menus(&[
                ("primary", "Primary menu"),
                ("footer", "Secondary menu"),
            ]));
            calls
        }
    }
}

/// The fixtures installed as packages in `dir`, each the test theme's
/// component under its own manifest.
pub(crate) fn install(dir: &std::path::Path) {
    let manifest = include_str!("../../../../hyscribe-ext/guest/theme/hyscribe.ext.toml");
    let component = crate::extensions::tests::guest::theme();
    let style = recorded("style.css").to_php_string();
    let own = ("twentytwentyone", "style.css", style.as_slice());
    for (theme, path, bytes) in FILES.into_iter().chain([own]) {
        let folder = dir.join("themes").join(theme);
        let at = folder.join("public").join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, bytes).unwrap();
        let named = manifest.replace("id = \"hyscribe-theme\"", &format!("id = \"{theme}\""));
        std::fs::write(folder.join(hyscribe_ext::manifest::FILE), named).unwrap();
        std::fs::write(folder.join(hyscribe_ext::hyx::COMPONENT), component).unwrap();
    }
    std::fs::create_dir_all(dir.join("plugins")).unwrap();
}

/// The parent of the fixture `theme`, itself without one.
fn parent(theme: &str) -> &str {
    if theme == "hs-json-child" {
        "hs-json"
    } else {
        theme
    }
}

/// `wordpress_saves` as the oracle recorded over it with `theme` active and
/// `state` added, and the site with the packages installed.
async fn installed(dir: &std::path::Path, theme: &str, state: &str) -> Site {
    install(dir);
    let (plugins, themes) = (dir.join("plugins"), dir.join("themes"));
    let found = hyscribe_ext::installed::theme(&themes, theme, parent(theme));
    hyscribe_ext::installed::approve(&found.unwrap()).unwrap();
    let active = format!(
        "UPDATE wp_options SET option_value = '{theme}' WHERE option_name = 'stylesheet';\n\
         UPDATE wp_options SET option_value = '{}' WHERE option_name = 'template';\n{state}",
        parent(theme)
    );
    fresh_with(&active).await;
    let db = hyscribe_db::Db::connect(&saves()).await.unwrap();
    let home = Some("http://127.0.0.1:8081".to_string());
    let site = Site::load(db, home.clone(), home).await.unwrap();
    site.with_extensions(&plugins, &themes)
}

/// The site of [`installed`] in a request, with the fixture's own setup run.
async fn serving(dir: &std::path::Path, theme: &str, state: &str) -> Site {
    let site = installed(dir, theme, state).await;
    let running = crate::extensions::request(&site, false).unwrap();
    // The fixture's own setup in place of the test theme's.
    let undone = ThemeCall::RemoveSupport("automatic-feed-links".into());
    for call in std::iter::once(undone).chain(setup(theme)) {
        running.theme.answer(&call).unwrap();
    }
    let mut site = Site {
        running: Some(running),
        ..site
    };
    site.build_rewriter();
    site
}

/// `body`, a list of themes, without Twenty Twenty-Two, embedded here and
/// not among the oracle's themes.
fn without_twenty_two(body: &[u8]) -> (Vec<u8>, usize) {
    let mut listed: Vec<Value> = json_decode(body)
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|(_, theme)| theme.clone())
        .collect();
    listed.retain(|theme| {
        let slug = theme.get_str("stylesheet").and_then(Value::as_bytes);
        slug != Some(b"twentytwentytwo")
    });
    let count = listed.len();
    let listed = Value::Array((0..).map(Key::Int).zip(listed).collect());
    (json_encode(&listed).unwrap(), count)
}

/// Every case of `golden` with `theme` active, but those `left` names.
async fn replay(theme: &'static str, golden: &'static str, state: &str, left: &'static [&str]) {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let site = serving(dir.path(), theme, state).await;
    let handle = Handle::current();
    let differ = tokio::task::spawn_blocking(move || {
        let cases = rest_cases(golden);
        assert_eq!(cases.len(), 6 * 48);
        let mut differ = Vec::new();
        for case in &cases {
            if left.iter().any(|left| case.target.contains(left)) {
                continue;
            }
            let mut served = serve_case(&site, &handle, case);
            let target = &case.target;
            let lists = target.contains("/wp/v2/themes&") && served.status == 200;
            if lists && !target.contains("status=active") {
                let (body, count) = without_twenty_two(&served.body);
                served.body = body;
                for (name, value) in &mut served.headers {
                    if name.eq_ignore_ascii_case("X-WP-Total") {
                        *value = count.to_string();
                    }
                }
            }
            if case.flag("hash") {
                let digest = Sha256::digest(&served.body);
                let hex = digest.iter().map(|byte| format!("{byte:02x}"));
                served.body = hex.collect::<String>().into_bytes();
            }
            let mut php = case.headers.clone();
            php.sort();
            let what = format!("{theme}: {} {} {target}", case.who, case.method);
            if served.status != case.status {
                differ.push(format!("{what}: {} for {}", served.status, case.status));
            } else if rest_headers(&served.headers) != php {
                differ.push(format!("{what}: {:?} for {php:?}", served.headers));
            } else if served.body != case.body {
                let text = String::from_utf8_lossy;
                differ.push(difference(&what, &text(&served.body), &text(&case.body)));
            }
        }
        differ
    });
    let differ = differ.await.unwrap();
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}

/// `what`, with where `ours` first differs from `php`.
fn difference(what: &str, ours: &str, php: &str) -> String {
    let at = ours.bytes().zip(php.bytes()).take_while(|(a, b)| a == b);
    let from = at.count().saturating_sub(60);
    let part = |text: &str| text.chars().skip(from).take(200).collect::<String>();
    format!("{what}\n  ours: {}\n  php:  {}", part(ours), part(php))
}

/// A classic theme without a `theme.json`.
#[tokio::test(flavor = "multi_thread")]
async fn a_plain_package_answers_as_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/package-hs-plain.tsv");
    let state = include_str!("../../../../../reference/rest/package-hs-plain.sql");
    replay("hs-plain", golden, state, &[]).await;
}

/// One with a `theme.json` and style variations.
#[tokio::test(flavor = "multi_thread")]
async fn a_package_with_a_theme_json_answers_as_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/package-hs-json.tsv");
    let state = include_str!("../../../../../reference/rest/package-hs-json.sql");
    replay("hs-json", golden, state, &[]).await;
}

/// A child of it, with a variation of its own.
#[tokio::test(flavor = "multi_thread")]
async fn a_child_package_answers_as_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/package-hs-json-child.tsv");
    let state = include_str!("../../../../../reference/rest/package-hs-json-child.sql");
    replay("hs-json-child", golden, state, &[]).await;
}

/// Twenty Twenty-One, but the patterns, their categories and the block
/// styles it registers in PHP, which a package has no call for, and the post
/// and page whose classes and excerpts its own filters change.
#[tokio::test(flavor = "multi_thread")]
async fn twenty_twenty_one_answers_as_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/package-twentytwentyone.tsv");
    let state = include_str!("../../../../../reference/rest/package-twentytwentyone.sql");
    let left = &[
        "/block-patterns/",
        "/block-types",
        "/posts/1&context=edit",
        "/pages/2&context=edit",
    ];
    replay("twentytwentyone", golden, state, left).await;
}

/// A template file is a page template once it names itself one, for pages
/// unless it says otherwise.
#[test]
fn a_template_file_is_for_pages_unless_it_says_otherwise() {
    let template = |name: Option<&str>, types: &[&str]| {
        crate::page_template(&hyscribe_ext::TemplateFile {
            file: "wide.php".into(),
            name: name.map(Into::into),
            post_types: types.iter().map(|name| name.to_string()).collect(),
        })
    };
    let wide = |types: &[&str]| {
        let types = types.iter().map(|name| name.to_string()).collect();
        Some(("wide.php".to_string(), "Wide".to_string(), types))
    };
    assert_eq!(template(None, &["post"]), None);
    assert_eq!(template(Some("Wide"), &[]), wide(&["page"]));
    assert_eq!(
        template(Some("Wide"), &["post", "own"]),
        wide(&["post", "own"])
    );
}

/// A theme's post formats are the known ones of its first `post-formats`
/// argument: none without that support or without an argument.
#[test]
fn a_theme_s_post_formats_are_the_known_ones_it_lists() {
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let feature = |args: Vec<(Key, Value)>| vec![("post-formats".to_string(), Value::Array(args))];
    let listed = Value::Array(vec![
        (Key::Int(0), text("aside")),
        (Key::Int(1), text("own")),
        (Key::Int(2), text("link")),
    ]);
    let features = feature(vec![(Key::Int(0), listed)]);
    assert_eq!(crate::supported_formats(&features), ["aside", "link"]);
    assert!(crate::supported_formats(&feature(Vec::new())).is_empty());
    assert!(crate::supported_formats(&[]).is_empty());
}

/// The style variations are the JSON files of `styles` and its folders, by
/// their path in the themes folder; a link is not followed, and no more
/// than 200 files are read.
#[cfg(unix)]
#[test]
fn a_package_s_variation_files_are_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let styles = dir.path().join("kite/public/styles");
    std::fs::create_dir_all(styles.join("blocks/deep")).unwrap();
    let outside = dir.path().join("secret.json");
    std::fs::write(&outside, "{}").unwrap();
    std::fs::write(styles.join("a.json"), "{\"a\":1}").unwrap();
    std::fs::write(styles.join("a.css"), "").unwrap();
    std::fs::write(styles.join("blocks/deep/b.json"), "{}").unwrap();
    std::os::unix::fs::symlink(&outside, styles.join("link.json")).unwrap();
    std::os::unix::fs::symlink(dir.path(), styles.join("up")).unwrap();
    let unreadable = <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(b"\xff.json");
    std::fs::write(styles.join(unreadable), "{}").unwrap();
    let mut found = crate::variation_files(dir.path(), "kite");
    found.sort();
    let named = |path: &str, json: &str| (path.to_string(), json.as_bytes().to_vec());
    assert_eq!(
        found,
        [
            named("kite/styles/a.json", "{\"a\":1}"),
            named("kite/styles/blocks/deep/b.json", "{}"),
        ]
    );
    // One over the size is cut short, which no JSON survives.
    let big = format!("\"{}\"", "x".repeat(1 << 20));
    std::fs::write(styles.join("a.json"), big).unwrap();
    let found = crate::variation_files(dir.path(), "kite");
    let cut = found.iter().find(|(path, _)| path.ends_with("a.json"));
    assert_eq!(cut.unwrap().1.len(), (1 << 20) + 1);
    for n in 0..200 {
        std::fs::write(styles.join(format!("n{n}.json")), "{}").unwrap();
    }
    assert_eq!(crate::variation_files(dir.path(), "kite").len(), 200);
    assert_eq!(crate::variation_files(dir.path(), "none"), []);
}

/// The status and body of a request to the site as it runs, each request
/// starting the active theme.
async fn asked(site: &Arc<Site>, uri: &str, cookies: &str, json: Option<&str>) -> (u16, String) {
    let method = if json.is_some() { "POST" } else { "GET" };
    let request = axum::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("Host", "127.0.0.1:8081")
        .header("Cookie", cookies)
        .header("Content-Type", "application/json");
    let body = Body::from(json.unwrap_or_default().to_string());
    let request = request.body(body).unwrap();
    let response = crate::live(Arc::clone(site)).oneshot(request).await;
    let response = response.unwrap();
    let status = response.status().as_u16();
    (status, crate::admin::tests::page_of(response).await)
}

/// `site` with its sessions in `dir`, writing to `wordpress_saves`.
async fn writing(dir: &std::path::Path, site: Site) -> Arc<Site> {
    let writer = hyscribe_db::Writer::open(&saves(), hyscribe_config::Mode::Primary).await;
    let site = crate::admin::tests::salted(site)
        .with_sessions(hyscribe_auth::sessions::Sessions::new(dir))
        .with_writer(writer.unwrap());
    Arc::new(site)
}

/// The editor's screens for a post of the author's and for a page, and the
/// route they preload.
const SCREENS: [&str; 4] = [
    "/hs-admin/post-new",
    "/hs-admin/post?post=951&action=edit",
    "/hs-admin/post-new?post_type=page",
    "/?rest_route=/wp/v2/themes&context=edit&status=active",
];

/// A post of the author's, 951.
const AUTHOR_S: &str = "INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, \
    post_content, post_title, post_excerpt, post_status, post_name, to_ping, pinged, \
    post_modified, post_modified_gmt, post_content_filtered, guid, post_type) VALUES \
    (951, 702, '2026-11-02 10:00:00', '2026-11-02 10:00:00', 'x', 'Own', '', 'publish', 'own', \
    '', '', '2026-11-02 10:00:00', '2026-11-02 10:00:00', '', '', 'post');\n";

/// The statuses of [`SCREENS`] for the user `login`, the last one's lock of
/// the post gone.
async fn statuses(site: &Arc<Site>, login: &str) -> [u16; 4] {
    let unlock = "DELETE FROM wp_postmeta WHERE post_id = 951 AND meta_key = '_edit_lock'";
    let unlocked = sqlx::query(unlock).execute(&mut saves_conn().await).await;
    unlocked.unwrap();
    let cookies = cookies_of(site, "/hs-login", login).await;
    let mut found = [0; 4];
    let mut nonce = String::new();
    for (status, uri) in found.iter_mut().zip(SCREENS) {
        let uri = match uri.starts_with("/?") {
            true => format!("{uri}&_wpnonce={nonce}"),
            false => uri.to_string(),
        };
        let (answered, page) = asked(site, &uri, &cookies, None).await;
        let made = page.split_once("createNonceMiddleware( \"");
        if let Some((_, made)) = made {
            nonce = made.split('"').next().unwrap().to_string();
        }
        *status = answered;
    }
    found
}

/// A theme without a `theme.json` and no plugins: the editor opens for each
/// role that may write, a new page only for one that may make pages.
#[tokio::test(flavor = "multi_thread")]
async fn the_block_editor_opens_for_each_role() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let site = installed(dir.path(), "hs-plain", AUTHOR_S).await;
    let site = writing(dir.path(), site).await;
    assert_eq!(statuses(&site, "admin").await, [200; 4]);
    assert_eq!(statuses(&site, "editor").await, [200; 4]);
    assert_eq!(statuses(&site, "author").await, [200, 200, 403, 200]);
}

/// A package whose parent is an embedded theme does not run, so its site is
/// one whose theme is missing, whose editor opens with the default theme's.
#[tokio::test(flavor = "multi_thread")]
async fn a_package_child_of_an_embedded_theme_is_a_missing_theme() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    install(dir.path());
    let themes = dir.path().join("themes");
    let kid = themes.join("kid");
    std::fs::create_dir_all(kid.join("public")).unwrap();
    let style = "/*\nTheme Name: Kid\nTemplate: twentytwentyfive\n*/";
    std::fs::write(kid.join("public/style.css"), style).unwrap();
    let manifest = std::fs::read_to_string(themes.join("hs-plain/hyscribe.ext.toml")).unwrap();
    let manifest = manifest.replace("\"hs-plain\"", "\"kid\"");
    std::fs::write(kid.join(hyscribe_ext::manifest::FILE), manifest).unwrap();
    let component = hyscribe_ext::hyx::COMPONENT;
    std::fs::copy(themes.join("hs-plain").join(component), kid.join(component)).unwrap();
    assert!(hyscribe_ext::installed::theme(&themes, "kid", "twentytwentyfive").is_none());
    for slug in ["kid", "gone"] {
        fresh_with(&format!(
            "UPDATE wp_options SET option_value = '{slug}' WHERE option_name = 'stylesheet';\n{AUTHOR_S}"
        ))
        .await;
        let db = hyscribe_db::Db::connect(&saves()).await.unwrap();
        let home = Some("http://127.0.0.1:8081".to_string());
        let site = Site::load(db, home.clone(), home).await.unwrap();
        let site = site.with_extensions(&dir.path().join("plugins"), &themes);
        let site = writing(dir.path(), site).await;
        assert_eq!(statuses(&site, "admin").await, [200; 4], "{slug}");
    }
}

/// Over HTTP with each package active: both screens of the block editor and
/// the route they preload, a post saved with a page template of the theme,
/// and a page autosaved and previewed. The site editor is not served and
/// writes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn the_block_editor_opens_and_saves_under_a_package() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    for theme in ["hs-plain", "hs-json", "hs-json-child"] {
        let dir = tempfile::tempdir().unwrap();
        let site = writing(dir.path(), installed(dir.path(), theme, "").await).await;
        let cookies = cookies_of(&site, "/hs-login", "admin").await;
        let posts =
            format!("SELECT COUNT(*) FROM wp_posts WHERE post_name = 'wp-global-styles-{theme}'");
        let styles = async || {
            let query = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(posts.clone()));
            query.fetch_one(&mut saves_conn().await).await.unwrap()
        };
        let (status, _) = asked(&site, "/hs-admin/site-editor?p=/pattern", &cookies, None).await;
        assert_eq!((status, styles().await), (501, 0), "{theme}");
        let mut nonce = String::new();
        for uri in ["/hs-admin/post-new", "/hs-admin/post?post=1&action=edit"] {
            let (status, page) = asked(&site, uri, &cookies, None).await;
            assert_eq!(status, 200, "{theme} {uri}");
            let active = page
                .split_once("/wp/v2/themes?context=edit&status=active\":{")
                .unwrap();
            let named = format!("{{\"body\":[{{\"stylesheet\":\"{theme}\"");
            assert!(
                format!("{{{}", active.1).starts_with(&named),
                "{theme} {uri}"
            );
            assert!(page.contains("\"is_block_theme\":false"), "{theme} {uri}");
            let made = page.split_once("createNonceMiddleware( \"").unwrap().1;
            nonce = made.split('"').next().unwrap().to_string();
            assert_eq!(styles().await, 1, "{theme} {uri}");
        }
        let route = "/?rest_route=/wp/v2/themes&context=edit&status=active";
        let (status, body) =
            asked(&site, &format!("{route}&_wpnonce={nonce}"), &cookies, None).await;
        assert_eq!(status, 200, "{theme}");
        assert!(
            body.starts_with(&format!("[{{\"stylesheet\":\"{theme}\"")),
            "{body}"
        );
        for (route, json) in [
            (
                "posts/1",
                r#"{"title":"Saved","template":"page-wide.php","content":"<p>Text</p>"}"#,
            ),
            (
                "pages/2/autosaves",
                r#"{"title":"Kept","content":"<p>Text</p>"}"#,
            ),
        ] {
            let uri = format!("/?rest_route=/wp/v2/{route}&_wpnonce={nonce}");
            let (status, said) = asked(&site, &uri, &cookies, Some(json)).await;
            assert_eq!(status, 200, "{theme} {route}: {said}");
        }
        let chosen = "SELECT meta_value FROM wp_postmeta \
            WHERE post_id = 1 AND meta_key = '_wp_page_template'";
        let chosen = sqlx::query_scalar::<_, String>(chosen);
        let chosen = chosen.fetch_one(&mut saves_conn().await).await;
        assert_eq!(chosen.unwrap(), "page-wide.php", "{theme}");
        let nonce = crate::admin::tests::session_nonce(&site, &cookies, "post_preview_2").await;
        let uri = format!("/?page_id=2&preview=true&preview_id=2&preview_nonce={nonce}");
        let (status, page) = asked(&site, &uri, &cookies, None).await;
        assert_eq!(status, 200, "{theme}: {page}");
        assert!(page.contains("Kept Comments Feed"), "{theme}: {page}");
    }
}
