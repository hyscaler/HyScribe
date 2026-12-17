// SPDX-License-Identifier: AGPL-3.0-or-later

//! Declared indexes over the scratch database, as PHP left them in
//! `tests/golden/indexes.tsv` (`reference/db/indexes-golden.sh`).

use hyscribe_config::{Database, Mode};
use sqlx::Row as _;

use super::*;
use crate::write::tests::ONE_AT_A_TIME;

const GOLDEN: &str = include_str!("../../tests/golden/indexes.tsv");

async fn saves() -> Writer {
    let db = Database {
        name: "wordpress_saves".into(),
        ..hyscribe_testkit::fixture_database()
    };
    Writer::open(&db, Mode::Primary).await.unwrap().unwrap()
}

/// The index's columns as `SHOW INDEX` lists them: unique or not, column
/// and length.
async fn shown(writer: &Writer, index: &CoreIndex) -> String {
    let (table, name) = (index.table(), index.name());
    let sql = format!("SHOW INDEX FROM wp_{table} WHERE Key_name = '{name}'");
    let rows = sqlx::raw_sql(sqlx::AssertSqlSafe(sql)).fetch_all(&writer.pool);
    let rows = rows.await.unwrap();
    let text = |row: &crate::Row, name: &str| {
        let bytes: Option<Vec<u8>> = row.try_get_unchecked(name).unwrap();
        bytes.map_or("-".into(), |bytes| String::from_utf8(bytes).unwrap())
    };
    let row = |row| {
        let [unique, column, length] =
            ["Non_unique", "Column_name", "Sub_part"].map(|n| text(row, n));
        format!("{unique} {column} {length}")
    };
    rows.iter().map(row).collect::<Vec<_>>().join(", ")
}

#[tokio::test]
async fn indexes_are_added_and_dropped_as_php_does() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = saves().await;
    for line in GOLDEN.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let [declared, step, done, php] = fields[..] else {
            panic!("{line}");
        };
        let index = CoreIndex::read(declared).unwrap();
        let changed = writer.core_index(&index, step == "add").await.unwrap();
        assert_eq!(changed, done != "-", "{line}");
        assert_eq!(shown(&writer, &index).await, php, "{line}");
    }
}

#[tokio::test]
async fn an_index_the_server_refuses_fails() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = saves().await;
    let index = CoreIndex::read("comments.hsi_none(no_such_column)").unwrap();
    let err = writer.core_index(&index, true).await.unwrap_err();
    assert!(err.to_string().contains("no_such_column"), "{err}");
    assert!(!writer.core_index(&index, false).await.unwrap());
    let missing = CoreIndex::read("comments.hsi_none(comment_ID)").unwrap();
    writer.pool.close().await;
    assert!(writer.core_index(&missing, true).await.is_err());
}

/// An `ALTER TABLE` that waits past its time, here for a reader's
/// transaction, is killed and adds nothing.
#[tokio::test]
async fn an_index_is_bounded_in_time() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = saves().await;
    let mut reading = writer.pool.begin().await.unwrap();
    let read = sqlx::raw_sql("SELECT link_id FROM wp_links").fetch_all(&mut *reading);
    read.await.unwrap();
    let index = CoreIndex::read("links.hsi_slow(link_owner)").unwrap();
    let started = std::time::Instant::now();
    let added = writer.core_index_within(&index, true, Duration::from_millis(300));
    let err = added.await.unwrap_err();
    assert!(err.to_string().contains("the index took too long"), "{err}");
    assert!(started.elapsed() < Duration::from_secs(4));
    reading.rollback().await.unwrap();
    assert_eq!(shown(&writer, &index).await, "");
}
