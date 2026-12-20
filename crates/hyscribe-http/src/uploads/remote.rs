// SPDX-License-Identifier: AGPL-3.0-or-later

//! Uploads kept in a bucket (ADR 0029): the object keys come from the
//! relative path of each file, the one a local upload would have in the
//! uploads folder, under the configured prefix, as S3 Uploads keeps them.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use hyscribe_image::upload::wp_check_filetype;
use hyscribe_storage::{Condition, Error, Key, Meta, Objects, Prefix, PutOptions, Stored};

use super::stays;
use super::store::{Fault, Store, plain};

/// The most files one folder lists, which a month of uploads stays far from.
const LISTED: usize = 100_000;

/// How many missing names are remembered at once.
const MISSES: usize = 4096;

/// How long a missing name is remembered.
const MISS_TTL: Duration = Duration::from_secs(30);

/// The names a description was asked of and not found, so that requests
/// for names that are not there do not each reach the bucket.
#[derive(Default)]
struct Misses {
    names: HashMap<String, Instant>,
    /// Counts the uploads, so a miss read before one is never kept after it.
    puts: u64,
}

impl Misses {
    /// Whether `file` was found missing within the last `MISS_TTL` before `now`.
    fn has(&self, file: &str, now: Instant) -> bool {
        self.names
            .get(file)
            .is_some_and(|at| now.duration_since(*at) < MISS_TTL)
    }

    /// Remembers `file` as missing at `now`, when no upload came since
    /// `puts` was read; a full map drops its stale names first and, still
    /// full, takes no more.
    fn add(&mut self, file: &str, now: Instant, puts: u64) {
        if puts != self.puts {
            return;
        }
        if self.names.len() >= MISSES && !self.names.contains_key(file) {
            self.names
                .retain(|_, at| now.duration_since(*at) < MISS_TTL);
            if self.names.len() >= MISSES {
                return;
            }
        }
        self.names.insert(file.to_string(), now);
    }

    /// An upload of `file`: it is no longer missing.
    fn put(&mut self, file: &str) {
        self.puts += 1;
        self.names.remove(file);
    }
}

/// A bucket's uploads and how they are put.
pub(crate) struct Remote {
    objects: Arc<dyn Objects>,
    prefix: Prefix,
    cache_control: String,
    acl: Option<String>,
    public: Option<String>,
    label: String,
    misses: Mutex<Misses>,
}

impl Remote {
    /// The uploads under `prefix` of the bucket `bucket` reached through
    /// `objects`, put with `cache_control` and `acl`; `public` is the URL
    /// visitors fetch them from, none where HyScribe serves them.
    pub(crate) fn new(
        objects: Arc<dyn Objects>,
        (bucket, prefix): (&str, Prefix),
        (cache_control, acl): (String, Option<String>),
        public: Option<String>,
    ) -> Remote {
        Remote {
            objects,
            label: format!("s3://{bucket}/{}", prefix.as_str()),
            prefix,
            cache_control,
            acl,
            public,
            misses: Mutex::default(),
        }
    }

    fn misses(&self) -> std::sync::MutexGuard<'_, Misses> {
        self.misses.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether `file` was found missing a moment ago, without asking the bucket.
    pub(crate) fn known_missing(&self, file: &str) -> bool {
        self.misses().has(file, Instant::now())
    }

    /// The key of `file`, a path within the uploads; `None` for one that is
    /// not a plain path of plain names.
    fn key(&self, file: &str) -> Option<Key> {
        Key::new(&self.prefix, file)
    }

    /// The URL visitors fetch uploads from, below which the keys sit
    /// (`https://cdn.example.com/media/uploads`), when there is one.
    pub(crate) fn public(&self) -> Option<String> {
        let base = self.public.as_ref()?;
        Some(format!("{base}/{}", self.prefix.as_str()))
    }

    /// The description of `file`, `None` when there is none; an error when
    /// the store did not say.
    pub(crate) fn stat(&self, file: &str) -> Result<Option<Meta>, Error> {
        let Some(key) = self.key(file) else {
            return Ok(None);
        };
        let puts = self.misses().puts;
        let head = refused_is_missing(self.objects.head(&key).inspect_err(|error| {
            eprintln!("storage: the description of an upload was not read: {error:?}");
        }));
        if matches!(head, Ok(None)) {
            self.misses().add(file, Instant::now(), puts);
        }
        head
    }

    /// The bytes of `file` from `first` to `last`, both included, `None`
    /// when they cannot be read.
    pub(crate) fn range(&self, file: &str, (first, last): (u64, u64)) -> Option<Vec<u8>> {
        let key = self.key(file)?;
        let span = last.checked_sub(first).and_then(|past| past.checked_add(1));
        let max = span.and_then(|span| usize::try_from(span).ok())?;
        let got = self.objects.get(&key, Some((first, last)), max).ok()??;
        (got.bytes.len() == max).then_some(got.bytes)
    }

    /// How an object named `name` is put: its type, and the configured
    /// cache control and ACL.
    fn options(&self, name: &str) -> PutOptions {
        let kind =
            wp_check_filetype(name, false).map_or("application/octet-stream", |(_, kind)| kind);
        PutOptions {
            content_type: kind.to_string(),
            cache_control: Some(self.cache_control.clone()),
            acl: self.acl.clone(),
        }
    }
}

/// S3 answers 403 for an object that is not there when the key may list only
/// below a prefix, so a refusal counts as no object.
fn refused_is_missing(head: Result<Option<Meta>, Error>) -> Result<Option<Meta>, Error> {
    match head {
        Err(Error::Status(403, _)) => Ok(None),
        head => head,
    }
}

impl Store for Remote {
    fn names(&self, subdir: &str) -> Result<Vec<String>, Fault> {
        let folder = Key::folder(&self.prefix, subdir).ok_or(Fault::Folder)?;
        let listed = self
            .objects
            .list(&folder, LISTED)
            .map_err(|_| Fault::File)?;
        // Only the files directly in the folder, not those of folders below it.
        Ok(listed
            .iter()
            .filter_map(|entry| {
                let rest = entry.key.strip_prefix(folder.as_str());
                rest.filter(|rest| !rest.contains('/')).map(str::to_string)
            })
            .collect())
    }

    fn put(&self, subdir: &str, name: &str, bytes: &[u8], replace: bool) -> Result<(), Fault> {
        Key::folder(&self.prefix, subdir).ok_or(Fault::Folder)?;
        let relative = format!("{}/{name}", subdir.trim_matches('/'));
        let relative = relative.trim_start_matches('/');
        let key = self
            .key(relative)
            .filter(|_| stays(name))
            .ok_or(Fault::File)?;
        let condition = if replace {
            Condition::Replace
        } else {
            Condition::Absent
        };
        let stored = self
            .objects
            .put(&key, bytes, &self.options(name), condition);
        self.misses().put(relative);
        match stored {
            Ok(Stored::Done) => Ok(()),
            Ok(Stored::Taken) => Err(Fault::Taken),
            Err(_) => Err(Fault::File),
        }
    }

    fn size(&self, file: &[u8]) -> Option<Option<u64>> {
        let key = self.key(std::str::from_utf8(file).ok()?)?;
        let meta = self.objects.head(&key).ok().flatten();
        Some(meta.map(|meta| meta.size))
    }

    fn delete(&self, files: &[(Vec<u8>, Vec<u8>)]) {
        for (file, folder) in files {
            let (file, folder) = (plain(file), plain(folder));
            let (Ok(file), Ok(folder)) = (std::str::from_utf8(file), std::str::from_utf8(folder))
            else {
                continue;
            };
            // An empty folder is the uploads folder itself, which every key is below.
            let below = folder.is_empty()
                || file
                    .strip_prefix(folder.trim_end_matches('/'))
                    .is_some_and(|rest| rest.starts_with('/') && rest != "/");
            let Some(key) = self.key(file).filter(|_| below) else {
                continue;
            };
            if let Err(error) = self.objects.delete(&key) {
                eprintln!("storage: an upload was not deleted from the bucket: {error:?}");
            }
        }
    }

    fn remove(&self, file: &str) {
        let Some(key) = self.key(file) else {
            return;
        };
        if let Err(error) = self.objects.delete(&key) {
            eprintln!("storage: an upload was not taken back from the bucket: {error:?}");
        }
    }

    fn read(&self, file: &str, limit: u64) -> Option<Vec<u8>> {
        let key = self.key(file)?;
        let last = limit.checked_sub(1)?;
        let max = usize::try_from(limit).unwrap_or(usize::MAX);
        let got = self.objects.get(&key, Some((0, last)), max).ok()??;
        Some(got.bytes)
    }

    fn basedir(&self) -> Vec<u8> {
        self.label.clone().into_bytes()
    }
}

#[cfg(test)]
mod tests;
