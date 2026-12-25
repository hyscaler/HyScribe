// SPDX-License-Identifier: AGPL-3.0-or-later

//! What `date_query` adds to a query; PHP's answers are in
//! `reference/reads/golden.sh`.

use super::*;

fn asked(date_query: &str) -> Option<PostQuery> {
    let value = hyscribe_phpser::json_decode(date_query.as_bytes()).unwrap();
    let mut query = PostQuery::default();
    date_query_of(&mut query, &value).map(|()| query)
}

fn date_query_of(query: &mut PostQuery, value: &Value) -> Option<()> {
    date_query(query, Some(value), 1)
}

#[test]
fn a_clause_of_units() {
    let query = asked(r#"{"year":2024,"month":"05","day":9}"#).unwrap();
    assert_eq!(
        (query.year, query.month, query.day),
        (Some(2024), Some(5), Some(9))
    );
    assert!(query.time.is_empty());
    assert_eq!(query.include, None);
    let clock = asked(r#"{"hour":8,"minute":5,"second":0,"compare":"="}"#).unwrap();
    assert_eq!(
        clock.time,
        [TimeCondition::Formatted {
            format: "%H.%i%s".into(),
            time: "8.050000".into()
        }]
    );
    let hour = asked(r#"[{"hour":0},{"week":9,"relation":"AND"}]"#).unwrap();
    let week = TimeCondition::Week {
        week: 9,
        start_of_week: 1,
    };
    assert_eq!(hour.time, [TimeCondition::Hour(0), week]);
    // A zero year adds no condition; no clause or an empty one, none.
    assert_eq!(asked(r#"{"year":0}"#).unwrap().year, None);
    assert_eq!(asked("[[]]").unwrap(), PostQuery::default());
    for none in ["[]", r#""x""#, "0", "[1,2]"] {
        assert_eq!(asked(none).unwrap(), PostQuery::default(), "{none}");
    }
    let mut query = PostQuery::default();
    assert_eq!(date_query(&mut query, None, 1), Some(()));
}

#[test]
fn clauses_are_bounded() {
    let hours = |n: usize| asked(&format!("[{}]", vec![r#"{"hour":1}"#; n].join(",")));
    assert_eq!(hours(8).unwrap().time.len(), 8);
    assert_eq!(hours(9), None);
}

#[test]
fn clauses_are_all_met() {
    let two = asked(r#"[{"year":2024},{"year":2024,"month":3},{"hour":4},{"hour":5}]"#).unwrap();
    assert_eq!(
        (two.year, two.month, two.include),
        (Some(2024), Some(3), None)
    );
    assert_eq!(two.time, [TimeCondition::Hour(4), TimeCondition::Hour(5)]);
    // Two years, months or days match nothing.
    for apart in [
        r#"[{"year":2024},{"year":2023}]"#,
        r#"[{"month":2},{"month":3}]"#,
        r#"[{"day":2},{"day":3}]"#,
    ] {
        assert_eq!(asked(apart).unwrap().include, Some(Vec::new()), "{apart}");
    }
    // `OR` of one clause is that clause.
    assert!(asked(r#"{"0":{"year":2024},"relation":"or"}"#).is_some());
    let any = r#"{"0":{"year":2024},"1":{"year":2023},"relation":"or"}"#;
    assert_eq!(asked(any), None);
}

#[test]
fn what_is_not_served() {
    for other in [
        r#"{"before":"2024-01-01"}"#,
        r#"{"after":{"year":2020}}"#,
        r#"{"year":2024,"inclusive":true}"#,
        r#"{"year":2024,"column":"post_modified"}"#,
        r#"{"year":2024,"compare":">"}"#,
        r#"{"year":2024,"compare":["="]}"#,
        r#"{"dayofweek":2}"#,
        r#"{"monthnum":2}"#,
        r#"{"year":[2024,2025]}"#,
        r#"{"year":"2024a"}"#,
        r#"{"year":"+2024"}"#,
        r#"{"year":-1}"#,
        r#"{"year":2024.5}"#,
        r#"{"year":""}"#,
        r#"{"year":true}"#,
        r#"[{"year":2024,"x":1}]"#,
        r#"{"0":{"year":2024},"column":"post_date"}"#,
        r#"{"0":{"year":2024},"after":"1 week ago"}"#,
        r#"{"0":{"1":2}}"#,
        // `WP_Date_Query` warns of these: out of range, or no such date.
        r#"{"month":13}"#,
        r#"{"month":0}"#,
        r#"{"day":32}"#,
        r#"{"hour":24}"#,
        r#"{"minute":60}"#,
        r#"{"second":60}"#,
        r#"{"week":0}"#,
        r#"{"week":53}"#,
        r#"{"year":2023,"month":2,"day":29}"#,
        r#"{"month":2,"day":30}"#,
        r#"{"year":0,"month":1,"day":1}"#,
    ] {
        assert_eq!(asked(other), None, "{other}");
    }
    // A leap day without a year, which the leap year 2012 has.
    assert_eq!(asked(r#"{"month":2,"day":29}"#).unwrap().day, Some(29));
    assert_eq!(
        asked(r#"{"year":2024,"month":2,"day":29}"#).unwrap().day,
        Some(29)
    );
}
