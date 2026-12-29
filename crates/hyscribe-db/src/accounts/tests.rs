// SPDX-License-Identifier: AGPL-3.0-or-later

//! Extensions' accounts on the fixture's server, made as its root, which may
//! make them; each test drops the accounts and users it made.

use std::collections::BTreeSet;
use std::time::Duration;

use hyscribe_config::Mode;
use hyscribe_sqlcheck::{Answer, Bounds, Policy, Prepared, Scopes, Unanswered, check};

use super::*;
use crate::statement::Parts;
use crate::tests::fixture_config;

const BOUNDS: Bounds = Bounds {
    time: Duration::from_millis(2_000),
    rows: 100,
    bytes: 1 << 20,
};

/// The fixture's server as its root.
fn root() -> Database {
    Database {
        user: "root".into(),
        password: Secret::new("reference-only"),
        ..fixture_config()
    }
}

async fn writer(config: &Database) -> Writer {
    let writer = Writer::open(config, Mode::Primary).await;
    writer.unwrap().unwrap()
}

async fn rooted() -> Accounts {
    let config = root();
    writer(&config).await.accounts(&config).await.unwrap()
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

fn secret(password: &str) -> Secret {
    Secret::new(password)
}

/// One test at a time makes accounts: one turns a password policy and the
/// general log on for the whole server.
static SERVER: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// A password as the caller draws it.
fn drawn(password: &str) -> std::io::Result<String> {
    Ok(password.to_string())
}

fn granted<'a>(own: &'a [String], read: &'a [String], write: &'a [String]) -> Granted<'a> {
    Granted {
        own,
        read,
        write,
        personal: false,
    }
}

/// `sql` as the account answers it, the checker passed by.
async fn unchecked(db: &Db, sql: &str) -> Result<Answer, Unanswered> {
    let sql = Parts {
        sql,
        typed: None,
        params: &[],
        checked: None,
        by: None,
    };
    db.unchecked(sql, BOUNDS).await
}

/// Whether the server refused `sql` to the account for want of a grant.
async fn refused(db: &Db, sql: &str) -> bool {
    matches!(unchecked(db, sql).await, Err(Unanswered::Server(why)) if why.contains("denied"))
}

/// Whether the server has the account `name`.
async fn exists(accounts: &Accounts, name: &str) -> bool {
    let count = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM mysql.user WHERE User = ?");
    count.bind(name).fetch_one(&accounts.pool).await.unwrap() == 1
}

/// Runs `sql` as root.
async fn as_root(accounts: &Accounts, sql: &str) {
    let sql = sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_string()));
    accounts.pool.execute(sql).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_main_account_must_create_users_and_grant_on_the_database() {
    let _server = SERVER.lock().await;
    let admin = rooted().await;
    let fixture = fixture_config();
    let wordpress = writer(&fixture).await.accounts(&fixture).await;
    assert!(wordpress.is_none());
    as_root(
        &admin,
        "CREATE USER hs_t_nogrant@'%' IDENTIFIED BY 'Strong-pw-1'; \
         GRANT CREATE USER ON *.* TO hs_t_nogrant@'%'; \
         GRANT ALL ON wordpress.* TO hs_t_nogrant@'%'; \
         CREATE USER hs_t_other@'%' IDENTIFIED BY 'Strong-pw-1'; \
         GRANT CREATE USER ON *.* TO hs_t_other@'%' WITH GRANT OPTION; \
         GRANT SELECT, INSERT, UPDATE, DELETE ON wordpress.* TO hs_t_other@'%'; \
         CREATE USER hs_t_nocreate@'%' IDENTIFIED BY 'Strong-pw-1'; \
         GRANT ALL ON wordpress.* TO hs_t_nocreate@'%' WITH GRANT OPTION; \
         CREATE USER hs_t_may@'%' IDENTIFIED BY 'Strong-pw-1'; \
         GRANT CREATE USER ON *.* TO hs_t_may@'%'; \
         GRANT SELECT, INSERT, UPDATE, DELETE ON wordpress.* TO hs_t_may@'%' WITH GRANT OPTION",
    )
    .await;
    let detected = async |user: &str| {
        let config = Database {
            user: user.into(),
            password: secret("Strong-pw-1"),
            ..fixture_config()
        };
        writer(&config).await.accounts(&config).await
    };
    assert!(detected("hs_t_nogrant").await.is_none());
    assert!(detected("hs_t_other").await.is_none());
    assert!(detected("hs_t_nocreate").await.is_none());
    let may = detected("hs_t_may").await.unwrap();
    assert_eq!(may.host, "%");
    as_root(
        &admin,
        "DROP USER hs_t_nogrant@'%', hs_t_other@'%', hs_t_nocreate@'%', hs_t_may@'%'",
    )
    .await;
    let gone = writer(&root()).await;
    gone.pool.close().await;
    assert!(gone.accounts(&root()).await.is_none());
}

/// ADR 0025's proof: text the checker would refuse, run as an extension's
/// account, still fails on the server for an ungranted table, a secret
/// column, a write to a table only read, another database, DDL and server
/// files; what it was granted it reads, also through the checker.
#[tokio::test(flavor = "multi_thread")]
async fn the_server_refuses_what_the_account_was_not_granted() {
    let _server = SERVER.lock().await;
    let accounts = rooted().await;
    let (own, read) = (names(&["hsx_own"]), names(&["posts", "users", "hsx_later"]));
    let granted = accounts
        .grant("proof", drawn("p1-drawn"), granted(&own, &read, &[]))
        .await;
    granted.unwrap();
    let name = accounts.name("proof");
    let grantee = format!("'{name}'@'{}'", accounts.host);
    let listed = "SELECT CONCAT(TABLE_NAME, ' ', PRIVILEGE_TYPE) FROM information_schema.TABLE_PRIVILEGES \
         WHERE GRANTEE = ? UNION ALL SELECT CONCAT(TABLE_NAME, '.', COLUMN_NAME, ' ', PRIVILEGE_TYPE) \
         FROM information_schema.COLUMN_PRIVILEGES WHERE GRANTEE = ?";
    let listed = sqlx::query_scalar::<_, String>(listed)
        .bind(&grantee)
        .bind(&grantee);
    let mut listed = listed.fetch_all(&accounts.pool).await.unwrap();
    listed.sort();
    let of = |table: &str| listed.iter().filter(|line| line.starts_with(table)).count();
    let own = ["CREATE", "DELETE", "INSERT", "SELECT", "UPDATE"];
    let own = own.map(|privilege| format!("wp_hsx_own {privilege}"));
    assert_eq!(listed.get(..5), Some(own.as_slice()));
    // `users`, row scoped, is granted nothing.
    assert_eq!(of("wp_users"), 0);
    // `posts` by its 22 columns but `post_password`.
    assert_eq!((of("wp_posts."), of("wp_posts ")), (22, 0));
    assert!(listed.contains(&"wp_posts.post_title SELECT".to_string()));
    assert_eq!(listed.len(), 5 + 22);
    let db = accounts.db("proof").unwrap();
    let count = unchecked(&db, "SELECT COUNT(ID) > 0 FROM wp_posts").await;
    assert_eq!(count.unwrap().rows, [[Some(b"1".to_vec())]]);
    for sql in [
        "SELECT user_pass FROM wp_users",
        "SELECT ID, display_name FROM wp_users",
        "SELECT post_password FROM wp_posts",
        "SELECT * FROM wp_posts",
        "SELECT * FROM wp_users",
        "SELECT ID FROM wp_users WHERE user_email LIKE '%a%'",
        "SELECT option_value FROM wp_options WHERE option_name = 'auth_key'",
        "SELECT p.ID FROM wp_posts p JOIN wp_usermeta m ON m.user_id = p.post_author",
        "UPDATE wp_posts SET post_title = post_title WHERE ID = 0",
        "SELECT COUNT(*) FROM mysql.user",
        "CREATE TABLE wp_hsx_probe (a int)",
    ] {
        assert!(refused(&db, sql).await, "{sql}");
    }
    let file = unchecked(&db, "SELECT LOAD_FILE('/etc/hostname')").await;
    assert_eq!(file.unwrap().rows, [[None]]);
    let (posts, none) = (BTreeSet::from(["posts".to_string()]), BTreeSet::new());
    let policy = Policy {
        prefix: "wp_",
        own: &none,
        read: &posts,
        write: &none,
        personal: false,
        scopes: &Scopes::default(),
    };
    let sql = "SELECT post_title FROM wp_posts WHERE ID = 1";
    let checked = check(policy, &Prepared::raw(sql).unwrap()).unwrap();
    let title = db.extension("shop", &checked, BOUNDS).await.unwrap().rows;
    assert_eq!(title, [[Some(b"Hello world!".to_vec())]]);
    accounts.remove("proof").await.unwrap();
    assert!(!exists(&accounts, &name).await);
}

/// Made at activation and at every start with a new password, made again
/// for a changed grant, dropped at deactivation; the pool it replaced is
/// closed and the old password no longer logs in.
#[tokio::test(flavor = "multi_thread")]
async fn accounts_follow_activation_approval_deactivation_and_restarts() {
    let _server = SERVER.lock().await;
    let accounts = rooted().await;
    let name = accounts.name("life");
    let posts = names(&["posts"]);
    let update = "UPDATE wp_posts SET post_title = post_title WHERE ID = 0";
    accounts
        .grant("life", drawn("p1-drawn"), granted(&[], &posts, &[]))
        .await
        .unwrap();
    assert!(exists(&accounts, &name).await);
    let first = accounts.db("life").unwrap();
    assert!(refused(&first, update).await);
    assert_eq!(first.pool.options().get_max_connections(), 2);
    assert_eq!(first.killer.options().get_max_connections(), 1);
    let idle = first.killer.options().get_idle_timeout();
    assert_eq!(idle, Some(Duration::from_secs(60)));
    let idle = first.pool.options().get_idle_timeout();
    assert_eq!(idle, Some(Duration::from_secs(60)));
    // A changed grant, approved.
    accounts
        .grant("life", drawn("p2-drawn"), granted(&[], &[], &posts))
        .await
        .unwrap();
    let second = accounts.db("life").unwrap();
    assert_eq!(unchecked(&second, update).await.unwrap().rows_affected, 0);
    assert!(first.pool.is_closed());
    // A restart makes it again with a password of its own.
    let restarted = rooted().await;
    restarted
        .grant("life", drawn("p3-drawn"), granted(&[], &posts, &[]))
        .await
        .unwrap();
    let old = Database {
        user: name.clone(),
        password: secret("p2-drawn-aA1"),
        read_user: None,
        ..fixture_config()
    };
    assert!(Engine::connect(&old, Access::Account).await.is_err());
    let third = restarted.db("life").unwrap();
    assert!(refused(&third, update).await);
    restarted.remove("life").await.unwrap();
    assert!(restarted.db("life").is_none());
    assert!(third.pool.is_closed());
    assert!(!exists(&accounts, &name).await);
    restarted.remove("life").await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_grant_that_fails_leaves_no_account() {
    let _server = SERVER.lock().await;
    let accounts = rooted().await;
    let long = names(&[&"x".repeat(70)]);
    let failed = accounts
        .grant("fails", drawn("p-drawn"), granted(&[], &long, &[]))
        .await;
    assert!(failed.is_err());
    assert!(accounts.db("fails").is_none());
    assert!(!exists(&accounts, &accounts.name("fails")).await);
    let unreachable = Accounts {
        pool: accounts.pool.clone(),
        config: Database { port: 1, ..root() },
        host: accounts.host.clone(),
        mariadb: accounts.mariadb,
        secure: accounts.secure,
        pools: Mutex::default(),
    };
    let posts = names(&["posts"]);
    let refused = unreachable
        .grant("unreached", drawn("p-drawn"), granted(&[], &posts, &[]))
        .await;
    assert!(refused.is_err());
    assert!(!exists(&accounts, &accounts.name("unreached")).await);
    let undrawn = Err(std::io::Error::other("no randomness"));
    let undrawn = accounts
        .grant("undrawn", undrawn, granted(&[], &posts, &[]))
        .await;
    assert_eq!(undrawn.unwrap_err().to_string(), "no randomness");
    let mut conn = accounts.pool.acquire().await.unwrap();
    let unbound = accounts
        .account(&mut conn, DROP, &["one".to_string()])
        .await;
    assert!(unbound.is_err());
    let _ = sqlx::Connection::close(conn.detach()).await;
    assert_eq!(number(&sqlx::Error::PoolClosed), None);
    let why = unreachable.logging_in(drawn("probe")).await.err().unwrap();
    assert!(
        why.starts_with("an account it makes cannot log in: "),
        "{why}"
    );
    let probed = rooted().await.logging_in(drawn("probe")).await.unwrap();
    assert!(!exists(&probed, &probed.name("")).await);
    let closed = rooted().await;
    closed.pool.close().await;
    assert!(closed.remove("fails").await.is_err());
}

/// Names differ by site and extension and never show a password.
#[tokio::test(flavor = "multi_thread")]
async fn names_are_the_site_s_and_the_extension_s() {
    let _server = SERVER.lock().await;
    let accounts = rooted().await;
    let name = accounts.name("hyscribe-test");
    assert_eq!(name.len(), 24);
    assert!(name.starts_with("hsx_"));
    let hex = name.trim_start_matches("hsx_");
    assert!(
        hex.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    );
    assert_eq!(accounts.name("hyscribe-test"), name);
    assert_ne!(accounts.name("other"), name);
    let other = |config: Database| Accounts {
        pool: accounts.pool.clone(),
        config,
        host: accounts.host.clone(),
        mariadb: accounts.mariadb,
        secure: accounts.secure,
        pools: Mutex::default(),
    };
    let database = other(Database {
        name: "wordpress_saves".into(),
        ..root()
    });
    assert_ne!(database.name("hyscribe-test"), name);
    let prefix = other(Database {
        prefix: hyscribe_config::Prefix::new("site2_").unwrap(),
        ..root()
    });
    assert_ne!(prefix.name("hyscribe-test"), name);
    let posts = names(&["posts"]);
    let password = "a-password-never-shown";
    accounts
        .grant("shown", drawn(password), granted(&[], &posts, &[]))
        .await
        .unwrap();
    assert!(!format!("{accounts:?}").contains(password));
    accounts.remove("shown").await.unwrap();
}

/// Without `[database] personal`, the commenters' email, address and
/// browser and the posts' passwords are refused at the server, read or
/// written; with it, they are read.
#[tokio::test(flavor = "multi_thread")]
async fn personal_columns_need_the_personal_grant() {
    let _server = SERVER.lock().await;
    let accounts = rooted().await;
    let (comments, posts) = (names(&["comments"]), names(&["posts"]));
    let without = granted(&[], &comments, &posts);
    accounts
        .grant("plain", drawn("plain-drawn"), without)
        .await
        .unwrap();
    let db = accounts.db("plain").unwrap();
    for sql in [
        "SELECT comment_author_email FROM wp_comments",
        "SELECT comment_author_IP FROM wp_comments",
        "SELECT comment_agent FROM wp_comments",
        "SELECT * FROM wp_comments",
        "SELECT post_password FROM wp_posts",
        "UPDATE wp_posts SET post_title = post_password WHERE ID = 0",
    ] {
        assert!(refused(&db, sql).await, "{sql}");
    }
    let read = unchecked(
        &db,
        "SELECT comment_author FROM wp_comments WHERE comment_ID = 1",
    );
    assert_eq!(
        read.await.unwrap().rows,
        [[Some(b"A WordPress Commenter".to_vec())]]
    );
    let written = "UPDATE wp_posts SET post_title = post_title WHERE ID = 0";
    assert_eq!(unchecked(&db, written).await.unwrap().rows_affected, 0);
    let with = Granted {
        personal: true,
        ..without
    };
    accounts
        .grant("plain", drawn("plain-drawn"), with)
        .await
        .unwrap();
    let db = accounts.db("plain").unwrap();
    let email = unchecked(
        &db,
        "SELECT comment_author_email FROM wp_comments WHERE comment_ID = 1",
    );
    assert_eq!(
        email.await.unwrap().rows,
        [[Some(b"wapuu@wordpress.example".to_vec())]]
    );
    accounts.remove("plain").await.unwrap();
}

/// Two slow statements fill an account's pool of two; each is still killed
/// at its time from the account's watchdog connection, which matters on
/// MySQL, where no server limit ends them.
#[tokio::test(flavor = "multi_thread")]
async fn a_full_pool_s_statements_are_killed_at_their_time() {
    let _server = SERVER.lock().await;
    let accounts = rooted().await;
    let posts = names(&["posts"]);
    accounts
        .grant("full", drawn("full-drawn"), granted(&[], &posts, &[]))
        .await
        .unwrap();
    let db = accounts.db("full").unwrap();
    let bounds = Bounds {
        time: Duration::from_millis(300),
        ..BOUNDS
    };
    let sleep = Parts {
        sql: "SELECT SLEEP(20)",
        typed: None,
        params: &[],
        checked: None,
        by: None,
    };
    let slow = || db.unchecked(sleep, bounds);
    let began = std::time::Instant::now();
    let (first, second) = tokio::join!(slow(), slow());
    assert_eq!(
        (first, second),
        (Err(Unanswered::TimedOut), Err(Unanswered::TimedOut))
    );
    let name = accounts.name("full");
    let running = "SELECT COUNT(*) FROM information_schema.PROCESSLIST \
         WHERE USER = ? AND INFO LIKE 'SELECT SLEEP%'";
    let mut left = 1;
    for _ in 0..20 {
        let count = sqlx::query_scalar::<_, i64>(running).bind(&name);
        left = count.fetch_one(&accounts.pool).await.unwrap();
        if left == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(left, 0);
    assert!(
        began.elapsed() < Duration::from_secs(5),
        "{:?}",
        began.elapsed()
    );
    accounts.remove("full").await.unwrap();
}

/// The server's password policy (MySQL's `validate_password`, MariaDB's
/// `simple_password_check`, each refused by the other engine) takes the
/// passwords drawn, and the general log holds none of them.
#[tokio::test(flavor = "multi_thread")]
async fn passwords_meet_the_policy_and_stay_out_of_the_general_log() {
    let _server = SERVER.lock().await;
    let accounts = rooted().await;
    let quietly = async |sql: &str| {
        let sql = sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_string()));
        let _ = accounts.pool.execute(sql).await;
    };
    let output = "SELECT @@GLOBAL.log_output";
    let output: String = sqlx::query_scalar(output)
        .fetch_one(&accounts.pool)
        .await
        .unwrap();
    quietly("INSTALL COMPONENT 'file://component_validate_password'").await;
    quietly("INSTALL SONAME 'simple_password_check'").await;
    as_root(
        &accounts,
        "SET GLOBAL log_output = 'TABLE'; SET GLOBAL general_log = 1",
    )
    .await;
    let posts = names(&["posts"]);
    let password = "logged0nowhere";
    let made = accounts
        .grant("policed", drawn(password), granted(&[], &posts, &[]))
        .await;
    // Off before the count, whose own text names the password.
    as_root(&accounts, "SET GLOBAL general_log = 0").await;
    let logged = "SELECT COUNT(*) FROM mysql.general_log WHERE argument LIKE ?";
    let logged = sqlx::query_scalar::<_, i64>(logged).bind(format!("%{password}%"));
    let logged = logged.fetch_one(&accounts.pool).await.unwrap();
    let restore = format!("SET GLOBAL log_output = '{output}'; TRUNCATE mysql.general_log");
    as_root(&accounts, &restore).await;
    quietly("UNINSTALL COMPONENT 'file://component_validate_password'").await;
    quietly("UNINSTALL SONAME 'simple_password_check'").await;
    // MariaDB's strict password validation refuses a hash it cannot check.
    assert_eq!(made.is_ok(), !accounts.mariadb, "{made:?}");
    assert_eq!(logged, 0);
    accounts.remove("policed").await.unwrap();
    // The password itself, as MySQL is sent it, makes an account on MariaDB too.
    let plain = Accounts {
        pool: accounts.pool.clone(),
        config: root(),
        host: accounts.host.clone(),
        mariadb: false,
        secure: accounts.secure,
        pools: Mutex::default(),
    };
    plain
        .grant("sent", drawn("sent-drawn"), granted(&[], &posts, &[]))
        .await
        .unwrap();
    assert!(
        unchecked(&plain.db("sent").unwrap(), "SELECT ID FROM wp_posts")
            .await
            .is_ok()
    );
    // A quote in a password (MySQL's) or a host part is refused, not sent.
    let quoted = plain
        .grant("quoted", drawn("it's"), granted(&[], &posts, &[]))
        .await;
    assert!(quoted.is_err());
    plain.remove("sent").await.unwrap();
    let elsewhere = Accounts {
        host: "it's".into(),
        ..plain
    };
    let quoted = elsewhere
        .grant("quoted", drawn("quoted-drawn"), granted(&[], &posts, &[]))
        .await;
    assert!(quoted.is_err());
    assert!(!exists(&accounts, &accounts.name("quoted")).await);
}

/// The row scoped tables are never granted, read or written, whatever the
/// grant lists: a grant cannot hold their rows to a scope. An extension
/// granted nothing else has no account at all.
#[tokio::test(flavor = "multi_thread")]
async fn row_scoped_tables_are_never_granted() {
    let _server = SERVER.lock().await;
    let accounts = rooted().await;
    let scoped = names(&[
        "options",
        "postmeta",
        "termmeta",
        "commentmeta",
        "usermeta",
        "users",
    ]);
    let comments = [scoped.clone(), names(&["comments"])].concat();
    let read = granted(&scoped, &comments, &scoped);
    accounts
        .grant("scoped", drawn("scoped-drawn"), read)
        .await
        .unwrap();
    let db = accounts.db("scoped").unwrap();
    for table in &scoped {
        assert!(
            refused(&db, &format!("SELECT * FROM wp_{table}")).await,
            "{table}"
        );
        let update = format!("UPDATE wp_{table} SET {} = {0} WHERE 1 = 0", key(table));
        assert!(refused(&db, &update).await, "{table}");
    }
    // Nor `posts`' authors, which a scope of `users` reads as the main account.
    assert!(refused(&db, "SELECT post_author FROM wp_posts").await);
    let read = unchecked(
        &db,
        "SELECT comment_ID FROM wp_comments WHERE comment_ID = 1",
    );
    assert_eq!(read.await.unwrap().rows, [[Some(b"1".to_vec())]]);
    let only = granted(&[], &scoped, &[]);
    accounts
        .grant("scoped", drawn("scoped-drawn"), only)
        .await
        .unwrap();
    assert!(accounts.db("scoped").is_none());
    assert!(!exists(&accounts, &accounts.name("scoped")).await);
}

/// A column each row scoped table has.
fn key(table: &str) -> &'static str {
    match table {
        "options" => "option_name",
        "users" => "ID",
        _ => "meta_key",
    }
}

/// MySQL is never sent a password in clear: without TLS or a local socket
/// no account is made. MariaDB, sent a hash, is not held to it, but a
/// password check plugin there refuses the hash, and the probe says so.
#[tokio::test(flavor = "multi_thread")]
async fn accounts_need_a_safe_way_to_their_password() {
    let _server = SERVER.lock().await;
    let accounts = rooted().await;
    let posts = names(&["posts"]);
    let open = Accounts {
        pool: accounts.pool.clone(),
        config: root(),
        host: accounts.host.clone(),
        mariadb: false,
        secure: false,
        pools: Mutex::default(),
    };
    let sent = open
        .grant("open", drawn("open-drawn"), granted(&[], &posts, &[]))
        .await;
    assert!(
        sent.unwrap_err()
            .to_string()
            .contains("neither TLS nor a local socket")
    );
    assert!(!exists(&accounts, &accounts.name("open")).await);
    let why = open.logging_in(drawn("probe")).await.err().unwrap();
    assert!(
        why.starts_with("an account it makes cannot log in: "),
        "{why}"
    );
    let quietly = async |sql: &str| {
        let sql = sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_string()));
        let _ = accounts.pool.execute(sql).await;
    };
    quietly("INSTALL SONAME 'simple_password_check'").await;
    let checked = rooted().await.logging_in(drawn("probe")).await;
    quietly("UNINSTALL SONAME 'simple_password_check'").await;
    let why = checked.err().unwrap_or_default();
    assert_eq!(
        why.starts_with("MariaDB's password check plugin"),
        accounts.mariadb,
        "{why}"
    );
}

/// The accounts a site that runs without them still has on the server.
#[tokio::test(flavor = "multi_thread")]
async fn left_accounts_name_what_the_server_still_has() {
    let _server = SERVER.lock().await;
    let accounts = rooted().await;
    let config = root();
    let main = writer(&config).await;
    let ids = names(&["left-one", "left-two"]);
    assert_eq!(main.left_accounts(&config, &ids).await, Ok(vec![]));
    assert_eq!(main.left_accounts(&config, &[]).await, Ok(vec![]));
    let posts = names(&["posts"]);
    let grant = accounts.grant("left-two", drawn("a-password"), granted(&[], &posts, &[]));
    grant.await.unwrap();
    let found = main.left_accounts(&config, &ids).await;
    assert_eq!(found, Ok(vec![accounts.name("left-two")]));
    accounts.remove("left-two").await.unwrap();
    assert_eq!(main.left_accounts(&config, &ids).await, Ok(vec![]));
    // The users the server holds cannot be read: the answer is the count asked.
    main.pool.close().await;
    assert_eq!(main.left_accounts(&config, &ids).await, Err(2));
}
