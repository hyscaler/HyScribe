// SPDX-License-Identifier: AGPL-3.0-or-later

//! `date_query` as `WP_Date_Query` reads it: first order clauses of a part
//! of a post's date compared with whole numbers, and of `before` and `after`
//! a date, on any of the four dates of a post, nested under `AND` or `OR`.
//! What PHP warns of (a month past 12, a day not in its month), a number
//! that is not whole and a date in a form the REST schema does not take
//! are not served.

use hyscribe_model::{
    Clause, Comparison, DateCheck, DateColumn, DateCompare, DateTest, DateUnit, Group,
    TimeCondition,
};
use hyscribe_phpser::{Key, Value, lookup};
use hyscribe_render::date::{Zone, days_from_civil, format_unix};
use hyscribe_rest::site_time;
use hyscribe_write::posts::wp_checkdate;

use crate::query::clock_condition;

/// The most first order clauses served, and how deep they nest.
const MAX_CLAUSES: usize = 8;
const MAX_DEPTH: usize = 4;

/// The keys that make a clause a first order one.
const TIME_KEYS: [&str; 14] = [
    "after",
    "before",
    "year",
    "month",
    "monthnum",
    "week",
    "w",
    "dayofyear",
    "day",
    "dayofweek",
    "dayofweek_iso",
    "hour",
    "minute",
    "second",
];

/// `compare`.
#[derive(Clone, Copy, PartialEq)]
enum Compare {
    One(Comparison),
    In(bool),
    Between(bool),
}

const COMPARES: [(&[u8], Compare); 10] = [
    (b"=", Compare::One(Comparison::Equal)),
    (b"!=", Compare::One(Comparison::NotEqual)),
    (b">", Compare::One(Comparison::More)),
    (b">=", Compare::One(Comparison::AtLeast)),
    (b"<", Compare::One(Comparison::Less)),
    (b"<=", Compare::One(Comparison::AtMost)),
    (b"IN", Compare::In(true)),
    (b"NOT IN", Compare::In(false)),
    (b"BETWEEN", Compare::Between(true)),
    (b"NOT BETWEEN", Compare::Between(false)),
];

/// What a clause takes of the query around it.
#[derive(Clone, Copy)]
struct Around {
    column: DateColumn,
    compare: Compare,
    any: bool,
}

/// The conditions of `asked`, none when it asks for none; `None` when it is
/// not served. `start_of_week` is the option, which a week's mode takes.
/// `site` is the site's time zone and the request's clock, which dates
/// are read and written in.
pub(super) fn date_query(
    asked: Option<&Value>,
    start_of_week: i64,
    site: (Zone, i64),
) -> Option<Option<Group<DateTest>>> {
    // `! empty()` and `is_array()`: any other value asks for no condition.
    let Some(Value::Array(entries)) = asked.filter(|asked| !asked.is_empty()) else {
        return Some(None);
    };
    let around = Around {
        column: DateColumn::Date,
        compare: Compare::One(Comparison::Equal),
        any: false,
    };
    let clause = clause(
        entries,
        around,
        start_of_week,
        site,
        (MAX_DEPTH, &mut { MAX_CLAUSES }),
    )?;
    Some(clause.map(|clause| Group {
        any: false,
        clauses: vec![Clause::Group(clause)],
    }))
}

/// A query or a first order clause; none for one that adds no condition.
/// `left` counts the first order ones.
fn clause(
    entries: &[(Key, Value)],
    around: Around,
    start_of_week: i64,
    site: (Zone, i64),
    (depth, left): (usize, &mut usize),
) -> Option<Option<Group<DateTest>>> {
    if depth == 0 || entries.len() > MAX_CLAUSES + TIME_KEYS.len() {
        return None;
    }
    let get = |name| lookup(entries, name).filter(|value| **value != Value::Null);
    let around = Around {
        column: match get("column").map(Value::to_php_string).as_deref() {
            None => around.column,
            Some(b"post_date") => DateColumn::Date,
            Some(b"post_date_gmt") => DateColumn::DateGmt,
            Some(b"post_modified") => DateColumn::Modified,
            Some(b"post_modified_gmt") => DateColumn::ModifiedGmt,
            Some(_) => return None,
        },
        compare: match get("compare") {
            None => around.compare,
            Some(given) => {
                let known = COMPARES
                    .iter()
                    .find(|(name, _)| given.as_bytes() == Some(name));
                known?.1
            }
        },
        any: get("relation").map_or(around.any, |_| super::terms::any(entries)),
    };
    let timed = TIME_KEYS.iter().any(|key| lookup(entries, key).is_some());
    let checks = match timed {
        true => {
            *left = left.checked_sub(1)?;
            let checks = first_order(entries, around.compare, start_of_week, site)?;
            let test = |check| DateTest {
                column: around.column,
                check,
            };
            let clauses = checks.into_iter().map(|check| Clause::One(test(check)));
            Group {
                any: false,
                clauses: clauses.collect(),
            }
        }
        false => {
            let mut clauses = Vec::new();
            for entry in entries.iter().filter_map(|(_, entry)| entry.as_array()) {
                let nested = clause(entry, around, start_of_week, site, (depth - 1, &mut *left))?;
                clauses.extend(nested.map(Clause::Group));
            }
            Group {
                any: around.any,
                clauses,
            }
        }
    };
    Some((!checks.clauses.is_empty()).then_some(checks))
}

/// `get_sql_for_clause()`: the conditions of a first order clause, all of
/// which a date meets.
fn first_order(
    entries: &[(Key, Value)],
    compare: Compare,
    start_of_week: i64,
    site: (Zone, i64),
) -> Option<Vec<DateCheck>> {
    const OTHERS: [&str; 4] = ["column", "compare", "relation", "inclusive"];
    let known = |key: &Key| {
        let mut names = TIME_KEYS.iter().chain(&OTHERS);
        matches!(key, Key::String(key) if names.any(|name| name.as_bytes() == key))
    };
    if !entries.iter().all(|(key, _)| known(key)) {
        return None;
    }
    let get = |name| lookup(entries, name).filter(|value| **value != Value::Null);
    let inclusive = get("inclusive").is_some_and(|inclusive| !inclusive.is_empty());
    let mut checks = Vec::new();
    for (name, strict, equal, to_end) in [
        ("after", Comparison::More, Comparison::AtLeast, !inclusive),
        ("before", Comparison::Less, Comparison::AtMost, inclusive),
    ] {
        if let Some(moment) = get(name).filter(|moment| !moment.is_empty()) {
            let compare = if inclusive { equal } else { strict };
            checks.push(DateCheck::Moment(compare, whole(moment, to_end, site)?));
        }
    }
    let year = numbers(get("year"), compare, (0, 9999))?;
    // The year's day count and ISO week count (Dec 28's week, 53 when Jan 1
    // is Thursday, or Wednesday in a leap year; 53 when no year is given).
    let (days, weeks) = match &year {
        None => (366, 53),
        Some(year) => {
            let year = first(year);
            let leap = wp_checkdate(2, 29, year);
            let jan1 = (days_from_civil(i64::from(year), 1, 1) + 4).rem_euclid(7);
            let weeks = if jan1 == 4 || (jan1 == 3 && leap) {
                53
            } else {
                52
            };
            (if leap { 366 } else { 365 }, weeks)
        }
    };
    // PHP bounds only `month` and `week` as written; `monthnum` and `w` reach
    // the query as given (a zero is no condition there, so it is not served).
    let loose = (1, u64::from(u32::MAX));
    let month_key = get("month").is_some();
    let month = match get("month") {
        Some(month) => numbers(Some(month), compare, (1, 12))?,
        None => numbers(get("monthnum"), compare, loose)?,
    };
    let week = match get("week") {
        Some(week) => numbers(Some(week), compare, (1, weeks))?,
        None => numbers(get("w"), compare, loose)?,
    };
    let year_day = numbers(get("dayofyear"), compare, (1, days))?;
    let day = numbers(get("day"), compare, (1, 31))?;
    let checked = month.as_ref().filter(|_| month_key);
    if let (Some(DateCompare::One(_, month)), Some(DateCompare::One(_, day))) = (checked, &day) {
        let year = match &year {
            Some(DateCompare::One(_, year)) => part(*year),
            _ => 2012,
        };
        if !wp_checkdate(part(*month), part(*day), year) {
            return None;
        }
    }
    // `build_value()` answers a zero year 0, which adds no condition.
    let year = year.filter(|year| !matches!(year, DateCompare::One(_, 0)));
    let week_days = |name| numbers(get(name), compare, (1, 7));
    for (unit, asked) in [
        (DateUnit::Year, year),
        (DateUnit::Month, month),
        (DateUnit::Week(start_of_week), week),
        (DateUnit::DayOfYear, year_day),
        (DateUnit::Day, day),
        (DateUnit::DayOfWeek, week_days("dayofweek")?),
        (DateUnit::DayOfWeekIso, week_days("dayofweek_iso")?),
    ] {
        checks.extend(asked.map(|asked| DateCheck::Part(unit, asked)));
    }
    let clock = [
        (DateUnit::Hour, numbers(get("hour"), compare, (0, 23))?),
        (DateUnit::Minute, numbers(get("minute"), compare, (0, 59))?),
        (DateUnit::Second, numbers(get("second"), compare, (0, 59))?),
    ];
    match compare {
        Compare::One(compare) => {
            let [hour, minute, second] =
                clock.map(|(_, asked)| asked.as_ref().map(first).map(u64::from));
            checks.extend(clock_condition(hour, minute, second).map(|time| timed(time, compare)));
        }
        _ => {
            for (unit, asked) in clock {
                checks.extend(asked.map(|asked| DateCheck::Part(unit, asked)));
            }
        }
    }
    Some(checks)
}

/// A condition on the time of day compared by `compare`.
fn timed(time: TimeCondition, compare: Comparison) -> DateCheck {
    let part = |unit, number| DateCheck::Part(unit, DateCompare::One(compare, number));
    match time {
        TimeCondition::Hour(hour) => part(DateUnit::Hour, hour),
        TimeCondition::Minute(minute) => part(DateUnit::Minute, minute),
        TimeCondition::Formatted { format, time } => DateCheck::Formatted {
            format,
            compare,
            time,
        },
        TimeCondition::Second(second) => part(DateUnit::Second, second),
        TimeCondition::Week {
            week,
            start_of_week,
        } => part(DateUnit::Week(start_of_week), week),
    }
}

/// The first number of `asked`.
fn first(asked: &DateCompare) -> u32 {
    part(match asked {
        DateCompare::One(_, number) | DateCompare::Between(number, ..) => *number,
        DateCompare::In(numbers, _) => numbers.first().copied().unwrap_or_default(),
    })
}

fn part(number: u64) -> u32 {
    u32::try_from(number).unwrap_or(u32::MAX)
}

/// `build_value()` of `value` with its comparison, each number in bounds:
/// none for no value, `None` for one not served.
fn numbers(
    value: Option<&Value>,
    compare: Compare,
    (least, most): (u64, u64),
) -> Option<Option<DateCompare>> {
    let Some(value) = value else {
        return Some(None);
    };
    let within = |value: &Value| number(value).filter(|n| (least..=most).contains(n));
    let given = match value {
        Value::Array(values) if values.len() <= hyscribe_ext::MAX_QUERY_LIST => {
            values.iter().map(|(_, value)| within(value)).collect()
        }
        Value::Array(_) => None,
        value => within(value).map(|number| vec![number]),
    };
    let listed = matches!(value, Value::Array(_));
    Some(Some(match (compare, given?.as_slice()) {
        (Compare::One(compare), [number]) if !listed => DateCompare::One(compare, *number),
        (Compare::In(inside), numbers @ [_, ..]) => DateCompare::In(numbers.to_vec(), inside),
        (Compare::Between(inside), [number]) if !listed => {
            DateCompare::Between(*number, *number, inside)
        }
        (Compare::Between(inside), [from, to]) => DateCompare::Between(*from, *to, inside),
        _ => return None,
    }))
}

/// The number `value` is: whole, or digits alone.
fn number(value: &Value) -> Option<u64> {
    match value {
        Value::Int(n) => u64::try_from(*n).ok(),
        Value::String(text) if !text.is_empty() && text.iter().all(u8::is_ascii_digit) => {
            std::str::from_utf8(text).unwrap_or("").parse().ok()
        }
        _ => None,
    }
}

/// `build_mysql_datetime()`: a list of a date's parts, or a date written
/// from its year on, the parts left out the first or, `to_end`, the last
/// there are, or, in none of those forms, a date of a form the REST
/// schema takes, which `date_create()` reads in the site's zone `site.0`
/// unless it gives its own and PHP writes back in that zone. A list
/// without a year takes the one that zone sees at the request's clock
/// `site.1`, as `current_time( 'Y' )` does. Any other text, and a date
/// naming no calendar day, are not served.
fn whole(moment: &Value, to_end: bool, site: (Zone, i64)) -> Option<String> {
    const PARTS: [&str; 6] = ["year", "month", "day", "hour", "minute", "second"];
    let mut given = [None; 6];
    match moment {
        Value::Array(entries) => {
            for (key, value) in entries {
                let Key::String(key) = key else {
                    return None;
                };
                let mut parts = PARTS.iter().zip(&mut given);
                let (_, slot) = parts.find(|(name, _)| name.as_bytes() == key)?;
                *slot = Some(number(value)?);
            }
        }
        moment => {
            let text = String::from_utf8(moment.to_php_string()).ok()?;
            given = match of_parts(&text) {
                Some(given) => given,
                // In none of those forms: PHP's `date_create()` of the
                // text, of the forms the REST schema takes.
                None => {
                    let local = site_time(site.0, text.as_bytes())?;
                    return real_date(&text).then_some(local);
                }
            };
        }
    }
    let [year, month, day, hour, minute, second] = given;
    let year = match year {
        Some(year) if year <= 9999 => part(year),
        Some(_) => return None,
        None => part(format_unix("Y", site.1, site.0).parse().unwrap_or_default()),
    };
    let or = |part: Option<u64>, least, most| part.unwrap_or(if to_end { most } else { least });
    let month = part(or(month, 1, 12));
    let last = (28..=31)
        .rev()
        .find(|day| wp_checkdate(month, *day, year))?;
    let day = part(or(day, 1, last.into()));
    let clock = [or(hour, 0, 23), or(minute, 0, 59), or(second, 0, 59)];
    let [hour, minute, second] = clock;
    let valid = wp_checkdate(month, day, year) && hour < 24 && minute < 60 && second < 60;
    valid.then(|| format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}"))
}

/// The parts of a date written from its year on: `2026`, then each part
/// after its separator, two digits each. None for any other text, and
/// for an hour with no minute, which is none of the forms.
fn of_parts(date: &str) -> Option<[Option<u64>; 6]> {
    let digits = |text: &str| text.bytes().all(|b| b.is_ascii_digit());
    let (year, mut rest) = date.split_at_checked(4)?;
    if !digits(year) {
        return None;
    }
    let mut given = [None; 6];
    let [first, parts @ ..] = &mut given;
    *first = year.parse().ok();
    for (slot, separator) in parts.iter_mut().zip(["-", "-", " ", ":", ":"]) {
        if rest.is_empty() {
            break;
        }
        let after = rest.strip_prefix(separator)?;
        let (part, tail) = after.split_at_checked(2)?;
        if !digits(part) {
            return None;
        }
        *slot = part.parse().ok();
        rest = tail;
    }
    // An hour alone is none of the forms.
    if !rest.is_empty() || given[3].is_some() && given[4].is_none() {
        return None;
    }
    Some(given)
}

/// `checkdate()` of the calendar day a date text starts with, which
/// `date_create()` refuses when it names none, a 30th of February. Text
/// the schema took begins with a `Y-m-d` of ten bytes; a part that
/// parses to no number is no day.
fn real_date(text: &str) -> bool {
    let mut parts = text.get(..10).unwrap_or_default().split('-');
    let number = |part: Option<&str>| part.unwrap_or_default().parse().unwrap_or(u32::MAX);
    let (year, month, day) = (
        number(parts.next()),
        number(parts.next()),
        number(parts.next()),
    );
    wp_checkdate(month, day, year)
}

#[cfg(test)]
mod tests;
