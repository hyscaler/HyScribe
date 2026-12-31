// SPDX-License-Identifier: AGPL-3.0-or-later

//! The privacy requests WordPress keeps in the posts table, rows of the post
//! type `user_request` holding the address of who asked, are no extension's,
//! whatever its grant of that table. Each relation of the posts table in a
//! `FROM` list takes the condition
//! `NOT (<relation>.post_type <=> 'user_request')` where it holds for the
//! rows the relation gives: in `WHERE`, or in the `ON` of the lowest join
//! that pads the relation with NULL. Written with `<>`, it would have the
//! server read the index of the types in place of the one it chose, and
//! give rows without an `ORDER BY` in another order than PHP's. A write
//! never gives a row that type, and never replaces a row by its id, which
//! could be a request's.

use sqlparser::ast::{
    Assignment, BinaryOperator, Expr, Ident, Join, JoinConstraint, JoinOperator, ObjectName,
    ObjectNamePart, Query, Select, SelectItem, SetExpr, TableFactor, TableWithJoins, UnaryOperator,
    Value,
};

use super::{POST_COLUMNS, R, assigned, literal, need, not_allowed, visible};

/// The post type of the requests.
const REQUESTS: &str = "user_request";

/// The column of a post's type.
const TYPE: &str = "post_type";

pub(super) const MADE: &str =
    "a post type other than a literal of letters, digits, _ and - or user_request";

const REPLACED: &str = "REPLACE or ON DUPLICATE KEY UPDATE into the posts table by ID";

/// Whether `table` is the posts table.
pub(super) fn is_posts(prefix: &str, table: &str) -> bool {
    table
        .strip_prefix(prefix)
        .is_some_and(|name| name.eq_ignore_ascii_case("posts"))
}

/// The name the posts table is visible by in `factor`, if it is that table.
fn posts_relation(prefix: &str, factor: &TableFactor) -> Option<String> {
    let TableFactor::Table { name, .. } = factor else {
        return None;
    };
    let table = name.0.last().and_then(ObjectNamePart::as_ident);
    let posts = table.is_some_and(|table| is_posts(prefix, &table.value));
    visible(factor).filter(|_| posts)
}

/// `NOT (<name>.post_type <=> 'user_request')`.
fn unrequested(name: &str) -> Expr {
    let column = vec![Ident::with_quote('`', name), Ident::with_quote('`', TYPE)];
    let requests = Value::SingleQuotedString(REQUESTS.into());
    let request = Expr::BinaryOp {
        left: Box::new(Expr::CompoundIdentifier(column)),
        op: BinaryOperator::Spaceship,
        right: Box::new(Expr::Value(requests.with_empty_span())),
    };
    Expr::UnaryOp {
        op: UnaryOperator::Not,
        expr: Box::new(Expr::Nested(Box::new(request))),
    }
}

/// `expr AND condition`.
fn conjoined(expr: Expr, condition: Expr) -> Expr {
    Expr::BinaryOp {
        left: Box::new(expr),
        op: BinaryOperator::And,
        right: Box::new(condition),
    }
}

/// `condition` joined to `expr` by `AND`, after it.
fn and(expr: &mut Option<Expr>, condition: Expr) {
    *expr = Some(match expr.take() {
        None => condition,
        Some(expr) => conjoined(expr, condition),
    });
}

/// Whether `join` is a `RIGHT JOIN`, which pads every relation before it.
fn pads(join: &Join) -> bool {
    matches!(
        join.join_operator,
        JoinOperator::Right(_) | JoinOperator::RightOuter(_)
    )
}

/// The index of the first `RIGHT JOIN` from `at` on.
fn padded_from(joins: &[Join], at: usize) -> Option<usize> {
    joins
        .iter()
        .skip(at)
        .position(pads)
        .map(|found| found.saturating_add(at))
}

/// The constraint of an outer join, which pads a side with NULL.
fn outer(operator: &mut JoinOperator) -> Option<&mut JoinConstraint> {
    match operator {
        JoinOperator::Left(constraint)
        | JoinOperator::LeftOuter(constraint)
        | JoinOperator::Right(constraint)
        | JoinOperator::RightOuter(constraint) => Some(constraint),
        _ => None,
    }
}

/// Each relation of the posts table in `from` kept from the requests' rows,
/// by a condition in `selection` or in the `ON` of the join that pads it.
pub(super) fn keep_out(
    prefix: &str,
    from: &mut [TableWithJoins],
    selection: &mut Option<Expr>,
) -> R<()> {
    for table in from {
        let TableWithJoins { relation, joins } = table;
        // The conditions of the relations a join pads, by the join's index.
        let mut padded = Vec::new();
        let mut place = |name: String, at: Option<usize>| match at {
            Some(at) => padded.push((at, unrequested(&name))),
            None => and(selection, unrequested(&name)),
        };
        if let Some(name) = posts_relation(prefix, relation) {
            place(name, padded_from(joins, 0));
        }
        for (at, join) in joins.iter().enumerate() {
            let Some(name) = posts_relation(prefix, &join.relation) else {
                continue;
            };
            match join.join_operator {
                JoinOperator::Left(_) | JoinOperator::LeftOuter(_) => place(name, Some(at)),
                _ => place(name, padded_from(joins, at.saturating_add(1))),
            }
        }
        for (at, join) in joins.iter_mut().enumerate() {
            let Some(constraint) = outer(&mut join.join_operator) else {
                continue;
            };
            for (_, condition) in padded.iter().filter(|(to, _)| *to == at) {
                let JoinConstraint::On(on) = &mut *constraint else {
                    return Err(not_allowed("an outer join over the posts table without ON"));
                };
                let kept = std::mem::replace(on, Expr::Value(Value::Null.with_empty_span()));
                *on = conjoined(kept, condition.clone());
            }
        }
    }
    Ok(())
}

/// Whether `value`, written as a post's type, is a literal of letters,
/// digits, `_` and `-` other than the requests' type, which no collation
/// compares equal to it.
pub(super) fn plain_type(value: &Expr) -> bool {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    let Some(text) = literal(value) else {
        return false;
    };
    text.bytes().all(plain) && !text.eq_ignore_ascii_case(REQUESTS)
}

/// Whether an assignment sets a post's type.
pub(super) fn sets_type(assignment: &Assignment) -> bool {
    assigned(assignment)
        .last()
        .is_some_and(|column| column.eq_ignore_ascii_case(TYPE))
}

/// Whether `expr`, an item of `select`'s list, is the type of a post that
/// `select` reads, which its condition keeps from the requests.
fn copied(prefix: &str, select: &Select, expr: &Expr) -> bool {
    let factors = select.from.iter().flat_map(|table| {
        std::iter::once(&table.relation).chain(table.joins.iter().map(|join| &join.relation))
    });
    let relations: Vec<Option<String>> = factors.map(|f| posts_relation(prefix, f)).collect();
    let (qualifier, column) = match expr {
        Expr::Identifier(column) => (None, column),
        Expr::CompoundIdentifier(parts) => match parts.as_slice() {
            [qualifier, column] => (Some(&qualifier.value), column),
            _ => return false,
        },
        _ => return false,
    };
    let read = match qualifier {
        // Unqualified, the column is a post's only where every relation is.
        None => !relations.is_empty() && relations.iter().all(Option::is_some),
        Some(qualifier) => relations.iter().flatten().any(|name| name == qualifier),
    };
    read && column.value.eq_ignore_ascii_case(TYPE)
}

/// The rows an `INSERT` or `REPLACE` gives the posts table: each with a
/// type [`plain_type`] allows or copied from a post the query reads, none
/// replacing or updating a row by its id.
pub(super) fn inserted(
    prefix: &str,
    columns: &[ObjectName],
    source: Option<&Query>,
    assignments: &[Assignment],
    by_id: bool,
) -> R<()> {
    let Some(source) = source else {
        let id = assignments.iter().any(|assignment| {
            let column = assigned(assignment).last().copied().unwrap_or_default();
            column.eq_ignore_ascii_case("ID")
        });
        need(!by_id || !id, REPLACED)?;
        return assignments
            .iter()
            .filter(|assignment| sets_type(assignment))
            .try_for_each(|assignment| need(plain_type(&assignment.value), MADE));
    };
    let names: Vec<&str> = columns
        .iter()
        .filter_map(|name| name.0.last().and_then(ObjectNamePart::as_ident))
        .map(|ident| ident.value.as_str())
        .collect();
    // Without a list of columns, a row gives every column in turn.
    let listed: Vec<&str> = match names.is_empty() {
        true => POST_COLUMNS.to_vec(),
        false => names,
    };
    let at = |column: &str| -> Vec<usize> {
        listed
            .iter()
            .enumerate()
            .filter(|(_, name)| name.eq_ignore_ascii_case(column))
            .map(|(at, _)| at)
            .collect()
    };
    need(!by_id || at("ID").is_empty(), REPLACED)?;
    let types = at(TYPE);
    if types.is_empty() {
        return Ok(());
    }
    match source.body.as_ref() {
        SetExpr::Values(values) => {
            for row in &values.rows {
                for at in &types {
                    need(row.content.get(*at).is_some_and(plain_type), MADE)?;
                }
            }
            Ok(())
        }
        SetExpr::Select(select) => {
            // `*` would move the type from its place in the list.
            let items: Option<Vec<&Expr>> = select
                .projection
                .iter()
                .map(|item| match item {
                    SelectItem::UnnamedExpr(expr) | SelectItem::ExprWithAlias { expr, .. } => {
                        Some(expr)
                    }
                    _ => None,
                })
                .collect();
            let items = items.unwrap_or_default();
            let kept = |item: &Expr| plain_type(item) || copied(prefix, select, item);
            for at in &types {
                need(items.get(*at).copied().is_some_and(kept), MADE)?;
            }
            Ok(())
        }
        _ => Err(not_allowed(MADE)),
    }
}
