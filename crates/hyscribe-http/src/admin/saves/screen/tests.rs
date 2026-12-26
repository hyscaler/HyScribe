// SPDX-License-Identifier: AGPL-3.0-or-later

//! The screen state's writes against the write oracle
//! (`reference/writes/actions-dashboard.php`), each statement budget short
//! of success failing first, and `wp_user_settings()`'s choices.

use hyscribe_db::{Connection, Writer};
use hyscribe_testkit::fixture_database;
use hyscribe_testkit::writes::check_writes;

use super::super::tests::unread::Unread;
use super::super::tests::{acted, asked, fields, settled, writer};
use super::super::{Ajax, Handler, ajax_handler};
use super::*;

/// The request of `query`, posted by user 1 to the posts list.
fn posted(post: &[(Key, Value)]) -> Asked<'_> {
    asked("/hs-admin/edit?paged=2", &[], post)
}

/// `handler` over the POST `query`, as [`acted`].
pub(in crate::admin::saves) async fn answered<T: super::super::Mailed>(
    writer: &Writer,
    conn: &mut Connection,
    handler: Handler<T>,
    query: &str,
) -> Result<T, Error> {
    let post = fields(query);
    acted(writer, conn, (handler, &Unread::default()), &posted(&post)).await
}

/// `f` as one action on `conn` once every shorter statement budget failed.
pub(in crate::admin::saves) async fn cut<T>(
    writer: &Writer,
    conn: &mut Connection,
    f: impl AsyncFn(&mut Write<'_>) -> Result<T, Error>,
) -> Result<T, Error> {
    settled(async |budget| {
        let mut write = writer.begin_on(conn).await?;
        write.fail_after(budget);
        let done = f(&mut write).await?;
        write.commit().await?;
        Ok(done)
    })
    .await
}

/// The oracle's case `golden` of `query` posted to the action `name`.
pub(in crate::admin::saves) async fn ajax(name: &str, golden: &str, query: &str, answer: Ajax) {
    let writer = writer().await;
    let action = async |conn: &mut Connection, ()| {
        let handler = ajax_handler(name.as_bytes()).unwrap();
        let saved = answered(&writer, conn, handler, query).await;
        assert_eq!(saved.ok(), Some(answer), "{name}");
        Ok(())
    };
    let report = check_writes(&fixture_database(), golden, async |_| Ok(()), action).await;
    report.unwrap();
}

#[tokio::test]
async fn the_scripts_saves_are_php_s() {
    let closed = "closed=dashboard_activity,,0&hidden=dashboard_primary,submitdiv&page=dashboard";
    ajax(
        "closed-postboxes",
        "admin-ajax-closed-postboxes",
        closed,
        Ajax::Text("1".into()),
    )
    .await;
    let hidden = "hidden=author,tags&page=edit-post";
    let one = Ajax::Text("1".into());
    ajax("hidden-columns", "admin-ajax-hidden-columns", hidden, one).await;
    let order = "order[normal]=dashboard_quick_press,dashboard_site_health\
        &order[side]=dashboard_right_now&page_columns=2&page=dashboard";
    let success = Ajax::Json("{\"success\":true}".into());
    ajax(
        "meta-box-order",
        "admin-ajax-meta-box-order",
        order,
        success,
    )
    .await;
    let one = || Ajax::Text("1".into());
    let off = "enabled=0";
    ajax(
        "meta-box-reordering",
        "admin-ajax-meta-box-reordering",
        off,
        one(),
    )
    .await;
    let on = "enabled=1";
    ajax(
        "meta-box-reordering",
        "admin-ajax-meta-box-reordering-on",
        on,
        one(),
    )
    .await;
}

/// The Screen Options form saves its option on every screen, and only it:
/// its nonce never lets a screen's own action through.
#[test]
fn screen_options_go_first() {
    for screen in ["edit", "edit-comments", "edit-tags", "users", "comment"] {
        let handler = super::super::handler(screen, b"screen-options");
        let first = handler.is_some_and(|h| std::ptr::fn_addr_eq(h, options as Handler));
        assert!(first, "{screen}");
    }
}

#[tokio::test]
async fn the_screen_options_form_is_php_s() {
    let writer = writer().await;
    let action = async |conn: &mut Connection, ()| {
        let form = "wp_screen_options[option]=edit_post_per_page&wp_screen_options[value]=5";
        let saved = answered(&writer, conn, options, form).await;
        assert!(matches!(saved, Ok(Answer::Redirect(to)) if to == "/hs-admin/edit"));
        Ok(())
    };
    let db = fixture_database();
    let report = check_writes(&db, "admin-screen-options", async |_| Ok(()), action).await;
    report.unwrap();
}

/// The setting a list's `mode` sets.
const MODE: &str = "posts_list_mode";

/// The settings `found` with `mode`, saved as user 1.
async fn settings(writer: &Writer, conn: &mut Connection, found: &Found<'_>, mode: Option<&str>) {
    let set = mode.map(|mode| (MODE, mode));
    let synced = sync(found, set, crate::now());
    let saved = cut(writer, conn, async |w| {
        Ok(save_settings(w, 1, &synced, (crate::now(), true)).await?)
    });
    saved.await.unwrap();
}

#[tokio::test]
async fn the_settings_a_view_saves_are_php_s() {
    let writer = writer().await;
    let found = |cookie| Found {
        cookie: Some(cookie),
        time: Some(b"1"),
        stored: None,
        saved: None,
    };
    let newer = async |conn: &mut Connection, ()| {
        settings(&writer, conn, &found(b"mfold=f&editor=html"), None).await;
        Ok(())
    };
    let db = fixture_database();
    let report = check_writes(&db, "admin-user-settings-newer", async |_| Ok(()), newer).await;
    report.unwrap();
    let mode = async |conn: &mut Connection, ()| {
        settings(&writer, conn, &found(b"mfold=f"), Some("excerpt")).await;
        Ok(())
    };
    let report = check_writes(&db, "admin-user-settings-mode", async |_| Ok(()), mode).await;
    report.unwrap();
}

fn text_value(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

/// `wp_user_settings()`'s choices and `set_user_setting()`'s settings.
#[test]
fn settings_sync_as_php_s() {
    let found =
        |cookie: Option<&'static [u8]>, time: Option<&'static [u8]>, stored: Option<&str>| Found {
            cookie,
            time,
            stored: stored.map(text_value),
            saved: Some(Value::Int(100)),
        };
    let set = |settings: &str| Synced {
        cookie: Some(settings.as_bytes().to_vec()),
        ..Synced::default()
    };
    // No cookie: the cookies are set from the option.
    assert_eq!(sync(&found(None, None, None), None, 200), set(""));
    assert_eq!(sync(&found(None, None, Some("a=1")), None, 200), set("a=1"));
    // The same settings (once cleaned): nothing.
    let same = found(Some(b"a=1!"), None, Some("a=1"));
    assert_eq!(sync(&same, None, 200), Synced::default());
    // A newer cookie is saved, an older one replaced.
    let newer = Synced {
        newer: Some(b"b=2".to_vec()),
        ..Synced::default()
    };
    assert_eq!(
        sync(&found(Some(b"b=2"), Some(b"1x01"), Some("a=1")), None, 200),
        newer
    );
    assert_eq!(
        sync(&found(Some(b"b=2"), Some(b"100"), Some("a=1")), None, 200),
        set("a=1")
    );
    // A list's mode joins the cookie's settings, cleaned, or the option's.
    let mode = |found: &Found, mode| {
        sync(found, Some((MODE, mode)), 200)
            .set
            .map(String::from_utf8)
    };
    let cookie = found(
        Some(b"a=1&0=x&b[]=y&c=d.e&posts_list_mode=list"),
        None,
        Some("z=9"),
    );
    let joined = "a=1&b=y&c=de&posts_list_mode=excerpt";
    let array = found(None, None, Some("b[]=y"));
    assert_eq!(
        mode(&array, "list"),
        Some(Ok("b=Array&posts_list_mode=list".into()))
    );
    assert_eq!(mode(&cookie, "excerpt"), Some(Ok(joined.into())));
    assert_eq!(
        mode(&found(Some(b"=a&b=1"), None, Some("z=9")), "list"),
        Some(Ok("posts_list_mode=list".into()))
    );
    assert_eq!(
        mode(&found(None, None, Some("z=9")), "list"),
        Some(Ok("z=9&posts_list_mode=list".into()))
    );
    assert_eq!(
        mode(&found(None, None, Some("0")), "list"),
        Some(Ok("posts_list_mode=list".into()))
    );
    // Once the mode is saved, the cookie is older than the settings.
    let saved = sync(
        &found(Some(b"z=9"), Some(b"150"), None),
        Some((MODE, "list")),
        200,
    );
    assert_eq!(saved.cookie, saved.set);
    let later = sync(
        &found(Some(b"z=9"), Some(b"300"), None),
        Some((MODE, "list")),
        200,
    );
    assert_eq!(later.newer, Some(b"z=9".to_vec()));
}

/// `handler` over the POST `query` in `write`, which is rolled back with it.
pub(in crate::admin::saves) async fn run<T>(
    write: &mut Write<'_>,
    handler: Handler<T>,
    query: &str,
) -> Result<T, super::super::Stop<T>> {
    let post = fields(query);
    handler(write, &posted(&post), &Unread::default()).await
}

/// User 1's meta `key`, as stored.
pub(in crate::admin::saves) async fn meta(write: &mut Write<'_>, key: &str) -> Option<Vec<u8>> {
    let rows = write.object_meta(Meta::User, 1).await.unwrap();
    rows.into_iter().find(|(name, _)| name == key.as_bytes())?.1
}

/// What PHP does not save, or cannot: lists given as arrays, screen options
/// a default install does not save, a mode given as an array.
#[tokio::test]
async fn what_is_not_saved() {
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    fn unported<T>(saved: Result<T, super::super::Stop<T>>) -> bool {
        matches!(saved, Err(super::super::Stop::Failed(Error::Unported(_))))
    }
    assert!(unported(
        run(&mut write, closed_postboxes, "closed[]=a&page=x").await
    ));
    assert!(unported(
        run(&mut write, closed_postboxes, "closed=a&hidden[]=b&page=x").await
    ));
    assert!(unported(
        run(&mut write, hidden_columns, "hidden[]=a&page=x").await
    ));
    for form in [
        "wp_screen_options[value]=5",
        "wp_screen_options[option]=Edit_post_per_page&wp_screen_options[value]=5",
        "wp_screen_options[option]=edit_post_per_page&wp_screen_options[value]=0",
        "wp_screen_options[option]=edit_post_per_page&wp_screen_options[value]=1000",
        "wp_screen_options[option]=layout_columns&wp_screen_options[value]=2",
        "wp_screen_options[option]=edit_post_per_page&wp_screen_options[value]=5&mode[]=x",
    ] {
        assert!(unported(run(&mut write, options, form).await), "{form}");
    }
    let referer = "&_wp_http_referer=%2Fhs-admin%2Fedit-tags%3Fpaged%3D3%26taxonomy%3Dcategory";
    let terms = "wp_screen_options[option]=edit_category_per_page&wp_screen_options[value]=7";
    let to = run(&mut write, options, &format!("{terms}{referer}&mode=a'b")).await;
    let back = "/hs-admin/edit-tags?taxonomy=category&mode=a\\'b";
    assert!(matches!(to, Ok(Answer::Redirect(to)) if to == back));
    let users = "wp_screen_options[option]=users-per-page&wp_screen_options[value]=7";
    let to = run(&mut write, options, users).await;
    assert!(matches!(to, Ok(Answer::Redirect(to)) if to == "/hs-admin/edit"));
    // The post types extensions registered are saved as core's are.
    let product = "wp_screen_options[option]=edit_ext_product_per_page&wp_screen_options[value]=50";
    let to = run(&mut write, options, product).await;
    assert!(matches!(to, Ok(Answer::Redirect(to)) if to == "/hs-admin/edit"));
    assert_eq!(
        meta(&mut write, "edit_ext_product_per_page").await,
        Some(b"50".to_vec())
    );
    let other = "wp_screen_options[option]=edit_ext_other_per_page&wp_screen_options[value]=50";
    assert!(unported(run(&mut write, options, other).await));
    let seven = Some(b"7".to_vec());
    assert_eq!(meta(&mut write, "edit_category_per_page").await, seven);
    assert_eq!(meta(&mut write, "users_per_page").await, seven);
    // A lone order, columns given as an array, an empty order kept.
    for query in [
        "order=a&page_columns[]=x&page=p",
        "order[]=&page_columns=0&page=q",
    ] {
        assert!(run(&mut write, meta_box_order, query).await.is_ok());
    }
    let order = |text: &str| Some(text.as_bytes().to_vec());
    assert_eq!(
        meta(&mut write, "meta-box-order_p").await,
        order("a:1:{i:0;s:1:\"a\";}")
    );
    assert_eq!(meta(&mut write, "screen_layout_p").await, order("1"));
    assert_eq!(
        meta(&mut write, "meta-box-order_q").await,
        order("a:1:{i:0;s:0:\"\";}")
    );
    assert_eq!(meta(&mut write, "screen_layout_q").await, None);
    // No order, the columns left to the screen; a backslash kept, as PHP
    // slashes the request.
    assert!(run(&mut write, meta_box_order, "page=r").await.is_ok());
    assert!(
        run(&mut write, meta_box_order, "page_columns=auto&page=s")
            .await
            .is_ok()
    );
    assert_eq!(meta(&mut write, "screen_layout_s").await, order("auto"));
    assert_eq!(meta(&mut write, "meta-box-order_r").await, None);
    assert_eq!(meta(&mut write, "screen_layout_r").await, order("auto"));
    assert!(
        run(&mut write, hidden_columns, "hidden=0&page=h")
            .await
            .is_ok()
    );
    assert_eq!(
        meta(&mut write, "managehcolumnshidden").await,
        order("a:0:{}")
    );
    assert!(
        run(&mut write, closed_postboxes, "closed=a%5Cb&page=c")
            .await
            .is_ok()
    );
    let closed = order("a:1:{i:0;s:3:\"a\\b\";}");
    assert_eq!(meta(&mut write, "closedpostboxes_c").await, closed);
}
