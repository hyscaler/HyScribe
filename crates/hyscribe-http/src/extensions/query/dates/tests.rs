// SPDX-License-Identifier: AGPL-3.0-or-later

//! The conditions a `date_query` makes; the posts they find are PHP's in
//! `reference/reads/golden.sh`.

use super::*;

fn read(date_query: &str) -> Option<Option<Group<DateTest>>> {
    let value = hyscribe_phpser::json_decode(date_query.as_bytes()).unwrap();
    date_query_of(&value)
}

fn date_query_of(value: &Value) -> Option<Option<Group<DateTest>>> {
    date_query(Some(value), 1)
}

/// The conditions in order, an `OR` as `any(...)`.
fn written(group: &Group<DateTest>) -> String {
    let clauses = group.clauses.iter().map(|clause| match clause {
        Clause::One(test) => match test.column {
            DateColumn::Date => format!("{:?}", test.check),
            column => format!("{column:?} {:?}", test.check),
        },
        Clause::Group(group) => written(group),
    });
    let list = clauses.collect::<Vec<_>>().join(", ");
    match (group.any, group.clauses.len()) {
        (true, _) => format!("any({list})"),
        (false, 1) => list,
        (false, _) => format!("all({list})"),
    }
}

fn asked(date_query: &str) -> String {
    written(&read(date_query).unwrap().unwrap())
}

#[test]
fn a_clause_of_units() {
    assert_eq!(
        asked(r#"{"year":2024,"month":"05","day":9}"#),
        "all(Part(Year, One(Equal, 2024)), Part(Month, One(Equal, 5)), Part(Day, One(Equal, 9)))"
    );
    assert_eq!(
        asked(r#"{"hour":8,"minute":5,"second":0,"compare":"="}"#),
        r#"Formatted { format: "%H.%i%s", compare: Equal, time: "8.050000" }"#
    );
    for (one, check) in [
        (r#"{"hour":0}"#, "Part(Hour, One(Equal, 0))"),
        (r#"{"minute":59}"#, "Part(Minute, One(Equal, 59))"),
        (r#"{"second":59}"#, "Part(Second, One(Equal, 59))"),
        (r#"{"week":52}"#, "Part(Week(1), One(Equal, 52))"),
        (r#"{"w":1}"#, "Part(Week(1), One(Equal, 1))"),
        (r#"{"monthnum":12}"#, "Part(Month, One(Equal, 12))"),
        (r#"{"dayofyear":366}"#, "Part(DayOfYear, One(Equal, 366))"),
        (r#"{"dayofweek":7}"#, "Part(DayOfWeek, One(Equal, 7))"),
        (
            r#"{"dayofweek_iso":1}"#,
            "Part(DayOfWeekIso, One(Equal, 1))",
        ),
    ] {
        assert_eq!(asked(one), check, "{one}");
    }
    // These add no condition.
    for none in [
        "[]",
        r#""x""#,
        "0",
        "[1,2]",
        "[[]]",
        r#"{"year":0}"#,
        r#"{"hour":1,"second":2}"#,
        r#"{"after":""}"#,
        r#"{"year":null}"#,
    ] {
        assert_eq!(read(none), Some(None), "{none}");
    }
    assert_eq!(date_query(None, 1), Some(None));
}

#[test]
fn comparisons_of_units() {
    for (compare, name) in [
        ("=", "Equal"),
        ("!=", "NotEqual"),
        (">", "More"),
        (">=", "AtLeast"),
        ("<", "Less"),
        ("<=", "AtMost"),
    ] {
        let clause = format!(r#"{{"hour":3,"compare":"{compare}"}}"#);
        assert_eq!(asked(&clause), format!("Part(Hour, One({name}, 3))"));
    }
    assert_eq!(
        asked(r#"{"hour":3,"minute":4,"compare":">"}"#),
        r#"Formatted { format: "%H.%i", compare: More, time: "3.040000" }"#
    );
    for (clause, check) in [
        (
            r#"{"day":[2,"4"],"compare":"IN"}"#,
            "Part(Day, In([2, 4], true))",
        ),
        (
            r#"{"day":2,"compare":"NOT IN"}"#,
            "Part(Day, In([2], false))",
        ),
        (
            r#"{"hour":[1,2],"compare":"BETWEEN"}"#,
            "Part(Hour, Between(1, 2, true))",
        ),
        (
            r#"{"second":5,"compare":"NOT BETWEEN"}"#,
            "Part(Second, Between(5, 5, false))",
        ),
        // Without a comparison of one number each part of the time is apart.
        (
            r#"{"hour":[1],"second":[2],"compare":"IN"}"#,
            "all(Part(Hour, In([1], true)), Part(Second, In([2], true)))",
        ),
    ] {
        assert_eq!(asked(clause), check, "{clause}");
    }
}

#[test]
fn moments() {
    for (clause, compare, moment) in [
        (r#"{"after":"2024"}"#, "More", "2024-12-31 23:59:59"),
        (
            r#"{"after":2024,"inclusive":true}"#,
            "AtLeast",
            "2024-01-01 00:00:00",
        ),
        (r#"{"before":"2024-02"}"#, "Less", "2024-02-01 00:00:00"),
        (
            r#"{"before":"2024-02","inclusive":1}"#,
            "AtMost",
            "2024-02-29 23:59:59",
        ),
        (
            r#"{"before":"2023-02","inclusive":1}"#,
            "AtMost",
            "2023-02-28 23:59:59",
        ),
        (r#"{"after":"2024-04-30"}"#, "More", "2024-04-30 23:59:59"),
        (
            r#"{"after":"2024-04-30 08:09"}"#,
            "More",
            "2024-04-30 08:09:59",
        ),
        (
            r#"{"before":"2024-04-30 08:09:10"}"#,
            "Less",
            "2024-04-30 08:09:10",
        ),
        (
            r#"{"before":{"year":2024,"hour":23,"minute":59,"second":59}}"#,
            "Less",
            "2024-01-01 23:59:59",
        ),
    ] {
        let check = format!(r#"Moment({compare}, "{moment}")"#);
        assert_eq!(asked(clause), check, "{clause}");
    }
    assert_eq!(
        asked(r#"{"after":"2024","before":"2026","day":2}"#),
        r#"all(Moment(More, "2024-12-31 23:59:59"), Moment(Less, "2026-01-01 00:00:00"), Part(Day, One(Equal, 2)))"#
    );
}

/// `column`, `compare` and `relation` pass to the clauses inside.
#[test]
fn clauses_nest_and_inherit() {
    assert_eq!(
        asked(
            r#"{"relation":"or","0":{"day":2},"1":[{"hour":1},{"hour":2,"compare":"="}],"compare":"<","column":"post_modified"}"#
        ),
        "any(Modified Part(Day, One(Less, 2)), \
         any(Modified Part(Hour, One(Less, 1)), Modified Part(Hour, One(Equal, 2))))"
    );
    assert_eq!(
        asked(
            r#"[{"day":2,"column":"post_date"},[{"day":3,"column":"post_date_gmt"},{"day":4,"column":"post_modified_gmt"}],{"year":0},5]"#
        ),
        "all(Part(Day, One(Equal, 2)), \
         all(DateGmt Part(Day, One(Equal, 3)), ModifiedGmt Part(Day, One(Equal, 4))))"
    );
}

#[test]
fn clauses_are_bounded() {
    let hours = |n: usize| read(&format!("[{}]", vec![r#"{"hour":1}"#; n].join(",")));
    let held = hours(8).unwrap().unwrap();
    assert_eq!(super::super::terms::count(&held), 8);
    assert_eq!(hours(9), None);
    assert!(read(r#"[[[{"hour":1}]]]"#).is_some());
    assert_eq!(read(r#"[[[[{"hour":1}]]]]"#), None);
    let empty = |n: usize| read(&format!("[{}]", vec!["1"; n].join(",")));
    assert_eq!(empty(22), Some(None));
    assert_eq!(empty(23), None);
    let days = |n: usize| {
        let days = vec!["1"; n].join(",");
        read(&format!(r#"{{"day":[{days}],"compare":"IN"}}"#))
    };
    assert!(days(hyscribe_ext::MAX_QUERY_LIST).is_some());
    assert_eq!(days(hyscribe_ext::MAX_QUERY_LIST + 1), None);
}

#[test]
fn what_is_not_served() {
    for other in [
        r#"{"year":2024,"column":"comment_date"}"#,
        r#"{"year":2024,"compare":["="]}"#,
        r#"{"year":2024,"compare":"LIKE"}"#,
        r#"{"year":[2024,2025]}"#,
        r#"{"year":[2024]}"#,
        r#"{"year":[],"compare":"IN"}"#,
        r#"{"year":[1,2,3],"compare":"BETWEEN"}"#,
        r#"{"year":[1],"compare":"BETWEEN"}"#,
        r#"{"year":"2024a"}"#,
        r#"{"year":"+2024"}"#,
        r#"{"year":-1}"#,
        r#"{"year":10000}"#,
        r#"{"year":2024.5}"#,
        r#"{"year":""}"#,
        r#"{"year":true}"#,
        r#"{"month":1,"monthnum":1}"#,
        r#"{"week":1,"w":1}"#,
        r#"[{"year":2024,"x":1}]"#,
        r#"{"0":{"year":2024},"after":"2024"}"#,
        r#"{"after":"1 week ago"}"#,
        r#"{"after":"202"}"#,
        r#"{"after":"+024"}"#,
        r#"{"after":"2024-+1"}"#,
        r#"{"after":"2024-1"}"#,
        r#"{"after":"2024-1-1"}"#,
        r#"{"after":"2024-01-01T10:00"}"#,
        r#"{"after":"2024-01-01 10"}"#,
        r#"{"after":"2024-01-01 10:00:00Z"}"#,
        r#"{"after":"2024-01-0x"}"#,
        r#"{"after":"2024-13"}"#,
        r#"{"after":"2024-02-30"}"#,
        r#"{"after":"2024-01-01 24:00"}"#,
        r#"{"after":"2024-01-01 23:60"}"#,
        r#"{"after":"2024-01-01 23:59:60"}"#,
        r#"{"after":{"month":2}}"#,
        r#"{"after":{"year":10000}}"#,
        r#"{"after":{"year":"x"}}"#,
        r#"{"after":{"year":2024,"week":2}}"#,
        r#"{"after":[2024]}"#,
        // `WP_Date_Query` warns of these: out of range, or no such date.
        r#"{"month":13}"#,
        r#"{"month":0}"#,
        r#"{"day":32}"#,
        r#"{"day":0}"#,
        r#"{"hour":24}"#,
        r#"{"minute":60}"#,
        r#"{"second":60}"#,
        r#"{"week":0}"#,
        r#"{"week":53}"#,
        r#"{"dayofweek":8}"#,
        r#"{"dayofweek_iso":0}"#,
        r#"{"dayofyear":367}"#,
        r#"{"year":2023,"dayofyear":366}"#,
        r#"{"year":[2023,2024],"dayofyear":366,"compare":"IN"}"#,
        r#"{"year":[2023,2024],"dayofyear":366,"compare":"BETWEEN"}"#,
        r#"{"year":2023,"month":2,"day":29}"#,
        r#"{"month":2,"day":30}"#,
        r#"{"year":0,"month":1,"day":1}"#,
    ] {
        assert_eq!(read(other), None, "{other}");
    }
    // A leap day without a year, which the leap year 2012 has.
    assert!(read(r#"{"month":2,"day":29}"#).is_some());
    assert!(read(r#"{"year":2024,"month":2,"day":29,"dayofyear":366}"#).is_some());
    assert!(read(r#"{"month":[2],"day":[30],"compare":"IN"}"#).is_some());
    assert!(read(r#"{"year":[2024,2025],"dayofyear":366,"compare":"BETWEEN"}"#).is_some());
    let invalid = Value::Array(vec![(
        Key::String(b"after".to_vec()),
        Value::String(vec![0xff]),
    )]);
    assert_eq!(date_query_of(&invalid), None);
}

/// A condition of `w`'s is one on the week, its first day kept.
#[test]
fn a_week_is_a_condition_on_the_week() {
    let week = TimeCondition::Week {
        week: 7,
        start_of_week: 1,
    };
    let wanted = DateCheck::Part(DateUnit::Week(1), DateCompare::One(Comparison::Equal, 7));
    assert_eq!(timed(week, Comparison::Equal), wanted);
}
