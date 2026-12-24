// SPDX-License-Identifier: AGPL-3.0-or-later

//! The text helpers a template or a plugin calls by name: `wp_trim_words()`,
//! `wpautop()`, `is_email()`, `number_format_i18n()` and
//! `wp_kses_allowed_html()`, which read no page.
//! The site's language is English, so a words count is a count of words.

use hyscribe_model::hooks::apply_filters;
use hyscribe_phpser::Value;

use super::Unserved;
use crate::autop::wpautop;
use crate::core_blocks::number_format;
use crate::excerpt::wp_trim_words;
use crate::formatting::is_email;
use crate::kses::wp_kses_allowed_html;

/// The names [`text_tag`] answers.
pub const TEXT_TAGS: [&str; 5] = [
    "wp_trim_words",
    "wpautop",
    "is_email",
    "number_format_i18n",
    "wp_kses_allowed_html",
];

/// `name( ...$args )` of [`TEXT_TAGS`]; none for another name. A text that is
/// not a string, or arguments PHP would fail on, are not served.
pub fn text_tag(name: &str, args: &[Value]) -> Option<Result<Value, Unserved>> {
    let answer = match (name, args) {
        ("wp_trim_words", [Value::String(text), rest @ ..]) if rest.len() < 3 => {
            let num = rest.first().map_or(55, Value::to_int);
            let more = match rest.get(1) {
                None | Some(Value::Null) => b"&hellip;".to_vec(),
                Some(more) => more.to_php_string(),
            };
            let trimmed = wp_trim_words(text, num, &more);
            let args: [&dyn std::any::Any; 3] = [&num, &more, text];
            Ok(Value::String(apply_filters(
                "wp_trim_words",
                trimmed,
                &args,
            )))
        }
        ("wpautop", [Value::String(text)] | [Value::String(text), _]) => {
            let br = args.get(1).is_none_or(|br| !br.is_empty());
            Ok(Value::String(wpautop(text, br)))
        }
        ("is_email", [Value::String(email)] | [Value::String(email), _]) => {
            let args: [&dyn std::any::Any; 2] = [email, &""];
            Ok(match is_email(email) {
                true => Value::String(apply_filters("is_email", email.clone(), &args)),
                false => Value::Bool(false),
            })
        }
        ("number_format_i18n", [number] | [number, _]) => {
            let decimals = args.get(1).map_or(0, |d| d.to_int().unsigned_abs());
            // Cap what a template can ask for, as `number_format()` of a double
            // has no digits to give past these.
            let decimals = usize::try_from(decimals).map_or(0, |d| d.min(MAX_DECIMALS));
            formatted(number, decimals).map(|formatted| {
                let args: [&dyn std::any::Any; 2] = [number, &(decimals as u64)];
                Value::String(apply_filters(
                    "number_format_i18n",
                    formatted.into_bytes(),
                    &args,
                ))
            })
        }
        ("wp_kses_allowed_html", [] | [_]) => Ok(wp_kses_allowed_html(
            args.first().unwrap_or(&Value::String(Vec::new())),
        )),
        _ if TEXT_TAGS.contains(&name) => Err(Unserved),
        _ => return None,
    };
    Some(answer)
}

/// The most decimals `number_format_i18n()` is asked for here.
const MAX_DECIMALS: usize = 20;

/// `number_format( $number, $decimals )` with English separators. A whole
/// number is exact; a float, or a numeric string that is not whole, rounds
/// half away from zero on its shortest decimal form. Text that is no number,
/// an array or a float without digits (infinity, NaN) is not served.
fn formatted(number: &Value, decimals: usize) -> Result<String, Unserved> {
    let whole = match number {
        Value::Int(number) => Some(i128::from(*number)),
        Value::Bool(flag) => Some(i128::from(*flag)),
        Value::Null => Some(0),
        Value::String(text) => std::str::from_utf8(text)
            .ok()
            .filter(|text| {
                !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit() || b == b'-')
            })
            .and_then(|text| text.parse::<i64>().ok())
            .map(i128::from),
        _ => None,
    };
    if let Some(whole) = whole {
        let mut formatted = number_format(whole);
        if decimals > 0 {
            formatted.push('.');
            formatted.push_str(&"0".repeat(decimals));
        }
        return Ok(formatted);
    }
    let float = match number {
        Value::Float(float) => float.to_f64(),
        Value::String(text) => numeric(text).ok_or(Unserved)?,
        _ => return Err(Unserved),
    };
    if !float.is_finite() {
        return Err(Unserved);
    }
    Ok(round_half_up(float, decimals))
}

/// A numeric string as PHP reads it: digits with a point and an exponent.
fn numeric(text: &[u8]) -> Option<f64> {
    let text = std::str::from_utf8(text).ok()?;
    let plain = text
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-'));
    let digits = text.bytes().any(|b| b.is_ascii_digit());
    (plain && digits).then(|| text.parse().ok()).flatten()
}

/// `number_format()` of a finite double: its shortest decimal form rounded
/// half away from zero to `decimals` places, thousands set off by commas.
fn round_half_up(float: f64, decimals: usize) -> String {
    let shown = format!("{}", float.abs());
    let (whole, fraction) = shown.split_once('.').unwrap_or((&shown, ""));
    let mut digits: Vec<u8> = whole.bytes().map(|b| b - b'0').collect();
    let fraction = fraction
        .bytes()
        .map(|b| b - b'0')
        .chain(std::iter::repeat(0));
    digits.extend(fraction.clone().take(decimals));
    if fraction.clone().nth(decimals).is_some_and(|next| next >= 5) {
        let carried = digits.iter_mut().rev().find_map(|digit| match *digit {
            9 => {
                *digit = 0;
                None
            }
            _ => {
                *digit += 1;
                Some(())
            }
        });
        if carried.is_none() {
            digits.insert(0, 1);
        }
    }
    let (whole, fraction) = digits.split_at(digits.len() - decimals);
    let negative = float < 0.0 && digits.iter().any(|digit| *digit != 0);
    let mut out = String::from(if negative { "-" } else { "" });
    for (at, digit) in whole.iter().enumerate() {
        if at > 0 && (whole.len() - at) % 3 == 0 {
            out.push(',');
        }
        out.push(char::from(b'0' + digit));
    }
    if decimals > 0 {
        out.push('.');
        out.extend(fraction.iter().map(|digit| char::from(b'0' + digit)));
    }
    out
}
