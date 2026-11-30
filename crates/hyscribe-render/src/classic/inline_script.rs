// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_print_inline_script_tag()`: a script tag as the HTML API builds it,
//! for JavaScript and JSON; other script types are not ported.

use hyscribe_html::{Attribute, TagProcessor};
use hyscribe_model::hooks::apply_filters;
use hyscribe_phpser::Value;

use super::Unserved;
use super::tags::key_name;

/// The `type` values the HTML API takes for JavaScript, and JSON's.
const SCRIPT_TYPES: [&[u8]; 21] = [
    b"application/ecmascript",
    b"application/javascript",
    b"application/x-ecmascript",
    b"application/x-javascript",
    b"text/ecmascript",
    b"text/javascript",
    b"text/javascript1.0",
    b"text/javascript1.1",
    b"text/javascript1.2",
    b"text/javascript1.3",
    b"text/javascript1.4",
    b"text/javascript1.5",
    b"text/jscript",
    b"text/livescript",
    b"text/x-ecmascript",
    b"text/x-javascript",
    b"module",
    b"importmap",
    b"speculationrules",
    b"application/json",
    b"text/json",
];

/// `wp_get_inline_script_tag( $data, $attributes )`, its attributes through
/// `wp_inline_script_attributes`.
pub(super) fn inline_script_tag(
    data: &[u8],
    attributes: Option<&Value>,
) -> Result<Vec<u8>, Unserved> {
    let data = [&b"\n"[..], trim(data, b"\n\r "), b"\n"].concat();
    let given = attributes.cloned().unwrap_or(Value::Array(Vec::new()));
    let Value::Array(attributes) = apply_filters("wp_inline_script_attributes", given, &[&data])
    else {
        return Err(Unserved);
    };
    let mut tag = TagProcessor::new(b"<script></script>");
    tag.next_tag(None, None);
    for (key, value) in &attributes {
        let name = key_name(key);
        // A name given again in another case is the first one's.
        if tag.get_attribute(name).is_some() {
            continue;
        }
        match value {
            Value::Bool(true) | Value::Null => tag.set_boolean_attribute(name),
            // `set_attribute( $name, false )` of a name not there sets nothing.
            Value::Bool(false) => false,
            Value::String(_) | Value::Int(_) => tag.set_attribute(name, &value.to_php_string()),
            _ => return Err(Unserved),
        };
    }
    if !javascript(&mut tag) {
        return Err(Unserved);
    }
    let html = tag.get_updated_html();
    let open = html.len() - b"</script>".len();
    let text = escape_script_contents(&data);
    Ok([html.get(..open).unwrap_or_default(), &text, b"</script>\n"].concat())
}

/// `get_script_content_type()` is `javascript` or `json`.
fn javascript(tag: &mut TagProcessor) -> bool {
    let value = |attribute| match attribute {
        Some(Attribute::Value(value)) => Some(value),
        Some(Attribute::True) => Some(Vec::new()),
        None => None,
    };
    let kind = match (
        value(tag.get_attribute(b"type")),
        value(tag.get_attribute(b"language")),
    ) {
        (Some(kind), _) if kind.is_empty() => return true,
        (None, None) => return true,
        (None, Some(language)) if language.is_empty() => return true,
        (Some(kind), _) => trim(&kind, b" \t\x0c\r\n").to_ascii_lowercase(),
        (None, Some(language)) => [&b"text/"[..], &language].concat().to_ascii_lowercase(),
    };
    SCRIPT_TYPES.contains(&kind.as_slice())
}

/// `escape_javascript_script_contents()`: the `s` of each `<script` and
/// `</script` that would open or close a tag, as a Unicode escape.
fn escape_script_contents(code: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(code.len());
    let mut at = 0;
    while let Some(&byte) = code.get(at) {
        out.push(byte);
        at += 1;
        if byte != b'<' {
            continue;
        }
        if code.get(at) == Some(&b'/') {
            out.push(b'/');
            at += 1;
        }
        let named = code
            .get(at..at + 6)
            .is_some_and(|name| name.eq_ignore_ascii_case(b"script"));
        let ends = code
            .get(at + 6)
            .is_some_and(|b| b" \t\x0c\r\n/>".contains(b));
        if named && ends {
            let escape: &[u8] = if code.get(at) == Some(&b's') {
                b"\\u0073"
            } else {
                b"\\u0053"
            };
            out.extend_from_slice(escape);
            at += 1;
        }
    }
    out
}

/// PHP's `trim( $text, $bytes )`.
fn trim<'t>(text: &'t [u8], bytes: &[u8]) -> &'t [u8] {
    let start = text.iter().position(|b| !bytes.contains(b));
    let start = start.unwrap_or(text.len());
    let end = text.iter().rposition(|b| !bytes.contains(b));
    text.get(start..end.map_or(start, |at| at + 1))
        .unwrap_or_default()
}
