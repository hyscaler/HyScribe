// SPDX-License-Identifier: AGPL-3.0-or-later

//! Object keys, built only from a prefix the operator set and a relative
//! path that passed the checks of local uploads: no `..`, no hidden name, no
//! separator or control byte inside a name, bounded lengths.

/// The longest key S3 accepts is 1024 bytes; a margin is left for the
/// prefix of a listing and for the encoding of a name.
const MAX_KEY: usize = 900;

/// The longest name in a path, as file systems keep it.
const MAX_NAME: usize = 255;

/// Whether `name` is one name of a path: not empty, no leading dot, no
/// separator, no control character.
fn name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name.len() <= MAX_NAME
        && !name.contains(['/', '\\'])
        && !name.chars().any(char::is_control)
}

/// The name of the probe object.
pub(crate) fn probe_name(stamp: u64) -> String {
    format!("hyscribe-storage-check-{stamp}.txt")
}

/// The key prefix all uploads are kept under, such as `uploads`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prefix(String);

impl Prefix {
    /// `prefix`, names joined by `/` with none at either end, `None` when
    /// any name is not one or it is empty.
    pub fn new(prefix: &str) -> Option<Prefix> {
        let names = prefix.split('/');
        let valid = names.clone().all(name) && prefix.len() <= MAX_KEY / 2;
        valid.then(|| Prefix(prefix.to_string()))
    }

    /// The prefix.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The key of an object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key(String);

impl Key {
    /// The key of `relative`, a file's path within the uploads folder, under
    /// `prefix`; `None` for a path with an empty, hidden or `..` name, a
    /// separator of Windows, a control character or too long a key.
    pub fn new(prefix: &Prefix, relative: &str) -> Option<Key> {
        let key = format!("{}/{relative}", prefix.as_str());
        (relative.split('/').all(name) && key.len() <= MAX_KEY).then_some(Key(key))
    }

    /// The key of the probe object of `storage check`: a fixed name that
    /// is always valid under a valid prefix, ending in `stamp`.
    pub(crate) fn probe(prefix: &Prefix, stamp: u64) -> Key {
        Key(format!("{}/{}", prefix.as_str(), probe_name(stamp)))
    }

    /// The key as a string.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The prefix to list the files of the folder `subdir` (`/2026/12`, or
    /// empty), ending in a slash; `None` when `subdir` is not a path.
    pub fn folder(prefix: &Prefix, subdir: &str) -> Option<String> {
        let subdir = subdir.trim_matches('/');
        let valid = subdir.is_empty() || subdir.split('/').all(name);
        let folder = match subdir.is_empty() {
            true => format!("{}/", prefix.as_str()),
            false => format!("{}/{subdir}/", prefix.as_str()),
        };
        (valid && folder.len() <= MAX_KEY).then_some(folder)
    }
}

#[cfg(test)]
mod tests;
