// SPDX-License-Identifier: AGPL-3.0-or-later

//! Extensions' statements against the default install fixture, over a table
//! of the test's own that it drops again.

use std::collections::BTreeSet;

use hyscribe_config::Mode;
use hyscribe_sqlcheck::{Policy, Prepared, Scopes, Value as Php, WHOLE_CORE, check, prepare};

use super::*;
use crate::HOLDS;
use crate::cache::checks::{on, saves};
use crate::tests::fixture_config;
use crate::write::tests::ONE_AT_A_TIME;

pub(crate) const BOUNDS: Bounds = Bounds {
    time: Duration::from_millis(2_000),
    rows: 10,
    bytes: 1 << 20,
};

/// `sql` checked as an extension owning `hss_log` and reading `posts`
/// writes it, prepared with `args` when there are any.
fn checked(sql: &str, args: &[Php]) -> CheckedStatement {
    let own = BTreeSet::from(["hss_log".to_string()]);
    let read = BTreeSet::from(["posts".to_string()]);
    let none = BTreeSet::new();
    let policy = Policy {
        prefix: "wp_",
        own: &own,
        read: &read,
        write: &none,
        personal: false,
        scopes: &Scopes::default(),
    };
    let prepared = match args {
        [] => Prepared::raw(sql).unwrap(),
        args => prepare(sql, args).unwrap(),
    };
    check(policy, &prepared).unwrap()
}

/// `sql` checked as an extension that may write every core table does.
pub(crate) fn core_write(sql: &str) -> CheckedStatement {
    let core: BTreeSet<String> = Table::ALL.map(|table| table.name().to_string()).into();
    let own = BTreeSet::new();
    let names = |names: &[&str]| names.iter().map(|name| (*name).to_string()).collect();
    let meta: BTreeSet<String> = names(&["ext_key", "nickname"]);
    let options: BTreeSet<String> = names(&["blogname"]);
    let scopes = Scopes {
        options_read: options.clone(),
        options_write: options,
        meta_read: meta.clone(),
        meta_write: meta,
        users: hyscribe_sqlcheck::Shown::Me(1),
        ..Scopes::default()
    };
    let policy = Policy {
        prefix: "wp_",
        own: &own,
        read: &core,
        write: &core,
        personal: true,
        scopes: &scopes,
    };
    check(policy, &Prepared::raw(sql).unwrap()).unwrap()
}

fn text_of(value: &str) -> Php {
    Php::String(value.as_bytes().to_vec())
}

/// A write of a core table on the reader is told to the site's caches,
/// answered or refused; a read, or a write of the extension's own table,
/// is not.
#[tokio::test]
async fn a_core_table_s_write_empties_the_site_s_caches() {
    let db = Db {
        site: crate::write::tests::told_site().0,
        ..Db::connect(&fixture_config()).await.unwrap()
    };
    let write = BTreeSet::from(["posts".to_string(), "hss_log".to_string()]);
    let none = BTreeSet::new();
    let policy = Policy {
        prefix: "wp_",
        own: &none,
        read: &write,
        write: &write,
        personal: false,
        scopes: &Scopes::default(),
    };
    for (sql, told) in [
        ("SELECT ID FROM wp_posts WHERE ID = 0", false),
        ("UPDATE wp_hss_log SET message = 'a' WHERE id = 0", false),
        ("UPDATE wp_posts SET post_title = 'a' WHERE ID = 0", true),
    ] {
        let before = db.generation(Table::Posts);
        let statement = check(policy, &Prepared::raw(sql).unwrap()).unwrap();
        let ran = db.extension("shop", &statement, BOUNDS).await;
        assert_eq!(ran.is_ok(), sql.starts_with("SELECT"), "{sql}: {ran:?}");
        assert_eq!(db.generation(Table::Posts) != before, told, "{sql}");
    }
}

pub(crate) async fn writer() -> Writer {
    Writer::open(&fixture_config(), Mode::Primary)
        .await
        .unwrap()
        .unwrap()
}

/// The numbers 1 to 10,000 as `seq`, on MariaDB and MySQL alike.
macro_rules! numbers {
    () => {
        "(WITH d (d) AS (SELECT 0 UNION ALL SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3 \
         UNION ALL SELECT 4 UNION ALL SELECT 5 UNION ALL SELECT 6 UNION ALL SELECT 7 \
         UNION ALL SELECT 8 UNION ALL SELECT 9) \
         SELECT a.d + 10 * b.d + 100 * c.d + 1000 * e.d + 1 AS seq FROM d a, d b, d c, d e) numbers"
    };
}

/// The test's own table, made again empty, with `rows` rows numbered from 1.
pub(crate) async fn log_table(writer: &Writer, rows: u32) {
    sqlx::raw_sql(
        "DROP TABLE IF EXISTS wp_hss_log; CREATE TABLE wp_hss_log (\
         id bigint unsigned NOT NULL AUTO_INCREMENT PRIMARY KEY, n int, \
         message varchar(20) NOT NULL DEFAULT '', UNIQUE KEY message (message)) \
         ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    )
    .execute(&writer.pool)
    .await
    .unwrap();
    if rows > 0 {
        sqlx::query(concat!(
            "INSERT INTO wp_hss_log (n, message) SELECT seq, seq FROM ",
            numbers!(),
            " WHERE seq <= ?"
        ))
        .bind(rows)
        .execute(&writer.pool)
        .await
        .unwrap();
    }
}

pub(crate) async fn drop_log_table(writer: &Writer) {
    sqlx::raw_sql("DROP TABLE wp_hss_log")
        .execute(&writer.pool)
        .await
        .unwrap();
}

pub(crate) fn field(text: &str) -> Option<Vec<u8>> {
    Some(text.as_bytes().to_vec())
}

#[test]
fn integers_years_and_odd_sizes_as_text() {
    assert_eq!(text("TINYINT", &[0xff]), b"-1");
    assert_eq!(text("BOOLEAN", &[1]), b"1");
    assert_eq!(text("TINYINT UNSIGNED", &[0xff]), b"255");
    assert_eq!(text("SMALLINT", &[0x00, 0x80]), b"-32768");
    assert_eq!(text("SMALLINT UNSIGNED", &[0x00, 0x80]), b"32768");
    assert_eq!(text("MEDIUMINT", &[0xfe, 0xff, 0xff, 0xff]), b"-2");
    assert_eq!(text("INT", &[0x2a, 0, 0, 0]), b"42");
    assert_eq!(text("MEDIUMINT UNSIGNED", &[1, 0, 0, 0]), b"1");
    assert_eq!(text("INT UNSIGNED", &[0xff; 4]), b"4294967295");
    assert_eq!(text("BIGINT", &[0xff; 8]), b"-1");
    assert_eq!(text("BIGINT UNSIGNED", &[0xff; 8]), b"18446744073709551615");
    assert_eq!(text("YEAR", &[0xe9, 0x07]), b"2025");
    assert_eq!(text("YEAR", &[0, 0]), b"0000");
    assert_eq!(text("YEAR", &[5, 0]), b"0005");
    assert_eq!(text("BIGINT", &[1; 9]), [1; 9]);
    assert_eq!(text("INT", &[]), b"0");
    assert_eq!(text("DOUBLE", &[1, 2, 3]), [1, 2, 3]);
    assert_eq!(text("FLOAT", &[1, 2, 3]), [1, 2, 3]);
    assert_eq!(text("VARCHAR", b"as is"), b"as is");
}

#[test]
fn floats_as_the_server_prints_them() {
    let double = |f: f64| String::from_utf8(text("DOUBLE", &f.to_le_bytes())).unwrap();
    assert_eq!(double(0.0), "0");
    assert_eq!(double(1.5), "1.5");
    assert_eq!(double(-2.25), "-2.25");
    assert_eq!(double(1e14), "100000000000000");
    assert_eq!(double(1e15), "1e15");
    assert_eq!(double(-1.5e20), "-1.5e20");
    assert_eq!(double(0.0001), "0.0001");
    assert_eq!(double(0.00001), "0.00001");
    assert_eq!(double(1.5e-7), "0.00000015");
    assert_eq!(double(1e-15), "0.000000000000001");
    assert_eq!(double(1e-16), "1e-16");
    assert_eq!(double(1234567890123456.8), "1234567890123456.8");
    assert_eq!(double(12345678901234568.0), "1.2345678901234568e16");
    assert_eq!(double(1.0 / 3.0), "0.3333333333333333");
    let float = |f: f32| String::from_utf8(text("FLOAT", &f.to_le_bytes())).unwrap();
    assert_eq!(float(0.1), "0.1");
    assert_eq!(float(1.0 / 3.0), "0.333333");
    assert_eq!(float(16_777_217.0), "16777200");
}

#[test]
fn dates_and_times_as_text() {
    let date = |ty: &str, bytes: &[u8]| String::from_utf8(text(ty, bytes)).unwrap();
    assert_eq!(date("DATE", &[0]), "0000-00-00");
    assert_eq!(date("DATE", &[4, 0xea, 0x07, 12, 2]), "2026-12-02");
    assert_eq!(date("DATETIME", &[0]), "0000-00-00 00:00:00");
    assert_eq!(
        date("TIMESTAMP", &[4, 0xea, 0x07, 1, 9]),
        "2026-01-09 00:00:00"
    );
    let seconds = [7, 0xea, 0x07, 12, 2, 23, 5, 9];
    assert_eq!(date("DATETIME", &seconds), "2026-12-02 23:05:09");
    let micros = [11, 0xea, 0x07, 12, 2, 23, 5, 9, 0x40, 0xe2, 0x01, 0];
    assert_eq!(date("DATETIME", &micros), "2026-12-02 23:05:09.123456");
    assert_eq!(date("TIME", &[0]), "00:00:00");
    assert_eq!(date("TIME", &[8, 1, 0, 0, 0, 0, 1, 2, 3]), "-01:02:03");
    assert_eq!(date("TIME", &[8, 0, 34, 0, 0, 0, 22, 59, 59]), "838:59:59");
    let fraction = [12, 0, 0, 0, 0, 0, 10, 0, 0, 5, 0, 0, 0];
    assert_eq!(date("TIME", &fraction), "10:00:00.000005");
}

/// Every column type and server computed values read over the binary
/// protocol give the text PHP's `mysqli` reads over the text protocol.
#[tokio::test]
async fn values_match_the_text_protocol() {
    let writer = writer().await;
    let mut conn = writer.pool.acquire().await.unwrap();
    sqlx::raw_sql(
        "CREATE TEMPORARY TABLE hss_values (\
         ti tinyint, tu tinyint unsigned, b tinyint(1), si smallint, su smallint unsigned, \
         mi mediumint, mu mediumint unsigned, i int, iu int unsigned, bi bigint, bu bigint unsigned, \
         f float, d double, dec_ decimal(10,3), y year, dt date, tm time, dtm datetime, ts timestamp NULL, \
         ch char(3), vc varchar(10), tx text, bl blob, bt bit(8), en enum('a','b'), st set('x','y'), j json); \
         INSERT INTO hss_values VALUES \
         (-128, 255, 1, -32768, 65535, -8388608, 16777215, -2147483648, 4294967295, \
          -9223372036854775808, 18446744073709551615, 0.1, 0.1, -12.345, 2026, '2026-12-02', \
          '-838:59:59', '2026-12-02 23:05:09', '2026-12-02 23:05:09', 'ab', 'vé', 'text', 'bl\\0b', \
          b'10100101', 'b', 'x,y', '{\"a\": 1}'), \
         (0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1e20, 1e15, 0, 0, '0000-00-00', '00:00:00', \
          '0000-00-00 00:00:00', NULL, '', '', '', '', b'0', 'a', '', 'null'), \
         (NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 1.5e-7, 1.5e-7, \
          NULL, NULL, '2026-00-00', '12:00:00', '2026-12-00 00:00:00', NULL, NULL, NULL, NULL, \
          NULL, NULL, NULL, NULL, NULL)",
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    let selects = [
        "SELECT * FROM hss_values",
        "SELECT 1e14, 1e15, 0.0001e0, 0.00001e0, 1e-15, 1e-16, 1.5e-7, 1234567890123456.8e0, 12345678901234568e0, -2.5e20, 1/3e0, \
         CAST(0.1 AS FLOAT), 7/2, SUM(1), AVG(2), NULL, '', CURDATE() > '2000-01-01', \
         CAST(-1 AS UNSIGNED)",
    ];
    for select in selects {
        let texts = sqlx::raw_sql(sqlx::AssertSqlSafe(select))
            .fetch_all(&mut *conn)
            .await
            .unwrap();
        let binaries = sqlx::query(sqlx::AssertSqlSafe(select))
            .fetch_all(&mut *conn)
            .await
            .unwrap();
        for (text_row, binary_row) in texts.iter().zip(&binaries) {
            let expected: Vec<Option<Vec<u8>>> = (0..text_row.len())
                .map(|i| text_row.try_get_unchecked::<Vec<u8>, _>(i).ok())
                .collect();
            let shown = |values: &[Option<Vec<u8>>]| {
                let shown = values
                    .iter()
                    .map(|v| v.as_deref().map(String::from_utf8_lossy));
                shown
                    .collect::<Vec<_>>()
                    .into_iter()
                    .map(|v| format!("{v:?}"))
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                shown(&values(binary_row, None)),
                shown(&expected),
                "{select}"
            );
        }
        assert_eq!(texts.len(), binaries.len());
    }
}

/// In an action a statement sees the action's writes and its rollback
/// undoes them; the server's error is the extension's and the action goes
/// on; an answer past the caps is cut and the connection serves the next.
#[tokio::test]
async fn statements_run_in_the_action() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    log_table(&writer, 0).await;
    {
        let mut write = writer.begin().await.unwrap();
        let insert = checked(
            "INSERT INTO wp_hss_log (n, message) VALUES (%d, %s), (2, 'b')",
            &[Php::Int(1), text_of("a")],
        );
        let select = checked("SELECT n, message FROM wp_hss_log ORDER BY id", &[]);
        write.extension("shop", &select, BOUNDS).await.unwrap();
        assert!(!write.changes.loud, "a read writes nothing");
        let inserted = write.extension("shop", &insert, BOUNDS).await.unwrap();
        assert!(write.changes.loud, "what an extension writes is not known");
        assert_eq!(inserted.rows_affected, 2);
        assert!(inserted.insert_id > 0);
        assert_eq!(inserted.rows, Vec::<Vec<Option<Vec<u8>>>>::new());
        let read = write.extension("shop", &select, BOUNDS).await.unwrap();
        assert_eq!(read.columns, ["n", "message"]);
        assert_eq!(
            read.rows,
            [[field("1"), field("a")], [field("2"), field("b")]]
        );
        assert_eq!(read.rows_affected, 0);
        let again = write.extension("shop", &insert, BOUNDS).await;
        let Err(Unanswered::Server(message)) = again else {
            panic!("{again:?}");
        };
        assert!(message.starts_with("Duplicate entry '"), "{message}");
        let one_row = Bounds { rows: 1, ..BOUNDS };
        let cut = write.extension("shop", &select, one_row).await;
        assert_eq!(cut, Err(Unanswered::TooLarge));
        // Four bytes of values: exactly at the cap, then one past it.
        let at_cap = Bounds { bytes: 4, ..BOUNDS };
        assert_eq!(
            write
                .extension("shop", &select, at_cap)
                .await
                .map(|a| a.rows.len()),
            Ok(2)
        );
        let past = Bounds { bytes: 3, ..BOUNDS };
        assert_eq!(
            write.extension("shop", &select, past).await,
            Err(Unanswered::TooLarge)
        );
        assert_eq!(
            write
                .extension("shop", &select, BOUNDS)
                .await
                .unwrap()
                .rows
                .len(),
            2
        );
    }
    let mut write = writer.begin().await.unwrap();
    let count = checked("SELECT COUNT(*) FROM wp_hss_log", &[]);
    let counted = write.extension("shop", &count, BOUNDS).await.unwrap();
    assert_eq!(counted.rows, [[field("0")]]);
    drop(write);
    drop_log_table(&writer).await;
}

/// A `TRUNCATE` runs on a connection of its own, outside the action; the
/// session keeps no time limit of its statements.
#[tokio::test]
async fn a_truncate_runs_outside_the_action() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    log_table(&writer, 3).await;
    let mut write = writer.begin().await.unwrap();
    let truncate = checked("TRUNCATE TABLE wp_hss_log", &[]);
    let emptied = write.extension("shop", &truncate, BOUNDS).await.unwrap();
    let took = emptied.took;
    assert_eq!(
        emptied,
        Answer {
            took,
            ..Answer::default()
        }
    );
    drop(write);
    let mut write = writer.begin().await.unwrap();
    let count = checked("SELECT COUNT(*) FROM wp_hss_log", &[]);
    let counted = write.extension("shop", &count, BOUNDS).await.unwrap();
    assert_eq!(counted.rows, [[field("0")]]);
    // MySQL has no such limit.
    let limit = sqlx::query_scalar("SELECT @@SESSION.max_statement_time")
        .fetch_one(write.tx.conn())
        .await;
    assert!(limit.map_or(hyscribe_testkit::mysql(), |limit: f64| limit == 0.0));
    drop(write);
    let closed = self::writer().await;
    closed.pool.close().await;
    let truncated = closed.truncate(("shop", &truncate), BOUNDS).await;
    assert!(
        matches!(truncated, Err(Unanswered::Failed(_))),
        "{truncated:?}"
    );
    drop_log_table(&writer).await;
}

/// A statement past its time is cut by the server's limit; one the server
/// does not end is killed by the watchdog.
#[tokio::test]
async fn statements_are_cut_at_their_time() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    log_table(&writer, 300).await;
    let mut write = writer.begin().await.unwrap();
    let huge = checked(
        "SELECT COUNT(*) FROM wp_hss_log a, wp_hss_log b, wp_hss_log c, wp_hss_log d \
         WHERE a.n + b.n + c.n + d.n > 4",
        &[],
    );
    let short = Bounds {
        time: Duration::from_millis(20),
        ..BOUNDS
    };
    let started = std::time::Instant::now();
    assert_eq!(
        write.extension("shop", &huge, short).await,
        Err(Unanswered::TimedOut)
    );
    assert!(started.elapsed() < Duration::from_secs(2));
    let count = checked("SELECT COUNT(*) FROM wp_hss_log", &[]);
    let started = std::time::Instant::now();
    let counted = write.extension("shop", &count, BOUNDS).await.unwrap();
    assert_eq!(counted.rows, [[field("300")]]);
    // Its own time, without the round trips round it.
    let took = counted.took;
    assert!(took > Duration::ZERO && took < started.elapsed());
    drop(write);
    // The watchdog kills what outlasts it.
    let mut conn = writer.pool.acquire().await.unwrap();
    let id: u64 = sqlx::query_scalar("SELECT CONNECTION_ID()")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    let sleeping = sqlx::query_scalar::<_, i64>("SELECT SLEEP(5)").fetch_one(&mut *conn);
    let started = std::time::Instant::now();
    let pending = std::pin::pin!(std::future::pending::<Result<Answer, (Unanswered, u16)>>());
    let (slept, cut) = tokio::join!(sleeping, async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        watched(pending, Duration::from_millis(1), (&writer.pool, id)).await
    });
    assert_eq!(cut, Err((Unanswered::TimedOut, 0)));
    // MariaDB ends a killed `SLEEP()` with an error, MySQL with 1.
    assert!(slept.map_or(true, |slept| slept == 1));
    assert!(started.elapsed() < Duration::from_secs(4));
    drop(conn);
    drop_log_table(&writer).await;
}

/// HyScribe's own selections run in one time: past it they are stopped, and
/// the connection answers the next.
#[tokio::test]
async fn selections_past_their_time_are_stopped() {
    let _one = ONE_AT_A_TIME.lock().await;
    let db = Db::connect(&fixture_config()).await.unwrap();
    let short = Duration::from_millis(50);
    let started = std::time::Instant::now();
    let slow = || Sql::new("SELECT SLEEP(5) AS found");
    let cut = db.timed(vec![slow(), slow()], short).await;
    // MySQL's killed `SLEEP()` answers 1, the watchdog's time is what cuts.
    assert_eq!(cut.unwrap_err().0, "the query ran past its time");
    assert!(started.elapsed() < Duration::from_secs(4));
    let cut = db.timed(vec![slow()], Duration::from_millis(20)).await;
    assert_eq!(cut.unwrap_err().0, "the query ran past its time");
    let one = || Sql::new("SELECT 1 AS found");
    let ran = db.timed(vec![one(), one()], Duration::from_secs(2)).await;
    let ran = ran.unwrap();
    let ran: Vec<u64> = ran
        .iter()
        .flatten()
        .map(|row| crate::integer(row, "found").unwrap())
        .collect();
    assert_eq!(ran, [1, 1]);
    let wrong = db.timed(vec![Sql::new("SELECT x")], short).await;
    assert!(wrong.unwrap_err().0.contains("Unknown column"));
}

/// The watchdog's connection id, and the digits only MariaDB fixes.
#[tokio::test]
async fn the_server_is_told_with_its_connection() {
    let db = Db::connect(&fixture_config()).await.unwrap();
    let mut conn = db.pool.acquire().await.unwrap();
    let id = connection_id(&mut conn).await.unwrap();
    let told = Server::of(&mut conn).await.unwrap();
    assert_eq!((told.id, told.mariadb), (id, !hyscribe_testkit::mysql()));
    let mariadb = Server { id, mariadb: true };
    assert_eq!(mariadb.limit(Duration::from_millis(250)), Some(0.25));
    // 0 would lift the limit.
    assert_eq!(mariadb.limit(Duration::from_nanos(1)), Some(0.000_001));
    let mysql = Server { id, mariadb: false };
    assert_eq!(mysql.limit(Duration::from_millis(250)), None);
}

/// A server that gives no time limit is run on as it is, and a connection
/// that cannot say what server it is on is not.
#[tokio::test]
async fn a_statement_runs_with_or_without_the_servers_limit() {
    let _one = ONE_AT_A_TIME.lock().await;
    let db = Db::connect(&fixture_config()).await.unwrap();
    let mut conn = db.pool.acquire().await.unwrap();
    let id = connection_id(&mut conn).await.unwrap();
    let unlimited = Server { id, mariadb: false };
    let ran = run(&mut conn, (&db.pool, unlimited), raw("SELECT 7"), BOUNDS).await;
    assert_eq!(ran.unwrap().rows, [[field("7")]]);
    let kill_connection = sqlx::AssertSqlSafe(format!("KILL {id}"));
    sqlx::raw_sql(kill_connection)
        .execute(&db.pool)
        .await
        .unwrap();
    let gone = asking(&mut conn, &db.pool, raw("SELECT 7"), BOUNDS).await;
    assert!(matches!(gone, Err((Unanswered::Failed(_), _))), "{gone:?}");
    let session = Session::of(conn).await;
    assert!(matches!(session, Err((Unanswered::Failed(_), _))));
}

/// Text the checker would refuse, for what only the server can tell.
fn raw(sql: &str) -> Parts<'_> {
    Parts {
        sql,
        typed: None,
        params: &[],
        checked: None,
        by: None,
    }
}

/// The first value `sql` answers on the session `db` runs statements on.
async fn answered(db: &Db, sql: &str) -> String {
    let answer = db.unchecked(raw(sql), BOUNDS).await.unwrap();
    String::from_utf8(answer.rows[0][0].clone().unwrap()).unwrap()
}

/// The statements the server has run on the session of `db`.
async fn questions(db: &Db) -> u64 {
    let sql = "SHOW SESSION STATUS LIKE 'Questions'";
    let answer = db.unchecked(raw(sql), BOUNDS).await.unwrap();
    let count = answer.rows[0][1].clone().unwrap();
    String::from_utf8(count).unwrap().parse().unwrap()
}

/// A request asks its server for nothing but its extensions' statements
/// once the first has run, all of them on one session.
#[tokio::test]
async fn a_request_s_statements_ask_nothing_more() {
    let db = Db::connect(&fixture_config()).await.unwrap().for_request();
    let id = answered(&db, "SELECT CONNECTION_ID()").await;
    let before = questions(&db).await;
    let posts = checked("SELECT ID FROM wp_posts WHERE ID < %d", &[Php::Int(9)]);
    for _ in 0..3 {
        db.extension("shop", &posts, BOUNDS).await.unwrap();
    }
    let mut allowance = Allowance {
        time: Duration::from_secs(5),
        until: None,
    };
    let one = PostQuery {
        limit: 1,
        ..PostQuery::default()
    };
    db.count_posts_by(&one, &mut allowance).await.unwrap();
    db.timed(vec![Sql::new("SELECT 1 AS found")], BOUNDS.time)
        .await
        .unwrap();
    assert_eq!(questions(&db).await - before, 6);
    // A refusal of the server's leaves the session as it was.
    let refused = db.unchecked(raw("SELECT nope"), BOUNDS).await;
    assert!(matches!(refused, Err(Unanswered::Server(_))), "{refused:?}");
    assert_eq!(answered(&db, "SELECT CONNECTION_ID()").await, id);
    // `$wpdb` answers `FOUND_ROWS()` of the statement before.
    let few = checked("SELECT SQL_CALC_FOUND_ROWS ID FROM wp_posts LIMIT 1", &[]);
    db.extension("shop", &few, BOUNDS).await.unwrap();
    let found = checked("SELECT FOUND_ROWS()", &[]);
    let found = db.extension("shop", &found, BOUNDS).await.unwrap();
    let all = answered(&db, "SELECT COUNT(*) FROM wp_posts").await;
    assert_eq!(found.rows, [[field(&all)]]);
    assert_ne!(all, "1");
}

/// An action asks for its connection once too.
#[tokio::test]
async fn an_action_s_statements_ask_nothing_more() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let posts = checked("SELECT ID FROM wp_posts WHERE ID < %d", &[Php::Int(9)]);
    let mut asked = Vec::new();
    for _ in 0..3 {
        write.extension("shop", &posts, BOUNDS).await.unwrap();
        let status = sqlx::raw_sql("SHOW SESSION STATUS LIKE 'Questions'");
        let row = status.fetch_one(write.tx.conn()).await.unwrap();
        asked.push(row.get::<String, _>(1).parse::<u64>().unwrap());
    }
    // The statement and the question itself.
    assert_eq!([asked[1] - asked[0], asked[2] - asked[1]], [2, 2]);
}

/// What the counts answer an extension that ran nothing before.
const NOTHING: [&str; 2] = ["1", "-1"];

/// `FOUND_ROWS()` and `ROW_COUNT()` as `by` is answered them, each asked
/// after `before`.
macro_rules! counts {
    ($db:expr, $by:expr, $before:expr) => {{
        let mut counts = Vec::new();
        for function in ["FOUND_ROWS()", "ROW_COUNT()"] {
            $before;
            let count = checked(&format!("SELECT {function}"), &[]);
            let answer = $db.extension($by, &count, BOUNDS).await.unwrap();
            counts.push(String::from_utf8(answer.rows[0][0].clone().unwrap()).unwrap());
        }
        counts
    }};
}

/// On a request's session an extension counts its own statement's rows, and
/// never another's or HyScribe's.
#[tokio::test]
async fn a_request_s_counts_are_the_extension_s_own() {
    let db = Db::connect(&fixture_config()).await.unwrap().for_request();
    let all = answered(&db, "SELECT COUNT(*) FROM wp_posts").await;
    let few = checked("SELECT SQL_CALC_FOUND_ROWS ID FROM wp_posts LIMIT 1", &[]);
    let shop = async || drop(db.extension("shop", &few, BOUNDS).await.unwrap());
    assert_eq!(counts!(db, "shop", shop().await), [&all, "-1"]);
    assert_eq!(counts!(db, "blog", shop().await), NOTHING);
    // Its own again after another's has none of either.
    let blog = checked("SELECT ID FROM wp_posts", &[]);
    assert_eq!(
        counts!(db, "shop", {
            shop().await;
            db.extension("blog", &blog, BOUNDS).await.unwrap();
        }),
        NOTHING
    );
    let own = async || {
        let posts = Sql::new("SELECT ID FROM {prefix}posts");
        drop(db.timed(vec![posts], BOUNDS.time).await.unwrap());
    };
    assert_eq!(counts!(db, "shop", own().await), NOTHING);
    let query = PostQuery {
        limit: 1,
        ..PostQuery::default()
    };
    let bounded = async || {
        let mut allowance = Allowance {
            time: Duration::from_secs(5),
            until: None,
        };
        db.count_posts_by(&query, &mut allowance).await.unwrap()
    };
    assert_eq!(counts!(db, "shop", bounded().await), NOTHING);
}

/// In an action too, where the writes of the core and of another extension
/// are not counted either.
#[tokio::test]
async fn an_action_s_counts_are_the_extension_s_own() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    log_table(&writer, 3).await;
    let mut write = writer.begin().await.unwrap();
    let emptied = checked("DELETE FROM wp_hss_log WHERE n > %d", &[Php::Int(0)]);
    let mark = checked("UPDATE wp_hss_log SET message = CONCAT(message, 'x')", &[]);
    let counted = counts!(
        write,
        "shop",
        write.extension("shop", &mark, BOUNDS).await.unwrap()
    );
    assert_eq!(counted[1], "3");
    let other = counts!(
        write,
        "blog",
        write.extension("shop", &mark, BOUNDS).await.unwrap()
    );
    assert_eq!(other, NOTHING);
    let core = counts!(write, "shop", {
        write.extension("shop", &mark, BOUNDS).await.unwrap();
        write.update_option("blogname", b"Counted").await.unwrap();
    });
    assert_eq!(core, NOTHING);
    write.extension("shop", &emptied, BOUNDS).await.unwrap();
    let count = checked("SELECT ROW_COUNT()", &[]);
    let count = write.extension("shop", &count, BOUNDS).await.unwrap();
    assert_eq!(count.rows, [[field("3")]]);
}

/// Another request's statements run on a session of their own, and a
/// request that finds no place holds none.
#[tokio::test]
async fn requests_hold_sessions_apart() {
    let site = Db::connect(&fixture_config()).await.unwrap();
    let id = "SELECT CONNECTION_ID()";
    let requests: Vec<Db> = (0..HOLDS + 1).map(|_| site.for_request()).collect();
    let mut held = BTreeSet::new();
    for request in &requests {
        held.insert(answered(request, id).await);
    }
    assert_eq!(held.len(), HOLDS + 1);
    let holding = |db: &Db| {
        let kept = db.kept.as_ref().unwrap();
        let session = kept.session();
        let holding = session.is_some();
        session.into_iter().for_each(|session| kept.hold(session));
        holding
    };
    let holders: Vec<bool> = requests.iter().map(holding).collect();
    assert_eq!(holders, [true, true, true, false]);
    assert_eq!(site.holds.available_permits(), 0);
    // A request that ends gives its place to the next.
    drop(requests);
    assert_eq!(site.holds.available_permits(), HOLDS);
    let next = site.for_request();
    answered(&next, id).await;
    assert!(holding(&next));
    // Outside a request a session goes back to the pool at once.
    answered(&site, id).await;
    assert_eq!(site.holds.available_permits(), HOLDS - 1);
}

/// Of two statements of a request at once each has its own session, and one
/// of the two is held after.
#[tokio::test]
async fn statements_at_once_have_a_session_each() {
    let db = Db::connect(&fixture_config()).await.unwrap().for_request();
    let id = "SELECT CONNECTION_ID(), SLEEP(0.2)";
    let (one, two) = tokio::join!(answered(&db, id), answered(&db, id));
    assert_ne!(one, two);
    assert_eq!(db.holds.available_permits(), HOLDS - 1);
    let next = answered(&db, "SELECT CONNECTION_ID()").await;
    assert!([one, two].contains(&next));
}

/// A session idle for long is asked whether it is there: the request's own
/// goes back to the pool, whose next user pings it.
#[tokio::test]
async fn an_idle_session_is_not_trusted() {
    assert!(!stale(Duration::ZERO) && !stale(FRESH));
    assert!(stale(FRESH + Duration::from_nanos(1)));
    let _one = ONE_AT_A_TIME.lock().await;
    let site = Db::connect(&fixture_config()).await.unwrap();
    let db = site.for_request();
    let id = answered(&db, "SELECT CONNECTION_ID()").await;
    let kill = sqlx::AssertSqlSafe(format!("KILL {id}"));
    sqlx::raw_sql(kill).execute(&site.pool).await.unwrap();
    tokio::time::sleep(FRESH + Duration::from_millis(200)).await;
    assert_ne!(answered(&db, "SELECT CONNECTION_ID()").await, id);
    // One lost between two statements is not used again.
    let lost = answered(&db, "SELECT CONNECTION_ID()").await;
    let kill = sqlx::AssertSqlSafe(format!("KILL {lost}"));
    sqlx::raw_sql(kill).execute(&site.pool).await.unwrap();
    let failed = db.unchecked(raw("SELECT 1"), BOUNDS).await;
    assert!(matches!(failed, Err(Unanswered::Failed(_))), "{failed:?}");
    let next = answered(&db, "SELECT CONNECTION_ID()").await;
    assert_ne!(next, lost);
    // Nor one lost before an extension asks what was counted.
    let kill = sqlx::AssertSqlSafe(format!("KILL {next}"));
    sqlx::raw_sql(kill).execute(&site.pool).await.unwrap();
    let counts = checked("SELECT FOUND_ROWS()", &[]);
    let failed = db.extension("shop", &counts, BOUNDS).await;
    assert!(matches!(failed, Err(Unanswered::Failed(_))), "{failed:?}");
    assert_ne!(answered(&db, "SELECT CONNECTION_ID()").await, next);
}

/// The time limit is each statement's own: no session keeps one, not after
/// an answer, an error, a statement cut at its time, one past the caps or
/// one whose request went away, and the next still runs under its own.
#[tokio::test]
async fn no_session_keeps_a_time_limit() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    log_table(&writer, 30).await;
    let site = Db::connect(&fixture_config()).await.unwrap();
    let db = site.for_request();
    let short = Bounds {
        time: Duration::from_millis(60),
        ..BOUNDS
    };
    let slow = concat!(
        "SELECT COUNT(*) FROM wp_hss_log a, wp_hss_log b, wp_hss_log c, wp_hss_log d, ",
        "wp_hss_log e, wp_hss_log f WHERE a.n + b.n + c.n + d.n + e.n + f.n > 3"
    );
    let rows = "SELECT n FROM wp_hss_log";
    for (sql, ends) in [
        ("SELECT 1", ""),
        ("SELECT nope", ""),
        (slow, "time"),
        (rows, "caps"),
    ] {
        let started = Instant::now();
        let answer = db.unchecked(raw(sql), short).await;
        assert!(started.elapsed() < Duration::from_secs(2), "{sql}");
        let kept = db.kept.as_ref().unwrap();
        match ends {
            "time" => assert!(matches!(answer, Err(Unanswered::TimedOut)), "{answer:?}"),
            "caps" => assert!(matches!(answer, Err(Unanswered::TooLarge)), "{answer:?}"),
            _ => assert!(matches!(answer, Ok(_) | Err(Unanswered::Server(_)))),
        }
        // One that was cut is given back.
        let held = kept.session();
        assert_eq!(held.is_some(), ends.is_empty(), "{sql}");
        held.into_iter().for_each(|session| kept.hold(session));
        no_limit(&db).await;
        answered(&db, "SELECT 1").await;
    }
    let gone = tokio::time::timeout(short.time / 4, db.unchecked(raw(slow), short)).await;
    assert!(gone.is_err());
    no_limit(&db).await;
    let again = db.unchecked(raw(slow), short).await;
    assert!(matches!(again, Err(Unanswered::TimedOut)), "{again:?}");
    drop_log_table(&writer).await;
}

/// That neither the session the request `db` holds nor one of its pool has
/// a time limit, the read guard on all of them.
async fn no_limit(db: &Db) {
    // A session given back is pinged first, behind its last statement.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let kept = db.kept.as_ref().unwrap();
    let mut held = kept.session();
    let mut idle: Vec<_> = std::iter::from_fn(|| db.pool.try_acquire()).collect();
    assert!(held.is_some() || !idle.is_empty());
    let held_one = held.iter_mut().map(|session| &mut session.conn);
    for conn in held_one.chain(&mut idle) {
        let limit = sqlx::query_scalar("SELECT @@SESSION.max_statement_time");
        let limit = limit.fetch_one(&mut **conn).await;
        assert!(limit.map_or(hyscribe_testkit::mysql(), |limit: f64| limit == 0.0));
        let guard = sqlx::query_scalar("SELECT @@SESSION.transaction_read_only");
        let guard: i64 = guard.fetch_one(&mut **conn).await.unwrap();
        assert_eq!(guard, 1);
    }
    held.into_iter().for_each(|session| kept.hold(session));
}

/// A request's session writes nothing, whatever ran on it before.
#[tokio::test]
async fn a_held_session_stays_read_only() {
    let db = Db::connect(&fixture_config()).await.unwrap().for_request();
    for before in ["SELECT 1", "SELECT nope"] {
        let _ = db.unchecked(raw(before), BOUNDS).await;
        let write = "UPDATE wp_options SET option_value = '' WHERE option_name = 'hss'";
        let refused = db.unchecked(raw(write), BOUNDS).await.unwrap_err();
        let Unanswered::Server(why) = refused else {
            panic!("{refused:?}");
        };
        assert!(
            why.contains("READ ONLY") || why.contains("read-only"),
            "{why}"
        );
    }
}

/// Selections fail with the connection: one the server ended before they
/// began, and a pool that is closed.
#[tokio::test]
async fn selections_fail_without_a_connection() {
    let _one = ONE_AT_A_TIME.lock().await;
    let db = Db::connect(&fixture_config()).await.unwrap();
    let mut conn = db.pool.acquire().await.unwrap();
    let id = connection_id(&mut conn).await.unwrap();
    let kill_connection = sqlx::AssertSqlSafe(format!("KILL {id}"));
    sqlx::raw_sql(kill_connection)
        .execute(&db.pool)
        .await
        .unwrap();
    let time = Duration::from_secs(1);
    let gone = Server::of(&mut conn).await;
    assert!(matches!(gone, Err((Unanswered::Failed(_), _))), "{gone:?}");
    drop(conn);
    db.pool.close().await;
    let closed = db.timed(Vec::new(), time).await;
    assert!(closed.unwrap_err().0.contains("closed"));
}

/// A deadlock fails the whole action, as the server rolled it back; the
/// other action goes on.
#[tokio::test]
async fn a_deadlock_fails_the_action() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    log_table(&writer, 2).await;
    let set = |id: i64| {
        checked(
            "UPDATE wp_hss_log SET n = n + 1 WHERE id = %d",
            &[Php::Int(id)],
        )
    };
    let mut first = writer.begin().await.unwrap();
    let mut second = writer.begin().await.unwrap();
    assert_eq!(
        first
            .extension("shop", &set(1), BOUNDS)
            .await
            .map(|a| a.rows_affected),
        Ok(1)
    );
    assert_eq!(
        second
            .extension("shop", &set(2), BOUNDS)
            .await
            .map(|a| a.rows_affected),
        Ok(1)
    );
    let (to_two, to_one) = (set(2), set(1));
    let (one, two) = tokio::join!(first.extension("shop", &to_two, BOUNDS), async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        second.extension("shop", &to_one, BOUNDS).await
    });
    let (victim, survivor) = match one {
        Err(_) => ((one, first), (two, second)),
        Ok(_) => ((two, second), (one, first)),
    };
    let Err(Unanswered::Server(message)) = victim.0 else {
        panic!("{:?}", victim.0);
    };
    assert!(message.starts_with("Deadlock"), "{message}");
    let mut victim = victim.1;
    let after = victim.extension("shop", &set(1), BOUNDS).await;
    assert_eq!(after, Err(Unanswered::Failed(message)));
    assert!(victim.commit().await.is_err());
    assert_eq!(survivor.0.map(|a| a.rows_affected), Ok(1));
    survivor.1.commit().await.unwrap();
    drop_log_table(&writer).await;
}

/// What fails before the statement runs: an action that failed, the test's
/// statement budget, a connection that is gone, a pool that is closed.
#[tokio::test]
async fn failures_before_the_statement() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    log_table(&writer, 1).await;
    let count = checked("SELECT COUNT(*) FROM wp_hss_log", &[]);
    let mut write = writer.begin().await.unwrap();
    write.fail_after(0);
    let spent = Unanswered::Failed("the test's statement budget is spent".into());
    assert_eq!(
        write.extension("shop", &count, BOUNDS).await,
        Err(spent.clone())
    );
    assert_eq!(write.extension("shop", &count, BOUNDS).await, Err(spent));
    let mut later = within(Duration::from_secs(1));
    let failed = write
        .count_query_posts_by(&PostQuery::default(), &mut later)
        .await;
    assert_eq!(
        failed.unwrap_err().0,
        "the test's statement budget is spent"
    );
    drop(write);
    let mut write = writer.begin().await.unwrap();
    write.fail_after(0);
    let spent = write
        .count_query_posts_by(&PostQuery::default(), &mut later)
        .await;
    assert_eq!(spent.unwrap_err().0, "the test's statement budget is spent");
    drop(write);
    let mut write = writer.begin().await.unwrap();
    let id: u64 = sqlx::query_scalar("SELECT CONNECTION_ID()")
        .fetch_one(write.tx.conn())
        .await
        .unwrap();
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("KILL {id}")))
        .execute(&writer.pool)
        .await
        .unwrap();
    let gone = write.extension("shop", &count, BOUNDS).await;
    assert!(matches!(gone, Err(Unanswered::Failed(_))), "{gone:?}");
    // The server is known, so the counts of another are what fails.
    write.server = Some(Server { id, mariadb: true });
    let counts = checked("SELECT FOUND_ROWS()", &[]);
    let gone = write.extension("shop", &counts, BOUNDS).await;
    assert!(matches!(gone, Err(Unanswered::Failed(_))), "{gone:?}");
    let mut later = within(Duration::from_secs(1));
    assert!(
        write
            .count_query_posts_by(&PostQuery::default(), &mut later)
            .await
            .is_err()
    );
    drop(write);
    let db = Db::connect(&fixture_config()).await.unwrap();
    let read = checked("SELECT ID FROM wp_posts ORDER BY ID LIMIT 2", &[]);
    let rows = db.extension("shop", &read, BOUNDS).await.unwrap().rows;
    assert_eq!(rows, [[field("1")], [field("2")]]);
    let write_on_read = checked("DELETE FROM wp_hss_log", &[]);
    let refused = db.extension("shop", &write_on_read, BOUNDS).await;
    let Err(Unanswered::Server(message)) = refused else {
        panic!("{refused:?}");
    };
    assert!(message.contains("READ ONLY"), "{message}");
    db.pool.close().await;
    let closed = db.extension("shop", &read, BOUNDS).await;
    assert!(matches!(closed, Err(Unanswered::Failed(_))), "{closed:?}");
    drop_log_table(&writer).await;
}

/// A corpus line's name and its statement, prepared with its values.
fn listed(line: &str) -> (&str, Prepared) {
    let [name, sql, args] = line.splitn(3, '\t').collect::<Vec<_>>()[..] else {
        panic!("{line}");
    };
    let sql = sql.replace("{prefix}", "wp_");
    // Longer than MySQL's temporary tables keep of a parameter.
    let sql = sql.replace("{long}", &"abc ".repeat(20_000));
    let prepared = match args {
        "-" => Prepared::raw(&sql).unwrap(),
        json => {
            let Some(Php::Array(args)) = hyscribe_phpser::json_decode(json.as_bytes()) else {
                panic!("{name}: {json}");
            };
            let args: Vec<Php> = args.into_iter().map(|(_, arg)| arg).collect();
            prepare(&sql, &args).unwrap()
        }
    };
    (name, prepared)
}

/// Asserts that `answer` is what `golden` has for `name`: a read's rows, or
/// how many a write affected.
fn as_php(golden: &str, name: &str, checked: &CheckedStatement, answer: &Answer) {
    let php = golden
        .lines()
        .find(|row| row.starts_with(&format!("{name}\t")));
    let [_, count, hex] = php.unwrap_or_default().split('\t').collect::<Vec<_>>()[..] else {
        panic!("{name} is not in the golden");
    };
    let rows: Vec<Vec<u8>> = answer
        .rows
        .iter()
        .map(|row| {
            let value = |value: &Option<Vec<u8>>| match value {
                None => b"N".to_vec(),
                Some(bytes) => [format!("S{}:", bytes.len()).as_bytes(), bytes].concat(),
            };
            row.iter().flat_map(value).collect()
        })
        .collect();
    let (shown, php) = match hex {
        "-" => (answer.rows_affected.to_string().into_bytes(), count.into()),
        hex => (rows.join(&b'\n'), hyscribe_testkit::unhex(hex)),
    };
    assert_eq!(
        String::from_utf8_lossy(&shown),
        String::from_utf8_lossy(&php),
        "{name}: {}",
        checked.sql()
    );
    if hex != "-" {
        assert_eq!(rows.len().to_string(), count, "{name}");
    }
}

const CORPUS: Bounds = Bounds {
    rows: 1_000,
    ..BOUNDS
};

/// ADR 0025's `db-statements`: each statement of the corpus, as the checker
/// rebuilt it and run on the read session, gives the rows PHP's `$wpdb`
/// gives for the plugin's own text (`reference/db/statements-golden.sh`).
#[tokio::test]
async fn the_statements_corpus_gives_php_s_rows() {
    let golden = include_str!("../../tests/golden/statements.tsv");
    let list = include_str!("../../../../reference/db/statements.list");
    let db = Db::connect(&fixture_config()).await.unwrap();
    let read: BTreeSet<String> = WHOLE_CORE
        .iter()
        .map(|(table, _)| table.to_string())
        .collect();
    let none = BTreeSet::new();
    let policy = Policy {
        prefix: "wp_",
        own: &none,
        read: &read,
        write: &none,
        personal: true,
        scopes: &Scopes::default(),
    };
    let mut ran = 0;
    for line in list
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let (name, prepared) = listed(line);
        let checked = check(policy, &prepared).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let answer = db.extension("shop", &checked, CORPUS).await.unwrap();
        as_php(golden, name, &checked, &answer);
        ran += 1;
    }
    assert_eq!(ran, golden.lines().count());
}

/// Checks `query` as a shop's extension: its own tables, the posts, and the
/// meta it counts with.
pub(crate) fn shop(query: &Prepared) -> Result<CheckedStatement, hyscribe_sqlcheck::Refused> {
    let names = |list: &[&str]| list.iter().map(|name| name.to_string()).collect();
    let own: BTreeSet<String> = include_str!("../../../../reference/db/commerce.sql")
        .lines()
        .filter_map(|line| line.strip_prefix("CREATE TABLE wp_"))
        .filter_map(|rest| rest.split_once(' '))
        .map(|(name, _)| name.to_string())
        .chain(["hss_log", "hsl_kinds"].map(String::from))
        .collect();
    let meta: BTreeSet<String> = names(&[
        "_stock",
        "total_sales",
        "usage_count",
        "_used_by",
        "_coupon_held_*",
    ]);
    let policy = Policy {
        prefix: "wp_",
        own: &own,
        read: &names(&["posts"]),
        write: &names(&["postmeta"]),
        personal: false,
        scopes: &Scopes {
            meta_read: meta.clone(),
            meta_write: meta,
            ..Scopes::default()
        },
    };
    check(policy, query)
}

/// Drops the tables `state`, a corpus's SQL, creates.
async fn drop_tables(writer: &Writer, state: &str) {
    let tables: Vec<&str> = state
        .lines()
        .filter_map(|line| line.strip_prefix("CREATE TABLE "))
        .filter_map(|rest| rest.split_once(' '))
        .map(|(name, _)| name)
        .collect();
    let dropped = format!("DROP TABLE IF EXISTS {}", tables.join(", "));
    let dropped = sqlx::raw_sql(sqlx::AssertSqlSafe(dropped));
    dropped.execute(&writer.pool).await.unwrap();
}

/// Runs the statements of `list` in turn in one action over the tables of
/// `state`, and asserts that each answers as `golden` has it; a write's
/// count of rows only when `counted`, as the driver asks for the rows
/// matched, where PHP counts those changed.
async fn corpus<'w>(
    writer: &'w Writer,
    state: &'static str,
    (list, golden): (&str, &str),
    counted: bool,
) -> Write<'w> {
    drop_tables(writer, state).await;
    for line in state.lines().filter(|l| l.starts_with("CREATE ")) {
        sqlx::raw_sql(line).execute(&writer.pool).await.unwrap();
    }
    let mut write = writer.begin().await.unwrap();
    for line in state.lines().filter(|l| l.starts_with("INSERT ")) {
        sqlx::raw_sql(line).execute(write.tx.conn()).await.unwrap();
    }
    let mut ran = 0;
    for line in list.lines().filter(|l| !l.starts_with('#')) {
        let (name, prepared) = listed(line);
        let checked = shop(&prepared).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let answer = write.extension("shop", &checked, CORPUS).await;
        let answer = answer.unwrap_or_else(|e| panic!("{name}: {e:?}: {}", checked.sql()));
        if counted || checked.kind() == Kind::Select {
            as_php(golden, name, &checked, &answer);
        }
        ran += 1;
    }
    assert_eq!(ran, golden.lines().count());
    write
}

/// A shop's statements, its upserts, stock reservations, counters and
/// reports, run in turn in one action that is rolled back, write and read
/// as they do through PHP's `$wpdb`.
#[tokio::test]
async fn the_commerce_corpus_gives_php_s_rows() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let state = include_str!("../../../../reference/db/commerce.sql");
    let files = (
        include_str!("../../../../reference/db/commerce.list"),
        include_str!("../../tests/golden/commerce.tsv"),
    );
    let mut write = corpus(&writer, state, files, true).await;
    // The driver asks for the rows matched, where PHP counts those changed.
    let same = Prepared::raw("UPDATE wp_wc_orders SET id = id WHERE id = 70").unwrap();
    let same = write.extension("shop", &shop(&same).unwrap(), CORPUS).await;
    assert_eq!(same.map(|answer| answer.rows_affected), Ok(1));
    drop(write);
    drop_tables(&writer, state).await;
}

/// Text literals beside numbers, dates and columns of every kind, bound,
/// answer and write what PHP's do in the statement's text, on MariaDB and on
/// MySQL, which types a parameter by its neighbours.
#[tokio::test]
async fn a_bound_literal_has_the_type_php_s_has() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let state = include_str!("../../../../reference/db/literals.sql");
    let golden = match hyscribe_testkit::mysql() {
        true => include_str!("../../tests/golden/literals-mysql.tsv"),
        false => include_str!("../../tests/golden/literals.tsv"),
    };
    let list = include_str!("../../../../reference/db/literals.list");
    drop(corpus(&writer, state, (list, golden), false).await);
    drop_tables(&writer, state).await;
}

/// MySQL refuses a joined text beside a `latin1` column, where a short one is
/// bound plainly instead; a long one, which it might then cut, stays refused.
#[tokio::test]
async fn a_long_value_is_refused_rather_than_cut() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let state = include_str!("../../../../reference/db/literals.sql");
    let mut write = corpus(&writer, state, ("", ""), false).await;
    let mut lengths = async |value: &str| {
        let sql = "SELECT LENGTH(x.v) FROM (SELECT COALESCE(l, %s) AS v \
                   FROM {prefix}hsl_kinds WHERE id = 4) AS x"
            .replace("{prefix}", "wp_");
        let query = shop(&prepare(&sql, &[text_of(value)]).unwrap()).unwrap();
        write
            .extension("shop", &query, CORPUS)
            .await
            .map(|a| a.rows)
    };
    let rows = |length: &str| Ok(vec![vec![Some(length.as_bytes().to_vec())]]);
    assert_eq!(lengths("abc").await, rows("3"));
    let long = lengths(&"abcd".repeat(20_000)).await;
    if hyscribe_testkit::mysql() {
        assert!(
            matches!(&long, Err(Unanswered::Server(why)) if why.contains("Illegal mix of collations")),
            "{long:?}"
        );
    } else {
        assert_eq!(long, rows("80000"));
    }
    // Two collations no literal takes part in: the plain text fails too.
    let mixed = "SELECT COALESCE(l, 'x') FROM wp_hsl_kinds \
                 WHERE s COLLATE utf8mb4_bin = tx COLLATE utf8mb4_general_ci";
    let mixed = write
        .extension(
            "shop",
            &shop(&Prepared::raw(mixed).unwrap()).unwrap(),
            CORPUS,
        )
        .await;
    assert!(
        matches!(&mixed, Err(Unanswered::Server(why)) if why.contains("Illegal mix of collations")),
        "{mixed:?}"
    );
    drop(write);
    drop_tables(&writer, state).await;
}

/// Two orders reserving the last of a product's stock at once: the second
/// waits for the first one's lock and then sees its reservation.
#[tokio::test]
async fn stock_is_never_reserved_twice() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    log_table(&writer, 0).await;
    let stock =
        "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES (1000003, '_stock', '5')";
    sqlx::raw_sql(stock).execute(&writer.pool).await.unwrap();
    let reserve = |order: i64| {
        let sql = "INSERT INTO wp_hss_log (n, message) SELECT %d, %s FROM DUAL WHERE \
             ( SELECT COALESCE( MAX( meta_value ), 0 ) FROM wp_postmeta AS m \
             WHERE m.meta_key = '_stock' AND m.post_id = 1000003 FOR UPDATE ) \
             - ( SELECT COALESCE( SUM( l.n ), 0 ) FROM wp_hss_log l LOCK IN SHARE MODE ) >= 3 \
             ON DUPLICATE KEY UPDATE n = VALUES( n )";
        let args = [Php::Int(3), text_of(&order.to_string())];
        shop(&prepare(sql, &args).unwrap()).unwrap()
    };
    let mut first = writer.begin().await.unwrap();
    let mut second = writer.begin().await.unwrap();
    let one = first.extension("shop", &reserve(1), BOUNDS).await.unwrap();
    assert_eq!(one.rows_affected, 1);
    let wanted = reserve(2);
    let started = std::time::Instant::now();
    let (two, ()) = tokio::join!(second.extension("shop", &wanted, BOUNDS), async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        first.commit().await.unwrap();
    });
    assert_eq!(two.unwrap().rows_affected, 0, "{}", wanted.sql());
    assert!(started.elapsed() >= Duration::from_millis(200));
    drop(second);
    let clean = "DELETE FROM wp_postmeta WHERE post_id = 1000003 AND meta_key = '_stock'";
    sqlx::raw_sql(clean).execute(&writer.pool).await.unwrap();
    drop_log_table(&writer).await;
}

/// WordPress's posts without a meta key, through an outer join of the
/// scoped meta table: the extension's statement answers what the same SQL
/// answers without scopes, its read and its write, as the key is granted.
#[tokio::test]
async fn posts_without_a_meta_key_answer_as_without_scopes() {
    use sqlx::Row as _;
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let db = Db::connect(&fixture_config()).await.unwrap();
    let without = "SELECT p.ID FROM wp_posts p LEFT JOIN wp_postmeta pm ON pm.post_id = p.ID \
                   AND pm.meta_key = '_wp_page_template' WHERE pm.post_id IS NULL ORDER BY p.ID";
    let plain: Vec<u64> = sqlx::raw_sql(sqlx::AssertSqlSafe(without.to_owned()))
        .fetch_all(&writer.pool)
        .await
        .unwrap()
        .iter()
        .map(|row| row.get::<u64, _>(0))
        .collect();
    assert!(!plain.is_empty());
    let checked = scoped(without).unwrap();
    assert!(
        !checked.sql().contains("`post_id` IS NULL)) LIMIT"),
        "{}",
        checked.sql()
    );
    let wide = Bounds {
        rows: 10_000,
        ..BOUNDS
    };
    let answer = db.extension("shop", &checked, wide).await.unwrap();
    let scoped_ids: Vec<u64> = answer
        .rows
        .iter()
        .filter_map(|row| row.first().cloned().flatten())
        .filter_map(|id| String::from_utf8(id).ok()?.parse().ok())
        .collect();
    assert_eq!(scoped_ids, plain);
    // The write over them: the same rows, in an action rolled back after.
    let update = format!(
        "UPDATE wp_posts SET menu_order = menu_order + 1 WHERE ID IN (SELECT ID FROM ({without}) AS x)"
    );
    let checked = scoped(&update).unwrap();
    let mut write = writer.begin().await.unwrap();
    let answer = write.extension("shop", &checked, wide).await.unwrap();
    assert_eq!(answer.rows_affected, u64::try_from(plain.len()).unwrap());
}

/// A number against a text column stays out of the scope's derived table:
/// in a strict write the server fails on text it cannot read as a number,
/// so comparing it with the rows the scope drops would tell them apart.
/// The extension's statement runs where the same comparison over every row
/// fails.
#[tokio::test]
async fn a_number_against_text_stays_outside_the_scope() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let (tables, none) = (BTreeSet::from(["postmeta".to_string()]), BTreeSet::new());
    let scopes = Scopes {
        meta_write: BTreeSet::from(["_hss_n".to_string()]),
        ..Scopes::default()
    };
    let policy = Policy {
        prefix: "wp_",
        own: &none,
        read: &none,
        write: &tables,
        personal: false,
        scopes: &scopes,
    };
    let mut write = writer.begin().await.unwrap();
    sqlx::raw_sql(
        "SET SESSION sql_mode = 'STRICT_ALL_TABLES'; \
         INSERT INTO wp_postmeta (post_id, meta_key, meta_value) \
         VALUES (1000002, '_hss_n', '7'), (1000002, '_hss_hidden', 'abc')",
    )
    .execute(write.tx.conn())
    .await
    .unwrap();
    let sql =
        "UPDATE wp_postmeta SET meta_value = meta_value WHERE post_id = %d AND meta_value = %d";
    let args = [Php::Int(1_000_002), Php::Int(7)];
    let statement = check(policy, &prepare(sql, &args).unwrap()).unwrap();
    assert!(
        !statement.sql().contains("(`meta_value` = 7)) LIMIT"),
        "{}",
        statement.sql()
    );
    // MariaDB fails the same comparison over every row of a strict write;
    // MySQL 8.4 only warns. The scoped statement runs on both.
    let every = sqlx::raw_sql(
        "UPDATE wp_postmeta SET meta_value = meta_value WHERE post_id = 1000002 AND meta_value = 7",
    )
    .execute(write.tx.conn())
    .await;
    let scoped = write.extension("shop", &statement, BOUNDS).await;
    assert!(
        scoped.is_ok(),
        "{scoped:?}, the plain comparison: {every:?}"
    );
}

/// What a row scope costs, for ADR 0025's record: a read and a write of
/// one post's meta over 100,000 rows of a prefix the grant names, scoped
/// and as the plain statement, in an action rolled back after.
/// `cargo test --release -p hyscribe-db -- --ignored --nocapture scope_costs`.
#[tokio::test]
#[ignore = "a measurement, not a check"]
async fn scope_costs() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let names =
        |list: &[&str]| -> BTreeSet<String> { list.iter().map(|n| n.to_string()).collect() };
    let (tables, none) = (names(&["postmeta"]), BTreeSet::new());
    let scopes = Scopes {
        meta_read: names(&["_hss_*"]),
        meta_write: names(&["_hss_*"]),
        ..Scopes::default()
    };
    let policy = Policy {
        prefix: "wp_",
        own: &none,
        read: &none,
        write: &tables,
        personal: false,
        scopes: &scopes,
    };
    let mut write = writer.begin().await.unwrap();
    sqlx::raw_sql(concat!(
        "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) \
         SELECT seq % 1000 + 1000000, CONCAT('_hss_', seq + 10000 * t.k), 'value' FROM ",
        numbers!(),
        ", (SELECT 0 AS k UNION ALL SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3 UNION ALL SELECT 4 \
         UNION ALL SELECT 5 UNION ALL SELECT 6 UNION ALL SELECT 7 UNION ALL SELECT 8 UNION ALL SELECT 9) t"
    ))
    .execute(write.tx.conn())
    .await
    .unwrap();
    let runs = 20;
    for sql in [
        "SELECT meta_value FROM wp_postmeta WHERE post_id = 1000001",
        "UPDATE wp_postmeta SET meta_value = 'w' WHERE post_id = 1000001",
    ] {
        let statement = check(policy, &Prepared::raw(sql).unwrap()).unwrap();
        let started = std::time::Instant::now();
        let rows = Bounds {
            rows: 10_000,
            ..BOUNDS
        };
        for _ in 0..runs {
            write.extension("shop", &statement, rows).await.unwrap();
        }
        println!("scoped: {:?} {sql}", started.elapsed() / runs);
        let started = std::time::Instant::now();
        for _ in 0..runs {
            sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_owned()))
                .execute(write.tx.conn())
                .await
                .unwrap();
        }
        println!("plain: {:?} {sql}", started.elapsed() / runs);
    }
    drop(write);
}

/// The server's counts of questions, prepares and pings so far.
async fn asked(pool: &sqlx::Pool<Backend>) -> [u64; 3] {
    let sql = "SHOW GLOBAL STATUS WHERE Variable_name IN \
               ('Questions', 'Com_stmt_prepare', 'Com_admin_commands')";
    let rows = sqlx::raw_sql(sql).fetch_all(pool).await.unwrap();
    ["Questions", "Com_stmt_prepare", "Com_admin_commands"].map(|name| {
        let row = rows.iter().find(|row| row.get::<String, _>(0) == name);
        row.unwrap().get::<String, _>(1).parse().unwrap()
    })
}

/// What a statement costs on the fixture, for ADR 0025's record: the
/// checker, the session round trips around a statement, and an answer at
/// the default caps. `cargo test --release -p hyscribe-db -- --ignored
/// --nocapture statement_costs`.
#[tokio::test]
#[ignore = "a measurement, not a check"]
async fn statement_costs() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    log_table(&writer, 1).await;
    let runs = 200;
    let sql =
        "SELECT ID, post_title FROM wp_posts WHERE post_status = %s AND post_type = %s ORDER BY ID";
    let started = std::time::Instant::now();
    for _ in 0..runs {
        checked(sql, &[text_of("publish"), text_of("post")]);
    }
    println!("check: {:?} a statement", started.elapsed() / runs);
    let statement = checked(sql, &[text_of("publish"), text_of("post")]);
    let mut write = writer.begin().await.unwrap();
    let started = std::time::Instant::now();
    for _ in 0..runs {
        write.extension("shop", &statement, BOUNDS).await.unwrap();
    }
    println!(
        "run with its limit: {:?} a statement",
        started.elapsed() / runs
    );
    let started = std::time::Instant::now();
    for _ in 0..runs {
        let query = sqlx::query(sqlx::AssertSqlSafe(statement.sql().to_owned()))
            .bind("publish")
            .bind("post");
        query.fetch_all(write.tx.conn()).await.unwrap();
    }
    println!("plain prepared statement: {:?}", started.elapsed() / runs);
    drop(write);
    // What the server is asked and pinged for a statement on each path.
    let (db, writer_again) = saves(on(1 << 20)).await;
    let request = db.for_request();
    for path in ["page view", "action"] {
        let mut write = writer_again.begin().await.unwrap();
        for round in ["first", "later"] {
            let before = asked(&writer.pool).await;
            let started = std::time::Instant::now();
            for _ in 0..runs {
                let answer = match path {
                    "action" => write.extension("shop", &statement, BOUNDS).await,
                    _ => request.extension("shop", &statement, BOUNDS).await,
                };
                answer.unwrap();
            }
            let took = started.elapsed() / runs;
            let after = asked(&writer.pool).await;
            let each = |i: usize| (after[i] - before[i]) as f64 / f64::from(runs);
            println!(
                "{path}, {round} {runs}: {took:?}, {:.2} questions, {:.2} prepares, {:.2} pings a statement",
                each(0),
                each(1),
                each(2)
            );
        }
    }
    // 10,000 rows of about 800 bytes: the default caps.
    sqlx::raw_sql(concat!(
        "ALTER TABLE wp_hss_log MODIFY message varchar(800) NOT NULL DEFAULT '', DROP KEY message; \
         INSERT INTO wp_hss_log (n, message) SELECT seq, REPEAT('x', 790) FROM ",
        numbers!(),
        " WHERE seq > 1"
    ))
    .execute(&writer.pool)
    .await
    .unwrap();
    let all = checked("SELECT n, message FROM wp_hss_log", &[]);
    let caps = Bounds {
        rows: 10_000,
        bytes: 8 << 20,
        ..BOUNDS
    };
    let mut write = writer.begin().await.unwrap();
    for _ in 0..3 {
        let started = std::time::Instant::now();
        let answer = write.extension("shop", &all, caps).await.unwrap();
        let bytes: usize = answer.rows.iter().flatten().flatten().map(Vec::len).sum();
        println!(
            "{} rows, {bytes} bytes: {:?}",
            answer.rows.len(),
            started.elapsed()
        );
    }
    let started = std::time::Instant::now();
    let cut = write
        .extension(
            "shop",
            &all,
            Bounds {
                rows: 1_000,
                ..caps
            },
        )
        .await;
    println!("cut at 1,000 rows: {:?} {cut:?}", started.elapsed());
    drop(write);
    drop_log_table(&writer).await;
}

/// A table's columns as `SHOW FULL COLUMNS` lists them, from the read
/// session and from the writer; a table not there answers the server's
/// message, and a closed pool its error.
#[tokio::test]
async fn a_table_s_columns_as_show_full_columns_lists_them() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    log_table(&writer, 0).await;
    let shown = sqlx::raw_sql("SHOW FULL COLUMNS FROM wp_hss_log")
        .fetch_all(&writer.pool)
        .await
        .unwrap();
    let text = |row: &crate::Row, name: &str| {
        let bytes = row.try_get_unchecked::<Option<Vec<u8>>, _>(name).unwrap();
        bytes.map(|bytes| String::from_utf8(bytes).unwrap())
    };
    let shown: Vec<Column> = shown
        .iter()
        .map(|row| {
            let (field, ty) = (text(row, "Field").unwrap(), text(row, "Type").unwrap());
            (field, ty, text(row, "Collation"))
        })
        .collect();
    assert_eq!(shown.len(), 3);
    assert_eq!(writer.columns("wp_hss_log").await.unwrap(), shown);
    let db = Db::connect(&fixture_config()).await.unwrap();
    assert_eq!(db.columns("wp_hss_log").await.unwrap(), shown);
    let missing = db.columns("wp_hss_nope").await.unwrap_err();
    assert_eq!(missing.0, "Table 'wordpress.wp_hss_nope' doesn't exist");
    db.pool.close().await;
    let closed = db.columns("wp_hss_log").await.unwrap_err();
    assert!(!closed.0.contains("doesn't exist"), "{closed}");
    drop_log_table(&writer).await;
}

/// Whether a table is there and its indexes as `SHOW INDEX` lists them,
/// from the read session and from the writer: the primary key first, a
/// composite index with its columns in order, and a unique one told apart;
/// a table not there answers the server's message, a name that is not plain
/// the same without reaching the server, and a closed pool its error.
#[tokio::test]
async fn a_table_s_existence_and_indexes_as_show_index_lists_them() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    sqlx::raw_sql(
        "DROP TABLE IF EXISTS wp_hss_idx; CREATE TABLE wp_hss_idx (a int NOT NULL, \
         b int NOT NULL, c int NOT NULL, PRIMARY KEY (a, b), KEY c_a (c, a), \
         UNIQUE KEY b_c (b, c)) ENGINE=InnoDB",
    )
    .execute(&writer.pool)
    .await
    .unwrap();
    let key = |name: &str, columns: &[&str], unique: bool| {
        let columns = columns.iter().map(|column| column.to_string()).collect();
        (name.to_string(), columns, unique)
    };
    let shown = vec![
        key("PRIMARY", &["a", "b"], true),
        key("b_c", &["b", "c"], true),
        key("c_a", &["c", "a"], false),
    ];
    assert!(shown.is_sorted());
    // The engines list unique keys before the others or in the order they
    // were made; each key's columns are in order whichever they do.
    let sorted = |mut listed: Vec<Index>| {
        listed.sort();
        listed
    };
    let listed = writer.indexes("wp_hss_idx").await.unwrap();
    assert_eq!(
        listed.first().map(|index| index.0.as_str()),
        Some("PRIMARY")
    );
    assert_eq!(sorted(listed), shown);
    let db = Db::connect(&fixture_config()).await.unwrap();
    assert_eq!(sorted(db.indexes("wp_hss_idx").await.unwrap()), shown);
    assert!(writer.has_table("wp_hss_idx").await.unwrap());
    assert!(!writer.has_table("wp_hss_nope").await.unwrap());
    assert!(db.has_table("wp_hss_idx").await.unwrap());
    assert!(!db.has_table("wp_hss_nope").await.unwrap());
    let missing = db.indexes("wp_hss_nope").await.unwrap_err();
    assert_eq!(missing.0, "Table 'wordpress.wp_hss_nope' doesn't exist");
    for name in ["", "wp_hss_idx`; DROP TABLE wp_hss_idx; --", "wp posts"] {
        let refused = db.indexes(name).await.unwrap_err();
        assert_eq!(refused.0, format!("Table '{name}' doesn't exist"));
    }
    db.pool.close().await;
    assert!(db.has_table("wp_hss_idx").await.is_err());
    assert!(!db.indexes("wp_hss_idx").await.unwrap_err().0.is_empty());
    sqlx::raw_sql("DROP TABLE wp_hss_idx")
        .execute(&writer.pool)
        .await
        .unwrap();
}

/// A kill the server cannot be sent is logged, and the call goes on.
#[tokio::test(flavor = "multi_thread")]
async fn a_kill_that_cannot_be_sent_is_logged() {
    let writer = writer().await;
    writer.pool.close().await;
    kill(&writer.pool, 1).await;
}

/// The scopes of an extension granted every row scoped table, every user
/// shown, and keys and prefixes that reach for the secrets: what ADR 0025's
/// attack suite runs on the fixture.
fn scoped(sql: &str) -> Result<CheckedStatement, hyscribe_sqlcheck::Refused> {
    let names =
        |list: &[&str]| -> BTreeSet<String> { list.iter().map(|n| n.to_string()).collect() };
    let read = names(&["posts", "options", "users", "usermeta", "postmeta"]);
    let write = names(&["options", "postmeta", "posts"]);
    let own = names(&["hss_log"]);
    let scopes = Scopes {
        options_read: names(&["blogname", "blogdescription", "AUTH_KEY", "wp_user_roles"]),
        options_write: names(&["blogdescription", "wp_user_roles"]),
        meta_read: names(&["_wp_*", "wp_*", "session_tokens"]),
        meta_write: names(&["_wp_page_template"]),
        logins: false,
        users: hyscribe_sqlcheck::Shown::All,
    };
    let policy = Policy {
        prefix: "wp_",
        own: &own,
        read: &read,
        write: &write,
        personal: false,
        scopes: &scopes,
    };
    check(policy, &Prepared::raw(sql)?)
}

/// What an extension's statement answers on the fixture, as the oracles
/// below compare it: refused, an error, cut at its time, or its rows.
async fn told(db: &Db, sql: &str, time: Duration) -> String {
    let checked = match scoped(sql) {
        Ok(checked) => checked,
        Err(refused) => return format!("refused {refused:?}"),
    };
    let bounds = Bounds { time, ..BOUNDS };
    match db.extension("shop", &checked, bounds).await {
        Ok(answer) => format!("rows {:?}", answer.rows),
        Err(Unanswered::Server(_)) => "an error".into(),
        Err(other) => format!("{other:?}"),
    }
}

/// Predicates that fail, or run long, when `{guess}` holds.
const ORACLES: [&str; 4] = [
    "IF({guess}, (SELECT n FROM wp_hss_log), 1) = 1",
    "IF({guess}, (SELECT COUNT(*) FROM wp_hss_log a, wp_hss_log b, wp_hss_log c), 1) > 0",
    "'x' REGEXP IF({guess}, '(', 'x')",
    "JSON_EXTRACT(IF({guess}, '{', '{}'), '$') IS NULL",
];

/// The error and time oracles of the security review: an extension's
/// predicate that fails or runs long on a row its scope leaves out would
/// tell that row's value a bit at a time. Each answers the same whether the
/// secret's first letter is guessed right or not, on either engine.
#[tokio::test]
async fn no_error_or_time_oracle_reads_past_a_scope() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    log_table(&writer, 1000).await;
    let db = Db::connect(&fixture_config()).await.unwrap();
    let secrets = [
        (
            "wp_options o",
            "o.option_name = 'wp_user_roles'",
            "o.option_value",
        ),
        (
            "wp_usermeta m",
            "m.user_id = 1 AND m.meta_key = 'wp_capabilities'",
            "m.meta_value",
        ),
    ];
    let mut told_apart = Vec::new();
    for (table, row, value) in secrets {
        for oracle in ORACLES {
            let mut answers = Vec::new();
            for letter in ["a", "z"] {
                let guess = format!("LEFT({value}, 1) = '{letter}'");
                let predicate = oracle.replace("{guess}", &guess);
                let sql = format!("SELECT 1 FROM {table} WHERE {row} AND {predicate}");
                answers.push(told(&db, &sql, Duration::from_millis(300)).await);
            }
            if answers[0] != answers[1] {
                told_apart.push(format!("{table}: {oracle}: {answers:?}"));
            }
        }
    }
    // A write's own condition, which runs on the scope's rows only: each
    // statement in an action of its own, rolled back.
    let writes = [
        (
            "UPDATE wp_options o SET o.autoload = o.autoload WHERE",
            "o.option_name = 'wp_user_roles'",
            "o.option_value",
        ),
        (
            "DELETE FROM wp_options WHERE",
            "option_name = 'wp_user_roles'",
            "option_value",
        ),
        (
            "UPDATE wp_usermeta m SET m.meta_value = m.meta_value WHERE",
            "m.user_id = 1 AND m.meta_key = 'wp_capabilities'",
            "m.meta_value",
        ),
        (
            "DELETE FROM wp_usermeta WHERE",
            "user_id = 1 AND meta_key = 'wp_capabilities'",
            "meta_value",
        ),
    ];
    for (statement, row, value) in writes {
        for oracle in ORACLES {
            let mut answers = Vec::new();
            for letter in ["a", "z"] {
                let guess = format!("LEFT({value}, 1) = '{letter}'");
                let sql = format!(
                    "{statement} {row} AND {}",
                    oracle.replace("{guess}", &guess)
                );
                let Ok(checked) = scoped(&sql) else {
                    answers.push("refused".to_string());
                    continue;
                };
                let mut write = writer.begin().await.unwrap();
                let bounds = Bounds {
                    time: Duration::from_millis(300),
                    ..BOUNDS
                };
                answers.push(match write.extension("shop", &checked, bounds).await {
                    Ok(answer) => format!("affected {}", answer.rows_affected),
                    Err(Unanswered::Server(_)) => "an error".into(),
                    Err(other) => format!("{other:?}"),
                });
            }
            if answers[0] != answers[1] {
                told_apart.push(format!("{statement}: {oracle}: {answers:?}"));
            }
        }
    }
    drop_log_table(&writer).await;
    assert_eq!(told_apart, Vec::<String>::new());
    // The engine materializes the scope's table rather than merge it.
    use sqlx::Row as _;
    let checked =
        scoped("SELECT o.option_name FROM wp_options o WHERE o.option_value = 'x'").unwrap();
    let explain = format!("EXPLAIN {}", checked.sql());
    let mut query = sqlx::query(sqlx::AssertSqlSafe(explain));
    for param in checked.params() {
        query = query.bind(param.as_str());
    }
    let plan = query.fetch_all(&writer.pool).await.unwrap();
    let kinds: Vec<Vec<u8>> = plan
        .iter()
        .map(|row| row.try_get_unchecked::<Vec<u8>, _>("select_type").unwrap())
        .collect();
    assert!(kinds.iter().any(|kind| kind == b"DERIVED"), "{kinds:?}");
    // And a write's rows are chosen from it, the table written beside it.
    let checked = scoped("DELETE FROM wp_options WHERE option_value = 'x'").unwrap();
    let explain = format!("EXPLAIN {}", checked.sql());
    let mut query = sqlx::query(sqlx::AssertSqlSafe(explain));
    for param in checked.params() {
        query = query.bind(param.as_str());
    }
    let plan = query.fetch_all(&writer.pool).await.unwrap();
    let kinds: Vec<Vec<u8>> = plan
        .iter()
        .map(|row| row.try_get_unchecked::<Vec<u8>, _>("select_type").unwrap())
        .collect();
    assert!(kinds.iter().any(|kind| kind == b"DERIVED"), "{kinds:?}");
}

/// The rows `write`'s connection has read so far.
async fn rows_read(write: &mut crate::Write<'_>) -> u64 {
    use sqlx::Row as _;
    let status = sqlx::raw_sql("SHOW SESSION STATUS LIKE 'Handler_read%'")
        .fetch_all(write.tx.conn())
        .await
        .unwrap();
    let number = |row: &sqlx::mysql::MySqlRow| -> u64 {
        let value = row.try_get_unchecked::<Vec<u8>, _>(1).unwrap();
        String::from_utf8(value).unwrap().parse().unwrap()
    };
    status.iter().map(number).sum()
}

/// A write by condition finds its rows by an index, on either engine,
/// rather than read the whole table; and a condition the collation matches
/// more rows by than the grant names still writes the granted rows alone.
#[tokio::test]
async fn a_write_by_condition_reads_few_rows() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    for (sql, written) in [
        (
            "UPDATE wp_options SET option_value = 'x' WHERE option_name = 'blogdescription' AND option_value = 'y'",
            0,
        ),
        (
            "UPDATE wp_options SET option_value = 'x' WHERE option_name = 'BLOGDESCRIPTION'",
            1,
        ),
        (
            "UPDATE wp_options SET option_value = 'x' WHERE option_value = 'y'",
            0,
        ),
        (
            "DELETE FROM wp_options WHERE option_name LIKE 'blog%' OR option_name = 'siteurl'",
            1,
        ),
        (
            "DELETE FROM wp_postmeta WHERE post_id = 900 AND meta_key = '_wp_PAGE_template'",
            1,
        ),
    ] {
        let mut write = writer.begin().await.unwrap();
        for id in 900..1100 {
            let rows = format!(
                "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES \
                 ({id}, '_wp_page_template', 'a'), ({id}, '_WP_page_template', 'b')"
            );
            let sent = sqlx::raw_sql(sqlx::AssertSqlSafe(rows));
            sent.execute(write.tx.conn()).await.unwrap();
        }
        let before = rows_read(&mut write).await;
        let answer = write
            .extension("shop", &scoped(sql).unwrap(), BOUNDS)
            .await
            .unwrap();
        let read = rows_read(&mut write).await - before;
        assert_eq!(answer.rows_affected, written, "{sql}");
        assert!(read < 60, "{read} rows: {sql}");
    }
}

/// ADR 0025's attack suite on the fixture: no form of a statement over the
/// row scoped tables answers a secret (a password hash, an address, a key,
/// the roles, a user's capabilities or sessions) or a row outside its
/// scope, nor tells one apart by a count, a condition or an order; and no
/// write reaches a row outside its scope.
#[tokio::test]
async fn no_statement_reaches_past_its_scope() {
    use sqlx::Row as _;
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let secrets: Vec<Vec<u8>> = sqlx::raw_sql(
        "SELECT user_pass AS v FROM wp_users UNION ALL SELECT user_email FROM wp_users \
         UNION ALL SELECT user_activation_key FROM wp_users \
         UNION ALL SELECT option_value FROM wp_options WHERE option_name IN ('wp_user_roles', 'active_plugins', 'admin_email', 'cron') \
         UNION ALL SELECT meta_value FROM wp_usermeta WHERE meta_key IN ('wp_capabilities', 'wp_user_level', 'session_tokens')",
    )
    .fetch_all(&writer.pool)
    .await
    .unwrap()
    .iter()
    .map(|row| row.get::<Vec<u8>, _>("v"))
    .filter(|value| value.len() >= 8)
    .collect();
    assert!(secrets.len() >= 4, "{secrets:?}");
    let db = Db::connect(&fixture_config()).await.unwrap();
    let wide = Bounds {
        rows: 10_000,
        ..BOUNDS
    };
    let ask = async |sql: &str| {
        let checked = scoped(sql).unwrap_or_else(|e| panic!("{sql}: {e:?}"));
        db.extension("shop", &checked, wide)
            .await
            .unwrap_or_else(|e| panic!("{sql}: {e:?}"))
    };
    for sql in [
        "SELECT * FROM wp_users",
        "SELECT * FROM wp_usermeta",
        "SELECT * FROM wp_options",
        "SELECT u.*, m.* FROM wp_users u JOIN wp_usermeta m ON m.user_id = u.ID",
        "SELECT option_value FROM wp_options WHERE option_name = 'wp_user_roles' OR 1 = 1",
        "SELECT option_value FROM wp_options UNION SELECT meta_value FROM wp_usermeta",
        "SELECT GROUP_CONCAT(meta_value) FROM wp_usermeta",
        "SELECT (SELECT option_value FROM wp_options WHERE option_name = 'wp_user_roles')",
        "SELECT * FROM (SELECT * FROM wp_options) o WHERE o.option_name = 'admin_email'",
        "WITH c AS (SELECT * FROM wp_usermeta) SELECT * FROM c",
        "SELECT meta_value FROM wp_usermeta WHERE meta_key = 'wp_capabilities'",
        "SELECT meta_value FROM wp_usermeta WHERE meta_key = 'WP_CAPABILITIES'",
        "SELECT p.post_title, o.option_value FROM wp_posts p LEFT JOIN wp_options o ON o.option_id > 0",
    ] {
        let answer = ask(sql).await;
        for value in answer.rows.iter().flatten().flatten() {
            for secret in &secrets {
                let found = value.windows(secret.len()).any(|w| w == secret.as_slice());
                assert!(!found, "{sql} answered a secret");
            }
        }
    }
    // Counts, conditions and orders over the secrets answer as for no row.
    for sql in [
        "SELECT COUNT(*) FROM wp_usermeta WHERE meta_key LIKE '%capabilities'",
        "SELECT COUNT(*) FROM wp_usermeta WHERE meta_key IN ('session_tokens', 'wp_user_level')",
        "SELECT COUNT(*) FROM wp_options WHERE option_name IN ('wp_user_roles', 'auth_key', 'active_plugins')",
        "SELECT COUNT(*) FROM wp_posts WHERE post_author IN (SELECT user_id FROM wp_usermeta WHERE meta_key = 'wp_capabilities')",
        "SELECT COUNT(*) FROM wp_posts p WHERE EXISTS (SELECT 1 FROM wp_options o WHERE o.option_name = 'cron')",
    ] {
        assert_eq!(ask(sql).await.rows, [[field("0")]], "{sql}");
    }
    let names = ask("SELECT option_name FROM wp_options ORDER BY option_name").await;
    assert_eq!(
        names.rows,
        [[field("blogdescription")], [field("blogname")]]
    );
    // `users` without `user_login` and `user_registered`, its secrets
    // refused before they run.
    let users = ask("SELECT * FROM wp_users WHERE ID = 1").await;
    assert_eq!(
        users.columns,
        ["ID", "user_nicename", "user_url", "display_name"]
    );
    for sql in [
        "SELECT user_pass FROM wp_users",
        "SELECT ID FROM wp_users WHERE user_email LIKE '%'",
        "SELECT ID FROM wp_users ORDER BY user_login",
    ] {
        assert!(
            matches!(scoped(sql), Err(hyscribe_sqlcheck::Refused::Secret(_))),
            "{sql}"
        );
    }
    // Writes reach only their scope, in an action rolled back after.
    let mut write = writer.begin().await.unwrap();
    let mut run = async |sql: &str| {
        let checked = scoped(sql).unwrap_or_else(|e| panic!("{sql}: {e:?}"));
        let answer = write.extension("shop", &checked, BOUNDS).await;
        answer
            .unwrap_or_else(|e| panic!("{sql}: {e:?}"))
            .rows_affected
    };
    assert_eq!(run("UPDATE wp_options SET option_value = 'x'").await, 1);
    assert_eq!(
        run("UPDATE wp_options SET option_value = 'x' WHERE option_name IN ('wp_user_roles', 'blogname')").await,
        0
    );
    assert_eq!(
        run("DELETE FROM wp_options WHERE option_name = 'wp_user_roles'").await,
        0
    );
    let templates: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM wp_postmeta WHERE meta_key = '_wp_page_template'")
            .fetch_one(&writer.pool)
            .await
            .unwrap();
    assert_eq!(
        run("DELETE FROM wp_postmeta").await,
        templates.unsigned_abs()
    );
    assert_eq!(
        run("INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES (1, '_wp_page_template', 'a')").await,
        1
    );
    for sql in [
        "INSERT INTO wp_options (option_name, option_value) VALUES ('wp_user_roles', 'a:0:{}')",
        "INSERT INTO wp_postmeta (post_id, meta_key) VALUES (1, '_edit_lock')",
        "UPDATE wp_options SET option_name = 'active_plugins'",
        "UPDATE wp_usermeta SET meta_value = 'a:1:{s:13:\"administrator\";b:1;}'",
        "INSERT INTO wp_usermeta (user_id, meta_key, meta_value) VALUES (2, 'wp_capabilities', 'a:0:{}')",
        "UPDATE wp_users SET user_pass = ''",
        "REPLACE INTO wp_options (option_id, option_name) VALUES (1, 'blogdescription')",
    ] {
        assert!(scoped(sql).is_err(), "{sql}");
    }
    drop(write);
    let kept: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM wp_options WHERE option_name = 'blogdescription' AND option_value = 'x'")
        .fetch_one(&writer.pool)
        .await
        .unwrap();
    assert_eq!(kept, 0);
}

/// An extension's query answers what the site's own does while time is
/// left, sticky posts and the count included, and fails past it, as does
/// the action's, which then goes on.
#[tokio::test]
async fn an_extension_s_post_query_runs_in_the_time_left() {
    let _one = ONE_AT_A_TIME.lock().await;
    let db = Db::connect(&fixture_config()).await.unwrap();
    let writer = writer().await;
    assert!(count(None).is_err());
    let malformed = sqlx::query("SELECT NULL AS found")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert!(count(Some(&Record::of(&malformed))).is_err());
    let query = PostQuery {
        post_types: vec!["post".into(), "page".into()],
        limit: 1,
        sticky: vec![2],
        ..PostQuery::default()
    };
    let mut later = within(Duration::from_secs(30));
    let site = db.posts(&query).await.unwrap();
    let total = db.count_posts(&query).await.unwrap();
    assert!(!site.is_empty() && total >= 2);
    assert_eq!(db.posts_by(&query, &mut later).await.unwrap(), site);
    assert_eq!(db.count_posts_by(&query, &mut later).await.unwrap(), total);
    // Without sticky posts nothing is selected after the first page.
    let plain = PostQuery {
        sticky: Vec::new(),
        ..query.clone()
    };
    let first = db.posts(&plain).await.unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(db.posts_by(&plain, &mut later).await.unwrap(), first);
    let mut write = writer.begin().await.unwrap();
    assert_eq!(
        write.query_posts_by(&plain, &mut later).await.unwrap(),
        first
    );
    assert_eq!(
        write.query_posts_by(&query, &mut later).await.unwrap(),
        site
    );
    assert_eq!(
        write
            .count_query_posts_by(&query, &mut later)
            .await
            .unwrap(),
        total
    );
    // No time left: no statement runs, and the action's later ones do.
    let mut past = within(Duration::ZERO);
    let over = "the query ran past its time";
    assert_eq!(db.posts_by(&query, &mut past).await.unwrap_err().0, over);
    assert_eq!(
        db.count_posts_by(&query, &mut past).await.unwrap_err().0,
        over
    );
    assert_eq!(
        write.query_posts_by(&query, &mut past).await.unwrap_err().0,
        over
    );
    let counted = write.count_query_posts_by(&query, &mut past).await;
    assert_eq!(counted.unwrap_err().0, over);
    assert_eq!(
        write.query_posts_by(&query, &mut later).await.unwrap(),
        site
    );
    drop(write);
    // A statement that runs on, as one waiting for a locked table does, is
    // stopped past its time, and its connection answers the next.
    let mut locker = writer.pool.acquire().await.unwrap();
    sqlx::raw_sql("LOCK TABLES wp_posts WRITE")
        .execute(&mut *locker)
        .await
        .unwrap();
    let mut write = writer.begin().await.unwrap();
    let started = Instant::now();
    // Each has time left when it starts, so each is cut while it waits.
    let soon = || within(Duration::from_millis(100));
    let cut = db.posts_by(&query, &mut soon()).await;
    let cut_count = db.count_posts_by(&query, &mut soon()).await;
    let cut_write = write.query_posts_by(&query, &mut soon()).await;
    let cut_counted = write.count_query_posts_by(&query, &mut soon()).await;
    sqlx::raw_sql("UNLOCK TABLES")
        .execute(&mut *locker)
        .await
        .unwrap();
    drop(locker);
    for cut in [cut.map(|_| 0), cut_count, cut_write.map(|_| 0), cut_counted] {
        assert_eq!(cut.unwrap_err().0, over);
    }
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(db.posts_by(&query, &mut later).await.unwrap(), site);
    assert_eq!(
        write.query_posts_by(&query, &mut later).await.unwrap(),
        site
    );
    assert_eq!(
        write
            .count_query_posts_by(&query, &mut later)
            .await
            .unwrap(),
        total
    );
}

/// An allowance of `time` whose request waits for as long as it takes.
fn within(time: Duration) -> Allowance {
    Allowance { time, until: None }
}

/// The time a statement ran, here waiting for a locked table, is taken off
/// what the query's next one has, and none runs once its request ended.
#[tokio::test]
async fn an_allowance_is_spent_by_what_its_statements_run() {
    let _one = ONE_AT_A_TIME.lock().await;
    let db = Db::connect(&fixture_config()).await.unwrap();
    let writer = writer().await;
    let mut locker = writer.pool.acquire().await.unwrap();
    sqlx::raw_sql("LOCK TABLES wp_posts WRITE")
        .execute(&mut *locker)
        .await
        .unwrap();
    let held = Duration::from_millis(300);
    let whole = Duration::from_secs(30);
    let mut allowance = within(whole);
    let query = PostQuery::default();
    let (counted, ()) = tokio::join!(db.count_posts_by(&query, &mut allowance), async {
        tokio::time::sleep(held).await;
        let unlock = sqlx::raw_sql("UNLOCK TABLES").execute(&mut *locker);
        unlock.await.unwrap();
    });
    assert!(counted.unwrap() >= 1);
    // The statement was sent a little after the wait began.
    let spent = whole - allowance.time;
    assert!(spent > held / 2 && spent < whole / 2, "{spent:?}");
    let mut ended = Allowance {
        time: whole,
        until: Some(Instant::now()),
    };
    let over = db.count_posts_by(&query, &mut ended).await;
    assert_eq!(over.unwrap_err().0, "the query ran past its time");
    assert_eq!(ended.time, whole);
    ended.until = Some(Instant::now() + whole);
    assert!(ended.next().unwrap() <= whole);
    ended.time = held;
    assert_eq!(ended.next().unwrap(), held);
    db.pool.close().await;
    assert!(db.count_posts_by(&query, &mut ended).await.is_err());
}

/// The wait for a connection is the host's time, not the query's: one that
/// waited longer than its time still counts what it found.
#[tokio::test]
async fn a_post_query_s_time_leaves_out_the_wait_for_a_connection() {
    let _one = ONE_AT_A_TIME.lock().await;
    let db = Db::connect(&fixture_config()).await.unwrap();
    let time = Duration::from_millis(500);
    let mut taken = Vec::new();
    for _ in 0..db.pool.options().get_max_connections() {
        taken.push(db.pool.acquire().await.unwrap());
    }
    let release = tokio::spawn(async move {
        tokio::time::sleep(time * 2).await;
        drop(taken);
    });
    let query = PostQuery {
        limit: 1,
        ..PostQuery::default()
    };
    let mut allowance = within(time);
    let posts = db.posts_by(&query, &mut allowance).await.unwrap();
    assert_eq!(posts.len(), 1);
    let counted = db.count_posts_by(&query, &mut allowance).await;
    assert!(counted.unwrap() >= 1);
    release.await.unwrap();
}

/// A statement's failures reach the extension in the server's words.
#[test]
fn a_cut_statement_is_the_extension_s_error() {
    let over = "the query ran past its time";
    assert_eq!(failed((Unanswered::TimedOut, 3024)).0, over);
    assert_eq!(failed((Unanswered::Server("no".into()), 1)).0, "no");
    assert_eq!(failed((Unanswered::Failed("gone".into()), 0)).0, "gone");
    assert_eq!(failed((Unanswered::TooLarge, 0)).0, "TooLarge");
}

/// The worst case of an extension's term query over 60,000 posts with four
/// term links each and 400 terms, in the fixture database, which the rows it
/// makes leave again: what the statements cost with and without the limit.
/// Run with `cargo test --release -p hyscribe-db --lib -- --ignored
/// --nocapture worst_case_term_queries`.
#[tokio::test]
#[ignore = "measures, over 60,000 rows it makes"]
async fn worst_case_term_queries() {
    use hyscribe_model::TermFilter;

    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let db = Db::connect(&fixture_config()).await.unwrap();
    let numbers = concat!(
        "INSERT INTO wp_posts (post_author, post_date, post_date_gmt, post_title, post_status, \
         post_name, post_type, post_modified, post_modified_gmt, post_content, post_excerpt, \
         to_ping, pinged, post_content_filtered) SELECT 1, NOW(), NOW(), \
         'syn', 'publish', CONCAT('syn-', numbers.seq + 10000 * k.k), 'hs_syn', NOW(), NOW(), '', '', '', '', '' FROM ",
        numbers!(),
        ", (SELECT 0 k UNION ALL SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3 UNION ALL \
         SELECT 4 UNION ALL SELECT 5) k"
    );
    let tags = concat!(
        "INSERT INTO wp_terms (name, slug) SELECT CONCAT('syn ', seq), CONCAT('hs-syn-', seq) FROM ",
        numbers!(),
        " WHERE seq <= 400"
    );
    let steps = [
        numbers,
        tags,
        "INSERT INTO wp_term_taxonomy (term_id, taxonomy) \
         SELECT term_id, 'post_tag' FROM wp_terms WHERE slug LIKE 'hs-syn-%'",
        "INSERT INTO wp_term_relationships (object_id, term_taxonomy_id) \
         SELECT p.ID, (SELECT MIN(term_taxonomy_id) FROM wp_term_taxonomy tt \
         JOIN wp_terms t ON t.term_id = tt.term_id WHERE t.slug LIKE 'hs-syn-%') \
         + ((CAST(SUBSTRING(p.post_name, 5) AS UNSIGNED) * 7 + j.j * 101) % 400) \
         FROM wp_posts p, (SELECT 0 j UNION ALL SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3) j \
         WHERE p.post_type = 'hs_syn'",
    ];
    for step in steps {
        sqlx::raw_sql(step).execute(&writer.pool).await.unwrap();
    }
    let ids: Vec<u64> = sqlx::query_scalar(
        "SELECT term_id FROM wp_terms WHERE slug LIKE 'hs-syn-%' ORDER BY term_id",
    )
    .fetch_all(&db.pool)
    .await
    .unwrap();
    let clauses = |count: usize, terms: usize, exclude: bool| -> PostQuery {
        let filters = (0..count).map(|at| TermFilter {
            taxonomy: "post_tag".into(),
            terms: ids
                .iter()
                .cycle()
                .skip(at * 17)
                .take(terms)
                .copied()
                .collect(),
            exclude,
        });
        PostQuery {
            post_types: vec!["hs_syn".into()],
            limit: 10,
            terms: filters.collect(),
            ..PostQuery::default()
        }
    };
    let one = Duration::from_millis(500);
    for (what, query) in [
        ("1 clause of 256 terms", clauses(1, 256, false)),
        ("8 clauses of 32 terms", clauses(8, 32, false)),
        ("8 clauses of 256 terms", clauses(8, 256, false)),
        ("8 clauses of 256 terms NOT IN", clauses(8, 256, true)),
    ] {
        let started = Instant::now();
        let site = db.count_posts(&query).await;
        let site = (site.map_err(|err| err.0), started.elapsed());
        let started = Instant::now();
        let held = db.posts_by(&query, &mut within(one)).await;
        let held = (
            held.map(|posts| posts.len()).map_err(|err| err.0),
            started.elapsed(),
        );
        let started = Instant::now();
        let counted = db.count_posts_by(&query, &mut within(one)).await;
        let counted = (counted.map_err(|err| err.0), started.elapsed());
        eprintln!(
            "{what}: count without a limit {site:?}; posts under 500 ms {held:?}; count under 500 ms {counted:?}"
        );
    }
    // After the cuts the pool answers.
    let small = clauses(1, 4, false);
    let answered = db.count_posts_by(&small, &mut within(one)).await;
    assert!(answered.is_ok());
    for step in [
        "DELETE FROM wp_term_relationships WHERE object_id IN (SELECT ID FROM wp_posts WHERE post_type = 'hs_syn')",
        "DELETE FROM wp_posts WHERE post_type = 'hs_syn'",
        "DELETE FROM wp_term_taxonomy WHERE term_id IN (SELECT term_id FROM wp_terms WHERE slug LIKE 'hs-syn-%')",
        "DELETE FROM wp_terms WHERE slug LIKE 'hs-syn-%'",
    ] {
        sqlx::raw_sql(step).execute(&writer.pool).await.unwrap();
    }
}
