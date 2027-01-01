// SPDX-License-Identifier: AGPL-3.0-or-later

//! The block editor page's pieces against `reference/post-edit/editor-golden.sh`.

use hyscribe_model::Post;
use hyscribe_phpser::{Value, bin2hex};
use hyscribe_render::head::json_hex_tag;
use sha2::{Digest, Sha256};

use super::*;
use crate::admin_bar::Browser;
use hyscribe_testkit::{hs_admin_page, unhex};

use crate::menu::MenuUser;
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
/// `-tt4` or `-tt3` for another embedded theme active, `-boxes` for the
/// plugin's meta boxes, `-boxesorder` for those the user ordered and closed
/// and `-own` for the plugin's post types, `-locked` for a post another user
/// edits, and `-plain` that without avatars, and `-pkplain`, `-pkjson` or
/// `-pkchild` for a classic theme's package.
fn site_of(case: &str) -> (Role, &'static Browser<'static>) {
    let states = ["message", "revision"].into_iter();
    let plain = states.fold(case, |case, state| {
        case.strip_suffix(&format!("-{state}")).unwrap_or(case)
    });
    let (case, theme) = match plain.rsplit_once('-') {
        Some((case, "locked")) => (case, "lock"),
        _ if plain.ends_with("-locked-plain") => {
            (plain.trim_end_matches("-locked-plain"), "lockplain")
        }
        Some((
            case,
            theme @ ("tt4" | "tt3" | "boxes" | "boxesorder" | "own" | "pkplain" | "pkjson"
            | "pkchild" | "pktt1"),
        )) => (case, theme),
        _ => (plain, ""),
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
fn uri_of(case: &str, post: &Post) -> String {
    let state = match case {
        "edit-post-administrator-message" => "&message=6",
        "edit-post-author-message" => "&message=10",
        "edit-page-editor-message" | "edit-post-author-locked" => "&message=1",
        "edit-post-administrator-revision" => "&message=5&revision=3",
        _ => "",
    };
    match (post.status.as_str(), post.post_type.as_str()) {
        ("auto-draft", "post") => "/hs-admin/post-new".into(),
        ("auto-draft", kind) => format!("/hs-admin/post-new?post_type={kind}"),
        _ => format!("/hs-admin/post?post={}&action=edit{state}", post.id),
    }
}

/// The parts of one case, as HyScribe builds them.
fn editor_parts(case: &str, post: &Post) -> Vec<(String, String)> {
    let (site, browser) = site_of(case);
    let uri = uri_of(case, post);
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
        (
            "edits",
            form::initial_edits(&form::kind_of(&site, post), post),
        ),
        ("categories", blocks::block_categories()),
        ("bindings", blocks::bindings_sources(site.active_theme())),
        (
            "blocks",
            blocks::server_block_settings(
                site.active_theme(),
                variations::own_variations(&site).as_ref(),
            ),
        ),
    ];
    for (part, value) in pieces {
        parts.push((part.into(), kept(&json_hex_tag(&value))));
    }
    let placed = super::boxes::place(&site, post);
    let body = form::body(&site, &editing, &placed);
    parts.push(("body".into(), bin2hex(body.as_bytes())));
    parts
}

/// The parts of a case, but the page's handles.
type Parts = Vec<(String, String)>;

/// The cases of the golden `file`, those of its refusals left out.
fn cases_of(file: &str) -> Vec<(&str, Parts)> {
    let mut cases: Vec<(&str, Parts)> = Vec::new();
    for line in file.lines() {
        let f: Vec<&str> = line.splitn(3, '\t').collect();
        if f[1] == "refused" {
            continue;
        }
        match cases.last_mut() {
            Some((case, parts)) if *case == f[0] => parts.push((f[1].into(), f[2].into())),
            _ => cases.push((f[0], vec![(f[1].into(), f[2].into())])),
        }
    }
    cases
}

const OWN: &str = include_str!("../../tests/golden/post-editor-own.tsv");

/// The cases of both goldens, those of an extension's types ending in `-own`.
fn golden_cases() -> Vec<(String, Parts)> {
    let core = cases_of(include_str!("../../tests/golden/post-editor.tsv"));
    let core = core.into_iter().map(|(case, parts)| (case.into(), parts));
    let own = cases_of(OWN).into_iter();
    // Twenty Twenty-One's own editor stylesheets are not in the repository.
    let packages = cases_of(include_str!("../../tests/golden/post-editor-packages.tsv"));
    let packages = packages
        .into_iter()
        .map(|(case, parts)| (case.into(), parts));
    let packages = packages.filter(|(case, _): &(String, _)| !case.ends_with("-pktt1"));
    let states = cases_of(include_str!("../../tests/golden/post-editor-states.tsv"));
    let states = states.into_iter().map(|(case, mut parts)| {
        parts.retain(|(part, _)| part != "lock");
        (case.to_string(), parts)
    });
    let core = core.chain(states);
    core.chain(own.map(|(case, parts)| (format!("{case}-own"), parts)))
        .chain(packages)
        .collect()
}

/// The post of a case: its type and ID, new or published.
fn post_of(case: &str, post: &str) -> Post {
    let (kind, id) = post.split_once(" ").unwrap();
    let status = if case.starts_with("new") {
        "auto-draft"
    } else {
        "publish"
    };
    let status = match id {
        "9803" => "draft",
        "9805" => "private",
        _ => status,
    };
    let (title, name): (&[u8], &[u8]) = match id {
        "9801" => (b"Ticket one", b"ticket-one"),
        "9803" => (b"Ticket draft", b""),
        "9805" => (b"Ticket private", b"ticket-private"),
        "9811" => (b"Lease child", b"lease-child"),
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
    assert_eq!(cases.len(), 16 + 8 + 7 + 8 + 3 * 4);
}

/// The page of each case of `post-editor.tsv`, its preloads' data left
/// out, and the paths it preloads, which PHP keeps when they answer.
#[test]
fn editor_pages_are_php_s() {
    let mut failures = Vec::new();
    for (case, php) in &golden_cases() {
        let part = |name: &str| php.iter().find(|(p, _)| p == name).unwrap().1.clone();
        let post = post_of(case, &php[0].1);
        let (site, browser) = site_of(case);
        let uri = uri_of(case, &post);
        let editing = form::Editing {
            post: &post,
            lock: "%time%:1",
            browser,
            uri: &uri,
        };
        let canonical = format!("{}{uri}", crate::tests::SITE);
        let canonical =
            hyscribe_phpser::remove_query_arg(&crate::page::REMOVABLE, canonical.as_bytes());
        let canonical = String::from_utf8(canonical).unwrap();
        let request = crate::tests::request(&canonical, &uri, browser);
        let ours = page::editor_page(&site, &editing, &Value::Null, &request).unwrap();
        let ours = ours.replace(
            "createPreloadingMiddleware( null )",
            "createPreloadingMiddleware( %preloads% )",
        );
        let php_page = hs_admin_page(&String::from_utf8(unhex(&part("html"))).unwrap());
        // The plugin's own shortcode, which an extension's host registers.
        let php_page = php_page.replace("\"embed\",\"ext\"]", "\"embed\"]");
        if ours != php_page {
            failures.push(format!("{case}: {}", first_difference(&php_page, &ours)));
        }
        let edit_theme = case.contains("administrator") || case.contains("chrome");
        // The theme's global styles post, which PHP made on the first view.
        let styles = part("preloads")
            .split("/wp/v2/global-styles/")
            .nth(1)
            .and_then(|rest| rest.split(['?', ' ']).next()?.parse().ok());
        let paths = page::preload_paths(
            &post,
            &MenuUser::own_types(&site),
            styles.unwrap(),
            edit_theme,
            site.theme_slug(),
        );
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
    let uri = uri_of(case, &post);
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
    let new = |kind: &str| Some(Opens::Blocks(Target::New(kind.into())));
    assert_eq!(target(&site, "post-new.php", ""), new("post"));
    assert_eq!(target(&site, "post-new.php", "post_type=page"), new("page"));
    assert_eq!(target(&site, "post-new.php", "x=page"), new("post"));
    for refused in [
        "post_type=attachment",
        "post_type=nope",
        "post_type=page&post=1",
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
    assert!(matches!(edit, Some(Opens::Blocks(Target::Edit(post))) if post.id == 1));
    let sent_back = target(&site, "post.php", "post=1&action=edit&message=1");
    assert!(matches!(sent_back, Some(Opens::Blocks(Target::Edit(post))) if post.id == 1));
    for refused in ["post=999&action=edit", "post=-1&action=edit"] {
        assert_eq!(target(&site, "post.php", refused), None, "{refused}");
    }
    assert_eq!(target(&subscriber, "post.php", "post=1&action=edit"), None);
    let locks = Role("a8lock:administrator");
    for refused in ["post=816&action=edit", "post=801&action=edit"] {
        assert_eq!(target(&locks, "post.php", refused), None, "{refused}");
    }
    // A post another user edits opens too, with who holds it.
    assert!(target(&locks, "post.php", "post=1&action=edit").is_some());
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
    let uri = uri_of("", &draft);
    let editing = form::Editing {
        post: &draft,
        lock: "%time%:1",
        browser,
        uri: &uri,
    };
    let canonical = format!("{}{uri}", crate::tests::SITE);
    let request = crate::tests::request(&canonical, &uri, browser);
    let html = page::editor_page(&site, &editing, &Value::Null, &request).unwrap();
    // `wp_admin_bar_edit_menu()` names a draft's preview as a post's view.
    let preview = "<li role='group' id='wp-admin-bar-preview'>";
    assert!(html.contains(preview) && html.contains("target='wp-preview-1'>View Post</a>"));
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
    let paths = page::preload_paths(&draft, &[], 6, true, "twentytwentyfive");
    assert_eq!(paths.len(), 26);
    // 7.2 no longer preloads the author's user.
    let authored = Post {
        author: 3,
        ..draft.clone()
    };
    let paths = page::preload_paths(&authored, &[], 6, true, "twentytwentyfive");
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
    let paths = page::preload_paths(&page, &[], 4, true, "twentytwentyfive");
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

/// The extensions' answers to the editor filters, by hook; a hook not
/// listed has no callback.
struct Editors(Vec<(&'static str, Value)>);

impl hooks::Dispatch for Editors {
    fn attached(&self, hook: &str) -> bool {
        self.0.iter().any(|(name, _)| *name == hook)
    }
    fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        // Each filter is handed the post (or type) it is asked of.
        assert_eq!(args.len(), 1, "{hook}");
        match self.0.iter().find(|(name, _)| *name == hook) {
            Some((_, answer)) => answer.clone(),
            None => value,
        }
    }
    fn action(&self, _: &str, _: &[Value]) {}
    fn printing(
        &self,
        _: &str,
        _: &[Value],
        core: &mut dyn FnMut(Option<i32>) -> Vec<u8>,
    ) -> Vec<u8> {
        core(None)
    }
}

fn editing_with<R>(answers: Vec<(&'static str, Value)>, run: impl FnOnce() -> R) -> R {
    let dispatch: std::sync::Arc<dyn hooks::Dispatch> = std::sync::Arc::new(Editors(answers));
    hooks::scoped(&dispatch, run)
}

/// `use_block_editor_for_post_type`, `use_block_editor_for_post` and
/// `replace_editor` decide whether the block or the classic editor is the
/// screen: an extension's own is not ported, and answers as not served.
#[test]
fn the_filters_choose_the_editor() {
    let site = Role("default:administrator");
    let screens = [
        ("post-new.php", ""),
        ("post-new.php", "post_type=page"),
        ("post.php", "post=1&action=edit"),
        ("post-new.php", "classic-editor"),
        ("post-new.php", "post_type=page&classic-editor=1"),
        ("post.php", "post=2&action=edit&classic-editor__forget"),
    ];
    let served = |site: &Role| {
        screens.map(|(file, query)| match target(site, file, query) {
            Some(Opens::Blocks(_)) => "blocks",
            Some(Opens::Classic(_)) => "classic",
            None => "none",
        })
    };
    assert_eq!(served(&site), ["blocks"; 6]);
    for (hook, answer, shown) in [
        (
            "use_block_editor_for_post_type",
            Value::Bool(false),
            "classic",
        ),
        (
            "use_block_editor_for_post_type",
            Value::String(b"0".to_vec()),
            "classic",
        ),
        (
            "use_block_editor_for_post_type",
            Value::Bool(true),
            "blocks",
        ),
        ("use_block_editor_for_post", Value::Bool(false), "classic"),
        ("use_block_editor_for_post", Value::Int(1), "blocks"),
        ("replace_editor", Value::Bool(true), "none"),
        ("replace_editor", Value::Int(1), "blocks"),
    ] {
        let seen = editing_with(vec![(hook, answer.clone())], || served(&site));
        assert_eq!(seen, [shown; 6], "{hook} {answer:?}");
    }
    // The post filter is handed the type filter's answer.
    let seen = editing_with(
        vec![
            ("use_block_editor_for_post_type", Value::Bool(false)),
            ("use_block_editor_for_post", Value::Bool(true)),
        ],
        || served(&site),
    );
    assert_eq!(seen, ["blocks"; 6]);
    editing_with(
        vec![("use_block_editor_for_post_type", Value::Bool(false))],
        || {
            assert!(!use_block_editor_for_post_type("post"));
        },
    );
    assert!(use_block_editor_for_post_type("post"));
}

/// What `canvas_assets` enqueues and the editor styles it returns join
/// `__unstableResolvedAssets`, the editor styles after the theme's own.
#[test]
fn canvas_assets_join_resolved_assets() {
    let assets = super::assets::resolved_assets(&Role("e5canvas:administrator"));
    let text = |key: &str| {
        let part = assets.get_str(key).unwrap().to_php_string();
        String::from_utf8(part).unwrap()
    };
    let styles = text("styles");
    let scripts = text("scripts");
    let common = styles.find("ext-canvas-style-css").unwrap();
    let editor = styles.find("ext-canvas-editor-css").unwrap();
    assert!(common < editor, "{styles}");
    assert!(scripts.contains("ext-canvas-script-js"), "{scripts}");
}

/// PHP's refusals of the plugin's types, and the editor HyScribe lacks.
#[test]
fn an_extension_s_types_are_refused_as_in_php() {
    let mut refused = 0;
    for line in OWN.lines().filter(|line| line.contains("\trefused\t")) {
        let f: Vec<&str> = line.split('\t').collect();
        let (case, role) = f[0].rsplit_once('-').unwrap();
        let screen = match case {
            "new-ticket" => "post-new.php?post_type=ext_ticket",
            "edit-ticket" => "post.php?post=9801&action=edit",
            "edit-trashed" => "post.php?post=9806&action=edit",
            "new-closed" => "post-new.php?post_type=ext_closed",
            _ => "post.php?post=9815&action=edit",
        };
        let ours = super::tests::answer("e5own", role, screen).unwrap_or_default();
        let php = String::from_utf8(unhex(f[2])).unwrap();
        assert!(
            ours == php,
            "{case} {role}: {}",
            first_difference(&php, &ours)
        );
        refused += 1;
    }
    assert_eq!(refused, 7);
    let site = Role("e5own:administrator");
    let new = target(&site, "post-new.php", "post_type=ext_lease");
    let blocks = |kind: &str| Some(Opens::Blocks(Target::New(kind.into())));
    let classic = |kind: &str| Some(Opens::Classic(Target::New(kind.into())));
    assert_eq!(new, blocks("ext_lease"));
    let edit = target(&site, "post.php", "post=9801&action=edit");
    assert!(matches!(edit, Some(Opens::Blocks(Target::Edit(post))) if post.id == 9801));
    // No editor for a type without a screen, the classic one for a type
    // that turns the block editor off.
    let closed = target(&site, "post-new.php", "post_type=ext_closed");
    assert_eq!(closed, None);
    let own = Role("own:administrator");
    let item = target(&own, "post-new.php", "post_type=ext_item");
    assert_eq!(item, classic("ext_item"));
    // A type's own registration counts, not another's.
    let mixed = Role("mixed:administrator");
    let item = target(&mixed, "post-new.php", "post_type=ext_item");
    assert_eq!(item, classic("ext_item"));
    let sheet = target(&mixed, "post-new.php", "post_type=ext_sheet");
    assert_eq!(sheet, blocks("ext_sheet"));
    // A filter that asks for blocks has them for a type without REST items.
    let forced = editing_with(
        vec![("use_block_editor_for_post", Value::Bool(true))],
        || target(&mixed, "post-new.php", "post_type=ext_item"),
    );
    assert_eq!(forced, blocks("ext_item"));
    // One that asks for none has the classic editor, and an argument the
    // editors do not read has neither.
    let plain = editing_with(
        vec![("use_block_editor_for_post", Value::Bool(false))],
        || target(&site, "post.php", "post=9801&action=edit"),
    );
    assert!(matches!(plain, Some(Opens::Classic(Target::Edit(post))) if post.id == 9801));
    let other = target(&site, "post.php", "post=9801&action=edit&x=1");
    assert_eq!(other, None);
}

/// A block style an extension registers follows the built in theme's in the
/// editor's script, its label closing no tag.
#[test]
fn an_extension_s_block_styles_follow_the_theme_s() {
    let script = |role: &'static str| {
        let post = Post {
            id: 1,
            post_type: "post".into(),
            status: "draft".into(),
            ..Post::default()
        };
        let uri = uri_of("", &post);
        let browser = &CHROME;
        let editing = form::Editing {
            post: &post,
            lock: "%time%:1",
            browser,
            uri: &uri,
        };
        let canonical = format!("{}{uri}", crate::tests::SITE);
        let request = crate::tests::request(&canonical, &uri, browser);
        let site = crate::tests::Role(role);
        let page = page::editor_page(&site, &editing, &Value::Null, &request).unwrap();
        let (_, script) = page
            .split_once("id=\"wp-block-styles-js-after\">\n")
            .unwrap();
        script.split_once("} )();").unwrap().0.to_string()
    };
    let plain = script("default:administrator");
    let own = "\twp.blocks.registerBlockStyle( 'core/code', \
        {\"name\":\"own\",\"label\":\"\\u003C/Own\\u003E\"} );\n";
    assert_eq!(script("bstyle:administrator"), format!("{plain}{own}"));
}

/// `isDefault` is printed when a style sets it, and a theme's own styles
/// give way to those of an extension theme.
#[test]
fn a_block_style_says_whether_it_is_the_default() {
    let script = |set: &str| {
        let style = format!(r#"{{"name":"a","label":"A"{set}}}"#);
        let style = hyscribe_phpser::json_decode(style.as_bytes()).unwrap();
        let site = crate::tests::Role("default:administrator");
        let added = vec![("core/code".to_string(), style)];
        page::block_styles_script(site.active_theme(), (true, added))
    };
    for (set, shown) in [
        ("", ""),
        (r#","is_default":null"#, ""),
        (r#","is_default":false"#, r#","isDefault":false"#),
        (r#","is_default":true"#, r#","isDefault":true"#),
    ] {
        let made = script(set);
        let lines = made.lines().map(str::trim);
        let lines: Vec<&str> = lines
            .filter(|line| line.contains("registerBlockStyle"))
            .collect();
        let shown = format!(
            "wp.blocks.registerBlockStyle( 'core/code', {{\"name\":\"a\",\"label\":\"A\"{shown}}} );"
        );
        assert_eq!(lines, [shown.as_str()], "{set}");
    }
}

/// The editor starts with the blocks of the post's own type and what that
/// type locks of them.
#[test]
fn a_type_s_template_is_its_own() {
    let site = Role("mixed:administrator");
    let given = |kind: &str| {
        let post = Post {
            post_type: kind.into(),
            ..Post::default()
        };
        let editing = form::Editing {
            post: &post,
            lock: "%time%:1",
            browser: &BROWSER,
            uri: "/hs-admin/post-new",
        };
        let settings = form::custom_settings(&site, &editing);
        ["template", "templateLock"].map(|name| {
            let value = settings.0.iter();
            let mut value = value.filter(|(key, _)| key.to_php_string() == name.as_bytes());
            value.next().map(|(_, value)| kept(&json_hex_tag(value)))
        })
    };
    let given = |kind: &str| given(kind).map(Option::unwrap_or_default);
    assert_eq!(
        given("ext_sheet"),
        [r#"[["core/paragraph"]]"#, r#""insert""#]
    );
    assert_eq!(given("ext_item"), [r#"[["core/list"]]"#, "false"]);
    assert_eq!(given("ext_door"), ["", ""]);
}

/// The preloads ask for the items of the post's own type; a type without
/// REST items has none, and PHP asks for the root.
#[test]
fn the_preloads_are_of_the_type_s_items() {
    let own = Role("mixed:administrator").own_types();
    let first = |kind: &str| {
        let post = Post {
            id: 9,
            post_type: kind.into(),
            ..Post::default()
        };
        page::preload_paths(&post, &own, 1, false, "x")[2].1.clone()
    };
    assert_eq!(first("ext_sheet"), "/wp/v2/ext_sheet/9?context=edit");
    assert_eq!(first("post"), "/wp/v2/posts/9?context=edit");
    assert_eq!(first("ext_item"), "/?context=edit");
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
            skips_inner: false,
        })
    }
}

#[test]
fn each_editor_gets_only_this_request_s_blocks_with_script_tags_escaped() {
    let site = Role("default:administrator");
    // A site with no extension block shares the theme's cached scripts.
    let default = blocks::block_categories();
    assert!(matches!(
        form::block_scripts(&site, &default),
        std::borrow::Cow::Borrowed(_)
    ));
    let plain = form::block_scripts(&site, &default).into_owned();
    // Other categories than the default's make their own script.
    let other = Value::Array(Vec::new());
    let changed = form::block_scripts(&site, &other);
    assert!(matches!(changed, std::borrow::Cow::Owned(_)));
    assert_eq!(changed[0], "wp.blocks.setCategories( [] );");
    assert_eq!(changed[1..], plain[1..]);
    let dispatch: std::sync::Arc<dyn hooks::Dispatch> = std::sync::Arc::new(Cards);
    hooks::scoped(&dispatch, || {
        assert!(matches!(
            form::block_scripts(&site, &default),
            std::borrow::Cow::Owned(_)
        ));
        let fields = blocks::server_block_settings(site.active_theme(), None);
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
        let post = Post {
            id: 1,
            post_type: "post".into(),
            status: "draft".into(),
            ..Post::default()
        };
        let uri = uri_of("", &post);
        let editing = form::Editing {
            post: &post,
            lock: "%time%:1",
            browser: &CHROME,
            uri: &uri,
        };
        let canonical = format!("{}{uri}", crate::tests::SITE);
        let request = crate::tests::request(&canonical, &uri, &CHROME);
        let post = page::editor_page(&site, &editing, &Value::Null, &request).unwrap();
        let editor =
            crate::site_editor::site_editor_page(&site, None, &Value::Null, &request).unwrap();
        let widgets = Role("e5pkwidgets:administrator");
        let Answer::Page(widgets) = crate::widgets::block_widgets(&widgets, &Value::Null, &request)
        else {
            panic!("no Widgets editor");
        };
        for html in [post, editor, widgets] {
            let start = "wp.blocks.unstable__bootstrapServerSideBlockDefinitions(";
            let definitions = html
                .split_once(start)
                .unwrap()
                .1
                .split_once(");")
                .unwrap()
                .0;
            assert!(
                definitions.contains(r#""ext/card":{"apiVersion":3,"title":"\u003C/script\u003E""#)
            );
            assert!(!definitions.contains("</script>"));
        }
    });
    assert_eq!(form::block_scripts(&site, &default).as_ref(), &plain);
    assert!(!plain[1].contains("ext/card"));
}
