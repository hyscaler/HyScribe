// SPDX-License-Identifier: AGPL-3.0-or-later

//! An extension's SQL through the checker (ADR 0025) never panics, and
//! what it accepts prints in the closed alphabet with one value per `?`.

#![no_main]

use std::collections::BTreeSet;

use hyscribe_sqlcheck::{CoreIndex, Policy, Prepared, Scopes, Shown, check};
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
    // A manifest's declared index gives the DDL nothing but plain names.
    if let Some(index) = CoreIndex::read(text) {
        let mut names = index.columns().iter().map(String::as_str);
        let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
        assert!(names.all(|name| name.bytes().all(plain)));
        assert!(index.name().bytes().all(plain) && index.table().bytes().all(plain));
    }
    let names = |list: &[&str]| list.iter().map(|name| (*name).to_owned()).collect();
    let (own, read, write): (BTreeSet<String>, BTreeSet<String>, BTreeSet<String>) = (
        names(&["log"]),
        names(&["posts", "comments", "users", "usermeta", "termmeta"]),
        names(&["shared", "options", "postmeta", "commentmeta"]),
    );
    // Row scopes over names with quotes, backslashes and LIKE's wildcards.
    let users = match (flags >> 1) & 3 {
        0 => Shown::All,
        1 => Shown::Authors(2),
        _ => Shown::Me(u64::from(flags)),
    };
    let scopes = Scopes {
        options_read: names(&["blogname", "o'k", "a\\b"]),
        options_write: names(&["o'k"]),
        meta_read: names(&["_k", "_p_%*", "x\\"]),
        meta_write: names(&["_k"]),
        logins: flags & 8 == 8,
        users,
    };
    let policy = Policy {
        prefix: "wp_",
        own: &own,
        read: &read,
        write: &write,
        personal: flags & 1 == 1,
        scopes: &scopes,
    };
    let Ok(query) = Prepared::raw(text) else {
        return;
    };
    if let Ok(checked) = check(policy, &query) {
        let typed = checked.typed().map(|typed| (typed, checked.typed_params()));
        for (sql, params) in std::iter::once((checked.sql(), checked.params())).chain(typed) {
            assert!(closed_alphabet(sql), "{sql}");
            assert_eq!(sql.matches('?').count(), params.len());
        }
    }
});
