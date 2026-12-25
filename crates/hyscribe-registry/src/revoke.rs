// SPDX-License-Identifier: AGPL-3.0-or-later

//! Revocation (ADR 0024): an installed version or signing key the registry revokes gets a
//! `revoked` line in `origin.txt` and stops loading; unsigned and trusted packages are not its.

use std::path::Path;

use hyscribe_ext::installed::{self, Installed};
use hyscribe_ext::origin::{self, Origin, Signer};

use crate::index::Index;
use crate::keys::KeyList;

/// Marks revoked at `now` each plugin in `plugins` and each theme in
/// `themes` that `keys` or `index` revokes and is not marked yet; it answers
/// what it marked, as `<id>: <reason>`. One it cannot mark does not stop the
/// others: the error, once all are done, names each and what was marked.
pub fn revoke(
    (plugins, themes): (&Path, &Path),
    keys: &KeyList,
    index: Option<&Index>,
    now: u64,
) -> Result<Vec<String>, String> {
    let mut marked = Vec::new();
    let mut failed = Vec::new();
    let kinds: [(&Path, List); 2] = [(plugins, installed::list), (themes, installed::themes)];
    for (folder, list) in kinds {
        let due = |found: &Installed| revocation(found, keys, index);
        if !list(folder).iter().any(|found| due(found).is_some()) {
            continue;
        }
        // Read again under the install's lock, so that a version swapped in
        // meanwhile is not marked for the one it replaced.
        let _lock = match installed::lock(folder) {
            Ok(lock) => lock,
            Err(e) => {
                failed.push(format!("cannot lock {}: {e}", folder.display()));
                continue;
            }
        };
        for found in list(folder) {
            let Some((mut origin, reason)) = due(&found) else {
                continue;
            };
            let id = &found.manifest.id;
            origin.revoked = Some((now, reason.clone()));
            match origin::write(&found.folder, &origin) {
                Ok(()) => marked.push(format!("{id}: {reason}")),
                Err(e) => failed.push(format!("cannot mark {id} revoked: {e}")),
            }
        }
    }
    if failed.is_empty() {
        return Ok(marked);
    }
    failed.extend(marked.iter().map(|marked| format!("revoked {marked}")));
    Err(failed.join("; "))
}

/// What reads the extensions installed in a folder.
type List = fn(&Path) -> Vec<Installed>;

/// The origin of `found` and why `keys` or `index` revokes it: none when
/// neither does, it is marked already or the registry did not sign it.
fn revocation(
    found: &Installed,
    keys: &KeyList,
    index: Option<&Index>,
) -> Option<(Origin, String)> {
    let origin = origin::read(&found.folder).ok()??;
    let (signer, key) = origin.signer.as_ref()?;
    if *signer == Signer::Trusted || origin.revoked.is_some() {
        return None;
    }
    let manifest = &found.manifest;
    let reason = if keys.revoked.contains(key) {
        format!("its signing key {key} was revoked")
    } else {
        index?
            .revoked(&manifest.id, &manifest.version, &origin.sha256)?
            .to_string()
    };
    Some((origin, reason))
}

#[cfg(test)]
mod tests;
