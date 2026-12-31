// SPDX-License-Identifier: AGPL-3.0-or-later

//! The block editor's view writes against the write oracle
//! (`reference/writes/actions-editor.php`).

use super::*;
use hyscribe_db::Connection;
use hyscribe_testkit::{fixture_database, writes::check_writes};

use crate::tests::{ONE_AT_A_TIME, admin, writer};

const THEME: (&str, &str) = ("twentytwentyfive", "Twenty Twenty-Five");

async fn view(
    conn: &mut Connection,
    ctx: &Context,
    edited: Edited<'_>,
) -> std::result::Result<(u64, u64), String> {
    let writer = writer().await;
    let mut write = writer.begin_on(conn).await.map_err(|e| format!("{e:?}"))?;
    let id = block_editor_view(&mut write, ctx, edited, Some(THEME))
        .await
        .map_err(|e| format!("{e:?}"))?;
    write.commit().await.map_err(|e| format!("{e:?}"))?;
    Ok(id)
}

/// `$editor_viewed` of actions-editor.php: a site whose editor was viewed.
async fn viewed(conn: &mut Connection) -> std::result::Result<(), String> {
    let writer = writer().await;
    let mut write = writer.begin_on(conn).await.map_err(|e| format!("{e:?}"))?;
    let ctx = admin();
    get_user_global_styles_post_id(&mut write, &ctx, THEME.0)
        .await
        .map_err(|e| format!("{e:?}"))?;
    custom_css_post_lookup(&mut write, THEME.0, THEME.1)
        .await
        .map_err(|e| format!("{e:?}"))?;
    write.commit().await.map_err(|e| format!("{e:?}"))
}

async fn check<T>(
    golden: &str,
    setup: impl AsyncFnOnce(&mut Connection) -> std::result::Result<T, String>,
    action: impl AsyncFnOnce(&mut Connection, T) -> std::result::Result<(), String>,
) {
    if let Err(differences) = check_writes(&fixture_database(), golden, setup, action).await {
        panic!("{differences}");
    }
}

#[tokio::test]
async fn editor_views_match_php() {
    let _one = ONE_AT_A_TIME.lock().await;
    let nothing = async |_: &mut Connection| Ok(());
    let new = async |conn: &mut Connection, ()| {
        view(conn, &admin(), Edited::New("post", true))
            .await
            .map(drop)
    };
    check("admin-editor-new", nothing, new).await;
    let unfiltered = Context {
        unfiltered_html: true,
        ..admin()
    };
    let new = async |conn: &mut Connection, ()| {
        view(conn, &unfiltered, Edited::New("post", true))
            .await
            .map(drop)
    };
    check("admin-editor-new-unfiltered-html", nothing, new).await;
    let page = async |conn: &mut Connection, ()| {
        view(conn, &admin(), Edited::New("page", true))
            .await
            .map(drop)
    };
    check("admin-editor-new-page", viewed, page).await;
    let edit =
        async |conn: &mut Connection, ()| view(conn, &admin(), Edited::Existing(1)).await.map(drop);
    check("admin-editor-edit", viewed, edit).await;
    // `reference/writes/actions-site-editor.php`: the site editor's first view.
    let site = async |conn: &mut Connection, ()| {
        let writer = writer().await;
        let mut write = writer.begin_on(conn).await.map_err(|e| format!("{e:?}"))?;
        let id = site_editor_view(&mut write, &admin(), THEME).await;
        let id = id.map_err(|e| format!("{e:?}"))?;
        assert_eq!(
            write.post(id).await.unwrap().unwrap().post_type,
            "wp_global_styles"
        );
        write.commit().await.map_err(|e| format!("{e:?}"))
    };
    check("admin-site-editor", nothing, site).await;
}

/// A page view of the active theme `(stylesheet, name)`, whose mods are
/// `mods` (none: not yet written), keeps the lookup as PHP's head does
/// (`theme-classic-page-view` and `theme-block-page-view` of
/// actions-themes.php).
async fn page_view_as_php(golden: &str, (stylesheet, name): (&str, &str), mods: Option<&[u8]>) {
    // `$themes_base` and the theme made active by its options.
    let active = async |conn: &mut Connection| {
        let writer = writer().await;
        let mut write = writer.begin_on(conn).await.map_err(|e| format!("{e:?}"))?;
        let css = (crate::themes::key("custom_css_post_id"), Value::Int(-1));
        crate::options::delete_option(&mut write, "theme_mods_twentytwentyfive")
            .await
            .unwrap();
        let base = Value::Array(vec![css]);
        crate::options::update_option(&mut write, "theme_mods_twentytwentyfive", &base, None)
            .await
            .unwrap();
        if let Some(mods) = mods {
            let mods = hyscribe_phpser::unserialize(mods).unwrap();
            let option = format!("theme_mods_{stylesheet}");
            crate::options::update_option(&mut write, &option, &mods, None)
                .await
                .unwrap();
        }
        for (option, value) in [
            ("template", stylesheet),
            ("stylesheet", stylesheet),
            ("current_theme", name),
        ] {
            let value = Value::String(value.into());
            crate::options::update_option(&mut write, option, &value, None)
                .await
                .unwrap();
        }
        write.commit().await.map_err(|e| format!("{e:?}"))
    };
    let view = async |conn: &mut Connection, ()| {
        let writer = writer().await;
        let mut write = writer.begin_on(conn).await.map_err(|e| format!("{e:?}"))?;
        custom_css_post_lookup(&mut write, stylesheet, name)
            .await
            .map_err(|e| format!("{e:?}"))?;
        write.commit().await.map_err(|e| format!("{e:?}"))
    };
    // `search_theme_directories()` keeps the roots it scanned, which the
    // oracle's case finds made before its rows are numbered.
    let roots = async |kept: bool| {
        let writer = writer().await;
        let mut write = writer.begin().await.unwrap();
        if kept {
            let none = Value::Array(Vec::new());
            crate::options::set_site_transient(&mut write, "theme_roots", &none, 1800).await
        } else {
            crate::options::delete_site_transient(&mut write, "theme_roots").await
        }
        .unwrap();
        write.commit().await.unwrap();
    };
    roots(true).await;
    check(golden, active, view).await;
    roots(false).await;
}

/// A classic theme's page view, its mods not yet written.
#[tokio::test]
async fn a_classic_page_view_keeps_the_lookup_as_php() {
    let _one = ONE_AT_A_TIME.lock().await;
    let hello = ("hello-elementor", "Hello Elementor");
    page_view_as_php("theme-classic-page-view", hello, None).await;
}

/// A block theme's first page view after a switch, which wrote four mods.
#[tokio::test]
async fn a_block_page_view_keeps_the_lookup_as_php() {
    let _one = ONE_AT_A_TIME.lock().await;
    let mods = br#"a:4:{s:18:"nav_menu_locations";a:1:{s:7:"primary";i:2;}s:16:"sidebars_widgets";a:2:{s:4:"time";i:1700000000;s:4:"data";a:1:{s:19:"wp_inactive_widgets";a:0:{}}}s:16:"header_textcolor";s:5:"blank";s:11:"custom_logo";i:0;}"#;
    let four = ("twentytwentyfour", "Twenty Twenty-Four");
    page_view_as_php("theme-block-page-view", four, Some(mods)).await;
}

/// A database error at any statement of the site editor's first view ends it.
#[tokio::test]
async fn database_errors_end_site_editor_views() {
    let first = async |w: &mut Write<'_>, ()| site_editor_view(w, &admin(), THEME).await.map(drop);
    crate::tests::fails_at_each_step(async |_: &mut Write<'_>| (), first).await;
}

/// Runs `f` in a transaction that is rolled back.
async fn rolled_back<T>(f: impl AsyncFnOnce(&mut Write<'_>) -> Result<T>) -> Result<T> {
    let writer = writer().await;
    let mut conn = crate::tests::connection().await;
    let mut outer = sqlx::Connection::begin(&mut conn).await.unwrap();
    let mut write = writer.begin_on(&mut outer).await.unwrap();
    f(&mut write).await
}

async fn set(write: &mut Write<'_>, name: &str, value: &[u8]) {
    write.add_option(name, value, "auto").await.unwrap();
}

/// The theme mod's value after the lookup, or the lookup's error.
async fn looked_up(setup: impl AsyncFnOnce(&mut Write<'_>)) -> Result<Value> {
    rolled_back(async |w| {
        setup(w).await;
        custom_css_post_lookup(w, THEME.0, THEME.1).await?;
        Ok(crate::options::get_option(w, "theme_mods_twentytwentyfive").await?)
    })
    .await
}

#[tokio::test]
async fn the_custom_css_lookup_is_kept_as_php_keeps_it() {
    // Its options lock rows the oracle cases write too.
    let _one = ONE_AT_A_TIME.lock().await;
    let mods =
        |value: &str| format!("a:2:{{s:4:\"seen\";b:1;s:18:\"custom_css_post_id\";{value}}}");
    let parsed = |value: &str| hyscribe_phpser::unserialize(mods(value).as_bytes()).unwrap();
    // A lookup kept, and one of a post that is still there, stay.
    for kept in ["i:-1;", "i:1;"] {
        let found =
            looked_up(async |w| set(w, "theme_mods_twentytwentyfive", mods(kept).as_bytes()).await)
                .await;
        assert_eq!(found.unwrap(), parsed(kept), "{kept}");
    }
    // One of a missing post, or not an ID, is looked up again.
    for again in ["i:999;", "i:0;", "i:-2;", "s:2:\"-1\";"] {
        let found = looked_up(async |w| {
            set(w, "theme_mods_twentytwentyfive", mods(again).as_bytes()).await
        })
        .await;
        assert_eq!(found.unwrap(), parsed("i:-1;"), "{again}");
    }
    let unported = |result: Result<Value>| matches!(result, Err(Error::Unported(_)));
    assert!(unported(
        looked_up(async |w| set(w, "theme_mods_twentytwentyfive", b"s:1:\"x\";").await).await
    ));
    let fresh = hyscribe_phpser::unserialize(b"a:1:{s:18:\"custom_css_post_id\";i:-1;}").unwrap();
    let legacy = looked_up(async |w| set(w, "mods_Twenty Twenty-Five", b"a:0:{}").await).await;
    assert_eq!(legacy.unwrap(), fresh);
    let named = async |w: &mut Write<'_>| {
        set(w, "current_theme", b"Renamed").await;
        set(w, "mods_Renamed", b"a:0:{}").await;
    };
    assert_eq!(looked_up(named).await.unwrap(), fresh);
    // Mods kept under a name the theme no longer has stay where they are.
    let renamed = async |w: &mut Write<'_>| {
        set(w, "current_theme", b"Renamed").await;
        set(w, "mods_Twenty Twenty-Five", b"a:0:{}").await;
    };
    assert_eq!(looked_up(renamed).await.unwrap(), fresh);
    // A custom CSS post is found, and its ID kept, the newest of two.
    let css = async |w: &mut Write<'_>| {
        let mut post = w.post(1).await.unwrap().unwrap();
        post.post_type = "custom_css".into();
        post.name = b"twentytwentyfive".to_vec();
        post.date = "2020-01-01 00:00:00".into();
        w.insert_post(&post).await.unwrap();
        post.date = "2021-01-01 00:00:00".into();
        let newest = w.insert_post(&post).await.unwrap();
        post.name = b"other".to_vec();
        post.date = "2022-01-01 00:00:00".into();
        w.insert_post(&post).await.unwrap();
        post.name = b"twentytwentyfive".to_vec();
        post.post_type = "post".into();
        w.insert_post(&post).await.unwrap();
        set(w, "ext_css_newest", newest.to_string().as_bytes()).await;
    };
    let found = rolled_back(async |w| {
        css(w).await;
        let newest = crate::options::get_option(w, "ext_css_newest")
            .await?
            .to_int();
        let looked = custom_css_post_lookup(w, THEME.0, THEME.1).await?;
        let mods = crate::options::get_option(w, "theme_mods_twentytwentyfive").await?;
        Ok((newest, looked, mods))
    })
    .await
    .unwrap();
    let (newest, looked, mods_found) = found;
    assert_eq!(looked, Some(newest.cast_unsigned()));
    let found = mods_found.as_array().unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].1, Value::Int(newest));
    // Unless the lookup was kept.
    let kept = async |w: &mut Write<'_>| {
        css(w).await;
        set(w, "theme_mods_twentytwentyfive", mods("i:-1;").as_bytes()).await;
    };
    assert_eq!(looked_up(kept).await.unwrap(), parsed("i:-1;"));
}

/// The newest published global styles post of the theme is its own, the
/// first of a tie.
#[tokio::test]
async fn the_newest_global_styles_post_is_the_theme_s() {
    let found = rolled_back(async |w| {
        let ctx = admin();
        let first = get_user_global_styles_post_id(w, &ctx, THEME.0).await?;
        let mut ids = vec![first];
        for (date, status) in [
            ("2001-01-01 00:00:00", "publish"),
            ("2098-01-01 00:00:00", "publish"),
            ("2098-01-01 00:00:00", "publish"),
            ("2099-01-01 00:00:00", "draft"),
        ] {
            let mut post = w.post(first).await?.unwrap();
            (post.date, post.status) = (date.into(), status.into());
            let id = w.insert_post(&post).await?;
            let theme = [TermRef::Text(THEME.0.as_bytes())];
            wp_set_post_terms(w, id, TermList::List(&theme), Taxonomy::WpTheme, true).await?;
            ids.push(id);
        }
        let again = get_user_global_styles_post_id(w, &ctx, THEME.0).await?;
        Ok((ids, again))
    })
    .await
    .unwrap();
    assert_eq!(found.1, found.0[2]);
    // With only a draft, one is created.
    let created = rolled_back(async |w| {
        let ctx = admin();
        let first = get_user_global_styles_post_id(w, &ctx, THEME.0).await?;
        let mut draft = w.post(first).await?.unwrap();
        draft.status = "draft".into();
        w.update_post(first, &draft).await?;
        let again = get_user_global_styles_post_id(w, &ctx, THEME.0).await?;
        Ok((first, again))
    })
    .await
    .unwrap();
    assert_ne!(created.0, created.1);
}

/// A new post takes the default format where the theme has formats, a page
/// none, nor a format there is no such.
#[tokio::test]
async fn a_new_post_takes_the_default_format() {
    let drafted = rolled_back(async |w| {
        w.add_option("default_post_format", b"aside", "auto")
            .await?;
        let mut formats = Vec::new();
        for (kind, themed) in [("page", true), ("post", true), ("post", false)] {
            let id = get_default_post_to_edit(w, &admin(), (kind, themed)).await?;
            formats.push(w.object_terms(id, "post_format").await?.len());
        }
        let id = get_default_post_to_edit(w, &admin(), ("post", true)).await?;
        for format in ["quote", "standard", "nonsense"] {
            crate::posts::set_post_format(w, id, format.as_bytes()).await?;
            let slugs = w.object_terms(id, "post_format").await?;
            formats.push(slugs.len());
        }
        Ok(formats)
    })
    .await
    .unwrap();
    assert_eq!(drafted, [0, 1, 0, 1, 0, 0]);
}

/// A database error at any statement of an editor's first view, or of a
/// later one with the theme's posts and mods in place, ends it.
#[tokio::test]
async fn database_errors_end_editor_views() {
    let new = async |w: &mut Write<'_>, ()| {
        block_editor_view(w, &admin(), Edited::New("post", true), Some(THEME))
            .await
            .map(drop)
    };
    crate::tests::fails_at_each_step(async |_: &mut Write<'_>| (), new).await;
    let seen = async |w: &mut Write<'_>| {
        get_user_global_styles_post_id(w, &admin(), THEME.0)
            .await
            .unwrap();
        let mods = b"a:1:{s:18:\"custom_css_post_id\";i:1;}";
        w.add_option("theme_mods_twentytwentyfive", mods, "auto")
            .await
            .unwrap();
    };
    let edit = async |w: &mut Write<'_>, ()| {
        block_editor_view(w, &admin(), Edited::Existing(1), Some(THEME))
            .await
            .map(drop)
    };
    crate::tests::fails_at_each_step(seen, edit).await;
}

/// A view for a site served with a theme that is not its own writes the
/// post's auto-draft and lock, and no global styles post or theme mods.
#[tokio::test]
async fn a_view_without_a_theme_writes_no_styles_or_mods() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let (id, styles) = block_editor_view(&mut write, &admin(), Edited::New("page", true), None)
        .await
        .unwrap();
    assert_ne!(id, 0);
    assert_eq!(styles, 0);
    for name in ["theme_mods_ipsum", "theme_mods_labblock"] {
        assert_eq!(write.option_value(name).await.unwrap(), None);
    }
}

/// A post another user holds the lock of is viewed without taking it.
#[tokio::test]
async fn a_view_of_a_held_post_leaves_its_lock() {
    crate::tests::rolled_back(async |w| {
        for (edited, held) in [(Edited::Existing(1), false), (Edited::Held(1), true)] {
            let lock = Value::String(b"5:2".to_vec());
            let any = Value::String(Vec::new());
            update_metadata(w, Meta::Post, 1, "_edit_lock", &lock, &any)
                .await
                .unwrap();
            let (id, _) = block_editor_view(w, &admin(), edited, None).await.unwrap();
            let lock = w.meta_value(Meta::Post, 1, "_edit_lock").await.unwrap();
            let kept = lock.as_deref() == Some(b"5:2");
            assert_eq!((id, kept), (1, held));
        }
    })
    .await;
}

/// `post-new.php` of an extension's type writes an auto-draft of the type
/// and schedules the daily deletion of old ones.
#[tokio::test]
async fn a_new_post_of_an_extension_s_type_is_its_auto_draft() {
    let none = Value::Array(Vec::new());
    let post_type = PostType::registered("ext_item", &none).unwrap();
    let post_type = post_type.with_core_statuses();
    crate::tests::rolled_back(async |w| {
        let hook = "wp_scheduled_auto_draft_delete";
        cron::wp_clear_scheduled_hook(w, hook, &none).await.unwrap();
        let (id, _) = block_editor_view(w, &admin(), Edited::NewOf(&post_type), None)
            .await
            .unwrap();
        let post = w.post(id).await.unwrap().unwrap();
        assert_eq!(
            (post.post_type.as_str(), post.status.as_str(), &*post.title),
            ("ext_item", "auto-draft", &b"Auto Draft"[..])
        );
        let next = cron::wp_next_scheduled(w, hook, &none).await.unwrap();
        assert!(next.is_some());
    })
    .await;
}
