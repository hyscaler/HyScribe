// SPDX-License-Identifier: AGPL-3.0-or-later

//! The media library's Ajax answers of `reference/media-ajax/golden.sh`,
//! sent to hs-admin over `reference/attachment-edit/content.sql` on
//! `wordpress_saves`.

use std::sync::Arc;

use axum::response::Response;
use hyscribe_config::Mode;
use hyscribe_db::Writer;
use hyscribe_phpser::{Key, Value, json_encode};
use sqlx::{Connection as _, Executor as _};

use crate::Site;
use crate::admin::media::image_edits::within_separately;
use crate::admin::tests::{SAVES, logged_in, page_of, send, session_nonce, with_values};

pub(crate) const GOLDEN: &str = include_str!("../../../tests/golden/media-ajax.tsv");

/// A row of the golden: who sent what, and PHP's answer.
pub(crate) struct Case<'a> {
    pub(crate) role: &'a str,
    pub(crate) flags: &'a str,
    pub(crate) body: &'a str,
    pub(crate) status: u16,
    pub(crate) headers: &'a str,
    pub(crate) answer: String,
}

/// The golden's rows, their answers under hs-admin's URLs.
pub(crate) fn cases() -> Vec<Case<'static>> {
    GOLDEN
        .lines()
        .map(|line| {
            let [role, flags, body, status, headers, answer] =
                line.splitn(6, '\t').collect::<Vec<_>>()[..]
            else {
                panic!("{line}");
            };
            Case {
                role,
                flags,
                body,
                status: status.parse().unwrap(),
                headers,
                answer: hyscribe_testkit::hs_admin_page(answer),
            }
        })
        .collect()
}

/// A connection to `db`.
pub(crate) async fn connect(db: &hyscribe_config::Database) -> sqlx::MySqlConnection {
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    sqlx::MySqlConnection::connect_with(&options).await.unwrap()
}

/// `wordpress_saves` afresh with the fixture and the media's content.
pub(crate) async fn loaded() -> hyscribe_config::Database {
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let content = include_str!("../../../../../reference/attachment-edit/content.sql");
    let ran = hyscribe_testkit::writes::run_sql(&db, content.to_string());
    ran.await.unwrap();
    db
}

/// User 1 in `role`, as the oracle's must-use plugin makes them.
pub(crate) async fn as_role(db: &hyscribe_config::Database, role: &str) {
    let caps = format!("a:1:{{s:{}:\"{role}\";b:1;}}", role.len());
    let sql = format!(
        "UPDATE wp_usermeta SET meta_value = '{caps}' WHERE user_id = 1 AND meta_key = 'wp_capabilities'"
    );
    hyscribe_testkit::writes::run_sql(db, sql).await.unwrap();
}

/// The site on `db`, writing, with `MEDIA_TRASH` as `trash`, and its login
/// cookies.
pub(crate) async fn site(
    db: &hyscribe_config::Database,
    dir: &std::path::Path,
    trash: bool,
) -> (Arc<Site>, String) {
    site_within(db, dir, trash, hyscribe_config::ImageLimits::default()).await
}

/// [`site`] with images held to `limits`.
pub(crate) async fn site_within(
    db: &hyscribe_config::Database,
    dir: &std::path::Path,
    trash: bool,
    limits: hyscribe_config::ImageLimits,
) -> (Arc<Site>, String) {
    let (site, cookies) = logged_in(hyscribe_testkit::saves::name(), dir).await;
    let writer = Writer::open(db, Mode::Primary).await.unwrap();
    let constants = hyscribe_config::Constants {
        media_trash: trash,
        ..hyscribe_config::Constants::default()
    };
    let uploads = crate::uploads::Uploads::new(dir.join("uploads"), 1 << 20, limits);
    let site = Arc::try_unwrap(site).ok().unwrap().with_writer(writer);
    let site = site.with_constants(constants).with_uploads(uploads);
    (Arc::new(site), cookies)
}

/// [`site`] with no uploads folder to write to.
pub(crate) async fn site_without_uploads(
    db: &hyscribe_config::Database,
    dir: &std::path::Path,
) -> (Arc<Site>, String) {
    let (site, cookies) = logged_in(hyscribe_testkit::saves::name(), dir).await;
    let writer = Writer::open(db, Mode::Primary).await.unwrap();
    let site = Arc::try_unwrap(site).ok().unwrap().with_writer(writer);
    (Arc::new(site), cookies)
}

/// `body` sent to `admin-ajax`, its nonces the session's.
pub(crate) async fn sent(site: &Arc<Site>, cookies: &str, body: &str) -> Response {
    let mut body = body.to_string();
    while let Some((head, tail)) = body.split_once("%nonce:") {
        let (action, rest) = tail.split_once('%').unwrap();
        let nonce = session_nonce(site, cookies, action).await;
        body = format!("{head}{nonce}{rest}");
    }
    let form = ("application/x-www-form-urlencoded", body.as_str());
    send(site, "POST", "/hs-admin/admin-ajax", cookies, Some(form)).await
}

/// The answer key of a query's order, which MariaDB leaves ties of in no
/// set order.
fn order_key(what: &str) -> &'static str {
    let orders = [
        ("orderby]=title", "title"),
        ("orderby]=name", "name"),
        ("orderby]=modified", "modified"),
        ("orderby]=parent", "uploadedTo"),
        ("orderby]=author", "author"),
        ("orderby]=menu_order", "menuOrder"),
        ("orderby]=ID", "id"),
        ("orderby]=post__in", "id"),
    ];
    let found = orders.iter().find(|(asked, _)| what.contains(asked));
    found.map_or("date", |(_, key)| key)
}

/// `ours` answers as `php` does: a list in the same order of its sort key,
/// each attachment the same, its nonces the session's.
fn settled(php: &str, ours: &str, what: &str) {
    let decoded = |json: &str| hyscribe_phpser::json_decode(json.as_bytes());
    let list = |json: Option<Value>| {
        let data = json?.get_str("data")?.clone();
        data.as_array().map(<[_]>::to_vec)
    };
    let (Some(theirs), Some(mine)) = (list(decoded(php)), list(decoded(ours))) else {
        assert_eq!(with_values(php, ours), ours, "{what}");
        return;
    };
    let key = order_key(what);
    let keys = |list: &[(Key, Value)]| -> Vec<Vec<u8>> {
        let key = |entry: &Value| entry.get_str(key).map(Value::to_php_string);
        list.iter()
            .map(|(_, entry)| key(entry).unwrap_or_default())
            .collect()
    };
    assert_eq!(keys(&mine), keys(&theirs), "{what}");
    let by_id = |list: &[(Key, Value)]| {
        let mut list: Vec<_> = list.iter().map(|(_, entry)| entry.clone()).collect();
        list.sort_by_key(|entry| entry.get_str("id").map_or(0, Value::to_int));
        list
    };
    for (theirs, mine) in by_id(&theirs).iter().zip(by_id(&mine)) {
        let encode = |entry: &Value| String::from_utf8(json_encode(entry).unwrap()).unwrap();
        let (theirs, mine) = (encode(theirs), encode(&mine));
        assert_eq!(with_values(&theirs, &mine), mine, "{what}");
    }
}

/// `"modified":<ms>` of an answer written now, as the golden masks it.
fn now_masked(answer: &str) -> String {
    match answer.split_once("\"modified\":") {
        Some((head, tail)) => {
            let digits = tail.bytes().take_while(u8::is_ascii_digit).count();
            let rest = tail.get(digits..).unwrap_or_default();
            format!("{head}\"modified\":%now%{rest}")
        }
        None => answer.to_string(),
    }
}

/// `rand=<n>` of an answer, which the golden masks as `rand=%rand%`.
fn rand_masked(answer: &str) -> String {
    let mut out = String::new();
    let mut rest = answer;
    while let Some((head, tail)) = rest.split_once("rand=") {
        let digits = tail.bytes().take_while(u8::is_ascii_digit).count();
        out.push_str(head);
        out.push_str("rand=%rand%");
        rest = tail.get(digits..).unwrap_or_default();
    }
    out.push_str(rest);
    out
}

/// Each role's saves and deletes, refused or written, answer as PHP's,
/// each write over the content afresh; a deleted image's files go with
/// it, and only they.
#[tokio::test(flavor = "multi_thread")]
async fn media_writes_match_php() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("uploads/2026/05");
    std::fs::create_dir_all(&folder).unwrap();
    let names = ["big-scaled.jpg", "big-150x150.jpg", "big.jpg", "binned.png"];
    for name in names {
        std::fs::write(folder.join(name), b"x").unwrap();
    }
    let writes = cases();
    let writes = writes.iter().filter(|case| {
        !["action=query-attachments", "action=get-attachment"]
            .iter()
            .any(|action| case.body.starts_with(action))
            && !case.flags.contains("get")
    });
    let mut compared = 0;
    let mut db = loaded().await;
    for case in writes {
        as_role(&db, case.role).await;
        let (site, cookies) = site(&db, dir.path(), case.flags.contains("trash")).await;
        let response = sent(&site, &cookies, case.body).await;
        let what = format!("{} {}", case.role, case.body);
        assert_eq!(response.status().as_u16(), case.status, "{what}");
        let ours = rand_masked(&now_masked(&page_of(response).await));
        settled(&case.answer, &ours, &what);
        compared += 1;
        // As the golden does, a write is undone after its case.
        if case.flags.contains("restore") {
            db = loaded().await;
        }
    }
    assert_eq!(compared, 63);
    let kept: Vec<_> = names
        .iter()
        .filter(|name| folder.join(name).exists())
        .collect();
    assert_eq!(kept, [&"binned.png"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_admin_moves_the_old_logo() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let db = loaded().await;
    let mut conn = connect(&db).await;
    for sql in [
        "DELETE FROM wp_options WHERE option_name IN ('theme_mods_twentytwentyfive', 'current_theme')",
        r#"INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('mods_Twenty Twenty-Five', 'a:1:{s:11:"custom_logo";i:807;}', 'off')"#,
    ] {
        conn.execute(sql).await.unwrap();
    }
    hyscribe_db::cache::flush(&db);
    let (site, cookies) = site(&db, dir.path(), false).await;
    let modern = "theme_mods_twentytwentyfive";
    let legacy = "mods_Twenty Twenty-Five";
    let mut write = site.writer.as_ref().unwrap().begin().await.unwrap();
    write.update_option("blogname", b"Pending").await.unwrap();
    tokio::task::block_in_place(|| {
        let reads = crate::reads::Reads::new(&site, tokio::runtime::Handle::current());
        let mods = reads.mods("twentytwentyfive", false);
        assert_eq!(mods.get_str("custom_logo"), Some(&Value::Int(807)));
        {
            let (jobs, _) = tokio::sync::mpsc::channel(1);
            let _inside = hyscribe_db::Within::action(jobs, write.wrote());
            assert_eq!(reads.mods("twentytwentyfive", true), mods);
            assert!(!reads.met_error());
        }
        reads.fail(hyscribe_db::DbError::out_of_time());
        assert_eq!(reads.mods("twentytwentyfive", true), mods);
    });
    drop(write);
    assert!(site.db.option(modern).await.unwrap().is_none());
    let kept = site.db.option(legacy).await.unwrap().unwrap();
    let response = sent(&site, &cookies, "action=get-attachment&id=807").await;
    let logo = page_of(response).await;
    assert!(logo.ends_with("\"mediaStates\":\"Logo\"}}"), "{logo}");
    assert!(site.db.option(legacy).await.unwrap().is_none());
    assert_eq!(site.db.option(modern).await.unwrap(), Some(kept));
}

#[tokio::test(flavor = "multi_thread")]
async fn another_theme_s_old_mods_are_found_under_its_own_name() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let db = loaded().await;
    let mut conn = connect(&db).await;
    for sql in [
        "DELETE FROM wp_options WHERE option_name IN ('theme_mods_twentytwentyfour', 'current_theme')",
        r#"INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('mods_Twenty Twenty-Four', 'a:1:{s:11:"custom_logo";i:5;}', 'off')"#,
    ] {
        conn.execute(sql).await.unwrap();
    }
    hyscribe_db::cache::flush(&db);
    let (site, _) = site(&db, dir.path(), false).await;
    tokio::task::block_in_place(|| {
        let reads = crate::reads::Reads::new(&site, tokio::runtime::Handle::current());
        let mods = reads.mods("twentytwentyfour", false);
        assert_eq!(mods.get_str("custom_logo"), Some(&Value::Int(5)));
    });
}

/// The site icon's and logo's states, a size read from the file where the
/// metadata has none, a parent edited in the site editor, and what is not
/// ported: a file by its absolute path.
#[tokio::test(flavor = "multi_thread")]
async fn states_and_file_sizes() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let db = loaded().await;
    let mut conn = connect(&db).await;
    for sql in [
        "UPDATE wp_options SET option_value = '801' WHERE option_name = 'site_icon'",
        "INSERT INTO wp_options (option_name, option_value) VALUES \
         ('theme_mods_twentytwentyfive', 'a:1:{s:11:\"custom_logo\";i:807;}') \
         ON DUPLICATE KEY UPDATE option_value = VALUES(option_value)",
        r#"UPDATE wp_postmeta SET meta_value = 'a:1:{s:8:"filesize";i:0;}' WHERE meta_id = 805"#,
        "UPDATE wp_postmeta SET meta_value = 'a:0:{}' WHERE meta_id = 807",
        "UPDATE wp_postmeta SET meta_value = '/srv/notes' WHERE meta_id = 806",
        "UPDATE wp_posts SET post_type = 'wp_template' WHERE ID = 806",
        // The logo has no file, so no size; a song's featured image is gone.
        "UPDATE wp_postmeta SET meta_value = '' WHERE meta_id = 810",
        "UPDATE wp_postmeta SET meta_value = 'a:0:{}' WHERE meta_id = 811",
        "UPDATE wp_postmeta SET meta_value = '-5' WHERE post_id = 817 AND meta_key = '_thumbnail_id'",
        // Full sizes: whole, without a height, a width, or a file.
        r#"UPDATE wp_postmeta SET meta_value = 'a:2:{s:9:"mime_type";s:9:"video/mp4";s:5:"sizes";a:1:{s:4:"full";a:3:{s:4:"file";s:5:"f.png";s:5:"width";i:10;s:6:"height";i:20;}}}' WHERE post_id = 818 AND meta_key = '_wp_attachment_metadata'"#,
        r#"UPDATE wp_postmeta SET meta_value = 'a:1:{s:5:"sizes";a:1:{s:4:"full";a:2:{s:4:"file";s:5:"g.png";s:5:"width";i:5;}}}' WHERE post_id = 819 AND meta_key = '_wp_attachment_metadata'"#,
        r#"UPDATE wp_postmeta SET meta_value = 'a:1:{s:5:"sizes";a:1:{s:4:"full";a:1:{s:4:"file";s:5:"h.png";}}}' WHERE post_id = 817 AND meta_key = '_wp_attachment_metadata'"#,
        r#"UPDATE wp_postmeta SET meta_value = 'a:1:{s:5:"sizes";a:1:{s:4:"full";a:3:{s:4:"file";s:0:"";s:5:"width";i:1;s:6:"height";i:2;}}}' WHERE post_id = 820 AND meta_key = '_wp_attachment_metadata'"#,
    ] {
        conn.execute(sql).await.unwrap();
    }
    hyscribe_db::cache::flush(&db);
    let folder = dir.path().join("uploads/2025/12");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("report.pdf"), b"pdf").unwrap();
    let (site, cookies) = site(&db, dir.path(), false).await;
    let answer = async |id: u64| {
        let response = sent(&site, &cookies, &format!("action=get-attachment&id={id}")).await;
        (response.status().as_u16(), page_of(response).await)
    };
    let (_, icon) = answer(801).await;
    assert!(icon.ends_with("\"mediaStates\":\"Site Icon\"}}"), "{icon}");
    let (_, logo) = answer(807).await;
    assert!(logo.ends_with("\"mediaStates\":\"Logo\"}}"), "{logo}");
    let (_, report) = answer(802).await;
    assert!(report.contains("\"filesizeInBytes\":3,"), "{report}");
    // A stored size is the size, whatever the file.
    let (_, data) = answer(808).await;
    assert!(data.contains("\"filesizeInBytes\":100,"), "{data}");
    // A file outside the uploads has no size, and does not fail the answer.
    let (status, outside) = answer(803).await;
    assert_eq!(status, 200);
    assert!(!outside.contains("filesizeInBytes"), "{outside}");
    let (_, dot) = answer(805).await;
    let link = r#""uploadedToLink":"http:\/\/127.0.0.1:8081\/hs-admin\/site-editor?p=\/wp_template\/twentytwentyfive%2F%2F&canvas=edit""#;
    assert!(dot.contains(link), "{dot}");
    assert!(!logo.contains("filesizeInBytes"), "{logo}");
    let (_, song) = answer(817).await;
    assert!(!song.contains("\"thumb\""), "{song}");
    let (_, video) = answer(818).await;
    let full = "\\/2026\\/06\\/f.png\",\"height\":20,\"width\":10,\"orientation\":\"portrait\"}}";
    assert!(video.contains(full), "{video}");
    for id in [817, 819, 820] {
        let (_, bare) = answer(id).await;
        assert!(bare.contains("\"sizes\":[]"), "{bare}");
    }
    // A list holds an attachment whose file is outside the uploads beside a
    // good one.
    let query = "action=query-attachments&query[post__in][]=803&query[post__in][]=802&query[posts_per_page]=5";
    let (status, listed) = {
        let response = sent(&site, &cookies, query).await;
        (response.status().as_u16(), page_of(response).await)
    };
    assert_eq!(status, 200, "{listed}");
    assert!(listed.contains("\"id\":803,") && listed.contains("\"filesizeInBytes\":3,"));
    // What cannot be shown is not ported, as is a query PHP's own arguments
    // make of it.
    let odd = "action=query-attachments&query[author][]=1";
    assert_eq!(sent(&site, &cookies, odd).await.status().as_u16(), 501);
    let nonce = "nonce=%nonce:update-post_803%";
    let save = format!("action=save-attachment-compat&id=803&{nonce}&attachments[803][a]=b");
    // A save is done once it is written, so its answer leaves the size out.
    let saved = sent(&site, &cookies, &save).await;
    assert_eq!(saved.status().as_u16(), 200);
    let saved = page_of(saved).await;
    assert!(saved.contains("\"id\":803,"), "{saved}");
    assert!(!saved.contains("filesizeInBytes"), "{saved}");
    let scalar = format!("action=save-attachment-compat&id=803&{nonce}&attachments=x");
    assert_eq!(sent(&site, &cookies, &scalar).await.status().as_u16(), 501);
    // Without an uploads folder a file's size is left out.
    let (bare, bare_cookies) = logged_in(hyscribe_testkit::saves::name(), dir.path()).await;
    let read = sent(&bare, &bare_cookies, "action=get-attachment&id=802").await;
    assert_eq!(read.status().as_u16(), 200);
    assert!(!page_of(read).await.contains("filesizeInBytes"));
}

/// `upload.php`'s bulk actions in list mode: checked as PHP checks them,
/// refused before the first write, written, or not ported.
#[tokio::test(flavor = "multi_thread")]
async fn bulk_actions_are_checked() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let db = loaded().await;
    let mut conn = connect(&db).await;
    let mode = "INSERT INTO wp_usermeta (user_id, meta_key, meta_value) \
                VALUES (1, 'wp_media_library_mode', 'list')";
    conn.execute(mode).await.unwrap();
    hyscribe_db::cache::flush(&db);
    let (first, cookies) = site(&db, dir.path(), false).await;
    let nonce = session_nonce(&first, &cookies, "bulk-media").await;
    let asked = async |query: &str| {
        let uri = format!("/hs-admin/upload?{query}&_wpnonce={nonce}");
        send(&first, "GET", &uri, &cookies, None).await
    };
    let status = async |query: &str| asked(query).await.status().as_u16();
    assert_eq!(status("action=trash&media[]=810").await, 500);
    assert_eq!(status("action=untrash&media[]=801").await, 500);
    assert_eq!(status("action=delete&media[]=1").await, 500);
    assert_eq!(status("action=delete&ids=1,2").await, 500);
    // Attaching to the parent a file has, and detaching what is not there, change nothing.
    let attach = "action=attach&found_post_id=1&media[]=801";
    assert_eq!(status(attach).await, 302);
    let detach = "action=detach&parent_post_id=1&media[]=99999";
    assert_eq!(status(detach).await, 302);
    assert_eq!(status("action=bogus&media[]=801").await, 302);
    assert_eq!(status("action=delete&media=").await, 500);
    let deleted = asked("action=delete&media[]=802").await;
    assert_eq!(deleted.headers()["location"], "upload?deleted=1");
    let bad = "/hs-admin/upload?action=delete&media[]=801&_wpnonce=bad";
    let refused = send(&first, "GET", bad, &cookies, None).await;
    assert_eq!(refused.status().as_u16(), 403);
    let emptied = asked("action=-1&delete_all=Empty").await;
    assert_eq!(emptied.headers()["location"], "upload?deleted=1");
    // In the grid the same arguments are the screen's, not an action.
    let mode = |mode: &str| {
        format!(
            "UPDATE wp_usermeta SET meta_value = '{mode}' WHERE meta_key = 'wp_media_library_mode'"
        )
    };
    conn.execute(sqlx::AssertSqlSafe(mode("grid")))
        .await
        .unwrap();
    hyscribe_db::cache::flush(&db);
    assert_ne!(status("action=delete&media[]=803").await, 302);
    // The list's form names its mode, whatever the user's is.
    let listed = asked("mode=list&action=delete&media[]=801").await;
    assert_eq!(listed.headers()["location"], "upload?deleted=1");
    conn.execute(sqlx::AssertSqlSafe(mode("list")))
        .await
        .unwrap();
    hyscribe_db::cache::flush(&db);
    as_role(&db, "author").await;
    let (as_user, cookies) = site(&db, dir.path(), false).await;
    let nonce = session_nonce(&as_user, &cookies, "bulk-media").await;
    let uri = format!("/hs-admin/upload?action=delete&media[]=803&_wpnonce={nonce}");
    let denied = send(&as_user, "GET", &uri, &cookies, None).await;
    assert_eq!(denied.status().as_u16(), 500);
    as_role(&db, "subscriber").await;
    let (as_user, cookies) = site(&db, dir.path(), false).await;
    let uri = "/hs-admin/upload?action=delete&media[]=803";
    let denied = send(&as_user, "GET", uri, &cookies, None).await;
    assert_eq!(denied.status().as_u16(), 403);
}

/// The library's view keeps the mode it is asked for as the user's, which
/// the next view shows; another mode, another screen and a user who may not
/// upload keep none.
#[tokio::test(flavor = "multi_thread")]
async fn the_library_keeps_the_mode_asked_for() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let db = loaded().await;
    let kept = async || {
        let mut conn = connect(&db).await;
        let sql = "SELECT meta_value FROM wp_usermeta WHERE meta_key = 'wp_media_library_mode'";
        let row: Option<String> = sqlx::query_scalar(sql)
            .fetch_optional(&mut conn)
            .await
            .unwrap();
        row
    };
    let (first, cookies) = site(&db, dir.path(), false).await;
    let view = async |uri: &str| {
        let answer = send(&first, "GET", uri, &cookies, None).await;
        page_of(answer).await.contains("id=\"posts-filter\"")
    };
    assert!(!view("/hs-admin/upload").await);
    assert!(!view("/hs-admin/upload?mode=table").await);
    assert!(!view("/hs-admin/upload?mode[]=list").await);
    view("/hs-admin/index?mode=list").await;
    assert_eq!(kept().await, None);
    assert!(view("/hs-admin/upload?mode=list").await);
    assert_eq!(kept().await.as_deref(), Some("list"));
    assert!(view("/hs-admin/upload").await);
    assert!(!view("/hs-admin/upload?mode=grid").await);
    assert_eq!(kept().await.as_deref(), Some("grid"));
    assert!(!view("/hs-admin/upload").await);
    // The list's search form sends its own address, taken out by a redirect.
    assert!(!view("/hs-admin/upload?mode=list&_wp_http_referer=%2Fx").await);
    assert_eq!(kept().await.as_deref(), Some("list"));
    as_role(&db, "subscriber").await;
    let (as_user, cookies) = site(&db, dir.path(), false).await;
    let refused = send(
        &as_user,
        "GET",
        "/hs-admin/upload?mode=list",
        &cookies,
        None,
    )
    .await;
    assert_eq!(refused.status().as_u16(), 403);
    assert_eq!(kept().await.as_deref(), Some("list"));
}

/// Each role's attachment queries and single attachments answer as PHP's,
/// with their counts, with `MEDIA_TRASH` off and on.
#[tokio::test(flavor = "multi_thread")]
async fn media_reads_match_php() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let db = loaded().await;
    let reads = cases();
    let reads = reads.iter().filter(|case| {
        ["action=query-attachments", "action=get-attachment"]
            .iter()
            .any(|action| case.body.starts_with(action))
    });
    let mut compared = 0;
    for role in [
        "administrator",
        "editor",
        "author",
        "contributor",
        "subscriber",
    ] {
        as_role(&db, role).await;
        let sites = [
            site(&db, dir.path(), false).await,
            site(&db, dir.path(), true).await,
        ];
        for case in reads.clone().filter(|case| case.role == role) {
            let (site, cookies) = &sites[usize::from(case.flags.contains("trash"))];
            let response = sent(site, cookies, case.body).await;
            let what = format!("{role} {}", case.body);
            assert_eq!(response.status().as_u16(), case.status, "{what}");
            let header = |name| {
                let value = response.headers().get(name);
                value
                    .map_or("", |value| value.to_str().unwrap())
                    .to_string()
            };
            let headers = format!("{},{}", header("x-wp-total"), header("x-wp-totalpages"));
            assert_eq!(headers, case.headers, "{what}");
            let ours = page_of(response).await;
            settled(&case.answer, &ours, &what);
            compared += 1;
        }
    }
    assert_eq!(compared, 66);
    // The library's screens are not ported with `MEDIA_TRASH`.
    let (trash, cookies) = site(&db, dir.path(), true).await;
    let response = send(&trash, "GET", "/hs-admin/upload", &cookies, None).await;
    assert_eq!(response.status().as_u16(), 501);
}

/// `query` sent to `admin-ajax` as a GET request, its nonces the session's.
async fn got(site: &Arc<Site>, cookies: &str, query: &str) -> Response {
    let mut query = query.to_string();
    while let Some((head, tail)) = query.split_once("%nonce:") {
        let (action, rest) = tail.split_once('%').unwrap();
        let nonce = session_nonce(site, cookies, action).await;
        query = format!("{head}{nonce}{rest}");
    }
    send(
        site,
        "GET",
        &format!("/hs-admin/admin-ajax?{query}"),
        cookies,
        None,
    )
    .await
}

/// A file of the image crate's corpus.
fn corpus(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/../hyscribe-image/tests/corpus/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(path).unwrap()
}

/// `text` percent-encoded for a query string.
fn urlencoded(text: &str) -> String {
    let plain = |byte: &u8| byte.is_ascii_alphanumeric() || b"-_.".contains(byte);
    text.bytes()
        .map(|byte| match plain(&byte) {
            true => char::from(byte).to_string(),
            false => format!("%{byte:02X}"),
        })
        .collect()
}

/// The preview of the attachment `id` for `history`, and its nonce the session's.
async fn previewed(site: &Arc<Site>, cookies: &str, id: u64, history: &str) -> Response {
    let nonce = session_nonce(site, cookies, &format!("image_editor-{id}")).await;
    let history = urlencoded(history);
    let uri = format!(
        "/hs-admin/admin-ajax?action=imgedit-preview&postid={id}&_ajax_nonce={nonce}&history={history}"
    );
    send(site, "GET", &uri, cookies, None).await
}

/// A response's type and body.
async fn streamed(response: Response) -> (u16, String, Vec<u8>) {
    let status = response.status().as_u16();
    let kind = response.headers().get("content-type");
    let kind = kind.map_or("", |kind| kind.to_str().unwrap()).to_string();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX).await;
    (status, kind, body.unwrap().to_vec())
}

fn size_of(bytes: &[u8]) -> (u32, u32) {
    let size = hyscribe_image::header::getimagesize(bytes).unwrap();
    (size.width, size.height)
}

/// The editor's preview: the image with its history made, at most 600
/// pixels, as its own type; and what PHP answers `-1` or this does not port.
#[tokio::test(flavor = "multi_thread")]
async fn the_image_preview_is_streamed_as_php_streams_it() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let db = loaded().await;
    let put = |relative: &str, bytes: &[u8]| {
        let path = dir.path().join("uploads").join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    };
    // 801 is a JPEG, 805 a PNG.
    let jpeg = corpus("big.jpg");
    let (width, height) = size_of(&jpeg);
    put("2026/03/sunset.jpg", &jpeg);
    put("2024/01/dot.png", &corpus("rgb.png"));
    let (site, cookies) = site(&db, dir.path(), false).await;
    let preview = async |id: u64, history: &str| {
        streamed(previewed(&site, &cookies, id, history).await).await
    };
    let (status, kind, bytes) = preview(801, "").await;
    assert_eq!((status, kind.as_str()), (200, "image/jpeg"));
    let scale = 600.0 / f64::from(width.max(height));
    let fits = |side: u32| (f64::from(side) * scale).round() as u32;
    let shown = if width.max(height) > 600 {
        (fits(width), fits(height))
    } else {
        (width, height)
    };
    assert_eq!(size_of(&bytes), shown);
    // A history of the editor, turned: the sides swap; one that is no JSON, or empty, is none.
    let (_, _, turned) = preview(801, r#"[{"r":90}]"#).await;
    assert_eq!(size_of(&turned), (shown.1, shown.0));
    for history in ["no json", "0", "[]", "{}"] {
        assert_eq!(preview(801, history).await.2, bytes, "{history}");
    }
    let (_, kind, small) = preview(805, r#"[{"c":{"x":10,"y":20,"w":100,"h":50}}]"#).await;
    assert_eq!(kind, "image/png");
    assert_eq!(size_of(&small), (100, 50));
    // What PHP does and this does not: a history that is no list or has what is not ported.
    for history in [
        "[5]",
        r#"[{"r":45}]"#,
        r#"[{"c":{"x":-1,"y":0,"w":5,"h":5}}]"#,
    ] {
        assert_eq!(preview(801, history).await.0, 501, "{history}");
    }
    let nonce = session_nonce(&site, &cookies, "image_editor-801").await;
    let uri = format!(
        "/hs-admin/admin-ajax?action=imgedit-preview&postid=801&_ajax_nonce={nonce}&history[]=1"
    );
    assert_eq!(
        send(&site, "GET", &uri, &cookies, None)
            .await
            .status()
            .as_u16(),
        501
    );
    // A file the uploads do not hold PHP reads by its URL; a type the file lacks is not ported.
    assert_eq!(preview(812, "").await.0, 501);
    put("2024/01/dot.png", &jpeg);
    assert_eq!(preview(805, "").await.0, 501);
    // An image a pixel off the size it would shrink to, or over a limit, is no preview: `wp_die( -1 )`.
    let near = hyscribe_image::pixels::Pixels {
        width: 601,
        height: 100,
        channels: 3,
        data: vec![9; 601 * 100 * 3],
    };
    let kept = hyscribe_image::codec::Kept::default();
    put(
        "2024/01/dot.png",
        &hyscribe_image::codec::encode(&near, "image/png", 82, &kept).unwrap(),
    );
    let (status, _, body) = preview(805, "").await;
    assert_eq!((status, body), (200, b"-1".to_vec()));
    let limits = hyscribe_config::ImageLimits {
        bytes: 10,
        ..Default::default()
    };
    let (held, held_cookies) = site_within(&db, dir.path(), false, limits).await;
    let response = previewed(&held, &held_cookies, 801, "").await;
    let (status, _, body) = streamed(response).await;
    assert_eq!((status, body), (200, b"-1".to_vec()));
    // A file exactly at the limit loads.
    let exact = hyscribe_config::ImageLimits {
        bytes: jpeg.len() as u64,
        ..Default::default()
    };
    let (at, at_cookies) = site_within(&db, dir.path(), false, exact).await;
    let (status, _, body) = streamed(previewed(&at, &at_cookies, 801, "").await).await;
    assert_eq!(status, 200);
    assert_ne!(body, b"-1".to_vec());
    // Without an uploads folder there is no file to read.
    let (bare, bare_cookies) = logged_in(hyscribe_testkit::saves::name(), dir.path()).await;
    let response = previewed(&bare, &bare_cookies, 801, "").await;
    assert_eq!(response.status().as_u16(), 501);
    // The nonce is the attachment's own, checked first.
    let uri = "/hs-admin/admin-ajax?action=imgedit-preview&postid=801&_ajax_nonce=wrong";
    let refused = send(&site, "GET", uri, &cookies, None).await;
    assert_eq!(refused.status().as_u16(), 403);
}

/// The cache buster is a number of 1 to 99999.
#[test]
fn the_cache_buster_is_one_to_99999() {
    use super::cache_buster;
    assert_eq!(cache_buster(0), 1);
    assert_eq!(cache_buster(98_998), 98_999);
    assert_eq!(cache_buster(99_998), 99_999);
    assert_eq!(cache_buster(99_999), 1);
    assert_eq!(cache_buster(250_000), 50_003);
}

/// The panel offers a restore only where the backup holds an original file
/// the attachment does not show.
#[tokio::test(flavor = "multi_thread")]
async fn the_panel_offers_a_restore_where_the_original_differs() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let db = loaded().await;
    let (site, cookies) = site(&db, dir.path(), false).await;
    let body = "action=image-editor&postid=801&_ajax_nonce=%nonce:image_editor-801%";
    let plain = page_of(sent(&site, &cookies, body).await).await;
    assert!(!plain.contains("Restore image"), "{plain}");
    let backup = r#"a:1:{s:9:"full-orig";a:1:{s:4:"file";s:9:"other.jpg";}}"#;
    let sql = format!(
        "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES \
         (801, '_wp_attachment_backup_sizes', '{backup}')"
    );
    hyscribe_testkit::writes::run_sql(&db, sql).await.unwrap();
    let offered = page_of(sent(&site, &cookies, body).await).await;
    assert!(offered.contains("Restore image"), "{offered}");
}

/// The editor's thumbnail settings, which a filter turns on, are printed.
#[tokio::test(flavor = "multi_thread")]
async fn the_thumbnail_settings_of_the_editor_are_printed() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let db = loaded().await;
    let (site, cookies) = site(&db, dir.path(), false).await;
    let body = "action=image-editor&postid=801&_ajax_nonce=%nonce:image_editor-801%";
    let plain = sent(&site, &cookies, body).await;
    assert_eq!(plain.status().as_u16(), 200);
    assert!(!page_of(plain).await.contains("Thumbnail Settings"));
    let asked = within_separately(sent(&site, &cookies, body)).await;
    assert_eq!(asked.status().as_u16(), 200);
    let page = page_of(asked).await;
    assert!(page.contains("Thumbnail Settings"), "{page}");
    assert!(
        page.contains("uploads\\/2026\\/03\\/sunset-150x150.jpg"),
        "{page}"
    );
}

/// The editor's panel and preview where the attachment has no metadata, no
/// file, a file name that is no text, or is no post at all.
#[tokio::test(flavor = "multi_thread")]
async fn the_editor_answers_for_attachments_missing_their_rows() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let db = loaded().await;
    let (site, cookies) = site(&db, dir.path(), false).await;
    let panel =
        |id: u64| format!("action=image-editor&postid={id}&_ajax_nonce=%nonce:image_editor-{id}%");
    let run = async |sql: &str| {
        hyscribe_testkit::writes::run_sql(&db, sql.to_string())
            .await
            .unwrap()
    };
    // A post that does not exist has no panel and no preview.
    let missing = sent(&site, &cookies, &panel(99999)).await;
    assert_eq!(missing.status().as_u16(), 200);
    let missing = previewed(&site, &cookies, 99999, "").await;
    assert_ne!(missing.status().as_u16(), 500);
    run("DELETE FROM wp_postmeta WHERE post_id = 801 AND meta_key = '_wp_attachment_metadata'")
        .await;
    assert_eq!(
        sent(&site, &cookies, &panel(801)).await.status().as_u16(),
        200
    );
    run("DELETE FROM wp_postmeta WHERE post_id = 801 AND meta_key = '_wp_attached_file'").await;
    assert_eq!(
        previewed(&site, &cookies, 801, "").await.status().as_u16(),
        501
    );
}

/// A restore answers with its message and the panel over the rows it left;
/// what it cannot restore is an error with the panel, an image with no size
/// the page `wp_die()`s with, and the editor's other tasks are not ported.
#[tokio::test(flavor = "multi_thread")]
async fn a_restore_answers_with_its_message_and_the_panel() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let db = loaded().await;
    let backup = r#"a:2:{s:9:"full-orig";a:4:{s:5:"width";i:2560;s:6:"height";i:1280;s:8:"filesize";i:600000;s:4:"file";s:7:"big.jpg";}s:14:"thumbnail-orig";a:5:{s:4:"file";s:20:"big-orig-150x150.jpg";s:5:"width";i:150;s:6:"height";i:150;s:9:"mime-type";s:10:"image/jpeg";s:8:"filesize";i:4000;}}"#;
    let sql = format!(
        "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES \
         (812, '_wp_attachment_backup_sizes', '{backup}')"
    );
    hyscribe_testkit::writes::run_sql(&db, sql).await.unwrap();
    let (site, cookies) = site(&db, dir.path(), false).await;
    let task = |id: u64, task: &str| {
        format!("action=image-editor&postid={id}&do={task}&_ajax_nonce=%nonce:image_editor-{id}%")
    };
    let restored = page_of(sent(&site, &cookies, &task(812, "restore")).await).await;
    let head = "{\"success\":true,\"data\":{\"message\":{\"msg\":\"Image restored successfully.\"},\"html\":\"";
    assert!(restored.starts_with(head), "{restored}");
    assert!(restored.contains("imgedit-panel-812"), "{restored}");
    // Nothing left to restore.
    let again = page_of(sent(&site, &cookies, &task(801, "restore")).await).await;
    let head = "{\"success\":false,\"data\":{\"message\":{\"error\":\"Cannot load image metadata.\"},\"html\":\"";
    assert!(again.starts_with(head), "{again}");
    // An attachment with no size dies with the page's message.
    let sizeless = sent(&site, &cookies, &task(802, "restore")).await;
    let said = page_of(sizeless).await;
    assert_eq!(
        said,
        "Image data does not exist. Please re-upload the image."
    );
    for other in ["save", "scale"] {
        let asked = sent(&site, &cookies, &task(812, other)).await;
        assert_eq!(asked.status().as_u16(), 501, "{other}");
    }
    let body = task(812, "restore");
    let apart = within_separately(sent(&site, &cookies, &body)).await;
    assert_eq!(apart.status().as_u16(), 200);
}

/// The editor's previews answer as PHP's: the type and size of the image,
/// or what a refusal says, for each role and history of the golden.
#[tokio::test(flavor = "multi_thread")]
async fn image_previews_match_php() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    for (relative, name) in [
        ("2026/03/sunset.jpg", "big.jpg"),
        ("2024/01/dot.png", "rgb.png"),
    ] {
        let path = dir.path().join("uploads").join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, corpus(name)).unwrap();
    }
    let db = loaded().await;
    let mut compared = 0;
    for case in cases().iter().filter(|case| case.flags.contains("get")) {
        as_role(&db, case.role).await;
        let (site, cookies) = site(&db, dir.path(), false).await;
        let what = format!("{} {}", case.role, case.body);
        let (status, kind, body) = streamed(got(&site, &cookies, case.body).await).await;
        assert_eq!(status, case.status, "{what}");
        let ours = match case.flags.contains("image") {
            true => {
                let (width, height) = size_of(&body);
                format!("{kind} {width}x{height}")
            }
            false => String::from_utf8(body).unwrap(),
        };
        assert_eq!(with_values(&case.answer, &ours), ours, "{what}");
        compared += 1;
    }
    assert_eq!(compared, 16);
}

struct Choose(Value);

impl hyscribe_model::hooks::Dispatch for Choose {
    fn attached(&self, hook: &str) -> bool {
        hook == "image_size_names_choose"
    }

    fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        assert_eq!(hook, "image_size_names_choose");
        assert!(args.is_empty());
        assert_eq!(
            json_encode(&value).unwrap(),
            br#"{"thumbnail":"Thumbnail","medium":"Medium","large":"Large","full":"Full Size"}"#
        );
        self.0.clone()
    }

    fn action(&self, _: &str, _: &[Value]) {
        unreachable!()
    }
}

/// After a site icon's crop, `WP_Site_Icon::additional_sizes()` runs after
/// the plugins: it keeps the sizes they answer with a `crop` that is set,
/// drops labels and the rest, and adds the icon's own sizes.
#[test]
fn a_site_icon_chooses_cropped_sizes_and_its_own() {
    use hyscribe_model::hooks::{Dispatch, scoped};

    let key = |name: &str| Key::String(name.into());
    let crop = |crop: Value| Value::Array(vec![(key("crop"), crop)]);
    let answer = Value::Array(vec![
        (key("thumbnail"), Value::String(b"Thumbnail".to_vec())),
        (key("mine"), crop(Value::Bool(false))),
        (key("loose"), crop(Value::Null)),
        (key("full"), Value::String(b"Full Size".to_vec())),
    ]);
    let dispatch: Arc<dyn Dispatch> = Arc::new(Choose(answer));
    let names = ["site_icon-270", "site_icon-32"];
    let chosen = scoped(&dispatch, || super::chosen_sizes(&names));
    let expected = ["mine", "site_icon-270", "site_icon-32"].map(String::from);
    assert_eq!(chosen, Some(expected.to_vec()));
    // A size whose name is no text leaves the sizes unchosen.
    let answer = Value::Array(vec![(
        Key::String(b"\xff".to_vec()),
        crop(Value::Bool(true)),
    )]);
    let dispatch: Arc<dyn Dispatch> = Arc::new(Choose(answer));
    assert_eq!(scoped(&dispatch, || super::chosen_sizes(&names)), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_media_dialog_uses_the_filtered_keys_then_adds_full() {
    use hyscribe_model::hooks::{Dispatch, scoped};

    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let db = loaded().await;
    let (site, _) = site(&db, dir.path(), false).await;
    tokio::task::block_in_place(|| {
        let reads =
            crate::login::LoginReads::new(&site, tokio::runtime::Handle::current(), crate::now());
        let user = reads.reads.wait(site.db.user(1)).unwrap();
        let admin = super::Admin::reading(&reads, &site, user);
        let post = admin.full_post(801).unwrap();
        let sizes = |answer| {
            let dispatch: Arc<dyn Dispatch> = Arc::new(Choose(answer));
            let data = scoped(&dispatch, || super::prepare_for_js(&admin, &post));
            assert_eq!(data.get_str("author"), Some(&Value::String(b"2".to_vec())));
            let entries = data.get_str("sizes").unwrap().as_array().unwrap();
            entries
                .iter()
                .map(|(key, _)| String::from_utf8(key.to_php_string()).unwrap())
                .collect::<Vec<_>>()
        };
        let choice = |names: &[&str]| {
            Value::Array(
                names
                    .iter()
                    .map(|name| (Key::String((*name).into()), Value::Null))
                    .collect(),
            )
        };
        let names = choice(&["full", "medium_large", "missing", "thumbnail"]);
        assert_eq!(sizes(names), ["medium_large", "thumbnail", "full"]);
        assert_eq!(sizes(choice(&[])), ["full"]);
        let defaults = ["thumbnail", "medium", "large", "full"];
        assert_eq!(sizes(Value::Bool(false)), defaults);
        assert_eq!(sizes(choice(&[&"x".repeat(65)])), defaults);
        assert_eq!(sizes(choice(&["large"; 37])), defaults);
    });
}
