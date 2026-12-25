// SPDX-License-Identifier: AGPL-3.0-or-later

use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

use hyscribe_ext::origin::Origin;
use hyscribe_testkit::minisign::{Key, key_list};

use super::*;
use crate::tests::NOW;

const MANIFEST: &str = include_str!("../../../hyscribe-ext/guest/hyscribe.ext.toml");
const THEME: &str = include_str!("../../../hyscribe-ext/guest/theme/hyscribe.ext.toml");
const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// A plugin `id` whose `origin.txt` says `origin`, none for no file.
fn plugin(plugins: &Path, id: &str, origin: Option<String>) {
    let folder = plugins.join(id);
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        folder.join("hyscribe.ext.toml"),
        MANIFEST.replace("hyscribe-test", id),
    )
    .unwrap();
    if let Some(origin) = origin {
        fs::write(folder.join(origin::FILE), origin).unwrap();
    }
}

/// A theme `id` in `themes` whose `origin.txt` says `origin`.
fn theme(themes: &Path, id: &str, origin: String) {
    let folder = themes.join(id);
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        folder.join("hyscribe.ext.toml"),
        THEME.replace("hyscribe-theme", id),
    )
    .unwrap();
    fs::write(folder.join(origin::FILE), origin).unwrap();
}

fn origin_of(plugins: &Path, id: &str) -> Origin {
    origin::read(&plugins.join(id)).unwrap().unwrap()
}

fn keys() -> KeyList {
    let keys = [(&Key(10), r#""packages""#, 0, 1)];
    let list = key_list(1, NOW + 1, &keys, &[&Key(11).id()]);
    KeyList::parse(list.as_bytes()).unwrap()
}

fn index() -> Index {
    let text = format!(
        r#"{{"serial":1,"expires":{},"extensions":[],"revoked":[{{"id":"a","version":"0.1.0","sha256":"{HASH}","reason":"CVE-1"}}]}}"#,
        NOW + 1
    );
    Index::parse(text.as_bytes()).unwrap()
}

#[test]
fn marks_what_the_registry_revokes_only() {
    let dir = tempfile::tempdir().unwrap();
    let plugins = dir.path();
    let themes = dir.path().join("themes");
    let (ten, eleven) = (Key(10).id(), Key(11).id());
    plugin(plugins, "a", Some(format!("signed {ten} {HASH}\n")));
    plugin(plugins, "b", Some(format!("signed {eleven} {HASH}\n")));
    plugin(plugins, "c", Some(format!("trusted {eleven} {HASH}\n")));
    plugin(plugins, "d", Some(format!("unsigned {HASH}\n")));
    let earlier = format!("signed {eleven} {HASH}\nrevoked 5 earlier\n");
    plugin(plugins, "e", Some(earlier.clone()));
    plugin(plugins, "f", None);
    plugin(plugins, "g", Some("nonsense".into()));
    plugin(plugins, "h", Some(format!("signed {ten} {HASH}\n")));
    theme(&themes, "a", format!("signed {ten} {HASH}\n"));
    theme(&themes, "t1", format!("signed {eleven} {HASH}\n"));
    theme(&themes, "t2", format!("signed {ten} {HASH}\n"));
    theme(&themes, "t3", format!("unsigned {HASH}\n"));
    let marked = revoke((plugins, &themes), &keys(), Some(&index()), NOW).unwrap();
    let key = format!("its signing key {eleven} was revoked");
    let marks = [
        "a: CVE-1",
        &format!("b: {key}"),
        "a: CVE-1",
        &format!("t1: {key}"),
    ];
    assert_eq!(marked, marks);
    assert_eq!(origin_of(&themes, "a").revoked, Some((NOW, "CVE-1".into())));
    assert_eq!(origin_of(&themes, "t1").revoked, Some((NOW, key.clone())));
    for id in ["t2", "t3"] {
        assert_eq!(origin_of(&themes, id).revoked, None, "{id}");
    }
    assert_eq!(origin_of(plugins, "a").revoked, Some((NOW, "CVE-1".into())));
    assert_eq!(origin_of(plugins, "b").revoked, Some((NOW, key)));
    for id in ["c", "d", "h"] {
        assert_eq!(origin_of(plugins, id).revoked, None, "{id}");
    }
    assert_eq!(
        fs::read_to_string(plugins.join("e").join(origin::FILE)).unwrap(),
        earlier
    );
    assert!(!plugins.join("f").join(origin::FILE).exists());
    assert_eq!(
        revoke((plugins, &themes), &keys(), Some(&index()), NOW + 1),
        Ok(vec![])
    );
}

#[cfg(unix)]
#[test]
fn needs_the_index_for_a_revoked_version() {
    let dir = tempfile::tempdir().unwrap();
    let plugins = dir.path();
    let themes = dir.path().join("themes");
    plugin(
        plugins,
        "a",
        Some(format!("signed {} {HASH}\n", Key(10).id())),
    );
    assert_eq!(revoke((plugins, &themes), &keys(), None, NOW), Ok(vec![]));
    let folder = plugins.join("a");
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
    let refused = revoke((plugins, &themes), &keys(), Some(&index()), NOW);
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    let refused = refused.unwrap_err();
    assert!(refused.starts_with("cannot mark a revoked: "), "{refused}");
}

/// One that cannot be marked does not leave the others running.
#[cfg(unix)]
#[test]
fn one_that_cannot_be_marked_stops_no_other() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, themes) = (dir.path().join("plugins"), dir.path().join("themes"));
    let signed = format!("signed {} {HASH}\n", Key(11).id());
    plugin(&plugins, "a", Some(signed.clone()));
    plugin(&plugins, "b", Some(signed.clone()));
    theme(&themes, "t", signed);
    let mode = |folder: &Path, mode| {
        fs::set_permissions(folder, fs::Permissions::from_mode(mode)).unwrap();
    };
    mode(&plugins.join("a"), 0o555);
    let run = || revoke((&plugins, &themes), &keys(), None, NOW).unwrap_err();
    let failed = run();
    mode(&plugins.join("a"), 0o755);
    let key = format!("its signing key {} was revoked", Key(11).id());
    assert!(failed.starts_with("cannot mark a revoked: "), "{failed}");
    let done = format!("; revoked b: {key}; revoked t: {key}");
    assert!(failed.ends_with(&done), "{failed}");
    assert_eq!(origin_of(&plugins, "a").revoked, None);
    assert!(origin_of(&plugins, "b").revoked.is_some());
    // A folder it cannot lock is named, too.
    let locked = plugins.join(".install.lock");
    fs::remove_file(&locked).unwrap();
    fs::create_dir(&locked).unwrap();
    let failed = run();
    assert!(failed.starts_with("cannot lock "), "{failed}");
}

/// A version swapped in while the revocation waits for the install's lock
/// is not marked for the one it replaced.
#[test]
fn a_version_swapped_in_meanwhile_is_not_marked() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, themes) = (dir.path().join("plugins"), dir.path().join("themes"));
    let ten = Key(10).id();
    plugin(&plugins, "a", Some(format!("signed {ten} {HASH}\n")));
    let swapped = format!("signed {ten} {}\n", HASH.replace('0', "1"));
    let lock = installed::lock(&plugins).unwrap();
    std::thread::scope(|scope| {
        let run = || revoke((&plugins, &themes), &keys(), Some(&index()), NOW);
        let waiting = scope.spawn(run);
        std::thread::sleep(std::time::Duration::from_millis(300));
        plugin(&plugins, "a", Some(swapped.clone()));
        drop(lock);
        assert_eq!(waiting.join().unwrap(), Ok(vec![]));
    });
    let left = fs::read_to_string(plugins.join("a").join(origin::FILE)).unwrap();
    assert_eq!(left, swapped);
}
