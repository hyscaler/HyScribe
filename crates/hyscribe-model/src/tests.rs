// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

#[test]
fn a_group_lists_its_clauses_in_depth() {
    let group = |clauses| Group {
        any: false,
        clauses,
    };
    let inner = group(vec![Clause::One(2), Clause::Group(group(Vec::new()))]);
    let outer = group(vec![Clause::One(1), Clause::Group(inner), Clause::One(3)]);
    assert_eq!(outer.first_order(), [&1, &2, &3]);
}
