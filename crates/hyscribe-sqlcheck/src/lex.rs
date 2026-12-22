// SPDX-License-Identifier: AGPL-3.0-or-later

//! From text to one parsed statement: comments refused, tokens held to an
//! allowlist, `prepare`'s values put in place, the parse bounded.

use sqlparser::ast::Statement;
use sqlparser::dialect::MySqlDialect;
use sqlparser::keywords::Keyword;
use sqlparser::parser::Parser;
use sqlparser::tokenizer::{Token, TokenWithSpan, Tokenizer, Whitespace, Word};

use crate::Refused;
use crate::prepare::{Fill, MARKER, Prepared};

/// The parser's own recursion limit (ADR 0025).
const RECURSION_LIMIT: usize = 50;

/// The limit for HyScribe's printed text, where every operator of a chain
/// opens a parenthesis: four levels for each operator and nesting the caps
/// let through, `4 * (MAX_OPERATORS + RECURSION_LIMIT)`.
const PRINTED_RECURSION_LIMIT: usize = 4200;

/// Operators the parser chains without its recursion counter, each one a
/// level of the tree every walk and drop then recurses through, and joins,
/// which MySQL's dialect parses by unguarded recursion: capped so the depth
/// fits the checker's stack.
pub(crate) const MAX_OPERATORS: usize = 1000;

fn not_allowed(what: &str) -> Refused {
    Refused::NotAllowed(what.to_owned())
}

fn invalid(what: String) -> Refused {
    Refused::Invalid(what)
}

/// Parses `query`. `printed` is HyScribe's own printed text, whose `?`
/// markers stand for bound values.
pub(crate) fn parse(query: &Prepared, printed: bool) -> Result<Statement, Refused> {
    comments(&query.text)?;
    let dialect = MySqlDialect {};
    let tokens = Tokenizer::new(&dialect, &query.text)
        .with_unescape(true)
        .tokenize_with_location()
        .map_err(|error| invalid(error.to_string()))?;
    let mut fills = query.fills.iter();
    let mut out = Vec::with_capacity(tokens.len());
    let mut operators = 0;
    let (mut depth, mut deepest) = (0_usize, 0);
    for token in tokens {
        operators += usize::from(operator(&token.token));
        depth += usize::from(token.token == Token::LParen);
        depth = depth.saturating_sub(usize::from(token.token == Token::RParen));
        deepest = deepest.max(depth);
        fill(token, &mut fills, printed, &mut out)?;
    }
    if fills.next().is_some() {
        return Err(invalid("a value has no place in the query".into()));
    }
    if operators > MAX_OPERATORS {
        return Err(not_allowed("more than 1000 operators and joins"));
    }
    let limit = match printed {
        true => PRINTED_RECURSION_LIMIT,
        false => RECURSION_LIMIT,
    };
    // Some of the parser's paths through parentheses recurse without its
    // counter (key and value options, JSON_TABLE's NESTED columns).
    if deepest > limit {
        return Err(invalid(format!(
            "parentheses nested more than {limit} deep"
        )));
    }
    share_mode(&mut out);
    let mut statements = Parser::new(&dialect)
        .with_recursion_limit(limit)
        .with_tokens_with_locations(out)
        .parse_statements()
        .map_err(|error| invalid(error.to_string()))?;
    match (statements.pop(), statements.is_empty()) {
        (Some(statement), true) => Ok(statement),
        _ => Err(invalid("not exactly one statement".into())),
    }
}

/// Reads MySQL's and MariaDB's `LOCK IN SHARE MODE`, which the parser does
/// not know, as its `FOR SHARE`. No other statement has the four words in
/// turn unquoted: `IN` takes a parenthesis.
fn share_mode(tokens: &mut [TokenWithSpan]) {
    let is = |token: &Token, name: &str| match token {
        Token::Word(word) => word.quote_style.is_none() && word.value.eq_ignore_ascii_case(name),
        _ => false,
    };
    let mut tokens: Vec<&mut Token> = tokens
        .iter_mut()
        .map(|token| &mut token.token)
        .filter(|token| !matches!(token, Token::Whitespace(_)))
        .collect();
    for at in 0..tokens.len() {
        if let Some([first, second, third, fourth]) = tokens.get_mut(at..at + 4)
            && is(first, "LOCK")
            && is(second, "IN")
            && is(third, "SHARE")
            && is(fourth, "MODE")
        {
            **first = Token::make_keyword("FOR");
            **second = Token::make_keyword("SHARE");
            **third = Token::Whitespace(Whitespace::Space);
            **fourth = Token::Whitespace(Whitespace::Space);
        }
    }
}

/// Refuses `--`, `#` and `/* */` outside quotes: the tokenizer drops
/// MariaDB's executable `/*! */` comments and reads what is inside them.
/// Also refuses a backslash before a value's marker, which in PHP's string
/// would escape the value's first byte. A doubled quote closes and opens
/// again, which leaves the scan where it was.
fn comments(text: &str) -> Result<(), Refused> {
    let mut chars = text.chars().peekable();
    let mut quote = None;
    while let Some(c) = chars.next() {
        let next = chars.peek().copied();
        match quote {
            Some(q) if c == '\\' && q != '`' => {
                if chars.next() == Some(MARKER) {
                    return Err(invalid("a backslash before a placeholder".into()));
                }
            }
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if matches!(c, '\'' | '"' | '`') => quote = Some(c),
            None if c == '#'
                || (c == '-' && next == Some('-'))
                || (c == '/' && next == Some('*')) =>
            {
                return Err(not_allowed("a comment"));
            }
            None => {}
        }
    }
    Ok(())
}

/// Tokens that make one more level of a chained expression or join.
fn operator(token: &Token) -> bool {
    match token {
        Token::Word(word) => matches!(
            word.keyword,
            Keyword::AND
                | Keyword::OR
                | Keyword::XOR
                | Keyword::DIV
                | Keyword::MOD
                | Keyword::IS
                | Keyword::LIKE
                | Keyword::REGEXP
                | Keyword::RLIKE
                | Keyword::BETWEEN
                | Keyword::IN
                | Keyword::NOT
                | Keyword::COLLATE
                | Keyword::UNION
                | Keyword::INTERSECT
                | Keyword::EXCEPT
                | Keyword::JOIN
                | Keyword::STRAIGHT_JOIN
                | Keyword::PIVOT
                | Keyword::UNPIVOT
                | Keyword::AT
                | Keyword::MEMBER
                | Keyword::GLOB
                | Keyword::ILIKE
                | Keyword::MATCH
                | Keyword::NOTNULL
                | Keyword::OPERATOR
                | Keyword::OVERLAPS
                | Keyword::SIMILAR
        ),
        _ => matches!(
            token,
            Token::Eq
                | Token::Neq
                | Token::Lt
                | Token::Gt
                | Token::LtEq
                | Token::GtEq
                | Token::Spaceship
                | Token::Plus
                | Token::Minus
                | Token::Mul
                | Token::Div
                | Token::Mod
                | Token::Ampersand
                | Token::Pipe
                | Token::Caret
        ),
    }
}

/// Holds `token` to the allowlist and puts the values of its markers in.
fn fill<'a>(
    token: TokenWithSpan,
    fills: &mut impl Iterator<Item = &'a Fill>,
    printed: bool,
    out: &mut Vec<TokenWithSpan>,
) -> Result<(), Refused> {
    let TokenWithSpan { token, span } = token;
    let token = match token {
        Token::Word(word) if word.quote_style.is_none() && word.value == MARKER.to_string() => {
            match fills.next() {
                Some(Fill::Number(number)) => {
                    if let Some(digits) = number.strip_prefix('-') {
                        out.push(TokenWithSpan::new(Token::Minus, span));
                        Token::Number(digits.to_owned(), false)
                    } else {
                        Token::Number(number.clone(), false)
                    }
                }
                _ => return Err(invalid("a %s value outside quotes".into())),
            }
        }
        Token::Word(word) if word.quote_style.is_some() => Token::Word(Word {
            value: filled(&word.value, fills)?,
            ..word
        }),
        Token::SingleQuotedString(text) => Token::SingleQuotedString(filled(&text, fills)?),
        Token::DoubleQuotedString(text) => Token::DoubleQuotedString(filled(&text, fills)?),
        Token::Placeholder(text) if printed && text == "?" => Token::Placeholder(text),
        Token::Word(_)
        | Token::Number(..)
        | Token::Comma
        | Token::Whitespace(Whitespace::Space | Whitespace::Newline | Whitespace::Tab)
        | Token::Eq
        | Token::Neq
        | Token::Lt
        | Token::Gt
        | Token::LtEq
        | Token::GtEq
        | Token::Spaceship
        | Token::Plus
        | Token::Minus
        | Token::Mul
        | Token::Div
        | Token::Mod
        | Token::Ampersand
        | Token::Pipe
        | Token::Caret
        | Token::LParen
        | Token::RParen
        | Token::Period
        | Token::SemiColon => token,
        other => return Err(not_allowed(&format!("the token {other}"))),
    };
    if let Token::Word(word) = &token
        && word.value.contains(MARKER)
    {
        return Err(invalid("a placeholder inside a name".into()));
    }
    out.push(TokenWithSpan::new(token, span));
    Ok(())
}

/// `text` with each marker replaced by its value.
fn filled<'a>(text: &str, fills: &mut impl Iterator<Item = &'a Fill>) -> Result<String, Refused> {
    let mut out = String::with_capacity(text.len());
    let mut pieces = text.split(MARKER);
    out.push_str(pieces.next().unwrap_or_default());
    for piece in pieces {
        match fills.next() {
            Some(Fill::Text(value) | Fill::Number(value)) => out.push_str(value),
            None => return Err(invalid("a placeholder has no value".into())),
        }
        out.push_str(piece);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crafted(text: &str, fills: Vec<Fill>) -> Result<Statement, Refused> {
        parse(
            &Prepared {
                text: text.into(),
                fills,
            },
            false,
        )
    }

    #[test]
    fn markers_and_values_must_pair() {
        let one = || vec![Fill::Text("x".into())];
        assert_eq!(
            crafted("SELECT 1", one()),
            Err(invalid("a value has no place in the query".into()))
        );
        for text in [
            "SELECT '\u{e000}'",
            "SELECT \"\u{e000}\"",
            "SELECT `\u{e000}`",
        ] {
            assert_eq!(
                crafted(text, Vec::new()),
                Err(invalid("a placeholder has no value".into())),
                "{text}"
            );
        }
        assert_eq!(
            crafted("SELECT x\u{e000}", one()),
            Err(invalid("a placeholder inside a name".into()))
        );
        assert_eq!(
            crafted("SELECT '\\\u{e000}'", one()),
            Err(invalid("a backslash before a placeholder".into()))
        );
    }
}
