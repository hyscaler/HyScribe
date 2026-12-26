// SPDX-License-Identifier: AGPL-3.0-or-later

//! `_WP_Editors::_parse_init()`: the settings of TinyMCE and Quicktags as an
//! object of a script. PHP prints a setting as it is, so an extension's could
//! be any script; here it is data only.

use hyscribe_phpser::Value;

/// How deep the objects and lists of a setting may nest.
const MAX_NESTING: usize = 32;

/// Settings that run a script, load one, or let the content hold one.
const REFUSED: [&str; 13] = [
    "setup",
    "oninit",
    "onpageload",
    "external_plugins",
    "language_url",
    "theme_url",
    "skin_url",
    "script_url",
    "base_url",
    "document_base_url",
    "popup_css",
    "allow_script_urls",
    "allow_html_data_urls",
];

/// Settings that name files TinyMCE loads from its own folder.
const NAMES: [&str; 4] = ["plugins", "theme", "skin", "language"];

/// What is left to read of a setting that is a literal.
struct Reader<'a> {
    rest: std::iter::Peekable<std::str::Chars<'a>>,
    /// The literal as it is printed.
    out: String,
}

impl Reader<'_> {
    /// The next character where `wanted` says so, printed.
    fn take(&mut self, wanted: impl Fn(char) -> bool) -> bool {
        let Some(c) = self.rest.next_if(|c| wanted(*c)) else {
            return false;
        };
        self.out.push(c);
        true
    }

    fn is(&mut self, wanted: char) -> bool {
        self.take(|c| c == wanted)
    }

    fn space(&mut self) {
        while self.take(|c| " \t\r\n".contains(c)) {}
    }

    /// One or more characters `wanted` says so of.
    fn run(&mut self, wanted: impl Fn(char) -> bool) -> bool {
        let found = self.take(&wanted);
        while self.take(&wanted) {}
        found
    }

    /// An escape's characters after its backslash.
    fn escape(&mut self) -> bool {
        let digits = match self.rest.peek() {
            Some('x') => 2,
            Some('u') => 4,
            Some('<') => {
                // The backslash is that of the escape printed for it.
                self.rest.next();
                self.out.push_str("u003c");
                return true;
            }
            _ => return self.take(|c| !c.is_control()),
        };
        self.take(|_| true) && (0..digits).all(|_| self.take(|c| c.is_ascii_hexdigit()))
    }

    /// The characters of a string up to `quote`, or up to the end.
    fn characters(&mut self, quote: char) -> bool {
        while let Some(c) = self.rest.next_if(|c| *c != quote && !c.is_control()) {
            match c {
                '<' => self.out.push_str("\\u003c"),
                '\\' => {
                    self.out.push(c);
                    if !self.escape() {
                        return false;
                    }
                }
                _ => self.out.push(c),
            }
        }
        true
    }

    fn string(&mut self) -> bool {
        ['"', '\'']
            .into_iter()
            .any(|quote| self.is(quote) && self.characters(quote) && self.is(quote))
    }

    fn number(&mut self) -> bool {
        self.is('-');
        let digit = |c: char| c.is_ascii_digit();
        self.run(digit) && (!self.is('.') || self.run(digit))
    }

    /// An identifier, as a key or a constant.
    fn word(&mut self) -> Option<String> {
        let from = self.out.len();
        self.take(|c| c.is_ascii_alphabetic() || "_$".contains(c))
            .then(|| {
                self.run(|c| c.is_ascii_alphanumeric() || "_$".contains(c));
                self.out.get(from..).unwrap_or_default().to_string()
            })
    }

    /// The items up to `close`, each read by `item`.
    fn items(&mut self, close: char, item: impl Fn(&mut Self) -> bool) -> bool {
        loop {
            self.space();
            if self.is(close) {
                return true;
            }
            if !item(self) {
                return false;
            }
            self.space();
            if !self.is(',') {
                return self.is(close);
            }
        }
    }

    fn value(&mut self, nesting: usize) -> bool {
        if nesting > MAX_NESTING {
            return false;
        }
        match self.rest.peek() {
            Some('{') => {
                self.is('{');
                self.items('}', |reader| {
                    let key = reader.string() || reader.word().is_some();
                    reader.space();
                    let named = key && reader.is(':');
                    reader.space();
                    named && reader.value(nesting + 1)
                })
            }
            Some('[') => {
                self.is('[');
                self.items(']', |reader| reader.value(nesting + 1))
            }
            Some('"' | '\'') => self.string(),
            Some(c) if c.is_ascii_digit() || *c == '-' => self.number(),
            _ => self
                .word()
                .is_some_and(|word| ["true", "false", "null"].contains(&word.as_str())),
        }
    }
}

fn reader(text: &str) -> Reader<'_> {
    Reader {
        rest: text.chars().peekable(),
        out: String::new(),
    }
}

/// `text`, an object or a list, if all of it is data: no function, name or
/// operator, and no `<` that could end the script.
fn literal(text: &str) -> Option<String> {
    let mut reader = reader(text);
    (reader.value(0) && reader.rest.peek().is_none()).then_some(reader.out)
}

/// `text` as a string: the characters between the quotes as given, as PHP
/// prints them, or escaped where that is no string of a script.
fn quoted(text: &str) -> String {
    let mut reader = reader(text);
    if reader.characters('"') && reader.rest.peek().is_none() {
        return format!("\"{}\"", reader.out);
    }
    let escaped: String = text
        .chars()
        .map(|c| match c {
            '"' | '\\' => format!("\\{c}"),
            c if c == '<' || c.is_control() => format!("\\u{:04x}", u32::from(c)),
            c => c.to_string(),
        })
        .collect();
    format!("\"{escaped}\"")
}

/// Whether PHP prints `text` as it is, a literal or a function.
fn bare(text: &str) -> bool {
    let within = |open, close| text.len() > 1 && text.starts_with(open) && text.ends_with(close);
    let called = text.strip_prefix('(').unwrap_or(text);
    let called = called.strip_prefix("function").unwrap_or_default();
    within('{', '}')
        || within('[', ']')
        || called.strip_prefix(' ').unwrap_or(called).starts_with('(')
}

/// A setting as printed; `None` for one that is not data.
fn setting(value: &Value) -> Option<String> {
    if let Value::Bool(value) = value {
        return Some(value.to_string());
    }
    let text = crate::text(&value.to_php_string());
    if matches!(value, Value::String(_)) && bare(&text) {
        return literal(&text);
    }
    Some(quoted(&text))
}

/// Whether the setting `name` may be `value`.
fn allowed(name: &str, value: &Value) -> bool {
    let word = |c: &u8| c.is_ascii_alphanumeric() || b"_-, ".contains(c);
    let names = || value.to_php_string().iter().all(word);
    !REFUSED.contains(&name) && !name.ends_with("_callback") && (!NAMES.contains(&name) || names())
}

/// The object `settings` print, core's own setting of `core` in place of one
/// that is refused.
pub fn print(settings: &Value, core: &Value) -> String {
    let printed = settings.as_array().unwrap_or_default().iter();
    let printed = printed.filter_map(|(name, value)| {
        let name = crate::text(&name.to_php_string());
        let mut key = reader(&name);
        key.word().filter(|word| *word == name)?;
        let own = core.get_str(&name);
        let value = Some(value).filter(|value| own == Some(value) || allowed(&name, value));
        let value = value.and_then(setting).or_else(|| setting(own?))?;
        Some(format!("{name}:{value}"))
    });
    format!("{{{}}}", printed.collect::<Vec<_>>().join(","))
}

#[cfg(test)]
mod tests;
