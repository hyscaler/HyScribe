// SPDX-License-Identifier: AGPL-3.0-or-later

//! The plugin of docs/extensions/rust/first-plugin.md: the guide quotes its
//! files, and it loads with what its manifest asks for and with nothing less.

use std::process::Command;

use hyscribe_ext::{Extension, Fault, Host, Limits, Manifest, Package};

const GUIDE: &str = include_str!("../../../docs/extensions/rust/first-plugin.md");
const MANIFEST: &str =
    include_str!("../../hyscribe-sdk/examples/hyscribe-events/hyscribe.ext.toml");
const SOURCE: &str = include_str!("../../hyscribe-sdk/examples/hyscribe-events/src/lib.rs");
const TESTS: &str = include_str!("../../hyscribe-sdk/examples/hyscribe-events/src/tests.rs");

/// The code blocks of the guide in a language.
fn blocks(language: &str) -> Vec<&'static str> {
    let fence = format!("```{language}\n");
    let after = GUIDE.split(&fence).skip(1);
    after.filter_map(|text| text.split("```").next()).collect()
}

#[test]
fn the_guide_quotes_the_plugin() {
    let rust = blocks("rust");
    assert!(rust.len() > 5);
    for block in rust {
        let quoted = SOURCE.contains(block) || TESTS.contains(block);
        assert!(quoted, "not in the example:\n{block}");
    }
    let manifest = blocks("toml");
    assert!(manifest.iter().any(|block| MANIFEST.ends_with(block)));
}

fn load(host: &Host, manifest: &Manifest) -> Result<Extension, Fault> {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/guest/build.sh");
    let built = Command::new("sh").arg(script).arg("events").output();
    let built = built.expect("run guest/build.sh");
    let said = String::from_utf8_lossy(&built.stderr);
    assert!(built.status.success(), "{said}");
    let path = String::from_utf8_lossy(&built.stdout);
    let wasm = std::fs::read(path.trim()).expect("read the component");
    let folder = tempfile::tempdir().expect("a folder");
    host.load(Package {
        kind: manifest.kind,
        sdk: "0.10",
        slug: &manifest.id,
        wasm: &wasm,
        grants: manifest.grants.clone(),
        limits: Limits::default(),
        folder: folder.path(),
    })
}

#[test]
fn it_loads_with_its_manifest_and_not_without_a_key() -> Result<(), Fault> {
    let host = Host::new()?;
    let manifest = Manifest::parse(MANIFEST.as_bytes()).expect("the manifest");
    assert!(!load(&host, &manifest)?.disabled());
    let mut plain = manifest;
    plain.grants.sensitive.clear();
    let refused = load(&host, &plain).err();
    assert!(matches!(refused, Some(Fault::Refused(why)) if why.contains("wp_mail_from_name")));
    Ok(())
}

#[test]
fn the_reference_shows_a_manifest_that_reads() {
    let page = include_str!("../../../docs/EXTENSIONS.md");
    let (_, after) = page
        .split_once("### Manifest\n\n```toml\n")
        .expect("a manifest");
    let (sample, _) = after.split_once("```").expect("its end");
    Manifest::parse(sample.as_bytes()).expect("the sample reads");
}
