// SPDX-License-Identifier: AGPL-3.0-or-later

//! The block editor page's pieces against `reference/post-edit/editor-golden.sh`.

use hyscribe_model::Post;
use hyscribe_model::hooks;
use hyscribe_phpser::{Value, bin2hex};
use hyscribe_render::head::json_hex_tag;
use sha2::{Digest, Sha256};

use super::*;
use crate::admin_bar::Browser;
use hyscribe_testkit::{hs_admin_page, unhex};

use crate::page::{PageSite, text};
use crate::tests::{BROWSER, Role, first_difference};

/// The browser the golden records Chrome with.
const CHROME: Browser = Browser {
    user_agent: b"Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36",
    mobile_hint: None,
    isolated: false,
};

/// A golden value: as PHP printed it, or its hash over 2000 bytes, which
/// is taken of the oracle's URL of its one admin file.
fn kept(value: &[u8]) -> String {
    if value.len() > 2000 {
        let text = String::from_utf8_lossy(value);
        let php = text.replace("/hs-admin/load-scripts?", "/wp-admin/load-scripts.php?");
        let hash = bin2hex(&Sha256::digest(php.as_bytes()));
        return format!("sha256:{hash} {}", php.len());
    }
    String::from_utf8_lossy(value).into_owned()
}

/// The site and browser of a case, named after its role or browser, and
/// `-tt4` or `-tt3` for another embedded theme active, and `-pkplain`,
/// `-pkjson`, `-pkchild` or `-pktt1` for a classic theme's package.
fn site_of(case: &str) -> (Role, &'static Browser<'static>) {
    let (case, theme) = match case.rsplit_once('-') {
        Some((case, theme @ ("tt4" | "tt3" | "pkplain" | "pkjson" | "pkchild" | "pktt1"))) => {
            (case, theme)
        }
        _ => (case, ""),
    };
    let (role, browser) = match case.rsplit('-').next().unwrap_or_default() {
        "chrome" => ("administrator", &CHROME),
        role => (role, &BROWSER),
    };
    (
        Role(Box::leak(format!("e5{theme}:{role}").into_boxed_str())),
        browser,
    )
}

/// `$_SERVER['REQUEST_URI']` of the view of `post`.
fn uri_of(post: &Post) -> String {
    match (post.status.as_str(), post.post_type.as_str()) {
        ("auto-draft", "post") => "/hs-admin/post-new".into(),
        ("auto-draft", _) => "/hs-admin/post-new?post_type=page".into(),
        _ => format!("/hs-admin/post?post={}&action=edit", post.id),
    }
}

/// The parts of one case, as HyScribe builds them.
fn editor_parts(case: &str, post: &Post) -> Vec<(String, String)> {
    let (site, browser) = site_of(case);
    let uri = uri_of(post);
    let editing = form::Editing {
        post,
        lock: "%time%:1",
        browser,
        uri: &uri,
    };
    let custom = form::custom_settings(&site, &editing);
    let settings = settings::get_block_editor_settings(&site, custom, settings::Editor::Post(post));
    let mut parts = vec![(
        "post".to_string(),
        format!("{} {}", post.post_type, post.id),
    )];
    for (key, value) in settings.as_array().unwrap_or_default() {
        let part = format!("settings.{}", String::from_utf8_lossy(&key.to_php_string()));
        parts.push((part, kept(&json_hex_tag(value))));
    }
    let pieces: [(&str, Value); 4] = [
        ("edits", form::initial_edits(post)),
        ("categories", blocks::block_categories()),
        ("bindings", blocks::bindings_sources(site.active_theme())),
        ("blocks", blocks::server_block_settings(site.active_theme())),
    ];
    for (part, value) in pieces {
        parts.push((part.into(), kept(&json_hex_tag(&value))));
    }
    let body = form::body(&site, &editing);
    parts.push(("body".into(), bin2hex(body.as_bytes())));
    parts
}

/// A case's parts and their values.
type Parts = Vec<(String, String)>;

/// The cases of `golden`, each with its parts but the page's handles.
fn cases_of(golden: &'static str) -> Vec<(&'static str, Parts)> {
    let mut cases: Vec<(&str, Parts)> = Vec::new();
    for line in golden.lines() {
        let f: Vec<&str> = line.splitn(3, '\t').collect();
        match cases.last_mut() {
            Some((case, parts)) if *case == f[0] => parts.push((f[1].into(), f[2].into())),
            _ => cases.push((f[0], vec![(f[1].into(), f[2].into())])),
        }
    }
    cases
}

/// The cases of both goldens. Twenty Twenty-One enqueues and registers block
/// styles in PHP, which a package has no call for.
fn golden_cases() -> Vec<(&'static str, Parts)> {
    let packages = cases_of(include_str!("../../tests/golden/post-editor-packages.tsv"));
    let packages = packages.into_iter();
    let packages = packages.filter(|(case, _)| !case.ends_with("-pktt1"));
    let core = cases_of(include_str!("../../tests/golden/post-editor.tsv"));
    core.into_iter().chain(packages).collect()
}

/// The post of a case: its type and ID, new or published.
fn post_of(case: &str, post: &str) -> Post {
    let (kind, id) = post.split_once(" ").unwrap();
    let status = if case.starts_with("new") {
        "auto-draft"
    } else {
        "publish"
    };
    let (title, name): (&[u8], &[u8]) = match id {
        "1" => (b"Hello world!", b"hello-world"),
        "2" => (b"Sample Page", b"sample-page"),
        _ => (b"", b""),
    };
    Post {
        id: id.parse().unwrap(),
        author: 1,
        title: title.to_vec(),
        name: name.to_vec(),
        post_type: kind.into(),
        status: status.into(),
        ..Post::default()
    }
}

fn short(text: &str) -> &str {
    text.get(..300).unwrap_or(text)
}

/// Every case of `post-editor.tsv` but the page's styles and scripts.
#[test]
fn editor_pieces_are_php_s() {
    let cases = golden_cases();
    let mut failures = Vec::new();
    for (case, php) in &cases {
        let php: Vec<&(String, String)> = php
            .iter()
            .filter(|(p, _)| !["html", "preloads"].contains(&p.as_str()))
            .collect();
        let ours = editor_parts(case, &post_of(case, &php[0].1));
        for (i, (part, value)) in php.iter().enumerate() {
            // hs-admin's URLs, the body's as its hex.
            let value = match part.as_str() {
                "body" => {
                    bin2hex(hs_admin_page(&String::from_utf8(unhex(value)).unwrap()).as_bytes())
                }
                _ => hs_admin_page(value),
            };
            match ours.get(i) {
                Some((p, v)) if p == part && *v == value => {}
                Some((p, v)) if p == "body" => {
                    let (php, ours) = (unhex(&value), unhex(v));
                    let (php, ours) = (
                        String::from_utf8_lossy(&php),
                        String::from_utf8_lossy(&ours),
                    );
                    failures.push(format!("{case} body: {}", first_difference(&php, &ours)));
                }
                Some((p, v)) if p == part && !value.starts_with("sha256:") => {
                    failures.push(format!("{case} {part}: {}", first_difference(&value, v)));
                }
                Some((p, v)) => failures.push(format!(
                    "{case} {part}: PHP {}\n  ours {p} {}",
                    short(&value),
                    short(v)
                )),
                None => failures.push(format!("{case} {part}: missing")),
            }
        }
        if ours.len() != php.len() {
            failures.push(format!("{case}: {} parts, PHP {}", ours.len(), php.len()));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(cases.len(), 16 + 3 * 4);
}

/// The page of each case of `post-editor.tsv`, its preloads' data left
/// out, and the paths it preloads, which PHP keeps when they answer.
#[test]
fn editor_pages_are_php_s() {
    let mut failures = Vec::new();
    for (case, php) in golden_cases() {
        let part = |name: &str| php.iter().find(|(p, _)| p == name).unwrap().1.clone();
        let post = post_of(case, &php[0].1);
        let (site, browser) = site_of(case);
        let uri = uri_of(&post);
        let editing = form::Editing {
            post: &post,
            lock: "%time%:1",
            browser,
            uri: &uri,
        };
        let canonical = format!("{}{uri}", crate::tests::SITE);
        let request = crate::tests::request(&canonical, &uri, browser);
        let ours = page::editor_page(&site, &editing, &Value::Null, &request).unwrap();
        let ours = ours.replace(
            "createPreloadingMiddleware( null )",
            "createPreloadingMiddleware( %preloads% )",
        );
        let php_page = hs_admin_page(&String::from_utf8(unhex(&part("html"))).unwrap());
        if ours != php_page {
            failures.push(format!("{case}: {}", first_difference(&php_page, &ours)));
        }
        let edit_theme = case.contains("administrator") || case.contains("chrome");
        // The theme's global styles post, which PHP made on the first view.
        let styles = part("preloads")
            .split("/wp/v2/global-styles/")
            .nth(1)
            .and_then(|rest| rest.split(['?', ' ']).next()?.parse().ok());
        let paths = page::preload_paths(&post, styles.unwrap(), edit_theme, site.theme_slug());
        let paths: Vec<String> = paths.iter().map(|(m, p)| format!("{m} {p}")).collect();
        // PHP leaves out what it refuses: the settings for all but administrators.
        let kept: Vec<&String> = paths
            .iter()
            .filter(|p| edit_theme || p.as_str() != "GET /wp/v2/settings")
            .collect();
        let tokens = part("preloads");
        let tokens: Vec<&str> = tokens.split(' ').collect();
        let php_paths: Vec<String> = tokens.chunks(2).map(|pair| pair.join(" ")).collect();
        let php_paths: Vec<&str> = php_paths.iter().map(String::as_str).collect();
        let missing: Vec<&&String> = kept
            .iter()
            .filter(|p| !php_paths.contains(&p.as_str()))
            .collect();
        let extra: Vec<&&str> = php_paths
            .iter()
            .filter(|p| !kept.iter().any(|k| k == *p))
            .collect();
        if !missing.is_empty() || !extra.is_empty() {
            failures.push(format!(
                "{case} preloads: ours only {missing:?}, PHP only {extra:?}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The stylesheets of a theme with block styles and editor styles, as Twenty
/// Twenty-One's page has them.
#[test]
fn block_styles_of_the_theme_are_enqueued() {
    let case = "edit-post-administrator-pktt1";
    let packages = cases_of(include_str!("../../tests/golden/post-editor-packages.tsv"));
    let (_, php) = packages.iter().find(|(name, _)| *name == case).unwrap();
    let html = php.iter().find(|(part, _)| part == "html").unwrap();
    let php_page = String::from_utf8(unhex(&html.1)).unwrap();
    let post = post_of(case, &php[0].1);
    let (site, browser) = site_of(case);
    let uri = uri_of(&post);
    let editing = form::Editing {
        post: &post,
        lock: "%time%:1",
        browser,
        uri: &uri,
    };
    let canonical = format!("{}{uri}", crate::tests::SITE);
    let request = crate::tests::request(&canonical, &uri, browser);
    let ours = page::editor_page(&site, &editing, &Value::Null, &request).unwrap();
    let styles = |page: &str| -> Vec<String> {
        let links = page.split("<link rel='stylesheet' id='").skip(1);
        let ids = links.map(|link| link.split('\'').next().unwrap().to_string());
        ids.filter(|id| !id.starts_with("twenty")).collect()
    };
    assert_eq!(styles(&ours), styles(&php_page));
}

/// `rest_preload_api_request()`'s memo: 200 answers kept by path, the
/// `OPTIONS` ones under the place of the first, a path asked twice once.
#[test]
fn preloads_are_kept_by_path() {
    let paths: Vec<(&'static str, String)> = ["/a", "/b", "/a", "/c", "/b"]
        .iter()
        .zip(["GET", "OPTIONS", "GET", "GET", "OPTIONS"])
        .map(|(path, method)| (method, path.to_string()))
        .collect();
    let answered = |method: &str, path: &str| {
        let kept = path != "/c";
        Some(kept.then(|| (text(&format!("{method} {path}")), Value::Null)))
    };
    let memo = page::preloaded(&paths, &answered).unwrap();
    let json = String::from_utf8(json_hex_tag(&memo)).unwrap();
    assert_eq!(
        json,
        r#"{"/a":{"body":"GET /a","headers":null},"OPTIONS":{"/b":{"body":"OPTIONS /b","headers":null}}}"#
    );
    assert_eq!(page::preloaded(&paths, &|_, _| None), None);
    let gets = [("GET", "/a".to_string())];
    let memo = page::preloaded(&gets, &answered).unwrap();
    assert_eq!(memo.as_array().unwrap().len(), 1);
}

/// The page each screen and query asks for, once PHP's refusals pass.
#[test]
fn editor_targets() {
    let site = Role("default:administrator");
    let new = |kind: &str| Some(Target::New(kind.into()));
    assert_eq!(target(&site, "post-new.php", ""), new("post"));
    assert_eq!(target(&site, "post-new.php", "post_type=page"), new("page"));
    for refused in [
        "post_type=attachment",
        "post_type=nope",
        "x=1",
        "x=page",
        "post_type=page&x=post",
        "post_type[]=x",
    ] {
        assert_eq!(target(&site, "post-new.php", refused), None, "{refused}");
    }
    // An argument not ported never stands for the type, past the checks.
    let subscriber = Role("default:subscriber");
    for refused in ["", "x=post", "x=page"] {
        assert_eq!(
            target(&subscriber, "post-new.php", refused),
            None,
            "{refused}"
        );
    }
    let edit = target(&site, "post.php", "post=1&action=edit");
    assert!(matches!(edit, Some(Target::Edit(post)) if post.id == 1));
    for refused in [
        "post=1&action=edit&message=1",
        "post=999&action=edit",
        "post=-1&action=edit",
    ] {
        assert_eq!(target(&site, "post.php", refused), None, "{refused}");
    }
    assert_eq!(target(&subscriber, "post.php", "post=1&action=edit"), None);
    let locks = Role("a8lock:administrator");
    for refused in ["post=816&action=edit", "post=801&action=edit"] {
        assert_eq!(target(&locks, "post.php", refused), None, "{refused}");
    }
    // Another user's fresh lock: PHP's locked dialog, which takes no lock,
    // is not ported; a stale lock is taken over.
    assert_eq!(target(&locks, "post.php", "post=1&action=edit"), None);
    let stale = Role("a8lockold:administrator");
    assert!(target(&stale, "post.php", "post=1&action=edit").is_some());
}

/// A draft's page: its preview in the admin bar, no original referer in
/// its meta boxes area, and no author's preload without an author.
#[test]
fn a_draft_s_page() {
    let (site, browser) = site_of("x-administrator");
    let draft = Post {
        id: 1,
        post_type: "post".into(),
        status: "draft".into(),
        title: b"Hello world!".to_vec(),
        ..Post::default()
    };
    let uri = uri_of(&draft);
    let editing = form::Editing {
        post: &draft,
        lock: "%time%:1",
        browser,
        uri: &uri,
    };
    let canonical = format!("{}{uri}", crate::tests::SITE);
    let request = crate::tests::request(&canonical, &uri, browser);
    let html = page::editor_page(&site, &editing, &Value::Null, &request).unwrap();
    assert!(html.contains(">Preview Post</a>"));
    // A new post's stored title, "Auto Draft", is not the page's.
    let new = Post {
        status: "auto-draft".into(),
        title: b"Auto Draft".to_vec(),
        ..draft.clone()
    };
    let editing_new = form::Editing {
        post: &new,
        ..editing
    };
    let added = page::editor_page(&site, &editing_new, &Value::Null, &request).unwrap();
    assert!(added.contains("<title>Add Post &lsaquo;"));
    assert!(html.contains("preview=true"));
    assert!(!html.contains("_wp_original_http_referer"));
    // A cross-origin isolated page gets the upload pipeline's settings.
    assert!(!html.contains("media-upload-pipeline-js-before"));
    let isolated = Browser {
        isolated: true,
        ..CHROME
    };
    let request = crate::tests::request(&canonical, &uri, &isolated);
    let html = page::editor_page(&site, &editing, &Value::Null, &request).unwrap();
    assert!(html.contains("media-upload-pipeline-js-before"));
    let paths = page::preload_paths(&draft, 6, true, "twentytwentyfive");
    assert_eq!(paths.len(), 26);
    // 7.2 no longer preloads the author's user.
    let authored = Post {
        author: 3,
        ..draft.clone()
    };
    let paths = page::preload_paths(&authored, 6, true, "twentytwentyfive");
    assert!(
        paths
            .iter()
            .all(|(_, path)| !path.starts_with("/wp/v2/users/") || path == "/wp/v2/users/me")
    );
    assert_eq!(paths.len(), 26);
}

/// A path 7.2 added to the block editor's preloads: the view config of the
/// post type, its entity actions and its entity fields.
pub(crate) fn is_entity_path(path: &str) -> bool {
    [
        "/wp/v2/view-config?",
        "/wp/v2/entity-actions?",
        "/wp/v2/entity-fields?",
    ]
    .iter()
    .any(|route| path.contains(route))
}

/// What 7.2's `edit-form-blocks.php` and the entity filters preload for a
/// post type after the common paths, as the oracle's page lists them.
#[test]
fn entity_paths_follow_php_7_2() {
    let page = Post {
        id: 2,
        post_type: "page".into(),
        ..Post::default()
    };
    let paths = page::preload_paths(&page, 4, true, "twentytwentyfive");
    let tail: Vec<&str> = paths
        .iter()
        .map(|(_, path)| path.as_str())
        .filter(|path| is_entity_path(path))
        .collect();
    assert_eq!(
        tail,
        [
            "/wp/v2/view-config?kind=postType&name=page&_fields=form",
            "/wp/v2/entity-actions?kind=postType&name=page",
            "/wp/v2/entity-fields?kind=postType&name=page",
        ]
    );
}

struct Cards;

impl hooks::Dispatch for Cards {
    fn attached(&self, _: &str) -> bool {
        false
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn block_names(&self) -> Vec<String> {
        ["core/code", "ext/card", "ext/bare", "ext/disabled"]
            .map(String::from)
            .into()
    }

    fn block_type(&self, name: &str) -> Option<hooks::ExtBlock> {
        let json: &[u8] = match name {
            "ext/disabled" => return None,
            "ext/bare" => br#"{"name":"ext/bare","textdomain":"ext"}"#,
            _ => br#"{
                "apiVersion":3,"title":"</script>","description":"<Card>","icon":"admin-post",
                "category":"widgets","parent":["core/group"],"ancestor":["core/columns"],
                "allowedBlocks":["core/image"],"attributes":{"label":{"type":"string"}},
                "supports":{"customCSS":false},"providesContext":{},"usesContext":["postId"],
                "selectors":{"root":".card"},"keywords":["card"],"styles":[{"name":"neat"}],
                "blockHooks":{"core/group":"firstChild","ext/card":"after","core/bad":"bad"},
                "variations":[{"name":"red","title":"Red"}],"example":{"attributes":{"label":"demo"}}
            }"#,
        };
        Some(hooks::ExtBlock {
            name: name.into(),
            metadata: hyscribe_phpser::json_decode(json).unwrap(),
            dynamic: true,
        })
    }
}

#[test]
fn each_editor_gets_only_this_request_s_blocks_with_script_tags_escaped() {
    let site = Role("default:administrator");
    let theme = site.active_theme();
    // A site with no extension block shares the theme's cached scripts.
    assert!(matches!(
        form::block_scripts(theme),
        std::borrow::Cow::Borrowed(_)
    ));
    let plain = form::block_scripts(theme).into_owned();
    let dispatch: std::sync::Arc<dyn hooks::Dispatch> = std::sync::Arc::new(Cards);
    hooks::scoped(&dispatch, || {
        let fields = blocks::server_block_settings(theme);
        let bare = br#"{"apiVersion":1,"title":"","description":"","attributes":{"lock":{"type":"object"},"metadata":{"type":"object"},"className":{"type":"string"},"style":{"type":"object"}},"usesContext":[],"blockHooks":[],"selectors":[],"styles":[],"keywords":[],"variations":[]}"#;
        assert_eq!(
            fields.get_str("ext/bare"),
            hyscribe_phpser::json_decode(bare).as_ref()
        );
        let card = br#"{
            "apiVersion":3,"title":"</script>","description":"<Card>","icon":"admin-post",
            "attributes":{"label":{"type":"string"},"lock":{"type":"object"},"metadata":{"type":"object"},"className":{"type":"string"}},
            "providesContext":[],"usesContext":["postId"],"blockHooks":{"core/group":"first_child"},
            "selectors":{"root":".card"},"supports":{"customCSS":false},"category":"widgets",
            "styles":[{"name":"neat"}],"parent":["core/group"],"ancestor":["core/columns"],
            "keywords":["card"],"example":{"attributes":{"label":"demo"}},
            "variations":[{"name":"red","title":"Red"}],"allowedBlocks":["core/image"]
        }"#;
        assert_eq!(
            fields.get_str("ext/card"),
            hyscribe_phpser::json_decode(card).as_ref()
        );
        assert!(fields.get_str("ext/disabled").is_none());
        assert_eq!(
            fields.get_path(&["core/code", "title"]),
            Some(&text("Code"))
        );
        let scripts = form::block_scripts(theme);
        assert!(matches!(scripts, std::borrow::Cow::Owned(_)));
        let definitions = &scripts[1];
        assert!(
            definitions.contains(r#""ext/card":{"apiVersion":3,"title":"\u003C/script\u003E""#)
        );
        assert!(!definitions.contains("</script>"));
    });
    assert_eq!(form::block_scripts(theme).as_ref(), &plain);
    assert!(!plain[1].contains("ext/card"));
}
