// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_handle_upload_prefilter` and `wp_handle_sideload_prefilter`
//! (`_wp_handle_upload()`'s `{$action}_prefilter`) over the file as
//! `$_FILES` gives it, and `upload_size_limit` (`wp_max_upload_size()`).

use hyscribe_model::hooks::{apply_filters, apply_filters_among_with, checked};
use hyscribe_phpser::{Key, Value};

use super::{NO_FILE, NOT_CHECKED, Sent, TOO_LARGE};

/// `$_FILES`' messages of the codes of `UPLOAD_ERR_*` that `_wp_handle_upload()`
/// lists, by code; the code 5 and those beyond the list have none.
fn message(code: i64) -> String {
    match code {
        1 => TOO_LARGE,
        2 => "The uploaded file exceeds the MAX_FILE_SIZE directive that was specified in the HTML form.",
        3 => "The uploaded file was only partially uploaded.",
        4 => NO_FILE,
        6 => "Missing a temporary folder.",
        7 => "Failed to write file to disk.",
        8 => "File upload stopped by extension.",
        _ => "",
    }
    .into()
}

/// The code `$_FILES['error']` holds for a message the host gave.
fn code(error: Option<&str>) -> Value {
    match error {
        None => Value::Int(0),
        Some(TOO_LARGE) => Value::Int(1),
        Some(NO_FILE) => Value::Int(4),
        Some(other) => Value::String(other.as_bytes().to_vec()),
    }
}

/// The array of `file` as PHP's `$_FILES` holds it, without a temporary
/// file: the bytes stay with the host.
fn file_array(file: &Sent) -> Value {
    let text = |key: &str, value: &[u8]| (Key::String(key.into()), Value::String(value.to_vec()));
    Value::Array(vec![
        text("name", &file.name),
        text("type", &file.kind),
        text("tmp_name", b""),
        (Key::String(b"error".to_vec()), code(file.error.as_deref())),
        (
            Key::String(b"size".to_vec()),
            Value::Int(i64::try_from(file.bytes.len()).unwrap_or(i64::MAX)),
        ),
    ])
}

/// The error `_wp_handle_upload()` makes of `answer`: a message that is not
/// a number refuses, as does a code above 0; 0, false, null and the empty
/// string let the file through, and a value of another kind changes nothing.
fn error(answer: &Value, kept: Option<String>) -> Option<String> {
    match answer {
        Value::Int(code) => (*code > 0).then(|| message(*code)),
        Value::String(text) if text.is_empty() => None,
        Value::String(text) => match std::str::from_utf8(text).ok().map(str::parse::<i64>) {
            Some(Ok(code)) => (code > 0).then(|| message(code)),
            _ => Some(String::from_utf8_lossy(text).into_owned()),
        },
        Value::Bool(false) | Value::Null => None,
        _ => kept,
    }
}

/// `apply_filters( $hook, $file )` for `$hook` the prefilter of an upload or
/// of a sideload: the file's name and type as the filters leave them, and
/// the error they set, or one of the host's where a filter did not run to
/// its end.
pub(super) fn prefiltered(hook: &str, file: Sent) -> Sent {
    let given = file_array(&file);
    let filter = || apply_filters_among_with(hook, given.clone(), Vec::new, Vec::new());
    let (answered, ran) = checked(hook, filter);
    let unchecked = ran.err().map(|_| NOT_CHECKED.to_string());
    if answered == given {
        let error = file.error.or(unchecked);
        return Sent { error, ..file };
    }
    let entries = answered.as_array().unwrap_or_default();
    let field = |name: &str| {
        let found = entries
            .iter()
            .find(|(key, _)| *key == Key::String(name.into()));
        found.map(|(_, value)| value)
    };
    let text = |name: &str, kept: Vec<u8>| match field(name) {
        Some(Value::String(text)) => text.clone(),
        _ => kept,
    };
    let kept = file.error.clone();
    let failed = field("error").map_or(kept.clone(), |answer| error(answer, kept));
    Sent {
        name: text("name", file.name),
        kind: text("type", file.kind),
        error: failed.or(unchecked),
        bytes: file.bytes,
    }
}

/// `wp_max_upload_size()` of `max`, `UPLOAD_MAX_SIZE`, for `upload_max_filesize`
/// and `post_max_size` alike: `apply_filters( 'upload_size_limit', min(
/// $u_bytes, $p_bytes ), $u_bytes, $p_bytes )`. An extension may lower it;
/// an answer past `max`, below 0 or not a number never raises it.
pub(super) fn size_limit(max: u64) -> u64 {
    let hook = "upload_size_limit";
    if !hyscribe_model::hooks::has_action(hook) {
        return max;
    }
    let bytes = i64::try_from(max).unwrap_or(i64::MAX);
    let answered = tokio::task::block_in_place(|| apply_filters(hook, bytes, &[&bytes, &bytes]));
    u64::try_from(answered).map_or(0, |answered| answered.min(max))
}
