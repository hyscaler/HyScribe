// SPDX-License-Identifier: AGPL-3.0-or-later

//! The files an extension writes in its own folders of the uploads folder
//! for the web to read (the SDK's `uploads::put-file` and `delete-file`,
//! ADR 0034): a style sheet, a script, data of a fixed few types, never
//! markup, a picture that runs or a file starting with a dot. They are the
//! folder's ordinary files, served with their own type (`serve`), kept to
//! the files and bytes of [`MAX_FILES`] and [`MAX_BYTES`] in all of an
//! extension's folders, each written under a temporary name and renamed over
//! the old, never through a link. They lie in the uploads folder on this
//! machine; a bucket for the uploads has none.

use std::io::Read as _;

use hyscribe_ext::{MAX_PUBLIC_BYTES as MAX_BYTES, MAX_PUBLIC_FILES as MAX_FILES, PUBLIC_TYPES};

use super::{Place, Uploads, not_a_folder, place};

/// What a write of a file did.
#[derive(Debug, PartialEq)]
pub(crate) enum Put {
    /// The file was written, or replaced.
    Written,
    /// A file with the same bytes was there.
    Same,
    /// The extension keeps as many files or bytes as it may.
    Full(&'static str),
}

/// The files and bytes of `granted`'s folders below `dir` that are of the
/// types written, a plain file each, and the size of `target`'s file there
/// if it is one. Every entry is looked at, so other files cannot hide the
/// public ones; `None` when a folder holds more than [`MAX_ENTRIES`] entries,
/// more than the count can answer for.
fn usage(
    dir: &std::path::Path,
    granted: &[String],
    target: &std::path::Path,
) -> Option<(usize, u64, Option<u64>)> {
    let (mut files, mut bytes, mut own) = (0, 0, None);
    for folder in granted {
        let Ok(entries) = std::fs::read_dir(dir.join(folder)) else {
            continue;
        };
        let mut seen = 0;
        for entry in entries.flatten() {
            seen += 1;
            if seen > MAX_ENTRIES {
                return None;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let kind = name.rsplit_once('.').map_or("", |(_, kind)| kind);
            let meta = std::fs::symlink_metadata(entry.path());
            let Some(meta) = meta.ok().filter(std::fs::Metadata::is_file) else {
                continue;
            };
            if !PUBLIC_TYPES.contains(&kind) {
                continue;
            }
            files += 1;
            bytes += meta.len();
            if entry.path() == target {
                own = Some(meta.len());
            }
        }
    }
    Some((files, bytes, own))
}

/// The most entries of a folder the count looks through.
const MAX_ENTRIES: usize = 10_000;

impl Uploads {
    /// `bytes` as the file `name` of `folder`, one of `granted`: replacing
    /// the file there, and leaving it as it is when it holds the same bytes.
    pub(crate) fn put_public(
        &self,
        (folder, name): (&str, &str),
        bytes: &[u8],
        granted: &[String],
    ) -> std::io::Result<Put> {
        let Place::Folder(local) = &self.place else {
            return Err(not_a_folder());
        };
        let path = format!("{folder}/{name}");
        let target = local.dir().join(folder).join(name);
        let held = local.open(&path);
        if let Some(opened) = held
            && opened.size == bytes.len() as u64
        {
            let mut there = Vec::new();
            let limit = bytes.len() as u64;
            let read = std::io::Read::take(opened.file, limit).read_to_end(&mut there);
            if read.is_ok() && there == bytes {
                return Ok(Put::Same);
            }
        }
        let Some((files, total, own)) = usage(local.dir(), granted, &target) else {
            return Ok(Put::Full("a folder holds too many files to count"));
        };
        if files - usize::from(own.is_some()) >= MAX_FILES {
            return Ok(Put::Full(
                "the extension keeps as many public files as it may",
            ));
        }
        if total - own.unwrap_or(0) + bytes.len() as u64 > MAX_BYTES {
            return Ok(Put::Full(
                "the extension keeps as many bytes of public files as it may",
            ));
        }
        let made = super::folder(local.dir(), folder).ok_or_else(not_a_folder)?;
        place(&made, name, bytes, true).map(|()| Put::Written)
    }

    /// The plain file `name` of `folder` deleted: whether there was one.
    pub(crate) fn delete_public(&self, (folder, name): (&str, &str)) -> std::io::Result<bool> {
        let Place::Folder(local) = &self.place else {
            return Err(not_a_folder());
        };
        if local.open(&format!("{folder}/{name}")).is_none() {
            return Ok(false);
        }
        // A link put in the folder's place since is an error, never followed.
        let made = super::folder(local.dir(), folder).ok_or_else(not_a_folder)?;
        made.delete(name);
        Ok(true)
    }
}

#[cfg(test)]
pub(crate) mod tests;
