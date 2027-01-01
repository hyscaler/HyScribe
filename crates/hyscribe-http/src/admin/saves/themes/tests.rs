// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Themes screen's activation against what PHP answers
//! (`reference/admin-saves/cases.list`), on a copy of the fixture its writer
//! writes, and the next load's follow-ups on a site that switched theme.

use std::sync::Arc;

use hyscribe_config::Mode;
use hyscribe_db::{Connection, Write, Writer};
use hyscribe_phpser::{Key, Value};
use hyscribe_testkit::writes::check_writes;
use hyscribe_testkit::{fixture_database, hs_admin_page, unhex};
use hyscribe_write::options::{delete_option, update_option};

use super::follow_up;
use hyscribe_write::themes::Registered;

use crate::admin::saves::posts::tests::unnonced;
use crate::admin::saves::tests::{
    AFTER, ANSWERS, CASES, Request, SITE, answered, case_row, hs, redirected, settled, turn, writer,
};
use crate::admin::tests::{SAVES, location, logged_in, page_of, send, session_nonce, unwritable};

/// The database the answers are compared on: `wordpress_saves` loaded with
/// the fixture.
async fn copy() -> hyscribe_config::Database {
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    db
}

/// `text` with the ten characters after each `_wpnonce=` of `to` where
/// `from` has its own.
fn nonces_of(from: &str, to: &str) -> String {
    let at = |text: &str| text.find("_wpnonce=").map(|at| at + 9);
    match (at(from), at(to)) {
        (Some(php), Some(ours)) => format!(
            "{}{}{}",
            from.get(..php).unwrap(),
            to.get(ours..ours + 10).unwrap(),
            nonces_of(from.get(php + 10..).unwrap(), to.get(ours + 10..).unwrap())
        ),
        _ => from.to_string(),
    }
}

/// `text` with the age of each overdue automatic update masked.
fn unaged(text: &str) -> String {
    const OVERDUE: &str = "Automatic update overdue by ";
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(OVERDUE) {
        let after = rest.get(at + OVERDUE.len()..).unwrap();
        out.push_str(rest.get(..at + OVERDUE.len()).unwrap());
        out.push_str("%age%");
        rest = after.get(after.find('.').unwrap()..).unwrap();
    }
    out.push_str(rest);
    out
}

/// A site on `wordpress_saves`, loaded afresh, logged in, in primary mode.
async fn site(dir: &std::path::Path) -> (Arc<crate::Site>, String) {
    let config = copy().await;
    let (site, cookies) = logged_in(hyscribe_testkit::saves::name(), dir).await;
    let writer = Writer::open(&config, Mode::Primary).await.unwrap();
    let site = Arc::try_unwrap(site).ok().unwrap().with_writer(writer);
    (Arc::new(site), cookies)
}

/// Each activation of `reference/admin-saves/cases.list` answers as PHP
/// does, and the Themes screen after it, on the next load, is PHP's.
#[tokio::test(flavor = "multi_thread")]
async fn the_activations_answer_as_php() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    for case in [
        "themes-activate-tt4",
        "themes-activate-tt3",
        "themes-activate-kid",
        "themes-activate-active",
        "themes-activate-missing",
    ] {
        let (site, cookies) = site(dir.path()).await;
        let [_, _, target, _, action, field, ..] = case_row(CASES, case).unwrap()[..] else {
            panic!("{case}");
        };
        let nonce = session_nonce(&site, &cookies, action).await;
        let uri = format!("/hs-admin/{}&{field}={nonce}", hs(target));
        let response = send(&site, "GET", &uri, &cookies, None).await;
        let [_, status, php_location, php_body] = case_row(ANSWERS, case).unwrap()[..] else {
            panic!("{case}");
        };
        assert_eq!(response.status().as_str(), status, "{case}");
        let ours = (response
            .headers()
            .get(axum::http::header::LOCATION)
            .is_some())
        .then(|| location(&response).to_string());
        let php = hs(&nonces_of(php_location, &format!("_wpnonce={nonce}")));
        assert_eq!(ours.as_deref().unwrap_or_default(), php, "{case}");
        let php = hs_admin_page(&String::from_utf8(unhex(php_body)).unwrap());
        assert_eq!(page_of(response).await, php, "{case}");
        let Some(to) = ours else {
            continue;
        };
        let [_, status, php_body] = case_row(AFTER, case).unwrap()[..] else {
            panic!("{case}");
        };
        let now = crate::admin::saves::themes::checked(site.reloaded().await.unwrap()).await;
        assert!(
            now.options
                .get("theme_switched")
                .is_none_or(|v| v.is_empty())
        );
        let response = send(
            &Arc::new(now),
            "GET",
            to.trim_start_matches(SITE),
            &cookies,
            None,
        )
        .await;
        assert_eq!(response.status().as_str(), status, "{case}");
        let php = hs_admin_page(&String::from_utf8(unhex(php_body)).unwrap());
        let page = page_of(response).await;
        // Times, like nonces, are ten digits; the overdue update's age is
        // counted from the clock, so it grows after recording.
        let php = unaged(&unnonced(&php).replace("%time%", "%nonce%"));
        let page = unaged(&unnonced(&page));
        let at = page.bytes().zip(php.bytes()).position(|(a, b)| a != b);
        let near = |text: &str| {
            text.get(at.unwrap_or(0).saturating_sub(100)..)
                .unwrap_or_default()
                .chars()
                .take(300)
                .collect::<String>()
        };
        assert!(
            page == php,
            "{case}\n  php:  {:?}\n  ours: {:?}",
            near(&php),
            near(&page)
        );
    }
}

/// What a site that never switched, one without a writer, one on a theme it
/// does not have, and one whose database takes no write, is as it was.
#[tokio::test(flavor = "multi_thread")]
async fn the_next_load_leaves_other_sites_alone() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = site(dir.path()).await;
    let site = Arc::try_unwrap(site).ok().unwrap();
    let switched = |site: &crate::Site, value: &str| {
        let mut options = site.options.clone();
        Arc::make_mut(&mut options).insert("theme_switched".into(), value.as_bytes().to_vec());
        options
    };
    for value in ["", "0"] {
        let mut idle = site.reloaded().await.unwrap();
        idle.options = switched(&site, value);
        let idle = crate::admin::saves::themes::checked(idle).await;
        assert_eq!(
            idle.options.get("theme_switched").unwrap(),
            value.as_bytes()
        );
    }
    // Another theme than the embedded ones.
    let mut foreign = site.reloaded().await.unwrap();
    foreign.options = switched(&site, "twentytwentyfour");
    Arc::make_mut(&mut foreign.options).insert("stylesheet".into(), b"gone".to_vec());
    let foreign = crate::admin::saves::themes::checked(foreign).await;
    assert_eq!(
        foreign.options.get("theme_switched").unwrap(),
        b"twentytwentyfour"
    );
    // No writer.
    let mut shadow = site.reloaded().await.unwrap();
    shadow.writer = None;
    shadow.options = switched(&site, "twentytwentyfour");
    let shadow = crate::admin::saves::themes::checked(shadow).await;
    assert_eq!(
        shadow.options.get("theme_switched").unwrap(),
        b"twentytwentyfour"
    );
    // A database that takes no write.
    let site = unwritable(Arc::new(site), "missing_").await;
    let mut stuck = site.reloaded().await.unwrap();
    stuck.options = switched(&site, "twentytwentyfour");
    let stuck = crate::admin::saves::themes::checked(stuck).await;
    assert_eq!(
        stuck.options.get("theme_switched").unwrap(),
        b"twentytwentyfour"
    );
}

/// The site every oracle case starts from (`$themes_base`): no pattern
/// cache, and the mods PHP's first page view writes.
async fn base(write: &mut Write<'_>) {
    for prefix in [
        "_site_transient_wp_theme_files_patterns-",
        "_site_transient_timeout_wp_theme_files_patterns-",
    ] {
        for (name, _) in write.options_starting(prefix).await.unwrap() {
            delete_option(write, &name).await.unwrap();
        }
    }
    delete_option(write, "theme_mods_twentytwentyfive")
        .await
        .unwrap();
    let css = (Key::String(b"custom_css_post_id".to_vec()), Value::Int(-1));
    let mods = Value::Array(vec![css]);
    update_option(write, "theme_mods_twentytwentyfive", &mods, None)
        .await
        .unwrap();
}

/// The next load's follow-up writes PHP's rows, as one action, every
/// statement of it can fail, and it does nothing once the switch is done.
#[tokio::test(flavor = "multi_thread")]
async fn the_follow_up_writes_php_s_rows() {
    let _turn = turn().await;
    let writer = writer().await;
    let (four, five) = (
        ("twentytwentyfour", "Twenty Twenty-Four"),
        ("twentytwentyfive", "Twenty Twenty-Five"),
    );
    let setup = async |conn: &mut Connection| {
        let mut write = writer.begin_on(conn).await.unwrap();
        base(&mut write).await;
        let none = Some(Value::Array(Vec::new()));
        hyscribe_write::themes::switch_theme(&mut write, four, four.0, five, none)
            .await
            .unwrap();
        write.commit().await.unwrap();
        Ok::<(), String>(())
    };
    let action = async |conn: &mut Connection, ()| {
        let done = settled(async |budget| {
            let mut write = writer.begin_on(conn).await?;
            write.fail_after(budget);
            follow_up(&mut write, four, Registered::default(), None).await?;
            write.commit().await.map_err(hyscribe_write::Error::from)
        })
        .await;
        done.map_err(|err| format!("{err:?}"))?;
        // The switch is done: the next load has nothing to do.
        let mut write = writer.begin_on(conn).await.map_err(|err| err.to_string())?;
        let again = follow_up(&mut write, four, Registered::default(), None).await;
        again.map_err(|err| format!("{err:?}"))
    };
    let golden = "admin-themes-next-load-twentytwentyfour";
    check_writes(&fixture_database(), golden, setup, action)
        .await
        .unwrap();
}

/// The activation writes PHP's rows, as one action, and every statement of
/// it can fail: nothing is kept then.
#[tokio::test(flavor = "multi_thread")]
async fn the_activation_writes_php_s_rows() {
    let _turn = turn().await;
    let writer = writer().await;
    let request = Request {
        screen: "themes",
        action: b"activate",
        get: "action=activate&stylesheet=twentytwentyfour",
        post: "",
        user: 1,
    };
    let setup = async |conn: &mut Connection| {
        let mut write = writer.begin_on(conn).await.unwrap();
        base(&mut write).await;
        write.commit().await.unwrap();
        Ok::<(), String>(())
    };
    let action = async |conn: &mut Connection, ()| {
        let to = redirected(&writer, conn, &request).await;
        assert_eq!(to, format!("{SITE}/hs-admin/themes?activated=true"));
        Ok(())
    };
    let report = check_writes(
        &fixture_database(),
        "admin-themes-activate-twentytwentyfour",
        setup,
        action,
    )
    .await;
    report.unwrap();
}

/// A theme the site does not have is refused as PHP refuses it.
#[tokio::test(flavor = "multi_thread")]
async fn themes_that_do_not_exist_are_refused() {
    use hyscribe_admin::posts::Answer;
    let _turn = turn().await;
    let writer = writer().await;
    let _ = check_writes(
        &fixture_database(),
        "admin-themes-activate-twentytwentyfour",
        async |_: &mut Connection| Ok::<(), String>(()),
        async |conn: &mut Connection, ()| {
            let missing = Request {
                screen: "themes",
                action: b"activate",
                get: "action=activate&stylesheet=nope",
                post: "",
                user: 1,
            };
            let died = answered(&writer, conn, &missing).await;
            assert!(
                matches!(died, Ok(Answer::Denied(message)) if message.contains("does not exist"))
            );
            Ok(())
        },
    )
    .await;
}

/// A value of `option` as `conn` reads it inside its transaction.
async fn stored(conn: &mut Connection, option: &str) -> Option<(String, String)> {
    let read = "SELECT option_value, autoload FROM wp_options WHERE option_name = ?";
    sqlx::query_as(read)
        .bind(option)
        .fetch_optional(conn)
        .await
        .unwrap()
}

/// A switch from a theme the site does not have completes as PHP's
/// `switch_theme()` does for an `$old_theme` whose name is its stylesheet:
/// `theme_switched` holds the slug, its mods stay out of the autoload, and
/// the next load runs `after_switch_theme` with the slug as the old name.
/// One whose stylesheet is empty, odd, or a folder the site cannot read is
/// not ported.
#[tokio::test(flavor = "multi_thread")]
async fn a_switch_from_a_missing_theme_completes() {
    let _turn = turn().await;
    let writer = writer().await;
    let _ = check_writes(
        &fixture_database(),
        "admin-themes-activate-twentytwentyfour",
        async |_: &mut Connection| Ok::<(), String>(()),
        async |conn: &mut Connection, ()| {
            let from = async |conn: &mut Connection, old: &str| {
                let mut write = writer.begin_on(conn).await.unwrap();
                let old = Value::String(old.as_bytes().to_vec());
                update_option(&mut write, "stylesheet", &old, None)
                    .await
                    .unwrap();
                write.commit().await.unwrap();
                let request = Request {
                    screen: "themes",
                    action: b"activate",
                    get: "action=activate&stylesheet=twentytwentyfour",
                    post: "",
                    user: 1,
                };
                answered(&writer, conn, &request).await
            };
            for odd in ["", ".hidden", "a/b", "a\\b"] {
                let refused = from(conn, odd).await;
                assert!(matches!(refused, Err(hyscribe_write::Error::Unported(_))));
            }
            // A missing theme is no block theme: the sidebars it keeps are not passed on.
            let kept =
                b"a:1:{s:19:\"wp_classic_sidebars\";a:1:{i:0;a:1:{s:2:\"id\";s:4:\"side\";}}}";
            let kept = hyscribe_phpser::unserialize(kept).unwrap();
            let mut write = writer.begin_on(conn).await.unwrap();
            update_option(&mut write, "theme_mods_gone", &kept, None)
                .await
                .unwrap();
            write.commit().await.unwrap();
            let done = from(conn, "gone").await;
            assert!(matches!(
                done,
                Ok(hyscribe_admin::posts::Answer::Redirect(_))
            ));
            assert_eq!(active(conn).await, "twentytwentyfour");
            let switched = stored(conn, "theme_switched").await;
            assert_eq!(switched.unwrap().0, "gone");
            let (mods, autoload) = stored(conn, "theme_mods_gone").await.unwrap();
            assert!(mods.contains("sidebars_widgets"));
            assert_eq!(autoload, "off");
            let (mods, _) = stored(conn, "theme_mods_twentytwentyfour").await.unwrap();
            assert!(
                mods.contains("s:19:\"wp_classic_sidebars\";a:0:{}"),
                "{mods}"
            );
            let current = stored(conn, "current_theme").await;
            assert_eq!(current.unwrap().0, "Twenty Twenty-Four");
            Ok(())
        },
    )
    .await;
}

/// A stylesheet that is not text names no theme, with or without a folder.
#[test]
fn a_stylesheet_that_is_not_text_is_no_theme() {
    assert!(super::gone(None, b"\xff\xfe").is_none());
    assert!(super::gone(None, b"gone").is_some());
}

/// A folder under `themes/` whose `style.css` reads but that is not a theme
/// the site can run is a theme PHP knows by its header, so a switch from it
/// is not ported. One whose `style.css` cannot be read is a theme with
/// errors, named by its stylesheet, as a missing one: PHP's `themes.php`
/// checks only the theme switched to, so the switch completes.
#[tokio::test(flavor = "multi_thread")]
async fn a_switch_from_a_damaged_folder_completes_unless_its_header_reads() {
    let _turn = turn().await;
    let writer = writer().await;
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("themes/broken")).unwrap();
    std::fs::create_dir_all(dir.path().join("themes/header/public")).unwrap();
    let header = "/*\nTheme Name: Header\n*/\n";
    std::fs::write(dir.path().join("themes/header/public/style.css"), header).unwrap();
    std::fs::create_dir_all(dir.path().join("plugins")).unwrap();
    let runtime =
        hyscribe_ext::Runtime::new(&dir.path().join("plugins"), &dir.path().join("themes"));
    let site = crate::admin::saves::tests::unread::Unread(
        hyscribe_config::Constants::default(),
        false,
        Some(runtime),
        None,
    );
    let handler = crate::admin::saves::handler("themes", b"activate").unwrap();
    let _ = check_writes(
        &fixture_database(),
        "admin-themes-activate-twentytwentyfour",
        async |_: &mut Connection| Ok::<(), String>(()),
        async |conn: &mut Connection, ()| {
            for (slug, ported) in [("header", false), ("broken", true), ("absent", true)] {
                let mut write = writer.begin_on(conn).await.unwrap();
                let old = Value::String(slug.as_bytes().to_vec());
                update_option(&mut write, "stylesheet", &old, None)
                    .await
                    .unwrap();
                write.commit().await.unwrap();
                let get = "action=activate&stylesheet=twentytwentyfour";
                let get = crate::admin::saves::tests::fields(get);
                let asked = hyscribe_admin::actions::Asked {
                    user: 1,
                    form: None,
                    ..crate::admin::saves::tests::asked("/hs-admin/", &get, &[])
                };
                let answer =
                    crate::admin::saves::tests::acted(&writer, conn, (handler, &site), &asked)
                        .await;
                assert_eq!(answer.is_ok(), ported, "{slug:?}");
                if ported {
                    assert_eq!(active(conn).await, "twentytwentyfour");
                    let switched = stored(conn, "theme_switched").await;
                    assert_eq!(switched.unwrap().0, slug);
                }
            }
            Ok(())
        },
    )
    .await;
}

/// A theme switch shows to the next read of the active theme.
#[tokio::test(flavor = "multi_thread")]
async fn a_theme_switch_shows_to_the_next_read() {
    let saves = super::super::tests::Scratch::load().await;
    let mut write = saves.writer.begin().await.unwrap();
    base(&mut write).await;
    write.commit().await.unwrap();
    let active = async || saves.db.option("stylesheet").await.unwrap();
    let get = "action=activate&stylesheet=twentytwentyfour";
    let handler = crate::admin::saves::handler("themes", b"activate").unwrap();
    let site = &crate::admin::saves::tests::unread::Unread::default();
    let (was, now) =
        hyscribe_testkit::cache::through(&saves.db, active, saves.run((handler, site), (get, "")))
            .await;
    assert_eq!(now.as_deref(), Some(&b"twentytwentyfour"[..]));
    assert_ne!(was, now);
}

/// The test theme package installed in `dir`'s themes folder, its
/// `style.css` that of the classic theme it stands in for in the oracle.
pub(in crate::admin::saves) fn install_theme(dir: &std::path::Path) {
    let folder = dir.join("themes/hyscribe-theme");
    std::fs::create_dir_all(folder.join("public")).unwrap();
    std::fs::create_dir_all(dir.join("plugins")).unwrap();
    let manifest = include_str!("../../../../../hyscribe-ext/guest/theme/hyscribe.ext.toml");
    std::fs::write(folder.join(hyscribe_ext::manifest::FILE), manifest).unwrap();
    let component = crate::extensions::tests::guest::theme();
    std::fs::write(folder.join(hyscribe_ext::hyx::COMPONENT), component).unwrap();
    let style = include_str!("../../../../../../reference/writes/themes/hyscribe-theme/style.css");
    std::fs::write(folder.join("public/style.css"), style).unwrap();
}

/// The value an option takes in the write golden `golden`.
fn golden_value(golden: &str, option: &str) -> String {
    let path = format!(
        "{}/../hyscribe-testkit/tests/golden/writes/{golden}.tsv",
        env!("CARGO_MANIFEST_DIR")
    );
    let rows = std::fs::read_to_string(path).unwrap();
    let row = rows
        .lines()
        .find(|row| row.starts_with(&format!("wp_options\t{option}\t~\toption_value\t")));
    row.unwrap().rsplit('\t').next().unwrap().to_string()
}

/// The argument the Themes screen's link gives of the installed `slug`'s
/// manifest, none for an embedded theme.
fn shown_package(dir: &std::path::Path, slug: &str) -> String {
    let theme = hyscribe_ext::installed::theme(&dir.join("themes"), slug, slug);
    theme.map_or(String::new(), |theme| format!("&package={}", theme.sha256))
}

/// Switching to an installed classic theme approves it, its first load
/// carries the widgets to the sidebar it registered, and switching back to
/// a block theme keeps that sidebar as PHP keeps it, with the widgets placed
/// in it, there and back.
#[tokio::test(flavor = "multi_thread")]
async fn an_installed_theme_is_switched_to_and_from() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    install_theme(dir.path());
    let (site, cookies) = site(dir.path()).await;
    let site = Arc::try_unwrap(site).ok().unwrap();
    let site =
        Arc::new(site.with_extensions(&dir.path().join("plugins"), &dir.path().join("themes")));
    let kept = "a:4:{s:19:\"wp_inactive_widgets\";a:1:{i:0;s:7:\"block-6\";}s:9:\"sidebar-1\";a:2:{i:0;s:7:\"block-2\";i:1;s:7:\"block-3\";}s:9:\"sidebar-2\";a:2:{i:0;s:7:\"block-4\";i:1;s:7:\"block-5\";}s:13:\"array_version\";i:3;}";
    let mut write = site.writer.as_ref().unwrap().begin().await.unwrap();
    update_option(
        &mut write,
        "sidebars_widgets",
        &hyscribe_phpser::unserialize(kept.as_bytes()).unwrap(),
        None,
    )
    .await
    .unwrap();
    write.commit().await.unwrap();
    // Through the router that reloads the site and runs its theme.
    let live = async |uri: &str| {
        let request = axum::http::Request::get(uri)
            .header(axum::http::header::HOST, "127.0.0.1:8081")
            .header(axum::http::header::COOKIE, &cookies);
        let request = request.body(axum::body::Body::empty()).unwrap();
        tower::ServiceExt::oneshot(crate::live(Arc::clone(&site)), request)
            .await
            .unwrap()
    };
    let activate = async |slug: &str| {
        let nonce = session_nonce(&site, &cookies, &format!("switch-theme_{slug}")).await;
        let shown = shown_package(dir.path(), slug);
        let response = live(&format!(
            "/hs-admin/themes?action=activate&stylesheet={slug}&_wpnonce={nonce}{shown}"
        ))
        .await;
        assert_eq!(
            location(&response),
            format!("{SITE}/hs-admin/themes?activated=true")
        );
    };
    let option = async |name: &str| {
        let value = site.db.option(name).await.unwrap().unwrap_or_default();
        String::from_utf8(value).unwrap()
    };
    activate("hyscribe-theme").await;
    assert!(
        hyscribe_ext::installed::theme(
            &dir.path().join("themes"),
            "hyscribe-theme",
            "hyscribe-theme"
        )
        .is_some_and(|theme| theme.approved)
    );
    // The approval is the whole manifest, with no decision item by item.
    let folder = dir.path().join("themes/hyscribe-theme");
    assert!(folder.join(hyscribe_ext::installed::APPROVED).exists());
    assert!(!folder.join(hyscribe_ext::decisions::FILE).exists());
    assert_eq!(option("current_theme").await, "HyScribe Theme");
    // The next load runs the theme's setup, then the follow up, and is
    // served with what it wrote: the widgets carried to the theme's sidebar.
    let first = page_of(live("/").await).await;
    let carried = golden_value("admin-themes-next-load-classic", "sidebars_widgets");
    assert_eq!(option("sidebars_widgets").await, carried);
    assert_eq!(option("theme_switched").await, "");
    // Nothing more to follow up on the next loads.
    let again = page_of(live("/").await).await;
    assert_eq!(option("sidebars_widgets").await, carried);
    assert_eq!(first, again);
    // Its sidebar on the classic Widgets screen, which its setup turns on.
    let widgets = page_of(live("/hs-admin/widgets").await).await;
    let footer = "<div id=\"sidebar-1\" class=\"widgets-sortables\">\t\t<div class=\"sidebar-name\" data-add-to=\"Add to: Footer\">";
    assert!(widgets.contains(footer), "{widgets}");
    assert!(
        widgets.contains("<a href='widgets' class=\"current\" aria-current=\"page\">Widgets</a>")
    );
    // The classic screen is not the block editor's, so it is not isolated.
    let chrome = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/137.0.0.0 Safari/537.36";
    let request = axum::http::Request::get("/hs-admin/widgets")
        .header(axum::http::header::HOST, "localhost:8081")
        .header(axum::http::header::USER_AGENT, chrome)
        .header(axum::http::header::COOKIE, &cookies)
        .body(axum::body::Body::empty())
        .unwrap();
    let classic = tower::ServiceExt::oneshot(crate::live(Arc::clone(&site)), request)
        .await
        .unwrap();
    assert_eq!(classic.status(), axum::http::StatusCode::OK);
    assert!(!classic.headers().contains_key("document-isolation-policy"));
    // An argument not ported answers 501, a save without its nonce 403.
    let unported = live("/hs-admin/widgets?x=1").await.status();
    assert_eq!(unported, axum::http::StatusCode::NOT_IMPLEMENTED);
    let save = axum::http::Request::post("/hs-admin/widgets")
        .header(axum::http::header::HOST, "127.0.0.1:8081")
        .header(axum::http::header::COOKIE, &cookies)
        .header(
            axum::http::header::CONTENT_TYPE,
            "application/x-www-form-urlencoded",
        )
        .body(axum::body::Body::from("savewidget=1"))
        .unwrap();
    let saved = tower::ServiceExt::oneshot(crate::live(Arc::clone(&site)), save)
        .await
        .unwrap();
    assert_eq!(saved.status(), axum::http::StatusCode::FORBIDDEN);
    // Widgets placed under the classic theme (`admin-themes-classic-through-block`).
    let placed = "a:3:{s:19:\"wp_inactive_widgets\";a:1:{i:0;s:7:\"block-2\";}s:9:\"sidebar-1\";a:4:{i:0;s:7:\"block-6\";i:1;s:7:\"block-5\";i:2;s:7:\"block-3\";i:3;s:7:\"block-4\";}s:13:\"array_version\";i:3;}";
    let mut write = site.writer.as_ref().unwrap().begin().await.unwrap();
    let value = hyscribe_phpser::unserialize(placed.as_bytes()).unwrap();
    update_option(&mut write, "sidebars_widgets", &value, None)
        .await
        .unwrap();
    // A classic theme registers no sidebar its mods keep, there or back.
    let mods = site.db.option("theme_mods_hyscribe-theme").await.unwrap();
    let mods = mods.map(|mods| hyscribe_phpser::unserialize(&mods).unwrap());
    let Value::Array(mut mods) = mods.unwrap_or(Value::Array(Vec::new())) else {
        panic!("mods");
    };
    let id = (Key::String(b"id".to_vec()), Value::String(b"kept".to_vec()));
    let kept = Value::Array(vec![(Key::Int(0), Value::Array(vec![id]))]);
    mods.push((Key::String(b"wp_classic_sidebars".to_vec()), kept));
    update_option(
        &mut write,
        "theme_mods_hyscribe-theme",
        &Value::Array(mods),
        None,
    )
    .await
    .unwrap();
    write.commit().await.unwrap();
    activate("twentytwentyfive").await;
    live("/hs-admin/themes").await;
    let mods = option("theme_mods_twentytwentyfive").await;
    let golden = golden_value(
        "admin-themes-classic-to-block",
        "theme_mods_twentytwentyfive",
    );
    let classic = golden
        .get(golden.find("s:19:\"wp_classic_sidebars\"").unwrap()..)
        .unwrap();
    // The mods' own closing brace left out: the next load adds menu locations.
    let classic = classic.strip_suffix('}').unwrap();
    assert!(mods.contains(classic), "{mods}");
    // The block theme registers the kept sidebar again: the widgets stay.
    assert_eq!(option("theme_switched").await, "");
    assert_eq!(option("sidebars_widgets").await, placed);
    // Another block theme keeps it from this one, with the widgets.
    activate("twentytwentyfour").await;
    live("/hs-admin/themes").await;
    let mods = option("theme_mods_twentytwentyfour").await;
    assert!(mods.contains(classic), "{mods}");
    assert_eq!(option("sidebars_widgets").await, placed);
    activate("hyscribe-theme").await;
    live("/").await;
    assert_eq!(option("theme_switched").await, "");
    assert_eq!(option("sidebars_widgets").await, placed);
}

/// The Themes screen lists an installed theme with its screenshot.
#[tokio::test(flavor = "multi_thread")]
async fn the_themes_screen_lists_installed_themes() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    install_theme(dir.path());
    let public = dir.path().join("themes/hyscribe-theme/public");
    std::fs::write(public.join("screenshot.webp"), b"").unwrap();
    let (site, cookies) = site(dir.path()).await;
    let site = Arc::try_unwrap(site).ok().unwrap();
    let site =
        Arc::new(site.with_extensions(&dir.path().join("plugins"), &dir.path().join("themes")));
    let page = page_of(send(&site, "GET", "/hs-admin/themes", &cookies, None).await).await;
    let shot = "<img src=\"http://127.0.0.1:8081/wp-content/themes/hyscribe-theme/screenshot.webp?ver=0.1.0\" alt=\"\" />";
    assert!(page.contains(shot), "{page}");
    assert!(
        page.contains("<h2 class=\"theme-name\" id=\"hyscribe-theme-name\">HyScribe Theme</h2>")
    );
}

/// The active theme as `conn` reads it, inside its open transaction.
async fn active(conn: &mut Connection) -> String {
    let read = "SELECT option_value FROM wp_options WHERE option_name = 'stylesheet'";
    sqlx::query_scalar(read).fetch_one(conn).await.unwrap()
}

/// A theme whose parent is not installed is not one the site has, and one
/// whose approval cannot be written is not switched to.
// Makes a theme folder unwritable through Unix modes.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn installed_themes_that_cannot_run_are_refused() {
    use hyscribe_admin::posts::Answer;
    use std::os::unix::fs::PermissionsExt;
    let _turn = turn().await;
    let writer = writer().await;
    let dir = tempfile::tempdir().unwrap();
    install_theme(dir.path());
    let child = dir.path().join("themes/orphan/public");
    std::fs::create_dir_all(&child).unwrap();
    std::fs::write(
        child.join("style.css"),
        "/*\nTheme Name: Orphan\nTemplate: gone\n*/",
    )
    .unwrap();
    let folder = dir.path().join("themes/hyscribe-theme");
    let package = shown_package(dir.path(), "hyscribe-theme");
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o555)).unwrap();
    let runtime =
        hyscribe_ext::Runtime::new(&dir.path().join("plugins"), &dir.path().join("themes"));
    let site = crate::admin::saves::tests::unread::Unread(
        hyscribe_config::Constants::default(),
        false,
        Some(runtime),
        None,
    );
    let handler = crate::admin::saves::handler("themes", b"activate").unwrap();
    let _ = check_writes(
        &fixture_database(),
        "admin-themes-activate-twentytwentyfour",
        async |_: &mut Connection| Ok::<(), String>(()),
        async |conn: &mut Connection, ()| {
            for (slug, shown) in [
                ("orphan", ""),
                // Shown with no manifest, or another one than is installed.
                ("hyscribe-theme", ""),
                ("hyscribe-theme", "&package=0000"),
                ("hyscribe-theme", &package),
            ] {
                let get = format!("action=activate&stylesheet={slug}{shown}");
                let get = crate::admin::saves::tests::fields(&get);
                let asked = hyscribe_admin::actions::Asked {
                    user: 1,
                    form: None,
                    ..crate::admin::saves::tests::asked("/hs-admin/", &get, &[])
                };
                let answer = crate::admin::saves::tests::acted(&writer, conn, (handler, &site), &asked).await;
                let to = format!("{SITE}/hs-admin/theme-permissions?theme=hyscribe-theme&activate=1");
                match slug {
                    "hyscribe-theme" if shown != package => assert_eq!(answer.unwrap(), Answer::Redirect(to)),
                    "orphan" => assert!(matches!(answer, Ok(Answer::Denied(message)) if message.contains("does not exist"))),
                    _ => assert!(matches!(answer, Err(hyscribe_write::Error::Refused(_)))),
                }
                assert_eq!(active(conn).await, "twentytwentyfive");
            }
            Ok(())
        },
    )
    .await;
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// A theme whose `grants.txt` does not read is not switched to with every
/// item refused and the file written anew over its earlier approval: it
/// goes to its permissions screen, as one with a pending item does, before
/// anything is switched or written.
#[tokio::test(flavor = "multi_thread")]
async fn a_theme_whose_grants_do_not_read_goes_to_its_permissions() {
    use hyscribe_admin::posts::Answer;
    let _turn = turn().await;
    let writer = writer().await;
    let dir = tempfile::tempdir().unwrap();
    install_theme(dir.path());
    let record = dir.path().join("themes/hyscribe-theme/grants.txt");
    let damaged = "hyscribe-grants 1\npackage hyscribe-theme 0.1.0\n";
    std::fs::write(&record, damaged).unwrap();
    let runtime =
        hyscribe_ext::Runtime::new(&dir.path().join("plugins"), &dir.path().join("themes"));
    let site = crate::admin::saves::tests::unread::Unread(
        hyscribe_config::Constants::default(),
        false,
        Some(runtime),
        None,
    );
    let handler = crate::admin::saves::handler("themes", b"activate").unwrap();
    let _ = check_writes(
        &fixture_database(),
        "admin-themes-activate-twentytwentyfour",
        async |_: &mut Connection| Ok::<(), String>(()),
        async |conn: &mut Connection, ()| {
            let slug = "action=activate&stylesheet=hyscribe-theme";
            let get = crate::admin::saves::tests::fields(slug);
            let asked = hyscribe_admin::actions::Asked {
                user: 1,
                form: None,
                ..crate::admin::saves::tests::asked("/hs-admin/", &get, &[])
            };
            let answer =
                crate::admin::saves::tests::acted(&writer, conn, (handler, &site), &asked).await;
            let to = format!("{SITE}/hs-admin/theme-permissions?theme=hyscribe-theme&activate=1");
            assert_eq!(answer.unwrap(), Answer::Redirect(to));
            assert_eq!(active(conn).await, "twentytwentyfive");
            Ok(())
        },
    )
    .await;
    // The file stands as it was: its decisions were not rewritten.
    assert_eq!(std::fs::read_to_string(&record).unwrap(), damaged);
}

/// Only who may switch themes switches them, and only with the switch's
/// nonce: an editor and an author are refused as PHP refuses them, one
/// who may only edit theme options gets the screen, whose page with these
/// arguments is not ported, and an administrator without the nonce, or with another, is asked to try
/// again; none of them changes the theme.
#[tokio::test(flavor = "multi_thread")]
async fn only_who_may_switch_themes_switches_them() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = site(dir.path()).await;
    let stylesheet = async || site.db.option("stylesheet").await.unwrap();
    let was = stylesheet().await;
    let given = async |caps: &str| {
        let caps = hyscribe_phpser::unserialize(caps.as_bytes()).unwrap();
        let mut write = site.writer.as_ref().unwrap().begin().await.unwrap();
        crate::admin::saves::screen::update_user_meta(&mut write, 1, "wp_capabilities", &caps)
            .await
            .unwrap();
        write.commit().await.unwrap();
    };
    let ask = async |nonce: &str| {
        let uri = format!(
            "/hs-admin/themes?action=activate&stylesheet=twentytwentyfour&_wpnonce={nonce}"
        );
        send(&site, "GET", &uri, &cookies, None).await
    };
    let nonce = session_nonce(&site, &cookies, "switch-theme_twentytwentyfour").await;
    let denied = "Sorry, you are not allowed to access this page.";
    for (caps, status) in [
        ("a:1:{s:6:\"editor\";b:1;}", 403),
        ("a:1:{s:6:\"author\";b:1;}", 403),
        (
            "a:2:{s:6:\"editor\";b:1;s:18:\"edit_theme_options\";b:1;}",
            501,
        ),
    ] {
        given(caps).await;
        let response = ask(&nonce).await;
        assert_eq!(response.status().as_u16(), status, "{caps}");
        assert!(
            response
                .headers()
                .get(axum::http::header::LOCATION)
                .is_none()
        );
        let page = page_of(response).await;
        assert_eq!(page.contains(denied), status == 403, "{caps}");
        assert_eq!(stylesheet().await, was, "{caps}");
    }
    given("a:1:{s:13:\"administrator\";b:1;}").await;
    let other = session_nonce(&site, &cookies, "switch-theme_twentytwentythree").await;
    for nonce in ["", "0123456789", &other] {
        let response = ask(nonce).await;
        assert_eq!(response.status().as_u16(), 403, "{nonce}");
        assert!(
            page_of(response)
                .await
                .contains("The link you followed has expired.")
        );
        assert_eq!(stylesheet().await, was, "{nonce}");
    }
    // A body naming the action the address does not skips no check.
    let uri = "/hs-admin/themes?action=x&stylesheet=twentytwentyfour";
    let form = Some(("application/x-www-form-urlencoded", "action=activate"));
    let response = send(&site, "POST", uri, &cookies, form).await;
    assert_eq!(response.status().as_u16(), 501);
    assert_eq!(stylesheet().await, was);
    // Nor does a link whose action is `activate` only once cleaned.
    for action in ["activate%20", "%0Aactivate", "activate%3Cb%3E"] {
        let uri = format!("/hs-admin/themes?action={action}&stylesheet=twentytwentyfour");
        let response = send(&site, "GET", &uri, &cookies, None).await;
        assert_eq!(response.status().as_u16(), 501, "{action}");
        assert_eq!(stylesheet().await, was, "{action}");
    }
    let response = ask(&nonce).await;
    assert_eq!(
        location(&response),
        format!("{SITE}/hs-admin/themes?activated=true")
    );
    assert_eq!(
        stylesheet().await.as_deref(),
        Some(&b"twentytwentyfour"[..])
    );
}

/// The switch itself refuses one who may not switch themes, whatever the
/// checks before it let through, and writes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn the_switch_refuses_who_may_not_switch_themes() {
    use hyscribe_admin::posts::Answer;
    let saves = super::super::tests::Scratch::load().await;
    let mut write = saves.writer.begin().await.unwrap();
    base(&mut write).await;
    write.commit().await.unwrap();
    let was = saves.db.option("stylesheet").await.unwrap();
    let handler = crate::admin::saves::handler("themes", b"activate").unwrap();
    let site = crate::admin::saves::tests::unfiltered::Unfiltered {
        authors: false,
        denied: &["switch_themes"],
    };
    let get = "action=activate&stylesheet=twentytwentyfour";
    let answer = saves.run((handler, &site), (get, "")).await;
    assert_eq!(
        answer,
        Answer::Denied("Sorry, you are not allowed to access this page.")
    );
    assert_eq!(saves.db.option("stylesheet").await.unwrap(), was);
}

/// A site with extensions but none running a request, on an embedded theme
/// it was switched to, follows the switch up on its next load, as one
/// without extensions does: the switch is no longer pending after a page.
#[tokio::test(flavor = "multi_thread")]
async fn a_site_with_idle_extensions_follows_up_a_switch() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = site(dir.path()).await;
    let site = Arc::try_unwrap(site).ok().unwrap();
    let site =
        Arc::new(site.with_extensions(&dir.path().join("plugins"), &dir.path().join("themes")));
    let mut write = site.writer.as_ref().unwrap().begin().await.unwrap();
    for (name, value) in [
        ("stylesheet", "twentytwentyfour"),
        ("template", "twentytwentyfour"),
        ("theme_switched", "twentytwentyfive"),
    ] {
        let value = Value::String(value.as_bytes().to_vec());
        update_option(&mut write, name, &value, None).await.unwrap();
    }
    write.commit().await.unwrap();
    let pending = async || site.db.option("theme_switched").await.unwrap();
    assert_eq!(pending().await.as_deref(), Some(&b"twentytwentyfive"[..]));
    let request = axum::http::Request::get("/")
        .header(axum::http::header::HOST, "127.0.0.1:8081")
        .header(axum::http::header::COOKIE, &cookies)
        .body(axum::body::Body::empty())
        .unwrap();
    let response = tower::ServiceExt::oneshot(crate::live(Arc::clone(&site)), request)
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(pending().await.unwrap_or_default(), b"");
}

/// The follow up of a switch to a theme that is neither built in nor
/// installed writes nothing: the switch stays pending.
#[tokio::test(flavor = "multi_thread")]
async fn a_switch_to_a_theme_that_is_not_here_is_not_followed_up() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = site(dir.path()).await;
    let site = Arc::try_unwrap(site).ok().unwrap();
    let site = site.with_extensions(&dir.path().join("plugins"), &dir.path().join("themes"));
    let mut write = site.writer.as_ref().unwrap().begin().await.unwrap();
    for (name, value) in [
        ("stylesheet", "no-such-theme"),
        ("theme_switched", "twentytwentyfive"),
    ] {
        let value = Value::String(value.as_bytes().to_vec());
        update_option(&mut write, name, &value, None).await.unwrap();
    }
    write.commit().await.unwrap();
    let site = site.reloaded().await.unwrap();
    let followed = super::set_up(&site, Registered::default()).await;
    assert!(followed.is_none());
    let pending = site.db.option("theme_switched").await.unwrap();
    assert_eq!(pending.as_deref(), Some(&b"twentytwentyfive"[..]));
}

/// A switch to an installed theme is left to its setup: the follow up made
/// without the extensions writes nothing for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_switch_to_an_installed_theme_waits_for_its_setup() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    install_theme(dir.path());
    let (site, _) = site(dir.path()).await;
    let site = Arc::try_unwrap(site).ok().unwrap();
    let site = site.with_extensions(&dir.path().join("plugins"), &dir.path().join("themes"));
    let mut write = site.writer.as_ref().unwrap().begin().await.unwrap();
    for (name, value) in [
        ("stylesheet", "hyscribe-theme"),
        ("template", "hyscribe-theme"),
        ("theme_switched", "twentytwentyfive"),
    ] {
        let value = Value::String(value.as_bytes().to_vec());
        update_option(&mut write, name, &value, None).await.unwrap();
    }
    write.commit().await.unwrap();
    let site = super::followed_up(site.reloaded().await.unwrap()).await;
    let pending = site.db.option("theme_switched").await.unwrap();
    assert_eq!(pending.as_deref(), Some(&b"twentytwentyfive"[..]));
}

/// A theme whose record of faults cannot be deleted is not switched to: the
/// activation is refused, its rows with it.
#[tokio::test(flavor = "multi_thread")]
async fn a_theme_whose_faults_cannot_be_cleared_is_not_switched_to() {
    let _turn = turn().await;
    let writer = writer().await;
    let dir = tempfile::tempdir().unwrap();
    install_theme(dir.path());
    let folder = dir.path().join("themes/hyscribe-theme");
    std::fs::create_dir(folder.join(hyscribe_ext::faults::FILE)).unwrap();
    let package = shown_package(dir.path(), "hyscribe-theme");
    let runtime =
        hyscribe_ext::Runtime::new(&dir.path().join("plugins"), &dir.path().join("themes"));
    let site = crate::admin::saves::tests::unread::Unread(
        hyscribe_config::Constants::default(),
        false,
        Some(runtime),
        None,
    );
    let handler = crate::admin::saves::handler("themes", b"activate").unwrap();
    let _ = check_writes(
        &fixture_database(),
        "admin-themes-activate-twentytwentyfour",
        async |_: &mut Connection| Ok::<(), String>(()),
        async |conn: &mut Connection, ()| {
            let get = format!("action=activate&stylesheet=hyscribe-theme{package}");
            let get = crate::admin::saves::tests::fields(&get);
            let asked = hyscribe_admin::actions::Asked {
                user: 1,
                form: None,
                ..crate::admin::saves::tests::asked("/hs-admin/", &get, &[])
            };
            let answer =
                crate::admin::saves::tests::acted(&writer, conn, (handler, &site), &asked).await;
            assert!(
                matches!(
                    answer,
                    Err(hyscribe_write::Error::Refused(super::UNAPPROVED))
                ),
                "{answer:?}"
            );
            assert_eq!(active(conn).await, "twentytwentyfive");
            Ok(())
        },
    )
    .await;
}
