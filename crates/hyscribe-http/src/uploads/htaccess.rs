// SPDX-License-Identifier: AGPL-3.0-or-later

//! Whether a folder's `.htaccess` keeps everything in it from the web, as
//! Apache would: the one thing of an `.htaccess` HyScribe reads. A deny
//! that holds only for some files (inside `<Files>` or `<FilesMatch>`, as
//! security plugins write for `*.php`) keeps nothing else from being served.
//! A file that cannot be read whole is taken as denying, so what cannot be
//! understood is never served.

use std::path::Path;

/// The longest `.htaccess` that is read; a longer one denies.
const LIMIT: u64 = 64 * 1024;

/// Sections that only make what they hold depend on a module or a version:
/// their directives apply where the module is there, and both branches of
/// the usual pair deny.
const TRANSPARENT: [&str; 5] = [
    "ifmodule",
    "ifversion",
    "ifdefine",
    "ifdirective",
    "ifsection",
];

/// Whether `folder` has an `.htaccess` that denies every request.
pub(super) fn denies(folder: &Path) -> bool {
    let path = folder.join(".htaccess");
    if std::fs::symlink_metadata(&path).is_err() {
        return false;
    }
    match super::read_plain(&path, LIMIT + 1) {
        Some((bytes, meta)) => meta.len() > LIMIT || denies_all(&bytes),
        // There, and not a file that can be read: not served.
        None => true,
    }
}

/// Whether the `.htaccess` `text` denies everything at its top level, past
/// comments and the sections of single files.
pub(super) fn denies_all(text: &[u8]) -> bool {
    let text = String::from_utf8_lossy(text)
        .replace("\\\r\n", " ")
        .replace("\\\n", " ");
    let mut depth = 0usize;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("</") {
            if !is_transparent(rest) {
                depth = depth.saturating_sub(1);
            }
        } else if let Some(rest) = line.strip_prefix('<') {
            // A section opened and closed on one line holds nothing here.
            if !is_transparent(rest) && !line.contains("</") {
                depth += 1;
            }
        } else if depth == 0 && denies_line(line) {
            return true;
        }
    }
    false
}

/// Whether the section tag after `<` or `</` is one that is looked through.
fn is_transparent(tag: &str) -> bool {
    let name: String = tag
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();
    TRANSPARENT.contains(&name.as_str())
}

/// Whether one directive refuses every request.
fn denies_line(line: &str) -> bool {
    let words: Vec<String> = line
        .split_whitespace()
        .map(str::to_ascii_lowercase)
        .collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    matches!(
        words[..],
        ["deny", "from", "all"] | ["require", "all", "denied"]
    )
}

#[cfg(test)]
mod tests;
