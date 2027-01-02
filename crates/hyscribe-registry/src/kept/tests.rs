// SPDX-License-Identifier: AGPL-3.0-or-later

use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

use hyscribe_testkit::minisign::{Key, key_list, sign_keys};

use super::*;
use crate::tests::{NOW, test_roots};

/// Keeps a key list of `serial` signed by roots 1 and 2 (and by key 9 in
/// the third place, which counts for nothing), with key 10 for the index.
fn keep_keys(folder: &Path, serial: u64) {
    let keys = [(&Key(10), r#""index""#, NOW - 10, NOW + 10)];
    let list = key_list(serial, NOW + 100, &keys, &[]);
    fs::write(folder.join("keys.json"), &list).unwrap();
    let signatures = sign_keys(&list, serial, NOW + 100, &[&Key(1), &Key(2), &Key(9)]);
    for (n, signature) in signatures.iter().enumerate() {
        fs::write(
            folder.join(format!("keys.json.{}.minisig", n + 1)),
            signature,
        )
        .unwrap();
    }
}

fn keep_index(folder: &Path, serial: u64) {
    let index = format!(
        r#"{{"serial":{serial},"expires":{},"extensions":[],"revoked":[]}}"#,
        NOW + 5
    );
    fs::write(folder.join("index.json"), &index).unwrap();
    let comment = format!("hyscribe-index serial={serial} expires={}", NOW + 5);
    fs::write(
        folder.join("index.json.minisig"),
        Key(10).sign(index.as_bytes(), &comment),
    )
    .unwrap();
}

fn kept_state(folder: &Path) -> String {
    fs::read_to_string(folder.join("state")).unwrap()
}

#[test]
fn reads_nothing_from_an_empty_folder() {
    let folder = tempfile::tempdir().unwrap();
    assert_eq!(keys(folder.path(), &test_roots(), NOW), Ok(None));
    let list = KeyList::parse(key_list(1, NOW + 1, &[], &[]).as_bytes()).unwrap();
    assert_eq!(index(folder.path(), &list, NOW), Ok(None));
    assert!(!folder.path().join("state").exists());
}

#[test]
fn keeps_the_highest_serials() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    keep_keys(folder, 3);
    let list = keys(folder, &test_roots(), NOW).unwrap().unwrap();
    assert_eq!(list.serial, 3);
    assert_eq!(kept_state(folder), "keys 3\nindex 0\n");
    keep_index(folder, 5);
    assert_eq!(index(folder, &list, NOW).unwrap().unwrap().serial, 5);
    assert_eq!(kept_state(folder), "keys 3\nindex 5\n");
    keep_keys(folder, 4);
    assert_eq!(keys(folder, &test_roots(), NOW).unwrap().unwrap().serial, 4);
    assert_eq!(kept_state(folder), "keys 4\nindex 5\n");
    keep_keys(folder, 2);
    let older = "registry/keys.json: it is older than one already accepted (serial 2 < 4)";
    assert_eq!(keys(folder, &test_roots(), NOW), Err(older.into()));
    keep_index(folder, 4);
    let older = "registry/index.json: it is older than one already accepted (serial 4 < 5)";
    assert_eq!(index(folder, &list, NOW), Err(older.into()));
    assert_eq!(kept_state(folder), "keys 4\nindex 5\n");
}

#[cfg(unix)]
#[test]
fn reads_the_same_serial_without_writing() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    keep_keys(path, 3);
    keep_index(path, 5);
    let list = keys(path, &test_roots(), NOW).unwrap().unwrap();
    index(path, &list, NOW).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o555)).unwrap();
    let again = (keys(path, &test_roots(), NOW), index(path, &list, NOW));
    writable(path);
    assert!(again.0.unwrap().is_some() && again.1.unwrap().is_some());
}

#[cfg(unix)]
fn writable(path: &Path) {
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// A page reads the kept index without writing `state`, and gets none
/// without a key list or an index, an error when either fails at its time.
#[test]
fn shows_the_kept_index_without_writing() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    assert_eq!(shown(folder, &test_roots(), NOW), Ok(None));
    keep_keys(folder, 3);
    assert_eq!(shown(folder, &test_roots(), NOW), Ok(None));
    keep_index(folder, 5);
    let index = shown(folder, &test_roots(), NOW).unwrap().unwrap();
    assert_eq!(index.serial, 5);
    assert!(!folder.join("state").exists());
    let expired = shown(folder, &test_roots(), NOW + 5).unwrap_err();
    assert_eq!(expired, format!("index.json expired at {}", NOW + 5));
    fs::write(folder.join("state"), "keys 3\nindex 6\n").unwrap();
    let back = "registry/index.json: it is older than one already accepted (serial 5 < 6)";
    assert_eq!(shown(folder, &test_roots(), NOW), Err(back.into()));
    fs::write(folder.join("state"), "keys 4\nindex 0\n").unwrap();
    let back = "registry/keys.json: it is older than one already accepted (serial 3 < 4)";
    assert_eq!(shown(folder, &test_roots(), NOW), Err(back.into()));
    fs::write(folder.join("state"), "keys 2\nindex 4\n").unwrap();
    assert!(shown(folder, &test_roots(), NOW).unwrap().is_some());
    assert_eq!(kept_state(folder), "keys 2\nindex 4\n");
}

#[cfg(unix)]
#[test]
fn refuses_what_does_not_verify_or_read() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    keep_keys(path, 3);
    let refused = keys(path, &[], NOW).unwrap_err();
    assert_eq!(refused, "keys.json is not signed by two of the root keys");
    let list = keys(path, &test_roots(), NOW).unwrap().unwrap();
    keep_index(path, 5);
    fs::remove_file(path.join("index.json.minisig")).unwrap();
    let alone = "registry/index.json has no index.json.minisig beside it";
    assert_eq!(index(path, &list, NOW), Err(alone.into()));
    keep_index(path, 5);
    assert!(index(path, &list, NOW + 5).unwrap_err().contains("expired"));
    fs::write(path.join("state"), "keys 3\n").unwrap();
    let state = "registry/state does not read";
    let unread = keys(path, &test_roots(), NOW).unwrap_err();
    assert_eq!(unread, format!("registry/keys.json: {state}"));
    let unread = index(path, &list, NOW).unwrap_err();
    assert_eq!(unread, format!("registry/index.json: {state}"));
    fs::remove_file(path.join("keys.json.2.minisig")).unwrap();
    fs::create_dir(path.join("keys.json.2.minisig")).unwrap();
    let unread = keys(path, &test_roots(), NOW).unwrap_err();
    assert!(
        unread.starts_with("registry/keys.json.2.minisig cannot be read: "),
        "{unread}"
    );
    fs::remove_dir(path.join("keys.json.2.minisig")).unwrap();
    keep_keys(path, 3);
    fs::write(path.join("state"), "keys 1\nindex 1\n").unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o555)).unwrap();
    let keys_unwritten = keys(path, &test_roots(), NOW);
    let index_unwritten = index(path, &list, NOW);
    writable(path);
    let expected = "registry/keys.json: registry/state cannot be written: ";
    let unwritten = keys_unwritten.unwrap_err();
    assert!(unwritten.starts_with(expected), "{unwritten}");
    let expected = "registry/index.json: registry/state cannot be written: ";
    let unwritten = index_unwritten.unwrap_err();
    assert!(unwritten.starts_with(expected), "{unwritten}");
}

#[test]
fn reports_files_that_cannot_be_read() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    keep_keys(path, 3);
    let list = keys(path, &test_roots(), NOW).unwrap().unwrap();
    keep_index(path, 5);
    let unread = |name: &str, read: &dyn Fn() -> String| {
        let file = path.join(name);
        let kept = fs::read(&file).unwrap();
        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        let error = read();
        fs::remove_dir(&file).unwrap();
        fs::write(&file, kept).unwrap();
        let expected = format!("registry/{name} cannot be read: ");
        assert!(error.contains(&expected), "{error}");
    };
    unread("state", &|| keys(path, &test_roots(), NOW).unwrap_err());
    unread("keys.json", &|| keys(path, &test_roots(), NOW).unwrap_err());
    unread("index.json", &|| index(path, &list, NOW).unwrap_err());
    unread("index.json.minisig", &|| {
        index(path, &list, NOW).unwrap_err()
    });
}

#[test]
fn reads_and_writes_the_state() {
    let state = State {
        keys: 7,
        index: 18_446_744_073_709_551_615,
    };
    assert_eq!(State::parse(state.text().as_bytes()), Some(state));
    for refused in [
        "keys 1\nindex 2",
        "keys 1\nindex 2\n\n",
        "index 1\nkeys 2\n",
        "keys  1\nindex 2\n",
        "keys\nindex 2\n",
        "keys 1x\nindex 2\n",
        "keys -1\nindex 2\n",
        "keys 1\nindex 18446744073709551616\n",
        "keys 000000000000000000001\nindex 2\n",
        "keys1\nindex 2\n",
        "\u{ff}",
    ] {
        assert_eq!(State::parse(refused.as_bytes()), None, "{refused:?}");
    }
    assert_eq!(State::parse(b"\xff\n"), None);
    let padded = State::parse(b"keys 00000000000000000001\nindex 2\n");
    assert_eq!(padded, Some(State { keys: 1, index: 2 }));
}

#[cfg(unix)]
#[test]
fn keeps_what_was_fetched_unless_it_goes_back() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("registry");
    let signatures = [Some(b"one".to_vec()), None, None];
    let verified = |keys, index| Verified {
        keys: (b"keys", &signatures),
        index: (b"index", b"signature"),
        serials: State { keys, index },
        checked: NOW,
    };
    assert_eq!(checked(&path), None);
    keep(&path, &verified(2, 3)).unwrap();
    assert_eq!(
        fs::read(path.join("checked")).unwrap(),
        format!("{NOW}\n").as_bytes()
    );
    assert_eq!(checked(&path), Some(NOW));
    assert_eq!(fs::read(path.join("keys.json.1.minisig")).unwrap(), b"one");
    assert_eq!(
        fs::read(path.join("index.json.minisig")).unwrap(),
        b"signature"
    );
    assert_eq!(kept_state(&path), "keys 2\nindex 3\n");
    for (keys, index) in [(1, 3), (2, 2)] {
        let refused = keep(&path, &verified(keys, index)).unwrap_err();
        assert_eq!(
            refused,
            format!(
                "the registry's files are older than those kept (keys {keys} < 2 or index {index} < 3)"
            )
        );
    }
    keep(&path, &verified(2, 3)).unwrap();
    // A place that cannot be emptied, then a file that cannot be written.
    fs::create_dir_all(path.join("keys.json.2.minisig/x")).unwrap();
    let refused = keep(&path, &verified(2, 3)).unwrap_err();
    assert!(
        refused.starts_with("registry/ cannot be written: "),
        "{refused}"
    );
    fs::remove_dir_all(path.join("keys.json.2.minisig")).unwrap();
    // An open folder is closed again, so a file is what cannot be written.
    fs::set_permissions(&path, fs::Permissions::from_mode(0o777)).unwrap();
    fs::create_dir(path.join("keys.json.new")).unwrap();
    let refused = keep(&path, &verified(2, 4)).unwrap_err();
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert!(
        refused.starts_with("registry/ cannot be written: "),
        "{refused}"
    );
    assert_eq!(kept_state(&path), "keys 2\nindex 3\n");
}

#[test]
fn keeps_nothing_where_the_registry_folder_cannot_be_made() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("registry");
    fs::write(&path, b"not a folder").unwrap();
    let verified = Verified {
        keys: (b"keys", &[]),
        index: (b"index", b"signature"),
        serials: State { keys: 1, index: 1 },
        checked: NOW,
    };
    let refused = keep(&path, &verified).unwrap_err();
    assert!(
        refused.starts_with("registry/ cannot be written: "),
        "{refused}"
    );
    assert_eq!(fs::read(&path).unwrap(), b"not a folder");
}

#[test]
fn keeps_nothing_over_a_state_that_does_not_read() {
    let folder = tempfile::tempdir().unwrap();
    fs::write(folder.path().join("state"), "x").unwrap();
    let verified = Verified {
        keys: (b"keys", &[]),
        index: (b"index", b"signature"),
        serials: State { keys: 1, index: 1 },
        checked: NOW,
    };
    let refused = keep(folder.path(), &verified).unwrap_err();
    assert_eq!(refused, "registry/state does not read");
    assert!(!folder.path().join("keys.json").exists());
    assert_eq!(checked(folder.path()), None);
}

/// A `checked` that is not one line of digits, or is too long, reads as
/// never fetched.
#[test]
fn a_checked_time_reads_only_as_written() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    for (text, read) in [
        (&b"1800000000\n"[..], Some(NOW)),
        (b"0\n", Some(0)),
        (b"1800000000", None),
        (b"\n", None),
        (b"+1800000000\n", None),
        (b"18000000x0\n", None),
        (b"\xff\n", None),
        (&[b'1'; 33], None),
    ] {
        fs::write(path.join("checked"), text).unwrap();
        assert_eq!(checked(path), read, "{text:?}");
    }
    fs::remove_file(path.join("checked")).unwrap();
    fs::create_dir(path.join("checked")).unwrap();
    assert_eq!(checked(path), None);
}

/// A process that waited for another's write checks again before its own,
/// so neither the serials nor the files go back.
#[test]
fn a_slower_writer_does_not_go_back() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    keep_keys(path, 3);
    let list = keys(path, &test_roots(), NOW).unwrap().unwrap();
    keep_index(path, 5);
    let verified = Verified {
        keys: (b"keys", &[]),
        index: (b"index", b"signature"),
        serials: State { keys: 3, index: 5 },
        checked: NOW,
    };
    let lock = lock(path).unwrap();
    std::thread::scope(|scope| {
        let raising = scope.spawn(|| index(path, &list, NOW));
        let keeping = scope.spawn(|| keep(path, &verified));
        std::thread::sleep(std::time::Duration::from_millis(300));
        replace(&path.join("state"), b"keys 3\nindex 6\n").unwrap();
        drop(lock);
        let back = "registry/index.json: it is older than one already accepted (serial 5 < 6)";
        assert_eq!(raising.join().unwrap(), Err(back.into()));
        let refused = keeping.join().unwrap().unwrap_err();
        assert!(refused.contains("index 5 < 6"), "{refused}");
    });
    assert_eq!(kept_state(path), "keys 3\nindex 6\n");
    assert_ne!(fs::read(path.join("index.json")).unwrap(), b"index");
}

/// A serial that is higher than the kept one is refused, as its state cannot
/// be written, where the folder takes no lock file.
#[cfg(unix)]
#[test]
fn a_serial_is_not_kept_where_no_lock_can_be_taken() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    fs::set_permissions(path, fs::Permissions::from_mode(0o555)).unwrap();
    let kept = raise(path, 5, |state| &mut state.keys, true);
    let checked = raise(path, 5, |state| &mut state.keys, false);
    writable(path);
    let unwritten = kept.unwrap_err();
    assert!(
        unwritten.starts_with("registry/state cannot be written: "),
        "{unwritten}"
    );
    // Only checked, it is not written and so needs no lock.
    assert_eq!(checked, Ok(()));
}
