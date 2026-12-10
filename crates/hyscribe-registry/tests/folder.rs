// SPDX-License-Identifier: AGPL-3.0-or-later

//! Checks a registry folder before it is published: serves it over HTTPS
//! and installs every plugin its index lists by name, as `hyscribe plugin
//! install <name>` does. The folder is `registry-check/` at the workspace's
//! top (or `HYSCRIBE_REGISTRY_CHECK`), its `v1/` as the registry serves it;
//! a `roots.txt` there names the root keys, else the compiled-in ones count.
//!
//! cargo test -p hyscribe-registry --test folder -- --ignored --nocapture

#![allow(clippy::unwrap_used)]

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use hyscribe_ext::manifest::Kind;
use hyscribe_ext::signature::PublicKey;
use hyscribe_fetch::{Boxed, Client, Net};
use hyscribe_registry::index::Index;
use hyscribe_registry::install::{self, Allow, Site};
use hyscribe_registry::remote::Remote;
use hyscribe_testkit::registry::Served;
use tokio::net::TcpStream;

/// Every name resolves to a public address, every connection goes to the
/// served folder.
struct Local(SocketAddr);

impl Net for Local {
    fn resolve<'a>(&'a self, _: &'a str, port: u16) -> Boxed<'a, Vec<SocketAddr>> {
        let address = SocketAddr::new([93, 184, 215, 14].into(), port);
        Box::pin(async move { Ok(vec![address]) })
    }

    fn dial(&self, _: SocketAddr) -> Boxed<'_, TcpStream> {
        Box::pin(TcpStream::connect(self.0))
    }
}

fn serve(served: &Served, root: &Path, folder: &Path) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            serve(served, root, &path);
        } else {
            let name = path.strip_prefix(root).unwrap().to_str().unwrap();
            served.put(name, std::fs::read(&path).unwrap());
        }
    }
}

fn roots(folder: &Path) -> Vec<PublicKey> {
    let listed = std::fs::read_to_string(folder.join("roots.txt"));
    let listed = listed.unwrap_or_else(|_| hyscribe_registry::ROOTS.join("\n"));
    let keys = listed.lines().filter(|line| line.starts_with("RW"));
    let keys: Vec<PublicKey> = keys.map(|key| PublicKey::parse(key).unwrap()).collect();
    assert!(
        !keys.is_empty(),
        "no root key: none compiled in and no roots.txt"
    );
    keys
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "checks a registry folder the tooling built"]
async fn every_plugin_installs_by_name() {
    let folder = std::env::var_os("HYSCRIBE_REGISTRY_CHECK").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../registry-check"),
        PathBuf::from,
    );
    let served = Served::start().unwrap();
    serve(&served, &folder, &folder.join("v1"));
    let net = Arc::new(Local(served.address));
    let client = Client::new(hyscribe_testkit::registry::roots(), net, Arc::new(()));
    let remote = Remote::new(&client, "https://pages.test/").unwrap();
    let roots = roots(&folder);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let index = Index::parse(&std::fs::read(folder.join("v1/index.json")).unwrap()).unwrap();
    let mut failed = Vec::new();
    for entry in index.extensions.iter().filter(|e| e.kind == Kind::Plugin) {
        let home = tempfile::tempdir().unwrap();
        let site = Site {
            home: home.path(),
            roots: &roots,
            now,
        };
        match install::install(&remote, &site, (&entry.id, None), Allow::default()).await {
            Ok(text) => print!("{text}"),
            Err(why) => failed.push(format!("{}: {why}", entry.id)),
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
    assert!(!index.extensions.is_empty(), "the index lists nothing");
}
