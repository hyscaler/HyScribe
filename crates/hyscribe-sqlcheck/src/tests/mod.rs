// SPDX-License-Identifier: AGPL-3.0-or-later

//! The crate's tests, in the library's own test binary so that coverage
//! counts every path of a function in one place.

mod attacks;
mod check;
pub(crate) mod common;
mod locks;
mod prepare;
mod requests;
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
    crate::check::walked(policy, &mut statement, Some(&mut Vec::new()), false).unwrap();
    assert_eq!(round_trip(policy, &statement, "SELECT 1", false), Ok(()));
    for other in [
        "SELECT 2",
        "SELECT 'x'",
        "SELECT",
        "SELECT \u{E000}",
        "SHOW TABLES",
    ] {
        assert_eq!(
            round_trip(policy, &statement, other, false),
            Err(Refused::RoundTrip),
            "{other}"
        );
    }
    // Only the typed text's own shapes are taken for the parameter.
    let mut statement = lex::parse(&Prepared::raw("SELECT 'x'").unwrap(), false).unwrap();
    crate::check::walked(policy, &mut statement, Some(&mut Vec::new()), false).unwrap();
    for (typed, same) in [
        ("SELECT CONCAT(?)", true),
        ("SELECT CAST(? AS DATE)", true),
        ("SELECT CONCAT(CONCAT(?))", false),
        ("SELECT CONCAT(?, ?)", true),
        ("SELECT CONCAT(?, 1)", false),
        ("SELECT CONCAT()", false),
        ("SELECT CONCAT(CONCAT(?), CONCAT(?))", false),
        ("SELECT CONCAT(1)", false),
        ("SELECT LOWER(?)", false),
        ("SELECT CAST(CONCAT(?) AS DATE)", false),
    ] {
        let expected = same.then_some(()).ok_or(Refused::RoundTrip);
        assert_eq!(round_trip(policy, &statement, typed, true), expected);
        let plain = round_trip(policy, &statement, typed, false);
        assert_eq!(plain, Err(Refused::RoundTrip), "{typed}");
    }
}
