// SPDX-License-Identifier: AGPL-3.0-or-later

//! Extensions' accounts on the fixture's server, made as its root, which may
//! make them; each test drops the accounts and users it made.

use std::collections::BTreeSet;
use std::time::Duration;

use hyscribe_config::Mode;
use hyscribe_sqlcheck::{Answer, Bounds, Policy, Prepared, Unanswered, check};

use super::*;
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

/// `sql` as the account answers it, the checker passed by.
async fn unchecked(db: &Db, sql: &str) -> Result<Answer, Unanswered> {
    db.unchecked((sql, &[]), BOUNDS).await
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
    let admin = rooted().await;
    let fixture = fixture_config();
    let wordpress = writer(&fixture).await.accounts(&fixture).await;
    assert!(wordpress.is_none());
    as_root(
        &admin,
        "CREATE USER hs_t_nogrant@'%' IDENTIFIED BY 'x'; \
         GRANT CREATE USER ON *.* TO hs_t_nogrant@'%'; \
         GRANT ALL ON wordpress.* TO hs_t_nogrant@'%'; \
         CREATE USER hs_t_nocreate@'%' IDENTIFIED BY 'x'; \
         GRANT ALL ON wordpress.* TO hs_t_nocreate@'%' WITH GRANT OPTION; \
         CREATE USER hs_t_may@'%' IDENTIFIED BY 'x'; \
         GRANT CREATE USER ON *.* TO hs_t_may@'%'; \
         GRANT SELECT, INSERT, UPDATE, DELETE ON wordpress.* TO hs_t_may@'%' WITH GRANT OPTION",
    )
    .await;
    let detected = async |user: &str| {
        let config = Database {
            user: user.into(),
            password: secret("x"),
            ..fixture_config()
        };
        writer(&config).await.accounts(&config).await
    };
    assert!(detected("hs_t_nogrant").await.is_none());
    assert!(detected("hs_t_nocreate").await.is_none());
    let may = detected("hs_t_may").await.unwrap();
    assert_eq!(may.host, "%");
    as_root(
        &admin,
        "DROP USER hs_t_nogrant@'%', hs_t_nocreate@'%', hs_t_may@'%'",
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
    let accounts = rooted().await;
    let (own, read) = (names(&["hsx_own"]), names(&["posts", "users", "hsx_later"]));
    let granted = accounts
        .grant("proof", Ok("p1".to_string()), (&own, &read, &[]))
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
    let users = [
        "ID",
        "display_name",
        "user_login",
        "user_nicename",
        "user_registered",
        "user_url",
    ];
    let mut expected: Vec<String> = ["CREATE", "DELETE", "INSERT", "SELECT", "UPDATE"]
        .map(|privilege| format!("wp_hsx_own {privilege}"))
        .into();
    expected.push("wp_posts SELECT".into());
    expected.extend(users.map(|column| format!("wp_users.{column} SELECT")));
    assert_eq!(listed, expected);
    let db = accounts.db("proof").unwrap();
    let count = unchecked(&db, "SELECT COUNT(*) > 0 FROM wp_posts").await;
    assert_eq!(count.unwrap().rows, [[Some(b"1".to_vec())]]);
    let user = unchecked(&db, "SELECT ID, user_login FROM wp_users WHERE ID = 1").await;
    let user = user.unwrap().rows;
    assert_eq!(user, [[Some(b"1".to_vec()), Some(b"admin".to_vec())]]);
    for sql in [
        "SELECT user_pass FROM wp_users",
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
    };
    let sql = "SELECT post_title FROM wp_posts WHERE ID = 1";
    let checked = check(policy, &Prepared::raw(sql).unwrap()).unwrap();
    let title = db.extension(&checked, BOUNDS).await.unwrap().rows;
    assert_eq!(title, [[Some(b"Hello world!".to_vec())]]);
    accounts.remove("proof").await.unwrap();
    assert!(!exists(&accounts, &name).await);
}

/// Made at activation and at every start with a new password, made again
/// for a changed grant, dropped at deactivation; the pool it replaced is
/// closed and the old password no longer logs in.
#[tokio::test(flavor = "multi_thread")]
async fn accounts_follow_activation_approval_deactivation_and_restarts() {
    let accounts = rooted().await;
    let name = accounts.name("life");
    let posts = names(&["posts"]);
    let update = "UPDATE wp_posts SET post_title = post_title WHERE ID = 0";
    accounts
        .grant("life", Ok("p1".to_string()), (&[], &posts, &[]))
        .await
        .unwrap();
    assert!(exists(&accounts, &name).await);
    let first = accounts.db("life").unwrap();
    assert!(refused(&first, update).await);
    assert_eq!(first.pool.options().get_max_connections(), 2);
    let idle = first.pool.options().get_idle_timeout();
    assert_eq!(idle, Some(Duration::from_secs(60)));
    // A changed grant, approved.
    accounts
        .grant("life", Ok("p2".to_string()), (&[], &[], &posts))
        .await
        .unwrap();
    let second = accounts.db("life").unwrap();
    assert_eq!(unchecked(&second, update).await.unwrap().rows_affected, 0);
    assert!(first.pool.is_closed());
    // A restart makes it again with a password of its own.
    let restarted = rooted().await;
    restarted
        .grant("life", Ok("p3".to_string()), (&[], &posts, &[]))
        .await
        .unwrap();
    let old = Database {
        user: name.clone(),
        password: secret("p2"),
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
    let accounts = rooted().await;
    let long = names(&[&"x".repeat(70)]);
    let failed = accounts
        .grant("fails", Ok("p".to_string()), (&[], &long, &[]))
        .await;
    assert!(failed.is_err());
    assert!(accounts.db("fails").is_none());
    assert!(!exists(&accounts, &accounts.name("fails")).await);
    let unreachable = Accounts {
        pool: accounts.pool.clone(),
        config: Database { port: 1, ..root() },
        host: accounts.host.clone(),
        pools: Mutex::default(),
    };
    let posts = names(&["posts"]);
    let refused = unreachable
        .grant("unreached", Ok("p".to_string()), (&[], &posts, &[]))
        .await;
    assert!(refused.is_err());
    assert!(!exists(&accounts, &accounts.name("unreached")).await);
    let undrawn = Err(std::io::Error::other("no randomness"));
    let undrawn = accounts.grant("undrawn", undrawn, (&[], &posts, &[])).await;
    assert_eq!(undrawn.unwrap_err().to_string(), "no randomness");
    let mut conn = accounts.pool.acquire().await.unwrap();
    let unbound = accounts
        .account(&mut conn, DROP, &["one".to_string()])
        .await;
    assert!(unbound.is_err());
    let _ = sqlx::Connection::close(conn.detach()).await;
    assert_eq!(number(&sqlx::Error::PoolClosed), None);
    assert!(unreachable.logging_in(Ok("p".into())).await.is_none());
    let probed = rooted().await.logging_in(Ok("p".into())).await.unwrap();
    assert!(!exists(&probed, &probed.name("")).await);
    let closed = rooted().await;
    closed.pool.close().await;
    assert!(closed.remove("fails").await.is_err());
}

/// Names differ by site and extension and never show a password.
#[tokio::test(flavor = "multi_thread")]
async fn names_are_the_site_s_and_the_extension_s() {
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
        .grant("shown", Ok(password.to_string()), (&[], &posts, &[]))
        .await
        .unwrap();
    assert!(!format!("{accounts:?}").contains(password));
    accounts.remove("shown").await.unwrap();
}
