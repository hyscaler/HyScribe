// SPDX-License-Identifier: AGPL-3.0-or-later

//! The main query's typed clauses (ADR 0033) never panic: a join whose
//! names pass prints a derived table the checker passes or refuses, and a
//! column, a comparison and a value parse or are refused.

#![no_main]

use std::collections::BTreeSet;

use hyscribe_sqlcheck::clauses::{
    Children, Column, Compare, Condition, Join, JoinKind, Operand, Spec, clause_count,
};
use hyscribe_sqlcheck::{Float, Policy, Scopes, Value, check};
use libfuzzer_sys::fuzz_target;

/// A value from its first byte's kind and the rest; a list of the parts
/// after it for the kind 4.
fn value(bytes: &[u8]) -> Value {
    let (kind, rest) = bytes.split_first().unwrap_or((&b'n', &[]));
    let text = String::from_utf8_lossy(rest);
    match kind % 6 {
        0 => Value::String(rest.to_vec()),
        1 => Value::Int(text.parse().unwrap_or(0)),
        2 => Value::Float(Float::from_f64(text.parse().unwrap_or(f64::NAN))),
        3 => Value::Bool(rest.first().is_some_and(|b| b % 2 == 1)),
        4 => Value::Array(
            rest.split(|b| *b == b',')
                .zip(0..)
                .map(|(item, n)| (hyscribe_phpser::Key::Int(n), Value::String(item.to_vec())))
                .collect(),
        ),
        _ => Value::Null,
    }
}

fuzz_target!(|bytes: &[u8]| {
    let mut parts = bytes.split(|b| *b == 0).map(String::from_utf8_lossy);
    let mut next = || parts.next().unwrap_or_default().into_owned();
    let (table, alias, on) = (next(), next(), next());
    let columns: Vec<String> = next().split(',').map(str::to_owned).collect();
    let (column, compare) = (next(), next());
    let own = BTreeSet::from(["lookup".to_owned()]);
    let read = BTreeSet::from(["posts".to_owned(), "postmeta".to_owned()]);
    let none = BTreeSet::new();
    let policy = Policy {
        prefix: "wp_",
        own: &own,
        read: &read,
        write: &none,
        personal: false,
        scopes: &Scopes::default(),
    };
    let mut spec = Spec::default();
    if let Ok(join) = Join::new((&table, &alias, &on), &columns, JoinKind::Left)
        && let Ok(derived) = join.derived("wp_")
        && let Ok(checked) = check(policy, &derived)
    {
        assert!(spec.join(0, join, checked).is_ok());
    }
    let condition = Column::parse(&column, "wp_").and_then(|column| {
        let compare = Compare::parse(&compare)?;
        let operand = Operand::parse(compare, &value(next().as_bytes()))?;
        Ok(Condition {
            column,
            compare,
            operand,
        })
    });
    if let Ok(condition) = condition {
        let children = vec![(column.clone(), condition.compare, condition.operand.clone())];
        if let Ok(children) = Children::new((&table, &on), children, "part")
            && let Ok(prepared) = children.join().derived("wp_")
            && let Ok(derived) = check(policy, &prepared)
        {
            let _ = spec.children(children, derived);
        }
        let _ = spec.condition(0, condition);
    }
    let _ = spec.clauses();
    // A meta or tax query nested as deep as the bytes say counts its clauses.
    let mut nested = value(next().as_bytes());
    for _ in 0..bytes.len() % 200 {
        nested = Value::Array(vec![(hyscribe_phpser::Key::Int(0), nested)]);
    }
    let _ = clause_count(&nested);
});
