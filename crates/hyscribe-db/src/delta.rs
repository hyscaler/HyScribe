// SPDX-License-Identifier: AGPL-3.0-or-later

//! `dbDelta()` as WordPress 7.1.3 runs it, for an extension's own tables
//! (ADR 0025). Its `CREATE TABLE` statements are read here, not by a SQL
//! parser: one definition a line, as `dbDelta()` reads them, in the forms
//! plugins write; anything else refuses the whole call. Each table is
//! compared with what `DESCRIBE` and `SHOW INDEX` give, as PHP compares
//! it, and the DDL PHP would run is written from what was read: keywords,
//! backticked names, numbers and literals without a quote, backslash or
//! byte above 127. That DDL is the reviewed exception to fixed statements.

use sqlx::Row as _;

use crate::{DbError, Writer, db_error};

/// The most text one call reads.
pub const MAX_BYTES: usize = 256 << 10;

/// The longest own table name, so `{prefix}{name}` fits 64 with a prefix of 16.
pub const MAX_NAME: usize = 48;

/// The first words of the lines `dbDelta()` takes for an index.
const INDEX_WORDS: [&str; 6] = ["primary", "index", "fulltext", "unique", "key", "spatial"];

/// `dbDelta()`'s lists: a text or blob column is never made smaller.
const TEXTS: [&str; 4] = ["tinytext", "text", "mediumtext", "longtext"];
const BLOBS: [&str; 4] = ["tinyblob", "blob", "mediumblob", "longblob"];
const INTS: [&str; 6] = [
    "tinyint",
    "smallint",
    "mediumint",
    "int",
    "integer",
    "bigint",
];

/// What `trim()` takes off a line, with `,`.
const TRIMMED: [char; 7] = [' ', '\t', '\n', '\r', '\0', '\x0B', ','];

/// Whether `name` may be an own table's name: lower case ASCII letters,
/// digits and `_`, at most [`MAX_NAME`].
pub fn own_name(name: &str) -> bool {
    (1..=MAX_NAME).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// A piece of a definition as it is printed.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Out {
    Keyword(&'static str),
    /// A type, a charset or a collation, lower case.
    Bare(String),
    /// A name, printed in backticks.
    Name(String),
    Number(String),
    /// A literal, printed in single quotes.
    Text(String),
    Open,
    Close,
    Comma,
}

fn print(out: &[Out]) -> String {
    let mut text = String::new();
    for piece in out {
        let glued =
            matches!(piece, Out::Open | Out::Close | Out::Comma) || text.ends_with(['(', ',']);
        if !glued && !text.is_empty() {
            text.push(' ');
        }
        match piece {
            Out::Keyword(word) => text.push_str(word),
            Out::Bare(word) | Out::Number(word) => text.push_str(word),
            Out::Name(name) => text.push_str(&format!("`{name}`")),
            Out::Text(value) => text.push_str(&format!("'{value}'")),
            Out::Open => text.push('('),
            Out::Close => text.push(')'),
            Out::Comma => text.push(','),
        }
    }
    text
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Lexeme {
    Word(String),
    Quoted(String),
    Number(String),
    Text(String),
    Punct(char),
}

/// A lexeme, and whether white space came before it.
type Lexed = (Lexeme, bool);

fn name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// The lexemes of a line: words, backticked names, numbers, literals of
/// printable ASCII without `\`, and `(`, `)`, `,` and `=`.
fn lex(line: &str) -> Result<Vec<Lexed>, String> {
    let mut found = Vec::new();
    let mut rest = line;
    let mut spaced = false;
    while let Some(c) = rest.chars().next() {
        let (lexeme, after) = match c {
            ' ' | '\t' | '\r' | '\n' => {
                spaced = true;
                rest = rest.get(1..).unwrap_or_default();
                continue;
            }
            '(' | ')' | ',' | '=' => (Lexeme::Punct(c), rest.get(1..).unwrap_or_default()),
            '`' => {
                let inner = rest.get(1..).unwrap_or_default();
                let (name, after) = inner.split_once('`').ok_or("a ` is not closed")?;
                (Lexeme::Quoted(name.into()), after)
            }
            '\'' => {
                let inner = rest.get(1..).unwrap_or_default();
                let (value, after) = inner.split_once('\'').ok_or("a ' is not closed")?;
                if !value
                    .bytes()
                    .all(|b| (b' '..=b'~').contains(&b) && b != b'\\')
                {
                    return Err("a literal holds only printable ASCII without \\".into());
                }
                (Lexeme::Text(value.into()), after)
            }
            '-' | '0'..='9' => {
                let end = rest
                    .char_indices()
                    .skip(1)
                    .find(|(_, c)| !(c.is_ascii_digit() || *c == '.'))
                    .map_or(rest.len(), |(at, _)| at);
                let (number, after) = rest.split_at_checked(end).unwrap_or((rest, ""));
                let unsigned = number.strip_prefix('-').unwrap_or(number);
                let mut parts = unsigned.split('.');
                let whole = parts.next().unwrap_or_default();
                let digits =
                    |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
                if !digits(whole) || !parts.clone().all(digits) || parts.count() > 1 {
                    return Err(format!("{number} is not a number"));
                }
                (Lexeme::Number(number.into()), after)
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                let end = rest
                    .bytes()
                    .position(|b| !name_byte(b))
                    .unwrap_or(rest.len());
                let (word, after) = rest.split_at_checked(end).unwrap_or((rest, ""));
                (Lexeme::Word(word.into()), after)
            }
            c => return Err(format!("{c:?} is not read in a CREATE TABLE statement")),
        };
        if let Lexeme::Word(name) | Lexeme::Quoted(name) = &lexeme
            && !(name.len() <= 64 && !name.is_empty() && name.bytes().all(name_byte))
        {
            return Err(format!("{name:?} is not a name dbDelta takes"));
        }
        found.push((lexeme, spaced));
        spaced = false;
        rest = after;
    }
    Ok(found)
}

/// The lexemes of a line, read from the front.
struct Cursor<'a>(&'a [Lexed]);

impl Cursor<'_> {
    fn peek(&self) -> Option<&Lexed> {
        self.0.first()
    }

    fn advance(&mut self) {
        self.0 = self.0.get(1..).unwrap_or_default();
    }

    /// Takes the keyword `word`, in any case.
    fn keyword(&mut self, word: &str) -> bool {
        let found =
            matches!(self.peek(), Some((Lexeme::Word(w), _)) if w.eq_ignore_ascii_case(word));
        if found {
            self.advance();
        }
        found
    }

    fn expect(&mut self, word: &'static str) -> Result<(), String> {
        match self.keyword(word) {
            true => Ok(()),
            false => Err(format!("{word} is missing")),
        }
    }

    fn punct(&mut self, punct: char) -> bool {
        let found = self.peek().map(|(lexeme, _)| lexeme) == Some(&Lexeme::Punct(punct));
        if found {
            self.advance();
        }
        found
    }

    /// A name, bare or in backticks, and whether white space came before it.
    fn name(&mut self) -> Option<(String, bool)> {
        let name = match self.peek() {
            Some((Lexeme::Word(name) | Lexeme::Quoted(name), spaced)) => (name.clone(), *spaced),
            _ => return None,
        };
        self.advance();
        Some(name)
    }

    /// A bare word, lower case: a type, a charset or a collation.
    fn bare(&mut self) -> Result<String, String> {
        match self.peek() {
            Some((Lexeme::Word(word), _)) => {
                let word = word.to_ascii_lowercase();
                self.advance();
                Ok(word)
            }
            _ => Err("a type, charset or collation is missing".into()),
        }
    }

    /// Digits, as a length or a precision is written.
    fn digits(&mut self) -> Result<String, String> {
        match self.peek() {
            Some((Lexeme::Number(n), _)) if n.bytes().all(|b| b.is_ascii_digit()) => {
                let n = n.clone();
                self.advance();
                Ok(n)
            }
            _ => Err("a length is missing".into()),
        }
    }

    fn done(&self) -> bool {
        self.0.is_empty()
    }
}

/// `(n)` or `(p,s)` after a type, `most` numbers at most, if given.
fn lengths(c: &mut Cursor<'_>, out: &mut Vec<Out>, most: usize) -> Result<bool, String> {
    if !c.punct('(') {
        return Ok(false);
    }
    out.push(Out::Open);
    for n in 0..most {
        if n > 0 && !c.punct(',') {
            break;
        }
        if n > 0 {
            out.push(Out::Comma);
        }
        out.push(Out::Number(c.digits()?));
    }
    match c.punct(')') {
        true => out.push(Out::Close),
        false => return Err("a length is not closed".into()),
    }
    Ok(true)
}

/// A column's type, and whether it takes `UNSIGNED`.
fn column_type(c: &mut Cursor<'_>, out: &mut Vec<Out>) -> Result<bool, String> {
    let kind = c.bare()?;
    let numeric = INTS.contains(&kind.as_str())
        || matches!(kind.as_str(), "decimal" | "numeric" | "float" | "double");
    out.push(Out::Bare(kind.clone()));
    match kind.as_str() {
        _ if INTS.contains(&kind.as_str()) || kind == "char" => {
            lengths(c, out, 1)?;
        }
        "varchar" => {
            if !lengths(c, out, 1)? {
                return Err("varchar takes a length".into());
            }
        }
        "decimal" | "numeric" | "float" | "double" => {
            lengths(c, out, 2)?;
        }
        "enum" | "set" => {
            if !c.punct('(') {
                return Err(format!("{kind} takes its values"));
            }
            out.push(Out::Open);
            loop {
                match c.peek() {
                    Some((Lexeme::Text(value), _)) => out.push(Out::Text(value.clone())),
                    _ => return Err(format!("{kind} takes literals")),
                }
                c.advance();
                if c.punct(')') {
                    break;
                }
                if !c.punct(',') {
                    return Err(format!("{kind}'s values are not closed"));
                }
                out.push(Out::Comma);
            }
            out.push(Out::Close);
        }
        _ if TEXTS.contains(&kind.as_str()) || BLOBS.contains(&kind.as_str()) => {}
        "date" | "time" | "datetime" | "timestamp" | "year" | "json" => {}
        _ => return Err(format!("{kind} is not a column type dbDelta takes here")),
    }
    Ok(numeric)
}

/// `CURRENT_TIMESTAMP`, with or without `()`.
fn current_timestamp(c: &mut Cursor<'_>, out: &mut Vec<Out>) -> Result<(), String> {
    c.expect("CURRENT_TIMESTAMP")?;
    out.push(Out::Keyword("CURRENT_TIMESTAMP"));
    if c.punct('(') {
        if !c.punct(')') {
            return Err("CURRENT_TIMESTAMP takes no precision here".into());
        }
        out.extend([Out::Open, Out::Close]);
    }
    Ok(())
}

/// A column's definition: its name, type and attributes.
fn column(c: &mut Cursor<'_>) -> Result<(String, Vec<Out>), String> {
    let (name, _) = c.name().ok_or("a column has a name")?;
    let mut out = vec![Out::Name(name.clone())];
    if column_type(c, &mut out)? && c.keyword("UNSIGNED") {
        out.push(Out::Keyword("UNSIGNED"));
    }
    while !c.done() {
        if c.keyword("NOT") {
            c.expect("NULL")?;
            out.extend([Out::Keyword("NOT"), Out::Keyword("NULL")]);
        } else if c.keyword("NULL") {
            out.push(Out::Keyword("NULL"));
        } else if c.keyword("DEFAULT") {
            out.push(Out::Keyword("DEFAULT"));
            match c.peek() {
                Some((Lexeme::Text(value), _)) => out.push(Out::Text(value.clone())),
                Some((Lexeme::Number(value), _)) => out.push(Out::Number(value.clone())),
                Some((Lexeme::Word(word), _)) if word.eq_ignore_ascii_case("NULL") => {
                    out.push(Out::Keyword("NULL"));
                }
                _ => {
                    current_timestamp(c, &mut out)?;
                    continue;
                }
            }
            c.advance();
        } else if c.keyword("ON") {
            c.expect("UPDATE")?;
            out.extend([Out::Keyword("ON"), Out::Keyword("UPDATE")]);
            current_timestamp(c, &mut out)?;
        } else if c.keyword("AUTO_INCREMENT") {
            out.push(Out::Keyword("AUTO_INCREMENT"));
        } else if c.keyword("PRIMARY") {
            c.expect("KEY")?;
            out.extend([Out::Keyword("PRIMARY"), Out::Keyword("KEY")]);
        } else if c.keyword("UNIQUE") {
            out.push(Out::Keyword("UNIQUE"));
            if c.keyword("KEY") {
                out.push(Out::Keyword("KEY"));
            }
        } else if c.keyword("CHARACTER") {
            c.expect("SET")?;
            out.extend([Out::Keyword("CHARACTER SET"), Out::Bare(c.bare()?)]);
        } else if c.keyword("CHARSET") {
            out.extend([Out::Keyword("CHARACTER SET"), Out::Bare(c.bare()?)]);
        } else if c.keyword("COLLATE") {
            out.extend([Out::Keyword("COLLATE"), Out::Bare(c.bare()?)]);
        } else {
            return Err(format!("{name}: an attribute dbDelta does not take here"));
        }
    }
    Ok((name, out))
}

/// An index of a `CREATE TABLE`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Index {
    /// `PRIMARY KEY`, `KEY`, `UNIQUE KEY` or `FULLTEXT KEY`.
    kind: &'static str,
    /// Its name as written; none for the primary key.
    name: Option<String>,
    /// Each column, and the characters of it indexed.
    columns: Vec<(String, Option<String>)>,
}

impl Index {
    fn read(c: &mut Cursor<'_>) -> Result<Index, String> {
        let kind = if c.keyword("PRIMARY") {
            c.expect("KEY")?;
            "PRIMARY KEY"
        } else if c.keyword("KEY") || c.keyword("INDEX") {
            "KEY"
        } else if c.keyword("UNIQUE") {
            if !(c.keyword("KEY") || c.keyword("INDEX")) {
                return Err("UNIQUE is followed by KEY or INDEX".into());
            }
            "UNIQUE KEY"
        } else if c.keyword("FULLTEXT") {
            if !(c.keyword("KEY") || c.keyword("INDEX")) {
                return Err("FULLTEXT is followed by KEY or INDEX".into());
            }
            "FULLTEXT KEY"
        } else {
            return Err("an index dbDelta does not take".into());
        };
        let name = match kind {
            "PRIMARY KEY" => None,
            _ => match c.name() {
                Some((name, true)) => Some(name),
                _ => return Err(format!("a {kind} has a name after a space")),
            },
        };
        // dbDelta()'s pattern needs white space before the columns.
        let spaced = matches!(c.peek(), Some((Lexeme::Punct('('), true)));
        if !(spaced && c.punct('(')) {
            return Err(format!("a {kind}'s columns follow a space"));
        }
        let mut columns = Vec::new();
        loop {
            let (column, _) = c.name().ok_or("an index names its columns")?;
            let part = match c.punct('(') {
                true => {
                    let part = c.digits()?;
                    if !c.punct(')') {
                        return Err("a prefix length is not closed".into());
                    }
                    Some(part)
                }
                false => None,
            };
            columns.push((column, part));
            if c.punct(')') {
                break;
            }
            if !c.punct(',') {
                return Err("an index's columns are not closed".into());
            }
        }
        match c.done() {
            true => Ok(Index {
                kind,
                name,
                columns,
            }),
            false => Err("an index line ends with its columns".into()),
        }
    }

    /// As `CREATE TABLE` takes it, its name as written.
    fn create(&self) -> String {
        let name = self.name.iter().map(|name| format!(" `{name}`"));
        let columns = self.columns(true);
        format!("{}{} ({columns})", self.kind, name.collect::<String>())
    }

    /// As `dbDelta()` writes it to compare and to add: the name in lower
    /// case, the prefix lengths kept or not.
    fn normalized(&self, parts: bool) -> String {
        let name = self.name.as_deref().map_or(String::new(), |name| {
            format!("`{}`", name.to_ascii_lowercase())
        });
        format!("{} {name} ({})", self.kind, self.columns(parts))
    }

    fn columns(&self, parts: bool) -> String {
        let each = self.columns.iter().map(|(column, part)| match part {
            Some(part) if parts => format!("`{column}`({part})"),
            _ => format!("`{column}`"),
        });
        each.collect::<Vec<_>>().join(",")
    }
}

/// A line between the parentheses of a `CREATE TABLE`.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Line {
    /// An empty line, which `dbDelta()` takes for an index it cannot add.
    Blank,
    /// A column: its name as written, the line as written, and its definition.
    Column(String, String, Vec<Out>),
    Index(Index),
}

/// One `CREATE TABLE` statement as `dbDelta()` reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Create {
    /// The name `dbDelta()` keeps it under: its table, or `IF` for
    /// `IF NOT EXISTS`, whose table it never looks at.
    key: String,
    /// The word after `CREATE TABLE`, as its answer names the table.
    token: String,
    /// The table, `{prefix}{own name}`.
    table: String,
    exists_check: bool,
    lines: Vec<Line>,
    options: Vec<Out>,
}

impl Create {
    /// The table the statement makes.
    pub fn table(&self) -> &str {
        &self.table
    }

    /// The statement as it runs for a table that is not there.
    pub fn sql(&self) -> String {
        let definitions: Vec<String> = self
            .lines
            .iter()
            .filter_map(|line| match line {
                Line::Blank => None,
                Line::Column(_, _, out) => Some(print(out)),
                Line::Index(index) => Some(index.create()),
            })
            .collect();
        let check = if self.exists_check {
            "IF NOT EXISTS "
        } else {
            ""
        };
        format!(
            "CREATE TABLE {check}`{}` (\n{}\n) {}",
            self.table,
            definitions.join(",\n"),
            print(&self.options)
        )
    }
}

/// `trim()` with `dbDelta()`'s characters.
fn trimmed(text: &str) -> &str {
    text.trim_matches(&TRIMMED[..])
}

/// The table options: `ENGINE=InnoDB` (added when not given, so the table
/// rolls back as ADR 0012 needs), the charset and the collation.
fn options(footer: &str) -> Result<Vec<Out>, String> {
    let lexed = lex(footer)?;
    let mut c = Cursor(&lexed);
    let mut out = vec![Out::Keyword("ENGINE=InnoDB")];
    while !c.done() {
        if c.keyword("ENGINE") {
            c.punct('=');
            if !matches!(c.bare().as_deref(), Ok("innodb")) {
                return Err("a table's engine is InnoDB".into());
            }
            continue;
        }
        let default = c.keyword("DEFAULT");
        let named = if c.keyword("CHARACTER") {
            c.expect("SET")?;
            "CHARACTER SET"
        } else if c.keyword("CHARSET") {
            "CHARACTER SET"
        } else if c.keyword("COLLATE") {
            "COLLATE"
        } else {
            return Err("a table option dbDelta does not take here".into());
        };
        c.punct('=');
        if default {
            out.push(Out::Keyword("DEFAULT"));
        }
        out.extend([Out::Keyword(named), Out::Bare(c.bare()?)]);
    }
    Ok(out)
}

/// A table's name in the statement: bare or in backticks.
fn table_token(token: &str) -> Option<&str> {
    let name = match token.strip_prefix('`') {
        Some(quoted) => quoted.strip_suffix('`')?,
        None => token,
    };
    (!name.is_empty() && name.bytes().all(name_byte)).then_some(name)
}

/// Reads one statement, whose table must be `{prefix}{name}` for a name of `own`.
fn statement(piece: &str, prefix: &str, own: &[String]) -> Result<Create, String> {
    let text = piece.trim_start_matches([' ', '\t', '\r', '\n']);
    let rest = text
        .strip_prefix("CREATE TABLE ")
        .ok_or("dbDelta takes CREATE TABLE statements only")?;
    let (token, mut rest) = rest
        .split_once(' ')
        .ok_or("a CREATE TABLE names its table")?;
    let exists_check = token == "IF";
    let named = match exists_check {
        true => {
            let after = rest.strip_prefix("NOT EXISTS ").ok_or("IF NOT EXISTS")?;
            let (named, after) = after
                .split_once(' ')
                .ok_or("a CREATE TABLE names its table")?;
            rest = after;
            named
        }
        false => token,
    };
    let table = table_token(named).ok_or("a table's name is letters, digits and _")?;
    let owned = table
        .strip_prefix(prefix)
        .is_some_and(|name| own.iter().any(|own| own == name));
    if !owned {
        return Err(format!(
            "{table} is not a table of the manifest's [database] own"
        ));
    }
    if !rest
        .trim_start_matches([' ', '\t', '\r', '\n'])
        .starts_with('(')
    {
        return Err("the table's definitions follow its name".into());
    }
    let open = piece.find('(').unwrap_or_default();
    let close = piece.rfind(')').unwrap_or_default();
    let body = piece
        .get(open + 1..close)
        .ok_or("the definitions are not closed")?;
    let footer = piece.get(close + 1..).unwrap_or_default();
    let mut lines = Vec::new();
    for line in trimmed(body).split('\n') {
        let line = trimmed(line);
        if line.is_empty() {
            lines.push(Line::Blank);
            continue;
        }
        let first = line.split(' ').next().unwrap_or_default();
        let first = first.trim_matches('`').to_ascii_lowercase();
        let lexed = lex(line)?;
        let mut c = Cursor(&lexed);
        if INDEX_WORDS.contains(&first.as_str()) {
            lines.push(Line::Index(Index::read(&mut c)?));
            continue;
        }
        let (name, out) = column(&mut c)?;
        if name.to_ascii_lowercase() != first {
            return Err(format!("{name} is followed by a space"));
        }
        lines.push(Line::Column(name, line.into(), out));
    }
    Ok(Create {
        key: token.trim_matches('`').into(),
        token: token.into(),
        table: table.into(),
        exists_check,
        lines,
        options: options(footer)?,
    })
}

/// Reads `queries` as `dbDelta()` splits them, at each `;`: each must be a
/// `CREATE TABLE` of a table `{prefix}{name}` for a name of `own`, or white
/// space. A statement for a table named before replaces it where it stood.
pub fn read(queries: &str, prefix: &str, own: &[String]) -> Result<Vec<Create>, String> {
    if queries.len() > MAX_BYTES {
        return Err(format!("dbDelta reads at most {MAX_BYTES} bytes"));
    }
    let mut creates: Vec<Create> = Vec::new();
    for piece in queries.split(';') {
        if piece.trim().is_empty() {
            continue;
        }
        let create = statement(piece, prefix, own)?;
        match creates.iter_mut().find(|known| known.key == create.key) {
            Some(known) => *known = create,
            None => creates.push(create),
        }
    }
    Ok(creates)
}

/// A column as `DESCRIBE` gives it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Field {
    pub(crate) name: String,
    pub(crate) kind: String,
    pub(crate) default: Option<String>,
}

/// A row of `SHOW INDEX`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct IndexRow {
    pub(crate) key: String,
    pub(crate) column: String,
    pub(crate) non_unique: String,
    pub(crate) index_type: String,
}

/// A table as the server has it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Described {
    pub(crate) fields: Vec<Field>,
    pub(crate) indexes: Vec<IndexRow>,
}

/// `dbDelta()`'s answer, kept by key as PHP's array is: a key set again
/// keeps its place.
#[derive(Default)]
struct Answer(Vec<(Option<String>, String)>);

impl Answer {
    fn set(&mut self, key: String, line: String) {
        match self.0.iter_mut().find(|(k, _)| k.as_deref() == Some(&key)) {
            Some(found) => found.1 = line,
            None => self.0.push((Some(key), line)),
        }
    }
}

/// `preg_replace( '/(.+)\(\d*\)(.*)/', '$1$2', $type )`: the type without
/// its last display width.
fn without_width(kind: &str) -> String {
    let bytes = kind.as_bytes();
    let found = (1..bytes.len()).rev().find_map(|at| {
        let after = bytes.get(at + 1..).unwrap_or_default();
        let digits = after.iter().take_while(|b| b.is_ascii_digit()).count();
        (bytes.get(at) == Some(&b'(') && after.get(digits) == Some(&b')'))
            .then_some((at, at + digits + 2))
    });
    match found {
        Some((open, end)) => {
            let head = kind.get(..open).unwrap_or_default();
            format!("{head}{}", kind.get(end..).unwrap_or_default())
        }
        None => kind.into(),
    }
}

/// `strtok( $type, ' ' )`.
fn base(kind: &str) -> String {
    kind.split(' ')
        .find(|part| !part.is_empty())
        .unwrap_or_default()
        .into()
}

/// The type `dbDelta()` reads after a column's name: the word after the
/// first space, and ` unsigned` after it, as written.
fn written_type(line: &str) -> String {
    let after = line.split_once(' ').map_or("", |(_, after)| after);
    let word = after.split(' ').next().unwrap_or_default();
    let rest = after.get(word.len()..).unwrap_or_default();
    let unsigned = rest
        .get(..9)
        .filter(|next| next.eq_ignore_ascii_case(" unsigned"))
        .unwrap_or_default();
    format!("{word}{unsigned}")
}

/// `preg_match( "| DEFAULT '(.*?)'|i", $line )`'s value: the line was read,
/// so it holds no quote or backslash.
fn written_default(line: &str) -> Option<&str> {
    let lower = line.to_ascii_lowercase();
    let at = lower.find(" default '")?;
    let after = line.get(at + 10..).unwrap_or_default();
    after.split_once('\'').map(|(value, _)| value)
}

/// The display width a server stores for an integer type written without
/// one: MariaDB always, MySQL before 8.0.17 (WordPress 7.2). `bigint` is the
/// last of its base types.
fn default_width(base: &str, unsigned: bool) -> u8 {
    let (signed, unsigned_width) = match base {
        "tinyint" => (4, 3),
        "smallint" => (6, 5),
        "mediumint" => (9, 8),
        "int" => (11, 10),
        _ => (20, 20),
    };
    if unsigned { unsigned_width } else { signed }
}

/// `preg_replace( '/^integer\b/', 'int', $type )`: `INTEGER` is the server's
/// alias of `INT`, which it reports.
fn unalias(kind: &str) -> String {
    match kind.strip_prefix("integer") {
        Some(rest) if !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_') => {
            format!("int{rest}")
        }
        _ => kind.into(),
    }
}

/// Whether `dbDelta()` changes a column of type `table` to `query`: not to
/// a smaller text or blob type, nor for a display width alone on MySQL
/// 8.0.17 or later (`widthless`), nor on another server when `query` has no
/// width and `table` has the one the server stores for it (WordPress 7.2).
fn changes(table: &str, query: &str, widthless: bool) -> bool {
    let query = unalias(query);
    let query = query.as_str();
    if table == query {
        return false;
    }
    let lowered = table.to_ascii_lowercase();
    for list in [&TEXTS, &BLOBS] {
        let at = |kind: &str| list.iter().position(|k| *k == kind);
        if let (Some(q), Some(t)) = (at(query), at(&lowered))
            && q < t
        {
            return false;
        }
    }
    // Equal without their widths, both types are of the same base.
    let (q, t) = (without_width(query), without_width(&lowered));
    if q != t || !INTS.contains(&base(&q).as_str()) {
        return true;
    }
    if widthless {
        return false;
    }
    let kind = base(&q);
    let width = default_width(&kind, query.contains("unsigned"));
    let rest = query.get(kind.len()..).unwrap_or_default();
    query.contains('(') || lowered != format!("{kind}({width}){rest}")
}

/// The DDL `dbDelta()` runs for `creates` over the tables as `described`
/// (none for a table that is not there), and its answer.
pub(crate) fn plan(
    creates: &[Create],
    described: &[Option<Described>],
    widthless: bool,
) -> (Vec<String>, Vec<String>) {
    let mut answer = Answer::default();
    for create in creates {
        answer.set(
            create.key.clone(),
            format!("Created table {}", create.token),
        );
    }
    let mut made = Vec::new();
    let mut altered = Vec::new();
    for (create, described) in creates.iter().zip(described) {
        match described {
            None => made.push(create.sql()),
            Some(described) => {
                alter(create, described, widthless, (&mut altered, &mut answer));
                answer
                    .0
                    .retain(|(key, _)| key.as_ref() != Some(&create.key));
            }
        }
    }
    made.extend(altered);
    (made, answer.0.into_iter().map(|(_, line)| line).collect())
}

/// `dbDelta()`'s comparison of an existing table with its statement.
fn alter(
    create: &Create,
    described: &Described,
    widthless: bool,
    (altered, answer): (&mut Vec<String>, &mut Answer),
) {
    let (table, key) = (&create.table, &create.key);
    let mut columns: Vec<(String, &String, &Vec<Out>)> = Vec::new();
    let mut indexes: Vec<Option<&Line>> = Vec::new();
    for line in &create.lines {
        match line {
            Line::Column(name, written, out) => {
                let lower = name.to_ascii_lowercase();
                match columns.iter_mut().find(|(known, _, _)| *known == lower) {
                    Some(known) => *known = (lower, written, out),
                    None => columns.push((lower, written, out)),
                }
            }
            line => indexes.push(Some(line)),
        }
    }
    for field in &described.fields {
        let lower = field.name.to_ascii_lowercase();
        let Some(at) = columns.iter().position(|(known, _, _)| *known == lower) else {
            continue;
        };
        let (_, written, out) = columns.remove(at);
        let kind = written_type(written);
        if changes(&field.kind, &kind.to_ascii_lowercase(), widthless) {
            altered.push(format!(
                "ALTER TABLE `{table}` CHANGE COLUMN `{}` {}",
                lower,
                print(out)
            ));
            answer.set(
                format!("{key}.{}", field.name),
                format!(
                    "Changed type of {key}.{} from {} to {kind}",
                    field.name, field.kind
                ),
            );
        }
        if let Some(value) = written_default(written)
            && field.default.as_deref() != Some(value)
        {
            altered.push(format!(
                "ALTER TABLE `{table}` ALTER COLUMN `{lower}` SET DEFAULT '{value}'"
            ));
            answer.set(
                format!("{key}.{}", field.name),
                format!(
                    "Changed default value of {key}.{} from {} to {value}",
                    field.name,
                    field.default.as_deref().unwrap_or_default()
                ),
            );
        }
    }
    for (lower, _, out) in columns {
        altered.push(format!("ALTER TABLE `{table}` ADD COLUMN {}", print(out)));
        answer.set(
            format!("{key}.{lower}"),
            format!("Added column {key}.{lower}"),
        );
    }
    let mut kept: Vec<(String, Vec<String>, bool, String)> = Vec::new();
    for row in &described.indexes {
        let name = row.key.to_ascii_lowercase();
        if !kept.iter().any(|(known, ..)| *known == name) {
            kept.push((name.clone(), Vec::new(), false, String::new()));
        }
        for index in kept.iter_mut().filter(|(known, ..)| *known == name) {
            index.1.push(row.column.clone());
            index.2 = row.non_unique == "0";
            index.3.clone_from(&row.index_type);
        }
    }
    for (name, columns, unique, kind) in kept {
        let primary = name == "primary";
        let mut written = String::new();
        if primary {
            written.push_str("PRIMARY ");
        } else if unique {
            written.push_str("UNIQUE ");
        }
        if kind.eq_ignore_ascii_case("FULLTEXT") {
            written.push_str("FULLTEXT ");
        }
        if kind.eq_ignore_ascii_case("SPATIAL") {
            written.push_str("SPATIAL ");
        }
        written.push_str("KEY ");
        if !primary {
            written.push_str(&format!("`{name}`"));
        }
        let columns: Vec<String> = columns.iter().map(|c| format!("`{c}`")).collect();
        written.push_str(&format!(" ({})", columns.join(",")));
        let same = indexes.iter_mut().find(|line| match line {
            Some(Line::Index(index)) => index.normalized(false) == written,
            _ => false,
        });
        if let Some(same) = same {
            *same = None;
        }
    }
    for line in indexes.into_iter().flatten() {
        let normalized = match line {
            Line::Index(index) => {
                let normalized = index.normalized(true);
                altered.push(format!("ALTER TABLE `{table}` ADD {normalized}"));
                normalized
            }
            _ => " `` (``)".into(),
        };
        answer
            .0
            .push((None, format!("Added index {key} {normalized}")));
    }
}

/// What a delta did: `dbDelta()`'s answer, and the statements that failed,
/// which PHP ignores too.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Delta {
    /// `dbDelta()`'s answer, in its order.
    pub done: Vec<String>,
    /// Each failed statement's error.
    pub failed: Vec<String>,
}

/// The text columns of a row of `DESCRIBE` or `SHOW INDEX`, by name.
fn text(row: &crate::Row, name: &str) -> Option<String> {
    let bytes = row
        .try_get_unchecked::<Option<Vec<u8>>, _>(name)
        .ok()
        .flatten();
    bytes.map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

/// `$wpdb->db_version()` is MySQL 8.0.17 or later, where `dbDelta()`
/// leaves out the display widths of integer types.
pub(crate) fn widthless(version: &str) -> bool {
    if version.contains("MariaDB") {
        return false;
    }
    let numbers: Vec<u64> = version
        .split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .next()
        .unwrap_or_default()
        .split('.')
        .map(|part| part.parse().unwrap_or(0))
        .collect();
    numbers.as_slice() >= [8, 0, 17].as_slice()
}

/// A connection of its own as the main user, outside every action, which
/// waits five seconds at most for a lock; closed once `work` is done.
pub(crate) async fn ddl<T>(
    writer: &Writer,
    work: impl AsyncFnOnce(&mut crate::Connection) -> Result<T, sqlx::Error>,
) -> Result<T, DbError> {
    let mut conn = writer.pool.acquire().await.map_err(db_error)?.detach();
    // Without the limit a statement waits as long as the server lets it.
    let _ = sqlx::raw_sql("SET SESSION lock_wait_timeout = 5")
        .execute(&mut conn)
        .await;
    let done = work(&mut conn).await;
    let _ = sqlx::Connection::close(conn).await;
    done.map_err(db_error)
}

/// The `ALTER TABLE` adding the index `name` with `columns` where it is not
/// `found`, or dropping it with none where it is; none otherwise.
fn index_change(
    (table, name): (&str, &str),
    columns: Option<&[String]>,
    found: bool,
) -> Option<String> {
    match columns {
        Some(columns) if !found => {
            let columns: Vec<String> = columns.iter().map(|c| format!("`{c}`")).collect();
            Some(format!(
                "ALTER TABLE `{table}` ADD INDEX `{name}` ({})",
                columns.join(", ")
            ))
        }
        None if found => Some(format!("ALTER TABLE `{table}` DROP INDEX `{name}`")),
        _ => None,
    }
}

/// An index's name, or with `upper` a column's, as a declaration writes
/// it: 1 to 64 lower case letters, digits and `_`.
fn index_name(name: &str, upper: bool) -> bool {
    let allowed = |b: u8| {
        b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || upper && b.is_ascii_uppercase()
    };
    (1..=64).contains(&name.len()) && name.bytes().all(allowed)
}

/// `table`, a name the reader or the grant checked, as DDL writes it.
fn owned(writer: &Writer, name: &str) -> Result<String, DbError> {
    match own_name(name) {
        true => Ok(format!("{}{name}", writer.prefix.as_str())),
        false => Err(DbError(format!("{name:?} is not an own table's name"))),
    }
}

/// `$wpdb->get_charset_collate()` for `DB_CHARSET`: `utf8` is taken as
/// `utf8mb4`, which every supported server collates with
/// `utf8mb4_unicode_520_ci`.
fn charset_collate(charset: &str) -> String {
    match charset {
        "" => String::new(),
        "utf8" | "utf8mb4" => "DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_520_ci".into(),
        charset => format!("DEFAULT CHARACTER SET {charset}"),
    }
}

impl Writer {
    /// `$wpdb->get_charset_collate()` for the configured `DB_CHARSET`.
    pub fn charset_collate(&self) -> String {
        charset_collate(&self.charset)
    }

    /// Runs `creates` as `dbDelta()` runs them, statement after statement,
    /// on a connection of its own: what PHP answers, and what failed.
    pub async fn delta(&self, creates: &[Create]) -> Result<Delta, DbError> {
        ddl(self, async |conn| {
            let version = sqlx::query_scalar::<_, String>("SELECT VERSION()").fetch_one(&mut *conn);
            let version = version.await.unwrap_or_default();
            let mut described = Vec::new();
            for create in creates {
                described.push(match create.exists_check {
                    true => None,
                    false => describe(conn, &create.table).await,
                });
            }
            let (statements, done) = plan(creates, &described, widthless(&version));
            let mut failed = Vec::new();
            for statement in statements {
                let run = sqlx::raw_sql(sqlx::AssertSqlSafe(statement)).execute(&mut *conn);
                if let Err(e) = run.await {
                    eprintln!("dbDelta: a statement failed, as PHP lets it: {e}");
                    failed.push(e.to_string());
                }
            }
            Ok(Delta { done, failed })
        })
        .await
    }

    /// `DROP TABLE IF EXISTS` of the own table `name`.
    pub async fn drop_own(&self, name: &str) -> Result<(), DbError> {
        let table = owned(self, name)?;
        let sql = format!("DROP TABLE IF EXISTS `{table}`");
        ddl(self, async |conn| {
            sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
                .execute(conn)
                .await
                .map(drop)
        })
        .await
    }

    /// `ALTER TABLE {prefix}{table} ADD INDEX name (columns)`, as a plugin
    /// runs it once `SHOW INDEX` finds no index of that name (ADR 0003's
    /// amendment), or with no `columns` `DROP INDEX` once it finds one:
    /// whether the table changed. The names, which the statement carries,
    /// are checked again here.
    pub async fn core_index(
        &self,
        (table, name): (&str, &str),
        columns: Option<&[String]>,
    ) -> Result<bool, DbError> {
        let columns_named = columns.is_none_or(|columns| {
            !columns.is_empty() && columns.iter().all(|column| index_name(column, true))
        });
        if !(index_name(name, false) && columns_named) {
            return Err(DbError(format!("{name:?} is not a declared index's name")));
        }
        let table = owned(self, table)?;
        ddl(self, async |conn| {
            let found = sqlx::query(
                "SELECT 1 FROM information_schema.STATISTICS \
                 WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = ? AND INDEX_NAME = ? LIMIT 1",
            )
            .bind(&table)
            .bind(name)
            .fetch_optional(&mut *conn)
            .await;
            let change = found.map(|found| index_change((&table, name), columns, found.is_some()));
            match change {
                Ok(Some(change)) => {
                    let changed = sqlx::raw_sql(sqlx::AssertSqlSafe(change))
                        .execute(conn)
                        .await;
                    changed.map(|_| true)
                }
                unchanged => unchanged.map(|_| false),
            }
        })
        .await
    }

    /// `TRUNCATE TABLE` of the own table `name`.
    pub async fn truncate_own(&self, name: &str) -> Result<(), DbError> {
        let table = owned(self, name)?;
        let sql = format!("TRUNCATE TABLE `{table}`");
        ddl(self, async |conn| {
            sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
                .execute(conn)
                .await
                .map(drop)
        })
        .await
    }
}

/// `DESCRIBE` and `SHOW INDEX FROM` of `table`: none when it cannot be
/// described, as `dbDelta()` takes a failed `DESCRIBE` for no table.
async fn describe(conn: &mut crate::Connection, table: &str) -> Option<Described> {
    let rows = sqlx::raw_sql(sqlx::AssertSqlSafe(format!("DESCRIBE `{table}`")))
        .fetch_all(&mut *conn)
        .await
        .ok()?;
    let fields: Vec<Field> = rows
        .iter()
        .map(|row| Field {
            name: text(row, "Field").unwrap_or_default(),
            kind: text(row, "Type").unwrap_or_default(),
            default: text(row, "Default"),
        })
        .collect();
    let rows = sqlx::raw_sql(sqlx::AssertSqlSafe(format!("SHOW INDEX FROM `{table}`")))
        .fetch_all(&mut *conn)
        .await
        .unwrap_or_default();
    let indexes = rows
        .iter()
        .map(|row| IndexRow {
            key: text(row, "Key_name").unwrap_or_default(),
            column: text(row, "Column_name").unwrap_or_default(),
            non_unique: text(row, "Non_unique").unwrap_or_default(),
            index_type: text(row, "Index_type").unwrap_or_default(),
        })
        .collect();
    Some(Described { fields, indexes })
}

#[cfg(test)]
mod tests;
