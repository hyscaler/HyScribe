// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Menus screen and its Ajax actions against what PHP answers the
//! requests of `reference/menus/cases.list`.

use std::sync::Arc;

use axum::http::{HeaderMap, HeaderValue, Uri, header};
use hyscribe_config::Mode;
use hyscribe_db::Writer;
use hyscribe_ext::ThemeCall;
use hyscribe_model::hooks::{Dispatch, scoped};
use hyscribe_phpser::{Key, lookup, parse_str};
use hyscribe_testkit::writes::{load_default_install, run_sql};
use hyscribe_testkit::{fixture_database, hs_admin_page, unhex};

use super::super::saves::posts::tests::unnonced;
use super::super::saves::tests::hs;
use super::super::tests::{SAVES, logged_in, send, session_nonce};
use super::super::{Asking, answer as respond};
use super::*;

const CASES: &str = include_str!("../../../../../reference/menus/cases.list");
const GOLDEN: &str = include_str!("../../../tests/golden/menus.tsv");

/// The SQL of a state's file.
fn state_sql(name: &str) -> String {
    let path = format!(
        "{}/../../reference/menus/{name}.sql",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(path).unwrap()
}

fn text(text: &str) -> Value {
    Value::String(text.into())
}

/// `active_plugins` naming the plugin the test extension stands in for.
const ACTIVE: &str = "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';";

/// `site` with what `reference/menus/variants.php` registers for `variant`,
/// in the state a request's extensions share.
fn registering(site: Arc<Site>, dir: &std::path::Path, variant: &str) -> Arc<Site> {
    if variant == "-" {
        return site;
    }
    let plugins = dir.join("plugins");
    crate::extensions::tests::install(&plugins);
    let site = Arc::into_inner(site).unwrap();
    let site = site.with_extensions(&plugins, &plugins);
    let running = crate::extensions::request(&site, "/hs-admin/").unwrap();
    let primary = ("primary".into(), "Primary <b>main</b> \"menu\"".into());
    let call = match variant {
        "m48one" => Some(ThemeCall::NavMenus(vec![primary])),
        "m48two" | "m48hook" => {
            let footer = ("footer".into(), "Footer".into());
            Some(ThemeCall::NavMenus(vec![primary, footer]))
        }
        "m48five" => {
            let places = ["primary", "two", "three", "four", "five"];
            let places = places.map(|name| (name.into(), "A place".into()));
            Some(ThemeCall::NavMenus(places.to_vec()))
        }
        "m48sidebar" => Some(ThemeCall::Sidebar(Value::Array(vec![
            (Key::String(b"name".to_vec()), text("Side")),
            (Key::String(b"id".to_vec()), text("side")),
        ]))),
        _ => None,
    };
    if let Some(call) = call {
        running.theme.answer(&call).unwrap();
    }
    Arc::new(Site {
        running: Some(running),
        ..site
    })
}

/// The site of a case, freshly loaded, with its administrator's cookies.
async fn site(dir: &std::path::Path, [variant, state, role]: [&str; 3]) -> (Arc<Site>, String) {
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    load_default_install(&db).await.unwrap();
    let mut sql = match role {
        "administrator" => String::new(),
        role => format!(
            "UPDATE wp_usermeta SET meta_value = 'a:1:{{s:{}:\"{role}\";b:1;}}' WHERE user_id = 1 AND meta_key = 'wp_capabilities';",
            role.len()
        ),
    };
    if variant != "-" {
        sql.push_str(ACTIVE);
    }
    for file in state.split('+').filter(|file| *file != "-") {
        sql.push_str(&state_sql(file));
    }
    run_sql(&db, format!("SELECT 1;{sql}")).await.unwrap();
    let (site, cookies) = logged_in(&db.name, dir).await;
    let writer = Writer::open(&db, Mode::Primary).await.unwrap();
    let site = Arc::into_inner(site).unwrap().with_writer(writer);
    (registering(Arc::new(site), dir, variant), cookies)
}

/// `text` with each `%nonce:<action>%` the session's own nonce.
async fn nonced(site: &Arc<Site>, cookies: &str, mut text: String) -> String {
    while let Some((before, rest)) = text.split_once("%nonce:") {
        let (action, after) = rest.split_once('%').unwrap();
        let nonce = session_nonce(site, cookies, action).await;
        text = format!("{before}{nonce}{after}");
    }
    text
}

/// What `reference/menus/variants.php` prints in `m48hook`: the arguments
/// `wp_nav_menu_item_custom_fields` hands its callbacks.
struct Fields;

impl Dispatch for Fields {
    fn attached(&self, hook: &str) -> bool {
        hook == "wp_nav_menu_item_custom_fields"
    }
    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }
    fn action(&self, _: &str, _: &[Value]) {}
    fn printing(
        &self,
        _: &str,
        args: &[Value],
        core: &mut dyn FnMut(Option<i32>) -> Vec<u8>,
    ) -> Vec<u8> {
        let [id, item, depth, walked, current] = args else {
            panic!("{args:?}");
        };
        let object = |value: &Value| match value {
            Value::Object { class, properties } => {
                (Value::String(class.clone()), properties.clone())
            }
            _ => panic!("{value:?}"),
        };
        let ((class, properties), (args, _)) = (object(item), object(walked));
        let shown = [
            "ID",
            "post_title",
            "post_status",
            "menu_order",
            "db_id",
            "menu_item_parent",
            "object_id",
            "object",
            "type",
            "type_label",
            "url",
            "title",
            "target",
            "attr_title",
            "description",
            "classes",
            "xfn",
            "_invalid",
            "label",
        ];
        let shown = shown.map(|name| {
            let value = lookup(&properties, name).cloned();
            (Key::String(name.into()), value.unwrap_or(Value::Null))
        });
        let list = |items: Vec<Value>| Value::Array((0..).map(Key::Int).zip(items).collect());
        let printed = list(vec![
            id.clone(),
            Value::Array(shown.to_vec()),
            depth.clone(),
            list(vec![class, args]),
            current.clone(),
        ]);
        let json = hyscribe_phpser::json_encode(&printed).unwrap();
        let mut out = format!(
            "<p class=\"ext-fields\">{}</p>",
            hyscribe_kses::esc_html(&json)
        );
        out.push_str(&String::from_utf8(core(None)).unwrap());
        out.into_bytes()
    }
}

/// The status, the `Location` and the body of the answer to a request.
async fn asked(
    site: &Arc<Site>,
    cookies: &str,
    request: (&str, String, String),
) -> (u16, String, String) {
    asked_with(site, cookies, request, false).await
}

/// [`asked`] with [`Fields`] attached when `fields`.
async fn asked_with(
    site: &Arc<Site>,
    cookies: &str,
    (method, uri, body): (&str, String, String),
    fields: bool,
) -> (u16, String, String) {
    let (site, cookies) = (Arc::clone(site), HeaderValue::from_str(cookies).unwrap());
    let post = method == "POST";
    let handle = Handle::current();
    let response = tokio::task::spawn_blocking(move || {
        let mut headers = HeaderMap::new();
        headers.insert(header::COOKIE, cookies);
        headers.insert(header::HOST, HeaderValue::from_static("127.0.0.1:8081"));
        // A phone, for the requests that say so.
        if uri.ends_with("?phone") {
            headers.insert("sec-ch-ua-mobile", HeaderValue::from_static("?1"));
        }
        let form = parse_str(body.as_bytes());
        let parsed: Uri = uri.parse().unwrap();
        let asking = Asking {
            uri: &parsed,
            request_uri: &uri,
            headers: &headers,
            post,
            form: Some(&form),
            files: &[],
            held: &None,
            ip: b"127.0.0.1".to_vec(),
        };
        let run = || respond(&site, &asking, crate::now(), handle);
        if fields {
            let dispatch: Arc<dyn Dispatch> = Arc::new(Fields);
            scoped(&dispatch, run)
        } else {
            run()
        }
    });
    let response = response.await.unwrap();
    let location = response.headers().get(header::LOCATION);
    let location = location.map(|to| to.to_str().unwrap().to_string());
    let status = response.status().as_u16();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX).await;
    let body = String::from_utf8(body.unwrap().to_vec()).unwrap();
    (status, location.unwrap_or_default(), body)
}

/// `page` with its times and nonces masked, and of a screen what
/// `reference/menus/golden.sh` keeps.
fn kept(case: &str, page: &str) -> String {
    let mut page = page.to_string();
    for (mark, digits_after) in [("\"time\":\"", "\""), ("cancel=", "#")] {
        let mut parts = page.split(mark).map(str::to_string);
        let mut out = parts.next().unwrap();
        for part in parts {
            let (time, after) = part.split_once(digits_after).unwrap();
            let time = match time.parse::<u64>() {
                Ok(_) => "%time%",
                Err(_) => time,
            };
            out.push_str(&format!("{mark}{time}{digits_after}{after}"));
        }
        page = out;
    }
    let part = |open: &str, close: &str| {
        let at = page.find(open)?;
        let rest = page.get(at..)?;
        let end = rest.find(close)? + close.len();
        rest.get(..end)
    };
    let screen = (!case.starts_with("page-")).then(|| {
        let body = part("<body", ">")?;
        let data = part("var menus = ", ";\n").or_else(|| part("var menus = ", ";"))?;
        let screen = part("<div id=\"screen-meta\"", "</div><!-- /.wrap-->")?;
        let screen = screen.strip_suffix("</div><!-- /.wrap-->")?;
        Some(format!("{body}\n{}\n{screen}", data.trim_end()))
    });
    unnonced(&screen.flatten().unwrap_or(page))
}

/// `page` without the menus of the test extension's pages and the command
/// palette's entries for them, which follow the Privacy settings.
fn without_extension(page: &str) -> String {
    let privacy = "<a href='options-privacy'>Privacy</a></li>";
    let collapse = "<li id=\"collapse-menu\"";
    let entry = ",{\"label\":\"Settings \\u003E HyScribe Test\"";
    let entries = page.split_once(entry).map(|(before, rest)| {
        let (_, after) = rest.split_once("]} );").unwrap();
        format!("{before}]}} );{after}")
    });
    let page = entries.as_deref().unwrap_or(page);
    let parts = page.split_once(privacy).and_then(|(before, rest)| {
        let (_, after) = rest.split_once(collapse)?;
        Some(format!("{before}{privacy}</ul></li>{collapse}{after}"))
    });
    parts.unwrap_or_else(|| page.to_string())
}

/// Where `ours` and `php` part, with what is around it.
fn difference(ours: &str, php: &str) -> String {
    let at = ours.bytes().zip(php.bytes()).position(|(a, b)| a != b);
    let at = at.unwrap_or(ours.len().min(php.len()));
    let near = |text: &str| {
        let bytes = text.as_bytes();
        let from = at.saturating_sub(120);
        let to = (at + 160).min(bytes.len());
        String::from_utf8_lossy(bytes.get(from..to).unwrap_or_default()).into_owned()
    };
    format!("at {at}\n--- ours\n{}\n--- php\n{}", near(ours), near(php))
}

/// Whether a request changes nothing but what the user's view keeps.
fn only_reads(method: &str, target: &str, body: &str) -> bool {
    let kept = ["action=edit", "action=locations"];
    let views =
        method == "GET" && (!target.contains("action=") || kept.iter().any(|a| target.contains(a)));
    let reads = ["action=menu-get-metabox", "action=menu-quick-search"];
    views || reads.iter().any(|action| body.starts_with(action))
}

/// Forgets what user 1's views kept, for a case on a site already loaded.
async fn forget_views() {
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    let views = "DELETE FROM wp_usermeta WHERE meta_key LIKE '%nav-menus%' OR meta_key = 'nav_menu_recently_edited'";
    run_sql(&db, views.into()).await.unwrap();
}

/// Each request of `cases.list` answers as PHP answers it.
#[tokio::test(flavor = "multi_thread")]
async fn the_menus_screen_is_php_s() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let mut failures = Vec::new();
    let mut golden = GOLDEN.lines();
    let mut loaded: Option<([&str; 3], Arc<Site>, String)> = None;
    for case in CASES.lines().filter(|line| !line.starts_with('#')) {
        let case: Vec<&str> = case.split('\t').collect();
        let [name, variant, state, role, method, target, body] = case[..] else {
            panic!("{case:?}");
        };
        let php: Vec<&str> = golden.next().unwrap().split('\t').collect();
        assert_eq!(php[0], name);
        let wanted = [variant, state, role];
        let kept_site = loaded.take().filter(|(of, ..)| *of == wanted);
        let (site, cookies) = match kept_site {
            Some((_, site, cookies)) => {
                forget_views().await;
                (site, cookies)
            }
            None => site(dir.path(), wanted).await,
        };
        // The state `front` has views of its own.
        if only_reads(method, target, body) && !state.contains("front") {
            loaded = Some((wanted, Arc::clone(&site), cookies.clone()));
        }
        let uri = nonced(&site, &cookies, format!("/hs-admin/{}", hs(target))).await;
        let body = nonced(&site, &cookies, body.to_string()).await;
        let (status, location, page) =
            asked_with(&site, &cookies, (method, uri, body), variant == "m48hook").await;
        let expected = String::from_utf8(unhex(php[3])).unwrap();
        let expected = unnonced(&hs_admin_page(&expected));
        // PHP prints the page it redirects away from.
        let page = match status {
            302 => String::new(),
            _ => kept(name, &without_extension(&page)),
        };
        if (status.to_string().as_str(), location.as_str()) != (php[1], hs(php[2]).as_str()) {
            failures.push(format!("{name}: {status} {location}"));
        } else if page != expected {
            failures.push(format!("{name}: {}", difference(&page, &expected)));
        }
    }
    assert_eq!(golden.next(), None);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[tokio::test(flavor = "multi_thread")]
async fn no_menu_locations_redirects_even_a_post_before_writing() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = site(dir.path(), ["m48sidebar", "content", "administrator"]).await;
    let mods = "theme_mods_twentytwentyfive";
    let before = site.db.option(mods).await.unwrap();
    let target = "/hs-admin/nav-menus?action=locations";
    let form = "menu-locations[primary]=903";
    let request = ("POST", target.into(), form.into());
    let (status, location, _) = asked(&site, &cookies, request).await;
    assert_eq!(status, 302);
    assert_eq!(location, "http://127.0.0.1:8081/hs-admin/nav-menus");
    assert_eq!(site.db.option(mods).await.unwrap(), before);
    assert!(kept_meta().await.is_empty());
}

/// What user 1 keeps of the screen: each meta's key and value, as added.
async fn kept_meta() -> Vec<(String, String)> {
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    let db = hyscribe_db::Db::connect(&db).await.unwrap();
    let mut meta = Vec::new();
    for key in [
        "nav_menu_recently_edited",
        "managenav-menuscolumnshidden",
        "metaboxhidden_nav-menus",
    ] {
        if let Some(value) = db.user_meta(1, key).await.unwrap() {
            meta.push((key.to_string(), String::from_utf8(value).unwrap()));
        }
    }
    meta
}

/// A first view keeps the menu edited and the boxes and fields hidden, with
/// the values PHP writes; another menu's view keeps that one, and without a
/// writer the screen is only read.
#[tokio::test(flavor = "multi_thread")]
async fn a_view_keeps_what_php_keeps() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let get = async |site: &Arc<Site>, cookies: &str, uri: &str| {
        let request = ("GET", uri.to_string(), String::new());
        asked(site, cookies, request).await.0
    };
    let (site, cookies) = site(dir.path(), ["m48two", "content", "administrator"]).await;
    assert_eq!(get(&site, &cookies, "/hs-admin/nav-menus").await, 200);
    let php =
        include_str!("../../../../hyscribe-testkit/tests/golden/writes/admin-menus-first-view.tsv");
    let php: Vec<&str> = php
        .lines()
        .filter(|line| line.contains("\t+\tmeta_value\t"))
        .map(|line| line.rsplit('\t').next().unwrap())
        .collect();
    let kept = kept_meta().await;
    let values: Vec<&str> = kept.iter().map(|(_, value)| value.as_str()).collect();
    // Main is the first menu by name there, the menu 908 here.
    assert_eq!(values, ["908", php[1], php[2]]);
    assert_eq!(
        get(&site, &cookies, "/hs-admin/nav-menus?menu=902").await,
        200
    );
    assert_eq!(kept_meta().await[0].1, "902");
    // Every statement of the writes stops them all when it fails.
    let writer = site.writer.as_ref().unwrap();
    let (site, handle) = (Arc::clone(&site), Handle::current());
    let failed = tokio::task::block_in_place(|| {
        let reads = LoginReads::new(&site, handle, 0);
        let user = reads.reads.wait(site.db.user(1)).unwrap();
        let admin = Admin::reading(&reads, &site, user);
        let meta = [("nav_menu_recently_edited", Value::Int(7))];
        let mut failed = 0;
        Handle::current().block_on(async {
            loop {
                let mut write = writer.begin().await;
                write.as_mut().unwrap().fail_after(failed);
                if keep(write, &admin, &meta).await.is_ok() {
                    return failed;
                }
                failed += 1;
            }
        })
    });
    assert!(failed > 2, "{failed}");
    assert_eq!(kept_meta().await[0].1, "7");
}

/// Without a writer the screen is read and nothing is saved.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_only_site_shows_the_menus() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = site(dir.path(), ["m48two", "content", "administrator"]).await;
    let site = Arc::new(Site {
        writer: None,
        running: site.running.clone(),
        ..site.reloaded().await.unwrap()
    });
    let view = ("GET", "/hs-admin/nav-menus".to_string(), String::new());
    let (status, _, page) = asked(&site, &cookies, view).await;
    assert_eq!(status, 200);
    assert!(page.contains("<ul class=\"menu\" id=\"menu-to-edit\">"));
    assert!(kept_meta().await.is_empty());
    let nonce = session_nonce(&site, &cookies, "delete-nav_menu-901").await;
    let delete = format!("/hs-admin/nav-menus?action=delete&menu=901&_wpnonce={nonce}");
    let (status, _, page) = asked(&site, &cookies, ("GET", delete, String::new())).await;
    assert_eq!(status, 403);
    assert!(page.contains(READ_ONLY));
}

/// The screen's forms are sent as `multipart/form-data`, as upload screens
/// are, which no other screen without an upload reads; a theme without
/// menus is refused.
#[tokio::test(flavor = "multi_thread")]
async fn the_forms_are_multipart() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let body = "--b\r\nContent-Disposition: form-data; name=\"action\"\r\n\r\nupdate\r\n--b--\r\n";
    let form = ("multipart/form-data; boundary=b", body);
    for (path, status) in [
        ("/hs-admin/nav-menus", 500),
        ("/hs-admin/async-upload", 403),
        ("/hs-admin/widgets", 501),
    ] {
        let response = send(&site, "POST", path, &cookies, Some(form)).await;
        assert_eq!(response.status().as_u16(), status, "{path}");
    }
}

/// An extension's field of an item, sent in `nav-menu-data`, is in `$_POST`
/// when the item's actions run, and never for a request without the nonce.
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_s_fields_reach_its_callbacks() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = site(dir.path(), ["m48two", "content", "administrator"]).await;
    let running = site.running.as_ref().unwrap();
    let nonce = session_nonce(&site, &cookies, "update-nav_menu").await;
    let data = "nav-menu-data=[{\"name\":\"ext-field[921]\",\"value\":\"mine\"}]";
    for (nonce, status, field) in [("x", 403, None), (&nonce, 200, Some(&b"mine"[..]))] {
        let body =
            format!("action=update&menu=902&menu-name=Side&update-nav-menu-nonce={nonce}&{data}");
        let request = ("POST", "/hs-admin/nav-menus".to_string(), body);
        assert_eq!(asked(&site, &cookies, request).await.0, status);
        let post = running.superglobals.post();
        let sent = post.get_path(&["ext-field", "921"]);
        assert_eq!(sent.and_then(Value::as_bytes), field);
    }
}

/// The password an hs-admin form or core's REST route takes is in no
/// superglobal while the request's extensions run.
#[tokio::test(flavor = "multi_thread")]
async fn a_form_s_password_is_withheld() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = site(dir.path(), ["m48two", "content", "administrator"]).await;
    let held = |name: &str| {
        let post = site.running.as_ref().unwrap().superglobals.post();
        post.get_str(name).is_some()
    };
    let sent = || "pwd=s3cret&password=s3cret&kept=1".to_string();
    for (path, pwd) in [
        ("/hs-admin/plugin-permissions", false),
        ("/hs-admin/admin-ajax", true),
    ] {
        asked(&site, &cookies, ("POST", path.to_string(), sent())).await;
        assert_eq!((held("kept"), held("pwd")), (true, pwd), "{path}");
    }
    let form = Some((
        "application/x-www-form-urlencoded",
        "password=s3cret&kept=1",
    ));
    send(&site, "POST", "/?rest_route=/wp/v2/users", &cookies, form).await;
    assert_eq!((held("kept"), held("password")), (true, false));
}

/// Text that is not UTF-8 is not saved, and a table gone before the view's
/// writes, or before its reads, says so.
#[tokio::test(flavor = "multi_thread")]
async fn what_the_database_refuses() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = site(dir.path(), ["m48two", "content", "administrator"]).await;
    let nonce = session_nonce(&site, &cookies, "update-nav_menu").await;
    let body = format!(
        "action=update&menu=902&menu-name=Side&update-nav-menu-nonce={nonce}&menu-item-db-id[921]=921&menu-item-title[921]=%FF"
    );
    let request = ("POST", "/hs-admin/nav-menus".to_string(), body);
    assert_eq!(asked(&site, &cookies, request).await.0, 501);
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    let read_only = Arc::new(Site {
        writer: None,
        running: site.running.clone(),
        ..site.reloaded().await.unwrap()
    });
    for (site, table) in [(&site, "postmeta"), (&read_only, "postmeta")] {
        let away = format!("RENAME TABLE wp_{table} TO wp_{table}_away");
        run_sql(&db, away).await.unwrap();
        let view = ("GET", "/hs-admin/nav-menus".to_string(), String::new());
        let (_, _, page) = asked(site, &cookies, view).await;
        let back = format!("RENAME TABLE wp_{table}_away TO wp_{table}");
        run_sql(&db, back).await.unwrap();
        assert!(
            page.contains("Error establishing a database connection"),
            "{page}"
        );
    }
    // The admin moves named mods before saving the locations.
    let legacy = "DELETE FROM wp_options \
        WHERE option_name IN ('theme_mods_twentytwentyfive', 'current_theme'); \
        INSERT INTO wp_options (option_name, option_value, autoload) \
        VALUES ('mods_Twenty Twenty-Five', 'a:0:{}', 'auto')";
    run_sql(&db, legacy.into()).await.unwrap();
    let body = format!("action=update&menu=902&menu-name=Side&update-nav-menu-nonce={nonce}");
    let request = ("POST", "/hs-admin/nav-menus".to_string(), body);
    let (status, _, page) = asked(&site, &cookies, request).await;
    assert_eq!(status, 200);
    assert!(page.contains("has been updated."), "{page}");
    assert!(
        site.db
            .option("mods_Twenty Twenty-Five")
            .await
            .unwrap()
            .is_none()
    );
    let stored = site
        .db
        .option("theme_mods_twentytwentyfive")
        .await
        .unwrap()
        .unwrap();
    let mods = hyscribe_phpser::unserialize(&stored).unwrap();
    assert_eq!(
        mods.get_str("nav_menu_locations"),
        Some(&Value::Array(Vec::new()))
    );
}

/// A database that fails before the view's writes begin ends the view.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_begin_ends_the_view() {
    let site = crate::tests::oracle_site().await;
    let writer = Writer::open(&fixture_database(), Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let mut write = writer.begin().await.unwrap();
    write.fail_after(0);
    let failed = write.option_value("home").await.unwrap_err();
    let reads = LoginReads::new(&site, Handle::current(), 0);
    let admin = Admin::reading(&reads, &site, hyscribe_model::User::default());
    let kept = keep(Err(failed), &admin, &[]).await;
    assert!(matches!(kept, Err(Error::Db(_))));
}

/// A phone gets touch events, and a theme without post formats no box for them.
#[tokio::test(flavor = "multi_thread")]
async fn the_screen_follows_the_browser_and_the_theme() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = site(dir.path(), ["m48two", "content", "administrator"]).await;
    let get = |uri: &str| ("GET", uri.to_string(), String::new());
    let touch = "id=\"jquery-touch-punch-js\"";
    let formats = "id=\"add-post_format\"";
    let (_, _, page) = asked(&site, &cookies, get("/hs-admin/nav-menus")).await;
    assert!(!page.contains(touch) && page.contains(formats));
    let (_, _, page) = asked(&site, &cookies, get("/hs-admin/nav-menus?phone")).await;
    assert!(page.contains(touch));
    let running = site.running.clone();
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    let gone = "UPDATE wp_options SET option_value = 'gone' WHERE option_name = 'stylesheet'";
    run_sql(&db, gone.into()).await.unwrap();
    let other = site.reloaded().await.unwrap();
    let other = Arc::new(Site { running, ..other });
    let (status, _, page) = asked(&other, &cookies, get("/hs-admin/nav-menus")).await;
    assert_eq!(status, 200);
    assert!(!page.contains(formats));
}

/// Under an installed theme, whose name comes with styles read from the
/// database, every action of the screen saves: an item, the locations in
/// the theme's own mods, a new item, one added over Ajax and a deletion.
#[tokio::test(flavor = "multi_thread")]
async fn the_menus_are_saved_under_an_installed_theme() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    super::super::saves::approved_theme(dir.path());
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    load_default_install(&db).await.unwrap();
    let theme = "UPDATE wp_options SET option_value = 'hyscribe-theme' WHERE option_name IN ('stylesheet', 'template');";
    let sql = format!("SELECT 1;{}{theme}", state_sql("content"));
    run_sql(&db, sql).await.unwrap();
    let (site, cookies) = logged_in(&db.name, dir.path()).await;
    let writer = Writer::open(&db, Mode::Primary).await.unwrap();
    let site = Arc::into_inner(site).unwrap().with_writer(writer);
    let site = site.with_extensions(&dir.path().join("plugins"), &dir.path().join("themes"));
    let site = Arc::new(site);
    let item = "menu-item%5B-1%5D%5Bmenu-item-type%5D=custom&menu-item%5B-1%5D%5Bmenu-item-url%5D=https%3A%2F%2Fexample.test%2F&menu-item%5B-1%5D%5Bmenu-item-title%5D";
    let column = "menu-settings-column-nonce=%nonce:add-menu_item%";
    for (uri, form) in [
        (
            "/hs-admin/nav-menus?action=edit&menu=902",
            "action=update&menu=902&menu-name=Side&update-nav-menu-nonce=%nonce:update-nav_menu%&menu-locations%5Bmenu-1%5D=902&menu-item-db-id%5B921%5D=921&menu-item-title%5B921%5D=Renamed&menu-item-type%5B921%5D=custom&menu-item-url%5B921%5D=%2Fside&menu-item-position%5B921%5D=1&menu-item-parent-id%5B921%5D=0".to_string(),
        ),
        (
            "/hs-admin/nav-menus?menu=902",
            format!("menu=902&action=add-menu-item&{column}&{item}=Added"),
        ),
        (
            "/hs-admin/admin-ajax",
            format!("action=add-menu-item&menu=902&{column}&{item}=Over+Ajax"),
        ),
        (
            "/hs-admin/admin-ajax",
            format!("action=menu-locations-save&{column}&menu-locations%5Bmenu-1%5D=902&menu-locations%5Bmenu-2%5D=901"),
        ),
        (
            "/hs-admin/nav-menus?action=delete&menu=903&_wpnonce=%nonce:delete-nav_menu-903%",
            String::new(),
        ),
    ] {
        let uri = nonced(&site, &cookies, uri.to_string()).await;
        let form = nonced(&site, &cookies, form).await;
        let answer = super::super::saves::live(&site, &uri, &cookies, Some(form)).await;
        assert_eq!(answer.status(), 200, "{uri}");
    }
    let items = site.db.posts_of_type("nav_menu_item").await.unwrap();
    for title in ["Renamed", "Added", "Over Ajax"] {
        let named = items.iter().filter(|item| item.title == title.as_bytes());
        assert_eq!(named.count(), 1, "{title}");
    }
    let mods = site.db.option("theme_mods_hyscribe-theme").await.unwrap();
    let mods = String::from_utf8(mods.unwrap()).unwrap();
    let places = "s:18:\"nav_menu_locations\";a:2:{s:6:\"menu-1\";i:902;s:6:\"menu-2\";i:901;}";
    assert!(mods.contains(places), "{mods}");
    assert_eq!(site.db.term(903, "nav_menu").await.unwrap(), None);
}
