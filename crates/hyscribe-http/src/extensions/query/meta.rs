// SPDX-License-Identifier: AGPL-3.0-or-later

//! `meta_key` and `meta_query` as `WP_Meta_Query` reads them: first order
//! clauses of a string key, nested under `AND` or `OR`, compared as text or
//! by the casts served, and the names an `orderby` sorts by them with.

use hyscribe_model::{
    Clause, Group, MetaCast, MetaClause, MetaCompare, MetaQuery, MetaTest, OrderBy,
};
use hyscribe_phpser::{Key, Value, lookup, php_trim};

use super::terms::{any, count};

/// How many queries nest in one another.
const MAX_DEPTH: usize = 4;

/// The most clauses: each is a join in PHP, of which the database takes 61
/// tables with the posts'.
const MAX_CLAUSES: usize = 60;

/// `parse_orderby()`'s keys that a clause of the same name does not take.
const POST_KEYS: [&[u8]; 14] = [
    b"post_name",
    b"post_author",
    b"post_date",
    b"post_title",
    b"post_modified",
    b"post_parent",
    b"post_type",
    b"ID",
    b"menu_order",
    b"comment_count",
    b"rand",
    b"post__in",
    b"post_parent__in",
    b"post_name__in",
];

/// A meta query and how an order names its clauses.
#[derive(Debug, PartialEq)]
pub(in crate::extensions) struct Asked {
    pub(in crate::extensions) query: MetaQuery,
    /// One for each first order clause, in depth.
    clauses: Vec<Named>,
}

#[derive(Debug, PartialEq)]
struct Named {
    /// The clause's key in its query, when it is text.
    name: Option<Vec<u8>>,
    /// `key` as given.
    key: Vec<u8>,
    /// Whether every post found has a row of the clause to sort by.
    sorts: bool,
}

impl Asked {
    /// What `orderby` sorts by for `key` when a clause gives it, as
    /// `parse_orderby()` looks: the first clause by `meta_value`,
    /// `meta_value_num` or its meta key, any by its name. The outer `None`
    /// is a clause not every post found has a row of, a name two share, or
    /// one PHP itself gives a clause.
    pub(super) fn order(&self, key: &[u8]) -> Option<Option<OrderBy>> {
        if POST_KEYS.contains(&key) {
            return Some(None);
        }
        let first = self.clauses.first();
        let (at, number) = if key == b"meta_value_num" {
            (0, true)
        } else if key == b"meta_value" || first.is_some_and(|first| first.key == key) {
            (0, false)
        } else {
            let named = |clause: &Named| clause.name.as_deref() == Some(key);
            let Some(at) = self.clauses.iter().position(named) else {
                return (!alias(key)).then_some(None);
            };
            if self.clauses.iter().skip(at + 1).any(named) {
                return None;
            }
            (at, false)
        };
        let sorts = self.clauses.get(at).is_some_and(|clause| clause.sorts);
        sorts.then_some(Some(match number {
            true => OrderBy::MetaNumber(at),
            false => OrderBy::Meta(at),
        }))
    }
}

/// Whether `key` is a name `WP_Meta_Query` makes: a join's alias, or a taken
/// name with its number.
fn alias(key: &[u8]) -> bool {
    let joined = |rest: &[u8]| rest.first().is_some_and(u8::is_ascii_digit);
    key.strip_prefix(b"mt").is_some_and(joined) || key.ends_with(b"postmeta") || key.contains(&b'-')
}

/// `WP_Meta_Query::parse_query_vars()`: the clause `meta_key` and the
/// variables beside it make, then `meta_query`, both to be met. `None`
/// inside for no clause; `None` when it is not served.
pub(in crate::extensions) fn asked<'a>(
    get: impl Fn(&str) -> Option<&'a Value>,
) -> Option<Option<Asked>> {
    let given = |name| get(name).filter(|value| !value.is_empty());
    let value = get("meta_value").filter(|value| match value {
        Value::Null => false,
        Value::String(text) => !text.is_empty(),
        Value::Array(list) => !list.is_empty(),
        _ => true,
    });
    let nested = meta_query(get("meta_query").unwrap_or(&Value::Null))?;
    let Some(key) = given("meta_key") else {
        return value.is_none().then_some(nested);
    };
    let fields = [
        ("key", Some(key)),
        ("compare", given("meta_compare")),
        ("type", given("meta_type")),
        ("value", value),
    ];
    let field = |(name, value): (&str, Option<&Value>)| {
        value.map(|value| (Key::String(name.into()), value.clone()))
    };
    let fields: Vec<_> = fields.into_iter().filter_map(field).collect();
    let (clause, named) = first_order(None, &fields)?;
    let mut clauses = vec![Clause::One(clause)];
    let mut names = vec![named];
    if let Some(nested) = nested {
        clauses.push(Clause::Group(nested.query));
        names.extend(nested.clauses);
    }
    let query = Group {
        any: false,
        clauses,
    };
    (count(&query) <= MAX_CLAUSES).then_some(Some(Asked {
        query,
        clauses: names,
    }))
}

/// A user list's `meta_query`, `None` inside for no clause: first order
/// clauses of a key, or of its value compared as text for equality, a part
/// or a pattern.
pub(in crate::extensions) fn of_users(asked: &Value) -> Option<Option<MetaQuery>> {
    let query = meta_query(asked)?.map(|asked| asked.query);
    let served = |clause: &Clause<MetaClause>| {
        let Clause::One(clause) = clause else {
            return false;
        };
        let test = match clause.test {
            MetaTest::Exists => true,
            MetaTest::Is(compare, _) => !matches!(
                compare,
                MetaCompare::More | MetaCompare::AtLeast | MetaCompare::Less | MetaCompare::AtMost
            ),
            _ => false,
        };
        test && clause.cast == MetaCast::Char
    };
    let all = query.iter().flat_map(|query| &query.clauses).all(served);
    all.then_some(query)
}

/// `meta_query`: `None` inside for no clause.
fn meta_query(asked: &Value) -> Option<Option<Asked>> {
    let Value::Array(entries) = asked else {
        return Some(None);
    };
    let asked = group(entries, MAX_DEPTH)?;
    let held = asked.as_ref().map_or(0, |asked| count(&asked.query));
    (held <= MAX_CLAUSES).then_some(asked)
}

/// `sanitize_query()`: the clauses of `entries`, none for none; an entry
/// that is no array is no clause. A list as `relation` is not served, nor
/// two negative clauses on one key with `AND`, which share a join.
fn group(entries: &[(Key, Value)], depth: usize) -> Option<Option<Asked>> {
    if depth == 0 || matches!(lookup(entries, "relation"), Some(Value::Array(_))) {
        return None;
    }
    let mut clauses = Vec::new();
    let mut names: Vec<Named> = Vec::new();
    let mut negative: Vec<Vec<u8>> = Vec::new();
    for (name, entry) in entries {
        let Value::Array(fields) = entry else {
            continue;
        };
        if ["key", "value"]
            .iter()
            .any(|key| lookup(fields, key).is_some())
        {
            let (clause, named) = first_order(Some(name), fields)?;
            if matches!(
                clause.test,
                MetaTest::Is(MetaCompare::NotEqual | MetaCompare::NotLike, _)
                    | MetaTest::In(false, _)
            ) {
                negative.push(named.key.clone());
            }
            clauses.push(Clause::One(clause));
            names.push(named);
        } else if let Some(nested) = group(fields, depth - 1)? {
            clauses.push(Clause::Group(nested.query));
            names.extend(nested.clauses);
        }
    }
    let any = any(entries);
    if any && clauses.len() > 1 {
        names.iter_mut().for_each(|named| named.sorts = false);
    }
    negative.sort();
    if !any && !negative.is_sorted_by(|a, b| a < b) {
        return None;
    }
    Some((!clauses.is_empty()).then_some(Asked {
        query: Group { any, clauses },
        clauses: names,
    }))
}

/// A first order clause as `get_sql_for_clause()` reads it, and how an
/// order names it. Regular expressions compare text only, and `NOT EXISTS`
/// keeps the blanks around its key, so a key with them is not served.
fn first_order(name: Option<&Key>, fields: &[(Key, Value)]) -> Option<(MetaClause, Named)> {
    let get = |name| lookup(fields, name);
    let Some(Value::String(key)) = get("key") else {
        return None;
    };
    if get("compare_key").is_some() || get("type_key").is_some() {
        return None;
    }
    let cast = cast(get("type"))?;
    let value =
        get("value").filter(|value| !matches!(value, Value::Array(list) if list.is_empty()));
    let compare = match get("compare").filter(|compare| **compare != Value::Null) {
        Some(Value::Array(_)) => return None,
        Some(compare) => compare.to_php_string().to_ascii_uppercase(),
        None if matches!(value, Some(Value::Array(_))) => b"IN".to_vec(),
        None => b"=".to_vec(),
    };
    let one = match compare.as_slice() {
        b"!=" => MetaCompare::NotEqual,
        b">" => MetaCompare::More,
        b">=" => MetaCompare::AtLeast,
        b"<" => MetaCompare::Less,
        b"<=" => MetaCompare::AtMost,
        b"LIKE" => MetaCompare::Like,
        b"NOT LIKE" => MetaCompare::NotLike,
        b"REGEXP" | b"RLIKE" => MetaCompare::Regexp,
        b"NOT REGEXP" => MetaCompare::NotRegexp,
        // `=`, `EXISTS` with a value and a comparison there is none of.
        _ => MetaCompare::Equal,
    };
    let within = |yes: &[u8]| compare == yes;
    let test = match (compare.as_slice(), value) {
        (b"NOT EXISTS", _) if php_trim(key) != key.as_slice() => return None,
        (b"NOT EXISTS", _) => MetaTest::Missing,
        (_, None) => MetaTest::Exists,
        (b"IN" | b"NOT IN", Some(value)) => MetaTest::In(within(b"IN"), values(value)?),
        (b"BETWEEN" | b"NOT BETWEEN", Some(value)) => {
            let mut bounds = values(value)?.into_iter();
            MetaTest::Between(within(b"BETWEEN"), [bounds.next()?, bounds.next()?])
        }
        (_, Some(_))
            if cast != MetaCast::Char
                && matches!(one, MetaCompare::Regexp | MetaCompare::NotRegexp) =>
        {
            return None;
        }
        (_, Some(Value::String(value))) => MetaTest::Is(one, text(php_trim(value))),
        (_, Some(value)) => MetaTest::Is(one, single(value)?),
    };
    let named = Named {
        name: match name {
            Some(Key::String(name)) if !name.is_empty() => Some(name.clone()),
            _ => None,
        },
        key: key.clone(),
        sorts: test != MetaTest::Missing,
    };
    let key = text(php_trim(key));
    Some((MetaClause { key, test, cast }, named))
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// A string or an integer as the statement compares it.
fn single(value: &Value) -> Option<String> {
    match value {
        Value::String(value) => Some(text(value)),
        Value::Int(value) => Some(value.to_string()),
        _ => None,
    }
}

/// The values of a list comparison: a list as it is, a text split at commas
/// and blanks.
fn values(value: &Value) -> Option<Vec<String>> {
    let separates = |c| matches!(c, ',' | ' ' | '\t'..='\r');
    let values: Vec<String> = match value {
        Value::Array(list) => {
            let at = |(i, (key, value)): (usize, &(Key, Value))| match key {
                Key::Int(at) if usize::try_from(*at) == Ok(i) => single(value),
                _ => None,
            };
            list.iter().enumerate().map(at).collect::<Option<_>>()?
        }
        value => {
            let text = single(value)?;
            let mut rest = text.as_str();
            let mut parts = Vec::new();
            while let Some((part, after)) = rest.split_once(separates) {
                parts.push(part.to_owned());
                rest = after.trim_start_matches(separates);
            }
            parts.push(rest.to_owned());
            parts
        }
    };
    (values.len() <= hyscribe_ext::MAX_QUERY_LIST).then_some(values)
}

/// `get_cast_for_type()`; `None` for `BINARY` and a `NUMERIC` of its own
/// digits, and for digits the database refuses.
fn cast(asked: Option<&Value>) -> Option<MetaCast> {
    let Some(asked) = asked.filter(|asked| !asked.is_empty()) else {
        return Some(MetaCast::Char);
    };
    let asked = asked.as_bytes()?.to_ascii_uppercase();
    Some(match asked.as_slice() {
        b"SIGNED" | b"NUMERIC" => MetaCast::Signed,
        b"UNSIGNED" => MetaCast::Unsigned,
        b"DATE" => MetaCast::Date,
        b"DATETIME" => MetaCast::DateTime,
        b"TIME" => MetaCast::Time,
        b"DECIMAL" => MetaCast::Decimal(10, 0),
        b"BINARY" => return None,
        other if other.starts_with(b"NUMERIC(") => return None,
        other => match other.strip_prefix(b"DECIMAL(") {
            Some(digits) => decimal(digits)?,
            None => MetaCast::Char,
        },
    })
}

/// `10)`, `10,2)` or `10, 2)`.
fn decimal(digits: &[u8]) -> Option<MetaCast> {
    let digits = std::str::from_utf8(digits.strip_suffix(b")")?).ok()?;
    let (whole, decimals) = digits.split_once(',').unwrap_or((digits, "0"));
    let decimals = decimals.strip_prefix(' ').unwrap_or(decimals);
    let number = |digits: &str| {
        let plain = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
        plain.then(|| digits.parse::<u8>().ok()).flatten()
    };
    let (whole, decimals) = (number(whole)?, number(decimals)?);
    let held = (1..=65).contains(&whole) && decimals <= whole.min(30);
    held.then_some(MetaCast::Decimal(whole, decimals))
}
