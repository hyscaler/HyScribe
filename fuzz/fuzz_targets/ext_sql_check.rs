// SPDX-License-Identifier: AGPL-3.0-or-later

//! An extension's SQL through the checker (ADR 0025) never panics, and
//! what it accepts prints in the closed alphabet with one value per `?`.

#![no_main]

use std::collections::BTreeSet;

use hyscribe_sqlcheck::{Policy, Prepared, check};
use libfuzzer_sys::fuzz_target;

/// Keywords, backticked names, digits, operators, parentheses, commas and
/// `?`: no quote, backslash, comment or byte above 127.
pub fn closed_alphabet(sql: &str) -> bool {
    sql.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b" `_$(),.?*=<>+-/%&|^".contains(&b))
        && !sql.contains("--")
        && !sql.contains("/*")
}

fuzz_target!(|bytes: &[u8]| {
    let Some((&flags, text)) = bytes.split_first() else {
        return;
    };
    let Ok(text) = std::str::from_utf8(text) else {
        return;
    };
    let names = |list: &[&str]| list.iter().map(|name| (*name).to_owned()).collect();
    let (own, read, write): (BTreeSet<String>, BTreeSet<String>, BTreeSet<String>) =
        (names(&["log"]), names(&["posts", "comments"]), names(&["shared"]));
    let policy = Policy {
        prefix: "wp_",
        own: &own,
        read: &read,
        write: &write,
        personal: flags & 1 == 1,
    };
    let Ok(query) = Prepared::raw(text) else {
        return;
    };
    if let Ok(checked) = check(policy, &query) {
        assert!(closed_alphabet(checked.sql()), "{}", checked.sql());
        assert_eq!(checked.sql().matches('?').count(), checked.params().len());
    }
});
