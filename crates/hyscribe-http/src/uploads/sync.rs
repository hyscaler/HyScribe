// SPDX-License-Identifier: AGPL-3.0-or-later

//! `hyscribe storage push`, `pull` and `verify` (ADR 0029): the uploads
//! folder and the bucket brought to the same files. A push puts what the
//! bucket lacks and what differs in size, so a run that stopped goes on
//! where it did; a pull writes only files the folder lacks, each under a
//! temporary name linked to its own; a verify reads both sides.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use hyscribe_image::upload::wp_check_filetype;
use hyscribe_storage::{Condition, Key, Objects, Prefix, PutOptions, Stored};

use super::stays;

/// The largest file put in one request: a bigger one is told about, not put.
const MAX_FILE: u64 = 256 << 20;

/// The size of a read, either way.
const CHUNK: u64 = 4 << 20;

/// The most files of either side.
const LISTED: usize = 5_000_000;

/// The deepest folder walked.
const DEPTH: usize = 32;

/// The most lines of detail a report gives.
const LINES: usize = 50;

/// What a run works on.
pub struct Job<'a> {
    /// The bucket's objects.
    pub objects: &'a dyn Objects,
    /// The key prefix of uploads.
    pub prefix: &'a Prefix,
    /// `STORAGE_CACHE_CONTROL`.
    pub cache_control: &'a str,
    /// `STORAGE_ACL`.
    pub acl: Option<&'a str>,
    /// The uploads folder.
    pub dir: &'a Path,
    /// How many files are worked on at once.
    pub jobs: usize,
}

/// How a run went.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// What was done and what went wrong, for the terminal.
    pub text: String,
    /// Whether something went wrong.
    pub failed: bool,
}

/// What became of one file.
enum Outcome {
    /// Already as it should be.
    Same,
    /// Done (or, in a dry run, to be done) as `verb` says.
    Done(&'static str),
    /// Not done, and why.
    Failed(String),
}

/// What an io error says.
fn io(error: std::io::Error) -> String {
    error.to_string()
}

/// What a store's error says.
fn store(error: hyscribe_storage::Error) -> String {
    format!("{error:?}")
}

/// The files of the uploads folder by their path within it, with sizes, and
/// the paths left out with the reason.
fn local(dir: &Path) -> Result<(BTreeMap<String, u64>, Vec<String>), String> {
    let mut files = BTreeMap::new();
    let mut left = Vec::new();
    let mut folders = vec![(PathBuf::new(), 0)];
    while let Some((folder, depth)) = folders.pop() {
        let read = std::fs::read_dir(dir.join(&folder))
            .map_err(|error| format!("cannot read {}: {error}", dir.join(&folder).display()))?;
        for entry in read.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let relative = folder.join(&name);
            let shown = relative.to_string_lossy().replace('\\', "/");
            if folder.as_os_str().is_empty() && name == super::EXPORTS {
                left.push(format!(
                    "{shown}: personal data exports stay on this machine"
                ));
                continue;
            }
            let plain = entry
                .file_type()
                .ok()
                .filter(|kind| !kind.is_symlink() && (kind.is_dir() || kind.is_file()));
            let Some(kind) = plain else {
                left.push(format!("{shown}: not a plain file or folder"));
                continue;
            };
            if !stays(&name) || name.contains('\u{fffd}') {
                left.push(format!("{shown}: not a name uploads keep"));
            } else if kind.is_dir() && depth >= DEPTH {
                left.push(format!("{shown}: folders too deep"));
            } else if kind.is_dir() {
                folders.push((relative, depth + 1));
            } else {
                files.extend(entry.metadata().ok().map(|meta| (shown, meta.len())));
            }
        }
    }
    Ok((files, left))
}

/// The objects of the bucket by their path below the prefix, with sizes.
fn remote(job: &Job<'_>) -> Result<BTreeMap<String, u64>, String> {
    let base = format!("{}/", job.prefix.as_str());
    let listed = job
        .objects
        .list(&base, LISTED)
        .map_err(|error| format!("cannot list the bucket: {error:?}"))?;
    Ok(listed
        .into_iter()
        .filter_map(|entry| {
            let name = entry.key.strip_prefix(&base)?.to_string();
            Some((name, entry.size))
        })
        .filter(|(name, _)| !super::private(name))
        .collect())
}

fn key(job: &Job<'_>, relative: &str) -> Result<Key, String> {
    Key::new(job.prefix, relative).ok_or_else(|| "not a key uploads use".to_string())
}

fn options(job: &Job<'_>, relative: &str) -> PutOptions {
    let kind = wp_check_filetype(relative, false).map_or("application/octet-stream", |(_, k)| k);
    PutOptions {
        content_type: kind.to_string(),
        cache_control: Some(job.cache_control.to_string()),
        acl: job.acl.map(str::to_string),
    }
}

/// The first byte, the last and the length of the part of `size` bytes that
/// starts at `first`, at most a chunk.
fn part(first: u64, size: u64) -> (u64, u64, usize) {
    let last = first.saturating_add(CHUNK).min(size).saturating_sub(1);
    let len = usize::try_from(last - first + 1).unwrap_or_default();
    (first, last, len)
}

/// Whether the bucket's object holds the file's bytes, read in chunks. A file
/// that goes on past `size`, as one written to since it was listed, differs.
fn same_bytes(job: &Job<'_>, relative: &str, size: u64) -> Result<bool, String> {
    let key = key(job, relative)?;
    let mut file = File::open(job.dir.join(relative)).map_err(io)?;
    let mut first = 0;
    while first < size {
        let (_, last, len) = part(first, size);
        let mut mine = vec![0; len];
        let read = file.read_exact(&mut mine).map_err(io);
        let theirs = read.and_then(|()| {
            let range = Some((first, last));
            job.objects.get(&key, range, len).map_err(store)
        });
        let matches = theirs.map(|theirs| theirs.is_some_and(|object| object.bytes == mine));
        match matches {
            Ok(true) => first = last + 1,
            other => return other,
        }
    }
    file.read(&mut [0]).map(|more| more == 0).map_err(io)
}

/// Runs `work` on every item, `jobs` at a time, and gives the outcomes in
/// the order of the items.
fn each<T: Sync>(items: &[T], jobs: usize, work: impl Fn(&T) -> Outcome + Sync) -> Vec<Outcome> {
    let next = AtomicUsize::new(0);
    let mut done: Vec<(usize, Outcome)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..jobs.clamp(1, 32))
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let at = next.fetch_add(1, Ordering::SeqCst);
                        let Some(item) = items.get(at) else { break };
                        mine.push((at, work(item)));
                    }
                    mine
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().unwrap_or_default())
            .collect()
    });
    done.sort_by_key(|(at, _)| *at);
    done.into_iter().map(|(_, outcome)| outcome).collect()
}

/// A report of the `outcomes` of the files `names`, the paths `left` out and
/// the `extra` lines, which are differences.
fn report(names: &[String], outcomes: &[Outcome], left: &[String], extra: &[String]) -> Report {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut lines = Vec::new();
    let mut failed = !extra.is_empty();
    for (name, outcome) in names.iter().zip(outcomes) {
        match outcome {
            Outcome::Same => *counts.entry("already the same").or_default() += 1,
            Outcome::Done(verb) => {
                *counts.entry(verb).or_default() += 1;
                lines.push(format!("{verb}: {name}"));
            }
            Outcome::Failed(why) => {
                failed = true;
                *counts.entry("failed").or_default() += 1;
                lines.push(format!("failed: {name}: {why}"));
            }
        }
    }
    lines.extend(left.iter().map(|path| format!("left out: {path}")));
    lines.extend(extra.iter().cloned());
    let mut text = String::new();
    for line in lines.iter().take(LINES) {
        // Names and reasons come from the store: nothing a terminal acts on.
        text.push_str(&hyscribe_storage::check::shown(line));
        text.push('\n');
    }
    if lines.len() > LINES {
        text.push_str(&format!("and {} more\n", lines.len() - LINES));
    }
    for (what, count) in counts {
        text.push_str(&format!("{count} {what}\n"));
    }
    if !left.is_empty() {
        text.push_str(&format!("{} left out\n", left.len()));
    }
    Report { text, failed }
}

/// `storage push`: puts the files the bucket lacks or holds at another
/// size, checks each one's size in the bucket, and with `delete_local`
/// reads it back whole and deletes the local file once it matches.
pub fn push(job: &Job<'_>, dry_run: bool, delete_local: bool) -> Result<Report, String> {
    let (files, left) = local(job.dir)?;
    let there = remote(job)?;
    let names: Vec<String> = files.keys().cloned().collect();
    let outcomes = each(&names, job.jobs, |relative| {
        let size = files.get(relative).copied().unwrap_or_default();
        let held = there.get(relative).copied();
        let flags = (delete_local, dry_run);
        push_one(job, relative, (size, held), flags).unwrap_or_else(Outcome::Failed)
    });
    Ok(report(&names, &outcomes, &left, &[]))
}

/// One file of a push, `flags` being `delete_local` and `dry_run`.
fn push_one(
    job: &Job<'_>,
    relative: &str,
    (size, held): (u64, Option<u64>),
    flags: (bool, bool),
) -> Result<Outcome, String> {
    let put = match held {
        Some(held) if held == size => None,
        Some(_) => Some(("replaced", Condition::Replace)),
        None => Some(("put", Condition::Absent)),
    };
    let Some((verb, condition)) = put else {
        return finish(job, relative, size, flags, Outcome::Same);
    };
    if flags.1 {
        return Ok(Outcome::Done(verb));
    }
    if size > MAX_FILE {
        return Err(format!(
            "over {} MiB, too big for one request",
            MAX_FILE >> 20
        ));
    }
    let key = key(job, relative)?;
    let bytes = std::fs::read(job.dir.join(relative)).map_err(io)?;
    let stored = job
        .objects
        .put(&key, &bytes, &options(job, relative), condition)
        .map_err(store)?;
    if stored == Stored::Taken {
        return Err("the bucket has it already; run again".into());
    }
    let meta = job.objects.head(&key).map_err(store)?;
    if meta.map(|meta| meta.size) != Some(size) {
        return Err("the bucket's copy has another size".into());
    }
    finish(job, relative, size, flags, Outcome::Done(verb))
}

/// With `delete_local` (the first of `flags`), deletes the local file once
/// the bucket's copy is read back and matches; a dry run (the second) never.
fn finish(
    job: &Job<'_>,
    relative: &str,
    size: u64,
    flags: (bool, bool),
    outcome: Outcome,
) -> Result<Outcome, String> {
    if !flags.0 || flags.1 {
        return Ok(outcome);
    }
    let same = same_bytes(job, relative, size).and_then(|same| {
        let kept = String::from("the bucket's copy differs, the local file is kept");
        same.then_some(()).ok_or(kept)
    });
    same.and_then(|()| std::fs::remove_file(job.dir.join(relative)).map_err(io))?;
    Ok(match outcome {
        Outcome::Same => Outcome::Done("deleted local"),
        other => other,
    })
}

/// `storage pull`: writes the files of the bucket the folder lacks. A file
/// the folder holds at another size is left and reported.
pub fn pull(job: &Job<'_>, dry_run: bool) -> Result<Report, String> {
    let (files, left) = local(job.dir)?;
    let there = remote(job)?;
    let wanted: Vec<(String, u64)> = there.into_iter().collect();
    let names: Vec<String> = wanted.iter().map(|(name, _)| name.clone()).collect();
    let outcomes = each(&wanted, job.jobs, |(relative, size)| {
        match files.get(relative) {
            Some(held) if held == size => return Outcome::Same,
            Some(_) => return Outcome::Failed("the folder has it at another size".into()),
            None => {}
        }
        if dry_run {
            return Outcome::Done("pulled");
        }
        download(job, relative, *size).map_or_else(Outcome::Failed, |()| Outcome::Done("pulled"))
    });
    Ok(report(&names, &outcomes, &left, &[]))
}

/// Writes `relative` from the bucket under a temporary name and links it to
/// its own, inside the uploads folder. A file that is there already stays.
fn download(job: &Job<'_>, relative: &str, size: u64) -> Result<(), String> {
    let key = key(job, relative)?;
    let (subdir, name) = relative.rsplit_once('/').unwrap_or(("", relative));
    // The folders are made one at a time, none followed if it is a link, and
    // the writes go through the folder's own descriptor.
    let folder = super::folder(job.dir, subdir).ok_or("not a folder uploads keep")?;
    let temporary = temporary_name();
    // A name that exists, a link included, is refused rather than followed.
    folder.create(&temporary).map_err(io).and_then(|mut file| {
        let written = copy_parts(job, &key, &mut file, size).and_then(|()| {
            folder
                .give_mode(&file)
                .and_then(|()| file.sync_all())
                .map_err(io)
        });
        // A hard link fails where the name exists, so nothing is replaced.
        let linked = written.and_then(|()| folder.put(&temporary, name, false).map_err(io));
        folder.remove(&temporary, &file);
        linked
    })
}

/// A name for a file being written, which no one can guess.
fn temporary_name() -> String {
    use std::hash::{BuildHasher, Hasher};
    let drawn = std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish();
    format!(".pull-{drawn:016x}.part")
}

/// The object `key` in chunks into `out`.
fn copy_parts(job: &Job<'_>, key: &Key, out: &mut dyn Write, size: u64) -> Result<(), String> {
    let mut first = 0;
    while first < size {
        let (_, last, len) = part(first, size);
        let got = job.objects.get(key, Some((first, last)), len);
        let wrote = got
            .map_err(store)
            .and_then(|got| {
                let bytes = got.map(|object| object.bytes);
                let whole = bytes.filter(|bytes| bytes.len() == len);
                whole.ok_or(String::from("the object changed while it was read"))
            })
            .and_then(|bytes| out.write_all(&bytes).map_err(io));
        wrote?;
        first = last + 1;
    }
    out.flush().map_err(io)
}

/// `storage verify`: both sides read, a file in one only or at another size
/// or with other bytes reported.
pub fn verify(job: &Job<'_>) -> Result<Report, String> {
    let (files, left) = local(job.dir)?;
    let there = remote(job)?;
    let both: Vec<String> = files
        .keys()
        .filter(|name| there.contains_key(*name))
        .cloned()
        .collect();
    let outcomes = each(&both, job.jobs, |relative| {
        let (mine, theirs) = (files.get(relative), there.get(relative));
        if mine != theirs {
            return Outcome::Failed("the sizes differ".into());
        }
        match same_bytes(job, relative, mine.copied().unwrap_or_default()) {
            Ok(true) => Outcome::Same,
            Ok(false) => Outcome::Failed("the bytes differ".into()),
            Err(why) => Outcome::Failed(why),
        }
    });
    let mut extra = Vec::new();
    extra.extend(
        files
            .keys()
            .filter(|n| !there.contains_key(*n))
            .map(|n| format!("only local: {n}")),
    );
    extra.extend(
        there
            .keys()
            .filter(|n| !files.contains_key(*n))
            .map(|n| format!("only in the bucket: {n}")),
    );
    Ok(report(&both, &outcomes, &left, &extra))
}

#[cfg(test)]
mod tests;
