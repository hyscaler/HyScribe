// SPDX-License-Identifier: AGPL-3.0-or-later

//! Where uploads are kept. [`Store`] is what the upload path asks of its
//! storage: names listed, files put, read, sized and deleted, each by a path
//! relative to the uploads folder that already passed the checks of local
//! uploads. [`Local`] is the uploads folder of the installation, today's
//! behaviour, a thin layer over this module's parent.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[cfg(unix)]
use super::{Folder, open_below, stays};
use super::{Unwritten, folder, place, relative};

/// `path`, relative to the uploads folder, without the `.` that `dirname()`
/// and `path_join()` give one of a file kept in that folder itself.
pub(super) fn plain(path: &[u8]) -> &[u8] {
    match path {
        b"." => b"",
        _ => path.strip_prefix(b"./").unwrap_or(path),
    }
}

/// `file` as a path that stays below the uploads folder: no root, `..` or
/// drive prefix.
fn inner(file: &[u8]) -> Option<&Path> {
    let inside = |relative: &&Path| {
        let mut parts = relative.components();
        parts.all(|part| matches!(part, std::path::Component::Normal(_)))
    };
    relative(file).filter(inside)
}

/// The names of `path`, which `inner()` checked.
#[cfg(unix)]
fn names(path: &Path) -> Vec<&std::ffi::OsStr> {
    path.iter().collect()
}

/// Why a store could not take a file.
#[derive(Debug, PartialEq)]
pub(crate) enum Fault {
    /// The folder could not be made.
    Folder,
    /// The file could not be written or the folder not listed.
    File,
    /// The name was taken by a file put since the folder was listed.
    Taken,
}

impl Fault {
    /// The refusal for the folder `shown` as PHP names it.
    pub(super) fn at(self, shown: String) -> Unwritten {
        match self {
            Fault::Folder => Unwritten::Folder(shown),
            Fault::File | Fault::Taken => Unwritten::File(shown),
        }
    }
}

/// A stored file as a request for it reads it: open, with its size and time.
pub(crate) struct Opened {
    /// The file, opened for reading.
    pub file: std::fs::File,
    /// Its size in bytes.
    pub size: u64,
    /// Its last change, in seconds since the epoch.
    pub modified: u64,
}

/// The storage of uploads.
pub(crate) trait Store: Send + Sync {
    /// The names of the files directly in `subdir` (`/2026/12`, or empty for
    /// the uploads folder), the folder made if missing.
    fn names(&self, subdir: &str) -> Result<Vec<String>, Fault>;

    /// `name` in `subdir` with `bytes`: refused when the name is taken,
    /// unless `replace` puts it over the old file.
    fn put(&self, subdir: &str, name: &str, bytes: &[u8], replace: bool) -> Result<(), Fault>;

    /// `wp_filesize()` of `file`, an attachment's `_wp_attached_file`, when
    /// it is readable, else none; `None` for a file outside the uploads.
    fn size(&self, file: &[u8]) -> Option<Option<u64>>;

    /// `wp_delete_file_from_directory()` of each file within its folder.
    fn delete(&self, files: &[(Vec<u8>, Vec<u8>)]);

    /// Takes away a file `put` made, when what follows stops the upload.
    fn remove(&self, file: &str);

    /// The first `limit` bytes of `file`, `None` when it cannot be read.
    fn read(&self, file: &str, limit: u64) -> Option<Vec<u8>>;

    /// `wp_upload_dir()`'s `basedir`: the folder on disk, or where the
    /// files are kept for a store that has no folder.
    fn basedir(&self) -> Vec<u8>;
}

/// The uploads folder of the installation.
pub(crate) struct Local {
    dir: PathBuf,
}

impl Local {
    /// The uploads in `dir`.
    pub(crate) fn new(dir: PathBuf) -> Local {
        Local { dir }
    }

    /// The uploads folder.
    pub(super) fn dir(&self) -> &Path {
        &self.dir
    }

    /// The uploads folder's path of `file`, an attachment's
    /// `_wp_attached_file`: `None` for one that leaves the folder, as an
    /// absolute path or `..` would.
    #[cfg(any(test, not(unix)))]
    pub(crate) fn path(&self, file: &[u8]) -> Option<PathBuf> {
        inner(file).map(|relative| self.dir.join(relative))
    }

    /// The plain file at the already checked path `file`, opened. On Unix
    /// each folder on the way and the file itself are opened without
    /// following a link, so a file or folder swapped for one after the
    /// checks is not found; `None` unless it is a plain file inside the
    /// uploads.
    #[cfg(unix)]
    pub(crate) fn open(&self, file: &str) -> Option<Opened> {
        let file = inner(file.as_bytes())?;
        #[cfg(test)]
        super::tests::before_opening(&self.dir.join(file));
        let (folder, name) = in_folder(&self.dir, file)?;
        opened(folder.open_file(name)?)
    }

    /// The plain file at the already checked path `file`, opened, `None`
    /// when any step is a link or the resolved file leaves its granted
    /// folder, the path's first step.
    #[cfg(not(unix))]
    pub(crate) fn open(&self, file: &str) -> Option<Opened> {
        let file = inner(file.as_bytes())?;
        let mut steps = file.components();
        let first = steps.next()?;
        let granted = Path::new(first.as_os_str());
        let mut checked = self.dir.clone();
        for step in file.components() {
            checked.push(step.as_os_str());
            let meta = std::fs::symlink_metadata(&checked).ok()?;
            #[cfg(windows)]
            let linked = {
                use std::os::windows::fs::MetadataExt as _;
                // A junction is a reparse point too, though `is_symlink()`
                // does not name every kind of one.
                meta.file_attributes() & 0x400 != 0
            };
            #[cfg(not(windows))]
            let linked = meta.file_type().is_symlink();
            if linked {
                return None;
            }
        }
        let dir = self.dir.canonicalize().ok()?;
        let granted = dir.join(granted).canonicalize().ok()?;
        let file = dir.join(file).canonicalize().ok();
        let file = file.filter(|file| file.starts_with(&granted))?;
        opened(std::fs::File::open(file).ok()?)
    }
}

/// `file` with its size and time, `None` unless it is a regular file.
fn opened(file: std::fs::File) -> Option<Opened> {
    let meta = file.metadata().ok().filter(std::fs::Metadata::is_file)?;
    let since = meta
        .modified()
        .ok()
        .and_then(|at| at.duration_since(UNIX_EPOCH).ok());
    let modified = since.unwrap_or_default().as_secs();
    Some(Opened {
        file,
        size: meta.len(),
        modified,
    })
}

/// The open parent folder of `file` below `dir` and the file's name: `None`
/// when a part of the way is a link or missing, or the name is not UTF-8 or
/// is not one that stays in its folder.
#[cfg(unix)]
fn in_folder<'a>(dir: &Path, file: &'a Path) -> Option<(Folder, &'a str)> {
    let name = file.file_name().and_then(|name| name.to_str());
    let name = name.filter(|name| stays(name))?;
    let parent = open_below(dir, &names(file.parent().unwrap_or(file))).ok()?;
    Some((parent, name))
}

impl Store for Local {
    fn names(&self, subdir: &str) -> Result<Vec<String>, Fault> {
        let folder = folder(&self.dir, subdir).ok_or(Fault::Folder)?;
        folder.names().map_err(|_| Fault::File)
    }

    fn put(&self, subdir: &str, name: &str, bytes: &[u8], replace: bool) -> Result<(), Fault> {
        let folder = folder(&self.dir, subdir).ok_or(Fault::Folder)?;
        #[cfg(all(test, unix))]
        super::tests::before_writing(&self.dir.join(subdir.trim_start_matches('/')));
        place(&folder, name, bytes, replace).map_err(|_| Fault::File)
    }

    #[cfg(unix)]
    fn size(&self, file: &[u8]) -> Option<Option<u64>> {
        let path = inner(file)?;
        let size = in_folder(&self.dir, path).and_then(|(folder, name)| folder.size(name));
        Some(size)
    }

    #[cfg(not(unix))]
    fn size(&self, file: &[u8]) -> Option<Option<u64>> {
        let path = self.path(file)?;
        Some(std::fs::metadata(path).ok().map(|meta| meta.len()))
    }

    #[cfg(unix)]
    fn delete(&self, files: &[(Vec<u8>, Vec<u8>)]) {
        for (file, folder) in files {
            let (Some(file), Some(folder)) = (inner(plain(file)), inner(plain(folder))) else {
                continue;
            };
            if !file
                .parent()
                .is_some_and(|parent| parent.starts_with(folder))
            {
                continue;
            }
            #[cfg(test)]
            super::tests::before_unlinking(&self.dir.join(file.parent().unwrap_or(file)));
            if let Some((parent, name)) = in_folder(&self.dir, file) {
                parent.delete_unless_link(name);
            }
        }
    }

    #[cfg(not(unix))]
    fn delete(&self, files: &[(Vec<u8>, Vec<u8>)]) {
        for (file, folder) in files {
            let (Some(path), Some(folder)) = (self.path(plain(file)), self.path(plain(folder)))
            else {
                continue;
            };
            let real = |path: &Path| std::fs::canonicalize(path).ok();
            let (Some(real_file), Some(real_folder)) = (real(&path), real(&folder)) else {
                continue;
            };
            if real_file != real_folder && real_file.starts_with(&real_folder) {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    fn remove(&self, file: &str) {
        // Through the folder walked and checked as when the file was written.
        let (subdir, name) = file.rsplit_once('/').unwrap_or(("", file));
        if let Some(folder) = folder(&self.dir, subdir) {
            folder.delete(name);
        }
    }

    fn read(&self, file: &str, limit: u64) -> Option<Vec<u8>> {
        use std::io::Read as _;
        // Opened below the uploads folder without following a link, as
        // everything is written: an attachment's file named `../x` or
        // reached through a link is not read.
        let mut bytes = Vec::new();
        let read = self.open(file)?.file.take(limit).read_to_end(&mut bytes);
        read.ok().map(|_| bytes)
    }

    fn basedir(&self) -> Vec<u8> {
        self.dir.to_string_lossy().into_owned().into_bytes()
    }
}
