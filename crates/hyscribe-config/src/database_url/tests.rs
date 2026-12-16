// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

fn keys(url: &str) -> Vec<(&'static str, String)> {
    parse(url).unwrap()
}

fn refusal(url: &str) -> String {
    let err = parse(url).unwrap_err();
    assert!(
        matches!(&err, ConfigError::Invalid { key, .. } if *key == "DATABASE_URL"),
        "{err:?}"
    );
    err.to_string()
}

#[test]
fn a_url_gives_the_database_keys() {
    let url = "mysql://wp:s3cret@db.internal:3307/blog?ssl-mode=REQUIRED";
    assert_eq!(
        keys(url),
        [
            ("DB_HOST", "db.internal".to_string()),
            ("DB_NAME", "blog".into()),
            ("DB_USER", "wp".into()),
            ("DB_PASSWORD", "s3cret".into()),
            ("DB_PORT", "3307".into()),
            ("DB_SSL_MODE", "required".into()),
        ]
    );
}

#[test]
fn the_port_the_password_and_the_mode_may_be_left_out() {
    assert_eq!(
        keys("MariaDB://wp@db/blog"),
        [
            ("DB_HOST", "db".to_string()),
            ("DB_NAME", "blog".into()),
            ("DB_USER", "wp".into()),
            ("DB_PASSWORD", String::new()),
        ]
    );
}

#[test]
fn user_and_password_are_percent_decoded() {
    let found = keys("mysql://a%40b:p%3Aw%2Fd%25@db/blog");
    assert_eq!(found[2], ("DB_USER", "a@b".to_string()));
    assert_eq!(found[3], ("DB_PASSWORD", "p:w/d%".to_string()));
    // The last `@` ends the user information.
    assert_eq!(keys("mysql://u:p@ss@db/x")[3].1, "p@ss");
    // Non-ASCII text comes through as UTF-8.
    assert_eq!(keys("mysql://u:%C3%A9@db/x")[3].1, "\u{e9}");
}

#[test]
fn an_ipv6_host_loses_its_brackets() {
    assert_eq!(keys("mysql://u@[::1]:3306/x")[0].1, "::1");
    assert_eq!(keys("mysql://u@[::1]/x")[0].1, "::1");
}

#[test]
fn ssl_modes_take_the_clients_spellings() {
    let mode = |query: &str| {
        let found = keys(&format!("mysql://u@db/x?{query}"));
        found.into_iter().find(|(key, _)| *key == "DB_SSL_MODE")
    };
    assert_eq!(mode("SSL_MODE=VERIFY_CA").unwrap().1, "verify-ca");
    assert_eq!(
        mode("a=b&sslmode=verify-identity").unwrap().1,
        "verify-identity"
    );
    assert_eq!(mode("ssl-mode=preferred").unwrap().1, "preferred");
    assert_eq!(mode("charset=utf8mb4&flag"), None);
}

#[test]
fn a_url_is_refused_without_its_value_in_the_message() {
    let secret = "hunter2-the-password";
    let urls = [
        format!("postgres://u:{secret}@db/x"),
        format!("u:{secret}@db/x"),
        format!("mysql://u:{secret}@/x"),
        format!("mysql://u:{secret}@db/"),
        format!("mysql://u:{secret}@db"),
        format!("mysql://u:{secret}@db/x/y"),
        format!("mysql://u:{secret}@db:/x"),
        format!("mysql://u:{secret}@[::1/x"),
        format!("mysql://u:{secret}@[::1]3306/x"),
        format!("mysql://u:{secret}@db/x?ssl-mode=disabled"),
        format!("mysql://u:{secret}%zz@db/x"),
        format!("mysql://u:{secret}%2@db/x"),
        format!("mysql://u:{secret}%+f@db/x"),
        format!("mysql://u:{secret}%ff@db/x"),
        format!("mysql://u%zz:{secret}@db/x"),
        format!("mysql://u:{secret}@db/x%zz"),
    ];
    for url in urls {
        let message = refusal(&url);
        assert!(!message.contains(secret), "{message}");
        assert!(
            message.starts_with("DATABASE_URL is invalid: "),
            "{message}"
        );
    }
    assert_eq!(
        refusal("postgres://u@db/x"),
        "DATABASE_URL is invalid: the scheme must be mysql or mariadb"
    );
}

#[test]
fn an_explicit_key_wins_over_the_url() {
    let mut values: HashMap<String, String> = [("DB_HOST", "explicit"), ("DB_USER", "")]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    apply(&mut values, "mysql://urluser:pw@urlhost:3307/urldb").unwrap();
    assert_eq!(values["DB_HOST"], "explicit");
    // An empty key is not set.
    assert_eq!(values["DB_USER"], "urluser");
    assert_eq!(values["DB_NAME"], "urldb");
    assert_eq!(values["DB_PORT"], "3307");
    assert!(apply(&mut values, "nonsense").is_err());
}
