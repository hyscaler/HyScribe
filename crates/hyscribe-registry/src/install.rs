// SPDX-License-Identifier: AGPL-3.0-or-later

//! `hyscribe plugin install <name>[@<version>]` and `hyscribe plugin
//! update` (ADR 0024): the key list and index refreshed (revocations
//! applied), a version chosen from the extension's version document, its
//! package downloaded and verified, then installed as a local file is.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use hyscribe_ext::hyx::Hyx;
use hyscribe_ext::installed::{self, Installed, Vouch};
use hyscribe_ext::manifest::{self, Kind, Manifest};
use hyscribe_ext::origin::{self, Signer};
use hyscribe_ext::signature::{self, PublicKey, Signature};
use hyscribe_ext::{Grants, decisions, items};

use crate::index::Index;
use crate::keys::{KeyList, package_key};
use crate::remote::Remote;
use crate::revoke::revoke;
use crate::versions::{Version, Versions, own};

/// The site the commands work on.
pub struct Site<'a> {
    /// The `hyscribe/` folder.
    pub home: &'a Path,
    /// The root keys the key list must be signed by.
    pub roots: &'a [PublicKey],
    /// The clock, in unix seconds.
    pub now: u64,
}

impl Site<'_> {
    fn plugins(&self) -> PathBuf {
        self.home.join("plugins")
    }

    fn themes(&self) -> PathBuf {
        self.home.join("themes")
    }
}

/// What the operator's command allows.
#[derive(Clone, Copy, Debug, Default)]
pub struct Allow {
    /// `--downgrade`: a version older than the installed one.
    pub downgrade: bool,
    /// `--allow-new-grants`: an update whose new mandatory items (ADR 0032)
    /// stop the plugin until they are approved.
    pub new_grants: bool,
    /// `--replace-local`: replacing a plugin installed from a local file.
    pub replace_local: bool,
}

/// Which plugins `hyscribe plugin update` works on.
#[derive(Clone, Copy, Debug)]
pub enum Update<'a> {
    /// `--check`: list the offers, install nothing.
    Check,
    /// These ids.
    Ids(&'a [String]),
    /// `--all`: every plugin installed from the registry.
    All,
}

/// The key list and index, fresh from the registry, with the lines of
/// what their revocations marked.
async fn refresh(remote: &Remote<'_>, site: &Site<'_>) -> Result<(KeyList, Index, String), String> {
    let (keys, index) = remote
        .refresh(&site.home.join("registry"), site.roots, site.now)
        .await?;
    let marked = revoke(
        (&site.plugins(), &site.themes()),
        &keys,
        Some(&index),
        site.now,
    )?;
    let lines = marked.iter().map(|line| format!("Revoked {line}\n"));
    Ok((keys, index, lines.collect()))
}

/// `hyscribe plugin install <name>[@<version>]`.
pub async fn install(
    remote: &Remote<'_>,
    site: &Site<'_>,
    (name, version): (&str, Option<&str>),
    allow: Allow,
) -> Result<String, String> {
    let (keys, index, mut text) = refresh(remote, site).await?;
    let one = One {
        remote,
        site,
        keys: &keys,
        index: &index,
    };
    text.push_str(&one.install(name, version, allow, false).await?);
    Ok(text)
}

/// `hyscribe plugin update --check | <id>... | --all`: what it did, and
/// whether any plugin failed; an error only when nothing could be done.
pub async fn update(
    remote: &Remote<'_>,
    site: &Site<'_>,
    which: Update<'_>,
    allow: Allow,
) -> Result<(String, bool), String> {
    let (keys, index, mut text) = refresh(remote, site).await?;
    let installed = installed::list(&site.plugins());
    let ids: Vec<String> = match which {
        Update::Check => {
            text.push_str(&offers(&installed, &index));
            return Ok((text, false));
        }
        Update::Ids(ids) => ids.to_vec(),
        Update::All => installed
            .iter()
            .filter(|plugin| from_registry(plugin))
            .map(|plugin| plugin.manifest.id.clone())
            .collect(),
    };
    let one = One {
        remote,
        site,
        keys: &keys,
        index: &index,
    };
    let mut failed = false;
    for id in &ids {
        let done = match installed.iter().find(|plugin| plugin.manifest.id == *id) {
            None => Err(format!("{id} is not installed")),
            Some(plugin) if !from_registry(plugin) => Err(format!(
                "{id} was installed from a local file, so the registry offers it no update; `hyscribe plugin install {id} --replace-local` replaces it with the registry's"
            )),
            Some(_) => one.install(id, None, allow, true).await,
        };
        match done {
            Ok(line) => text.push_str(&line),
            Err(why) => {
                failed = true;
                text.push_str(&format!("error: {why}\n"));
            }
        }
    }
    if ids.is_empty() {
        text.push_str("No plugin installed from the registry.\n");
    }
    Ok((text, failed))
}

/// Whether the registry signed the plugin's package: by name, or a local
/// file with its signature.
fn from_registry(plugin: &Installed) -> bool {
    let read = origin::read(&plugin.folder).ok().flatten();
    let signer = read.and_then(|origin| origin.signer);
    signer.is_some_and(|(signer, _)| signer != Signer::Trusted)
}

/// The SDK and version the index offers a plugin from the registry: its
/// `latest` for the newest SDK this binary links, when not the installed one.
pub fn offer<'i>(plugin: &Installed, index: &'i Index) -> Option<&'i (String, String)> {
    let manifest = &plugin.manifest;
    let entry = index
        .extension(&manifest.id)
        .filter(|_| from_registry(plugin))?;
    let mut linked = manifest::SDK.iter().rev();
    linked
        .find_map(|sdk| entry.latest.iter().find(|(listed, _)| listed == sdk))
        .filter(|(_, version)| *version != manifest.version)
}

/// `--check`: each plugin from the registry with another version in the
/// index for the newest SDK this binary links, and each revoked one.
fn offers(installed: &[Installed], index: &Index) -> String {
    let mut text = String::new();
    for plugin in installed.iter().filter(|plugin| from_registry(plugin)) {
        let manifest = &plugin.manifest;
        let revoked = origin::read(&plugin.folder).ok().flatten();
        if let Some((_, reason)) = revoked.and_then(|origin| origin.revoked) {
            let (id, version) = (&manifest.id, &manifest.version);
            text.push_str(&format!("{id} {version} is revoked: {reason}\n"));
        }
        if let Some((sdk, version)) = offer(plugin, index) {
            text.push_str(&format!(
                "{} {} is installed; {version} is available (SDK {sdk}): `hyscribe plugin update {}`\n",
                manifest.id, manifest.version, manifest.id
            ));
        }
    }
    if text.is_empty() {
        let any = installed.iter().any(from_registry);
        text.push_str(if any {
            "Every plugin from the registry is up to date.\n"
        } else {
            "No plugin installed from the registry.\n"
        });
    }
    text
}

/// One install against a refreshed key list and index.
struct One<'a> {
    remote: &'a Remote<'a>,
    site: &'a Site<'a>,
    keys: &'a KeyList,
    index: &'a Index,
}

impl One<'_> {
    /// Installs `name` at `asked`, else its newest compatible version; an
    /// `update` of the installed version only says it is up to date.
    async fn install(
        &self,
        name: &str,
        asked: Option<&str>,
        allow: Allow,
        update: bool,
    ) -> Result<String, String> {
        let versions = self.versions(name).await?;
        let chosen = choose(&versions, self.index, asked)?;
        let plugins = self.site.plugins();
        let installed = installed::list(&plugins);
        let installed = installed
            .into_iter()
            .find(|plugin| plugin.manifest.id == name);
        if let Some(plugin) = &installed {
            if !from_registry(plugin) && !allow.replace_local {
                return Err(format!(
                    "{name} was installed from a local file, not from the registry; --replace-local replaces it with the registry's"
                ));
            }
            let same = plugin.manifest.version == chosen.version;
            if same && from_registry(plugin) && !revoked(plugin) {
                let state = if update {
                    "up to date"
                } else {
                    "already installed"
                };
                return Ok(format!("{name} {} is {state}.\n", chosen.version));
            }
            older(&versions, plugin, chosen, allow)?;
        }
        let fetched = self
            .fetch(name, &versions, chosen, installed.as_ref(), allow)
            .await?;
        let Fetched {
            bytes,
            file,
            key,
            manifest,
            ..
        } = &fetched;
        let vouch = Vouch::Signed(Signer::Registry, key, file);
        let packages = self.site.home.join("packages");
        let new = installed.as_ref().map(|old| new_items(old, manifest));
        let added = installed.as_ref().map(|old| added(&old.manifest, manifest));
        let added = added.unwrap_or_default();
        installed::install((&plugins, &packages), bytes, vouch)?;
        let mut text = format!(
            "Installed {} {} into plugins/{name}/ from the registry, signed by its key {}, standing in for {}.\n",
            manifest.name,
            manifest.version,
            key.id(),
            manifest.replaces.as_deref().unwrap_or_default(),
        );
        match &new {
            None => {
                text.push_str("It asks for:\n");
                text.push_str(&item_lines(manifest, &items::of(manifest)));
                text.push_str("It runs once its permissions are decided and it is activated from the Plugins screen.\n");
            }
            Some(new) if new.is_empty() && added.is_empty() => {
                text.push_str("It asks for nothing new.\n");
            }
            Some(new) if new.is_empty() => text.push_str("It asks for no new permission.\n"),
            Some(new) => {
                text.push_str(&format!(
                    "It asks for {} new permission(s), withheld until decided with `hyscribe plugin grants {name}` or on its Permissions screen:\n",
                    new.len()
                ));
                text.push_str(&item_lines(manifest, new));
            }
        }
        text.push_str(&added);
        Ok(text)
    }

    /// The version document of the plugin `name` in the index.
    async fn versions(&self, name: &str) -> Result<Versions, String> {
        let entry = self
            .index
            .extension(name)
            .filter(|e| e.kind == Kind::Plugin);
        let entry = entry.ok_or_else(|| format!("{name} is not a plugin in the registry"))?;
        self.remote.versions(entry).await
    }

    /// `chosen`'s package, downloaded and verified against the key list, its
    /// version document and, unless allowed otherwise, the approved grants.
    async fn fetch(
        &self,
        name: &str,
        versions: &Versions,
        chosen: &Version,
        installed: Option<&Installed>,
        allow: Allow,
    ) -> Result<Fetched, String> {
        let packages = self.site.home.join("packages");
        let (bytes, file) = self.remote.package(name, chosen, &packages).await?;
        let read = Signature::parse(&file).map_err(|e| format!("its signature: {e}"))?;
        let key = package_key(self.keys, Some(self.index), &read)?;
        signature::vouch(&bytes, &key, &file)?;
        let Hyx { manifest, files } = Hyx::read(&bytes)?;
        let described = (
            &manifest.id,
            &manifest.version,
            &manifest.sdk,
            &manifest.replaces,
        );
        let listed = (&versions.id, &chosen.version, &chosen.sdk, &chosen.replaces);
        if described != listed || manifest.replaces_versions != chosen.replaces_versions {
            return Err(format!(
                "{name} {}'s manifest is not what its version document says",
                chosen.version
            ));
        }
        let stops = installed.map_or_else(Vec::new, |installed| stops(installed, &manifest));
        if !stops.is_empty() && !allow.new_grants {
            return Err(format!(
                "{name} {} requires {}, not approved, so it would stop; --allow-new-grants installs it, and it runs again once they are approved",
                chosen.version,
                stops.join(", ")
            ));
        }
        Ok(Fetched {
            bytes,
            file,
            key,
            manifest,
            files,
        })
    }
}

/// What would stop the running plugin `installed` once `new` replaced it: the
/// mandatory items of `new` its decisions do not keep approved (ADR 0032).
/// Nothing stops one that does not run.
pub(crate) fn stops(installed: &Installed, new: &Manifest) -> Vec<String> {
    if !installed.approved {
        return Vec::new();
    }
    let kept = decisions::kept_through(installed, new);
    items::mandatory(new).difference(&kept).cloned().collect()
}

/// A package downloaded from the registry and verified, not yet installed.
pub(crate) struct Fetched {
    pub(crate) bytes: Vec<u8>,
    /// Its signature file.
    pub(crate) file: Vec<u8>,
    /// The registry key that signed it.
    pub(crate) key: PublicKey,
    pub(crate) manifest: Manifest,
    pub(crate) files: Vec<(String, Vec<u8>)>,
}

/// `hyscribe plugin install <name>`'s checks, short of installing: what
/// hs-admin shows before it installs.
pub(crate) async fn fetched(
    remote: &Remote<'_>,
    site: &Site<'_>,
    name: &str,
) -> Result<Fetched, String> {
    let (keys, index, _) = refresh(remote, site).await?;
    let one = One {
        remote,
        site,
        keys: &keys,
        index: &index,
    };
    let versions = one.versions(name).await?;
    let chosen = choose(&versions, &index, None)?;
    one.fetch(name, &versions, chosen, None, Allow::default())
        .await
}

/// Whether the plugin's `origin.txt` marks it revoked.
fn revoked(plugin: &Installed) -> bool {
    let read = origin::read(&plugin.folder).ok().flatten();
    read.is_some_and(|origin| origin.revoked.is_some())
}

/// Refuses `chosen` when it comes before the installed version in the
/// version document (or the installed one is not listed), unless allowed.
fn older(
    versions: &Versions,
    plugin: &Installed,
    chosen: &Version,
    allow: Allow,
) -> Result<(), String> {
    let at = |version: &str| versions.versions.iter().position(|v| v.version == version);
    let installed = &plugin.manifest.version;
    let behind = at(installed).is_none_or(|installed| at(&chosen.version) < Some(installed));
    if behind && !allow.downgrade && from_registry(plugin) {
        return Err(format!(
            "{} {} is installed and {} is not newer; --downgrade installs it",
            versions.id, installed, chosen.version
        ));
    }
    Ok(())
}

/// The version `asked`, else the newest one that is not revoked (by the
/// version document or the index), links an SDK this binary has and needs
/// no newer HyScribe; if none fits, why not.
fn choose<'v>(
    versions: &'v Versions,
    index: &Index,
    asked: Option<&str>,
) -> Result<&'v Version, String> {
    let id = &versions.id;
    let binary = own(env!("CARGO_PKG_VERSION"));
    let why = |v: &Version| {
        let revoked = v.revoked.as_deref();
        let revoked = revoked.or_else(|| index.revoked(id, &v.version, &v.sha256));
        let [major, minor, patch] = v.requires_hyscribe;
        if let Some(reason) = revoked {
            Some(format!("{id} {} is revoked: {reason}", v.version))
        } else if !manifest::SDK.contains(&v.sdk.as_str()) {
            Some(format!(
                "{id} {} needs SDK {}, which this HyScribe does not link",
                v.version, v.sdk
            ))
        } else if v.requires_hyscribe > binary {
            Some(format!(
                "{id} {} needs HyScribe {major}.{minor}.{patch} or newer",
                v.version
            ))
        } else {
            None
        }
    };
    let found = match asked {
        Some(asked) => versions.versions.iter().find(|v| v.version == asked),
        None => versions.versions.iter().rev().find(|v| why(v).is_none()),
    };
    match (found, asked) {
        (Some(found), _) => why(found).map_or(Ok(found), Err),
        (None, Some(asked)) => Err(format!("the registry has no version {asked} of {id}")),
        (None, None) => Err(versions
            .versions
            .last()
            .and_then(why)
            .unwrap_or_else(|| format!("the registry has no version of {id}"))),
    }
}

/// The items of `new` that `old`'s decisions do not settle: those it did not
/// ask for, and those the update renews (ADR 0032).
fn new_items(old: &Installed, new: &Manifest) -> BTreeSet<String> {
    let settled = &items::of(&old.manifest) - &decisions::renewed(Some(&old.manifest), new);
    &items::of(new) - &settled
}

/// The hooks and shortcodes `new` has and `old` had not, a line each kind:
/// the one item `hooks` holds them all, so no new item says they grew.
fn added(old: &Manifest, new: &Manifest) -> String {
    let (old, new) = (&old.grants, &new.grants);
    let hooks = |grants: &Grants| -> BTreeSet<String> {
        grants.actions.union(&grants.filters).cloned().collect()
    };
    let more = [
        ("hooks", &hooks(new) - &hooks(old)),
        ("shortcodes", &new.shortcodes - &old.shortcodes),
    ];
    let mut text = String::new();
    for (kind, names) in more {
        if !names.is_empty() {
            let names: Vec<String> = names.into_iter().collect();
            text.push_str(&format!("It adds the {kind} {}.\n", names.join(", ")));
        }
    }
    text
}

/// The items `listed` of `manifest`, a line each: its name, its heading and
/// words, and whether the plugin requires it.
pub fn item_lines(manifest: &Manifest, listed: &BTreeSet<String>) -> String {
    let mandatory = items::mandatory(manifest);
    let mut text = String::new();
    for item in listed {
        let (heading, words) = items::described(manifest, item).unwrap_or_default();
        let required = if mandatory.contains(item) {
            " (required)"
        } else {
            ""
        };
        text.push_str(&format!("  {item}: {heading}, {words}{required}\n"));
    }
    text
}

/// What `manifest` asks for, as lines: each grant with its names, then
/// its limits.
pub fn asks(manifest: &Manifest) -> Vec<String> {
    let mut lines: Vec<String> = listed(manifest)
        .into_iter()
        .map(|(label, names)| format!("{label}: {}", names.join(", ")))
        .collect();
    let limits = manifest.limits;
    lines.push(format!(
        "limits of {} ms a call, {} ms a request and {} MiB",
        limits.call().as_millis(),
        limits.request().as_millis(),
        limits.memory() >> 20
    ));
    lines
}

/// The grants a manifest lists, with its sensitive hooks.
fn listed(manifest: &Manifest) -> Vec<(&'static str, Vec<String>)> {
    let mut listed = manifest.grants.listed();
    let sensitive: Vec<String> = manifest.grants.sensitive.iter().cloned().collect();
    listed.extend((!sensitive.is_empty()).then_some(("Sensitive hooks", sensitive)));
    listed
}

#[cfg(test)]
mod tests;
