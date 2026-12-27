// SPDX-License-Identifier: AGPL-3.0-or-later

//! The policy the tests check against, and the closed alphabet.

use std::collections::BTreeSet;

use crate::{CheckedStatement, Kind, Policy, Prepared, Refused, Scopes, Shown, check};

fn names(list: &[&str]) -> BTreeSet<String> {
    list.iter().map(|name| (*name).to_owned()).collect()
}

/// Checks `query`, asserting the closed alphabet of what it prints.
pub fn run_prepared(
    query: &Prepared,
    personal: bool,
) -> Result<(Kind, String, Vec<String>), Refused> {
    run_scoped(query, personal, &scopes())
}

/// The scopes of an extension granted the options `blogname` and `ext`
/// (writing `ext`), the meta keys `_ext` and `_ext_*` (`_seen` read only),
/// sign in names, and the users the site shows its visitors.
pub fn scopes() -> Scopes {
    Scopes {
        options_read: names(&["blogname", "ext", "auth_key"]),
        options_write: names(&["ext", "AUTH_KEY"]),
        meta_read: names(&["_ext", "_ext_*", "_seen", "wp_*"]),
        meta_write: names(&["_ext", "_ext_*"]),
        logins: true,
        users: Shown::Authors(0),
    }
}

/// [`run_prepared`] with `scopes`.
pub fn run_scoped(
    query: &Prepared,
    personal: bool,
    scopes: &Scopes,
) -> Result<(Kind, String, Vec<String>), Refused> {
    run_checked(query, personal, scopes).map(|checked| {
        let (sql, params) = (checked.sql().to_owned(), checked.params().to_vec());
        (checked.kind(), sql, params)
    })
}

/// The statement [`run_scoped`] tells of.
pub fn run_checked(
    query: &Prepared,
    personal: bool,
    scopes: &Scopes,
) -> Result<CheckedStatement, Refused> {
    let own = names(&["log", "log_meta", "c d"]);
    let read = names(&[
        "posts", "comments", "terms", "other", "users", "usermeta", "2_posts", "a b",
    ]);
    let write = names(&[
        "shared",
        "links",
        "hyscribe_state",
        "posts",
        "options",
        "postmeta",
        "commentmeta",
        "termmeta",
        "users",
        "usermeta",
    ]);
    let policy = Policy {
        prefix: "wp_",
        own: &own,
        read: &read,
        write: &write,
        personal,
        scopes,
    };
    let checked = check(policy, query)?;
    let typed = checked.typed().map(|typed| (typed, checked.typed_params()));
    for (sql, params) in std::iter::once((checked.sql(), checked.params())).chain(typed) {
        closed_alphabet(sql);
        assert_eq!(sql.matches('?').count(), params.len());
        assert_eq!(params.concat(), checked.params().concat());
    }
    Ok(checked)
}

pub fn run(sql: &str, personal: bool) -> Result<(Kind, String, Vec<String>), Refused> {
    run_prepared(&Prepared::raw(sql)?, personal)
}

/// The printed text: keywords, backticked names, digits, operators,
/// parentheses, commas and `?`; no quote, backslash, comment or byte above
/// 127.
pub fn closed_alphabet(sql: &str) {
    assert!(
        sql.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" `_$(),.?*=<>+-/%&|^".contains(&b)),
        "{sql}"
    );
    assert!(!sql.contains("--") && !sql.contains("/*"), "{sql}");
}

pub fn not_allowed(what: &str) -> Refused {
    Refused::NotAllowed(what.to_owned())
}
