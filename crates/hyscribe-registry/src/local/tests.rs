// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_ext::signature::sha256;
use hyscribe_testkit::minisign::Key;
use hyscribe_testkit::registry::Served;

use super::*;
use crate::remote::Remote;
use crate::tests::{BASE, NOW, client, package, publish, release, test_roots};

/// The trusted comment of the test extension's package `bytes` at 0.1.0.
fn claim(bytes: &[u8]) -> String {
    format!(
        "hyscribe-package id=hyscribe-test version=0.1.0 sdk=0.8 sha256={} signed={NOW}",
        sha256(bytes)
    )
}

#[test]
fn trusted_keys_must_read() {
    let keys = [Key(5).public(), Key(7).public()];
    let read = trusted(&keys).unwrap();
    assert_eq!(
        read.iter().map(PublicKey::id).collect::<Vec<_>>(),
        [Key(5).id(), Key(7).id()]
    );
    assert_eq!(
        trusted(&[Key(5).public(), "RWQx".into()]).unwrap_err(),
        "EXTENSION_TRUSTED_KEYS: RWQx is not a minisign public key"
    );
}

/// A trusted key vouches before the registry's are read; a registry key
/// needs the kept key list, and the kept index's revocations hold.
#[tokio::test]
async fn trusted_keys_then_the_kept_registry() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let roots = test_roots();
    let bytes = package("0.1.0", "");
    let trusted = [PublicKey::parse(&Key(7).public()).unwrap()];
    let by = |seed: u8| Key(seed).sign(&bytes, &claim(&bytes)).into_bytes();
    let check =
        |file: &[u8], trusted: &[PublicKey]| vouched(home, (trusted, &roots), (&bytes, file), NOW);
    let (signer, key, claimed) = check(&by(7), &trusted).unwrap();
    assert_eq!((signer, key.id()), (Signer::Trusted, Key(7).id()));
    assert_eq!(
        (claimed.id.as_str(), claimed.sha256),
        ("hyscribe-test", sha256(&bytes))
    );
    let none = check(&by(11), &trusted).unwrap_err();
    assert!(
        none.starts_with("no key list is kept in registry/"),
        "{none}"
    );
    assert_eq!(
        check(b"x", &trusted).unwrap_err(),
        "signature: a signature file has four lines"
    );
    let served = Served::start().unwrap();
    publish(&served, 1, &[release("0.1.0")], &[("0.1.0", "CVE-1")]);
    let client = client(&served);
    let remote = Remote::new(&client, BASE).unwrap();
    remote
        .refresh(&home.join("registry"), &roots, NOW)
        .await
        .unwrap();
    let revoked = check(&by(11), &[]).unwrap_err();
    assert_eq!(revoked, "hyscribe-test 0.1.0 is revoked: CVE-1");
    publish(&served, 2, &[release("0.1.0")], &[]);
    remote
        .refresh(&home.join("registry"), &roots, NOW)
        .await
        .unwrap();
    let (signer, key, _) = check(&by(11), &[]).unwrap();
    assert_eq!((signer, key.id()), (Signer::Signed, Key(11).id()));
    let other = Key(11).sign(b"another file", &claim(&bytes));
    let expected = format!("its signature does not verify with key {}", Key(11).id());
    assert_eq!(check(other.as_bytes(), &[]).unwrap_err(), expected);
    // Without the index nothing says whether it is revoked.
    std::fs::remove_file(home.join("registry/index.json")).unwrap();
    let unknown = check(&by(11), &[]).unwrap_err();
    assert!(
        unknown.starts_with("no index is kept in registry/"),
        "{unknown}"
    );
}
