// SPDX-License-Identifier: AGPL-3.0-or-later

//! The policy the tests check against, and the closed alphabet.

use std::collections::BTreeSet;

use crate::{Kind, Policy, Prepared, Refused, check};

fn names(list: &[&str]) -> BTreeSet<String> {
    list.iter().map(|name| (*name).to_owned()).collect()
}

/// Checks `query`, asserting the closed alphabet of what it prints.
pub fn run_prepared(
    query: &Prepared,
    personal: bool,
) -> Result<(Kind, String, Vec<String>), Refused> {
    let own = names(&["log", "log_meta", "c d"]);
    let read = names(&[
        "posts", "comments", "terms", "other", "options", "users", "2_posts", "a b",
    ]);
    let write = names(&["shared", "links", "hyscribe_state"]);
    let policy = Policy {
        prefix: "wp_",
        own: &own,
        read: &read,
        write: &write,
        personal,
    };
    let checked = check(policy, query)?;
    closed_alphabet(checked.sql());
    assert_eq!(checked.sql().matches('?').count(), checked.params().len());
    Ok((
        checked.kind(),
        checked.sql().to_owned(),
        checked.params().to_vec(),
    ))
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
