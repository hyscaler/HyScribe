// SPDX-License-Identifier: AGPL-3.0-or-later

//! How many digits after the point MariaDB prints for a statement's
//! `DOUBLE` columns (ADR 0025): a fixed number for one made by `ROUND()` or
//! `TRUNCATE()`, which its text protocol keeps and the driver does not tell.

use sqlparser::ast::{
    BinaryOperator, Expr, Function, FunctionArg, FunctionArgExpr, FunctionArguments, Query, Select,
    SelectItem, SetExpr, Statement, UnaryOperator, Value,
};

/// MariaDB's mark of a `DOUBLE` whose digits are not fixed, and the end of
/// those that can be.
const NOT_FIXED: usize = 31;

/// What the division and the average of a value add to its digits
/// (`div_precision_increment`, which the host leaves at its default).
const DIVIDED: usize = 4;

/// The columns a statement answers, in order: those before its first `*`
/// and those after its last one, whose own number is not known.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Columns {
    before: Vec<Option<usize>>,
    after: Option<Vec<Option<usize>>>,
}

impl Columns {
    /// The fixed digits of the column `at` of `count`.
    pub(crate) fn digits(&self, at: usize, count: usize) -> Option<usize> {
        if let Some(digits) = self.before.get(at) {
            return *digits;
        }
        let after = self.after.as_ref()?;
        *after.get((at + after.len()).checked_sub(count)?)?
    }
}

/// The columns of a checked `SELECT`; none for a `UNION`'s, whose digits
/// come of every part, and for another statement.
pub(crate) fn columns(statement: &Statement) -> Columns {
    let mut columns = Columns::default();
    let Statement::Query(query) = statement else {
        return columns;
    };
    let Query { body, .. } = query.as_ref();
    let SetExpr::Select(select) = body.as_ref() else {
        return columns;
    };
    let Select { projection, .. } = select.as_ref();
    for item in projection {
        let digits = match item {
            SelectItem::UnnamedExpr(expr) | SelectItem::ExprWithAlias { expr, .. } => digits(expr),
            _ => {
                columns.after = Some(Vec::new());
                continue;
            }
        };
        columns
            .after
            .as_mut()
            .unwrap_or(&mut columns.before)
            .push(digits);
    }
    columns
}

/// The digits `expr` has where it is a `DOUBLE`, or those of a number it
/// stands beside; none where they are not fixed or hang on a column's type.
fn digits(expr: &Expr) -> Option<usize> {
    let digits = match expr {
        Expr::Nested(inner)
        | Expr::UnaryOp {
            op: UnaryOperator::Minus | UnaryOperator::Plus,
            expr: inner,
        } => digits(inner)?,
        Expr::Value(value) => match &value.value {
            Value::Number(text, _) if !text.contains('e') => {
                text.split_once('.').map_or(0, |(_, digits)| digits.len())
            }
            Value::Null => 0,
            _ => return None,
        },
        Expr::BinaryOp { left, op, right } => {
            let (left, right) = (digits(left)?, digits(right)?);
            match op {
                BinaryOperator::Plus
                | BinaryOperator::Minus
                | BinaryOperator::Multiply
                | BinaryOperator::Modulo => left.max(right),
                BinaryOperator::Divide => left.max(right) + DIVIDED,
                _ => return None,
            }
        }
        Expr::Case {
            conditions,
            else_result,
            ..
        } => {
            let results = conditions.iter().map(|when| &when.result);
            most(results.chain(else_result.as_deref()))?
        }
        Expr::Function(function) => called(function)?,
        _ => return None,
    };
    (digits < NOT_FIXED).then_some(digits)
}

/// The most digits of `exprs`, all of which must have some.
fn most<'e>(exprs: impl Iterator<Item = &'e Expr>) -> Option<usize> {
    let all: Option<Vec<usize>> = exprs.map(digits).collect();
    all?.into_iter().max()
}

/// The digits of a function's answer, its name as the checker writes it.
fn called(function: &Function) -> Option<usize> {
    let FunctionArguments::List(list) = &function.args else {
        return None;
    };
    let mut args = Vec::with_capacity(list.args.len());
    for arg in &list.args {
        match arg {
            FunctionArg::Unnamed(FunctionArgExpr::Expr(expr)) => args.push(expr),
            _ => return None,
        }
    }
    match (function.name.to_string().as_str(), args.as_slice()) {
        ("ROUND", [_]) => Some(0),
        ("ROUND" | "TRUNCATE", [_, places]) => match places {
            Expr::UnaryOp { .. } => Some(0),
            Expr::Value(value) => value.value.to_string().parse().ok(),
            _ => None,
        },
        ("ABS" | "MIN" | "MAX" | "SUM", [arg]) => digits(arg),
        ("AVG", [arg]) => Some(digits(arg)? + DIVIDED),
        ("IF", [_, yes, no]) => most([*yes, *no].into_iter()),
        ("IFNULL" | "COALESCE", args) => most(args.iter().copied()),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
