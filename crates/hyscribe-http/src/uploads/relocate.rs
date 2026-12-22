// SPDX-License-Identifier: AGPL-3.0-or-later

//! `upload_dir` (`wp_upload_dir()`) and `wp_unique_filename`: where an
//! extension's filters send an upload and what they name it. The filters
//! cross to the extensions only, and each answer is held to the folders the
//! extension's manifest grants (`[uploads] folders`) before it comes back
//! here, so what this reads is a subfolder inside one of them and a plain
//! file name.

use hyscribe_model::hooks::{apply_filters_among_with, has_filter};
use hyscribe_phpser::{Key, Value};

/// The array `wp_upload_dir()` hands its filter for `subdir`, under
/// `basedir` and `baseurl`.
fn given(basedir: &[u8], baseurl: &[u8], subdir: &str) -> Value {
    let text = |key: &str, value: &[u8]| (Key::String(key.into()), Value::String(value.to_vec()));
    let subdir = subdir.as_bytes();
    Value::Array(vec![
        text("path", &[basedir, subdir].concat()),
        text("url", &[baseurl, subdir].concat()),
        text("subdir", subdir),
        text("basedir", basedir),
        text("baseurl", baseurl),
        (Key::String(b"error".to_vec()), Value::Bool(false)),
    ])
}

/// `apply_filters( 'upload_dir', $uploads )` over the default `subdir`
/// (`/2026/12`, or empty): the subfolder the filters leave, and the same
/// when none moves it.
pub(super) fn upload_subdir(basedir: &[u8], baseurl: &[u8], subdir: String) -> String {
    if !has_filter("upload_dir") {
        return subdir;
    }
    let value = given(basedir, baseurl, &subdir);
    let answered = apply_filters_among_with("upload_dir", value, Vec::new, Vec::new());
    match answered.get_str("subdir").and_then(Value::as_bytes) {
        Some(moved) => String::from_utf8_lossy(moved).into_owned(),
        None => subdir,
    }
}

/// `apply_filters( 'wp_unique_filename', $filename, $ext, $dir )` for the
/// name `unique` of a file in `dir` (the folder as a path): the name the
/// filters leave.
pub(super) fn unique_filename(unique: String, dir: &[u8]) -> String {
    if !has_filter("wp_unique_filename") {
        return unique;
    }
    let ext = match unique.rsplit_once('.') {
        Some((_, ext)) if !ext.is_empty() => format!(".{ext}"),
        _ => String::new(),
    };
    let args = || {
        vec![
            Value::String(ext.clone().into_bytes()),
            Value::String(dir.to_vec()),
        ]
    };
    let value = Value::String(unique.clone().into_bytes());
    let answered = apply_filters_among_with("wp_unique_filename", value, args, Vec::new());
    match answered.as_bytes() {
        Some(name) => String::from_utf8_lossy(name).into_owned(),
        None => unique,
    }
}
