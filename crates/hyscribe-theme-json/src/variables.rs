// SPDX-License-Identifier: AGPL-3.0-or-later

//! `WP_Theme_JSON::resolve_variables()`: the styles of a merged
//! `theme.json` with the values its presets and custom settings give their
//! variables.

use std::collections::HashMap;

use hyscribe_phpser::{Key, Value, is_empty_string};

/// The values by `var(--name)`.
pub(crate) type Values = HashMap<String, String>;

/// `convert_variables_to_value( $styles, $values )`.
pub(crate) fn convert(styles: &mut Value, values: &Values) {
    match styles {
        Value::Array(entries) => {
            for (_, style) in entries.iter_mut() {
                convert(style, values);
            }
        }
        Value::String(text) if !is_empty_string(text) => {
            *text = resolved(&String::from_utf8_lossy(text), values).into_bytes();
        }
        _ => {}
    }
}

/// `style` with each `var()` replaced as PHP replaces it: everywhere it
/// stands, and its fallback everywhere after it.
fn resolved(style: &str, values: &Values) -> String {
    let mut out = style.to_string();
    for (rule, name, fallback) in variables(style) {
        let value = values.get(&format!("var({name})"));
        out = out.replace(rule, value.map_or(rule, String::as_str));
        if let Some(value) = values.get(fallback).filter(|_| !fallback.is_empty()) {
            out = out.replace(fallback, value);
        }
    }
    out
}

/// The matches of `/var\(([^),]+)?,?\s?(\S+)?\)/`: the whole, the name and
/// the fallback, which takes all up to the last `)` before a space.
fn variables(style: &str) -> Vec<(&str, &str, &str)> {
    let part = |from: usize, to: usize| style.get(from..to).unwrap_or_default();
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(open) = part(at, style.len()).find("var(").map(|n| at + n) {
        at = open + "var(".len();
        let name = at;
        let Some(length) = part(name, style.len()).find([')', ',']) else {
            break;
        };
        let past = name + length;
        let fallback = starts(style, past).into_iter().find_map(|from| {
            let rest = part(from, style.len());
            let run = part(from, from + rest.find(is_space).unwrap_or(rest.len()));
            run.rfind(')').map(|close| (from, from + close))
        });
        if let Some((from, close)) = fallback {
            at = close + 1;
            found.push((part(open, at), part(name, past), part(from, close)));
        }
    }
    found
}

/// Where a fallback may start past `at`, as `,?\s?` tries them.
fn starts(style: &str, at: usize) -> Vec<usize> {
    let past = |at: usize, is: fn(char) -> bool| {
        let rest = style.get(at..).unwrap_or_default().strip_prefix(is);
        rest.map(|rest| style.len() - rest.len())
    };
    let comma = past(at, |c| c == ',').into_iter().chain([at]);
    comma
        .flat_map(|from| past(from, is_space).into_iter().chain([from]))
        .collect()
}

/// PCRE's `\s` without `/u`.
fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0b' | '\x0c' | '\r')
}

/// A list of `var()` values, later ones in place of earlier.
pub(crate) fn named(values: impl Iterator<Item = (String, Value)>) -> Values {
    let text = |value: &Value| String::from_utf8_lossy(&value.to_php_string()).into_owned();
    values
        .map(|(name, value)| (format!("var({name})"), text(&value)))
        .collect()
}

/// `_wp_array_get( $styles, $path, $styles )`.
pub(crate) fn at(styles: Value, path: &[String]) -> Value {
    let step = |held: Option<Value>, name: &String| match held {
        Some(Value::Array(entries)) => {
            let key = Key::from_php_string(name.clone().into_bytes());
            let found = entries.into_iter().find(|(known, _)| *known == key);
            found.map(|(_, value)| value)
        }
        _ => None,
    };
    match path.iter().fold(Some(styles.clone()), step) {
        Some(found) if !path.is_empty() => found,
        _ => styles,
    }
}

#[cfg(test)]
mod tests;
