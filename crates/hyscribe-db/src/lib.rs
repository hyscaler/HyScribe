// SPDX-License-Identifier: AGPL-3.0-or-later

//! Access to a WordPress database (M1.3, ADR 0003).
//!
//! - **Read only reads.** [`Db`] puts every connection in a read only
//!   transaction mode, as the read only user when `.env` names one.
//! - **Gated writes.** Only a [`Writer`], which exists in primary mode
//!   only, writes, one transaction per action (ADRs 0010 and 0012).
//! - **No string-built SQL.** Queries are fixed text; only the table prefix
//!   is inserted, and `Prefix` admits nothing but `[A-Za-z0-9_]`. Values
//!   are always bound parameters.
//! - **Bytes, not text.** Text columns are read as bytes, so content is
//!   never re-encoded whatever the site's charset.
//! - **Portable SQL.** Queries are standard SQL; what is not portable is
//!   written by the engine's [`Dialect`] (ADR 0014).

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use hyscribe_config::{Database, Prefix};
use hyscribe_model::{
    COMMENT_ORDERBY, CalendarMonth, Clause, Comment, Comparison, Credentials, DateCheck,
    DateColumn, DateCompare, DateCount, DateTest, DateUnit, Group, MetaCast, MetaClause,
    MetaCompare, MetaTest, OrderBy, Period, Post, PostQuery, StatusFilter, Term, TermOfObject,
    TermOrder, TermQuery, TermTest, TimeCondition, USER_ORDERBY, USER_SEARCH_COLUMNS, User,
    UserField,
};
use hyscribe_sqlcheck::CheckedStatement;
use hyscribe_sqlcheck::clauses::{
    Clauses, CommentColumn, CommentLimits, Compare, JoinKind, Operand, Ref, Scalar,
};

pub use dialect::Connection;
use dialect::{Access, DatePart, Dialect};
use record::{Index, Record};
use write::Metadata;

/// The engine's dialect: MySQL and MariaDB, the only one for now.
type Engine = dialect::MySql;
type Backend = <Engine as Dialect>::Backend;
type Row = <Backend as sqlx::Database>::Row;

/// A meta row: (object, key, value).
pub type PostMeta = (u64, Vec<u8>, Option<Vec<u8>>);
/// A term of an object: (object, taxonomy, term).
pub type ObjectTerm = (u64, String, Term);

/// Puts the table prefix into SQL: the only SQL this crate builds.
trait PrefixSql {
    /// `query` with every `{prefix}` replaced. `query` is a literal and the
    /// prefix cannot hold SQL syntax, so the result is safe.
    fn sql(&self, query: &'static str) -> sqlx::AssertSqlSafe<String>;

    /// The same for SQL that [`Sql`] joined from fixed fragments only.
    fn sql_from_fragments(&self, query: String) -> sqlx::AssertSqlSafe<String>;
}

impl PrefixSql for Prefix {
    fn sql(&self, query: &'static str) -> sqlx::AssertSqlSafe<String> {
        #[cfg(test)]
        tests::emitted(query);
        self.sql_from_fragments(query.to_string())
    }

    fn sql_from_fragments(&self, query: String) -> sqlx::AssertSqlSafe<String> {
        sqlx::AssertSqlSafe(query.replace("{prefix}", self.as_str()))
    }
}

/// Why a database call failed. Messages never contain the password.
#[derive(Clone, Debug)]
pub struct DbError(String);

impl DbError {
    /// A read not made, as the request it is for ran out of time.
    pub fn out_of_time() -> DbError {
        DbError("the request ran out of time".into())
    }
}

impl fmt::Display for DbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for DbError {}

fn db_error(err: sqlx::Error) -> DbError {
    DbError(err.to_string())
}

/// `date` as text, named `<date>_text`: under the column's own name, an
/// `ORDER BY` of the column would sort the text instead, past its index.
fn date_column(sql: &mut Sql, date: &'static str) {
    sql.push(", ");
    Engine::date_text(sql, date);
    sql.push(" AS ");
    sql.push(date);
    sql.push("_text");
}

/// `SELECT` the `{prefix}comments` columns [`Comment`] reads, then `rest`.
fn select_comments(rest: &'static str) -> Sql {
    select_comments_with("", rest)
}

/// [`select_comments`]'s columns with `extra` ones before them, for a
/// reader that takes a column [`Comment`] does not hold.
fn select_comments_with(extra: &'static str, rest: &'static str) -> Sql {
    let mut sql = Sql::new(
        "SELECT comment_ID, comment_post_ID, comment_author, comment_author_email, \
         comment_author_url, comment_author_IP, comment_content, comment_type, comment_parent, \
         user_id",
    );
    sql.push(extra);
    date_column(&mut sql, "comment_date");
    date_column(&mut sql, "comment_date_gmt");
    sql.push(rest);
    sql
}

/// `SELECT` the `{prefix}posts` columns [`Post`] reads, then `rest`.
fn select_posts(rest: &'static str) -> Sql {
    let mut sql = Sql::new(
        "SELECT ID, post_author, post_content, post_title, post_excerpt, post_status, \
         post_password, post_name, post_parent, guid, post_type, post_mime_type, comment_count, \
         comment_status, ping_status",
    );
    for date in [
        "post_date",
        "post_date_gmt",
        "post_modified",
        "post_modified_gmt",
    ] {
        date_column(&mut sql, date);
    }
    sql.push(", ");
    Engine::integer(&mut sql, |sql| sql.push("menu_order"));
    sql.push(" AS menu_order_int");
    sql.push(rest);
    sql
}

/// The posts of `types` named one of `names`, in `get_page_by_path()`'s
/// order: published first, then any but a draft, a pending or an auto draft.
fn named_sql(names: &[Vec<u8>], types: &[&str]) -> Sql {
    let mut sql = select_posts(" FROM {prefix}posts WHERE post_type IN (");
    list(&mut sql, types.iter().map(|t| Bind::Text((*t).to_string())));
    sql.push(" AND post_name IN (");
    list(
        &mut sql,
        std::iter::once(Bind::Text(String::new())).chain(
            names
                .iter()
                .map(|n| Bind::Text(String::from_utf8_lossy(n).into_owned())),
        ),
    );
    sql.push(
        " ORDER BY post_status = 'publish' DESC, \
         post_status IN ('draft', 'pending', 'auto-draft') ASC, ID ASC",
    );
    sql
}

/// The columns of a term in its taxonomy, with its post count, and the
/// tables they come from, `t` and `tt`.
macro_rules! terms_from {
    () => {
        "t.term_id, t.name, t.slug, tt.description, tt.parent, tt.count FROM {prefix}terms t \
         JOIN {prefix}term_taxonomy tt ON tt.term_id = t.term_id "
    };
}

/// Reads columns from a row, keeping the first error, so a row decodes in
/// one step.
struct Columns<'r> {
    row: &'r Record,
    error: Option<sqlx::Error>,
}

impl<'r> Columns<'r> {
    fn new(row: &'r Record) -> Columns<'r> {
        Columns { row, error: None }
    }

    fn keep<T: Default>(&mut self, value: Result<T, sqlx::Error>) -> T {
        value.unwrap_or_else(|err| {
            self.error.get_or_insert(err);
            T::default()
        })
    }

    /// A text or blob column's bytes, whatever its charset.
    fn bytes(&mut self, name: &str) -> Vec<u8> {
        let value = self.row.cell(name).and_then(|(_, value)| match value {
            Some(value) => Ok(value.to_vec()),
            None => Err(record::null(name)),
        });
        self.keep(value)
    }

    /// The bytes of a column that may be NULL, as the key and the value of
    /// every meta table may.
    fn nullable(&mut self, name: &str) -> Option<Vec<u8>> {
        let value = self.row.cell(name);
        self.keep(value.map(|(_, value)| value.map(<[u8]>::to_vec)))
    }

    fn text(&mut self, name: &str) -> String {
        String::from_utf8_lossy(&self.bytes(name)).into_owned()
    }

    fn integer<T: std::str::FromStr + Default>(&mut self, name: &str) -> T {
        let value = integer(self.row, name);
        self.keep(value)
    }

    fn finish<T>(self, value: T) -> Result<T, DbError> {
        self.error.map_or(Ok(value), |err| Err(db_error(err)))
    }
}

/// An integer column as the text PHP gets for it, whatever integer type and
/// signedness the server reports (MySQL and MariaDB differ); a value out of
/// `T`'s range is an error, never wrapped.
fn integer<T: std::str::FromStr>(row: &Record, index: impl Index) -> Result<T, sqlx::Error> {
    let (ty, bytes) = row.cell(index)?;
    let bytes = bytes.ok_or_else(|| record::null(index))?;
    let text = statement::text(ty, bytes);
    std::str::from_utf8(&text)
        .ok()
        .and_then(|text| text.parse().ok())
        .ok_or_else(|| sqlx::Error::ColumnDecode {
            index: format!("{index:?}"),
            source: format!(
                "{} is not a {}",
                String::from_utf8_lossy(&text),
                std::any::type_name::<T>()
            )
            .into(),
        })
}

/// The `ID` column of every row.
fn ids_of(rows: &[Record]) -> Result<Vec<u64>, DbError> {
    rows_of(rows, "ID")
}

/// One unsigned column of every row.
fn rows_of(rows: &[Record], column: &str) -> Result<Vec<u64>, DbError> {
    rows.iter()
        .map(|row| {
            let mut c = Columns::new(row);
            let value = c.integer::<u64>(column);
            c.finish(value)
        })
        .collect()
}

/// PHP's `absint()`: the value's leading digits, a sign ignored.
pub(crate) fn absint(value: &[u8]) -> u64 {
    value
        .iter()
        .skip_while(|b| b.is_ascii_whitespace() || **b == b'+' || **b == b'-')
        .take_while(|b| b.is_ascii_digit())
        .fold(0u64, |digits, b| {
            digits
                .saturating_mul(10)
                .saturating_add(u64::from(b - b'0'))
        })
}

/// `_thumbnail_id` meta values read the way PHP's `absint()` reads them,
/// the zeros it makes left out.
fn thumbnail_ids(rows: &[Record]) -> Result<Vec<u64>, DbError> {
    rows.iter()
        .map(|row| {
            let mut c = Columns::new(row);
            let value = c.nullable("meta_value").unwrap_or_default();
            c.finish(value).map(|value| absint(&value))
        })
        .filter(|id| !matches!(id, Ok(0)))
        .collect()
}

/// A term with its `taxonomy` column, of every row.
fn taxonomy_terms(rows: &[Record]) -> Result<Vec<(String, Term)>, DbError> {
    rows.iter()
        .map(|row| {
            let mut c = Columns::new(row);
            let taxonomy = c.text("taxonomy");
            c.finish(taxonomy)
                .and_then(|taxonomy| term(row).map(|term| (taxonomy, term)))
        })
        .collect()
}

fn term(row: &Record) -> Result<Term, DbError> {
    let mut c = Columns::new(row);
    let term = Term {
        id: c.integer::<u64>("term_id"),
        name: c.bytes("name"),
        slug: c.bytes("slug"),
        description: c.bytes("description"),
        parent: c.integer::<u64>("parent"),
        count: c.integer::<u64>("count"),
    };
    c.finish(term)
}

fn term_id(row: &Record) -> Result<u64, DbError> {
    let mut c = Columns::new(row);
    let id = c.integer::<u64>("term_id");
    c.finish(id)
}

fn object_term(row: &Record) -> Result<TermOfObject, DbError> {
    let mut c = Columns::new(row);
    let read = (
        c.text("taxonomy"),
        c.integer::<u64>("term_taxonomy_id"),
        c.integer::<u64>("object_id"),
    );
    let (taxonomy, taxonomy_id, object) = c.finish(read)?;
    Ok(TermOfObject {
        taxonomy,
        taxonomy_id,
        object,
        term: term(row)?,
    })
}

fn multiple_authors(rows: &[Record]) -> Result<bool, DbError> {
    Ok(rows_of(rows, "post_author")?.len() > 1)
}

fn date_count(row: &Record) -> Result<DateCount, DbError> {
    let mut c = Columns::new(row);
    let count = DateCount {
        year: c.integer::<u64>("y"),
        month: c.integer::<u64>("m"),
        day: c.integer::<u64>("d"),
        week: c.integer::<u64>("w"),
        posts: c.integer::<u64>("posts"),
    };
    c.finish(count)
}

/// The columns of a user, with the first value of each name meta.
macro_rules! user_columns {
    () => {
        "SELECT ID, display_name, user_nicename, user_login, user_email, user_url, \
         COALESCE((SELECT meta_value FROM {prefix}usermeta WHERE user_id = u.ID \
         AND meta_key = 'first_name' ORDER BY umeta_id LIMIT 1), '') AS first_name, \
         COALESCE((SELECT meta_value FROM {prefix}usermeta WHERE user_id = u.ID \
         AND meta_key = 'last_name' ORDER BY umeta_id LIMIT 1), '') AS last_name, \
         COALESCE((SELECT meta_value FROM {prefix}usermeta WHERE user_id = u.ID \
         AND meta_key = 'description' ORDER BY umeta_id LIMIT 1), '') AS description"
    };
}

fn user(row: &Record) -> Result<User, DbError> {
    let mut c = Columns::new(row);
    let user = User {
        id: c.integer::<u64>("ID"),
        display_name: c.bytes("display_name"),
        nicename: c.bytes("user_nicename"),
        login: c.bytes("user_login"),
        email: c.bytes("user_email"),
        url: c.bytes("user_url"),
        first_name: c.bytes("first_name"),
        last_name: c.bytes("last_name"),
        description: c.bytes("description"),
    };
    c.finish(user)
}

fn comment(row: &Record) -> Result<Comment, DbError> {
    let mut c = Columns::new(row);
    let comment = Comment {
        id: c.integer::<u64>("comment_ID"),
        post_id: c.integer::<u64>("comment_post_ID"),
        author: c.bytes("comment_author"),
        author_email: c.bytes("comment_author_email"),
        author_url: c.bytes("comment_author_url"),
        author_ip: c.bytes("comment_author_IP"),
        date: c.text("comment_date_text"),
        date_gmt: c.text("comment_date_gmt_text"),
        content: c.bytes("comment_content"),
        comment_type: c.bytes("comment_type"),
        parent: c.integer::<u64>("comment_parent"),
        user_id: c.integer::<u64>("user_id"),
    };
    c.finish(comment)
}

fn post(row: &Record) -> Result<Post, DbError> {
    let mut c = Columns::new(row);
    let post = Post {
        id: c.integer::<u64>("ID"),
        author: c.integer::<u64>("post_author"),
        date: c.text("post_date_text"),
        date_gmt: c.text("post_date_gmt_text"),
        content: c.bytes("post_content"),
        title: c.bytes("post_title"),
        excerpt: c.bytes("post_excerpt"),
        status: c.text("post_status"),
        password: c.bytes("post_password"),
        name: c.bytes("post_name"),
        modified: c.text("post_modified_text"),
        modified_gmt: c.text("post_modified_gmt_text"),
        parent: c.integer::<u64>("post_parent"),
        guid: c.bytes("guid"),
        menu_order: c.integer::<i64>("menu_order_int"),
        post_type: c.text("post_type"),
        mime_type: c.text("post_mime_type"),
        comment_count: c.integer::<i64>("comment_count"),
        comment_status: c.text("comment_status"),
        ping_status: c.text("ping_status"),
    };
    c.finish(post)
}

/// `records` without those holding a secret when `unsecret`.
fn shown(mut records: Vec<Record>, unsecret: bool) -> Arc<[Record]> {
    records.retain(|record| !(unsecret && cache::secret_row(record)));
    Arc::from(records)
}

/// A read only connection pool for one site.
#[derive(Clone, Debug)]
pub struct Db {
    pool: sqlx::Pool<Backend>,
    prefix: Prefix,
    charset: String,
    site: std::sync::Arc<cache::Site>,
    /// Where a statement past its time is killed from: `pool` itself, or an
    /// extension account's watchdog connection (ADR 0025).
    killer: sqlx::Pool<Backend>,
    /// The `home` and `siteurl` the configuration sets (`WP_HOME`,
    /// `WP_SITEURL`), which `get_option()` gives instead of the stored ones.
    urls: Vec<(&'static str, String)>,
    /// What one request keeps of its extensions' reads ([`Db::for_request`]).
    kept: Option<Arc<kept::Kept>>,
    /// Whether the object cache answers too where `kept` is there, as it
    /// always does where it is not.
    shared: bool,
    /// The connections of `pool` that requests may hold between statements.
    holds: Arc<tokio::sync::Semaphore>,
    /// What the extensions leave out of the queries of comments made through
    /// this connection ([`Db::limited`]).
    limits: Option<Arc<CommentLimits>>,
    /// The time the server gives each statement of `pool`, none for no
    /// limit: what an extension's statement leaves the session at.
    time_limit: Option<std::time::Duration>,
    /// The pool of reads that rightly outlast a request, without a time
    /// limit: `pool` itself when that has none.
    long: sqlx::Pool<Backend>,
}

/// How many of the read pool's 8 connections requests hold between their
/// extensions' statements: the others are left to the core's reads.
const HOLDS: usize = 3;

impl Db {
    /// Connects with `config`, read only, as the read user if there is one,
    /// with no time limit: for the command line, the installer and tests.
    pub async fn connect(config: &Database) -> Result<Db, DbError> {
        let pool = Engine::connect(config, Access::Read)
            .await
            .map_err(db_error)?;
        Ok(Db::over(pool, config))
    }

    /// Connects as [`Db::connect`] for requests: the server stops each read
    /// at `time` (`REQUEST_TIME_LIMIT`), which then fails as any database
    /// error does, and at most `connections` are open at once. Reads that
    /// rightly take longer go through [`Db::unlimited`], whose pool of two
    /// connects only once one is made.
    pub async fn connect_timed(
        config: &Database,
        time: std::time::Duration,
        connections: u32,
    ) -> Result<Db, DbError> {
        let access = Access::Timed { time, connections };
        let pool = Engine::connect(config, access).await.map_err(db_error)?;
        Ok(Db {
            time_limit: Some(time),
            long: Engine::connect_lazy(config, Access::Long),
            ..Db::over(pool, config)
        })
    }

    /// The reads of `pool` for `config`, with no time limit.
    fn over(pool: sqlx::Pool<Backend>, config: &Database) -> Db {
        Db {
            killer: pool.clone(),
            long: pool.clone(),
            pool,
            prefix: config.prefix.clone(),
            charset: config.charset.clone(),
            site: cache::Site::of(config),
            urls: Vec::new(),
            kept: None,
            shared: false,
            holds: Arc::new(tokio::sync::Semaphore::new(HOLDS)),
            limits: None,
            time_limit: None,
        }
    }

    /// The same reads without a time limit, for those that rightly outlast
    /// a request: an export's file, which is sent after its request ends.
    pub fn unlimited(&self) -> Db {
        Db {
            pool: self.long.clone(),
            time_limit: None,
            ..self.clone()
        }
    }

    /// The time the server gives each read, none for no limit.
    pub fn time_limit(&self) -> Option<std::time::Duration> {
        self.time_limit
    }

    /// The connection whose queries of comments leave out what `limits` do.
    pub fn limited(&self, limits: CommentLimits) -> Db {
        Db {
            limits: (!limits.is_empty()).then(|| Arc::new(limits)),
            ..self.clone()
        }
    }

    /// The conditions of [`Db::limited`] on a query of comments.
    pub(crate) fn limit_comments(&self, sql: &mut Sql) {
        if let Some(limits) = &self.limits {
            comment_limits(sql, limits);
        }
    }

    /// The read connection with the configuration's `home` and `siteurl`, by
    /// option name.
    pub fn with_urls(self, urls: Vec<(&'static str, String)>) -> Db {
        Db { urls, ..self }
    }

    /// The configuration's value of the option `name` (`home` or `siteurl`),
    /// if it sets one.
    pub fn configured(&self, name: &str) -> Option<&str> {
        let url = self.urls.iter().find(|(option, _)| *option == name);
        url.map(|(_, url)| url.as_str())
    }

    /// The rows `sql` selects, from the object cache when it holds them
    /// (ADR 0026).
    async fn all(&self, sql: Sql) -> Result<Arc<[Record]>, DbError> {
        self.read(sql, false).await
    }

    /// The rows `sql` selects, without those holding a secret when
    /// `unsecret`, from the object cache when it holds them.
    async fn read(&self, mut sql: Sql, unsecret: bool) -> Result<Arc<[Record]>, DbError> {
        self.site.expand(&mut sql);
        if inside::reading(&sql).is_some() {
            return self.fetch(sql, unsecret).await;
        }
        let kept = self.kept.as_ref().and_then(|_| {
            let tables = cache::readable(&sql.text, &sql.binds)?;
            let read: Vec<cache::Table> = tables.tables().collect();
            self.kept_of(&read).map(|kept| (kept, tables))
        });
        let Some((kept, tables)) = kept else {
            return self.uncollected(sql, unsecret).await;
        };
        let key = cache::Key::new(&sql.text, &sql.binds);
        let at = self.site.generation(tables);
        if let Some(records) = kept.answer(&key, at) {
            #[cfg(test)]
            tests::emitted(&sql.portable);
            return Ok(records);
        }
        let records = self.uncollected(sql, unsecret).await?;
        if !cache::holds_secret(&records) && !self.site.waiting(tables) {
            kept.answered(key, at, &records);
        }
        Ok(records)
    }

    /// [`Db::read`] without what the request keeps.
    async fn uncollected(&self, sql: Sql, unsecret: bool) -> Result<Arc<[Record]>, DbError> {
        let own = self.kept.is_some() && !self.shared;
        if own || inside::reading(&sql).is_some() {
            return self.fetch(sql, unsecret).await;
        }
        let Some(tables) = self.site.cacheable(&sql.text, &sql.binds) else {
            return self.fetch(sql, unsecret).await;
        };
        let key = cache::Key::new(&sql.text, &sql.binds);
        if let Some(records) = self.site.lookup(&key, tables) {
            #[cfg(test)]
            tests::emitted(&sql.portable);
            return Ok(records);
        }
        let before = self.site.before(tables);
        let records = self.fetch(sql, unsecret).await?;
        self.site.store(key, tables, before, Arc::clone(&records));
        Ok(records)
    }

    /// The rows `sql` selects, from the database, without those holding a
    /// secret when `unsecret`.
    async fn fetch(&self, sql: Sql, unsecret: bool) -> Result<Arc<[Record]>, DbError> {
        if let Some(inside) = inside::reading(&sql) {
            let rows = inside.rows(sql, &self.prefix).await;
            return rows.map(|rows| shown(rows, unsecret));
        }
        let rows = sql.query(&self.prefix).fetch_all(&self.pool).await;
        let rows = rows.map(|rows| Record::all(&rows)).map_err(db_error)?;
        Ok(shown(rows, unsecret))
    }

    /// The first row `sql` selects, if any.
    async fn optional(&self, sql: Sql) -> Result<Option<Record>, DbError> {
        Ok(self.all(sql).await?.first().cloned())
    }

    /// The first row `sql` selects, which must be there.
    async fn one(&self, sql: Sql) -> Result<Record, DbError> {
        let first = self.optional(sql).await?;
        first.ok_or(sqlx::Error::RowNotFound).map_err(db_error)
    }

    /// Keeps the comment types `types` out of this site's comment lists,
    /// feeds, counts and queries, as WordPress's own `note` and `reaction`
    /// are: the types the active extensions declare private. A name that
    /// is not lower case letters, digits and `_`, at most 20 bytes, is
    /// ignored.
    pub fn set_private_comment_types(&self, types: &[String]) {
        self.site.set_private(types);
    }

    /// The comment types [`Db::set_private_comment_types`] kept.
    pub fn private_comment_types(&self) -> Vec<String> {
        self.site.private()
    }

    /// What the object cache holds and has answered for this site.
    pub fn cache_stats(&self) -> cache::Stats {
        self.site.stats()
    }

    /// Whether a commit may still land here or in another process, so
    /// the page cache must wait (ADR 0026).
    pub fn unsettled(&self) -> bool {
        self.site.unsettled()
    }

    /// Empties the object cache when another HyScribe process has written
    /// since, as each lookup does: for layers that read no rows.
    pub fn refresh(&self) {
        self.site.refresh();
    }

    /// How many writes of other HyScribe processes of the installation this
    /// one has seen through the stamp file (ADR 0026), looking at it first;
    /// it counts with the object cache off as well.
    pub fn outside_writes(&self) -> u64 {
        self.site.outside()
    }

    /// The count of the extensions' writes to this site.
    pub fn written(&self) -> Arc<cache::Written> {
        Arc::clone(&self.site.written)
    }

    /// Calls `listener` with what each committed action of any [`Writer`]
    /// of this site wrote, once it is committed, and on each flush. It runs
    /// on the committing task, so it must return quickly (ADR 0026).
    pub fn on_change(&self, listener: cache::Listener) {
        self.site.listen(listener);
    }

    /// Runs the object cache of this site alone with `settings`, `None` for
    /// the process's again: for a test that checks one site cached.
    pub fn configure_cache(&self, settings: Option<cache::Settings>) {
        self.site.configure(settings);
    }

    /// Forgets everything cached of the site, after a change made without
    /// HyScribe's writer.
    pub fn flush(&self) {
        self.site.changed(&cache::Changes::everything());
    }

    /// Every option WordPress loads on each request, but those whose names
    /// are secrets or roles, which are read by name when asked (ADR 0026),
    /// and the options of [`READ_WHEN_OFF`] and [`READ_WHEN_OFF_PREFIXES`]
    /// stored with autoload off, which HyScribe reads from this set where
    /// `get_option()` finds them by name. One statement, so a write to the
    /// options table drops them with the rest.
    pub async fn autoload_options(&self) -> Result<Arc<cache::Options>, DbError> {
        let records = self.read(autoloaded(), true).await?;
        self.site.alloptions(records, options)
    }

    /// [`Db::autoload_options`] from the database, whatever the cache holds.
    async fn read_autoloaded(&self) -> Result<cache::Options, DbError> {
        options(&self.fetch(autoloaded(), true).await?)
    }

    /// One post by ID, whatever its type and status.
    pub async fn post(&self, id: u64) -> Result<Option<Post>, DbError> {
        match self.kept_of(&[cache::Table::Posts]) {
            Some(kept) => match kept.post(self.generation(cache::Table::Posts), id) {
                Some(post) => Ok(Some(post)),
                None => self.post_by_id(id).await,
            },
            None => self.post_by_id(id).await,
        }
    }

    async fn post_by_id(&self, id: u64) -> Result<Option<Post>, DbError> {
        let mut sql = select_posts(" FROM {prefix}posts WHERE ID = ?");
        sql.bind(Bind::Int(id));
        let row = self.optional(sql).await?;
        row.as_ref().map(post).transpose()
    }

    /// `establish_loaded_changeset()`'s pick: the latest changeset of any
    /// author in a status `get_post_stati()` has other than the auto-draft,
    /// published, trashed, inherited and private ones.
    pub async fn unpublished_changeset(&self) -> Result<Option<Post>, DbError> {
        let sql = select_posts(
            " FROM {prefix}posts WHERE post_type = 'customize_changeset' \
             AND post_status IN ('draft', 'pending', 'future', 'request-pending', \
             'request-confirmed', 'request-failed', 'request-completed') \
             ORDER BY post_date DESC LIMIT 1",
        );
        self.select(sql).await.map(|posts| posts.into_iter().next())
    }

    /// The latest auto-draft changeset of `user` that the Customizer did not
    /// dismiss (`_customize_restore_dismissed`).
    pub async fn auto_draft_changeset(&self, user: u64) -> Result<Option<Post>, DbError> {
        let mut sql = select_posts(
            " FROM {prefix}posts WHERE post_type = 'customize_changeset' \
             AND post_status = 'auto-draft' AND post_author = ? AND NOT EXISTS \
             (SELECT 1 FROM {prefix}postmeta WHERE post_id = {prefix}posts.ID \
             AND meta_key = '_customize_restore_dismissed') \
             ORDER BY post_date DESC LIMIT 1",
        );
        sql.bind(Bind::Int(user));
        self.select(sql).await.map(|posts| posts.into_iter().next())
    }

    /// The published post (of type `post`) named `name`.
    pub async fn post_by_name(&self, name: &str) -> Result<Option<Post>, DbError> {
        let mut sql = select_posts(" FROM {prefix}posts WHERE ");
        sql.push("post_name = ? AND post_type = 'post' AND post_status = 'publish' LIMIT 1");
        sql.bind(Bind::Text(name.to_string()));
        self.select(sql).await.map(|posts| posts.into_iter().next())
    }

    /// The post of `post_type` named `name`, of any status, the latest
    /// first as a single post query takes it.
    pub async fn newest_by_name(
        &self,
        name: &str,
        post_type: &str,
    ) -> Result<Option<Post>, DbError> {
        let mut sql = select_posts(" FROM {prefix}posts WHERE ");
        sql.push("post_name = ? AND post_type = ? ORDER BY post_date DESC, ID DESC LIMIT 1");
        sql.bind(Bind::Text(name.to_string()));
        sql.bind(Bind::Text(post_type.to_string()));
        self.select(sql).await.map(|posts| posts.into_iter().next())
    }

    /// `get_page_by_path()`'s candidates: the pages and attachments of any
    /// status named one of `names`, a published one first.
    pub async fn named_pages(&self, names: &[Vec<u8>]) -> Result<Vec<Post>, DbError> {
        self.select(named_sql(names, &["page", "attachment"])).await
    }

    /// `get_page_by_path( $name, OBJECT, $post_type )`'s candidates: the
    /// posts of `post_type` and the attachments named one of `names`, in
    /// the same order.
    pub async fn named_of(&self, names: &[Vec<u8>], post_type: &str) -> Result<Vec<Post>, DbError> {
        self.select(named_sql(names, &[post_type, "attachment"]))
            .await
    }

    /// `get_page_by_path( $name, OBJECT, 'post' )`'s candidates: the posts
    /// and attachments named one of `names`, in the same order.
    pub async fn named_posts(&self, names: &[Vec<u8>]) -> Result<Vec<Post>, DbError> {
        self.select(named_sql(names, &["post", "attachment"])).await
    }

    /// `redirect_guess_404_permalink()`'s guess: the first published post
    /// of `post_types` whose name starts with `name`, on the date parts
    /// given.
    pub async fn guess_post(
        &self,
        name: &str,
        post_types: &[&str],
        (year, month, day): (Option<u64>, Option<u64>, Option<u64>),
    ) -> Result<Option<Post>, DbError> {
        let mut sql = select_posts(" FROM {prefix}posts WHERE ");
        sql.push("post_name LIKE ? AND post_status = 'publish' AND post_type IN (");
        sql.bind(Bind::Text(format!("{}%", esc_like(name))));
        list(
            &mut sql,
            post_types.iter().map(|t| Bind::Text((*t).to_string())),
        );
        date_parts(&mut sql, (year, month, day), "post_date");
        sql.push(" LIMIT 1");
        self.select(sql).await.map(|posts| posts.into_iter().next())
    }

    /// `_find_post_by_old_slug()`: the ID of the post of `post_type` that
    /// once had the slug `name`, on the date parts given, 0 when none did.
    /// Its status is not looked at, as PHP's query does not.
    pub async fn old_slug_post(
        &self,
        name: &str,
        post_type: &str,
        parts: Dated,
    ) -> Result<u64, DbError> {
        let mut sql = Sql::new("SELECT post_id AS found FROM {prefix}postmeta, {prefix}posts ");
        sql.push("WHERE ID = post_id AND post_type = ? AND meta_key = '_wp_old_slug' ");
        sql.push("AND meta_value = ?");
        sql.bind(Bind::Text(post_type.to_string()));
        sql.bind(Bind::Text(name.to_string()));
        date_parts(&mut sql, parts, "post_date");
        sql.push(" ORDER BY post_id, meta_id LIMIT 1");
        self.found(sql).await
    }

    /// `_find_post_by_old_date()`: the ID of the post of `post_type` named
    /// `name` whose `_wp_old_date` is on the date parts given, else the one
    /// that once had the slug `name` and that date; 0 when none, and with
    /// no date part given.
    pub async fn old_date_post(
        &self,
        name: &str,
        post_type: &str,
        parts: Dated,
    ) -> Result<u64, DbError> {
        if parts == (None, None, None) {
            return Ok(0);
        }
        let mut sql = Sql::new("SELECT post_id AS found FROM {prefix}postmeta AS pm_date, ");
        sql.push("{prefix}posts WHERE ID = post_id AND post_type = ? ");
        sql.push("AND meta_key = '_wp_old_date' AND post_name = ?");
        sql.bind(Bind::Text(post_type.to_string()));
        sql.bind(Bind::Text(name.to_string()));
        date_parts(&mut sql, parts, "pm_date.meta_value");
        sql.push(" ORDER BY post_id, pm_date.meta_id LIMIT 1");
        let id = self.found(sql).await?;
        if id != 0 {
            return Ok(id);
        }
        // An old slug that matches the old date.
        let mut sql = Sql::new("SELECT ID AS found FROM {prefix}posts, ");
        sql.push("{prefix}postmeta AS pm_slug, {prefix}postmeta AS pm_date ");
        sql.push("WHERE ID = pm_slug.post_id AND ID = pm_date.post_id AND post_type = ? ");
        sql.push("AND pm_slug.meta_key = '_wp_old_slug' AND pm_slug.meta_value = ? ");
        sql.push("AND pm_date.meta_key = '_wp_old_date'");
        sql.bind(Bind::Text(post_type.to_string()));
        sql.bind(Bind::Text(name.to_string()));
        date_parts(&mut sql, parts, "pm_date.meta_value");
        sql.push(" ORDER BY ID, pm_slug.meta_id, pm_date.meta_id LIMIT 1");
        self.found(sql).await
    }

    /// The `found` column of the first row `sql` selects, 0 for none.
    async fn found(&self, sql: Sql) -> Result<u64, DbError> {
        let row = self.optional(sql).await?;
        row.map_or(Ok(0), |row| integer(&row, "found").map_err(db_error))
    }

    /// Published posts matching `query`, as the main query of a list page
    /// (home, search, category or date archive) selects them, sticky posts
    /// first.
    pub async fn posts(&self, query: &PostQuery) -> Result<Vec<Post>, DbError> {
        self.main_posts(query, None).await
    }

    /// [`Db::posts`] with the clauses extensions added (ADR 0033); the
    /// sticky posts not found are read without them.
    pub async fn main_posts(
        &self,
        query: &PostQuery,
        clauses: Option<&Clauses>,
    ) -> Result<Vec<Post>, DbError> {
        let found = self.select(posts_sql(query, clauses)).await;
        self.with_sticky(query, found).await
    }

    /// [`Db::posts`] and [`Db::count_posts`] together.
    pub async fn posts_found(&self, query: &PostQuery) -> Result<(Vec<Post>, u64), DbError> {
        self.main_posts_found(query, None).await
    }

    /// [`Db::main_posts`] and [`Db::count_main_posts`] together. For a search,
    /// one scan reads the matching IDs up to 10,000 rows and fetches the page's
    /// posts by ID; without a search, or past that bound, the page and the
    /// count run side by side.
    pub async fn main_posts_found(
        &self,
        query: &PostQuery,
        clauses: Option<&Clauses>,
    ) -> Result<(Vec<Post>, u64), DbError> {
        self.posts_within(query, clauses, SEARCH_MAX).await
    }

    async fn posts_within(
        &self,
        query: &PostQuery,
        clauses: Option<&Clauses>,
        max: usize,
    ) -> Result<(Vec<Post>, u64), DbError> {
        let offset = usize::try_from(query.offset).unwrap_or(usize::MAX);
        if query.search.is_empty() || offset >= max {
            return self.main_posts_pair(query, clauses).await;
        }
        let rows = self.all(search_ids_sql(query, clauses, max)).await?;
        let ids = ids_of(&rows);
        if ids.as_ref().is_ok_and(|ids| ids.len() > max) {
            return self.main_posts_pair(query, clauses).await;
        }
        let limit = usize::try_from(query.limit).unwrap_or(usize::MAX);
        let slice = ids.as_deref().unwrap_or_default();
        let rest = slice.get(offset..).unwrap_or_default();
        let page = rest.get(..limit).unwrap_or(rest);
        let found = self.posts_by_ids(page).await;
        let posts = self.with_sticky(query, found).await;
        ids.and_then(|ids| posts.map(|posts| (posts, ids.len() as u64)))
    }

    async fn main_posts_pair(
        &self,
        query: &PostQuery,
        clauses: Option<&Clauses>,
    ) -> Result<(Vec<Post>, u64), DbError> {
        let posts = self.main_posts(query, clauses);
        let found = self.count_main_posts(query, clauses);
        futures_util::future::try_join(posts, found).await
    }

    /// `found` with `query`'s sticky posts placed first, fetching any not on
    /// the page without extension clauses.
    async fn with_sticky(
        &self,
        query: &PostQuery,
        found: Result<Vec<Post>, DbError>,
    ) -> Result<Vec<Post>, DbError> {
        let found = found?;
        let (posts, missing, rest) = sticky(query, found);
        let stickies = match missing {
            Some(missing) => self.select(posts_sql(&missing, None)).await,
            None => Ok(Vec::new()),
        };
        stickies.map(|stickies| posts.into_iter().chain(stickies).chain(rest).collect())
    }

    /// The posts of `ids`, in `ids`'s order, keeping repeats as a joined main
    /// query does and leaving out any ID missing from the table.
    async fn posts_by_ids(&self, ids: &[u64]) -> Result<Vec<Post>, DbError> {
        let posts = self.posts_in(ids).await;
        posts.map(|posts| {
            let mut by_id = HashMap::with_capacity(posts.len());
            for post in posts {
                by_id.insert(post.id, post);
            }
            let found = ids.iter().filter_map(|id| by_id.get(id));
            found.cloned().collect()
        })
    }

    /// The rows of `{prefix}posts` whose `ID` is in `ids`, in the order the
    /// server returns them.
    async fn posts_in(&self, ids: &[u64]) -> Result<Vec<Post>, DbError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut sql = select_posts(" FROM {prefix}posts WHERE ID IN (");
        list(&mut sql, ids.iter().copied().map(Bind::Int));
        self.select(sql).await
    }

    /// The posts `sql` selects.
    async fn select(&self, sql: Sql) -> Result<Vec<Post>, DbError> {
        let rows = self.all(sql).await?;
        rows.iter().map(post).collect()
    }

    /// `found_posts`: how many posts `query` matches on every page.
    pub async fn count_posts(&self, query: &PostQuery) -> Result<u64, DbError> {
        self.count_main_posts(query, None).await
    }

    /// [`Db::count_posts`] with the clauses extensions added.
    pub async fn count_main_posts(
        &self,
        query: &PostQuery,
        clauses: Option<&Clauses>,
    ) -> Result<u64, DbError> {
        let row = count_sql(query, clauses).one(self).await?;
        integer(&row, "found").map_err(db_error)
    }

    /// `SELECT MAX(ID) FROM {$wpdb->posts}`: the highest post ID, 0 with no
    /// posts, which `wp_get_random_content_sample_ids()` samples below.
    pub async fn max_post_id(&self) -> Result<u64, DbError> {
        let row = Sql::new("SELECT COALESCE(MAX(ID), 0) AS found FROM {prefix}posts")
            .one(self)
            .await?;
        integer(&row, "found").map_err(db_error)
    }

    /// One option by name, autoloaded or not.
    pub async fn option(&self, name: &str) -> Result<Option<Vec<u8>>, DbError> {
        match self.kept_of(&[cache::Table::Options]) {
            Some(kept) => kept.option(self, name).await,
            None => self.option_by_name(name).await,
        }
    }

    async fn option_by_name(&self, name: &str) -> Result<Option<Vec<u8>>, DbError> {
        let sql =
            Sql::new("SELECT option_value FROM {prefix}options WHERE option_name = ? LIMIT 1");
        let row = sql.and(name).optional(self).await?;
        row.map(|row| {
            let mut c = Columns::new(&row);
            let value = c.bytes("option_value");
            c.finish(value)
        })
        .transpose()
    }

    /// [`Write::option_pair`] for a read session.
    pub async fn option_pair(
        &self,
        option: &str,
        timeout: &str,
    ) -> Result<write::OptionPair, DbError> {
        let rows = Sql::new(write::OPTION_PAIR)
            .and(option)
            .and(timeout)
            .all(self)
            .await?;
        Ok(write::option_pair(&rows, option, timeout))
    }

    /// The autoload of option `name`, none for no such option.
    pub async fn option_autoload(&self, name: &str) -> Result<Option<String>, DbError> {
        let sql = Sql::new("SELECT autoload FROM {prefix}options WHERE option_name = ? LIMIT 1");
        let row = sql.and(name).optional(self).await?;
        row.map(|row| {
            let mut c = Columns::new(&row);
            let value = c.text("autoload");
            c.finish(value)
        })
        .transpose()
    }

    /// The privileges of the connected user (the read user when there is
    /// one) and its roles as `role <name>`, which the setup wizard checks.
    pub async fn privileges(&self) -> Result<Vec<String>, DbError> {
        let mut sql = Sql::new("");
        Engine::privileges(&mut sql);
        let rows = self.all(sql).await;
        rows.and_then(|rows| {
            rows.iter()
                .map(|row| {
                    let mut c = Columns::new(row);
                    let privilege = c.text("privilege");
                    c.finish(privilege)
                })
                .collect()
        })
    }

    /// `get_post_meta( $post_id, $key, true )`: the first value stored.
    pub async fn post_meta(&self, post_id: u64, key: &str) -> Result<Option<Vec<u8>>, DbError> {
        if self.kept.is_some() {
            let values = self.meta_values(Meta::Post, post_id, key).await?;
            return Ok(values.into_iter().next().flatten());
        }
        self.first_meta(
            "SELECT meta_key, meta_value FROM {prefix}postmeta WHERE post_id = ? AND meta_key = ? ORDER BY meta_id",
            post_id,
            key,
        )
        .await
    }

    /// `update_meta_cache( 'post', $post_ids )`: every keyed meta row of
    /// `post_ids` as (post, key, value), in the order stored.
    pub async fn posts_meta(&self, post_ids: &[u64]) -> Result<Vec<PostMeta>, DbError> {
        if post_ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut sql = Sql::new(
            "SELECT post_id, meta_key, meta_value FROM {prefix}postmeta \
             WHERE meta_key IS NOT NULL AND post_id IN (",
        );
        list(&mut sql, post_ids.iter().map(|id| Bind::Int(*id)));
        sql.push(" ORDER BY meta_id");
        let rows = sql.all(self).await?;
        rows.iter()
            .map(|row| {
                let mut c = Columns::new(row);
                let meta = (
                    c.integer::<u64>("post_id"),
                    c.bytes("meta_key"),
                    c.nullable("meta_value"),
                );
                c.finish(meta)
            })
            .collect()
    }

    /// `update_object_term_cache()`: the terms of `object_ids` in every
    /// taxonomy as (object, taxonomy, term), by name as [`Db::post_terms`].
    pub async fn objects_terms(&self, object_ids: &[u64]) -> Result<Vec<ObjectTerm>, DbError> {
        if object_ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut sql = Sql::new(concat!(
            "SELECT tr.object_id, tt.taxonomy, ",
            terms_from!(),
            "JOIN {prefix}term_relationships tr ON tr.term_taxonomy_id = tt.term_taxonomy_id \
             WHERE tr.object_id IN ("
        ));
        list(&mut sql, object_ids.iter().map(|id| Bind::Int(*id)));
        sql.push(" ORDER BY t.name ASC");
        let rows = sql.all(self).await?;
        rows.iter()
            .map(|row| {
                let mut c = Columns::new(row);
                let keys = (c.integer::<u64>("object_id"), c.text("taxonomy"));
                let found = c.finish(keys);
                found.and_then(|(object, taxonomy)| term(row).map(|term| (object, taxonomy, term)))
            })
            .collect()
    }

    /// `get_pending_comments_num( $post_ids )`: the posts of `post_ids`
    /// with comments held for moderation, and how many.
    pub async fn pending_comments_of(&self, post_ids: &[u64]) -> Result<Vec<(u64, u64)>, DbError> {
        if post_ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut sql = Sql::new(
            "SELECT comment_post_ID, COUNT(comment_ID) AS found FROM {prefix}comments \
             WHERE comment_approved = '0' AND comment_type NOT IN ('note', 'reaction') AND comment_post_ID IN (",
        );
        list(&mut sql, post_ids.iter().map(|id| Bind::Int(*id)));
        sql.push(" GROUP BY comment_post_ID");
        let rows = sql.all(self).await?;
        rows.iter()
            .map(|row| {
                let mut c = Columns::new(row);
                let counted = (
                    c.integer::<u64>("comment_post_ID"),
                    c.integer::<u64>("found"),
                );
                c.finish(counted)
            })
            .collect()
    }

    /// `get_post_meta( $post_id, $key )`: every value, in the order stored,
    /// `None` for a NULL.
    pub async fn post_meta_all(
        &self,
        post_id: u64,
        key: &str,
    ) -> Result<Vec<Option<Vec<u8>>>, DbError> {
        let sql = "SELECT meta_key, meta_value FROM {prefix}postmeta WHERE post_id = ? AND meta_key = ? ORDER BY meta_id";
        self.exact_values(sql, post_id, key).await
    }

    /// `get_term( $id, $taxonomy )`.
    pub async fn term(&self, id: u64, taxonomy: &str) -> Result<Option<Term>, DbError> {
        let sql = Sql::new(concat!(
            "SELECT ",
            terms_from!(),
            "WHERE t.term_id = ? AND tt.taxonomy = ?"
        ));
        let row = sql.and(id).and(taxonomy).optional(self).await?;
        row.as_ref().map(term).transpose()
    }

    /// The taxonomy of term `id`, as `get_term( $id )` finds it: none when
    /// no taxonomy or more than one has it.
    pub async fn term_taxonomy(&self, id: u64) -> Result<Option<String>, DbError> {
        let sql = Sql::new(concat!(
            "SELECT tt.taxonomy FROM {prefix}term_taxonomy AS tt ",
            "INNER JOIN {prefix}terms AS t ON t.term_id = tt.term_id ",
            "WHERE tt.term_id = ? LIMIT 2"
        ));
        let rows = sql.and(id).all(self).await?;
        let [row] = &*rows else {
            return Ok(None);
        };
        let mut c = Columns::new(row);
        let taxonomy = c.text("taxonomy");
        c.finish(taxonomy).map(Some)
    }

    async fn read_post_terms(&self, post_id: u64, taxonomy: &str) -> Result<Vec<Term>, DbError> {
        let sql = Sql::new(concat!(
            "SELECT ",
            terms_from!(),
            "JOIN {prefix}term_relationships tr ON tr.term_taxonomy_id = tt.term_taxonomy_id \
             WHERE tr.object_id = ? AND tt.taxonomy = ? ORDER BY t.name ASC"
        ));
        let rows = sql.and(post_id).and(taxonomy).all(self).await?;
        rows.iter().map(term).collect()
    }

    /// `term_exists( $id, 'category' )`'s `term_taxonomy_id`: none when the
    /// category does not exist.
    pub async fn category_taxonomy_id(&self, id: u64) -> Result<Option<u64>, DbError> {
        let sql = Sql::new(
            "SELECT tt.term_taxonomy_id FROM {prefix}terms AS t \
             INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id \
             WHERE t.term_id = ? AND tt.taxonomy = 'category'",
        );
        let rows = sql.and(id).all(self).await?;
        rows_of(&rows, "term_taxonomy_id").map(|ids| ids.first().copied())
    }

    /// `export_wp()`'s post ids: the posts of `types` (one type, or a list
    /// of them) that are no auto draft, or of `status` alone, kept to the
    /// term relationship `category` (a `term_taxonomy_id`), to `author`'s
    /// posts and to `post_date`s from `from` on and before `to`. Worded as
    /// PHP's SELECT is, with no order of its own, so the database picks the
    /// plan, and the order, it picks for PHP's: the export batches the ids
    /// in the order they come back.
    pub async fn export_ids(
        &self,
        types: &[&str],
        status: Option<&str>,
        author: Option<u64>,
        from: Option<&str>,
        to: Option<&str>,
        category: Option<u64>,
    ) -> Result<Vec<u64>, DbError> {
        if types.is_empty() {
            return Ok(Vec::new());
        }
        let mut sql = Sql::new("SELECT ID FROM {prefix}posts");
        if category.is_some() {
            sql.push(
                " INNER JOIN {prefix}term_relationships \
                 ON ({prefix}posts.ID = {prefix}term_relationships.object_id)",
            );
        }
        sql.push(" WHERE {prefix}posts.post_type IN (");
        list(
            &mut sql,
            types.iter().map(|ty| Bind::Bytes(ty.as_bytes().to_vec())),
        );
        match status {
            Some(status) => {
                sql.push(" AND {prefix}posts.post_status = ?");
                sql.bind(Bind::Bytes(status.as_bytes().to_vec()));
            }
            None => sql.push(" AND {prefix}posts.post_status != 'auto-draft'"),
        }
        if let Some(category) = category {
            sql.push(" AND {prefix}term_relationships.term_taxonomy_id = ?");
            sql.bind(Bind::Int(category));
        }
        if let Some(author) = author {
            sql.push(" AND {prefix}posts.post_author = ?");
            sql.bind(Bind::Int(author));
        }
        if let Some(from) = from {
            sql.push(" AND {prefix}posts.post_date >= ?");
            sql.bind(Bind::Bytes(from.as_bytes().to_vec()));
        }
        if let Some(to) = to {
            sql.push(" AND {prefix}posts.post_date < ?");
            sql.bind(Bind::Bytes(to.as_bytes().to_vec()));
        }
        ids_of(&sql.all(self).await?)
    }

    /// `export_wp()`'s attachments: the ids of the attachments whose
    /// parent is one of `ids`, in no order of its own.
    pub async fn export_attachment_ids(&self, ids: &[u64]) -> Result<Vec<u64>, DbError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut sql = Sql::new(
            "SELECT ID FROM {prefix}posts WHERE post_type = 'attachment' AND post_parent IN (",
        );
        list(&mut sql, ids.iter().map(|id| Bind::Int(*id)));
        ids_of(&sql.all(self).await?)
    }

    /// `export_wp()`'s thumbnails: the `_thumbnail_id` meta values of
    /// `ids`, each read the way PHP's `absint()` reads it and the zeros
    /// it makes left out, in the order stored.
    pub async fn export_thumbnail_ids(&self, ids: &[u64]) -> Result<Vec<u64>, DbError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut sql = Sql::new(
            "SELECT meta_value FROM {prefix}postmeta WHERE meta_key = '_thumbnail_id' AND post_id IN (",
        );
        list(&mut sql, ids.iter().map(|id| Bind::Int(*id)));
        sql.push(" ORDER BY meta_id");
        thumbnail_ids(&sql.all(self).await?)
    }

    /// `wxr_authors_list()`'s read: the `post_author`s of the posts of
    /// `ids` that are no auto draft, by id, repeats kept for the export
    /// to drop from its own first-occurrence order. Without `ids` PHP
    /// asks for every post that is no auto draft, so this answers the
    /// authors of all of them, by author.
    pub async fn export_authors(&self, ids: &[u64]) -> Result<Vec<u64>, DbError> {
        if ids.is_empty() {
            let sql = Sql::new(
                "SELECT DISTINCT post_author FROM {prefix}posts \
                 WHERE post_status <> 'auto-draft' ORDER BY post_author",
            );
            return rows_of(&sql.all(self).await?, "post_author");
        }
        let mut sql = Sql::new(
            "SELECT post_author FROM {prefix}posts WHERE post_status <> 'auto-draft' AND ID IN (",
        );
        list(&mut sql, ids.iter().map(|id| Bind::Int(*id)));
        sql.push(" ORDER BY ID");
        rows_of(&sql.all(self).await?, "post_author")
    }

    /// `export_wp()`'s terms: every term of `taxonomies`, or of every
    /// taxonomy with `taxonomies` empty, as `WP_Term_Query` orders them,
    /// each with its taxonomy. The ids come from the statement PHP sends,
    /// as the order of terms of one name is the server's.
    pub async fn export_terms(&self, taxonomies: &[&str]) -> Result<Vec<(String, Term)>, DbError> {
        let mut sql = Sql::new(
            "SELECT t.term_id FROM {prefix}terms AS t \
             INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id",
        );
        if !taxonomies.is_empty() {
            sql.push(" WHERE tt.taxonomy IN (");
            list(
                &mut sql,
                taxonomies.iter().map(|ty| Bind::Text((*ty).to_string())),
            );
        }
        sql.push(" ORDER BY t.name ASC");
        let rows = sql.all(self).await?;
        let ids = rows.iter().map(term_id).collect();
        self.terms_in_order(ids, taxonomies).await
    }

    /// `wxr_post_taxonomy()`'s read, `wp_get_object_terms( $post_id,
    /// $taxonomies )`: the post's terms of `taxonomies`, by name, each
    /// with its taxonomy.
    pub async fn export_post_terms(
        &self,
        post_id: u64,
        taxonomies: &[&str],
    ) -> Result<Vec<(String, Term)>, DbError> {
        if taxonomies.is_empty() {
            return Ok(Vec::new());
        }
        let mut sql = Sql::new(
            "SELECT DISTINCT t.term_id, t.name FROM {prefix}terms AS t \
             INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id \
             INNER JOIN {prefix}term_relationships AS tr ON tr.term_taxonomy_id = tt.term_taxonomy_id \
             WHERE tt.taxonomy IN (",
        );
        list(
            &mut sql,
            taxonomies.iter().map(|ty| Bind::Text((*ty).to_string())),
        );
        sql.push(" AND tr.object_id IN (?) ORDER BY t.name ASC");
        sql.bind(Bind::Int(post_id));
        let rows = sql.all(self).await?;
        let ids = rows.iter().map(term_id).collect();
        self.terms_in_order(ids, taxonomies).await
    }

    /// The terms of `ids`, as decoded, with their taxonomies, in the order
    /// of `ids`; `taxonomies` empty for any, a term of two taxonomies
    /// answered once.
    async fn terms_in_order(
        &self,
        ids: Result<Vec<u64>, DbError>,
        taxonomies: &[&str],
    ) -> Result<Vec<(String, Term)>, DbError> {
        let ids = ids?;
        let mut found: std::collections::HashMap<u64, (String, Term)> =
            std::collections::HashMap::new();
        for batch in ids.chunks(500) {
            let mut sql = Sql::new(concat!("SELECT tt.taxonomy, ", terms_from!(), "WHERE "));
            if !taxonomies.is_empty() {
                sql.push("tt.taxonomy IN (");
                list(
                    &mut sql,
                    taxonomies.iter().map(|ty| Bind::Text((*ty).to_string())),
                );
                sql.push(" AND ");
            }
            sql.push("t.term_id IN (");
            list(&mut sql, batch.iter().map(|id| Bind::Int(*id)));
            let read = sql.all(self).await;
            for (taxonomy, term) in read.and_then(|rows| taxonomy_terms(&rows))? {
                found.entry(term.id).or_insert((taxonomy, term));
            }
        }
        Ok(ids.iter().filter_map(|id| found.remove(id)).collect())
    }

    /// `export_wp()`'s comments of a post: every one that is no spam,
    /// in the order stored, each with the `comment_approved` the export
    /// echoes.
    pub async fn export_comments(&self, post_id: u64) -> Result<Vec<(Comment, Vec<u8>)>, DbError> {
        let mut sql = select_comments_with(
            ", comment_approved",
            " FROM {prefix}comments \
             WHERE comment_post_ID = ? AND comment_approved <> 'spam' ORDER BY comment_ID",
        );
        sql.bind(Bind::Int(post_id));
        let rows = self.all(sql).await?;
        rows.iter()
            .map(|row| {
                comment(row).and_then(|item| {
                    let mut c = Columns::new(row);
                    let approved = c.bytes("comment_approved");
                    c.finish(approved).map(|approved| (item, approved))
                })
            })
            .collect()
    }

    /// `export_wp()`'s posts of a batch: `posts` as the server returns
    /// the `ID IN (...)` read.
    pub async fn export_posts(&self, ids: &[u64]) -> Result<Vec<Post>, DbError> {
        self.posts_in(ids).await
    }

    /// `get_adjacent_post()`: see [`adjacent_sql`].
    pub async fn adjacent_post(
        &self,
        post: &Post,
        previous: bool,
        terms: Option<(&str, &[u64])>,
        excluded: &[u64],
        statuses: &[StatusFilter],
    ) -> Result<Option<Post>, DbError> {
        let row = adjacent_sql(post, previous, terms, excluded, statuses)
            .optional(self)
            .await?;
        row.as_ref().map(crate::post).transpose()
    }

    /// A post's approved comments, as `WP_Comment_Query` orders them for
    /// the comment template: oldest first, then by ID.
    pub async fn comments(&self, post_id: u64) -> Result<Vec<Comment>, DbError> {
        let mut sql = select_comments(
            " FROM {prefix}comments \
             WHERE comment_post_ID = ? AND comment_approved = '1' AND comment_type NOT IN ({hidden})",
        );
        sql.bind(Bind::Int(post_id));
        self.limit_comments(&mut sql);
        sql.push(" ORDER BY comment_date_gmt ASC, comment_ID ASC");
        let rows = self.all(sql).await?;
        rows.iter().map(comment).collect()
    }

    /// The comments of `post_id` held for moderation whose author's email
    /// is `email`, notes and reactions left out, oldest first then by ID: what a comment
    /// query's `include_unapproved` adds. With `only`, just that comment.
    pub async fn held_comments(
        &self,
        post_id: u64,
        email: &[u8],
        only: Option<i64>,
    ) -> Result<Vec<Comment>, DbError> {
        let mut sql = select_comments(
            " FROM {prefix}comments \
             WHERE comment_post_ID = ? AND comment_approved = '0' AND comment_type NOT IN ({hidden}) \
             AND comment_author_email = ?",
        );
        sql.bind(Bind::Int(post_id));
        sql.bind(Bind::Bytes(email.to_vec()));
        if let Some(only) = only {
            sql.push(" AND comment_ID = ?");
            sql.bind(Bind::Signed(only));
        }
        self.limit_comments(&mut sql);
        sql.push(" ORDER BY comment_date_gmt ASC, comment_ID ASC");
        let rows = self.all(sql).await?;
        rows.iter().map(comment).collect()
    }

    /// The comments of `post_id` held for moderation that the user `user`
    /// wrote, notes and reactions left out, oldest first then by ID: what a
    /// comment query's `include_unapproved` adds for a logged in user.
    pub async fn user_held_comments(
        &self,
        post_id: u64,
        user: u64,
    ) -> Result<Vec<Comment>, DbError> {
        let mut sql = select_comments(
            " FROM {prefix}comments \
             WHERE comment_post_ID = ? AND comment_approved = '0' AND comment_type NOT IN ({hidden}) \
             AND user_id = ?",
        );
        sql.bind(Bind::Int(post_id));
        sql.bind(Bind::Int(user));
        self.limit_comments(&mut sql);
        sql.push(" ORDER BY comment_date_gmt ASC, comment_ID ASC");
        let rows = self.all(sql).await?;
        rows.iter().map(comment).collect()
    }

    /// How many approved top level comments of every type, notes too,
    /// `post_id` has from before `date_gmt`: `get_page_of_comment()`'s count.
    pub async fn older_comments(&self, post_id: u64, date_gmt: &str) -> Result<u64, DbError> {
        let mut sql = Sql::new(
            "SELECT COUNT(*) AS found FROM {prefix}comments WHERE comment_post_ID = ? \
             AND comment_approved = '1' AND comment_parent = 0 AND comment_date_gmt < ?",
        );
        sql.bind(Bind::Int(post_id));
        sql.bind(Bind::Text(date_gmt.into()));
        self.limit_comments(&mut sql);
        let row = self.one(sql).await?;
        integer(&row, "found").map_err(db_error)
    }

    /// The comments a comment feed lists, newest first: `post`'s, or
    /// those on published posts and attachments.
    pub async fn feed_comments(
        &self,
        post: Option<u64>,
        limit: u64,
    ) -> Result<Vec<Comment>, DbError> {
        let mut sql = select_comments(
            " FROM {prefix}comments JOIN {prefix}posts ON comment_post_ID = ID \
             WHERE (? IS NULL AND (post_status = 'publish' \
             OR (post_status = 'inherit' AND post_type = 'attachment')) OR comment_post_ID = ?) \
             AND comment_approved = '1' AND comment_type NOT IN ({hidden})",
        );
        sql.bind(Bind::Maybe(post));
        sql.bind(Bind::Maybe(post));
        self.limit_comments(&mut sql);
        sql.push(" ORDER BY comment_date_gmt DESC LIMIT ?");
        sql.bind(Bind::Int(limit));
        let rows = self.all(sql).await?;
        rows.iter().map(comment).collect()
    }

    /// `get_comments()` of the latest comments block: the approved
    /// comments on published posts, newest first, `limit` of them.
    pub async fn recent_comments(&self, limit: u64) -> Result<Vec<Comment>, DbError> {
        let mut sql = select_comments(
            " FROM {prefix}comments JOIN {prefix}posts ON comment_post_ID = ID \
             WHERE post_status = 'publish' AND comment_approved = '1' \
             AND comment_type NOT IN ({hidden})",
        );
        self.limit_comments(&mut sql);
        sql.push(" ORDER BY comment_date_gmt DESC, comment_ID DESC LIMIT ?");
        sql.bind(Bind::Int(limit));
        let rows = self.all(sql).await?;
        rows.iter().map(comment).collect()
    }

    /// The comments an archive's or search's comment feed lists, newest
    /// first: those on the posts `query` matches, however many.
    pub async fn archive_feed_comments(
        &self,
        query: &PostQuery,
        limit: u64,
    ) -> Result<Vec<Comment>, DbError> {
        let mut sql = select_comments(
            " FROM {prefix}comments WHERE comment_approved = '1' AND comment_type NOT IN ({hidden}) \
             AND comment_post_ID IN (SELECT ID FROM {prefix}posts WHERE ",
        );
        post_criteria(&mut sql, query);
        sql.push(")");
        self.limit_comments(&mut sql);
        sql.push(" ORDER BY comment_date_gmt DESC LIMIT ?");
        sql.bind(Bind::Int(limit));
        let rows = self.all(sql).await?;
        rows.iter().map(comment).collect()
    }

    /// `get_lastcommentmodified( 'GMT' )`: the latest approved comment's
    /// time, `None` without one; notes and reactions left out.
    pub async fn last_comment_modified(&self) -> Result<Option<String>, DbError> {
        let mut sql = Sql::new("SELECT ");
        Engine::date_text(&mut sql, "MAX(comment_date_gmt)");
        sql.push(
            " AS latest FROM {prefix}comments \
             WHERE comment_approved = '1' AND comment_type NOT IN ('note', 'reaction')",
        );
        self.latest(sql).await
    }

    /// Posts of type `post` in one status, as the dashboard lists them.
    pub async fn posts_by_status(&self, query: &StatusQuery<'_>) -> Result<Vec<Post>, DbError> {
        let mut sql =
            select_posts(" FROM {prefix}posts WHERE post_type = 'post' AND post_status = ?");
        sql.bind(Bind::Text(query.status.to_string()));
        if let Some(author) = query.author {
            sql.push(" AND post_author = ?");
            sql.bind(Bind::Int(author));
        }
        sql.push(match query.order {
            StatusOrder::DateAsc => " ORDER BY post_date ASC LIMIT ?",
            StatusOrder::DateDesc => " ORDER BY post_date DESC LIMIT ?",
            StatusOrder::ModifiedDesc => " ORDER BY post_modified DESC LIMIT ?",
        });
        sql.bind(Bind::Int(u64::from(query.limit)));
        let rows = self.all(sql).await?;
        rows.iter().map(post).collect()
    }

    /// `wp_count_posts( $post_type, 'readable' )`: the posts of each status,
    /// private ones only by `private_author` when given.
    pub async fn status_counts(
        &self,
        post_type: &str,
        private_author: Option<u64>,
    ) -> Result<Vec<(String, u64)>, DbError> {
        let mut sql = Sql::new(
            "SELECT post_status, COUNT(*) AS num_posts FROM {prefix}posts WHERE post_type = ?",
        );
        sql.bind(Bind::Text(post_type.into()));
        if let Some(author) = private_author {
            sql.push(
                " AND (post_status != 'private' OR (post_author = ? AND post_status = 'private'))",
            );
            sql.bind(Bind::Int(author));
        }
        self.counts_by_status(sql).await
    }

    /// The posts of `post_type` named `name` of each status, as
    /// `WP_Privacy_Requests_Table::get_request_counts()` counts requests.
    pub async fn named_status_counts(
        &self,
        post_type: &str,
        name: &str,
    ) -> Result<Vec<(String, u64)>, DbError> {
        let mut sql = Sql::new(
            "SELECT post_status, COUNT(*) AS num_posts FROM {prefix}posts \
             WHERE post_type = ? AND post_name = ?",
        );
        sql.bind(Bind::Text(post_type.into()));
        sql.bind(Bind::Text(name.into()));
        self.counts_by_status(sql).await
    }

    /// The statuses and counts `sql` selects, grouped by status.
    async fn counts_by_status(&self, mut sql: Sql) -> Result<Vec<(String, u64)>, DbError> {
        sql.push(" GROUP BY post_status");
        let rows = self.all(sql).await?;
        rows.iter()
            .map(|row| {
                let mut c = Columns::new(row);
                let count = (c.text("post_status"), c.integer::<u64>("num_posts"));
                c.finish(count)
            })
            .collect()
    }

    /// The posts of `post_type` by `author` the admin's All list shows.
    pub async fn own_posts(&self, post_type: &str, author: u64) -> Result<u64, DbError> {
        let sql = Sql::new(
            "SELECT COUNT(1) AS found FROM {prefix}posts WHERE post_type = ? \
             AND post_status NOT IN ('trash', 'auto-draft', 'inherit', 'request-pending', \
             'request-confirmed', 'request-failed', 'request-completed') AND post_author = ?",
        );
        let row = sql.and(post_type).and(author).one(self).await?;
        integer(&row, "found").map_err(db_error)
    }

    /// The posts of `post_type` among `ids` neither trashed nor auto-drafts.
    pub async fn sticky_count(&self, post_type: &str, ids: &[u64]) -> Result<u64, DbError> {
        let mut sql = Sql::new(
            "SELECT COUNT(1) AS found FROM {prefix}posts WHERE post_type = ? \
             AND post_status NOT IN ('trash', 'auto-draft') AND ID IN (",
        );
        sql.bind(Bind::Text(post_type.into()));
        list(&mut sql, ids_or_none(ids));
        let row = self.one(sql).await?;
        integer(&row, "found").map_err(db_error)
    }

    /// `months_dropdown()`'s months of the posts of `post_type`, newest first:
    /// of the trashed ones when `trash`, else of the others.
    pub async fn post_months(
        &self,
        post_type: &str,
        trash: bool,
    ) -> Result<Vec<(u32, u32)>, DbError> {
        let mut sql = Sql::new("SELECT DISTINCT ");
        Engine::date_part(&mut sql, DatePart::Year, "post_date");
        sql.push(" AS year, ");
        Engine::date_part(&mut sql, DatePart::Month, "post_date");
        sql.push(" AS month FROM {prefix}posts WHERE post_type = ? AND ");
        sql.push(if trash {
            "post_status = 'trash'"
        } else {
            "post_status != 'auto-draft' AND post_status != 'trash'"
        });
        // PHP orders by `post_date`, which falls in the month: the same order.
        sql.push(" ORDER BY year DESC, month DESC");
        sql.bind(Bind::Text(post_type.into()));
        let rows = self.all(sql).await?;
        rows.iter()
            .map(|row| {
                let mut c = Columns::new(row);
                let year = c.integer("year");
                let month = c.integer("month");
                c.finish((year, month))
            })
            .collect()
    }

    /// `get_available_post_mime_types( $post_type )`: the MIME types its
    /// posts have, each once.
    pub async fn mime_types(&self, post_type: &str) -> Result<Vec<String>, DbError> {
        let sql = Sql::new(
            "SELECT DISTINCT post_mime_type FROM {prefix}posts \
             WHERE post_type = ? AND post_mime_type != ''",
        );
        let rows = sql.and(post_type).all(self).await?;
        rows.iter()
            .map(|row| {
                let mut c = Columns::new(row);
                let mime = c.text("post_mime_type");
                c.finish(mime)
            })
            .collect()
    }

    /// Whether a post other than `id` is named `name`, as
    /// `wp_unique_post_slug()` checks an attachment's slug.
    pub async fn post_name_taken(&self, name: &str, id: u64) -> Result<bool, DbError> {
        let sql = Sql::new("SELECT ID FROM {prefix}posts WHERE post_name = ? AND ID != ? LIMIT 1");
        let row = sql.and(name).and(id).optional(self).await?;
        Ok(row.is_some())
    }

    /// Whether a post other than `id` of `post_type` is named `name`, as
    /// `wp_unique_post_slug()` checks its slug: among the children of
    /// `parent`, attachments too, in a hierarchical type.
    pub async fn post_slug_taken(
        &self,
        name: &str,
        (id, post_type): (u64, &str),
        parent: Option<u64>,
    ) -> Result<bool, DbError> {
        let mut sql =
            Sql::new("SELECT ID FROM {prefix}posts WHERE post_name = ? AND ID != ? AND post_type ")
                .and(name)
                .and(id);
        match parent {
            Some(parent) => {
                sql.push("IN (?, 'attachment') AND post_parent = ?");
                sql.bind(Bind::Text(post_type.into()));
                sql.bind(Bind::Int(parent));
            }
            None => {
                sql.push("= ?");
                sql.bind(Bind::Text(post_type.into()));
            }
        }
        sql.push(" LIMIT 1");
        Ok(sql.optional(self).await?.is_some())
    }

    /// `has_meta( $post_id )`: each entry's ID, key and value.
    pub async fn post_meta_entries(
        &self,
        post_id: u64,
    ) -> Result<Vec<(u64, Vec<u8>, Vec<u8>)>, DbError> {
        let rows = Sql::new(
            "SELECT meta_id, COALESCE(meta_key, '') AS name, COALESCE(meta_value, '') AS value \
             FROM {prefix}postmeta WHERE post_id = ? ORDER BY meta_key, meta_id",
        )
        .and(post_id)
        .all(self)
        .await?;
        rows.iter()
            .map(|row| {
                let mut c = Columns::new(row);
                let entry = (
                    c.integer::<u64>("meta_id"),
                    c.bytes("name"),
                    c.bytes("value"),
                );
                c.finish(entry)
            })
            .collect()
    }

    /// The keys `meta_form()` offers: the first 30 that start with no `_`.
    pub async fn post_meta_keys(&self) -> Result<Vec<Vec<u8>>, DbError> {
        let rows = Sql::new(
            "SELECT DISTINCT meta_key FROM {prefix}postmeta WHERE meta_key NOT LIKE ? \
             ORDER BY meta_key LIMIT 30",
        )
        .and("\\_%")
        .all(self)
        .await?;
        rows.iter()
            .map(|row| {
                let mut c = Columns::new(row);
                let key = c.bytes("meta_key");
                c.finish(key)
            })
            .collect()
    }

    /// `to_ping` and `pinged` of the post `id`, none for one that is gone.
    pub async fn post_pings(&self, id: u64) -> Result<Option<(Vec<u8>, Vec<u8>)>, DbError> {
        let sql = Sql::new("SELECT to_ping, pinged FROM {prefix}posts WHERE ID = ?");
        let row = sql.and(id).optional(self).await?;
        row.as_ref()
            .map(|row| {
                let mut c = Columns::new(row);
                let pings = (c.bytes("to_ping"), c.bytes("pinged"));
                c.finish(pings)
            })
            .transpose()
    }

    /// `get_pending_comments_num( $post_id )`.
    pub async fn pending_comments(&self, post_id: u64) -> Result<u64, DbError> {
        let sql = Sql::new(
            "SELECT COUNT(comment_ID) AS found FROM {prefix}comments \
             WHERE comment_post_ID = ? AND comment_approved = '0' AND comment_type NOT IN ('note', 'reaction')",
        );
        let row = sql.and(post_id).one(self).await?;
        integer(&row, "found").map_err(db_error)
    }

    /// `WP_User_Query`'s users for a `capability`: those whose capabilities
    /// meta, `key`, names any of `names` (roles or capabilities), by name.
    pub async fn users_with(&self, key: &str, names: &[String]) -> Result<Vec<User>, DbError> {
        let mut sql = Sql::new(
            "SELECT DISTINCT ID, display_name, user_nicename, user_login, user_email, user_url, \
             '' AS first_name, '' AS last_name, '' AS description \
             FROM {prefix}users u INNER JOIN {prefix}usermeta m ON u.ID = m.user_id \
             WHERE m.meta_key = ? AND (",
        );
        sql.bind(Bind::Text(key.into()));
        for (i, name) in names.iter().enumerate() {
            sql.push(if i > 0 {
                " OR m.meta_value LIKE ?"
            } else {
                "m.meta_value LIKE ?"
            });
            sql.bind(Bind::Text(format!("%\"{}\"%", esc_like(name))));
        }
        sql.push(") ORDER BY display_name ASC");
        let rows = self.all(sql).await?;
        rows.iter().map(user).collect()
    }

    /// `wp_count_comments( $post )`'s approved, moderated, spam and trashed
    /// comments, and `user`'s approved and pending ones; notes and reactions left out, and
    /// those on other posts when `post` is not 0.
    pub async fn comment_counts(&self, user: u64, post: u64) -> Result<[u64; 5], DbError> {
        let mut sql = Sql::new(
            "SELECT COUNT(CASE WHEN comment_approved = '1' THEN 1 END) AS approved, \
             COUNT(CASE WHEN comment_approved = '0' THEN 1 END) AS moderated, \
             COUNT(CASE WHEN comment_approved = 'spam' THEN 1 END) AS spam, \
             COUNT(CASE WHEN comment_approved = 'trash' THEN 1 END) AS trash, \
             COUNT(CASE WHEN user_id = ? AND comment_approved IN ('0', '1') THEN 1 END) AS mine \
             FROM {prefix}comments WHERE comment_type NOT IN ({hidden})",
        );
        sql.bind(Bind::Int(user));
        post_filter(&mut sql, post);
        let row = self.one(sql).await?;
        let mut c = Columns::new(&row);
        let counts =
            ["approved", "moderated", "spam", "trash", "mine"].map(|name| c.integer::<u64>(name));
        c.finish(counts)
    }

    /// Whether any approved or pending comment is of one of `types`.
    pub async fn has_comment_types(&self, types: &[&str]) -> Result<bool, DbError> {
        let mut sql = Sql::new(
            "SELECT comment_ID FROM {prefix}comments \
             WHERE comment_approved IN ('0', '1') AND comment_type IN (",
        );
        list(
            &mut sql,
            types.iter().map(|kind| Bind::Text((*kind).into())),
        );
        sql.push(" LIMIT 1");
        let rows = self.all(sql).await?;
        Ok(!rows.is_empty())
    }

    /// `WP_Comment_Query`'s comments in `filter`, sorted by `order`'s
    /// columns of `COMMENT_ORDERBY`, descending where true, with their
    /// `comment_approved`.
    pub async fn list_comments(
        &self,
        filter: &CommentFilter<'_>,
        order: &[(&str, bool)],
        limit: u32,
        offset: u32,
    ) -> Result<Vec<(Comment, String)>, DbError> {
        let mut sql = select_comments(", comment_approved FROM {prefix}comments WHERE ");
        comment_filter(&mut sql, filter);
        let columns = order.iter().filter_map(|(name, desc)| {
            let column = COMMENT_ORDERBY.iter().find(|column| *column == name)?;
            Some((*column, *desc))
        });
        for (i, (column, desc)) in columns.enumerate() {
            sql.push(if i == 0 { " ORDER BY " } else { ", " });
            sql.push(column);
            sql.push(if desc { " DESC" } else { " ASC" });
        }
        sql.push(" LIMIT ? OFFSET ?");
        sql.bind(Bind::Int(limit.into()));
        sql.bind(Bind::Int(offset.into()));
        let rows = self.all(sql).await?;
        rows.iter()
            .map(|row| {
                comment(row).and_then(|comment| {
                    let mut c = Columns::new(row);
                    let approved = c.text("comment_approved");
                    c.finish((comment, approved))
                })
            })
            .collect()
    }

    /// How many comments `filter` finds.
    pub async fn count_comments(&self, filter: &CommentFilter<'_>) -> Result<u64, DbError> {
        let mut sql = Sql::new("SELECT COUNT(*) AS found FROM {prefix}comments WHERE ");
        comment_filter(&mut sql, filter);
        let row = self.one(sql).await?;
        integer(&row, "found").map_err(db_error)
    }

    /// `get_comment_meta( $id, $key, true )`: the first value stored.
    pub async fn comment_meta(&self, id: u64, key: &str) -> Result<Option<Vec<u8>>, DbError> {
        self.first_meta(
            "SELECT meta_key, meta_value FROM {prefix}commentmeta WHERE comment_id = ? AND meta_key = ? ORDER BY meta_id",
            id,
            key,
        )
        .await
    }

    /// `get_comment( $id )->comment_approved`, `None` for no such comment.
    pub async fn comment_approved(&self, id: u64) -> Result<Option<String>, DbError> {
        let sql = Sql::new("SELECT comment_approved FROM {prefix}comments WHERE comment_ID = ?");
        let row = sql.and(id).optional(self).await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let mut c = Columns::new(&row);
        let approved = c.text("comment_approved");
        c.finish(approved).map(Some)
    }

    /// The `customize_changeset` post of `uuid`, as `find_changeset_post_id()`
    /// finds it in any status: its ID and status.
    pub async fn changeset(&self, uuid: &str) -> Result<Option<(u64, String)>, DbError> {
        let sql = Sql::new(concat!(
            "SELECT ID, post_status FROM {prefix}posts ",
            "WHERE post_type = 'customize_changeset' AND post_name = ? LIMIT 1"
        ));
        let row = sql.and(uuid).optional(self).await;
        let read = |row: Record| {
            let mut c = Columns::new(&row);
            let found = (c.integer("ID"), c.text("post_status"));
            c.finish(found)
        };
        row.and_then(|row| row.map(read).transpose())
    }

    /// `get_comment( $id )` in any state.
    pub async fn any_comment(&self, id: u64) -> Result<Option<Comment>, DbError> {
        let mut sql = select_comments(" FROM {prefix}comments WHERE comment_ID = ?");
        sql.bind(Bind::Int(id));
        let row = self.optional(sql).await?;
        row.as_ref().map(comment).transpose()
    }

    /// One comment by ID that is held for moderation, of any type.
    pub async fn held_comment(&self, id: u64) -> Result<Option<Comment>, DbError> {
        let mut sql = select_comments(
            " FROM {prefix}comments WHERE comment_ID = ? AND comment_approved = '0'",
        );
        sql.bind(Bind::Int(id));
        let row = self.optional(sql).await?;
        row.as_ref().map(comment).transpose()
    }

    /// One approved comment by ID, of any type.
    pub async fn comment(&self, id: u64) -> Result<Option<Comment>, DbError> {
        let mut sql = select_comments(
            " FROM {prefix}comments WHERE comment_ID = ? AND comment_approved = '1'",
        );
        sql.bind(Bind::Int(id));
        let row = self.optional(sql).await?;
        row.as_ref().map(comment).transpose()
    }

    /// One user by ID, with the first value of each name meta as
    /// `get_user_meta( $id, $key, true )` reads it.
    pub async fn user(&self, id: u64) -> Result<Option<User>, DbError> {
        let sql = Sql::new(concat!(
            user_columns!(),
            " FROM {prefix}users u WHERE ID = ?"
        ));
        let row = sql.and(id).optional(self).await?;
        row.as_ref().map(user).transpose()
    }

    /// `WP_User_Query`'s users in `filter`, sorted by `order`'s columns of
    /// `USER_ORDERBY`, descending where true, `limit` from `offset`.
    pub async fn list_users(
        &self,
        filter: &UserFilter<'_>,
        order: &[(&str, bool)],
        limit: u32,
        offset: u32,
    ) -> Result<Vec<User>, DbError> {
        let columns: Vec<(&'static str, bool)> = order
            .iter()
            .filter_map(|(name, desc)| {
                let column = USER_ORDERBY.iter().find(|column| *column == name)?;
                Some((*column, *desc))
            })
            .collect();
        let mut sql = Sql::new(concat!(user_columns!(), " FROM {prefix}users u"));
        // `get_posts_by_author_sql( 'post' )`'s counts, for their order.
        if columns.iter().any(|(column, _)| *column == "post_count") {
            sql.push(
                " LEFT OUTER JOIN (SELECT post_author, COUNT(*) AS post_count FROM {prefix}posts \
                 WHERE post_type = 'post' AND (post_status = 'publish' \
                 OR (post_status = 'private' AND (? = 1 OR post_author = ?))) \
                 GROUP BY post_author) p ON (u.ID = p.post_author)",
            );
            sql.bind(Bind::Int(u64::from(filter.all_private)));
            sql.bind(Bind::Int(filter.me));
        }
        user_filter(&mut sql, filter);
        for (i, (column, desc)) in columns.into_iter().enumerate() {
            sql.push(if i == 0 { " ORDER BY " } else { ", " });
            sql.push(column);
            sql.push(if desc { " DESC" } else { " ASC" });
        }
        sql.push(" LIMIT ? OFFSET ?");
        sql.bind(Bind::Int(limit.into()));
        sql.bind(Bind::Int(offset.into()));
        let rows = self.all(sql).await?;
        rows.iter().map(user).collect()
    }

    /// How many users `filter` finds.
    pub async fn count_users(&self, filter: &UserFilter<'_>) -> Result<u64, DbError> {
        let mut sql = Sql::new("SELECT COUNT(*) AS found FROM {prefix}users u");
        user_filter(&mut sql, filter);
        let row = self.one(sql).await?;
        integer(&row, "found").map_err(db_error)
    }

    /// The authors of posts of `post_type`, of any status, as the Export
    /// screen reads them.
    pub async fn post_authors(&self, post_type: &str) -> Result<Vec<u64>, DbError> {
        let sql = Sql::new("SELECT DISTINCT post_author FROM {prefix}posts WHERE post_type = ?");
        let rows = sql.and(post_type).all(self).await?;
        rows.iter()
            .map(|row| {
                let mut c = Columns::new(row);
                let id = c.integer::<u64>("post_author");
                c.finish(id)
            })
            .collect()
    }

    /// Every post of `post_type` whatever its status, newest first, as
    /// `WP_Query` orders posts by date.
    pub async fn posts_of_type(&self, post_type: &str) -> Result<Vec<Post>, DbError> {
        let mut sql = select_posts(" FROM {prefix}posts WHERE ");
        sql.push("post_type = ? ORDER BY post_date DESC");
        sql.bind(Bind::Text(post_type.to_string()));
        self.select(sql).await
    }

    /// The published posts of `post_type` with the `wp_theme` term named
    /// `theme`, newest first, as `WP_Query` finds them by a taxonomy query.
    pub async fn theme_posts(&self, post_type: &str, theme: &str) -> Result<Vec<Post>, DbError> {
        let mut sql = select_posts(" FROM {prefix}posts WHERE ");
        sql.push(
            "post_type = ? AND post_status = 'publish' AND ID IN (SELECT tr.object_id \
             FROM {prefix}term_relationships tr JOIN {prefix}term_taxonomy tt \
             ON tt.term_taxonomy_id = tr.term_taxonomy_id JOIN {prefix}terms t \
             ON t.term_id = tt.term_id WHERE tt.taxonomy = 'wp_theme' AND t.name = ?) \
             ORDER BY post_date DESC",
        );
        sql.bind(Bind::Text(post_type.to_string()));
        sql.bind(Bind::Text(theme.to_string()));
        self.select(sql).await
    }

    /// The newest revision of `post` and how many it has, none without any,
    /// as `wp_get_latest_revision_id_and_total_count()` reads them.
    pub async fn latest_revision(&self, post: u64) -> Result<Option<(u64, u64)>, DbError> {
        let sql = Sql::new(
            "SELECT ID, (SELECT COUNT(*) FROM {prefix}posts WHERE post_parent = ? \
             AND post_type = 'revision' AND post_status = 'inherit') AS total \
             FROM {prefix}posts WHERE post_parent = ? AND post_type = 'revision' \
             AND post_status = 'inherit' ORDER BY post_date DESC, ID DESC LIMIT 1",
        );
        let row = sql.and(post).and(post).optional(self).await?;
        row.map(|row| {
            let mut c = Columns::new(&row);
            let found = (c.integer::<u64>("ID"), c.integer::<u64>("total"));
            c.finish(found)
        })
        .transpose()
    }

    /// `wp_get_users_with_no_role()`: those whose `key` meta does not match
    /// `regex`, the roles' names.
    pub async fn users_without_role(&self, key: &str, regex: &str) -> Result<Vec<u64>, DbError> {
        let mut sql = Sql::new("SELECT user_id FROM {prefix}usermeta WHERE meta_key = ? AND ");
        sql.bind(Bind::Text(key.into()));
        Engine::not_matching(&mut sql, "meta_value", regex.into());
        let rows = self.all(sql).await?;
        rows.iter()
            .map(|row| {
                let mut c = Columns::new(row);
                let id = c.integer::<u64>("user_id");
                c.finish(id)
            })
            .collect()
    }

    /// The `key` meta of every user, by user ID, as `count_users()` reads
    /// them.
    pub async fn users_meta(&self, key: &str) -> Result<Vec<(u64, Vec<u8>)>, DbError> {
        let sql = Sql::new(
            "SELECT user_id, meta_value FROM {prefix}usermeta \
             INNER JOIN {prefix}users ON user_id = ID WHERE meta_key = ?",
        );
        let rows = sql.and(key).all(self).await?;
        rows.iter()
            .map(|row| {
                let mut c = Columns::new(row);
                let value = c.nullable("meta_value").unwrap_or_default();
                let value = (c.integer::<u64>("user_id"), value);
                c.finish(value)
            })
            .collect()
    }

    /// `attachment_url_to_postid()`'s lookup: each post whose
    /// `_wp_attached_file` the collation finds equal to `path`, and the value.
    pub async fn attached_files(&self, path: &[u8]) -> Result<Vec<(u64, Vec<u8>)>, DbError> {
        // Bound as text, so the column's collation compares, as PHP's `%s` does.
        let path = String::from_utf8_lossy(path).into_owned();
        let mut sql = Sql::new(
            "SELECT post_id, meta_value FROM {prefix}postmeta \
             WHERE meta_key = '_wp_attached_file' AND meta_value = ? ORDER BY meta_id",
        );
        sql.bind(Bind::Text(path));
        let rows = self.all(sql).await?;
        rows.iter()
            .map(|row| {
                let mut c = Columns::new(row);
                let value = (c.integer::<u64>("post_id"), c.bytes("meta_value"));
                c.finish(value)
            })
            .collect()
    }

    /// The attachments `get_uploaded_header_images()` finds: each one, public
    /// or inheriting, marked a custom header of the theme `stylesheet`, by ID.
    pub async fn custom_headers(&self, stylesheet: &str) -> Result<Vec<u64>, DbError> {
        let mut sql = Sql::new(
            "SELECT m.post_id FROM {prefix}postmeta m \
             INNER JOIN {prefix}posts p ON p.ID = m.post_id \
             WHERE m.meta_key = '_wp_attachment_is_custom_header' AND m.meta_value = ? \
             AND p.post_type = 'attachment' AND p.post_status IN ('publish', 'inherit') \
             ORDER BY m.post_id",
        );
        sql.bind(Bind::Text(stylesheet.to_string()));
        let rows = self.all(sql).await?;
        rows.iter()
            .map(|row| {
                let mut c = Columns::new(row);
                let id = c.integer::<u64>("post_id");
                c.finish(id)
            })
            .collect()
    }

    /// `count_many_users_posts( $ids )`: each author's published posts, and
    /// private ones too when `all_private`, or else `me`'s own.
    pub async fn user_post_counts(
        &self,
        ids: &[u64],
        all_private: bool,
        me: u64,
    ) -> Result<Vec<(u64, u64)>, DbError> {
        let mut sql = Sql::new(
            "SELECT post_author, COUNT(*) AS found FROM {prefix}posts WHERE post_type = 'post' \
             AND (post_status = 'publish' OR (post_status = 'private' AND (? = 1 OR post_author = ?))) \
             AND post_author IN (",
        );
        sql.bind(Bind::Int(u64::from(all_private)));
        sql.bind(Bind::Int(me));
        list(&mut sql, ids_or_none(ids));
        sql.push(" GROUP BY post_author");
        let rows = self.all(sql).await?;
        rows.iter()
            .map(|row| {
                let mut c = Columns::new(row);
                let counted = (c.integer::<u64>("post_author"), c.integer::<u64>("found"));
                c.finish(counted)
            })
            .collect()
    }

    /// `get_user_by( 'login' | 'email', $value )`: the user whose column
    /// matches as the database's collation compares, the first by ID.
    pub async fn credentials(
        &self,
        field: UserField,
        value: &[u8],
    ) -> Result<Option<Credentials>, DbError> {
        let sql = Sql::new(match field {
            UserField::Login => {
                "SELECT ID, user_login, user_pass, user_activation_key FROM {prefix}users WHERE user_login = ? ORDER BY ID LIMIT 1"
            }
            UserField::Email => {
                "SELECT ID, user_login, user_pass, user_activation_key FROM {prefix}users WHERE user_email = ? ORDER BY ID LIMIT 1"
            }
        });
        let row = sql.and(value).optional(self).await?;
        row.map(|row| {
            let mut c = Columns::new(&row);
            let credentials = Credentials {
                id: c.integer::<u64>("ID"),
                login: c.bytes("user_login"),
                pass: c.bytes("user_pass"),
                activation_key: c.bytes("user_activation_key"),
            };
            c.finish(credentials)
        })
        .transpose()
    }

    /// Whether the user is the author of a post of any type or status, or
    /// the owner of a link, as `users.php` asks before a deletion.
    pub async fn owns_content(&self, user: u64) -> Result<bool, DbError> {
        for sql in [
            "SELECT ID FROM {prefix}posts WHERE post_author = ? LIMIT 1",
            "SELECT link_id FROM {prefix}links WHERE link_owner = ? LIMIT 1",
        ] {
            let query = Sql::new(sql).and(user);
            if query.optional(self).await?.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// `get_user_meta( $user_id, $key, true )`: the first value stored.
    pub async fn user_meta(&self, user_id: u64, key: &str) -> Result<Option<Vec<u8>>, DbError> {
        self.first_meta(
            "SELECT meta_key, meta_value FROM {prefix}usermeta WHERE user_id = ? AND meta_key = ? ORDER BY umeta_id",
            user_id,
            key,
        )
        .await
    }

    /// The first `meta_value` of `sql`'s object `id` and `key`. A NULL is
    /// `None`, as `get_metadata()` answers it like a key that is not set.
    async fn first_meta(
        &self,
        sql: &'static str,
        id: u64,
        key: &str,
    ) -> Result<Option<Vec<u8>>, DbError> {
        let values = self.exact_values(sql, id, key).await?;
        Ok(values.into_iter().next().flatten())
    }

    /// The values of `sql`'s object `id` whose key is `key` byte for byte:
    /// the collation also finds one of another case or with ignored bytes.
    async fn exact_values(
        &self,
        sql: &'static str,
        id: u64,
        key: &str,
    ) -> Result<Vec<Option<Vec<u8>>>, DbError> {
        let rows = Sql::new(sql).and(id).and(key).all(self).await?;
        exact_meta(&rows, key)
    }

    /// The table prefix, which some meta keys begin with.
    pub fn prefix(&self) -> &str {
        self.prefix.as_str()
    }

    /// The server's `VERSION()` and the connection's collation, as Site
    /// Health's Info tab shows them.
    pub async fn server(&self) -> Result<(String, String), DbError> {
        let row = Sql::new("SELECT VERSION() AS version, @@collation_connection AS collation")
            .one(self)
            .await?;
        let mut c = Columns::new(&row);
        let server = (c.text("version"), c.text("collation"));
        c.finish(server)
    }

    /// The terms of `slugs`, `(taxonomy, slug)` pairs, and the categories
    /// with `category_ids`, each with its taxonomy.
    pub async fn find_terms(
        &self,
        slugs: &[(String, Vec<u8>)],
        category_ids: &[u64],
    ) -> Result<Vec<(String, Term)>, DbError> {
        let mut sql = Sql::new(concat!(
            "SELECT tt.taxonomy, ",
            terms_from!(),
            "WHERE (tt.taxonomy = 'category' AND t.term_id IN ("
        ));
        list(&mut sql, ids_or_none(category_ids));
        sql.push(")");
        for (taxonomy, slug) in slugs {
            sql.push(" OR (tt.taxonomy = ? AND t.slug = ?)");
            sql.bind(Bind::Text(taxonomy.clone()));
            sql.bind(Bind::Text(String::from_utf8_lossy(slug).into_owned()));
        }
        let rows = self.all(sql).await?;
        rows.iter()
            .map(|row| {
                let mut c = Columns::new(row);
                let taxonomy = c.text("taxonomy");
                c.finish(taxonomy)
                    .and_then(|taxonomy| term(row).map(|term| (taxonomy, term)))
            })
            .collect()
    }

    /// A page of the terms of `taxonomy` with posts, by ID, as the sitemap
    /// of a taxonomy lists them.
    pub async fn terms_with_posts(
        &self,
        taxonomy: &str,
        limit: u64,
        offset: u64,
    ) -> Result<Vec<Term>, DbError> {
        let sql = Sql::new(concat!(
            "SELECT ",
            terms_from!(),
            "WHERE tt.taxonomy = ? AND tt.count > 0 ORDER BY t.term_id LIMIT ? OFFSET ?"
        ));
        let rows = sql.and(taxonomy).and(limit).and(offset).all(self).await?;
        rows.iter().map(term).collect()
    }

    /// `get_terms()` for a tag cloud: the terms of `taxonomy` with posts,
    /// the most used first, `limit` of them, each with its post count. As
    /// `WP_Term_Query` asks, so that a tie in the count, which the plan
    /// breaks, is broken as it breaks it.
    pub async fn cloud_terms(&self, taxonomy: &str, limit: u64) -> Result<Vec<Term>, DbError> {
        self.term_query(&TermQuery {
            taxonomy: taxonomy.into(),
            nonempty: true,
            order: Some((TermOrder::Count, true)),
            limit: Some(limit),
            ..TermQuery::default()
        })
        .await
    }

    /// Every term of `taxonomy` with its post count, by name, as
    /// `get_terms()` orders them for `wp_list_categories()`.
    pub async fn taxonomy_terms(&self, taxonomy: &str) -> Result<Vec<Term>, DbError> {
        let sql = Sql::new(concat!(
            "SELECT ",
            terms_from!(),
            "WHERE tt.taxonomy = ? ORDER BY t.name ASC"
        ));
        let rows = sql.and(taxonomy).all(self).await?;
        rows.iter().map(term).collect()
    }

    /// The `term_id` and `term_taxonomy_id` of the terms `WP_Term_Query`
    /// selects with `query` unordered, as `WP_Tax_Query` resolves a clause's.
    pub async fn term_ids(&self, query: &TermQuery) -> Result<Vec<(u64, u64)>, DbError> {
        let rows = self.all(term_ids_sql(query)).await?;
        rows.iter().map(term_id_pair).collect()
    }

    /// The terms `WP_Term_Query` selects with `query`, in its order: its
    /// query for IDs as written, whose plan orders ties, then those terms.
    pub async fn term_query(&self, query: &TermQuery) -> Result<Vec<Term>, DbError> {
        let mut sql = term_where(Sql::new("SELECT t.term_id"), query);
        order_terms(&mut sql, query);
        if let Some(limit) = query.limit {
            sql.push(" LIMIT ? OFFSET ?");
            sql.bind(Bind::Int(limit));
            sql.bind(Bind::Int(query.offset));
        }
        let rows = self.all(sql).await?;
        let ids: Result<Vec<u64>, DbError> = rows.iter().map(term_id).collect();
        let mut sql = Sql::new(concat!("SELECT ", terms_from!(), "WHERE tt.taxonomy IN ("));
        taxonomies(&mut sql, query);
        sql.push(" AND t.term_id IN (");
        list(&mut sql, ids_or_none(ids.as_deref().unwrap_or_default()));
        let rows = self.all(sql).await;
        ids.and_then(|ids| {
            let terms: Result<Vec<Term>, DbError> =
                rows.and_then(|rows| rows.iter().map(term).collect());
            terms.map(|mut terms| {
                // A term's first place counts, so the later ones go in first.
                let places = ids.iter().copied().enumerate().rev();
                let places: HashMap<u64, usize> = places.map(|(at, id)| (id, at)).collect();
                terms.sort_by_key(|term| places.get(&term.id).copied());
                terms
            })
        })
    }

    /// The terms of each of the `query`'s objects, a row for each object
    /// that has one, in the query's order: what `WP_Term_Query` reads for
    /// `all_with_object_id`.
    pub async fn object_terms(&self, query: &TermQuery) -> Result<Vec<TermOfObject>, DbError> {
        let select = "SELECT tr.object_id, tt.term_taxonomy_id, tt.taxonomy, t.term_id, t.name, \
                      t.slug, tt.description, tt.parent, tt.count";
        let mut sql = term_where(Sql::new(select), query);
        order_terms(&mut sql, query);
        let rows = self.all(sql).await?;
        rows.iter().map(object_term).collect()
    }

    /// The published posts in each term of `taxonomy`, as `(term ID, post
    /// ID)`: what `_pad_term_counts()` reads.
    pub async fn term_posts(&self, taxonomy: &str) -> Result<Vec<(u64, u64)>, DbError> {
        let sql = Sql::new(
            "SELECT tt.term_id, tr.object_id FROM {prefix}term_relationships tr \
             JOIN {prefix}term_taxonomy tt ON tt.term_taxonomy_id = tr.term_taxonomy_id \
             JOIN {prefix}posts p ON tr.object_id = p.ID \
             WHERE tt.taxonomy = ? AND p.post_type = 'post' AND p.post_status = 'publish'",
        );
        let rows = sql.and(taxonomy).all(self).await?;
        rows.iter()
            .map(|row| {
                let mut c = Columns::new(row);
                let pair = (c.integer::<u64>("term_id"), c.integer::<u64>("object_id"));
                c.finish(pair)
            })
            .collect()
    }

    /// `wp_count_terms()` of `taxonomy`: its terms, those `search` finds
    /// when given.
    pub async fn count_terms(&self, taxonomy: &str, search: Option<&str>) -> Result<u64, DbError> {
        let mut sql = Sql::new(
            "SELECT COUNT(*) AS found FROM {prefix}terms AS t \
             INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id \
             WHERE tt.taxonomy IN (?)",
        );
        sql.bind(Bind::Text(taxonomy.into()));
        if let Some(search) = search {
            search_terms(&mut sql, search);
        }
        let row = self.one(sql).await?;
        integer(&row, "found").map_err(db_error)
    }

    /// `wp_count_terms()` of `query`: the terms it selects, without its
    /// order, limit and offset.
    pub async fn term_query_count(&self, query: &TermQuery) -> Result<u64, DbError> {
        let sql = term_where(Sql::new("SELECT COUNT(*) AS found"), query);
        let row = self.one(sql).await?;
        integer(&row, "found").map_err(db_error)
    }

    /// How many terms of `taxonomy` have posts.
    pub async fn count_terms_with_posts(&self, taxonomy: &str) -> Result<u64, DbError> {
        let sql = Sql::new(
            "SELECT COUNT(*) AS found FROM {prefix}term_taxonomy \
             WHERE taxonomy = ? AND count > 0",
        );
        let row = sql.and(taxonomy).one(self).await?;
        integer(&row, "found").map_err(db_error)
    }

    /// `wp_get_archives()`'s periods of the published posts of `post_type`,
    /// newest first.
    pub async fn date_counts(
        &self,
        post_type: &str,
        period: Period,
    ) -> Result<Vec<DateCount>, DbError> {
        let mut sql = Sql::new("SELECT ");
        let number = |sql: &mut Sql, part, date| {
            Engine::integer(sql, |sql| Engine::date_part(sql, part, date));
        };
        number(&mut sql, DatePart::Year, "post_date");
        sql.push(" AS y, ");
        match period {
            Period::Year => sql.push("0 AS m, 0 AS d, 0 AS w"),
            Period::Month => {
                number(&mut sql, DatePart::Month, "post_date");
                sql.push(" AS m, 0 AS d, 0 AS w");
            }
            Period::Day => {
                number(&mut sql, DatePart::Month, "post_date");
                sql.push(" AS m, ");
                number(&mut sql, DatePart::Day, "post_date");
                sql.push(" AS d, 0 AS w");
            }
            // `_wp_mysql_week()`, the month and day of the week's latest post.
            Period::Week(start) => {
                number(&mut sql, DatePart::Month, "MAX(post_date)");
                sql.push(" AS m, ");
                number(&mut sql, DatePart::Day, "MAX(post_date)");
                sql.push(" AS d, ");
                Engine::integer(&mut sql, |sql| Engine::week(sql, "post_date", start));
                sql.push(" AS w");
            }
        }
        sql.push(
            ", COUNT(ID) AS posts FROM {prefix}posts \
             WHERE post_type = ? AND post_status = 'publish' GROUP BY ",
        );
        let mut sql = sql.and(post_type);
        sql.push(match period {
            Period::Year => "y ORDER BY y DESC",
            Period::Month => "y, m ORDER BY y DESC, m DESC",
            Period::Day => "y, m, d ORDER BY y DESC, m DESC, d DESC",
            Period::Week(_) => "w, y ORDER BY MAX(post_date) DESC",
        });
        let rows = self.all(sql).await?;
        rows.iter().map(date_count).collect()
    }

    /// Whether a post of `post_type` is published, as `wp_count_posts()`
    /// tells the calendar block.
    pub async fn has_published_posts(&self, post_type: &str) -> Result<bool, DbError> {
        let sql = Sql::new(
            "SELECT COUNT(*) AS found FROM {prefix}posts \
             WHERE post_type = ? AND post_status = 'publish' LIMIT 1",
        );
        let row = sql.and(post_type).one(self).await?;
        let mut c = Columns::new(&row);
        let found = c.integer::<i64>("found") > 0;
        c.finish(found)
    }

    /// `is_multi_author()`'s read: whether published posts have more than
    /// one author.
    pub async fn multi_author(&self) -> Result<bool, DbError> {
        let sql = Sql::new(
            "SELECT DISTINCT post_author FROM {prefix}posts \
             WHERE post_type = 'post' AND post_status = 'publish' LIMIT 2",
        );
        multiple_authors(&sql.all(self).await?)
    }

    /// `get_calendar()`'s reads of the month `month` of `year`, which has
    /// `last_day` days: the published posts of `post_type` in the months
    /// around it and its days.
    pub async fn calendar_month(
        &self,
        post_type: &str,
        year: i64,
        month: u64,
        last_day: u64,
    ) -> Result<CalendarMonth, DbError> {
        // The dates as get_calendar() writes them into its SQL.
        let first = format!("{year}-{month:02}-01");
        let last = format!("{year}-{month:02}-{last_day} 23:59:59");
        let previous = self
            .month_with_posts(
                " FROM {prefix}posts WHERE post_date < ? AND post_type = ? \
                 AND post_status = 'publish' ORDER BY post_date DESC LIMIT 1",
                (&first, post_type),
            )
            .await;
        let next = self
            .month_with_posts(
                " FROM {prefix}posts WHERE post_date > ? AND post_type = ? \
                 AND post_status = 'publish' ORDER BY post_date ASC LIMIT 1",
                (&last, post_type),
            )
            .await;
        let days = self
            .days_with_posts(&format!("{first} 00:00:00"), &last, post_type)
            .await;
        previous.and_then(|previous| {
            next.and_then(|next| {
                days.map(|days| CalendarMonth {
                    previous,
                    next,
                    days,
                })
            })
        })
    }

    /// The `(year, month)` of the post `from` finds by `date` among those of
    /// a type, if any.
    async fn month_with_posts(
        &self,
        from: &'static str,
        (date, post_type): (&str, &str),
    ) -> Result<Option<(u64, u64)>, DbError> {
        let mut sql = Sql::new("SELECT ");
        Engine::integer(&mut sql, |sql| {
            Engine::date_part(sql, DatePart::Year, "post_date");
        });
        sql.push(" AS y, ");
        Engine::integer(&mut sql, |sql| {
            Engine::date_part(sql, DatePart::Month, "post_date");
        });
        sql.push(" AS m");
        sql.push(from);
        sql.bind(Bind::Text(date.into()));
        sql.bind(Bind::Text(post_type.into()));
        let row = self.optional(sql).await?;
        row.map(|row| {
            let mut c = Columns::new(&row);
            let month = (c.integer::<u64>("y"), c.integer::<u64>("m"));
            c.finish(month)
        })
        .transpose()
    }

    /// The days of published posts of `post_type` from `from` to `to`.
    async fn days_with_posts(
        &self,
        from: &str,
        to: &str,
        post_type: &str,
    ) -> Result<Vec<u64>, DbError> {
        let mut sql = Sql::new("SELECT DISTINCT ");
        Engine::integer(&mut sql, |sql| {
            Engine::date_part(sql, DatePart::Day, "post_date");
        });
        sql.push(
            " AS d FROM {prefix}posts \
             WHERE post_date >= ? AND post_type = ? AND post_status = 'publish' \
             AND post_date <= ?",
        );
        sql.bind(Bind::Text(from.into()));
        sql.bind(Bind::Text(post_type.into()));
        sql.bind(Bind::Text(to.into()));
        let rows = self.all(sql).await?;
        rows.iter()
            .map(|row| {
                let mut c = Columns::new(row);
                let day = c.integer::<u64>("d");
                c.finish(day)
            })
            .collect()
    }

    /// `get_lastpostmodified( 'GMT' )`: the latest modified or published
    /// time of a published post of a public type, the core ones and the
    /// `extra` ones extensions registered, `None` without one.
    pub async fn last_post_modified(&self, extra: &[&str]) -> Result<Option<String>, DbError> {
        let mut sql = Sql::new("SELECT ");
        Engine::date_text(
            &mut sql,
            "CASE WHEN MAX(post_modified_gmt) > MAX(post_date_gmt) \
             THEN MAX(post_modified_gmt) ELSE MAX(post_date_gmt) END",
        );
        sql.push(
            " AS latest FROM {prefix}posts WHERE post_status = 'publish' \
             AND post_type IN (",
        );
        let types = ["post", "page", "attachment"]
            .into_iter()
            .chain(extra.iter().copied());
        list(&mut sql, types.map(|t| Bind::Text(t.to_string())));
        self.latest(sql).await
    }

    /// The `latest` time `sql` selects, `None` for none.
    async fn latest(&self, sql: Sql) -> Result<Option<String>, DbError> {
        let row = self.one(sql).await?;
        let latest = row.cell("latest").ok().and_then(|(_, latest)| latest);
        Ok(latest.map(|latest| String::from_utf8_lossy(latest).into_owned()))
    }
}

/// The statement [`Db::adjacent_post`] runs: `get_adjacent_post()`'s of the
/// posts of `statuses`, not in any of the terms `excluded` names, selecting
/// the whole row.
fn adjacent_sql(
    post: &Post,
    previous: bool,
    terms: Option<(&str, &[u64])>,
    excluded: &[u64],
    statuses: &[StatusFilter],
) -> Sql {
    let mut sql = select_posts(" FROM {prefix}posts AS p");
    if terms.is_some() {
        sql.push(
            " INNER JOIN {prefix}term_relationships AS tr ON p.ID = tr.object_id \
             INNER JOIN {prefix}term_taxonomy AS tt ON tr.term_taxonomy_id = tt.term_taxonomy_id",
        );
    }
    sql.push(if previous {
        " WHERE (p.post_date < ? OR (p.post_date = ? AND p.ID < ?)) AND p.post_type = ?"
    } else {
        " WHERE (p.post_date > ? OR (p.post_date = ? AND p.ID > ?)) AND p.post_type = ?"
    });
    sql.bind(Bind::Text(post.date.clone()));
    sql.bind(Bind::Text(post.date.clone()));
    sql.bind(Bind::Int(post.id));
    sql.bind(Bind::Text(post.post_type.clone()));
    if let Some((taxonomy, ids)) = terms {
        sql.push(" AND tt.taxonomy = ? AND tt.term_id IN (");
        sql.bind(Bind::Text(taxonomy.to_string()));
        list(&mut sql, ids_or_none(ids));
    }
    if !excluded.is_empty() {
        sql.push(
            " AND p.ID NOT IN ( SELECT tr.object_id FROM {prefix}term_relationships tr \
             LEFT JOIN {prefix}term_taxonomy tt ON (tr.term_taxonomy_id = tt.term_taxonomy_id) \
             WHERE tt.term_id IN (",
        );
        list(&mut sql, excluded.iter().map(|id| Bind::Int(*id)));
        sql.push(" )");
    }
    sql.push(" AND ");
    status_criteria(&mut sql, statuses);
    sql.push(if previous {
        " ORDER BY p.post_date DESC, p.ID DESC LIMIT 1"
    } else {
        " ORDER BY p.post_date ASC, p.ID ASC LIMIT 1"
    });
    sql
}

/// Posts of one of `statuses`, each of its type and author when it names
/// them; published ones when there are none.
fn status_criteria(sql: &mut Sql, statuses: &[StatusFilter]) {
    if statuses.is_empty() {
        sql.push("post_status = 'publish'");
        return;
    }
    sql.push("(");
    for (i, filter) in statuses.iter().enumerate() {
        if i > 0 {
            sql.push(" OR ");
        }
        if let Some(post_type) = &filter.post_type {
            sql.push("post_type = ? AND ");
            sql.bind(Bind::Text(post_type.clone()));
        }
        if let Some(author) = filter.author {
            sql.push("post_author = ? AND ");
            sql.bind(Bind::Int(author));
        }
        sql.push("post_status = ?");
        sql.bind(Bind::Text(filter.status.clone()));
    }
    sql.push(")");
}

/// The sticky posts of `query` that `found` holds, in its order, the query
/// of those it misses but did not exclude, and the rest of `found`.
fn sticky(query: &PostQuery, found: Vec<Post>) -> (Vec<Post>, Option<PostQuery>, Vec<Post>) {
    let (posts, rest): (Vec<Post>, Vec<Post>) = found
        .into_iter()
        .partition(|post| query.sticky.contains(&post.id));
    let missing: Vec<u64> = query
        .sticky
        .iter()
        .copied()
        .filter(|id| !posts.iter().any(|post| post.id == *id) && !query.exclude.contains(id))
        .collect();
    let missing = (!missing.is_empty()).then(|| PostQuery {
        post_types: query.post_types.clone(),
        limit: u32::MAX,
        include: Some(missing),
        ..PostQuery::default()
    });
    (posts, missing, rest)
}

/// The statement [`Db::count_posts`] runs for `query`.
fn count_sql(query: &PostQuery, clauses: Option<&Clauses>) -> Sql {
    let mut sql = Sql::new("SELECT COUNT(*) AS found FROM {prefix}posts");
    joins(&mut sql, clauses);
    sql.push(" WHERE ");
    post_criteria(&mut sql, query);
    conditions(&mut sql, clauses);
    sql
}

/// The derived table of each join, `hs_j<n>`, its key `hs_k` on the
/// post's ID.
fn joins(sql: &mut Sql, clauses: Option<&Clauses>) {
    let joins = clauses.map_or(&[][..], Clauses::joins);
    for (at, (kind, derived)) in joins.iter().enumerate() {
        sql.push(match kind {
            JoinKind::Inner => " INNER JOIN (",
            JoinKind::Left => " LEFT JOIN (",
        });
        sql.checked(derived);
        sql.push(") AS hs_j");
        sql.number(at);
        sql.push(" ON hs_j");
        sql.number(at);
        sql.push(".hs_k = {prefix}posts.ID");
    }
}

/// A column the clauses name.
fn reference(sql: &mut Sql, column: Ref) {
    match column {
        Ref::Post(name) => {
            sql.push("{prefix}posts.");
            sql.push(name);
        }
        Ref::Joined(at, n) => {
            sql.push("hs_j");
            sql.number(at);
            sql.push(".hs_c");
            sql.number(n);
        }
    }
}

/// The clauses' conditions, each joined by `AND`.
fn conditions(sql: &mut Sql, clauses: Option<&Clauses>) {
    for (column, compare, operand) in clauses.map_or(&[][..], Clauses::conditions) {
        sql.push(" AND ");
        reference(sql, *column);
        compared(sql, *compare, operand);
    }
    for (children, derived) in clauses.map_or(&[][..], Clauses::children) {
        sql.push(" AND {prefix}posts.ID IN (SELECT CASE WHEN hs_p.post_type = ? THEN hs_p.post_parent ELSE hs_p.ID END FROM (");
        sql.bind(Bind::Text(children.child_type().to_owned()));
        sql.checked(derived);
        sql.push(") AS hs_m INNER JOIN {prefix}posts hs_p ON hs_p.ID = hs_m.hs_k WHERE (hs_p.post_type != ? OR hs_p.post_status = 'publish')");
        sql.bind(Bind::Text(children.child_type().to_owned()));
        for (column, compare, operand) in children.conditions() {
            sql.push(" AND hs_m.hs_c");
            sql.number(*column);
            compared(sql, *compare, operand);
        }
        sql.push(")");
    }
}

/// `{compare} {operand}` after a column.
fn compared(sql: &mut Sql, compare: Compare, operand: &Operand) {
    sql.push(match compare {
        Compare::Equal => " = ?",
        Compare::NotEqual => " != ?",
        Compare::Less => " < ?",
        Compare::LessOrEqual => " <= ?",
        Compare::Greater => " > ?",
        Compare::GreaterOrEqual => " >= ?",
        Compare::In => " IN (",
        Compare::NotIn => " NOT IN (",
        Compare::Like => " LIKE ?",
        Compare::NotLike => " NOT LIKE ?",
        Compare::IsNull => " IS NULL",
        Compare::IsNotNull => " IS NOT NULL",
    });
    match operand {
        Operand::Nothing => {}
        Operand::One(value) => sql.bind(scalar(value)),
        Operand::List(items) => list(sql, items.iter().map(scalar)),
    }
}

/// `AND` each condition of `limits`. One on the post holds for a comment whose
/// post meets it; one that leaves posts out keeps a comment of no post.
fn comment_limits(sql: &mut Sql, limits: &CommentLimits) {
    if limits.is_nothing() {
        sql.push(" AND 1 = 0");
    }
    for (column, compare, operand) in limits.conditions() {
        match column {
            CommentColumn::Comment(name) => {
                sql.push(" AND {prefix}comments.");
                sql.push(name);
                compared(sql, *compare, operand);
            }
            CommentColumn::Post(name) => {
                let left_out = match compare {
                    Compare::NotEqual => Some(Compare::Equal),
                    Compare::NotIn => Some(Compare::In),
                    Compare::NotLike => Some(Compare::Like),
                    _ => None,
                };
                sql.push(match left_out {
                    Some(_) => " AND NOT EXISTS (",
                    None => " AND EXISTS (",
                });
                sql.push("SELECT 1 FROM {prefix}posts hs_p WHERE hs_p.ID = {prefix}comments.comment_post_ID AND hs_p.");
                sql.push(name);
                compared(sql, left_out.unwrap_or(*compare), operand);
                sql.push(")");
            }
        }
    }
}

/// A condition's value as a parameter.
fn scalar(value: &Scalar) -> Bind {
    match value {
        Scalar::Int(n) => Bind::Signed(*n),
        Scalar::Float(f) => Bind::Float(f.to_bits()),
        Scalar::Text(text) => Bind::Text(text.clone()),
    }
}

/// The rest of a `SELECT` of a post's meta rows `mq` of a key.
const POST_META: &str =
    " FROM {prefix}postmeta mq WHERE mq.post_id = {prefix}posts.ID AND mq.meta_key = ?";

/// A meta query's clause: a meta row of the object `from` selects those of,
/// as the rows its joins take each clause from.
fn meta_test(sql: &mut Sql, from: &'static str, clause: &MetaClause) {
    sql.push(match clause.test {
        MetaTest::Missing => "NOT EXISTS (SELECT 1",
        _ => "EXISTS (SELECT 1",
    });
    meta_rows(sql, from, clause);
    sql.push(")");
}

/// `from`, of the meta rows `mq` that `clause` takes: those of its key byte
/// for byte, where the collation `from` finds them by takes more.
fn meta_rows(sql: &mut Sql, from: &'static str, clause: &MetaClause) {
    bound(sql, from, clause.key.clone());
    let exact = " AND CAST(CONVERT(mq.meta_key USING utf8mb4) AS BINARY) = CAST(? AS BINARY)";
    bound(sql, exact, clause.key.clone());
    match &clause.test {
        MetaTest::Exists | MetaTest::Missing => {}
        MetaTest::Is(MetaCompare::Regexp, value) => {
            sql.push(" AND ");
            Engine::matching(sql, "mq.meta_value", value.clone());
        }
        MetaTest::Is(MetaCompare::NotRegexp, value) => {
            sql.push(" AND ");
            Engine::not_matching(sql, "mq.meta_value", value.clone());
        }
        MetaTest::Is(compare, value) => {
            sql.push(" AND ");
            cast(sql, clause.cast, |sql| sql.push("mq.meta_value"));
            let value = match compare {
                MetaCompare::Like | MetaCompare::NotLike => like(value),
                _ => value.clone(),
            };
            bound(sql, comparison(*compare), value);
        }
        MetaTest::In(within, values) => {
            sql.push(" AND ");
            cast(sql, clause.cast, |sql| sql.push("mq.meta_value"));
            sql.push(if *within { " IN (" } else { " NOT IN (" });
            list(sql, values.iter().map(|value| Bind::Text(value.clone())));
        }
        MetaTest::Between(within, [low, high]) => {
            sql.push(" AND ");
            cast(sql, clause.cast, |sql| sql.push("mq.meta_value"));
            let between = if *within {
                " BETWEEN ?"
            } else {
                " NOT BETWEEN ?"
            };
            bound(sql, between, low.clone());
            bound(sql, " AND ?", high.clone());
        }
    }
}

/// `$meta_compare` and its value, but for the regular expressions.
fn comparison(compare: MetaCompare) -> &'static str {
    match compare {
        MetaCompare::NotEqual => " != ?",
        MetaCompare::More => " > ?",
        MetaCompare::AtLeast => " >= ?",
        MetaCompare::Less => " < ?",
        MetaCompare::AtMost => " <= ?",
        MetaCompare::Like => " LIKE ?",
        MetaCompare::NotLike => " NOT LIKE ?",
        _ => " = ?",
    }
}

/// `CAST( $value AS $type )` of what `value` writes, which `CHAR` leaves as
/// it is.
fn cast(sql: &mut Sql, to: MetaCast, value: impl FnOnce(&mut Sql)) {
    let kind = match to {
        MetaCast::Char => return value(sql),
        MetaCast::Signed => " AS SIGNED)",
        MetaCast::Unsigned => " AS UNSIGNED)",
        MetaCast::Date => " AS DATE)",
        MetaCast::DateTime => " AS DATETIME)",
        MetaCast::Time => " AS TIME)",
        MetaCast::Decimal(..) => " AS DECIMAL(",
    };
    sql.push("CAST(");
    value(sql);
    sql.push(kind);
    if let MetaCast::Decimal(digits, decimals) = to {
        sql.number(digits.into());
        sql.push(",");
        sql.number(decimals.into());
        sql.push("))");
    }
}

/// The value `clause` takes from the post, the first of its rows as PHP's
/// `GROUP BY` leaves one, as `CAST` or `+0` make it.
fn meta_order(sql: &mut Sql, clause: &MetaClause, number: bool) {
    let value = |sql: &mut Sql| {
        sql.push("(SELECT mq.meta_value");
        meta_rows(sql, POST_META, clause);
        sql.push(" ORDER BY mq.meta_id LIMIT 1)");
    };
    if number {
        value(sql);
        sql.push("+0");
    } else {
        cast(sql, clause.cast, value);
    }
}

/// `fragment`, its parameter `value`.
fn bound(sql: &mut Sql, fragment: &'static str, value: String) {
    sql.push(fragment);
    sql.bind(Bind::Text(value));
}

/// The most matches [`Db::main_posts_found`] reads in one scan of the posts
/// table for a search; past this, the page and the count run as two statements
/// so a request's memory stays bounded.
const SEARCH_MAX: usize = 10_000;

/// The statement [`Db::posts`] runs for `query`.
fn posts_sql(query: &PostQuery, clauses: Option<&Clauses>) -> Sql {
    let mut sql = select_posts(" FROM {prefix}posts");
    post_query_body(&mut sql, query, clauses);
    sql.push(" LIMIT ? OFFSET ?");
    sql.bind(Bind::Int(query.limit.into()));
    sql.bind(Bind::Int(query.offset.into()));
    sql
}

/// The IDs of the posts matching `query`, in [`posts_sql`]'s order, up to
/// `max + 1` rows so the caller knows whether more than `max` matched.
fn search_ids_sql(query: &PostQuery, clauses: Option<&Clauses>, max: usize) -> Sql {
    let mut sql = Sql::new("SELECT ID FROM {prefix}posts");
    post_query_body(&mut sql, query, clauses);
    sql.push(" LIMIT ?");
    sql.bind(Bind::Int((max as u64).saturating_add(1)));
    sql
}

/// The joins, `WHERE` and `ORDER BY` shared by [`posts_sql`] and
/// [`search_ids_sql`], so both match the same rows in the same order.
fn post_query_body(sql: &mut Sql, query: &PostQuery, clauses: Option<&Clauses>) {
    joins(sql, clauses);
    sql.push(" WHERE ");
    post_criteria(sql, query);
    conditions(sql, clauses);
    sql.push(" ORDER BY ");
    match clauses.and_then(Clauses::order) {
        Some(order) => {
            for (i, &(column, ascending)) in order.iter().enumerate() {
                if i > 0 {
                    sql.push(", ");
                }
                reference(sql, column);
                sql.push(if ascending { " ASC" } else { " DESC" });
            }
        }
        None => core_order(sql, query),
    }
}

/// `WP_Query`'s `ORDER BY` of `query`.
fn core_order(sql: &mut Sql, query: &PostQuery) {
    let ranked = ranked(query);
    let meta = query.meta.as_ref().map_or(Vec::new(), Group::first_order);
    // `parse_orderby()` leaves out the order of an empty list.
    let kept = |column: OrderBy| match column {
        OrderBy::Relevance => ranked,
        OrderBy::Included => query.include.as_ref().is_some_and(|ids| !ids.is_empty()),
        OrderBy::Parents => !query.parents.is_empty(),
        OrderBy::Names => !query.names.is_empty(),
        OrderBy::Meta(at) | OrderBy::MetaNumber(at) => at < meta.len(),
        _ => true,
    };
    let order: Vec<(OrderBy, bool)> = query
        .order
        .iter()
        .copied()
        .filter(|(column, _)| kept(*column))
        .collect();
    if order.is_empty() {
        // With no key left, the date in the order the first was asked.
        let ascending = query.order.first().is_some_and(|(_, ascending)| *ascending);
        sql.push(if ascending {
            "post_date ASC"
        } else {
            "post_date DESC"
        });
    }
    for (i, &(column, ascending)) in order.iter().enumerate() {
        if i > 0 {
            sql.push(", ");
        }
        match column {
            OrderBy::Relevance => {
                relevance(sql, query);
                continue;
            }
            OrderBy::Seeded(seed) => Engine::seeded_random(sql, seed),
            OrderBy::Included => Engine::list_order(
                sql,
                "ID",
                people::ints(query.include.as_deref().unwrap_or_default()),
            ),
            OrderBy::Parents => {
                Engine::list_order(sql, "post_parent", people::ints(&query.parents));
            }
            OrderBy::Names => Engine::list_order(
                sql,
                "post_name",
                query.names.iter().map(|name| Bind::Text(name.clone())),
            ),
            OrderBy::Meta(at) | OrderBy::MetaNumber(at) => {
                let number = matches!(column, OrderBy::MetaNumber(_));
                // `kept` left out a clause that is not there.
                let clause = meta.get(at).into_iter();
                clause.for_each(|clause| meta_order(sql, clause, number));
            }
            column => match order_column(column) {
                Some(column) => sql.push(column),
                None => Engine::random(sql),
            },
        }
        sql.push(if ascending { " ASC" } else { " DESC" });
    }
}

/// The terms of `query`'s search not left out.
fn titled(query: &PostQuery) -> Vec<&String> {
    query
        .search
        .iter()
        .filter(|term| !term.starts_with('-'))
        .collect()
}

/// The phrase match of `parse_search_order()`: none when a word of the
/// search, split on ASCII whitespace as PCRE's `\s`, is left out.
fn phrase(query: &PostQuery) -> Option<String> {
    let left_out = query
        .sentence
        .split([' ', '\t', '\n', '\x0B', '\x0C', '\r'])
        .any(|word| word.starts_with('-'));
    (!left_out).then(|| like(&query.sentence))
}

/// `parse_search_order()` gives an order: a term in the title, and a
/// phrase or fewer than seven terms to rank by.
fn ranked(query: &PostQuery) -> bool {
    let titled = titled(query).len();
    titled > 0 && (titled < 7 || phrase(query).is_some())
}

/// `WP_Query::parse_search_order()`: the first term in the title for one
/// word; with more, the CASE of the phrase and terms in each field.
fn relevance(sql: &mut Sql, query: &PostQuery) {
    let titled = titled(query);
    let title = |term: &String, sql: &mut Sql| {
        sql.push("post_title LIKE ?");
        sql.bind(Bind::Text(like(term)));
    };
    if query.search_count < 2 {
        for term in titled.iter().take(1) {
            title(term, sql);
        }
        sql.push(" DESC");
        return;
    }
    let phrase = phrase(query);
    sql.push("(CASE ");
    if let Some(phrase) = &phrase {
        sql.push("WHEN post_title LIKE ? THEN 1 ");
        sql.bind(Bind::Text(phrase.clone()));
    }
    // WordPress leaves out THEN 3 for one term, which repeats THEN 2.
    if titled.len() < 7 {
        for (joiner, then) in [(" AND ", " THEN 2 "), (" OR ", " THEN 3 ")] {
            sql.push("WHEN ");
            for (i, term) in titled.iter().enumerate() {
                if i > 0 {
                    sql.push(joiner);
                }
                title(term, sql);
            }
            sql.push(then);
        }
    }
    if let Some(phrase) = phrase {
        for when in [
            "WHEN post_excerpt LIKE ? THEN 4 ",
            "WHEN post_content LIKE ? THEN 5 ",
        ] {
            sql.push(when);
            sql.bind(Bind::Text(phrase.clone()));
        }
    }
    sql.push("ELSE 6 END)");
}

/// The `WHERE` criteria of [`posts_sql`]: posts of the query's statuses and
/// types (any, if none), authors in or out, parents, terms, formats, inclusions,
/// search and date.
fn post_criteria(sql: &mut Sql, query: &PostQuery) {
    match &query.statuses_out {
        Some(out) if out.is_empty() => sql.push("post_status IS NOT NULL"),
        Some(out) => {
            sql.push("post_status NOT IN (");
            list(sql, out.iter().map(|status| Bind::Text(status.clone())));
        }
        None => status_criteria(sql, &query.statuses),
    }
    if !query.post_types.is_empty() {
        sql.push(" AND post_type IN (");
        list(sql, query.post_types.iter().map(|t| Bind::Text(t.clone())));
    }
    for (i, pattern) in query.mime_types.iter().enumerate() {
        sql.push(if i == 0 { " AND (" } else { " OR " });
        sql.push(if pattern.contains('%') {
            "post_mime_type LIKE ?"
        } else {
            "post_mime_type = ?"
        });
        sql.bind(Bind::Text(pattern.clone()));
    }
    if !query.mime_types.is_empty() {
        sql.push(")");
    }
    if !query.authors.is_empty() {
        sql.push(" AND post_author IN (");
        list(sql, query.authors.iter().map(|&id| Bind::Int(id)));
    }
    if !query.excluded_authors.is_empty() {
        sql.push(" AND post_author NOT IN (");
        list(sql, query.excluded_authors.iter().map(|&id| Bind::Int(id)));
    }
    if !query.parents.is_empty() {
        sql.push(" AND post_parent IN (");
        list(sql, query.parents.iter().map(|&id| Bind::Int(id)));
    }
    if !query.excluded_parents.is_empty() {
        sql.push(" AND post_parent NOT IN (");
        list(sql, query.excluded_parents.iter().map(|&id| Bind::Int(id)));
    }
    if !query.names.is_empty() {
        sql.push(" AND post_name IN (");
        list(sql, query.names.iter().map(|name| Bind::Text(name.clone())));
    }
    if let Some(order) = query.menu_order {
        sql.push(" AND menu_order = ?");
        sql.bind(Bind::Signed(order));
    }
    if let Some(title) = &query.title {
        sql.push(" AND post_title = ?");
        sql.bind(Bind::Text(title.clone()));
    }
    match query.has_password {
        Some(true) => sql.push(" AND post_password != ''"),
        Some(false) => sql.push(" AND post_password = ''"),
        None => {}
    }
    if let Some(meta) = &query.meta {
        sql.push(" AND ");
        grouped(sql, meta, &|sql, clause| meta_test(sql, POST_META, clause));
    }
    for filter in &query.terms {
        sql.push(if filter.exclude {
            " AND ID NOT IN ("
        } else {
            " AND ID IN ("
        });
        sql.push(
            "SELECT tr.object_id FROM {prefix}term_relationships tr \
             JOIN {prefix}term_taxonomy tt ON tt.term_taxonomy_id = tr.term_taxonomy_id \
             WHERE tt.taxonomy = ? AND tt.term_id IN (",
        );
        sql.bind(Bind::Text(filter.taxonomy.clone()));
        list(sql, ids_or_none(&filter.terms));
        sql.push(")");
    }
    for (ids, exclude) in &query.term_taxonomy_ids {
        sql.push(if *exclude {
            " AND ID NOT IN ("
        } else {
            " AND ID IN ("
        });
        sql.push(
            "SELECT tr.object_id FROM {prefix}term_relationships tr \
             WHERE tr.term_taxonomy_id IN (",
        );
        list(sql, ids_or_none(ids));
        sql.push(")");
    }
    if let Some(formats) = &query.formats {
        sql.push(" AND (");
        if formats.standard {
            sql.push(
                "NOT EXISTS (SELECT 1 FROM {prefix}term_relationships tr \
                 JOIN {prefix}term_taxonomy tt ON tt.term_taxonomy_id = tr.term_taxonomy_id \
                 WHERE tt.taxonomy = 'post_format' AND tr.object_id = {prefix}posts.ID)",
            );
        }
        if !formats.slugs.is_empty() {
            sql.push(if formats.standard {
                " OR ID IN ("
            } else {
                "ID IN ("
            });
            sql.push(
                "SELECT tr.object_id FROM {prefix}term_relationships tr \
                 JOIN {prefix}term_taxonomy tt ON tt.term_taxonomy_id = tr.term_taxonomy_id \
                 JOIN {prefix}terms t ON t.term_id = tt.term_id \
                 WHERE tt.taxonomy = 'post_format' AND t.slug IN (",
            );
            list(
                sql,
                formats.slugs.iter().map(|slug| Bind::Text(slug.clone())),
            );
            sql.push(")");
        }
        sql.push(")");
    }
    if let Some(include) = &query.include {
        sql.push(" AND ID IN (");
        list(sql, ids_or_none(include));
    }
    for id in &query.exclude {
        sql.push(" AND ID <> ?");
        sql.bind(Bind::Int(*id));
    }
    let columns: Vec<&str> = if query.search_columns.is_empty() {
        vec!["post_title", "post_excerpt", "post_content"]
    } else {
        query.search_columns.iter().map(String::as_str).collect()
    };
    // A term after `-` excludes the posts with it in any column.
    for term in &query.search {
        let (term, like_op, joiner, filename) = match term.strip_prefix('-') {
            Some(rest) => (
                rest,
                " NOT LIKE ?",
                " AND ",
                " AND EXISTS (SELECT 1 FROM {prefix}postmeta sq1 WHERE sq1.post_id = {prefix}posts.ID \
                 AND sq1.meta_key = '_wp_attached_file' AND sq1.meta_value NOT LIKE ?)",
            ),
            None => (
                term.as_str(),
                " LIKE ?",
                " OR ",
                " OR EXISTS (SELECT 1 FROM {prefix}postmeta sq1 WHERE sq1.post_id = {prefix}posts.ID \
                 AND sq1.meta_key = '_wp_attached_file' AND sq1.meta_value LIKE ?)",
            ),
        };
        sql.push(" AND (");
        for (i, column) in columns.iter().enumerate() {
            if i > 0 {
                sql.push(joiner);
            }
            // Columns are ported names only, never the request's text.
            sql.push(column_name(column));
            sql.push(like_op);
        }
        // `WP_Query` joins the meta as `sq1` and matches its value alike.
        if query.filenames {
            sql.push(filename);
        }
        sql.push(")");
        let pattern = if query.exact {
            esc_like(term)
        } else {
            like(term)
        };
        for _ in 0..columns.len() + usize::from(query.filenames) {
            sql.bind(Bind::Text(pattern.clone()));
        }
    }
    if let Some(tax) = &query.tax {
        sql.push(" AND ");
        grouped(sql, tax, &term_test);
    }
    if let Some(dates) = &query.dates {
        sql.push(" AND ");
        grouped(sql, dates, &date_test);
    }
    // A visitor's search leaves out protected posts.
    if !query.search.is_empty() && !query.logged_in {
        sql.push(" AND post_password = ''");
    }
    // A user's search leaves out the protected posts they may not edit:
    // others' posts of a type whose others' posts they may not edit.
    if let Some(protected) = query
        .protected
        .as_ref()
        .filter(|_| !query.search.is_empty())
    {
        sql.push(" AND (post_password = '' OR post_author = ? OR post_type IN (''");
        sql.bind(Bind::Int(protected.author));
        for kind in &protected.types {
            sql.push(", ?");
            sql.bind(Bind::Text(kind.clone()));
        }
        sql.push("))");
    }
    date_parts(sql, (query.year, query.month, query.day), "post_date");
    for condition in &query.time {
        sql.push(" AND ");
        let value = match condition {
            TimeCondition::Hour(n) => {
                Engine::date_part(sql, DatePart::Hour, "post_date");
                *n
            }
            TimeCondition::Minute(n) => {
                Engine::date_part(sql, DatePart::Minute, "post_date");
                *n
            }
            TimeCondition::Second(n) => {
                Engine::date_part(sql, DatePart::Second, "post_date");
                *n
            }
            TimeCondition::Formatted { format, time } => {
                let numbers = (format.clone(), time.clone());
                Engine::formatted_time(sql, "post_date", " = ", numbers);
                continue;
            }
            TimeCondition::Week {
                week,
                start_of_week,
            } => {
                Engine::week(sql, "post_date", *start_of_week);
                *week
            }
        };
        sql.push(" = ?");
        sql.bind(Bind::Int(value));
    }
}

/// The clauses of `group` in brackets, each first order one by `write`.
fn grouped<T>(sql: &mut Sql, group: &Group<T>, write: &dyn Fn(&mut Sql, &T)) {
    sql.push("(");
    for (i, clause) in group.clauses.iter().enumerate() {
        if i > 0 {
            sql.push(if group.any { " OR " } else { " AND " });
        }
        match clause {
            Clause::One(test) => write(sql, test),
            Clause::Group(group) => grouped(sql, group, write),
        }
    }
    sql.push(")");
}

/// A `tax_query` clause.
fn term_test(sql: &mut Sql, test: &TermTest) {
    const OF_TERMS: &str = "SELECT tr.object_id FROM {prefix}term_relationships tr \
         WHERE tr.term_taxonomy_id IN (";
    match test {
        TermTest::In(terms) => {
            sql.push("ID IN (");
            sql.push(OF_TERMS);
            list(sql, ids_or_none(terms));
            sql.push(")");
        }
        TermTest::NotIn(terms) => {
            sql.push("ID NOT IN (");
            sql.push(OF_TERMS);
            list(sql, terms.iter().copied().map(Bind::Int));
            sql.push(")");
        }
        TermTest::All(terms) => {
            sql.push(
                "(SELECT COUNT(1) FROM {prefix}term_relationships tr \
                 WHERE tr.object_id = {prefix}posts.ID AND tr.term_taxonomy_id IN (",
            );
            list(sql, terms.iter().copied().map(Bind::Int));
            sql.push(") = ?");
            sql.bind(Bind::Int(terms.len() as u64));
        }
        TermTest::Exists(taxonomy, exists) => {
            sql.push(if *exists { "EXISTS (" } else { "NOT EXISTS (" });
            sql.push(
                "SELECT 1 FROM {prefix}term_relationships tr \
                 JOIN {prefix}term_taxonomy tt ON tt.term_taxonomy_id = tr.term_taxonomy_id \
                 WHERE tt.taxonomy = ? AND tr.object_id = {prefix}posts.ID)",
            );
            sql.bind(Bind::Text(taxonomy.clone()));
        }
    }
}

/// The operator `compare` is written as.
fn operator(compare: Comparison) -> &'static str {
    match compare {
        Comparison::Equal => " = ",
        Comparison::NotEqual => " != ",
        Comparison::More => " > ",
        Comparison::AtLeast => " >= ",
        Comparison::Less => " < ",
        Comparison::AtMost => " <= ",
    }
}

/// A `date_query` condition.
fn date_test(sql: &mut Sql, test: &DateTest) {
    let column = match test.column {
        DateColumn::Date => "post_date",
        DateColumn::DateGmt => "post_date_gmt",
        DateColumn::Modified => "post_modified",
        DateColumn::ModifiedGmt => "post_modified_gmt",
    };
    let (unit, compare) = match &test.check {
        DateCheck::Moment(compare, date) => {
            sql.push(column);
            sql.push(operator(*compare));
            sql.push("?");
            return sql.bind(Bind::Text(date.clone()));
        }
        DateCheck::Formatted {
            format,
            compare,
            time,
        } => {
            let numbers = (format.clone(), time.clone());
            return Engine::formatted_time(sql, column, operator(*compare), numbers);
        }
        DateCheck::Part(unit, compare) => (unit, compare),
    };
    let part = match unit {
        DateUnit::Year => DatePart::Year,
        DateUnit::Month => DatePart::Month,
        DateUnit::Week(start) => DatePart::Week(*start),
        DateUnit::DayOfYear => DatePart::DayOfYear,
        DateUnit::Day => DatePart::Day,
        DateUnit::DayOfWeek => DatePart::DayOfWeek,
        DateUnit::DayOfWeekIso => DatePart::Weekday,
        DateUnit::Hour => DatePart::Hour,
        DateUnit::Minute => DatePart::Minute,
        DateUnit::Second => DatePart::Second,
    };
    Engine::date_part(sql, part, column);
    match compare {
        DateCompare::One(compare, number) => {
            sql.push(operator(*compare));
            sql.push("?");
            sql.bind(Bind::Int(*number));
        }
        DateCompare::In(numbers, inside) => {
            sql.push(if *inside { " IN (" } else { " NOT IN (" });
            list(sql, numbers.iter().copied().map(Bind::Int));
        }
        DateCompare::Between(least, most, inside) => {
            sql.push(match inside {
                true => " BETWEEN ? AND ?",
                false => " NOT BETWEEN ? AND ?",
            });
            sql.bind(Bind::Int(*least));
            sql.bind(Bind::Int(*most));
        }
    }
}

/// The year, month and day a query is narrowed to.
pub type Dated = (Option<u64>, Option<u64>, Option<u64>);

/// ` AND` each of `parts` given equals its value in the date `column`.
fn date_parts(sql: &mut Sql, (year, month, day): Dated, column: &'static str) {
    for (part, value) in [
        (DatePart::Year, year),
        (DatePart::Month, month),
        (DatePart::Day, day),
    ] {
        if let Some(value) = value {
            sql.push(" AND ");
            Engine::date_part(sql, part, column);
            sql.push(" = ?");
            sql.bind(Bind::Int(value));
        }
    }
}

/// A searchable column's name: the content's unless the title or excerpt.
fn column_name(column: &str) -> &'static str {
    match column {
        "post_title" => "post_title",
        "post_excerpt" => "post_excerpt",
        _ => "post_content",
    }
}

/// `ids` led by 0, which no row has, so an empty list matches nothing, as
/// WordPress's `array( 0 )`.
fn ids_or_none(ids: &[u64]) -> impl Iterator<Item = Bind> + '_ {
    std::iter::once(0).chain(ids.iter().copied()).map(Bind::Int)
}

/// The statement of [`Db::autoload_options`].
fn autoloaded() -> Sql {
    // WordPress 6.6 and later write on/auto/auto-on; older rows say yes.
    let mut sql = Sql::new(
        "SELECT option_name, option_value FROM {prefix}options \
         WHERE autoload IN ('yes', 'on', 'auto-on', 'auto') OR option_name IN (''",
    );
    for name in READ_WHEN_OFF {
        sql.push(", ?");
        sql.bind(Bind::Text((*name).to_string()));
    }
    sql.push(")");
    for prefix in READ_WHEN_OFF_PREFIXES {
        sql.push(" OR option_name LIKE ?");
        // `_` is a wildcard of LIKE.
        sql.bind(Bind::Text(format!("{}%", prefix.replace('_', "\\_"))));
    }
    sql.push(" ORDER BY option_id");
    sql
}

/// The options of [`autoloaded`]'s rows, by name.
fn options(records: &[Record]) -> Result<cache::Options, DbError> {
    let options = records.iter().map(|row| {
        let mut c = Columns::new(row);
        let option = (c.text("option_name"), c.bytes("option_value"));
        c.finish(option)
    });
    options.collect()
}

/// The `meta_value` of each of `rows` whose `meta_key` is `key` exactly.
fn exact_meta(rows: &[Record], key: &str) -> Result<Vec<Option<Vec<u8>>>, DbError> {
    let mut values = Vec::new();
    for row in rows {
        let mut c = Columns::new(row);
        let own = c.nullable("meta_key").as_deref() == Some(key.as_bytes());
        let value = c.nullable("meta_value");
        let value = c.finish(value)?;
        if own {
            values.push(value);
        }
    }
    Ok(values)
}

/// `values` bound as a comma separated list, closing the parenthesis.
fn list(sql: &mut Sql, values: impl Iterator<Item = Bind>) {
    for (i, value) in values.enumerate() {
        sql.push(if i == 0 { "?" } else { ", ?" });
        sql.bind(value);
    }
    sql.push(")");
}

/// The column a term order sorts by; none for the order of `include`.
fn term_order_column(order: TermOrder) -> Option<&'static str> {
    Some(match order {
        TermOrder::TermId => "t.term_id",
        TermOrder::Name => "t.name",
        TermOrder::Slug => "t.slug",
        TermOrder::TermGroup => "t.term_group",
        TermOrder::Count => "tt.count",
        TermOrder::Parent => "tt.parent",
        TermOrder::Taxonomy => "tt.taxonomy",
        TermOrder::TermTaxonomyId => "tt.term_taxonomy_id",
        TermOrder::Description => "tt.description",
        TermOrder::Include | TermOrder::Slugs => return None,
    })
}

/// The column of an order without binds; none for a random order.
fn order_column(column: OrderBy) -> Option<&'static str> {
    Some(match column {
        OrderBy::Date => "post_date",
        OrderBy::Title => "post_title",
        OrderBy::Modified => "post_modified",
        OrderBy::Name => "post_name",
        OrderBy::Author => "post_author",
        OrderBy::Parent => "post_parent",
        OrderBy::Type => "post_type",
        OrderBy::Id => "ID",
        OrderBy::MenuOrder => "menu_order",
        OrderBy::CommentCount => "comment_count",
        _ => return None,
    })
}

/// `WP_Term_Query::get_search_sql()`: a name or slug containing `search`.
fn search_terms(sql: &mut Sql, search: &str) {
    sql.push(" AND ((t.name LIKE ?) OR (t.slug LIKE ?))");
    sql.bind(Bind::Text(like(search)));
    sql.bind(Bind::Text(like(search)));
}

/// The `ORDER BY` of a `WP_Term_Query`, none for `orderby=none`.
fn order_terms(sql: &mut Sql, query: &TermQuery) {
    let Some((order, descending)) = query.order else {
        return;
    };
    sql.push(" ORDER BY ");
    // `parse_orderby()` takes the order of an empty list as the name.
    let order = match order {
        TermOrder::Include if query.include.is_empty() => TermOrder::Name,
        TermOrder::Slugs if query.slugs.is_empty() => TermOrder::Name,
        order => order,
    };
    match (term_order_column(order), order) {
        (Some(column), _) => sql.push(column),
        (None, TermOrder::Slugs) => Engine::list_order(
            sql,
            "t.slug",
            query
                .slugs
                .iter()
                .map(|slug| Bind::Text(String::from_utf8_lossy(slug).into_owned())),
        ),
        (None, _) => Engine::list_order(
            sql,
            "t.term_id",
            query.include.iter().copied().map(Bind::Int),
        ),
    }
    sql.push(if descending { " DESC" } else { " ASC" });
}

/// The `FROM` and `WHERE` of a `WP_Term_Query` after `select`.
/// The taxonomies of `query`, closing the parenthesis.
fn taxonomies(sql: &mut Sql, query: &TermQuery) {
    let names = std::iter::once(&query.taxonomy).chain(&query.taxonomies);
    list(sql, names.map(|name| Bind::Text(name.clone())));
}

fn term_where(mut sql: Sql, query: &TermQuery) -> Sql {
    sql.push(
        " FROM {prefix}terms AS t \
         INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id",
    );
    if !query.objects.is_empty() {
        sql.push(
            " INNER JOIN {prefix}term_relationships AS tr \
             ON tr.term_taxonomy_id = tt.term_taxonomy_id",
        );
    }
    sql.push(" WHERE tt.taxonomy IN (");
    taxonomies(&mut sql, query);
    if !query.include.is_empty() {
        sql.push(" AND t.term_id IN (");
        list(&mut sql, query.include.iter().copied().map(Bind::Int));
    }
    if !query.exclude.is_empty() {
        sql.push(" AND t.term_id NOT IN (");
        list(&mut sql, query.exclude.iter().copied().map(Bind::Int));
    }
    if !query.slugs.is_empty() {
        sql.push(" AND t.slug IN (");
        let slugs = query.slugs.iter();
        list(
            &mut sql,
            slugs.map(|slug| Bind::Text(String::from_utf8_lossy(slug).into_owned())),
        );
    }
    if !query.names.is_empty() {
        sql.push(" AND t.name IN (");
        let names = query.names.iter();
        list(
            &mut sql,
            names.map(|name| Bind::Text(String::from_utf8_lossy(name).into_owned())),
        );
    }
    if !query.taxonomy_ids.is_empty() {
        sql.push(" AND tt.term_taxonomy_id IN (");
        list(&mut sql, query.taxonomy_ids.iter().copied().map(Bind::Int));
    }
    if let Some(parent) = query.parent {
        sql.push(" AND tt.parent = ?");
        sql.bind(Bind::Int(parent));
    }
    if query.nonempty {
        sql.push(" AND tt.count > 0");
    }
    if let Some(search) = &query.search {
        search_terms(&mut sql, search);
    }
    if let Some(name) = &query.name_like {
        sql.push(" AND t.name LIKE ?");
        sql.bind(Bind::Text(like(name)));
    }
    if !query.objects.is_empty() {
        sql.push(" AND tr.object_id IN (");
        list(&mut sql, query.objects.iter().copied().map(Bind::Int));
    }
    sql
}

/// The statement of [`Db::term_ids`].
fn term_ids_sql(query: &TermQuery) -> Sql {
    let mut sql = term_where(Sql::new("SELECT t.term_id, tt.term_taxonomy_id"), query);
    if let Some(limit) = query.limit {
        sql.push(" LIMIT ?");
        sql.bind(Bind::Int(limit));
    }
    sql
}

/// A row of [`term_ids_sql`].
fn term_id_pair(row: &Record) -> Result<(u64, u64), DbError> {
    let pair = integer(row, 0).and_then(|term| integer(row, 1).map(|id| (term, id)));
    pair.map_err(db_error)
}

/// A `LIKE` pattern matching `text` anywhere.
fn like(text: &str) -> String {
    format!("%{}%", esc_like(text))
}

/// `$wpdb->esc_like()`: `text` with `%`, `_` and backslashes escaped.
fn esc_like(text: &str) -> String {
    let mut pattern = String::new();
    for c in text.chars() {
        if matches!(c, '%' | '_' | '\\') {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    pattern
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Bind {
    Text(String),
    Int(u64),
    Maybe(Option<u64>),
    Signed(i64),
    /// A float's bits, so the cache keys statements by it.
    Float(u64),
    Bytes(Vec<u8>),
}

impl From<u64> for Bind {
    fn from(n: u64) -> Bind {
        Bind::Int(n)
    }
}

impl From<&[u8]> for Bind {
    fn from(bytes: &[u8]) -> Bind {
        Bind::Bytes(bytes.to_vec())
    }
}

impl From<&str> for Bind {
    fn from(text: &str) -> Bind {
        Bind::Text(text.to_string())
    }
}

/// The users `Db::list_users()` lists.
pub struct UserFilter<'a> {
    /// The `{prefix}capabilities` meta key.
    pub caps_key: &'a str,
    /// Roles each listed user's capabilities name.
    pub roles: &'a [String],
    /// Only these users, unless none are given.
    pub include: &'a [u64],
    /// `get_search_sql()` of a text in columns of `USER_SEARCH_COLUMNS`, the
    /// ID compared whole and the others containing it.
    pub search: Option<(&'a [&'a str], &'a str)>,
    /// Private posts count for everyone's post counts, else only `me`'s.
    pub all_private: bool,
    /// The current user.
    pub me: u64,
}

/// The `WHERE` of `filter`.
fn user_filter(sql: &mut Sql, filter: &UserFilter<'_>) {
    sql.push(" WHERE 1=1");
    for role in filter.roles {
        sql.push(
            " AND EXISTS (SELECT 1 FROM {prefix}usermeta r WHERE r.user_id = u.ID \
             AND r.meta_key = ? AND r.meta_value LIKE ?)",
        );
        sql.bind(Bind::Text(filter.caps_key.into()));
        sql.bind(Bind::Text(like(&format!("\"{role}\""))));
    }
    if !filter.include.is_empty() {
        sql.push(" AND u.ID IN (");
        list(sql, filter.include.iter().copied().map(Bind::Int));
    }
    if let Some((columns, text)) = filter.search {
        let columns: Vec<&'static str> = columns
            .iter()
            .filter_map(|name| USER_SEARCH_COLUMNS.iter().find(|column| *column == name))
            .copied()
            .collect();
        // A caller's columns are all known; none would make the query invalid.
        if columns.is_empty() {
            return;
        }
        for (i, column) in columns.into_iter().enumerate() {
            sql.push(if i == 0 { " AND (" } else { " OR " });
            sql.push(column);
            if column == "ID" {
                sql.push(" = ?");
                sql.bind(Bind::Text(text.into()));
            } else {
                sql.push(" LIKE ?");
                sql.bind(Bind::Text(like(text)));
            }
        }
        sql.push(")");
    }
}

/// The comments `Db::list_comments()` lists, notes and reactions aside.
pub struct CommentFilter<'a> {
    /// The `comment_approved` values.
    pub approved: &'a [&'a str],
    /// Only those of this user ID, `user_id = %d`.
    pub user: Option<i64>,
    /// Only those of these `comment_type`s, when any are given.
    pub types: &'a [&'a str],
    /// `get_search_sql()`: only those with this in their author, email,
    /// URL, IP or content.
    pub search: Option<&'a str>,
    /// Only those on this post, unless 0.
    pub post: u64,
}

/// Only the comments on `post`, unless 0, in a condition the index serves.
fn post_filter(sql: &mut Sql, post: u64) {
    if post > 0 {
        sql.push(" AND comment_post_ID = ?");
        sql.bind(Bind::Int(post));
    }
}

/// The `WHERE` of `filter`.
fn comment_filter(sql: &mut Sql, filter: &CommentFilter<'_>) {
    sql.push("comment_type NOT IN ({hidden})");
    post_filter(sql, filter.post);
    sql.push(" AND comment_approved IN (");
    list(sql, filter.approved.iter().map(|v| Bind::Text((*v).into())));
    if let Some(user) = filter.user {
        sql.push(" AND user_id = ?");
        sql.bind(Bind::Signed(user));
    }
    if !filter.types.is_empty() {
        sql.push(" AND comment_type IN (");
        list(sql, filter.types.iter().map(|v| Bind::Text((*v).into())));
    }
    if let Some(search) = filter.search {
        sql.push(
            " AND (comment_author LIKE ? OR comment_author_email LIKE ? OR comment_author_url LIKE ? \
             OR comment_author_IP LIKE ? OR comment_content LIKE ?)",
        );
        for _ in 0..5 {
            sql.bind(Bind::Text(like(search)));
        }
    }
}

/// The posts `Db::posts_by_status()` lists.
pub struct StatusQuery<'a> {
    /// `post_status`.
    pub status: &'a str,
    /// Only this author's.
    pub author: Option<u64>,
    /// Their order.
    pub order: StatusOrder,
    /// How many.
    pub limit: u32,
}

/// The orders of `StatusQuery`.
#[derive(Clone, Copy)]
pub enum StatusOrder {
    /// Oldest first.
    DateAsc,
    /// Newest first.
    DateDesc,
    /// Last modified first.
    ModifiedDesc,
}

/// The options HyScribe reads from the loaded set, which `get_option()`
/// finds by name when their rows are stored with autoload off (an import
/// tool, a plugin or hand-written SQL leaves them so), loaded with the
/// autoloaded rows: one statement and no query per missing option, and no
/// other row that is off. An option read where the name is not a literal
/// (`{taxonomy}_children`, a plugin's own) is read by name there.
/// `hyscribe-http`'s test keeps it complete.
pub const READ_WHEN_OFF: &[&str] = &[
    "WPLANG",
    "active_plugins",
    "admin_email",
    "admin_email_lifespan",
    "avatar_default",
    "avatar_rating",
    "blog_charset",
    "blog_public",
    "blogdescription",
    "blogname",
    "category_base",
    "category_children",
    "cron",
    "current_theme",
    "date_format",
    "db_upgraded",
    "db_version",
    "default_comments_page",
    "gmt_offset",
    "home",
    "html_type",
    "page_comments",
    "page_for_posts",
    "page_on_front",
    "permalink_structure",
    "posts_per_page",
    "posts_per_rss",
    "rewrite_rules",
    "show_avatars",
    "show_on_front",
    "sidebars_widgets",
    "site_icon",
    "siteurl",
    "start_of_week",
    "sticky_posts",
    "stylesheet",
    "tag_base",
    "template",
    "theme_switched",
    "time_format",
    "timezone_string",
    "upload_path",
    "upload_url_path",
    "uploads_use_yearmonth_folders",
    "users_can_register",
    "wp_attachment_pages_enabled",
    "wp_page_for_privacy_policy",
    "wp_random_base",
];

/// The prefixes of the options of [`READ_WHEN_OFF`]'s kind whose names
/// carry an ID or a name: a widget's settings, a theme's mods, the mods kept
/// under a theme's name before WordPress 3.4 and the default term of an
/// extension's taxonomy.
pub const READ_WHEN_OFF_PREFIXES: &[&str] = &["widget_", "theme_mods_", "mods_", "default_term_"];

/// SQL assembled only from fixed fragments, with bound values.
#[derive(Clone)]
struct Sql {
    text: String,
    binds: Vec<Bind>,
    /// The text with a marker for each [`Dialect`] fragment, which the
    /// portability test reads.
    #[cfg(test)]
    portable: String,
}

impl Sql {
    fn new(fragment: &'static str) -> Sql {
        Sql {
            text: fragment.to_string(),
            binds: Vec::new(),
            #[cfg(test)]
            portable: fragment.to_string(),
        }
    }

    /// Appends a portable fragment.
    fn push(&mut self, fragment: &'static str) {
        self.text.push_str(fragment);
        #[cfg(test)]
        self.portable.push_str(fragment);
    }

    fn bind(&mut self, value: Bind) {
        self.binds.push(value);
    }

    /// Appends a statement the extension SQL checker passed (ADR 0025's
    /// printer, the reviewed exception to fixed fragments). A join's derived
    /// table holds no value, so none is bound.
    fn checked(&mut self, statement: &CheckedStatement) {
        self.text.push_str(statement.sql());
        #[cfg(test)]
        self.portable.push_str("/* checked */");
        for value in statement.params() {
            self.bind(Bind::Text(value.clone()));
        }
    }

    /// Appends `n` in decimal: digits only.
    fn number(&mut self, n: usize) {
        let digits = n.to_string();
        self.text.push_str(&digits);
        #[cfg(test)]
        self.portable.push_str(&digits);
    }

    /// The statement with `value` bound next.
    fn and(mut self, value: impl Into<Bind>) -> Sql {
        self.bind(value.into());
        self
    }

    async fn all(self, db: &Db) -> Result<Arc<[Record]>, DbError> {
        db.all(self).await
    }

    async fn optional(self, db: &Db) -> Result<Option<Record>, DbError> {
        db.optional(self).await
    }

    async fn one(self, db: &Db) -> Result<Record, DbError> {
        db.one(self).await
    }

    fn query(
        self,
        prefix: &Prefix,
    ) -> sqlx::query::Query<'static, Backend, <Backend as sqlx::Database>::Arguments> {
        self.limited(prefix, None)
    }

    /// The query under the time limit `limit`, in seconds, at a server that
    /// takes one.
    fn limited(
        self,
        prefix: &Prefix,
        limit: Option<f64>,
    ) -> sqlx::query::Query<'static, Backend, <Backend as sqlx::Database>::Arguments> {
        #[cfg(test)]
        tests::emitted(&self.portable);
        let text = statement::limited(self.text, limit);
        let mut query = sqlx::query(prefix.sql_from_fragments(text));
        if let Some(limit) = limit {
            query = query.bind(limit);
        }
        for value in self.binds {
            query = match value {
                Bind::Text(text) => query.bind(text),
                Bind::Int(n) => query.bind(n),
                Bind::Maybe(n) => query.bind(n),
                Bind::Signed(n) => query.bind(n),
                Bind::Float(bits) => query.bind(f64::from_bits(bits)),
                Bind::Bytes(bytes) => query.bind(bytes),
            };
        }
        query
    }
}

#[cfg(test)]
mod tests;

mod accounts;
pub mod cache;
mod core_index;
pub mod delta;
mod dialect;
mod inside;
mod install;
mod kept;
mod open;
mod people;
mod record;
mod statement;
mod write;

pub use accounts::{Accounts, Granted};
pub use inside::{Holder, Job, Within, Wrote, reads_inside};
pub use install::{Installer, Rows};
pub use kept::Above;
pub use open::Open;
pub use statement::{Allowance, Column};
pub use write::{
    ApiKey, CommentFields, DB_VERSION, DB_VERSION_BEFORE, DB_VERSIONS, Meta, OptionPair,
    PostFields, SEARCH_COLUMNS, SearchColumn, TermRow, Unapproved, UserFields, Write, Writer,
};
