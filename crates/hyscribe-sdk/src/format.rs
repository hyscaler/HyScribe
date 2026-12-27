// SPDX-License-Identifier: Apache-2.0 OR MIT

//! WordPress's escaping and text functions (SDK 0.6). `esc_html()` and
//! `esc_attr()` run inside the component, written for the SDK and checked
//! against PHP's answers (ADR 0023); the others are the host's, as the
//! SDK cannot carry its code, and those reading the site answer on a page
//! view only (ADR 0022's 0.6 amendment). Neither escaping fires its filter.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::{SdkError, Value, context};

/// `esc_html( $text )`, inside the component: `<`, `>`, `"` and `'` as entities,
/// and `&` as `&amp;` unless it starts an entity WordPress allows, which
/// is kept, a numeric one written in its normal form.
pub fn esc_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(['&', '<', '>', '"', '\'']) {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        // What was found is one ASCII byte.
        let (found, after) = from.split_at(1);
        rest = match found {
            "&" => {
                let (entity, after) = entity(after);
                out.push_str(&entity);
                after
            }
            "<" => after_pushing(&mut out, "&lt;", after),
            ">" => after_pushing(&mut out, "&gt;", after),
            "\"" => after_pushing(&mut out, "&quot;", after),
            _ => after_pushing(&mut out, "&#039;", after),
        };
    }
    out.push_str(rest);
    out
}

/// `rest` after `entity` is pushed to `out`.
fn after_pushing<'a>(out: &mut String, entity: &str, rest: &'a str) -> &'a str {
    out.push_str(entity);
    rest
}

/// The entity an `&` followed by `after` starts, written as it is
/// printed, and what follows it; `&amp;` and `after` when it starts none.
fn entity(after: &str) -> (String, &str) {
    let ampersand = || (String::from("&amp;"), after);
    let Some((body, rest)) = after.split_once(';') else {
        return ampersand();
    };
    if let Some(number) = body.strip_prefix('#') {
        let (hex, digits) = match number.strip_prefix(['x', 'X']) {
            Some(digits) => (true, digits),
            None => (false, number),
        };
        // Leading zeros, then one to seven decimal or six hex digits, the
        // first of them not a zero.
        let kept = digits.trim_start_matches('0');
        let (radix, longest) = if hex { (16, 6) } else { (10, 7) };
        let shape = kept.chars().all(|c| c.is_digit(radix)) && (1..=longest).contains(&kept.len());
        let Some(code) = u32::from_str_radix(kept, radix).ok().filter(|_| shape) else {
            return ampersand();
        };
        return match (valid_unicode(code), hex) {
            (true, true) => (format!("&#x{kept};"), rest),
            (true, false) => (format!("&#{kept:0>3};"), rest),
            (false, true) => (format!("&amp;#x{digits};"), rest),
            (false, false) => (format!("&amp;#{digits};"), rest),
        };
    }
    // `&apos;` is allowed but is not HTML 4.01's, so it is encoded again.
    if body == "apos" {
        (String::from("&amp;apos;"), rest)
    } else if ENTITY_NAMES.contains(&body) {
        (format!("&{body};"), rest)
    } else {
        ampersand()
    }
}

/// A character XML allows: no surrogate, U+FFFE or U+FFFF.
fn valid_unicode(code: u32) -> bool {
    matches!(code, 0x9 | 0xA | 0xD | 0x20..=0xD7FF | 0xE000..=0xFFFD | 0x10000..=0x10FFFF)
}

/// The named entities of HTML 4.01.
const ENTITY_NAMES: [&str; 252] = [
    "nbsp", "iexcl", "cent", "pound", "curren", "yen", "brvbar", "sect", "uml", "copy", "ordf",
    "laquo", "not", "shy", "reg", "macr", "deg", "plusmn", "acute", "micro", "para", "middot",
    "cedil", "ordm", "raquo", "iquest", "Agrave", "Aacute", "Acirc", "Atilde", "Auml", "Aring",
    "AElig", "Ccedil", "Egrave", "Eacute", "Ecirc", "Euml", "Igrave", "Iacute", "Icirc", "Iuml",
    "ETH", "Ntilde", "Ograve", "Oacute", "Ocirc", "Otilde", "Ouml", "times", "Oslash", "Ugrave",
    "Uacute", "Ucirc", "Uuml", "Yacute", "THORN", "szlig", "agrave", "aacute", "acirc", "atilde",
    "auml", "aring", "aelig", "ccedil", "egrave", "eacute", "ecirc", "euml", "igrave", "iacute",
    "icirc", "iuml", "eth", "ntilde", "ograve", "oacute", "ocirc", "otilde", "ouml", "divide",
    "oslash", "ugrave", "uacute", "ucirc", "uuml", "yacute", "thorn", "yuml", "quot", "amp", "lt",
    "gt", "OElig", "oelig", "Scaron", "scaron", "Yuml", "circ", "tilde", "ensp", "emsp", "thinsp",
    "zwnj", "zwj", "lrm", "rlm", "ndash", "mdash", "lsquo", "rsquo", "sbquo", "ldquo", "rdquo",
    "bdquo", "dagger", "Dagger", "permil", "lsaquo", "rsaquo", "euro", "fnof", "Alpha", "Beta",
    "Gamma", "Delta", "Epsilon", "Zeta", "Eta", "Theta", "Iota", "Kappa", "Lambda", "Mu", "Nu",
    "Xi", "Omicron", "Pi", "Rho", "Sigma", "Tau", "Upsilon", "Phi", "Chi", "Psi", "Omega", "alpha",
    "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta", "iota", "kappa", "lambda", "mu",
    "nu", "xi", "omicron", "pi", "rho", "sigmaf", "sigma", "tau", "upsilon", "phi", "chi", "psi",
    "omega", "thetasym", "upsih", "piv", "bull", "hellip", "prime", "Prime", "oline", "frasl",
    "weierp", "image", "real", "trade", "alefsym", "larr", "uarr", "rarr", "darr", "harr", "crarr",
    "lArr", "uArr", "rArr", "dArr", "hArr", "forall", "part", "exist", "empty", "nabla", "isin",
    "notin", "ni", "prod", "sum", "minus", "lowast", "radic", "prop", "infin", "ang", "and", "or",
    "cap", "cup", "int", "sim", "cong", "asymp", "ne", "equiv", "le", "ge", "sub", "sup", "nsub",
    "sube", "supe", "oplus", "otimes", "perp", "sdot", "lceil", "rceil", "lfloor", "rfloor",
    "lang", "rang", "loz", "spades", "clubs", "hearts", "diams", "sup1", "sup2", "sup3", "frac14",
    "frac12", "frac34", "there4",
];

/// `esc_attr( $text )`: the same escaping as [`esc_html`].
pub fn esc_attr(text: &str) -> String {
    esc_html(text)
}

/// What a host function answered, as text.
pub(crate) fn text(answer: Result<Value, SdkError>) -> Result<String, SdkError> {
    match answer? {
        Value::Text(text) => Ok(text),
        other => Err(SdkError::Failed(format!("{other:?} is not text"))),
    }
}

/// `esc_url( $url, $protocols )`, the host's: `None` for the allowed
/// protocols, `wp_allowed_protocols()`.
pub fn esc_url(url: &str, protocols: Option<&[&str]>) -> Result<String, SdkError> {
    escaped("esc_url", url, protocols)
}

/// `esc_url_raw( $url, $protocols )`, the host's: `esc_url()` for storing,
/// which leaves `&` and `'` as they are.
pub fn esc_url_raw(url: &str, protocols: Option<&[&str]>) -> Result<String, SdkError> {
    escaped("esc_url_raw", url, protocols)
}

fn escaped(name: &str, url: &str, protocols: Option<&[&str]>) -> Result<String, SdkError> {
    let mut args = Vec::from([Value::from(url)]);
    if let Some(protocols) = protocols {
        let listed: Vec<String> = protocols.iter().map(|p| crate::json::string(p)).collect();
        args.push(Value::Json(format!("[{}]", listed.join(","))));
    }
    text(context::get(name, &args))
}

/// `wp_strip_all_tags( $text, $remove_breaks )`, the host's.
pub fn wp_strip_all_tags(text_in: &str, remove_breaks: bool) -> Result<String, SdkError> {
    let args = [Value::from(text_in), Value::Bool(remove_breaks)];
    text(context::get("wp_strip_all_tags", &args))
}

/// `wptexturize( $text )`, the host's, in any request: typographic quotes
/// and dashes (SDK 0.10).
pub fn wptexturize(text_in: &str) -> Result<String, SdkError> {
    text(context::get("wptexturize", &[Value::from(text_in)]))
}

/// `make_clickable( $text )`, the host's, in any request (SDK 0.10).
pub fn make_clickable(text_in: &str) -> Result<String, SdkError> {
    text(context::get("make_clickable", &[Value::from(text_in)]))
}

/// `strip_shortcodes( $content )`, the host's, in a request: core's
/// shortcodes and every active extension's.
pub fn strip_shortcodes(content: &str) -> Result<String, SdkError> {
    text(context::get("strip_shortcodes", &[Value::from(content)]))
}

/// `do_shortcode( $content )`, the host's, in a request: core's tags and
/// every active extension's, the caller's own too. A tag of the caller's own
/// runs in a further instance of it, so state kept in memory is not shared
/// with the callback that asks; at most four levels of tags deep run, and
/// a tag past them stays as written. The answer is at most 8 MiB.
pub fn do_shortcode(content: &str) -> Result<String, SdkError> {
    text(context::get("do_shortcode", &[Value::from(content)]))
}

/// `get_the_excerpt( $post )` of a post the extension may read, on a page
/// view, in a REST request and in Ajax.
pub fn get_the_excerpt(post: u64) -> Result<String, SdkError> {
    let id = i64::try_from(post).map_err(|_| SdkError::Invalid(format!("no post {post}")))?;
    text(context::get("get_the_excerpt", &[Value::Int(id)]))
}

/// `wp_hash( $data )`, its `auth` scheme, on a page view, in a REST request
/// and in Ajax.
pub fn wp_hash(data: &str) -> Result<String, SdkError> {
    text(context::get("wp_hash", &[Value::from(data)]))
}

/// `wp_hash( $data, $scheme )` with a scheme of the plugin's own, which the
/// manifest's `[capabilities] hash_schemes` names; in any request.
pub fn wp_hash_scheme(data: &str, scheme: &str) -> Result<String, SdkError> {
    let args = [Value::from(data), Value::from(scheme)];
    text(context::get("wp_hash", &args))
}

/// `hash_hmac( 'sha256', $data, '@' . wp_salt(), true )` (SDK 0.9), under
/// the manifest's `[capabilities] salt_hmac`: the 32 bytes a token is
/// signed with, as WooCommerce signs its cart tokens, the salt never read.
/// At most 8 KiB of `data`, in any request.
pub fn hmac_sha256_salt(data: &str) -> Result<Vec<u8>, SdkError> {
    let hex = text(context::get("hmac_sha256_salt", &[Value::from(data)]))?;
    let digit = |b: &u8| char::from(*b).to_digit(16);
    let byte = |pair: &[u8]| match pair {
        [high, low] => Some(digit(high)? * 16 + digit(low)?),
        _ => None,
    };
    let bytes: Option<Vec<u8>> = hex
        .as_bytes()
        .chunks(2)
        .map(|pair| byte(pair).and_then(|b| u8::try_from(b).ok()))
        .collect();
    bytes.ok_or_else(|| SdkError::Failed(format!("{hex} is not hex")))
}

/// `get_avatar_url( $id_or_email, array( 'size' => $size ) )` of a user id
/// (`Value::Int`) or an email (`Value::Text`), on a page view, in a REST
/// request and in Ajax.
pub fn get_avatar_url(id_or_email: &Value, size: Option<u32>) -> Result<String, SdkError> {
    let mut args = Vec::from([id_or_email.clone()]);
    if let Some(size) = size {
        args.push(Value::Json(format!("{{\"size\":{size}}}")));
    }
    text(context::get("get_avatar_url", &args))
}
