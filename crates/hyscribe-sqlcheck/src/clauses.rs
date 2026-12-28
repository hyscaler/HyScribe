// SPDX-License-Identifier: AGPL-3.0-or-later

//! The main query's clauses an extension adds on `posts_join`, `posts_where`,
//! `posts_orderby` and `posts_clauses` (ADR 0033): typed pieces, never SQL
//! text. A join is a derived table, `SELECT` of the columns it names from a
//! table, which [`crate::check`] checks under the extension's grants before
//! it is added; conditions and orders name its columns by number, and their
//! values are bound.

use hyscribe_phpser::Value;

use crate::check::is_name;
use crate::{CheckedStatement, Kind, Prepared, Refused};

/// The most joins a main query takes.
pub const MAX_JOINS: usize = 8;
/// The most conditions.
pub const MAX_CONDITIONS: usize = 64;
/// The most conditions on children, each a subquery of its own.
pub const MAX_CHILDREN: usize = 4;
/// The most columns an order sorts by.
pub const MAX_SORTS: usize = 16;
/// The most values of an `IN` list.
pub const MAX_ITEMS: usize = 1000;
/// The most bytes of a text value.
pub const MAX_VALUE: usize = 4096;
/// The most conditions of a main query that the extensions add, typed
/// ones and the clauses of the `meta_query` and `tax_query` they set.
pub const MAX_QUERY_CONDITIONS: usize = 256;
/// The most in a request, over every main query it runs.
pub const MAX_REQUEST_CONDITIONS: usize = 1024;

/// The clauses a `meta_query` or a `tax_query` holds: each array in it, at
/// any depth, that is a clause or a group of them, not a plain list of
/// values such as a clause's `terms`. Counted without recursion, so a
/// deeply nested value costs no stack.
pub fn clause_count(query: &Value) -> usize {
    let mut count = 0;
    let mut pending = vec![query];
    while let Some(value) = pending.pop() {
        if let Value::Array(entries) = value {
            let nested = entries
                .iter()
                .any(|(_, entry)| matches!(entry, Value::Array(_)));
            let list = entries
                .iter()
                .all(|(key, _)| matches!(key, hyscribe_phpser::Key::Int(_)));
            pending.extend(entries.iter().map(|(_, entry)| entry));
            count += usize::from(!std::ptr::eq(value, query) && (nested || !list));
        }
    }
    count
}

/// The columns of the posts table a condition or an order may name.
const POST_COLUMNS: [&str; 14] = [
    "ID",
    "post_author",
    "post_date",
    "post_date_gmt",
    "post_title",
    "post_name",
    "post_modified",
    "post_modified_gmt",
    "post_parent",
    "menu_order",
    "post_type",
    "post_status",
    "comment_count",
    "post_mime_type",
];

fn invalid<T>(why: &str) -> Result<T, Refused> {
    Err(Refused::Invalid(why.to_owned()))
}

/// How a joined table's rows meet the posts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinKind {
    /// `JOIN`: posts without a row are left out.
    Inner,
    /// `LEFT JOIN`: posts without a row have `NULL` columns.
    Left,
}

/// `JOIN (SELECT {on}, {columns} FROM {prefix}{table}) AS {alias} ON
/// {posts}.ID = {alias}.{on}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Join {
    table: String,
    alias: String,
    on: String,
    columns: Vec<String>,
    kind: JoinKind,
}

impl Join {
    /// A join of `table`, named without the prefix, whose column `on`
    /// holds post IDs, reading `columns`: 1 to 16, each once; every name by
    /// ADR 0025's name rule.
    pub fn new(
        (table, alias, on): (&str, &str, &str),
        columns: &[String],
        kind: JoinKind,
    ) -> Result<Join, Refused> {
        let names = [table, alias, on]
            .into_iter()
            .chain(columns.iter().map(String::as_str));
        if !names.into_iter().all(is_name) {
            return invalid("a table, alias or column name breaks the name rule");
        }
        let repeated = columns.iter().enumerate().any(|(i, column)| {
            let before = columns.iter().take(i);
            before
                .into_iter()
                .any(|other| other.eq_ignore_ascii_case(column))
        });
        if columns.is_empty() || columns.len() > MAX_SORTS || repeated {
            return invalid("a join reads 1 to 16 columns, each once");
        }
        Ok(Join {
            table: table.to_owned(),
            alias: alias.to_owned(),
            on: on.to_owned(),
            columns: columns.to_vec(),
            kind,
        })
    }

    /// The table, without the prefix.
    pub fn table(&self) -> &str {
        &self.table
    }

    /// The columns it reads, its key first.
    pub fn read(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.on.as_str()).chain(self.columns.iter().map(String::as_str))
    }

    /// Its derived table, for the checker: the key and the columns, each
    /// under the name the main query reads it by.
    pub fn derived(&self, prefix: &str) -> Result<Prepared, Refused> {
        let mut sql = format!("SELECT `{}` AS `hs_k`", self.on);
        for (n, column) in self.columns.iter().enumerate() {
            sql.push_str(&format!(", `{column}` AS `hs_c{n}`"));
        }
        sql.push_str(&format!(" FROM `{prefix}{}`", self.table));
        Prepared::raw(&sql)
    }

    /// The place of `column` among those it reads, in any case.
    fn place(&self, column: &str) -> Option<usize> {
        let columns = self.columns.iter();
        columns
            .into_iter()
            .position(|c| c.eq_ignore_ascii_case(column))
    }
}

/// A column a condition or an order names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Column {
    /// A posts column.
    Post(&'static str),
    /// A column of a joined table: its alias and its name.
    Joined(String, String),
}

impl Column {
    /// `alias.column`, a posts column alone, or one after `{prefix}posts.`.
    pub fn parse(text: &str, prefix: &str) -> Result<Column, Refused> {
        let posts = format!("{prefix}posts.");
        let post = text.strip_prefix(posts.as_str()).unwrap_or(text);
        if let Some(column) = POST_COLUMNS.iter().find(|column| **column == post) {
            return Ok(Column::Post(column));
        }
        match text.split_once('.') {
            Some((alias, column)) if is_name(alias) && is_name(column) => {
                Ok(Column::Joined(alias.to_owned(), column.to_owned()))
            }
            _ => invalid("a column is a posts column or alias.column"),
        }
    }
}

/// A condition's comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compare {
    /// `=`.
    Equal,
    /// `!=` or `<>`.
    NotEqual,
    /// `<`.
    Less,
    /// `<=`.
    LessOrEqual,
    /// `>`.
    Greater,
    /// `>=`.
    GreaterOrEqual,
    /// `IN (...)`.
    In,
    /// `NOT IN (...)`.
    NotIn,
    /// `LIKE`.
    Like,
    /// `NOT LIKE`.
    NotLike,
    /// `IS NULL`.
    IsNull,
    /// `IS NOT NULL`.
    IsNotNull,
}

impl Compare {
    /// The comparison `text` names, in any case.
    pub fn parse(text: &str) -> Result<Compare, Refused> {
        Ok(match text.to_ascii_uppercase().as_str() {
            "=" => Compare::Equal,
            "!=" | "<>" => Compare::NotEqual,
            "<" => Compare::Less,
            "<=" => Compare::LessOrEqual,
            ">" => Compare::Greater,
            ">=" => Compare::GreaterOrEqual,
            "IN" => Compare::In,
            "NOT IN" => Compare::NotIn,
            "LIKE" => Compare::Like,
            "NOT LIKE" => Compare::NotLike,
            "IS NULL" => Compare::IsNull,
            "IS NOT NULL" => Compare::IsNotNull,
            _ => return invalid("an unknown comparison"),
        })
    }
}

/// A condition over the rows of a table keyed by post ID, which a post meets
/// itself or through a published child of one type: a product by its stock or
/// a variation's.
#[derive(Clone, Debug, PartialEq)]
pub struct Children {
    join: Join,
    conditions: Vec<(usize, Compare, Operand)>,
    child_type: String,
}

impl Children {
    /// Rows of `table`, named without the prefix, whose column `on` holds
    /// post IDs, that meet all of `conditions` on its columns: 1 to 16.
    pub fn new(
        (table, on): (&str, &str),
        conditions: Vec<(String, Compare, Operand)>,
        child_type: &str,
    ) -> Result<Children, Refused> {
        let mut columns: Vec<String> = Vec::new();
        let mut placed = Vec::new();
        for (column, compare, operand) in conditions {
            let known = columns.iter().position(|c| c.eq_ignore_ascii_case(&column));
            let at = known.unwrap_or(columns.len());
            if known.is_none() {
                columns.push(column);
            }
            placed.push((at, compare, operand));
        }
        if placed.len() > MAX_SORTS {
            return invalid("a condition on children has 1 to 16 comparisons");
        }
        Ok(Children {
            join: Join::new((table, "hs_m", on), &columns, JoinKind::Inner)?,
            conditions: placed,
            child_type: child_type.to_owned(),
        })
    }

    /// The table as a join reads it, for the checker.
    pub fn join(&self) -> &Join {
        &self.join
    }

    /// The comparisons, each on the column of its place, `hs_c<n>`.
    pub fn conditions(&self) -> &[(usize, Compare, Operand)] {
        &self.conditions
    }

    /// The post type of the children that stand for their parent.
    pub fn child_type(&self) -> &str {
        &self.child_type
    }
}

/// A value a condition compares with, bound.
#[derive(Clone, Debug, PartialEq)]
pub enum Scalar {
    /// An integer; a boolean as 0 or 1.
    Int(i64),
    /// A finite float.
    Float(f64),
    /// UTF-8 text.
    Text(String),
}

impl Scalar {
    fn parse(value: &Value) -> Result<Scalar, Refused> {
        match value {
            Value::Bool(b) => Ok(Scalar::Int(i64::from(*b))),
            Value::Int(n) => Ok(Scalar::Int(*n)),
            Value::Float(f) if f.to_f64().is_finite() => Ok(Scalar::Float(f.to_f64())),
            Value::String(text) if text.len() <= MAX_VALUE => match String::from_utf8(text.clone())
            {
                Ok(text) => Ok(Scalar::Text(text)),
                Err(_) => invalid("a text value is UTF-8"),
            },
            _ => invalid("a value is a boolean, a number or text of at most 4096 bytes"),
        }
    }
}

/// What a condition compares with.
#[derive(Clone, Debug, PartialEq)]
pub enum Operand {
    /// None, for `IS NULL` and `IS NOT NULL`.
    Nothing,
    /// One value.
    One(Scalar),
    /// The values of `IN` and `NOT IN`.
    List(Vec<Scalar>),
}

impl Operand {
    /// `value` as `compare` takes it.
    pub fn parse(compare: Compare, value: &Value) -> Result<Operand, Refused> {
        match (compare, value) {
            (Compare::IsNull | Compare::IsNotNull, Value::Null) => Ok(Operand::Nothing),
            (Compare::IsNull | Compare::IsNotNull, _) => invalid("IS NULL takes no value"),
            (Compare::In | Compare::NotIn, Value::Array(items)) => {
                if items.is_empty() || items.len() > MAX_ITEMS {
                    return invalid("an IN list has 1 to 1000 values");
                }
                let items = items.iter().map(|(_, item)| Scalar::parse(item));
                items.collect::<Result<_, _>>().map(Operand::List)
            }
            (Compare::In | Compare::NotIn, _) => invalid("IN takes a list"),
            (_, value) => Scalar::parse(value).map(Operand::One),
        }
    }
}

/// `{column} {compare} {operand}`, joined to the others by `AND`.
#[derive(Clone, Debug, PartialEq)]
pub struct Condition {
    /// The column compared.
    pub column: Column,
    /// How.
    pub compare: Compare,
    /// With what.
    pub operand: Operand,
}

/// The clauses as the extensions add them, each join checked. Each piece
/// has its owner, an extension's place: a column names the owner's own
/// joins only. A column may name a join added later, as `posts_where` runs
/// before `posts_join`; one known names its join's columns.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spec {
    joins: Vec<(usize, Join, CheckedStatement)>,
    conditions: Vec<(usize, Condition)>,
    children: Vec<(Children, CheckedStatement)>,
    /// The columns sorted by, each with its owner.
    order: Vec<(usize, Column, bool)>,
}

impl Spec {
    /// Adds `owner`'s `join` with its derived table as the checker passed
    /// it; its alias names no other join of the owner's.
    pub fn join(
        &mut self,
        owner: usize,
        join: Join,
        derived: CheckedStatement,
    ) -> Result<(), Refused> {
        if self.joins.len() >= MAX_JOINS {
            return invalid("a main query takes at most 8 joins");
        }
        if self.joined(owner, &join.alias).is_some() {
            return invalid("the alias names another join");
        }
        if derived.kind() != Kind::Select {
            return invalid("a join reads a derived table");
        }
        self.joins.push((owner, join, derived));
        Ok(())
    }

    /// The place of `owner`'s join named `alias`, in any case, as MySQL
    /// compares aliases on every platform.
    fn joined(&self, owner: usize, alias: &str) -> Option<usize> {
        let joins = self.joins.iter();
        joins
            .into_iter()
            .position(|(by, join, _)| *by == owner && join.alias.eq_ignore_ascii_case(alias))
    }

    /// Adds `owner`'s condition on a posts column or a joined one.
    pub fn condition(&mut self, owner: usize, condition: Condition) -> Result<(), Refused> {
        if self.conditions.len() >= MAX_CONDITIONS {
            return invalid("a main query takes at most 64 conditions");
        }
        self.early(owner, &condition.column)?;
        self.conditions.push((owner, condition));
        Ok(())
    }

    /// Adds a condition on children with its derived table as the checker
    /// passed it.
    pub fn children(
        &mut self,
        children: Children,
        derived: CheckedStatement,
    ) -> Result<(), Refused> {
        if self.children.len() >= MAX_CHILDREN {
            return invalid("a main query takes at most 4 conditions on children");
        }
        if derived.kind() != Kind::Select {
            return invalid("a condition on children reads a derived table");
        }
        self.children.push((children, derived));
        Ok(())
    }

    /// Sets `owner`'s order, columns each ascending when its flag is set:
    /// it replaces the owner's earlier one and follows the other owners',
    /// as each `posts_orderby` callback in turn prepends or appends to the
    /// text before it.
    pub fn order(&mut self, owner: usize, order: Vec<(Column, bool)>) -> Result<(), Refused> {
        if order.is_empty() || order.len() > MAX_SORTS {
            return invalid("an order sorts by 1 to 16 columns");
        }
        for (column, _) in &order {
            self.early(owner, column)?;
        }
        let others = self.order.iter().filter(|(by, ..)| *by != owner).count();
        if others + order.len() > MAX_SORTS {
            return invalid("an order sorts by 1 to 16 columns");
        }
        self.order.retain(|(by, ..)| *by != owner);
        let order = order.into_iter();
        self.order
            .extend(order.map(|(column, ascending)| (owner, column, ascending)));
        Ok(())
    }

    /// Refuses a column of a join known that does not read it.
    fn early(&self, owner: usize, column: &Column) -> Result<(), Refused> {
        match column {
            Column::Joined(alias, _) if self.joined(owner, alias).is_some() => {
                self.known(owner, column).map(drop).or_else(invalid)
            }
            _ => Ok(()),
        }
    }

    /// `owner`'s `column` as the main query reads it: a joined one by its
    /// join's place and its own.
    fn known(&self, owner: usize, column: &Column) -> Result<Ref, &'static str> {
        match column {
            Column::Post(name) => Ok(Ref::Post(name)),
            Column::Joined(alias, name) => {
                let at = self
                    .joined(owner, alias)
                    .ok_or("no join of its own has the alias")?;
                match self.joins.get(at).and_then(|(_, join, _)| join.place(name)) {
                    Some(n) => Ok(Ref::Joined(at, n)),
                    None => Err("the join reads no such column"),
                }
            }
        }
    }

    /// Whether nothing was added.
    pub fn is_empty(&self) -> bool {
        self.joins.is_empty()
            && self.conditions.is_empty()
            && self.children.is_empty()
            && self.order.is_empty()
    }

    /// The clauses the main query runs with; a column naming no join of
    /// its owner's refuses them all, with the owner and why.
    pub fn clauses(self) -> Result<Clauses, (usize, &'static str)> {
        let conditions = self.conditions.iter().map(|(owner, condition)| {
            let column = self
                .known(*owner, &condition.column)
                .map_err(|why| (*owner, why))?;
            Ok((column, condition.compare, condition.operand.clone()))
        });
        let conditions = conditions.collect::<Result<_, _>>()?;
        let known = self.order.iter().map(|(owner, column, ascending)| {
            let column = self.known(*owner, column).map_err(|why| (*owner, why))?;
            Ok((column, *ascending))
        });
        let order = known.collect::<Result<Vec<_>, _>>()?;
        let order = (!order.is_empty()).then_some(order);
        let joins = self.joins.into_iter();
        Ok(Clauses {
            joins: joins
                .map(|(_, join, derived)| (join.kind, derived))
                .collect(),
            conditions,
            children: self.children,
            order,
        })
    }
}

/// A column the main query reads: a posts column, or column `n` of join `j`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ref {
    /// A posts column.
    Post(&'static str),
    /// Join `j`'s column `n`, `hs_j{j}.hs_c{n}`.
    Joined(usize, usize),
}

/// The checked clauses the main query runs with. Only [`Spec::clauses`]
/// makes them, from statements only the checker makes.
#[derive(Clone, Debug, PartialEq)]
pub struct Clauses {
    joins: Vec<(JoinKind, CheckedStatement)>,
    conditions: Vec<(Ref, Compare, Operand)>,
    children: Vec<(Children, CheckedStatement)>,
    order: Option<Vec<(Ref, bool)>>,
}

impl Clauses {
    /// The joins, `hs_j0` first, each its derived table.
    pub fn joins(&self) -> &[(JoinKind, CheckedStatement)] {
        &self.joins
    }

    /// The conditions, all of which a post meets.
    pub fn conditions(&self) -> &[(Ref, Compare, Operand)] {
        &self.conditions
    }

    /// The conditions on children, each with its derived table.
    pub fn children(&self) -> &[(Children, CheckedStatement)] {
        &self.children
    }

    /// The order in place of core's, when one was set.
    pub fn order(&self) -> Option<&[(Ref, bool)]> {
        self.order.as_deref()
    }
}

/// The columns of the comments table a condition may name.
const COMMENT_COLUMNS: [&str; 9] = [
    "comment_ID",
    "comment_post_ID",
    "comment_date",
    "comment_date_gmt",
    "comment_karma",
    "comment_approved",
    "comment_type",
    "comment_parent",
    "user_id",
];

/// The columns of the commented post a condition may name.
const COMMENTED_COLUMNS: [&str; 6] = [
    "post_type",
    "post_status",
    "post_author",
    "post_parent",
    "post_date",
    "post_date_gmt",
];

/// A column a condition on a query of comments names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommentColumn {
    /// A comments column.
    Comment(&'static str),
    /// A column of the post commented on.
    Post(&'static str),
}

impl CommentColumn {
    /// The column alone, or after `{prefix}comments.` or `{prefix}posts.`.
    pub fn parse(text: &str, prefix: &str) -> Result<CommentColumn, Refused> {
        let of = |table: &str, columns: &[&'static str]| {
            let qualified = format!("{prefix}{table}.");
            let name = text.strip_prefix(qualified.as_str()).unwrap_or(text);
            columns.iter().find(|column| **column == name).copied()
        };
        let comment = of("comments", &COMMENT_COLUMNS).map(CommentColumn::Comment);
        let found = comment.or_else(|| of("posts", &COMMENTED_COLUMNS).map(CommentColumn::Post));
        found.map_or_else(
            || invalid("a column is one of the comments' or of their post's that are served"),
            Ok,
        )
    }
}

/// The conditions the extensions add to a query of comments: every comment
/// it lists or counts meets them all, so they only ever leave comments out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CommentLimits {
    conditions: Vec<(CommentColumn, Compare, Operand)>,
    nothing: bool,
}

impl CommentLimits {
    /// The limits no comment meets.
    pub fn nothing() -> CommentLimits {
        CommentLimits {
            nothing: true,
            ..CommentLimits::default()
        }
    }

    /// Adds a condition, of at most [`MAX_CONDITIONS`].
    pub fn condition(
        &mut self,
        column: CommentColumn,
        compare: Compare,
        operand: Operand,
    ) -> Result<(), Refused> {
        if self.conditions.len() >= MAX_CONDITIONS {
            return invalid("a query of comments takes at most 64 conditions");
        }
        self.conditions.push((column, compare, operand));
        Ok(())
    }

    /// The conditions.
    pub fn conditions(&self) -> &[(CommentColumn, Compare, Operand)] {
        &self.conditions
    }

    /// Whether no comment meets the limits.
    pub fn is_nothing(&self) -> bool {
        self.nothing
    }

    /// Whether they leave nothing out.
    pub fn is_empty(&self) -> bool {
        !self.nothing && self.conditions.is_empty()
    }
}

#[cfg(test)]
mod tests;
