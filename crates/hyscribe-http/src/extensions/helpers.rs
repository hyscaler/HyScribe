// SPDX-License-Identifier: AGPL-3.0-or-later

//! The text functions an extension's `context` asks the host for anywhere
//! in a request (SDK 0.8): HyScribe's own ports, so a port does not carry
//! another copy of them.

use hyscribe_kses::safecss_filter_attr;
use hyscribe_phpser::Value;
use hyscribe_render::formatting::{sanitize_email, sanitize_text_field};
use hyscribe_render::kses::{wp_kses_json, wp_kses_post};

use super::UNSERVED;
use crate::Site;

/// The `context.get` names answered here.
pub(super) const NAMES: &[&str] = &[
    "not_handled_page",
    "sanitize_text_field",
    "sanitize_email",
    "esc_js",
    "wp_kses_post",
    "wp_kses",
    "wp_trim_words",
    "wpautop",
    "wptexturize",
    "make_clickable",
    "is_email",
    "number_format_i18n",
    "wp_kses_allowed_html",
    "safecss_filter_attr",
    "get_block_wrapper_attributes",
];

/// `name( ...$args )` of [`NAMES`], text in and text out; `wp_kses()` takes
/// its allowed list as JSON.
pub(super) fn answer(site: &Site, name: &str, args: &[Value]) -> Result<Value, &'static str> {
    // The page of a request HyScribe does not handle, which no text asks for.
    if matches!((name, args), ("not_handled_page", [])) {
        return Ok(Value::String(crate::not_handled_page()));
    }
    if name == "get_block_wrapper_attributes" {
        return wrapper_attributes(args);
    }
    if let Some(answer) = hyscribe_render::classic::text_tag(name, args) {
        return answer.map_err(|_| UNSERVED);
    }
    let text = match args.first() {
        Some(Value::String(text)) => text.as_slice(),
        _ => return Err(UNSERVED),
    };
    let upload_host = || hyscribe_render::link::host(site.option("siteurl").as_bytes());
    Ok(Value::String(match (name, args) {
        ("sanitize_text_field", [_]) => sanitize_text_field(text),
        ("sanitize_email", [_]) => sanitize_email(text),
        ("esc_js", [_]) => {
            hyscribe_admin::page::esc_js(&String::from_utf8_lossy(text)).into_bytes()
        }
        ("make_clickable", [_]) => {
            let home = site.option("home");
            hyscribe_render::clickable::make_clickable(text, home.as_bytes(), false)
        }
        ("safecss_filter_attr", [_]) => safecss_filter_attr(text),
        ("wp_kses_post", [_]) => wp_kses_post(text, &upload_host()),
        ("wp_kses", [_, Value::String(allowed)]) => wp_kses_json(text, allowed, &upload_host()),
        _ => return Err(UNSERVED),
    }))
}

/// `get_block_wrapper_attributes( $extra_attributes )` of the block whose
/// render callback is running.
fn wrapper_attributes(args: &[Value]) -> Result<Value, &'static str> {
    let extra = match args {
        [] => &[][..],
        [Value::Array(extra)] => extra,
        _ => return Err(UNSERVED),
    };
    let extra: Vec<(String, Value)> = extra
        .iter()
        .map(|(name, value)| {
            let name = String::from_utf8_lossy(&name.to_php_string()).into_owned();
            (name, value.clone())
        })
        .collect();
    let extra: Vec<(&str, Value)> = extra
        .iter()
        .map(|(name, value)| (name.as_str(), value.clone()))
        .collect();
    let attributes = hyscribe_render::supports::rendering_wrapper_attributes(&extra);
    Ok(Value::String(attributes.into_bytes()))
}

#[cfg(test)]
mod tests;
