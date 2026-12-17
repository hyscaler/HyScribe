// SPDX-License-Identifier: AGPL-3.0-or-later

//! Revocation (ADR 0024): an installed version or signing key the registry revokes gets a
//! `revoked` line in `origin.txt` and stops loading; unsigned and trusted packages are not its.

use std::path::Path;

use hyscribe_ext::installed;
use hyscribe_ext::origin::{self, Signer};

use crate::index::Index;
use crate::keys::KeyList;

/// Marks revoked at `now` each plugin in `plugins` and each theme in
/// `themes` that `keys` or `index` revokes and is not marked yet; it answers
/// what it marked, as `<id>: <reason>`, or what it could not write.
pub fn revoke(
    (plugins, themes): (&Path, &Path),
    keys: &KeyList,
    index: Option<&Index>,
    now: u64,
) -> Result<Vec<String>, String> {
    let mut marked = Vec::new();
    let found = installed::list(plugins)
        .into_iter()
        .chain(installed::themes(themes));
    for plugin in found {
        let Ok(Some(mut origin)) = origin::read(&plugin.folder) else {
            continue;
        };
        let Some((signer, key)) = origin.signer.clone() else {
            continue;
        };
        if signer == Signer::Trusted || origin.revoked.is_some() {
            continue;
        }
        let manifest = &plugin.manifest;
        let reason = if keys.revoked.contains(&key) {
            format!("its signing key {key} was revoked")
        } else {
            let revoked =
                index.and_then(|i| i.revoked(&manifest.id, &manifest.version, &origin.sha256));
            let Some(reason) = revoked else { continue };
            reason.to_string()
        };
        marked.push(format!("{}: {reason}", manifest.id));
        origin.revoked = Some((now, reason));
        let written = origin::write(&plugin.folder, &origin);
        written.map_err(|e| format!("cannot mark {} revoked: {e}", manifest.id))?;
    }
    Ok(marked)
}

#[cfg(test)]
mod tests;
