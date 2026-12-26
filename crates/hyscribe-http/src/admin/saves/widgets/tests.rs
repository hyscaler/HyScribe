// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Widgets screen's saves against PHP's answers and the options it
//! leaves (`reference/widgets/saves-golden.sh`), on a site whose active
//! theme is the test theme.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::http::header;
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
    SAVES, location, logged_in, page_of, session_nonce, unwritable, with_values,
};
use crate::login::LoginReads;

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
}

/// The test theme installed in `dir` and approved.
fn approved_theme(dir: &std::path::Path) {
    install_theme(dir);
    let slug = "hyscribe-theme";
    let found = hyscribe_ext::installed::theme(&dir.join("themes"), slug, slug);
    hyscribe_ext::installed::approve(&found.unwrap()).unwrap();
}

/// The answer to a view of `uri`, or to `form` posted to it, through the
/// router that reloads the site and runs its theme.
async fn live(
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

/// Every save of `reference/widgets/saves.list` answers as PHP does and
/// leaves the widgets' options PHP leaves, byte for byte, and so does the
/// screen's view.
#[tokio::test(flavor = "multi_thread")]
async fn every_save_is_php_s() {
    let plugins = tempfile::tempdir().unwrap();
    saves_are_php_s((CASES, GOLDEN), (plugins.path(), None), 100).await;
}

/// The widget of the test extension on the screen, in its form without
/// JavaScript and saved, as PHP serves the plugin it stands in for.
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_s_widget_is_saved_as_php_saves_it() {
    let golden = include_str!("../../../../tests/golden/widget-saves-own.tsv");
    let cases = include_str!("../../../../../../reference/widgets/own.list");
    let plugins = crate::admin::saves::plugins::tests::approved();
    let active = Some("hyscribe-test/hyscribe-test.php");
    saves_are_php_s((cases, golden), (plugins.path(), active), 13).await;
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
        let item = (Key::Int(0), Value::String(plugin.as_bytes().to_vec()));
        let value = hyscribe_phpser::bin2hex(&encode(&Value::Array(vec![item])));
        let sql = format!(
            "UPDATE wp_options SET option_value = UNHEX('{value}') \
             WHERE option_name = 'active_plugins'"
        );
        run_sql(&stage.db, sql).await.unwrap();
        hyscribe_db::cache::flush(&stage.db);
    }
    let dir = tempfile::tempdir().unwrap();
    approved_theme(dir.path());
    let (site, cookies) = logged_in(&stage.db.name, dir.path()).await;
    let site = Arc::try_unwrap(site).ok().unwrap();
    let writer = Writer::open(&stage.db, Mode::Primary).await.unwrap();
    let site = site.with_writer(writer);
    let site = Arc::new(site.with_extensions(plugins, &dir.path().join("themes")));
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
                // `saves-golden.sh` left the new widget's nonce unmasked.
                let expected = if name == "own-add-new" {
                    let from = "value=\"ded9d7b594\"";
                    let to = "value=\"%nonce:save-delete-widget-ext_widget-3%\"";
                    shown(&php).replace(from, to)
                } else {
                    shown(&php).to_string()
                };
                with_values(&expected, ours) == ours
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
    (state, post): (&str, &str),
    handler: Handler<T>,
) -> Result<T, Error> {
    stage.set(state).await;
    let site = Arc::new(
        crate::Site::load(
            hyscribe_db::Db::connect(&stage.db).await.unwrap(),
            None,
            None,
        )
        .await
        .unwrap(),
    );
    let reads = LoginReads::new(&site, Handle::current(), 0);
    let admin = admin(&site, &reads);
    let post = fields(post);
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
    // A text widget whose form sniffs its markup, before anything is kept.
    let before = stage.set("saves-odd").await;
    let sniffed = "widget-id=text-2&id_base=text&widget_number=2&sidebar=sidebar-1&widget-text[2][text]=%3Cb%3Ex%3C%2Fb%3E";
    let answer = acted(&stage, ("saves-odd", sniffed), save).await;
    assert!(unported(answer.map(drop)));
    assert_eq!(widgets(&stage.writer).await, before);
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

/// The class `promo`, which an extension registered, and what its
/// `update()` answers when it has a form.
struct Promo(Option<Option<Value>>);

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
