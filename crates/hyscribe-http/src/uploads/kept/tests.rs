// SPDX-License-Identifier: AGPL-3.0-or-later

#[cfg(unix)]
use std::os::unix::fs::symlink;
use std::path::Path;
use std::sync::Arc;

use hyscribe_config::ImageLimits;

use super::*;
use crate::uploads::ByPath;

fn uploads(dir: &Path) -> Uploads {
    Uploads::new(dir.into(), 1 << 20, ImageLimits::default())
}

fn bucketed(exports: Option<&Path>) -> Uploads {
    let values: std::collections::HashMap<String, String> = [
        ("STORAGE", "s3"),
        ("STORAGE_BUCKET", "test-bucket"),
        ("STORAGE_REGION", "us-east-1"),
        ("STORAGE_ACCESS_KEY_ID", "id"),
        ("STORAGE_SECRET_ACCESS_KEY", "secret"),
        ("STORAGE_PREFIX", "site/uploads"),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_string(), value.to_string()))
    .collect();
    let hyscribe_config::storage::Storage::S3(config) =
        hyscribe_config::storage::storage(&values).unwrap()
    else {
        unreachable!()
    };
    let store = Arc::new(hyscribe_storage::memory::Memory::new());
    let objects = store as Arc<dyn hyscribe_storage::Objects>;
    let uploads = Uploads::bucket(objects, &config, 1 << 20, ImageLimits::default());
    match exports {
        Some(dir) => uploads.with_exports_in(dir.to_path_buf()),
        None => uploads,
    }
}

/// A folder is made kept from the web, and a file is appended to, started
/// over, read in pieces, listed and deleted.
#[test]
fn files_are_kept_appended_read_listed_and_removed() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    assert_eq!(uploads.kept_list("wc-logs").unwrap(), []);
    let folder = dir.path().join("wc-logs");
    assert_eq!(std::fs::read(folder.join("index.html")).unwrap(), b"");
    assert_eq!(
        std::fs::read(folder.join(".htaccess")).unwrap(),
        b"deny from all"
    );
    let file = ("wc-logs", "a.log");
    assert_eq!(uploads.kept_append(file, b"abc", false).unwrap(), 3);
    assert_eq!(uploads.kept_append(file, b"def", false).unwrap(), 6);
    assert_eq!(uploads.kept_read(file, (2, 3)).unwrap(), b"cde");
    assert_eq!(uploads.kept_read(file, (4, 99)).unwrap(), b"ef");
    // An offset no file has fails the seek.
    assert!(uploads.kept_read(file, (u64::MAX, 1)).is_err());
    assert_eq!(uploads.kept_read(file, (9, 5)).unwrap(), b"");
    assert_eq!(uploads.kept_read(file, (0, 0)).unwrap(), b"");
    assert_eq!(uploads.kept_append(file, b"xy", true).unwrap(), 2);
    assert_eq!(uploads.kept_read(file, (0, 9)).unwrap(), b"xy");
    assert_eq!(
        uploads
            .kept_append(("wc-logs", "b.csv"), b"", false)
            .unwrap(),
        0
    );
    let listed = uploads.kept_list("wc-logs").unwrap();
    let names: Vec<_> = listed
        .iter()
        .map(|(name, size, _)| (name.as_str(), *size))
        .collect();
    assert_eq!(names, [("a.log", 2), ("b.csv", 0)]);
    assert!(
        listed
            .iter()
            .all(|(_, _, modified)| *modified > 1_000_000_000)
    );
    assert_eq!(std::fs::read(folder.join("a.log")).unwrap(), b"xy");
    // A name a file is not kept under is a file that is not there.
    let missing = uploads.kept_read(("wc-logs", "none"), (0, 1)).unwrap_err();
    assert_eq!(missing.kind(), std::io::ErrorKind::NotFound);
    assert!(uploads.kept_remove(file).unwrap());
    assert!(!uploads.kept_remove(file).unwrap());
    assert!(!folder.join("a.log").exists());
}

/// An upload is kept once, and a name taken is refused.
#[test]
fn an_upload_is_kept_where_no_file_is() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    let file = ("woocommerce_uploads", "import.csv");
    assert_eq!(uploads.kept_new(file, b"id,name\n1,a\n").unwrap(), 12);
    let again = uploads.kept_new(file, b"other").unwrap_err();
    assert_eq!(again.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(uploads.kept_read(file, (0, 99)).unwrap(), b"id,name\n1,a\n");
    // Appended to, a kept file is its own: no link to the upload's bytes.
    assert_eq!(uploads.kept_append(file, b"2,b\n", false).unwrap(), 16);
}

/// A folder holds 512 files: a new one is refused past them, one there is
/// still appended to, and a file holds 256 MiB.
#[test]
fn a_folder_and_a_file_are_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    assert_eq!(uploads.kept_list("full").unwrap(), []);
    for n in 0..MAX_FILES {
        std::fs::write(dir.path().join(format!("full/f{n}.log")), b"").unwrap();
    }
    // The folder's own files and a hidden one are not counted.
    std::fs::write(dir.path().join("full/.hidden"), b"").unwrap();
    assert_eq!(uploads.kept_list("full").unwrap().len(), MAX_FILES);
    let refused = uploads
        .kept_append(("full", "new.log"), b"x", false)
        .unwrap_err();
    assert_eq!(
        refused.to_string(),
        "the folder holds as many files as it may"
    );
    assert!(uploads.kept_new(("full", "new.log"), b"x").is_err());
    // An upload past a file's bound is refused, in a folder with room.
    let past = vec![0; usize::try_from(MAX_FILE).unwrap() + 1];
    let refused = uploads.kept_new(("roomy", "a.log"), &past).unwrap_err();
    assert_eq!(refused.to_string(), "past what a file may hold");
    assert!(!dir.path().join("roomy/a.log").exists());
    assert!(!dir.path().join("full/new.log").exists());
    assert_eq!(
        uploads
            .kept_append(("full", "f0.log"), b"x", false)
            .unwrap(),
        1
    );
    let big = dir.path().join("full/f1.log");
    std::fs::File::options()
        .write(true)
        .open(&big)
        .unwrap()
        .set_len(MAX_FILE)
        .unwrap();
    assert!(
        uploads
            .kept_append(("full", "f1.log"), b"x", false)
            .is_err()
    );
    assert_eq!(std::fs::metadata(&big).unwrap().len(), MAX_FILE);
    // A file that comes to exactly the bound is kept, one byte more is not.
    let edge = dir.path().join("full/f2.log");
    std::fs::File::options()
        .write(true)
        .open(&edge)
        .unwrap()
        .set_len(MAX_FILE - 1)
        .unwrap();
    let file = ("full", "f2.log");
    assert_eq!(uploads.kept_append(file, b"x", false).unwrap(), MAX_FILE);
    assert!(uploads.kept_append(file, b"x", false).is_err());
    assert_eq!(std::fs::metadata(&edge).unwrap().len(), MAX_FILE);
    // A restart empties it first.
    assert_eq!(
        uploads.kept_append(("full", "f1.log"), b"x", true).unwrap(),
        1
    );
}

/// A folder whose `.htaccess` does not keep it from the web is not used,
/// and a link in place of a folder or a file is never followed.
#[cfg(unix)]
#[test]
fn a_folder_open_to_the_web_or_a_link_is_not_used() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("secret.txt"), b"secret").unwrap();
    let uploads = uploads(dir.path());
    std::fs::create_dir_all(dir.path().join("open")).unwrap();
    std::fs::write(dir.path().join("open/.htaccess"), b"Options -Indexes").unwrap();
    let refused = uploads.kept_list("open").unwrap_err();
    assert_eq!(refused.to_string(), "the folder is not kept from the web");
    assert!(uploads.kept_append(("open", "a.log"), b"x", false).is_err());
    assert!(!dir.path().join("open/a.log").exists());
    // A folder that is a link.
    symlink(outside.path(), dir.path().join("linked")).unwrap();
    assert!(uploads.kept_list("linked").is_err());
    assert!(
        uploads
            .kept_append(("linked", "a.log"), b"x", false)
            .is_err()
    );
    assert!(!outside.path().join("a.log").exists());
    // Files that are links, or folders, are neither listed, read, appended
    // to nor deleted.
    assert_eq!(uploads.kept_list("mine").unwrap(), []);
    let mine = dir.path().join("mine");
    symlink(outside.path().join("secret.txt"), mine.join("link.log")).unwrap();
    std::fs::create_dir(mine.join("sub.log")).unwrap();
    assert_eq!(uploads.kept_list("mine").unwrap(), []);
    assert!(uploads.kept_read(("mine", "link.log"), (0, 9)).is_err());
    assert!(
        uploads
            .kept_append(("mine", "link.log"), b"x", false)
            .is_err()
    );
    assert!(
        uploads
            .kept_append(("mine", "sub.log"), b"x", false)
            .is_err()
    );
    assert!(!uploads.kept_remove(("mine", "link.log")).unwrap());
    assert!(!uploads.kept_remove(("mine", "sub.log")).unwrap());
    assert_eq!(
        std::fs::read(outside.path().join("secret.txt")).unwrap(),
        b"secret"
    );
    assert!(mine.join("sub.log").is_dir());
    // A folder path that leaves the uploads.
    assert!(uploads.kept_list("../x").is_err());
}

/// With a bucket the files lie on this machine, beside the exports, and
/// without that folder nothing is kept.
#[test]
fn a_bucket_keeps_the_files_on_this_machine() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = bucketed(Some(dir.path()));
    let file = ("wc-logs", "a.log");
    assert_eq!(uploads.kept_append(file, b"abc", false).unwrap(), 3);
    assert_eq!(
        std::fs::read(dir.path().join("wc-logs/a.log")).unwrap(),
        b"abc"
    );
    assert_eq!(uploads.kept_list("wc-logs").unwrap().len(), 1);
    let none = bucketed(None);
    assert!(none.kept_in().is_none());
    assert!(none.kept_list("wc-logs").is_err());
    assert!(none.kept_read(file, (0, 1)).is_err());
    assert!(none.kept_append(file, b"x", false).is_err());
    assert!(none.kept_new(file, b"x").is_err());
    assert!(none.kept_remove(file).is_err());
}

/// The append by path, Windows's way, makes the file and adds to it or
/// starts it over.
#[test]
fn the_append_by_path_adds_or_starts_over() {
    let dir = tempfile::tempdir().unwrap();
    let folder = ByPath(dir.path().to_path_buf());
    for (restart, bytes, held) in [
        (false, &b"ab"[..], "ab"),
        (false, b"c", "abc"),
        (true, b"d", "d"),
    ] {
        let mut file = folder.append("a.log", restart).unwrap();
        std::io::Write::write_all(&mut file, bytes).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.path().join("a.log")).unwrap(),
            held
        );
    }
}

/// An upload of the bound's size is kept, one byte past it is not.
#[test]
fn an_upload_is_bounded_by_the_file_size() {
    let max = usize::try_from(MAX_FILE).unwrap();
    assert!(!past_a_file(max - 1));
    assert!(!past_a_file(max));
    assert!(past_a_file(max + 1));
    assert!(past_a_file(max + 2));
}

/// A folder that holds its own `index.html` keeps it as it is, and the
/// `.htaccess` it lacks is written.
#[test]
fn a_folder_with_its_index_gets_the_missing_htaccess() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    let folder = dir.path().join("own");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("index.html"), b"mine").unwrap();
    assert_eq!(uploads.kept_list("own").unwrap(), []);
    assert_eq!(std::fs::read(folder.join("index.html")).unwrap(), b"mine");
    assert_eq!(
        std::fs::read(folder.join(".htaccess")).unwrap(),
        b"deny from all"
    );
}
