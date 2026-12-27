// SPDX-License-Identifier: AGPL-3.0-or-later

use crate::tests::common::{run_checked, scopes};
use crate::{CheckedStatement, Prepared};

fn checked(sql: &str) -> CheckedStatement {
    run_checked(&Prepared::raw(sql).unwrap(), true, &scopes()).unwrap()
}

/// The digits of the only column of `SELECT <expr>`.
fn digits(expr: &str) -> Option<usize> {
    checked(&format!("SELECT {expr} FROM wp_log")).decimals(0, 1)
}

/// `ROUND()` and `TRUNCATE()` fix a `DOUBLE`'s digits, and what is made of
/// one and of numbers has the most of theirs, a quotient or an average four
/// more, as MariaDB answers `reference/db/literals.list`.
#[test]
fn a_rounded_number_has_fixed_digits() {
    for (expr, expected) in [
        ("round(n / '3', 2)", Some(2)),
        ("ROUND(n)", Some(0)),
        ("ROUND(n, -1)", Some(0)),
        ("ROUND(n, 0)", Some(0)),
        ("ROUND(n, 30)", Some(30)),
        ("ROUND(n, 31)", None),
        ("ROUND(n, m)", None),
        ("ROUND(n, '2')", None),
        ("TRUNCATE(n, 3) AS t", Some(3)),
        ("((ROUND(n, 2)))", Some(2)),
        ("-ROUND(n, 2)", Some(2)),
        ("-(ROUND(n, 2))", Some(2)),
        ("NOT ROUND(n, 2)", None),
        ("ROUND(n, 2) + 1", Some(2)),
        ("1.255 - ROUND(n, 2)", Some(3)),
        ("ROUND(n, 2) * 1.10", Some(2)),
        ("ROUND(n, 2) % 2", Some(2)),
        ("ROUND(n, 2) / 2", Some(6)),
        ("ROUND(n, 27) / 2", None),
        ("ROUND(n, 2) DIV 1", None),
        ("ROUND(n, 2) + 1e0", None),
        ("ROUND(n, 2) + n", None),
        ("n + ROUND(n, 2)", None),
        ("ABS(ROUND(n, 2))", Some(2)),
        ("MIN(ROUND(n, 2))", Some(2)),
        ("MAX(ROUND(n, 2))", Some(2)),
        ("SUM(ROUND(n, 2))", Some(2)),
        ("AVG(ROUND(n, 2))", Some(6)),
        ("AVG(n)", None),
        ("SUM(n)", None),
        ("COALESCE(ROUND(n, 2), 0)", Some(2)),
        ("COALESCE(ROUND(n, 2), n)", None),
        ("IFNULL(ROUND(n, 1), 0.125)", Some(3)),
        ("IF(n, ROUND(n, 2), NULL)", Some(2)),
        ("IF(n, 1, ROUND(n, 2))", Some(2)),
        ("IF(n, ROUND(n, 2), 'x')", None),
        ("CASE WHEN n THEN ROUND(n, 2) ELSE 0 END", Some(2)),
        (
            "CASE n WHEN 1 THEN ROUND(n, 1) WHEN 2 THEN 0.255 END",
            Some(3),
        ),
        ("CASE WHEN n THEN ROUND(n, 2) ELSE n END", None),
        ("COUNT(*)", None),
        ("CURRENT_TIMESTAMP", None),
        ("n", None),
    ] {
        assert_eq!(digits(expr), expected, "{expr}");
    }
}

/// A column beside a `*` is told by its place from the nearer end, and one
/// of the `*`'s own, of a `UNION` or of a write by nothing.
#[test]
fn fixed_digits_are_told_by_the_column_s_place() {
    let of = |sql: &str, count: usize| -> Vec<Option<usize>> {
        let checked = checked(sql);
        (0..count).map(|at| checked.decimals(at, count)).collect()
    };
    let plain = "SELECT ROUND(n, 1), n, ROUND(n, 2) FROM wp_log";
    assert_eq!(of(plain, 3), [Some(1), None, Some(2)]);
    assert_eq!(checked(plain).decimals(3, 4), None);
    let star = "SELECT ROUND(n, 1), l.*, ROUND(n, 3), l.*, ROUND(n, 2), n FROM wp_log l";
    let expected = [Some(1), None, None, None, None, None, Some(2), None];
    assert_eq!(of(star, 8), expected);
    // Fewer columns than the statement names are never answered.
    assert_eq!(checked(star).decimals(1, 2), None);
    assert_eq!(of("SELECT * FROM wp_log", 2), [None, None]);
    let union = "SELECT ROUND(n, 1) FROM wp_log UNION SELECT 1";
    assert_eq!(of(union, 1), [None]);
    assert_eq!(of("UPDATE wp_log SET n = ROUND(n, 1)", 1), [None]);
}
