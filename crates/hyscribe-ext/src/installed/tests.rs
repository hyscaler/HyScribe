// SPDX-License-Identifier: AGPL-3.0-or-later

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

use hyscribe_testkit::hyx::zip;
use hyscribe_testkit::minisign::Key;

use super::*;
use crate::decisions::tests::approve_every;
use crate::tests::{component, theme_component};

const MANIFEST: &str = include_str!("../../guest/hyscribe.ext.toml");

fn package(manifest: &str) -> Vec<u8> {
    zip(&[
        (manifest::FILE, manifest.as_bytes(), true),
        (COMPONENT, component(), true),
        ("public/", b"", false),
        ("public/css/a.css", b"a {}", false),
    ])
}

/// The names in `folder`, sorted.
fn entries(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn folders(dir: &Path) -> (PathBuf, PathBuf) {
    (dir.join("plugins"), dir.join("packages"))
}

#[test]
fn installs_lists_and_approves() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    assert_eq!(list(&plugins), []);
    let manifest = install((&plugins, &packages), &package(MANIFEST), Vouch::Unsigned).unwrap();
    assert_eq!(manifest.id, "hyscribe-test");
    let folder = plugins.join("hyscribe-test");
    assert_eq!(fs::read(folder.join("public/css/a.css")).unwrap(), b"a {}");
    assert_eq!(fs::read(folder.join(COMPONENT)).unwrap(), component());
    assert!(packages.join("hyscribe-test-0.1.0.hyx").is_file());
    let installed = list(&plugins);
    assert_eq!(installed.len(), 1);
    let found = find(&plugins, "hyscribe-test/hyscribe-test.php").unwrap();
    assert_eq!(found, installed[0]);
    assert_eq!(found.manifest, manifest);
    assert!(!found.approved && !found.disabled);
    approve_every(&found);
    let approved = find(&plugins, "hyscribe-test/hyscribe-test.php").unwrap();
    assert!(approved.approved);
    // An update keeps the decisions; what it adds waits for one.
    let more = MANIFEST
        .replace("version = \"0.1.0\"", "version = \"0.2.0\"")
        .replace(
            "[rest]\nnamespaces = [\"ext/v1\", \"ext/store\", \"ext-batch/v1\"]",
            "[rest]\nnamespaces = [\"ext/v1\", \"ext/store\", \"ext-batch/v1\", \"ext/v2\"]",
        );
    faults::write(&folder, &crate::faults::Record::default()).unwrap();
    install((&plugins, &packages), &package(&more), Vouch::Unsigned).unwrap();
    let updated = find(&plugins, "hyscribe-test/hyscribe-test.php").unwrap();
    assert_eq!(updated.manifest.version, "0.2.0");
    assert!(updated.approved && updated.disabled);
    assert!(folder.join(decisions::FILE).is_file() && folder.join(faults::FILE).is_file());
    let (states, unread) = decisions::states(&updated);
    assert_eq!(unread, None);
    assert_eq!(states["rest.namespaces:ext/v2"], decisions::State::Pending);
    assert_eq!(states["rest.namespaces:ext/v1"], decisions::State::Approved);
    assert_eq!(entries(&plugins), [LOCK, "hyscribe-test"]);
}

/// The mode bits of `path`.
#[cfg(unix)]
fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[cfg(unix)]
#[test]
fn writes_for_its_owner_alone_whatever_the_umask() {
    hyscribe_testkit::clear_umask();
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    // A folder left open by an earlier install is closed again.
    fs::create_dir(&plugins).unwrap();
    fs::set_permissions(&plugins, fs::Permissions::from_mode(0o777)).unwrap();
    let bytes = package(MANIFEST);
    let key = PublicKey::parse(&Key(7).public()).unwrap();
    let file = signed(&bytes, 7, CLAIM);
    let vouch = Vouch::Signed(Signer::Signed, &key, &file);
    install((&plugins, &packages), &bytes, vouch).unwrap();
    let folder = plugins.join("hyscribe-test");
    let installed = list(&plugins).remove(0);
    approve_every(&installed);
    mark_upgraded(&folder, "0.1.0").unwrap();
    for path in [&plugins, &packages, &folder, &folder.join("public/css")] {
        assert_eq!(mode(path), 0o700, "{path:?}");
    }
    let kept = packages.join("hyscribe-test-0.1.0.hyx");
    let files = [
        plugins.join(LOCK),
        kept.with_extension("hyx.minisig"),
        kept,
        folder.join(manifest::FILE),
        folder.join(COMPONENT),
        folder.join("public/css/a.css"),
        folder.join(origin::FILE),
        folder.join(decisions::FILE),
        folder.join(UPGRADED),
    ];
    for path in &files {
        assert_eq!(mode(path), 0o600, "{path:?}");
    }
}

/// A `.new` file an interrupted write left, wider than 0600 or a link to
/// another file, is removed and made new: the file written is a regular
/// file of mode 0600 and the link's target is untouched.
#[cfg(unix)]
#[test]
fn a_leftover_new_file_is_made_new() {
    let dir = tempfile::tempdir().unwrap();
    let kind = |path: &Path| {
        let metadata = fs::symlink_metadata(path).unwrap();
        (
            metadata.file_type().is_file(),
            metadata.permissions().mode() & 0o777,
        )
    };
    let path = dir.path().join(APPROVED);
    let new = dir.path().join(format!("{APPROVED}.new"));
    fs::write(&new, "left").unwrap();
    fs::set_permissions(&new, fs::Permissions::from_mode(0o644)).unwrap();
    replace(&path, b"yes\n").unwrap();
    assert_eq!(kind(&path), (true, 0o600));
    assert_eq!(fs::read(&path).unwrap(), b"yes\n");
    let target = dir.path().join("target");
    fs::write(&target, "theirs").unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o644)).unwrap();
    std::os::unix::fs::symlink(&target, &new).unwrap();
    replace(&path, b"again\n").unwrap();
    assert_eq!(kind(&path), (true, 0o600));
    assert_eq!(fs::read(&path).unwrap(), b"again\n");
    assert_eq!(
        (fs::read(&target).unwrap(), kind(&target)),
        (b"theirs".to_vec(), (true, 0o644))
    );
    // What cannot be removed is not written into.
    fs::remove_file(&path).unwrap();
    fs::create_dir(&new).unwrap();
    assert!(replace(&path, b"no\n").is_err());
    assert!(!path.exists());
}

#[test]
fn lists_only_plugins_in_their_own_folders() {
    let dir = tempfile::tempdir().unwrap();
    let plugins = dir.path();
    let write = |folder: &str, text: &str| {
        fs::create_dir_all(plugins.join(folder)).unwrap();
        fs::write(plugins.join(folder).join(manifest::FILE), text).unwrap();
    };
    write("hyscribe-test", MANIFEST);
    write(
        "other",
        &MANIFEST.replace("hyscribe-test/hyscribe-test.php", "other/x.php"),
    );
    write("broken", "[x]");
    write("Upper", MANIFEST);
    let theme =
        "[extension]\nkind = 'theme'\nid = 'theme'\nversion = '1'\nsdk = '0.3'\nlicense = 'MIT'\n";
    write("theme", theme);
    fs::write(plugins.join("loose.txt"), "").unwrap();
    fs::create_dir(plugins.join("empty")).unwrap();
    // A manifest one byte larger than a manifest may be.
    let large = MANIFEST.replace("hyscribe-test", "large");
    let large = format!("{large}{}", "#".repeat(65_537 - large.len()));
    write("large", &large);
    let names: Vec<String> = list(plugins).into_iter().map(|i| i.manifest.id).collect();
    assert_eq!(names, ["hyscribe-test"]);
    // The same folder read as a themes folder lists the theme alone.
    let themes: Vec<String> = themes(plugins).into_iter().map(|i| i.manifest.id).collect();
    assert_eq!(themes, ["theme"]);
    assert_eq!(find(plugins, "hyscribe-test/other.php"), None);
    assert_eq!(find(plugins, "hello.php"), None);
    assert_eq!(find(plugins, "../x/hyscribe-test.php"), None);
    fs::write(plugins.join("hyscribe-test").join(faults::FILE), "nonsense").unwrap();
    fs::write(plugins.join("hyscribe-test").join(APPROVED), "[x]").unwrap();
    let found = find(plugins, "hyscribe-test/hyscribe-test.php").unwrap();
    assert!(found.disabled && !found.approved);
}

#[test]
fn a_component_error_fits_on_one_line() {
    let reason = format!("line\n\u{1b}{}", "é".repeat(400));
    let error = load_error(crate::Fault::Refused(reason));
    assert!(error.starts_with(r#"the component does not load: Refused("line\n\u{1b}"#));
    assert_eq!(error.chars().count(), 300);
}

#[test]
fn installing_a_newer_component_names_both_sdks() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    let component = hyscribe_testkit::hyx::importing("0.11.0", "unknown");
    let bytes = zip(&[
        (manifest::FILE, MANIFEST.as_bytes(), false),
        (COMPONENT, &component, false),
    ]);
    let error = install((&plugins, &packages), &bytes, Vouch::Unsigned).unwrap_err();
    assert!(error.contains("built for SDK 0.11.0, this HyScribe supports up to SDK 0.10"));
    assert_eq!(entries(&plugins), [LOCK]);
    assert!(!packages.exists());
}

#[test]
fn refuses_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    let theme =
        "[extension]\nkind = 'theme'\nid = 't'\nversion = '1'\nsdk = '0.3'\nlicense = 'MIT'\n";
    let refusals = [
        (b"not a zip".to_vec(), "not a zip archive"),
        (
            zip(&[(manifest::FILE, theme.as_bytes(), false)]),
            THEME_PACKAGE,
        ),
        (
            zip(&[
                (manifest::FILE, MANIFEST.as_bytes(), false),
                (COMPONENT, b"\0asm", false),
            ]),
            "the component does not load",
        ),
        (
            package(&MANIFEST.replace(
                "[rest]\nnamespaces = [\"ext/v1\", \"ext/store\", \"ext-batch/v1\"]\nown_nonce = [\"ext/store\"]\nnonce_action = \"ext_store\"\n",
                "",
            )),
            "the component does not load",
        ),
    ];
    for (bytes, why) in refusals {
        let error = install((&plugins, &packages), &bytes, Vouch::Unsigned).unwrap_err();
        assert!(error.contains(why), "{error}");
    }
    assert_eq!(entries(&plugins), [LOCK]);
    assert!(!packages.exists());
    fs::remove_dir_all(&plugins).unwrap();
    // A packages folder that is a file, then a plugins folder that is one.
    fs::write(&packages, "").unwrap();
    let error = install((&plugins, &packages), &package(MANIFEST), Vouch::Unsigned).unwrap_err();
    assert!(error.contains("cannot install into"), "{error}");
    assert_eq!(entries(&plugins), [LOCK]);
    fs::remove_file(&packages).unwrap();
    fs::remove_dir_all(&plugins).unwrap();
    fs::write(&plugins, "").unwrap();
    let error = install((&plugins, &packages), &package(MANIFEST), Vouch::Unsigned).unwrap_err();
    assert!(error.contains("cannot install into"), "{error}");
}

/// An update that makes an approved item mandatory drops its decision: the
/// owner approved it as one they could refuse later, so it waits again and,
/// being mandatory, the plugin waits with it.
#[test]
fn an_update_changing_only_what_it_requires_needs_approving() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    install((&plugins, &packages), &package(MANIFEST), Vouch::Unsigned).unwrap();
    let id = "hyscribe-test/hyscribe-test.php";
    approve_every(&find(&plugins, id).unwrap());
    assert!(find(&plugins, id).unwrap().approved);
    let requiring = MANIFEST
        .replace("version = \"0.1.0\"", "version = \"0.2.0\"")
        .replacen(
            "sdk = \"0.10\"",
            "sdk = \"0.10\"\nrequires = ['http.hosts:api.test']",
            1,
        );
    install((&plugins, &packages), &package(&requiring), Vouch::Unsigned).unwrap();
    let updated = find(&plugins, id).unwrap();
    assert_eq!(updated.manifest.version, "0.2.0");
    assert!(!updated.approved);
    let (states, _) = decisions::states(&updated);
    assert_eq!(states["http.hosts:api.test"], decisions::State::Pending);
    assert_eq!(states["request.client"], decisions::State::Approved);
    approve_every(&updated);
    let approved = find(&plugins, id).unwrap();
    assert!(approved.approved);
}

#[test]
fn an_approval_needs_its_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let installed = Installed {
        manifest: Manifest::parse(MANIFEST.as_bytes()).unwrap(),
        sha256: signature::sha256(MANIFEST.as_bytes()),
        folder: dir.path().join("gone"),
        approved: false,
        disabled: false,
        visitors: None,
        failed_upgrade: None,
    };
    assert!(approve(&installed).is_err());
    // Nor is there a folder to hold the lock in.
    let nowhere = Installed {
        folder: dir.path().join("none").join("gone"),
        ..installed.clone()
    };
    assert!(approve(&nowhere).is_err());
    fs::create_dir(&installed.folder).unwrap();
    fs::create_dir(installed.folder.join(APPROVED)).unwrap();
    fs::write(installed.folder.join(manifest::FILE), MANIFEST).unwrap();
    assert!(approve(&installed).is_err());
    fs::remove_dir(installed.folder.join(APPROVED)).unwrap();
    // Another manifest came in since this one was read: it is not approved.
    let other = MANIFEST.replace("0.1.0", "0.2.0");
    fs::write(installed.folder.join(manifest::FILE), other).unwrap();
    assert!(!approve(&installed).unwrap());
    assert!(!installed.folder.join(APPROVED).exists());
    fs::write(installed.folder.join(manifest::FILE), MANIFEST).unwrap();
    assert!(approve(&installed).unwrap());
    let approved = fs::read_to_string(installed.folder.join(APPROVED)).unwrap();
    assert_eq!(approved, MANIFEST);
}

/// A plugin named `id` as `install` leaves it: its folder, and its package
/// kept as `<id>-<version>.hyx`, which is read for the id it names.
fn kept(dir: &Path, id: &str, version: &str) -> PathBuf {
    let (plugins, packages) = folders(dir);
    let text = MANIFEST
        .replace("hyscribe-test", id)
        .replace("0.1.0", version);
    fs::create_dir_all(plugins.join(id).join("public")).unwrap();
    fs::write(plugins.join(id).join(manifest::FILE), &text).unwrap();
    fs::write(plugins.join(id).join("public/a.css"), "a {}").unwrap();
    fs::create_dir_all(&packages).unwrap();
    let file = packages.join(format!("{id}-{version}.hyx"));
    let entries = [
        (manifest::FILE, text.as_bytes(), false),
        (COMPONENT, b"\0asm".as_slice(), false),
    ];
    fs::write(&file, zip(&entries)).unwrap();
    file
}

fn idle() -> Result<Vec<String>, String> {
    Ok(vec!["other/x.php".into(), "hyscribe-test-more".into()])
}

#[test]
fn deletes_a_plugin_and_its_packages_only() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    let first = kept(dir.path(), "hyscribe-test", "0.1.0");
    let second = kept(dir.path(), "hyscribe-test", "0.2.0");
    let more = kept(dir.path(), "hyscribe-test-more", "0.1.0");
    fs::write(plugins.join("hyscribe-test").join(APPROVED), "x").unwrap();
    fs::write(plugins.join("hyscribe-test").join(faults::FILE), "x").unwrap();
    // Not a package, and a name that is not a package's.
    fs::write(packages.join("hyscribe-test-9.hyx"), "not a package").unwrap();
    // Names that are not `<id>-<version>.hyx` are not read for their id.
    let same = fs::read(&first).unwrap();
    fs::write(packages.join("hyscribe-test-9.hyx.new"), &same).unwrap();
    fs::write(packages.join("stray.hyx"), &same).unwrap();
    let deleted = delete((&plugins, &packages), "hyscribe-test", &idle).unwrap();
    assert_eq!(
        deleted,
        ["hyscribe-test-0.1.0.hyx", "hyscribe-test-0.2.0.hyx"]
    );
    assert!(!plugins.join("hyscribe-test").exists());
    assert!(!first.exists() && !second.exists());
    assert!(more.is_file() && plugins.join("hyscribe-test-more").is_dir());
    assert!(packages.join("hyscribe-test-9.hyx").is_file());
    assert!(packages.join("hyscribe-test-9.hyx.new").is_file());
    assert!(packages.join("stray.hyx").is_file());
    assert_eq!(entries(&plugins), [LOCK, "hyscribe-test-more"]);
    let again = delete((&plugins, &packages), "hyscribe-test", &idle).unwrap_err();
    assert_eq!(again, "hyscribe-test is not installed");
}

#[test]
fn refuses_an_active_plugin_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    let package = kept(dir.path(), "hyscribe-test", "0.1.0");
    let active = || Ok(vec!["hyscribe-test/hyscribe-test.php".to_string()]);
    let error = delete((&plugins, &packages), "hyscribe-test", &active).unwrap_err();
    assert!(error.contains("is active: deactivate it"), "{error}");
    assert!(plugins.join("hyscribe-test/public/a.css").is_file() && package.is_file());
    let unreadable = || Err("cannot read active_plugins".to_string());
    let error = delete((&plugins, &packages), "hyscribe-test", &unreadable).unwrap_err();
    assert_eq!(error, "cannot read active_plugins");
    assert!(plugins.join("hyscribe-test").is_dir());
}

#[test]
fn checks_the_id_before_building_a_path() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    kept(dir.path(), "hyscribe-test", "0.1.0");
    let never = || -> Result<Vec<String>, String> { panic!("asked for an invalid id") };
    for id in ["", "../plugins/hyscribe-test", "Hyscribe-Test", "a/b", ".."] {
        let error = delete((&plugins, &packages), id, &never).unwrap_err();
        assert!(error.contains("is not a plugin id"), "{error}");
    }
    let error = delete((&plugins, &packages), "nothing", &never).unwrap_err();
    assert_eq!(error, "nothing is not installed");
    assert!(plugins.join("hyscribe-test").is_dir());
}

#[cfg(unix)]
#[test]
fn removes_links_and_never_follows_them() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    let outside = dir.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("keep"), "x").unwrap();
    let real = kept(dir.path(), "hyscribe-test", "0.1.0");
    // The package kept is a link to a package elsewhere, and a link in the
    // plugin's folder leads out of it.
    let elsewhere = outside.join("package.hyx");
    fs::rename(&real, &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &real).unwrap();
    std::os::unix::fs::symlink(&outside, plugins.join("hyscribe-test/escape")).unwrap();
    delete((&plugins, &packages), "hyscribe-test", &idle).unwrap();
    assert!(!plugins.join("hyscribe-test").exists() && real.symlink_metadata().is_err());
    assert!(elsewhere.is_file());
    assert_eq!(fs::read(outside.join("keep")).unwrap(), b"x");
    // A link standing for the whole plugin's folder is removed itself.
    std::os::unix::fs::symlink(&outside, plugins.join("linked")).unwrap();
    let done = delete((&plugins, &packages), "linked", &idle).unwrap();
    assert!(done.is_empty() && !plugins.join("linked").exists());
    assert_eq!(fs::read(outside.join("keep")).unwrap(), b"x");
}

#[cfg(unix)]
#[test]
fn finishes_what_a_crash_left_and_reports_a_failure() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    let package = kept(dir.path(), "hyscribe-test", "0.1.0");
    // A folder renamed aside, with nothing else left to delete.
    let aside = plugins.join(".hyscribe-test.deleting");
    fs::rename(plugins.join("hyscribe-test"), &aside).unwrap();
    fs::remove_file(&package).unwrap();
    let done = delete((&plugins, &packages), "hyscribe-test", &idle).unwrap();
    assert!(done.is_empty());
    assert_eq!(entries(&plugins), [LOCK]);
    // Folders that cannot be changed keep the plugin whole and its packages.
    let package = kept(dir.path(), "hyscribe-test", "0.1.0");
    let mode = |folder: &Path, mode| {
        fs::set_permissions(folder, fs::Permissions::from_mode(mode)).unwrap();
    };
    mode(&plugins, 0o555);
    mode(&packages, 0o555);
    let error = delete((&plugins, &packages), "hyscribe-test", &idle).unwrap_err();
    assert!(
        error.starts_with("could not fully delete hyscribe-test"),
        "{error}"
    );
    assert!(plugins.join("hyscribe-test/public/a.css").is_file() && package.is_file());
    mode(&plugins, 0o755);
    mode(&packages, 0o755);
    delete((&plugins, &packages), "hyscribe-test", &idle).unwrap();
    assert!(!package.exists());
}

/// The signature of `bytes` by test key `seed`, its comment `comment`
/// with the package's SHA-256 in place of `%sha%`.
fn signed(bytes: &[u8], seed: u8, comment: &str) -> Vec<u8> {
    let comment = comment.replace("%sha%", &signature::sha256(bytes));
    Key(seed).sign(bytes, &comment).into_bytes()
}

const CLAIM: &str =
    "hyscribe-package id=hyscribe-test version=0.1.0 sdk=0.10 sha256=%sha% signed=1";

#[test]
fn installs_a_signed_package_with_its_origin() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    let bytes = package(MANIFEST);
    let key = PublicKey::parse(&Key(7).public()).unwrap();
    let file = signed(&bytes, 7, CLAIM);
    let vouch = Vouch::Signed(Signer::Trusted, &key, &file);
    install((&plugins, &packages), &bytes, vouch).unwrap();
    let folder = plugins.join("hyscribe-test");
    let sha256 = signature::sha256(&bytes);
    let expected = format!("trusted {} {sha256}\n", Key(7).id());
    assert_eq!(
        fs::read_to_string(folder.join(origin::FILE)).unwrap(),
        expected
    );
    let kept = packages.join("hyscribe-test-0.1.0.hyx.minisig");
    assert_eq!(fs::read(&kept).unwrap(), file);
    install((&plugins, &packages), &bytes, Vouch::Unsigned).unwrap();
    let expected = format!("unsigned {sha256}\n");
    assert_eq!(
        fs::read_to_string(folder.join(origin::FILE)).unwrap(),
        expected
    );
    assert!(!kept.exists());
    install((&plugins, &packages), &bytes, vouch).unwrap();
    delete((&plugins, &packages), "hyscribe-test", &idle).unwrap();
    assert!(!kept.exists());
}

#[test]
fn refuses_a_package_its_signature_does_not_vouch_for() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    let bytes = package(MANIFEST);
    let key = PublicKey::parse(&Key(7).public()).unwrap();
    let refused = |file: &[u8]| {
        let vouch = Vouch::Signed(Signer::Signed, &key, file);
        install((&plugins, &packages), &bytes, vouch).unwrap_err()
    };
    let other = format!("its signature does not verify with key {}", Key(7).id());
    assert_eq!(refused(&signed(&bytes, 8, CLAIM)), other);
    assert_eq!(
        refused(b"x"),
        "its signature: a signature file has four lines"
    );
    let unnamed = "its signature's trusted comment names no package";
    assert_eq!(refused(&signed(&bytes, 7, "timestamp:1")), unnamed);
    let elsewhere = Key(7).sign(&bytes, &CLAIM.replace("%sha%", &"0".repeat(64)));
    assert_eq!(
        refused(elsewhere.as_bytes()),
        "its signature is of another package"
    );
    let version = signed(&bytes, 7, &CLAIM.replace("0.1.0", "0.1.1"));
    assert_eq!(
        refused(&version),
        "its signature is for hyscribe-test 0.1.1 of SDK 0.10"
    );
    let sdk = signed(&bytes, 7, &CLAIM.replace("sdk=0.10", "sdk=0.2"));
    assert_eq!(
        refused(&sdk),
        "its signature is for hyscribe-test 0.1.0 of SDK 0.2"
    );
    let id = signed(&bytes, 7, &CLAIM.replace("id=hyscribe-test", "id=other"));
    assert_eq!(refused(&id), "its signature is for other 0.1.0 of SDK 0.10");
    assert!(!plugins.exists() && !packages.exists());
}

#[test]
fn a_revoked_plugin_does_not_load() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    let manifest = install((&plugins, &packages), &package(MANIFEST), Vouch::Unsigned).unwrap();
    let folder = plugins.join("hyscribe-test");
    let host = Host::new().unwrap();
    let load = || {
        host.load(Package {
            kind: manifest.kind,
            sdk: &manifest.sdk,
            slug: &manifest.id,
            wasm: component(),
            grants: manifest.grants.clone(),
            limits: manifest.limits,
            folder: &folder,
        })
        .err()
    };
    assert_eq!(load(), None);
    let mut origin = origin::read(&folder).unwrap().unwrap();
    origin.revoked = Some((5, "CVE-1".into()));
    origin::write(&folder, &origin).unwrap();
    assert_eq!(load(), Some(crate::Fault::Revoked("CVE-1".into())));
    fs::write(folder.join(origin::FILE), "x").unwrap();
    let unread = Some(crate::Fault::Revoked("origin.txt does not read".into()));
    assert_eq!(load(), unread);
    fs::remove_file(folder.join(origin::FILE)).unwrap();
    assert_eq!(load(), None, "installed before ADR 0024");
}

/// `upgraded.txt` names a version and a line break, read strictly; an
/// update keeps it, so the new version upgrades from the old.
#[test]
fn upgraded_names_the_version_that_last_upgraded() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    install((&plugins, &packages), &package(MANIFEST), Vouch::Unsigned).unwrap();
    let folder = plugins.join("hyscribe-test");
    assert_eq!(upgraded(&folder), Ok(None));
    mark_upgraded(&folder, "0.1.0").unwrap();
    assert_eq!(fs::read(folder.join(UPGRADED)).unwrap(), b"0.1.0\n");
    assert_eq!(upgraded(&folder), Ok(Some("0.1.0".into())));
    let newer = MANIFEST.replace("version = \"0.1.0\"", "version = \"0.2.0\"");
    install((&plugins, &packages), &package(&newer), Vouch::Unsigned).unwrap();
    assert_eq!(upgraded(&folder), Ok(Some("0.1.0".into())));
    let unread = format!("{} does not read", folder.join(UPGRADED).display());
    for bytes in [&b"0.1.0"[..], b"0 1\n", b"\xff\n", b"\n", &[b'1'; 70]] {
        fs::write(folder.join(UPGRADED), bytes).unwrap();
        assert_eq!(upgraded(&folder), Err(unread.clone()));
    }
    fs::remove_file(folder.join(UPGRADED)).unwrap();
    fs::create_dir(folder.join(UPGRADED)).unwrap();
    assert!(
        upgraded(&folder)
            .unwrap_err()
            .starts_with(&folder.join(UPGRADED).display().to_string())
    );
    assert!(mark_upgraded(&dir.path().join("gone"), "0.1.0").is_err());
}

/// A plugin whose own tables another installed plugin owns is refused.
#[test]
fn refuses_a_plugin_owning_anothers_table() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    install((&plugins, &packages), &package(MANIFEST), Vouch::Unsigned).unwrap();
    let other = MANIFEST
        .replace("id = \"hyscribe-test\"", "id = \"other\"")
        .replace("replaces = \"hyscribe-test/", "replaces = \"other/");
    let refused = install((&plugins, &packages), &package(&other), Vouch::Unsigned);
    assert_eq!(
        refused,
        Err("ext_log is already hyscribe-test's own table".into())
    );
    let unowned = other.replace(
        "own = [\"ext_log\", \"ext_lookup\"]",
        "own = [\"other_log\"]",
    );
    install((&plugins, &packages), &package(&unowned), Vouch::Unsigned).unwrap();
    // Its own update clashes with nothing.
    install((&plugins, &packages), &package(MANIFEST), Vouch::Unsigned).unwrap();
}

/// An index of one name on one table is one index: another installed plugin
/// may declare the same columns for it, no others.
#[test]
fn refuses_a_plugin_taking_anothers_index() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    install((&plugins, &packages), &package(MANIFEST), Vouch::Unsigned).unwrap();
    let other = renamed("other", "other/other.php").replace("[\"ext_log\"]", "[\"other_log\"]");
    let declared = "comments.ext_idx_type(comment_type,comment_post_ID)";
    assert!(other.contains(declared));
    let with = |index: &str| package(&other.replace(declared, index));
    let refused = with("comments.ext_idx_type(comment_type)");
    assert_eq!(
        install((&plugins, &packages), &refused, Vouch::Unsigned),
        Err(
            "comments.ext_idx_type(comment_type) is already hyscribe-test's index, on other columns"
                .into()
        )
    );
    for shared in [
        "posts.ext_idx_type(post_type)",
        "comments.ext_idx_other(comment_type)",
        "comments.ext_idx_type(comment_type,comment_post_id)",
    ] {
        install((&plugins, &packages), &with(shared), Vouch::Unsigned).unwrap();
    }
}

/// An options prefix that reaches another installed plugin's option, or
/// another's prefix, is refused; the same exact name is not.
#[test]
fn refuses_an_option_prefix_over_anothers_options() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    install((&plugins, &packages), &package(MANIFEST), Vouch::Unsigned).unwrap();
    let other = MANIFEST
        .replace("id = \"hyscribe-test\"", "id = \"other\"")
        .replace("replaces = \"hyscribe-test/", "replaces = \"other/")
        .replace(
            "own = [\"ext_log\", \"ext_lookup\"]",
            "own = [\"other_log\"]",
        );
    let with = |options: &str| other.replace("options = [\"ext\", ", options);
    let refused = install(
        (&plugins, &packages),
        &package(&with("options = [\"ext_t*\", ")),
        Vouch::Unsigned,
    );
    assert_eq!(
        refused,
        Err("option ext_t* overlaps the options hyscribe-test is granted".into())
    );
    let apart = with("options = [\"other_*\", \"ext\", ");
    install((&plugins, &packages), &package(&apart), Vouch::Unsigned).unwrap();
    // The first, updated, meets the second's prefix: its names stay apart.
    install((&plugins, &packages), &package(MANIFEST), Vouch::Unsigned).unwrap();
    let under = MANIFEST.replace("options = [\"ext\", ", "options = [\"other_x\", \"ext\", ");
    let refused = install((&plugins, &packages), &package(&under), Vouch::Unsigned);
    assert_eq!(
        refused,
        Err("option other_x overlaps the options other is granted".into())
    );
}

/// An option prefix may not cover an option another extension only reads,
/// nor a read the prefix another writes under.
#[test]
fn refuses_an_option_prefix_over_anothers_reads() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    let reading = MANIFEST.replace("read = [\"users_can_register\"]", "read = [\"ext_ro\"]");
    install((&plugins, &packages), &package(&reading), Vouch::Unsigned).unwrap();
    let other = MANIFEST
        .replace("id = \"hyscribe-test\"", "id = \"other\"")
        .replace("replaces = \"hyscribe-test/", "replaces = \"other/")
        .replace(
            "own = [\"ext_log\", \"ext_lookup\"]",
            "own = [\"other_log\"]",
        )
        .replace("read = [\"users_can_register\"]", "read = [\"other_ro\"]");
    let writes = |options: &str| other.replace("options = [\"ext\", ", options);
    let refused = install(
        (&plugins, &packages),
        &package(&writes("options = [\"ext_r*\", ")),
        Vouch::Unsigned,
    );
    assert_eq!(
        refused,
        Err("option ext_r* overlaps the options hyscribe-test is granted".into())
    );
    // The other way: the new extension reads what an installed prefix writes.
    install(
        (&plugins, &packages),
        &package(&writes("options = [\"other_*\", \"ext\", ")),
        Vouch::Unsigned,
    )
    .unwrap();
    let reads = reading.replace("ext_ro", "other_ro");
    let refused = install((&plugins, &packages), &package(&reads), Vouch::Unsigned);
    assert_eq!(
        refused,
        Err("option other_ro overlaps the options other is granted".into())
    );
}

/// A transient prefix that reaches another installed plugin's transient, or
/// another's prefix, is refused, of either kind; the same entry is shared.
#[test]
fn refuses_a_transient_prefix_over_anothers_transients() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    install((&plugins, &packages), &package(MANIFEST), Vouch::Unsigned).unwrap();
    let names = "names = [\"ext_cache\", \"ext_tmp_*\"]";
    let site = "site = [\"ext_site*\"]";
    assert!(MANIFEST.contains(names) && MANIFEST.contains(site));
    let other = MANIFEST
        .replace("id = \"hyscribe-test\"", "id = \"other\"")
        .replace("replaces = \"hyscribe-test/", "replaces = \"other/")
        .replace(
            "own = [\"ext_log\", \"ext_lookup\"]",
            "own = [\"other_log\"]",
        );
    let with = |old: &str, new: &str| package(&other.replace(old, new));
    for (old, new, refusal) in [
        (
            names,
            "names = [\"ext_t*\"]",
            "transient ext_t* overlaps the transients hyscribe-test is granted",
        ),
        (
            names,
            "names = [\"ext_cach*\"]",
            "transient ext_cach* overlaps the transients hyscribe-test is granted",
        ),
        (
            site,
            "site = [\"ext_sit*\"]",
            "site transient ext_sit* overlaps the site transients hyscribe-test is granted",
        ),
    ] {
        let refused = install((&plugins, &packages), &with(old, new), Vouch::Unsigned);
        assert_eq!(refused, Err(refusal.into()), "{new}");
    }
    // A prefix that reaches none of the other's transients stands beside them.
    let names_apart = other.replace(names, "names = [\"other_*\"]");
    let names_apart = Manifest::parse(names_apart.as_bytes()).unwrap();
    assert_eq!(overlaps(&names_apart, &plugins), Ok(()));
    // The same entries in both are shared, and a site transient's prefix is
    // apart from a transient of the same name.
    let apart = other.replace(site, "site = [\"ext_cache*\", \"ext_site*\"]");
    install((&plugins, &packages), &package(&apart), Vouch::Unsigned).unwrap();
}

/// The test extension as a port renamed `id`, standing in for `file`.
fn renamed(id: &str, file: &str) -> String {
    MANIFEST
        .replace("id = \"hyscribe-test\"", &format!("id = \"{id}\""))
        .replace(
            "\"hyscribe-test/hyscribe-test.php\"",
            &format!("\"{file}\""),
        )
        .replace(
            "own = [\"ext_log\", \"ext_lookup\"]",
            &format!(
                "own = [\"{}_log\"]",
                id.replace("hyscribe-", "").replace('-', "_")
            ),
        )
}

const CF7: &str = "contact-form-7/wp-contact-form-7.php";

/// A port renamed for HyScribe stands in for the original plugin's file,
/// found by it in its own folder; a file two folders claim is neither's.
#[test]
fn finds_a_renamed_port_by_its_plugin_file() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    let port = renamed("hyscribe-forms", CF7);
    install((&plugins, &packages), &package(&port), Vouch::Unsigned).unwrap();
    let found = find(&plugins, CF7).unwrap();
    assert_eq!(found.manifest.id, "hyscribe-forms");
    assert_eq!(found.folder, plugins.join("hyscribe-forms"));
    assert_eq!(find(&plugins, "hyscribe-forms/wp-contact-form-7.php"), None);
    assert_eq!(find(&plugins, "contact-form-7/other.php"), None);
    let claimed = claims(&plugins);
    assert_eq!(claimed.len(), 1);
    assert_eq!(claimed.get(CF7).map(String::as_str), Some("hyscribe-forms"));
    // Two folders placed by hand claiming one file: neither is found.
    let twin = plugins.join("twin");
    fs::create_dir(&twin).unwrap();
    fs::write(twin.join(manifest::FILE), renamed("twin", CF7)).unwrap();
    assert_eq!(list(&plugins).len(), 2);
    assert_eq!(find(&plugins, CF7), None);
    assert!(claims(&plugins).is_empty());
}

/// A folder of `/wp-content/plugins/` is one installed plugin's, as its id
/// or as the folder of its `replaces`: a second claim is refused with the
/// plugin that holds it, and changes nothing; its own update is no claim.
#[test]
fn refuses_a_second_claim_on_a_folder() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    let to = (plugins.as_path(), packages.as_path());
    install(
        to,
        &package(&renamed("hyscribe-forms", CF7)),
        Vouch::Unsigned,
    )
    .unwrap();
    install(to, &package(MANIFEST), Vouch::Unsigned).unwrap();
    let refusals = [
        (
            renamed("other", CF7),
            format!(
                "hyscribe-forms already stands in for {CF7}, a plugin file of the folder contact-form-7/; delete it first"
            ),
        ),
        (
            renamed("other", "contact-form-7/other.php"),
            format!(
                "hyscribe-forms already stands in for {CF7}, a plugin file of the folder contact-form-7/; delete it first"
            ),
        ),
        (
            renamed("contact-form-7", "contact-form-7-port/contact-form-7.php"),
            format!(
                "its id is the folder of {CF7}, which the installed plugin hyscribe-forms stands in for; delete it first"
            ),
        ),
    ];
    for (manifest, why) in refusals {
        let refused = install(to, &package(&manifest), Vouch::Unsigned);
        assert_eq!(refused, Err(why));
    }
    assert_eq!(entries(&plugins), [LOCK, "hyscribe-forms", "hyscribe-test"]);
    // The folder of an installed plugin's id, the test extension's: a
    // manifest may name `hyscribe-test/` only as its own id, so one of
    // another installed plugin, `plain`, stands for it here.
    install(
        to,
        &package(&renamed("plain", "plain/plain.php")),
        Vouch::Unsigned,
    )
    .unwrap();
    let refused = install(
        to,
        &package(&renamed("other", "plain/x.php")),
        Vouch::Unsigned,
    );
    assert_eq!(
        refused,
        Err("plain already stands in for plain/plain.php, a plugin file of the folder plain/; delete it first".into())
    );
    fs::remove_dir_all(plugins.join("plain")).unwrap();
    install(
        to,
        &package(&renamed("plain", "elsewhere/plain.php")),
        Vouch::Unsigned,
    )
    .unwrap();
    let refused = install(
        to,
        &package(&renamed("other", "plain/x.php")),
        Vouch::Unsigned,
    );
    assert_eq!(
        refused,
        Err(
            "its replaces is in plain/, the folder of the installed plugin plain; delete it first"
                .into()
        )
    );
    // Its own update, to another file, is no claim on its folder.
    install(
        to,
        &package(&renamed("hyscribe-forms", "contact-form-7/cf7.php")),
        Vouch::Unsigned,
    )
    .unwrap();
    assert_eq!(
        find(&plugins, "contact-form-7/cf7.php")
            .unwrap()
            .manifest
            .id,
        "hyscribe-forms"
    );
}

/// An update to another plugin file keeps its decisions, as the file is no
/// item (ADR 0032); `active_plugins` names the old file, so it runs only
/// once activated under the new one.
#[test]
fn an_update_to_another_file_keeps_its_decisions() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    let to = (plugins.as_path(), packages.as_path());
    install(
        to,
        &package(&renamed("hyscribe-forms", CF7)),
        Vouch::Unsigned,
    )
    .unwrap();
    approve_every(&find(&plugins, CF7).unwrap());
    assert!(find(&plugins, CF7).unwrap().approved);
    let elsewhere = "akismet/akismet.php";
    install(
        to,
        &package(&renamed("hyscribe-forms", elsewhere)),
        Vouch::Unsigned,
    )
    .unwrap();
    assert_eq!(find(&plugins, CF7), None);
    assert!(find(&plugins, elsewhere).unwrap().approved);
}

/// A plugin whose files were deleted by hand, its records left in the
/// folder, is not installed: a package installed over it, from another
/// source, is asked for its permissions again and inherits no record.
#[test]
fn a_plugin_deleted_by_hand_leaves_no_decisions_to_a_new_package() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    let to = (plugins.as_path(), packages.as_path());
    install(to, &package(MANIFEST), Vouch::Unsigned).unwrap();
    let folder = plugins.join("hyscribe-test");
    approve_every(&find(&plugins, "hyscribe-test/hyscribe-test.php").unwrap());
    fs::write(folder.join(faults::FILE), b"left\n").unwrap();
    fs::write(folder.join(UPGRADED), b"0.1.0\n").unwrap();
    assert!(folder.join(decisions::FILE).is_file());
    fs::remove_file(folder.join(manifest::FILE)).unwrap();
    fs::remove_file(folder.join(COMPONENT)).unwrap();
    assert_eq!(list(&plugins), []);
    install(to, &package(MANIFEST), Vouch::Unsigned).unwrap();
    for record in [decisions::FILE, faults::FILE, UPGRADED, APPROVED] {
        assert!(!folder.join(record).exists(), "{record}");
    }
    let found = find(&plugins, "hyscribe-test/hyscribe-test.php").unwrap();
    assert!(!found.approved && !found.disabled);
}

/// `plugin delete` refuses a renamed port while `active_plugins` names its
/// file, from its folder or the one a crash left aside; a file of a folder
/// named as its id is another plugin's.
#[test]
fn refuses_a_renamed_port_active() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    let to = (plugins.as_path(), packages.as_path());
    install(
        to,
        &package(&renamed("hyscribe-forms", CF7)),
        Vouch::Unsigned,
    )
    .unwrap();
    let active = || Ok(vec!["hello.php".to_string(), CF7.to_string()]);
    let error = delete(to, "hyscribe-forms", &active).unwrap_err();
    assert_eq!(
        error,
        "hyscribe-forms is active: deactivate it from the Plugins screen first; nothing was changed"
    );
    assert!(plugins.join("hyscribe-forms").is_dir());
    let aside = plugins.join(".hyscribe-forms.deleting");
    fs::rename(plugins.join("hyscribe-forms"), &aside).unwrap();
    assert!(delete(to, "hyscribe-forms", &active).is_err());
    assert!(aside.is_dir());
    let other = || Ok(vec!["hyscribe/hyscribe-forms.php".to_string()]);
    assert_eq!(
        delete(to, "hyscribe-forms", &other).unwrap(),
        ["hyscribe-forms-0.1.0.hyx"]
    );
    assert_eq!(entries(&plugins), [LOCK]);
}

/// An update to another `replaces` leaves the file its activation approved
/// in `active_plugins`, where the Plugins screen no longer finds it: delete
/// still refuses while `active_plugins` names a file of the folder of any
/// `replaces` the plugin has had (its manifest, its approved copy, either
/// left aside) or of its own id.
#[test]
fn refuses_while_any_file_of_its_folders_is_active() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    let to = (plugins.as_path(), packages.as_path());
    install(
        to,
        &package(&renamed("hyscribe-forms", CF7)),
        Vouch::Unsigned,
    )
    .unwrap();
    approve_every(&find(&plugins, CF7).unwrap());
    let moved = renamed("hyscribe-forms", "akismet/akismet.php");
    install(to, &package(&moved), Vouch::Unsigned).unwrap();
    let refused = |active: &'static str| {
        let named = move || Ok(vec![active.to_string()]);
        delete(to, "hyscribe-forms", &named).is_err()
    };
    for active in [
        CF7,
        "contact-form-7/other.php",
        "akismet/akismet.php",
        "akismet/other.php",
        "hyscribe-forms/hyscribe-forms.php",
    ] {
        assert!(refused(active), "{active}");
    }
    // The decided permissions alone, left aside by a crash, still count.
    fs::remove_file(plugins.join("hyscribe-forms").join(manifest::FILE)).unwrap();
    let aside = plugins.join(".hyscribe-forms.deleting");
    fs::rename(plugins.join("hyscribe-forms"), &aside).unwrap();
    assert!(refused("contact-form-7/other.php"));
    assert!(aside.is_dir());
    for idle in ["other/x.php", "hello.php", "contact-form-7-more/x.php"] {
        assert!(
            !names_plugin(&plugins, "hyscribe-forms", &[idle.to_string()]),
            "{idle}"
        );
    }
    assert!(!refused("other/x.php"));
    assert!(!aside.exists());
}

/// One install at a time checks the other plugins and swaps its own in:
/// one waits while another holds the lock, then refuses a claim the first
/// made meanwhile.
#[test]
fn installs_one_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    fs::create_dir_all(&plugins).unwrap();
    let held = fs::File::create(plugins.join(LOCK)).unwrap();
    held.lock().unwrap();
    let (done, finished) = std::sync::mpsc::channel();
    let waiting = {
        let (plugins, packages) = (plugins.clone(), packages.clone());
        std::thread::spawn(move || {
            let port = package(&renamed("other", CF7));
            let installed = install((&plugins, &packages), &port, Vouch::Unsigned);
            done.send(()).unwrap();
            installed
        })
    };
    let wait = std::time::Duration::from_millis(500);
    assert!(
        finished.recv_timeout(wait).is_err(),
        "installed while locked"
    );
    // What another install made while it held the lock.
    let first = plugins.join("hyscribe-forms");
    fs::create_dir(&first).unwrap();
    fs::write(first.join(manifest::FILE), renamed("hyscribe-forms", CF7)).unwrap();
    held.unlock().unwrap();
    let refused = waiting.join().unwrap().unwrap_err();
    assert!(
        refused.starts_with("hyscribe-forms already stands in for"),
        "{refused}"
    );
    assert!(!plugins.join("other").exists());
    // A lock that cannot be taken installs nothing.
    fs::remove_file(plugins.join(LOCK)).unwrap();
    fs::create_dir(plugins.join(LOCK)).unwrap();
    let port = package(&renamed("other", "other/other.php"));
    let error = install((&plugins, &packages), &port, Vouch::Unsigned).unwrap_err();
    assert!(error.starts_with("cannot install into"), "{error}");
    assert!(!plugins.join("other").exists());
}

/// An install that must be new finds, under the lock, the folder another
/// install made, and replaces nothing; one that need not be new still does.
#[test]
fn an_install_that_must_be_new_refuses_a_folder_made_while_it_waited() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    fs::create_dir_all(&plugins).unwrap();
    let held = fs::File::create(plugins.join(LOCK)).unwrap();
    held.lock().unwrap();
    let waiting = {
        let (plugins, packages) = (plugins.clone(), packages.clone());
        std::thread::spawn(move || {
            install_new((&plugins, &packages), &package(MANIFEST), Vouch::Unsigned)
        })
    };
    std::thread::sleep(std::time::Duration::from_millis(300));
    let first = plugins.join("hyscribe-test");
    fs::create_dir(&first).unwrap();
    fs::write(first.join("first"), "kept").unwrap();
    held.unlock().unwrap();
    let refused = waiting.join().unwrap().unwrap_err();
    assert_eq!(refused, "hyscribe-test is already installed");
    assert_eq!(entries(&first), ["first"]);
    assert!(!packages.exists() || entries(&packages).is_empty());
    // The CLI's install keeps replacing.
    install((&plugins, &packages), &package(MANIFEST), Vouch::Unsigned).unwrap();
    assert!(!first.join("first").exists());
    // And a new id installs with the flag.
    let other = package(&renamed("other", "other/other.php"));
    install_new((&plugins, &packages), &other, Vouch::Unsigned).unwrap();
}

/// A link planted at the lock's path is not followed: no file is made at its
/// target, and a file already there is not locked.
#[cfg(unix)]
#[test]
fn the_install_lock_does_not_follow_a_link() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    fs::create_dir_all(&plugins).unwrap();
    let target = dir.path().join("target");
    std::os::unix::fs::symlink(&target, plugins.join(LOCK)).unwrap();
    let port = package(MANIFEST);
    let error = install((&plugins, &packages), &port, Vouch::Unsigned).unwrap_err();
    assert!(error.starts_with("cannot install into"), "{error}");
    assert!(!target.exists());
    fs::write(&target, "kept").unwrap();
    assert!(install((&plugins, &packages), &port, Vouch::Unsigned).is_err());
    assert_eq!(fs::read(&target).unwrap(), b"kept");
    assert_eq!(entries(&plugins), [LOCK]);
}

/// The test theme's manifest, whose component `guest/build.sh theme` built,
/// and the claim its signature carries.
const THEME: &str = include_str!("../../guest/theme/hyscribe.ext.toml");

const THEME_CLAIM: &str =
    "hyscribe-package id=hyscribe-theme version=0.1.0 sdk=0.10 sha256=%sha% signed=1";

fn theme_package(manifest: &str) -> Vec<u8> {
    zip(&[
        (manifest::FILE, manifest.as_bytes(), true),
        (COMPONENT, theme_component(), true),
        ("public/", b"", false),
        ("public/style.css", b"/* Theme Test */\n", false),
    ])
}

fn theme_folders(dir: &Path) -> (PathBuf, PathBuf) {
    (dir.join("themes"), dir.join("packages"))
}

/// A theme's package kept under `packages/themes/`, as `install_theme`
/// leaves it.
fn kept_theme_package(packages: &Path, id: &str, version: &str) -> PathBuf {
    let folder = packages.join(THEME_PACKAGES);
    fs::create_dir_all(&folder).unwrap();
    let text = THEME
        .replace("hyscribe-theme", id)
        .replace("0.1.0", version);
    let file = folder.join(format!("{id}-{version}.hyx"));
    fs::write(&file, zip(&[(manifest::FILE, text.as_bytes(), false)])).unwrap();
    file
}

fn theme_active(stylesheet: &str, template: &str) -> Result<(String, String), String> {
    Ok((stylesheet.into(), template.into()))
}

#[test]
fn installs_a_theme_like_a_plugin() {
    let dir = tempfile::tempdir().unwrap();
    let (themes, packages) = theme_folders(dir.path());
    let built_in = ["ipsum", "twentytwentyfive"];
    let bytes = theme_package(THEME);
    let key = PublicKey::parse(&Key(7).public()).unwrap();
    let file = signed(&bytes, 7, THEME_CLAIM);
    let manifest = install_theme(
        (&themes, &packages),
        &bytes,
        Vouch::Signed(Signer::Trusted, &key, &file),
        &built_in,
    )
    .unwrap();
    assert_eq!(manifest.id, "hyscribe-theme");
    let folder = themes.join("hyscribe-theme");
    assert_eq!(
        fs::read(folder.join("public/style.css")).unwrap(),
        b"/* Theme Test */\n"
    );
    assert_eq!(fs::read(folder.join(COMPONENT)).unwrap(), theme_component());
    let kept = packages
        .join(THEME_PACKAGES)
        .join("hyscribe-theme-0.1.0.hyx");
    assert_eq!(fs::read(kept.with_extension("hyx.minisig")).unwrap(), file);
    let sha256 = signature::sha256(&bytes);
    assert_eq!(
        fs::read_to_string(folder.join(origin::FILE)).unwrap(),
        format!("trusted {} {sha256}\n", Key(7).id())
    );
    let installed = super::themes(&themes);
    assert_eq!(installed.len(), 1);
    approve(&installed[0]).unwrap();
    // An update keeps the approval, written down as decisions, and the
    // fault record; the hook it adds waits.
    faults::write(&folder, &crate::faults::Record::default()).unwrap();
    let more = THEME
        .replace("version = \"0.1.0\"", "version = \"0.2.0\"")
        .replace(
            "actions = [\"wp_enqueue_scripts\"",
            "actions = [\"wp_enqueue_scripts\", \"wp_footer_extra\"",
        );
    install_theme(
        (&themes, &packages),
        &theme_package(&more),
        Vouch::Unsigned,
        &built_in,
    )
    .unwrap();
    let updated = &super::themes(&themes)[0];
    assert_eq!(updated.manifest.version, "0.2.0");
    assert!(updated.approved && updated.disabled);
    assert!(!folder.join(APPROVED).exists());
    assert!(folder.join(decisions::FILE).is_file() && folder.join(faults::FILE).is_file());
    let (states, _) = decisions::states(updated);
    assert_eq!(states["hooks"], decisions::State::Approved);
    let extra = "hooks.added-action:wp_footer_extra";
    assert_eq!(states[extra], decisions::State::Pending);
    // `--unsigned` says so in the origin, and takes the kept signature off.
    install_theme((&themes, &packages), &bytes, Vouch::Unsigned, &built_in).unwrap();
    assert_eq!(
        fs::read_to_string(folder.join(origin::FILE)).unwrap(),
        format!("unsigned {sha256}\n")
    );
    assert!(!kept.with_extension("hyx.minisig").exists());
    assert_eq!(entries(&themes), [LOCK, "hyscribe-theme"]);
}

#[test]
fn a_theme_install_refuses_what_it_may_not_take() {
    let dir = tempfile::tempdir().unwrap();
    let (themes, packages) = theme_folders(dir.path());
    // A plugin package, which the other command installs.
    let error = install_theme(
        (&themes, &packages),
        &package(MANIFEST),
        Vouch::Unsigned,
        &["ipsum"],
    )
    .unwrap_err();
    assert_eq!(error, PLUGIN_PACKAGE);
    // A component that does not load leaves everything as it was.
    let broken = zip(&[
        (manifest::FILE, THEME.as_bytes(), false),
        (COMPONENT, b"\0asm", false),
    ]);
    let error =
        install_theme((&themes, &packages), &broken, Vouch::Unsigned, &["ipsum"]).unwrap_err();
    assert!(error.contains("the component does not load"), "{error}");
    // A block theme's files without a component are not read at run time.
    let files = zip(&[
        (manifest::FILE, THEME.as_bytes(), false),
        ("public/", b"", false),
        ("public/theme.json", b"{}", false),
    ]);
    let error =
        install_theme((&themes, &packages), &files, Vouch::Unsigned, &["ipsum"]).unwrap_err();
    assert_eq!(
        error,
        "hyscribe-theme has no extension.wasm: a theme package runs its component, and block themes are served only when built into HyScribe"
    );
    // The id of a theme built into the binary is refused by name.
    let taken = THEME.replace("id = \"hyscribe-theme\"", "id = \"ipsum\"");
    let error = install_theme(
        (&themes, &packages),
        &theme_package(&taken),
        Vouch::Unsigned,
        &["ipsum", "twentytwentyfive"],
    )
    .unwrap_err();
    assert_eq!(
        error,
        "ipsum is a theme built into the binary: a theme package does not take its id"
    );
    // A signature for another package is refused as a plugin's is.
    let bytes = theme_package(THEME);
    let key = PublicKey::parse(&Key(7).public()).unwrap();
    let file = signed(&bytes, 7, CLAIM);
    let error = install_theme(
        (&themes, &packages),
        &bytes,
        Vouch::Signed(Signer::Trusted, &key, &file),
        &["ipsum"],
    )
    .unwrap_err();
    assert!(
        error.contains("its signature is for hyscribe-test"),
        "{error}"
    );
    assert_eq!(entries(&themes), [LOCK]);
    assert!(!packages.join(THEME_PACKAGES).exists());
}

#[test]
fn deletes_a_theme_and_its_kept_packages_only() {
    let dir = tempfile::tempdir().unwrap();
    let (themes, packages) = theme_folders(dir.path());
    fs::create_dir_all(themes.join("hyscribe-theme")).unwrap();
    let first = kept_theme_package(&packages, "hyscribe-theme", "0.1.0");
    let second = kept_theme_package(&packages, "hyscribe-theme", "0.2.0");
    let more = kept_theme_package(&packages, "hyscribe-theme-more", "0.1.0");
    fs::write(first.with_extension("hyx.minisig"), "sig").unwrap();
    // A plugin of the same id keeps its own package, in `packages/` alone.
    let plugin = kept(dir.path(), "hyscribe-theme", "0.1.0");
    // A name of the same prefix that is no package is none.
    let stray = packages.join(THEME_PACKAGES).join("hyscribe-theme-9.hyx");
    fs::write(&stray, "not a package").unwrap();
    let deleted = delete_theme((&themes, &packages), "hyscribe-theme", &|| {
        theme_active("twentytwentyfive", "")
    })
    .unwrap();
    assert_eq!(
        deleted,
        ["hyscribe-theme-0.1.0.hyx", "hyscribe-theme-0.2.0.hyx"]
    );
    assert!(!themes.join("hyscribe-theme").exists());
    assert!(!first.exists() && !first.with_extension("hyx.minisig").exists());
    assert!(!second.exists());
    assert!(more.is_file() && plugin.is_file() && stray.is_file());
    // The active theme and its parent are refused, nothing changed.
    fs::create_dir_all(themes.join("hyscribe-theme")).unwrap();
    for state in [
        || theme_active("hyscribe-theme", ""),
        || theme_active("other", "hyscribe-theme"),
    ] {
        let error = delete_theme((&themes, &packages), "hyscribe-theme", &state).unwrap_err();
        assert!(
            error.contains("is the active theme or its parent"),
            "{error}"
        );
        assert!(error.ends_with("nothing was changed"), "{error}");
        assert!(themes.join("hyscribe-theme").is_dir());
    }
    // What cannot be read deletes nothing.
    let error = delete_theme((&themes, &packages), "hyscribe-theme", &|| {
        Err("cannot read stylesheet and template: down".into())
    })
    .unwrap_err();
    assert_eq!(error, "cannot read stylesheet and template: down");
    assert!(themes.join("hyscribe-theme").is_dir());
    // Not a slug, and not installed.
    let never = || theme_active("", "");
    let error = delete_theme((&themes, &packages), "Bad", &never).unwrap_err();
    assert!(error.contains("is not a theme id"), "{error}");
    let error = delete_theme((&themes, &packages), "nothing", &never).unwrap_err();
    assert_eq!(error, "nothing is not installed");
}

/// A link in a theme folder's place is removed itself, and what it points
/// at stays.
#[cfg(unix)]
#[test]
fn a_theme_link_is_removed_itself() {
    let dir = tempfile::tempdir().unwrap();
    let (themes, packages) = theme_folders(dir.path());
    fs::create_dir_all(&themes).unwrap();
    let outside = dir.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("keep.txt"), "keep").unwrap();
    std::os::unix::fs::symlink(&outside, themes.join("linked")).unwrap();
    let deleted = delete_theme((&themes, &packages), "linked", &|| theme_active("", "")).unwrap();
    assert!(deleted.is_empty());
    assert!(themes.join("linked").symlink_metadata().is_err());
    assert_eq!(fs::read(outside.join("keep.txt")).unwrap(), b"keep");
}

/// A delete takes the lock an install holds, before it reads what is
/// installed or active, and so waits for an install in progress.
#[test]
fn a_delete_waits_for_the_install_lock() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    kept(dir.path(), "hyscribe-test", "0.1.0");
    let (themes, _) = theme_folders(dir.path());
    fs::create_dir_all(themes.join("hyscribe-theme")).unwrap();
    for locked in [&plugins, &themes] {
        let held = fs::File::create(locked.join(LOCK)).unwrap();
        held.lock().unwrap();
        let (done, finished) = std::sync::mpsc::channel();
        let waiting = {
            let (plugins, themes, packages) = (plugins.clone(), themes.clone(), packages.clone());
            let theme = locked == &themes;
            std::thread::spawn(move || {
                let deleted = if theme {
                    delete_theme((&themes, &packages), "hyscribe-theme", &|| {
                        theme_active("", "")
                    })
                } else {
                    delete((&plugins, &packages), "hyscribe-test", &idle)
                };
                done.send(()).unwrap();
                deleted
            })
        };
        let wait = std::time::Duration::from_millis(500);
        assert!(finished.recv_timeout(wait).is_err(), "deleted while locked");
        held.unlock().unwrap();
        waiting.join().unwrap().unwrap();
    }
    assert!(!plugins.join("hyscribe-test").exists());
    assert!(!themes.join("hyscribe-theme").exists());
    // A lock that cannot be taken deletes nothing.
    kept(dir.path(), "hyscribe-test", "0.1.0");
    fs::remove_file(plugins.join(LOCK)).unwrap();
    fs::create_dir(plugins.join(LOCK)).unwrap();
    let error = delete((&plugins, &packages), "hyscribe-test", &idle).unwrap_err();
    assert!(error.starts_with("cannot lock"), "{error}");
    assert!(plugins.join("hyscribe-test").is_dir());
}

/// The activation lock is held through the file it returns, none is taken
/// where `plugins/` is not there, and a lock that cannot be taken is refused.
#[test]
fn the_activation_lock_is_held_while_the_file_lives() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, _) = folders(dir.path());
    assert!(lock_activation(&plugins).unwrap().is_none());
    fs::create_dir_all(&plugins).unwrap();
    let held = lock_activation(&plugins).unwrap().expect("a lock");
    let other = OpenOptions::new()
        .write(true)
        .open(plugins.join(ACTIVATION_LOCK))
        .unwrap();
    assert!(other.try_lock().is_err());
    drop(held);
    assert!(other.try_lock().is_ok());
    drop(other);
    fs::remove_file(plugins.join(ACTIVATION_LOCK)).unwrap();
    fs::create_dir(plugins.join(ACTIVATION_LOCK)).unwrap();
    let error = lock_activation(&plugins).unwrap_err();
    assert!(error.starts_with("cannot lock"), "{error}");
}

/// What an interrupted install left, `.<id>.new` and `.<id>.old`, does not
/// block the next one, and is removed by a delete.
#[test]
fn a_leftover_staging_folder_blocks_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (themes, packages) = theme_folders(dir.path());
    let revoked = format!("unsigned {}\nrevoked 1 CVE-1\n", "0".repeat(64));
    let stale = themes.join(".hyscribe-theme.new");
    fs::create_dir_all(&stale).unwrap();
    fs::write(stale.join(origin::FILE), &revoked).unwrap();
    let install = || {
        install_theme(
            (&themes, &packages),
            &theme_package(THEME),
            Vouch::Unsigned,
            &[],
        )
    };
    install().unwrap();
    assert_eq!(entries(&themes), [LOCK, "hyscribe-theme"]);
    assert!(!super::revoked(&super::themes(&themes)[0]));
    // A file or a link in the staging folder's place goes as well.
    fs::write(&stale, "a file").unwrap();
    install().unwrap();
    assert_eq!(entries(&themes), [LOCK, "hyscribe-theme"]);
    // A delete takes both leftovers with the theme, and finds a theme
    // that only they remain of.
    for name in [".hyscribe-theme.new", ".hyscribe-theme.old"] {
        fs::create_dir_all(themes.join(name).join("public")).unwrap();
    }
    let gone = || theme_active("", "");
    delete_theme((&themes, &packages), "hyscribe-theme", &gone).unwrap();
    assert_eq!(entries(&themes), [LOCK]);
    fs::create_dir_all(themes.join(".hyscribe-theme.old")).unwrap();
    delete_theme((&themes, &packages), "hyscribe-theme", &gone).unwrap();
    assert_eq!(entries(&themes), [LOCK]);
    // The same for a plugin.
    let (plugins, packages) = folders(dir.path());
    for name in [".hyscribe-test.new", ".hyscribe-test.old"] {
        fs::create_dir_all(plugins.join(name)).unwrap();
    }
    delete((&plugins, &packages), "hyscribe-test", &idle).unwrap();
    assert!(entries(&plugins).iter().all(|name| name == LOCK));
}

/// A swap that stopped after moving the approval and the fault record into
/// the staging folder, or after renaming the folder aside, leaves them to
/// the next install: an approved extension is not made unapproved.
#[test]
fn an_interrupted_swap_keeps_the_approval() {
    let dir = tempfile::tempdir().unwrap();
    let (themes, packages) = theme_folders(dir.path());
    let built_in: [&str; 0] = [];
    let install = |version: &str| {
        let text = THEME.replace("0.1.0", version);
        install_theme(
            (&themes, &packages),
            &theme_package(&text),
            Vouch::Unsigned,
            &built_in,
        )
    };
    install("0.1.0").unwrap();
    let folder = themes.join("hyscribe-theme");
    let installed = &super::themes(&themes)[0];
    approve(installed).unwrap();
    faults::write(&folder, &crate::faults::Record::default()).unwrap();
    let visitors = b"visitors 2 7 trap a\n";
    fs::write(folder.join(faults::VISITORS), visitors).unwrap();
    let (staging, old) = (
        themes.join(".hyscribe-theme.new"),
        themes.join(".hyscribe-theme.old"),
    );
    // Stopped after the records moved, before the folder went aside.
    fs::create_dir(&staging).unwrap();
    for name in [APPROVED, faults::FILE, faults::VISITORS] {
        fs::rename(folder.join(name), staging.join(name)).unwrap();
    }
    install("0.2.0").unwrap();
    let kept = || folder.join(decisions::FILE).is_file() && folder.join(faults::FILE).is_file();
    assert!(kept() && super::themes(&themes)[0].approved);
    assert!(!staging.exists() && !old.exists());
    // Stopped after the folder went aside, before the new one was in.
    fs::create_dir(&staging).unwrap();
    for name in [decisions::FILE, faults::FILE] {
        fs::rename(folder.join(name), staging.join(name)).unwrap();
    }
    fs::rename(&folder, &old).unwrap();
    install("0.3.0").unwrap();
    assert!(kept() && super::themes(&themes)[0].approved);
    assert_eq!(super::themes(&themes)[0].manifest.version, "0.3.0");
    assert_eq!(entries(&themes), [LOCK, "hyscribe-theme"]);
}

/// A swap cut short after any number of records moved never leaves a plugin
/// its faults disabled approved without its fault record, and neither does
/// putting them back.
#[test]
fn a_swap_cut_short_keeps_a_disabled_plugin_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    install((&plugins, &packages), &package(MANIFEST), Vouch::Unsigned).unwrap();
    let folder = plugins.join("hyscribe-test");
    approve_every(&list(&plugins)[0]);
    fs::write(folder.join(APPROVED), MANIFEST).unwrap();
    mark_upgraded(&folder, "0.1.0").unwrap();
    fs::write(folder.join(faults::FILE), b"left\n").unwrap();
    let visitors = b"visitors 2 7 trap a\n";
    fs::write(folder.join(faults::VISITORS), visitors).unwrap();
    assert_eq!(
        list(&plugins)[0].visitors,
        faults::Visitors::parse(visitors)
    );
    let staging = plugins.join(".hyscribe-test.new");
    fs::create_dir(&staging).unwrap();
    let stopped = || {
        let found = &list(&plugins)[0];
        assert!(!found.approved || found.disabled);
    };
    for name in RECORDS {
        stopped();
        fs::rename(folder.join(name), staging.join(name)).unwrap();
    }
    for name in RECORDS.iter().rev() {
        stopped();
        fs::rename(staging.join(name), folder.join(name)).unwrap();
    }
    stopped();
}

/// A swap that fails changes nothing: the old folder, its records and no
/// staging folder are left.
#[test]
fn a_failed_swap_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (themes, packages) = theme_folders(dir.path());
    let install = |version: &str| {
        let text = THEME.replace("0.1.0", version);
        install_theme(
            (&themes, &packages),
            &theme_package(&text),
            Vouch::Unsigned,
            &[],
        )
    };
    install("0.1.0").unwrap();
    let folder = themes.join("hyscribe-theme");
    approve(&super::themes(&themes)[0]).unwrap();
    faults::write(&folder, &crate::faults::Record::default()).unwrap();
    // The kept package cannot be written over a folder of its name.
    let kept = packages
        .join(THEME_PACKAGES)
        .join("hyscribe-theme-0.2.0.hyx");
    fs::create_dir_all(kept.join("in")).unwrap();
    assert!(install("0.2.0").is_err());
    assert!(folder.join(APPROVED).is_file() && folder.join(faults::FILE).is_file());
    assert_eq!(super::themes(&themes)[0].manifest.version, "0.1.0");
    assert_eq!(entries(&themes), [LOCK, "hyscribe-theme"]);
}

/// An install whose unpacking fails leaves no kept package or signature
/// that is not what is installed: a new version's files are gone, and the
/// files of the same version it was about to replace are back as they were.
#[cfg(unix)]
#[test]
fn a_failed_install_keeps_no_package_of_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    let first = package(MANIFEST);
    install((&plugins, &packages), &first, Vouch::Unsigned).unwrap();
    let kept = packages.join("hyscribe-test-0.1.0.hyx");
    let signature = packages.join("hyscribe-test-0.1.0.hyx.minisig");
    fs::write(&signature, "sig").unwrap();
    // The old folder of an interrupted swap that cannot be removed fails the unpacking.
    let stuck = plugins.join(".hyscribe-test.old/stuck");
    fs::create_dir_all(&stuck).unwrap();
    fs::write(stuck.join("file"), "left").unwrap();
    let mode = |mode| fs::set_permissions(&stuck, fs::Permissions::from_mode(mode)).unwrap();
    mode(0o500);
    let newer = MANIFEST.replace("version = \"0.1.0\"", "version = \"0.2.0\"");
    let error = install((&plugins, &packages), &package(&newer), Vouch::Unsigned);
    // The same version with other bytes is a replacement, undone as well.
    let again = zip(&[
        (manifest::FILE, MANIFEST.as_bytes(), true),
        (COMPONENT, component(), true),
        ("public/css/b.css", b"b {}", false),
    ]);
    let same = install((&plugins, &packages), &again, Vouch::Unsigned);
    mode(0o700);
    assert!(error.is_err() && same.is_err());
    assert_eq!(
        entries(&packages),
        ["hyscribe-test-0.1.0.hyx", "hyscribe-test-0.1.0.hyx.minisig"]
    );
    assert_eq!(fs::read(&kept).unwrap(), first);
    assert_eq!(fs::read(&signature).unwrap(), b"sig");
}

/// A theme's packages are in `packages/themes/`, never behind a link, and
/// the folder above them is made private as the new one is.
#[cfg(unix)]
#[test]
fn a_theme_package_folder_is_private_and_no_link() {
    let dir = tempfile::tempdir().unwrap();
    let (themes, packages) = theme_folders(dir.path());
    fs::create_dir_all(&packages).unwrap();
    fs::set_permissions(&packages, fs::Permissions::from_mode(0o755)).unwrap();
    let bytes = theme_package(THEME);
    install_theme((&themes, &packages), &bytes, Vouch::Unsigned, &[]).unwrap();
    assert_eq!(mode(&packages), 0o700);
    assert_eq!(mode(&packages.join(THEME_PACKAGES)), 0o700);
    // A link in its place is followed by neither command.
    let outside = dir.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("hyscribe-theme-0.1.0.hyx"), &bytes).unwrap();
    fs::remove_dir_all(packages.join(THEME_PACKAGES)).unwrap();
    std::os::unix::fs::symlink(&outside, packages.join(THEME_PACKAGES)).unwrap();
    let error = install_theme((&themes, &packages), &bytes, Vouch::Unsigned, &[]).unwrap_err();
    assert!(error.contains("is a link"), "{error}");
    let error = delete_theme((&themes, &packages), "hyscribe-theme", &|| {
        theme_active("", "")
    })
    .unwrap_err();
    assert!(error.contains("is a link"), "{error}");
    assert_eq!(entries(&outside), ["hyscribe-theme-0.1.0.hyx"]);
    assert!(themes.join("hyscribe-theme").is_dir());
}

/// A kept package of the other kind is not the extension's own, though it
/// has its id.
#[test]
fn a_package_of_another_kind_is_not_owned() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    let (themes, _) = theme_folders(dir.path());
    // A theme's package among the plugins', and a plugin's among the themes'.
    let theme = kept_theme_package(&packages, "hyscribe-test", "0.1.0");
    let theme_in_place = packages.join("hyscribe-test-0.1.0.hyx");
    fs::rename(&theme, &theme_in_place).unwrap();
    let plugin = kept(dir.path(), "hyscribe-test", "0.2.0");
    let plugin_in_place = packages
        .join(THEME_PACKAGES)
        .join("hyscribe-test-0.2.0.hyx");
    fs::rename(&plugin, &plugin_in_place).unwrap();
    let deleted = delete((&plugins, &packages), "hyscribe-test", &idle).unwrap();
    assert!(deleted.is_empty(), "{deleted:?}");
    let error = delete_theme((&themes, &packages), "hyscribe-test", &|| {
        theme_active("", "")
    })
    .unwrap_err();
    assert_eq!(error, "hyscribe-test is not installed");
    assert!(theme_in_place.is_file() && plugin_in_place.is_file());
}

/// What a theme's install or delete cannot prepare stops it before anything
/// is installed or deleted: a packages folder that is a file, what an
/// interrupted install left and cannot be removed, and a lock that is a link.
#[cfg(unix)]
#[test]
fn a_theme_command_that_cannot_prepare_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (themes, packages) = theme_folders(dir.path());
    let bytes = theme_package(THEME);
    let install = || install_theme((&themes, &packages), &bytes, Vouch::Unsigned, &[]);
    fs::write(&packages, "a file").unwrap();
    let error = install().unwrap_err();
    let names = format!("cannot install into {}: ", packages.display());
    assert!(error.starts_with(&names), "{error}");
    assert!(!themes.exists());
    fs::remove_file(&packages).unwrap();

    let stuck = themes.join(".hyscribe-theme.new/stuck");
    fs::create_dir_all(&stuck).unwrap();
    fs::write(stuck.join("file"), "left").unwrap();
    let mode = |mode| fs::set_permissions(&stuck, fs::Permissions::from_mode(mode)).unwrap();
    mode(0o500);
    let error = install().unwrap_err();
    mode(0o700);
    let names = format!("cannot install into {}: ", themes.display());
    assert!(error.starts_with(&names), "{error}");
    assert!(!themes.join("hyscribe-theme").exists() && stuck.join("file").exists());
    install().unwrap();
    assert!(!stuck.exists());

    let lock = themes.join(LOCK);
    let _ = fs::remove_file(&lock);
    std::os::unix::fs::symlink(dir.path().join("target"), &lock).unwrap();
    let idle = || theme_active("", "");
    let error = delete_theme((&themes, &packages), "hyscribe-theme", &idle).unwrap_err();
    let names = format!("cannot lock {}: ", themes.display());
    assert!(error.starts_with(&names), "{error}");
    assert!(themes.join("hyscribe-theme").is_dir() && !dir.path().join("target").exists());
}

/// The registry's revocation of an installed extension stops it loading,
/// and `revoked` says so, also of an origin that does not read.
#[test]
fn revoked_is_what_the_loader_refuses() {
    let dir = tempfile::tempdir().unwrap();
    let (themes, packages) = theme_folders(dir.path());
    install_theme(
        (&themes, &packages),
        &theme_package(THEME),
        Vouch::Unsigned,
        &[],
    )
    .unwrap();
    let installed = &super::themes(&themes)[0];
    assert!(!super::revoked(installed));
    let origin = installed.folder.join(origin::FILE);
    let mut was = Origin::parse(&fs::read(&origin).unwrap()).unwrap();
    was.revoked = Some((1, "CVE-1".into()));
    fs::write(&origin, was.text()).unwrap();
    assert!(super::revoked(installed));
    fs::write(&origin, "nonsense").unwrap();
    assert!(super::revoked(installed));
}

/// A plugin and a theme granting one option prefix would write the same
/// rows: neither installs beside the other, in either order. A theme owns no
/// table, so a table cannot be shared with one.
#[test]
fn a_plugin_and_a_theme_do_not_share_options() {
    let plugin =
        package(&MANIFEST.replace("options = [\"ext\", ", "options = [\"acme_*\", \"ext\", "));
    let theme = theme_package(&THEME.replace("[\"ext_note\"]", "[\"ext_note\", \"acme_x\"]"));
    for plugin_first in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let (plugins, packages) = folders(dir.path());
        let themes = dir.path().join("themes");
        let put_plugin = || install((&plugins, &packages), &plugin, Vouch::Unsigned);
        let put_theme = || install_theme((&themes, &packages), &theme, Vouch::Unsigned, &[]);
        let refused = if plugin_first {
            put_plugin().unwrap();
            put_theme().unwrap_err()
        } else {
            put_theme().unwrap();
            put_plugin().unwrap_err()
        };
        assert!(refused.contains(" overlaps the options "), "{refused}");
    }
}

/// The tables a plugin runs with are those approved, none while it does not
/// run, and an account is stale where they changed or it stopped running
/// (ADR 0025), whether the command or the service asks.
#[test]
fn an_account_is_stale_where_its_tables_changed_or_it_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, packages) = folders(dir.path());
    let to = (plugins.as_path(), packages.as_path());
    assert_eq!(granted_tables(&plugins), BTreeMap::new());
    install(to, &package(MANIFEST), Vouch::Unsigned).unwrap();
    // Not yet approved: it runs with none.
    let waiting = granted_tables(&plugins);
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting["hyscribe-test"], None);
    assert_eq!(
        stale_accounts(&waiting, granted_tables(&plugins)),
        ["hyscribe-test"]
    );
    approve_every(&find(&plugins, "hyscribe-test/hyscribe-test.php").unwrap());
    let before = granted_tables(&plugins);
    let tables = before["hyscribe-test"].clone().unwrap();
    assert!(tables.own.contains("ext_log"));
    // Nothing changed: nothing is stale.
    assert_eq!(
        stale_accounts(&before, granted_tables(&plugins)),
        [] as [String; 0]
    );
    // An update that asks for another table leaves it pending, so what the
    // plugin runs with is the same and its account stays; one that no
    // longer asks for a table it was approved for changes it.
    let asks = MANIFEST.replace("version = \"0.1.0\"", "version = \"0.2.0\"");
    let more = asks.replace(
        "own = [\"ext_log\", \"ext_lookup\"]",
        "own = [\"ext_log\", \"ext_lookup\", \"ext_more\"]",
    );
    install(to, &package(&more), Vouch::Unsigned).unwrap();
    assert_eq!(granted_tables(&plugins), before);
    let fewer = asks.replace("own = [\"ext_log\", \"ext_lookup\"]", "own = [\"ext_log\"]");
    let fewer = fewer.replace("0.2.0", "0.3.0");
    install(to, &package(&fewer), Vouch::Unsigned).unwrap();
    let after = granted_tables(&plugins);
    assert_ne!(before, after);
    assert_eq!(stale_accounts(&before, after), ["hyscribe-test"]);
    // A plugin that was not there before is stale too, with its tables.
    assert_eq!(
        stale_accounts(&BTreeMap::new(), granted_tables(&plugins)),
        ["hyscribe-test"]
    );
}

/// A package replaces only the installed extension of its id and kind, as
/// `allowed` judges the two, and a refusal or a component that does not load
/// leaves the old one whole.
#[test]
fn a_package_replaces_only_what_it_is_allowed_to() {
    let dir = tempfile::tempdir().unwrap();
    let (themes, packages) = theme_folders(dir.path());
    let plugins = dir.path().join("plugins");
    let yes: &dyn Fn(&Installed, &Hyx) -> Result<(), String> = &|_, _| Ok(());
    let newer = |text: &str| text.replace("version = \"0.1.0\"", "version = \"0.2.0\"");
    let over = |kind, bytes: &[u8], allowed| {
        let folder = match kind {
            Kind::Plugin => &plugins,
            Kind::Theme => &themes,
        };
        install_over((folder, &packages), bytes, Vouch::Unsigned, kind, allowed)
    };
    let (plugin, theme) = (package(&newer(MANIFEST)), theme_package(&newer(THEME)));
    assert_eq!(
        over(Kind::Plugin, &plugin, yes).unwrap_err(),
        "hyscribe-test is not installed"
    );
    assert_eq!(
        over(Kind::Theme, &theme, yes).unwrap_err(),
        "hyscribe-theme is not installed"
    );
    assert!(!plugins.join("hyscribe-test").exists() && !themes.join("hyscribe-theme").exists());
    install((&plugins, &packages), &package(MANIFEST), Vouch::Unsigned).unwrap();
    let old = theme_package(THEME);
    install_theme((&themes, &packages), &old, Vouch::Unsigned, &[]).unwrap();
    assert_eq!(over(Kind::Plugin, &theme, yes).unwrap_err(), THEME_PACKAGE);
    assert_eq!(over(Kind::Theme, &plugin, yes).unwrap_err(), PLUGIN_PACKAGE);

    let version = |folder: &Path, id, kind| read(folder, id, kind).unwrap().manifest.version;
    let no: &dyn Fn(&Installed, &Hyx) -> Result<(), String> = &|old, new| {
        Err(format!(
            "{} over {}",
            new.manifest.version, old.manifest.version
        ))
    };
    let broken = zip(&[
        (manifest::FILE, newer(THEME).as_bytes(), false),
        (COMPONENT, b"\0asm", false),
    ]);
    for (bytes, allowed) in [(&theme, no), (&broken, yes)] {
        over(Kind::Theme, bytes, allowed).unwrap_err();
        assert_eq!(version(&themes, "hyscribe-theme", Kind::Theme), "0.1.0");
        let component = fs::read(themes.join("hyscribe-theme").join(COMPONENT));
        assert_eq!(component.unwrap(), theme_component());
        assert_eq!(entries(&themes), [LOCK, "hyscribe-theme"]);
    }
    assert_eq!(
        over(Kind::Plugin, &plugin, no).unwrap_err(),
        "0.2.0 over 0.1.0"
    );
    assert_eq!(version(&plugins, "hyscribe-test", Kind::Plugin), "0.1.0");

    over(Kind::Plugin, &plugin, yes).unwrap();
    over(Kind::Theme, &theme, yes).unwrap();
    assert_eq!(version(&plugins, "hyscribe-test", Kind::Plugin), "0.2.0");
    assert_eq!(version(&themes, "hyscribe-theme", Kind::Theme), "0.2.0");
    let kept = packages.join(THEME_PACKAGES);
    assert!(kept.join("hyscribe-theme-0.2.0.hyx").is_file());
}

#[cfg(unix)]
#[test]
fn a_replacement_does_not_follow_the_theme_package_link() {
    let dir = tempfile::tempdir().unwrap();
    let (themes, packages) = theme_folders(dir.path());
    fs::create_dir_all(&packages).unwrap();
    let outside = dir.path().join("outside");
    fs::create_dir(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, packages.join(THEME_PACKAGES)).unwrap();
    let yes: &dyn Fn(&Installed, &Hyx) -> Result<(), String> = &|_, _| Ok(());
    let error = install_over(
        (&themes, &packages),
        &theme_package(THEME),
        Vouch::Unsigned,
        Kind::Theme,
        yes,
    )
    .unwrap_err();
    assert!(error.contains("is a link"), "{error}");
    assert!(!themes.join("hyscribe-theme").exists());
}
