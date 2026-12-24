// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_ext::origin;
use hyscribe_testkit::minisign::{Key, key_list, sign_keys};
use hyscribe_testkit::registry::Served;

use super::*;
use crate::tests::{BASE, NOW, Release, client, package, publish, release, test_roots};

/// A site in a fresh folder whose registry is fetched and kept, with key 7
/// trusted; `reach` says whether its uploads may fetch the registry.
struct Test {
    folder: tempfile::TempDir,
    served: Served,
    client: hyscribe_fetch::Client,
    roots: Vec<PublicKey>,
    trusted: Vec<PublicKey>,
    now: u64,
    reach: bool,
}

impl Test {
    async fn new() -> Test {
        let served = Served::start().unwrap();
        publish(&served, 1, &[release("0.1.0")], &[]);
        let test = Test {
            folder: tempfile::tempdir().unwrap(),
            client: client(&served),
            served,
            roots: test_roots(),
            trusted: vec![PublicKey::parse(&Key(7).public()).unwrap()],
            now: NOW,
            reach: true,
        };
        let remote = test.remote();
        let registry = test.home().join("registry");
        remote.refresh(&registry, &test.roots, NOW).await.unwrap();
        test
    }

    fn remote(&self) -> Remote<'_> {
        Remote::new(&self.client, BASE).unwrap()
    }

    fn home(&self) -> &Path {
        self.folder.path()
    }

    fn site(&self) -> Site<'_> {
        Site {
            home: self.home(),
            roots: &self.roots,
            now: self.now,
        }
    }

    async fn upload(&self, user: u64, bytes: &[u8], seed: u8) -> Result<Staged, String> {
        let file = Key(seed).sign(bytes, &claim(bytes, "0.1.0"));
        self.upload_signed(user, bytes, file.as_bytes()).await
    }

    async fn upload_signed(&self, user: u64, bytes: &[u8], file: &[u8]) -> Result<Staged, String> {
        let remote = self.reach.then(|| self.remote());
        let site = self.site();
        stage_upload(remote.as_ref(), &site, &self.trusted, user, (bytes, file)).await
    }

    async fn install(&self, user: u64, sha256: &str) -> Result<Manifest, String> {
        let remote = self.reach.then(|| self.remote());
        install_staged(remote.as_ref(), &self.site(), &self.trusted, user, sha256).await
    }

    fn staged(&self) -> Vec<String> {
        let packages = fs::read_dir(self.home().join("packages")).unwrap();
        let mut names: Vec<String> = packages
            .flatten()
            .map(|entry| entry.file_name().into_string().unwrap())
            .filter(|name| name.starts_with(".staged-"))
            .collect();
        names.sort();
        names
    }

    fn origin(&self) -> String {
        let folder = self.home().join("plugins/hyscribe-test");
        origin::read(&folder).unwrap().unwrap().text()
    }
}

fn claim(bytes: &[u8], version: &str) -> String {
    format!(
        "hyscribe-package id=hyscribe-test version={version} sdk=0.10 sha256={} signed={NOW}",
        signature::sha256(bytes)
    )
}

/// An upload signed by a trusted key is staged with what it asks for, and
/// installed once confirmed with its SHA-256, as a local file is.
#[tokio::test]
async fn an_upload_is_staged_then_installed() {
    #[cfg(unix)]
    hyscribe_testkit::clear_umask();
    let test = Test::new().await;
    let bytes = package("0.1.0", "");
    let staged = test.upload(2, &bytes, 7).await.unwrap();
    assert_eq!(staged.manifest.id, "hyscribe-test");
    assert_eq!(
        (staged.from, staged.signer),
        (Source::Upload, Signer::Trusted)
    );
    assert_eq!(staged.key, Key(7).id());
    assert_eq!(staged.sha256, signature::sha256(&bytes));
    assert_eq!(staged.asks, asks(&staged.manifest));
    assert_eq!(
        test.staged(),
        [
            ".staged-2.hyx",
            ".staged-2.hyx.from",
            ".staged-2.hyx.minisig"
        ]
    );
    let from = fs::read_to_string(test.home().join("packages/.staged-2.hyx.from")).unwrap();
    assert_eq!(from, format!("upload {NOW}\n"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |name: &str| {
            let path = test.home().join(name);
            fs::metadata(path).unwrap().permissions().mode() & 0o777
        };
        assert_eq!(mode("packages"), 0o700);
        for name in test.staged() {
            assert_eq!(mode(&format!("packages/{name}")), 0o600, "{name}");
        }
    }
    assert!(
        test.install(3, &staged.sha256)
            .await
            .unwrap_err()
            .starts_with("no package waits")
    );
    assert_eq!(
        test.staged().len(),
        3,
        "another user's confirmation leaves it"
    );
    let installed = test.install(2, &staged.sha256).await.unwrap();
    assert_eq!(installed.version, "0.1.0");
    assert!(test.staged().is_empty());
    assert_eq!(
        test.origin(),
        format!("trusted {} {}\n", Key(7).id(), staged.sha256)
    );
    assert!(
        test.home()
            .join("packages/hyscribe-test-0.1.0.hyx")
            .is_file()
    );
    let again = test.upload(2, &bytes, 7).await.unwrap_err();
    assert!(
        again.starts_with("hyscribe-test is already installed;"),
        "{again}"
    );
}

/// The key list vouches for an upload as for a local file; an unknown key, a
/// revoked version or another package's signature stage nothing.
#[tokio::test]
async fn an_upload_needs_a_signature_the_site_trusts() {
    let mut test = Test::new().await;
    let bytes = package("0.1.0", "");
    let registry = test.upload(1, &bytes, 11).await.unwrap();
    assert_eq!(registry.signer, Signer::Signed);
    let unknown = test.upload(1, &bytes, 12).await.unwrap_err();
    assert!(unknown.contains(&Key(12).id()), "{unknown}");
    assert!(
        test.staged().is_empty(),
        "a refused upload unstages the last"
    );
    let file = Key(7).sign(&bytes, &claim(&bytes, "0.2.0"));
    let moved = test.upload_signed(1, &bytes, file.as_bytes()).await;
    assert_eq!(
        moved.unwrap_err(),
        "its signature is for hyscribe-test 0.2.0 of SDK 0.10"
    );
    let broken = package("0.1.0", "broken");
    assert!(test.upload(1, &broken, 7).await.is_err());
    let theme = hyscribe_testkit::hyx::zip(&[
        (
            "hyscribe.ext.toml",
            include_bytes!("../../../hyscribe-ext/guest/theme/hyscribe.ext.toml"),
            true,
        ),
        ("extension.wasm", crate::tests::guest::component(), true),
    ]);
    let file = Key(7).sign(&theme, &claim(&theme, "0.1.0"));
    let refused = test.upload_signed(1, &theme, file.as_bytes()).await;
    assert_eq!(refused.unwrap_err(), hyscribe_ext::installed::THEME_PACKAGE);
    test.trusted.clear();
    let untrusted = test.upload(1, &bytes, 7).await.unwrap_err();
    assert!(untrusted.contains(&Key(7).id()), "{untrusted}");
    publish(&test.served, 2, &[release("0.1.0")], &[("0.1.0", "CVE-2")]);
    let registry = test.home().join("registry");
    test.remote()
        .refresh(&registry, &test.roots, NOW)
        .await
        .unwrap();
    let revoked = test.upload(1, &bytes, 11).await.unwrap_err();
    assert_eq!(revoked, "hyscribe-test 0.1.0 is revoked: CVE-2");
    assert!(test.staged().is_empty());
}

/// Serves a key list of `serial` that revokes packages key 11, over the
/// index `publish` served.
fn revoke_packages_key(served: &Served, serial: u64) {
    let keys = [
        (&Key(10), r#""index""#, NOW - 10, NOW + 10),
        (&Key(11), r#""packages""#, NOW - 10, NOW + 10),
    ];
    let list = key_list(serial, NOW + 100, &keys, &[&Key(11).id()]);
    let signatures = sign_keys(&list, serial, NOW + 100, &[&Key(1), &Key(2)]);
    for (n, signature) in signatures.into_iter().enumerate() {
        served.put(&format!("v1/keys.json.{}.minisig", n + 1), signature);
    }
    served.put("v1/keys.json", list);
}

/// A registry key revoked since the key list was kept vouches for no upload:
/// the list is fetched again before staging and before installing.
#[tokio::test]
async fn an_upload_is_checked_against_the_registrys_newest_key_list() {
    let test = Test::new().await;
    let bytes = package("0.1.0", "");
    let sha = test.upload(1, &bytes, 11).await.unwrap().sha256;
    revoke_packages_key(&test.served, 2);
    let revoked = format!("key {} is revoked", Key(11).id());
    assert_eq!(test.install(1, &sha).await.unwrap_err(), revoked);
    assert!(!test.home().join("plugins/hyscribe-test").exists());
    assert_eq!(test.upload(1, &bytes, 11).await.unwrap_err(), revoked);
    assert!(test.staged().is_empty());
    let kept = fs::read_to_string(test.home().join("registry/state")).unwrap();
    assert_eq!(kept, "keys 2\nindex 1\n");
}

/// When the registry cannot be fetched, or the site does not fetch it, a
/// registry key's upload is checked against the kept key list only if it
/// was fetched within a day; a trusted key's needs no key list at all.
#[tokio::test]
async fn an_upload_needs_a_key_list_fetched_within_a_day() {
    let mut test = Test::new().await;
    let bytes = package("0.1.0", "");
    let checked = test.home().join("registry/checked");
    let stale = "the registry's key list, which its signature is checked against, was not fetched in the last 24 hours and cannot be fetched now: ";
    for reach in [true, false] {
        test.reach = reach;
        if reach {
            test.served.remove("v1/keys.json");
        }
        // Fetched now or a day ago, the kept list vouches.
        fs::write(&checked, format!("{}\n", NOW - FETCHED_WITHIN)).unwrap();
        test.upload(1, &bytes, 11).await.unwrap();
        fs::write(&checked, format!("{NOW}\n")).unwrap();
        let sha = test.upload(1, &bytes, 11).await.unwrap().sha256;
        assert_eq!(test.install(1, &sha).await.unwrap().id, "hyscribe-test");
        fs::remove_dir_all(test.home().join("plugins/hyscribe-test")).unwrap();
        // Older, ahead of the clock, or never fetched: refused.
        for at in [Some(NOW - FETCHED_WITHIN - 1), Some(NOW + 1), None] {
            match at {
                Some(at) => fs::write(&checked, format!("{at}\n")).unwrap(),
                None => fs::remove_file(&checked).unwrap(),
            }
            let refused = test.upload(1, &bytes, 11).await.unwrap_err();
            assert!(refused.starts_with(stale), "{reach} {at:?}: {refused}");
            assert!(test.staged().is_empty());
        }
        let why = test.upload(1, &bytes, 11).await.unwrap_err();
        let why = why.strip_prefix(stale).unwrap().to_string();
        match reach {
            true => assert!(why.contains("v1/keys.json is not there: "), "{why}"),
            false => assert_eq!(why, "the site does not fetch from the registry"),
        }
        // A trusted key's upload needs no key list.
        test.upload(1, &bytes, 7).await.unwrap();
        // Staged while the list was fresh, installed once it is not.
        fs::write(&checked, format!("{NOW}\n")).unwrap();
        let sha = test.upload(1, &bytes, 11).await.unwrap().sha256;
        fs::write(&checked, format!("{}\n", NOW - FETCHED_WITHIN - 1)).unwrap();
        let refused = test.install(1, &sha).await.unwrap_err();
        assert!(refused.starts_with(stale), "{refused}");
        assert!(!test.home().join("plugins/hyscribe-test").exists());
    }
}

/// A confirmation installs only the package shown, in time, verified again.
#[tokio::test]
async fn a_confirmation_installs_only_what_was_shown() {
    let mut test = Test::new().await;
    let bytes = package("0.1.0", "");
    let sha = test.upload(1, &bytes, 7).await.unwrap().sha256;
    assert!(
        test.install(1, &"0".repeat(64))
            .await
            .unwrap_err()
            .starts_with("the package waiting is not")
    );
    assert!(
        test.staged().is_empty(),
        "a refused confirmation unstages it"
    );
    test.upload(1, &bytes, 7).await.unwrap();
    test.now = NOW + STAGED_FOR + 1;
    assert!(
        test.install(1, &sha)
            .await
            .unwrap_err()
            .starts_with("no package waits")
    );
    test.now = NOW;
    test.upload(1, &bytes, 7).await.unwrap();
    test.now = NOW - 1;
    assert!(
        test.install(1, &sha)
            .await
            .unwrap_err()
            .starts_with("no package waits")
    );
    test.now = NOW;
    test.upload(1, &bytes, 7).await.unwrap();
    test.trusted.clear();
    let unknown = test.install(1, &sha).await.unwrap_err();
    assert!(unknown.contains(&Key(7).id()), "{unknown}");
    test.trusted = vec![PublicKey::parse(&Key(7).public()).unwrap()];
    test.upload(1, &bytes, 7).await.unwrap();
    let path = test.home().join("packages/.staged-1.hyx.from");
    for line in [
        &b"upload\n"[..],
        b"other 1\n",
        b"upload x\n",
        b"upload 1",
        b"upload \n",
        b"upload \xff\n",
    ] {
        fs::write(&path, line).unwrap();
        assert!(
            test.install(1, &sha)
                .await
                .unwrap_err()
                .starts_with("no package waits"),
            "{line:?}"
        );
        test.upload(1, &bytes, 7).await.unwrap();
    }
    // A signed time is refused, though `parse` takes it.
    fs::write(&path, format!("upload +{NOW}\n")).unwrap();
    let signed = test.install(1, &sha).await.unwrap_err();
    assert!(signed.starts_with("no package waits"), "{signed}");
    test.upload(1, &bytes, 7).await.unwrap();
    fs::write(test.home().join("packages/.staged-1.hyx.minisig"), "x").unwrap();
    let unread = test.install(1, &sha).await.unwrap_err();
    assert_eq!(unread, "signature: a signature file has four lines");
    test.upload(1, &bytes, 7).await.unwrap();
    fs::write(&path, format!("registry {NOW}\n")).unwrap();
    assert_eq!(
        test.install(1, &sha).await.unwrap_err(),
        "the registry did not sign it"
    );
    let staged = test.home().join("packages/.staged-1.hyx");
    for part in ["", ".minisig"] {
        test.upload(1, &bytes, 7).await.unwrap();
        fs::remove_file(format!("{}{part}", staged.display())).unwrap();
        let gone = test.install(1, &sha).await.unwrap_err();
        assert!(gone.starts_with("no package waits"), "{part}: {gone}");
    }
    // Signed, but no package: staging refuses it, so it is written in place.
    test.upload(1, &bytes, 7).await.unwrap();
    let broken = b"not a package".to_vec();
    fs::write(&staged, &broken).unwrap();
    let file = Key(7).sign(&broken, &claim(&broken, "0.1.0"));
    fs::write(format!("{}.minisig", staged.display()), file).unwrap();
    assert!(test.install(1, &signature::sha256(&broken)).await.is_err());
    test.upload(1, &bytes, 7).await.unwrap();
    fs::create_dir_all(test.home().join("plugins/hyscribe-test")).unwrap();
    let there = test.install(1, &sha).await.unwrap_err();
    assert!(
        there.starts_with("hyscribe-test is already installed;"),
        "{there}"
    );
    // The last second it waits still installs.
    fs::remove_dir(test.home().join("plugins/hyscribe-test")).unwrap();
    test.upload(1, &bytes, 7).await.unwrap();
    test.now = NOW + STAGED_FOR;
    assert_eq!(test.install(1, &sha).await.unwrap().id, "hyscribe-test");
}

/// The registry's package is chosen, downloaded and verified as `hyscribe
/// plugin install <name>` does, staged, and installed as the registry's.
#[tokio::test]
async fn a_registry_install_is_staged_then_installed() {
    let test = Test::new().await;
    let remote = test.remote();
    test.upload(1, &package("0.1.0", ""), 7).await.unwrap();
    let missing = stage_registry(&remote, &test.site(), 1, "nothing").await;
    assert_eq!(
        missing.unwrap_err(),
        "nothing is not a plugin in the registry"
    );
    assert!(
        test.staged().is_empty(),
        "a refused choice unstages the last"
    );
    let staged = stage_registry(&remote, &test.site(), 1, "hyscribe-test")
        .await
        .unwrap();
    assert_eq!(
        (staged.from, staged.signer),
        (Source::Registry, Signer::Registry)
    );
    assert_eq!(staged.key, Key(11).id());
    test.install(1, &staged.sha256).await.unwrap();
    assert_eq!(
        test.origin(),
        format!("registry {} {}\n", Key(11).id(), staged.sha256)
    );
    let again = stage_registry(&remote, &test.site(), 1, "hyscribe-test").await;
    assert!(
        again
            .unwrap_err()
            .starts_with("hyscribe-test is already installed;")
    );
    let named = stage_registry(&remote, &test.site(), 1, "../x").await;
    assert_eq!(named.unwrap_err(), "../x is not a plugin's name");
}

/// A version this HyScribe cannot run, or a registry not answering, stages
/// nothing.
#[tokio::test]
async fn a_registry_refusal_stages_nothing() {
    let test = Test::new().await;
    let remote = test.remote();
    let newer = Release {
        requires: "99.0.0",
        ..release("0.2.0")
    };
    publish(&test.served, 2, &[newer], &[]);
    let site = test.site();
    let unmet = stage_registry(&remote, &site, 1, "hyscribe-test").await;
    let unmet = unmet.unwrap_err();
    assert!(unmet.contains("99.0.0"), "{unmet}");
    test.served.remove("v1/keys.json");
    let unreached = stage_registry(&remote, &site, 1, "hyscribe-test").await;
    let unreached = unreached.unwrap_err();
    assert!(
        unreached.contains("v1/keys.json is not there: "),
        "{unreached}"
    );
    assert!(!test.home().join("packages").exists());
}

/// Staging replaces the user's last package and removes others' stale or
/// unreadable ones, nothing else; a folder it cannot write stages nothing.
#[tokio::test]
async fn staging_expires_and_fails_cleanly() {
    let mut test = Test::new().await;
    let bytes = package("0.1.0", "");
    test.upload(1, &bytes, 7).await.unwrap();
    test.upload(2, &bytes, 7).await.unwrap();
    let packages = test.home().join("packages");
    fs::write(packages.join(".staged-2.hyx.from"), "upload x\n").unwrap();
    fs::write(packages.join(".staged-x.hyx.from"), "upload 1\n").unwrap();
    fs::write(packages.join("kept.hyx"), "x").unwrap();
    test.now = NOW + STAGED_FOR;
    test.upload(3, &bytes, 7).await.unwrap();
    let left = test.staged();
    assert!(left.contains(&".staged-1.hyx".to_string()), "{left:?}");
    assert!(
        !left.iter().any(|name| name.starts_with(".staged-2.")),
        "{left:?}"
    );
    assert!(left.contains(&".staged-x.hyx.from".to_string()));
    test.now += 1;
    test.upload(3, &bytes, 7).await.unwrap();
    assert!(
        !test
            .staged()
            .iter()
            .any(|name| name.starts_with(".staged-1."))
    );
    assert!(packages.join("kept.hyx").is_file());
    discard(test.home(), 3);
    fs::create_dir(packages.join(".staged-4.hyx.minisig")).unwrap();
    let failed = test.upload(4, &bytes, 7).await.unwrap_err();
    assert!(failed.starts_with("cannot write "), "{failed}");
    assert!(!packages.join(".staged-4.hyx").exists());
}

/// Of the index, the plugins with a version for an SDK this binary links,
/// each at its newest such SDK.
#[test]
fn the_index_lists_plugins_for_a_linked_sdk() {
    use crate::index::Entry;
    let entry = |id: &str, kind, latest: &[(&str, &str)]| Entry {
        id: id.into(),
        kind,
        latest: latest
            .iter()
            .map(|(s, v)| (s.to_string(), v.to_string()))
            .collect(),
        sha256: String::new(),
        size: 0,
    };
    let (oldest, newest) = (manifest::SDK[0], manifest::SDK[manifest::SDK.len() - 1]);
    let index = Index {
        serial: 1,
        expires: 1,
        extensions: vec![
            entry(
                "both",
                Kind::Plugin,
                &[(oldest, "0.1.0"), (newest, "0.2.0")],
            ),
            entry("a-theme", Kind::Theme, &[(newest, "1.0.0")]),
            entry("future", Kind::Plugin, &[("99.0", "1.0.0")]),
            entry("old", Kind::Plugin, &[(oldest, "0.1.0")]),
        ],
        revoked: Vec::new(),
    };
    assert_eq!(
        listed(&index),
        [("both", newest, "0.2.0"), ("old", oldest, "0.1.0")]
    );
}
