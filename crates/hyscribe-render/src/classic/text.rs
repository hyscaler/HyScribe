// SPDX-License-Identifier: AGPL-3.0-or-later

//! The text helpers a template or a plugin calls by name: `wp_trim_words()`,
//! `wpautop()`, `wptexturize()`, `is_email()`, `number_format_i18n()` and
//! `wp_kses_allowed_html()`, which read no page.
//! The site's language is English, so a words count is a count of words.

use hyscribe_model::hooks::apply_filters;
use hyscribe_phpser::Value;

use super::Unserved;
use crate::autop::wpautop;
use crate::core_blocks::number_format;
use crate::excerpt::wp_trim_words;
use crate::formatting::{is_email, wptexturize};
use crate::kses::wp_kses_allowed_html;
use crate::shortcodes::Tags;

/// The names [`text_tag`] answers.
pub const TEXT_TAGS: [&str; 6] = [
    "wp_trim_words",
    "wpautop",
    "wptexturize",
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
        ("wptexturize", [Value::String(text)]) => {
            Ok(Value::String(wptexturize(text, &Tags::now().all())))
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
            // Cap what a template can ask for; PHP prints more places than these.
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
            .and_then(|text| spaceless(text).parse::<i64>().ok())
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

/// A numeric string without the white space PHP allows around it.
fn spaceless(text: &str) -> &str {
    text.trim_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c'])
}

/// A numeric string as PHP reads it: digits with a point and an exponent.
fn numeric(text: &[u8]) -> Option<f64> {
    let text = spaceless(std::str::from_utf8(text).ok()?);
    let plain = text
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-'));
    let digits = text.bytes().any(|b| b.is_ascii_digit());
    (plain && digits).then(|| text.parse().ok()).flatten()
}

/// `number_format()` of a finite double: its shortest decimal form rounded
/// half away from zero to `decimals` places, which gives the double whose own
/// digits are printed, thousands set off by commas.
fn round_half_up(float: f64, decimals: usize) -> String {
    let shown = format!("{}", float.abs());
    let (whole, fraction) = shown.split_once('.').unwrap_or((&shown, ""));
    let rounded = match fraction.split_at_checked(decimals) {
        Some((kept, rest)) if !rest.is_empty() => {
            // A double with a fraction has at most 17 digits.
            let digits: u64 = format!("{whole}{kept}").parse().unwrap_or_default();
            let up = u64::from(rest.starts_with(['5', '6', '7', '8', '9']));
            let scaled = format!("{}e-{decimals}", digits + up);
            scaled.parse().unwrap_or_default()
        }
        _ => float.abs(),
    };
    let digits = format!("{rounded:.decimals$}");
    let (whole, fraction) = digits.split_at(digits.find('.').unwrap_or(digits.len()));
    let mut out = String::from(if float < 0.0 && rounded > 0.0 {
        "-"
    } else {
        ""
    });
    for (at, digit) in whole.char_indices() {
        if at > 0 && (whole.len() - at) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    out + fraction
}
