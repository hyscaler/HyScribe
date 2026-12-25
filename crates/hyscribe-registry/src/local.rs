// SPDX-License-Identifier: AGPL-3.0-or-later

//! Who vouches for a package not fetched by name (ADR 0024), for both
//! `hyscribe plugin install <file>` and hs-admin's upload.

use std::path::Path;

use hyscribe_ext::origin::Signer;
use hyscribe_ext::signature::{self, Claim, PublicKey, Signature};

use crate::keys::package_key;
use crate::{kept, revoke};

/// `EXTENSION_TRUSTED_KEYS` read, each a minisign public key.
pub fn trusted(keys: &[String]) -> Result<Vec<PublicKey>, String> {
    let keys = keys.iter().map(|key| {
        PublicKey::parse(key)
            .ok_or_else(|| format!("EXTENSION_TRUSTED_KEYS: {key} is not a minisign public key"))
    });
    keys.collect()
}

/// A trusted key, else a kept registry packages key, vouching for `bytes` by
/// `file`, with its claim; errors about the file itself start `signature: `.
pub fn vouched(
    home: &Path,
    (trusted, roots): (&[PublicKey], &[PublicKey]),
    (bytes, file): (&[u8], &[u8]),
    now: u64,
) -> Result<(Signer, PublicKey, Claim), String> {
    let read = Signature::parse(file).map_err(|e| format!("signature: {e}"))?;
    let (signer, key) = match trusted.iter().find(|key| key.id() == read.key_id()) {
        Some(key) => (Signer::Trusted, key.clone()),
        None => (Signer::Signed, registry_key(home, &read, roots, now)?),
    };
    let claim = signature::vouch(bytes, &key, file)?;
    Ok((signer, key, claim))
}

/// The registry key that signed `read`, by the kept key list; the kept
/// index's revocations are applied to the installed plugins first. Without a
/// kept index nothing says what is revoked, so no registry key vouches.
fn registry_key(
    home: &Path,
    read: &Signature,
    roots: &[PublicKey],
    now: u64,
) -> Result<PublicKey, String> {
    let folder = home.join("registry");
    let keys = kept::keys(&folder, roots, now)?.ok_or(
        "no key list is kept in registry/ to check its signature against: copy the registry's v1/keys.json and its signatures there",
    )?;
    let index = kept::index(&folder, &keys, now)?;
    revoke::revoke(
        (&home.join("plugins"), &home.join("themes")),
        &keys,
        index.as_ref(),
        now,
    )?;
    let index = index.ok_or(
        "no index is kept in registry/ to check its revocation against: copy the registry's v1/index.json and v1/index.json.minisig there",
    )?;
    package_key(&keys, Some(&index), read)
}

#[cfg(test)]
mod tests;
