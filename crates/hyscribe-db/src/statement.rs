// SPDX-License-Identifier: AGPL-3.0-or-later

//! Extensions' statements (ADR 0025): only what the checker printed, its
//! values bound over the binary protocol, under the server's time limit and
//! a watchdog, its answer capped and turned into the text PHP's `mysqli`
//! hands `$wpdb`.

use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::TryStreamExt;
use hyscribe_sqlcheck::{Answer, Bounds, CheckedStatement, Kind, Unanswered};
use sqlx::pool::PoolConnection;
use sqlx::{Column as _, Either, Executor, Row as _, TypeInfo};
use tokio::sync::OwnedSemaphorePermit;

use crate::cache::{Table, Tables};
use crate::delta::ddl;
use crate::record::Record;
use crate::{
    Backend, Connection, Db, DbError, Prefix, Row, Sql, Write, Writer, count_sql, posts_sql, sticky,
};
use hyscribe_model::{Post, PostQuery};

/// How long past its limit a statement runs before the watchdog kills it:
/// the server's own limit ends it first where it has one.
const GRACE: Duration = Duration::from_millis(50);

/// What MariaDB runs a statement under its time limit with, in seconds: the
/// limit is the statement's own, so no session keeps it after. The server
/// prepares no bare `?` there.
const LIMITED: &str = "SET STATEMENT max_statement_time=?+0e0 FOR ";

/// How long a request's session may lie idle between two statements and still
/// be taken to be there: past it, it goes back to the pool, which pings it.
const FRESH: Duration = Duration::from_secs(1);

/// Whether a session idle for `idle` may be gone by now.
fn stale(idle: Duration) -> bool {
    FRESH.checked_sub(idle).is_none()
}

/// Server errors of a statement cut at its time: MariaDB's
/// `max_statement_time`, MySQL's `max_execution_time` and `KILL QUERY`.
const CUT: [u16; 3] = [1969, 3024, 1317];

/// A deadlock, after which the server has rolled the transaction back.
const DEADLOCK: u16 = 1213;

/// Whether `err` is a deadlock's.
pub(crate) fn deadlocked(err: &sqlx::Error) -> bool {
    server_error(err).is_some_and(|e| e.number() == DEADLOCK)
}

/// The error the server answered, if it is one.
fn server_error(err: &sqlx::Error) -> Option<&sqlx::mysql::MySqlDatabaseError> {
    err.as_database_error()?.try_downcast_ref()
}

/// Why a statement answered nothing, with the server's error number.
fn unanswered(err: sqlx::Error) -> (Unanswered, u16) {
    match server_error(&err) {
        Some(e) if CUT.contains(&e.number()) => (Unanswered::TimedOut, e.number()),
        Some(e) => (Unanswered::Server(e.message().to_owned()), e.number()),
        None => (Unanswered::Failed(err.to_string()), 0),
    }
}

/// The server's refusals to compare or join texts of two collations, made
/// before anything runs.
const COLLATIONS: [u16; 3] = [1267, 1270, 1271];

/// A statement's text and values, and its typed text, which runs instead.
#[derive(Clone, Copy)]
pub(crate) struct Parts<'a> {
    pub(crate) sql: &'a str,
    pub(crate) typed: Option<(&'a str, &'a [String])>,
    pub(crate) params: &'a [String],
    /// Whose `DOUBLE` columns have fixed digits after the point.
    pub(crate) checked: Option<&'a CheckedStatement>,
    /// The extension it is of, none for HyScribe's own.
    pub(crate) by: Option<&'a str>,
}

fn parts<'a>(by: &'a str, statement: &'a CheckedStatement) -> Parts<'a> {
    Parts {
        by: Some(by),
        sql: statement.sql(),
        typed: statement
            .typed()
            .map(|typed| (typed, statement.typed_params())),
        params: statement.params(),
        checked: Some(statement),
    }
}

/// A failure without its server error number.
fn alone((unanswered, _): (Unanswered, u16)) -> Unanswered {
    unanswered
}

/// What an extension's query may still take: the time its statements run,
/// and when its request is no longer waited for. The host's own work round
/// them, as the wait for a connection, is not the query's.
#[derive(Clone, Copy, Debug)]
pub struct Allowance {
    /// The run time left to its statements.
    pub time: Duration,
    /// The end of its request, where one is known.
    pub until: Option<Instant>,
}

impl Allowance {
    /// The limit the next statement runs under. No statement is run once
    /// nothing is left, as a limit of 0 lifts it.
    fn next(&self) -> Ran<Duration> {
        let waited = |until: Instant| until.saturating_duration_since(Instant::now());
        let time = self
            .until
            .map_or(self.time, |until| self.time.min(waited(until)));
        match time.is_zero() {
            true => Err((Unanswered::TimedOut, 0)),
            false => Ok(time),
        }
    }

    /// What `ran` answered, its run time taken off.
    fn spent(&mut self, ran: Ran<(Vec<Vec<Record>>, Duration)>) -> Result<Vec<Record>, DbError> {
        let (answers, took) = ran.map_err(failed)?;
        self.time = self.time.saturating_sub(took);
        Ok(answers.into_iter().flatten().collect())
    }
}

/// What a statement answered, or why it did not with the server's error code.
type Ran<T> = Result<T, (Unanswered, u16)>;

/// The server end of a connection.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Server {
    /// Its id, which [`kill`] takes.
    id: u64,
    /// Whether MariaDB is there: it takes a statement's time limit, and it
    /// fixes the digits of a `DOUBLE` that `ROUND()` made. MySQL does neither.
    mariadb: bool,
}

impl Server {
    /// Asks the server at the end of `conn`: MariaDB alone reads the comment.
    async fn of(conn: &mut Connection) -> Ran<Server> {
        let row = sqlx::query("SELECT CONNECTION_ID(), 0 /*M! + 1 */")
            .fetch_one(conn)
            .await
            .map_err(unanswered)?;
        let row = crate::Record::of(&row);
        let read = |column| crate::integer::<u64>(&row, column).map_err(unanswered);
        read(0).and_then(|id| {
            read(1).map(|mariadb| Server {
                id,
                mariadb: mariadb == 1,
            })
        })
    }

    /// The seconds of `time` that MariaDB bounds a statement by, never the 0
    /// that means no limit; the watchdog alone bounds one of MySQL.
    fn limit(self, time: Duration) -> Option<f64> {
        self.mariadb
            .then(|| time.max(Duration::from_micros(1)).as_secs_f64())
    }
}

/// A connection of a pool and its server.
pub(crate) struct Session {
    conn: PoolConnection<Backend>,
    server: Server,
    used: Instant,
    /// The extension whose statement ran last on it, none for HyScribe.
    by: Option<String>,
    /// Its place among those the site's requests hold.
    turn: Option<OwnedSemaphorePermit>,
}

impl Session {
    async fn acquire(pool: &sqlx::Pool<Backend>) -> Ran<Session> {
        let conn = pool.acquire().await.map_err(unanswered)?;
        Session::of(conn).await
    }

    /// The session on `conn`, whose server is asked.
    async fn of(mut conn: PoolConnection<Backend>) -> Ran<Session> {
        Ok(Session {
            server: Server::of(&mut conn).await?,
            conn,
            used: Instant::now(),
            by: None,
            turn: None,
        })
    }

    /// Whether it was used too lately to be asked whether it is there.
    pub(crate) fn fresh(&self) -> bool {
        !stale(self.used.elapsed())
    }
}

/// `sql`, whose first value is its time limit where it has one.
pub(crate) fn limited(sql: String, limit: Option<f64>) -> String {
    match limit {
        Some(_) => [LIMITED, &sql].concat(),
        None => sql,
    }
}

/// The rows each of `selections`, HyScribe's own, answers on `conn`, all of
/// them in `time`, through whose `pool` they are killed past it, and how long
/// they ran. The session's own limit is left as it is.
async fn selected(
    conn: &mut Connection,
    (pool, server): (&sqlx::Pool<Backend>, Server),
    (selections, prefix): (Vec<Sql>, &Prefix),
    time: Duration,
) -> Ran<(Vec<Vec<Record>>, Duration)> {
    let limit = server.limit(time);
    let started = Instant::now();
    let answer = {
        let read = std::pin::pin!(async {
            let mut answers = Vec::new();
            for sql in selections {
                let query = sql.limited(prefix, limit);
                let rows = query.fetch_all(&mut *conn).await.map_err(unanswered)?;
                answers.push(Record::all(&rows));
            }
            Ok(answers)
        });
        watched(read, time + GRACE, (pool, server.id)).await
    };
    let answer = answer.map(|answers| (answers, started.elapsed()));
    settled(conn, answer).await
}

/// Runs `statement` on `conn`, through which `pool` reaches the `server` to
/// kill it: within `bounds`, the server error number with a failure. Its
/// limit is the statement's own, so the session's stays as it is.
async fn run(
    conn: &mut Connection,
    (pool, server): (&sqlx::Pool<Backend>, Server),
    statement: Parts<'_>,
    bounds: Bounds,
) -> Ran<Answer> {
    let killer = (pool, server);
    let started = Instant::now();
    let mut answer = {
        let read = std::pin::pin!(async {
            let Parts {
                sql,
                typed,
                params,
                checked,
                ..
            } = statement;
            let checked = checked.filter(|_| server.mariadb);
            let plain = (sql, params, checked);
            let Some((typed, whole)) = typed else {
                return read(conn, killer, plain, bounds).await;
            };
            match read(conn, killer, (typed, whole, checked), bounds).await {
                // A long value the plain text binds whole may be cut, which
                // no answer would tell: its refusal stands.
                Err((_, error)) if COLLATIONS.contains(&error) && whole.len() == params.len() => {
                    read(conn, killer, plain, bounds).await
                }
                answer => answer,
            }
        });
        watched(read, bounds.time + GRACE, (pool, server.id)).await
    };
    if let Ok(answer) = &mut answer {
        answer.took = started.elapsed();
    }
    settled(conn, answer).await
}

/// Has `FOUND_ROWS()` and `ROW_COUNT()` on `conn` tell nothing of what ran
/// before, which was another's.
async fn uncount(conn: &mut Connection) -> Ran<()> {
    let one = sqlx::raw_sql("SELECT 1").execute(conn).await;
    one.map(drop).map_err(unanswered)
}

/// `answer`, once `conn` has taken in the end of a statement killed on it:
/// the kill may else cut the next one, here or for the pool's next user.
async fn settled<T>(conn: &mut Connection, answer: Ran<T>) -> Ran<T> {
    if let Err((Unanswered::TimedOut | Unanswered::TooLarge, _)) = answer {
        let _ = sqlx::raw_sql("DO 0").execute(conn).await;
    }
    answer
}

/// `work`'s answer, or `TimedOut` once `time` has passed, when its
/// statement is killed through `pool` by its connection's `id`.
async fn watched<T>(
    work: Pin<&mut dyn Future<Output = Ran<T>>>,
    time: Duration,
    (pool, id): (&sqlx::Pool<Backend>, u64),
) -> Ran<T> {
    let answer = tokio::time::timeout(time, work).await;
    if answer.is_err() {
        kill(pool, id).await;
    }
    answer.unwrap_or(Err((Unanswered::TimedOut, 0)))
}

/// The connection's id at the server, which [`kill`] takes.
pub(crate) async fn connection_id(conn: &mut Connection) -> Result<u64, sqlx::Error> {
    let id = sqlx::query("SELECT CONNECTION_ID()").fetch_one(conn).await;
    id.and_then(|row| crate::integer(&crate::Record::of(&row), 0))
}

/// Stops the statement connection `id` runs, from another connection: as
/// text, since MySQL's answer to preparing `KILL ?` is one sqlx cannot read.
pub(crate) async fn kill(pool: &sqlx::Pool<Backend>, id: u64) {
    let kill = sqlx::AssertSqlSafe(format!("KILL QUERY {id}"));
    if let Err(err) = sqlx::raw_sql(kill).execute(pool).await {
        eprintln!("an extension's statement past its time was not killed: {err}");
    }
}

/// `statement` on `conn`, whose server is asked first.
async fn asking(
    conn: &mut Connection,
    pool: &sqlx::Pool<Backend>,
    statement: Parts<'_>,
    bounds: Bounds,
) -> Ran<Answer> {
    let server = Server::of(conn).await?;
    run(conn, (pool, server), statement, bounds).await
}

/// Reads the answer of `sql` with `params` bound, the digits of its columns
/// as `checked` fixes them, under its time limit at the `server`, killing it
/// through `pool` once past the caps.
async fn read(
    conn: &mut Connection,
    (pool, server): (&sqlx::Pool<Backend>, Server),
    (sql, params, checked): (&str, &[String], Option<&CheckedStatement>),
    bounds: Bounds,
) -> Ran<Answer> {
    let limit = server.limit(bounds.time);
    let mut query = sqlx::query(sqlx::AssertSqlSafe(limited(sql.to_owned(), limit)));
    if let Some(limit) = limit {
        query = query.bind(limit);
    }
    for param in params {
        query = query.bind(param.as_str());
    }
    let mut answer = Answer::default();
    let mut bytes = 0;
    let mut results = conn.fetch_many(query);
    while let Some(next) = results.try_next().await.map_err(unanswered)? {
        match next {
            Either::Left(done) => {
                answer.rows_affected += done.rows_affected();
                answer.insert_id = done.last_insert_id();
            }
            Either::Right(row) => {
                if answer.columns.is_empty() {
                    answer.columns = row.columns().iter().map(|c| c.name().to_owned()).collect();
                }
                let values = values(&row, checked);
                bytes += values.iter().flatten().map(Vec::len).sum::<usize>();
                if answer.rows.len() == bounds.rows || bytes > bounds.bytes {
                    kill(pool, server.id).await;
                    return Err((Unanswered::TooLarge, 0));
                }
                answer.rows.push(values);
            }
        }
    }
    Ok(answer)
}

/// A row's values as the text protocol gives them, a `DOUBLE` with the
/// digits `checked` fixes for its column.
fn values(row: &Row, checked: Option<&CheckedStatement>) -> Vec<Option<Vec<u8>>> {
    let columns = row.columns().iter();
    let count = columns.len();
    columns
        .map(|column| {
            let ty = column.type_info().name();
            // Unchecked: a zero date is a value, not `NULL`.
            let bytes = row.try_get_unchecked::<&[u8], _>(column.ordinal()).ok();
            let digits = checked.and_then(|of| of.decimals(column.ordinal(), count));
            bytes.map(|bytes| match (ty, digits, bytes.try_into()) {
                ("DOUBLE", Some(digits), Ok(bytes)) => {
                    // MariaDB prints no negative zero.
                    format!("{:.digits$}", f64::from_le_bytes(bytes) + 0.0).into_bytes()
                }
                _ => text(ty, bytes),
            })
        })
        .collect()
}

/// A binary protocol value of the type named `ty` as the text protocol
/// writes it.
pub(crate) fn text(ty: &str, bytes: &[u8]) -> Vec<u8> {
    let int = |signed: bool| integer(bytes, signed).map(|n| n.into_bytes());
    let written = match ty {
        "BOOLEAN" | "TINYINT" | "SMALLINT" | "MEDIUMINT" | "INT" | "BIGINT" => int(true),
        "TINYINT UNSIGNED" | "SMALLINT UNSIGNED" | "MEDIUMINT UNSIGNED" | "INT UNSIGNED"
        | "BIGINT UNSIGNED" => int(false),
        "YEAR" => integer(bytes, false).map(|year| format!("{year:0>4}").into_bytes()),
        "FLOAT" => bytes.try_into().ok().map(f32::from_le_bytes).map(|f| {
            // MySQL prints a `FLOAT` to its six significant digits.
            let rounded: f64 = format!("{f:.5e}").parse().unwrap_or_default();
            gcvt(rounded).into_bytes()
        }),
        "DOUBLE" => bytes
            .try_into()
            .ok()
            .map(|b| gcvt(f64::from_le_bytes(b)).into_bytes()),
        "DATE" | "DATETIME" | "TIMESTAMP" => Some(date(ty, bytes).into_bytes()),
        "TIME" => Some(time(bytes).into_bytes()),
        _ => None,
    };
    written.unwrap_or_else(|| bytes.to_vec())
}

/// A little endian integer of 1, 2, 4 or 8 bytes, in decimal.
fn integer(bytes: &[u8], signed: bool) -> Option<String> {
    let mut wide = [0u8; 8];
    let fill = match (signed, bytes.last()) {
        (true, Some(last)) if last & 0x80 != 0 => 0xff,
        _ => 0,
    };
    wide.fill(fill);
    wide.get_mut(..bytes.len())?.copy_from_slice(bytes);
    Some(match signed {
        true => i64::from_le_bytes(wide).to_string(),
        false => u64::from_le_bytes(wide).to_string(),
    })
}

/// `my_gcvt()` of a double: its shortest digits, in exponent form when
/// the point falls more than 15 places after its first digit, short of
/// its last, or more than 14 zeros before it, as the server prints it.
fn gcvt(f: f64) -> String {
    let scientific = format!("{f:e}");
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i64 = exponent.parse().unwrap_or_default();
    let digits = mantissa.bytes().filter(u8::is_ascii_digit).count();
    let point = exponent + 1;
    let digits = i64::try_from(digits).unwrap_or(i64::MAX);
    if point >= -14 && (point <= 15 || digits > point) {
        return f.to_string();
    }
    format!("{mantissa}e{exponent}")
}

/// A `DATE`, `DATETIME` or `TIMESTAMP`: its length, then the year, month,
/// day, hour, minute, second and microsecond present; none for a zero date.
fn date(ty: &str, bytes: &[u8]) -> String {
    let at = |i: usize| bytes.get(i).copied().map_or(0, u32::from);
    let year = bytes.get(1..3).and_then(|b| b.try_into().ok());
    let year = year.map_or(0, u16::from_le_bytes);
    let day = format!("{year:04}-{:02}-{:02}", at(3), at(4));
    if ty == "DATE" {
        return day;
    }
    let clock = format!("{day} {:02}:{:02}:{:02}", at(5), at(6), at(7));
    match micros(bytes.get(8..12)) {
        Some(micros) => format!("{clock}.{micros:06}"),
        None => clock,
    }
}

/// A `TIME`: its length, sign, days, hours, minutes, seconds and
/// microseconds, the days counted in its hours.
fn time(bytes: &[u8]) -> String {
    let at = |i: usize| bytes.get(i).copied().map_or(0, u32::from);
    let days = bytes
        .get(2..6)
        .and_then(|b| b.try_into().ok())
        .map_or(0, u32::from_le_bytes);
    let sign = if at(1) == 1 { "-" } else { "" };
    let hours = u64::from(days) * 24 + u64::from(at(6));
    let clock = format!("{sign}{hours:02}:{:02}:{:02}", at(7), at(8));
    match micros(bytes.get(9..13)) {
        Some(micros) => format!("{clock}.{micros:06}"),
        None => clock,
    }
}

fn micros(bytes: Option<&[u8]>) -> Option<u32> {
    bytes
        .and_then(|b| b.try_into().ok())
        .map(u32::from_le_bytes)
}

/// A column as `SHOW FULL COLUMNS` lists it: name, type and collation.
pub type Column = (String, String, Option<String>);

/// `SHOW FULL COLUMNS FROM` a table, its name bound, beside the database's
/// name, in one row with no column when the table is not there: what the
/// helpers of `$wpdb` check their values against.
const COLUMNS: &str = "SELECT DATABASE(), c.COLUMN_NAME, c.COLUMN_TYPE, c.COLLATION_NAME \
     FROM (SELECT 1) AS one LEFT JOIN information_schema.COLUMNS AS c \
     ON c.TABLE_SCHEMA = DATABASE() AND c.TABLE_NAME = ? ORDER BY c.ORDINAL_POSITION";

/// A row of [`COLUMNS`].
type Listed = (String, Option<String>, Option<String>, Option<String>);

/// The columns of `table` in the database `pool` reaches; the server's
/// message for a table that is not there.
async fn columns(pool: &sqlx::Pool<Backend>, table: &str) -> Result<Vec<Column>, DbError> {
    let listed = sqlx::query_as::<_, Listed>(COLUMNS)
        .bind(table)
        .fetch_all(pool)
        .await;
    let listed = listed.map_err(|err| DbError(err.to_string()))?;
    let schema = listed
        .first()
        .map(|(schema, ..)| schema.clone())
        .unwrap_or_default();
    let columns: Vec<Column> = listed
        .into_iter()
        .filter_map(|(_, name, ty, collation)| name.zip(ty).map(|(name, ty)| (name, ty, collation)))
        .collect();
    match columns.is_empty() {
        true => Err(DbError(format!("Table '{schema}.{table}' doesn't exist"))),
        false => Ok(columns),
    }
}

/// An index as `SHOW INDEX` lists it: its name, its columns in order and
/// whether it is unique.
pub type Index = (String, Vec<String>, bool);

/// Whether the database's tables include `table`, its name bound.
const TABLE: &str = "SELECT COUNT(*) FROM information_schema.TABLES \
     WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = ?";

async fn has_table(pool: &sqlx::Pool<Backend>, table: &str) -> Result<bool, DbError> {
    let counted = sqlx::query_scalar::<_, i64>(TABLE)
        .bind(table)
        .fetch_one(pool)
        .await;
    counted
        .map(|count| count > 0)
        .map_err(|err| DbError(err.to_string()))
}

/// `SHOW INDEX FROM table`, each index once, its columns in the order of
/// the rows; the server's message for a table that is not there. The name
/// is checked to be plain, as it sits in the statement's text.
async fn indexes(pool: &sqlx::Pool<Backend>, table: &str) -> Result<Vec<Index>, DbError> {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'$';
    if table.is_empty() || !table.bytes().all(plain) {
        return Err(DbError(format!("Table '{table}' doesn't exist")));
    }
    let rows = sqlx::raw_sql(sqlx::AssertSqlSafe(format!("SHOW INDEX FROM `{table}`")))
        .fetch_all(pool)
        .await
        .map_err(|err| {
            let server = err.as_database_error();
            DbError(server.map_or_else(|| err.to_string(), |e| e.message().to_owned()))
        })?;
    let mut found: Vec<Index> = Vec::new();
    for row in &rows {
        let name = crate::delta::text(row, "Key_name").unwrap_or_default();
        let column = crate::delta::text(row, "Column_name").unwrap_or_default();
        match found.last_mut() {
            Some((last, columns, _)) if *last == name => columns.push(column),
            _ => {
                let unique = crate::delta::text(row, "Non_unique").as_deref() == Some("0");
                found.push((name, vec![column], unique));
            }
        }
    }
    Ok(found)
}

impl Write<'_> {
    /// A statement of the extension `by` in this action, whose rollback undoes it;
    /// a `TRUNCATE` runs on a connection of its own, as DDL commits. The
    /// server's errors are the extension's, but a deadlock, which rolled the
    /// whole transaction back, fails the action as a core statement's does.
    pub async fn extension(
        &mut self,
        by: &str,
        statement: &CheckedStatement,
        bounds: Bounds,
    ) -> Result<Answer, Unanswered> {
        if let Some(err) = &self.failed {
            return Err(Unanswered::Failed(err.0.clone()));
        }
        if let Err(err) = self.spend() {
            self.failed = Some(err.clone());
            return Err(Unanswered::Failed(err.0));
        }
        if statement.kind() != Kind::Select {
            self.changes.loud();
            if statement.core() {
                self.core.add(Tables::ALL);
            }
        }
        self.held = true;
        if statement.kind() == Kind::Truncate {
            return self.writer.truncate((by, statement), bounds).await;
        }
        let ran = self.counted((by, statement), bounds).await;
        match ran {
            Err((Unanswered::Server(message), DEADLOCK)) => {
                self.failed = Some(DbError(message.clone()));
                Err(Unanswered::Server(message))
            }
            answer => answer.map_err(alone),
        }
    }

    /// Runs `statement` of the extension `by`, to which another's statement
    /// before it, or the action's own, counted nothing.
    async fn counted(
        &mut self,
        (by, statement): (&str, &CheckedStatement),
        bounds: Bounds,
    ) -> Ran<Answer> {
        let server = self.server().await?;
        if statement.counts() && self.by.as_deref() != Some(by) {
            uncount(self.tx.conn()).await?;
        }
        self.by = Some(by.to_owned());
        let at = (&self.writer.pool, server);
        run(self.tx.conn(), at, parts(by, statement), bounds).await
    }

    /// The server its transaction is open at, asked once.
    async fn server(&mut self) -> Ran<Server> {
        if let Some(server) = self.server {
            return Ok(server);
        }
        let server = Server::of(self.tx.conn()).await?;
        self.server = Some(server);
        Ok(server)
    }
}

impl Writer {
    /// The columns of `table`, as an action's extension reads them.
    pub async fn columns(&self, table: &str) -> Result<Vec<Column>, DbError> {
        columns(&self.pool, table).await
    }

    /// Whether `table` is there, for an action's extension.
    pub async fn has_table(&self, table: &str) -> Result<bool, DbError> {
        has_table(&self.pool, table).await
    }

    /// The indexes of `table`, for an action's extension.
    pub async fn indexes(&self, table: &str) -> Result<Vec<Index>, DbError> {
        indexes(&self.pool, table).await
    }

    /// An extension's `TRUNCATE`, on a connection of its own.
    async fn truncate(
        &self,
        (by, statement): (&str, &CheckedStatement),
        bounds: Bounds,
    ) -> Result<Answer, Unanswered> {
        let ran = ddl(self, async |conn| {
            Ok(asking(conn, &self.pool, parts(by, statement), bounds).await)
        });
        let ran = ran.await.map_err(|err| (Unanswered::Failed(err.0), 0));
        ran.and_then(|ran| ran).map_err(alone)
    }
}

impl Db {
    /// The columns of `table`, on the read session, once a request.
    pub async fn columns(&self, table: &str) -> Result<Vec<Column>, DbError> {
        match &self.kept {
            Some(kept) => kept.columns(self, table).await,
            None => self.read_columns(table).await,
        }
    }

    pub(crate) async fn read_columns(&self, table: &str) -> Result<Vec<Column>, DbError> {
        columns(&self.pool, table).await
    }

    /// Whether `table` is there, on the read session.
    pub async fn has_table(&self, table: &str) -> Result<bool, DbError> {
        has_table(&self.pool, table).await
    }

    /// The indexes of `table`, on the read session.
    pub async fn indexes(&self, table: &str) -> Result<Vec<Index>, DbError> {
        indexes(&self.pool, table).await
    }

    /// A read of the extension `by` on the read only session, or its statement
    /// on its own account, each in a transaction of its own (ADR 0025). A write
    /// to a core table is told to the site's caches, whether it answered or
    /// was cut, as it may have been committed.
    pub async fn extension(
        &self,
        by: &str,
        statement: &CheckedStatement,
        bounds: Bounds,
    ) -> Result<Answer, Unanswered> {
        let answer = self.unchecked(parts(by, statement), bounds).await;
        if statement.kind() != Kind::Select && statement.core() {
            self.flush();
        }
        answer
    }

    /// Runs `work` on a session of the pool. A request's stays its own from
    /// one statement to the next, while the site's others leave it a place,
    /// so its server is asked once; one whose statement was cut or lost is
    /// given back, never used on. `work` is of the extension `by`, none for
    /// HyScribe, and `counts` as [`CheckedStatement::counts`] says.
    async fn session<T>(
        &self,
        (by, counts): (Option<&str>, bool),
        work: impl AsyncFnOnce(&mut Connection, Server) -> Ran<T>,
    ) -> Ran<T> {
        let held = self.kept.as_ref().and_then(|kept| kept.session());
        let mut session = match held {
            Some(session) => session,
            None => Session::acquire(&self.pool).await?,
        };
        if counts && session.by.as_deref() != by {
            uncount(&mut session.conn).await?;
        }
        session.by = by.map(str::to_owned);
        let ran = work(&mut session.conn, session.server).await;
        if let Some(kept) = &self.kept
            && matches!(ran, Ok(_) | Err((Unanswered::Server(_), _)))
        {
            session.used = Instant::now();
            if session.turn.is_none() {
                session.turn = Arc::clone(&self.holds).try_acquire_owned().ok();
            }
            if session.turn.is_some() {
                kept.hold(session);
            }
        }
        ran
    }

    /// The rows each of `selections` answers, all of them in `time`.
    pub(crate) async fn timed(
        &self,
        selections: Vec<Sql>,
        time: Duration,
    ) -> Result<Vec<Vec<Record>>, DbError> {
        let ran = self.session(OWN, async |conn, server| {
            let of = (selections, &self.prefix);
            selected(conn, (&self.killer, server), of, time).await
        });
        ran.await.map(|(answers, _)| answers).map_err(failed)
    }

    /// `sql` with its values, as [`Db::extension`] runs a checked one; the
    /// tests also give it text the checker would refuse.
    pub(crate) async fn unchecked(
        &self,
        statement: Parts<'_>,
        bounds: Bounds,
    ) -> Result<Answer, Unanswered> {
        let counts = statement.checked.is_some_and(CheckedStatement::counts);
        let ran = self.session((statement.by, counts), async |conn, server| {
            run(conn, (&self.killer, server), statement, bounds).await
        });
        ran.await.map_err(alone)
    }
}

/// Whose HyScribe's own statements are, which count nothing back.
const OWN: (Option<&str>, bool) = (None, false);

/// The failure of a statement past its limit or otherwise, as the caller's.
fn failed((why, _): (Unanswered, u16)) -> DbError {
    DbError(match why {
        Unanswered::TimedOut => "the query ran past its time".into(),
        Unanswered::Server(why) | Unanswered::Failed(why) => why,
        other => format!("{other:?}"),
    })
}

fn count(row: Option<&Record>) -> Result<u64, DbError> {
    let row = row
        .ok_or(sqlx::Error::RowNotFound)
        .map_err(crate::db_error)?;
    crate::integer(row, "found").map_err(crate::db_error)
}

impl Db {
    /// [`Db::posts`] for an extension's query, which stops past `allowance`
    /// with an error: the server's time limit and a watchdog end it, and its
    /// connection goes back to the pool as any other.
    pub async fn posts_by(
        &self,
        query: &PostQuery,
        allowance: &mut Allowance,
    ) -> Result<Vec<Post>, DbError> {
        let at = self.generation(Table::Posts);
        let found = self
            .posts_selected(posts_sql(query, None), allowance)
            .await?;
        let (posts, missing, rest) = sticky(query, found);
        let stickies = match missing {
            Some(missing) => {
                self.posts_selected(posts_sql(&missing, None), allowance)
                    .await
            }
            None => Ok(Vec::new()),
        };
        stickies.map(|stickies| {
            let posts: Vec<Post> = posts.into_iter().chain(stickies).chain(rest).collect();
            if let Some(kept) = &self.kept {
                kept.queried(at, &posts);
            }
            posts
        })
    }

    /// [`Db::count_posts`] for an extension's query, under `allowance` as
    /// [`Db::posts_by`] is.
    pub async fn count_posts_by(
        &self,
        query: &PostQuery,
        allowance: &mut Allowance,
    ) -> Result<u64, DbError> {
        let answers = self.allowed(count_sql(query, None), allowance).await?;
        count(answers.first())
    }

    async fn posts_selected(
        &self,
        sql: Sql,
        allowance: &mut Allowance,
    ) -> Result<Vec<Post>, DbError> {
        let answers = self.allowed(sql, allowance).await?;
        answers.iter().map(crate::post).collect()
    }

    /// The rows `sql` selects under `allowance`.
    async fn allowed(&self, sql: Sql, allowance: &mut Allowance) -> Result<Vec<Record>, DbError> {
        let ran = self.session(OWN, async |conn, server| {
            // Not before: the wait for a connection is not the query's.
            let time = allowance.next()?;
            let of = (vec![sql], &self.prefix);
            selected(conn, (&self.killer, server), of, time).await
        });
        let ran = ran.await;
        allowance.spent(ran)
    }
}

impl Write<'_> {
    /// [`Write::query_posts`] for an extension's query, which stops past
    /// `allowance` with an error, the action going on.
    pub async fn query_posts_by(
        &mut self,
        query: &PostQuery,
        allowance: &mut Allowance,
    ) -> Result<Vec<Post>, DbError> {
        let found = self
            .posts_selected(posts_sql(query, None), allowance)
            .await?;
        let (posts, missing, rest) = sticky(query, found);
        let stickies = match missing {
            Some(missing) => {
                self.posts_selected(posts_sql(&missing, None), allowance)
                    .await
            }
            None => Ok(Vec::new()),
        };
        stickies.map(|stickies| posts.into_iter().chain(stickies).chain(rest).collect())
    }

    /// [`Write::count_query_posts`] under `allowance` as
    /// [`Write::query_posts_by`] is.
    pub async fn count_query_posts_by(
        &mut self,
        query: &PostQuery,
        allowance: &mut Allowance,
    ) -> Result<u64, DbError> {
        let answers = self
            .timed_selection(count_sql(query, None), allowance)
            .await?;
        count(answers.first())
    }

    async fn posts_selected(
        &mut self,
        sql: Sql,
        allowance: &mut Allowance,
    ) -> Result<Vec<Post>, DbError> {
        let rows = self.timed_selection(sql, allowance).await?;
        rows.iter().map(crate::post).collect()
    }

    /// The rows `sql` selects under `allowance`. A statement cut there is the
    /// caller's error and fails nothing else of the action.
    pub(crate) async fn timed_selection(
        &mut self,
        sql: Sql,
        allowance: &mut Allowance,
    ) -> Result<Vec<Record>, DbError> {
        if let Some(err) = &self.failed {
            return Err(err.clone());
        }
        self.spend()?;
        self.by = None;
        let server = self.server().await;
        let timed = server.and_then(|server| allowance.next().map(|time| (server, time)));
        let (server, time) = timed.map_err(failed)?;
        let of = (vec![sql], &self.writer.prefix);
        let at = (&self.writer.pool, server);
        let ran = selected(self.tx.conn(), at, of, time).await;
        allowance.spent(ran)
    }
}

#[cfg(test)]
pub(crate) mod tests;
