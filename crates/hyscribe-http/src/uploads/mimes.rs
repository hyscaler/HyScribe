// SPDX-License-Identifier: AGPL-3.0-or-later

//! `upload_mimes` and `wp_check_filetype_and_ext` over an upload's type
//! (ADR 0034). An extension may take types out of the table and put back
//! the types of [`ADDABLE`] only, and may refuse a file the check let
//! through, never let one through that it refused: so a filter narrows what
//! an upload may be and widens it by nothing the host cannot check from the
//! file's own bytes. A type outside the list, a changed type and a changed
//! extension are left out of what the filter answered, and SVG is not on the
//! list: a vector picture is a page that runs script, and only a sanitizer
//! the host runs could make one safe to serve from the site's own origin.

use hyscribe_image::upload::{Checked, Mimes, allowed_mimes, wp_check_filetype_and_ext_in};
use hyscribe_model::hooks::{apply_filters_among_with, has_filter};
use hyscribe_phpser::{Key, Value};

use crate::uploads::Refused;

/// The types an `upload_mimes` filter may add to the table: those whose
/// bytes `wp_check_filetype_and_ext()` can check against the type, which
/// are not in WordPress's own table. A file named for one is let through
/// only when its bytes are that type's.
pub(crate) const ADDABLE: [(&str, &str); 1] = [("epub", "application/epub+zip")];

/// The table of `Value` pairs `upload_mimes` is given.
fn table_value(table: &Mimes) -> Value {
    let text = |value: &str| Value::String(value.as_bytes().to_vec());
    Value::Array(
        table
            .iter()
            .map(|(pattern, mime)| (Key::String(pattern.as_bytes().to_vec()), text(mime)))
            .collect(),
    )
}

/// `get_allowed_mime_types()` after `upload_mimes`: the table WordPress
/// gives a user with or without `unfiltered_html`, less what the extensions
/// took out and plus what they added from [`ADDABLE`].
pub(crate) fn allowed(unfiltered_html: bool) -> Mimes {
    let table = allowed_mimes(unfiltered_html);
    if !has_filter("upload_mimes") {
        return table;
    }
    let answered = apply_filters_among_with(
        "upload_mimes",
        table_value(&table),
        || vec![Value::Null],
        Vec::new(),
    );
    // The hook keeps its value an array: an answer of another type is dropped.
    let entries = answered.as_array().unwrap_or_default();
    let mut kept: Mimes = Vec::new();
    for (key, value) in entries {
        let (Key::String(key), Some(value)) = (key, value.as_bytes()) else {
            continue;
        };
        let given = (std::str::from_utf8(key), std::str::from_utf8(value));
        let (Ok(key), Ok(value)) = given else {
            continue;
        };
        let found = table
            .iter()
            .chain(ADDABLE.iter())
            .find(|pair| **pair == (key, value));
        if let Some(pair) = found
            && !kept.contains(pair)
        {
            kept.push(*pair);
        }
    }
    kept
}

/// `wp_check_filetype_and_ext( '', $filename )` of the upload `bytes` over
/// the table [`allowed`] gives, then the `wp_check_filetype_and_ext` filter:
/// the extension and type it let through stand only if the filter answers
/// them as they were (anything else it answers, `false` or an empty
/// extension or type refusing the file, leaves nothing changed but the
/// refusal).
pub(crate) fn checked(bytes: &[u8], name: &str, unfiltered_html: bool) -> Result<Checked, Refused> {
    let table = allowed(unfiltered_html);
    let mut checked =
        wp_check_filetype_and_ext_in(bytes, name, &table).map_err(|_| Refused::Unported)?;
    let Some((ext, mime)) = checked.ext_type.clone() else {
        return Ok(checked);
    };
    if !has_filter("wp_check_filetype_and_ext") {
        return Ok(checked);
    }
    let text = |value: &str| Value::String(value.as_bytes().to_vec());
    let field = |name: &str, value: Value| (Key::String(name.as_bytes().to_vec()), value);
    let given = Value::Array(vec![
        field("ext", text(&ext)),
        field("type", text(mime)),
        field(
            "proper_filename",
            checked
                .proper_filename
                .as_deref()
                .map_or(Value::Bool(false), text),
        ),
    ]);
    let args = || {
        vec![
            text(""),
            text(name),
            table_value(&table),
            Value::Bool(false),
        ]
    };
    let answered = apply_filters_among_with("wp_check_filetype_and_ext", given, args, Vec::new());
    let read = |key: &str| {
        let found = answered.as_array().and_then(|entries| {
            entries
                .iter()
                .find(|(name, _)| *name == Key::String(key.as_bytes().to_vec()))
        });
        found.map(|(_, value)| value.clone())
    };
    let refused = |value: Option<Value>| {
        value.is_none_or(|value| {
            matches!(value, Value::Bool(false) | Value::Null)
                || value.as_bytes().is_some_and(<[u8]>::is_empty)
        })
    };
    if refused(read("ext")) || refused(read("type")) {
        checked.ext_type = None;
        checked.proper_filename = None;
    }
    Ok(checked)
}

#[cfg(test)]
mod tests;
