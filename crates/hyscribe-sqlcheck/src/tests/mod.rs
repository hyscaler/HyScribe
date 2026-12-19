// SPDX-License-Identifier: AGPL-3.0-or-later

//! The crate's tests, in the library's own test binary so that coverage
//! counts every path of a function in one place.

mod attacks;
mod check;
mod common;
mod locks;
mod prepare;
mod scopes;

use std::collections::BTreeSet;

use crate::{Policy, Prepared, Refused, Scopes, lex, round_trip};

#[test]
fn only_the_same_tree_passes_the_round_trip() {
    let none = BTreeSet::new();
    let policy = Policy {
        prefix: "wp_",
        own: &none,
        read: &none,
        write: &none,
        personal: false,
        scopes: &Scopes::default(),
    };
    let mut statement = lex::parse(&Prepared::raw("SELECT 1").unwrap(), false).unwrap();
    crate::check::statement(policy, &mut statement, Some(&mut Vec::new())).unwrap();
    assert_eq!(round_trip(policy, &statement, "SELECT 1"), Ok(()));
    for other in [
        "SELECT 2",
        "SELECT 'x'",
        "SELECT",
        "SELECT \u{E000}",
        "SHOW TABLES",
    ] {
        assert_eq!(
            round_trip(policy, &statement, other),
            Err(Refused::RoundTrip),
            "{other}"
        );
    }
}
