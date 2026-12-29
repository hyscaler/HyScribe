// SPDX-License-Identifier: AGPL-3.0-or-later

//! An extension's open transactions and savepoints, over the statement
//! tests' own table and a product's stock in `postmeta`.

use hyscribe_sqlcheck::{Prepared, Value as Php, prepare};

use super::*;
use crate::cache::Table;
use crate::statement::tests::{BOUNDS, drop_log_table, field, log_table, shop, writer};
use crate::write::tests::ONE_AT_A_TIME;

const LONG: Duration = Duration::from_secs(30);

/// Runs `sql` as an extension's statement in `write`: its first value.
async fn ran(write: &mut Write<'_>, sql: &str) -> Option<Vec<u8>> {
    let statement = shop(&Prepared::raw(sql).unwrap()).unwrap();
    let answer = write.extension("shop", &statement, BOUNDS).await.unwrap();
    answer.rows.first().and_then(|row| row[0].clone())
}

/// The rows of the test's table another connection sees.
async fn committed(writer: &Writer) -> i64 {
    let count = sqlx::query_scalar("SELECT COUNT(*) FROM wp_hss_log");
    count.fetch_one(&writer.pool).await.unwrap()
}

#[tokio::test]
async fn a_transaction_is_held_between_calls() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = Arc::new(writer().await);
    log_table(&writer, 0).await;
    const ONE: &str = "INSERT INTO wp_hss_log (n, message) VALUES (1, 'one')";
    const TWO: &str = "INSERT INTO wp_hss_log (n, message) VALUES (2, 'two')";
    let open = Open::begin(writer.clone(), LONG).await.unwrap();
    assert!(open.until() > Instant::now() + LONG / 2);
    let open = open.run(async |write| assert_eq!(ran(write, ONE).await, None));
    let open = open.await.unwrap();
    assert_eq!(committed(&writer).await, 0);
    let count = "SELECT COUNT(*) FROM wp_hss_log";
    let open = open.run(async |write| {
        ran(write, TWO).await;
        assert_eq!(ran(write, count).await, field("2"));
    });
    open.await.unwrap().commit().await.unwrap();
    assert_eq!(committed(&writer).await, 2);
    // Undone when told, its locks gone at once.
    let open = Open::begin(writer.clone(), LONG).await.unwrap();
    let delete = "DELETE FROM wp_hss_log WHERE n > 0";
    let open = open.run(async |write| drop(ran(write, delete).await)).await;
    open.unwrap().rollback().await;
    // Looked at before this runtime runs anything else, such as the task that
    // would roll back a dropped transaction's connection.
    let free = std::thread::spawn(|| {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        runtime.unwrap().block_on(async {
            let locked = "SELECT n FROM wp_hss_log FOR UPDATE NOWAIT";
            let free = sqlx::query(locked)
                .fetch_all(&crate::statement::tests::writer().await.pool)
                .await;
            free.map(|rows| rows.len())
        })
    });
    assert_eq!(free.join().unwrap().unwrap(), 2);
    drop_log_table(&writer).await;
}

/// A transaction knows the core tables it wrote: none by a statement on a
/// table of the extension's own, any by one on a core table.
#[tokio::test]
async fn a_transaction_tells_what_core_tables_it_wrote() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = Arc::new(writer().await);
    log_table(&writer, 1).await;
    let wrote = |open: &Open| {
        [Table::Options, Table::Posts].map(|table| open.wrote(Tables::NONE.with(table)))
    };
    let open = Open::begin(writer.clone(), LONG).await.unwrap();
    assert_eq!(wrote(&open), [false; 2]);
    let open = open.run(async |write| {
        ran(write, "UPDATE wp_hss_log SET n = 5 WHERE id = 1").await;
        ran(write, "SELECT COUNT(*) FROM wp_hss_log").await;
    });
    let open = open.await.unwrap();
    assert_eq!(wrote(&open), [false; 2]);
    let open = open.run(async |write| {
        write.update_option("ext_open", b"1").await.unwrap();
    });
    let open = open.await.unwrap();
    assert_eq!(wrote(&open), [true, false]);
    let open = open.run(async |write| {
        ran(
            write,
            "UPDATE wp_postmeta SET meta_value = '1' WHERE meta_key = '_stock'",
        )
        .await;
    });
    let open = open.await.unwrap();
    assert_eq!(wrote(&open), [true; 2]);
    open.rollback().await;
    drop_log_table(&writer).await;
}

/// A connection taken from the pool after a transaction's end has none
/// open, and no locks: every one of the pool's is tried.
#[tokio::test]
async fn no_transaction_is_left_on_a_pooled_connection() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = Arc::new(writer().await);
    log_table(&writer, 1).await;
    let update = "UPDATE wp_hss_log SET n = 5 WHERE id = 1";
    for end in 0..4 {
        let time = if end == 3 {
            Duration::from_millis(300)
        } else {
            LONG
        };
        let open = Open::begin(writer.clone(), time).await.unwrap();
        let open = open.run(async |write| {
            ran(write, update).await;
            if end == 3 {
                tokio::time::sleep(LONG).await;
            }
        });
        match (end, open.await) {
            (0, Some(open)) => open.commit().await.unwrap(),
            (1, Some(open)) => open.rollback().await,
            (2, Some(open)) => drop(open),
            (_, open) => assert!(open.is_none(), "past its time"),
        }
    }
    let mut pooled = Vec::new();
    for _ in 0..8 {
        pooled.push(writer.pool.acquire().await.unwrap());
    }
    for conn in &mut pooled {
        // Outside a transaction a savepoint is gone as soon as it is made.
        sqlx::raw_sql("SAVEPOINT s")
            .execute(&mut **conn)
            .await
            .unwrap();
        let held = sqlx::raw_sql("RELEASE SAVEPOINT s").execute(&mut **conn);
        assert!(held.await.is_err(), "a transaction is open");
    }
    drop(pooled);
    drop_log_table(&writer).await;
}

/// A statement that waits for another's lock past the transaction's time is
/// killed and everything before it undone.
#[tokio::test]
async fn a_transaction_ends_at_its_time() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = Arc::new(writer().await);
    log_table(&writer, 2).await;
    let mut holder = writer.begin().await.unwrap();
    ran(&mut holder, "UPDATE wp_hss_log SET n = 9 WHERE id = 1").await;
    let open = Open::begin(writer.clone(), Duration::from_millis(400)).await;
    let started = Instant::now();
    let open = open.unwrap().run(async |write| {
        ran(write, "UPDATE wp_hss_log SET n = 7 WHERE id = 2").await;
        // A core statement, which has no limit of its own.
        let waits = sqlx::raw_sql("UPDATE wp_hss_log SET n = 7 WHERE id = 1");
        let _ = waits.execute(write.tx.conn()).await;
    });
    assert!(open.await.is_none());
    let took = started.elapsed();
    assert!(took < Duration::from_secs(5), "{took:?}");
    ran(&mut holder, "UPDATE wp_hss_log SET n = 9 WHERE id = 2").await;
    holder.commit().await.unwrap();
    // Work that ends late, without waiting, is undone too.
    let open = Open::begin(writer.clone(), Duration::from_millis(200)).await;
    let open = open.unwrap().run(async |write| {
        ran(write, "UPDATE wp_hss_log SET n = 7 WHERE id = 1").await;
        std::thread::sleep(Duration::from_millis(300));
    });
    assert!(open.await.is_none());
    let left: Vec<i32> = sqlx::query_scalar("SELECT n FROM wp_hss_log")
        .fetch_all(&writer.pool)
        .await
        .unwrap();
    assert_eq!(left, [9, 9]);
    drop_log_table(&writer).await;
}

#[tokio::test]
async fn a_failed_transaction_does_not_commit() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = Arc::new(writer().await);
    log_table(&writer, 0).await;
    let open = Open::begin(writer.clone(), LONG).await.unwrap();
    let insert = "INSERT INTO wp_hss_log (n, message) VALUES (1, 'one')";
    let open = open.run(async |write| {
        ran(write, insert).await;
        write.fail_after(0);
        assert!(write.savepoint().await.is_err());
    });
    assert!(open.await.unwrap().commit().await.is_err());
    assert_eq!(committed(&writer).await, 0);
    drop_log_table(&writer).await;
    writer.pool.close().await;
    assert!(Open::begin(writer, LONG).await.is_err());
}

/// The transaction of an extension in an action: undone to its start, or
/// kept as the action's, one inside another.
#[tokio::test]
async fn savepoints_undo_their_own_writes() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    log_table(&writer, 0).await;
    let mut write = writer.begin().await.unwrap();
    let add = |n: u8| format!("INSERT INTO wp_hss_log (n, message) VALUES ({n}, '{n}')");
    let sum = "SELECT SUM(n) FROM wp_hss_log";
    let post = write.post(1).await.unwrap().unwrap();
    ran(&mut write, &add(1)).await;
    write.savepoint().await.unwrap();
    ran(&mut write, &add(2)).await;
    write.cache_post(1, (post.clone(), 1));
    write.savepoint().await.unwrap();
    ran(&mut write, &add(4)).await;
    write.cache_post(1, (post, 2));
    assert_eq!(ran(&mut write, sum).await, field("7"));
    write.rollback_to().await.unwrap();
    assert_eq!(ran(&mut write, sum).await, field("3"));
    assert_eq!(write.cached_post(1).map(|(_, count)| *count), Some(1));
    write.savepoint().await.unwrap();
    ran(&mut write, &add(8)).await;
    write.release().await.unwrap();
    write.rollback_to().await.unwrap();
    assert_eq!(ran(&mut write, sum).await, field("1"));
    assert!(write.cached_post(1).is_none());
    write.commit().await.unwrap();
    assert_eq!(committed(&writer).await, 1);
    drop_log_table(&writer).await;
}

/// Buyers at once, each reading a product's stock with a lock and taking
/// one unless it is out, in a transaction: each unit is sold once. The
/// product is no post, as tests beside this one read the fixture's meta.
#[tokio::test]
async fn concurrent_stock_updates_never_oversell() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = Arc::new(writer().await);
    log_table(&writer, 0).await;
    let stock =
        "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES (1000003, '_stock', '10')";
    sqlx::raw_sql(stock).execute(&writer.pool).await.unwrap();
    let buyers = tokio::task::LocalSet::new();
    let bought = (0..6).map(|buyer| {
        let writer = writer.clone();
        buyers.spawn_local(async move {
            let mut sold = 0;
            for order in 0..3 {
                let open = Open::begin(writer.clone(), LONG).await.unwrap();
                let mut left = 0;
                let open = open.run(async |write| {
                    let read = "SELECT meta_value FROM wp_postmeta \
                                WHERE post_id = 1000003 AND meta_key = '_stock' FOR UPDATE";
                    let value = ran(write, read).await.unwrap_or_default();
                    left = String::from_utf8_lossy(&value).parse().unwrap_or(0);
                    if left > 0 {
                        let take = "UPDATE wp_postmeta SET meta_value = meta_value - 1 \
                                    WHERE post_id = 1000003 AND meta_key = '_stock'";
                        ran(write, take).await;
                        let args = [Php::String(format!("{buyer}-{order}").into_bytes())];
                        let log = "INSERT INTO wp_hss_log (n, message) VALUES (1, %s)";
                        let log = shop(&prepare(log, &args).unwrap()).unwrap();
                        write.extension("shop", &log, BOUNDS).await.unwrap();
                    }
                });
                open.await.unwrap().commit().await.unwrap();
                sold += u32::from(left > 0);
            }
            sold
        })
    });
    let bought: Vec<_> = bought.collect();
    buyers.await;
    let mut sold = 0;
    for buyer in bought {
        sold += buyer.await.unwrap();
    }
    let left = "SELECT meta_value FROM wp_postmeta WHERE post_id = 1000003 AND meta_key = '_stock'";
    let left: Vec<u8> = sqlx::query_scalar(left)
        .fetch_one(&writer.pool)
        .await
        .unwrap();
    let orders = committed(&writer).await;
    let clean = "DELETE FROM wp_postmeta WHERE post_id = 1000003 AND meta_key = '_stock'";
    sqlx::raw_sql(clean).execute(&writer.pool).await.unwrap();
    drop_log_table(&writer).await;
    assert_eq!((sold, orders, &left[..]), (10, 10, &b"0"[..]));
}

/// One whose connection cannot be named could not be stopped at its time, so
/// it does not open.
#[tokio::test]
async fn a_transaction_that_could_not_be_stopped_does_not_open() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = Arc::new(writer().await);
    let mut write = writer.clone().begin_shared().await.unwrap();
    let id = sqlx::query("SELECT CONNECTION_ID()").fetch_one(write.tx.conn());
    let id: u64 = crate::integer(&crate::Record::of(&id.await.unwrap()), 0).unwrap();
    let gone = sqlx::AssertSqlSafe(format!("KILL {id}"));
    sqlx::raw_sql(gone).execute(&writer.pool).await.unwrap();
    assert!(Open::held(write, LONG).await.is_err());
}

/// A savepoint that is not released fails its action, so nothing runs after
/// it, the outer savepoint's end included, and nothing is kept.
#[tokio::test]
async fn a_failed_release_fails_the_action() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    log_table(&writer, 0).await;
    let mut write = writer.begin().await.unwrap();
    write.savepoint().await.unwrap();
    write.savepoint().await.unwrap();
    let add = "INSERT INTO wp_hss_log (n, message) VALUES (1, 'one')";
    ran(&mut write, add).await;
    write.fail_after(0);
    assert!(write.release().await.is_err());
    assert!(write.rollback_to().await.is_err());
    assert_eq!(write.savepoints.len(), 2);
    write.fail_after(9);
    assert!(write.release().await.is_err());
    assert!(write.savepoint().await.is_err());
    assert!(write.commit().await.is_err());
    assert_eq!(committed(&writer).await, 0);
    drop_log_table(&writer).await;
}

/// Past its time, before anything has ended it, nothing more is sent in it
/// and nothing of it is kept.
#[tokio::test]
async fn nothing_runs_or_commits_past_the_time() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = Arc::new(writer().await);
    log_table(&writer, 0).await;
    let add = "INSERT INTO wp_hss_log (n, message) VALUES (1, 'one')";
    let time = Duration::from_millis(400);
    let written = async || {
        let open = Open::begin(writer.clone(), time).await.unwrap();
        let open = open.run(async |write| drop(ran(write, add).await)).await;
        tokio::time::sleep(time).await;
        open.unwrap()
    };
    let err = written().await.commit().await.unwrap_err();
    assert_eq!(err.to_string(), "the transaction ran out of time");
    assert_eq!(committed(&writer).await, 0);
    // The same work, in time and past it.
    for late in [false, true] {
        let open = match late {
            false => Open::begin(writer.clone(), LONG).await.unwrap(),
            true => written().await,
        };
        let mut sent = false;
        let ended = open.run(async |_| sent = true).await;
        assert_eq!((ended.is_some(), sent), (!late, !late));
        drop(ended);
    }
    assert_eq!(committed(&writer).await, 0);
    drop_log_table(&writer).await;
}

/// An earlier call deadline cuts work inside a long-lived open transaction,
/// rolls it back and frees its row locks before returning; a later call
/// deadline does not extend the transaction's own limit.
#[tokio::test]
async fn a_transaction_ends_at_an_earlier_call_deadline() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = Arc::new(writer().await);
    log_table(&writer, 2).await;
    let mut holder = writer.begin().await.unwrap();
    ran(&mut holder, "UPDATE wp_hss_log SET n = 9 WHERE id = 1").await;
    let open = Open::begin(writer.clone(), LONG).await.unwrap();
    let limit = Instant::now() + Duration::from_millis(200);
    let started = Instant::now();
    let ended = open
        .run_until(Some(limit), async |write| {
            ran(write, "UPDATE wp_hss_log SET n = 7 WHERE id = 2").await;
            let waits = sqlx::raw_sql("UPDATE wp_hss_log SET n = 7 WHERE id = 1");
            let _ = waits.execute(write.tx.conn()).await;
        })
        .await;
    assert!(ended.is_none());
    assert!(started.elapsed() < Duration::from_secs(5));
    let free = sqlx::query("SELECT n FROM wp_hss_log WHERE id = 2 FOR UPDATE NOWAIT")
        .fetch_one(&writer.pool)
        .await;
    assert!(free.is_ok(), "row 2 lock should be free: {free:?}");
    let open = Open::begin(writer.clone(), Duration::from_millis(200))
        .await
        .unwrap();
    let later = Instant::now() + LONG;
    let started = Instant::now();
    let ended = open
        .run_until(Some(later), async |write| {
            let waits = sqlx::raw_sql("UPDATE wp_hss_log SET n = 7 WHERE id = 1");
            let _ = waits.execute(write.tx.conn()).await;
        })
        .await;
    assert!(ended.is_none());
    assert!(started.elapsed() < Duration::from_secs(5));
    holder.rollback().await;
    drop_log_table(&writer).await;
}
