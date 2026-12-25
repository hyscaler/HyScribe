// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wpdb::prepare()` of WordPress 7.1.3, with every value kept apart from
//! the text. PHP's steps run as PHP runs them (quote stripping, escaping of
//! unrecognised `%`, the placeholder split, the rewriting of each
//! placeholder, then `vsprintf()`), except that each conversion leaves a
//! marker in the text and its value in a list. The tokenizer later puts each
//! value where PHP's string would have it: inside a string literal or a
//! backticked name as text, a number as a number, and a value PHP would
//! leave unquoted outside quotes is refused.

use hyscribe_phpser::Value;

use crate::{MAX_TEXT, MAX_VALUES, Refused};

/// Stands in the text for a value. A query holding it is refused.
pub(crate) const MARKER: char = '\u{E000}';

/// A query and its values, as `$wpdb->prepare()` gives a query: the text
/// with a marker for each value. Pieces join as plugins join prepared SQL.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Prepared {
    pub(crate) text: String,
    pub(crate) fills: Vec<Fill>,
}

/// What a marker stands for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Fill {
    /// A `%s` conversion: the value as PHP's string, unescaped.
    Text(String),
    /// A `%d` or `%F` conversion: the number as PHP prints it.
    Number(String),
}

impl Fill {
    fn len(&self) -> usize {
        match self {
            Fill::Text(text) | Fill::Number(text) => text.len(),
        }
    }
}

impl Prepared {
    /// A query given without `prepare`.
    pub fn raw(sql: &str) -> Result<Prepared, Refused> {
        unmarked(sql)?;
        Ok(Prepared {
            text: sql.to_owned(),
            fills: Vec::new(),
        })
    }

    /// Appends `other`, as PHP concatenates prepared strings.
    pub fn append(&mut self, other: Prepared) {
        self.text.push_str(&other.text);
        self.fills.extend(other.fills);
    }

    /// The bytes of the text and of the values together.
    pub(crate) fn sizes(&self) -> (usize, usize) {
        let values = self.fills.iter().map(Fill::len).sum();
        (self.text.len(), values)
    }
}

fn invalid(what: &str) -> Refused {
    Refused::Invalid(what.to_owned())
}

fn unmarked(text: &str) -> Result<(), Refused> {
    match text.contains(MARKER) {
        true => Err(invalid("the query holds U+E000")),
        false => Ok(()),
    }
}

/// `$wpdb->prepare( $query, ...$args )`.
pub fn prepare(query: &str, args: &[Value]) -> Result<Prepared, Refused> {
    unmarked(query)?;
    let size: usize = args.iter().map(|arg| arg.to_php_string().len()).sum();
    if query.len() > MAX_TEXT || size > MAX_VALUES {
        return Err(invalid("the query or its arguments are too long"));
    }
    let query = query.replace("'%s'", "%s").replace("\"%s\"", "%s");
    let query = escape_percents(query.as_bytes());
    let split = split(&query)?;
    let mut new_query = Vec::with_capacity(query.len() + 16);
    let mut placeholders = split.placeholders.len();
    let mut identifiers = Vec::new();
    let mut strings = Vec::new();
    for (arg_id, found) in split.placeholders.iter().enumerate() {
        let glue = query.get(found.glue.clone()).unwrap_or_default();
        let lead = query.get(found.lead.clone()).unwrap_or_default();
        new_query.extend_from_slice(glue);
        new_query.extend_from_slice(lead);
        let position = found.argnum.map_or(arg_id, |n| n - 1);
        let format = found.argnum.map(|n| format!("{n}$")).unwrap_or_default();
        let lead_percent = lead.last() == Some(&b'%');
        let placeholder = match found.kind {
            b'f' if lead_percent => {
                placeholders -= 1;
                let mut text = glue.to_vec();
                text.extend_from_slice(lead);
                let trailing = text.iter().rev().take_while(|&&b| b == b'%').count();
                let percent = if trailing % 2 == 0 { "%" } else { "" };
                format!("%{percent}{format}f")
            }
            b'f' | b'F' => format!("%{format}F"),
            b'd' => format!("%{format}d"),
            b'i' => {
                identifiers.push(position);
                format!("`%{format}s`")
            }
            _ => {
                strings.push(position);
                match format.is_empty() && !lead_percent {
                    true => "'%s'".to_owned(),
                    false => format!("%{format}s"),
                }
            }
        };
        new_query.extend_from_slice(placeholder.as_bytes());
    }
    new_query.extend_from_slice(query.get(split.tail..).unwrap_or_default());
    if identifiers.iter().any(|i| strings.contains(i)) {
        return Err(invalid(
            "an argument is prepared as both an identifier and a value",
        ));
    }
    if args.len() != placeholders {
        return Err(invalid(
            "the placeholders and the arguments differ in number",
        ));
    }
    let escaped = args
        .iter()
        .enumerate()
        .map(|(i, arg)| escaped(arg, identifiers.contains(&i)))
        .collect::<Result<Vec<_>, _>>()?;
    vsprintf(&new_query, &escaped)
}

/// An argument as `wpdb::prepare()` hands it to `vsprintf()`.
enum Escaped {
    /// An integer or a float, passed as it is.
    Number(Value),
    /// A string through `mysqli_real_escape_string()`, kept unescaped
    /// beside it, or an identifier, which escaping leaves as it is.
    Text { raw: String, escaped: Vec<u8> },
}

fn escaped(arg: &Value, identifier: bool) -> Result<Escaped, Refused> {
    let raw = match arg {
        Value::Int(_) | Value::Float(_) if !identifier => return Ok(Escaped::Number(arg.clone())),
        Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::String(_) => {
            arg.to_php_string()
        }
        _ => Vec::new(),
    };
    let raw = String::from_utf8(raw).map_err(|_| invalid("an argument is not UTF-8"))?;
    if identifier && !crate::check::is_name(&raw) {
        return Err(invalid(
            "a %i argument is not a name of ASCII letters, digits, _ and $",
        ));
    }
    let escaped = mysqli_escape(raw.as_bytes());
    Ok(Escaped::Text { raw, escaped })
}

/// `mysqli_real_escape_string()` under `utf8mb4`.
fn mysqli_escape(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for &byte in text {
        let escape = match byte {
            0 => Some(b'0'),
            b'\n' => Some(b'n'),
            b'\r' => Some(b'r'),
            b'\\' | b'\'' | b'"' => Some(byte),
            0x1a => Some(b'Z'),
            _ => None,
        };
        match escape {
            Some(letter) => out.extend_from_slice(&[b'\\', letter]),
            None => out.push(byte),
        }
    }
    out
}

/// `preg_replace( "/%(?:%|$|(?!($allowed_format)?[sdfFi]))/", '%%\\1', $query )`.
fn escape_percents(query: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(query.len() + 8);
    let mut i = 0;
    while let Some(&byte) = query.get(i) {
        i += 1;
        if byte != b'%' {
            out.push(byte);
            continue;
        }
        out.extend_from_slice(b"%%");
        if query.get(i) == Some(&b'%') {
            i += 1;
        } else if placeholder_follows(query, i) {
            out.pop();
        }
    }
    out
}

/// Whether `$allowed_format` and a conversion letter match at `at`:
/// `(?:[1-9][0-9]*[$])?[-+0-9]*(?: |0|'.)?[-+0-9]*(?:\.[0-9]+)?[sdfFi]`, as
/// a set of positions in the pattern, in time linear in what it reads.
fn placeholder_follows(query: &[u8], at: usize) -> bool {
    // States: 0 start, 1 in the argnum, 2 flags before the padding,
    // 3 after a quote, 4 flags after the padding, 5 after the dot,
    // 6 in the precision.
    let mut states = [false; 7];
    states[0] = true;
    for &byte in query.get(at..).unwrap_or_default() {
        // The argnum and the padding are optional.
        states[2] |= states[0];
        states[4] |= states[2];
        if (states[4] || states[6]) && b"sdfFi".contains(&byte) {
            return true;
        }
        let flag = matches!(byte, b'-' | b'+' | b'0'..=b'9');
        let next = [
            false,
            (states[0] && matches!(byte, b'1'..=b'9')) || (states[1] && byte.is_ascii_digit()),
            (states[1] && byte == b'$') || (states[2] && flag),
            states[2] && byte == b'\'',
            (states[2] && matches!(byte, b' ' | b'0')) || states[3] || (states[4] && flag),
            states[4] && byte == b'.',
            (states[5] || states[6]) && byte.is_ascii_digit(),
        ];
        if !next.contains(&true) {
            return false;
        }
        states = next;
    }
    false
}

/// A placeholder `preg_split()` found: the text before it, the leading
/// group (`^`, one byte other than `%`, or a run of `%%`), its number and
/// its letter.
struct Found {
    glue: std::ops::Range<usize>,
    lead: std::ops::Range<usize>,
    argnum: Option<usize>,
    kind: u8,
}

struct Split {
    placeholders: Vec<Found>,
    tail: usize,
}

/// `preg_split( "/(^|[^%]|(?:%%)+)(%(?:$allowed_format)?[sdfFi])/", ... )`,
/// refusing a placeholder with flags, a width or a precision.
fn split(query: &[u8]) -> Result<Split, Refused> {
    let mut placeholders = Vec::new();
    let mut last = 0;
    let mut start = 0;
    while let Some(&byte) = query.get(start) {
        let lead_end = match byte {
            b'%' if start == 0 && placeholder_follows(query, 1) => Some(0),
            // `(?:%%)+` then `%`: only the last `%` of a run can start the
            // placeholder, as `%` starts no format. PCRE takes the longest
            // odd run; matching only its last three `%` puts two of them in
            // the lead and the rest in the text before, which joins the same.
            b'%' => (query.get(start..start + 3) == Some(b"%%%".as_slice())
                && placeholder_follows(query, start + 3))
            .then_some(start + 2),
            _ if query.get(start + 1) == Some(&b'%') && placeholder_follows(query, start + 2) => {
                Some(start + 1)
            }
            _ => None,
        };
        let Some(at) = lead_end else {
            start += 1;
            continue;
        };
        let (argnum, kind, end) = simple_placeholder(query, at + 1)
            .ok_or_else(|| invalid("a placeholder has flags, a width or a precision"))?;
        placeholders.push(Found {
            glue: last..start,
            lead: start..at,
            argnum,
            kind,
        });
        last = end;
        start = end;
    }
    Ok(Split {
        placeholders,
        tail: last,
    })
}

/// A placeholder of the forms the ADR takes, `%s` or `%1$s`, at `at`
/// (after its `%`): its number, letter and end.
fn simple_placeholder(query: &[u8], at: usize) -> Option<(Option<usize>, u8, usize)> {
    let rest = query.get(at..).unwrap_or_default();
    let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
    let (argnum, letter_at) = match digits {
        0 => (None, 0),
        _ if rest.first() != Some(&b'0') && rest.get(digits) == Some(&b'$') => {
            let number = String::from_utf8_lossy(rest.get(..digits).unwrap_or_default());
            (Some(number.parse().ok()?), digits + 1)
        }
        _ => return None,
    };
    let kind = *rest.get(letter_at).filter(|b| b"sdfFi".contains(b))?;
    Some((argnum, kind, at + letter_at + 1))
}

/// PHP's `vsprintf()` over the rewritten query, leaving markers.
fn vsprintf(query: &[u8], args: &[Escaped]) -> Result<Prepared, Refused> {
    let mut text = Vec::with_capacity(query.len());
    let mut fills = Vec::new();
    let mut size = 0;
    let mut next_arg = 0;
    let mut i = 0;
    while let Some(&byte) = query.get(i) {
        i += 1;
        if byte != b'%' {
            text.push(byte);
            continue;
        }
        if query.get(i) == Some(&b'%') {
            text.push(b'%');
            i += 1;
            continue;
        }
        // Only placeholders `split` took are conversions here.
        let conversion = simple_placeholder(query, i).and_then(|(argnum, kind, end)| {
            i = end;
            let index = argnum.map_or_else(
                || {
                    next_arg += 1;
                    next_arg - 1
                },
                |n| n - 1,
            );
            Some((args.get(index)?, kind))
        });
        let (arg, kind) = conversion.ok_or_else(|| invalid("a conversion has no argument"))?;
        let value = fill(arg, kind)?;
        // A query may name one argument again and again.
        size += value.len();
        if size > MAX_VALUES {
            return Err(invalid("the query or its arguments are too long"));
        }
        fills.push(value);
        let mut marker = [0; 4];
        text.extend_from_slice(MARKER.encode_utf8(&mut marker).as_bytes());
    }
    // The text is the query's own, cut only at ASCII bytes.
    let text = String::from_utf8_lossy(&text).into_owned();
    Ok(Prepared { text, fills })
}

/// One conversion of `vsprintf()`: `%s`, `%d` or `%F`.
fn fill(arg: &Escaped, kind: u8) -> Result<Fill, Refused> {
    let value = match arg {
        Escaped::Number(value) => value.clone(),
        Escaped::Text { raw, .. } if kind == b's' => return Ok(Fill::Text(raw.clone())),
        Escaped::Text { escaped, .. } => Value::String(escaped.clone()),
    };
    Ok(match kind {
        b's' => Fill::Text(String::from_utf8_lossy(&value.to_php_string()).into_owned()),
        b'd' => Fill::Number(value.to_int().to_string()),
        _ => {
            let number = value.to_float();
            if !number.is_finite() {
                return Err(invalid("a %F argument is not a finite number"));
            }
            // PHP prints -0.0 without its sign; adding 0.0 drops it.
            Fill::Number(format!("{:.6}", number + 0.0))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// `$allowed_format` and a letter, by trying every way the pattern can
    /// split the input.
    fn reference(s: &[u8]) -> bool {
        let flags = |from: usize| {
            from + s
                .get(from..)
                .unwrap_or_default()
                .iter()
                .take_while(|b| matches!(b, b'-' | b'+' | b'0'..=b'9'))
                .count()
        };
        let digits = |from: usize| {
            from + s
                .get(from..)
                .unwrap_or_default()
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .count()
        };
        let mut starts = vec![0];
        let argnum = digits(0);
        if s.first().is_some_and(|b| *b != b'0') && argnum > 0 && s.get(argnum) == Some(&b'$') {
            starts.push(argnum + 1);
        }
        for a in starts {
            for b in a..=flags(a) {
                let mut cs = vec![b];
                if matches!(s.get(b), Some(b' ' | b'0')) {
                    cs.push(b + 1);
                }
                if s.get(b) == Some(&b'\'') && b + 1 < s.len() {
                    cs.push(b + 2);
                }
                for c in cs {
                    for d in c..=flags(c) {
                        let mut es = vec![d];
                        if s.get(d) == Some(&b'.') {
                            es.extend(d + 2..=digits(d + 1));
                        }
                        if es
                            .iter()
                            .any(|e| s.get(*e).is_some_and(|b| b"sdfFi".contains(b)))
                        {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    proptest! {
        #[test]
        fn the_automaton_is_the_pattern(s in proptest::collection::vec(proptest::sample::select(b"-+0129 '.$sdfFix%".to_vec()), 0..9)) {
            prop_assert_eq!(placeholder_follows(&s, 0), reference(&s));
        }
    }

    #[test]
    fn formats() {
        for (format, matches) in [
            ("s", true),
            ("1$s", true),
            ("10$d", true),
            ("0$s", false),
            ("$s", false),
            ("-5s", true),
            ("+05.2f", true),
            ("'xs", true),
            ("'x", false),
            (" 5i", true),
            ("05F", true),
            (".s", false),
            ("1.s", false),
            (".5", false),
            ("x", false),
            ("", false),
            ("1$1$s", false),
            ("--++00s", true),
            ("5x1s", false),
        ] {
            assert_eq!(
                placeholder_follows(format.as_bytes(), 0),
                matches,
                "{format}"
            );
            assert_eq!(reference(format.as_bytes()), matches, "{format}");
        }
    }

    #[test]
    fn conversions_without_an_argument_are_refused() {
        let text = |value: &str| Value::String(value.as_bytes().to_vec());
        assert_eq!(
            prepare("SELECT '%2$s'", &[text("x")]),
            Err(invalid("a conversion has no argument"))
        );
        assert_eq!(
            prepare("SELECT %99999999999999999999$s", &[text("x")]),
            Err(invalid("a placeholder has flags, a width or a precision"))
        );
        assert_eq!(
            prepare("SELECT %s", &[Value::Array(Vec::new())]).map(|p| p.fills),
            Ok(vec![Fill::Text(String::new())])
        );
    }

    /// The values a query names again and again take no more than those of a
    /// query may.
    #[test]
    fn a_value_named_again_counts_again() {
        let named = |times: usize| {
            let mut args = vec![Value::Null; times];
            args[0] = Value::String(vec![b'x'; 1 << 20]);
            prepare(&"%1$s ".repeat(times), &args).map(|prepared| prepared.sizes().1)
        };
        assert_eq!(named(16), Ok(MAX_VALUES));
        assert_eq!(
            named(17),
            Err(invalid("the query or its arguments are too long"))
        );
    }

    #[test]
    fn edges_of_the_placeholder_rules() {
        let text = |value: &str| Value::String(value.as_bytes().to_vec());
        // A `%s` and a `%1$i` both name the first argument.
        assert_eq!(
            prepare("SELECT %s, %1$i", &[text("a"), text("b")]),
            Err(invalid(
                "an argument is prepared as both an identifier and a value"
            ))
        );
        // A width before a letter is not an argument number.
        assert_eq!(
            prepare("SELECT %1ds", &[text("x")]),
            Err(invalid("a placeholder has flags, a width or a precision"))
        );
        let float = Value::Float(hyscribe_phpser::Float::from_f64(1.5));
        assert_eq!(
            prepare("SELECT %i", &[float]),
            Err(invalid(
                "a %i argument is not a name of ASCII letters, digits, _ and $"
            ))
        );
        let longest = format!("SELECT '{}'", "a".repeat(MAX_TEXT - 9));
        assert!(prepare(&longest, &[]).is_ok());
        assert!(prepare(&format!("{longest} "), &[]).is_err());
        // After a run of `%%`.
        assert_eq!(
            prepare("%d %%%d", &[Value::Int(1), Value::Int(2)]),
            Ok(Prepared {
                text: "\u{e000} %\u{e000}".into(),
                fills: vec![Fill::Number("1".into()), Fill::Number("2".into())],
            })
        );
        // A placeholder at the very start.
        assert_eq!(
            prepare("%d", &[Value::Int(5)]).map(|p| p.fills),
            Ok(vec![Fill::Number("5".into())])
        );
    }

    #[test]
    fn mysqli_escaping() {
        assert_eq!(
            mysqli_escape(b"a\0b\nc\rd\\e'f\"g\x1ah"),
            b"a\\0b\\nc\\rd\\\\e\\'f\\\"g\\Zh".to_vec()
        );
    }
}
