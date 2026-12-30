// SPDX-License-Identifier: AGPL-3.0-or-later

//! The conditions a `date_query` makes; the posts they find are PHP's in
//! `reference/reads/golden.sh`.

use super::*;

/// The request's clock: 20:00 UTC on the 31st of December 2027, so the
/// site's zone decides the year a moment left out takes: +05:30 reads
/// 2028, a leap year, UTC the common year 2027.
const CLOCK: i64 = 1_830_283_200;
/// A site five and a half hours east of UTC, at that clock.
const SITE: (Zone, i64) = (Zone::Offset(19_800), CLOCK);
/// The same clock in UTC.
const UTC: (Zone, i64) = (Zone::Utc, CLOCK);

fn read(date_query: &str) -> Option<Option<Group<DateTest>>> {
    at(date_query, SITE)
}

fn at(date_query: &str, site: (Zone, i64)) -> Option<Option<Group<DateTest>>> {
    let value = hyscribe_phpser::json_decode(date_query.as_bytes()).unwrap();
    date_query_of(&value, site)
}

fn date_query_of(value: &Value, site: (Zone, i64)) -> Option<Option<Group<DateTest>>> {
    date_query(Some(value), 1, site)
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
        (r#"{"week":53}"#, "Part(Week(1), One(Equal, 53))"),
        (r#"{"w":1}"#, "Part(Week(1), One(Equal, 1))"),
        (r#"{"monthnum":12}"#, "Part(Month, One(Equal, 12))"),
        (r#"{"month":3,"monthnum":5}"#, "Part(Month, One(Equal, 3))"),
        (r#"{"monthnum":13}"#, "Part(Month, One(Equal, 13))"),
        (r#"{"w":60}"#, "Part(Week(1), One(Equal, 60))"),
        (
            r#"{"monthnum":2,"day":30}"#,
            "all(Part(Month, One(Equal, 2)), Part(Day, One(Equal, 30)))",
        ),
        (
            r#"{"month":null,"monthnum":5}"#,
            "Part(Month, One(Equal, 5))",
        ),
        (r#"{"week":4,"w":9}"#, "Part(Week(1), One(Equal, 4))"),
        (r#"{"week":null,"w":9}"#, "Part(Week(1), One(Equal, 9))"),
        (
            r#"{"year":2026,"week":53}"#,
            "all(Part(Year, One(Equal, 2026)), Part(Week(1), One(Equal, 53)))",
        ),
        (
            r#"{"year":2020,"week":53}"#,
            "all(Part(Year, One(Equal, 2020)), Part(Week(1), One(Equal, 53)))",
        ),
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
    assert_eq!(date_query(None, 1, SITE), Some(None));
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
        // The last year a MySQL date holds.
        (
            r#"{"after":{"year":9999},"inclusive":true}"#,
            "AtLeast",
            "9999-01-01 00:00:00",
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
        r#"{"month":13,"monthnum":5}"#,
        r#"{"week":54,"w":1}"#,
        r#"{"monthnum":0}"#,
        r#"{"w":0}"#,
        r#"{"monthnum":4294967296}"#,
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
        r#"{"after":"2024-02-30T10:00:00Z"}"#,
        r#"{"after":"2024-13-01T00:00:00Z"}"#,
        r#"{"after":"2024-11-01T25:00:00Z"}"#,
        r#"{"after":"2024-11-01T10:00:00+0260"}"#,
        r#"{"after":"2024-11-01 10:00:00 UTC"}"#,
        r#"{"after":"2024-01-0x"}"#,
        r#"{"after":"2024-13"}"#,
        r#"{"after":"2024-02-30"}"#,
        r#"{"after":"2024-01-01 24:00"}"#,
        r#"{"after":"2024-01-01 23:60"}"#,
        r#"{"after":"2024-01-01 23:59:60"}"#,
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
        r#"{"week":54}"#,
        r#"{"year":2024,"week":53}"#,
        r#"{"year":2025,"week":53}"#,
        r#"{"year":[2025,2026],"week":53,"compare":"IN"}"#,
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
    assert!(read(r#"{"year":[2026,2025],"week":53,"compare":"IN"}"#).is_some());
    let invalid = Value::Array(vec![(
        Key::String(b"after".to_vec()),
        Value::String(vec![0xff]),
    )]);
    assert_eq!(date_query_of(&invalid, SITE), None);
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

/// A moment in a form the REST schema takes, which is none of
/// `build_mysql_datetime()`'s four, is PHP's `date_create()` of it: read
/// in the site's zone unless it gives one of its own, written in that zone.
#[test]
fn moments_the_schema_takes() {
    let asked_at = |query: &str, site: (Zone, i64)| written(&at(query, site).unwrap().unwrap());
    // Every form is read the same under a fixed +05:30 and under the
    // named zone of the same hours, which has no daylight saving time.
    let named = (
        hyscribe_render::date::site_zone(b"Asia/Kolkata", b""),
        CLOCK,
    );
    for site in [SITE, named] {
        // A `Z` date is UTC's, written in the site's +05:30.
        assert_eq!(
            asked_at(r#"{"after":"2024-11-01T00:00:00Z"}"#, site),
            r#"Moment(More, "2024-11-01 05:30:00")"#
        );
        // A space for the `T`, a small `t`, and `inclusive` at the day's start.
        assert_eq!(
            asked_at(r#"{"after":"2024-11-01 00:00:00Z","inclusive":true}"#, site),
            r#"Moment(AtLeast, "2024-11-01 05:30:00")"#
        );
        assert_eq!(
            asked_at(r#"{"after":"2024-11-01t00:00:00Z"}"#, site),
            r#"Moment(More, "2024-11-01 05:30:00")"#
        );
        // A fraction of a second changes nothing; `+hh` is a `+hh:00`.
        assert_eq!(
            asked_at(r#"{"after":"2024-11-01T00:00:00.500Z"}"#, site),
            r#"Moment(More, "2024-11-01 05:30:00")"#
        );
        assert_eq!(
            asked_at(r#"{"after":"2024-11-01T00:00:00+02"}"#, site),
            r#"Moment(More, "2024-11-01 03:30:00")"#
        );
        // A `before` is read the same way, its date ending in the site's zone.
        assert_eq!(
            asked_at(r#"{"before":"2024-11-01T23:59:59-05:00"}"#, site),
            r#"Moment(Less, "2024-11-02 10:29:59")"#
        );
        // A date with no zone is the site's own clock, kept as written.
        assert_eq!(
            asked_at(r#"{"after":"2024-11-01T05:30:00"}"#, site),
            r#"Moment(More, "2024-11-01 05:30:00")"#
        );
    }
    // A named zone reads its daylight saving time, and winter by its offset.
    let ny = (
        hyscribe_render::date::site_zone(b"America/New_York", b""),
        CLOCK,
    );
    assert_eq!(
        asked_at(r#"{"after":"2026-07-01T12:00:00-04:00"}"#, ny),
        r#"Moment(More, "2026-07-01 12:00:00")"#
    );
    assert_eq!(
        asked_at(r#"{"before":"2026-01-15T00:00:00Z"}"#, ny),
        r#"Moment(Less, "2026-01-14 19:00:00")"#
    );
}

/// A list of parts with no year takes the year the site's zone sees at
/// the request's clock, as `current_time( 'Y' )` does.
#[test]
fn a_year_is_taken_from_the_clock() {
    // The clock is the common year 2027 in UTC, leap 2028 in +05:30.
    assert_eq!(
        asked(r#"{"after":{"month":2}}"#),
        r#"Moment(More, "2028-02-29 23:59:59")"#
    );
    assert_eq!(
        written(&at(r#"{"after":{"month":2}}"#, UTC).unwrap().unwrap()),
        r#"Moment(More, "2027-02-28 23:59:59")"#
    );
    // A leap day is one at that clock in +05:30 alone.
    assert!(at(r#"{"after":{"month":2,"day":29}}"#, UTC).is_none());
    assert_eq!(
        asked(r#"{"after":{"month":2,"day":29},"inclusive":1}"#),
        r#"Moment(AtLeast, "2028-02-29 00:00:00")"#
    );
}
