// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Widgets screen's saves against PHP's answers and the options it
//! leaves (`reference/widgets/saves-golden.sh`), on a site whose active
//! theme is the test theme.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::http::header;
use hyscribe_admin::page::PageSite;
use hyscribe_config::{Database, Mode};
use hyscribe_db::Writer;
use hyscribe_model::hooks::{Dispatch, within};
use hyscribe_phpser::encode;
use hyscribe_testkit::hooks::Recorder;
use hyscribe_testkit::writes::{load_default_install, run_sql};
use hyscribe_testkit::{fixture_database, hs_admin_page, unhex};
use tokio::runtime::Handle;

use super::*;
use crate::admin::saves::tests::{admin, asked, fields, hs, settled};
use crate::admin::saves::themes::tests::install_theme;
use crate::admin::saves::{Handler, Mailed, act};
use crate::admin::tests::{
    SAVES, customize_masked, location, logged_in, page_differs, page_of, salted, session_nonce,
    unwritable, with_values,
};
use crate::login::LoginReads;
use crate::rest::tests::packages;

mod menus;

const GOLDEN: &str = include_str!("../../../../tests/golden/widget-saves.tsv");
const CASES: &str = include_str!("../../../../../../reference/widgets/saves.list");
const STATES: &str = include_str!("../../../../../../reference/widgets/options.tsv");

/// The default install in `wordpress_saves` with the test theme active,
/// whose widgets' options each case starts from.
struct Stage {
    db: Database,
    writer: Writer,
    fresh: BTreeMap<String, Vec<u8>>,
}

impl Stage {
    async fn new() -> Stage {
        let db = Database {
            name: hyscribe_testkit::saves::name().into(),
            ..fixture_database()
        };
        load_default_install(&db).await.unwrap();
        let active = "UPDATE wp_options SET option_value = 'hyscribe-theme' WHERE option_name IN ('template', 'stylesheet')";
        run_sql(&db, active.into()).await.unwrap();
        hyscribe_db::cache::flush(&db);
        let writer = Writer::open(&db, Mode::Primary).await.unwrap().unwrap();
        let fresh = widgets(&writer).await;
        Stage { db, writer, fresh }
    }

    /// The widgets' options as they were, with those of `state`.
    async fn set(&self, state: &str) -> BTreeMap<String, Vec<u8>> {
        let mut options = self.fresh.clone();
        for line in STATES.lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            if fields[0] == state {
                options.insert(fields[1].into(), unhex(fields[2]));
            }
        }
        let mut sql = String::from(
            "DELETE FROM wp_options WHERE option_name LIKE 'widget\\_%' OR option_name IN ('sidebars_widgets', 'theme_mods_hyscribe-theme');",
        );
        for (name, value) in &options {
            let value = hyscribe_phpser::bin2hex(value);
            sql.push_str(&format!("INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('{name}', UNHEX('{value}'), 'on');"));
        }
        run_sql(&self.db, sql).await.unwrap();
        hyscribe_db::cache::flush(&self.db);
        options.remove("theme_mods_hyscribe-theme");
        options
    }

    async fn activate(&self, plugin: &str) {
        let item = (Key::Int(0), Value::String(plugin.as_bytes().to_vec()));
        let value = hyscribe_phpser::bin2hex(&encode(&Value::Array(vec![item])));
        let sql = format!(
            "UPDATE wp_options SET option_value = UNHEX('{value}') \
             WHERE option_name = 'active_plugins'"
        );
        run_sql(&self.db, sql).await.unwrap();
        hyscribe_db::cache::flush(&self.db);
    }
}

/// The test theme installed in `dir` and approved.
pub(in crate::admin) fn approved_theme(dir: &std::path::Path) {
    install_theme(dir);
    let slug = "hyscribe-theme";
    let found = hyscribe_ext::installed::theme(&dir.join("themes"), slug, slug);
    hyscribe_ext::installed::approve(&found.unwrap()).unwrap();
}

/// The answer to a view of `uri`, or to `form` posted to it, through the
/// router that reloads the site and runs its theme.
pub(in crate::admin) async fn live(
    site: &Arc<crate::Site>,
    uri: &str,
    cookies: &str,
    form: Option<String>,
) -> axum::response::Response {
    let request = axum::http::Request::builder()
        .method(if form.is_some() { "POST" } else { "GET" })
        .uri(uri)
        .header(header::HOST, "127.0.0.1:8081")
        .header(header::COOKIE, cookies)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(axum::body::Body::from(form.unwrap_or_default()))
        .unwrap();
    let live = crate::live(Arc::clone(site));
    tower::ServiceExt::oneshot(live, request).await.unwrap()
}

/// The widgets' options, by name.
async fn widgets(writer: &Writer) -> BTreeMap<String, Vec<u8>> {
    let mut write = writer.begin().await.unwrap();
    let options = write.options_starting("widget_").await.unwrap();
    let mut options: BTreeMap<String, Vec<u8>> = options.into_iter().collect();
    let sidebars = write.option_value("sidebars_widgets").await.unwrap();
    options.insert("sidebars_widgets".into(), sidebars.unwrap_or_default());
    options
}

/// What the screen prints of the widgets: PHP's heading links the Customizer.
fn shown(page: &str) -> &str {
    let from = page
        .find("<div class=\"widget-liquid-left\">")
        .or_else(|| page.find("<div class=\"editwidget\""));
    let page = page.get(from.unwrap()..).unwrap();
    let to = page.find("<div class=\"clear\"></div></div><!-- wpbody-content -->");
    page.get(..to.unwrap_or(page.len())).unwrap().trim_end()
}

/// The stage's site with the test theme running, and an administrator's
/// cookies.
async fn themed(stage: &Stage, dir: &std::path::Path) -> (Arc<crate::Site>, String) {
    themed_with(stage, dir, &dir.join("plugins")).await
}

/// [`themed`] with the extensions of `plugins`.
async fn themed_with(
    stage: &Stage,
    dir: &std::path::Path,
    plugins: &std::path::Path,
) -> (Arc<crate::Site>, String) {
    approved_theme(dir);
    let (site, cookies) = logged_in(&stage.db.name, dir).await;
    let site = Arc::try_unwrap(site).ok().unwrap();
    let writer = Writer::open(&stage.db, Mode::Primary).await.unwrap();
    let site = site.with_writer(writer);
    let site = site.with_extensions(plugins, &dir.join("themes"));
    (Arc::new(site), cookies)
}

/// Every save of `reference/widgets/saves.list` answers as PHP does and
/// leaves the widgets' options PHP leaves, byte for byte, and so does the
/// screen's view.
#[tokio::test(flavor = "multi_thread")]
async fn every_save_is_php_s() {
    let plugins = tempfile::tempdir().unwrap();
    saves_are_php_s((CASES, GOLDEN), (plugins.path(), None), 117).await;
}

/// The widget of the test extension on the screen, in its form without
/// JavaScript and saved, as PHP serves the plugin it stands in for.
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_s_widget_is_saved_as_php_saves_it() {
    let golden = include_str!("../../../../tests/golden/widget-saves-own.tsv");
    let cases = include_str!("../../../../../../reference/widgets/own.list");
    let plugins = crate::admin::saves::plugins::tests::approved();
    let active = Some("hyscribe-test/hyscribe-test.php");
    saves_are_php_s((cases, golden), (plugins.path(), active), 16).await;
}

/// The `cases` of an administrator, `count` of them, over the site with the
/// extensions of `plugins` (activating `active` when given), against
/// `golden`.
async fn saves_are_php_s(
    (cases, golden): (&str, &str),
    (plugins, active): (&std::path::Path, Option<&str>),
    count: usize,
) {
    let _saves = SAVES.lock().await;
    let stage = Stage::new().await;
    if let Some(plugin) = active {
        stage.activate(plugin).await;
    }
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = themed_with(&stage, dir.path(), plugins).await;
    let mut failures = Vec::new();
    let mut compared = 0;
    for case in cases.lines().filter(|line| !line.starts_with('#')) {
        let [name, state, role, target, body, action, field] =
            case.split('\t').collect::<Vec<_>>()[..]
        else {
            panic!("{case}");
        };
        // The checks of another role are hs-admin's own tests'.
        if role != "administrator" {
            continue;
        }
        compared += 1;
        let mut expected = stage.set(state).await;
        let rows = golden
            .lines()
            .map(|line| line.split('\t').collect::<Vec<_>>());
        let rows: Vec<Vec<&str>> = rows.filter(|row| row[1] == name).collect();
        for row in rows.iter().filter(|row| row[0] == "option") {
            expected.insert(row[2].into(), unhex(row[3]));
        }
        let uri = format!("/hs-admin/{}", target.replace(".php", ""));
        let response = if body == "-" {
            let uri = match action {
                "-" => uri,
                action => {
                    let nonce = session_nonce(&site, &cookies, action).await;
                    let clear = "DELETE FROM wp_usermeta WHERE meta_key LIKE 'wp\\_user-settings%'";
                    run_sql(&stage.db, clear.into()).await.unwrap();
                    hyscribe_db::cache::flush(&stage.db);
                    format!("{uri}&{field}={nonce}")
                }
            };
            live(&site, &uri, &cookies, None).await
        } else {
            let nonce = session_nonce(&site, &cookies, action).await;
            let form = format!("{body}&{field}={nonce}");
            live(&site, &uri, &cookies, Some(form)).await
        };
        let answer = rows.iter().find(|row| row[0] == "answer").unwrap();
        if let Some(row) = rows.iter().find(|row| row[0] == "settings") {
            let set = response.headers().get_all(header::SET_COOKIE).iter();
            let set = set.filter_map(|cookie| cookie.to_str().ok()?.split(';').next());
            let set = set.filter(|cookie| cookie.starts_with("wp-settings-1="));
            let db = hyscribe_db::Db::connect(&stage.db).await.unwrap();
            let kept = db.user_meta(1, "wp_user-settings").await.unwrap();
            let kept = String::from_utf8(kept.unwrap_or_default()).unwrap();
            let ours = [name.to_string(), kept, set.collect()];
            if ours != row[1..] {
                failures.push(format!("{ours:?}\n  php: {row:?}"));
            }
        }
        let sent = response.headers().contains_key(header::LOCATION);
        let to = sent.then(|| location(&response).to_string());
        let status = response.status().as_u16().to_string();
        let page = page_of(response).await;
        let php = hs_admin_page(&String::from_utf8(unhex(answer[4])).unwrap());
        let same = match (answer[2], body) {
            ("200", "-") => {
                let ours = shown(&page);
                let expected = shown(&php);
                with_values(expected, ours) == ours
            }
            // A refused form's page is `wp_die()`'s, compared elsewhere.
            ("403", _) if target == "widgets.php" => true,
            _ => php == page,
        };
        if status != answer[2] || to.unwrap_or_default() != hs(answer[3]) || !same {
            failures.push(format!("{name}: {status} {page:.400}\n  php: {php:.400}"));
        }
        for (option, value) in widgets(&stage.writer).await {
            let php = expected.get(&option).cloned().unwrap_or_default();
            if value != php {
                failures.push(format!(
                    "{name}: {option}\n  ours: {}\n  php:  {}",
                    String::from_utf8_lossy(&value),
                    String::from_utf8_lossy(&php)
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(compared, count);
}

/// What `handler` answers `post` over `state`, once every statement short
/// of it has failed, each failure rolled back and none kept.
async fn acted<T: Mailed>(
    stage: &Stage,
    sent: (&str, &str),
    handler: Handler<T>,
) -> Result<T, Error> {
    // The site reads its options as it loads.
    stage.set(sent.0).await;
    let db = hyscribe_db::Db::connect(&stage.db).await.unwrap();
    let site = crate::Site::load(db, None, None).await.unwrap();
    acted_on(&Arc::new(site), stage, sent, handler).await
}

/// [`acted`] on `site`.
async fn acted_on<T: Mailed>(
    site: &Arc<crate::Site>,
    stage: &Stage,
    (state, post): (&str, &str),
    handler: Handler<T>,
) -> Result<T, Error> {
    stage.set(state).await;
    let reads = LoginReads::new(site, Handle::current(), 0);
    let admin = admin(site, &reads);
    let nonce = read(|| PageSite::nonce(&admin, "update-widget"));
    let post = fields(&post.replace("%nonce%", &nonce));
    let asked = asked("/hs-admin/widgets", &[], &post);
    settled(async |budget| {
        let mut write = stage.writer.begin().await;
        if let Ok(write) = &mut write {
            write.fail_after(budget);
        }
        act(write, handler, &asked, &admin).await
    })
    .await
}

/// Every statement of a save can fail, and what PHP dies on, or a widget
/// form not ported, is answered as not ported with nothing kept.
#[tokio::test(flavor = "multi_thread")]
async fn saves_fail_whole() {
    let _saves = SAVES.lock().await;
    let stage = Stage::new().await;
    let moved = "widget-id=block-2&id_base=block&multi_number=2&sidebar=sidebar-1&widget-block[2][content]=x";
    let removed = "widget-id=block-2&id_base=block&sidebar=sidebar-1&removewidget=1";
    for post in [moved, removed] {
        let saved = acted(&stage, ("saves-gone", post), save_form).await;
        assert!(saved.is_ok(), "{post}");
    }
    // A position at the end of the integers puts the widget first.
    let deleted = "widget-id=block-2&id_base=block&sidebar=sidebar-1&delete_widget=1";
    let form = "widget-id=block-2&id_base=block&sidebar=sidebar-1&widget-block[2][content]=x";
    let least = format!("{form}&sidebar-1_position={}", i64::MIN);
    assert!(acted(&stage, ("-", &least), save).await.is_ok());
    let feedless = "widget-id=rss-2&id_base=rss&sidebar=sidebar-1&widget-rss[2][title]=x";
    for post in [deleted, form, feedless] {
        assert!(acted(&stage, ("-", post), save).await.is_ok(), "{post}");
    }
    // Settings that are text hold no address to compare.
    let feed = "widget-id=rss-2&id_base=rss&sidebar=x&widget-rss[2][url]=http://nowhere.invalid/";
    let saved = acted(&stage, ("saves-text", feed), save).await;
    assert!(saved.is_ok());
    let inactive = "removeinactivewidgets=1";
    assert!(
        acted(&stage, ("w84three", inactive), clear_form)
            .await
            .is_ok()
    );
    assert!(acted(&stage, ("w84all", ""), delete_inactive).await.is_ok());
    let dragged = "sidebars[sidebar-1]=widget-1_block-2";
    assert!(acted(&stage, ("-", dragged), order).await.is_ok());

    let unported = |answer: Result<(), Error>| matches!(answer, Err(Error::Unported(_)));
    for (state, post) in [
        ("-", "widget-id=block-2&id_base=block&sidebar[]=x"),
        (
            "-",
            "widget-id=block-2&id_base=block&sidebar=sidebar-1&widget-block[2]=x",
        ),
        (
            "-",
            "widget-id=rss-2&id_base=rss&sidebar=sidebar-1&widget-rss[2][url][]=x",
        ),
        // A sidebar that is not a list of widgets.
        (
            "saves-text",
            "widget-id=block-2&id_base=block&sidebar=sidebar-1&delete_widget=1",
        ),
        (
            "saves-string",
            "widget-id=block-2&id_base=block&sidebar=sidebar-1&multi_number=2",
        ),
    ] {
        let answer = acted(&stage, (state, post), save_form).await;
        assert!(unported(answer.map(drop)), "{post}");
        let answer = acted(&stage, (state, post), save).await;
        assert!(unported(answer.map(drop)), "{post}");
    }
    let array = "sidebars[sidebar-1][]=widget-1_block-2";
    assert!(unported(acted(&stage, ("-", array), order).await.map(drop)));
}

/// The hooks fire with PHP's arguments, `widget_update_callback` changes
/// what is stored, and its `false` keeps the old instance.
#[tokio::test(flavor = "multi_thread")]
async fn the_hooks_are_php_s() {
    let _saves = SAVES.lock().await;
    let stage = Stage::new().await;
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let content = |content: &str| {
        let content = (Key::String(b"content".to_vec()), text(content));
        Value::Array(vec![content])
    };
    let post = "widget-id=block-2&id_base=block&sidebar=sidebar-1&add_new=1&widget-block[2][content]=%3Cp%20onclick%3Dx%3Enew%3C/p%3E";
    let filtered = |answer: Value| async {
        let recorder = Recorder::new(&[("widget_update_callback", answer)], &[]);
        let dispatch: Arc<dyn Dispatch> = recorder.clone();
        let saved = within(Some(dispatch), acted(&stage, ("-", post), save)).await;
        assert_eq!(saved.unwrap(), Ajax::Text(String::new()));
        let stored = widgets(&stage.writer).await.remove("widget_block").unwrap();
        (recorder.fired(), String::from_utf8(stored).unwrap())
    };
    let (fired, stored) = filtered(content("theirs")).await;
    let old = "<!-- wp:search /-->";
    let args = vec![content("<p onclick=x>new</p>"), content(old), text("block")];
    let update = ("widget_update_callback".into(), content("<p>new</p>"), args);
    assert!(fired.contains(&update), "{fired:?}");
    for hook in ["load-widgets.php", "widgets.php", "sidebar_admin_setup"] {
        assert!(
            fired.contains(&(hook.into(), Value::Null, vec![])),
            "{hook}"
        );
    }
    let start = |instance: &Value| {
        let instance = String::from_utf8(encode(instance)).unwrap();
        format!("a:6:{{i:2;{instance}")
    };
    assert!(stored.starts_with(&start(&content("theirs"))), "{stored}");
    let (_, stored) = filtered(Value::Bool(false)).await;
    assert!(stored.starts_with(&start(&content(old))), "{stored}");

    for (post, sidebar) in [
        (
            "widget-id=block-3&id_base=block&sidebar=sidebar-1&removewidget=1",
            "form",
        ),
        (
            "widget-id=block-3&id_base=block&sidebar=sidebar-1&delete_widget=1",
            "ajax",
        ),
    ] {
        let recorder = Recorder::new(&[], &[]);
        let dispatch: Arc<dyn Dispatch> = recorder.clone();
        if sidebar == "form" {
            let done = within(Some(dispatch), acted(&stage, ("-", post), save_form)).await;
            assert!(done.is_ok());
        } else {
            let done = within(Some(dispatch), acted(&stage, ("-", post), save)).await;
            assert!(done.is_ok());
        }
        let args = vec![text("block-3"), text("sidebar-1"), text("block")];
        let fired = recorder.fired();
        assert!(fired.contains(&("delete_widget".into(), Value::Null, args)));
        let setup = ("sidebar_admin_setup".into(), Value::Null, vec![]);
        assert!(fired.contains(&setup), "{sidebar}");
    }
    let recorder = Recorder::new(&[], &[]);
    let dispatch: Arc<dyn Dispatch> = recorder.clone();
    let cleared = acted(&stage, ("-", "removeinactivewidgets=1"), clear_form);
    assert!(within(Some(dispatch), cleared).await.is_ok());
    let setup = ("sidebar_admin_setup".into(), Value::Null, vec![]);
    assert!(recorder.fired().contains(&setup));
}

/// A screen whose widgets cannot be stored is not shown as if they were:
/// a failed write answers its error, shadow mode 501.
#[tokio::test(flavor = "multi_thread")]
async fn the_screen_needs_its_sidebars_stored() {
    let _saves = SAVES.lock().await;
    let stage = Stage::new().await;
    let dir = tempfile::tempdir().unwrap();
    approved_theme(dir.path());
    let (site, cookies) = logged_in(&stage.db.name, dir.path()).await;
    stage.set("saves-gone").await;
    let site = Arc::try_unwrap(site).ok().unwrap();
    let site = site.with_extensions(&dir.path().join("plugins"), &dir.path().join("themes"));
    let site = Arc::new(site);
    let page = live(&site, "/hs-admin/widgets", &cookies, None).await;
    assert_eq!(page.status(), 501);
    // Another screen leaves them to the Widgets screen.
    let writer = Writer::open(&stage.db, Mode::Primary).await.unwrap();
    let site = Arc::try_unwrap(site).ok().unwrap().with_writer(writer);
    let site = Arc::new(site);
    let before = widgets(&stage.writer).await;
    let page = live(&site, "/hs-admin/tools", &cookies, None).await;
    assert_eq!(page.status(), 200);
    assert_eq!(widgets(&stage.writer).await, before);
    let stuck = unwritable(site, "missing_").await;
    let page = live(&stuck, "/hs-admin/widgets", &cookies, None).await;
    assert_eq!(page.status(), 500);
}

/// A block theme's screen, the block widgets editor, takes no form.
#[tokio::test(flavor = "multi_thread")]
async fn a_block_theme_s_screen_takes_no_form() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let form = Some("savewidget=1".to_string());
    let answer = live(&site, "/hs-admin/widgets", &cookies, form).await;
    assert_eq!(answer.status(), 501);
}

/// The Customizer's widget form is answered once every read of it went
/// through, and what is not ported is left out.
#[tokio::test(flavor = "multi_thread")]
async fn the_customizer_s_forms_fail_whole() {
    let _saves = SAVES.lock().await;
    let stage = Stage::new().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = themed(&stage, dir.path()).await;
    let form = "nonce=%nonce%&widget-id=archives-2&widget-archives[2][title]=x";
    let unported = |answer: Result<Ajax, Error>| matches!(answer, Err(Error::Unported(_)));
    // Without its classic theme running the site has no Widgets panel.
    let answer = acted_on(&site, &stage, ("w84all", form), customize).await;
    assert!(unported(answer));
    let site = Arc::try_unwrap(site).ok().unwrap();
    let running = crate::extensions::request(&site, "/").unwrap();
    let site = Arc::new(crate::Site {
        running: Some(running.clone()),
        ..site
    });
    running.theme.read_from(&site);
    let made = acted_on(&site, &stage, ("w84all", form), customize).await;
    assert!(made.is_ok(), "{:?}", made.err());
    for (state, post) in [
        ("-", "widget-id=archives"),
        ("-", "widget-id=block-2&id_base=block&delete_widget=1"),
        ("-", "widget-id=archives-x"),
        ("-", "widget-id=promo-2"),
        ("-", "widget-id=calendar-9"),
        ("-", "widget-id=text-2&widget-text[2]=x"),
    ] {
        let post = format!("nonce=%nonce%&{post}");
        let answer = acted_on(&site, &stage, (state, &post), customize).await;
        assert!(unported(answer), "{post}");
    }
}

/// A stored instance that is no array has no form HyScribe prints, on the
/// Widgets screen and in the Customizer, and it stays as it is.
#[tokio::test(flavor = "multi_thread")]
async fn an_instance_that_is_no_array_has_no_form() {
    let _saves = SAVES.lock().await;
    let mut stage = Stage::new().await;
    let stored = br#"a:2:{i:2;s:1:"x";s:12:"_multiwidget";i:1;}"#;
    stage.fresh.insert("widget_archives".into(), stored.into());
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = themed(&stage, dir.path()).await;
    let site = Arc::try_unwrap(site).ok().unwrap();
    let running = crate::extensions::request(&site, "/").unwrap();
    let site = Arc::new(crate::Site {
        running: Some(running.clone()),
        ..site
    });
    running.theme.read_from(&site);
    let unported = |answer: Result<Ajax, Error>| matches!(answer, Err(Error::Unported(said)) if said == "a widget form");
    let form = "widget-id=archives-2&id_base=archives&sidebar=sidebar-1";
    assert!(unported(acted_on(&site, &stage, ("-", form), save).await));
    let form = "nonce=%nonce%&widget-id=archives-2";
    let answer = acted_on(&site, &stage, ("-", form), customize).await;
    assert!(unported(answer));
    let kept = widgets(&stage.writer).await.remove("widget_archives");
    assert_eq!(kept.as_deref(), Some(&stored[..]));
}

/// The Customizer's widget action does nothing for a request without the
/// Customizer (PHP dies calling the manager it lacks), and its handler asks
/// for the nonce and the capability itself.
#[tokio::test(flavor = "multi_thread")]
async fn the_customizer_s_form_checks_who_asks() {
    let _saves = SAVES.lock().await;
    let stage = Stage::new().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = themed(&stage, dir.path()).await;
    let demoted = "UPDATE wp_usermeta SET meta_value = 'a:1:{s:10:\"subscriber\";b:1;}' \
        WHERE user_id = 1 AND meta_key = 'wp_capabilities'";
    let nonce = session_nonce(&site, &cookies, "update-widget").await;
    let form = "nonce=%nonce%&widget-id=archives-2&widget-archives[2][title]=x";
    let refused =
        |answer: Result<Ajax, Error>| matches!(answer, Ok(Ajax::Text(said)) if said == "-1");
    let unsigned = form.replace("%nonce%", "x");
    let answer = acted_on(&site, &stage, ("w84all", &unsigned), customize).await;
    assert!(refused(answer));
    for (who, cookies) in [
        ("administrator", cookies.as_str()),
        ("visitor", ""),
        ("subscriber", cookies.as_str()),
    ] {
        if who == "subscriber" {
            run_sql(&stage.db, demoted.into()).await.unwrap();
            hyscribe_db::cache::flush(&stage.db);
        }
        for signed in ["", &format!("&nonce={nonce}")] {
            let body = format!("action=update-widget&widget-id=text-2{signed}");
            let answer = live(&site, "/hs-admin/admin-ajax", cookies, Some(body)).await;
            assert_eq!(answer.status(), 400, "{who}");
            assert_eq!(page_of(answer).await, "0", "{who}");
        }
    }
    let answer = acted_on(&site, &stage, ("w84all", form), customize).await;
    assert!(refused(answer));
}

/// The class `promo`, which an extension registered, and what its
/// `update()` answers when it has a form.
pub(crate) struct Promo(pub(crate) Option<Option<Value>>);

impl Dispatch for Promo {
    fn attached(&self, _: &str) -> bool {
        false
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn widget_type(&self, id_base: &str) -> Option<hyscribe_model::hooks::ExtWidget> {
        (id_base == "promo").then(|| hyscribe_model::hooks::ExtWidget {
            id_base: "promo".into(),
            name: "Promo".into(),
            class_name: "widget_promo".into(),
            description: String::new(),
        })
    }

    fn widget_forms(&self) -> Vec<hyscribe_model::hooks::ExtWidget> {
        let own = self.widget_type("promo").filter(|_| self.0.is_some());
        own.into_iter().collect()
    }

    fn update_widget(&self, _: &str, _: [Value; 2]) -> Option<Value> {
        self.0.clone().flatten()
    }
}

/// An extension's widget without a form is not saved, never answered as
/// saved, while removing it goes through.
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_widget_s_form_is_refused() {
    let _saves = SAVES.lock().await;
    let stage = Stage::new().await;
    let dispatch: Arc<dyn Dispatch> = Arc::new(Promo(None));
    within(Some(dispatch), async {
        let form = "widget-id=promo-2&id_base=promo&sidebar=sidebar-1&widget-promo[2][x]=1";
        let refused = |answer: Result<(), Error>| matches!(answer, Err(Error::Unported(_)));
        let answer = acted(&stage, ("-", form), save_form).await;
        assert!(refused(answer.map(drop)));
        let answer = acted(&stage, ("-", form), save).await;
        assert!(refused(answer.map(drop)));
        let removed = "widget-id=promo-2&id_base=promo&sidebar=sidebar-1&removewidget=1";
        assert!(acted(&stage, ("-", removed), save_form).await.is_ok());
        // A class name that is not text names no class of any extension.
        let bytes = "widget-id=x-2&id_base=%FF&sidebar=sidebar-1&widget-x[2][a]=1";
        assert!(acted(&stage, ("-", bytes), save_form).await.is_ok());
    })
    .await;
}

/// The Customizer's Widgets panel over `reference/customize-preview/widgets.sql`,
/// then with the changeset of `reference/customize/widgets.sql` opened, as
/// `reference/customize/widgets-golden.sh` recorded PHP's.
#[tokio::test(flavor = "multi_thread")]
async fn the_customizer_s_panel_is_php_s() {
    let plugins = tempfile::tempdir().unwrap();
    panel_is_php_s(plugins.path(), &["stored", "changeset"]).await;
}

/// The panel with the test extension's widget in the sidebar beside core's.
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_s_widget_has_its_form_in_the_customizer() {
    let plugins = crate::admin::saves::plugins::tests::approved();
    panel_is_php_s(plugins.path(), &["own"]).await;
}

/// What `page` holds of the widgets, in the lines of
/// `reference/customize/widgets.php` after their case.
fn panel_lines(page: &str, sections: &[&str]) -> Vec<String> {
    let entries = |mark: &str| {
        let kept = page.lines().filter_map(|line| {
            let (id, json) = line.strip_prefix(mark)?.split_once("\"] = ")?;
            let shown = id.starts_with("widget_") || id.starts_with("sidebars_widgets");
            shown.then(|| format!("{id}\t{}", json.trim_end_matches(';')))
        });
        kept.collect::<Vec<_>>()
    };
    let var = |name: &str| {
        let (_, rest) = page.split_once(&format!("var {name} = ")).unwrap();
        rest.split(";\n").next().unwrap().to_string()
    };
    let pane = json_decode(var("_wpCustomizeSettings").as_bytes()).unwrap();
    let at = |path: [&str; 2]| pane.get_str(path[0]).and_then(|all| all.get_str(path[1]));
    let encoded = |value: &Value| text(&json_encode(value).unwrap()).replace("\\/", "/");
    let instance = |path| encoded(at(path).unwrap().get_str("instanceNumber").unwrap());
    let blogname = page
        .lines()
        .find_map(|line| line.strip_prefix("c[\"blogname\"] = "));
    let blogname = json_decode(blogname.unwrap().trim_end_matches(';').as_bytes()).unwrap();
    let (_, templates) = page.split_once("\t\t<div id=\"widgets-left\">").unwrap();
    let end = "</div><!-- #widgets-left -->";
    let templates = templates.split(end).next().unwrap();
    let templates = format!("\t\t<div id=\"widgets-left\">{templates}{end}");
    let mut seen: Vec<String> = Vec::new();
    let kinds = [("setting", "s[\""), ("control", "c[\"")];
    for (kind, mark) in kinds {
        seen.extend(entries(mark).iter().map(|entry| format!("{kind}\t{entry}")));
    }
    let number = blogname.get_str("instanceNumber").unwrap();
    let panel = encoded(at(["panels", "widgets"]).unwrap());
    seen.push(format!("panel\twidgets\t{panel}"));
    seen.extend(sections.iter().map(|section| {
        let json = encoded(at(["sections", section]).unwrap());
        format!("section\t{section}\t{json}")
    }));
    seen.extend([
        format!("instance\tpanel themes\t{}", instance(["panels", "themes"])),
        format!(
            "instance\tsection title_tagline\t{}",
            instance(["sections", "title_tagline"])
        ),
        format!("instance\tcontrol blogname\t{}", encoded(number)),
        format!("data\t-\t{}", var("_wpCustomizeWidgetsSettings")),
        format!(
            "templates\t-\t{}",
            encoded(&Value::String(templates.into_bytes()))
        ),
    ]);
    seen
}

/// Where `seen` is not what `golden` has of `case`.
fn panel_differs(case: &str, seen: &[String], golden: &str) -> Vec<String> {
    let mut failures = Vec::new();
    let php = golden
        .lines()
        .filter_map(|line| line.strip_prefix(case)?.strip_prefix('\t'));
    let php: Vec<&str> = php.collect();
    for (ours, php) in seen.iter().zip(&php) {
        let same = ours.bytes().zip(php.bytes()).take_while(|(a, b)| a == b);
        let from = same.count().saturating_sub(80);
        let near = |line: &str| {
            let line = &line.as_bytes()[from.min(line.len())..];
            String::from_utf8_lossy(&line[..line.len().min(400)]).into_owned()
        };
        if ours != php {
            failures.push(format!(
                "{case}\n  ours: {}\n  php:  {}",
                near(ours),
                near(php)
            ));
        }
    }
    assert_eq!(seen.len(), php.len(), "{case}");
    failures
}

async fn panel_is_php_s(plugins: &std::path::Path, cases: &[&str]) {
    let _saves = SAVES.lock().await;
    let stage = Stage::new().await;
    stage.set("-").await;
    if cases == ["own"] {
        stage.activate("hyscribe-test/hyscribe-test.php").await;
    }
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = themed_with(&stage, dir.path(), plugins).await;
    let sql = include_str!("../../../../../../reference/customize-preview/widgets.sql");
    run_sql(&stage.db, sql.to_string()).await.unwrap();
    hyscribe_db::cache::flush(&stage.db);
    let golden = include_str!("../../../../tests/golden/customize-widgets.tsv");
    let golden = golden.replace("/wp-admin/customize.php", "/hs-admin/customize");
    let changeset = "?changeset_uuid=c0ffee00-0000-4000-8000-000000000301";
    let mut failures = Vec::new();
    for &case in cases {
        let (query, sql) = match case {
            "changeset" => (
                changeset,
                include_str!("../../../../../../reference/customize/widgets.sql"),
            ),
            "own" => (
                "",
                include_str!("../../../../../../reference/customize/widgets-own.sql"),
            ),
            _ => ("", ""),
        };
        if !sql.is_empty() {
            run_sql(&stage.db, sql.to_string()).await.unwrap();
            hyscribe_db::cache::flush(&stage.db);
        }
        let uri = format!("/hs-admin/customize{query}");
        let answer = live(&site, &uri, &cookies, None).await;
        assert_eq!(answer.status(), 200, "{case}");
        let page = page_of(answer).await;
        let seen = panel_lines(&page, &["sidebar-widgets-sidebar-1"]);
        failures.extend(panel_differs(case, &seen, &golden));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The first save of an extension's widget makes its option as PHP does
/// when it registers the class; an `update()` that did not run, or answers
/// neither an instance nor `false`, keeps nothing.
#[tokio::test(flavor = "multi_thread")]
async fn the_first_save_of_an_extension_s_widget_makes_its_option() {
    let _saves = SAVES.lock().await;
    let stage = Stage::new().await;
    let form = "widget-id=promo-2&id_base=promo&sidebar=sidebar-1&widget-promo[2][x]=1";
    let one = Value::Array(vec![(Key::Int(0), Value::Int(1))]);
    for (answer, stored) in [
        (
            Some(one),
            Some("a:2:{i:2;a:1:{i:0;i:1;}s:12:\"_multiwidget\";i:1;}"),
        ),
        (
            Some(Value::Bool(false)),
            Some("a:1:{s:12:\"_multiwidget\";i:1;}"),
        ),
        (Some(Value::Int(1)), None),
        (None, None),
    ] {
        let dispatch: Arc<dyn Dispatch> = Arc::new(Promo(Some(answer)));
        within(Some(dispatch), async {
            let saved = acted(&stage, ("-", form), save_form).await;
            assert_eq!(saved.is_ok(), stored.is_some());
            let options = widgets(&stage.writer).await;
            let ours = options.get("widget_promo").cloned();
            assert_eq!(ours, stored.map(|text| text.as_bytes().to_vec()));
        })
        .await;
    }
}

/// Deleting the widget of an extension without its form is answered as any
/// other's is: only a save needs the form.
#[tokio::test(flavor = "multi_thread")]
async fn a_widget_without_its_form_is_deleted() {
    let _saves = SAVES.lock().await;
    let stage = Stage::new().await;
    let dispatch: Arc<dyn Dispatch> = Arc::new(Promo(None));
    within(Some(dispatch), async {
        let gone = "widget-id=promo-2&id_base=promo&sidebar=sidebar-1&delete_widget=1";
        let answer = acted(&stage, ("-", gone), save).await;
        assert!(!matches!(answer, Err(Error::Unported(_))));
    })
    .await;
}

/// The Customizer changes no widget an extension registered without a form.
#[tokio::test(flavor = "multi_thread")]
async fn a_widget_without_its_form_is_not_customized() {
    let _saves = SAVES.lock().await;
    let stage = Stage::new().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = themed(&stage, dir.path()).await;
    let site = Arc::try_unwrap(site).ok().unwrap();
    let running = crate::extensions::request(&site, "/").unwrap();
    let site = Arc::new(crate::Site {
        running: Some(running.clone()),
        ..site
    });
    running.theme.read_from(&site);
    let dispatch: Arc<dyn Dispatch> = Arc::new(Promo(None));
    within(Some(dispatch), async {
        let form = "nonce=%nonce%&widget-id=promo-2&widget-promo[2][title]=x";
        let answer = acted_on(&site, &stage, ("w84all", form), customize).await;
        let Err(Error::Unported(why)) = answer else {
            panic!("a widget without its form was changed");
        };
        assert_eq!(why, "a widget registered without its form");
    })
    .await;
}

/// Only core's RSS widget has its `url` fetched: an extension's field of
/// that name is its own.
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_s_widget_fetches_no_address() {
    use hyscribe_render::outbound::MAX_FETCHES;

    let _saves = SAVES.lock().await;
    let stage = Stage::new().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = themed(&stage, dir.path()).await;
    let site = Arc::try_unwrap(site).ok().unwrap();
    let client = hyscribe_fetch::Client::new(
        hyscribe_fetch::RootCertStore::empty(),
        Arc::new(crate::rest::tests::url_details::Pages::default()),
        Arc::new(()),
    );
    let site = site
        .with_fetch(Some(client))
        .with_feed_hosts(&["nowhere.invalid".to_string()]);
    let running = crate::extensions::request(&site, "/").unwrap();
    let site = Arc::new(crate::Site {
        running: Some(running.clone()),
        ..site
    });
    running.theme.read_from(&site);
    let dispatch: Arc<dyn Dispatch> = Arc::new(Promo(Some(None)));
    within(Some(dispatch), async {
        let sent = |base: &str| {
            // One of each widget's own, as a failed fetch is not made again.
            let url = format!("http://nowhere.invalid/{base}");
            format!("nonce=%nonce%&widget-id={base}-3&widget-{base}[3][url]={url}")
        };
        let answer = acted_on(&site, &stage, ("w84all", &sent("promo")), customize).await;
        let Err(Error::Unported(why)) = answer else {
            panic!("a widget that keeps no instance was saved");
        };
        assert_eq!(why, "an extension's widget that keeps no instance");
        let answer = acted_on(&site, &stage, ("w84all", &sent("rss")), customize).await;
        assert!(answer.is_ok());
        let left = std::iter::from_fn(|| site.fetches.count().then_some(())).count();
        assert_eq!(left, MAX_FETCHES - 1);
    })
    .await;
}

/// The Customizer of a package theme whose sidebars the block editor edits,
/// the panel's data and the whole page
/// (`reference/package-themes/customize-widgets.sh`).
#[tokio::test(flavor = "multi_thread")]
async fn the_block_editor_edits_widgets_in_the_customizer() {
    let _saves = SAVES.lock().await;
    let golden = include_str!("../../../../tests/golden/customize-block-widgets.tsv");
    let hs = golden.replace("/wp-admin/customize.php", "/hs-admin/customize");
    let stored = include_str!("../../../../../../reference/customize-preview/widgets.sql");
    let changeset = include_str!("../../../../../../reference/customize/widgets.sql");
    let handle = Handle::current();
    let mut failures = Vec::new();
    for (case, query, sql) in [
        ("installed", "", String::new()),
        ("stored", "", stored.to_string()),
        (
            "changeset",
            "?changeset_uuid=c0ffee00-0000-4000-8000-000000000301",
            [stored, changeset].concat(),
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        // PHP's theme adds nothing to the Customizer.
        let bare =
            "INSERT INTO wp_options (option_name, option_value) VALUES ('ext_note', 'bare');";
        let site = packages::serving(dir.path(), "hs-widgets", &(sql + bare)).await;
        let limits = hyscribe_config::ImageLimits::default();
        let uploads = crate::Uploads::new(dir.path().join("uploads"), 2 << 20, limits);
        let site = Arc::new(salted(site).with_uploads(uploads));
        let handle = handle.clone();
        let answer = tokio::task::spawn_blocking(move || {
            let reads = LoginReads::new(&site, handle, crate::now());
            let admin = admin(&site, &reads);
            let origin = "http://127.0.0.1:8081";
            let uri = format!("/hs-admin/customize{query}");
            let url = format!("{origin}{uri}");
            let path = "/hs-admin/customize";
            crate::admin::screen(
                &admin,
                path,
                &uri,
                &url,
                origin,
                &hyscribe_admin::admin_bar::Browser::default(),
            )
            .unwrap()
        });
        let page = page_of(answer.await.unwrap()).await;
        let sections = ["sidebar-widgets-sidebar-1", "sidebar-widgets-sidebar-2"];
        let seen = panel_lines(&page, &sections);
        let (rows, whole): (Vec<&str>, Vec<&str>) =
            hs.lines().partition(|line| !line.contains("\tpage\t-\t"));
        failures.extend(panel_differs(case, &seen, &rows.join("\n")));
        let page = customize_masked(&page, query);
        let php = format!("{case}\tpage\t-\tsha256:");
        let php = whole.iter().find_map(|line| line.strip_prefix(&php));
        let folder = "customize-block-widgets";
        let differs = page_differs((folder, case), &page, php.unwrap());
        failures.extend(differs.map(|differs| format!("{case}: {differs}")));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
