// SPDX-License-Identifier: AGPL-3.0-or-later

//! `WP_Theme_JSON::resolve_variables()`: the styles of a merged
//! `theme.json` with the values its presets and custom settings give their
//! variables.

use std::collections::HashMap;

use hyscribe_phpser::Value;

/// The values by `var(--name)`.
pub(crate) type Values = HashMap<String, String>;

/// The most bytes read and made in resolving the styles of a site: values
/// that name one another double at each step.
const MAX_WORK: usize = 64 << 20;

/// `convert_variables_to_value( $styles, $values )`; a style past
/// [`MAX_WORK`] keeps its variables.
pub(crate) fn convert(styles: &mut Value, values: &Values) {
    convert_within(styles, values, &mut { MAX_WORK });
}

fn convert_within(styles: &mut Value, values: &Values, left: &mut usize) {
    match styles {
        Value::Array(entries) => {
            for (_, style) in entries.iter_mut() {
                convert_within(style, values, left);
            }
        }
        Value::String(text) => {
            if let Some(made) = resolved(&String::from_utf8_lossy(text), values, left) {
                *text = made.into_bytes();
            }
        }
        _ => {}
    }
}

/// Takes `work` of what is `left`; none where that is less.
fn spend(left: &mut usize, work: usize) -> Option<()> {
    *left = left.checked_sub(work)?;
    Some(())
}

/// `style` with each `var()` replaced as PHP replaces it: everywhere it
/// stands, and its fallback everywhere after it.
fn resolved(style: &str, values: &Values, left: &mut usize) -> Option<String> {
    let mut out = style.to_string();
    for (rule, name, fallback) in variables(style, left)? {
        let value = values.get(&format!("var({name})"));
        let other = values.get(fallback).filter(|_| !fallback.is_empty());
        let named = value.map(|value| (rule, value));
        let other = other.map(|value| (fallback, value));
        for (from, to) in named.into_iter().chain(other) {
            let grown = out.matches(from).count().saturating_mul(to.len());
            spend(left, grown.saturating_add(out.len()))?;
            out = out.replace(from, to);
        }
    }
    Some(out)
}

/// The matches of `/var\(([^),]+)?,?\s?(\S+)?\)/`: the whole, the name and
/// the fallback, which takes all up to the last `)` before a space.
fn variables<'a>(style: &'a str, left: &mut usize) -> Option<Vec<(&'a str, &'a str, &'a str)>> {
    let part = |from: usize, to: usize| style.get(from..to).unwrap_or_default();
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(open) = part(at, style.len()).find("var(").map(|n| at + n) {
        at = open + "var(".len();
        let name = at;
        let Some(length) = part(name, style.len()).find([')', ',']) else {
            break;
        };
        spend(left, length)?;
        let past = name + length;
        for from in starts(style, past) {
            let rest = part(from, style.len());
            let run = part(from, from + rest.find(is_space).unwrap_or(rest.len()));
            spend(left, run.len())?;
            if let Some(close) = run.rfind(')').map(|close| from + close) {
                at = close + 1;
                found.push((part(open, at), part(name, past), part(from, close)));
                break;
            }
        }
    }
    Some(found)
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

#[cfg(test)]
mod tests;
