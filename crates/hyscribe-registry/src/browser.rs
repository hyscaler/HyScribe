// SPDX-License-Identifier: AGPL-3.0-or-later

//! Browser installs (ADR 0024's 2026-12-09 amendment) and replacements by an
//! uploaded package (2026-12-25): a verified package waits as
//! `packages/.staged-<user>.hyx` until a second request puts it in place.

use std::fs;
use std::path::{Path, PathBuf};

use hyscribe_ext::hyx::{Hyx, MAX_TOTAL};
use hyscribe_ext::installed::{self, Installed, Vouch, read_at_most};
use hyscribe_ext::manifest::{self, Kind, Manifest};
use hyscribe_ext::origin::{self, Signer};
use hyscribe_ext::signature::{self, MAX_BYTES, PublicKey, Signature};

use crate::index::Index;
use crate::install::{Fetched, Site, asks, fetched, stops};
use crate::remote::Remote;
use crate::{kept, local, versions};

/// How long a staged package waits for its confirmation, in seconds.
pub const STAGED_FOR: u64 = 3600;

/// How long after its last fetch the kept key list still vouches for an
/// upload a registry key signed, when it cannot be fetched again: a day.
pub const FETCHED_WITHIN: u64 = 86_400;

/// Where a staged package came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// Uploaded with its signature.
    Upload,
    /// Downloaded from the registry by name.
    Registry,
}

impl Source {
    fn word(self) -> &'static str {
        match self {
            Source::Upload => "upload",
            Source::Registry => "registry",
        }
    }
}

/// A verified package kept aside until its user confirms the install.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Staged {
    /// Its manifest.
    pub manifest: Manifest,
    /// Where it came from.
    pub from: Source,
    /// Who signed it.
    pub signer: Signer,
    /// The id of the key that signed it.
    pub key: String,
    /// Its SHA-256, which the confirmation names.
    pub sha256: String,
    /// What it asks for, as lines.
    pub asks: Vec<String>,
    /// The installed extension it would replace, if any.
    pub over: Option<Installed>,
    /// Its `public/style.css`, a theme's headers.
    pub style: Vec<u8>,
}

/// What the site asks of a package that replaces an installed extension,
/// beyond [`replaceable`].
pub type Check<'a> = &'a dyn Fn(&Installed, &Hyx) -> Result<(), String>;

/// The plugins of the kept `index` with a version for an SDK this binary
/// links, in its order: id, the newest such SDK, and its version.
pub fn listed(index: &Index) -> Vec<(&str, &str, &str)> {
    let plugins = index
        .extensions
        .iter()
        .filter(|entry| entry.kind == Kind::Plugin);
    let offered = plugins.filter_map(|entry| {
        let mut linked = manifest::SDK.iter().rev();
        let (sdk, version) =
            linked.find_map(|sdk| entry.latest.iter().find(|(listed, _)| listed == sdk))?;
        Some((entry.id.as_str(), sdk.as_str(), version.as_str()))
    });
    offered.collect()
}

/// Verifies an upload of `kind` as `hyscribe plugin install <file>` does,
/// against a current key list, and stages it in place of what `user` staged
/// before, which a refusal also removes. A plugin may be new; a theme only
/// replaces, as [`replaceable`] and `check` allow.
pub async fn stage_upload(
    remote: Option<&Remote<'_>>,
    site: &Site<'_>,
    trusted: &[PublicKey],
    user: u64,
    (bytes, file): (&[u8], &[u8]),
    (kind, check): (Kind, Check<'_>),
) -> Result<Staged, String> {
    discard(site.home, user);
    current(remote, site, trusted, file).await?;
    let (signer, key, claim) =
        local::vouched(site.home, (trusted, site.roots), (bytes, file), site.now)?;
    let hyx = Hyx::read(bytes)?;
    let manifest = &hyx.manifest;
    if manifest.kind != kind {
        let wrong = match kind {
            Kind::Plugin => installed::THEME_PACKAGE,
            Kind::Theme => installed::PLUGIN_PACKAGE,
        };
        return Err(wrong.into());
    }
    if (&claim.id, &claim.version, &claim.sdk) != (&manifest.id, &manifest.version, &manifest.sdk) {
        return Err(format!(
            "its signature is for {} {} of SDK {}",
            claim.id, claim.version, claim.sdk
        ));
    }
    let over = installed::read(&folder(site.home, kind), &manifest.id, kind);
    match (&over, kind) {
        (Some(old), _) => {
            replaceable(old, manifest, (signer, &key.id()))?;
            check(old, &hyx)?;
        }
        (None, Kind::Plugin) => absent(site.home, &manifest.id)?,
        (None, Kind::Theme) => {
            return Err(format!(
                "{} is not installed: an upload here only updates a theme, and a new one is installed on the server with `hyscribe theme install <file>`",
                manifest.id
            ));
        }
    }
    let staged = stage(
        site,
        user,
        Source::Upload,
        (bytes, file),
        (signer, &key),
        hyx,
    )?;
    Ok(Staged { over, ..staged })
}

/// Fetches and verifies `name` as `hyscribe plugin install <name>` does, and
/// stages it in place of what `user` staged before.
pub async fn stage_registry(
    remote: &Remote<'_>,
    site: &Site<'_>,
    user: u64,
    name: &str,
) -> Result<Staged, String> {
    discard(site.home, user);
    absent(site.home, name)?;
    let got = fetched(remote, site, name).await?;
    let Fetched {
        bytes,
        file,
        key,
        manifest,
        files,
    } = got;
    let signed = (Signer::Registry, &key);
    stage(
        site,
        user,
        Source::Registry,
        (&bytes, &file),
        signed,
        Hyx { manifest, files },
    )
}

/// Installs `user`'s staged package if its SHA-256 is `sha256`, verified
/// again against a current key list; the staged files are removed
/// whatever the outcome.
pub async fn install_staged(
    remote: Option<&Remote<'_>>,
    site: &Site<'_>,
    trusted: &[PublicKey],
    user: u64,
    sha256: &str,
) -> Result<Manifest, String> {
    let packages = site.home.join("packages");
    let path = staged(&packages, user);
    let verified = verified(remote, site, trusted, &path, sha256).await;
    remove(&packages, user);
    let verified = verified?;
    absent(site.home, &Hyx::read(&verified.bytes)?.manifest.id)?;
    let plugins = site.home.join("plugins");
    installed::install_new((&plugins, &packages), &verified.bytes, verified.vouch())
}

/// Puts `user`'s staged upload in place of the installed extension, verified
/// and judged again under the folder's lock; the staged files always go.
pub async fn replace_staged(
    remote: Option<&Remote<'_>>,
    site: &Site<'_>,
    trusted: &[PublicKey],
    (user, sha256): (u64, &str),
    (kind, check): (Kind, Check<'_>),
) -> Result<Manifest, String> {
    let packages = site.home.join("packages");
    let path = staged(&packages, user);
    let verified = verified(remote, site, trusted, &path, sha256).await;
    remove(&packages, user);
    let verified = verified?;
    if verified.from != Source::Upload {
        return Err("only an uploaded package replaces what is installed".into());
    }
    let key = verified.key.id();
    let allowed = |old: &Installed, new: &Hyx| {
        replaceable(old, &new.manifest, (verified.signer, &key))?;
        check(old, new)
    };
    installed::install_over(
        (&folder(site.home, kind), &packages),
        &verified.bytes,
        verified.vouch(),
        kind,
        &allowed,
    )
}

/// `plugins/` or `themes/` of `home`.
fn folder(home: &Path, kind: Kind) -> PathBuf {
    home.join(match kind {
        Kind::Plugin => "plugins",
        Kind::Theme => "themes",
    })
}

/// Why the package of `new`, signed by `signer`'s `key`, may not replace
/// `old` from the browser (ADR 0024's 2026-12-25 amendment).
fn replaceable(
    old: &Installed,
    new: &Manifest,
    (signer, key): (Signer, &str),
) -> Result<(), String> {
    let (id, version) = (&new.id, &old.manifest.version);
    let same = match origin::read(&old.folder)?.and_then(|origin| origin.signer) {
        Some((Signer::Trusted, by)) => signer == Signer::Trusted && by == key,
        Some((Signer::Registry | Signer::Signed, _)) => signer != Signer::Trusted,
        None => false,
    };
    if !same {
        return Err(format!(
            "the {id} installed was not signed by who signed this package, so it is replaced only on the server"
        ));
    }
    if !versions::newer(&new.version, version) {
        return Err(format!(
            "{id} {version} is installed and {} is not newer; an older version is installed only on the server",
            new.version
        ));
    }
    if new.replaces != old.manifest.replaces {
        return Err(format!(
            "{id} {} stands in for another plugin file, so it is installed only on the server",
            new.version
        ));
    }
    let stops = match new.kind {
        Kind::Plugin => stops(old, new),
        // A theme is approved whole, so any difference stops it.
        Kind::Theme => {
            let settled = &old.manifest;
            let same = (&new.grants, &new.limits, &new.requires)
                == (&settled.grants, &settled.limits, &settled.requires);
            let differs = old.approved && !same;
            Vec::from_iter(differs.then(|| "permissions other than those approved".into()))
        }
    };
    if !stops.is_empty() {
        return Err(format!(
            "{id} {} would stop, as it requires {}; it is installed only on the server",
            new.version,
            stops.join(", ")
        ));
    }
    Ok(())
}

/// A staged package read back and verified again.
struct Verified {
    from: Source,
    bytes: Vec<u8>,
    /// Its signature file.
    file: Vec<u8>,
    signer: Signer,
    key: PublicKey,
}

impl Verified {
    fn vouch(&self) -> Vouch<'_> {
        Vouch::Signed(self.signer, &self.key, &self.file)
    }
}

/// The package staged at `path`, in time, whose SHA-256 is `sha256`, verified
/// again against a current key list.
async fn verified(
    remote: Option<&Remote<'_>>,
    site: &Site<'_>,
    trusted: &[PublicKey],
    path: &Path,
    sha256: &str,
) -> Result<Verified, String> {
    let read = |suffix: &str, max: u64| {
        let bytes = read_at_most(&with(path, suffix), max).ok();
        bytes.filter(|bytes| bytes.len() as u64 <= max)
    };
    let gone = || "no package waits to be installed: upload it or choose it again".to_string();
    let from = read(".from", 64)
        .and_then(|line| from_line(&line))
        .ok_or_else(gone)?;
    if site.now.saturating_sub(from.1) > STAGED_FOR || from.1 > site.now {
        return Err(gone());
    }
    let bytes = read("", MAX_TOTAL).ok_or_else(gone)?;
    if signature::sha256(&bytes) != sha256 {
        return Err(
            "the package waiting is not the one shown: upload it or choose it again".into(),
        );
    }
    let file = read(".minisig", MAX_BYTES).ok_or_else(gone)?;
    current(remote, site, trusted, &file).await?;
    let (signer, key, _) =
        local::vouched(site.home, (trusted, site.roots), (&bytes, &file), site.now)?;
    let signer = match (from.0, signer) {
        (Source::Upload, signer) => signer,
        (Source::Registry, Signer::Signed) => Signer::Registry,
        (Source::Registry, _) => return Err("the registry did not sign it".into()),
    };
    Ok(Verified {
        from: from.0,
        bytes,
        file,
        signer,
        key,
    })
}

/// Before a registry key's signature `file` vouches for an upload, the key
/// list and index its check reads (and their revocations) are fetched again
/// when the site reaches the registry; if they cannot be, the kept ones serve
/// only when fetched within [`FETCHED_WITHIN`], never when copied in by hand.
/// A trusted key's signature, or one that does not read, needs neither.
async fn current(
    remote: Option<&Remote<'_>>,
    site: &Site<'_>,
    trusted: &[PublicKey],
    file: &[u8],
) -> Result<(), String> {
    let Ok(read) = Signature::parse(file) else {
        return Ok(());
    };
    if trusted.iter().any(|key| key.id() == read.key_id()) {
        return Ok(());
    }
    let folder = site.home.join("registry");
    let fetched = match remote {
        Some(remote) => remote
            .refresh(&folder, site.roots, site.now)
            .await
            .map(drop),
        None => Err("the site does not fetch from the registry".into()),
    };
    let recent = |at: u64| at <= site.now && site.now - at <= FETCHED_WITHIN;
    match fetched {
        Err(_) if kept::checked(&folder).is_some_and(recent) => Ok(()),
        Err(why) => Err(format!(
            "the registry's key list, which its signature is checked against, was not fetched in the last 24 hours and cannot be fetched now: {why}"
        )),
        ok => ok,
    }
}

/// Removes what `user` staged, if anything.
pub fn discard(home: &Path, user: u64) {
    remove(&home.join("packages"), user);
}

fn remove(packages: &Path, user: u64) {
    let path = staged(packages, user);
    for suffix in ["", ".minisig", ".from"] {
        let _ = fs::remove_file(with(&path, suffix));
    }
}

/// Keeps `bytes` and its signature `file` aside for `user`, replacing what
/// they staged before; others' staged packages past [`STAGED_FOR`] go.
fn stage(
    site: &Site<'_>,
    user: u64,
    from: Source,
    (bytes, file): (&[u8], &[u8]),
    (signer, key): (Signer, &PublicKey),
    hyx: Hyx,
) -> Result<Staged, String> {
    let packages = site.home.join("packages");
    expire(&packages, site.now);
    let path = staged(&packages, user);
    let line = format!("{} {}\n", from.word(), site.now);
    let written = installed::private_dir(&packages)
        .and_then(|()| installed::replace(&path, bytes))
        .and_then(|()| installed::replace(&with(&path, ".minisig"), file))
        .and_then(|()| installed::replace(&with(&path, ".from"), line.as_bytes()));
    if let Err(e) = written {
        remove(&packages, user);
        return Err(format!("cannot write {}: {e}", packages.display()));
    }
    Ok(Staged {
        asks: asks(&hyx.manifest),
        style: hyx.file("public/style.css").unwrap_or_default().to_vec(),
        over: None,
        manifest: hyx.manifest,
        from,
        signer,
        key: key.id(),
        sha256: signature::sha256(bytes),
    })
}

/// Refuses an id a plugin's folder already has, for an install, which never
/// replaces.
fn absent(home: &Path, id: &str) -> Result<(), String> {
    if !manifest::slug(id) {
        return Err(format!("{id} is not a plugin's name"));
    }
    if home.join("plugins").join(id).exists() {
        return Err(format!(
            "{id} is already installed; it is updated or deleted on the server, with `hyscribe plugin update {id}` or `hyscribe plugin delete {id}`"
        ));
    }
    Ok(())
}

/// `packages/.staged-<user>.hyx`.
fn staged(packages: &Path, user: u64) -> PathBuf {
    packages.join(format!(".staged-{user}.hyx"))
}

fn with(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// The source and time of a `.from` file: `upload <unix>` or `registry <unix>`.
fn from_line(line: &[u8]) -> Option<(Source, u64)> {
    let line = std::str::from_utf8(line).ok()?.strip_suffix('\n')?;
    let (word, time) = line.split_once(' ')?;
    let from = match word {
        "upload" => Source::Upload,
        "registry" => Source::Registry,
        _ => return None,
    };
    let digits = !time.is_empty() && time.bytes().all(|b| b.is_ascii_digit());
    Some((from, time.parse().ok().filter(|_| digits)?))
}

/// Removes every staged package older than [`STAGED_FOR`], or whose time
/// does not read.
fn expire(packages: &Path, now: u64) {
    let entries = fs::read_dir(packages).into_iter().flatten().flatten();
    for entry in entries {
        let name = entry.file_name();
        let Some(user) = name
            .to_str()
            .and_then(|name| name.strip_prefix(".staged-")?.strip_suffix(".hyx.from"))
            .and_then(|user| user.parse::<u64>().ok())
        else {
            continue;
        };
        let line = read_at_most(&entry.path(), 64).unwrap_or_default();
        let fresh = from_line(&line).is_some_and(|(_, at)| at <= now && now - at <= STAGED_FOR);
        if !fresh {
            remove(packages, user);
        }
    }
}

#[cfg(test)]
mod tests;
