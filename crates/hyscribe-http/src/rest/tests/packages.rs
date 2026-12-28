// SPDX-License-Identifier: AGPL-3.0-or-later

//! What the block editor asks the REST API for under a classic theme served
//! as a package, against PHP's answers to `reference/rest/package.list` with
//! the same theme active (`reference/package-themes/golden.sh`).

use hyscribe_ext::{Asset, AssetKind, ThemeCall};
use hyscribe_phpser::{json_decode, json_encode};
use hyscribe_testkit::{rest_cases, rest_headers};
use sha2::{Digest, Sha256};

use super::golden::serve_case;
use super::writes::{answers_from, fresh_with, saves, saves_conn};
use super::*;
use crate::tests::classic::page_of;

/// A fixture's file, by its theme and its path there.
macro_rules! fixture {
    ($theme:literal, $path:literal) => {
        fixture!("themes", $theme, $path)
    };
    ($of:literal, $theme:literal, $path:literal) => {
        (
            $theme,
            $path,
            include_bytes!(concat!(
                "../../../../../reference/package-themes/",
                $of,
                "/",
                $theme,
                "/",
                $path
            )),
        )
    };
}

/// The fixtures' files a package serves from `public/`.
const FILES: [(&str, &str, &[u8]); 18] = [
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
    fixture!("registering", "hs-parts", "style.css"),
    fixture!("registering", "hs-parts", "quote.css"),
    fixture!("registering", "hs-parts", "parts/header.html"),
    fixture!("registering", "hs-parts", "parts/note.html"),
    fixture!("registering", "hs-parts-child", "style.css"),
    fixture!("registering", "hs-parts-child", "theme.json"),
    fixture!("registering", "hs-parts-child", "parts/footer.html"),
    fixture!("registering", "hs-parts-child", "parts/note.html"),
];

/// The patterns, categories and block styles Twenty Twenty-One registers, as
/// `reference/package-themes/supports.php` records them.
const TWENTY_ONE_S: &str = include_str!("../../../tests/golden/package-registers.tsv");

/// The call of a `register_block_*` function.
fn registration(function: &str, name: String, args: Value) -> ThemeCall {
    match function {
        "register_block_pattern" => ThemeCall::BlockPattern(name, args),
        "register_block_pattern_category" => ThemeCall::PatternCategory(name, args),
        _ => ThemeCall::BlockStyle(name, args),
    }
}

/// The calls of the `registers.json` of a fixture.
pub(crate) fn registers(theme: &str) -> Vec<ThemeCall> {
    let json: &[u8] = match theme {
        "hs-parts" => fixture!("registering", "hs-parts", "registers.json").2,
        _ => fixture!("registering", "hs-parts-child", "registers.json").2,
    };
    let calls = json_decode(json).unwrap();
    let calls = calls.as_array().unwrap().iter().map(|(_, call)| {
        let call = call.as_array().unwrap();
        let text = |at: usize| String::from_utf8(call[at].1.to_php_string()).unwrap();
        registration(&text(0), text(1), call[2].1.clone())
    });
    calls.collect()
}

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
        "hs-parts" => {
            let support = ThemeCall::AddSupport("block-template-parts".into(), Vec::new());
            std::iter::once(support).chain(registers(theme)).collect()
        }
        "hs-parts-child" => {
            let mut calls = vec![ThemeCall::RemoveSupport("core-block-patterns".into())];
            calls.extend(setup("hs-parts"));
            calls.extend(registers(theme));
            calls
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
            calls.extend(TWENTY_ONE_S.lines().map(|line| {
                let f: Vec<&str> = line.split('\t').collect();
                let args = hyscribe_testkit::unhex(f[2]);
                let args = hyscribe_phpser::unserialize(&args).unwrap();
                registration(f[0], f[1].into(), args)
            }));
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
    theme.strip_suffix("-child").unwrap_or(theme)
}

/// The statements that make `theme` the active one.
fn active(theme: &str) -> String {
    format!(
        "UPDATE wp_options SET option_value = '{theme}' WHERE option_name = 'stylesheet';\n\
         UPDATE wp_options SET option_value = '{}' WHERE option_name = 'template';\n",
        parent(theme)
    )
}

/// `wordpress_saves` as the oracle recorded over it with `theme` active and
/// `state` added, and the site with the packages installed.
async fn installed(dir: &std::path::Path, theme: &str, state: &str) -> Site {
    install(dir);
    let (plugins, themes) = (dir.join("plugins"), dir.join("themes"));
    let found = hyscribe_ext::installed::theme(&themes, theme, parent(theme));
    hyscribe_ext::installed::approve(&found.unwrap()).unwrap();
    fresh_with(&format!("{}{state}", active(theme))).await;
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
        let pattern = running.theme.pattern_call(theme, &call);
        let answered = pattern.unwrap_or_else(|| running.theme.answer(&call));
        answered.unwrap();
    }
    let mut site = Site {
        running: Some(running),
        ..site
    };
    site.build_rewriter();
    site
}

/// `body`, a list of themes, without those the oracle did not have: Twenty
/// Twenty-Two, embedded here, and the themes of `registering`.
fn without_others(body: &[u8]) -> (Vec<u8>, usize) {
    let mut listed: Vec<Value> = json_decode(body)
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|(_, theme)| theme.clone())
        .collect();
    listed.retain(|theme| {
        let slug = theme.get_str("stylesheet").and_then(Value::as_bytes);
        let others = [&b"twentytwentytwo"[..], b"hs-parts", b"hs-parts-child"];
        slug.is_none_or(|slug| !others.contains(&slug))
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
        assert!([228, 288].contains(&cases.len()));
        let mut differ = Vec::new();
        for case in &cases {
            // The writes are `rewritten`'s.
            if case.flag("restore") || left.iter().any(|left| case.target.contains(left)) {
                continue;
            }
            let mut served = serve_case(&site, &handle, case);
            let target = &case.target;
            let lists = target.contains("/wp/v2/themes&") && served.status == 200;
            if lists && !target.contains("status=active") {
                let (body, count) = without_others(&served.body);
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

/// What the site editor asks for under a theme that registers patterns,
/// pattern categories, block styles and template parts, under its child, which
/// has no core patterns, and under Twenty Twenty-One.
#[tokio::test(flavor = "multi_thread")]
async fn the_site_editor_s_routes_answer_as_php() {
    replay("hs-parts", PARTS.0, PARTS.1, &[]).await;
    replay("hs-parts-child", KID.0, KID.1, &[]).await;
    replay("twentytwentyone", ONE.0, ONE.1, &[]).await;
}

/// The goldens of `reference/rest/package-editor.list` and their states.
const PARTS: (&str, &str) = (
    include_str!("../../../../hyscribe-rest/tests/golden/package-editor-hs-parts.tsv"),
    include_str!("../../../../../reference/rest/package-editor-hs-parts.sql"),
);
const KID: (&str, &str) = (
    include_str!("../../../../hyscribe-rest/tests/golden/package-editor-hs-parts-child.tsv"),
    include_str!("../../../../../reference/rest/package-editor-hs-parts-child.sql"),
);
const ONE: (&str, &str) = (
    include_str!("../../../../hyscribe-rest/tests/golden/package-editor-twentytwentyone.tsv"),
    include_str!("../../../../../reference/rest/package-editor-twentytwentyone.sql"),
);

/// The site editor's saves under the same themes: global styles, synced
/// patterns and template parts.
#[tokio::test(flavor = "multi_thread")]
async fn the_site_editor_s_saves_answer_as_php() {
    for (theme, (golden, state)) in [
        ("hs-parts", PARTS),
        ("hs-parts-child", KID),
        ("twentytwentyone", ONE),
    ] {
        let dir = tempfile::tempdir().unwrap();
        install(dir.path());
        let themes = dir.path().join("themes");
        let found = hyscribe_ext::installed::theme(&themes, theme, parent(theme));
        hyscribe_ext::installed::approve(&found.unwrap()).unwrap();
        let writes = golden.lines().filter(|line| line.contains("restore"));
        let writes: String = writes.map(|line| format!("{line}\n")).collect();
        let state = format!("{}{state}", active(theme));
        let constants = hyscribe_config::Constants::default();
        let over = (None, constants, Some(themes.as_path()));
        assert_eq!(answers_from(&writes, &state, &[], over).await, (6 * 7, 0));
    }
}

/// Twenty Twenty-One, but the post and page whose classes and excerpts its
/// own filters change.
#[tokio::test(flavor = "multi_thread")]
async fn twenty_twenty_one_answers_as_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/package-twentytwentyone.tsv");
    let state = include_str!("../../../../../reference/rest/package-twentytwentyone.sql");
    let left = &["/posts/1&context=edit", "/pages/2&context=edit"];
    replay("twentytwentyone", golden, state, left).await;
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

/// The template parts are the HTML files of `parts` and its folders; one
/// over the size is left out rather than cut.
#[test]
fn a_package_s_part_files_are_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let parts = dir.path().join("kite/public/parts");
    std::fs::create_dir_all(parts.join("deep")).unwrap();
    std::fs::write(parts.join("deep/a.html"), "a").unwrap();
    std::fs::write(parts.join("b.txt"), "b").unwrap();
    std::fs::write(parts.join("full.html"), "x".repeat(1 << 20)).unwrap();
    std::fs::write(parts.join("over.html"), "x".repeat((1 << 20) + 1)).unwrap();
    let mut found = crate::part_files(dir.path(), "kite");
    found.sort();
    let found: Vec<(&str, usize)> = found
        .iter()
        .map(|(path, bytes)| (path.as_str(), bytes.len()))
        .collect();
    let expected = [("deep/a", 1), ("full", 1 << 20)];
    assert_eq!(found, expected);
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

/// The page of a post with the patterns, the template parts and the block
/// styles of `hs-parts`, whose styles PHP hoists into the head
/// (`reference/classic-head/blocks-golden.sh hs-parts`).
#[tokio::test(flavor = "multi_thread")]
async fn a_post_of_the_theme_s_blocks_prints_as_php() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let golden = include_str!("../../../tests/golden/classic-blocks-hs-parts.tsv");
    let content = include_str!("../../../../../reference/package-themes/front.sql");
    let dir = tempfile::tempdir().unwrap();
    let site = Arc::new(serving(dir.path(), "hs-parts", content).await);
    let (request, _, title) = page_of(&site, "/?p=972").await.unwrap();
    let handle = Handle::current();
    let ours = tokio::task::spawn_blocking(move || {
        let running = site.running.clone().unwrap();
        let theme = &running.theme;
        let quote = Asset {
            kind: AssetKind::Style,
            handle: "hs-parts-quote".into(),
            src: "quote.css".into(),
            deps: Vec::new(),
            version: Some("1.0".into()),
            placement: "all".into(),
        };
        theme.register_asset("hs-parts", &quote).unwrap();
        let reads = crate::Reads::new(&site, handle);
        let global = crate::classic_global_styles(&site, &reads, &running);
        theme.begin((&site, &request), &[], (&title, Some(global)));
        let tag = |name: &str| match theme.answer(&ThemeCall::Print(name.into(), Vec::new())) {
            Ok(Value::String(printed)) => printed,
            other => panic!("{name}: {other:?}"),
        };
        let head = tag("wp_head");
        assert_eq!(theme.answer(&ThemeCall::HavePosts), Ok(Value::Bool(true)));
        theme.answer(&ThemeCall::ThePost).unwrap();
        let (content, footer) = (tag("the_content"), tag("wp_footer"));
        let page = [
            &b"<head>\n"[..],
            &head,
            b"</head>\n<body>\n",
            &content,
            &footer,
            b"</body>\n",
        ];
        String::from_utf8(theme.end(Ok(page.concat())).unwrap()).unwrap()
    });
    let ours = ours.await.unwrap();
    let hex = golden.trim_end().rsplit('\t').next().unwrap();
    let php = String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap();
    let php = crate::tests::as_hyscribe(php);
    if php != ours {
        panic!("{}", crate::tests::first_difference(&php, &ours));
    }
}

/// `site-editor.php` as the administrator and an editor under each theme: its
/// redirects and refusals (`reference/site-editor/golden.sh packages`).
#[tokio::test(flavor = "multi_thread")]
async fn the_site_editor_redirects_and_refuses_as_php() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let golden = include_str!("../../../tests/golden/site-editor-packages.tsv");
    let mut seen = 0;
    for (variant, theme) in [
        ("pkplain", "hs-plain"),
        ("pkjson", "hs-json"),
        ("pkchild", "hs-json-child"),
        ("pkparts", "hs-parts"),
        ("pkpkid", "hs-parts-child"),
        ("pktt1", "twentytwentyone"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let site = serving(dir.path(), theme, "").await;
        let users = [("administrator", 1), ("editor", 701)];
        let users = users.map(|(role, id)| (role, site.db.user(id)));
        let mut accounts = Vec::new();
        for (role, user) in users {
            accounts.push((role, user.await.unwrap().unwrap()));
        }
        let handle = Handle::current();
        let rows: Vec<Vec<&str>> = golden
            .lines()
            .map(|line| line.split('\t').collect::<Vec<_>>())
            .filter(|f| f[0] == variant && f[3] != "200")
            .collect();
        seen += rows.len();
        let answers = tokio::task::spawn_blocking(move || {
            let screens = rows.into_iter().map(|f| {
                let (_, user) = accounts.iter().find(|(role, _)| *role == f[2]).unwrap();
                let reads = LoginReads::new(&site, handle.clone(), now());
                let admin = crate::admin::Admin::new(&reads, &site, user.clone());
                let uri = format!("/hs-admin/site-editor{}", f[1]);
                let url = format!("http://127.0.0.1:8081{uri}");
                let browser = &hyscribe_admin::admin_bar::Browser::default();
                let origin = "http://127.0.0.1:8081";
                let path = "/hs-admin/site-editor";
                (
                    crate::admin::screen(&admin, path, &uri, &url, origin, browser).unwrap(),
                    f,
                )
            });
            screens.collect::<Vec<_>>()
        });
        for (response, f) in answers.await.unwrap() {
            let what = f[..3].join(" ");
            assert_eq!(response.status().as_str(), f[3], "{what}");
            let to = response.headers().get(header::LOCATION);
            let to = to.map_or("", |to| to.to_str().unwrap());
            assert_eq!(to, hyscribe_testkit::hs_admin_page(f[4]), "{what}");
            let php = String::from_utf8(hyscribe_testkit::unhex(f[6])).unwrap();
            let page = crate::admin::tests::page_of(response).await;
            assert_eq!(page, php, "{what}");
        }
    }
    assert_eq!(seen, 6 * 19);
}

/// Over HTTP with each package active: both screens of the block editor and
/// the route they preload, a post saved with a page template of the theme,
/// a page autosaved and previewed, and the site editor, whose first view
/// writes the theme's global styles post.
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
        for query in ["", "?p=/pattern", "?p=/styles", "?p=/page/2&canvas=edit"] {
            let uri = format!("/hs-admin/site-editor{query}");
            let (status, page) = asked(&site, &uri, &cookies, None).await;
            assert_eq!((status, styles().await), (200, 1), "{theme} {uri}");
            assert!(page.contains("wp.editSite.initializeEditor("), "{uri}");
        }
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
