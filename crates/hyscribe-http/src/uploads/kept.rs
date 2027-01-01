// SPDX-License-Identifier: AGPL-3.0-or-later

//! The files an extension keeps in a folder of its own in the uploads
//! folder (the SDK's `files::list`, `read`, `append`, `keep-upload` and
//! `remove`): the CSV an export builds over several requests, the one an
//! import reads in pieces, its logs. The folder is made as `wp_mkdir_p()`
//! makes it, kept from the web by an `.htaccess` that denies every request
//! (a folder whose own does not is refused), and each file is opened inside
//! it without following a link. A file may lie one sub folder down,
//! `<folder>/<sub>/<name>`: the sub folder is made when a file is first kept
//! in it, the folder's `.htaccess` keeps it from the web too, and it is
//! deleted with its last file. They lie on this machine, in the uploads
//! folder or, with a bucket, beside the personal data exports, and are
//! never sent to the bucket.

use std::io::{Error, ErrorKind, Read as _, Seek as _, SeekFrom, Write as _};

use hyscribe_ext::{kept_name, kept_place, kept_sub};

use super::{Folder, Local, Place, Uploads, htaccess, not_a_folder, place_new};

/// The most files a folder and its sub folders hold together.
pub(crate) const MAX_FILES: usize = 512;

/// The most sub folders a folder holds.
pub(crate) const MAX_SUBS: usize = 512;

/// The most bytes a kept file holds.
pub(crate) const MAX_FILE: u64 = 256 << 20;

/// A folder of kept files: where its files lie, the folder open, and the
/// names it holds.
type Kept<'a> = (&'a Local, Folder, Vec<String>);

/// Whether a folder and its sub folders holding `files` kept files have
/// room for one more.
fn room(files: usize) -> std::io::Result<()> {
    match files < MAX_FILES {
        true => Ok(()),
        false => Err(Error::other("the folder holds as many files as it may")),
    }
}

/// The sub folder `sub` of the folder `folder` of kept files, open, made
/// where missing, never through a link.
fn sub_folder(local: &Local, folder: &str, sub: &str) -> std::io::Result<Folder> {
    let path = format!("{folder}/{sub}");
    super::folder(local.dir(), &path).ok_or_else(not_a_folder)
}

/// How many kept files the folder `folder`, holding `names`, and its sub
/// folders hold together, and how many sub folders it has. A name a sub
/// folder may have that is not a folder counts as a file.
fn held(local: &Local, folder: &str, names: &[String]) -> std::io::Result<(usize, usize)> {
    let mut kept = names.iter().filter(|name| kept_name(name));
    kept.try_fold((0, 0), |(files, subs), name| {
        let opened = match kept_sub(name) {
            true => sub_folder(local, folder, name).ok(),
            false => None,
        };
        match opened {
            Some(sub) => sub.names().map(|inside| {
                let inside = inside.iter().filter(|kept| kept_name(kept)).count();
                (files + inside, subs + 1)
            }),
            None => Ok((files + 1, subs)),
        }
    })
}

/// `place` split into its sub folder and its name, or refused.
fn split(place: &str) -> std::io::Result<(Option<&str>, &str)> {
    let invalid = || Error::from(ErrorKind::InvalidInput);
    kept_place(place).ok_or_else(invalid)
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

    /// The plain files of the folder `folder`, or of its sub folder `sub`:
    /// name, size and modification time, by name; a link or a folder is not
    /// listed, and a sub folder not there holds none.
    pub(crate) fn kept_list(
        &self,
        folder: &str,
        sub: Option<&str>,
    ) -> std::io::Result<Vec<(String, u64, u64)>> {
        let (local, _, names) = self.kept_folder(folder)?;
        let (path, names) = match sub {
            None => (folder.to_string(), names),
            Some(sub) if names.iter().any(|name| name == sub) => {
                let names = sub_folder(local, folder, sub).and_then(|sub| sub.names())?;
                (format!("{folder}/{sub}"), names)
            }
            Some(_) => return Ok(Vec::new()),
        };
        let named = names.into_iter().filter(|name| kept_name(name));
        let mut files: Vec<_> = named
            .filter_map(|name| {
                let opened = local.open(&format!("{path}/{name}"))?;
                Some((name, opened.size, opened.modified))
            })
            .collect();
        files.sort();
        files.truncate(MAX_FILES);
        Ok(files)
    }

    /// Where the file `place` of `folder` is written: the folder it lies in,
    /// its sub folder made where missing, and its name there. A file not
    /// there yet needs room in the folder and its sub folders together, and
    /// a sub folder not there yet room for one more.
    fn writable<'p>(&self, folder: &str, place: &'p str) -> std::io::Result<(Folder, &'p str)> {
        let (local, dir, names) = self.kept_folder(folder)?;
        let counted = |at| held(local, folder, &names).map(|held| (at, held));
        let ((sub, name), (files, subs)) = split(place).and_then(counted)?;
        let Some(sub) = sub else {
            if !names.iter().any(|kept| kept == name) {
                room(files)?;
            }
            return Ok((dir, name));
        };
        if !names.iter().any(|kept| kept == sub) {
            if subs >= MAX_SUBS {
                return Err(Error::other("the folder holds as many folders as it may"));
            }
            room(files)?;
        }
        let opened = sub_folder(local, folder, sub);
        let (inner, there) = opened.and_then(|inner| inner.names().map(|names| (inner, names)))?;
        if !there.iter().any(|kept| kept == name) {
            room(files)?;
        }
        Ok((inner, name))
    }

    /// Up to `limit` bytes of the file `place` of `folder`, from `offset`.
    pub(crate) fn kept_read(
        &self,
        (folder, place): (&str, &str),
        (offset, limit): (u64, u32),
    ) -> std::io::Result<Vec<u8>> {
        let (local, _, _) = self.kept_folder(folder)?;
        split(place)?;
        let opened = local.open(&format!("{folder}/{place}"));
        let mut file = opened.ok_or_else(|| Error::from(ErrorKind::NotFound))?.file;
        let mut bytes = Vec::new();
        let read = file
            .seek(SeekFrom::Start(offset))
            .and_then(|_| std::io::Read::take(&mut file, u64::from(limit)).read_to_end(&mut bytes));
        read.map(|_| bytes)
    }

    /// `bytes` added to the file `place` of `folder`, made where missing, or
    /// the file emptied first with `restart`: its size after. Nothing is
    /// written past the file's or the folder's bound.
    pub(crate) fn kept_append(
        &self,
        (folder, place): (&str, &str),
        bytes: &[u8],
        restart: bool,
    ) -> std::io::Result<u64> {
        let (dir, name) = self.writable(folder, place)?;
        let mut file = dir.append(name, restart)?;
        file.metadata().and_then(|meta| {
            let total = meta.len() + bytes.len() as u64;
            if !meta.is_file() || total > MAX_FILE {
                return Err(Error::other("not a file, or past what a file may hold"));
            }
            file.write_all(bytes).map(|()| total)
        })
    }

    /// `bytes` kept as the file `place` of `folder` where none is: its size.
    pub(crate) fn kept_new(
        &self,
        (folder, place): (&str, &str),
        bytes: &[u8],
    ) -> std::io::Result<u64> {
        if past_a_file(bytes.len()) {
            return Err(Error::other("past what a file may hold"));
        }
        let (dir, name) = self.writable(folder, place)?;
        place_new(&dir, name, bytes).and_then(|placed| match placed {
            true => Ok(bytes.len() as u64),
            false => Err(Error::from(ErrorKind::AlreadyExists)),
        })
    }

    /// Deletes the plain file `place` of `folder`: whether there was one. A
    /// sub folder its last file leaves empty is deleted with it.
    pub(crate) fn kept_remove(&self, (folder, place): (&str, &str)) -> std::io::Result<bool> {
        let (local, dir, _) = self.kept_folder(folder)?;
        let (sub, name) = split(place)?;
        let plain = local.open(&format!("{folder}/{place}")).is_some();
        match (plain, sub) {
            (false, _) => Ok(false),
            (true, None) => {
                dir.delete(name);
                Ok(true)
            }
            (true, Some(sub)) => sub_folder(local, folder, sub).map(|inner| {
                inner.delete(name);
                dir.delete_empty(sub);
                true
            }),
        }
    }
}

#[cfg(test)]
mod tests;
