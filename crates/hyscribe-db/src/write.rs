// SPDX-License-Identifier: AGPL-3.0-or-later

//! The gated writer (ADRs 0010 and 0012): a second pool, as the main
//! database user, that only primary mode opens. Each action is one
//! [`Write`], a transaction committed as a whole, or a savepoint in the
//! caller's transaction; each method is one fixed statement with bound
//! values, named after what it does. Writes are refused when `db_version`
//! is newer than supported (ADR 0003) and on tables whose engine cannot
//! roll back.

use hyscribe_config::{Database, Mode, Prefix};

use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::cache::{Changes, Site, Table, Tables, lock};
use crate::dialect::{Access, Dialect};
use crate::record::Record;
use crate::statement::Server;
use crate::{
    Backend, Bind, Columns, DbError, Engine, PrefixSql, Sql, Wrote, db_error, ids_or_none, list,
};

mod api_keys;
mod cron;
mod meta;
mod posts;
mod search_replace;
mod terms;
mod upgrade;

pub use api_keys::ApiKey;
pub use meta::Meta;
pub(crate) use meta::Metadata;
pub use search_replace::{SEARCH_COLUMNS, SearchColumn};
pub use terms::TermRow;

/// The `db_version` of WordPress 7.0 and 7.1, which a site keeps until its
/// database is upgraded (`upgrade_all()`, hs-admin's Database Update screen
/// or `hyscribe upgrade`).
pub const DB_VERSION_BEFORE: u64 = 61833;

/// The `db_version` of WordPress 7.2, which this release's upgrade writes.
pub const DB_VERSION: u64 = 64486;

/// The `db_version`s this release supports and writes to: WordPress 7.0
/// and 7.1 (not yet upgraded) and 7.2.
pub const DB_VERSIONS: [u64; 2] = [DB_VERSION_BEFORE, DB_VERSION];

pub(crate) type Query =
    sqlx::query::Query<'static, Backend, <Backend as sqlx::Database>::Arguments>;

/// The writable pool. Only [`Writer::open`] makes one, and only in primary
/// mode, so shadow mode has no writer at all.
#[derive(Debug)]
pub struct Writer {
    pub(crate) pool: sqlx::Pool<Backend>,
    pub(crate) prefix: Prefix,
    /// `DB_CHARSET`, which `$wpdb->get_charset_collate()` names.
    pub(crate) charset: String,
    /// The tables written whose engine cannot roll back, with the engine.
    refused: Vec<(Table, String)>,
    /// The `home` and `siteurl` the configuration sets (`WP_HOME`,
    /// `WP_SITEURL`), which `get_option()` gives instead of the stored ones.
    urls: Vec<(&'static str, String)>,
    /// The site's cache state, which each commit tells what it changed.
    pub(crate) site: Arc<Site>,
}

impl Writer {
    /// The table prefix.
    pub fn prefix(&self) -> &str {
        self.prefix.as_str()
    }

    /// The writer for `mode`: none in shadow mode. In primary mode it
    /// connects as the main user and notes the tables whose engine cannot
    /// roll back, so writes to them are refused.
    pub async fn open(config: &Database, mode: Mode) -> Result<Option<Writer>, DbError> {
        if mode == Mode::Shadow {
            return Ok(None);
        }
        let prefix = config.prefix.clone();
        let mut sql = Sql::new("");
        Engine::rollback_less(
            &mut sql,
            Table::ALL
                .iter()
                .map(|table| Bind::Text(format!("{}{}", prefix.as_str(), table.name()))),
        );
        let (pool, rows) = match Engine::connect(config, Access::Write).await {
            Ok(pool) => {
                let rows = sql.query(&prefix).fetch_all(&pool).await;
                rows.map(|rows| (pool, Record::all(&rows)))
            }
            Err(err) => Err(err),
        }
        .map_err(db_error)?;
        let refused = rows
            .iter()
            .filter_map(|row| {
                let name = text(row, "name");
                Table::ALL
                    .into_iter()
                    .find(|table| name == format!("{}{}", prefix.as_str(), table.name()))
                    .map(|table| (table, text(row, "engine")))
            })
            .collect();
        Ok(Some(Writer {
            pool,
            prefix,
            charset: config.charset.clone(),
            refused,
            urls: Vec::new(),
            site: Site::of(config),
        }))
    }

    /// The writer with the configuration's `home` and `siteurl`, by option name.
    pub fn with_urls(self, urls: Vec<(&'static str, String)>) -> Writer {
        Writer { urls, ..self }
    }

    /// What the writer refuses, as the service logs it at start: each table
    /// whose engine cannot roll back, and a `db_version` it does not write to.
    pub async fn refusals(&self) -> Vec<String> {
        let tables = self.refused.iter();
        let mut refusals: Vec<String> = tables.map(|(t, e)| self.refusal(*t, e)).collect();
        refusals.extend(self.begin().await.err().map(|err| err.0));
        refusals
    }

    /// Why a write to `table`, whose engine is `engine`, is refused.
    fn refusal(&self, table: Table, engine: &str) -> String {
        let name = format!("{}{}", self.prefix.as_str(), table.name());
        format!(
            "{name} uses the {engine} engine, which cannot roll back, so HyScribe does not \
             write to it; convert it with ALTER TABLE {name} ENGINE=InnoDB"
        )
    }

    /// Starts an action. Refused when the database's `db_version` is not
    /// one this release supports, newer in particular.
    pub async fn begin(&self) -> Result<Write<'_>, DbError> {
        Write::start(Held::Borrowed(self), self.pool.begin().await.map(Tx::Own)).await
    }

    /// [`Writer::begin`] of an action no caller's frame holds.
    pub(crate) async fn begin_shared(self: Arc<Self>) -> Result<Write<'static>, DbError> {
        let tx = self.pool.begin().await.map(Tx::Own);
        Write::start(Held::Shared(self), tx).await
    }

    /// Starts an action on `conn`, as a savepoint when `conn` is in a
    /// transaction already, so the caller's rollback undoes it too. Its
    /// commit tells the site nothing: the caller's commit is not seen.
    pub async fn begin_on<'w>(
        &'w self,
        conn: &'w mut crate::Connection,
    ) -> Result<Write<'w>, DbError> {
        let tx = sqlx::Connection::begin(conn).await.map(Tx::On);
        Write::start(Held::Borrowed(self), tx).await
    }
}

/// A text column of an information schema row, whatever its type.
fn text(row: &Record, name: &str) -> String {
    String::from_utf8_lossy(&bytes(row, name)).into_owned()
}

/// An option's autoload, its timeout option's value, then its own value.
pub type OptionPair = (Option<String>, Option<Vec<u8>>, Option<Vec<u8>>);

/// The two options of a transient, whichever of them exist.
pub(crate) const OPTION_PAIR: &str =
    "SELECT option_name, option_value, autoload FROM {prefix}options WHERE option_name IN (?, ?)";

/// Whether `$wpdb` runs a query naming `texts`: it answers nothing for one
/// that is not valid UTF-8, which the database would refuse.
fn queried(texts: &[&[u8]]) -> bool {
    texts.iter().all(|text| std::str::from_utf8(text).is_ok())
}

/// [`OPTION_PAIR`]'s rows as the option's autoload, then the timeout's
/// value, then the option's value.
pub(crate) fn option_pair(rows: &[Record], option: &str, timeout: &str) -> OptionPair {
    let mut pair = (None, None, None);
    for row in rows {
        let name = text(row, "option_name");
        if name.eq_ignore_ascii_case(timeout) {
            pair.1 = Some(bytes(row, "option_value"));
        } else if name.eq_ignore_ascii_case(option) {
            pair.0 = Some(text(row, "autoload"));
            pair.2 = Some(bytes(row, "option_value"));
        }
    }
    pair
}

/// A text column's bytes.
fn bytes(row: &Record, name: &str) -> Vec<u8> {
    let value = row.cell(name).ok().and_then(|(_, value)| value);
    value.map(<[u8]>::to_vec).unwrap_or_default()
}

/// The table a writer statement writes, without `prefix`: the first one
/// after `INSERT INTO`, `UPDATE` or `DELETE ... FROM`.
#[cfg(debug_assertions)]
fn written<'s>(sql: &'s str, prefix: &str) -> Option<&'s str> {
    let target = ["INSERT INTO ", "UPDATE "]
        .into_iter()
        .find_map(|verb| sql.strip_prefix(verb))
        .or_else(|| {
            let deleted = sql.strip_prefix("DELETE ")?.split_once("FROM ");
            deleted.map(|(_, target)| target)
        })?;
    let name = target.strip_prefix(prefix)?;
    name.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .next()
}

/// `query` again, once it is checked to write `table`, which its caller
/// marks as changed: a wrong mark would leave stale reads in the object cache.
#[cfg(debug_assertions)]
fn marked(table: Table, mut query: Query, prefix: &str) -> Query {
    use sqlx::Execute as _;
    // A value that fails to encode leaves the statement short of values, so it still fails.
    let arguments = query.take_arguments().ok().flatten();
    let sql = query.sql();
    assert_eq!(
        written(sql.as_str(), prefix),
        Some(table.name()),
        "{}",
        sql.as_str()
    );
    sqlx::query_with(sql, arguments.unwrap_or_default())
}

/// The writer an action runs on.
#[derive(Clone)]
pub(crate) enum Held<'w> {
    Borrowed(&'w Writer),
    /// Of an action kept between calls ([`crate::Open`]).
    Shared(Arc<Writer>),
}

impl std::ops::Deref for Held<'_> {
    type Target = Writer;

    fn deref(&self) -> &Writer {
        match self {
            Held::Borrowed(writer) => writer,
            Held::Shared(writer) => writer,
        }
    }
}

/// Posts as an action's cache holds them, each with its comment count.
type Cached = std::collections::BTreeMap<u64, (PostFields, u64)>;

/// One action's writes: committed together by [`Write::commit`], rolled
/// back when dropped. Once a statement fails, none runs after it and the
/// commit fails: a deadlock has rolled the whole transaction back, and
/// what ran next would commit on its own. Only a deadlock of the first
/// write, before anything is held, runs that write again.
pub struct Write<'w> {
    pub(crate) writer: Held<'w>,
    pub(crate) tx: Tx<'w>,
    /// The statements left before each next one fails, if limited.
    budget: Option<usize>,
    /// The first statement's error, which every later one returns.
    pub(crate) failed: Option<DbError>,
    /// Whether the transaction holds a write or a locked row, which a
    /// deadlock would undo.
    pub(crate) held: bool,
    /// The posts PHP's object cache would hold in this action, each with
    /// its comment count, as `clean_post_cache` hands them to extensions.
    posts: Cached,
    /// Each savepoint keeps the post cache and the length of the queue.
    pub(crate) savepoints: Vec<(Cached, usize)>,
    after_commit: Vec<Pin<Box<dyn Future<Output = ()> + Send>>>,
    /// What the action's statements wrote, which its commit announces.
    pub(crate) changes: Changes,
    /// The core tables it wrote, without those an extension's statement on
    /// a table of its own leaves alone.
    pub(crate) core: Wrote,
    /// The server the transaction is open at, once a limited statement asked.
    pub(crate) server: Option<Server>,
    /// The extension whose statement ran last, none for the action's own.
    pub(crate) by: Option<String>,
}

/// An action's transaction: its own, from the pool, or a savepoint in the
/// caller's, whose commit is the caller's, so it announces nothing.
pub(crate) enum Tx<'w> {
    Own(sqlx::Transaction<'static, Backend>),
    On(sqlx::Transaction<'w, Backend>),
}

impl Tx<'_> {
    /// The connection the action's statements run on.
    pub(crate) fn conn(&mut self) -> &mut crate::Connection {
        match self {
            Tx::Own(tx) => tx,
            Tx::On(tx) => tx,
        }
    }
}

/// How long a commit's hold lasts, here and in the installation's stamp.
/// This is no bound on when the server can commit.
pub(crate) const UNANSWERED: Duration = Duration::from_secs(60);

/// Where an action's caller and the task carrying its commit meet.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Commit {
    Waited,
    Left,
    /// Ended, or past [`UNANSWERED`]: a caller leaving holds nothing back.
    Over,
}

/// The caller of a carried commit: dropped before the commit ended, it
/// holds the site unsettled and announces at once (ADR 0026).
struct Waiter {
    site: Arc<Site>,
    changes: Changes,
    state: Arc<Mutex<Commit>>,
}

impl Drop for Waiter {
    fn drop(&mut self) {
        let mut state = lock(&self.state);
        if *state == Commit::Waited {
            *state = Commit::Left;
            // Held before the task can see `Left` and settle it.
            self.site.hold();
            drop(state);
            self.site.changed(&self.changes);
        }
    }
}

/// A commit on its way to the server.
type Committing = Pin<Box<dyn Future<Output = Result<(), sqlx::Error>> + Send>>;

/// Runs `commit` to its end in a task of its own, so its end is seen even
/// when the caller stops waiting (the time limit, a client gone), and
/// tells the site what it wrote once it ends.
async fn carried(mut commit: Committing, site: Arc<Site>, changes: Changes) -> Result<(), DbError> {
    let state = Arc::new(Mutex::new(Commit::Waited));
    let _waiter = Waiter {
        site: Arc::clone(&site),
        changes: changes.clone(),
        state: Arc::clone(&state),
    };
    let task = tokio::spawn(async move {
        // Unanswered until the answer is seen, so a task lost on the way, as
        // by a panic, settles too.
        let mut end = End {
            site,
            changes,
            state,
            unanswered: false,
            sent: false,
            mark: None,
        };
        end.mark = end.site.sending(&end.changes)?;
        end.sent = true;
        end.unanswered = true;
        let committed = match tokio::time::timeout(UNANSWERED, &mut commit).await {
            Ok(committed) => committed,
            Err(_) => {
                end.late();
                commit.await
            }
        };
        let err = committed.as_ref().err();
        end.unanswered = err.is_some_and(|err| err.as_database_error().is_none());
        drop(end);
        committed.map_err(db_error)
    });
    joined(task.await)
}

/// The end of a carried commit, told to the site when dropped.
struct End {
    site: Arc<Site>,
    changes: Changes,
    state: Arc<Mutex<Commit>>,
    /// Whether the server did not answer the commit, which may still land.
    unanswered: bool,
    /// Whether the commit was sent: a mark that could not be made leaves
    /// nothing to announce.
    sent: bool,
    /// The stamp marked before sending, if the installation caches reads.
    mark: Option<std::path::PathBuf>,
}

impl End {
    /// Stops holding the caches back for a commit still unanswered. It is
    /// awaited on, as a server can keep it waiting for minutes (a backup's
    /// lock), and its end drops what was kept meanwhile.
    fn late(&self) {
        let before = std::mem::replace(&mut *lock(&self.state), Commit::Over);
        self.site.changed(&self.changes);
        if before == Commit::Left {
            self.site.settle();
        }
    }
}

impl Drop for End {
    fn drop(&mut self) {
        let left = {
            let mut state = lock(&self.state);
            let left = *state == Commit::Left;
            *state = Commit::Over;
            if self.unanswered && self.mark.is_none() && !left {
                self.site.hold();
            }
            left
        };
        match &self.mark {
            Some(path) if !self.unanswered => self.site.answered(&self.changes, path),
            _ if self.sent => self.site.changed(&self.changes),
            _ => {}
        }
        if self.unanswered && self.mark.is_none() {
            // Without an installation stamp only the local hold applies.
            let (site, changes) = (Arc::clone(&self.site), self.changes.clone());
            tokio::spawn(async move {
                tokio::time::sleep(UNANSWERED).await;
                site.changed(&changes);
                site.settle();
            });
        } else if left {
            self.site.settle();
        }
    }
}

/// The answer of a commit's task, an error when the task was lost.
fn joined(task: Result<Result<(), DbError>, tokio::task::JoinError>) -> Result<(), DbError> {
    task.unwrap_or_else(|err| Err(DbError(err.to_string())))
}

/// How often an action's first write runs while each time deadlocks.
const FIRST_WRITES: usize = 5;

/// Runs an action's first write. The server rolls the transaction of a
/// deadlock back, which then held nothing: a new one starts, with the
/// `depth` savepoints open, and the write runs in it again.
async fn first_write(
    conn: &mut crate::Connection,
    mut query: Query,
    depth: usize,
) -> Result<<Backend as sqlx::Database>::QueryResult, sqlx::Error> {
    use sqlx::Execute as _;
    let arguments = query.take_arguments().ok().flatten().unwrap_or_default();
    let sql = query.sql();
    let savepoints = (1..=depth).map(|depth| format!("; SAVEPOINT hyscribe_{depth}"));
    let begin = format!("START TRANSACTION{}", savepoints.collect::<String>());
    for _ in 1..FIRST_WRITES {
        let query = sqlx::query_with(sql.clone(), arguments.clone());
        match query.execute(&mut *conn).await {
            Err(err) if crate::statement::deadlocked(&err) => {}
            done => return done,
        }
        sqlx::raw_sql(sqlx::AssertSqlSafe(begin.as_str()))
            .execute(&mut *conn)
            .await?;
    }
    sqlx::query_with(sql, arguments).execute(conn).await
}

/// What a statement writes by name.
#[derive(Clone, Copy)]
enum Named<'a> {
    /// The option of this name.
    Option(&'a str),
    /// The rows of this meta key in the meta table.
    Meta(Table, &'a str),
}

impl<'w> Write<'w> {
    async fn start(
        writer: Held<'w>,
        tx: Result<Tx<'w>, sqlx::Error>,
    ) -> Result<Write<'w>, DbError> {
        let mut tx = tx.map_err(db_error)?;
        let sql = writer
            .prefix
            .sql("SELECT option_value FROM {prefix}options WHERE option_name = 'db_version'");
        let row = sqlx::query(sql)
            .fetch_optional(tx.conn())
            .await
            .map_err(db_error)?;
        let version = row.map(|row| text(&Record::of(&row), "option_value"));
        match version.as_deref().map(str::parse::<u64>) {
            Some(Ok(number)) if DB_VERSIONS.contains(&number) => Ok(Write {
                writer,
                tx,
                budget: None,
                failed: None,
                held: false,
                changes: Changes::default(),
                core: Wrote::default(),
                posts: Cached::new(),
                savepoints: Vec::new(),
                after_commit: Vec::new(),
                server: None,
                by: None,
            }),
            _ => Err(DbError(format!(
                "the database's db_version ({}) is not one this release writes to ({} or {}), \
                 so HyScribe writes nothing to it",
                version.as_deref().unwrap_or("missing"),
                DB_VERSION_BEFORE,
                DB_VERSION
            ))),
        }
    }

    /// The core tables the action wrote, for its callbacks' reads.
    pub fn wrote(&self) -> Wrote {
        self.core.clone()
    }

    /// Lets `statements` more statements run and fails each one after, so
    /// tests reach every error path of an action.
    pub fn fail_after(&mut self, statements: usize) {
        self.budget = Some(statements);
    }

    /// The error of the action's first failed statement, if one failed.
    pub fn failure(&self) -> Result<(), DbError> {
        self.failed.clone().map_or(Ok(()), Err)
    }

    /// Counts a statement against the budget [`Write::fail_after`] set.
    pub(crate) fn spend(&mut self) -> Result<(), DbError> {
        match &mut self.budget {
            Some(0) => Err(DbError("the test's statement budget is spent".into())),
            Some(left) => {
                *left -= 1;
                Ok(())
            }
            None => Ok(()),
        }
    }

    /// Post `id` as the action's post cache holds it.
    pub fn cached_post(&self, id: u64) -> Option<&(PostFields, u64)> {
        self.posts.get(&id)
    }

    /// Keeps a post's row and comment count as PHP's cache would.
    pub fn cache_post(&mut self, id: u64, post: (PostFields, u64)) {
        self.posts.insert(id, post);
    }

    /// Takes post `id` out of the cache: what it held.
    pub fn uncache_post(&mut self, id: u64) -> Option<(PostFields, u64)> {
        self.posts.remove(&id)
    }

    /// Runs `work` only after this action commits. Rolling back to a
    /// savepoint discards the work queued since it was made.
    pub fn after_commit(&mut self, work: impl Future<Output = ()> + Send + 'static) {
        self.after_commit.push(Box::pin(work));
    }

    /// Commits every write of the action, unless a statement failed. Once
    /// the commit has ended, even with an error, as it may have reached the
    /// server, the site hears what the action wrote (ADR 0026).
    pub async fn commit(self) -> Result<(), DbError> {
        if let Some(err) = self.failed {
            return Err(err);
        }
        match self.tx {
            Tx::Own(tx) if !self.changes.tables.is_empty() => {
                carried(
                    Box::pin(tx.commit()),
                    Arc::clone(&self.writer.site),
                    self.changes,
                )
                .await
            }
            Tx::Own(tx) => tx.commit().await.map_err(db_error),
            Tx::On(tx) => tx.commit().await.map_err(db_error),
        }?;
        for work in self.after_commit {
            work.await;
        }
        Ok(())
    }

    /// Undoes every write of the action before it returns, so nothing waits
    /// on its locks; a connection that is gone has undone them.
    pub async fn rollback(self) {
        let _ = match self.tx {
            Tx::Own(tx) => tx.rollback().await,
            Tx::On(tx) => tx.rollback().await,
        };
    }

    /// Marks a point in the action that [`Write::rollback_to`] returns to:
    /// the transaction of an extension within the action (ADR 0025).
    pub async fn savepoint(&mut self) -> Result<(), DbError> {
        self.savepoints
            .push((self.posts.clone(), self.after_commit.len()));
        self.on_savepoint("SAVEPOINT").await
    }

    /// Keeps what was written since the innermost savepoint, as part of the
    /// action. A failure fails the action and leaves the savepoint counted,
    /// as the server may still hold it.
    pub async fn release(&mut self) -> Result<(), DbError> {
        self.on_savepoint("RELEASE SAVEPOINT").await?;
        self.savepoints.pop();
        Ok(())
    }

    /// Undoes what was written since the innermost savepoint. The action
    /// still announces it, as a reread costs less than a stale read.
    pub async fn rollback_to(&mut self) -> Result<(), DbError> {
        self.on_savepoint("ROLLBACK TO SAVEPOINT").await?;
        let (posts, queued) = self.savepoints.pop().unwrap_or_default();
        self.posts = posts;
        self.after_commit.truncate(queued);
        Ok(())
    }

    /// Runs `verb` on the innermost savepoint, named after its depth, as a
    /// name used again would end the outer one.
    async fn on_savepoint(&mut self, verb: &str) -> Result<(), DbError> {
        let name = format!("{verb} hyscribe_{}", self.savepoints.len());
        self.statement(async |conn| {
            let ran = sqlx::raw_sql(sqlx::AssertSqlSafe(name)).execute(conn);
            ran.await.map(drop).map_err(db_error)
        })
        .await
    }

    /// The table prefix, which names the user meta keys of the site, as
    /// `{prefix}capabilities` and `{prefix}user_level`.
    pub fn prefix(&self) -> &str {
        self.writer.prefix()
    }

    /// The same stamp count as a page view's `Db::outside_writes()`.
    pub fn outside_writes(&self) -> u64 {
        self.writer.site.outside()
    }

    /// The same count as a page view's `Db::written()`.
    pub fn written(&self) -> Arc<crate::cache::Written> {
        Arc::clone(&self.writer.site.written)
    }

    /// The writer the action runs on, whose own connections run DDL
    /// outside the action (ADR 0025).
    pub fn writer(&self) -> &Writer {
        &self.writer
    }

    /// The configuration's value of the option `name` (`home` or `siteurl`),
    /// if it sets one.
    pub fn configured(&self, name: &str) -> Option<&str> {
        let url = self.writer.urls.iter().find(|(option, _)| *option == name);
        url.map(|(_, url)| url.as_str())
    }

    fn sql(&self, query: &'static str) -> Query {
        sqlx::query(self.writer.prefix.sql(query))
    }

    /// Runs one statement of the action, unless one failed before: the
    /// first error is kept and returned for every later statement.
    async fn statement<T>(
        &mut self,
        run: impl AsyncFnOnce(&mut crate::Connection) -> Result<T, DbError>,
    ) -> Result<T, DbError> {
        if let Some(err) = &self.failed {
            return Err(err.clone());
        }
        self.by = None;
        let result = match self.spend() {
            Ok(()) => run(self.tx.conn()).await,
            Err(err) => Err(err),
        };
        if let Err(err) = &result {
            self.failed = Some(err.clone());
        }
        result
    }

    /// Runs a write to `table` that names no single option or meta key.
    async fn run(
        &mut self,
        table: Table,
        query: Query,
    ) -> Result<<Backend as sqlx::Database>::QueryResult, DbError> {
        self.changes.unnamed(table);
        self.execute(table, query).await
    }

    /// Runs a write of what `named` names.
    async fn run_named(
        &mut self,
        named: Named<'_>,
        query: Query,
    ) -> Result<<Backend as sqlx::Database>::QueryResult, DbError> {
        let table = match named {
            Named::Option(name) => {
                self.changes.option(name);
                Table::Options
            }
            Named::Meta(table, key) => {
                self.changes.meta_key(table, key);
                table
            }
        };
        self.execute(table, query).await
    }

    async fn execute(
        &mut self,
        table: Table,
        query: Query,
    ) -> Result<<Backend as sqlx::Database>::QueryResult, DbError> {
        self.core.add(Tables::NONE.with(table));
        let writer = self.writer.clone();
        #[cfg(debug_assertions)]
        let query = marked(table, query, writer.prefix.as_str());
        let refused = writer.refused.iter().find(|(t, _)| *t == table);
        let first = !self.held && matches!(self.tx, Tx::Own(_));
        let depth = self.savepoints.len();
        self.held = true;
        self.statement(async |conn| match refused {
            Some((_, engine)) => Err(DbError(writer.refusal(table, engine))),
            None if first => first_write(conn, query, depth).await.map_err(db_error),
            None => query.execute(conn).await.map_err(db_error),
        })
        .await
    }

    /// Runs an `UPDATE` or `DELETE` on `table`: the rows it matched.
    async fn change(&mut self, table: Table, query: Query) -> Result<u64, DbError> {
        self.run(table, query)
            .await
            .map(|done| done.rows_affected())
    }

    /// Runs an `UPDATE` or `DELETE` of what `named` names: the rows it matched.
    async fn change_named(&mut self, named: Named<'_>, query: Query) -> Result<u64, DbError> {
        self.run_named(named, query)
            .await
            .map(|done| done.rows_affected())
    }

    /// Runs an `INSERT` of what `named` names: the ID of its row.
    async fn insert_named(&mut self, named: Named<'_>, query: Query) -> Result<u64, DbError> {
        self.run_named(named, query)
            .await
            .map(|done| Engine::inserted_id(&done))
    }

    /// Runs an `INSERT` into `table`: the ID of its row.
    async fn insert(&mut self, table: Table, query: Query) -> Result<u64, DbError> {
        self.run(table, query)
            .await
            .map(|done| Engine::inserted_id(&done))
    }

    /// The rows `query` selects.
    pub(crate) async fn rows(&mut self, query: Query) -> Result<Vec<Record>, DbError> {
        let rows = self.statement(async |conn| query.fetch_all(conn).await.map_err(db_error));
        rows.await.map(|rows| Record::all(&rows))
    }

    /// The row `query` selects, if any.
    async fn optional(&mut self, query: Query) -> Result<Option<Record>, DbError> {
        let row = self.statement(async |conn| query.fetch_optional(conn).await.map_err(db_error));
        row.await.map(|row| row.as_ref().map(Record::of))
    }

    /// The IDs `query` selects, as a column.
    async fn ids(&mut self, query: Query) -> Result<Vec<u64>, DbError> {
        self.rows(query)
            .await?
            .iter()
            .map(|row| crate::integer(row, 0).map_err(db_error))
            .collect()
    }

    /// The `COUNT(*)` `query` selects.
    async fn count(&mut self, query: Query) -> Result<u64, DbError> {
        let row = self
            .statement(async |conn| query.fetch_one(conn).await.map_err(db_error))
            .await?;
        crate::integer(&Record::of(&row), 0).map_err(db_error)
    }

    /// The database server's `VERSION()`, read inside the action, as the
    /// Site Health check of the server reads it.
    pub async fn server_version(&mut self) -> Result<String, DbError> {
        let query = self.sql("SELECT VERSION() AS version");
        let row = self
            .statement(async |conn| query.fetch_one(conn).await.map_err(db_error))
            .await?;
        Ok(text(&Record::of(&row), "version"))
    }

    // Posts.

    /// `wp_insert_post()`'s `INSERT`: the new post's ID.
    pub async fn insert_post(&mut self, post: &PostFields) -> Result<u64, DbError> {
        let query = post.bind(self.sql(
            "INSERT INTO {prefix}posts (post_author, post_date, post_date_gmt, post_content, \
             post_content_filtered, post_title, post_excerpt, post_status, post_type, \
             comment_status, ping_status, post_password, post_name, to_ping, pinged, \
             post_modified, post_modified_gmt, post_parent, menu_order, post_mime_type, guid) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        ));
        self.insert(Table::Posts, query).await
    }

    /// `wp_insert_post()`'s `UPDATE` of an existing post.
    pub async fn update_post(&mut self, id: u64, post: &PostFields) -> Result<u64, DbError> {
        let query = post.bind(self.sql(
            "UPDATE {prefix}posts SET post_author = ?, post_date = ?, post_date_gmt = ?, \
             post_content = ?, post_content_filtered = ?, post_title = ?, post_excerpt = ?, \
             post_status = ?, post_type = ?, comment_status = ?, ping_status = ?, \
             post_password = ?, post_name = ?, to_ping = ?, pinged = ?, post_modified = ?, \
             post_modified_gmt = ?, post_parent = ?, menu_order = ?, post_mime_type = ?, \
             guid = ? WHERE ID = ?",
        ));
        self.change(Table::Posts, query.bind(id)).await
    }

    /// The slug `wp_insert_post()` gives a post saved without one.
    pub async fn set_post_name(&mut self, id: u64, name: &[u8]) -> Result<u64, DbError> {
        let query = self.sql("UPDATE {prefix}posts SET post_name = ? WHERE ID = ?");
        self.change(Table::Posts, query.bind(name).bind(id)).await
    }

    /// The GUID `wp_insert_post()` gives a post saved without one.
    pub async fn set_post_guid(&mut self, id: u64, guid: &[u8]) -> Result<u64, DbError> {
        let query = self.sql("UPDATE {prefix}posts SET guid = ? WHERE ID = ?");
        self.change(Table::Posts, query.bind(guid).bind(id)).await
    }

    /// `wp_publish_post()`'s status change.
    pub async fn set_post_status(&mut self, id: u64, status: &str) -> Result<u64, DbError> {
        let query = self.sql("UPDATE {prefix}posts SET post_status = ? WHERE ID = ?");
        self.change(Table::Posts, query.bind(status).bind(id)).await
    }

    /// `wp_update_comment_count_now()`'s `UPDATE`.
    pub async fn set_comment_count(&mut self, id: u64, count: u64) -> Result<u64, DbError> {
        let query = self.sql("UPDATE {prefix}posts SET comment_count = ? WHERE ID = ?");
        self.change(Table::Posts, query.bind(count).bind(id)).await
    }

    /// `wp_delete_post()`: the children of type `post_type` of `parent`
    /// move to `new_parent`.
    pub async fn reparent_posts(
        &mut self,
        parent: u64,
        post_type: &str,
        new_parent: u64,
    ) -> Result<u64, DbError> {
        let query = self.sql(
            "UPDATE {prefix}posts SET post_parent = ? WHERE post_parent = ? AND post_type = ?",
        );
        let query = query.bind(new_parent).bind(parent).bind(post_type);
        self.change(Table::Posts, query).await
    }

    /// `wp_media_attach_action()`'s `UPDATE`: `parent` becomes the parent of
    /// the attachments `ids`; the rows it changed, as `mysqli` counts them.
    pub async fn set_attachments_parent(
        &mut self,
        ids: &[u64],
        parent: u64,
    ) -> Result<u64, DbError> {
        let mut changed = Sql::new(
            "SELECT COUNT(*) FROM {prefix}posts WHERE post_type = 'attachment' \
             AND post_parent != ? AND ID IN (",
        );
        changed.bind(Bind::Int(parent));
        list(&mut changed, ids_or_none(ids));
        let changed = changed.query(&self.writer.prefix);
        let changed = self.count(changed).await?;
        let mut sql = Sql::new(
            "UPDATE {prefix}posts SET post_parent = ? \
             WHERE post_type = 'attachment' AND ID IN (",
        );
        sql.bind(Bind::Int(parent));
        list(&mut sql, ids_or_none(ids));
        let query = sql.query(&self.writer.prefix);
        self.change(Table::Posts, query).await?;
        Ok(changed)
    }

    /// `wp_delete_user()`: the posts of `author` pass to `new_author`.
    pub async fn reassign_posts(&mut self, author: u64, new_author: u64) -> Result<u64, DbError> {
        let query = self.sql("UPDATE {prefix}posts SET post_author = ? WHERE post_author = ?");
        self.change(Table::Posts, query.bind(new_author).bind(author))
            .await
    }

    /// `wp_delete_post()`'s `DELETE`.
    pub async fn delete_post(&mut self, id: u64) -> Result<u64, DbError> {
        let query = self.sql("DELETE FROM {prefix}posts WHERE ID = ?");
        self.change(Table::Posts, query.bind(id)).await
    }

    /// The children of type `post_type` of `parent`, as `wp_delete_post()`
    /// finds a post's revisions.
    pub async fn child_ids(&mut self, parent: u64, post_type: &str) -> Result<Vec<u64>, DbError> {
        let query =
            self.sql("SELECT ID FROM {prefix}posts WHERE post_parent = ? AND post_type = ?");
        self.ids(query.bind(parent).bind(post_type)).await
    }

    /// The author of `post`, none when there is no such post.
    pub async fn post_author(&mut self, post: u64) -> Result<Option<u64>, DbError> {
        let query = self.sql("SELECT post_author FROM {prefix}posts WHERE ID = ? LIMIT 1");
        Ok(self.ids(query.bind(post)).await?.first().copied())
    }

    /// The `comment_count` column of `post`, 0 when there is no such post.
    pub async fn post_comment_count(&mut self, post: u64) -> Result<u64, DbError> {
        let query = self.sql("SELECT comment_count FROM {prefix}posts WHERE ID = ? LIMIT 1");
        Ok(self
            .ids(query.bind(post))
            .await?
            .first()
            .copied()
            .unwrap_or(0))
    }

    /// The cover picture `wp_generate_attachment_metadata()` looks for
    /// before it makes one: the newest attachment of `mime` whose
    /// `_cover_hash` is `hash`.
    pub async fn cover_attachment(
        &mut self,
        hash: &str,
        mime: &[u8],
    ) -> Result<Option<u64>, DbError> {
        let query = self.sql(
            "SELECT p.ID FROM {prefix}posts p INNER JOIN {prefix}postmeta m ON p.ID = m.post_id \
             WHERE m.meta_key = '_cover_hash' AND m.meta_value = ? AND p.post_mime_type = ? \
             AND p.post_type = 'attachment' AND p.post_status = 'inherit' \
             GROUP BY p.ID ORDER BY p.post_date DESC LIMIT 1",
        );
        Ok(self
            .ids(query.bind(hash).bind(mime))
            .await?
            .first()
            .copied())
    }

    // Comments.

    /// `wp_insert_comment()`'s `INSERT`: the new comment's ID.
    pub async fn insert_comment(&mut self, comment: &CommentFields) -> Result<u64, DbError> {
        let query = comment.bind(self.sql(
            "INSERT INTO {prefix}comments (comment_post_ID, comment_author, \
             comment_author_email, comment_author_url, comment_author_IP, comment_date, \
             comment_date_gmt, comment_content, comment_karma, comment_approved, comment_agent, \
             comment_type, comment_parent, user_id) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        ));
        self.insert(Table::Comments, query).await
    }

    /// `wp_update_comment()`'s `UPDATE`.
    pub async fn update_comment(
        &mut self,
        id: u64,
        comment: &CommentFields,
    ) -> Result<u64, DbError> {
        let query = comment.bind(self.sql(
            "UPDATE {prefix}comments SET comment_post_ID = ?, comment_author = ?, \
             comment_author_email = ?, comment_author_url = ?, comment_author_IP = ?, \
             comment_date = ?, comment_date_gmt = ?, comment_content = ?, comment_karma = ?, \
             comment_approved = ?, comment_agent = ?, comment_type = ?, comment_parent = ?, \
             user_id = ? WHERE comment_ID = ?",
        ));
        self.change(Table::Comments, query.bind(id)).await
    }

    /// `wp_comments_personal_data_eraser()`'s `UPDATE`: the comment `id`
    /// by `author`, from `ip`, with nothing else of who wrote it.
    pub async fn anonymize_comment(
        &mut self,
        id: u64,
        author: &str,
        ip: &[u8],
    ) -> Result<u64, DbError> {
        let query = self.sql(
            "UPDATE {prefix}comments SET comment_agent = '', comment_author = ?, \
             comment_author_email = '', comment_author_IP = ?, comment_author_url = '', \
             user_id = 0 WHERE comment_ID = ?",
        );
        self.change(Table::Comments, query.bind(author).bind(ip).bind(id))
            .await
    }

    /// `wp_set_comment_status()`'s `UPDATE`.
    pub async fn set_comment_status(&mut self, id: u64, status: &str) -> Result<u64, DbError> {
        let query =
            self.sql("UPDATE {prefix}comments SET comment_approved = ? WHERE comment_ID = ?");
        self.change(Table::Comments, query.bind(status).bind(id))
            .await
    }

    /// `wp_untrash_post_comments()`: the status of the comments `ids`.
    pub async fn set_comments_status(&mut self, ids: &[u64], status: &str) -> Result<u64, DbError> {
        let mut sql =
            Sql::new("UPDATE {prefix}comments SET comment_approved = ? WHERE comment_ID IN (");
        sql.bind(Bind::Text(status.to_string()));
        list(&mut sql, ids_or_none(ids));
        let query = sql.query(&self.writer.prefix);
        self.change(Table::Comments, query).await
    }

    /// `wp_trash_post_comments()`: every comment of `post` trashed with it.
    pub async fn trash_post_comments(&mut self, post: u64) -> Result<u64, DbError> {
        let query = self.sql(
            "UPDATE {prefix}comments SET comment_approved = 'post-trashed' \
             WHERE comment_post_ID = ?",
        );
        self.change(Table::Comments, query.bind(post)).await
    }

    /// `wp_delete_comment()`: the replies to `parent` move to `new_parent`.
    pub async fn reparent_comments(
        &mut self,
        parent: u64,
        new_parent: u64,
    ) -> Result<u64, DbError> {
        let query =
            self.sql("UPDATE {prefix}comments SET comment_parent = ? WHERE comment_parent = ?");
        self.change(Table::Comments, query.bind(new_parent).bind(parent))
            .await
    }

    /// `wp_delete_comment()`'s `DELETE`.
    pub async fn delete_comment(&mut self, id: u64) -> Result<u64, DbError> {
        let query = self.sql("DELETE FROM {prefix}comments WHERE comment_ID = ?");
        self.change(Table::Comments, query.bind(id)).await
    }

    /// The comments of `post`, newest ID first, as `wp_delete_post()`
    /// deletes them.
    pub async fn post_comment_ids(&mut self, post: u64) -> Result<Vec<u64>, DbError> {
        let query = self.sql(
            "SELECT comment_ID FROM {prefix}comments WHERE comment_post_ID = ? \
             ORDER BY comment_ID DESC",
        );
        self.ids(query.bind(post)).await
    }

    /// `get_comment()`: the comment `id`, as the action sees it.
    pub async fn comment(&mut self, id: u64) -> Result<Option<CommentFields>, DbError> {
        self.comment_row(id, "").await
    }

    /// Read the last committed status under the row lock so two moderators
    /// cannot both announce the same approval.
    pub async fn comment_for_update(&mut self, id: u64) -> Result<Option<CommentFields>, DbError> {
        let comment = self.comment_row(id, " FOR UPDATE").await?;
        self.held |= comment.is_some();
        Ok(comment)
    }

    async fn comment_row(
        &mut self,
        id: u64,
        lock: &'static str,
    ) -> Result<Option<CommentFields>, DbError> {
        let mut sql = Sql::new(
            "SELECT comment_post_ID, comment_author, comment_author_email, comment_author_url, \
             comment_author_IP, comment_content, comment_karma, comment_approved, comment_agent, \
             comment_type, comment_parent, user_id",
        );
        crate::date_column(&mut sql, "comment_date");
        crate::date_column(&mut sql, "comment_date_gmt");
        sql.push(" FROM {prefix}comments WHERE comment_ID = ?");
        sql.bind(Bind::Int(id));
        sql.push(lock);
        let row = self.optional(sql.query(&self.writer.prefix)).await?;
        Ok(row.map(|row| CommentFields::read(&row)))
    }

    /// `get_page_of_comment()` counts earlier top level comments, approved
    /// or held for this commenter. Its `type=all` includes notes and
    /// reactions, but the plugin's `comments_clauses` still applies.
    pub async fn comments_before(
        &mut self,
        post: u64,
        date_gmt: &str,
        unapproved: Option<Unapproved<'_>>,
    ) -> Result<u64, DbError> {
        let mut sql = Sql::new(
            "SELECT COUNT(*) FROM {prefix}comments WHERE comment_post_ID = ? \
             AND comment_parent = 0 AND comment_date_gmt < ? AND comment_type NOT IN ({private}) \
             AND (comment_approved = '1'",
        )
        .and(post)
        .and(date_gmt);
        match unapproved {
            None => {}
            Some(Unapproved::User(user)) => {
                sql.push(" OR (user_id = ? AND comment_approved = '0')");
                sql.bind(Bind::Int(user));
            }
            Some(Unapproved::Email(email)) => {
                sql.push(" OR (comment_author_email = ? AND comment_approved = '0')");
                sql.bind(Bind::Bytes(email.to_vec()));
            }
        }
        sql.push(")");
        self.writer.site.expand(&mut sql);
        self.count(sql.query(&self.writer.prefix)).await
    }

    /// `wp_allow_comment()`'s duplicate: a comment not in the trash with
    /// the same post, parent, author, email (unless `email` is `None`) and
    /// content.
    pub async fn duplicate_comment(
        &mut self,
        (post, parent): (u64, u64),
        author: &[u8],
        email: Option<&[u8]>,
        content: &[u8],
    ) -> Result<Option<u64>, DbError> {
        if !queried(&[author, email.unwrap_or_default(), content]) {
            return Ok(None);
        }
        let query = match email {
            Some(email) => self
                .sql(
                    "SELECT comment_ID FROM {prefix}comments WHERE comment_post_ID = ? \
                     AND comment_parent = ? AND comment_approved != 'trash' \
                     AND ( comment_author = ? AND comment_author_email = ? ) \
                     AND comment_content = ? LIMIT 1",
                )
                .bind(post)
                .bind(parent)
                .bind(author)
                .bind(email),
            None => self
                .sql(
                    "SELECT comment_ID FROM {prefix}comments WHERE comment_post_ID = ? \
                     AND comment_parent = ? AND comment_approved != 'trash' \
                     AND ( comment_author = ? ) AND comment_content = ? LIMIT 1",
                )
                .bind(post)
                .bind(parent)
                .bind(author),
        };
        Ok(self.ids(query.bind(content)).await?.first().copied())
    }

    /// `check_comment()`: whether the user `user` has an approved comment.
    pub async fn user_has_approved_comment(&mut self, user: u64) -> Result<bool, DbError> {
        let query = self.sql(
            "SELECT comment_ID FROM {prefix}comments WHERE user_id = ? \
             AND comment_approved = '1' LIMIT 1",
        );
        Ok(!self.ids(query.bind(user)).await?.is_empty())
    }

    /// `check_comment()`: whether `author` with `email` has an approved
    /// comment.
    pub async fn author_has_approved_comment(
        &mut self,
        author: &[u8],
        email: &[u8],
    ) -> Result<bool, DbError> {
        if !queried(&[author, email]) {
            return Ok(false);
        }
        let query = self.sql(
            "SELECT comment_ID FROM {prefix}comments WHERE comment_author = ? \
             AND comment_author_email = ? AND comment_approved = '1' LIMIT 1",
        );
        Ok(!self.ids(query.bind(author).bind(email)).await?.is_empty())
    }

    /// `wp_check_comment_flood()`: the latest `comment_date_gmt` since
    /// `since` of the comments by the user `user` (by the IP address `ip`
    /// when logged out) or by `email`.
    pub async fn last_comment_date(
        &mut self,
        since: &str,
        (user, ip): (u64, &[u8]),
        email: &[u8],
    ) -> Result<Option<String>, DbError> {
        if !queried(&[ip, email]) {
            return Ok(None);
        }
        let mut sql = Sql::new("SELECT ");
        Engine::date_text(&mut sql, "comment_date_gmt");
        sql.push(" AS last");
        sql.bind(Bind::Text(since.to_string()));
        if user == 0 {
            sql.push(
                " FROM {prefix}comments WHERE comment_date_gmt >= ? \
                 AND ( comment_author_IP = ? OR comment_author_email = ? )",
            );
            sql.bind(Bind::Bytes(ip.to_vec()));
        } else {
            sql.push(
                " FROM {prefix}comments WHERE comment_date_gmt >= ? \
                 AND ( user_id = ? OR comment_author_email = ? )",
            );
            sql.bind(Bind::Int(user));
        }
        sql.push(" ORDER BY comment_date_gmt DESC LIMIT 1");
        sql.bind(Bind::Bytes(email.to_vec()));
        let row = self.optional(sql.query(&self.writer.prefix)).await?;
        Ok(row.map(|row| text(&row, "last")))
    }

    /// The approved and held notes replying to `parent`, newest first, as
    /// `wp_trash_comment()` finds a note's replies.
    pub async fn child_note_ids(&mut self, parent: u64) -> Result<Vec<u64>, DbError> {
        let query = self.sql(
            "SELECT comment_ID FROM {prefix}comments WHERE comment_parent = ? \
             AND comment_type = 'note' AND ( comment_approved = '0' OR comment_approved = '1' ) \
             ORDER BY comment_date_gmt DESC",
        );
        self.ids(query.bind(parent)).await
    }

    /// Whether a note or reaction of any status replies to `parent`, as
    /// `_wp_check_comment_target_post()` (7.2) counts a note's.
    pub async fn has_note_children(&mut self, parent: u64) -> Result<bool, DbError> {
        let query = self.sql(
            "SELECT comment_ID FROM {prefix}comments WHERE comment_parent = ? \
             AND comment_type IN ('note', 'reaction') LIMIT 1",
        );
        Ok(!self.ids(query.bind(parent)).await?.is_empty())
    }

    /// The reactions to `parent`, newest first: the approved ones, as
    /// `wp_trash_comment()` finds a note's reactions, or those of every
    /// status, as `wp_delete_comment()` does.
    pub async fn reaction_ids(
        &mut self,
        parent: u64,
        approved_only: bool,
    ) -> Result<Vec<u64>, DbError> {
        let mut sql = Sql::new(
            "SELECT comment_ID FROM {prefix}comments WHERE comment_parent = ? \
             AND comment_type = 'reaction'",
        );
        sql.bind(Bind::Int(parent));
        if approved_only {
            sql.push(" AND comment_approved = '1'");
        }
        sql.push(" ORDER BY comment_date_gmt DESC");
        self.ids(sql.query(&self.writer.prefix)).await
    }

    /// `wp_update_comment_count_now()`'s count: the approved comments of
    /// `post`, notes and reactions left out.
    pub async fn approved_comment_count(&mut self, post: u64) -> Result<u64, DbError> {
        let query = self.sql(
            "SELECT COUNT(*) FROM {prefix}comments WHERE comment_post_ID = ? \
             AND comment_approved = '1' AND comment_type NOT IN ( 'note', 'reaction' )",
        );
        self.count(query.bind(post)).await
    }

    /// `wp_notify_moderator()` counts every held comment directly, including
    /// types omitted by `WP_Comment_Query`.
    pub async fn comments_waiting(&mut self) -> Result<u64, DbError> {
        let query = self.sql("SELECT COUNT(*) FROM {prefix}comments WHERE comment_approved = '0'");
        self.count(query).await
    }

    /// `get_comment_count( $post )` counts approved, held, spam, trashed and
    /// post-trashed comments for one post or all posts (0). All five queries
    /// use the same set of hidden types.
    pub async fn comment_counts(&mut self, post: u64) -> Result<[u64; 5], DbError> {
        let mut sql = Sql::new(
            "SELECT COUNT(*) FROM {prefix}comments WHERE comment_approved = ? \
             AND comment_type NOT IN ({hidden}) AND ( ? = 0 OR comment_post_ID = ? )",
        );
        self.writer.site.expand(&mut sql);
        let mut counts = [0; 5];
        let statuses = ["1", "0", "spam", "trash", "post-trashed"];
        for (count, status) in counts.iter_mut().zip(statuses) {
            let query = sql.clone().query(&self.writer.prefix);
            *count = self.count(query.bind(status).bind(post).bind(post)).await?;
        }
        Ok(counts)
    }

    /// `edit_comment()` finds one level of replies to `parents` of any
    /// status, excluding notes, reactions and private types.
    pub async fn comment_child_ids(&mut self, parents: &[u64]) -> Result<Vec<u64>, DbError> {
        let mut sql = Sql::new(
            "SELECT comment_ID FROM {prefix}comments WHERE comment_type NOT IN ({hidden}) \
             AND comment_parent IN (",
        );
        list(&mut sql, parents.iter().copied().map(Bind::Int));
        self.writer.site.expand(&mut sql);
        let query = sql.query(&self.writer.prefix);
        self.ids(query).await
    }

    /// The comments Empty Spam and Empty Trash delete: of `status`, older
    /// than `before`, both compared as `edit-comments.php`'s text.
    pub async fn comment_ids_before(
        &mut self,
        status: &str,
        before: &str,
    ) -> Result<Vec<u64>, DbError> {
        let query = self.sql(
            "SELECT comment_ID FROM {prefix}comments \
             WHERE comment_approved = ? AND ? > comment_date_gmt",
        );
        self.ids(query.bind(status).bind(before)).await
    }

    // Users.

    /// `wp_insert_user()`'s `INSERT` of a new user `login`: its ID.
    pub async fn insert_user(&mut self, login: &[u8], user: &UserFields) -> Result<u64, DbError> {
        let query = user.bind(self.sql(
            "INSERT INTO {prefix}users (user_pass, user_nicename, user_email, user_url, \
             user_registered, user_activation_key, display_name, user_login) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        ));
        self.insert(Table::Users, query.bind(login)).await
    }

    /// `wp_insert_user()`'s `UPDATE` of an existing user.
    pub async fn update_user(&mut self, id: u64, user: &UserFields) -> Result<u64, DbError> {
        let query = user.bind(self.sql(
            "UPDATE {prefix}users SET user_pass = ?, user_nicename = ?, user_email = ?, \
             user_url = ?, user_registered = ?, user_activation_key = ?, display_name = ? \
             WHERE ID = ?",
        ));
        self.change(Table::Users, query.bind(id)).await
    }

    /// `wp_signon()`'s `$wpdb->update()`: user `id`'s `user_activation_key`
    /// emptied, with no other column or hook.
    pub async fn clear_activation_key(&mut self, id: u64) -> Result<u64, DbError> {
        let query = self.sql("UPDATE {prefix}users SET user_activation_key = '' WHERE ID = ?");
        self.change(Table::Users, query.bind(id)).await
    }

    /// `wp_insert_user()`'s `UPDATE` of a user whose other columns stay as
    /// stored (`get_password_reset_key()`): `user_activation_key` set to
    /// `key`, which no page shows, so it empties no page cache.
    pub async fn set_activation_key(&mut self, id: u64, key: &str) -> Result<u64, DbError> {
        let query = self.sql("UPDATE {prefix}users SET user_activation_key = ? WHERE ID = ?");
        self.changes.unseen(Table::Users);
        let done = self.execute(Table::Users, query.bind(key).bind(id)).await;
        done.map(|done| done.rows_affected())
    }

    /// A login change as the Change Username plugin makes it: `user_login`
    /// from `old` to `new`, `display_name` to `new` and `user_nicename` to
    /// `nicename` where they equal `old`, each as the column's collation
    /// compares.
    pub async fn rename_user(
        &mut self,
        id: u64,
        old: &[u8],
        (new, nicename): (&[u8], &[u8]),
    ) -> Result<(), DbError> {
        let statements = [
            (
                "UPDATE {prefix}users SET user_login = ? WHERE ID = ? AND user_login = ?",
                new,
            ),
            (
                "UPDATE {prefix}users SET user_nicename = ? WHERE ID = ? AND user_nicename = ?",
                nicename,
            ),
            (
                "UPDATE {prefix}users SET display_name = ? WHERE ID = ? AND display_name = ?",
                new,
            ),
        ];
        for (statement, value) in statements {
            let query = self.sql(statement).bind(value).bind(id).bind(old);
            self.change(Table::Users, query).await?;
        }
        Ok(())
    }

    /// `get_userdata()`: the user's login and the columns `wp_insert_user()`
    /// writes.
    pub async fn user(&mut self, id: u64) -> Result<Option<(Vec<u8>, UserFields)>, DbError> {
        let mut sql =
            Sql::new("SELECT user_login, user_pass, user_nicename, user_email, user_url, ");
        Engine::date_text(&mut sql, "user_registered");
        sql.push(
            " AS registered, user_activation_key, display_name FROM {prefix}users WHERE ID = ?",
        );
        sql.bind(Bind::Int(id));
        let row = self.optional(sql.query(&self.writer.prefix)).await?;
        row.map_or(Ok(None), |row| {
            let mut c = Columns::new(&row);
            let login = c.bytes("user_login");
            let fields = UserFields {
                pass: c.text("user_pass"),
                nicename: c.bytes("user_nicename"),
                email: c.bytes("user_email"),
                url: c.bytes("user_url"),
                registered: c.text("registered"),
                activation_key: c.text("user_activation_key"),
                display_name: c.bytes("display_name"),
            };
            c.finish(Some((login, fields)))
        })
    }

    /// `get_user_by( 'login' )`'s lookup.
    pub async fn user_id_by_login(&mut self, login: &[u8]) -> Result<Option<u64>, DbError> {
        let query = self.sql("SELECT ID FROM {prefix}users WHERE user_login = ? LIMIT 1");
        Ok(self.ids(query.bind(login)).await?.into_iter().next())
    }

    /// `wp_insert_user()`'s check: a user other than `login` holding
    /// `nicename`.
    pub async fn nicename_owner(
        &mut self,
        nicename: &[u8],
        login: &[u8],
    ) -> Result<Option<u64>, DbError> {
        let query = self.sql(
            "SELECT ID FROM {prefix}users WHERE user_nicename = ? AND user_login != ? LIMIT 1",
        );
        let nicename = String::from_utf8_lossy(nicename);
        let ids = self.ids(query.bind(nicename.as_ref()).bind(login)).await?;
        Ok(ids.into_iter().next())
    }

    /// `wp_update_user_counts()`'s count of users.
    pub async fn user_count(&mut self) -> Result<u64, DbError> {
        self.count(self.sql("SELECT COUNT(ID) FROM {prefix}users"))
            .await
    }

    /// `wp_delete_user()`: the posts of `author` of any of `types`.
    pub async fn author_post_ids_of_types(
        &mut self,
        author: u64,
        types: &[&str],
    ) -> Result<Vec<u64>, DbError> {
        let mut sql =
            Sql::new("SELECT ID FROM {prefix}posts WHERE post_author = ? AND post_type IN (");
        sql.bind(Bind::Int(author));
        list(&mut sql, types.iter().map(|t| Bind::Text((*t).to_string())));
        let query = sql.query(&self.writer.prefix);
        self.ids(query).await
    }

    /// `wp_delete_user()`: the links of `owner`.
    pub async fn owner_link_ids(&mut self, owner: u64) -> Result<Vec<u64>, DbError> {
        let query = self.sql("SELECT link_id FROM {prefix}links WHERE link_owner = ?");
        self.ids(query.bind(owner)).await
    }

    /// `get_user_by( 'email', $email )`'s user.
    pub async fn user_id_by_email(&mut self, email: &[u8]) -> Result<Option<u64>, DbError> {
        if !queried(&[email]) {
            return Ok(None);
        }
        let query = self.sql("SELECT ID FROM {prefix}users WHERE user_email = ? LIMIT 1");
        Ok(self.ids(query.bind(email)).await?.first().copied())
    }

    /// `wp_delete_link()`'s `DELETE`.
    pub async fn delete_link(&mut self, id: u64) -> Result<u64, DbError> {
        let query = self.sql("DELETE FROM {prefix}links WHERE link_id = ?");
        self.change(Table::Links, query.bind(id)).await
    }

    /// `wp_delete_user()`: the links of `owner` pass to `new_owner`.
    pub async fn reassign_links(&mut self, owner: u64, new_owner: u64) -> Result<u64, DbError> {
        let query = self.sql("UPDATE {prefix}links SET link_owner = ? WHERE link_owner = ?");
        self.change(Table::Links, query.bind(new_owner).bind(owner))
            .await
    }

    /// `wp_delete_user()`'s `DELETE`.
    pub async fn delete_user(&mut self, id: u64) -> Result<u64, DbError> {
        let query = self.sql("DELETE FROM {prefix}users WHERE ID = ?");
        self.change(Table::Users, query.bind(id)).await
    }

    // Extensions' own tables (ADR 0025).

    /// The first of `own` whose table, `{prefix}{name}`, would be a core
    /// table of another installation in the database: one whose `{x}options`
    /// and `{x}posts` exist for the part `x` of `name` before a core name.
    pub async fn other_installation(&mut self, own: &[String]) -> Result<Option<String>, DbError> {
        for name in own {
            let leading = Table::ALL
                .iter()
                .filter_map(|table| name.strip_suffix(table.name()));
            for x in leading.filter(|x| !x.is_empty()) {
                let prefix = self.prefix();
                let query = sqlx::query(
                    "SELECT COUNT(*) FROM information_schema.TABLES \
                     WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME IN (?, ?)",
                )
                .bind(format!("{prefix}{x}options"))
                .bind(format!("{prefix}{x}posts"));
                if self.count(query).await? == 2 {
                    return Ok(Some(name.clone()));
                }
            }
        }
        Ok(None)
    }

    // Options.

    /// `add_option()`: inserts the option, or replaces it if it exists.
    pub async fn add_option(
        &mut self,
        name: &str,
        value: &[u8],
        autoload: &str,
    ) -> Result<u64, DbError> {
        let mut sql = Sql::new(
            "INSERT INTO {prefix}options (option_name, option_value, autoload) VALUES (?, ?, ?)",
        );
        sql.bind(Bind::Text(name.to_string()));
        sql.bind(Bind::Bytes(value.to_vec()));
        sql.bind(Bind::Text(autoload.to_string()));
        Engine::insert_or_update(&mut sql, &["option_name", "option_value", "autoload"]);
        let query = sql.query(&self.writer.prefix);
        self.change_named(Named::Option(name), query).await
    }

    /// `update_option()` keeping the option's autoload.
    pub async fn update_option(&mut self, name: &str, value: &[u8]) -> Result<u64, DbError> {
        let query = self.sql("UPDATE {prefix}options SET option_value = ? WHERE option_name = ?");
        self.change_named(Named::Option(name), query.bind(value).bind(name))
            .await
    }

    /// `update_option()` with a new autoload.
    pub async fn update_option_autoload(
        &mut self,
        name: &str,
        value: &[u8],
        autoload: &str,
    ) -> Result<u64, DbError> {
        let query = self
            .sql("UPDATE {prefix}options SET option_value = ?, autoload = ? WHERE option_name = ?");
        let query = query.bind(value).bind(autoload).bind(name);
        self.change_named(Named::Option(name), query).await
    }

    /// `delete_option()`'s `DELETE`.
    pub async fn delete_option(&mut self, name: &str) -> Result<u64, DbError> {
        let query = self.sql("DELETE FROM {prefix}options WHERE option_name = ?");
        self.change_named(Named::Option(name), query.bind(name))
            .await
    }

    /// The stored name, bytes and autoload after the before-save action.
    /// Lock the row through the write because the driver counts matched rows.
    pub async fn option_for_update(
        &mut self,
        name: &str,
    ) -> Result<Option<(String, Vec<u8>, String)>, DbError> {
        let query = self.sql(
            "SELECT option_name, option_value, autoload FROM {prefix}options \
             WHERE option_name = ? FOR UPDATE",
        );
        let row = self.optional(query.bind(name)).await?;
        // Read committed locks no row that is not there.
        self.held |= row.is_some();
        row.map(|row| {
            let mut c = Columns::new(&row);
            let name = c.text("option_name");
            let value = c.bytes("option_value");
            let autoload = c.text("autoload");
            c.finish((name, value, autoload))
        })
        .transpose()
    }

    /// `get_option()`'s value of option `name`, read inside the action.
    pub async fn option_value(&mut self, name: &str) -> Result<Option<Vec<u8>>, DbError> {
        let query =
            self.sql("SELECT option_value FROM {prefix}options WHERE option_name = ? LIMIT 1");
        let row = self.optional(query.bind(name)).await?;
        row.map(|row| {
            let mut c = Columns::new(&row);
            let value = c.bytes("option_value");
            c.finish(value)
        })
        .transpose()
    }

    /// A transient's autoload and value, and its timeout's value, read by
    /// one statement so they are one consistent snapshot, as WordPress's
    /// `wp_prime_option_caches()` reads them; none for a missing row.
    pub async fn option_pair(
        &mut self,
        option: &str,
        timeout: &str,
    ) -> Result<OptionPair, DbError> {
        let query = self.sql(OPTION_PAIR);
        let rows = self.rows(query.bind(option).bind(timeout)).await?;
        Ok(option_pair(&rows, option, timeout))
    }

    /// The names and values of the options whose names start with `prefix`,
    /// in name order, as `delete_site_transient()`'s callers look for them.
    pub async fn options_starting(
        &mut self,
        prefix: &str,
    ) -> Result<Vec<(String, Vec<u8>)>, DbError> {
        let length = i64::try_from(prefix.len()).unwrap_or_default();
        let query = self.sql(
            "SELECT option_name, option_value FROM {prefix}options WHERE LEFT(option_name, ?) = ? ORDER BY option_name",
        );
        let rows = self.rows(query.bind(length).bind(prefix)).await?;
        rows.iter()
            .map(|row| Ok((text(row, "option_name"), bytes(row, "option_value"))))
            .collect()
    }

    /// The autoload of option `name`, as `update_option()` reads it.
    pub async fn option_autoload(&mut self, name: &str) -> Result<Option<String>, DbError> {
        let query = self.sql("SELECT autoload FROM {prefix}options WHERE option_name = ? LIMIT 1");
        let row = self.optional(query.bind(name)).await?;
        Ok(row.map(|row| text(&row, "autoload")))
    }
}

/// The columns of a post `wp_insert_post()` writes.
#[derive(Clone, Debug)]
pub struct PostFields {
    /// `post_author`.
    pub author: u64,
    /// `post_date`, `YYYY-MM-DD hh:mm:ss`.
    pub date: String,
    /// `post_date_gmt`.
    pub date_gmt: String,
    /// `post_content`.
    pub content: Vec<u8>,
    /// `post_content_filtered`.
    pub content_filtered: Vec<u8>,
    /// `post_title`.
    pub title: Vec<u8>,
    /// `post_excerpt`.
    pub excerpt: Vec<u8>,
    /// `post_status`.
    pub status: String,
    /// `post_type`.
    pub post_type: String,
    /// `comment_status`.
    pub comment_status: String,
    /// `ping_status`.
    pub ping_status: String,
    /// `post_password`.
    pub password: Vec<u8>,
    /// `post_name`.
    pub name: Vec<u8>,
    /// `to_ping`.
    pub to_ping: Vec<u8>,
    /// `pinged`.
    pub pinged: Vec<u8>,
    /// `post_modified`.
    pub modified: String,
    /// `post_modified_gmt`.
    pub modified_gmt: String,
    /// `post_parent`.
    pub parent: u64,
    /// `menu_order`.
    pub menu_order: i64,
    /// `post_mime_type`.
    pub mime_type: String,
    /// `guid`.
    pub guid: Vec<u8>,
}

/// Whose held comments a comment query adds to the approved ones.
#[derive(Clone, Copy, Debug)]
pub enum Unapproved<'a> {
    /// The comments of this user.
    User(u64),
    /// The comments of the author with this email.
    Email(&'a [u8]),
}

impl PostFields {
    fn bind(&self, query: Query) -> Query {
        query
            .bind(self.author)
            .bind(&self.date)
            .bind(&self.date_gmt)
            .bind(&self.content)
            .bind(&self.content_filtered)
            .bind(&self.title)
            .bind(&self.excerpt)
            .bind(&self.status)
            .bind(&self.post_type)
            .bind(&self.comment_status)
            .bind(&self.ping_status)
            .bind(&self.password)
            .bind(&self.name)
            .bind(&self.to_ping)
            .bind(&self.pinged)
            .bind(&self.modified)
            .bind(&self.modified_gmt)
            .bind(self.parent)
            .bind(self.menu_order)
            .bind(&self.mime_type)
            .bind(&self.guid)
    }
}

/// The columns of a comment `wp_insert_comment()` and
/// `wp_update_comment()` write.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommentFields {
    /// `comment_post_ID`.
    pub post_id: u64,
    /// `comment_author`.
    pub author: Vec<u8>,
    /// `comment_author_email`.
    pub author_email: Vec<u8>,
    /// `comment_author_url`.
    pub author_url: Vec<u8>,
    /// `comment_author_IP`.
    pub author_ip: Vec<u8>,
    /// `comment_date`, `YYYY-MM-DD hh:mm:ss`.
    pub date: String,
    /// `comment_date_gmt`.
    pub date_gmt: String,
    /// `comment_content`.
    pub content: Vec<u8>,
    /// `comment_karma`.
    pub karma: i64,
    /// `comment_approved`: `0`, `1`, `spam`, `trash` and so on.
    pub approved: String,
    /// `comment_agent`.
    pub agent: Vec<u8>,
    /// `comment_type`.
    pub comment_type: String,
    /// `comment_parent`.
    pub parent: u64,
    /// `user_id`.
    pub user_id: u64,
}

impl CommentFields {
    fn read(row: &Record) -> CommentFields {
        let number = |name: &str| crate::integer(row, name).unwrap_or_default();
        CommentFields {
            post_id: number("comment_post_ID"),
            author: bytes(row, "comment_author"),
            author_email: bytes(row, "comment_author_email"),
            author_url: bytes(row, "comment_author_url"),
            author_ip: bytes(row, "comment_author_IP"),
            date: text(row, "comment_date_text"),
            date_gmt: text(row, "comment_date_gmt_text"),
            content: bytes(row, "comment_content"),
            karma: crate::integer(row, "comment_karma").unwrap_or_default(),
            approved: text(row, "comment_approved"),
            agent: bytes(row, "comment_agent"),
            comment_type: text(row, "comment_type"),
            parent: number("comment_parent"),
            user_id: number("user_id"),
        }
    }

    fn bind(&self, query: Query) -> Query {
        query
            .bind(self.post_id)
            .bind(&self.author)
            .bind(&self.author_email)
            .bind(&self.author_url)
            .bind(&self.author_ip)
            .bind(&self.date)
            .bind(&self.date_gmt)
            .bind(&self.content)
            .bind(self.karma)
            .bind(&self.approved)
            .bind(&self.agent)
            .bind(&self.comment_type)
            .bind(self.parent)
            .bind(self.user_id)
    }
}

/// The columns of a user `wp_insert_user()` writes, but the login, which
/// only an insert writes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UserFields {
    /// `user_pass`, the password hash.
    pub pass: String,
    /// `user_nicename`.
    pub nicename: Vec<u8>,
    /// `user_email`.
    pub email: Vec<u8>,
    /// `user_url`.
    pub url: Vec<u8>,
    /// `user_registered`, `YYYY-MM-DD hh:mm:ss`.
    pub registered: String,
    /// `user_activation_key`.
    pub activation_key: String,
    /// `display_name`.
    pub display_name: Vec<u8>,
}

impl UserFields {
    fn bind(&self, query: Query) -> Query {
        query
            .bind(&self.pass)
            .bind(&self.nicename)
            .bind(&self.email)
            .bind(&self.url)
            .bind(&self.registered)
            .bind(&self.activation_key)
            .bind(&self.display_name)
    }
}

#[cfg(test)]
pub(crate) mod tests;
