// SPDX-License-Identifier: AGPL-3.0-or-later

//! The row scopes of ADR 0025: what an extension sees of the core tables
//! whose rows other grants govern, written as SQL the checker walks like a
//! statement's own, its values bound. A name matches a grant by its bytes:
//! the tables' collations compare names without case and accents, so each
//! condition on a name is paired with one on its `HEX()`.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use sqlparser::ast::helpers::attached_token::AttachedToken;
use sqlparser::ast::{
    BinaryOperator, Expr, Function, FunctionArg, FunctionArgExpr, FunctionArgumentList,
    FunctionArguments, GroupByExpr, Ident, InTarget, ObjectName, Query, Select, SelectFlavor,
    SelectItem, SetExpr, Statement, TableAlias, TableFactor, TableWithJoins, Value,
};

use crate::{
    Policy, Prepared, Refused, SECRET_OPTIONS, SECRET_TAILS, Scopes, Shown, lex, secret_option,
};

/// The post types whose published authors the site shows its visitors
/// (ADR 0022), and the status they are published in.
const AUTHORED: [&str; 3] = ["post", "page", "attachment"];
const PUBLISHED: &str = "publish";

/// The columns of `{prefix}users`, in the table's order.
const USER_COLUMNS: [&str; 10] = [
    "ID",
    "user_login",
    "user_pass",
    "user_nicename",
    "user_email",
    "user_url",
    "user_registered",
    "user_activation_key",
    "user_status",
    "display_name",
];

/// The columns of `users` its scope shows: a public profile's, and the
/// sign in name and registration date with `[users] logins`.
fn shown_user_column(column: &str, logins: bool) -> bool {
    match column {
        "ID" | "user_nicename" | "user_url" | "display_name" => true,
        "user_login" | "user_registered" => logins,
        _ => false,
    }
}

/// Whether `column` names a column of `users` its scope leaves out.
pub(crate) fn hidden_user_column(column: &str, logins: bool) -> bool {
    USER_COLUMNS
        .iter()
        .find(|name| name.eq_ignore_ascii_case(column))
        .is_some_and(|name| !shown_user_column(name, logins))
}

/// A scoped table's columns, in its order, and the columns that tie a row
/// to its scope: the name or key, the object a meta row belongs to and the
/// row's id, which no write changes or sets.
struct Layout {
    columns: &'static [&'static str],
    key: &'static str,
    fixed: &'static [&'static str],
}

fn layout(table: &str) -> Option<Layout> {
    Some(match table {
        "options" => Layout {
            columns: &["option_id", "option_name", "option_value", "autoload"],
            key: "option_name",
            fixed: &["option_id", "option_name"],
        },
        "postmeta" => Layout {
            columns: &["meta_id", "post_id", "meta_key", "meta_value"],
            key: "meta_key",
            fixed: &["meta_id", "post_id", "meta_key"],
        },
        "termmeta" => Layout {
            columns: &["meta_id", "term_id", "meta_key", "meta_value"],
            key: "meta_key",
            fixed: &["meta_id", "term_id", "meta_key"],
        },
        "commentmeta" => Layout {
            columns: &["meta_id", "comment_id", "meta_key", "meta_value"],
            key: "meta_key",
            fixed: &["meta_id", "comment_id", "meta_key"],
        },
        "usermeta" => Layout {
            columns: &["umeta_id", "user_id", "meta_key", "meta_value"],
            key: "meta_key",
            fixed: &["umeta_id", "user_id", "meta_key"],
        },
        _ => return None,
    })
}

/// The key column of the scoped table `table`, which an `INSERT` gives as
/// a granted literal; none for `users`.
pub(crate) fn key(table: &str) -> Option<&'static str> {
    layout(table).map(|layout| layout.key)
}

/// The id column of the scoped table `table`, which an `INSERT` never sets.
pub(crate) fn id(table: &str) -> Option<&'static str> {
    layout(table).and_then(|layout| layout.columns.first().copied())
}

/// Whether a write to `table` may not set `column`.
pub(crate) fn fixed(table: &str, column: &str) -> bool {
    layout(table).is_some_and(|layout| {
        layout
            .fixed
            .iter()
            .any(|fixed| fixed.eq_ignore_ascii_case(column))
    })
}

/// Whether a row of `table` with the key `key` is one the extension writes.
pub(crate) fn writable(scopes: &Scopes, table: &str, key: &str) -> bool {
    match table {
        "options" => {
            crate::named(&scopes.options_write, key)
                && crate::plain_name(key)
                && !secret_option(key)
        }
        _ => crate::named(&scopes.meta_write, key),
    }
}

/// `?`, a value of the scope's.
fn mark() -> Expr {
    Expr::Value(Value::Placeholder("?".into()).with_empty_span())
}

fn nested(expr: Expr) -> Expr {
    Expr::Nested(Box::new(expr))
}

/// `(left op right)`.
fn joined(left: Expr, op: BinaryOperator, right: Expr) -> Expr {
    let (left, right) = (Box::new(left), Box::new(right));
    nested(Expr::BinaryOp { left, op, right })
}

/// `HEX(expr)`.
fn hex_of(expr: Expr) -> Expr {
    Expr::Function(Function {
        name: ObjectName::from(vec![Ident::new("HEX")]),
        uses_odbc_syntax: false,
        parameters: FunctionArguments::None,
        args: FunctionArguments::List(FunctionArgumentList {
            duplicate_treatment: None,
            args: vec![FunctionArg::Unnamed(FunctionArgExpr::Expr(expr))],
            clauses: Vec::new(),
        }),
        filter: None,
        null_treatment: None,
        over: None,
        within_group: Vec::new(),
    })
}

/// `(expr IN (?, ...))` of `count` values.
fn among(expr: Expr, count: usize) -> Expr {
    let (expr, target) = (Box::new(expr), InTarget::List(vec![mark(); count]));
    nested(Expr::In {
        expr,
        target,
        negated: false,
        global: false,
    })
}

/// `(expr LIKE ?)`.
fn like(expr: Expr) -> Expr {
    nested(Expr::Like {
        negated: false,
        any: false,
        expr: Box::new(expr),
        pattern: Box::new(mark()),
        escape_char: None,
    })
}

/// The values of a scope, in the order of its `?` markers.
#[derive(Default)]
struct Template {
    values: Vec<String>,
}

impl Template {
    fn bind(&mut self, value: impl Into<String>) -> &'static str {
        self.values.push(value.into());
        "?"
    }

    /// The names granted by `exact` and the prefixes of `prefixes` of
    /// `column`, matched by their bytes: `FALSE` for none.
    fn names(&mut self, column: &Expr, exact: &[&str], prefixes: &[&str]) -> Expr {
        let mut any = Vec::new();
        if !exact.is_empty() {
            self.values
                .extend(exact.iter().map(|name| (*name).to_owned()));
            self.values.extend(exact.iter().map(|name| hex(name)));
            let names = among(column.clone(), exact.len());
            let bytes = among(hex_of(column.clone()), exact.len());
            any.push(joined(names, BinaryOperator::And, bytes));
        }
        for prefix in prefixes {
            self.values.push(format!("{}%", esc_like(prefix)));
            self.values.push(format!("{}%", hex(prefix)));
            let bytes = like(hex_of(column.clone()));
            any.push(joined(like(column.clone()), BinaryOperator::And, bytes));
        }
        let any = any
            .into_iter()
            .reduce(|left, right| joined(left, BinaryOperator::Or, right));
        any.unwrap_or(Expr::Value(Value::Boolean(false).with_empty_span()))
    }

    /// The meta keys `grants` names, `*` ending a prefix.
    fn keys(&mut self, column: &Expr, grants: &BTreeSet<String>) -> Expr {
        let exact: Vec<&str> = grants
            .iter()
            .filter(|key| !key.ends_with('*'))
            .map(String::as_str)
            .collect();
        let prefixes: Vec<&str> = grants
            .iter()
            .filter_map(|key| key.strip_suffix('*'))
            .collect();
        self.names(column, &exact, &prefixes)
    }

    /// The options `grants` names, `*` ending a prefix, less the secrets,
    /// which a prefix could reach as `{prefix}user_roles` of any prefix.
    fn options(&mut self, column: &Expr, grants: &BTreeSet<String>) -> String {
        let exact: Vec<&str> = grants
            .iter()
            .filter(|name| !name.ends_with('*') && !secret_option(name))
            .map(String::as_str)
            .collect();
        let prefixes: Vec<&str> = grants
            .iter()
            .filter_map(|name| name.strip_suffix('*'))
            .collect();
        let names = self.names(column, &exact, &prefixes);
        if prefixes.is_empty() {
            return names.to_string();
        }
        let secrets: Vec<&str> = SECRET_OPTIONS
            .iter()
            .map(|name| self.bind(hex(name)))
            .collect();
        let tails: Vec<&str> = SECRET_TAILS
            .iter()
            .map(|tail| self.bind(format!("%{}", hex(tail))))
            .collect();
        let tails = tails
            .iter()
            .map(|mark| format!("(HEX(`option_name`) LIKE {mark})"))
            .collect::<Vec<_>>()
            .join(" OR ");
        format!(
            "({names} AND (NOT ((HEX(`option_name`) IN ({})) OR {tails})))",
            secrets.join(", ")
        )
    }

    /// Exclude sessions, application passwords, pending email confirmations
    /// and roles under every key grant.
    fn not_secret(&mut self, column: &str) -> String {
        let sessions = self.bind(hex("session_tokens"));
        let passwords = self.bind(hex("_application_passwords"));
        let pending = self.bind(hex("_new_email"));
        let roles = self.bind(format!("%{}", hex("capabilities")));
        let level = self.bind(format!("%{}", hex("user_level")));
        format!(
            "(NOT ((HEX({column}) IN ({sessions}, {passwords}, {pending})) OR (HEX({column}) LIKE {roles}) \
             OR (HEX({column}) LIKE {level})))"
        )
    }

    /// The users `shown` lets the reader see, by `column`.
    fn users(&mut self, column: &str, shown: Shown, prefix: &str) -> String {
        match shown {
            Shown::All => "TRUE".into(),
            Shown::Me(me) => format!("({column} = {me})"),
            Shown::Authors(me) => {
                let status = self.bind(PUBLISHED);
                let types: Vec<&str> = AUTHORED.into_iter().map(|t| self.bind(t)).collect();
                let types = types.join(", ");
                format!(
                    "(({column} = {me}) OR ({column} IN (SELECT `post_author` FROM `{prefix}posts` \
                     WHERE ((`post_status` = {status}) AND (`post_type` IN ({types}))))))"
                )
            }
        }
    }
}

/// Uppercase hexadecimal of `text`'s bytes, as `HEX()` prints a column.
fn hex(text: &str) -> String {
    text.bytes().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02X}");
        out
    })
}

/// `$wpdb->esc_like()`: `\`, `%` and `_` escaped with `\`.
fn esc_like(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// A scope's query as the checker reads it, its values at `?` markers. Its
/// text holds the table prefix, which a site's configuration gives.
fn query(sql: &str) -> Result<Query, Refused> {
    let invalid = || Refused::Invalid(format!("a row scope that is not a query: {sql}"));
    let text = Prepared::raw(sql).map_err(|_| invalid())?;
    match lex::parse(&text, true).map_err(|_| invalid())? {
        Statement::Query(query) => Ok(*query),
        _ => Err(invalid()),
    }
}

/// The derived table that stands for the scoped table `table` (without the
/// prefix) in a read: its granted rows and columns, and its values.
/// With `writing`, the rows a write may change, by the write grants.
/// `copies` are the extension's conditions [`copied`] made for it, after
/// the scope.
pub(crate) fn derived(
    policy: Policy<'_>,
    table: &str,
    writing: bool,
    copies: Vec<Copied>,
) -> Result<(Query, Vec<String>), Refused> {
    let (prefix, scopes) = (policy.prefix, policy.scopes);
    let mut template = Template::default();
    let key = |name: &str| Expr::Identifier(Ident::with_quote('`', name));
    // `users` alone has no key, and its scope is by user.
    let (columns, condition): (Vec<&str>, String) = match layout(table) {
        None => {
            let shown = USER_COLUMNS
                .into_iter()
                .filter(|column| shown_user_column(column, scopes.logins));
            let users = template.users("`ID`", scopes.users, prefix);
            (shown.collect(), users)
        }
        Some(layout) => {
            let condition = match table {
                "options" => {
                    let names = match writing {
                        true => &scopes.options_write,
                        false => &scopes.options_read,
                    };
                    template.options(&key("option_name"), names)
                }
                "usermeta" => {
                    let keys = template.keys(&key("meta_key"), &scopes.meta_read);
                    let open = template.not_secret("`meta_key`");
                    let users = template.users("`user_id`", scopes.users, prefix);
                    format!("({keys} AND {open} AND {users})")
                }
                _ => {
                    let keys = match writing {
                        true => &scopes.meta_write,
                        false => &scopes.meta_read,
                    };
                    template.keys(&key("meta_key"), keys).to_string()
                }
            };
            (layout.columns.to_vec(), condition)
        }
    };
    let condition = copies
        .into_iter()
        .fold(condition, |condition, (copy, values)| {
            template.values.extend(values);
            format!("({condition} AND {copy})")
        });
    let columns: Vec<String> = columns.iter().map(|column| format!("`{column}`")).collect();
    // The limit keeps both engines from merging the table into the query or
    // pushing its conditions in, so the scope drops rows before any of the
    // extension's expressions sees them.
    let sql = format!(
        "SELECT {} FROM `{prefix}{table}` WHERE {condition} LIMIT {}",
        columns.join(", "),
        u64::MAX
    );
    Ok((query(&sql)?, template.values))
}

/// The condition of a write's [`derived`] table on `table` itself, and its
/// values: its rows a write may change, and `copies`. No row when it has none.
pub(crate) fn rows(policy: Policy<'_>, table: &str, copies: Vec<Copied>) -> (Expr, Vec<String>) {
    let (query, values) = derived(policy, table, true, copies).ok().unzip();
    let condition = query
        .as_ref()
        .and_then(|query| query.body.as_select())
        .and_then(|select| select.selection.clone());
    let nothing = Expr::Value(Value::Boolean(false).with_empty_span());
    (condition.unwrap_or(nothing), values.unwrap_or_default())
}

/// The columns of the scoped table `table` that hold numbers; its others
/// hold text or dates.
fn numeric(column: &str) -> bool {
    matches!(
        column,
        "option_id"
            | "meta_id"
            | "umeta_id"
            | "post_id"
            | "term_id"
            | "comment_id"
            | "user_id"
            | "ID"
    )
}

/// The column of the scoped table `table` that `name` names, as the table
/// has it; none for a column it has not, or one its scope hides.
fn column_of(table: &str, name: &str) -> Option<&'static str> {
    let columns: &[&'static str] = match layout(table) {
        Some(layout) => layout.columns,
        None => &USER_COLUMNS,
    };
    let column = columns
        .iter()
        .find(|column| column.eq_ignore_ascii_case(name))?;
    (!hidden_user_column(column, false)).then_some(*column)
}

fn unnested(expr: &Expr) -> &Expr {
    match expr {
        Expr::Nested(inner) => unnested(inner),
        other => other,
    }
}

/// A condition copied into a scope: its text, and its values in their order.
pub(crate) type Copied = (String, Vec<String>);

/// A conjunct of an extension's condition as the scoped table `table`,
/// visible as `name`, takes it into its derived table: a comparison of one
/// of its columns (`name.column`, or `column` when the table is `alone` in
/// its `FROM` list) by `=`, `<`, `<=`, `>`, `>=`, `IN`, `BETWEEN`, `IS NULL`
/// or `IS NOT NULL` with constants alone, its name or key by `LIKE` a
/// pattern whose one `%` ends it, or such comparisons joined by `OR`, its
/// column unqualified. A text column takes only text or `NULL`: a number
/// would have the server convert every row's text, which fails in a strict
/// write on text it cannot read.
pub(crate) fn copied(conjunct: &Expr, name: &str, table: &str, alone: bool) -> Option<Copied> {
    let column = |expr: &Expr| -> Option<&'static str> {
        match unnested(expr) {
            Expr::Identifier(ident) if alone => column_of(table, &ident.value),
            Expr::CompoundIdentifier(parts) => match parts.as_slice() {
                [qualifier, ident] if qualifier.value == name => column_of(table, &ident.value),
                _ => None,
            },
            _ => None,
        }
    };
    // Each constant as the scope's text has it: a value bound at `?`, a
    // number as written, `NULL`.
    let mut values = Vec::new();
    let mut constant = |expr: &Expr, column: &str| -> Option<String> {
        let Expr::Value(value) = unnested(expr) else {
            return None;
        };
        match &value.value {
            Value::SingleQuotedString(text) | Value::DoubleQuotedString(text) => {
                values.push(text.clone());
                Some("?".into())
            }
            Value::Null => Some("NULL".into()),
            Value::Number(number, _) if numeric(column) => Some(number.clone()),
            _ => None,
        }
    };
    let sql = match unnested(conjunct) {
        Expr::BinaryOp {
            left,
            op: BinaryOperator::Or,
            right,
        } => {
            let (left, first) = copied(left, name, table, alone)?;
            let (right, second) = copied(right, name, table, alone)?;
            return Some((format!("({left} OR {right})"), [first, second].concat()));
        }
        // More than one `%` would take a time the dropped rows' text sets.
        Expr::Like {
            negated: false,
            any: false,
            expr,
            pattern,
            escape_char: None,
        } => {
            let column = column(expr)?;
            let mark = constant(pattern, column)?;
            let start = values.first()?.strip_suffix('%')?;
            if key(table) != Some(column) || start.contains('%') {
                return None;
            }
            format!("(`{column}` LIKE {mark})")
        }
        Expr::BinaryOp { left, op, right } => {
            let op = match op {
                BinaryOperator::Eq => "=",
                BinaryOperator::Lt => "<",
                BinaryOperator::LtEq => "<=",
                BinaryOperator::Gt => ">",
                BinaryOperator::GtEq => ">=",
                _ => return None,
            };
            let column = column(left)?;
            format!("(`{column}` {op} {})", constant(right, column)?)
        }
        Expr::In {
            expr,
            target: InTarget::List(items),
            negated: false,
            global: false,
        } => {
            let column = column(expr)?;
            let items: Option<Vec<String>> =
                items.iter().map(|item| constant(item, column)).collect();
            format!("(`{column}` IN ({}))", items?.join(", "))
        }
        Expr::Between {
            expr,
            negated: false,
            low,
            high,
        } => {
            let column = column(expr)?;
            let low = constant(low, column)?;
            format!("(`{column}` BETWEEN {low} AND {})", constant(high, column)?)
        }
        Expr::IsNull(expr) => format!("(`{}` IS NULL)", column(expr)?),
        Expr::IsNotNull(expr) => format!("(`{}` IS NOT NULL)", column(expr)?),
        _ => return None,
    };
    Some((sql, values))
}

/// The rows a single-table `UPDATE` or `DELETE` writes: `SELECT <column>
/// FROM <table> AS <name> WHERE <own>`, where the checker reads `<table>` as
/// its write scope's derived table, so `<own>` runs on the scope's rows only.
pub(crate) fn chosen(table: &str, name: &str, column: Expr, own: Option<Expr>) -> Query {
    let alias = (name != table).then(|| TableAlias {
        explicit: true,
        name: Ident::with_quote('`', name),
        columns: Vec::new(),
        at: None,
    });
    let relation = TableFactor::Table {
        name: ObjectName::from(vec![Ident::with_quote('`', table)]),
        alias,
        args: None,
        with_hints: Vec::new(),
        version: None,
        with_ordinality: false,
        partitions: Vec::new(),
        json_path: None,
        sample: None,
        index_directives: Vec::new(),
        inheritance: None,
    };
    let select = Select {
        select_token: AttachedToken::empty(),
        optimizer_hints: Vec::new(),
        distinct: None,
        select_modifiers: None,
        top: None,
        top_before_distinct: false,
        projection: vec![SelectItem::UnnamedExpr(column)],
        exclude: None,
        into: None,
        from: vec![TableWithJoins {
            relation,
            joins: Vec::new(),
        }],
        lateral_views: Vec::new(),
        prewhere: None,
        selection: own,
        connect_by: Vec::new(),
        group_by: GroupByExpr::Expressions(Vec::new(), Vec::new()),
        cluster_by: Vec::new(),
        distribute_by: Vec::new(),
        sort_by: Vec::new(),
        having: None,
        named_window: Vec::new(),
        qualify: None,
        window_before_qualify: false,
        value_table_mode: None,
        flavor: SelectFlavor::Standard,
    };
    Query {
        with: None,
        body: Box::new(SetExpr::Select(Box::new(select))),
        order_by: None,
        limit_clause: None,
        fetch: None,
        locks: Vec::new(),
        for_clause: None,
        settings: None,
        format_clause: None,
        pipe_operators: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_escape_as_their_bytes() {
        assert_eq!(hex("ab_\u{e9}"), "61625FC3A9");
        assert_eq!(esc_like("a_%\\b"), "a\\_\\%\\\\b");
        assert!(hidden_user_column("USER_PASS", true));
        assert!(hidden_user_column("user_login", false));
        assert!(!hidden_user_column("user_login", true));
        assert!(!hidden_user_column("display_name", false));
        assert!(!hidden_user_column("meta_key", false));
    }

    #[test]
    fn a_scope_is_a_query() {
        let refused = |sql: &str| Err(Refused::Invalid(sql.to_owned()));
        assert_eq!(
            query("SELECT \u{E000}").map(drop),
            refused("a row scope that is not a query: SELECT \u{E000}")
        );
        assert_eq!(
            query("SELECT (").map(drop),
            refused("a row scope that is not a query: SELECT (")
        );
        assert_eq!(
            query("DELETE FROM t").map(drop),
            refused("a row scope that is not a query: DELETE FROM t")
        );
    }
}
