// SPDX-License-Identifier: AGPL-3.0-or-later

//! `main-query` (SDK 0.9, ADR 0033): `WP_Query`'s methods on the main query
//! while `pre_get_posts` and the clause filters run. A join names a table
//! the `[database]` grant covers and the columns it reads, which must be
//! the table's; its derived table is checked as `$wpdb` statements are.
//! Conditions and orders name the posts columns or the columns of the
//! extension's own joins, and their values are bound.

use hyscribe_phpser::{Key, Value};
use hyscribe_sqlcheck::CheckedStatement;
use hyscribe_sqlcheck::clauses::{
    Children, Column, Compare, Condition, Join, JoinKind, Operand, clause_count,
};

use super::{
    SdkError, State, answering, columns, crossed, denied, granted, lifted, meta_keys, own_type,
    refused, table_prefix,
};
use crate::main_query::{
    FLAGS, MainQuery, POSTS_CLAUSES, POSTS_JOIN, POSTS_ORDERBY, POSTS_WHERE, PRE_GET_POSTS,
};
use crate::value::Lifted;

/// Every hook `get` and `is` are served on.
const ALL: [&str; 5] = [
    PRE_GET_POSTS,
    POSTS_WHERE,
    POSTS_JOIN,
    POSTS_ORDERBY,
    POSTS_CLAUSES,
];

/// The most vars `set` sets, and the longest name and value.
const MAX_VARS: usize = 64;
const MAX_NAME: usize = 64;
const MAX_VALUE: usize = 64 << 10;

/// A budget of conditions spent, as the call's refusal.
fn spent(why: &'static str) -> SdkError {
    SdkError::Invalid(why.into())
}

/// Runs `run` on the main query while one of `hooks` runs, with the
/// extension's place. Not generic, so each of its refusals counts once.
fn on(
    state: &State,
    hooks: &[&str],
    run: &mut dyn FnMut(&mut MainQuery, usize) -> Result<(), SdkError>,
) -> Result<(), SdkError> {
    let (_, shared, me) = answering(state, hooks)?;
    let mut main = shared
        .main_query
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match main.as_mut() {
        Some(main) => run(main, me),
        None => Err(SdkError::Failed("no main query is running".into())),
    }
}

pub(super) fn get(state: &State, name: &str) -> Result<Lifted, SdkError> {
    let mut got = Err(SdkError::Failed(String::new()));
    on(state, &ALL, &mut |main, _| {
        got = crossed(&main.get(name));
        Ok(())
    })?;
    got
}

/// The global conditional tag `name` while the main query's hooks run, which
/// PHP asks of the same query: none outside them or for a tag not held.
pub(super) fn held(state: &State, name: &str) -> Option<bool> {
    let (_, shared, _) = state.live().ok()?;
    let main = shared.main_query.lock();
    let main = main.unwrap_or_else(std::sync::PoisonError::into_inner);
    let main = main.as_ref().filter(|_| FLAGS.contains(&name))?;
    Some(main.is(name))
}

pub(super) fn is(state: &State, name: &str) -> Result<bool, SdkError> {
    if !FLAGS.contains(&name) {
        return Err(SdkError::Invalid(format!(
            "{name} is not a conditional tag served"
        )));
    }
    let mut held = false;
    on(state, &ALL, &mut |main, _| {
        held = main.is(name);
        Ok(())
    })?;
    Ok(held)
}

/// `$query->set( $name, $value )`: a var the site serves, any meta key or
/// taxonomy it names granted.
pub(super) fn set(state: &State, name: &str, value: Lifted) -> Result<(), SdkError> {
    if name.is_empty() || name.len() > MAX_NAME || value.3.len() > MAX_VALUE {
        let why = "a var's name is 1 to 64 bytes and its value at most 64 KiB";
        return Err(SdkError::Invalid(why.into()));
    }
    let value = lifted(value)?;
    let entry = [(Key::String(name.as_bytes().to_vec()), value.clone())];
    meta_keys(&state.grants, &entry)?;
    if name == "tax_query" {
        taxonomies(state, &value)?;
    }
    let site = state.site()?.clone();
    on(state, &[PRE_GET_POSTS], &mut |main, me| {
        if !main.room_for(me, name, MAX_VARS) {
            return Err(SdkError::Invalid("at most 64 vars are set".into()));
        }
        site.main_query_var(name, &value, &main.current())
            .map_err(SdkError::Invalid)?;
        if matches!(name, "meta_query" | "tax_query") {
            let clauses = clause_count(&value);
            main.spend(clauses).map_err(spent)?;
        }
        main.set(me, name, value.clone());
        Ok(())
    })
}

/// The taxonomies a `tax_query` names at any depth, each granted for
/// reading.
fn taxonomies(state: &State, query: &Value) -> Result<(), SdkError> {
    for (_, clause) in query.as_array().unwrap_or_default() {
        if let Some(taxonomy) = clause.get_str("taxonomy") {
            let taxonomy = String::from_utf8_lossy(&taxonomy.to_php_string()).into_owned();
            state.grants.read_taxonomy(&taxonomy).map_err(denied)?;
        }
        taxonomies(state, clause)?;
    }
    Ok(())
}

/// `join`'s derived table, checked: a table the grant covers and columns it
/// has.
fn derived_table(state: &mut State, join: &Join) -> Result<CheckedStatement, SdkError> {
    let prefix = table_prefix(state)?;
    let found = columns(state, &format!("{prefix}{}", join.table()))?;
    let known = |name: &str| {
        found
            .iter()
            .any(|(column, _, _)| column.eq_ignore_ascii_case(name))
    };
    if let Some(missing) = join.read().find(|name| !known(name)) {
        return Err(SdkError::Invalid(format!(
            "{} has no column {missing}",
            join.table()
        )));
    }
    let (derived, _) = granted(state, || join.derived(&prefix).map_err(refused))?;
    Ok(derived)
}

/// `posts_join`'s `JOIN`: a table the grant covers, its columns its own,
/// the derived table checked.
pub(super) fn add_join(
    state: &mut State,
    names: (&str, &str, &str),
    read: &[String],
    left: bool,
) -> Result<(), SdkError> {
    let kind = if left {
        JoinKind::Left
    } else {
        JoinKind::Inner
    };
    let join = Join::new(names, read, kind).map_err(refused)?;
    let derived = derived_table(state, &join)?;
    on(state, &[POSTS_JOIN, POSTS_CLAUSES], &mut |main, me| {
        let (join, derived) = (join.clone(), derived.clone());
        main.spec.join(me, join, derived).map_err(refused)
    })
}

/// `posts_where`'s `AND {column} {compare} {value}`.
pub(super) fn add_where(
    state: &mut State,
    text: &str,
    compare: &str,
    value: Lifted,
) -> Result<(), SdkError> {
    let prefix = table_prefix(state)?;
    let column = Column::parse(text, &prefix).map_err(refused)?;
    let compare = Compare::parse(compare).map_err(refused)?;
    let operand = Operand::parse(compare, &lifted(value)?).map_err(refused)?;
    let condition = Condition {
        column,
        compare,
        operand,
    };
    on(state, &[POSTS_WHERE, POSTS_CLAUSES], &mut |main, me| {
        main.spend(1).map_err(spent)?;
        main.spec.condition(me, condition.clone()).map_err(refused)
    })
}

/// `AND ID IN ( ... )` of the posts that meet `conditions` on the rows of
/// `table` themselves or through a published child of `child_type`, a type
/// the extension registered.
pub(super) fn add_where_children(
    state: &mut State,
    (table, key): (&str, &str),
    conditions: Vec<(String, String, Lifted)>,
    child_type: &str,
) -> Result<(), SdkError> {
    let (_, shared, me) = answering(state, &[POSTS_WHERE, POSTS_CLAUSES])?;
    own_type(state, (&shared, me), child_type)?;
    let conditions = conditions.into_iter().map(|(column, compare, value)| {
        let compare = Compare::parse(&compare).map_err(refused)?;
        let operand = Operand::parse(compare, &lifted(value)?).map_err(refused)?;
        Ok((column, compare, operand))
    });
    let conditions = conditions.collect::<Result<Vec<_>, SdkError>>()?;
    let children = Children::new((table, key), conditions, child_type).map_err(refused)?;
    let derived = derived_table(state, children.join())?;
    on(state, &[POSTS_WHERE, POSTS_CLAUSES], &mut |main, _| {
        main.spend(children.conditions().len()).map_err(spent)?;
        let (children, derived) = (children.clone(), derived.clone());
        main.spec.children(children, derived).map_err(refused)
    })
}

/// `posts_orderby`'s `ORDER BY` in place of core's: each column ascending
/// when its flag is set.
pub(super) fn set_orderby(state: &mut State, sorts: Vec<(String, bool)>) -> Result<(), SdkError> {
    let prefix = table_prefix(state)?;
    let order = sorts.iter().map(|(text, ascending)| {
        let column = Column::parse(text, &prefix).map_err(refused)?;
        Ok((column, *ascending))
    });
    let order = order.collect::<Result<Vec<_>, SdkError>>()?;
    on(state, &[POSTS_ORDERBY, POSTS_CLAUSES], &mut |main, me| {
        main.spec.order(me, order.clone()).map_err(refused)
    })
}
