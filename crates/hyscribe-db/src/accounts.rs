// SPDX-License-Identifier: AGPL-3.0-or-later

//! A database account per extension (ADR 0025): where the main account may
//! create users and pass its privileges on, an extension's statements outside
//! actions run as an account granted its tables alone, so the server refuses
//! what a checker bug would let through. Its password lives in this process
//! only and is new at every start and activation.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use hyscribe_config::{Database, Secret};
use sha2::{Digest, Sha256};
use sqlx::{Executor, Row as _};

use hyscribe_sqlcheck::{PERSONAL, SCOPED_CORE};

use crate::dialect::{Access, Dialect};
use crate::{Backend, Connection, Db, DbError, Engine, Writer, db_error};

/// The privileges an account may get, which the main account must hold
/// with `GRANT OPTION`, beside `CREATE USER`.
const PASSED_ON: [&str; 4] = ["SELECT", "INSERT", "UPDATE", "DELETE"];

/// The main account's host part, which its extensions' accounts take, so
/// they connect from where it does, and the server's version.
const HOST: &str = "SELECT SUBSTRING_INDEX(CURRENT_USER(), '@', -1), VERSION()";

/// The main account's privileges, global and on the site's database, each
/// with whether it may grant it.
const HELD: &str = "SELECT p.PRIVILEGE_TYPE, p.IS_GRANTABLE FROM (\
     SELECT GRANTEE, PRIVILEGE_TYPE, IS_GRANTABLE FROM information_schema.USER_PRIVILEGES \
     UNION ALL SELECT GRANTEE, PRIVILEGE_TYPE, IS_GRANTABLE \
     FROM information_schema.SCHEMA_PRIVILEGES WHERE DATABASE() LIKE TABLE_SCHEMA\
     ) p WHERE p.GRANTEE = CONCAT('''', SUBSTRING(CURRENT_USER(), 1, \
     CHAR_LENGTH(CURRENT_USER()) - CHAR_LENGTH(SUBSTRING_INDEX(CURRENT_USER(), '@', -1)) - 1), \
     '''@''', SUBSTRING_INDEX(CURRENT_USER(), '@', -1), '''')";

// Account names cannot be bound, so the server writes each statement:
// `QUOTE()` makes a literal of a bound value and a table name goes in
// backticks, doubled inside. No value is in the text this process sends.
const DROP: &str = "SET @hs_account = CONCAT('DROP USER IF EXISTS ', QUOTE(?), '@', QUOTE(?))";
const READ: &str = "SET @hs_account = CONCAT('GRANT SELECT ON `', REPLACE(?, '`', '``'), \
     '` TO ', QUOTE(?), '@', QUOTE(?))";
const WRITE: &str = "SET @hs_account = CONCAT('GRANT SELECT, INSERT, UPDATE, DELETE ON `', \
     REPLACE(?, '`', '``'), '` TO ', QUOTE(?), '@', QUOTE(?))";
/// An own table may not be there yet, and the server stores a grant on a
/// table that is not only with `CREATE`, which lets the account make that
/// table alone.
const OWN: &str = "SET @hs_account = CONCAT('GRANT SELECT, INSERT, UPDATE, DELETE, CREATE ON `', \
     REPLACE(?, '`', '``'), '` TO ', QUOTE(?), '@', QUOTE(?))";
/// A table with [`PERSONAL`] columns, without `[database] personal`: its
/// other columns, listed by the server.
const READ_COLUMNS: &str = "SET @hs_account = (SELECT CONCAT('GRANT SELECT (', \
     GROUP_CONCAT(CONCAT('`', REPLACE(COLUMN_NAME, '`', '``'), '`') ORDER BY ORDINAL_POSITION), \
     ') ON `', REPLACE(?, '`', '``'), '` TO ', QUOTE(?), '@', QUOTE(?)) \
     FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = ? \
     AND COLUMN_NAME NOT IN (?, ?, ?))";
const WRITE_COLUMNS: &str = "SET @hs_account = (SELECT CONCAT('GRANT SELECT (', \
     GROUP_CONCAT(CONCAT('`', REPLACE(COLUMN_NAME, '`', '``'), '`') ORDER BY ORDINAL_POSITION), \
     '), INSERT, UPDATE, DELETE ON `', REPLACE(?, '`', '``'), '` TO ', QUOTE(?), '@', QUOTE(?)) \
     FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = ? \
     AND COLUMN_NAME NOT IN (?, ?, ?))";
const RUN: &str = "PREPARE hs_account FROM @hs_account; EXECUTE hs_account; \
     DEALLOCATE PREPARE hs_account";

/// Whether the connection is encrypted: a cipher's name, or empty.
const CIPHER: &str = "SHOW SESSION STATUS LIKE 'Ssl_cipher'";

/// Why MySQL is sent no `CREATE USER`, whose password would cross the
/// network in clear.
const IN_CLEAR: &str = "the connection to MySQL is neither TLS nor a local socket, \
     and CREATE USER would send the account's password in clear";

/// Why MariaDB makes no account with a password check plugin loaded.
const CHECKED: &str = "MariaDB's password check plugin refuses the password hash \
     an account is made with, so its password stays out of the server's logs";

/// The server's error for a table that is not there.
const NO_SUCH_TABLE: u16 = 1146;

/// Added to each password drawn, so it has the upper and lower case
/// letter, digit and other character MySQL's `validate_password` and
/// MariaDB's `simple_password_check` ask for.
const CLASSES: &str = "-aA1";

/// What an extension's `[database]` grant gives, table names without the
/// prefix.
#[derive(Clone, Copy, Debug)]
pub struct Granted<'a> {
    /// `own`: granted [`OWN`].
    pub own: &'a [String],
    /// `read`: `SELECT`.
    pub read: &'a [String],
    /// `write`: `SELECT`, `INSERT`, `UPDATE` and `DELETE`.
    pub write: &'a [String],
    /// `personal`: without it, `SELECT` leaves out the [`PERSONAL`] columns.
    pub personal: bool,
}

/// `text` as a string literal, where it holds only characters that need no
/// escaping: an account name, a host part or a password HyScribe drew.
fn literal(text: &str) -> Option<String> {
    let plain = |c: char| c.is_ascii_alphanumeric() || "._%:/*-".contains(c);
    text.chars().all(plain).then(|| format!("'{text}'"))
}

/// One statement making an account: one the server writes from bound
/// values, or `CREATE USER`, written here from [`literal`]s, so the
/// password reaches the server only inside the statement it hides in its
/// logs.
enum Step {
    Written(&'static str, Vec<String>),
    Create(String),
}

/// The extensions' accounts of one site, and a pool for each.
#[derive(Debug)]
pub struct Accounts {
    /// The main account's pool, which makes and drops them.
    pool: sqlx::Pool<Backend>,
    config: Database,
    /// The main account's host part.
    host: String,
    /// MariaDB, which writes `CREATE USER ... IDENTIFIED BY` to its general
    /// log as it was sent, where MySQL hides the password.
    mariadb: bool,
    /// The main account's connection is TLS or a local socket, which the
    /// password MySQL is sent in `CREATE USER` may cross.
    secure: bool,
    pools: Mutex<BTreeMap<String, Db>>,
}

/// The name of the extension `id`'s account on the site `config` names.
fn account_name(config: &Database, id: &str) -> String {
    let site = [config.name.as_str(), config.prefix.as_str(), id];
    let hash = Sha256::digest(site.join("\0"));
    let hex: String = hash.iter().take(10).map(|b| format!("{b:02x}")).collect();
    format!("hsx_{hex}")
}

/// Whether the server has a user of this name, whatever its host part.
const EXISTS: &str = "SELECT COUNT(*) FROM mysql.user WHERE User = ?";

impl Writer {
    /// The accounts of the extensions `ids` that the server still has, by
    /// name, for a site that runs without them; the names that exist among
    /// them, or the number of `ids` when the main account may not read the
    /// server's users and the answer is unknown.
    pub async fn left_accounts(
        &self,
        config: &Database,
        ids: &[String],
    ) -> Result<Vec<String>, usize> {
        let mut found = Vec::new();
        for id in ids {
            let name = account_name(config, id);
            let count = sqlx::query_scalar::<_, i64>(EXISTS)
                .bind(&name)
                .fetch_one(&self.pool)
                .await;
            match count {
                Ok(0) => {}
                Ok(_) => found.push(name),
                Err(_) => return Err(ids.len()),
            }
        }
        Ok(found)
    }

    /// The site's extension accounts, made through `config`'s server, when
    /// the main account holds `CREATE USER` and may grant [`PASSED_ON`]
    /// globally or on the site's database; none when it may not, or its
    /// privileges cannot be read.
    pub async fn accounts(&self, config: &Database) -> Option<Accounts> {
        let text =
            |row: &crate::Row, i: usize| row.try_get_unchecked::<Vec<u8>, _>(i).unwrap_or_default();
        let host = sqlx::query(HOST).fetch_one(&self.pool).await;
        let held = sqlx::query(HELD).fetch_all(&self.pool).await;
        let (Ok(host), Ok(held)) = (host, held) else {
            return None;
        };
        let cipher = sqlx::query(CIPHER).fetch_optional(&self.pool).await;
        let cipher = cipher
            .ok()
            .flatten()
            .map(|row| text(&row, 1))
            .unwrap_or_default();
        let secure = config.socket.is_some() || !cipher.is_empty();
        let mariadb = String::from_utf8_lossy(&text(&host, 1)).contains("MariaDB");
        let host = String::from_utf8_lossy(&text(&host, 0)).into_owned();
        let held: Vec<(Vec<u8>, Vec<u8>)> = held
            .iter()
            .map(|row| (text(row, 0), text(row, 1)))
            .collect();
        let holds = |privilege: &str| held.iter().any(|(held, _)| held == privilege.as_bytes());
        let grants = |privilege: &str| {
            held.iter()
                .any(|(held, may)| held == privilege.as_bytes() && may == b"YES")
        };
        let may = holds("CREATE USER") && PASSED_ON.into_iter().all(grants);
        may.then(|| Accounts {
            pool: self.pool.clone(),
            config: config.clone(),
            host,
            mariadb,
            secure,
            pools: Mutex::default(),
        })
    }
}

impl Accounts {
    /// The account of the extension `id`: `hsx_` and 20 hex digits of a
    /// hash of the database, the table prefix and the id, so installations
    /// sharing a server each have their own.
    pub fn name(&self, id: &str) -> String {
        account_name(&self.config, id)
    }

    /// These accounts, if one made with the password `probe` logs in: MySQL
    /// 8's `caching_sha2_password` refuses a new account's first login
    /// without TLS from a client without RSA, as this one is built.
    pub async fn logging_in(self, probe: std::io::Result<String>) -> Result<Accounts, String> {
        // No extension has an empty id; every site has `posts`.
        let posts = ["posts".to_string()];
        let probed = Granted {
            own: &[],
            read: &posts,
            write: &[],
            personal: true,
        };
        let logs_in = self.grant("", probe, probed).await;
        let _ = self.remove("").await;
        let checked = "SELECT COUNT(*) FROM information_schema.PLUGINS \
             WHERE PLUGIN_TYPE = 'PASSWORD VALIDATION' AND PLUGIN_STATUS = 'ACTIVE'";
        match logs_in {
            Ok(()) => Ok(self),
            Err(err) => {
                let checked = sqlx::query_scalar::<_, i64>(checked).fetch_one(&self.pool);
                Err(match self.mariadb && checked.await.unwrap_or(0) > 0 {
                    true => CHECKED.to_string(),
                    false => format!("an account it makes cannot log in: {err}"),
                })
            }
        }
    }

    /// The pool of the extension `id`'s account, if it has one.
    pub fn db(&self, id: &str) -> Option<Db> {
        self.pools().get(id).cloned()
    }

    /// Makes the extension `id`'s account again with `password` (drawn by
    /// the caller, so a failed draw makes none, with [`CLASSES`] added),
    /// granted what `granted` gives and nothing else; the account it had is
    /// closed and dropped first. A table read or written that is not there
    /// yet is granted at the next start or activation. On a failure it has
    /// none.
    pub async fn grant(
        &self,
        id: &str,
        password: std::io::Result<String>,
        granted: Granted<'_>,
    ) -> Result<(), DbError> {
        let name = self.name(id);
        self.close(id).await;
        // A grant cannot hold a row scoped table to its rows: statements on
        // one run as the main account, under the checker alone.
        let unscoped = |list: &[String]| -> Vec<String> {
            let scoped = |table: &&String| SCOPED_CORE.iter().any(|(of, _)| of == table);
            list.iter()
                .filter(|table| !scoped(table))
                .cloned()
                .collect()
        };
        let [own, read, write] = [granted.own, granted.read, granted.write].map(unscoped);
        if own.is_empty() && read.is_empty() && write.is_empty() {
            return self.remove(id).await;
        }
        if !self.mariadb && !self.secure {
            return Err(DbError(IN_CLEAR.into()));
        }
        let granted = Granted {
            own: &own,
            read: &read,
            write: &write,
            ..granted
        };
        let password = password.map_err(|err| DbError(err.to_string()))?;
        let password = Secret::new(format!("{password}{CLASSES}"));
        // MariaDB takes the `mysql_native_password` hash, so only that is logged.
        let identified = match self.mariadb {
            true => format!("*{}", native(password.expose())),
            false => password.expose().to_string(),
        };
        let account = [&name, &self.host, &identified].map(|text| literal(text));
        let [Some(user), Some(host), Some(secret)] = account else {
            return Err(DbError("an account name, host or password to quote".into()));
        };
        let by = if self.mariadb { "BY PASSWORD" } else { "BY" };
        let create = format!("CREATE USER {user}@{host} IDENTIFIED {by} {secret}");
        let made = self.on_own(async |conn| {
            for step in self.steps(&name, granted, create) {
                let done = match &step {
                    Step::Written(statement, values) => self.account(conn, statement, values).await,
                    Step::Create(create) => {
                        let create = sqlx::raw_sql(sqlx::AssertSqlSafe(create.as_str()));
                        conn.execute(create).await.map(drop)
                    }
                };
                match (done, &step) {
                    (Err(err), Step::Written(grant, _))
                        if *grant != OWN && number(&err) == Some(NO_SUCH_TABLE) => {}
                    (done, _) => done?,
                }
            }
            Ok(())
        });
        let connected = match made.await {
            Ok(()) => {
                let account = Database {
                    user: name.clone(),
                    password,
                    ..self.config.clone()
                };
                let pool = Engine::connect(&account, Access::Account).await;
                let killer = Engine::connect(&account, Access::Watchdog).await;
                pool.and_then(|pool| killer.map(|killer| (pool, killer)))
                    .map_err(db_error)
            }
            Err(err) => Err(err),
        };
        match connected {
            Ok((pool, killer)) => {
                let prefix = self.config.prefix.clone();
                let db = Db {
                    long: pool.clone(),
                    pool,
                    prefix,
                    charset: self.config.charset.clone(),
                    site: crate::cache::Site::of(&self.config),
                    killer,
                    urls: Vec::new(),
                    kept: None,
                    shared: false,
                    // Of its pool of two, none.
                    holds: Arc::new(tokio::sync::Semaphore::new(0)),
                    limits: None,
                    time_limit: None,
                };
                self.pools().insert(id.to_string(), db);
                Ok(())
            }
            Err(err) => {
                let _ = self.drop_user(&name).await;
                Err(err)
            }
        }
    }

    /// The statements that make the account `name` with `create` and give
    /// it what `granted` gives, in order.
    fn steps(&self, name: &str, granted: Granted<'_>, create: String) -> Vec<Step> {
        let account = vec![name.to_string(), self.host.clone()];
        let prefix = self.config.prefix.as_str();
        // Padded to the three a statement takes.
        let hidden = |table: &str| {
            let columns = PERSONAL.iter().filter(|(of, _)| *of == table);
            let mut columns: Vec<String> = columns.map(|(_, column)| column.to_string()).collect();
            let hidden = !granted.personal && !columns.is_empty();
            columns.resize(3, String::new());
            hidden.then_some(columns)
        };
        let step = |table: &String, plain: &'static str, columns: &'static str| {
            let full = format!("{prefix}{table}");
            match hidden(table) {
                Some(hidden) => {
                    let values = [vec![full.clone()], account.clone(), vec![full], hidden];
                    Step::Written(columns, values.concat())
                }
                None => Step::Written(plain, [vec![full], account.clone()].concat()),
            }
        };
        let mut steps = vec![Step::Written(DROP, account.clone()), Step::Create(create)];
        steps.extend(granted.own.iter().map(|table| step(table, OWN, OWN)));
        steps.extend(
            granted
                .read
                .iter()
                .map(|table| step(table, READ, READ_COLUMNS)),
        );
        steps.extend(
            granted
                .write
                .iter()
                .map(|table| step(table, WRITE, WRITE_COLUMNS)),
        );
        steps
    }

    /// Closes the extension `id`'s pool and drops its account, if it has one.
    pub async fn remove(&self, id: &str) -> Result<(), DbError> {
        self.close(id).await;
        self.drop_user(&self.name(id)).await
    }

    async fn close(&self, id: &str) {
        let held = self.pools().remove(id);
        if let Some(db) = held {
            db.pool.close().await;
            db.killer.close().await;
        }
    }

    async fn drop_user(&self, name: &str) -> Result<(), DbError> {
        let values = [name.to_string(), self.host.clone()];
        self.on_own(async |conn| self.account(conn, DROP, &values).await)
            .await
    }

    /// `statement` with `values` bound, then the account statement the
    /// server wrote from them.
    async fn account(
        &self,
        conn: &mut Connection,
        statement: &'static str,
        values: &[String],
    ) -> Result<(), sqlx::Error> {
        let mut written = sqlx::query(statement);
        for value in values {
            written = written.bind(value.as_str());
        }
        match written.execute(&mut *conn).await {
            Ok(_) => conn.execute(sqlx::raw_sql(RUN)).await.map(drop),
            Err(err) => Err(err),
        }
    }

    /// `work` on a connection of the main account's own, closed after, so
    /// its session variable goes with it.
    async fn on_own(
        &self,
        work: impl AsyncFnOnce(&mut Connection) -> Result<(), sqlx::Error>,
    ) -> Result<(), DbError> {
        let mut conn = self.pool.acquire().await.map_err(db_error)?.detach();
        let done = work(&mut conn).await;
        let _ = sqlx::Connection::close(conn).await;
        done.map_err(db_error)
    }

    fn pools(&self) -> MutexGuard<'_, BTreeMap<String, Db>> {
        self.pools.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// `mysql_native_password`'s hash of `password`: SHA-1 of its SHA-1, in
/// upper case hex.
fn native(password: &str) -> String {
    let twice = sha1::Sha1::digest(sha1::Sha1::digest(password.as_bytes()));
    twice.iter().map(|b| format!("{b:02X}")).collect()
}

/// The server's error number of `err`, if it is the server's.
fn number(err: &sqlx::Error) -> Option<u16> {
    let server = err.as_database_error();
    let server = server.and_then(|err| err.try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>());
    server.map(sqlx::mysql::MySqlDatabaseError::number)
}

#[cfg(test)]
mod tests;
