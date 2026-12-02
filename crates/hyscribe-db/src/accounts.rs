// SPDX-License-Identifier: AGPL-3.0-or-later

//! A database account per extension (ADR 0025): where the main account may
//! create users and pass its privileges on, an extension's statements outside
//! actions run as an account granted its tables alone, so the server refuses
//! what a checker bug would let through. Its password lives in this process
//! only and is new at every start and activation.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use hyscribe_config::{Database, Secret};
use sha2::{Digest, Sha256};
use sqlx::{Executor, Row as _};

use crate::dialect::{Access, Dialect};
use crate::{Backend, Connection, Db, DbError, Engine, Writer, db_error};

/// The privileges an account may get, which the main account must hold
/// with `GRANT OPTION`, beside `CREATE USER`.
const PASSED_ON: [&str; 4] = ["SELECT", "INSERT", "UPDATE", "DELETE"];

/// The main account's host part, which its extensions' accounts take, so
/// they connect from where it does.
const HOST: &str = "SELECT SUBSTRING_INDEX(CURRENT_USER(), '@', -1)";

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
const CREATE: &str = "SET @hs_account = CONCAT('CREATE USER ', QUOTE(?), '@', QUOTE(?), \
     ' IDENTIFIED BY ', QUOTE(?))";
const READ: &str = "SET @hs_account = CONCAT('GRANT SELECT ON `', REPLACE(?, '`', '``'), \
     '` TO ', QUOTE(?), '@', QUOTE(?))";
const WRITE: &str = "SET @hs_account = CONCAT('GRANT SELECT, INSERT, UPDATE, DELETE ON `', \
     REPLACE(?, '`', '``'), '` TO ', QUOTE(?), '@', QUOTE(?))";
/// An own table may not be there yet, and the server stores a grant on a
/// table that is not only with `CREATE`, which lets the account make that
/// table alone.
const OWN: &str = "SET @hs_account = CONCAT('GRANT SELECT, INSERT, UPDATE, DELETE, CREATE ON `', \
     REPLACE(?, '`', '``'), '` TO ', QUOTE(?), '@', QUOTE(?))";
/// `users` is read by its columns that are never secret: no password hash,
/// reset key, email or status.
const USERS: &str = "SET @hs_account = CONCAT('GRANT SELECT \
     (ID, user_login, user_nicename, user_url, user_registered, display_name) ON `', \
     REPLACE(?, '`', '``'), '` TO ', QUOTE(?), '@', QUOTE(?))";
const RUN: &str = "PREPARE hs_account FROM @hs_account; EXECUTE hs_account; \
     DEALLOCATE PREPARE hs_account";

/// The server's error for a table that is not there.
const NO_SUCH_TABLE: u16 = 1146;

/// The extensions' accounts of one site, and a pool for each.
#[derive(Debug)]
pub struct Accounts {
    /// The main account's pool, which makes and drops them.
    pool: sqlx::Pool<Backend>,
    config: Database,
    /// The main account's host part.
    host: String,
    pools: Mutex<BTreeMap<String, Db>>,
}

impl Writer {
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
            pools: Mutex::default(),
        })
    }
}

impl Accounts {
    /// The account of the extension `id`: `hsx_` and 20 hex digits of a
    /// hash of the database, the table prefix and the id, so installations
    /// sharing a server each have their own.
    pub fn name(&self, id: &str) -> String {
        let site = [self.config.name.as_str(), self.config.prefix.as_str(), id];
        let hash = Sha256::digest(site.join("\0"));
        let hex: String = hash.iter().take(10).map(|b| format!("{b:02x}")).collect();
        format!("hsx_{hex}")
    }

    /// These accounts, if one made with the password `probe` logs in. MySQL
    /// 8's `caching_sha2_password` refuses a new account's first login
    /// without TLS from a client without RSA, as this one is built.
    pub async fn logging_in(self, probe: std::io::Result<String>) -> Option<Accounts> {
        // No extension has an empty id; every site has `posts`.
        let posts = ["posts".to_string()];
        let logs_in = self.grant("", probe, (&[], &posts, &[])).await;
        let _ = self.remove("").await;
        logs_in.ok().map(|()| self)
    }

    /// The pool of the extension `id`'s account, if it has one.
    pub fn db(&self, id: &str) -> Option<Db> {
        self.pools().get(id).cloned()
    }

    /// Makes the extension `id`'s account again with `password` (drawn by
    /// the caller, so a failed draw makes none), granted
    /// [`OWN`] on the tables `own` names, `SELECT` on those `read` names
    /// and `SELECT`, `INSERT`, `UPDATE` and `DELETE` on those `write` names,
    /// all without the prefix, and nothing else; the account it had is
    /// closed and dropped first. A table read or written that is not there
    /// yet is granted at the next start or activation. On a failure it has
    /// none.
    pub async fn grant(
        &self,
        id: &str,
        password: std::io::Result<String>,
        (own, read, write): (&[String], &[String], &[String]),
    ) -> Result<(), DbError> {
        let name = self.name(id);
        self.close(id).await;
        let password = Secret::new(password.map_err(|err| DbError(err.to_string()))?);
        let made = self.on_own(async |conn| {
            let prefix = self.config.prefix.as_str();
            let read = read.iter().map(|table| match table.as_str() {
                "users" => (table, USERS),
                _ => (table, READ),
            });
            let tables = own.iter().map(|table| (table, OWN)).chain(read);
            let tables = tables.chain(write.iter().map(|table| (table, WRITE)));
            let account = vec![name.clone(), self.host.clone()];
            let grants = tables.map(|(table, grant)| {
                let table = vec![format!("{prefix}{table}")];
                (grant, [table, account.clone()].concat())
            });
            let password = vec![password.expose().to_string()];
            let made = [
                (DROP, account.clone()),
                (CREATE, [account.clone(), password].concat()),
            ];
            for (statement, values) in made.into_iter().chain(grants) {
                match self.account(conn, statement, &values).await {
                    Err(err) if statement != OWN && number(&err) == Some(NO_SUCH_TABLE) => {}
                    done => done?,
                }
            }
            Ok(())
        });
        let connected = match made.await {
            Ok(()) => {
                let account = Database {
                    user: name.clone(),
                    password,
                    read_user: None,
                    ..self.config.clone()
                };
                let connected = Engine::connect(&account, Access::Account).await;
                connected.map_err(db_error)
            }
            Err(err) => Err(err),
        };
        match connected {
            Ok(pool) => {
                let prefix = self.config.prefix.clone();
                self.pools().insert(id.to_string(), Db { pool, prefix });
                Ok(())
            }
            Err(err) => {
                let _ = self.drop_user(&name).await;
                Err(err)
            }
        }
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
    /// the password it held in a variable goes with it.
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

/// The server's error number of `err`, if it is the server's.
fn number(err: &sqlx::Error) -> Option<u16> {
    let server = err.as_database_error();
    let server = server.and_then(|err| err.try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>());
    server.map(sqlx::mysql::MySqlDatabaseError::number)
}

#[cfg(test)]
mod tests;
