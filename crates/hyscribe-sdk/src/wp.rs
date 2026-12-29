// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The helpers plugins call constantly (SDK 0.8). `absint()` and
//! `sanitize_key()` run in the component, written for the SDK and checked
//! against PHP's answers; the others are the host's own ports, as the SDK
//! cannot carry their code. `wp_json_encode()` is [`crate::json`].

use alloc::string::String;
use alloc::vec::Vec;

use crate::{SdkError, Value, context};

/// `absint( $maybeint )`: `abs( (int) $maybeint )`, a string read as PHP
/// casts a numeric prefix, saturating where PHP's integer would overflow.
pub fn absint(value: &Value) -> u64 {
    match value {
        Value::Int(n) => n.unsigned_abs(),
        Value::Float(f) => int_of_float(*f),
        Value::Bool(true) => 1,
        Value::Text(text) => int_of_text(text),
        _ => 0,
    }
}

/// A float's magnitude cast to an integer, toward zero; none for one that
/// is not finite, as PHP casts it.
fn int_of_float(f: f64) -> u64 {
    let magnitude = f.max(-f);
    match f.is_finite() {
        true => magnitude.min(i64::MAX as f64) as u64,
        false => 0,
    }
}

/// `(int) $text`'s magnitude: leading white space, a sign, digits, and a
/// fraction or an exponent read as a float.
fn int_of_text(text: &str) -> u64 {
    let text = text.trim_start_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    let digits = unsigned.bytes().take_while(u8::is_ascii_digit).count();
    let rest = unsigned.get(digits..).unwrap_or_default();
    let fraction = rest.strip_prefix('.').map_or(0, |rest| {
        rest.bytes().take_while(u8::is_ascii_digit).count()
    });
    let mantissa = digits
        + if rest.starts_with('.') {
            1 + fraction
        } else {
            0
        };
    let after = unsigned.get(mantissa..).unwrap_or_default();
    let exponent = after.strip_prefix(['e', 'E']).map_or(0, |exp| {
        let unsigned = exp.strip_prefix(['+', '-']).unwrap_or(exp);
        let count = unsigned.bytes().take_while(u8::is_ascii_digit).count();
        match count {
            0 => 0,
            count => 1 + exp.len() - unsigned.len() + count,
        }
    });
    if digits + fraction == 0 {
        return 0;
    }
    let number = unsigned.get(..mantissa + exponent).unwrap_or_default();
    match mantissa + exponent > digits {
        true => int_of_float(number.parse().unwrap_or(0.0)),
        false => number
            .parse::<u64>()
            .map_or(i64::MAX as u64, |n| n.min(i64::MAX as u64)),
    }
}

/// `sanitize_key( $key )`: lower case ASCII letters, digits, `_` and `-`.
pub fn sanitize_key(key: &str) -> String {
    let kept = key.chars().map(|c| c.to_ascii_lowercase());
    kept.filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-'))
        .collect()
}

/// The host's answer of `name` over `text`.
fn host(name: &str, args: &[Value]) -> Result<String, SdkError> {
    crate::format::text(context::get(name, args))
}

/// `sanitize_text_field( $str )`, the host's.
pub fn sanitize_text_field(text: &str) -> Result<String, SdkError> {
    host("sanitize_text_field", &[Value::from(text)])
}

/// `sanitize_email( $email )`, the host's.
pub fn sanitize_email(email: &str) -> Result<String, SdkError> {
    host("sanitize_email", &[Value::from(email)])
}

/// `sanitize_title( $title )`, the host's: a slug, as it is saved.
pub fn sanitize_title(title: &str) -> Result<String, SdkError> {
    sanitize_title_as(title, "", "save")
}

/// `sanitize_title( $title, $fallback_title, $context )`, the host's.
pub fn sanitize_title_as(title: &str, fallback: &str, context: &str) -> Result<String, SdkError> {
    let slug = host(
        "sanitize_title",
        &[Value::from(title), Value::from(context)],
    )?;
    Ok(match slug.is_empty() {
        true => fallback.into(),
        false => slug,
    })
}

/// `remove_accents( $text )`, the host's.
pub fn remove_accents(text: &str) -> Result<String, SdkError> {
    host("remove_accents", &[Value::from(text)])
}

/// `sanitize_user( $username, $strict )`, the host's.
pub fn sanitize_user(username: &str, strict: bool) -> Result<String, SdkError> {
    match strict {
        true => host("sanitize_user", &[Value::from(username), Value::Bool(true)]),
        false => host("sanitize_user", &[Value::from(username)]),
    }
}

/// `wp_privacy_anonymize_data( $type, $data )`, the host's: what an eraser
/// keeps in the place of an `email`, `url`, `ip`, `date`, `text` or
/// `longtext`.
pub fn wp_privacy_anonymize_data(kind: &str, data: &str) -> Result<String, SdkError> {
    host(
        "wp_privacy_anonymize_data",
        &[Value::from(kind), Value::from(data)],
    )
}

/// `esc_js( $text )`, the host's.
pub fn esc_js(text: &str) -> Result<String, SdkError> {
    host("esc_js", &[Value::from(text)])
}

/// `wp_kses_post( $data )`, the host's.
pub fn wp_kses_post(data: &str) -> Result<String, SdkError> {
    host("wp_kses_post", &[Value::from(data)])
}

/// `wp_kses( $data, $allowed_html )`, the host's, `allowed_html` a JSON
/// object of tags, each an object of its attributes (`{"a":{"href":true}}`).
pub fn wp_kses(data: &str, allowed_html: &str) -> Result<String, SdkError> {
    host("wp_kses", &[Value::from(data), Value::from(allowed_html)])
}

fn nonce_for(action: &str) -> Result<String, SdkError> {
    let nonce = crate::auth::create_nonce(action);
    if nonce.is_empty() {
        return Err(SdkError::Denied("the host refused the nonce".into()));
    }
    Ok(nonce)
}

/// `wp_nonce_url( $actionurl, $action, $name )`: the URL with the current
/// user's nonce, escaped for HTML as PHP's is.
pub fn wp_nonce_url(url: &str, action: &str, name: &str) -> Result<String, SdkError> {
    let nonce = nonce_for(action)?;
    let url = url.replace("&amp;", "&");
    let url = add_query_arg(&[(name, Some(&nonce))], &url)?;
    Ok(crate::format::esc_html(&url))
}

/// `wp_nonce_field( $action, $name, $referer, false )`: the hidden field of
/// the current user's nonce, then with `referer` [`wp_referer_field`]'s.
pub fn wp_nonce_field(action: &str, name: &str, referer: bool) -> Result<String, SdkError> {
    let nonce = nonce_for(action)?;
    let name = crate::format::esc_attr(name);
    let field =
        alloc::format!("<input type=\"hidden\" id=\"{name}\" name=\"{name}\" value=\"{nonce}\" />");
    match referer {
        true => Ok(field + &wp_referer_field()?),
        false => Ok(field),
    }
}

/// `wp_referer_field( false )`: the request's own address, as
/// `$_SERVER['REQUEST_URI']` holds it, in a hidden field (SDK 0.8).
pub fn wp_referer_field() -> Result<String, SdkError> {
    let uri = crate::superglobals::server("REQUEST_URI")?.unwrap_or_default();
    let uri = remove_query_arg(&["_wp_http_referer"], &String::from_utf8_lossy(&uri))?;
    let url = crate::format::esc_url(&uri, None)?;
    Ok(alloc::format!(
        "<input type=\"hidden\" name=\"_wp_http_referer\" value=\"{url}\" />"
    ))
}

/// `check_admin_referer( $action, $query_arg )`'s check: 1 or 2 as
/// `wp_verify_nonce()` answers `$_REQUEST[ $query_arg ]`, none for a bad
/// one, where PHP would die; the caller answers as `wp_nonce_ays()` would.
pub fn check_admin_referer(action: &str, query_arg: &str) -> Result<Option<u8>, SdkError> {
    match context::get(
        "check_admin_referer",
        &[Value::from(action), Value::from(query_arg)],
    )? {
        Value::Int(tick @ 1..=2) => Ok(u8::try_from(tick).ok()),
        _ => Ok(None),
    }
}

/// `add_query_arg( $args, $uri )`: each key with its value, or none to take
/// it out.
pub fn add_query_arg(args: &[(&str, Option<&str>)], uri: &str) -> Result<String, SdkError> {
    let pairs: Vec<String> = args
        .iter()
        .map(|(key, value)| {
            let value = value.map_or("false".into(), crate::json::string);
            alloc::format!("{}:{value}", crate::json::string(key))
        })
        .collect();
    let pairs = Value::Json(alloc::format!("{{{}}}", pairs.join(",")));
    host("add_query_arg", &[pairs, Value::from(uri)])
}

/// `remove_query_arg( $keys, $uri )`.
pub fn remove_query_arg(keys: &[&str], uri: &str) -> Result<String, SdkError> {
    let keys: Vec<String> = keys.iter().map(|key| crate::json::string(key)).collect();
    let keys = Value::Json(alloc::format!("[{}]", keys.join(",")));
    host("remove_query_arg", &[keys, Value::from(uri)])
}
