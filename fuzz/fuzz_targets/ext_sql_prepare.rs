// SPDX-License-Identifier: AGPL-3.0-or-later

//! `prepare`'s placeholders and arguments (ADR 0025) never panic, and a
//! prepared query the checker accepts prints in the closed alphabet with
//! one value per `?`.

#![no_main]

use std::collections::BTreeSet;

use hyscribe_sqlcheck::{Float, Policy, Scopes, Value, check, prepare};
use libfuzzer_sys::fuzz_target;

fn closed_alphabet(sql: &str) -> bool {
    sql.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b" `_$(),.?*=<>+-/%&|^".contains(&b))
        && !sql.contains("--")
        && !sql.contains("/*")
}

/// An argument from its first byte's kind and the rest.
fn arg(bytes: &[u8]) -> Value {
    let (kind, rest) = bytes.split_first().unwrap_or((&b'n', &[]));
    let text = String::from_utf8_lossy(rest);
    match kind % 5 {
        0 => Value::String(rest.to_vec()),
        1 => Value::Int(text.parse().unwrap_or(0)),
        2 => Value::Float(Float::from_f64(text.parse().unwrap_or(0.0))),
        3 => Value::Bool(rest.first().is_some_and(|b| b % 2 == 1)),
        _ => Value::Null,
    }
}

fuzz_target!(|bytes: &[u8]| {
    let mut parts = bytes.split(|b| *b == 0);
    let Some(Ok(query)) = parts.next().map(std::str::from_utf8) else {
        return;
    };
    let args: Vec<Value> = parts.map(arg).collect();
    let Ok(prepared) = prepare(query, &args) else {
        return;
    };
    let own = BTreeSet::from(["log".to_owned()]);
    let none = BTreeSet::new();
    let policy = Policy {
        prefix: "wp_",
        own: &own,
        read: &none,
        write: &none,
        personal: false,
        scopes: &Scopes::default(),
    };
    if let Ok(checked) = check(policy, &prepared) {
        assert!(closed_alphabet(checked.sql()), "{}", checked.sql());
        assert_eq!(checked.sql().matches('?').count(), checked.params().len());
    }
});
