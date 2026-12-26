// SPDX-License-Identifier: AGPL-3.0-or-later

#[cfg(unix)]
use std::os::unix::fs::symlink;
use std::path::Path;
use std::sync::Arc;

use hyscribe_config::ImageLimits;

use super::*;

fn uploads(dir: &Path) -> Uploads {
    Uploads::new(dir.into(), 1 << 20, ImageLimits::default())
}

pub(crate) fn bucketed() -> Uploads {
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
    Uploads::bucket(objects, &config, 1 << 20, ImageLimits::default())
}

fn granted() -> Vec<String> {
    vec!["assets".to_string(), "more".to_string()]
}

/// A file is written where none is, replaced when its bytes differ, and left
/// alone when they are the same; its folder is made as the uploads' are.
#[test]
fn a_file_is_written_replaced_and_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    let put = |bytes: &[u8]| uploads.put_public(("assets", "a.css"), bytes, &granted());
    assert_eq!(put(b"a{}").unwrap(), Put::Written);
    let file = dir.path().join("assets/a.css");
    assert_eq!(std::fs::read(&file).unwrap(), b"a{}");
    assert_eq!(put(b"a{}").unwrap(), Put::Same);
    assert_eq!(put(b"b{}").unwrap(), Put::Written);
    assert_eq!(std::fs::read(&file).unwrap(), b"b{}");
    // Same size, other bytes.
    assert_eq!(put(b"c{}").unwrap(), Put::Written);
    assert_eq!(std::fs::read(&file).unwrap(), b"c{}");
    let names: Vec<_> = std::fs::read_dir(dir.path().join("assets"))
        .unwrap()
        .collect();
    assert_eq!(names.len(), 1);
}

/// An extension keeps at most so many files and bytes in all its folders;
/// replacing a file counts its own bytes once, and other types or a link
/// are not counted.
#[test]
fn files_and_bytes_are_bounded_in_all_the_folders() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    let put = |at: (&str, &str), bytes: &[u8]| uploads.put_public(at, bytes, &granted()).unwrap();
    for n in 0..MAX_FILES - 1 {
        let name = format!("f{n}.css");
        assert_eq!(put(("assets", &name), b"a"), Put::Written);
    }
    // Not of a written type: not counted.
    std::fs::write(dir.path().join("assets/photo.jpg"), b"x").unwrap();
    #[cfg(unix)]
    symlink(
        dir.path().join("assets/f0.css"),
        dir.path().join("assets/link.css"),
    )
    .unwrap();
    assert_eq!(put(("more", "last.js"), b"a"), Put::Written);
    let full = Put::Full("the extension keeps as many public files as it may");
    assert_eq!(put(("more", "over.js"), b"a"), full);
    // A file there already is replaced past the bound.
    assert_eq!(put(("more", "last.js"), b"b"), Put::Written);
    assert_eq!(put(("more", "last.js"), b"b"), Put::Same);
    std::fs::remove_dir_all(dir.path().join("assets")).unwrap();
    std::fs::remove_dir_all(dir.path().join("more")).unwrap();
    let big = vec![b'a'; MAX_BYTES as usize];
    let by = Put::Full("the extension keeps as many bytes of public files as it may");
    assert_eq!(put(("assets", "big.css"), &big), Put::Written);
    assert_eq!(put(("more", "one.css"), b"a"), by);
    // The file replaced counts for its new bytes only.
    assert_eq!(put(("assets", "big.css"), &big), Put::Same);
    let less = vec![b'b'; MAX_BYTES as usize];
    assert_eq!(put(("assets", "big.css"), &less), Put::Written);
}

/// A file is deleted where a plain file is; a link, a folder and nothing
/// are not.
#[test]
fn a_plain_file_is_deleted_and_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    assert!(!uploads.delete_public(("assets", "a.css")).unwrap());
    let put = uploads.put_public(("assets", "a.css"), b"a", &granted());
    assert_eq!(put.unwrap(), Put::Written);
    std::fs::create_dir(dir.path().join("assets/dir.css")).unwrap();
    assert!(!uploads.delete_public(("assets", "dir.css")).unwrap());
    #[cfg(unix)]
    {
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret.css"), b"s").unwrap();
        let link = dir.path().join("assets/link.css");
        symlink(outside.path().join("secret.css"), link).unwrap();
        assert!(!uploads.delete_public(("assets", "link.css")).unwrap());
        assert!(outside.path().join("secret.css").exists());
    }
    assert!(uploads.delete_public(("assets", "a.css")).unwrap());
    assert!(!dir.path().join("assets/a.css").exists());
}

/// A bucket keeps no public file of an extension.
#[test]
fn a_bucket_keeps_no_public_file() {
    let uploads = bucketed();
    assert!(
        uploads
            .put_public(("assets", "a.css"), b"a", &granted())
            .is_err()
    );
    assert!(uploads.delete_public(("assets", "a.css")).is_err());
}

/// Other files, however many and however listed, do not hide the public
/// ones from the count, and a folder too full to count refuses the write.
#[test]
fn other_files_do_not_hide_the_public_ones() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    let put = |at: (&str, &str)| uploads.put_public(at, b"a", &granted()).unwrap();
    std::fs::create_dir(dir.path().join("assets")).unwrap();
    for n in 0..MAX_FILES + 50 {
        std::fs::write(dir.path().join(format!("assets/a{n:04}.jpg")), b"x").unwrap();
    }
    for n in 0..MAX_FILES {
        let name = format!("z{n}.css");
        assert_eq!(put(("assets", &name)), Put::Written);
    }
    let full = Put::Full("the extension keeps as many public files as it may");
    assert_eq!(put(("assets", "over.css")), full);
    // As many entries as the count looks through, then one more.
    let fill = |n: usize| {
        std::fs::write(dir.path().join(format!("assets/b{n:05}.png")), b"x").unwrap();
    };
    (2 * MAX_FILES + 50..MAX_ENTRIES).for_each(fill);
    assert_eq!(
        uploads
            .put_public(("assets", "z0.css"), b"b", &granted())
            .unwrap(),
        Put::Written
    );
    fill(MAX_ENTRIES);
    let many = Put::Full("a folder holds too many files to count");
    let changed = uploads.put_public(("assets", "z0.css"), b"c", &granted());
    assert_eq!(changed.unwrap(), many);
}

/// A link put in the folder's place once the file was found fails the
/// deletion, and the file it leads to stays.
#[cfg(unix)]
#[test]
fn a_folder_replaced_by_a_link_is_not_deleted_from() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    let put = uploads.put_public(("assets", "a.css"), b"a", &granted());
    assert_eq!(put.unwrap(), Put::Written);
    let theirs = outside.path().join("a.css");
    std::fs::write(&theirs, b"theirs").unwrap();
    let (moved, to) = (dir.path().join("moved"), outside.path().to_path_buf());
    super::super::tests::on_making(Some(Box::new(move |folder| {
        std::fs::rename(folder, &moved).unwrap();
        symlink(&to, folder).unwrap();
    })));
    let deleted = uploads.delete_public(("assets", "a.css"));
    super::super::tests::on_making(None);
    assert!(deleted.is_err());
    assert_eq!(std::fs::read(theirs).unwrap(), b"theirs");
    assert!(dir.path().join("moved/a.css").exists());
}
