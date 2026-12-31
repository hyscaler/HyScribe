// SPDX-License-Identifier: AGPL-3.0-or-later

//! The checker and printer: one walk over the parse tree that refuses every
//! node outside the allowlist, checks every table against the grants,
//! normalizes the tree (names backticked, numbers canonical, string literals
//! turned into numbered placeholders, `*` over personal columns expanded) and prints
//! it. The printed text is made of keywords, backticked ASCII names,
//! digits, operators, parentheses, commas and placeholder marks, every
//! compound expression in parentheses.
//!
//! The same walk runs over the reparsed text for the round trip, where it
//! numbers the `?` markers instead of the literals.
//!
//! MySQL gives a parameter the type of its neighbours when it prepares the
//! statement, so `IF(a, ?, 5)` turns text into a number. The walk marks what
//! gives such a parameter its literal's type back ([`TYPED`]).

use std::collections::VecDeque;
use std::fmt::Display;

use sqlparser::ast::{
    Assignment, AssignmentTarget, BinaryOperator, CaseWhen, CastKind, CeilFloorKind,
    CharacterLength, Cte, DataType, DateTimeField, Delete, Distinct, DuplicateTreatment,
    ExactNumberInfo, Expr, FromTable, Function, FunctionArg, FunctionArgExpr,
    FunctionArgumentClause, FunctionArgumentList, FunctionArguments, GroupByExpr, Ident, InTarget,
    Insert, Interval, Join, JoinConstraint, JoinOperator, LimitClause, LockClause, LockType,
    NonBlock, ObjectName, ObjectNamePart, Offset, OffsetRows, OnInsert, OrderBy, OrderByExpr,
    OrderByKind, OrderByOptions, OrderBySort, Query, SearchModifier, Select, SelectFlavor,
    SelectItem, SelectItemQualifiedWildcardKind, SelectModifiers, SetExpr, SetOperator,
    SetQuantifier, Statement, TableAlias, TableFactor, TableIndexDirective,
    TableIndexHintForClause, TableIndexHintType, TableIndexHints, TableIndexType, TableObject,
    TableWithJoins, TimezoneInfo, TrimWhereField, Truncate, TruncateTableTarget, UnaryOperator,
    Update, Value, ValueWithSpan, Values, WildcardAdditionalOptions, With,
};

use crate::{
    Kind, NETWORK_CORE, PERSONAL, Policy, Refused, SCOPED_CORE, WHOLE_CORE, scope, whole_parts,
};

mod requests;

/// Marks a placeholder's number in the walk's text, around it.
pub(crate) const PARAM: char = '\u{E001}';

/// Marks, around it, text that only [`crate::CheckedStatement::typed`] has.
pub(crate) const TYPED: char = '\u{E002}';

/// Functions that answer a date with the fraction digits of their first
/// argument, which a parameter does not tell.
const DATED: [&str; 4] = ["UNIX_TIMESTAMP", "CONVERT_TZ", "DATE_ADD", "DATE_SUB"];

/// Functions an extension may call, the constant ADR 0025 reviews.
const FUNCTIONS: [&str; 73] = [
    "IF",
    "IFNULL",
    "NULLIF",
    "COALESCE",
    "GREATEST",
    "LEAST",
    "FIELD",
    "FIND_IN_SET",
    "CONCAT",
    "CONCAT_WS",
    "LENGTH",
    "CHAR_LENGTH",
    "LOWER",
    "UPPER",
    "SUBSTRING_INDEX",
    "LEFT",
    "RIGHT",
    "LTRIM",
    "RTRIM",
    "REPLACE",
    "LOCATE",
    "INSTR",
    "LPAD",
    "RPAD",
    "REVERSE",
    "ABS",
    "ROUND",
    "TRUNCATE",
    "MOD",
    "RAND",
    "NOW",
    "CURDATE",
    "CURRENT_TIMESTAMP",
    "UTC_TIMESTAMP",
    "DATE",
    "DATE_FORMAT",
    "DATE_ADD",
    "DATE_SUB",
    "DATEDIFF",
    "TIMESTAMPDIFF",
    "UNIX_TIMESTAMP",
    "FROM_UNIXTIME",
    "STR_TO_DATE",
    "CONVERT_TZ",
    "YEAR",
    "MONTH",
    "DAY",
    "DAYOFMONTH",
    "DAYOFYEAR",
    "MAKEDATE",
    "QUARTER",
    "HOUR",
    "MINUTE",
    "SECOND",
    "WEEK",
    "YEARWEEK",
    "COUNT",
    "SUM",
    "AVG",
    "MIN",
    "MAX",
    "GROUP_CONCAT",
    "MD5",
    "HEX",
    "SHA1",
    "SHA2",
    "UUID",
    "JSON_EXTRACT",
    "JSON_UNQUOTE",
    "JSON_CONTAINS",
    "FOUND_ROWS",
    "ROW_COUNT",
    "LAST_INSERT_ID",
];

/// Functions that take `DISTINCT`.
const AGGREGATES: [&str; 6] = ["COUNT", "SUM", "AVG", "MIN", "MAX", "GROUP_CONCAT"];

/// Functions allowed only without an argument: with one, `LAST_INSERT_ID`
/// sets session state.
const NO_ARGUMENTS: [&str; 3] = ["FOUND_ROWS", "ROW_COUNT", "LAST_INSERT_ID"];

/// Functions that answer what the connection's statement before counted,
/// whoever ran it.
const COUNTS: [&str; 2] = ["FOUND_ROWS", "ROW_COUNT"];

/// Units of `INTERVAL` and of `TIMESTAMPDIFF`'s first argument.
const UNITS: [&str; 9] = [
    "MICROSECOND",
    "SECOND",
    "MINUTE",
    "HOUR",
    "DAY",
    "WEEK",
    "MONTH",
    "QUARTER",
    "YEAR",
];

/// The columns of `{prefix}posts`, in the table's order.
const POST_COLUMNS: [&str; 23] = [
    "ID",
    "post_author",
    "post_date",
    "post_date_gmt",
    "post_content",
    "post_title",
    "post_excerpt",
    "post_status",
    "comment_status",
    "ping_status",
    "post_password",
    "post_name",
    "to_ping",
    "pinged",
    "post_modified",
    "post_modified_gmt",
    "post_content_filtered",
    "post_parent",
    "guid",
    "menu_order",
    "post_type",
    "post_mime_type",
    "comment_count",
];

/// The core tables with [`PERSONAL`] columns, and all their columns.
const WITH_PERSONAL: [(&str, &[&str]); 2] =
    [("comments", &COMMENT_COLUMNS), ("posts", &POST_COLUMNS)];

/// The columns of `{prefix}comments`, in the table's order.
const COMMENT_COLUMNS: [&str; 15] = [
    "comment_ID",
    "comment_post_ID",
    "comment_author",
    "comment_author_email",
    "comment_author_url",
    "comment_author_IP",
    "comment_date",
    "comment_date_gmt",
    "comment_content",
    "comment_karma",
    "comment_approved",
    "comment_agent",
    "comment_type",
    "comment_parent",
    "user_id",
];

type R<T = String> = Result<T, Refused>;

/// How a statement uses a table.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Access {
    Read,
    Write,
    Truncate,
}

/// A relation of a `FROM` list: the name it is visible by, and the table
/// behind it unless it is a derived table or a `WITH` name.
struct Rel {
    name: String,
    table: Option<String>,
    /// Joined with `USING`, which moves its columns in `*`.
    using: bool,
}

struct Walk<'a> {
    policy: Policy<'a>,
    /// The string literals, in the order of their placeholders' numbers;
    /// `None` for the round trip.
    values: Option<&'a mut Vec<String>>,
    count: usize,
    /// The `WITH` names in scope.
    ctes: Vec<String>,
    /// The tables read, without the prefix.
    tables: Vec<String>,
    /// The names of personal columns the statement names.
    named: Vec<String>,
    /// Inside `ON DUPLICATE KEY UPDATE`, where `VALUES()` is allowed.
    odku: bool,
    /// Whether it calls a JSON function, which MySQL fails on invalid JSON.
    json: bool,
    /// A row scope's values, bound in turn at its `?` markers.
    pending: VecDeque<String>,
    /// Inside a row scope, whose tables are the host's to name.
    scoping: bool,
    /// The relation a single-table `UPDATE` or `DELETE` writes, by the name
    /// it is visible by: kept as a table, its rows chosen from its scope.
    targets: Vec<String>,
    /// The next scoped table read is a write's: its write scope, all columns.
    writing: bool,
    /// The extension's conditions a scoped table of the `FROM` list being
    /// walked takes into its derived table, by the relation's visible name.
    copies: Vec<(String, scope::Copied)>,
    /// The locking clause of the query whose `FROM` list is being walked.
    lock: Option<LockClause>,
    /// Whether any query of the statement locks the rows it reads.
    locking: bool,
    /// Whether it calls a function of [`COUNTS`].
    counts: bool,
    /// The round trip's walk is over the typed text, whose [`TYPED`] parts
    /// it takes off again.
    typed: bool,
}

/// The tables MySQL and MariaDB join in one `SELECT`, `UPDATE` or `DELETE`.
const MAX_TABLES: usize = 61;

fn not_allowed(what: &str) -> Refused {
    Refused::NotAllowed(what.to_owned())
}

fn refuse<T>(what: impl Display) -> R<T> {
    Err(Refused::NotAllowed(
        what.to_string().chars().take(80).collect(),
    ))
}

fn need(ok: bool, what: &str) -> R<()> {
    ok.then_some(()).ok_or_else(|| not_allowed(what))
}

/// [`need`] of several conditions, for fields only other dialects set.
fn need_all(conditions: &[bool], what: &str) -> R<()> {
    need(!conditions.contains(&false), what)
}

/// ADR 0025's name rule: ASCII letters, digits, `_` and `$`, 1 to 64 bytes.
pub(crate) fn is_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'$')
}

/// The single name of `name`, refusing `db.table` and computed parts.
fn single(name: &mut ObjectName) -> R<&mut Ident> {
    match name.0.as_mut_slice() {
        [ObjectNamePart::Identifier(ident)] => Ok(ident),
        _ => Err(not_allowed("a qualified or computed name")),
    }
}

/// A statement the walk took: its text, its placeholders marked.
pub(crate) struct Walked {
    pub(crate) kind: Kind,
    pub(crate) sql: String,
    /// Whether it names a row scoped table.
    pub(crate) scoped: bool,
    /// Whether it names a core table.
    pub(crate) core: bool,
    /// Whether it locks rows it reads.
    pub(crate) locking: bool,
    /// Whether it asks what the statement before it counted.
    pub(crate) counts: bool,
}

/// Checks, normalizes and prints `statement`, and tells what the host must
/// know to run it. `values` receives the string literals; without it the walk
/// is the round trip's, over printed text, the typed one when `typed`.
pub(crate) fn walked(
    policy: Policy<'_>,
    statement: &mut Statement,
    values: Option<&mut Vec<String>>,
    typed: bool,
) -> R<Walked> {
    let mut walk = Walk {
        policy,
        values,
        count: 0,
        ctes: Vec::new(),
        tables: Vec::new(),
        named: Vec::new(),
        odku: false,
        json: false,
        pending: VecDeque::new(),
        scoping: false,
        targets: Vec::new(),
        writing: false,
        copies: Vec::new(),
        lock: None,
        locking: false,
        counts: false,
        typed,
    };
    let (kind, sql) = match statement {
        Statement::Query(query) => (Kind::Select, walk.query(query)?),
        Statement::Insert(insert) => walk.insert(insert)?,
        Statement::Update(update) => (Kind::Update, walk.update(update)?),
        Statement::Delete(delete) => (Kind::Delete, walk.delete(delete)?),
        Statement::Truncate(truncate) => (Kind::Truncate, walk.truncate(truncate)?),
        other => return refuse(other),
    };
    // A personal column's name counts where its table is read.
    let personal = walk.named.iter().find(|column| {
        PERSONAL.iter().any(|(table, name)| {
            name.eq_ignore_ascii_case(column) && walk.tables.iter().any(|read| read == table)
        })
    });
    if let Some(column) = personal.filter(|_| !policy.personal) {
        return Err(Refused::Personal(column.clone()));
    }
    let scoped = |table: &String| SCOPED_CORE.iter().any(|(name, _)| name == table);
    let scoped = walk.tables.iter().any(scoped);
    let whole = |table: &String| WHOLE_CORE.iter().any(|(name, _)| name == table);
    let core = scoped || walk.tables.iter().any(whole);
    need(
        !walk.json || !scoped,
        "a JSON function in a statement over a row scoped table",
    )?;
    let users = walk.tables.iter().any(|table| table == "users");
    let logins = policy.scopes.logins;
    match walk
        .named
        .iter()
        .find(|column| scope::hidden_user_column(column, logins))
    {
        Some(column) if users => Err(Refused::Secret(column.clone())),
        _ => Ok(Walked {
            kind,
            sql,
            scoped,
            core,
            locking: walk.locking,
            counts: walk.counts,
        }),
    }
}

/// A number in one canonical form of its own type: an exact one (MySQL's
/// integer or `DECIMAL`) in decimal, `.5` as `0.5`, `007` as `7`, `1.` as
/// `1`; an approximate one (a `DOUBLE`, written with an exponent) keeps it,
/// `1E+03` as `1e3`. The digits of a fraction are kept as written.
fn canonical(text: &str) -> R {
    let bad = || Refused::NotAllowed(format!("the number {text}"));
    let (mantissa, exponent) = match text.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, Some(exponent)),
        None => (text, None),
    };
    let (int, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{int}{fraction}");
    let shift: Option<i64> = exponent.map(str::parse).transpose().map_err(|_| bad())?;
    let too_far = shift.is_some_and(|shift| shift.abs() > 64);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) || too_far {
        return Err(bad());
    }
    let int = match int.trim_start_matches('0') {
        "" => "0",
        int => int,
    };
    let fraction = match fraction.is_empty() {
        true => String::new(),
        false => format!(".{fraction}"),
    };
    let exponent = shift.map(|shift| format!("e{shift}")).unwrap_or_default();
    Ok(format!("{int}{fraction}{exponent}"))
}

fn binary(op: &BinaryOperator) -> Option<&'static str> {
    Some(match op {
        BinaryOperator::Plus => "+",
        BinaryOperator::Minus => "-",
        BinaryOperator::Multiply => "*",
        BinaryOperator::Divide => "/",
        BinaryOperator::Modulo => "%",
        BinaryOperator::MyIntegerDivide => "DIV",
        BinaryOperator::Gt => ">",
        BinaryOperator::Lt => "<",
        BinaryOperator::GtEq => ">=",
        BinaryOperator::LtEq => "<=",
        BinaryOperator::Spaceship => "<=>",
        BinaryOperator::Eq => "=",
        BinaryOperator::NotEq => "<>",
        BinaryOperator::And => "AND",
        BinaryOperator::Or => "OR",
        BinaryOperator::Xor => "XOR",
        BinaryOperator::BitwiseOr => "|",
        BinaryOperator::BitwiseAnd => "&",
        BinaryOperator::BitwiseXor => "^",
        _ => return None,
    })
}

fn unit(field: &DateTimeField) -> Option<&'static str> {
    Some(match field {
        DateTimeField::Microsecond => "MICROSECOND",
        DateTimeField::Second => "SECOND",
        DateTimeField::Minute => "MINUTE",
        DateTimeField::Hour => "HOUR",
        DateTimeField::Day => "DAY",
        DateTimeField::Week(None) => "WEEK",
        DateTimeField::Month => "MONTH",
        DateTimeField::Quarter => "QUARTER",
        DateTimeField::Year => "YEAR",
        _ => return None,
    })
}

fn data_type(data_type: &DataType) -> R {
    let precision = |name: &str, precision: &Option<u64>| match precision {
        Some(p) => format!("{name}({p})"),
        None => name.to_owned(),
    };
    Ok(match data_type {
        DataType::Signed => "SIGNED".into(),
        DataType::SignedInteger => "SIGNED INTEGER".into(),
        DataType::Unsigned => "UNSIGNED".into(),
        DataType::UnsignedInteger => "UNSIGNED INTEGER".into(),
        DataType::Char(None) => "CHAR".into(),
        DataType::Char(Some(CharacterLength::IntegerLength { length, unit: None })) => {
            format!("CHAR({length})")
        }
        DataType::Date => "DATE".into(),
        DataType::Datetime(p) => precision("DATETIME", p),
        DataType::Time(p, TimezoneInfo::None) => precision("TIME", p),
        DataType::Decimal(ExactNumberInfo::None) => "DECIMAL".into(),
        DataType::Decimal(ExactNumberInfo::Precision(p)) => format!("DECIMAL({p})"),
        DataType::Decimal(ExactNumberInfo::PrecisionAndScale(p, s)) if *s >= 0 => {
            format!("DECIMAL({p},{s})")
        }
        other => return refuse(other),
    })
}

fn wildcard(options: &WildcardAdditionalOptions) -> R<()> {
    let WildcardAdditionalOptions {
        wildcard_token: _,
        opt_ilike,
        opt_exclude,
        opt_except,
        opt_replace,
        opt_rename,
        opt_alias,
    } = options;
    need_all(
        &[
            opt_ilike.is_none(),
            opt_exclude.is_none(),
            opt_except.is_none(),
            opt_replace.is_none(),
            opt_rename.is_none(),
            opt_alias.is_none(),
        ],
        "a wildcard option",
    )
}

/// The locking clause of a query: `FOR UPDATE`, `FOR UPDATE SKIP LOCKED` or
/// `LOCK IN SHARE MODE`, which [`crate::lex`] reads as `FOR SHARE`.
fn locked(locks: &[LockClause]) -> R<Option<LockClause>> {
    match locks {
        [] => Ok(None),
        [
            lock @ LockClause {
                lock_type: LockType::Update,
                of: None,
                nonblock: None | Some(NonBlock::SkipLocked),
            }
            | lock @ LockClause {
                lock_type: LockType::Share,
                of: None,
                nonblock: None,
            },
        ] => Ok(Some(lock.clone())),
        _ => Err(not_allowed("this locking clause")),
    }
}

/// A clause [`locked`] took, as both engines read it.
fn lock_text(lock: &LockClause) -> &'static str {
    match (&lock.lock_type, &lock.nonblock) {
        (LockType::Share, _) => " LOCK IN SHARE MODE",
        (LockType::Update, None) => " FOR UPDATE",
        (LockType::Update, Some(_)) => " FOR UPDATE SKIP LOCKED",
    }
}

/// The columns `*` shows of `table` without `[database] personal`.
fn visible_columns(
    table: &'static str,
    columns: &'static [&'static str],
) -> impl Iterator<Item = &'static str> {
    columns
        .iter()
        .copied()
        .filter(move |column| !PERSONAL.contains(&(table, column)))
}

fn not(negated: bool) -> &'static str {
    if negated { " NOT" } else { "" }
}

/// The name a table of a `FROM` list is visible by: its alias, else its name.
fn visible(factor: &TableFactor) -> Option<String> {
    let TableFactor::Table { name, alias, .. } = factor else {
        return None;
    };
    match (alias, name.0.as_slice()) {
        (Some(alias), _) => Some(alias.name.value.clone()),
        (None, [ObjectNamePart::Identifier(ident)]) => Some(ident.value.clone()),
        _ => None,
    }
}

/// The names of the column an assignment sets: its qualifier, if any,
/// and its name; none for a tuple.
fn assigned(assignment: &Assignment) -> Vec<&str> {
    match &assignment.target {
        AssignmentTarget::ColumnName(name) => name
            .0
            .iter()
            .filter_map(ObjectNamePart::as_ident)
            .map(|ident| ident.value.as_str())
            .collect(),
        AssignmentTarget::Tuple(_) => Vec::new(),
    }
}

/// The terms of `expr` joined by `AND` at its top, parentheses aside.
fn conjunctions<'e>(expr: &'e Expr, out: &mut Vec<&'e Expr>) {
    match expr {
        Expr::Nested(inner) => conjunctions(inner, out),
        Expr::BinaryOp {
            left,
            op: BinaryOperator::And,
            right,
        } => {
            conjunctions(left, out);
            conjunctions(right, out);
        }
        other => out.push(other),
    }
}

/// Takes the parentheses off `expr`.
fn unnest(expr: &mut Expr) {
    while let Expr::Nested(inner) = expr {
        *expr = std::mem::replace(inner.as_mut(), Expr::Value(Value::Null.with_empty_span()));
    }
}

/// A string literal, its parentheses aside.
fn literal(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Nested(inner) => literal(inner),
        Expr::Value(ValueWithSpan {
            value: Value::SingleQuotedString(text) | Value::DoubleQuotedString(text),
            ..
        }) => Some(text),
        _ => None,
    }
}

/// `inner` within `open` and `close`, which only the typed text has.
fn typed(open: &str, inner: &str, close: &str) -> String {
    format!("{TYPED}{open}{TYPED}{inner}{TYPED}{close}{TYPED}")
}

/// The type of a literal that writes a date, or a date and a time to the
/// second; none for any other text, an impossible date included.
fn moment(text: &str) -> Option<&'static str> {
    let shape: String = text
        .chars()
        .map(|c| if c.is_ascii_digit() { '0' } else { c })
        .collect();
    let kind = match shape.as_str() {
        "0000-00-00" => "DATE",
        "0000-00-00 00:00:00" => "DATETIME",
        _ => return None,
    };
    let mut numbers = text.split(['-', ' ', ':']).flat_map(str::parse::<u32>);
    let [year, month, day] = std::array::from_fn(|_| numbers.next().unwrap_or_default());
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    let timed = numbers.zip([24, 60, 60]).all(|(part, end)| part < end);
    ((1..=days).contains(&day) && timed).then_some(kind)
}

/// The type MySQL gives `STR_TO_DATE()` for a constant format, by the parts
/// it reads; `%d`, `%D` and `%e` alone count as neither, as in its source.
fn read_as(format: &str) -> &'static str {
    let mut parts = Vec::new();
    let mut chars = format.chars();
    while let Some(c) = chars.next() {
        if c == '%' {
            parts.extend(chars.next());
        }
    }
    let any = |of: &str| parts.iter().any(|part| of.contains(*part));
    match (any("MVUXYWabcjmvuxyw"), any("HISThiklrs"), any("f")) {
        (true, _, true) => "DATETIME(6)",
        (false, _, true) => "TIME(6)",
        (true, true, false) => "DATETIME",
        (false, true, false) => "TIME",
        (_, false, false) => "DATE",
    }
}

/// The arguments of a call of `name`.
fn call<'e>(expr: &'e mut Expr, name: &str) -> Option<&'e mut Vec<FunctionArg>> {
    match expr {
        Expr::Function(Function {
            name: called,
            args: FunctionArguments::List(list),
            ..
        }) if called.to_string() == name => Some(&mut list.args),
        _ => None,
    }
}

/// The first placeholder of `CONCAT(?)` or, for a long text, `CONCAT(?, ?)`.
fn concatenated(expr: &mut Expr) -> Option<&mut Expr> {
    let args = call(expr, "CONCAT")?.iter_mut();
    let bound = args.map(|arg| match arg {
        FunctionArg::Unnamed(FunctionArgExpr::Expr(inner)) if placeholder(inner) => Some(inner),
        _ => None,
    });
    bound.collect::<Option<Vec<_>>>()?.into_iter().next()
}

fn placeholder(expr: &Expr) -> bool {
    matches!(expr, Expr::Value(value) if matches!(value.value, Value::Placeholder(_)))
}

/// What a [`TYPED`] part at the top of `expr` surrounds. Each is a shape the
/// walk prints for nothing else: an extension's own `CONCAT('a')` is printed
/// `CONCAT(CONCAT(?))`.
fn surrounded(expr: &mut Expr) -> Option<&mut Expr> {
    if let Expr::Cast { expr: inner, .. } = expr {
        let read = |inner: &mut Expr| match call(inner, "STR_TO_DATE").map(Vec::as_mut_slice) {
            Some([_, FunctionArg::Unnamed(FunctionArgExpr::Expr(format))]) => {
                concatenated(format).is_some()
            }
            _ => false,
        };
        return (placeholder(inner) || read(inner)).then_some(inner);
    }
    concatenated(expr)
}

impl Walk<'_> {
    /// A name, backticked.
    fn name(&mut self, ident: &mut Ident) -> R {
        need(
            is_name(&ident.value) && matches!(ident.quote_style, None | Some('`')),
            "a name other than ASCII letters, digits, _ and $",
        )?;
        ident.quote_style = Some('`');
        Ok(format!("`{}`", ident.value))
    }

    /// A column name, noting a personal one or one a scope may hide.
    fn column(&mut self, ident: &mut Ident) -> R {
        let personal = PERSONAL
            .iter()
            .any(|(_, name)| name.eq_ignore_ascii_case(&ident.value));
        if personal || scope::hidden_user_column(&ident.value, false) {
            self.named.push(ident.value.clone());
        }
        self.name(ident)
    }

    /// An alias or `WITH` name, which may not look like a table.
    fn table_alias(&mut self, alias: &mut TableAlias) -> R {
        let TableAlias {
            explicit,
            name,
            columns,
            at,
        } = alias;
        need_all(&[columns.is_empty(), at.is_none()], "alias columns")?;
        *explicit = true;
        let prefix = self.policy.prefix.to_ascii_lowercase();
        // The round trip reads a row scope's own alias, the table's name.
        need(
            !self.checking() || !name.value.to_ascii_lowercase().starts_with(&prefix),
            "an alias or WITH name that begins with the table prefix",
        )?;
        self.name(name)
    }

    /// Whether this is the first walk, over the extension's text; the round
    /// trip's walk only compares, and the first walk's checks are made.
    fn checking(&self) -> bool {
        self.values.is_some()
    }

    /// The row scoped table `table` names, without the prefix.
    fn scoped(&self, table: &str) -> Option<&'static str> {
        let name = table.strip_prefix(self.policy.prefix)?;
        SCOPED_CORE
            .iter()
            .find(|(scoped, _)| *scoped == name)
            .map(|(scoped, _)| *scoped)
    }

    /// Whether a `FROM` list holds at most [`MAX_TABLES`], asked before any
    /// work that grows with tables and conditions.
    fn few(list: &[TableWithJoins]) -> R<()> {
        let joins: usize = list.iter().map(|table| table.joins.len()).sum();
        let tables = list.len().saturating_add(joins);
        need(tables <= MAX_TABLES, "more than 61 tables")
    }

    /// The relations of the posts table in `from` kept from the privacy
    /// requests' rows, on the first walk ([`requests`]).
    fn keep_out(&self, from: &mut [TableWithJoins], selection: &mut Option<Expr>) -> R<()> {
        match self.checking() && !self.scoping {
            true => requests::keep_out(self.policy.prefix, from, selection),
            false => Ok(()),
        }
    }

    /// Whether a `FROM` list names a row scoped table at its top.
    fn touches(&self, list: &[TableWithJoins]) -> bool {
        let factors = list.iter().flat_map(|table| {
            std::iter::once(&table.relation).chain(table.joins.iter().map(|join| &join.relation))
        });
        factors
            .filter_map(|factor| match factor {
                TableFactor::Table { name, .. } => name.0.last().and_then(ObjectNamePart::as_ident),
                _ => None,
            })
            .any(|ident| self.scoped(&ident.value).is_some())
    }

    /// The conditions of `selection` a scoped table of `from`, but one an
    /// outer join pads, takes into its derived table, beside its scope, so
    /// the server can use its indexes:
    /// conjuncts at the top of `selection` that compare one of its columns
    /// with constants, which can neither fail nor take a time that depends
    /// on the rows the scope drops. Each is also kept where it stands.
    fn copies(
        &self,
        from: &[TableWithJoins],
        selection: Option<&Expr>,
    ) -> Vec<(String, scope::Copied)> {
        // A table an outer join pads with NULL takes none: a condition
        // filters it otherwise inside the join than in `WHERE`.
        let mut inner = Vec::new();
        for table in from {
            let mut kept = vec![&table.relation];
            for join in &table.joins {
                match join.join_operator {
                    JoinOperator::Left(_) | JoinOperator::LeftOuter(_) => {}
                    JoinOperator::Right(_) | JoinOperator::RightOuter(_) => {
                        kept = vec![&join.relation];
                    }
                    _ => kept.push(&join.relation),
                }
            }
            inner.extend(kept);
        }
        let relations: Vec<(String, &'static str)> = inner
            .into_iter()
            .filter_map(|factor| {
                let TableFactor::Table { name, .. } = factor else {
                    return None;
                };
                let scoped = name.0.last().and_then(ObjectNamePart::as_ident);
                visible(factor).zip(scoped.and_then(|table| self.scoped(&table.value)))
            })
            .collect();
        let alone = from.len() == 1 && from.iter().all(|table| table.joins.is_empty());
        let mut conjuncts = Vec::new();
        selection
            .into_iter()
            .for_each(|expr| conjunctions(expr, &mut conjuncts));
        let mut copies = Vec::new();
        for conjunct in conjuncts {
            for (name, table) in &relations {
                if let Some(copy) = scope::copied(conjunct, name, table, alone) {
                    copies.push((name.clone(), copy));
                }
            }
        }
        copies
    }

    /// `table` checked against the grants for `access`.
    fn grant(&mut self, table: &str, access: Access) -> R<()> {
        if !self.checking() {
            return Ok(());
        }
        let denied = || Refused::Table(table.to_owned());
        let name = table.strip_prefix(self.policy.prefix).ok_or_else(denied)?;
        let policy = self.policy;
        let own = policy.own.contains(name);
        let write = own || policy.write.contains(name);
        let read = write || policy.read.contains(name);
        let core = WHOLE_CORE.iter().any(|(whole, _)| *whole == name)
            || SCOPED_CORE.iter().any(|(scoped, _)| *scoped == name);
        // Another site's tables of a multisite: `{prefix}{id}_...`.
        let site = name
            .split_once('_')
            .is_some_and(|(id, _)| id.parse::<u64>().is_ok());
        let reserved = site || NETWORK_CORE.contains(&name) || name.starts_with("hyscribe_");
        let allowed = match access {
            Access::Read => read,
            Access::Write => write && !matches!(name, "users" | "usermeta"),
            Access::Truncate => own && !core,
        };
        if reserved || !allowed {
            return Err(denied());
        }
        self.tables.push(name.to_owned());
        Ok(())
    }

    fn query(&mut self, query: &mut Query) -> R {
        let Query {
            with,
            body,
            order_by,
            limit_clause,
            fetch,
            locks,
            for_clause,
            settings,
            format_clause,
            pipe_operators,
        } = query;
        let lock = locked(locks)?;
        let plain = with.is_none() && matches!(body.as_ref(), SetExpr::Select(_));
        need(
            lock.is_none() || plain,
            "a locking clause on a UNION or a WITH",
        )?;
        need_all(
            &[
                fetch.is_none(),
                for_clause.is_none(),
                settings.is_none(),
                format_clause.is_none(),
                pipe_operators.is_empty(),
            ],
            "a query clause of another dialect",
        )?;
        let scope = self.ctes.len();
        // A query's tables are only read, whatever their names.
        let targets = std::mem::take(&mut self.targets);
        self.locking |= lock.is_some();
        let clause = lock.as_ref().map(lock_text).unwrap_or_default();
        let outer = std::mem::replace(&mut self.lock, lock);
        let mut sql = match with {
            Some(with) => self.with(with)?,
            None => String::new(),
        };
        sql += &self.set_expr(body)?;
        if let Some(order_by) = order_by {
            sql += &self.order_by(order_by)?;
        }
        if let Some(limit) = limit_clause {
            sql += &self.limit(limit)?;
        }
        self.ctes.truncate(scope);
        self.targets = targets;
        self.lock = outer;
        Ok(sql + clause)
    }

    fn with(&mut self, with: &mut With) -> R {
        let With {
            with_token: _,
            recursive,
            cte_tables,
        } = with;
        need(!*recursive, "WITH RECURSIVE")?;
        let mut items = Vec::with_capacity(cte_tables.len());
        for cte in cte_tables {
            let Cte {
                alias,
                query,
                from,
                materialized,
                closing_paren_token: _,
            } = cte;
            need_all(&[from.is_none(), materialized.is_none()], "a WITH option")?;
            let name = self.table_alias(alias)?;
            let body = self.query(query)?;
            // Visible from the next WITH name on: a name is not recursive.
            self.ctes.push(alias.name.value.clone());
            items.push(format!("{name} AS ({body})"));
        }
        Ok(format!("WITH {} ", items.join(", ")))
    }

    fn set_expr(&mut self, body: &mut SetExpr) -> R {
        match body {
            SetExpr::Select(select) => self.select(select),
            SetExpr::Query(query) => Ok(format!("({})", self.query(query)?)),
            SetExpr::SetOperation {
                left,
                op: SetOperator::Union,
                set_quantifier,
                right,
            } => {
                let quantifier = match set_quantifier {
                    SetQuantifier::None => "",
                    SetQuantifier::All => " ALL",
                    SetQuantifier::Distinct => " DISTINCT",
                    other => return refuse(other),
                };
                let left = self.set_expr(left)?;
                let right = self.set_expr(right)?;
                Ok(format!("{left} UNION{quantifier} {right}"))
            }
            other => refuse(other),
        }
    }

    fn select(&mut self, select: &mut Select) -> R {
        let Select {
            select_token: _,
            optimizer_hints,
            distinct,
            select_modifiers,
            top,
            top_before_distinct,
            projection,
            exclude,
            into,
            from,
            lateral_views,
            prewhere,
            selection,
            connect_by,
            group_by,
            cluster_by,
            distribute_by,
            sort_by,
            having,
            named_window,
            qualify,
            window_before_qualify,
            value_table_mode,
            flavor,
        } = select;
        need(into.is_none(), "INTO")?;
        need_all(
            &[
                optimizer_hints.is_empty(),
                top.is_none(),
                !*top_before_distinct,
                exclude.is_none(),
                lateral_views.is_empty(),
                prewhere.is_none(),
                connect_by.is_empty(),
                cluster_by.is_empty(),
                distribute_by.is_empty(),
                sort_by.is_empty(),
                named_window.is_empty(),
                qualify.is_none(),
                !*window_before_qualify,
                value_table_mode.is_none(),
                *flavor == SelectFlavor::Standard,
            ],
            "a SELECT clause of another dialect",
        )?;
        let mut sql = String::from("SELECT");
        match distinct {
            None => {}
            Some(Distinct::Distinct) => sql += " DISTINCT",
            Some(other) => return refuse(other),
        }
        if let Some(SelectModifiers {
            high_priority,
            straight_join,
            sql_small_result,
            sql_big_result,
            sql_buffer_result,
            sql_no_cache,
            sql_calc_found_rows: _,
        }) = select_modifiers
        {
            need_all(
                &[
                    !*high_priority,
                    !*straight_join,
                    !*sql_small_result,
                    !*sql_big_result,
                    !*sql_buffer_result,
                    !*sql_no_cache,
                ],
                "a SELECT modifier other than SQL_CALC_FOUND_ROWS",
            )?;
            // With the others refused, the modifiers are this one.
            sql += " SQL_CALC_FOUND_ROWS";
        }
        let mut rels = Vec::new();
        let mut tables = Vec::with_capacity(from.len());
        Self::few(from)?;
        self.keep_out(from, selection)?;
        let copies = self.copies(from, selection.as_ref());
        let outer = std::mem::replace(&mut self.copies, copies);
        let walked: R<()> = from.iter_mut().try_for_each(|table| {
            tables.push(self.joined(table, &mut rels)?);
            Ok(())
        });
        self.copies = outer;
        walked?;
        sql += " ";
        sql += &self.projection(projection, &rels)?;
        if !tables.is_empty() {
            sql += " FROM ";
            sql += &tables.join(", ");
        }
        if let Some(selection) = selection {
            sql += " WHERE ";
            sql += &self.expr(selection)?;
        }
        match group_by {
            GroupByExpr::Expressions(exprs, modifiers) if modifiers.is_empty() => {
                if !exprs.is_empty() {
                    sql += " GROUP BY ";
                    sql += &self.list(exprs)?;
                }
            }
            other => return refuse(other),
        }
        if let Some(having) = having {
            sql += " HAVING ";
            sql += &self.expr(having)?;
        }
        Ok(sql)
    }

    fn projection(&mut self, items: &mut Vec<SelectItem>, rels: &[Rel]) -> R {
        let hide = !self.policy.personal;
        let prefix = self.policy.prefix;
        // The table with personal columns behind a relation, when they hide.
        let hidden = |rel: &Rel| {
            let table = rel.table.as_deref()?;
            WITH_PERSONAL
                .into_iter()
                .find(|(name, _)| hide && table.strip_prefix(prefix) == Some(*name))
        };
        let mut out = Vec::with_capacity(items.len());
        let mut sql = Vec::with_capacity(items.len());
        for mut item in std::mem::take(items) {
            match &mut item {
                SelectItem::UnnamedExpr(expr) => sql.push(self.expr(expr)?),
                SelectItem::ExprWithAlias { expr, alias } => {
                    let expr = self.expr(expr)?;
                    sql.push(format!("{expr} AS {}", self.name(alias)?));
                }
                SelectItem::Wildcard(options) => {
                    wildcard(options)?;
                    if rels.iter().any(|rel| hidden(rel).is_some()) {
                        if rels.iter().any(|rel| rel.using) {
                            return Err(Refused::Personal("*".into()));
                        }
                        // Each relation's columns in turn, as `*` lists them.
                        for rel in rels {
                            let qualifier = Ident::with_quote('`', rel.name.as_str());
                            let Some((table, columns)) = hidden(rel) else {
                                let name = ObjectName::from(vec![qualifier]);
                                out.push(SelectItem::QualifiedWildcard(
                                    SelectItemQualifiedWildcardKind::ObjectName(name),
                                    WildcardAdditionalOptions::default(),
                                ));
                                sql.push(format!("`{}`.*", rel.name));
                                continue;
                            };
                            for column in visible_columns(table, columns) {
                                let parts = vec![qualifier.clone(), Ident::with_quote('`', column)];
                                out.push(SelectItem::UnnamedExpr(Expr::CompoundIdentifier(parts)));
                                sql.push(format!("`{}`.`{column}`", rel.name));
                            }
                        }
                        continue;
                    }
                    sql.push("*".into());
                }
                SelectItem::QualifiedWildcard(
                    SelectItemQualifiedWildcardKind::ObjectName(name),
                    options,
                ) => {
                    wildcard(options)?;
                    let ident = single(name)?;
                    let qualifier = self.name(ident)?;
                    // A server that ignores the case of names would find
                    // the table this check did not.
                    let mut behind = rels.iter().filter(|rel| rel.name == ident.value).peekable();
                    need(behind.peek().is_some(), "a wildcard of no table")?;
                    let behind = behind.find_map(hidden);
                    if let Some((table, columns)) = behind {
                        for column in visible_columns(table, columns) {
                            let parts = vec![ident.clone(), Ident::with_quote('`', column)];
                            out.push(SelectItem::UnnamedExpr(Expr::CompoundIdentifier(parts)));
                            sql.push(format!("{qualifier}.`{column}`"));
                        }
                        continue;
                    }
                    sql.push(format!("{qualifier}.*"));
                }
                other => return refuse(other),
            }
            out.push(item);
        }
        *items = out;
        Ok(sql.join(", "))
    }

    /// A table and its joins, adding each relation to `rels`.
    fn joined(&mut self, table: &mut TableWithJoins, rels: &mut Vec<Rel>) -> R {
        let TableWithJoins { relation, joins } = table;
        let mut sql = self.factor(relation, rels, false)?;
        for Join {
            relation,
            global,
            join_operator,
        } in joins
        {
            need(!*global, "GLOBAL")?;
            let (keyword, constraint) = match join_operator {
                JoinOperator::Join(c) => ("JOIN", c),
                JoinOperator::Inner(c) => ("INNER JOIN", c),
                JoinOperator::Left(c) => ("LEFT JOIN", c),
                JoinOperator::LeftOuter(c) => ("LEFT OUTER JOIN", c),
                JoinOperator::Right(c) => ("RIGHT JOIN", c),
                JoinOperator::RightOuter(c) => ("RIGHT OUTER JOIN", c),
                JoinOperator::CrossJoin(c) => ("CROSS JOIN", c),
                JoinOperator::StraightJoin(c) => ("STRAIGHT_JOIN", c),
                _ => return Err(not_allowed("this join")),
            };
            let using = matches!(constraint, JoinConstraint::Using(_));
            let table = self.factor(relation, rels, using)?;
            let on = match constraint {
                JoinConstraint::None => String::new(),
                JoinConstraint::On(expr) => format!(" ON {}", self.expr(expr)?),
                JoinConstraint::Using(names) => {
                    let mut columns = Vec::with_capacity(names.len());
                    for name in names {
                        columns.push(self.column(single(name)?)?);
                    }
                    format!(" USING ({})", columns.join(", "))
                }
                _ => return Err(not_allowed("NATURAL")),
            };
            sql += &format!(" {keyword} {table}{on}");
        }
        Ok(sql)
    }

    fn factor(&mut self, factor: &mut TableFactor, rels: &mut Vec<Rel>, using: bool) -> R {
        match factor {
            TableFactor::Table {
                name,
                alias,
                args,
                with_hints,
                version,
                with_ordinality,
                partitions,
                json_path,
                sample,
                index_directives,
                inheritance,
            } => {
                need(partitions.is_empty(), "PARTITION")?;
                need_all(
                    &[
                        args.is_none(),
                        with_hints.is_empty(),
                        version.is_none(),
                        !*with_ordinality,
                        json_path.is_none(),
                        sample.is_none(),
                        inheritance.is_none(),
                    ],
                    "a table option of another dialect",
                )?;
                let ident = single(name)?;
                let table = ident.value.clone();
                // Unquoted, `DUAL` is no table: a `FROM` of no rows to read.
                if ident.quote_style.is_none() && table.eq_ignore_ascii_case("DUAL") {
                    need_all(
                        &[alias.is_none(), index_directives.is_empty()],
                        "DUAL's alias",
                    )?;
                    ident.value = "DUAL".into();
                    return Ok("DUAL".into());
                }
                let cte = self.ctes.contains(&table);
                if !cte && !self.scoping {
                    // A lock keeps others from the rows, as a write does.
                    let access = match self.lock {
                        Some(_) => Access::Write,
                        None => Access::Read,
                    };
                    self.grant(&table, access)?;
                }
                let visible = alias.as_ref().map_or(&table, |alias| &alias.name.value);
                let target = self.targets.contains(visible);
                let scoped = self
                    .scoped(&table)
                    .filter(|_| self.checking() && !self.scoping && !cte);
                // A hint could make the server read rows before the scope drops them.
                need(
                    scoped.is_none() || index_directives.is_empty(),
                    "an index hint on a row scoped table",
                )?;
                if let Some(scoped) = scoped.filter(|_| !target) {
                    let alias = alias.take();
                    return self.scoped_read(factor, (&table, scoped), alias, rels, using);
                }
                let mut sql = self.name(ident)?;
                let visible = match alias {
                    Some(alias) => {
                        sql += " AS ";
                        sql += &self.table_alias(alias)?;
                        alias.name.value.clone()
                    }
                    None => table.clone(),
                };
                for directive in index_directives {
                    sql += " ";
                    sql += &self.index_hint(directive)?;
                }
                rels.push(Rel {
                    name: visible,
                    table: (!cte).then_some(table),
                    using,
                });
                Ok(sql)
            }
            TableFactor::Derived {
                lateral,
                subquery,
                alias,
                sample,
            } => {
                need_all(&[!*lateral, sample.is_none()], "LATERAL")?;
                need(
                    self.lock.is_none() || !self.checking(),
                    "a locking clause over a derived table",
                )?;
                let Some(alias) = alias else {
                    return Err(not_allowed("a derived table without an alias"));
                };
                let body = self.query(subquery)?;
                let name = self.table_alias(alias)?;
                rels.push(Rel {
                    name: alias.name.value.clone(),
                    table: None,
                    using,
                });
                Ok(format!("({body}) AS {name}"))
            }
            other => refuse(other),
        }
    }

    /// The row scoped table `table` read in a query: in its place, the
    /// derived table of its scope, by its alias or else its own name.
    fn scoped_read(
        &mut self,
        factor: &mut TableFactor,
        (table, scoped): (&str, &str),
        alias: Option<TableAlias>,
        rels: &mut Vec<Rel>,
        using: bool,
    ) -> R {
        let writing = std::mem::take(&mut self.writing);
        let visible = alias
            .as_ref()
            .map_or(table, |alias| alias.name.value.as_str());
        let copied: Vec<scope::Copied> = self
            .copies
            .iter()
            .filter(|(name, _)| name == visible)
            .map(|(_, condition)| condition.clone())
            .collect();
        // An outer clause locks no row of a derived table, so the scope's has it.
        let (mut subquery, values) =
            scope::derived(self.policy, scoped, writing || self.lock.is_some(), copied)?;
        subquery.locks.extend(self.lock.clone());
        self.pending.extend(values);
        self.scoping = true;
        let body = self.query(&mut subquery);
        self.scoping = false;
        let body = body?;
        let (alias, name) = match alias {
            Some(mut alias) => {
                let name = self.table_alias(&mut alias)?;
                (alias, name)
            }
            // The table's own name, which its scope's walk took as a name.
            None => {
                let alias = TableAlias {
                    explicit: true,
                    name: Ident::with_quote('`', table),
                    columns: Vec::new(),
                    at: None,
                };
                (alias, format!("`{table}`"))
            }
        };
        rels.push(Rel {
            name: alias.name.value.clone(),
            table: None,
            using,
        });
        *factor = TableFactor::Derived {
            lateral: false,
            subquery: Box::new(subquery),
            alias: Some(alias),
            sample: None,
        };
        Ok(format!("({body}) AS {name}"))
    }

    /// The rows a single-table `UPDATE` or `DELETE` of a row scoped table
    /// writes, chosen first from its materialized write scope: `selection`
    /// becomes `<scope> AND <rel>.<id> IN (SELECT <rel>.<id> FROM <table> AS
    /// <rel> WHERE <selection>)`, its inner table the scope's derived table.
    /// `<scope>` holds the table itself to the same rows, found by an index:
    /// the write scope and the conditions [`scope::copied`] takes. A row left
    /// out never has the extension's own condition run, whose time would tell.
    fn chosen(&mut self, rel: &Rel, selection: &mut Option<Expr>) {
        let scoped = rel.table.as_deref().and_then(|table| self.scoped(table));
        let scoped = scoped.zip(scoped.and_then(scope::id));
        let Some((table, (scoped, id))) = rel.table.clone().zip(scoped) else {
            return;
        };
        let column = Expr::CompoundIdentifier(vec![
            Ident::with_quote('`', rel.name.as_str()),
            Ident::with_quote('`', id),
        ]);
        let mut conjuncts = Vec::new();
        selection
            .iter()
            .for_each(|expr| conjunctions(expr, &mut conjuncts));
        let copies = conjuncts
            .into_iter()
            .filter_map(|conjunct| scope::copied(conjunct, &rel.name, scoped, true))
            .collect();
        let (own, values) = scope::rows(self.policy, scoped, copies);
        self.pending.extend(values);
        let subquery = scope::chosen(&table, &rel.name, column.clone(), selection.take());
        let within = Expr::In {
            expr: Box::new(column),
            target: InTarget::Subquery(Box::new(subquery)),
            negated: false,
            global: false,
        };
        *selection = Some(Expr::BinaryOp {
            left: Box::new(own),
            op: BinaryOperator::And,
            right: Box::new(within),
        });
        self.writing = true;
    }

    fn index_hint(&mut self, directive: &mut TableIndexDirective) -> R {
        let TableIndexDirective::MySql(TableIndexHints {
            hint_type,
            index_type,
            for_clause,
            index_names,
        }) = directive
        else {
            return Err(not_allowed("an index hint of another dialect"));
        };
        let hint = match hint_type {
            TableIndexHintType::Use => "USE",
            TableIndexHintType::Ignore => "IGNORE",
            TableIndexHintType::Force => "FORCE",
        };
        let kind = match index_type {
            TableIndexType::Index => "INDEX",
            TableIndexType::Key => "KEY",
        };
        let target = match for_clause {
            None => "",
            Some(TableIndexHintForClause::Join) => " FOR JOIN",
            Some(TableIndexHintForClause::OrderBy) => " FOR ORDER BY",
            Some(TableIndexHintForClause::GroupBy) => " FOR GROUP BY",
        };
        let mut names = Vec::with_capacity(index_names.len());
        for name in index_names {
            names.push(self.name(name)?);
        }
        Ok(format!("{hint} {kind}{target} ({})", names.join(", ")))
    }

    fn order_by(&mut self, order_by: &mut OrderBy) -> R {
        let OrderBy { kind, interpolate } = order_by;
        need(interpolate.is_none(), "INTERPOLATE")?;
        match kind {
            OrderByKind::Expressions(items) => {
                Ok(format!(" ORDER BY {}", self.order_items(items)?))
            }
            OrderByKind::All(_) => Err(not_allowed("ORDER BY ALL")),
        }
    }

    fn order_items(&mut self, items: &mut [OrderByExpr]) -> R {
        let mut sql = Vec::with_capacity(items.len());
        for OrderByExpr {
            expr,
            options: OrderByOptions { sort, nulls_first },
            with_fill,
        } in items
        {
            need_all(
                &[nulls_first.is_none(), with_fill.is_none()],
                "NULLS FIRST or WITH FILL",
            )?;
            let direction = match sort {
                None => "",
                Some(OrderBySort::Asc) => " ASC",
                Some(OrderBySort::Desc) => " DESC",
                Some(OrderBySort::Using(_)) => return Err(not_allowed("ORDER BY USING")),
            };
            sql.push(format!("{}{direction}", self.expr(expr)?));
        }
        Ok(sql.join(", "))
    }

    fn limit(&mut self, limit: &mut LimitClause) -> R {
        match limit {
            LimitClause::LimitOffset {
                limit: Some(limit),
                offset,
                limit_by,
            } if limit_by.is_empty() => {
                let mut sql = format!(" LIMIT {}", self.expr(limit)?);
                if let Some(Offset { value, rows }) = offset {
                    need(*rows == OffsetRows::None, "OFFSET ... ROWS")?;
                    sql += " OFFSET ";
                    sql += &self.expr(value)?;
                }
                Ok(sql)
            }
            LimitClause::OffsetCommaLimit { offset, limit } => {
                let offset = self.expr(offset)?;
                Ok(format!(" LIMIT {offset}, {}", self.expr(limit)?))
            }
            other => refuse(other),
        }
    }

    fn list(&mut self, exprs: &mut [Expr]) -> R {
        let mut sql = Vec::with_capacity(exprs.len());
        for expr in exprs {
            sql.push(self.expr(expr)?);
        }
        Ok(sql.join(", "))
    }

    fn optional(&mut self, expr: &mut Option<Box<Expr>>) -> R<Option<String>> {
        expr.as_mut().map(|expr| self.expr(expr)).transpose()
    }

    fn expr(&mut self, expr: &mut Expr) -> R {
        unnest(expr);
        if self.typed
            && let Some(inner) = surrounded(expr)
        {
            *expr = inner.clone();
        }
        Ok(match expr {
            Expr::Identifier(ident) => self.column(ident)?,
            Expr::CompoundIdentifier(parts) => match parts.as_mut_slice() {
                [qualifier, column] => {
                    let qualifier = self.name(qualifier)?;
                    format!("{qualifier}.{}", self.column(column)?)
                }
                _ => return Err(not_allowed("a name of more than two parts")),
            },
            // `CONCAT()` of one text is that text, as a string to both
            // engines, its collation as weak as a literal's; of the parts of
            // a long one, that text whole.
            Expr::Value(ValueWithSpan {
                value: Value::SingleQuotedString(_) | Value::DoubleQuotedString(_),
                ..
            }) => {
                let parts = literal(expr).map_or(1, |text| whole_parts(text).count());
                let mark = self.compared(expr)?;
                let more = format!(", {mark}").repeat(parts - 1);
                typed("CONCAT(", &mark, &format!("{more})"))
            }
            Expr::Value(value) => self.value(value)?,
            Expr::BinaryOp { left, op, right } => {
                let interval = |side: &Expr| matches!(side, Expr::Interval(_));
                let walk: fn(&mut Self, &mut Expr) -> R = match op {
                    BinaryOperator::Eq
                    | BinaryOperator::NotEq
                    | BinaryOperator::Lt
                    | BinaryOperator::LtEq
                    | BinaryOperator::Gt
                    | BinaryOperator::GtEq
                    | BinaryOperator::Spaceship => Self::compared,
                    _ if interval(left) || interval(right) => Self::dated,
                    _ => Self::expr,
                };
                let op = binary(op).ok_or_else(|| not_allowed(&format!("the operator {op}")))?;
                let left = walk(self, left)?;
                format!("({left} {op} {})", walk(self, right)?)
            }
            Expr::UnaryOp { op, expr } => {
                let op = match op {
                    UnaryOperator::Minus => "-",
                    UnaryOperator::Not => "NOT ",
                    other => return refuse(other),
                };
                format!("({op}{})", self.expr(expr)?)
            }
            Expr::IsNull(expr) => format!("({} IS NULL)", self.expr(expr)?),
            Expr::IsNotNull(expr) => format!("({} IS NOT NULL)", self.expr(expr)?),
            Expr::In {
                expr,
                target,
                negated,
                global,
            } => {
                need(!*global, "GLOBAL IN")?;
                let left = self.row(expr)?;
                let right = match target {
                    InTarget::List(items) => {
                        let items: R<Vec<String>> =
                            items.iter_mut().map(|item| self.row(item)).collect();
                        items?.join(", ")
                    }
                    InTarget::Subquery(query) => self.query(query)?,
                    _ => return Err(not_allowed("IN of a table or array")),
                };
                format!("({left}{} IN ({right}))", not(*negated))
            }
            Expr::Between {
                expr,
                negated,
                low,
                high,
            } => {
                let expr = self.compared(expr)?;
                let low = self.compared(low)?;
                let high = self.compared(high)?;
                format!("({expr}{} BETWEEN {low} AND {high})", not(*negated))
            }
            Expr::Like {
                negated,
                any,
                expr,
                pattern,
                escape_char,
            } => {
                need(!*any, "LIKE ANY")?;
                let expr = self.compared(expr)?;
                let pattern = self.compared(pattern)?;
                let escape = escape_char.as_mut().map(|c| self.compared(c)).transpose()?;
                let escape = escape.map(|c| format!(" ESCAPE {c}")).unwrap_or_default();
                format!("({expr}{} LIKE {pattern}{escape})", not(*negated))
            }
            Expr::RLike {
                negated,
                expr,
                pattern,
                regexp,
            } => {
                let keyword = if *regexp { "REGEXP" } else { "RLIKE" };
                let expr = self.expr(expr)?;
                let walked = self.compared(pattern)?;
                // A pattern made per row can fail per row, an oracle of the row's values.
                need(
                    matches!(pattern.as_ref(), Expr::Value(_)),
                    "a REGEXP pattern other than a literal",
                )?;
                format!("({expr}{} {keyword} {walked})", not(*negated))
            }
            Expr::Function(function) => self.function(function)?,
            Expr::Case {
                case_token: _,
                end_token: _,
                operand,
                conditions,
                else_result,
            } => {
                let mut sql = String::from("(CASE");
                if let Some(operand) = self.optional(operand)? {
                    sql += &format!(" {operand}");
                }
                for CaseWhen { condition, result } in conditions {
                    let condition = self.expr(condition)?;
                    sql += &format!(" WHEN {condition} THEN {}", self.expr(result)?);
                }
                if let Some(result) = self.optional(else_result)? {
                    sql += &format!(" ELSE {result}");
                }
                sql + " END)"
            }
            Expr::Exists { subquery, negated } => {
                let not = if *negated { "NOT " } else { "" };
                format!("({not}EXISTS ({}))", self.query(subquery)?)
            }
            Expr::Subquery(query) => format!("({})", self.query(query)?),
            Expr::Cast {
                kind: CastKind::Cast,
                expr,
                data_type: target,
                format: None,
            } => format!("CAST({} AS {})", self.expr(expr)?, data_type(target)?),
            Expr::Convert {
                is_try: false,
                expr,
                data_type: Some(target),
                charset: None,
                target_before_value: false,
                // Empty unless the type comes first, as MySQL never has it.
                styles: _,
            } => {
                format!("CONVERT({}, {})", self.expr(expr)?, data_type(target)?)
            }
            Expr::Substring {
                expr,
                substring_from,
                substring_for,
                special,
                shorthand,
            } => {
                *shorthand = false;
                let mut sql = format!("SUBSTRING({}", self.expr(expr)?);
                let (from, length) = if *special {
                    (", ", ", ")
                } else {
                    (" FROM ", " FOR ")
                };
                let start = self.optional(substring_from)?;
                sql += &start
                    .map(|start| format!("{from}{start}"))
                    .unwrap_or_default();
                let count = self.optional(substring_for)?;
                sql += &count
                    .map(|count| format!("{length}{count}"))
                    .unwrap_or_default();
                sql + ")"
            }
            Expr::Trim {
                trim_where,
                trim_what,
                expr,
                trim_characters: None,
            } => {
                let mut sql = String::from("TRIM(");
                if let Some(side) = trim_where {
                    sql += match side {
                        TrimWhereField::Both => "BOTH ",
                        TrimWhereField::Leading => "LEADING ",
                        TrimWhereField::Trailing => "TRAILING ",
                    };
                }
                if let Some(what) = self.optional(trim_what)? {
                    sql += &format!("{what} ");
                }
                if trim_where.is_some() || trim_what.is_some() {
                    sql += "FROM ";
                }
                format!("{sql}{})", self.expr(expr)?)
            }
            Expr::Ceil {
                expr,
                field: CeilFloorKind::DateTimeField(DateTimeField::NoDateTime),
            } => format!("CEIL({})", self.expr(expr)?),
            Expr::Floor {
                expr,
                field: CeilFloorKind::DateTimeField(DateTimeField::NoDateTime),
            } => format!("FLOOR({})", self.expr(expr)?),
            Expr::Collate { expr, collation } => {
                let expr = self.expr(expr)?;
                format!("({expr} COLLATE {})", self.name(single(collation)?)?)
            }
            Expr::Interval(interval) => self.interval(interval)?,
            Expr::MatchAgainst {
                columns,
                match_value,
                opt_search_modifier,
            } => {
                let mut names = Vec::with_capacity(columns.len());
                for column in columns {
                    names.push(self.qualified(column)?.1);
                }
                let value = self.value(match_value)?;
                let modifier = match opt_search_modifier {
                    None => "",
                    Some(SearchModifier::InNaturalLanguageMode) => " IN NATURAL LANGUAGE MODE",
                    Some(SearchModifier::InNaturalLanguageModeWithQueryExpansion) => {
                        " IN NATURAL LANGUAGE MODE WITH QUERY EXPANSION"
                    }
                    Some(SearchModifier::InBooleanMode) => " IN BOOLEAN MODE",
                    Some(SearchModifier::WithQueryExpansion) => " WITH QUERY EXPANSION",
                };
                format!("(MATCH ({}) AGAINST ({value}{modifier}))", names.join(", "))
            }
            other => return refuse(other),
        })
    }

    /// A side of `IN`: an expression, or a row of them.
    fn row(&mut self, expr: &mut Expr) -> R {
        match expr {
            Expr::Tuple(items) => Ok(format!("({})", self.compared_list(items)?)),
            other => self.compared(other),
        }
    }

    /// An expression where both engines read a parameter as they read a
    /// literal: compared with another, or stored in a column.
    fn compared(&mut self, expr: &mut Expr) -> R {
        unnest(expr);
        match expr {
            Expr::Value(value) => self.value(value),
            other => self.expr(other),
        }
    }

    fn compared_list(&mut self, exprs: &mut [Expr]) -> R {
        let sql: R<Vec<String>> = exprs.iter_mut().map(|expr| self.compared(expr)).collect();
        Ok(sql?.join(", "))
    }

    /// The date an interval is added to or a function reads: a literal that
    /// writes one is of its type, so the answer has no fraction digits.
    fn dated(&mut self, expr: &mut Expr) -> R {
        match literal(expr).and_then(moment) {
            Some(kind) => {
                let sql = self.compared(expr);
                sql.map(|sql| typed("CAST(", &sql, &format!(" AS {kind})")))
            }
            None => self.expr(expr),
        }
    }

    fn interval(&mut self, interval: &mut Interval) -> R {
        let Interval {
            value,
            leading_field,
            leading_precision,
            last_field,
            fractional_seconds_precision,
        } = interval;
        need_all(
            &[
                leading_precision.is_none(),
                last_field.is_none(),
                fractional_seconds_precision.is_none(),
            ],
            "an INTERVAL of two units or a precision",
        )?;
        let unit = leading_field
            .as_ref()
            .and_then(unit)
            .ok_or_else(|| not_allowed("this INTERVAL unit"))?;
        Ok(format!("INTERVAL {} {unit}", self.expr(value)?))
    }

    fn value(&mut self, value: &mut ValueWithSpan) -> R {
        match (&mut value.value, self.values.as_deref_mut()) {
            (Value::Number(text, false), _) => {
                *text = canonical(text)?;
                Ok(text.clone())
            }
            (Value::Boolean(true), _) => Ok("TRUE".into()),
            (Value::Boolean(false), _) => Ok("FALSE".into()),
            (Value::Null, _) => Ok("NULL".into()),
            (Value::SingleQuotedString(text) | Value::DoubleQuotedString(text), Some(values)) => {
                values.push(std::mem::take(text));
                Ok(self.bind(value))
            }
            (Value::Placeholder(_), Some(values)) if !self.pending.is_empty() => {
                values.extend(self.pending.pop_front());
                Ok(self.bind(value))
            }
            (Value::Placeholder(_), None) => Ok(self.bind(value)),
            (other, _) => refuse(other),
        }
    }

    /// Numbers a placeholder in walk order and prints its mark.
    fn bind(&mut self, value: &mut ValueWithSpan) -> String {
        let number = self.count;
        self.count += 1;
        value.value = Value::Placeholder(format!("?{number}"));
        format!("{PARAM}{number}{PARAM}")
    }

    fn function(&mut self, function: &mut Function) -> R {
        let Function {
            name,
            uses_odbc_syntax,
            parameters,
            args,
            within_group,
            filter,
            null_treatment,
            over,
        } = function;
        need_all(
            &[
                !*uses_odbc_syntax,
                *parameters == FunctionArguments::None,
                within_group.is_empty(),
                filter.is_none(),
                null_treatment.is_none(),
                over.is_none(),
            ],
            "a window, filter or ODBC function",
        )?;
        let ident = single(name)?;
        need(ident.quote_style.is_none(), "a quoted function name")?;
        let upper = ident.value.to_ascii_uppercase();
        let canonical = FUNCTIONS
            .into_iter()
            .chain((self.odku).then_some("VALUES"))
            .find(|known| *known == upper)
            .ok_or_else(|| Refused::NotAllowed(format!("the function {}", ident.value)))?;
        ident.value = canonical.to_owned();
        self.json |= canonical.starts_with("JSON_");
        self.counts |= COUNTS.contains(&canonical);
        let FunctionArguments::List(FunctionArgumentList {
            duplicate_treatment,
            args,
            clauses,
        }) = args
        else {
            need(
                *args == FunctionArguments::None && canonical == "CURRENT_TIMESTAMP",
                "a function without an argument list",
            )?;
            return Ok(canonical.into());
        };
        let mut sql = format!("{canonical}(");
        match duplicate_treatment {
            None => {}
            Some(DuplicateTreatment::Distinct) if AGGREGATES.contains(&canonical) => {
                sql += "DISTINCT ";
            }
            Some(_) => return Err(not_allowed("ALL or DISTINCT in this function")),
        }
        need(
            args.is_empty() || !NO_ARGUMENTS.contains(&canonical),
            "an argument to this function",
        )?;
        let read_as = match args.as_slice() {
            [_, FunctionArg::Unnamed(FunctionArgExpr::Expr(format))]
                if canonical == "STR_TO_DATE" =>
            {
                literal(format).map(read_as)
            }
            _ => None,
        };
        let mut items = Vec::with_capacity(args.len());
        for (position, arg) in args.iter_mut().enumerate() {
            items.push(match arg {
                FunctionArg::Unnamed(FunctionArgExpr::Expr(expr))
                    if position == 0 && canonical == "TIMESTAMPDIFF" =>
                {
                    let unit = match expr {
                        Expr::Identifier(ident) => ident.value.to_ascii_uppercase(),
                        _ => String::new(),
                    };
                    need(UNITS.contains(&unit.as_str()), "this TIMESTAMPDIFF unit")?;
                    *expr = Expr::Identifier(Ident::new(unit.clone()));
                    unit
                }
                FunctionArg::Unnamed(FunctionArgExpr::Expr(expr))
                    if position == 0 && DATED.contains(&canonical) =>
                {
                    self.dated(expr)?
                }
                FunctionArg::Unnamed(FunctionArgExpr::Expr(expr)) => self.expr(expr)?,
                FunctionArg::Unnamed(FunctionArgExpr::Wildcard) if canonical == "COUNT" => {
                    "*".into()
                }
                other => return refuse(other),
            });
        }
        sql += &items.join(", ");
        for clause in clauses {
            match clause {
                FunctionArgumentClause::OrderBy(order) if canonical == "GROUP_CONCAT" => {
                    sql += " ORDER BY ";
                    sql += &self.order_items(order)?;
                }
                other => return refuse(other),
            }
        }
        sql += ")";
        Ok(match read_as {
            Some(kind) => typed("CAST(", &sql, &format!(" AS {kind})")),
            None => sql,
        })
    }

    /// A column name, alone or qualified: its qualifier and its text.
    fn qualified(&mut self, name: &mut ObjectName) -> R<(Option<String>, String)> {
        match name.0.as_mut_slice() {
            [ObjectNamePart::Identifier(column)] => Ok((None, self.column(column)?)),
            [
                ObjectNamePart::Identifier(qualifier),
                ObjectNamePart::Identifier(column),
            ] => {
                let sql = self.name(qualifier)?;
                let sql = format!("{sql}.{}", self.column(column)?);
                Ok((Some(qualifier.value.clone()), sql))
            }
            _ => Err(not_allowed("a name of more than two parts")),
        }
    }

    fn assignment(&mut self, assignment: &mut Assignment) -> R<(Option<String>, String)> {
        let Assignment { target, value } = assignment;
        let AssignmentTarget::ColumnName(name) = target else {
            return Err(not_allowed("a tuple assignment"));
        };
        let (qualifier, column) = self.qualified(name)?;
        Ok((qualifier, format!("{column} = {}", self.compared(value)?)))
    }

    fn assignments(&mut self, assignments: &mut [Assignment]) -> R {
        let mut sql = Vec::with_capacity(assignments.len());
        for assignment in assignments {
            sql.push(self.assignment(assignment)?.1);
        }
        Ok(sql.join(", "))
    }

    fn insert(&mut self, insert: &mut Insert) -> R<(Kind, String)> {
        let Insert {
            insert_token: _,
            optimizer_hints,
            or,
            ignore,
            into,
            table,
            table_alias,
            columns,
            by_name,
            overwrite,
            source,
            assignments,
            partitioned,
            after_columns,
            overriding,
            has_table_keyword,
            on,
            returning,
            output,
            replace_into,
            priority,
            insert_alias,
            settings,
            format_clause,
            multi_table_insert_type,
            multi_table_into_clauses,
            multi_table_when_clauses,
            multi_table_else_clause,
        } = insert;
        need(returning.is_none(), "RETURNING")?;
        need(priority.is_none(), "LOW_PRIORITY, DELAYED or HIGH_PRIORITY")?;
        need_all(
            &[
                optimizer_hints.is_empty(),
                or.is_none(),
                table_alias.is_none(),
                !*by_name,
                !*overwrite,
                partitioned.is_none(),
                after_columns.is_empty(),
                overriding.is_none(),
                !*has_table_keyword,
                output.is_none(),
                insert_alias.is_none(),
                settings.is_none(),
                format_clause.is_none(),
                multi_table_insert_type.is_none(),
                multi_table_into_clauses.is_empty(),
                multi_table_when_clauses.is_empty(),
                multi_table_else_clause.is_none(),
            ],
            "an INSERT clause of another dialect",
        )?;
        *into = true;
        let TableObject::TableName(name) = table else {
            return Err(not_allowed("INSERT into a function or a query"));
        };
        let ident = single(name)?;
        self.grant(&ident.value, Access::Write)?;
        if self.checking() && requests::is_posts(self.policy.prefix, &ident.value) {
            let by_id = *replace_into || on.is_some();
            let source = source.as_deref();
            requests::inserted(self.policy.prefix, columns, source, assignments, by_id)?;
        }
        let scoped = self.scoped(&ident.value).filter(|_| self.checking());
        if let Some(scoped) = scoped {
            need(
                !*replace_into && on.is_none(),
                "REPLACE or ON DUPLICATE KEY UPDATE into a row scoped table",
            )?;
            self.scoped_rows(scoped, columns, source.as_deref(), assignments)?;
        }
        let (kind, verb) = match (*replace_into, *ignore) {
            (true, _) => (Kind::Replace, "REPLACE"),
            (false, true) => (Kind::Insert, "INSERT IGNORE"),
            (false, false) => (Kind::Insert, "INSERT"),
        };
        let mut sql = format!("{verb} INTO {}", self.name(ident)?);
        if !columns.is_empty() {
            let mut names = Vec::with_capacity(columns.len());
            for column in columns {
                names.push(self.column(single(column)?)?);
            }
            sql += &format!(" ({})", names.join(", "));
        }
        match source {
            // A source and assignments together are not SQL any parser reads.
            Some(query) => {
                sql += " ";
                sql += &self.insert_source(query)?;
            }
            None => {
                need(!assignments.is_empty(), "an INSERT without values")?;
                sql += " SET ";
                sql += &self.assignments(assignments)?;
            }
        }
        match on {
            None => {}
            Some(OnInsert::DuplicateKeyUpdate(assignments)) => {
                self.odku = true;
                let updates = self.assignments(assignments)?;
                self.odku = false;
                sql += &format!(" ON DUPLICATE KEY UPDATE {updates}");
            }
            Some(_) => return Err(not_allowed("ON CONFLICT")),
        }
        Ok((kind, sql))
    }

    /// The rows an `INSERT` adds to the row scoped table `table`: each with
    /// its key a literal the grants cover, none with its id, which could name
    /// another row. A query's rows all have the key its `SELECT` list gives.
    fn scoped_rows(
        &self,
        table: &str,
        columns: &[ObjectName],
        source: Option<&Query>,
        assignments: &[Assignment],
    ) -> R<()> {
        let key = scope::key(table).unwrap_or_default();
        let granted = |value: Option<&Expr>| {
            let key = value.and_then(literal);
            need(
                key.is_some_and(|key| scope::writable(self.policy.scopes, table, key)),
                "a row scoped table's row with a key the grants do not cover",
            )
        };
        let id = scope::id(table).unwrap_or_default();
        let set = |name: &str| {
            need(
                !name.eq_ignore_ascii_case(id),
                "a row scoped table's id set by INSERT",
            )
        };
        let Some(source) = source else {
            let column = |assignment| assigned(assignment).last().copied().unwrap_or_default();
            for assignment in assignments {
                set(column(assignment))?;
            }
            let value = assignments
                .iter()
                .find(|assignment| column(assignment).eq_ignore_ascii_case(key))
                .map(|assignment| &assignment.value);
            return granted(value);
        };
        let names: Vec<&str> = columns
            .iter()
            .filter_map(|name| name.0.last().and_then(ObjectNamePart::as_ident))
            .map(|ident| ident.value.as_str())
            .collect();
        for name in &names {
            set(name)?;
        }
        let at = names.iter().position(|name| name.eq_ignore_ascii_case(key));
        match source.body.as_ref() {
            SetExpr::Values(values) => values
                .rows
                .iter()
                .try_for_each(|row| granted(at.and_then(|at| row.content.get(at)))),
            SetExpr::Select(select) => {
                // `*` would move the key from its place in the list.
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
                let items = items.filter(|items| items.len() == names.len());
                granted(at.zip(items).and_then(|(at, items)| items.get(at).copied()))
            }
            _ => Err(not_allowed("INSERT ... UNION into a row scoped table")),
        }
    }

    fn insert_source(&mut self, query: &mut Query) -> R {
        let Query {
            with,
            body,
            order_by,
            limit_clause,
            fetch,
            locks,
            for_clause,
            settings,
            format_clause,
            pipe_operators,
        } = query;
        let SetExpr::Values(Values {
            explicit_row,
            value_keyword,
            rows,
        }) = body.as_mut()
        else {
            return self.query(query);
        };
        need_all(
            &[
                with.is_none(),
                order_by.is_none(),
                limit_clause.is_none(),
                fetch.is_none(),
                locks.is_empty(),
                for_clause.is_none(),
                settings.is_none(),
                format_clause.is_none(),
                pipe_operators.is_empty(),
            ],
            "a clause after VALUES",
        )?;
        need(!*explicit_row, "ROW()")?;
        *value_keyword = false;
        let mut printed = Vec::with_capacity(rows.len());
        for row in rows {
            printed.push(format!("({})", self.compared_list(&mut row.content)?));
        }
        Ok(format!("VALUES {}", printed.join(", ")))
    }

    fn update(&mut self, update: &mut Update) -> R {
        let Update {
            update_token: _,
            optimizer_hints,
            table,
            on_cluster,
            assignments,
            from,
            selection,
            returning,
            output,
            or,
            order_by,
            limit,
            settings,
        } = update;
        need(returning.is_none(), "RETURNING")?;
        need_all(
            &[
                optimizer_hints.is_empty(),
                on_cluster.is_none(),
                from.is_none(),
                output.is_none(),
                or.is_none(),
                settings.is_none(),
            ],
            "an UPDATE clause of another dialect",
        )?;
        Self::few(std::slice::from_ref(table))?;
        let one_table = table.joins.is_empty();
        need(
            one_table || !self.touches(std::slice::from_ref(table)),
            "a multiple-table UPDATE or DELETE of a row scoped table",
        )?;
        let targets: Vec<String> = visible(&table.relation)
            .into_iter()
            .filter(|_| one_table)
            .collect();
        self.keep_out(std::slice::from_mut(table), selection)?;
        let mut rels = Vec::new();
        self.targets.clone_from(&targets);
        let tables = self.joined(table, &mut rels);
        self.targets.clear();
        let tables = tables?;
        let mut sets = Vec::with_capacity(assignments.len());
        for assignment in assignments {
            let column = assigned(assignment)
                .last()
                .map(|column| (*column).to_owned());
            // A post's type is a plain literal, never the requests' type.
            let plain = requests::plain_type(&assignment.value);
            let typed = requests::sets_type(assignment) && !plain;
            let (qualifier, sql) = self.assignment(assignment)?;
            let target = match (one_table, qualifier) {
                (true, _) => rels.first(),
                (false, Some(qualifier)) => rels.iter().find(|rel| rel.name == qualifier),
                (false, None) => {
                    return Err(not_allowed(
                        "an unqualified column in a multiple-table UPDATE",
                    ));
                }
            };
            self.target(target)?;
            let written = target.and_then(|rel| rel.table.as_deref());
            let posts = written.is_some_and(|name| requests::is_posts(self.policy.prefix, name));
            need(!(self.checking() && posts && typed), requests::MADE)?;
            let scoped = written.and_then(|t| self.scoped(t));
            if let (Some(scoped), Some(column)) = (scoped, column) {
                need(
                    !scope::fixed(scoped, &column),
                    "a change to a row scoped table's name, key, object or id",
                )?;
            }
            sets.push(sql);
        }
        if let (true, [rel]) = (self.checking(), rels.as_slice()) {
            self.chosen(rel, selection);
        }
        let mut sql = format!("UPDATE {tables} SET {}", sets.join(", "));
        sql += &self.tail(selection, order_by, limit)?;
        Ok(sql)
    }

    /// The table behind a relation an `UPDATE` or `DELETE` writes.
    fn target(&mut self, rel: Option<&Rel>) -> R<()> {
        let table = rel.and_then(|rel| rel.table.clone()).ok_or_else(|| {
            not_allowed("a write to a derived table, a WITH name or an unknown alias")
        })?;
        self.grant(&table, Access::Write)
    }

    /// `WHERE`, `ORDER BY` and `LIMIT` of an `UPDATE` or `DELETE`.
    fn tail(
        &mut self,
        selection: &mut Option<Expr>,
        order_by: &mut [OrderByExpr],
        limit: &mut Option<Expr>,
    ) -> R {
        let mut sql = String::new();
        if let Some(selection) = selection {
            sql += &format!(" WHERE {}", self.expr(selection)?);
        }
        if !order_by.is_empty() {
            sql += &format!(" ORDER BY {}", self.order_items(order_by)?);
        }
        if let Some(limit) = limit {
            sql += &format!(" LIMIT {}", self.expr(limit)?);
        }
        Ok(sql)
    }

    fn delete(&mut self, delete: &mut Delete) -> R {
        let Delete {
            delete_token: _,
            optimizer_hints,
            tables,
            from,
            on_cluster,
            using,
            selection,
            returning,
            output,
            order_by,
            limit,
            settings,
        } = delete;
        need(returning.is_none(), "RETURNING")?;
        need_all(
            &[
                optimizer_hints.is_empty(),
                on_cluster.is_none(),
                output.is_none(),
                settings.is_none(),
            ],
            "a DELETE clause of another dialect",
        )?;
        let (FromTable::WithFromKeyword(list) | FromTable::WithoutKeyword(list)) = from;
        let mut list = std::mem::take(list);
        Self::few(&list)?;
        Self::few(using.as_deref().unwrap_or_default())?;
        let one_table = using.is_none()
            && tables.is_empty()
            && list.len() == 1
            && list.iter().all(|table| table.joins.is_empty());
        let touched = self.touches(&list) || using.as_deref().is_some_and(|u| self.touches(u));
        need(
            one_table || !touched,
            "a multiple-table UPDATE or DELETE of a row scoped table",
        )?;
        // The rows come from `USING` where it is, else from the list.
        match using {
            Some(using) => self.keep_out(using, selection)?,
            None => self.keep_out(&mut list, selection)?,
        }
        let written: Vec<String> = list
            .iter()
            .filter_map(|table| visible(&table.relation))
            .filter(|_| one_table)
            .collect();
        self.targets.clone_from(&written);
        let mut rels = Vec::new();
        let mut joined = |walk: &mut Self, list: &mut [TableWithJoins]| -> R {
            let mut sql = Vec::with_capacity(list.len());
            for table in list {
                sql.push(walk.joined(table, &mut rels)?);
            }
            Ok(sql.join(", "))
        };
        let (sql, targets) = match using {
            Some(using) => {
                need(tables.is_empty(), "DELETE with both a table list and USING")?;
                let mut names = Vec::with_capacity(list.len());
                let mut printed = Vec::with_capacity(list.len());
                for table in list.iter_mut() {
                    let ident = Self::target_name(table)?;
                    names.push(ident.value.clone());
                    printed.push(self.name(ident)?);
                }
                let using = joined(self, using)?;
                (
                    format!("DELETE FROM {} USING {using}", printed.join(", ")),
                    names,
                )
            }
            None if !tables.is_empty() => {
                let mut names = Vec::with_capacity(tables.len());
                let mut printed = Vec::with_capacity(tables.len());
                for table in tables.iter_mut() {
                    let ident = single(table)?;
                    names.push(ident.value.clone());
                    printed.push(self.name(ident)?);
                }
                let from = joined(self, &mut list)?;
                (format!("DELETE {} FROM {from}", printed.join(", ")), names)
            }
            None => {
                need_all(
                    &[list.len() == 1, list.iter().all(|t| t.joins.is_empty())],
                    "a DELETE of several tables without naming them",
                )?;
                let from = joined(self, &mut list)?;
                (format!("DELETE FROM {from}"), Vec::new())
            }
        };
        self.targets.clear();
        *from = FromTable::WithFromKeyword(list);
        match targets.is_empty() {
            true => self.target(rels.first())?,
            false => {
                for name in &targets {
                    self.target(rels.iter().find(|rel| &rel.name == name))?;
                }
            }
        }
        if let (true, [rel]) = (self.checking() && !written.is_empty(), rels.as_slice()) {
            self.chosen(rel, selection);
        }
        Ok(sql + &self.tail(selection, order_by, limit)?)
    }

    /// A table named in `DELETE FROM ... USING`: a bare table name.
    fn target_name(table: &mut TableWithJoins) -> R<&mut Ident> {
        let TableWithJoins { relation, joins } = table;
        let TableFactor::Table {
            name,
            alias,
            args,
            with_hints,
            version,
            with_ordinality,
            partitions,
            json_path,
            sample,
            index_directives,
            inheritance,
        } = relation
        else {
            return Err(not_allowed("a DELETE target other than a table name"));
        };
        need_all(
            &[
                joins.is_empty(),
                alias.is_none(),
                args.is_none(),
                with_hints.is_empty(),
                version.is_none(),
                !*with_ordinality,
                partitions.is_empty(),
                json_path.is_none(),
                sample.is_none(),
                index_directives.is_empty(),
                inheritance.is_none(),
            ],
            "a DELETE target other than a table name",
        )?;
        single(name)
    }

    fn truncate(&mut self, truncate: &mut Truncate) -> R {
        let Truncate {
            table_names,
            partitions,
            table,
            if_exists,
            identity,
            cascade,
            on_cluster,
        } = truncate;
        need_all(
            &[
                partitions.is_none(),
                !*if_exists,
                identity.is_none(),
                cascade.is_none(),
                on_cluster.is_none(),
            ],
            "a TRUNCATE option",
        )?;
        *table = true;
        let [
            TruncateTableTarget {
                name,
                only: false,
                has_asterisk: false,
            },
        ] = table_names.as_mut_slice()
        else {
            return Err(not_allowed("TRUNCATE of other than one table"));
        };
        let ident = single(name)?;
        self.grant(&ident.value, Access::Truncate)?;
        Ok(format!("TRUNCATE TABLE {}", self.name(ident)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    use crate::{Prepared, Scopes, lex};

    fn statement(
        policy: Policy<'_>,
        tree: &mut Statement,
        values: Option<&mut Vec<String>>,
    ) -> R<(Kind, String)> {
        walked(policy, tree, values, false).map(|walked| (walked.kind, walked.sql))
    }

    static NONE: BTreeSet<String> = BTreeSet::new();

    #[test]
    fn numbers() {
        for (text, canonical_form) in [
            ("0", "0"),
            ("00", "0"),
            ("007", "7"),
            ("1.", "1"),
            (".5", "0.5"),
            ("0.50", "0.50"),
            ("1e3", "1e3"),
            ("1E+03", "1e3"),
            ("012.5e1", "12.5e1"),
            ("12.5e-1", "12.5e-1"),
            (".5e-3", "0.5e-3"),
            ("1.e0", "1e0"),
            ("1e64", "1e64"),
        ] {
            assert_eq!(canonical(text), Ok(canonical_form.to_owned()), "{text}");
        }
        for text in [
            "", ".", "1x", "1e", "1e1.5", "1e65", "1e-65", "-1", "1..2", "e3",
        ] {
            assert!(canonical(text).is_err(), "{text}");
        }
    }

    /// Checks what another dialect parses: nodes MySQL's parse never makes.
    fn other(dialect: &dyn sqlparser::dialect::Dialect, sql: &str) -> R<(Kind, String)> {
        let mut parsed = sqlparser::parser::Parser::parse_sql(dialect, sql).unwrap();
        checked(&mut parsed[0])
    }

    fn checked(tree: &mut Statement) -> R<(Kind, String)> {
        let own = BTreeSet::from(["t".to_owned(), "u".to_owned()]);
        let policy = Policy {
            prefix: "",
            own: &own,
            read: &NONE,
            write: &NONE,
            personal: false,
            scopes: &Scopes::default(),
        };
        statement(policy, tree, Some(&mut Vec::new()))
    }

    #[test]
    fn other_dialects_nodes_are_refused() {
        use sqlparser::dialect::{
            BigQueryDialect, ClickHouseDialect, DuckDbDialect, GenericDialect, MsSqlDialect,
            MySqlDialect, PostgreSqlDialect, SQLiteDialect, SnowflakeDialect,
        };
        let cases: &[(&dyn sqlparser::dialect::Dialect, &str)] = &[
            (
                &GenericDialect {},
                "SELECT a FROM t FETCH FIRST 1 ROWS ONLY",
            ),
            (
                &PostgreSqlDialect {},
                "WITH c AS MATERIALIZED (SELECT 1) SELECT 1",
            ),
            (&PostgreSqlDialect {}, "SELECT DISTINCT ON (a) a FROM t"),
            (&GenericDialect {}, "SELECT ALL a FROM t"),
            (&SnowflakeDialect {}, "SELECT * EXCLUDE (a) FROM t"),
            (&SnowflakeDialect {}, "SELECT t.* EXCLUDE (a) FROM t"),
            (&MsSqlDialect {}, "SELECT a FROM t WITH (NOLOCK)"),
            (&BigQueryDialect {}, "SELECT a FROM UNNEST([1])"),
            (&ClickHouseDialect {}, "SELECT a FROM t GLOBAL JOIN u ON 1"),
            (&SQLiteDialect {}, "SELECT a FROM t INDEXED BY i"),
            (&DuckDbDialect {}, "SELECT a FROM t ORDER BY ALL"),
            (&PostgreSqlDialect {}, "SELECT a FROM t ORDER BY a USING <"),
            (&BigQueryDialect {}, "SELECT 1 IN UNNEST([1])"),
            (&ClickHouseDialect {}, "SELECT 1 GLOBAL IN (1)"),
            (&GenericDialect {}, "SELECT a -> 'b' FROM t"),
            (&ClickHouseDialect {}, "SELECT quantile(0.5)(a) FROM t"),
            (&PostgreSqlDialect {}, "INSERT INTO t DEFAULT VALUES"),
            (
                &PostgreSqlDialect {},
                "INSERT INTO t VALUES (1) ON CONFLICT DO NOTHING",
            ),
            (
                &ClickHouseDialect {},
                "INSERT INTO FUNCTION remote('a', 'b') VALUES (1)",
            ),
            (&PostgreSqlDialect {}, "INSERT INTO t AS x VALUES (1)"),
            (&PostgreSqlDialect {}, "UPDATE t SET a = 1 FROM u"),
            (
                &ClickHouseDialect {},
                "DELETE FROM t ON CLUSTER c WHERE a = 1",
            ),
            (&PostgreSqlDialect {}, "TRUNCATE TABLE t CASCADE"),
            (&GenericDialect {}, "VALUES (1)"),
            (
                &PostgreSqlDialect {},
                "SELECT a FROM t LIMIT 1 OFFSET 1 ROWS FETCH NEXT 1 ROWS ONLY",
            ),
            (
                &PostgreSqlDialect {},
                "SELECT CAST(a AS DECIMAL(5,-1)) FROM t",
            ),
            (&GenericDialect {}, "SELECT a AS (b, c) FROM t"),
            (&SnowflakeDialect {}, "SELECT CURRENT_TIMESTAMP(SELECT 1)"),
            (&ClickHouseDialect {}, "SELECT a FROM t LIMIT 1 BY a"),
            (&SnowflakeDialect {}, "SELECT COUNT(SELECT 1)"),
            (&MySqlDialect {}, "SELECT MATCH (a) AGAINST (X'41') FROM t"),
            (&GenericDialect {}, "INSERT INTO t VALUES (1) LIMIT 1"),
            (&GenericDialect {}, "SELECT INTERVAL '1' DAY TO HOUR"),
            (
                &ClickHouseDialect {},
                "SELECT a FROM t ORDER BY a WITH FILL INTERPOLATE (a AS a + 1)",
            ),
        ];
        for (dialect, sql) in cases {
            let refusal = other(*dialect, sql).map_err(|refusal| std::mem::discriminant(&refusal));
            let not_allowed = std::mem::discriminant(&Refused::NotAllowed(String::new()));
            assert_eq!(refusal, Err(not_allowed), "{sql}");
        }
        assert_eq!(
            other(&GenericDialect {}, "DELETE t WHERE a = 1"),
            Ok((Kind::Delete, "DELETE FROM `t` WHERE (`a` = 1)".into()))
        );
        assert_eq!(binary(&BinaryOperator::StringConcat), None);
    }

    #[test]
    fn a_placeholder_in_checked_text_is_refused() {
        let policy = Policy {
            prefix: "wp_",
            own: &NONE,
            read: &NONE,
            write: &NONE,
            personal: false,
            scopes: &Scopes::default(),
        };
        let mut tree = lex::parse(&Prepared::raw("SELECT ?").unwrap(), true).unwrap();
        assert_eq!(
            statement(policy, &mut tree, Some(&mut Vec::new())),
            Err(Refused::NotAllowed("?".into()))
        );
        let mut tree = lex::parse(&Prepared::raw("SELECT 'x'").unwrap(), false).unwrap();
        assert_eq!(
            statement(policy, &mut tree, None),
            Err(Refused::NotAllowed("'x'".into()))
        );
    }

    #[test]
    fn a_moment_is_a_date_that_can_be() {
        for (text, kind) in [
            ("2020-02-29", Some("DATE")),
            ("2000-02-29", Some("DATE")),
            ("1900-02-29", None),
            ("2021-02-29", None),
            ("2021-02-28", Some("DATE")),
            ("2020-04-31", None),
            ("2020-04-30", Some("DATE")),
            ("2020-12-31", Some("DATE")),
            ("2020-12-32", None),
            ("2020-13-01", None),
            ("2020-00-01", None),
            ("2020-01-00", None),
            ("2020-1-01", None),
            ("2020-01-01 23:59:59", Some("DATETIME")),
            ("2020-01-01 24:00:00", None),
            ("2020-01-01 00:60:00", None),
            ("2020-01-01 00:00:60", None),
            ("2020-01-01 00:00:00.5", None),
            ("2020-01-01T00:00:00", None),
            ("", None),
        ] {
            assert_eq!(moment(text), kind, "{text}");
        }
    }

    #[test]
    fn a_format_reads_as_the_parts_it_names() {
        for (format, kind) in [
            ("%Y-%m-%d", "DATE"),
            ("%d", "DATE"),
            ("H%%i", "DATE"),
            ("%", "DATE"),
            ("%H:%i", "TIME"),
            ("%d %H", "TIME"),
            ("%Y %H", "DATETIME"),
            ("%T.%f", "TIME(6)"),
            ("%Y %f", "DATETIME(6)"),
        ] {
            assert_eq!(read_as(format), kind, "{format}");
        }
    }
}
