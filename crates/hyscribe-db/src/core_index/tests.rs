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
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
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
        let changed = writer.core_index(&index, step == "add").await;
        // PHP takes the name for the index; here other columns are an error.
        match (step, done) {
            ("add", "-") => assert!(changed.is_err(), "{line}"),
            _ => assert_eq!(changed.unwrap(), done != "-", "{line}"),
        }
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

/// An index of the declared name that is another's, by its columns, a prefix
/// of a column or its kind, is neither taken for the extension's nor dropped.
#[tokio::test]
async fn an_index_of_the_same_name_is_not_taken_for_ours() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = saves().await;
    let mine = CoreIndex::read("comments.hsi_shared(comment_type,comment_post_ID)").unwrap();
    let wrong = [
        "ADD INDEX hsi_shared (comment_type)",
        "ADD INDEX hsi_shared (comment_post_ID, comment_type)",
        "ADD INDEX hsi_shared (comment_type, comment_post_ID, comment_ID)",
        "ADD UNIQUE INDEX hsi_shared (comment_type, comment_post_ID)",
        "ADD INDEX hsi_shared (comment_type(10), comment_post_ID)",
    ];
    let on = [
        "comment_type",
        "comment_post_ID, comment_type",
        "comment_type, comment_post_ID, comment_ID",
        "comment_type (UNIQUE), comment_post_ID (UNIQUE)",
        "comment_type(10), comment_post_ID",
    ];
    for (other, on) in wrong.into_iter().zip(on) {
        let alter = format!("ALTER TABLE wp_comments {other}");
        let alter = sqlx::raw_sql(sqlx::AssertSqlSafe(alter));
        alter.execute(&writer.pool).await.unwrap();
        let there = shown(&writer, &mine).await;
        let err = writer.core_index(&mine, true).await.unwrap_err();
        let why = format!("wp_comments has another index named hsi_shared, on {on}");
        assert!(err.to_string().ends_with(&why), "{other}: {err}");
        assert!(!writer.core_index(&mine, false).await.unwrap(), "{other}");
        assert_eq!(shown(&writer, &mine).await, there, "{other}");
        let drop = sqlx::raw_sql("ALTER TABLE wp_comments DROP INDEX hsi_shared");
        drop.execute(&writer.pool).await.unwrap();
    }
    let full = CoreIndex::read("posts.hsi_full(post_title)").unwrap();
    let words = "ALTER TABLE wp_posts ADD FULLTEXT INDEX hsi_full (post_title)";
    sqlx::raw_sql(words).execute(&writer.pool).await.unwrap();
    let err = writer.core_index(&full, true).await.unwrap_err();
    assert!(
        err.to_string().ends_with("on post_title (FULLTEXT)"),
        "{err}"
    );
    assert!(!writer.core_index(&full, false).await.unwrap());
    let cased = CoreIndex::read("comments.hsi_shared(COMMENT_TYPE,comment_post_id)").unwrap();
    assert!(writer.core_index(&mine, true).await.unwrap());
    assert!(!writer.core_index(&cased, true).await.unwrap());
    assert!(writer.core_index(&cased, false).await.unwrap());
}

#[tokio::test]
async fn an_index_on_a_table_that_is_not_there_fails() {
    let _one = ONE_AT_A_TIME.lock().await;
    let mut writer = saves().await;
    writer.prefix = hyscribe_config::Prefix::new("gone_").unwrap();
    let index = CoreIndex::read("comments.hsi_none(comment_ID)").unwrap();
    for add in [true, false] {
        let err = writer.core_index(&index, add).await.unwrap_err();
        assert!(err.to_string().contains("gone_comments"), "{err}");
    }
}
