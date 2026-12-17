// SPDX-License-Identifier: AGPL-3.0-or-later

//! Whether a folder's `.htaccess` keeps everything in it from the web, as
//! Apache would: the one thing of an `.htaccess` HyScribe reads. Any
//! `Require` but `all granted`, and any `Deny from`, at the top or inside
//! sections that apply to every request (`<IfModule>`, `<RequireAll>`,
//! `<RequireAny>`, `<Limit GET>`, a `<FilesMatch>` of every file) denies. A
//! deny that holds only for some files (inside `<Files *.php>`, as security
//! plugins write it) keeps nothing else from being served. A file that
//! cannot be read whole is taken as denying, so what cannot be understood
//! is never served.

use std::path::Path;

/// The longest `.htaccess` that is read; a longer one denies.
const LIMIT: u64 = 64 * 1024;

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
/// comments and the sections of single files. What it cannot tell is a
/// denial: a folder is served only where Apache plainly would.
pub(crate) fn denies_all(text: &[u8]) -> bool {
    let text = String::from_utf8_lossy(text)
        .replace("\\\r\n", " ")
        .replace("\\\n", " ");
    // Each open section: whether what it holds applies to every request,
    // and whether it is a `<RequireAll>`.
    let mut open: Vec<(bool, bool)> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with("</") {
            open.pop();
        } else if let Some(rest) = line.strip_prefix('<') {
            // A section opened and closed on one line holds nothing here.
            if !line.contains("</") {
                let (name, _) = section(rest);
                let all = open.iter().all(|(all, _)| *all);
                // Apache answers 500 for a `<RequireNone>` that negates
                // nothing: it is made to sit in a `<RequireAll>`.
                let alone = !open.last().is_some_and(|(_, require_all)| *require_all);
                if all && alone && name == "requirenone" {
                    return true;
                }
                open.push((applies_to_all(rest), name == "requireall"));
            }
        } else if open.iter().all(|(all, _)| *all) && denies_line(line) {
            return true;
        }
    }
    false
}

/// A section's name and its arguments, the quotes of each taken off.
fn section(tag: &str) -> (String, Vec<String>) {
    let tag = tag.trim_end().trim_end_matches('>');
    let mut words = tag.split_whitespace();
    let name = words.next().unwrap_or_default().to_ascii_lowercase();
    let args = words
        .map(|word| word.trim_matches('"').trim_matches('\'').to_string())
        .collect();
    (name, args)
}

/// Whether what a section holds applies to every request: a section that
/// only depends on a module or a version, that combines requirements, that
/// limits the method GET, or that names every file.
fn applies_to_all(tag: &str) -> bool {
    let (name, args) = section(tag);
    let names_get = args.iter().any(|arg| arg.eq_ignore_ascii_case("get"));
    match name.as_str() {
        "ifmodule" | "ifversion" | "ifdefine" | "ifdirective" | "ifsection" | "requireall"
        | "requireany" => true,
        "limit" => names_get,
        "limitexcept" => !names_get,
        // With no argument at all Apache answers 500.
        "files" => args.iter().all(|arg| arg.is_empty() || arg == "*"),
        "filesmatch" => match args.as_slice() {
            [] => true,
            [pattern] => matches!(
                pattern.as_str(),
                "" | "." | ".*" | ".+" | "^" | "^.*" | "^.+" | ".*$" | "^.*$" | "(.*)" | "^(.*)$"
            ),
            _ => false,
        },
        _ => false,
    }
}

/// Whether one directive refuses a request: any `Require` but `all granted`,
/// and any `Deny from`. Whatever follows, Apache answers 500 or denies,
/// never serves.
fn denies_line(line: &str) -> bool {
    let words: Vec<String> = line
        .split_whitespace()
        .map(str::to_ascii_lowercase)
        .collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    match words[..] {
        ["deny", "from", ..] => true,
        ["require", "all", "granted"] => false,
        ["require", ..] => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests;
