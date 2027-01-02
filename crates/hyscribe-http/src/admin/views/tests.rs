// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_db::Connection;
use hyscribe_testkit::fixture_database;
use hyscribe_testkit::writes::check_writes;
use hyscribe_write::options::update_option;

use axum::http::header;
use sqlx::Connection as _;
use sqlx::Executor as _;
use tower::ServiceExt as _;

use super::*;
use crate::admin::saves::tests::{SITE, settled, writer};

fn view(settings: bool, rules: bool) -> View {
    View {
        synced: Synced::default(),
        welcome: None,
        draft: false,
        settings,
        rules,
        reset_front: false,
        plugins: false,
        editor: None,
        new_classic: None,
        formats: true,
        spent: None,
        site_editor: false,
        lock: None,
        changeset: None,
        library: None,
        widgets: false,
    }
}

/// The classic editor's views write whole or not at all: the auto-draft of
/// a type, none for one that is not registered, and the deletion of an
/// autosave that says nothing new.
#[tokio::test]
async fn a_classic_view_fails_with_its_statement() {
    let writer = writer().await;
    let fixture = fixture_database();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&fixture.host)
        .port(fixture.port)
        .database(&fixture.name)
        .username(&fixture.user)
        .password(fixture.password.expose());
    let mut conn = Connection::connect_with(&options).await.unwrap();
    let mut outer = conn.begin().await.unwrap();
    let conn = sqlx::Acquire::acquire(&mut outer).await.unwrap();
    let ctx = context(1, SITE, SITE, Default::default());
    let own = crate::admin::saves::tests::types::registered();
    let ticket = own.iter().find(|own| own.name == "ext_ticket").unwrap();
    let drafted = settled(async |budget| {
        let mut write = writer.begin_on(conn).await;
        if let Ok(write) = &mut write {
            write.fail_after(budget);
        }
        let own = crate::extensions::write_type(ticket).map(|own| Some(own.with_core_statuses()));
        auto_draft_written(write, &ctx, own, ("", true)).await
    });
    let id = drafted.await.unwrap();
    let mut write = writer.begin_on(conn).await.unwrap();
    assert_eq!(write.post(id).await.unwrap().unwrap().status, "auto-draft");
    drop(write);
    let autosave = "UPDATE wp_posts SET post_type = 'revision', post_status = 'inherit', \
                    post_parent = 1, post_name = '1-autosave-v1' WHERE ID = ?";
    let autosave = sqlx::query(autosave).bind(id).execute(&mut *conn).await;
    assert_eq!(autosave.unwrap().rows_affected(), 1);
    let spent = View {
        spent: Some(id),
        ..view(false, false)
    };
    let deleted = settled(async |budget| {
        let mut write = writer.begin_on(conn).await?;
        write.fail_after(budget);
        let (write, _) = written(Ok(write), &ctx, &spent, true).await?;
        write.commit().await.map_err(Error::from)
    });
    deleted.await.unwrap();
    let mut write = writer.begin_on(conn).await.unwrap();
    assert!(write.post(id).await.unwrap().is_none());
    drop(write);
    let drafted = settled(async |budget| {
        let mut write = writer.begin_on(conn).await;
        if let Ok(write) = &mut write {
            write.fail_after(budget);
        }
        auto_draft_written(write, &ctx, Ok(None), ("page", true)).await
    });
    let id = drafted.await.unwrap();
    let mut write = writer.begin_on(conn).await.unwrap();
    assert_eq!(write.post(id).await.unwrap().unwrap().post_type, "page");
    drop(write);
    let begun = writer.begin_on(conn).await;
    let failed = Err(Error::Unported("a type"));
    assert!(
        auto_draft_written(begun, &ctx, failed, ("", true))
            .await
            .is_err()
    );
}

/// The Widgets screen's view fails at the statement that fails.
#[tokio::test(flavor = "multi_thread")]
async fn a_widgets_view_fails_with_its_statement() {
    use crate::admin::saves::tests::unread::Unread;
    let writer = writer().await;
    let settled = settled(async |budget| {
        let mut write = writer.begin().await;
        if let Ok(write) = &mut write {
            write.fail_after(budget);
        }
        widgets_retrieved(write, &Unread::default()).await
    });
    // The fixture's sidebars, each unregistered but the inactive widgets'.
    assert_eq!(settled.await.unwrap().len(), 3);
}

/// A Settings screen's view fails at the statement that fails while it
/// refreshes the rules or deletes the notices it showed, and so writes
/// nothing.
#[tokio::test]
async fn a_settings_view_fails_with_its_statement() {
    let writer = writer().await;
    let view = View {
        plugins: true,
        library: Some("list"),
        reset_front: true,
        ..view(true, true)
    };
    let ctx = context(1, SITE, SITE, Default::default());
    let saved = settled(async |budget| {
        let mut write = writer.begin().await;
        if let Ok(write) = &mut write {
            write.fail_after(budget);
        }
        written(write, &ctx, &view, true).await
    });
    assert!(saved.await.is_ok());
}

/// `options` set as the Permalinks screen's save and the Reading save set
/// them.
async fn set(write: &mut Write<'_>, options: &[(&str, &str)]) {
    for (name, value) in options {
        let value = Value::String(value.as_bytes().to_vec());
        update_option(write, name, &value, None).await.unwrap();
    }
}

/// The Permalinks screen's view after `setup`, against the write oracle's
/// `golden`: the rules PHP stores.
async fn viewed_after(golden: &str, setup: impl AsyncFnOnce(&mut Write<'_>)) {
    let writer = writer().await;
    let setup = async |conn: &mut Connection| {
        let mut write = writer.begin_on(conn).await.unwrap();
        setup(&mut write).await;
        write.commit().await.unwrap();
        Ok::<_, String>(())
    };
    let ctx = context(1, SITE, SITE, Default::default());
    let permalinks = view(false, true);
    let action = async |conn: &mut Connection, ()| {
        let viewed = written(writer.begin_on(conn).await, &ctx, &permalinks, true);
        let (write, _) = viewed.await.map_err(|err| format!("{err:?}"))?;
        write.commit().await.map_err(|err| err.to_string())
    };
    let report = check_writes(&fixture_database(), golden, setup, action).await;
    report.unwrap();
}

/// A view under each structure the screen offers, the rules left as the
/// default install keeps them, and after a structure change.
#[tokio::test]
async fn the_permalinks_view_refreshes_the_rules_as_php() {
    for (golden, structure, category_base, tag_base) in [
        ("day", "/%year%/%monthnum%/%day%/%postname%/", "", ""),
        ("month", "/%year%/%monthnum%/%postname%/", "", ""),
        ("numeric", "/archives/%post_id%", "", ""),
        ("postname", "/%postname%/", "", ""),
        (
            "custom",
            "/%category%/%author%/%postname%/",
            "/topics",
            "/labels",
        ),
    ] {
        let options = [
            ("permalink_structure", structure),
            ("category_base", category_base),
            ("tag_base", tag_base),
        ];
        let golden = format!("admin-permalink-view-{golden}");
        viewed_after(&golden, async |write| set(write, &options).await).await;
    }
    // A static front page's rules, stored by the Reading save, then post names.
    viewed_after("admin-permalink-view-changed", async |write| {
        set(write, &[("permalink_structure", "/archives/%post_id%")]).await;
        set(write, &[("show_on_front", "page"), ("page_on_front", "2")]).await;
        flush_rewrite_rules(write).await.unwrap();
        set(write, &[("permalink_structure", "/%postname%/")]).await;
    })
    .await;
}

/// The block editor's first view writes before its page, which reads what
/// it wrote, and answers 501 while a preload is not ported or unanswered; what the write
/// layer does not port answers 501 too.
#[tokio::test(flavor = "multi_thread")]
async fn the_block_editor_s_view_writes_before_its_page() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = crate::admin::tests::logged_in(&db.name, dir.path()).await;
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let handle = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let mut reads = crate::login::LoginReads::new(&site, handle, crate::now());
        reads.act_as(1, Vec::new());
        let user = reads.reads.wait(site.db.user(1)).unwrap();
        let mut admin = Admin::new(&reads, &site, user);
        let post = admin.full_post(1).unwrap();
        let gone = Post {
            id: 999,
            post_type: "post".into(),
            ..Post::default()
        };
        let cases = [
            (Target::New("post".into()), Some(true), StatusCode::OK),
            (
                Target::Edit(Box::new(gone)),
                Some(true),
                StatusCode::NOT_IMPLEMENTED,
            ),
            (Target::Edit(Box::new(post)), None, StatusCode::OK),
            (
                Target::New("nope".into()),
                Some(true),
                StatusCode::NOT_IMPLEMENTED,
            ),
            (
                Target::New("post".into()),
                Some(false),
                StatusCode::NOT_IMPLEMENTED,
            ),
        ];
        for (target, answered, status) in cases {
            let view = View {
                editor: Some(target),
                ..view(false, false)
            };
            let browser = hyscribe_admin::admin_bar::Browser::default();
            let response = viewed(&mut admin, &writer, view, &|admin| {
                let request = hyscribe_admin::page::Request {
                    canonical: "http://127.0.0.1:8081/hs-admin/post-new",
                    origin: "http://127.0.0.1:8081",
                    uri: "/hs-admin/post-new",
                    browser: &browser,
                };
                // Without an answer given, the preloads are the REST API's.
                let answer = match answered {
                    Some(answered) => {
                        let preloads =
                            |_: &[(&'static str, String)]| answered.then_some(Value::Null);
                        super::super::block_editor_with(admin, &request, None, &preloads)
                    }
                    None => super::super::block_editor(admin, &request, None),
                };
                answer.map_or_else(super::super::not_ported, |answer| {
                    super::super::served(admin, answer)
                })
            });
            assert_eq!(response.status(), status);
        }
        assert_eq!(admin.full_post(4).unwrap().status, "auto-draft");
    })
    .await
    .unwrap();
}

/// In primary mode the editor's first view writes, then serves its page
/// with the preloads PHP's has: the paths `post-editor.tsv` lists.
#[tokio::test(flavor = "multi_thread")]
async fn the_block_editor_s_page_is_served() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = crate::admin::tests::logged_in(&db.name, dir.path()).await;
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let site = std::sync::Arc::new(
        std::sync::Arc::try_unwrap(site)
            .ok()
            .unwrap()
            .with_writer(writer),
    );
    let golden = include_str!("../../../../hyscribe-admin/tests/golden/post-editor.tsv");
    let php_paths = |case: &str| {
        let row = golden
            .lines()
            .find(|line| line.starts_with(&format!("{case}\tpreloads\t")))
            .unwrap();
        let tokens: Vec<&str> = row.rsplit('\t').next().unwrap().split(' ').collect();
        let pairs = tokens.chunks(2).map(|pair| pair.join(" "));
        // PHP's global styles post was 6, the scratch database's is 5.
        let pairs = pairs.map(|path| path.replace("/global-styles/6", "/global-styles/5"));
        pairs.collect::<Vec<String>>()
    };
    // A read of the page the first view makes, warm before it, shows it after.
    let auto = async || site.db.post(4).await.unwrap().map(|post| post.status);
    assert_eq!(hyscribe_testkit::cache::cached(&site.db, &auto).await, None);
    for (path, case) in [
        (
            "/hs-admin/post-new?post_type=page",
            "new-page-administrator",
        ),
        (
            "/hs-admin/post?post=1&action=edit",
            "edit-post-administrator",
        ),
    ] {
        let response = crate::admin::tests::send(&site, "GET", path, &cookies, None).await;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        let page = crate::admin::tests::page_of(response).await;
        // The import map has the modules of what the administrator may do.
        assert!(page.contains("\"@wordpress/core-actions/page\":"), "{path}");
        let ours = preloaded(&page);
        // The new page's ID is the scratch database's.
        let php: Vec<String> = php_paths(case)
            .into_iter()
            .map(|p| p.replace("/pages/10", "/pages/4"))
            .collect();
        assert_eq!(ours, php, "{path}");
    }
    assert_eq!(auto().await.as_deref(), Some("auto-draft"));
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let mut write = writer.begin().await.unwrap();
    assert_eq!(write.post(4).await.unwrap().unwrap().post_type, "page");
    let lock = write
        .meta_value(hyscribe_db::Meta::Post, 1, "_edit_lock")
        .await
        .unwrap();
    assert!(lock.is_some());
}

/// A post another user edits opens in the block editor, which says who edits
/// it (`post-editor-states.tsv`), and they keep their lock.
#[tokio::test(flavor = "multi_thread")]
async fn the_block_editor_of_a_locked_post_leaves_the_lock() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let users = include_str!("../../../../../reference/rest/users.sql");
    let users = users.split("\n-- cleanup\n").next().unwrap();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    sqlx::raw_sql(users).execute(&mut conn).await.unwrap();
    let lock = format!("{}:701", crate::now());
    sqlx::query(
        "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES (1, '_edit_lock', ?)",
    )
    .bind(&lock)
    .execute(&mut conn)
    .await
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = crate::admin::tests::logged_in(&db.name, dir.path()).await;
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let site = std::sync::Arc::into_inner(site)
        .unwrap()
        .with_writer(writer);
    let site = std::sync::Arc::new(site);
    let path = "/hs-admin/post?post=1&action=edit&message=1";
    let response = crate::admin::tests::send(&site, "GET", path, &cookies, None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let page = crate::admin::tests::page_of(response).await;
    let golden = include_str!("../../../../hyscribe-admin/tests/golden/post-editor-states.tsv");
    let row = "edit-post-administrator-locked\tsettings.postLock\t";
    let php = golden.lines().find_map(|line| line.strip_prefix(row));
    let php = php.unwrap();
    assert!(page.contains(&format!("\"postLock\":{php}")), "{php}");
    let kept = "SELECT meta_value FROM wp_postmeta WHERE post_id = 1 AND meta_key = '_edit_lock'";
    let kept: String = sqlx::query_scalar(kept).fetch_one(&mut conn).await.unwrap();
    assert_eq!(kept, lock);
    // A lock let go of is the viewer's.
    let old = "UPDATE wp_postmeta SET meta_value = '1:701' WHERE meta_key = '_edit_lock'";
    sqlx::query(old).execute(&mut conn).await.unwrap();
    hyscribe_db::cache::flush(&db);
    let response = crate::admin::tests::send(&site, "GET", path, &cookies, None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let kept = "SELECT meta_value FROM wp_postmeta WHERE post_id = 1 AND meta_key = '_edit_lock'";
    let kept: String = sqlx::query_scalar(kept).fetch_one(&mut conn).await.unwrap();
    assert!(kept.ends_with(":1"), "{kept}");
}

/// The paths a served editor page preloads, as the oracle writes them.
fn preloaded(page: &str) -> Vec<String> {
    let marker = "wp.apiFetch.createPreloadingMiddleware( ";
    let json = page.split_once(marker).unwrap().1;
    let json = json.split(" ) );").next().unwrap();
    let memo = hyscribe_phpser::json_decode(json.as_bytes()).unwrap();
    let mut ours = Vec::new();
    for (key, value) in memo.as_array().unwrap() {
        let key = String::from_utf8(key.to_php_string()).unwrap();
        match key.as_str() {
            "OPTIONS" => ours.extend(value.as_array().unwrap().iter().map(|(path, _)| {
                format!("OPTIONS {}", String::from_utf8_lossy(&path.to_php_string()))
            })),
            _ => ours.push(format!("GET {key}")),
        }
    }
    ours
}

/// The block editor of an extension's post type is served with every preload
/// PHP's has, answered; a new post is written as its auto-draft, and a type
/// without an editor of its own is refused.
#[tokio::test(flavor = "multi_thread")]
async fn the_editor_of_an_extension_s_type_is_served() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let state = include_str!("../../../../../reference/rest/own-terms.sql");
    let state = state.split("\n-- cleanup\n").next().unwrap();
    sqlx::raw_sql(state).execute(&mut conn).await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = crate::admin::tests::logged_in(&db.name, dir.path()).await;
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let plugins = crate::admin::saves::plugins::tests::approved();
    let site = std::sync::Arc::into_inner(site).unwrap();
    let site = site.with_writer(writer);
    let site = std::sync::Arc::new(site.with_extensions(plugins.path(), plugins.path()));
    let golden = include_str!("../../../../hyscribe-admin/tests/golden/post-editor-own.tsv");
    // The extensions run on the requests of the site served live.
    let get = async |path: &str| {
        let request = axum::http::Request::builder()
            .uri(path)
            .header(header::HOST, "127.0.0.1:8081")
            .header(header::COOKIE, &cookies);
        let request = request.body(axum::body::Body::empty()).unwrap();
        let live = crate::live(std::sync::Arc::clone(&site));
        live.oneshot(request).await.unwrap()
    };
    for (path, case) in [
        (
            "/hs-admin/post-new?post_type=ext_ticket",
            "new-ticket-administrator",
        ),
        (
            "/hs-admin/post?post=9801&action=edit",
            "edit-ticket-administrator",
        ),
    ] {
        let response = get(path).await;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        let ours = preloaded(&crate::admin::tests::page_of(response).await);
        let row = format!("{case}\tpreloads\t");
        let row = golden.lines().find(|line| line.starts_with(&row)).unwrap();
        let tokens: Vec<&str> = row.rsplit('\t').next().unwrap().split(' ').collect();
        let php: Vec<String> = tokens.chunks(2).map(|pair| pair.join(" ")).collect();
        assert_eq!(ours, php, "{path}");
    }
    let new = "SELECT CONCAT(post_type, ' ', post_status) FROM wp_posts WHERE ID = 9822";
    let new: String = sqlx::query_scalar(new).fetch_one(&mut conn).await.unwrap();
    assert_eq!(new, "ext_ticket auto-draft");
    let response = get("/hs-admin/post-new?post_type=ext_closed").await;
    assert_ne!(response.status(), StatusCode::OK);
}

/// The block editor of an extension's post type with a `template` and its
/// lock, and of one an extension's filter gives it although the type has no
/// REST items or no `editor`, is PHP's (`post-editor-templates.tsv`): the post
/// it opens, the blocks it starts with, its initial edits and its preloads.
#[tokio::test(flavor = "multi_thread")]
async fn the_editor_starts_with_the_template_of_a_type() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let run = |sql: String| hyscribe_testkit::writes::run_sql(&db, sql);
    let state = include_str!("../../../../../reference/rest/own-terms.sql");
    let state = state.split("\n-- cleanup\n").next().unwrap();
    run(state.into()).await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = crate::admin::tests::logged_in(&db.name, dir.path()).await;
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let plugins = tempfile::tempdir().unwrap();
    let closed = "\"register_ext_closed_post_type_args\",";
    let manifest = crate::extensions::tests::MANIFEST.replace(
        closed,
        &format!("{closed} \"register_ext_ticket_post_type_args\","),
    );
    crate::extensions::tests::install_as(plugins.path(), &manifest);
    let site = std::sync::Arc::into_inner(site).unwrap();
    let site = site.with_writer(writer);
    let site = std::sync::Arc::new(site.with_extensions(plugins.path(), plugins.path()));
    let golden = include_str!("../../../../hyscribe-admin/tests/golden/post-editor-templates.tsv");
    let cases = include_str!("../../../../../reference/post-edit/templates.list");
    let mut wrong = Vec::new();
    let mut seen = 0;
    for line in cases.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [case, target, spec] = fields[..] else {
            panic!("{line}");
        };
        run(format!(
            "DELETE FROM wp_options WHERE option_name = 'ext_classic'; \
             INSERT INTO wp_options (option_name, option_value, autoload) \
             VALUES ('ext_classic', '{spec}', 'on');"
        ))
        .await
        .unwrap();
        let request = axum::http::Request::builder()
            .uri(format!("/hs-admin/{}", target.replace(".php", "")))
            .header(header::HOST, "127.0.0.1:8081")
            .header(header::COOKIE, &cookies);
        let request = request.body(axum::body::Body::empty()).unwrap();
        let live = crate::live(std::sync::Arc::clone(&site));
        let response = live.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{case}");
        let page = crate::admin::tests::page_of(response).await;
        let part = |name: &str| {
            let row = format!("{case}\t{name}\t");
            golden.lines().find_map(|line| line.strip_prefix(&row))
        };
        let (_, editor) = page.split_once("initializeEditor( 'editor', ").unwrap();
        let (editor, _) = editor.split_once(" ) );").unwrap();
        let (kind, id) = part("post").unwrap().split_once(' ').unwrap();
        let mut shown = vec![editor.starts_with(&format!("\"{kind}\", {id}, "))];
        shown.push(editor.ends_with(&format!(", {}", part("edits").unwrap())));
        shown.push(match part("settings.template") {
            Some(template) => {
                let lock = part("settings.templateLock").unwrap();
                editor.contains(&format!(
                    "\"template\":{template},\"templateLock\":{lock},\"defaultTemplatePartAreas\":"
                ))
            }
            None => !editor.contains("\"template\":") && !editor.contains("\"templateLock\":"),
        });
        let tokens: Vec<&str> = part("preloads").unwrap().split(' ').collect();
        let php: Vec<String> = tokens.chunks(2).map(|pair| pair.join(" ")).collect();
        let ours = preloaded(&page);
        if shown.contains(&false) || ours != php {
            wrong.push(format!(
                "{case}: {shown:?}\n  php  {php:?}\n  ours {ours:?}\n  {} {}",
                editor.chars().take(60).collect::<String>(),
                part("post").unwrap()
            ));
        }
        seen += 1;
    }
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(seen, 16);
}

/// The editor's view writes only once the preloads it does not write are
/// answered: all but the global styles post's and the active theme's.
#[tokio::test(flavor = "multi_thread")]
async fn the_editor_s_view_waits_for_its_preloads() {
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = crate::admin::tests::logged_in(&fixture_database().name, dir.path()).await;
    let handle = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let mut reads = crate::login::LoginReads::new(&site, handle, crate::now());
        reads.act_as(1, Vec::new());
        let user = reads.reads.wait(site.db.user(1)).unwrap();
        let admin = Admin::new(&reads, &site, user);
        let target = Target::New("page".into());
        for answered in [true, false] {
            let preloads = |paths: &[(&'static str, String)]| {
                let paths: Vec<&str> = paths.iter().map(|(_, path)| path.as_str()).collect();
                assert!(paths.contains(&"/wp/v2/pages/0?context=edit"));
                assert!(!paths.iter().any(|path| path.contains("/wp/v2/themes?")));
                assert!(!paths.iter().any(|path| path.contains("/global-styles/0")));
                answered.then_some(Value::Null)
            };
            assert_eq!(answered_before(&admin, &target, &preloads), answered);
        }
    })
    .await
    .unwrap();
}

/// A database that fails before the editor's view begins ends it.
#[tokio::test]
async fn a_failed_begin_ends_the_editor_s_view() {
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    write.fail_after(0);
    let err = write.option_value("home").await.unwrap_err();
    let ctx = context(1, SITE, SITE, Default::default());
    let target = Target::New("post".into());
    let written = editor_written(
        Err(err),
        &ctx,
        &target,
        Some(("twentytwentyfive", "")),
        (None, true),
        false,
    )
    .await;
    assert!(matches!(written, Err(Error::Db(_))));
    let mut write = writer.begin().await.unwrap();
    write.fail_after(0);
    let err = write.option_value("home").await.unwrap_err();
    let written = site_editor_written(Err(err), &ctx, ("twentytwentyfive", "")).await;
    assert!(matches!(written, Err(Error::Db(_))));
    let mut write = writer.begin().await.unwrap();
    write.fail_after(0);
    let err = write.option_value("home").await.unwrap_err();
    let own = crate::admin::saves::tests::types::registered();
    let own = crate::extensions::write_type(&own[0]).map(Some);
    let written = auto_draft_written(Err(err), &ctx, own, ("", true)).await;
    assert!(matches!(written, Err(Error::Db(_))));
}

/// The paths of the page's preload memo, `OPTIONS` ones prefixed.
fn preloaded_paths(page: &str) -> Vec<String> {
    let marker = "wp.apiFetch.createPreloadingMiddleware( ";
    let json = page.split_once(marker).unwrap().1;
    let json = json.split(" ) );").next().unwrap();
    let memo = hyscribe_phpser::json_decode(json.as_bytes()).unwrap();
    let mut paths = Vec::new();
    for (key, value) in memo.as_array().unwrap() {
        let key = String::from_utf8(key.to_php_string()).unwrap();
        match key.as_str() {
            "OPTIONS" => paths.extend(value.as_array().unwrap().iter().map(|(path, _)| {
                format!("OPTIONS {}", String::from_utf8_lossy(&path.to_php_string()))
            })),
            _ => paths.push(format!("GET {key}")),
        }
    }
    paths
}

/// In primary mode the site editor's first view writes the custom CSS
/// lookup and the theme's global styles post, then serves its page with
/// the preloads PHP's has; later views write nothing more. What it does
/// not port answers 501 and writes nothing, as does a view whose writes
/// the write layer does not port.
#[tokio::test(flavor = "multi_thread")]
async fn the_site_editor_s_page_is_served() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = crate::admin::tests::logged_in(&db.name, dir.path()).await;
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let site = std::sync::Arc::new(
        std::sync::Arc::try_unwrap(site)
            .ok()
            .unwrap()
            .with_writer(writer),
    );
    let send = async |path: &str| {
        let response = crate::admin::tests::send(&site, "GET", path, &cookies, None).await;
        let status = response.status();
        (status, crate::admin::tests::page_of(response).await)
    };
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    // Arguments that are not strings are not ported.
    let (status, _) = send("/hs-admin/site-editor?p[]=/").await;
    assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
    let mut write = writer.begin().await.unwrap();
    assert!(write.post(4).await.unwrap().is_none());
    drop(write);
    let golden = include_str!("../../../../hyscribe-admin/tests/golden/site-editor.tsv");
    for (path, case) in [
        ("/hs-admin/site-editor", "se-first"),
        ("/hs-admin/site-editor", "se-again"),
        ("/hs-admin/site-editor?p=/page/2&canvas=edit", "se-page-2"),
        (
            "/hs-admin/site-editor?p=/&postId=1&postType=post",
            "se-post",
        ),
    ] {
        let (status, page) = send(path).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        let row = golden
            .lines()
            .find(|line| line.starts_with(&format!("{case}\tpreloads\t")))
            .unwrap();
        let tokens: Vec<&str> = row.rsplit('\t').next().unwrap().split(' ').collect();
        let php: Vec<String> = tokens.chunks(2).map(|pair| pair.join(" ")).collect();
        assert_eq!(preloaded_paths(&page), php, "{path}");
    }
    // Nor is a post neither a post nor a page: the global styles post.
    let (status, _) = send("/hs-admin/site-editor?p=/&postId=4").await;
    assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
    let mut write = writer.begin().await.unwrap();
    let styles = write.post(4).await.unwrap().unwrap();
    assert_eq!(styles.post_type, "wp_global_styles");
    assert!(write.post(5).await.unwrap().is_none());
    let mods = write.option_value("theme_mods_twentytwentyfive").await;
    let lookup: &[u8] = b"a:1:{s:18:\"custom_css_post_id\";i:-1;}";
    assert_eq!(mods.unwrap().as_deref(), Some(lookup));
    let unported = Value::String(b"x".to_vec());
    update_option(&mut write, "theme_mods_twentytwentyfive", &unported, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let (status, _) = send("/hs-admin/site-editor").await;
    assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
}

/// The site editor's view writes only once the preloads it does not write
/// are answered, for a user who may edit theme options, past its redirects.
#[tokio::test(flavor = "multi_thread")]
async fn the_site_editor_s_view_waits_for_its_preloads() {
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = crate::admin::tests::logged_in(&fixture_database().name, dir.path()).await;
    let handle = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let mut reads = crate::login::LoginReads::new(&site, handle, crate::now());
        reads.act_as(1, Vec::new());
        let user = reads.reads.wait(site.db.user(1)).unwrap();
        let admin = Admin::new(&reads, &site, user);
        for answered in [true, false] {
            let preloads = |paths: &[(&'static str, String)]| {
                assert!(
                    !paths
                        .iter()
                        .any(|(_, path)| path.contains("/wp/v2/themes?"))
                );
                assert!(
                    !paths
                        .iter()
                        .any(|(_, path)| path.contains("/global-styles/0"))
                );
                answered.then_some(Value::Null)
            };
            assert_eq!(site_editor_before(&admin, "", &preloads), answered);
            assert!(!site_editor_before(&admin, "postType=page", &preloads));
            assert!(!site_editor_before(&admin, "p[]=/", &preloads));
        }
        let nobody = Admin::new(&reads, &site, hyscribe_model::User::default());
        assert!(!site_editor_before(&nobody, "", &|_| Some(Value::Null)));
        // The page, once the view found the global styles post: none for
        // arguments not ported or a preload not answered.
        let mut admin = admin;
        admin.styles = Some(4);
        let browser = hyscribe_admin::admin_bar::Browser::default();
        let request = hyscribe_admin::page::Request {
            canonical: "http://127.0.0.1:8081/hs-admin/site-editor",
            origin: "http://127.0.0.1:8081",
            uri: "/hs-admin/site-editor",
            browser: &browser,
        };
        let with = |query: &str, answered: bool| {
            let preloads = |_: &[(&'static str, String)]| answered.then_some(Value::Null);
            super::super::site_editor_with(&admin, query, &request, &preloads)
        };
        assert!(with("p[]=/", true).is_none());
        assert!(with("", false).is_none());
        assert!(matches!(
            with("", true),
            Some(hyscribe_admin::posts::Answer::Page(_))
        ));
    })
    .await
    .unwrap();
}

/// An admin request's scheduling as the write oracle's `cron-schedule-events-fixture`
/// has it on the default install, whose first admin request this is, and a
/// `cron` option older than version 2 left as it is (PHP upgrades it).
#[tokio::test]
async fn an_admin_request_schedules_the_cron_events_as_php_does() {
    let writer = writer().await;
    let action = async |conn: &mut Connection, ()| {
        settled(async |budget| {
            let mut write = writer.begin_on(conn).await;
            if let Ok(write) = &mut write {
                write.fail_after(budget);
            }
            schedule(write, crate::now()).await
        })
        .await
        .map_err(|err| format!("{err:?}"))
    };
    let setup = async |_: &mut Connection| Ok::<_, String>(());
    let golden = "cron-schedule-events-fixture";
    check_writes(&fixture_database(), golden, setup, action)
        .await
        .unwrap();
    let mut write = writer.begin().await.unwrap();
    let old = Value::Array(Vec::new());
    update_option(&mut write, "cron", &old, None).await.unwrap();
    assert!(schedule(Ok(write), 0).await.is_ok());
}

/// A logged in request to any admin screen, the page served or not,
/// schedules the events before it; one without a login does not.
#[tokio::test(flavor = "multi_thread")]
async fn an_admin_screen_schedules_the_cron_events_first() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = crate::admin::tests::logged_in(&db.name, dir.path()).await;
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let site = std::sync::Arc::new(
        std::sync::Arc::try_unwrap(site)
            .ok()
            .unwrap()
            .with_writer(writer),
    );
    let events = async || {
        let cron = site.db.option("cron").await.unwrap().unwrap();
        let cron = String::from_utf8(cron).unwrap();
        ["wp_scheduled_delete", "delete_expired_transients"].map(|hook| cron.contains(hook))
    };
    assert_eq!(events().await, [false, false]);
    let send = crate::admin::tests::send;
    let anonymous = send(&site, "GET", "/hs-admin/profile", "", None).await;
    assert_eq!(anonymous.status(), StatusCode::FOUND);
    assert_eq!(events().await, [false, false]);
    let nowhere = send(&site, "GET", "/hs-admin/nowhere", &cookies, None).await;
    assert_eq!(nowhere.status(), StatusCode::NOT_IMPLEMENTED);
    assert_eq!(events().await, [true, true]);
}

/// An attachment's edit screen writes the user's edit lock before its
/// header, as `wp_set_post_lock()` does, failing with its statement.
#[tokio::test]
async fn an_attachment_view_takes_the_lock_as_php() {
    let writer = writer().await;
    let setup = async |conn: &mut Connection| {
        let sql = include_str!("../../../../../reference/attachment-edit/content.sql");
        let sql = sqlx::AssertSqlSafe(sql.to_string());
        conn.execute(sqlx::raw_sql(sql))
            .await
            .map(|_| ())
            .map_err(|err| err.to_string())
    };
    let locked = View {
        lock: Some(801),
        ..view(false, false)
    };
    let ctx = context(1, SITE, SITE, Default::default());
    let action = async |conn: &mut Connection, ()| {
        let saved = settled(async |budget| {
            let mut write = writer.begin_on(conn).await;
            if let Ok(write) = &mut write {
                write.fail_after(budget);
            }
            let (write, _) = written(write, &ctx, &locked, true).await?;
            write.commit().await?;
            Ok(())
        });
        saved.await.map_err(|err| format!("{err:?}"))
    };
    let report = check_writes(&fixture_database(), "media-edit-lock", setup, action).await;
    report.unwrap();
}

/// Only an attachment outside the Trash that the user may edit and no one
/// else holds has its lock taken by the view.
#[test]
fn only_a_free_attachment_takes_the_lock() {
    let post = |kind: &str, status: &str| Post {
        post_type: kind.into(),
        status: status.into(),
        ..Post::default()
    };
    assert!(takes_lock(&post("attachment", "inherit"), true, true));
    assert!(!takes_lock(&post("post", "publish"), true, true));
    assert!(!takes_lock(&post("attachment", "trash"), true, true));
    assert!(!takes_lock(&post("attachment", "inherit"), false, true));
    assert!(!takes_lock(&post("attachment", "inherit"), true, false));
}

/// The Permalinks screen's view stores the rules, which the next read of
/// the option shows.
#[tokio::test(flavor = "multi_thread")]
async fn the_permalinks_view_shows_its_rules_to_the_next_read() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let reads = hyscribe_db::Db::connect(&db).await.unwrap();
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let mut write = writer.begin().await.unwrap();
    set(&mut write, &[("permalink_structure", "/%postname%/")]).await;
    write.commit().await.unwrap();
    let rules = async || reads.option("rewrite_rules").await.unwrap();
    let ctx = context(1, SITE, SITE, Default::default());
    let viewing = async {
        let (write, _) = written(writer.begin().await, &ctx, &view(false, true), true)
            .await
            .unwrap();
        write.commit().await.unwrap();
    };
    let (was, now) = hyscribe_testkit::cache::through(&reads, rules, viewing).await;
    assert_ne!(was, now);
    assert!(now.is_some_and(|rules| rules.starts_with(b"a:")));
}

/// A Settings view's page, and a Permalinks view's page, each write alone:
/// the notices shown are deleted, the rules refreshed.
#[tokio::test(flavor = "multi_thread")]
async fn a_settings_or_a_permalinks_view_writes_on_its_own() {
    use hyscribe_write::options::{delete_option, get_option};
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = crate::admin::tests::logged_in(&db.name, dir.path()).await;
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let handle = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let mut reads = crate::login::LoginReads::new(&site, handle.clone(), crate::now());
        reads.act_as(1, Vec::new());
        let user = reads.reads.wait(site.db.user(1)).unwrap();
        let mut admin = Admin::new(&reads, &site, user);
        let ok = |_: &Admin| Response::new(axum::body::Body::empty());
        handle.block_on(async {
            let mut write = writer.begin().await.unwrap();
            set(&mut write, &[("permalink_structure", "/%postname%/")]).await;
            set(&mut write, &[("_transient_settings_errors", "a:0:{}")]).await;
            delete_option(&mut write, "rewrite_rules").await.unwrap();
            write.commit().await.unwrap();
        });
        let read = |name: &'static str| {
            handle.block_on(async {
                let mut write = writer.begin().await.unwrap();
                get_option(&mut write, name).await.unwrap()
            })
        };
        assert!(!read("_transient_settings_errors").is_empty());
        viewed(&mut admin, &writer, view(true, false), &ok);
        assert!(read("_transient_settings_errors").is_empty());
        assert!(read("rewrite_rules").is_empty());
        viewed(&mut admin, &writer, view(false, true), &ok);
        assert!(!read("rewrite_rules").is_empty());
    })
    .await
    .unwrap();
}

/// A boot screen is served once its preloads are answered: the Connectors
/// go without the plugins route's, which is not ported, and no screen is
/// served before its other preloads are.
#[tokio::test(flavor = "multi_thread")]
async fn the_boot_screens_wait_for_their_preloads() {
    use hyscribe_admin::boot::Boot;
    use hyscribe_admin::posts::Answer;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = crate::admin::tests::logged_in(&fixture_database().name, dir.path()).await;
    let handle = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let mut reads = crate::login::LoginReads::new(&site, handle, crate::now());
        reads.act_as(1, Vec::new());
        let user = reads.reads.wait(site.db.user(1)).unwrap();
        let admin = Admin::new(&reads, &site, user);
        let browser = hyscribe_admin::admin_bar::Browser::default();
        let request = hyscribe_admin::page::Request {
            canonical: "http://127.0.0.1:8081/hs-admin/font-library",
            origin: "http://127.0.0.1:8081",
            uri: "/hs-admin/font-library",
            browser: &browser,
        };
        let serve = |boot: Boot, preloads: &super::super::Preloads| {
            super::super::boot_with(&admin, boot, &request, preloads)
        };
        let nothing = |_: &[(&'static str, String)]| None;
        assert!(serve(Boot::FontLibrary, &nothing).is_none());
        // Without the plugins' paths, the Connectors are served.
        let without = |paths: &[(&'static str, String)]| {
            let plugins = paths
                .iter()
                .any(|(_, path)| path.contains("/wp/v2/plugins"));
            (!plugins).then_some(Value::Null)
        };
        assert!(matches!(
            serve(Boot::Connectors, &without),
            Some(Answer::Page(_))
        ));
        assert!(serve(Boot::Connectors, &nothing).is_none());
        let all = |_: &[(&'static str, String)]| Some(Value::Null);
        assert!(matches!(
            serve(Boot::FontLibrary, &all),
            Some(Answer::Page(_))
        ));
    })
    .await
    .unwrap();
}

/// On a site whose own theme is not here, the block editor opens, its
/// preloads name the theme the site is served with, a save and an
/// autosave work, and nothing is written for the fallback: no global
/// styles post, no theme mods, the site's options and the post's own
/// page template as they were. The Site Editor says why it stays refused.
#[tokio::test(flavor = "multi_thread")]
async fn the_block_editor_opens_and_saves_on_a_site_with_no_theme_here() {
    use sqlx::Connection as _;
    use tower::ServiceExt as _;
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let setup = [
        "UPDATE wp_options SET option_value = 'labblock' WHERE option_name IN ('template', 'stylesheet')",
        "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES (1, '_wp_page_template', 'labblock-wide')",
    ];
    for sql in setup {
        sqlx::query(sql).execute(&mut conn).await.unwrap();
    }
    let count = async |conn: &mut sqlx::MySqlConnection, sql: &'static str| {
        sqlx::query_scalar::<_, i64>(sql)
            .fetch_one(conn)
            .await
            .unwrap()
    };
    let mods = "SELECT COUNT(*) FROM wp_options WHERE option_name LIKE 'theme_mods_%'";
    let styles = "SELECT COUNT(*) FROM wp_posts WHERE post_type = 'wp_global_styles'";
    let mods_before = count(&mut conn, mods).await;
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = crate::admin::tests::logged_in(&db.name, dir.path()).await;
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let site = std::sync::Arc::new(
        std::sync::Arc::try_unwrap(site)
            .ok()
            .unwrap()
            .with_writer(writer),
    );
    assert_eq!(site.theme.slug(), "ipsum");
    assert!(site.theme_fallback());
    let golden = include_str!("../../../../hyscribe-admin/tests/golden/post-editor.tsv");
    let php_paths = |case: &str| {
        let row = golden
            .lines()
            .find(|line| line.starts_with(&format!("{case}\tpreloads\t")))
            .unwrap();
        let tokens: Vec<&str> = row.rsplit('\t').next().unwrap().split(' ').collect();
        let pairs = tokens.chunks(2).map(|pair| pair.join(" "));
        // The global styles post is not written for the fallback: its
        // GET answers as a missing post's and is not preloaded.
        let pairs = pairs.filter(|path| !path.starts_with("GET /wp/v2/global-styles/5"));
        let pairs = pairs.map(|path| path.replace("/global-styles/5", "/global-styles/0"));
        let pairs = pairs.map(|path| path.replace("twentytwentyfive", "ipsum"));
        let mut paths: Vec<String> = pairs
            .map(|path| path.replace("/pages/10", "/pages/4"))
            .collect();
        paths.sort();
        paths
    };
    for (path, case) in [
        (
            "/hs-admin/post-new?post_type=page",
            "new-page-administrator",
        ),
        (
            "/hs-admin/post?post=1&action=edit",
            "edit-post-administrator",
        ),
    ] {
        let response = crate::admin::tests::send(&site, "GET", path, &cookies, None).await;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        let page = crate::admin::tests::page_of(response).await;
        let marker = "wp.apiFetch.createPreloadingMiddleware( ";
        let json = page
            .split_once(marker)
            .unwrap()
            .1
            .split(" ) );")
            .next()
            .unwrap();
        let memo = hyscribe_phpser::json_decode(json.as_bytes()).unwrap();
        let mut ours = Vec::new();
        for (key, value) in memo.as_array().unwrap() {
            let key = String::from_utf8(key.to_php_string()).unwrap();
            match key.as_str() {
                "OPTIONS" => ours.extend(value.as_array().unwrap().iter().map(|(path, _)| {
                    format!("OPTIONS {}", String::from_utf8_lossy(&path.to_php_string()))
                })),
                _ => ours.push(format!("GET {key}")),
            }
        }
        ours.sort();
        assert_eq!(ours, php_paths(case), "{path}");
    }
    assert_eq!(count(&mut conn, styles).await, 0);
    assert_eq!(count(&mut conn, mods).await, mods_before);
    // A save and an autosave, as the editor sends them.
    let nonce = crate::admin::tests::session_nonce(&site, &cookies, "wp_rest").await;
    let put = async |method: &str, uri: &str, body: &str| {
        let request = axum::http::Request::builder()
            .method(method)
            .uri(uri)
            .header(axum::http::header::HOST, "127.0.0.1:8081")
            .header(axum::http::header::COOKIE, &cookies)
            .header("x-wp-nonce", &nonce)
            .header(axum::http::header::CONTENT_TYPE, "application/json")
            .body(axum::body::Body::from(body.to_string()))
            .unwrap();
        let response = crate::router(std::sync::Arc::clone(&site))
            .oneshot(request)
            .await
            .unwrap();
        (
            response.status(),
            crate::admin::tests::page_of(response).await,
        )
    };
    let saved = put(
        "POST",
        "/?rest_route=/wp/v2/posts/1",
        r#"{"title":"Saved here","content":"<!-- wp:paragraph --><p>Hi</p><!-- /wp:paragraph -->","template":"labblock-wide"}"#,
    )
    .await;
    assert_eq!(saved.0, StatusCode::OK, "{}", saved.1);
    let auto = put(
        "POST",
        "/?rest_route=/wp/v2/posts/1/autosaves",
        r#"{"title":"Autosaved","content":"<p>Auto</p>"}"#,
    )
    .await;
    assert_eq!(auto.0, StatusCode::OK, "{}", auto.1);
    let kept =
        "SELECT meta_value FROM wp_postmeta WHERE post_id = 1 AND meta_key = '_wp_page_template'";
    let kept = sqlx::query_scalar::<_, String>(kept)
        .fetch_all(&mut conn)
        .await
        .unwrap();
    assert_eq!(kept, ["labblock-wide"]);
    let own = "SELECT COUNT(*) FROM wp_options WHERE option_name IN ('template', 'stylesheet') AND option_value = 'labblock'";
    assert_eq!(count(&mut conn, own).await, 2);
    assert_eq!(count(&mut conn, styles).await, 0);
    assert_eq!(count(&mut conn, mods).await, mods_before);
    // The theme has no post formats, so a new post takes no default one.
    let format =
        "UPDATE wp_options SET option_value = 'aside' WHERE option_name = 'default_post_format'";
    sqlx::query(format).execute(&mut conn).await.unwrap();
    let new = crate::admin::tests::send(&site, "GET", "/hs-admin/post-new", &cookies, None).await;
    assert_eq!(new.status(), StatusCode::OK);
    let formats = "SELECT COUNT(*) FROM wp_term_taxonomy WHERE taxonomy = 'post_format'";
    assert_eq!(count(&mut conn, formats).await, 0);
    // The Site Editor would save to the wrong theme: refused, readably.
    let refused =
        crate::admin::tests::send(&site, "GET", "/hs-admin/site-editor", &cookies, None).await;
    assert_eq!(refused.status(), StatusCode::NOT_IMPLEMENTED);
    let page = crate::admin::tests::page_of(refused).await;
    assert!(page.contains("The Site Editor is not available"), "{page}");
}

/// A site's own theme is missing when it is neither built in nor an
/// installed, approved and enabled theme package; the editors then name
/// the theme the site is served with.
#[tokio::test(flavor = "multi_thread")]
async fn a_theme_is_missing_unless_built_in_or_installed() {
    use sqlx::Connection as _;
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (plugins, themes) = (dir.path().join("plugins"), dir.path().join("themes"));
    let folder = themes.join("hyscribe-theme");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all(&plugins).unwrap();
    let manifest = include_str!("../../../../hyscribe-ext/guest/theme/hyscribe.ext.toml");
    std::fs::write(folder.join(hyscribe_ext::manifest::FILE), manifest).unwrap();
    let component = crate::extensions::tests::guest::theme();
    std::fs::write(folder.join(hyscribe_ext::hyx::COMPONENT), component).unwrap();
    let found = hyscribe_ext::installed::theme(&themes, "hyscribe-theme", "hyscribe-theme")
        .expect("installed");
    hyscribe_ext::installed::approve(&found).unwrap();
    let plain = Site::load(hyscribe_db::Db::connect(&db).await.unwrap(), None, None)
        .await
        .unwrap();
    let with = plain
        .reloaded()
        .await
        .unwrap()
        .with_extensions(&plugins, &themes);
    let update =
        "UPDATE wp_options SET option_value = ? WHERE option_name IN ('stylesheet', 'template')";
    // The built-in theme is its own; a folder's installed theme and any
    // other, without or with the folder, are not.
    for (stylesheet, missing, missing_with) in [
        ("twentytwentyfive", false, false),
        ("labblock", true, true),
        ("hyscribe-theme", true, false),
    ] {
        sqlx::query(update)
            .bind(stylesheet)
            .execute(&mut conn)
            .await
            .unwrap();
        hyscribe_db::cache::flush(&db);
        let (plain, with) = (
            plain.reloaded().await.unwrap(),
            with.reloaded().await.unwrap(),
        );
        assert_eq!(plain.theme_fallback(), missing, "{stylesheet}");
        assert_eq!(with.theme_fallback(), missing_with, "{stylesheet}");
        let served = if missing_with {
            with.theme.slug()
        } else {
            stylesheet
        };
        assert_eq!(with.editor_stylesheet(), served, "{stylesheet}");
    }
    // A theme the registry revoked is missing too, and one whose origin
    // does not read, as the loader refuses both.
    let revoked = hyscribe_ext::origin::Origin {
        signer: None,
        sha256: "0".repeat(64),
        revoked: Some((1, "CVE-1".into())),
    };
    hyscribe_ext::origin::write(&folder, &revoked).unwrap();
    assert!(with.reloaded().await.unwrap().theme_fallback());
    std::fs::write(folder.join(hyscribe_ext::origin::FILE), "nonsense").unwrap();
    assert!(with.reloaded().await.unwrap().theme_fallback());
    std::fs::remove_file(folder.join(hyscribe_ext::origin::FILE)).unwrap();
    assert!(!with.reloaded().await.unwrap().theme_fallback());
    // A child is missing with its parent: one not installed, or revoked.
    let parent = themes.join("parent");
    let template = "UPDATE wp_options SET option_value = 'parent' WHERE option_name = 'template'";
    sqlx::query(template).execute(&mut conn).await.unwrap();
    hyscribe_db::cache::flush(&db);
    assert!(with.reloaded().await.unwrap().theme_fallback());
    std::fs::create_dir_all(&parent).unwrap();
    let named = manifest.replace("hyscribe-theme", "parent");
    std::fs::write(parent.join(hyscribe_ext::manifest::FILE), named).unwrap();
    assert!(!with.reloaded().await.unwrap().theme_fallback());
    hyscribe_ext::origin::write(&parent, &revoked).unwrap();
    assert!(with.reloaded().await.unwrap().theme_fallback());
    std::fs::remove_file(parent.join(hyscribe_ext::origin::FILE)).unwrap();
    // A theme its fault record disables is missing too: the runtime
    // serves the site with the default theme until it is activated again.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let mut record = hyscribe_ext::faults::Record::default();
    for _ in 0..3 {
        record.count(hyscribe_ext::faults::Counted {
            at: now,
            kind: hyscribe_ext::faults::Kind::Trap,
            hook: "render".into(),
        });
    }
    hyscribe_ext::faults::write(&folder, &record).unwrap();
    let with = with.reloaded().await.unwrap();
    assert!(with.theme_fallback());
    assert_eq!(with.editor_stylesheet(), with.theme.slug());
}

/// The Customizer's lock is written with its page and with PHP's refusal
/// after it, and with no other answer; an attachment's lock only with its
/// page, whatever else the view answers.
#[tokio::test(flavor = "multi_thread")]
async fn a_changeset_s_lock_is_kept_with_its_page_and_refusal() {
    use hyscribe_db::Meta;
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = crate::admin::tests::logged_in(&db.name, dir.path()).await;
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let handle = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let mut reads = crate::login::LoginReads::new(&site, handle.clone(), crate::now());
        reads.act_as(1, Vec::new());
        let user = reads.reads.wait(site.db.user(1)).unwrap();
        let mut admin = Admin::new(&reads, &site, user);
        let lock = |id: u64| {
            handle.block_on(async {
                let mut write = writer.begin().await.unwrap();
                write
                    .meta_value(Meta::Post, id, "_edit_lock")
                    .await
                    .unwrap()
            })
        };
        let answer = |status: StatusCode| {
            move |_: &Admin| {
                let mut response = Response::new(axum::body::Body::empty());
                *response.status_mut() = status;
                response
            }
        };
        for (n, status, kept) in [
            (1, StatusCode::OK, true),
            (2, StatusCode::FORBIDDEN, true),
            (3, StatusCode::NOT_FOUND, false),
            (4, StatusCode::NOT_IMPLEMENTED, false),
            (5, StatusCode::FOUND, false),
        ] {
            let id = 940_000 + n;
            let view = View {
                changeset: Some(id),
                ..view(false, false)
            };
            viewed(&mut admin, &writer, view, &answer(status));
            assert_eq!(lock(id).is_some(), kept, "{status}");
        }
        // An attachment's lock is taken with its page only.
        for (n, status, kept) in [
            (6, StatusCode::OK, true),
            (7, StatusCode::FORBIDDEN, false),
            (8, StatusCode::FOUND, false),
        ] {
            let id = 940_000 + n;
            let view = View {
                lock: Some(id),
                ..view(false, false)
            };
            viewed(&mut admin, &writer, view, &answer(status));
            assert_eq!(lock(id).is_some(), kept, "{status}");
        }
    })
    .await
    .unwrap();
}

/// `?widgets-access=` sets the accessibility mode only on the classic
/// Widgets screen and only for a user who may edit the theme's options.
#[tokio::test(flavor = "multi_thread")]
async fn widgets_access_is_set_on_the_classic_screen_only() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _, _) = crate::admin::tests::themed_site(dir.path(), "").await;
    let running = site.running.as_ref().unwrap();
    let side = hyscribe_phpser::json_decode(br#"{"name":"Side","id":"side"}"#).unwrap();
    let sidebar = hyscribe_ext::ThemeCall::Sidebar(side);
    running.theme.answer(&sidebar).unwrap();
    let handle = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let mut reads = crate::login::LoginReads::new(&site, handle, crate::now());
        reads.act_as(1, Vec::new());
        let administrator = reads.reads.wait(site.db.user(1)).unwrap();
        let plain = hyscribe_model::User {
            id: 999,
            ..hyscribe_model::User::default()
        };
        let get = hyscribe_phpser::parse_str(b"widgets-access=on");
        let browser = Browser {
            user_agent: b"",
            mobile_hint: None,
            isolated: false,
        };
        let ask = |user: hyscribe_model::User, path: &str, classic: bool| {
            let mut admin = Admin::new(&reads, &site, user);
            let answers = [("use_widgets_block_editor", Value::Bool(!classic))];
            let target = (path, "widgets-access=on", "wp.test");
            let (view, _) = hyscribe_testkit::hooks::recorded(&answers, || {
                plan(&mut admin, &[], target, (&get, &browser), 100)
            });
            view.synced.set
        };
        assert_eq!(
            ask(administrator.clone(), "/hs-admin/widgets", true),
            Some(b"widgets_access=on".to_vec())
        );
        assert_eq!(ask(administrator.clone(), "/hs-admin/tools", true), None);
        assert_eq!(ask(administrator, "/hs-admin/widgets", false), None);
        assert_eq!(ask(plain, "/hs-admin/widgets", true), None);
    })
    .await
    .unwrap();
}

/// The Customizer's view fails at the statement of its changeset's lock
/// that fails.
#[tokio::test(flavor = "multi_thread")]
async fn a_customizer_s_view_fails_with_its_lock() {
    let writer = writer().await;
    let view = View {
        changeset: Some(1),
        ..view(false, false)
    };
    let ctx = context(1, SITE, SITE, Default::default());
    let saved = settled(async |budget| {
        let mut write = writer.begin().await;
        if let Ok(write) = &mut write {
            write.fail_after(budget);
        }
        written(write, &ctx, &view, true).await
    });
    let (mut write, _) = saved.await.unwrap();
    write.fail_after(1);
    let lock = write.meta_value(hyscribe_db::Meta::Post, 1, "_edit_lock");
    let lock = lock.await.unwrap().unwrap();
    assert!(lock.ends_with(b":1"), "{lock:?}");
}

/// The editor of a type with a `query_var` the writes do not take is refused
/// before its view writes a new post.
#[tokio::test(flavor = "multi_thread")]
async fn the_editor_of_a_type_the_writes_do_not_take_is_refused() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let active = "UPDATE wp_options SET option_value = \
        'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' \
        WHERE option_name = 'active_plugins'; \
        INSERT INTO wp_options (option_name, option_value, autoload) VALUES \
        ('ext_screens', 'terms', 'on'), ('ext_classic', \
        '{\"register_ext_closed_post_type_args\":{\"query_var\":\"shut\"}}', 'on');";
    hyscribe_testkit::writes::run_sql(&db, active.into())
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = crate::admin::tests::logged_in(&db.name, dir.path()).await;
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let plugins = crate::admin::saves::plugins::tests::approved();
    let site = std::sync::Arc::into_inner(site).unwrap();
    let site = site.with_extensions(plugins.path(), plugins.path());
    let running = crate::extensions::request(&site, "/hs-admin/");
    assert!(running.is_some());
    let site = Site { running, ..site };
    let handle = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let mut reads = crate::login::LoginReads::new(&site, handle, crate::now());
        reads.act_as(1, Vec::new());
        let user = reads.reads.wait(site.db.user(1)).unwrap();
        let mut admin = Admin::new(&reads, &site, user);
        let block = View {
            editor: Some(Target::New("ext_closed".into())),
            ..view(false, false)
        };
        let classic = View {
            new_classic: Some("ext_closed".into()),
            ..view(false, false)
        };
        for view in [block, classic] {
            let response = viewed(&mut admin, &writer, view, &|_| {
                panic!("a page of a refused view")
            });
            assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
            assert!(admin.full_post(4).is_none());
        }
    })
    .await
    .unwrap();
}

/// The cleanup before the personal data lists is one transaction: a
/// database that cannot begin it, or fails at any of its statements, ends
/// it with the error; one that does not marks the expired requests failed.
#[tokio::test(flavor = "multi_thread")]
async fn the_cleanup_of_requests_fails_with_its_statement() {
    let writer = writer().await;
    let ctx = context(1, SITE, SITE, Default::default());
    let mut write = writer.begin().await.unwrap();
    write.fail_after(0);
    let err = write.option_value("home").await.unwrap_err();
    assert!(matches!(cleaned(Err(err), &ctx).await, Err(Error::Db(_))));
    let settled = settled(async |budget| {
        let mut write = writer.begin().await;
        if let Ok(write) = &mut write {
            write.fail_after(budget);
        }
        cleaned(write, &ctx).await
    });
    settled.await.unwrap();
}
