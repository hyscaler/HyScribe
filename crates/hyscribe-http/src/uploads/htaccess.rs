// SPDX-License-Identifier: AGPL-3.0-or-later

//! Whether a folder's `.htaccess` keeps everything in it from the web, as
//! Apache would: the one thing of an `.htaccess` HyScribe reads. Any
//! `Require` but `all granted`, any `Deny from`, and an `Order Allow,Deny`
//! with no `Allow from all` (which refuses what nothing allows), at the top
//! or inside sections that apply to every request (`<IfModule>`, `<RequireAll>`,
//! `<RequireAny>`, `<Limit GET>`, a `<FilesMatch>` of every file) denies. A
//! deny that holds only for some files (inside `<Files *.php>`, as security
//! plugins write it) keeps nothing else from being served. A file that
//! cannot be read whole is taken as denying, so what cannot be understood
//! is never served. A link in place of the file is never followed: it denies.

use std::path::Path;

/// The longest `.htaccess` that is read; a longer one denies.
const LIMIT: u64 = 65_536;

/// Whether `folder` has an `.htaccess` that denies every request.
pub(super) fn denies(folder: &Path) -> bool {
    let path = folder.join(".htaccess");
    match std::fs::symlink_metadata(&path) {
        Err(_) => return false,
        // A link is never followed, to a file outside the uploads folder
        // or to one Apache would not read as this one.
        Ok(meta) if meta.file_type().is_symlink() => return true,
        Ok(_) => {}
    }
    match super::read_plain(&path, LIMIT) {
        Some((bytes, meta)) => meta.len() > LIMIT || denies_all(&bytes),
        // There, and not a file that can be read: not served.
        None => true,
    }
}

/// Whether the `.htaccess` `text` denies everything at its top level, past
/// comments and the sections of single files. What it cannot tell is a
/// denial: a folder is served only where Apache plainly would.
pub fn denies_all(text: &[u8]) -> bool {
    let text = String::from_utf8_lossy(text)
        .replace("\\\r\n", " ")
        .replace("\\\n", " ");
    // Each open section: whether what it holds applies to every request,
    // and whether it is a `<RequireAll>`.
    let mut open: Vec<(bool, bool)> = Vec::new();
    // `Order Allow,Deny` refuses what no `Allow` names; an `Allow from all`
    // at the top level names every request.
    let (mut refuses_unless_allowed, mut allowed) = (false, false);
    for line in text.lines() {
        // A comment or a blank line begins with nothing a directive does.
        let line = line.trim();
        if line.starts_with("</") {
            open.pop();
        } else if let Some(rest) = line.strip_prefix('<') {
            // A section opened and closed on one line is not Apache's
            // syntax (it denies or fails): not understood, so not served.
            if line.contains("</") {
                return true;
            }
            let (name, _) = section(rest);
            let all = open.iter().all(|(all, _)| *all);
            // Apache answers 500 for a `<RequireNone>` that negates
            // nothing: it is made to sit in a `<RequireAll>`.
            let alone = !open.last().is_some_and(|(_, require_all)| *require_all);
            if all && alone && name == "requirenone" {
                return true;
            }
            open.push((applies_to_all(rest), name == "requireall"));
        } else if open.iter().all(|(all, _)| *all) {
            if denies_line(line) {
                return true;
            }
            match access(line) {
                Access::Refusing => refuses_unless_allowed = true,
                Access::Allowing => allowed = true,
                Access::Other => {}
            }
        }
    }
    refuses_unless_allowed && !allowed
}

/// What a directive says of the requests nothing else names, as Apache's
/// mod_access_compat documents `Order` (httpd.apache.org/docs/2.4/mod/
/// mod_access_compat.html#order): `Allow,Deny` evaluates the `Allow` lines
/// first, refuses by default, and refuses a client that matches no `Allow` or
/// matches a `Deny`, so a `Deny` wins; `Mutual-Failure` admits only a client
/// on the `Allow` list and not on the `Deny` list, refusing by default;
/// `Deny,Allow` admits by default and lets a matching `Allow` win over a
/// `Deny`, which this reader does not weigh: any `Deny from` denies (see
/// [`denies_line`]), the safe side.
enum Access {
    /// `Order Allow,Deny` or `Order Mutual-Failure`: refused unless allowed.
    Refusing,
    /// `Allow from all`.
    Allowing,
    Other,
}

fn access(line: &str) -> Access {
    let line = line.to_ascii_lowercase();
    let words: Vec<&str> = line.split_whitespace().collect();
    match words[..] {
        ["allow", "from", "all", ..] => Access::Allowing,
        ["order", ref rest @ ..] => match rest.concat().as_str() {
            "allow,deny" | "mutual-failure" => Access::Refusing,
            _ => Access::Other,
        },
        _ => Access::Other,
    }
}

/// A section's name and its arguments, the quotes of each taken off and a
/// quoted argument kept whole.
fn section(tag: &str) -> (String, Vec<String>) {
    let tag = tag.trim_end().trim_end_matches('>');
    let mut words: Vec<String> = Vec::new();
    let (mut word, mut quote, mut started) = (String::new(), None, false);
    for c in tag.chars() {
        match (c, quote) {
            ('"' | '\'', None) => (quote, started) = (Some(c), true),
            (c, Some(open)) if c == open => quote = None,
            (c, None) if c.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut word));
                }
                started = false;
            }
            (c, _) => {
                word.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    let mut words = words.into_iter();
    let name = words.next().unwrap_or_default().to_ascii_lowercase();
    (name, words.collect())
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
        // A section that is not given its one argument is a 500 in Apache.
        "files" => match args.as_slice() {
            [name] => name.is_empty() || name == "*",
            _ => true,
        },
        "filesmatch" => match args.as_slice() {
            [pattern] => matches!(
                pattern.as_str(),
                "" | "." | ".*" | ".+" | "^" | "^.*" | "^.+" | ".*$" | "^.*$" | "(.*)" | "^(.*)$"
            ),
            _ => true,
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
