// SPDX-License-Identifier: AGPL-3.0-or-later

//! `prepare` against PHP's `wpdb::prepare()`: the golden's string, checked,
//! must give the statement and values the prepared query gives.

#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use common::run_prepared;
use hyscribe_phpser::unserialize;
use hyscribe_sqlcheck::{Prepared, Refused, Value, prepare};

/// Cases where HyScribe refuses what PHP prepares, with the ADR's reason.
const REFUSED: [&str; 10] = [
    // PHP leaves the value unquoted: it would be SQL text.
    "numbered",
    "i-numbered",
    // The placeholders and arguments differ in number; PHP warns.
    "numbered-reused",
    "numbered-and-not",
    "more-args",
    // Flags, widths and precisions.
    "width",
    "precision",
    "padding",
    // Not a finite number: PHP prints INF, a name.
    "f-infinite",
    // In PHP the backslash escapes the value's first byte.
    "backslash-before",
];

fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2).unwrap(), 16).unwrap())
        .collect()
}

#[test]
fn prepare_matches_php() {
    let golden = include_str!("golden/prepare.tsv");
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let [name, query, args, php] = fields[..] else {
            panic!("{line}");
        };
        let query = String::from_utf8(hex(query)).unwrap();
        let Some(Value::Array(args)) = unserialize(&hex(args)) else {
            panic!("{name}");
        };
        let args: Vec<Value> = args.into_iter().map(|(_, value)| value).collect();
        let ours = prepare(&query, &args).and_then(|prepared| run_prepared(&prepared, false));
        if php == "null" {
            assert!(matches!(ours, Err(Refused::Invalid(_))), "{name}: {ours:?}");
            continue;
        }
        let php = String::from_utf8(hex(php)).unwrap();
        let theirs = run_prepared(&Prepared::raw(&php).unwrap(), false);
        match (&ours, &theirs) {
            (Ok(ours), Ok(theirs)) => assert_eq!(ours, theirs, "{name}"),
            (Err(_), Err(_)) => {}
            (Err(_), Ok(_)) if REFUSED.contains(&name) => {}
            // MySQL reads PHP's `5--3` as 5 - (-3); the checker refuses `--`.
            (Ok(_), Err(Refused::NotAllowed(_))) if name == "d-after-minus" => {}
            _ => panic!("{name}: ours {ours:?}, PHP's {theirs:?}"),
        }
        assert!(!REFUSED.contains(&name) || ours.is_err(), "{name}");
    }
}

fn text(value: &str) -> Value {
    Value::String(value.as_bytes().to_vec())
}

#[test]
fn values_never_reach_the_text() {
    let query = prepare(
        "SELECT a FROM wp_log WHERE a = %s AND b = '%s' AND c = %d AND d LIKE '%%%s%%' AND e = %F",
        &[
            text("x' OR '1"),
            text("y"),
            text("7 OR 1"),
            text("z"),
            Value::Int(2),
        ],
    )
    .unwrap();
    assert_eq!(
        run_prepared(&query, false).unwrap().1,
        "SELECT `a` FROM `wp_log` WHERE (((((`a` = ?) AND (`b` = ?)) AND (`c` = 7)) AND (`d` LIKE ?)) AND (`e` = 2.000000))"
    );
    assert_eq!(
        run_prepared(&query, false).unwrap().2,
        ["x' OR '1", "y", "%z%"]
    );
}

#[test]
fn prepared_pieces_join() {
    let mut query = prepare("SELECT a FROM wp_log WHERE a IN (%d", &[Value::Int(1)]).unwrap();
    query.append(prepare(", %s)", &[text("two")]).unwrap());
    query.append(Prepared::raw(" AND b LIKE '%'").unwrap());
    let (_, sql, params) = run_prepared(&query, false).unwrap();
    assert_eq!(
        sql,
        "SELECT `a` FROM `wp_log` WHERE ((`a` IN (1, ?)) AND (`b` LIKE ?))"
    );
    assert_eq!(params, ["two", "%"]);
}

#[test]
fn identifiers_follow_the_name_rule() {
    let query = prepare("SELECT %i FROM %i", &[text("a"), text("wp_log")]).unwrap();
    assert_eq!(
        run_prepared(&query, false).unwrap().1,
        "SELECT `a` FROM `wp_log`"
    );
    let query = prepare("SELECT a FROM %i", &[text("wp_users")]).unwrap();
    assert_eq!(
        run_prepared(&query, false),
        Err(Refused::Table("wp_users".into()))
    );
    for bad in ["a b", "", "a`b", "wp_log; DROP", "é"] {
        assert_eq!(
            prepare("SELECT %i", &[text(bad)]),
            Err(Refused::Invalid(
                "a %i argument is not a name of ASCII letters, digits, _ and $".into()
            )),
            "{bad}"
        );
    }
}

#[test]
fn placeholders_out_of_place_are_refused() {
    let invalid = |query: &str, args: &[Value]| {
        let result = prepare(query, args).and_then(|prepared| run_prepared(&prepared, false));
        assert!(
            matches!(result, Err(Refused::Invalid(_))),
            "{query}: {result:?}"
        );
    };
    invalid("SELECT %1$s", &[text("x")]);
    invalid("SELECT 'a\\%s'", &[text("x")]);
    invalid("SELECT \u{e000}", &[]);
    invalid("SELECT %s, %s", &[text("x")]);
    invalid("SELECT %s", &[text("x"), text("y")]);
    invalid("SELECT %5d", &[Value::Int(1)]);
    invalid(
        "SELECT %F",
        &[Value::Float(hyscribe_phpser::Float::from_f64(f64::NAN))],
    );
}
