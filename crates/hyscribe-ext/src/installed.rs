// SPDX-License-Identifier: AGPL-3.0-or-later

//! Installed plugins, each in `hyscribe/plugins/<id>/` (DEPLOYMENT.md):
//! what `hyscribe plugin install` unpacks there, and what the Plugins
//! screen lists, activates and deactivates.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Read, Write};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::grants;
use crate::hyx::{COMPONENT, Hyx};
use crate::manifest::{self, Kind, Manifest};
use crate::origin::{self, Origin, Signer};
use crate::signature::{self, PublicKey};
use crate::{Host, Package, decisions, faults, upgrades};

/// The manifest as the administrator approved it whole, beside the installed
/// one: a theme's at its first activation, a plugin's by an earlier version.
/// Read as decisions (ADR 0032) until some are written; a package cannot
/// hold a file of this name.
pub const APPROVED: &str = "approved.ext.toml";

/// The file of `plugins/` an install holds locked while it checks the other
/// plugins and swaps its own in; no slug, so never a plugin.
pub const LOCK: &str = ".install.lock";

/// The file of `plugins/` that [`lock_activation`] locks.
const ACTIVATION_LOCK: &str = ".activation.lock";

/// Why a theme's package is refused by `hyscribe plugin install`.
pub const THEME_PACKAGE: &str = "a theme package: install it with hyscribe theme install";

/// Why a plugin's package is refused by `hyscribe theme install`.
pub const PLUGIN_PACKAGE: &str = "a plugin package: install it with hyscribe plugin install";

/// The folder of `packages/` a theme's kept packages sit in, so that a
/// plugin and a theme of the same id each keep their own.
pub const THEME_PACKAGES: &str = "themes";

/// The records a swap carries from the old folder to the new one, in the
/// order they move: the approval and the decisions first and the fault record
/// last, so a swap cut short leaves no plugin its faults disabled running.
const RECORDS: [&str; 5] = [
    APPROVED,
    decisions::FILE,
    UPGRADED,
    faults::VISITORS,
    faults::FILE,
];

/// The version whose `upgrade` export ran last (SDK 0.7, ADR 0025), beside
/// the manifest; a package cannot hold a file of this name.
pub const UPGRADED: &str = "upgraded.txt";

/// An installed plugin or theme.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    /// Its manifest.
    pub manifest: Manifest,
    /// The SHA-256 of the manifest file `manifest` was read from, which a
    /// decision is made for.
    pub sha256: String,
    /// Its folder, `hyscribe/plugins/<id>/` or `hyscribe/themes/<id>/`.
    pub folder: PathBuf,
    /// Whether it may run: it has decisions that leave none of its mandatory
    /// items withheld (ADR 0032).
    pub approved: bool,
    /// Whether its fault record disables it, or does not read (ADR 0022).
    pub disabled: bool,
    /// The faults in the requests of those who may not manage plugins.
    pub visitors: Option<faults::Visitors>,
    /// Its last failed `upgrade`, while its version has not run it.
    pub failed_upgrade: Option<upgrades::Failed>,
}

/// The plugins installed in `plugins`, by folder name; a folder whose
/// manifest does not read, or names another id, is not one.
pub fn list(plugins: &Path) -> Vec<Installed> {
    listed(plugins, Kind::Plugin)
}

/// The tables each installed plugin with a `[database]` grant may use, by
/// id: `None` while it does not run (its grants are not settled), the
/// approved tables otherwise.
pub fn granted_tables(plugins: &Path) -> BTreeMap<String, Option<crate::Tables>> {
    let asking = list(plugins)
        .into_iter()
        .filter(|found| !found.manifest.grants.database.is_empty());
    asking
        .map(|found| {
            let granted = decisions::effective(&found).ok().flatten();
            (
                found.manifest.id,
                granted.map(|(grants, _)| grants.database),
            )
        })
        .collect()
}

/// The ids whose database account an update or a decision leaves stale
/// (ADR 0025): those that do not run, or whose tables differ from `before`.
pub fn stale_accounts(
    before: &BTreeMap<String, Option<crate::Tables>>,
    after: BTreeMap<String, Option<crate::Tables>>,
) -> Vec<String> {
    let changed = after
        .into_iter()
        .filter(|(id, tables)| tables.is_none() || before.get(id) != Some(tables));
    changed.map(|(id, _)| id).collect()
}

/// The themes installed in `themes`, by folder name.
pub fn themes(themes: &Path) -> Vec<Installed> {
    listed(themes, Kind::Theme)
}

fn listed(folder: &Path, kind: Kind) -> Vec<Installed> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    names.sort();
    names
        .iter()
        .filter_map(|name| read(folder, name, kind))
        .collect()
}

/// The installed plugin whose `replaces` is `file`, in whatever folder;
/// none when two claim it, which an install never lets happen.
pub fn find(plugins: &Path, file: &str) -> Option<Installed> {
    let mut claiming = list(plugins)
        .into_iter()
        .filter(|installed| installed.manifest.replaces.as_deref() == Some(file));
    let found = claiming.next();
    found.filter(|_| claiming.next().is_none())
}

/// Each plugin file one installed plugin alone claims, with its id.
pub(crate) fn claims(plugins: &Path) -> BTreeMap<String, String> {
    let mut claims = BTreeMap::new();
    let mut twice = Vec::new();
    for installed in list(plugins) {
        let file = installed.manifest.replaces.unwrap_or_default();
        if claims.insert(file.clone(), installed.manifest.id).is_some() {
            twice.push(file);
        }
    }
    for file in twice {
        claims.remove(&file);
    }
    claims
}

/// Why `manifest` cannot be installed beside `other`, another plugin: a
/// folder of `/wp-content/plugins/` is one plugin's, as its id or as the
/// folder of its `replaces`, so no two stand in for one plugin file or
/// share a folder's URLs.
fn claimed(manifest: &Manifest, other: &Manifest) -> Option<String> {
    let folder = |manifest: &Manifest| {
        let replaces = manifest.replaces.as_deref().unwrap_or_default();
        manifest::replaced_folder(replaces)
            .unwrap_or_default()
            .to_string()
    };
    let (mine, theirs) = (folder(manifest), folder(other));
    let (id, file) = (&other.id, other.replaces.as_deref().unwrap_or_default());
    if mine == theirs {
        Some(format!(
            "{id} already stands in for {file}, a plugin file of the folder {mine}/; delete it first"
        ))
    } else if mine == *id {
        Some(format!(
            "its replaces is in {mine}/, the folder of the installed plugin {id}; delete it first"
        ))
    } else if theirs == manifest.id {
        Some(format!(
            "its id is the folder of {file}, which the installed plugin {id} stands in for; delete it first"
        ))
    } else {
        None
    }
}

/// The theme `stylesheet` installed in `themes/<stylesheet>/`; a child
/// (its `template` another theme) runs only with its parent installed
/// beside it, whose files are served at the parent's URL (ADR 0023).
pub fn theme(themes: &Path, stylesheet: &str, template: &str) -> Option<Installed> {
    let parent = template == stylesheet || read(themes, template, Kind::Theme).is_some();
    read(themes, stylesheet, Kind::Theme).filter(|_| parent)
}

/// The extension of `kind` in `folder/<id>/`, if one is installed there.
pub fn read(folder: &Path, id: &str, kind: Kind) -> Option<Installed> {
    if !manifest::slug(id) {
        return None;
    }
    let folder = folder.join(id);
    let bytes = read_at_most(&folder.join(manifest::FILE), manifest::MAX_BYTES).ok()?;
    let manifest = Manifest::parse(&bytes).ok()?;
    if manifest.id != id || manifest.kind != kind {
        return None;
    }
    let disabled = faults::read(&folder).is_none_or(|record| record.disabled().is_some());
    let mut installed = Installed {
        visitors: faults::visitors(&folder),
        failed_upgrade: upgrades::read(&folder).filter(|f| f.version == manifest.version),
        manifest,
        sha256: signature::sha256(&bytes),
        folder,
        approved: false,
        disabled,
    };
    installed.approved = matches!(decisions::effective(&installed), Ok(Some(_)));
    Some(installed)
}

pub(crate) fn manifest_in(folder: &Path, name: &str) -> Option<Manifest> {
    let bytes = read_at_most(&folder.join(name), manifest::MAX_BYTES).ok()?;
    Manifest::parse(&bytes).ok()
}

/// The file at `path`, reading one byte past `max` at most, so a caller
/// can tell a file that is larger.
pub fn read_at_most(path: &Path, max: u64) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let read = fs::File::open(path).and_then(|f| f.take(max + 1).read_to_end(&mut bytes));
    read.map(|_| bytes)
}

/// Approves what a theme asks for, as its first activation does, in a copy
/// of its manifest written whole and renamed into place. A plugin's
/// permissions, and a theme's once it has any decided, are decided item by
/// item instead ([`decisions::decide_pages`]). Held under the install lock;
/// false, with nothing approved, when the manifest is no longer `installed`'s.
pub fn approve(installed: &Installed) -> std::io::Result<bool> {
    let folder = &installed.folder;
    let _lock = lock(folder.parent().unwrap_or(folder))?;
    let bytes = read_at_most(&folder.join(manifest::FILE), manifest::MAX_BYTES)?;
    let same = signature::sha256(&bytes) == installed.sha256;
    if same {
        replace(&folder.join(APPROVED), &bytes)?;
    }
    Ok(same)
}

/// The version `upgraded.txt` names, none when there is none; read strictly,
/// as `faults.txt` is: anything but a version and a line break is refused.
pub fn upgraded(folder: &Path) -> Result<Option<String>, String> {
    let path = folder.join(UPGRADED);
    let bytes = match read_at_most(&path, 66) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        read => read.map_err(|e| format!("{}: {e}", path.display()))?,
    };
    let text = std::str::from_utf8(&bytes).ok();
    let version = text.and_then(|text| text.strip_suffix('\n'));
    match version.filter(|version| manifest::version(version)) {
        Some(version) => Ok(Some(version.into())),
        None => Err(format!("{} does not read", path.display())),
    }
}

/// Notes that `upgrade` ran for `version`: written whole and renamed, and
/// the record of the attempts that failed taken away.
pub fn mark_upgraded(folder: &Path, version: &str) -> std::io::Result<()> {
    let marked = replace(&folder.join(UPGRADED), format!("{version}\n").as_bytes());
    marked.and_then(|()| upgrades::clear(folder))
}

/// Whether the registry revoked the installed extension, or its `origin.txt`
/// does not read: what [`Host::load`] refuses, so a caller deciding whether
/// one is served answers as the loader does.
pub fn revoked(installed: &Installed) -> bool {
    revocation(installed).is_some()
}

/// Why the installed extension is [`revoked`], if it is.
fn revocation(installed: &Installed) -> Option<String> {
    match origin::read(&installed.folder) {
        Ok(origin) => origin?.revoked.map(|(_, reason)| reason),
        Err(unread) => Some(unread),
    }
}

/// Why the theme `stylesheet` is not served for its parent `template`: the
/// registry revoked the parent, whose files a child's pages are made of.
pub fn parent_revoked(themes: &Path, stylesheet: &str, template: &str) -> Option<String> {
    let parent = (template != stylesheet).then(|| read(themes, template, Kind::Theme));
    revocation(&parent??)
}

/// A file or folder that was not there counts as removed or moved.
pub(crate) fn gone(done: std::io::Result<()>) -> std::io::Result<()> {
    match done {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        done => done,
    }
}

/// Writes `bytes` to `<path>.new`, made new with mode 0600 (whatever an
/// interrupted write left there, a link in particular, is removed first,
/// never written through), flushed, then renamed over `path`.
pub fn replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut new = path.as_os_str().to_owned();
    new.push(".new");
    // If it cannot go, making it new fails.
    let _ = fs::remove_file(&new);
    let written = write_with(OpenOptions::new().create_new(true), Path::new(&new), bytes);
    written
        .and_then(|file| file.sync_all())
        .and_then(|()| fs::rename(&new, path))
}

/// Opens `path` for writing with `options`, mode 0600 whatever the umask
/// (on Windows the folder's permissions), and writes `bytes`.
fn write_with(options: &mut OpenOptions, path: &Path, bytes: &[u8]) -> std::io::Result<fs::File> {
    #[cfg(unix)]
    options.mode(0o600);
    let opened = options.write(true).open(path);
    opened.and_then(|mut file| file.write_all(bytes).map(|()| file))
}

/// Makes `folder` and any missing parent, mode 0700 whatever the umask,
/// and sets `folder` itself to 0700 should it be there already; on Windows
/// the folders take their parent's permissions.
pub fn private_dir(folder: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    builder.mode(0o700);
    #[cfg(unix)]
    let narrow = |()| fs::set_permissions(folder, fs::Permissions::from_mode(0o700));
    #[cfg(not(unix))]
    let narrow = |()| Ok(());
    builder.create(folder).and_then(narrow)
}

/// What vouches for a package to install (ADR 0024).
#[derive(Clone, Copy, Debug)]
pub enum Vouch<'a> {
    /// Its signature file, by a key whose standing the signer names.
    Signed(Signer, &'a PublicKey, &'a [u8]),
    /// The operator's `--unsigned`.
    Unsigned,
}

/// `hyscribe plugin install`: checks the signature and manifest, loads the component once, then
/// keeps the package in `packages/` and swaps it into `plugins/<id>/` with `origin.txt`.
pub fn install(
    (plugins, packages): (&Path, &Path),
    bytes: &[u8],
    vouch: Vouch<'_>,
) -> Result<Manifest, String> {
    install_at(
        (plugins, packages),
        bytes,
        vouch,
        Kind::Plugin,
        THEME_PACKAGE,
        &|hyx, plugins| overlaps(&hyx.manifest, plugins),
        false,
    )
}

/// [`install`] for a plugin that must be new: an id whose folder is there
/// once the install holds the folder's lock is refused, so two installs of
/// one id never replace each other.
pub fn install_new(
    (plugins, packages): (&Path, &Path),
    bytes: &[u8],
    vouch: Vouch<'_>,
) -> Result<Manifest, String> {
    install_at(
        (plugins, packages),
        bytes,
        vouch,
        Kind::Plugin,
        THEME_PACKAGE,
        &|hyx, plugins| overlaps(&hyx.manifest, plugins),
        true,
    )
}

/// A package put in place of the installed extension of its id and `kind`.
/// `allowed` judges the two once the install holds the folder's lock, so what
/// it saw is what is replaced; a refusal or a failure leaves the old files.
pub fn install_over(
    (folder, packages): (&Path, &Path),
    bytes: &[u8],
    vouch: Vouch<'_>,
    kind: Kind,
    allowed: &dyn Fn(&Installed, &Hyx) -> Result<(), String>,
) -> Result<Manifest, String> {
    let (packages, wrong_kind) = match kind {
        Kind::Plugin => (packages.to_path_buf(), THEME_PACKAGE),
        Kind::Theme => (theme_packages(packages)?, PLUGIN_PACKAGE),
    };
    install_at(
        (folder, &packages),
        bytes,
        vouch,
        kind,
        wrong_kind,
        &|hyx, folder| {
            let id = &hyx.manifest.id;
            let old = read(folder, id, kind).ok_or_else(|| format!("{id} is not installed"))?;
            allowed(&old, hyx)?;
            overlaps(&hyx.manifest, folder)
        },
        false,
    )
}

/// Why `manifest`, going into `folder` (`plugins/` or `themes/`), cannot be
/// installed beside what is installed in either: a plugin's file claimed
/// twice, a table or an option name two packages could both write, or a
/// core table's index name given two meanings.
fn overlaps(manifest: &Manifest, folder: &Path) -> Result<(), String> {
    let root = folder.parent().unwrap_or(folder);
    let beside = [
        (Kind::Plugin, root.join("plugins")),
        (Kind::Theme, root.join("themes")),
    ];
    for (kind, at) in beside {
        let others = listed(&at, kind)
            .into_iter()
            .filter(|other| (kind, &other.manifest.id) != (manifest.kind, &manifest.id));
        for other in others {
            // A theme stands in for no plugin file, so it claims none.
            let files = kind == Kind::Plugin;
            if let (true, Some(why)) = (files, claimed(manifest, &other.manifest)) {
                return Err(why);
            }
            let (mine, theirs) = (&manifest.grants, &other.manifest.grants);
            if let Some(name) = mine.database.clashes(&theirs.database).next() {
                return Err(format!(
                    "{name} is already {}'s own table",
                    other.manifest.id
                ));
            }
            if let Some(index) = mine.database.index_clash(&theirs.database) {
                return Err(format!(
                    "{index} is already {}'s index, on other columns",
                    other.manifest.id
                ));
            }
            let theirs_any: BTreeSet<String> = theirs
                .options
                .union(&theirs.read_options)
                .cloned()
                .collect();
            let clash = grants::option_clash(&mine.options, &theirs_any)
                .or_else(|| grants::option_clash(&mine.read_options, &theirs.options));
            if let Some(name) = clash {
                return Err(format!(
                    "option {name} overlaps the options {} is granted",
                    other.manifest.id
                ));
            }
            let transients = [
                ("transient", &mine.transients, &theirs.transients),
                (
                    "site transient",
                    &mine.site_transients,
                    &theirs.site_transients,
                ),
            ];
            // The same entry in both is shared, as the same option name is.
            for (what, mine, theirs) in transients {
                let theirs = theirs.difference(mine).cloned().collect();
                if let Some(name) = grants::option_clash(mine, &theirs) {
                    return Err(format!(
                        "{what} {name} overlaps the {what}s {} is granted",
                        other.manifest.id
                    ));
                }
            }
        }
    }
    Ok(())
}

/// `hyscribe theme install`: the same checks, the same swap and the same kept
/// package as `install`, for a theme package: it goes into `themes/<id>/` and
/// its kept package into `packages/themes/`, so that a plugin and a theme of
/// one id each have their own, and it never takes the id of a theme `built_in`
/// that the binary holds.
pub fn install_theme(
    (themes, packages): (&Path, &Path),
    bytes: &[u8],
    vouch: Vouch<'_>,
    built_in: &[&str],
) -> Result<Manifest, String> {
    // The kept packages' own folder is made 0700 with its parent, which an
    // earlier plugin install may have left as the umask made it.
    private_dir(packages)
        .map_err(|e| format!("cannot install into {}: {e}", packages.display()))?;
    let packages = theme_packages(packages)?;
    install_at(
        (themes, &packages),
        bytes,
        vouch,
        Kind::Theme,
        PLUGIN_PACKAGE,
        &|hyx, themes| {
            let manifest = &hyx.manifest;
            if built_in.contains(&manifest.id.as_str()) {
                return Err(format!(
                    "{} is a theme built into the binary: a theme package does not take its id",
                    manifest.id
                ));
            }
            overlaps(manifest, themes)
        },
        false,
    )
}

/// The folder of `packages/` a theme's kept packages sit in; a link in its
/// place is refused, as the package files written there would land wherever
/// it leads.
fn theme_packages(packages: &Path) -> Result<PathBuf, String> {
    let kept = packages.join(THEME_PACKAGES);
    match fs::symlink_metadata(&kept) {
        Ok(meta) if meta.file_type().is_symlink() => Err(format!(
            "{} is a link: remove it, and nothing is installed or deleted through it",
            kept.display()
        )),
        _ => Ok(kept),
    }
}

/// A load fault as one line: its debug form escapes control characters, and
/// the text from a component is cut to a bounded length.
fn load_error(fault: crate::Fault) -> String {
    let text = format!("the component does not load: {fault:?}");
    text.chars().take(300).collect()
}

/// The install of one kind of package, shared by [`install`] and [`install_theme`]:
/// the signature and the manifest, `beside` for what the new one may not
/// stand next to, then one load of the component and the swap.
fn install_at(
    (folder, packages): (&Path, &Path),
    bytes: &[u8],
    vouch: Vouch<'_>,
    want: Kind,
    wrong_kind: &'static str,
    beside: &dyn Fn(&Hyx, &Path) -> Result<(), String>,
    must_be_new: bool,
) -> Result<Manifest, String> {
    let claim = match vouch {
        Vouch::Signed(_, key, file) => Some(signature::vouch(bytes, key, file)?),
        Vouch::Unsigned => None,
    };
    let hyx = Hyx::read(bytes)?;
    let manifest = &hyx.manifest;
    if manifest.kind != want {
        return Err(wrong_kind.into());
    }
    // A plugin package always has one (`Hyx::read`).
    let Some(wasm) = hyx.file(COMPONENT) else {
        return Err(format!(
            "{} has no {COMPONENT}: a theme package runs its component, and block themes are served only when built into HyScribe",
            manifest.id
        ));
    };
    if let Some(claim) = claim {
        let signed = (&claim.id, &claim.version, &claim.sdk);
        if signed != (&manifest.id, &manifest.version, &manifest.sdk) {
            let (id, version, sdk) = signed;
            return Err(format!("its signature is for {id} {version} of SDK {sdk}"));
        }
    }
    let cannot = |e: std::io::Error| format!("cannot install into {}: {e}", folder.display());
    private_dir(folder).map_err(cannot)?;
    // Held until the package is swapped in, so what is checked against is
    // what it is installed beside, and no two installs replace one folder.
    let _lock = lock(folder).map_err(cannot)?;
    let id = manifest.id.as_str();
    let staging = folder.join(format!(".{id}.new"));
    // What an interrupted swap left: the records it moved, put back, then
    // its staging folder, which would fail this install's load, removed.
    let old = folder.join(format!(".{id}.old"));
    recover(&folder.join(id), &staging, &old)
        .and_then(|()| remove_tree(&staging))
        .map_err(cannot)?;
    if must_be_new && folder.join(id).exists() {
        return Err(format!("{id} is already installed"));
    }
    beside(&hyx, folder)?;
    let package = Package {
        kind: manifest.kind,
        sdk: &manifest.sdk,
        slug: id,
        wasm,
        grants: manifest.grants.clone(),
        limits: manifest.limits,
        folder: &staging,
    };
    let loaded = Host::new().and_then(|host| host.load(package));
    loaded.map_err(load_error)?;
    let kept = packages.join(format!("{id}-{}.hyx", manifest.version));
    let signature = kept.with_extension("hyx.minisig");
    let origin = Origin {
        signer: match vouch {
            Vouch::Signed(signer, key, _) => Some((signer, key.id())),
            Vouch::Unsigned => None,
        },
        sha256: signature::sha256(bytes),
        revoked: None,
    };
    // What the files were before, to put back should the unpacking fail.
    let before = [&kept, &signature].map(|path| fs::read(path).ok());
    let unpacked = private_dir(packages)
        .and_then(|()| replace(&kept, bytes))
        .and_then(|()| match vouch {
            Vouch::Signed(_, _, file) => replace(&signature, file),
            Vouch::Unsigned => gone(fs::remove_file(&signature)),
        })
        .and_then(|()| unpack(folder, &staging, &hyx, &origin));
    unpacked.map_err(|e| {
        // What the swap moved goes back before the staging folder goes.
        let _ = recover(&folder.join(id), &staging, &old);
        let _ = remove_tree(&staging);
        // So the kept package is what is installed, as before.
        for (path, was) in [&kept, &signature].into_iter().zip(before) {
            let _ = match was {
                Some(bytes) => replace(path, &bytes),
                None => gone(fs::remove_file(path)),
            };
        }
        cannot(e)
    })?;
    Ok(hyx.manifest)
}

/// Takes the lock of `folder`, which stays held while the file lives and
/// goes with its process: no link is followed to make it.
pub fn lock(folder: &Path) -> std::io::Result<fs::File> {
    locked(folder, LOCK)
}

/// [`lock`], of the file `name`.
fn locked(folder: &Path, name: &str) -> std::io::Result<fs::File> {
    let mut lock = OpenOptions::new();
    #[cfg(unix)]
    {
        lock.mode(0o600);
        lock.custom_flags(rustix::fs::OFlags::NOFOLLOW.bits().cast_signed());
    }
    lock.create(true)
        .truncate(false)
        .write(true)
        .open(folder.join(name))
        .and_then(|file| file.lock().map(|()| file))
}

/// What an activation holds until `active_plugins` is committed, and a
/// deletion from its look at that option to the removal, so that no
/// `uninstall` runs for a plugin activated meanwhile. Taken before the
/// database is written and before the install's lock, which both take while
/// they hold it; none where the folder is not there to lock.
pub fn lock_activation(plugins: &Path) -> Result<Option<fs::File>, String> {
    if_there(plugins, locked(plugins, ACTIVATION_LOCK))
}

/// What a delete holds while it checks and removes: the lock of the install,
/// none where the folder is not there to lock.
fn lock_to_delete(folder: &Path) -> Result<Option<fs::File>, String> {
    if_there(folder, lock(folder))
}

/// The lock taken in `folder`, none where the folder is not there.
fn if_there(folder: &Path, locked: std::io::Result<fs::File>) -> Result<Option<fs::File>, String> {
    match locked {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        locked => locked
            .map(Some)
            .map_err(|e| format!("cannot lock {}: {e}", folder.display())),
    }
}

/// Puts back what a swap interrupted: the folder it renamed to `old` where
/// none stands, and each record it had moved into `staging` where the folder
/// lacks it, the fault record first, so that nothing an approval or a fault
/// record held is lost with the staging folder.
fn recover(folder: &Path, staging: &Path, old: &Path) -> std::io::Result<()> {
    let present = |path: &Path| fs::symlink_metadata(path).is_ok();
    let restore = |from: &Path, to: &Path| {
        if present(from) && !present(to) {
            fs::rename(from, to)
        } else {
            Ok(())
        }
    };
    restore(old, folder).and_then(|()| {
        let back = |name: &&str| restore(&staging.join(name), &folder.join(name));
        RECORDS.iter().rev().try_for_each(back)
    })
}

/// Writes the package's files and `origin` into `staging`, the records of
/// the old folder with what an update keeps of its decisions, then swaps
/// it in for the plugin's folder. A folder whose manifest is gone is no
/// installed plugin, whatever a hand deletion left in it: its records, the
/// decisions in particular, are not carried to a package that may come from
/// another source.
fn unpack(plugins: &Path, staging: &Path, hyx: &Hyx, origin: &Origin) -> std::io::Result<()> {
    let folder = plugins.join(&hyx.manifest.id);
    let old = plugins.join(format!(".{}.old", hyx.manifest.id));
    let write = |(name, data): &(String, Vec<u8>)| {
        let path = staging.join(name);
        let parent = path.parent().unwrap_or(staging);
        private_dir(parent)
            .and_then(|()| write_with(OpenOptions::new().create_new(true), &path, data).map(drop))
    };
    let keep = |kept: &&str| gone(fs::rename(folder.join(kept), staging.join(kept)));
    let before = manifest_in(&folder, manifest::FILE);
    remove_tree(&old)
        .and_then(|()| private_dir(staging))
        .and_then(|()| hyx.files.iter().try_for_each(write))
        .and_then(|()| origin::write(staging, origin))
        .and_then(|()| {
            if before.is_some() {
                RECORDS.iter().try_for_each(keep)
            } else {
                Ok(())
            }
        })
        .and_then(|()| decisions::carry(staging, before.as_ref(), &hyx.manifest))
        .and_then(|()| gone(fs::rename(&folder, &old)))
        .and_then(|()| fs::rename(staging, &folder))
        .and_then(|()| gone(fs::remove_dir_all(&old)))
}

/// Whether `active`, the files `active_plugins` names, holds a file of the
/// plugin `id`'s folders: its own, and the folder of each `replaces` it has
/// had, in its manifest, in its decided permissions and in the copy an
/// earlier activation approved, in its folder or in one a crash left aside.
/// An update to another `replaces` leaves the decided file active, where
/// the Plugins screen finds no plugin for it.
pub fn names_plugin(plugins: &Path, id: &str, active: &[String]) -> bool {
    let places = [plugins.join(id), plugins.join(format!(".{id}.deleting"))];
    let manifests = places
        .iter()
        .flat_map(|folder| [manifest::FILE, APPROVED].map(|name| manifest_in(folder, name)));
    let mut replaced: Vec<String> = manifests.flatten().filter_map(|m| m.replaces).collect();
    let decided = places
        .iter()
        .filter_map(|folder| decisions::read(folder).ok().flatten());
    replaced.extend(decided.map(|decisions| decisions.package.3));
    let mut folders: Vec<&str> = replaced
        .iter()
        .filter_map(|file| manifest::replaced_folder(file))
        .collect();
    folders.push(id);
    let in_folders = |file: &String| {
        let folder = file.split_once('/').map(|(folder, _)| folder);
        folder.is_some_and(|folder| folders.contains(&folder))
    };
    active.iter().any(in_folders)
}

/// `hyscribe plugin delete`: removes `plugins/<id>/` and the plugin's kept
/// packages, unless `active` (asked only of an installed plugin) names a
/// file of its folders ([`names_plugin`]). The folder is renamed aside, then
/// removed, so a crash leaves no plugin that loads; a symlink in its
/// place, or in `packages/`, is removed itself, and nothing is followed out
/// of the folders. A failure
/// is reported once the rest is done, and running the command again
/// finishes the removal. It answers the file names of the packages removed;
/// each package's signature beside it goes with it.
pub fn delete(
    (plugins, packages): (&Path, &Path),
    id: &str,
    active: &dyn Fn() -> Result<Vec<String>, String>,
) -> Result<Vec<String>, String> {
    if !manifest::slug(id) {
        return Err(format!(
            "{id:?} is not a plugin id: lowercase letters, digits, - and _ only"
        ));
    }
    // The lock of an install, held until the removal is done: a delete does
    // not run between an install's checks and its swap.
    let _lock = lock_to_delete(plugins)?;
    let owned = owned_packages(packages, id, Kind::Plugin);
    if !installed_at(plugins, id, &owned) {
        return Err(format!("{id} is not installed"));
    }
    if names_plugin(plugins, id, &active()?) {
        return Err(format!(
            "{id} is active: deactivate it from the Plugins screen first; nothing was changed"
        ));
    }
    erase(plugins, id, owned)
}

/// `hyscribe theme delete`: removes `themes/<id>/` and the theme's kept
/// packages under `packages/themes/`, unless `active` (asked only of an
/// installed theme) answers the options `stylesheet` and `template`, which
/// name the active theme and its parent. A theme is never active in the
/// sense a plugin is, so there is no uninstall to run and nothing of the
/// database is written; the rest is [`erase`], the plugin's own removal.
pub fn delete_theme(
    (themes, packages): (&Path, &Path),
    id: &str,
    active: &dyn Fn() -> Result<(String, String), String>,
) -> Result<Vec<String>, String> {
    if !manifest::slug(id) {
        return Err(format!(
            "{id:?} is not a theme id: lowercase letters, digits, - and _ only"
        ));
    }
    let packages = theme_packages(packages)?;
    let _lock = lock_to_delete(themes)?;
    let owned = owned_packages(&packages, id, Kind::Theme);
    if !installed_at(themes, id, &owned) {
        return Err(format!("{id} is not installed"));
    }
    let (stylesheet, template) = active()?;
    if id == stylesheet || id == template {
        return Err(format!(
            "{id} is the active theme or its parent: switch to another theme on the Themes screen first; nothing was changed"
        ));
    }
    erase(themes, id, owned)
}

/// What an interrupted install or delete leaves beside `<id>/` in `folder`:
/// the folder renamed aside to delete it, the staging folder and the old
/// folder of a swap.
fn leftovers(folder: &Path, id: &str) -> [PathBuf; 3] {
    ["deleting", "new", "old"].map(|name| folder.join(format!(".{id}.{name}")))
}

/// Whether anything of `id` is in `folder`, or among its `owned` packages.
fn installed_at(folder: &Path, id: &str, owned: &[PathBuf]) -> bool {
    let present = |path: &Path| fs::symlink_metadata(path).is_ok();
    present(&folder.join(id))
        || leftovers(folder, id).iter().any(|path| present(path))
        || !owned.is_empty()
}

/// The removal `delete` and [`delete_theme`] share once the id is settled:
/// what an interrupted install left (`.<id>.new`, `.<id>.old`) removed, the
/// folder renamed aside and taken out, [`remove_tree`] for what is not a
/// folder, then each kept package and the signature beside it; a failure is
/// reported once the rest is done, and running the command again finishes
/// the removal. It answers the file names of the packages removed.
fn erase(folder: &Path, id: &str, owned: Vec<PathBuf>) -> Result<Vec<String>, String> {
    let [aside, staging, old] = leftovers(folder, id);
    let folder = folder.join(id);
    let mut errors = Vec::new();
    let mut note = |path: &Path, done: std::io::Result<()>| {
        if let Err(e) = done {
            errors.push(format!("{}: {e}", path.display()));
        }
    };
    note(&staging, remove_tree(&staging));
    note(&old, remove_tree(&old));
    note(&aside, remove_tree(&aside));
    let is_folder = fs::symlink_metadata(&folder).is_ok_and(|meta| meta.is_dir());
    if is_folder && let Err(e) = fs::rename(&folder, &aside) {
        note(&folder, Err(e));
    } else {
        note(&folder, remove_tree(&folder));
        note(&aside, remove_tree(&aside));
    }
    let mut deleted = Vec::new();
    for path in owned {
        let signature = path.with_extension("hyx.minisig");
        note(&signature, remove_tree(&signature));
        match remove_tree(&path) {
            Ok(()) => deleted.extend(
                path.file_name()
                    .and_then(|name| name.to_str())
                    .map(String::from),
            ),
            done => note(&path, done),
        }
    }
    if errors.is_empty() {
        Ok(deleted)
    } else {
        Err(format!(
            "could not fully delete {id}; fix this and run the command again: {}",
            errors.join("; ")
        ))
    }
}

/// The files of `packages` that are `<id>-<version>.hyx` of this extension
/// of `kind`: one whose id continues this one's with a `-` has the same
/// prefix, so each is read for the id and kind it names.
fn owned_packages(packages: &Path, id: &str, kind: Kind) -> Vec<PathBuf> {
    let prefix = format!("{id}-");
    let mut found: Vec<PathBuf> = fs::read_dir(packages)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with(&prefix) && name.ends_with(".hyx")
        })
        .map(|entry| entry.path())
        .collect();
    found.sort();
    found.retain(|path| {
        let bytes = read_at_most(path, crate::hyx::MAX_TOTAL).unwrap_or_default();
        Hyx::read(&bytes).is_ok_and(|hyx| hyx.manifest.id == id && hyx.manifest.kind == kind)
    });
    found
}

/// Removes a folder with what it holds, or a file or symlink itself; what
/// is not there is removed already.
fn remove_tree(path: &Path) -> std::io::Result<()> {
    let is_folder = fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir());
    gone(if is_folder {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    })
}

#[cfg(test)]
mod tests;
