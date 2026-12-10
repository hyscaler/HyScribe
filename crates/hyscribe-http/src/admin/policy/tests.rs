// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_admin::settings_more::POLICY_TEXT;
use hyscribe_db::Connection;
use hyscribe_testkit::fixture_database;
use hyscribe_testkit::writes::check_writes;
use sqlx::Executor as _;

use super::*;
use crate::Site;
use crate::admin::media::tests::connect;
use crate::admin::saves::tests::{SITE, settled, writer};
use crate::admin::tests::{SAVES, logged_in, page_of, send, with_values};
use std::sync::Arc;

/// Core's text for the oracle's address.
fn text() -> Vec<u8> {
    POLICY_TEXT.replace("%s", SITE).into_bytes()
}

/// `policy`'s writes, after `setup`'s, against the write oracle's `golden`,
/// once each statement budget short of them has failed, rolled back.
async fn written_as(golden: &str, setup: Policy, policy: Policy) {
    let writer = writer().await;
    let setup = async |conn: &mut Connection| {
        let mut write = writer.begin_on(conn).await.unwrap();
        setup.write(&mut write, 1).await.unwrap();
        write.commit().await.map_err(|err| err.to_string())
    };
    let action = async |conn: &mut Connection, ()| {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let now = i64::try_from(now.unwrap().as_secs()).unwrap();
        let written = settled(async |budget| {
            let mut write = writer.begin_on(conn).await?;
            write.fail_after(budget);
            policy.write(&mut write, now).await?;
            write.commit().await?;
            Ok(())
        });
        written.await.map_err(|err| format!("{err:?}"))
    };
    check_writes(&fixture_database(), golden, setup, action)
        .await
        .unwrap();
}

/// The guide's first view caches core's text in the policy page's meta, and
/// a screen after keeps the state of `text_change_check()`, as PHP writes
/// them.
#[tokio::test]
async fn the_cache_is_written_as_php_writes_it() {
    let cache = || Policy {
        cache: Some((3, text())),
        ..Policy::default()
    };
    written_as("admin-privacy-guide", Policy::default(), cache()).await;
    let next = Policy {
        changed: Some("not-changed"),
        ..Policy::default()
    };
    written_as("admin-privacy-guide-next", cache(), next).await;
}

/// The policy page's cached entries and the state kept, as stored.
async fn stored(conn: &mut sqlx::MySqlConnection, id: u64) -> (Vec<Vec<u8>>, Option<Vec<u8>>) {
    let read = format!(
        "SELECT meta_value FROM wp_postmeta WHERE post_id = {id} AND meta_key = '{CACHE}' ORDER BY meta_id"
    );
    let cached = sqlx::query_scalar(sqlx::AssertSqlSafe(read))
        .fetch_all(&mut *conn)
        .await
        .unwrap();
    let read = format!("SELECT option_value FROM wp_options WHERE option_name = '{CHANGED}'");
    let state = sqlx::query_scalar(sqlx::AssertSqlSafe(read))
        .fetch_optional(conn)
        .await
        .unwrap();
    (cached, state)
}

/// The site over `wordpress_saves` with a writer, as its options are now,
/// and the administrator's cookies.
async fn serving(dir: &std::path::Path) -> (Arc<Site>, String) {
    let db = hyscribe_config::Database {
        name: "wordpress_saves".into(),
        ..fixture_database()
    };
    let (site, cookies) = logged_in("wordpress_saves", dir).await;
    let site = Arc::try_unwrap(site).ok().unwrap();
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary).await;
    (Arc::new(site.with_writer(writer.unwrap())), cookies)
}

/// `path`'s status and page for the administrator.
async fn get((site, cookies): &(Arc<Site>, String), path: &str) -> (u16, String) {
    let response = send(site, "GET", path, cookies, None).await;
    (response.status().as_u16(), page_of(response).await)
}

const GUIDE: &str = "/hs-admin/options-privacy?tab=policyguide";

async fn run(conn: &mut sqlx::MySqlConnection, sql: &str) {
    conn.execute(sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_string())))
        .await
        .unwrap();
}

/// The guide is PHP's page; its first view caches core's text, the screens
/// after keep the state once, and a cache HyScribe would not keep as PHP
/// does answers 501, while the screens keep its state too.
#[tokio::test(flavor = "multi_thread")]
async fn the_guide_and_the_screens_after_keep_the_cache() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: "wordpress_saves".into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let mut conn = connect(&db).await;
    let dir = tempfile::tempdir().unwrap();
    let site = serving(dir.path()).await;
    let golden = include_str!("../../../../hyscribe-admin/tests/golden/settings-more.tsv");
    let row = golden
        .lines()
        .find(|l| l.starts_with("default\toptions-privacy.php?tab=policyguide\tadministrator\t"))
        .unwrap();
    let php = hyscribe_testkit::unhex(row.rsplit('\t').next().unwrap());
    let php = hyscribe_testkit::hs_admin_page(&String::from_utf8(php).unwrap());
    // Only the guide caches: not the Privacy screen, nor its tab elsewhere.
    // Neither takes a kept settings notice, which the Privacy screen after a
    // save takes.
    let errors = "_transient_settings_errors";
    run(
        &mut conn,
        &format!("INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('{errors}', 'x', 'off')"),
    )
    .await;
    let notice = async |conn: &mut sqlx::MySqlConnection| {
        let read = format!("SELECT COUNT(*) FROM wp_options WHERE option_name = '{errors}'");
        let count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(read))
            .fetch_one(conn)
            .await
            .unwrap();
        count == 1
    };
    let (status, page) = get(&site, "/hs-admin/options-privacy").await;
    assert_eq!(status, 200);
    assert!(!page.contains("<title>Privacy Policy Guide"));
    assert_eq!(get(&site, "/hs-admin/?tab=policyguide").await.0, 200);
    assert_eq!(stored(&mut conn, 3).await, (Vec::new(), None));
    assert!(notice(&mut conn).await);
    let (status, page) = get(&site, GUIDE).await;
    assert_eq!(status, 200);
    assert_eq!(with_values(&php, &page), page);
    let (cached, state) = stored(&mut conn, 3).await;
    let [entry] = &cached[..] else {
        panic!("{cached:?}")
    };
    let entry = super::entry(entry).unwrap();
    assert!(is_core(&entry, &text()) && !entry.removed);
    assert_eq!(state, None);
    // The next screen keeps the state once; the guide caches nothing more.
    assert_eq!(get(&site, "/hs-admin/").await.0, 200);
    assert_eq!(
        stored(&mut conn, 3).await.1.as_deref(),
        Some(&b"not-changed"[..])
    );
    let updated = "/hs-admin/options-privacy?settings-updated=true";
    assert_eq!(get(&site, updated).await.0, 200);
    assert!(!notice(&mut conn).await);
    run(
        &mut conn,
        &format!("UPDATE wp_options SET option_value = 'kept' WHERE option_name = '{CHANGED}'"),
    )
    .await;
    assert_eq!(get(&site, GUIDE).await.0, 200);
    let (cached, state) = stored(&mut conn, 3).await;
    assert_eq!(
        (cached.len(), state.as_deref()),
        (1, Some(&b"not-changed"[..]))
    );
    // A removed text or another one is not kept as PHP keeps it; the screens
    // keep the state.
    for value in [
        "a:3:{s:11:\"plugin_name\";s:9:\"WordPress\";s:11:\"policy_text\";s:1:\"x\";s:5:\"added\";i:1;}",
        "a:2:{s:11:\"plugin_name\";s:9:\"WordPress\";s:7:\"removed\";i:1;}",
        "text",
    ] {
        run(
            &mut conn,
            &format!("UPDATE wp_postmeta SET meta_value = '{value}' WHERE meta_key = '{CACHE}'"),
        )
        .await;
        assert_eq!(get(&site, GUIDE).await.0, 501, "{value}");
        assert_eq!(get(&site, "/hs-admin/").await.0, 200);
        assert_eq!(
            stored(&mut conn, 3).await.1.as_deref(),
            Some(&b"changed"[..]),
            "{value}"
        );
        run(
            &mut conn,
            &format!("UPDATE wp_options SET option_value = 'kept' WHERE option_name = '{CHANGED}'"),
        )
        .await;
    }
    // Core's text marked updated: PHP prints its badge, so the guide is not
    // served, and the screens find the texts as they were.
    let field = |name: &str, value| (Key::String(name.as_bytes().to_vec()), value);
    let updated = Value::Array(vec![
        field("plugin_name", Value::String(CORE.to_vec())),
        field("policy_text", Value::String(text())),
        field("updated", Value::Int(1)),
    ]);
    sqlx::query("UPDATE wp_postmeta SET meta_value = ? WHERE meta_key = ?")
        .bind(hyscribe_phpser::encode(&updated))
        .bind(CACHE)
        .execute(&mut conn)
        .await
        .unwrap();
    assert_eq!(get(&site, GUIDE).await.0, 501);
    assert_eq!(get(&site, "/hs-admin/").await.0, 200);
    assert_eq!(
        stored(&mut conn, 3).await.1.as_deref(),
        Some(&b"not-changed"[..])
    );
    run(
        &mut conn,
        &format!(
            "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES (3, '{CACHE}', 'text')"
        ),
    )
    .await;
    assert_eq!(get(&site, GUIDE).await.0, 501);
    run(
        &mut conn,
        &format!("UPDATE wp_options SET option_value = 'kept' WHERE option_name = '{CHANGED}'"),
    )
    .await;
    // A page the user may not edit is not checked.
    run(&mut conn, "UPDATE wp_options SET option_value = '999' WHERE option_name = 'wp_page_for_privacy_policy'").await;
    run(
        &mut conn,
        &format!("UPDATE wp_postmeta SET post_id = 999 WHERE meta_key = '{CACHE}'"),
    )
    .await;
    let site = serving(dir.path()).await;
    assert_eq!(get(&site, "/hs-admin/").await.0, 200);
    assert_eq!(
        stored(&mut conn, 999).await.1.as_deref(),
        Some(&b"kept"[..])
    );
    // A negative page id: PHP caches on its `absint()`, so the guide is not
    // served, and no screen checks it, as no post has that id.
    run(&mut conn, "UPDATE wp_options SET option_value = '-999' WHERE option_name = 'wp_page_for_privacy_policy'").await;
    let site = serving(dir.path()).await;
    assert_eq!(get(&site, GUIDE).await.0, 501);
    assert_eq!(get(&site, "/hs-admin/").await.0, 200);
    assert_eq!(
        stored(&mut conn, 999).await.1.as_deref(),
        Some(&b"kept"[..])
    );
    // Without a policy page, the guide caches nothing.
    run(
        &mut conn,
        "UPDATE wp_options SET option_value = '0' WHERE option_name = 'wp_page_for_privacy_policy'",
    )
    .await;
    let site = serving(dir.path()).await;
    assert_eq!(get(&site, GUIDE).await.0, 200);
    assert_eq!(stored(&mut conn, 0).await.0.len(), 0);
    drop(site);
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
}

/// A view writes when it keeps a state or fills the cache, and only then.
#[test]
fn a_view_writes_only_what_it_plans() {
    assert!(!Policy::default().writes());
    let changed = Policy {
        changed: Some("changed"),
        ..Policy::default()
    };
    let cache = Policy {
        cache: Some((3, text())),
        ..Policy::default()
    };
    assert!(changed.writes() && cache.writes());
}

/// `! empty( $old_data['removed'] )` and `! empty( $section['updated'] )`,
/// as PHP reads them.
#[test]
fn an_entry_is_removed_or_updated_when_its_flag_is_not_empty() {
    let flags = |name: &str, flag: &str| {
        let raw = format!("a:2:{{s:11:\"plugin_name\";s:9:\"WordPress\";s:7:\"{name}\";{flag}}}");
        let entry = entry(raw.as_bytes()).unwrap();
        (entry.removed, entry.updated)
    };
    assert_eq!(flags("removed", "i:1;"), (true, false));
    assert_eq!(flags("updated", "i:1;"), (false, true));
    for flag in ["i:0;", "s:0:\"\";"] {
        assert_eq!(flags("removed", flag), (false, false));
        assert_eq!(flags("updated", flag), (false, false));
    }
    assert!(entry(b"text").is_none());
}
