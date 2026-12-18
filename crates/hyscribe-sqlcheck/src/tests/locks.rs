// SPDX-License-Identifier: AGPL-3.0-or-later

//! Locking reads, and the other shapes a shop's stock and report
//! statements need of the checker.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeSet;

use super::common::{not_allowed, run, scopes};
use crate::{Policy, Prepared, Refused, check};

fn printed(sql: &str) -> String {
    run(sql, false).unwrap_or_else(|e| panic!("{sql}: {e:?}")).1
}

/// Whether `sql`, checked as an extension owning `log`, locks rows.
fn locks(sql: &str) -> bool {
    let own = BTreeSet::from(["log".to_owned()]);
    let none = BTreeSet::new();
    let policy = Policy {
        prefix: "wp_",
        own: &own,
        read: &none,
        write: &none,
        personal: false,
        scopes: &scopes(),
    };
    check(policy, &Prepared::raw(sql).unwrap())
        .unwrap()
        .locking()
}

#[test]
fn a_locking_read_prints_as_both_engines_take_it() {
    for (written, clause) in [
        ("FOR UPDATE", "FOR UPDATE"),
        ("for update skip locked", "FOR UPDATE SKIP LOCKED"),
        ("FOR SHARE", "LOCK IN SHARE MODE"),
        ("lock in\n share mode", "LOCK IN SHARE MODE"),
    ] {
        assert_eq!(
            printed(&format!("SELECT a FROM wp_log LIMIT 2 {written}")),
            format!("SELECT `a` FROM `wp_log` LIMIT 2 {clause}")
        );
    }
    // A table written by the grants is locked too.
    assert_eq!(
        printed("SELECT a FROM wp_shared FOR UPDATE"),
        "SELECT `a` FROM `wp_shared` FOR UPDATE"
    );
}

#[test]
fn the_words_of_a_share_lock_are_names_elsewhere() {
    assert_eq!(
        printed("SELECT `lock`, 'LOCK IN SHARE MODE' FROM wp_log AS `share`"),
        "SELECT `lock`, ? FROM `wp_log` AS `share`"
    );
    for sql in [
        "SELECT a FROM wp_log `LOCK` IN SHARE MODE",
        "SELECT a FROM wp_log LOCK `IN` SHARE MODE",
        "SELECT a FROM wp_log LOCK IN `SHARE` MODE",
        "SELECT a FROM wp_log LOCK IN SHARE `MODE`",
        "SELECT a FROM wp_log LOCK IN EXCLUSIVE MODE",
        "SELECT a FROM wp_log LOCK IN SHARE",
        "SELECT a LOCK IN SHARE MODE FROM wp_log",
    ] {
        let refused = run(sql, false);
        assert!(
            matches!(refused, Err(Refused::Invalid(_))),
            "{sql}: {refused:?}"
        );
    }
}

#[test]
fn a_lock_needs_the_right_to_write() {
    let table = |name: &str| Err(Refused::Table(name.to_owned()));
    for (sql, name) in [
        ("SELECT a FROM wp_other FOR UPDATE", "wp_other"),
        (
            "SELECT a FROM wp_comments LOCK IN SHARE MODE",
            "wp_comments",
        ),
        ("SELECT a FROM wp_log, wp_other FOR UPDATE", "wp_other"),
        (
            "SELECT a FROM wp_log l JOIN wp_other o ON l.a = o.a FOR UPDATE",
            "wp_other",
        ),
        (
            "SELECT a FROM wp_log WHERE a IN (SELECT a FROM wp_other FOR UPDATE)",
            "wp_other",
        ),
    ] {
        assert_eq!(run(sql, false), table(name), "{sql}");
    }
    // Only the query with the clause locks: another may read.
    printed("SELECT a FROM wp_log WHERE a IN (SELECT a FROM wp_other) FOR UPDATE");
    printed("SELECT a FROM wp_other WHERE a IN (SELECT a FROM wp_log FOR UPDATE)");
}

#[test]
fn an_account_is_never_locked() {
    for table in ["users", "usermeta"] {
        let refused = run(&format!("SELECT 1 FROM wp_{table} FOR UPDATE"), false);
        assert!(refused.is_err(), "{table}: {refused:?}");
    }
}

#[test]
fn a_scoped_table_is_locked_in_its_scope() {
    // The rows the extension may write: not `_seen` and `wp_*`, read only.
    let sql =
        printed("SELECT MAX(meta_value) FROM wp_postmeta AS m WHERE meta_key = '_ext' FOR UPDATE");
    let read = printed("SELECT MAX(meta_value) FROM wp_postmeta AS m WHERE meta_key = '_ext'");
    assert!(
        sql.ends_with(
            "LIMIT 18446744073709551615 FOR UPDATE) AS `m` WHERE (`meta_key` = ?) FOR UPDATE"
        ),
        "{sql}"
    );
    let marks = |sql: &str| sql.matches('?').count();
    assert_eq!(marks(&read) - marks(&sql), 4, "{read}\n{sql}");
}

#[test]
fn locks_outside_a_plain_select_are_refused() {
    let shape = not_allowed("a locking clause on a UNION or a WITH");
    for sql in [
        "SELECT a FROM wp_log UNION SELECT a FROM wp_log FOR UPDATE",
        "WITH c AS (SELECT a FROM wp_log) SELECT a FROM c FOR UPDATE",
    ] {
        assert_eq!(run(sql, false), Err(shape.clone()), "{sql}");
    }
    assert_eq!(
        run("SELECT a FROM (SELECT a FROM wp_log) d FOR UPDATE", false),
        Err(not_allowed("a locking clause over a derived table"))
    );
    let clause = not_allowed("this locking clause");
    for sql in [
        "SELECT a FROM wp_log FOR UPDATE NOWAIT",
        "SELECT a FROM wp_log FOR SHARE SKIP LOCKED",
        "SELECT a FROM wp_log FOR UPDATE OF wp_log",
        "SELECT a FROM wp_log FOR SHARE OF wp_log",
        "SELECT a FROM wp_log FOR UPDATE FOR SHARE",
    ] {
        assert_eq!(run(sql, false), Err(clause.clone()), "{sql}");
    }
}

#[test]
fn a_statement_tells_whether_it_locks() {
    assert!(!locks("SELECT a FROM wp_log"));
    assert!(locks("SELECT a FROM wp_log FOR UPDATE"));
    assert!(locks(
        "SELECT a FROM wp_log WHERE a = (SELECT a FROM wp_log LIMIT 1 LOCK IN SHARE MODE)"
    ));
}

#[test]
fn dual_is_no_table() {
    assert_eq!(
        printed("INSERT INTO wp_log (a) SELECT 1 FROM dual WHERE (SELECT NULL FROM DUAL) IS NULL"),
        "INSERT INTO `wp_log` (`a`) SELECT 1 FROM DUAL WHERE ((SELECT NULL FROM DUAL) IS NULL)"
    );
    assert_eq!(
        run("SELECT 1 FROM `dual`", false),
        Err(Refused::Table("dual".into()))
    );
    for sql in [
        "SELECT 1 FROM DUAL AS d",
        "SELECT 1 FROM DUAL USE INDEX (a)",
    ] {
        assert_eq!(run(sql, false), Err(not_allowed("DUAL's alias")), "{sql}");
    }
}

#[test]
fn rows_compare_only_with_in() {
    assert_eq!(
        printed("DELETE FROM wp_log WHERE (a, b) IN ((1, 'x'), (2, 3))"),
        "DELETE FROM `wp_log` WHERE ((`a`, `b`) IN ((1, ?), (2, 3)))"
    );
    for sql in [
        "SELECT a FROM wp_log WHERE (a, b) = (1, 2)",
        "SELECT (a, b) FROM wp_log",
        "SELECT a FROM wp_log WHERE (a, (b, c)) IN ((1, (2, 3)))",
    ] {
        assert!(
            matches!(run(sql, false), Err(Refused::NotAllowed(_))),
            "{sql}"
        );
    }
    // What a row holds is checked as anywhere else.
    assert!(
        run(
            "SELECT a FROM wp_log WHERE (a, SLEEP(1)) IN ((1, 2))",
            false
        )
        .is_err()
    );
    assert!(
        run(
            "SELECT a FROM wp_log WHERE (a, b) IN ((1, SLEEP(1)))",
            false
        )
        .is_err()
    );
}
