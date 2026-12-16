// SPDX-License-Identifier: AGPL-3.0-or-later

//! `hyscribe install` over `wordpress_saves`, the scratch database: the
//! rows it writes are the wizard's, and a password is shown nowhere.

use super::*;
use crate::tests::{SAVES, empty_saves, saves_value};
use sqlx::{Connection as _, Row as _};
use std::path::PathBuf;

/// 2023-11-14 22:13:20 UTC.
const NOW: i64 = 1_700_000_000;
const PASSWORD: &str = "pw-never-shown-9f3";

fn scratch() -> hyscribe_config::Database {
    hyscribe_config::Database {
        name: "wordpress_saves".into(),
        ..hyscribe_testkit::fixture_database()
    }
}

/// What a platform gives: the database as a URL, and the install's keys.
fn platform(extra: &[(&str, &str)]) -> HashMap<String, String> {
    let db = scratch();
    let url = format!(
        "mysql://{}:{}@{}:{}/{}",
        db.user,
        db.password.expose(),
        db.host,
        db.port,
        db.name
    );
    let salts = hyscribe_config::SALT_KEYS.map(|key| (key, "a-salt-for-tests"));
    let mut env: HashMap<String, String> = [
        ("DATABASE_URL", url.as_str()),
        ("MODE", "primary"),
        ("WP_HOME", "https://example.org/blog"),
        ("INSTALL_SITE_TITLE", "My <Site>"),
        ("INSTALL_ADMIN_USER", "owner"),
        ("INSTALL_ADMIN_EMAIL", "owner@example.org"),
        ("INSTALL_ADMIN_PASSWORD", PASSWORD),
    ]
    .iter()
    .chain(&salts)
    .chain(extra)
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    env.retain(|_, value| !value.is_empty());
    env
}

fn home() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

type Rows = Vec<(String, Vec<Vec<Option<String>>>)>;

/// Every table of the scratch database with every row, the password hash
/// masked: its salt differs from one install to the next.
async fn dump() -> Rows {
    let db = scratch();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose())
        .charset("utf8mb4");
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let names = sqlx::raw_sql(
        "SELECT TABLE_NAME AS name FROM information_schema.TABLES \
         WHERE TABLE_SCHEMA = DATABASE() ORDER BY TABLE_NAME",
    )
    .fetch_all(&mut conn)
    .await
    .unwrap();
    let mut tables = Vec::new();
    for name in names {
        let name = String::from_utf8(name.get::<Vec<u8>, _>("name")).unwrap();
        let sql = format!("SELECT * FROM {name} ORDER BY 1, 2");
        let rows = sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
            .fetch_all(&mut conn)
            .await
            .unwrap();
        let rows = rows
            .iter()
            .map(|row| {
                (0..row.len())
                    .map(|i| {
                        let value = row.try_get_unchecked::<Option<Vec<u8>>, _>(i).unwrap();
                        let value = value.map(|bytes| String::from_utf8(bytes).unwrap());
                        value.map(|v| {
                            if v.starts_with("$wp$2y$12$") {
                                "%password%".into()
                            } else {
                                v
                            }
                        })
                    })
                    .collect()
            })
            .collect();
        tables.push((name, rows));
    }
    conn.close().await.unwrap();
    tables
}

fn block<T>(future: impl std::future::Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(future)
}

fn dumped() -> Rows {
    block(dump())
}

fn guard() -> std::sync::MutexGuard<'static, ()> {
    SAVES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The command writes the rows the wizard's install writes, from the same
/// answers at the same time.
#[test]
fn the_command_writes_what_the_wizard_writes() {
    let _one = guard();
    empty_saves();
    let said = run(home().path(), &platform(&[]), false, NOW).unwrap();
    assert_eq!(
        said,
        "Installed the site's 12 tables and first content in wordpress_saves\n"
    );
    let by_command = dumped();
    assert_eq!(by_command.len(), 12);

    empty_saves();
    let answers = Answers {
        title: "My <Site>",
        login: "owner",
        password: PASSWORD,
        repeat: PASSWORD,
        email: "owner@example.org",
        public: true,
        home: "https://example.org/blog",
    };
    block(Plan::new(&answers, NOW).unwrap().install(&scratch())).unwrap();
    let by_wizard = dumped();
    assert_eq!(by_command, by_wizard);
    let users = by_wizard
        .iter()
        .find(|(name, _)| name == "wp_users")
        .unwrap();
    assert_eq!(users.1[0][1].as_deref(), Some("owner"));
    assert_eq!(users.1[0][2].as_deref(), Some("%password%"));
    empty_saves();
}

#[test]
fn the_password_works_and_is_not_printed() {
    let _one = guard();
    empty_saves();
    let said = run(
        home().path(),
        &platform(&[("INSTALL_SITE_PUBLIC", "off")]),
        false,
        crate::setup::now(),
    )
    .unwrap();
    assert!(!said.contains(PASSWORD), "{said}");
    let hash = block(saves_value("SELECT user_pass FROM wp_users")).unwrap();
    assert!(hyscribe_auth::check_password(
        PASSWORD.as_bytes(),
        hash.as_bytes()
    ));
    let public = block(saves_value(
        "SELECT option_value FROM wp_options WHERE option_name = 'blog_public'",
    ));
    assert_eq!(public.as_deref(), Some("0"));
    empty_saves();
}

/// With `--if-missing` a second run changes nothing and needs no install
/// keys; without it, an existing site is refused.
#[test]
fn an_existing_install_is_left_alone() {
    let _one = guard();
    empty_saves();
    run(home().path(), &platform(&[]), true, NOW).unwrap();
    let before = dumped();
    let only_the_database: HashMap<String, String> = platform(&[])
        .into_iter()
        .filter(|(key, _)| {
            key == "DATABASE_URL"
                || key == "MODE"
                || key.ends_with("_KEY")
                || key.ends_with("_SALT")
        })
        .collect();
    let said = run(home().path(), &only_the_database, true, NOW).unwrap();
    assert_eq!(
        said,
        "wordpress_saves already holds a WordPress install: nothing to do\n"
    );
    assert_eq!(dumped(), before);
    let refused = run(home().path(), &platform(&[]), false, NOW).unwrap_err();
    assert!(
        refused.contains("already has tables with the prefix wp_"),
        "{refused}"
    );
    assert!(!refused.contains(PASSWORD), "{refused}");
    assert_eq!(dumped(), before);
    empty_saves();
}

/// A database with some of the prefix's tables is not an install, so it is
/// refused, not skipped.
#[test]
fn a_partial_database_is_refused_with_if_missing() {
    let _one = guard();
    empty_saves();
    crate::tests::saves_with(&[]);
    block(async {
        let db = scratch();
        let options = sqlx::mysql::MySqlConnectOptions::new()
            .host(&db.host)
            .port(db.port)
            .database(&db.name)
            .username(&db.user)
            .password(db.password.expose());
        let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
        sqlx::raw_sql("DROP TABLE wp_options")
            .execute(&mut conn)
            .await
            .unwrap();
    });
    let refused = run(home().path(), &platform(&[]), true, NOW).unwrap_err();
    assert!(
        refused.contains("already has tables with the prefix wp_"),
        "{refused}"
    );
    empty_saves();
}

#[test]
fn what_is_missing_or_wrong_is_named_and_nothing_is_made() {
    let _one = guard();
    empty_saves();
    let without = |key: &str| {
        let mut env = platform(&[]);
        env.remove(key);
        run(home().path(), &env, false, NOW).unwrap_err()
    };
    for key in [
        "INSTALL_ADMIN_USER",
        "INSTALL_ADMIN_EMAIL",
        "INSTALL_ADMIN_PASSWORD",
        "WP_HOME",
    ] {
        assert_eq!(without(key), format!("{key} is not set"));
    }
    let wrong =
        |change: (&str, &str)| run(home().path(), &platform(&[change]), false, NOW).unwrap_err();
    assert_eq!(
        wrong(("INSTALL_ADMIN_EMAIL", "not-an-address")),
        "Sorry, that is not a valid email address. Email addresses look like username@example.com."
    );
    assert!(wrong(("WP_HOME", "ftp://example.org")).starts_with("The site address must be a URL"));
    assert_eq!(
        wrong(("INSTALL_SITE_PUBLIC", "perhaps")),
        "INSTALL_SITE_PUBLIC is invalid: must be true or false"
    );
    for mode in ["shadow", ""] {
        assert_eq!(
            wrong(("MODE", mode)),
            "a new site is written to: set MODE=primary"
        );
    }
    let url = wrong(("DATABASE_URL", "postgres://u:hunter2@db/x"));
    assert_eq!(
        url,
        "DATABASE_URL is invalid: the scheme must be mysql or mariadb"
    );
    assert!(dumped().is_empty());
}

/// Missing keys and salts are named, never their values, and nothing is made.
#[test]
fn the_salts_must_come_from_the_environment() {
    let _one = guard();
    empty_saves();
    let mut env = platform(&[]);
    env.remove("NONCE_SALT");
    env.insert("AUTH_KEY".into(), String::new());
    for if_missing in [true, false] {
        let refused = run(home().path(), &env, if_missing, NOW).unwrap_err();
        assert_eq!(
            refused,
            "set the keys and salts in the environment, HyScribe does not make them: \
             AUTH_KEY, NONCE_SALT not set"
        );
    }
    assert!(dumped().is_empty());
}

#[test]
fn no_configuration_and_no_database_are_errors() {
    let none = run(home().path(), &HashMap::new(), true, NOW).unwrap_err();
    assert!(
        none.starts_with("no configuration: set DATABASE_URL"),
        "{none}"
    );
    let partial: HashMap<String, String> = [("DB_NAME".to_string(), "x".to_string())].into();
    assert_eq!(
        run(home().path(), &partial, true, NOW).unwrap_err(),
        "DB_USER is not set"
    );
    let mut env = platform(&[]);
    env.insert(
        "DATABASE_URL".into(),
        "mysql://wp:hunter2@127.0.0.1:1/x".into(),
    );
    for if_missing in [true, false] {
        let down = run(home().path(), &env, if_missing, NOW).unwrap_err();
        assert!(!down.is_empty());
        assert!(
            !down.contains("hunter2") && !down.contains(PASSWORD),
            "{down}"
        );
    }
}

#[test]
fn the_command_line_runs_it() {
    let _one = guard();
    empty_saves();
    let env: Vec<(String, String)> = platform(&[]).into_iter().collect();
    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let home = home();
    let ran = crate::tests::run_with(&["install", "--if-missing"], &env, home.path());
    assert_eq!(ran.code, 0, "{}", ran.err);
    assert!(
        ran.out.starts_with("Installed the site's 12 tables"),
        "{}",
        ran.out
    );
    let again = crate::tests::run_with(&["install", "--if-missing"], &env, home.path());
    assert_eq!((again.code, again.err.as_str()), (0, ""));
    assert!(again.out.contains("nothing to do"), "{}", again.out);
    let refused = crate::tests::run_with(&["install"], &env, home.path());
    assert_eq!(refused.code, 1);
    assert!(!refused.err.contains(PASSWORD), "{}", refused.err);
    let root = crate::tests::run_as(
        &["install"],
        platform(&[]),
        home.path(),
        0,
        (PathBuf::from("/bin/false"), Vec::new()),
    );
    assert_eq!(root.code, 1);
    empty_saves();
}
