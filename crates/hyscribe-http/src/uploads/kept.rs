// SPDX-License-Identifier: AGPL-3.0-or-later

//! The files an extension keeps in a folder of its own in the uploads
//! folder (the SDK's `files::list`, `read`, `append`, `keep-upload` and
//! `remove`): the CSV an export builds over several requests, the one an
//! import reads in pieces, its logs. The folder is made as `wp_mkdir_p()`
//! makes it, kept from the web by an `.htaccess` that denies every request
//! (a folder whose own does not is refused), and each file is opened inside
//! it without following a link. They lie on this machine, in the uploads
//! folder or, with a bucket, beside the personal data exports, and are
//! never sent to the bucket.

use std::io::{Error, ErrorKind, Read as _, Seek as _, SeekFrom, Write as _};

use hyscribe_ext::kept_name;

use super::{Folder, Local, Place, Uploads, htaccess, not_a_folder, place_new};

/// The most files a folder holds.
pub(crate) const MAX_FILES: usize = 512;

/// The most bytes a kept file holds.
pub(crate) const MAX_FILE: u64 = 256 << 20;

/// A folder of kept files: where its files lie, the folder open, and the
/// names it holds.
type Kept<'a> = (&'a Local, Folder, Vec<String>);

/// Whether a folder holding `names` has room for one more file.
fn room(names: &[String]) -> std::io::Result<()> {
    match names.iter().filter(|name| kept_name(name)).count() < MAX_FILES {
        true => Ok(()),
        false => Err(Error::other("the folder holds as many files as it may")),
    }
}

/// Whether `len` bytes are more than a file holds.
fn past_a_file(len: usize) -> bool {
    len as u64 > MAX_FILE
}

impl Uploads {
    /// Where the files extensions keep lie on this machine: the uploads
    /// folder, or with a bucket the folder the personal data exports are
    /// kept in.
    pub(crate) fn kept_in(&self) -> Option<&Local> {
        match &self.place {
            Place::Folder(local) => Some(local.as_ref()),
            Place::Bucket(_) => self.exports.as_deref(),
        }
    }

    /// The folder `name` of kept files, made where missing and kept from the
    /// web, with the names it holds.
    fn kept_folder(&self, name: &str) -> std::io::Result<Kept<'_>> {
        let local = self.kept_in().ok_or_else(not_a_folder)?;
        let folder = super::folder(local.dir(), name).ok_or_else(not_a_folder)?;
        let missing = [("index.html", &b""[..]), (".htaccess", b"deny from all")];
        let names = folder.names().and_then(|names| {
            let mut absent = missing
                .iter()
                .filter(|(file, _)| !names.iter().any(|name| name == file));
            absent
                .try_for_each(|(file, body)| place_new(&folder, file, body).map(drop))
                .map(|()| names)
        });
        names.and_then(|names| match htaccess::denies(&local.dir().join(name)) {
            true => Ok((local, folder, names)),
            false => Err(Error::other("the folder is not kept from the web")),
        })
    }

    /// The plain files of the folder `folder`: name, size and modification
    /// time, by name; a link or a folder is not listed.
    pub(crate) fn kept_list(&self, folder: &str) -> std::io::Result<Vec<(String, u64, u64)>> {
        let (local, _, names) = self.kept_folder(folder)?;
        let named = names.into_iter().filter(|name| kept_name(name));
        let mut files: Vec<_> = named
            .filter_map(|name| {
                let opened = local.open(&format!("{folder}/{name}"))?;
                Some((name, opened.size, opened.modified))
            })
            .collect();
        files.sort();
        files.truncate(MAX_FILES);
        Ok(files)
    }

    /// Up to `limit` bytes of the file `name` of `folder`, from `offset`.
    pub(crate) fn kept_read(
        &self,
        (folder, name): (&str, &str),
        (offset, limit): (u64, u32),
    ) -> std::io::Result<Vec<u8>> {
        let (local, _, _) = self.kept_folder(folder)?;
        let opened = local.open(&format!("{folder}/{name}"));
        let mut file = opened.ok_or_else(|| Error::from(ErrorKind::NotFound))?.file;
        let mut bytes = Vec::new();
        let read = file
            .seek(SeekFrom::Start(offset))
            .and_then(|_| std::io::Read::take(&mut file, u64::from(limit)).read_to_end(&mut bytes));
        read.map(|_| bytes)
    }

    /// `bytes` added to the file `name` of `folder`, made where missing, or
    /// the file emptied first with `restart`: its size after. Nothing is
    /// written past the file's or the folder's bound.
    pub(crate) fn kept_append(
        &self,
        (folder, name): (&str, &str),
        bytes: &[u8],
        restart: bool,
    ) -> std::io::Result<u64> {
        let (_, dir, names) = self.kept_folder(folder)?;
        if !names.iter().any(|kept| kept == name) {
            room(&names)?;
        }
        let mut file = dir.append(name, restart)?;
        file.metadata().and_then(|meta| {
            let total = meta.len() + bytes.len() as u64;
            if !meta.is_file() || total > MAX_FILE {
                return Err(Error::other("not a file, or past what a file may hold"));
            }
            file.write_all(bytes).map(|()| total)
        })
    }

    /// `bytes` kept as the file `name` of `folder` where none is: its size.
    pub(crate) fn kept_new(
        &self,
        (folder, name): (&str, &str),
        bytes: &[u8],
    ) -> std::io::Result<u64> {
        let (_, dir, names) = self.kept_folder(folder)?;
        room(&names)?;
        if past_a_file(bytes.len()) {
            return Err(Error::other("past what a file may hold"));
        }
        place_new(&dir, name, bytes).and_then(|placed| match placed {
            true => Ok(bytes.len() as u64),
            false => Err(Error::from(ErrorKind::AlreadyExists)),
        })
    }

    /// Deletes the plain file `name` of `folder`: whether there was one.
    pub(crate) fn kept_remove(&self, (folder, name): (&str, &str)) -> std::io::Result<bool> {
        let (local, dir, _) = self.kept_folder(folder)?;
        let plain = local.open(&format!("{folder}/{name}")).is_some();
        if plain {
            dir.delete(name);
        }
        Ok(plain)
    }
}

#[cfg(test)]
mod tests;
