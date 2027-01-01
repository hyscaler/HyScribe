// SPDX-License-Identifier: AGPL-3.0-or-later

//! The SQL that cannot be written portably (ADR 0014): every query is
//! standard SQL but for the pieces a [`Dialect`] writes. MySQL and MariaDB
//! are the only engine, and their answers are the contract.

use std::future::Future;
use std::time::Duration;

use hyscribe_config::{Database, SslMode};
use sqlx::mysql::{MySqlConnectOptions, MySqlPoolOptions, MySqlSslMode};
use sqlx::{Connection as _, Executor};

use crate::{Bind, Sql, list};

/// A part of a date [`Dialect::date_part`] extracts.
#[derive(Clone, Copy)]
pub(crate) enum DatePart {
    Year,
    Month,
    Day,
    Hour,
    Minute,
    Second,
    DayOfYear,
    /// 1 for Sunday.
    DayOfWeek,
    /// 1 for Monday.
    Weekday,
    /// `_wp_mysql_week()`, weeks starting on this day.
    Week(i64),
}

/// An engine's SQL for what standard SQL lacks or answers differently.
/// It writes fixed fragments and binds values, never request text.
pub(crate) trait Dialect {
    /// The engine's `sqlx` driver, which gives the row and pool types.
    type Backend: sqlx::Database;

    /// A pool for `config`: read only, as the read user when there is one,
    /// or writable, as the main user in WordPress's SQL modes.
    fn connect(
        config: &Database,
        access: Access,
    ) -> impl Future<Output = Result<sqlx::Pool<Self::Backend>, sqlx::Error>> + Send;

    /// The same pool, which connects only once a statement needs it.
    fn connect_lazy(config: &Database, access: Access) -> sqlx::Pool<Self::Backend>;

    /// The ID an `INSERT` gave its row.
    fn inserted_id(result: &<Self::Backend as sqlx::Database>::QueryResult) -> u64;

    /// The names and engines of the tables of `tables` whose engine cannot
    /// roll back.
    fn rollback_less(sql: &mut Sql, tables: impl Iterator<Item = Bind>);

    /// The privileges of the connected user, as `privilege`, with each role
    /// it may take as `role <name>`.
    fn privileges(sql: &mut Sql);

    /// Ends an `INSERT`: a row whose key exists already takes `columns` from
    /// the row inserted instead.
    fn insert_or_update(sql: &mut Sql, columns: &[&'static str]);

    /// An `ORDER BY` term in a random order.
    fn random(sql: &mut Sql);

    /// An `ORDER BY` term in the random order `seed` repeats.
    fn seeded_random(sql: &mut Sql, seed: u64);

    /// An `ORDER BY` term: `column`'s position in `values`, 0 for none.
    fn list_order(sql: &mut Sql, column: &'static str, values: impl Iterator<Item = Bind>);

    /// The `part` of the date `date`.
    fn date_part(sql: &mut Sql, part: DatePart, date: &'static str);

    /// `_wp_mysql_week( date )`: the week of `date`, weeks starting on
    /// `start_of_week`.
    fn week(sql: &mut Sql, date: &'static str, start_of_week: i64);

    /// The condition that `date` written with a format compares by `operator`
    /// to the number of a time, as `WP_Date_Query` compares a time.
    fn formatted_time(
        sql: &mut Sql,
        date: &'static str,
        operator: &'static str,
        numbers: (String, String),
    );

    /// The date `date` as text, `YYYY-MM-DD hh:mm:ss`.
    fn date_text(sql: &mut Sql, date: &'static str);

    /// The integer `value` writes, as a signed 64 bit integer.
    fn integer(sql: &mut Sql, value: impl FnOnce(&mut Sql));

    /// The condition that `column` matches the regular expression `pattern`.
    fn matching(sql: &mut Sql, column: &'static str, pattern: String);

    /// The condition that `column` does not match the regular expression
    /// `pattern`.
    fn not_matching(sql: &mut Sql, column: &'static str, pattern: String);
}

/// What a pool may do.
#[derive(Clone, Copy)]
pub(crate) enum Access {
    Read,
    /// The read session of requests: every statement is stopped by the
    /// server at `time`, and the pool holds at most `connections`.
    Timed {
        time: Duration,
        connections: u32,
    },
    /// The read session of reads that rightly outlast a request (an
    /// export's file), without a time limit, at most two connections.
    Long,
    Write,
    /// One writable connection that gives up on a lock another holds after
    /// ten seconds, for creating a site's tables (ADR 0021).
    Install,
    /// An extension's own account (ADR 0025): a writer's session, at most
    /// two connections, each closed after a minute idle.
    Account,
    /// The one connection that sends an extension account's `KILL QUERY`,
    /// so a full [`Access::Account`] pool cannot keep the watchdog waiting.
    Watchdog,
}

/// `wpdb::set_sql_mode()`'s statement, as a literal, so another can follow
/// it; `NO_BACKSLASH_ESCAPES` goes too, so `\` stays `LIKE`'s escape
/// character for extensions' statements (ADR 0025).
macro_rules! sql_mode {
    () => {
        "SET SESSION sql_mode = TRIM(BOTH ',' FROM \
         REGEXP_REPLACE(CONCAT(',', @@SESSION.sql_mode, ','), \
         ',(NO_ZERO_DATE|ONLY_FULL_GROUP_BY|STRICT_TRANS_TABLES|STRICT_ALL_TABLES|TRADITIONAL|ANSI|NO_BACKSLASH_ESCAPES)(?=,)', ''))"
    };
}

/// `wpdb::set_sql_mode()`: the session's SQL modes without those WordPress
/// does not work under, so values are written as PHP writes them.
pub(crate) const WORDPRESS_SQL_MODE: &str = sql_mode!();

/// The statements a connection may prepare in one use. Past them each new one
/// closes an old one, a packet without an answer that the next one waits
/// 40 ms behind over TCP, where the driver leaves Nagle's algorithm on.
const CACHED_STATEMENTS: usize = 1024;

/// The most statements a connection keeps prepared back in its pool, where
/// closing them delays no one.
const IDLE_STATEMENTS: usize = 256;

/// The read session: read only, in WordPress's SQL modes, as PHP reads.
const READ_SESSION: &str = concat!("SET SESSION TRANSACTION READ ONLY; ", sql_mode!());

/// The session of [`Access::Install`]: WordPress's SQL modes and a lock wait
/// limit, so a table another connection holds fails a drop instead of
/// waiting on.
const INSTALL_SESSION: &str = concat!(sql_mode!(), "; SET SESSION lock_wait_timeout = 10");

/// The connection a caller hands the writer to nest an action in its own
/// transaction (the write oracle).
pub type Connection = sqlx::MySqlConnection;

/// Has the server stop every statement of the session at `time`: MariaDB's
/// `max_statement_time`, in seconds, or MySQL's `max_execution_time`, in
/// milliseconds, which covers `SELECT`. Each engine refuses the other's
/// variable, so both are set and one taking is enough.
pub(crate) async fn statement_time(
    conn: &mut Connection,
    time: Duration,
) -> Result<(), sqlx::Error> {
    let mariadb = sqlx::query("SET SESSION max_statement_time = ?").bind(time.as_secs_f64());
    let mariadb = mariadb.execute(&mut *conn).await;
    // 0 lifts MySQL's limit, so a limit is at least a millisecond.
    let millis = u64::try_from(time.as_millis()).unwrap_or(u64::MAX).max(1);
    let mysql = sqlx::query("SET SESSION max_execution_time = ?").bind(millis);
    let mysql = mysql.execute(conn).await;
    mariadb.or(mysql).map(drop)
}

/// Turns MariaDB's snapshot isolation off for a writer's session where the
/// server has it, so an action writes over a row another client committed
/// since the action's first read, as PHP's statements do, instead of failing
/// with error 1020 (ADR 0012 amendment: the last save wins); then
/// [`read_committed`].
pub(crate) async fn last_save_wins(conn: &mut Connection) -> Result<(), sqlx::Error> {
    let show = "SHOW SESSION VARIABLES LIKE 'innodb_snapshot_isolation'";
    let snapshot = match conn.fetch_optional(show).await {
        Ok(Some(_)) => conn
            .execute("SET SESSION innodb_snapshot_isolation = OFF")
            .await
            .map(|_| ()),
        // MySQL and MariaDB before 10.6.18 have no such check.
        found => found.map(|_| ()),
    };
    match snapshot {
        Ok(()) => read_committed(conn).await,
        failed => failed,
    }
}

/// Each statement of an action reads what is committed when it runs, as
/// PHP's statements do, so a table an extension's `dbDelta()` made on its
/// own connection during the action can be read in it (ADR 0025). Not where
/// the server logs statements as written, which InnoDB refuses below
/// repeatable read.
pub(crate) async fn read_committed(conn: &mut Connection) -> Result<(), sqlx::Error> {
    let logged = "SELECT @@log_bin = 0 OR @@binlog_format <> 'STATEMENT'";
    let allowed = sqlx::query(logged).fetch_one(&mut *conn).await;
    match allowed.and_then(|row| crate::integer::<i64>(&crate::record::Record::of(&row), 0)) {
        Ok(1) => conn
            .execute("SET SESSION TRANSACTION ISOLATION LEVEL READ COMMITTED")
            .await
            .map(drop),
        other => other.map(drop),
    }
}

/// MySQL and MariaDB.
pub(crate) struct MySql;

/// The pool and connection settings of `access` to `config`.
fn settings(config: &Database, access: Access) -> (MySqlPoolOptions, MySqlConnectOptions) {
    let (user, password) = match (access, &config.read_user) {
        (Access::Read | Access::Timed { .. } | Access::Long, Some(user)) => {
            (user, &config.read_password)
        }
        _ => (&config.user, &config.password),
    };
    let options = MySqlConnectOptions::new();
    let options = match &config.socket {
        Some(socket) => options.socket(socket),
        None => options.host(&config.host).port(config.port),
    };
    let options = options
        .database(&config.name)
        .username(user)
        .password(password.expose())
        .statement_cache_capacity(CACHED_STATEMENTS)
        .charset(&config.charset)
        .ssl_mode(match config.ssl_mode {
            SslMode::Preferred => MySqlSslMode::Preferred,
            SslMode::Required => MySqlSslMode::Required,
            SslMode::VerifyCa => MySqlSslMode::VerifyCa,
            SslMode::VerifyIdentity => MySqlSslMode::VerifyIdentity,
        });
    let options = match &config.ssl_ca {
        Some(ca) => options.ssl_ca(ca),
        None => options,
    };
    let pool = MySqlPoolOptions::new()
        .max_connections(match access {
            Access::Install => 1,
            Access::Account | Access::Long => 2,
            Access::Watchdog => 1,
            Access::Timed { connections, .. } => connections,
            Access::Read | Access::Write => 8,
        })
        // Ten minutes, `sqlx`'s default, but for an account's pool.
        .idle_timeout(Duration::from_secs(match access {
            Access::Account | Access::Watchdog => 60,
            _ => 600,
        }))
        // Report an unreachable database soon instead of retrying for 30s.
        .acquire_timeout(Duration::from_secs(5))
        .after_connect(move |conn, _| {
            Box::pin(async move {
                // `raw_sql()`, which takes the install session's two statements.
                let set = conn.execute(sqlx::raw_sql(match access {
                    Access::Read | Access::Timed { .. } | Access::Long => READ_SESSION,
                    Access::Write | Access::Account | Access::Watchdog => WORDPRESS_SQL_MODE,
                    Access::Install => INSTALL_SESSION,
                }));
                let set = set.await;
                match (set, access) {
                    (Ok(_), Access::Write | Access::Account) => last_save_wins(conn).await,
                    (Ok(_), Access::Timed { time, .. }) => statement_time(conn, time).await,
                    (set, _) => set.map(|_| ()),
                }
            })
        })
        .after_release(|conn, _| {
            Box::pin(async move {
                // The pool pings it next, which waits the delay out.
                if conn.cached_statements_size() > IDLE_STATEMENTS {
                    return conn.clear_cached_statements().await.map(|()| true);
                }
                Ok(true)
            })
        });
    (pool, options)
}

impl Dialect for MySql {
    type Backend = sqlx::MySql;

    async fn connect(config: &Database, access: Access) -> Result<sqlx::MySqlPool, sqlx::Error> {
        let (pool, options) = settings(config, access);
        pool.connect_with(options).await
    }

    fn connect_lazy(config: &Database, access: Access) -> sqlx::MySqlPool {
        let (pool, options) = settings(config, access);
        pool.connect_lazy_with(options)
    }

    fn inserted_id(result: &sqlx::mysql::MySqlQueryResult) -> u64 {
        result.last_insert_id()
    }

    fn rollback_less(sql: &mut Sql, tables: impl Iterator<Item = Bind>) {
        sql.dialect(
            "SELECT TABLE_NAME AS name, ENGINE AS engine FROM information_schema.TABLES \
             WHERE TABLE_SCHEMA = DATABASE() AND ENGINE <> 'InnoDB' AND TABLE_NAME IN (",
        );
        list(sql, tables);
    }

    fn privileges(sql: &mut Sql) {
        // `GRANTEE` is `'user'@'host'`; the host is what follows the last `@`.
        sql.dialect(
            "SELECT p.PRIVILEGE_TYPE AS privilege FROM (\
             SELECT GRANTEE, PRIVILEGE_TYPE FROM information_schema.USER_PRIVILEGES \
             UNION ALL SELECT GRANTEE, PRIVILEGE_TYPE FROM information_schema.SCHEMA_PRIVILEGES \
             UNION ALL SELECT GRANTEE, PRIVILEGE_TYPE FROM information_schema.TABLE_PRIVILEGES \
             UNION ALL SELECT GRANTEE, PRIVILEGE_TYPE FROM information_schema.COLUMN_PRIVILEGES\
             ) p WHERE p.GRANTEE = CONCAT('''', SUBSTRING(CURRENT_USER(), 1, \
             CHAR_LENGTH(CURRENT_USER()) - CHAR_LENGTH(SUBSTRING_INDEX(CURRENT_USER(), '@', -1)) - 1), \
             '''@''', SUBSTRING_INDEX(CURRENT_USER(), '@', -1), '''') \
             UNION SELECT CONCAT('role ', ROLE_NAME) FROM information_schema.APPLICABLE_ROLES \
             ORDER BY privilege",
        );
    }

    fn insert_or_update(sql: &mut Sql, columns: &[&'static str]) {
        sql.dialect(" ON DUPLICATE KEY UPDATE ");
        for (i, column) in columns.iter().enumerate() {
            sql.push(if i == 0 { "" } else { ", " });
            sql.push(column);
            sql.dialect(" = VALUES(");
            sql.push(column);
            sql.push(")");
        }
    }

    fn random(sql: &mut Sql) {
        sql.dialect("RAND()");
    }

    fn seeded_random(sql: &mut Sql, seed: u64) {
        // `WP_Query`'s `RAND(n)`: the sequence is MySQL's own.
        sql.dialect("RAND(?)");
        sql.bind(Bind::Int(seed));
    }

    fn list_order(sql: &mut Sql, column: &'static str, values: impl Iterator<Item = Bind>) {
        // PHP's own `FIELD()`, so ties sort as in its plan; a `CASE` gives the same positions.
        sql.dialect("FIELD(");
        sql.push(column);
        sql.push(", ");
        list(sql, values);
    }

    fn date_part(sql: &mut Sql, part: DatePart, date: &'static str) {
        if let DatePart::Week(start_of_week) = part {
            return Self::week(sql, date, start_of_week);
        }
        sql.dialect(match part {
            DatePart::Year => "YEAR(",
            DatePart::Month => "MONTH(",
            DatePart::Day => "DAYOFMONTH(",
            DatePart::Hour => "HOUR(",
            DatePart::Minute => "MINUTE(",
            DatePart::Second => "SECOND(",
            DatePart::DayOfYear => "DAYOFYEAR(",
            DatePart::DayOfWeek => "DAYOFWEEK(",
            DatePart::Weekday | DatePart::Week(_) => "1 + WEEKDAY(",
        });
        sql.push(date);
        sql.push(")");
    }

    fn week(sql: &mut Sql, date: &'static str, start_of_week: i64) {
        match start_of_week {
            1 => {
                sql.dialect("WEEK(");
                sql.push(date);
                sql.push(", 1)");
            }
            2..=6 => {
                sql.dialect("WEEK(DATE_SUB(");
                sql.push(date);
                sql.dialect(", INTERVAL ? DAY), 0)");
                sql.bind(Bind::Int(start_of_week.unsigned_abs()));
            }
            _ => {
                sql.dialect("WEEK(");
                sql.push(date);
                sql.push(", 0)");
            }
        }
    }

    fn formatted_time(
        sql: &mut Sql,
        date: &'static str,
        operator: &'static str,
        (format, time): (String, String),
    ) {
        sql.dialect("DATE_FORMAT(");
        sql.push(date);
        sql.dialect(", ?)");
        sql.push(operator);
        sql.dialect("CAST(? AS DECIMAL(65, 6))");
        sql.bind(Bind::Text(format));
        sql.bind(Bind::Text(time));
    }

    fn date_text(sql: &mut Sql, date: &'static str) {
        sql.push("CAST(");
        sql.push(date);
        sql.dialect(" AS CHAR)");
    }

    fn integer(sql: &mut Sql, value: impl FnOnce(&mut Sql)) {
        sql.push("CAST(");
        value(sql);
        sql.dialect(" AS SIGNED)");
    }

    fn matching(sql: &mut Sql, column: &'static str, pattern: String) {
        sql.push(column);
        sql.dialect(" REGEXP ?");
        sql.bind(Bind::Text(pattern));
    }

    fn not_matching(sql: &mut Sql, column: &'static str, pattern: String) {
        sql.push(column);
        sql.dialect(" NOT REGEXP ?");
        sql.bind(Bind::Text(pattern));
    }
}

impl Sql {
    /// Appends a fragment only this module may write: engine specific SQL.
    fn dialect(&mut self, fragment: &'static str) {
        self.text.push_str(fragment);
        #[cfg(test)]
        self.portable.push_str("/* dialect */");
    }
}
