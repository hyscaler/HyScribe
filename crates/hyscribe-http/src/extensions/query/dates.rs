// SPDX-License-Identifier: AGPL-3.0-or-later

//! `date_query` as `WP_Date_Query` reads it, as far as the time conditions
//! of a list serve: first order clauses of a `year`, `month`, `day`,
//! `hour`, `minute`, `second` or `week` of one number each, compared by `=`
//! and all met. A `before` or `after`, another unit, a list of values, a
//! nested query, `OR` between clauses and a value `WP_Date_Query` warns of
//! (a month past 12, a day not in its month) are not served.

use hyscribe_model::{PostQuery, TimeCondition};
use hyscribe_phpser::{Key, Value, lookup};

use crate::query::clock_condition;

/// The first order clause's keys served, with their smallest and largest
/// value: the validation of `WP_Date_Query::validate_date_values()`, `week`
/// to the 52 every year has.
const UNITS: [(&str, u64, u64); 7] = [
    ("year", 0, u64::MAX),
    ("month", 1, 12),
    ("day", 1, 31),
    ("hour", 0, 23),
    ("minute", 0, 59),
    ("second", 0, 59),
    ("week", 1, 52),
];

/// The most clauses served: each adds conditions to the statement.
const MAX_CLAUSES: usize = 8;

/// Adds the conditions of `asked` to `query`; `None` when it is not served.
/// `start_of_week` is the `start_of_week` option, which a week's mode takes.
pub(super) fn date_query(
    query: &mut PostQuery,
    asked: Option<&Value>,
    start_of_week: i64,
) -> Option<()> {
    // `! empty()` and `is_array()`: any other value asks for no condition.
    let Some(Value::Array(entries)) = asked.filter(|asked| !asked.is_empty()) else {
        return Some(());
    };
    let listed = entries
        .iter()
        .any(|(key, value)| *key == Key::Int(0) && *value != Value::Null);
    let clauses: Vec<&[(Key, Value)]> = if listed {
        let mut clauses = Vec::new();
        for (key, value) in entries {
            match (key, value) {
                (Key::Int(_), Value::Array(clause)) => clauses.push(clause.as_slice()),
                (Key::Int(_), _) => {}
                (Key::String(name), _) if name == b"relation" => {}
                _ => return None,
            }
        }
        let any = lookup(entries, "relation")
            .is_some_and(|relation| relation.to_php_string().eq_ignore_ascii_case(b"or"));
        if clauses.len() > MAX_CLAUSES || any && clauses.len() > 1 {
            return None;
        }
        clauses
    } else {
        vec![entries.as_slice()]
    };
    for clause in clauses {
        one(query, clause, start_of_week)?;
    }
    Some(())
}

/// The number a clause's `value` is: whole, or digits alone.
fn number(value: &Value) -> Option<u64> {
    match value {
        Value::Int(n) => u64::try_from(*n).ok(),
        Value::String(text) if !text.is_empty() && text.iter().all(u8::is_ascii_digit) => {
            std::str::from_utf8(text).ok()?.parse().ok()
        }
        _ => None,
    }
}

/// A first order clause: its time conditions are added to `query`.
fn one(query: &mut PostQuery, clause: &[(Key, Value)], start_of_week: i64) -> Option<()> {
    let mut given: [Option<u64>; 7] = [None; 7];
    for (key, value) in clause {
        let Key::String(name) = key else {
            return None;
        };
        match &name[..] {
            // The default comparison, and a relation no clause of one uses.
            b"relation" => {}
            b"compare" if value.as_bytes() == Some(b"=") => {}
            name => {
                let (held, &(_, least, most)) = given
                    .iter_mut()
                    .zip(UNITS.iter())
                    .find(|(_, (unit, ..))| unit.as_bytes() == name)?;
                let value = number(value).filter(|value| (least..=most).contains(value))?;
                *held = Some(value);
            }
        }
    }
    let [year, month, day, hour, minute, second, week] = given;
    // `wp_checkdate()` of the day and month, in the year or in a leap one.
    if let (Some(month), Some(day)) = (month, day) {
        let part = |value: u64| u32::try_from(value).unwrap_or(u32::MAX);
        let year = year.map_or(2012, part);
        if !hyscribe_write::posts::wp_checkdate(part(month), part(day), year) {
            return None;
        }
    }
    let mut conflict = false;
    // A zero year adds no condition, as `build_value()` answers it.
    let mut set = |held: &mut Option<u64>, value: Option<u64>| {
        let Some(value) = value.filter(|&value| value != 0) else {
            return;
        };
        conflict |= held.is_some_and(|held| held != value);
        held.get_or_insert(value);
    };
    set(&mut query.year, year);
    set(&mut query.month, month);
    set(&mut query.day, day);
    // Two clauses naming different years, months or days match nothing.
    if conflict {
        query.include = Some(Vec::new());
    }
    query.time.extend(clock_condition(hour, minute, second));
    query.time.extend(week.map(|week| TimeCondition::Week {
        week,
        start_of_week,
    }));
    Some(())
}

#[cfg(test)]
mod tests;
