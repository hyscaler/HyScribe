// SPDX-License-Identifier: AGPL-3.0-or-later

//! The text helpers a template or a plugin calls by name: `wp_trim_words()`,
//! `wpautop()`, `is_email()` and `number_format_i18n()`, which read no page.
//! The site's language is English, so a words count is a count of words.

use hyscribe_model::hooks::apply_filters;
use hyscribe_phpser::Value;

use super::Unserved;
use crate::autop::wpautop;
use crate::core_blocks::number_format;
use crate::excerpt::wp_trim_words;
use crate::formatting::is_email;

/// The names [`text_tag`] answers.
pub const TEXT_TAGS: [&str; 4] = ["wp_trim_words", "wpautop", "is_email", "number_format_i18n"];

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
            if decimals > MAX_DECIMALS {
                return Some(Err(Unserved));
            }
            integer(number).map(|number| {
                let mut formatted = number_format(number);
                if decimals > 0 {
                    formatted.push('.');
                    formatted.push_str(&"0".repeat(decimals as usize));
                }
                let args: [&dyn std::any::Any; 2] = [&number, &decimals];
                let formatted = formatted.into_bytes();
                Value::String(apply_filters("number_format_i18n", formatted, &args))
            })
        }
        _ if TEXT_TAGS.contains(&name) => Err(Unserved),
        _ => return None,
    };
    Some(answer)
}

/// The zeros `number_format_i18n()` prints after a whole number at most.
const MAX_DECIMALS: u64 = 500;

/// The whole number a value is, for `number_format()`; a float, or text that
/// is not a whole number, is not served.
fn integer(number: &Value) -> Result<i64, Unserved> {
    match number {
        Value::Int(number) => Ok(*number),
        Value::Bool(flag) => Ok(i64::from(*flag)),
        Value::Null => Ok(0),
        Value::String(text) => {
            let digits = text.strip_prefix(b"-").unwrap_or(text);
            let whole = !digits.is_empty() && digits.iter().all(u8::is_ascii_digit);
            match (whole, std::str::from_utf8(text).map(str::parse::<i64>)) {
                (true, Ok(Ok(number))) => Ok(number),
                _ => Err(Unserved),
            }
        }
        _ => Err(Unserved),
    }
}
