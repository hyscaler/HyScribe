// SPDX-License-Identifier: AGPL-3.0-or-later

//! The reader, and what it runs against PHP's `$wpdb->query()` over the same
//! statements (`reference/db/alter-golden.sh`), in `wordpress_saves`.

use hyscribe_config::{Database, Mode};

use super::super::tests::{own, show_create};
use super::*;
use crate::write::tests::ONE_AT_A_TIME;

const LIST: &str = include_str!("../../../../../reference/db/alter.list");
/// PHP's over MariaDB, then over MySQL.
const GOLDENS: [&str; 2] = [
    include_str!("../../../tests/golden/alter.tsv"),
    include_str!("../../../tests/golden/alter-mysql.tsv"),
];

fn read_t(clauses: &str) -> Result<Alter, String> {
    read(&format!("ALTER TABLE wp_t {clauses}"), "wp_", &own(&["t"]))
}

async fn writer() -> Writer {
    let db = Database {
        name: "wordpress_saves".into(),
        ..hyscribe_testkit::fixture_database()
    };
    Writer::open(&db, Mode::Primary).await.unwrap().unwrap()
}

#[test]
fn a_statement_is_written_again_from_what_was_read() {
    for (clauses, sql) in [
        (
            "drop primary key , add primary key(a,`B`)",
            "DROP PRIMARY KEY, ADD PRIMARY KEY (`a`,`B`)",
        ),
        (
            "DROP KEY `a`, DROP INDEX b",
            "DROP INDEX `a`, DROP INDEX `b`",
        ),
        (
            "ADD UNIQUE KEY(`a`), ADD KEY`n`(a), ADD FULLTEXT INDEX f (t(9), u)",
            "ADD UNIQUE KEY (`a`), ADD KEY `n` (`a`), ADD FULLTEXT KEY `f` (`t`(9),`u`)",
        ),
        (
            "ADD COLUMN a decimal(10,2) NOT NULL DEFAULT '0' FIRST, ADD `key` INT AFTER `first`",
            "ADD COLUMN `a` decimal(10,2) NOT NULL DEFAULT '0' FIRST, ADD COLUMN `key` int AFTER `first`",
        ),
        (
            "ADD first int, ADD after text",
            "ADD COLUMN `first` int, ADD COLUMN `after` text",
        ),
    ] {
        let alter = read_t(clauses).unwrap();
        assert_eq!(alter.sql(), format!("ALTER TABLE `wp_t` {sql}"));
        assert_eq!(alter.table(), "wp_t");
    }
    let quoted = read(" ALTER TABLE `wp_t` DROP KEY a ;\n", "wp_", &own(&["t"]));
    assert_eq!(quoted.unwrap().sql(), "ALTER TABLE `wp_t` DROP INDEX `a`");
}

#[test]
fn anything_else_is_refused() {
    for (clauses, why) in [
        ("DROP COLUMN a", "only a primary key or an index is dropped"),
        ("DROP a", "only a primary key or an index is dropped"),
        ("DROP PRIMARY", "KEY is missing"),
        ("DROP KEY", "names its index"),
        ("DROP KEY a b", "ends with what it drops"),
        ("DROP PRIMARY KEY (a)", "ends with what it drops"),
        ("", "a clause is"),
        ("DROP KEY a,", "a clause is"),
        ("RENAME TO wp_users", "a clause is"),
        ("ENGINE=MyISAM", "a clause is"),
        ("CHANGE a b int", "a clause is"),
        ("ADD CONSTRAINT c", "is not a column type"),
        (
            "ADD FOREIGN KEY (a) REFERENCES wp_users (ID)",
            "is not a column type",
        ),
        (
            "ADD a int GENERATED ALWAYS AS (1)",
            "an attribute dbDelta does not take",
        ),
        ("ADD a int AFTER", "an attribute dbDelta does not take"),
        ("ADD (a int)", "a column has a name"),
        ("ADD KEY n (a) COMMENT 'x'", "ends with its columns"),
        ("ADD KEY n", "columns follow"),
        ("ADD SPATIAL INDEX s (a)", "is not a column type"),
        ("DROP KEY a; DROP TABLE wp_users", "is not read"),
        ("DROP KEY a -- x", "is not a number"),
        ("DROP KEY a /* x */", "is not read"),
    ] {
        let said = read_t(clauses).unwrap_err();
        assert!(said.contains(why), "{clauses}: {said}");
    }
    let refused = |sql: &str| read(sql, "wp_", &own(&["t"])).unwrap_err();
    assert_eq!(refused("DROP TABLE wp_t"), "ALTER is missing");
    assert_eq!(refused("ALTER wp_t"), "TABLE is missing");
    assert!(refused("ALTER TABLE").contains("names its table"));
    for table in ["t", "wp_users", "WP_t", "wp_t2", "other.wp_t"] {
        let said = refused(&format!("ALTER TABLE {table} DROP KEY a"));
        assert!(
            said.contains("is not a table of the manifest's") || said.contains("is not read"),
            "{said}"
        );
    }
    assert!(refused(&" ".repeat(MAX_BYTES + 1)).contains("bytes"));
    let many = |n| read_t(&vec!["DROP KEY a"; n].join(","));
    assert!(many(MAX_CLAUSES).is_ok());
    assert!(many(MAX_CLAUSES + 1).unwrap_err().contains("clauses"));
    let long = format!("DROP KEY a{}", " ".repeat(MAX_BYTES - 27));
    assert!(read_t(&long).is_ok());
}

/// Each statement of the list runs, or is refused by the server in the same
/// words, and leaves the table PHP's left.
#[tokio::test]
async fn the_tables_change_as_php_changes_them() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut golden = GOLDENS[usize::from(hyscribe_testkit::mysql())].lines();
    let mut case = String::new();
    for line in LIST.lines().filter(|line| !line.starts_with('#')) {
        let line = line.replace("{prefix}", "wp_");
        let sql = match line.strip_prefix("@ ") {
            Some(named) => {
                writer.drop_own(&format!("hsa_{case}")).await.unwrap();
                let (name, create) = named.split_once(' ').unwrap_or((named, ""));
                case = name.into();
                writer.drop_own(&format!("hsa_{case}")).await.unwrap();
                create.to_string()
            }
            None => line,
        };
        if sql.is_empty() {
            continue;
        }
        if !sql.starts_with("ALTER") {
            let made = sqlx::raw_sql(sqlx::AssertSqlSafe(sql));
            made.execute(&writer.pool).await.unwrap();
            continue;
        }
        let row: Vec<&str> = golden.next().unwrap().split('\t').collect();
        let php = |at: usize| String::from_utf8(hyscribe_testkit::unhex(row[at])).unwrap();
        let alter = read(&sql, "wp_", &own(&[&format!("hsa_{case}")])).unwrap();
        let ran = writer.alter_own(&alter, BUILD).await;
        assert_eq!(
            (row[0], row[1] == "1"),
            (case.as_str(), ran.is_ok()),
            "{sql}"
        );
        if let Err(why) = ran {
            let said = php(2).replace("'wordpress.", "'wordpress_saves.");
            assert!(why.to_string().ends_with(&said), "{sql}: {why}");
        }
        if !php(3).is_empty() {
            let shown = show_create(&writer, alter.table()).await;
            assert_eq!(shown, php(3), "{sql}");
        }
    }
    assert_eq!(golden.next(), None);
}

/// A change that waits past its time, here for a reader's transaction, is
/// killed and leaves the table as it was.
#[tokio::test]
async fn a_change_is_bounded_in_time() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    writer.drop_own("hsa_slow").await.unwrap();
    let make = "CREATE TABLE wp_hsa_slow (a int, KEY a (a))";
    sqlx::raw_sql(make).execute(&writer.pool).await.unwrap();
    let mut reading = writer.pool.begin().await.unwrap();
    let read_rows = sqlx::raw_sql("SELECT a FROM wp_hsa_slow").fetch_all(&mut *reading);
    read_rows.await.unwrap();
    let alter = read(
        "ALTER TABLE wp_hsa_slow DROP KEY a",
        "wp_",
        &own(&["hsa_slow"]),
    )
    .unwrap();
    let started = std::time::Instant::now();
    let changed = writer.alter_own(&alter, Duration::from_millis(300));
    let err = changed.await.unwrap_err();
    assert!(err.to_string().contains("the table took too long"), "{err}");
    assert!(started.elapsed() < Duration::from_secs(4));
    let mut check = writer.pool.acquire().await.unwrap().detach();
    sqlx::raw_sql("SET SESSION lock_wait_timeout = 1")
        .execute(&mut check)
        .await
        .unwrap();
    let seen = sqlx::raw_sql("SELECT a FROM wp_hsa_slow")
        .fetch_all(&mut check)
        .await;
    let _ = sqlx::Connection::close(check).await;
    assert!(seen.is_ok(), "the killed alter left a lock: {seen:?}");
    reading.rollback().await.unwrap();
    assert!(
        show_create(&writer, "wp_hsa_slow")
            .await
            .contains("KEY `a`")
    );
    writer.drop_own("hsa_slow").await.unwrap();
}

/// A connection that is gone changes nothing: a statement whose connection
/// is not known could not be killed.
#[tokio::test]
async fn a_change_needs_its_connection_s_id() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut conn = writer.pool.acquire().await.unwrap();
    let id = connection_id(&mut conn).await.unwrap();
    let gone = sqlx::AssertSqlSafe(format!("KILL {id}"));
    sqlx::raw_sql(gone).execute(&writer.pool).await.unwrap();
    let ran = altering(&mut conn, &writer.pool, "DO 1".into(), BUILD).await;
    assert!(ran.is_err());
}
