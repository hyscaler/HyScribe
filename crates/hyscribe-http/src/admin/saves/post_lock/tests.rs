// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_ajax_wp_remove_post_lock()` past its checks, on the fixture's
//! post 1 inside a transaction that is rolled back.

use hyscribe_admin::actions::Asked;
use hyscribe_db::{Connection, Writer};
use sqlx::{Acquire as _, Connection as _};

use crate::admin::saves::tests::unread::Unread;
use crate::admin::saves::tests::{acted, asked, fields, turn};
use crate::admin::saves::{Ajax, ajax_handler};

/// The request's time, so that the lock left is this minus the window.
const NOW: i64 = 1_700_000_000;

/// Post 1's `_edit_lock` row holding `stored`, or none when it is empty,
/// with `lock` sent to the handler on a fresh write of `writer`: its answer
/// and the lock the row holds afterwards.
async fn sent(
    conn: &mut Connection,
    writer: &Writer,
    stored: &str,
    body: &str,
) -> (String, Option<String>) {
    sqlx::query("DELETE FROM wp_postmeta WHERE post_id = 1 AND meta_key = '_edit_lock'")
        .execute(&mut *conn)
        .await
        .unwrap();
    if !stored.is_empty() {
        sqlx::query(
            "INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) \
             VALUES (999999, 1, '_edit_lock', ?)",
        )
        .bind(stored)
        .execute(&mut *conn)
        .await
        .unwrap();
    }
    let site = Unread::default();
    let post = fields(&format!("action=wp-remove-post-lock&{body}"));
    let asked = Asked {
        now: NOW,
        form: None,
        ..asked("/hs-admin/admin-ajax", &[], &post)
    };
    let handler = ajax_handler(b"wp-remove-post-lock").unwrap();
    let answer = acted(writer, conn, (handler, &site), &asked).await;
    let answer = match answer.unwrap() {
        Ajax::Text(text) => text,
        _ => panic!("the answer is text"),
    };
    let held = sqlx::query_scalar::<_, Vec<u8>>(
        "SELECT meta_value FROM wp_postmeta WHERE post_id = 1 AND meta_key = '_edit_lock'",
    )
    .fetch_optional(&mut *conn)
    .await
    .unwrap()
    .map(|value| String::from_utf8(value).unwrap());
    (answer, held)
}

/// The lock drops to five seconds short of the window's end, and only
/// while the row still holds the lock sent: `wp_ajax_wp_remove_post_lock()`.
#[tokio::test(flavor = "multi_thread")]
async fn removing_a_post_lock_leaves_it_five_seconds() {
    let _turn = turn().await;
    let fixture = hyscribe_testkit::fixture_database();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&fixture.host)
        .port(fixture.port)
        .database(&fixture.name)
        .username(&fixture.user)
        .password(fixture.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let mut outer = sqlx::Connection::begin(&mut conn).await.unwrap();
    let conn = outer.acquire().await.unwrap();
    let writer = crate::admin::saves::tests::writer().await;
    let dropped = format!("{}:1", NOW - 150 + 5);
    // The holder of the lock sent is this user and the row still holds it.
    assert_eq!(
        sent(conn, &writer, "100:1", "post_ID=1&active_post_lock=100:1").await,
        ("1".into(), Some(dropped.clone()))
    );
    // The row holds another lock, so this one is not there to drop: the
    // write is made with the sent value and changes nothing.
    assert_eq!(
        sent(conn, &writer, "500:1", "post_ID=1&active_post_lock=100:1").await,
        ("1".into(), Some("500:1".into()))
    );
    // The lock was held by another user, and one with no user at all.
    assert_eq!(
        sent(conn, &writer, "100:2", "post_ID=1&active_post_lock=100:2").await,
        ("0".into(), Some("100:2".into()))
    );
    assert_eq!(
        sent(conn, &writer, "100:1", "post_ID=1&active_post_lock=100").await,
        ("0".into(), Some("100:1".into()))
    );
    assert_eq!(
        sent(conn, &writer, "100:1", "post_ID=1&active_post_lock=100:x").await,
        ("0".into(), Some("100:1".into()))
    );
    // Each part is cast to a number before the row is compared.
    assert_eq!(
        sent(conn, &writer, "100:1", "post_ID=1&active_post_lock=0100:-1").await,
        ("1".into(), Some(dropped.clone()))
    );
    // The post has no lock row: PHP's `update_post_meta()` adds one.
    assert_eq!(
        sent(conn, &writer, "", "post_ID=1&active_post_lock=100:1").await,
        ("1".into(), Some(dropped))
    );
    // A request past the checks always carries both fields; sent without
    // them the handler dies as PHP does on a holder of none.
    assert_eq!(
        sent(conn, &writer, "100:1", "").await,
        ("0".into(), Some("100:1".into()))
    );
}
