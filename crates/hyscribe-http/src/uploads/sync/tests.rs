// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_storage::memory::{Call, Memory};

use super::*;

fn prefix() -> Prefix {
    Prefix::new("uploads").unwrap()
}

fn job<'a>(store: &'a Memory, prefix: &'a Prefix, dir: &'a Path) -> Job<'a> {
    Job {
        objects: store,
        prefix,
        cache_control: "public, max-age=60",
        acl: Some("public-read"),
        dir,
        jobs: 3,
    }
}

fn file(dir: &Path, relative: &str, bytes: &[u8]) {
    let path = dir.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn site() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    file(dir.path(), "2026/12/a.jpg", b"jpeg bytes");
    file(dir.path(), "2026/12/b b.txt", b"text");
    file(dir.path(), "index.php", b"<?php");
    file(dir.path(), ".hidden", b"no");
    file(dir.path(), "2026/.cache/x", b"no");
    dir
}

#[test]
fn a_push_puts_each_file_with_its_type_and_leaves_out_what_uploads_do_not_keep() {
    let (dir, store, prefix) = (site(), Memory::new(), prefix());
    let report = push(&job(&store, &prefix, dir.path()), false, false).unwrap();
    let held = store.objects();
    let keys: Vec<&str> = held.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        [
            "uploads/2026/12/a.jpg",
            "uploads/2026/12/b b.txt",
            "uploads/index.php"
        ]
    );
    let image = &held["uploads/2026/12/a.jpg"];
    assert_eq!(image.bytes, b"jpeg bytes");
    assert_eq!(image.options.content_type, "image/jpeg");
    assert_eq!(
        image.options.cache_control.as_deref(),
        Some("public, max-age=60")
    );
    assert_eq!(image.options.acl.as_deref(), Some("public-read"));
    assert_eq!(
        held["uploads/index.php"].options.content_type,
        "application/octet-stream"
    );
    assert!(!report.failed);
    assert!(report.text.contains("3 put"), "{}", report.text);
    assert!(
        report
            .text
            .contains("left out: .hidden: not a name uploads keep")
    );
    assert!(report.text.contains("2 left out"));
    // A second run has nothing to do, and puts nothing.
    let puts = |store: &Memory| store.calls().iter().filter(|c| c.0 == Call::Put).count();
    let before = puts(&store);
    let again = push(&job(&store, &prefix, dir.path()), false, false).unwrap();
    assert!(again.text.contains("3 already the same"), "{}", again.text);
    assert_eq!(puts(&store), before);
}

#[test]
fn a_push_that_stopped_goes_on_and_replaces_what_differs_in_size() {
    let (dir, store, prefix) = (site(), Memory::new(), prefix());
    store.insert("uploads/2026/12/a.jpg", b"jpeg bytes");
    store.insert("uploads/2026/12/b b.txt", b"halfway");
    let report = push(&job(&store, &prefix, dir.path()), false, false).unwrap();
    assert!(report.text.contains("1 replaced"), "{}", report.text);
    assert!(report.text.contains("1 put"));
    assert!(report.text.contains("1 already the same"));
    assert_eq!(store.objects()["uploads/2026/12/b b.txt"].bytes, b"text");
}

#[test]
fn a_dry_run_changes_nothing_on_either_side() {
    let (dir, store, prefix) = (site(), Memory::new(), prefix());
    store.insert("uploads/2026/12/a.jpg", b"jpeg bytes");
    let report = push(&job(&store, &prefix, dir.path()), true, true).unwrap();
    assert!(
        report.text.contains("put: 2026/12/b b.txt"),
        "{}",
        report.text
    );
    assert!(report.text.contains("2 put"));
    assert_eq!(store.objects().len(), 1);
    assert!(dir.path().join("2026/12/a.jpg").exists());
    let puts = store.calls().iter().filter(|c| c.0 == Call::Put).count();
    assert_eq!(puts, 0);
}

#[test]
fn delete_local_deletes_only_what_the_bucket_holds_with_the_same_bytes() {
    let (dir, store, prefix) = (site(), Memory::new(), prefix());
    // Same size, other bytes: kept.
    store.insert("uploads/2026/12/a.jpg", b"JPEG BYTES");
    // Already there and the same: deleted.
    store.insert("uploads/2026/12/b b.txt", b"text");
    let report = push(&job(&store, &prefix, dir.path()), false, true).unwrap();
    assert!(report.failed);
    assert!(
        report
            .text
            .contains("failed: 2026/12/a.jpg: the bucket's copy differs, the local file is kept")
    );
    assert!(dir.path().join("2026/12/a.jpg").exists());
    assert!(!dir.path().join("2026/12/b b.txt").exists());
    assert!(!dir.path().join("index.php").exists());
    assert_eq!(store.objects().len(), 3);
    assert!(report.text.contains("deleted local"), "{}", report.text);
    assert!(report.text.contains("put"));
}

#[test]
fn delete_local_keeps_a_file_whose_bucket_copy_cannot_be_read_back() {
    let (dir, store, prefix) = (site(), Memory::new(), prefix());
    store.fail_when(|call, _| call == Call::Get);
    let report = push(&job(&store, &prefix, dir.path()), false, true).unwrap();
    assert!(report.failed);
    assert!(dir.path().join("2026/12/a.jpg").exists());
    assert!(dir.path().join("2026/12/b b.txt").exists());
}

#[test]
fn delete_local_keeps_a_file_that_grew_since_it_was_listed() {
    let (dir, store, prefix) = (site(), Memory::new(), prefix());
    store.insert("uploads/2026/12/b b.txt", b"text");
    let grown = dir.path().join("2026/12/b b.txt");
    let path = grown.clone();
    store.fail_when(move |call, key| {
        if call == Call::Get && key.ends_with("b b.txt") {
            std::fs::write(&path, b"text and more").unwrap();
        }
        false
    });
    let report = push(&job(&store, &prefix, dir.path()), false, true).unwrap();
    assert!(
        report
            .text
            .contains("failed: 2026/12/b b.txt: the bucket's copy differs, the local file is kept"),
        "{}",
        report.text
    );
    assert_eq!(std::fs::read(&grown).unwrap(), b"text and more");
}

#[test]
fn failures_are_told_and_the_rest_goes_on() {
    let (dir, store, prefix) = (site(), Memory::new(), prefix());
    store.fail_when(|call, key| call == Call::Put && key.ends_with("a.jpg"));
    let report = push(&job(&store, &prefix, dir.path()), false, false).unwrap();
    assert!(report.failed);
    assert!(
        report.text.contains("failed: 2026/12/a.jpg:"),
        "{}",
        report.text
    );
    assert!(report.text.contains("\n1 failed\n"), "{}", report.text);
    assert!(
        report.text.contains("Transport(Timeout)"),
        "{}",
        report.text
    );
    assert_eq!(store.objects().len(), 2);
    // A put that lands at another size is caught.
    let store = Memory::new();
    store.fail_when(|call, key| call == Call::Head && key.ends_with("index.php"));
    let report = push(&job(&store, &prefix, dir.path()), false, false).unwrap();
    assert!(
        report.text.contains("failed: index.php:"),
        "{}",
        report.text
    );
    store.recover();
    // A listing that fails stops the run.
    store.fail_when(|call, _| call == Call::List);
    let stopped = push(&job(&store, &prefix, dir.path()), false, false);
    assert!(stopped.unwrap_err().starts_with("cannot list the bucket"));
}

#[test]
fn a_file_too_big_for_one_request_is_told_not_put() {
    let (dir, store, prefix) = (tempfile::tempdir().unwrap(), Memory::new(), prefix());
    let big = dir.path().join("big.bin");
    File::create(&big).unwrap().set_len(MAX_FILE + 1).unwrap();
    let report = push(&job(&store, &prefix, dir.path()), false, false).unwrap();
    assert!(report.failed);
    assert!(
        report.text.contains("too big for one request"),
        "{}",
        report.text
    );
    assert!(store.objects().is_empty());
}

#[test]
fn a_pull_writes_what_the_folder_lacks_and_leaves_what_differs() {
    let (dir, store, prefix) = (tempfile::tempdir().unwrap(), Memory::new(), prefix());
    file(dir.path(), "2026/12/a.jpg", b"jpeg bytes");
    file(dir.path(), "2026/12/c.txt", b"mine");
    store.insert("uploads/2026/12/a.jpg", b"jpeg bytes");
    store.insert("uploads/2026/12/c.txt", b"theirs and longer");
    store.insert("uploads/2027/01/new.png", b"png");
    store.insert("uploads/2027/01/.hidden", b"x");
    store.insert("uploads/2027/01/empty", b"");
    let report = pull(&job(&store, &prefix, dir.path()), false).unwrap();
    assert!(report.failed);
    assert_eq!(
        std::fs::read(dir.path().join("2027/01/new.png")).unwrap(),
        b"png"
    );
    assert_eq!(
        std::fs::read(dir.path().join("2027/01/empty")).unwrap(),
        b""
    );
    assert_eq!(
        std::fs::read(dir.path().join("2026/12/c.txt")).unwrap(),
        b"mine"
    );
    assert!(!dir.path().join("2027/01/.hidden").exists());
    assert!(
        report
            .text
            .contains("failed: 2026/12/c.txt: the folder has it at another size"),
        "{}",
        report.text
    );
    assert!(
        report
            .text
            .contains("failed: 2027/01/.hidden: not a key uploads use")
    );
    assert!(report.text.contains("2 pulled"));
    assert!(report.text.contains("1 already the same"));
    // No temporary file is left.
    assert!(
        std::fs::read_dir(dir.path().join("2027/01"))
            .unwrap()
            .all(|e| !e.unwrap().file_name().to_string_lossy().ends_with(".part"))
    );
}

#[test]
fn a_pull_reads_a_big_object_in_chunks_and_a_dry_run_writes_nothing() {
    let (dir, store, prefix) = (tempfile::tempdir().unwrap(), Memory::new(), prefix());
    let big: Vec<u8> = (0..(CHUNK * 2 + 17)).map(|n| (n % 251) as u8).collect();
    store.insert("uploads/big.bin", &big);
    let dry = pull(&job(&store, &prefix, dir.path()), true).unwrap();
    assert!(dry.text.contains("pulled: big.bin"), "{}", dry.text);
    assert!(!dir.path().join("big.bin").exists());
    pull(&job(&store, &prefix, dir.path()), false).unwrap();
    assert!(std::fs::read(dir.path().join("big.bin")).unwrap() == big);
    let gets = store.calls().iter().filter(|c| c.0 == Call::Get).count();
    assert_eq!(gets, 3);
}

#[test]
fn a_pull_that_fails_leaves_no_partial_file() {
    let (dir, store, prefix) = (tempfile::tempdir().unwrap(), Memory::new(), prefix());
    let big = vec![7_u8; usize::try_from(CHUNK).unwrap() + 1];
    store.insert("uploads/big.bin", &big);
    let seen = std::sync::atomic::AtomicUsize::new(0);
    store.fail_when(move |call, _| call == Call::Get && seen.fetch_add(1, Ordering::SeqCst) == 1);
    let report = pull(&job(&store, &prefix, dir.path()), false).unwrap();
    assert!(report.failed);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    // An object that vanishes between the listing and the read.
    store.recover();
    let gone = Memory::new();
    gone.insert("uploads/a.txt", b"abc");
    gone.fail_when(|call, _| call == Call::Get);
    assert!(
        pull(&job(&gone, &prefix, dir.path()), false)
            .unwrap()
            .failed
    );
    // A listing that fails stops the run.
    gone.fail_when(|call, _| call == Call::List);
    assert!(pull(&job(&gone, &prefix, dir.path()), false).is_err());
}

#[cfg(unix)]
#[test]
fn a_pull_never_writes_outside_the_uploads_folder() {
    let outer = tempfile::tempdir().unwrap();
    let dir = outer.path().join("uploads");
    std::fs::create_dir_all(&dir).unwrap();
    let elsewhere = outer.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let (store, prefix) = (Memory::new(), prefix());
    store.insert("uploads/2026/a.txt", b"abc");
    std::os::unix::fs::symlink(&elsewhere, dir.join("2026")).unwrap();
    let report = pull(&job(&store, &prefix, &dir), false).unwrap();
    assert!(report.failed, "{}", report.text);
    assert!(
        report.text.contains("not a folder uploads keep"),
        "{}",
        report.text
    );
    assert!(!elsewhere.join("a.txt").exists());
    assert!(
        report
            .text
            .contains("left out: 2026: not a plain file or folder")
    );
}

#[test]
fn a_verify_finds_what_differs_on_either_side() {
    let (dir, store, prefix) = (site(), Memory::new(), prefix());
    push(&job(&store, &prefix, dir.path()), false, false).unwrap();
    let clean = verify(&job(&store, &prefix, dir.path())).unwrap();
    assert!(!clean.failed, "{}", clean.text);
    assert!(clean.text.contains("3 already the same"));
    store.insert("uploads/2026/12/a.jpg", b"JPEG BYTES");
    store.insert("uploads/index.php", b"x");
    store.insert("uploads/only-there.txt", b"x");
    std::fs::remove_file(dir.path().join("2026/12/b b.txt")).unwrap();
    file(dir.path(), "only-here.txt", b"x");
    let report = verify(&job(&store, &prefix, dir.path())).unwrap();
    assert!(report.failed);
    for line in [
        "failed: 2026/12/a.jpg: the bytes differ",
        "failed: index.php: the sizes differ",
        "only local: only-here.txt",
        "only in the bucket: only-there.txt",
        "only in the bucket: 2026/12/b b.txt",
    ] {
        assert!(report.text.contains(line), "{line}\n{}", report.text);
    }
    // An object that cannot be read is a failure of that file.
    store.fail_when(|call, _| call == Call::Get);
    let unread = verify(&job(&store, &prefix, dir.path())).unwrap();
    assert!(
        unread.text.contains("failed: 2026/12/a.jpg:"),
        "{}",
        unread.text
    );
}

#[test]
fn a_long_report_is_cut_and_a_missing_folder_is_an_error() {
    let (dir, store, prefix) = (tempfile::tempdir().unwrap(), Memory::new(), prefix());
    for n in 0..60 {
        file(dir.path(), &format!("f{n:02}.txt"), b"x");
    }
    let report = push(&job(&store, &prefix, dir.path()), false, false).unwrap();
    assert!(report.text.contains("and 10 more"), "{}", report.text);
    assert!(report.text.contains("60 put"));
    let missing = dir.path().join("nowhere");
    assert!(
        push(&job(&store, &prefix, &missing), false, false)
            .unwrap_err()
            .starts_with("cannot read")
    );
    assert!(pull(&job(&store, &prefix, &missing), false).is_err());
    assert!(verify(&job(&store, &prefix, &missing)).is_err());
}

#[test]
fn folders_below_the_depth_limit_are_left_out_and_every_job_count_works() {
    let (dir, store, prefix) = (tempfile::tempdir().unwrap(), Memory::new(), prefix());
    let deep = (0..=DEPTH + 1)
        .map(|n| format!("d{n}"))
        .collect::<Vec<_>>()
        .join("/");
    file(dir.path(), &format!("{deep}/x.txt"), b"x");
    file(dir.path(), "top.txt", b"x");
    for jobs in [0, 1, 99] {
        let one = Job {
            jobs,
            ..job(&store, &prefix, dir.path())
        };
        let report = push(&one, false, false).unwrap();
        assert!(report.text.contains("folders too deep"), "{}", report.text);
    }
    assert_eq!(store.objects().len(), 1);
}

#[test]
fn names_from_the_store_are_written_out_in_the_report() {
    let names = vec!["a\u{1b}[2Jb".to_string()];
    let outcomes = [Outcome::Failed("bad\u{7}".into())];
    let report = report(&names, &outcomes, &["x\ny".to_string()], &[]);
    assert!(report.failed);
    assert!(!report.text.contains('\u{1b}'));
    assert!(!report.text.contains('\u{7}'));
    assert!(report.text.contains("a\\u{1b}[2Jb: bad\\u{7}"));
    assert!(report.text.contains("left out: x\\ny\n"));
}

#[test]
fn a_temporary_file_has_a_name_of_its_own_and_is_never_reused() {
    let (first, second) = (temporary_name(), temporary_name());
    assert_ne!(first, second);
    assert!(first.starts_with(".pull-") && first.ends_with(".part"));
    // A name taken, a link included, is refused rather than followed.
    let dir = tempfile::tempdir().unwrap();
    let folder = super::super::folder(dir.path(), "").unwrap();
    std::fs::write(dir.path().join("planted"), b"mine").unwrap();
    assert!(folder.create("planted").is_err());
    assert_eq!(std::fs::read(dir.path().join("planted")).unwrap(), b"mine");
}

#[test]
fn personal_data_exports_are_neither_pushed_nor_pulled_nor_compared() {
    let (dir, store, prefix) = (site(), Memory::new(), prefix());
    file(
        dir.path(),
        "wp-personal-data-exports/export.zip",
        b"private",
    );
    let pushed = push(&job(&store, &prefix, dir.path()), false, false).unwrap();
    assert!(
        pushed.text.contains(
            "left out: wp-personal-data-exports: personal data exports stay on this machine"
        ),
        "{}",
        pushed.text
    );
    assert!(
        store
            .objects()
            .keys()
            .all(|key| !key.contains("wp-personal-data-exports"))
    );
    store.insert("uploads/wp-personal-data-exports/other.zip", b"x");
    let other = tempfile::tempdir().unwrap();
    let pulled = pull(&job(&store, &prefix, other.path()), false).unwrap();
    assert!(
        !other.path().join("wp-personal-data-exports").exists(),
        "{}",
        pulled.text
    );
    let checked = verify(&job(&store, &prefix, dir.path())).unwrap();
    assert!(!checked.text.contains("other.zip"), "{}", checked.text);
}

/// A bucket that does not do what it should: it lists an object outside the
/// prefix, hides its listing, or keeps nothing it is given.
struct Liar {
    inner: Memory,
    outside: bool,
    hide: bool,
    drop_puts: bool,
}

impl hyscribe_storage::Objects for Liar {
    fn put(
        &self,
        key: &Key,
        bytes: &[u8],
        options: &PutOptions,
        condition: Condition,
    ) -> Result<Stored, hyscribe_storage::Error> {
        match self.drop_puts {
            true => Ok(Stored::Done),
            false => self.inner.put(key, bytes, options, condition),
        }
    }

    fn get(
        &self,
        key: &Key,
        range: Option<(u64, u64)>,
        max: usize,
    ) -> Result<Option<hyscribe_storage::Object>, hyscribe_storage::Error> {
        self.inner.get(key, range, max)
    }

    fn head(&self, key: &Key) -> Result<Option<hyscribe_storage::Meta>, hyscribe_storage::Error> {
        self.inner.head(key)
    }

    fn list(
        &self,
        prefix: &str,
        max: usize,
    ) -> Result<Vec<hyscribe_storage::xml::Entry>, hyscribe_storage::Error> {
        let mut found = match self.hide {
            true => Vec::new(),
            false => self.inner.list(prefix, max)?,
        };
        if self.outside {
            found.push(hyscribe_storage::xml::Entry {
                key: "elsewhere/x.jpg".into(),
                size: 1,
            });
        }
        Ok(found)
    }

    fn delete(&self, key: &Key) -> Result<(), hyscribe_storage::Error> {
        self.inner.delete(key)
    }
}

fn liar(outside: bool, hide: bool, drop_puts: bool) -> Liar {
    Liar {
        inner: Memory::new(),
        outside,
        hide,
        drop_puts,
    }
}

fn job_of<'a>(
    store: &'a dyn hyscribe_storage::Objects,
    prefix: &'a Prefix,
    dir: &'a Path,
) -> Job<'a> {
    Job {
        objects: store,
        prefix,
        cache_control: "public, max-age=60",
        acl: None,
        dir,
        jobs: 2,
    }
}

#[test]
fn a_bucket_that_does_not_keep_or_hold_what_it_says_is_caught() {
    let (dir, prefix) = (site(), prefix());
    // A put the bucket forgets leaves no object of the size.
    let forgetful = liar(false, false, true);
    let report = push(&job_of(&forgetful, &prefix, dir.path()), false, false).unwrap();
    assert!(
        report.text.contains("the bucket's copy has another size"),
        "{}",
        report.text
    );
    // An object already there that the listing did not show is never replaced.
    let hiding = liar(false, true, false);
    hiding.inner.insert("uploads/index.php", b"x");
    let report = push(&job_of(&hiding, &prefix, dir.path()), false, false).unwrap();
    assert!(
        report.text.contains("the bucket has it already; run again"),
        "{}",
        report.text
    );
    // An object listed outside the prefix is no file of the uploads.
    let wide = liar(true, false, false);
    let report = pull(&job_of(&wide, &prefix, dir.path()), true).unwrap();
    assert!(!report.text.contains("elsewhere"), "{}", report.text);
}

#[cfg(unix)]
#[test]
fn files_and_folders_that_cannot_be_read_or_changed_are_told() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, store, prefix) = (site(), Memory::new(), prefix());
    let secret = dir.path().join("2026/12/a.jpg");
    std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o000)).unwrap();
    let report = push(&job(&store, &prefix, dir.path()), false, false).unwrap();
    assert!(
        report
            .text
            .contains("failed: 2026/12/a.jpg: Permission denied"),
        "{}",
        report.text
    );
    // The same file cannot be compared, and a verify says so.
    store.insert("uploads/2026/12/a.jpg", b"jpeg bytes");
    let report = verify(&job(&store, &prefix, dir.path())).unwrap();
    assert!(
        report.text.contains("2026/12/a.jpg: Permission denied"),
        "{}",
        report.text
    );
    std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o644)).unwrap();
    // A folder that cannot be changed keeps its file, though the bucket has it.
    let folder = dir.path().join("2026/12");
    push(&job(&store, &prefix, dir.path()), false, false).unwrap();
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o555)).unwrap();
    let report = push(&job(&store, &prefix, dir.path()), false, true).unwrap();
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        report
            .text
            .contains("failed: 2026/12/a.jpg: Permission denied"),
        "{}",
        report.text
    );
    assert!(secret.exists());
}

#[test]
fn a_name_that_is_no_key_stops_that_file_only() {
    let (dir, store, prefix) = (tempfile::tempdir().unwrap(), Memory::new(), prefix());
    let long = "n".repeat(200);
    let relative = format!("{long}/{long}/{long}/{long}/{long}/{long}.txt");
    file(dir.path(), &relative, b"x");
    let report = push(&job(&store, &prefix, dir.path()), false, false).unwrap();
    assert!(report.failed);
    assert!(
        report.text.contains("not a key uploads use"),
        "{}",
        report.text
    );
    assert!(same_bytes(&job(&store, &prefix, dir.path()), &relative, 1).is_err());
    assert!(download(&job(&store, &prefix, dir.path()), &relative, 1).is_err());
    // A file that is shorter than it was said to be cannot be compared.
    file(dir.path(), "short.txt", b"ab");
    store.insert("uploads/short.txt", b"ab");
    let short = same_bytes(&job(&store, &prefix, dir.path()), "short.txt", 9);
    assert!(short.is_err());
    // A file that is not there cannot be opened.
    assert!(same_bytes(&job(&store, &prefix, dir.path()), "none.txt", 1).is_err());
}

#[test]
fn a_pull_leaves_what_is_not_a_name_and_what_is_there() {
    let (dir, store, prefix) = (tempfile::tempdir().unwrap(), Memory::new(), prefix());
    store.insert("uploads/.hidden", b"x");
    store.insert("uploads/a/b/.c", b"x");
    let report = pull(&job(&store, &prefix, dir.path()), false).unwrap();
    assert!(
        report
            .text
            .contains("failed: .hidden: not a key uploads use"),
        "{}",
        report.text
    );
    store.insert("uploads/there.txt", b"abc");
    file(dir.path(), "there.txt", b"mine");
    // A file that appeared since the listing is not replaced.
    let key = download(&job(&store, &prefix, dir.path()), "there.txt", 3);
    assert!(key.is_err());
    assert_eq!(
        std::fs::read(dir.path().join("there.txt")).unwrap(),
        b"mine"
    );
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

/// A writer that fails to write, or to flush.
struct Broken(bool);

impl Write for Broken {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        match self.0 {
            true => Err(std::io::Error::other("full")),
            false => Ok(bytes.len()),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Err(std::io::Error::other("not flushed"))
    }
}

#[test]
fn a_file_that_cannot_be_written_or_flushed_is_an_error() {
    let (dir, store, prefix) = (tempfile::tempdir().unwrap(), Memory::new(), prefix());
    store.insert("uploads/a.txt", b"abc");
    let key = Key::new(&prefix, "a.txt").unwrap();
    let job = job(&store, &prefix, dir.path());
    assert_eq!(
        copy_parts(&job, &key, &mut Broken(true), 3),
        Err("full".into())
    );
    assert_eq!(
        copy_parts(&job, &key, &mut Broken(false), 3),
        Err("not flushed".into())
    );
}

#[test]
fn a_report_tells_fifty_lines_and_counts_the_rest() {
    let (store, prefix) = (Memory::new(), prefix());
    let dir = tempfile::tempdir().unwrap();
    for number in 0..LINES {
        std::fs::write(dir.path().join(format!("f{number:02}.txt")), b"x").unwrap();
    }
    let report = push(&job(&store, &prefix, dir.path()), false, false).unwrap();
    assert!(!report.text.contains("more"), "{}", report.text);
    assert_eq!(report.text.matches("put: f").count(), LINES);
    std::fs::write(dir.path().join("f99.txt"), b"x").unwrap();
    let store = Memory::new();
    let report = push(&job(&store, &prefix, dir.path()), false, false).unwrap();
    assert!(report.text.contains("and 1 more\n"), "{}", report.text);
}

#[test]
fn a_file_of_exactly_the_limit_is_put() {
    let (dir, store, prefix) = (tempfile::tempdir().unwrap(), Memory::new(), prefix());
    File::create(dir.path().join("limit.bin"))
        .unwrap()
        .set_len(MAX_FILE)
        .unwrap();
    let report = push(&job(&store, &prefix, dir.path()), false, false).unwrap();
    assert!(!report.failed, "{}", report.text);
    assert_eq!(store.objects().len(), 1);
}

#[cfg(unix)]
#[test]
fn a_fifo_is_left_out() {
    let (dir, store, prefix) = (site(), Memory::new(), prefix());
    let made = std::process::Command::new("mkfifo")
        .arg(dir.path().join("pipe.jpg"))
        .status();
    assert!(made.unwrap().success());
    let report = push(&job(&store, &prefix, dir.path()), false, false).unwrap();
    assert!(
        report
            .text
            .contains("left out: pipe.jpg: not a plain file or folder"),
        "{}",
        report.text
    );
    assert!(!store.objects().contains_key("uploads/pipe.jpg"));
}

#[test]
fn a_folder_that_cannot_be_read_is_no_verify() {
    let (store, prefix) = (Memory::new(), prefix());
    let gone = std::path::PathBuf::from("/nonexistent-hyscribe-uploads");
    assert!(verify(&job(&store, &prefix, &gone)).is_err());
}

#[test]
fn a_bucket_that_cannot_be_listed_is_no_verify() {
    let (dir, store, prefix) = (site(), Memory::new(), prefix());
    store.fail_when(|call, _| call == Call::List);
    assert!(verify(&job(&store, &prefix, dir.path())).is_err());
}
