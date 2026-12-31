// SPDX-License-Identifier: AGPL-3.0-or-later

//! A package compiles once for as long as its bytes stay the same.

use super::*;

fn prepared(host: &Host, slug: &str, wasm: &[u8], grants: Grants) -> Result<(), Fault> {
    let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
    host.prepare(Package {
        kind: manifest::Kind::Plugin,
        sdk: "0.10",
        slug,
        wasm,
        grants,
        limits: Limits::default(),
        folder: folder.path(),
    })
    .map(drop)
}

fn compilations(host: &Host) -> usize {
    host.compilations.load(Ordering::Relaxed)
}

#[test]
fn the_same_bytes_compile_once() -> Result<(), Fault> {
    let host = Host::new()?;
    prepared(&host, "ext", component(), grants())?;
    prepared(&host, "ext", component(), grants())?;
    assert_eq!(compilations(&host), 1);
    Ok(())
}

#[test]
fn changed_bytes_compile_again_and_replace_the_old() -> Result<(), Fault> {
    let host = Host::new()?;
    prepared(&host, "ext", component(), grants())?;
    let _ = prepared(&host, "ext", addon(), addon_grants());
    assert_eq!(compilations(&host), 2);
    let _ = prepared(&host, "ext", addon(), addon_grants());
    assert_eq!(compilations(&host), 2);
    prepared(&host, "ext", component(), grants())?;
    assert_eq!(compilations(&host), 3);
    Ok(())
}

#[test]
fn each_slug_keeps_its_own() -> Result<(), Fault> {
    let host = Host::new()?;
    prepared(&host, "ext", component(), grants())?;
    prepared(&host, "other", component(), grants())?;
    prepared(&host, "ext", component(), grants())?;
    assert_eq!(compilations(&host), 2);
    Ok(())
}

#[test]
fn bytes_that_do_not_compile_are_not_kept() {
    let host = Host::new().unwrap();
    for _ in 0..2 {
        assert!(prepared(&host, "ext", b"nonsense", grants()).is_err());
    }
    assert_eq!(compilations(&host), 0);
    assert!(host.compiled.lock().unwrap().is_empty());
}
