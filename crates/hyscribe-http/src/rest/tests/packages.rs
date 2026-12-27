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
const FILES: [(&str, &str, &[u8]); 11] = [
    fixture!("hs-widgets", "style.css"),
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
        "hs-widgets" => {
            let own = include_bytes!(
                "../../../../../reference/package-themes/themes/hs-widgets/sidebars.json"
            );
            let own = json_decode(own).unwrap();
            let sidebars = own.as_array().unwrap().iter();
            let sidebars = sidebars.map(|(_, sidebar)| ThemeCall::Sidebar(sidebar.clone()));
            sidebars.collect()
        }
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

/// `body`, a list of themes, without those the oracle did not have: Twenty
/// Twenty-Two, embedded here, and the fixture of the widgets' cases.
fn as_listed(body: &[u8]) -> (Vec<u8>, usize) {
    let mut listed: Vec<Value> = json_decode(body)
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|(_, theme)| theme.clone())
        .collect();
    listed.retain(|theme| {
        let slug = theme.get_str("stylesheet").and_then(Value::as_bytes);
        slug != Some(b"twentytwentytwo") && slug != Some(b"hs-widgets")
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
                let (body, count) = as_listed(&served.body);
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

/// The options the widgets' writes change, as `reference/rest/block-widgets.php`
/// reports them.
async fn stored_widgets() -> Value {
    let query = "SELECT option_name, option_value FROM wp_options WHERE option_name IN \
        ('sidebars_widgets', 'widget_block', 'widget_text', 'widget_search', 'widget_nav_menu') \
        ORDER BY option_name";
    let query = sqlx::query_as::<_, (String, Vec<u8>)>(query);
    let rows = query.fetch_all(&mut saves_conn().await).await.unwrap();
    let list = |values: Vec<Value>| Value::Array((0..).map(Key::Int).zip(values).collect());
    let row = |(name, value): (String, Vec<u8>)| {
        list(vec![Value::String(name.into_bytes()), Value::String(value)])
    };
    list(rows.into_iter().map(row).collect())
}

/// The sidebars and widgets of a package theme read and written as each role,
/// with what each write leaves stored (`reference/rest/block-widgets.list`).
#[tokio::test(flavor = "multi_thread")]
async fn the_widgets_are_read_and_written_as_php() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let golden =
        include_str!("../../../../hyscribe-rest/tests/golden/block-widgets-hs-widgets.tsv");
    let state = include_str!("../../../../../reference/rest/block-widgets.sql");
    let packages = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let site_of = async || {
        let site = serving(packages.path(), "hs-widgets", state).await;
        let writer = hyscribe_db::Writer::open(&saves(), hyscribe_config::Mode::Primary).await;
        let site = Arc::into_inner(on(Arc::new(site), false, dir.path())).unwrap();
        let salts = ["AUTH_KEY", "AUTH_SALT", "LOGGED_IN_KEY", "LOGGED_IN_SALT"];
        let salts = salts.into_iter().chain(["NONCE_KEY", "NONCE_SALT"]);
        let salts = salts.map(|name| {
            let value = match name {
                "AUTH_KEY" => "test-",
                "AUTH_SALT" => "salt",
                other => other,
            };
            (name, Secret::new(value))
        });
        let site = Arc::new(
            site.with_salts(salts.collect())
                .with_writer(writer.unwrap()),
        );
        // The oracle sent every read once before it kept the state.
        let read = axum::http::Request::builder()
            .uri("/?rest_route=/wp/v2/sidebars")
            .header(header::HOST, "127.0.0.1:8081");
        assert_eq!(send(&site, read, "").await.status(), 200);
        site
    };
    let mut site = site_of().await;
    let mut logins = Vec::new();
    for (who, login, id) in [
        ("administrator", "admin", 1),
        ("editor", "editor", 701),
        ("author", "author", 702),
        ("contributor", "contributor", 703),
        ("subscriber", "subscriber", 704),
    ] {
        let (cookie, nonce) = log_in_as(&site, login, id).await;
        let masks = sent_nonces(&site, id, &cookie, &nonce).await;
        logins.push((who, cookie, nonce, masks));
    }
    let cases = rest_cases(golden);
    let mut differ = Vec::new();
    for case in &cases {
        let sent = String::from_utf8(case.sent.clone()).unwrap();
        let mut request = axum::http::Request::builder()
            .method(case.method.as_str())
            .uri(case.target.as_str())
            .header(header::HOST, "127.0.0.1:8081");
        let login = logins.iter().find(|(who, ..)| *who == case.who);
        let mut masks = &Vec::new();
        if let Some((_, cookie, nonce, own)) = login {
            request = request
                .header(header::COOKIE, cookie)
                .header("x-wp-nonce", nonce);
            masks = own;
        }
        if case.flag("json") {
            request = request.header(header::CONTENT_TYPE, "application/json");
        }
        let response = send(&site, request, &sent).await;
        let what = format!("{} {} {} {sent}", case.who, case.method, case.target);
        let (status, headers) = (response.status(), kept(response.headers(), masks));
        let ours = unnonced(&body(response).await, masks);
        let mut php = case.headers.clone();
        php.sort();
        let at = php
            .iter()
            .position(|line| line.starts_with("x-wp-stored: "));
        let left = at.map(|at| php.remove(at));
        if status.as_u16() != case.status {
            differ.push(format!("{what}: {status} for {}: {ours}", case.status));
        } else if headers != php {
            differ.push(format!("{what}: {headers:?} for {php:?}"));
        }
        let made = case.target.contains("/batch/") && case.who == "administrator";
        let mut text = String::from_utf8_lossy(&case.body)
            .replace("/wp-admin\\/nav-menus.php", "/hs-admin\\/nav-menus");
        // The oracle's own header, first in each answer of a batch or alone.
        while let Some((before, rest)) = text.split_once("{\"X-WP-Stored\":\"") {
            let (_, after) = rest.split_once('"').unwrap();
            text = match after.strip_prefix(',') {
                Some(after) => format!("{before}{{{after}"),
                None => format!("{before}[]{}", after.strip_prefix('}').unwrap()),
            };
        }
        if ours != text {
            differ.push(difference(&what, &ours, &text));
        }
        if let Some(left) = left {
            let left = left.strip_prefix("x-wp-stored: ").unwrap().as_bytes();
            let left = json_decode(&hyscribe_phpser::base64_decode(left)).unwrap();
            let stored = stored_widgets().await;
            if made {
                // PHP moves the widget a batch made to the inactive ones
                // (core's ticket 53657); it stays in its sidebar here.
                let json = String::from_utf8(json_encode(&stored).unwrap()).unwrap();
                let kept = "s:13:\\\"custom_html-3\\\";i:4;s:7:\\\"block-7\\\";}";
                assert!(json.contains(kept), "{json}");
            } else if stored != left {
                let json = |value: &Value| String::from_utf8(json_encode(value).unwrap()).unwrap();
                differ.push(difference(
                    &format!("{what} stored"),
                    &json(&stored),
                    &json(&left),
                ));
            }
            // The next request starts from the state again.
            site = site_of().await;
        }
    }
    assert!(differ.is_empty(), "{}\n{}", differ.len(), differ.join("\n"));
    assert_eq!(cases.len(), 256);
    // The screen, its preloads the routes' answers.
    let page = async |who: &str| {
        let cookie = crate::tests::comment_form::cookies(&site, who).await;
        let request = axum::http::Request::builder()
            .uri("/hs-admin/widgets")
            .header(header::HOST, "127.0.0.1:8081")
            .header(header::COOKIE, cookie);
        let response = send(&site, request, "").await;
        (response.status().as_u16(), body(response).await)
    };
    let (status, screen) = page("administrator").await;
    assert_eq!(status, 200);
    for part in [
        "<div id=\"widgets-editor\" class=\"blocks-widgets-container\">",
        "\"/wp/v2/sidebars?context=edit&per_page=-1\":{\"body\":[{\"id\":\"wp_inactive_widgets\"",
        "\"/wp/v2/widgets?context=edit&per_page=-1&_embed=about\":{\"body\":[{\"id\":\"",
    ] {
        assert!(screen.contains(part), "{part}");
    }
    let (status, refused) = page("editor").await;
    assert_eq!(status, 403);
    assert!(refused.contains("Sorry, you are not allowed to access this page."));
    // Without a writer nothing retrieves the sidebars' widgets.
    let cookie = crate::tests::comment_form::cookies(&site, "administrator").await;
    let shadow = Site {
        writer: None,
        ..Arc::into_inner(site).unwrap()
    };
    let request = axum::http::Request::builder()
        .uri("/hs-admin/widgets")
        .header(header::HOST, "127.0.0.1:8081")
        .header(header::COOKIE, cookie);
    let response = send(&Arc::new(shadow), request, "").await;
    assert_eq!(response.status(), 501);
}

/// A page template without `Template Post Type` is for pages.
#[test]
fn a_page_template_is_for_pages_unless_it_says() {
    let of = |types: &[&str]| {
        crate::template_types(&hyscribe_ext::TemplateFile {
            file: "wide.php".into(),
            name: Some("Wide".into()),
            post_types: types.iter().map(|name| (*name).into()).collect(),
        })
    };
    assert_eq!(of(&[]), ["page"]);
    assert_eq!(of(&["post", "ext_item"]), ["post", "ext_item"]);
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
    // A name that is no text is passed over.
    let odd = <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(b"\xff.json");
    std::fs::write(styles.join(odd), "{}").unwrap();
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

/// Over HTTP with each package active: both screens of the block editor and
/// the route they preload, a post saved with a page template of the theme,
/// and a page autosaved and previewed. The site editor is not served and
/// writes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn the_block_editor_opens_and_saves_under_a_package() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    for theme in ["hs-plain", "hs-json", "hs-json-child"] {
        let dir = tempfile::tempdir().unwrap();
        let site = installed(dir.path(), theme, "").await;
        let writer = hyscribe_db::Writer::open(&saves(), hyscribe_config::Mode::Primary).await;
        let site = crate::admin::tests::salted(site)
            .with_sessions(hyscribe_auth::sessions::Sessions::new(dir.path()))
            .with_writer(writer.unwrap());
        let site = Arc::new(site);
        let cookies = crate::admin::tests::administrator_s(&site).await;
        let posts =
            format!("SELECT COUNT(*) FROM wp_posts WHERE post_name = 'wp-global-styles-{theme}'");
        let styles = async || {
            let query = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(posts.clone()));
            query.fetch_one(&mut saves_conn().await).await.unwrap()
        };
        let (status, _) = asked(&site, "/hs-admin/site-editor?p=/pattern", &cookies, None).await;
        assert_eq!((status, styles().await), (501, 0), "{theme}");
        let (status, info) = asked(&site, "/hs-admin/site-health?tab=debug", &cookies, None).await;
        assert_eq!(status, 200, "{theme}");
        let folder = dir.path().join("themes").join(theme);
        let folder = folder.to_str().unwrap();
        assert!(info.contains(&format!("<td>{folder}</td>")), "{theme}");
        let child = info.contains("id=\"health-check-accordion-block-wp-parent-theme\"");
        assert_eq!(child, theme == "hs-json-child");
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
