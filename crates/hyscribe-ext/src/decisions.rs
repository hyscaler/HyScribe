// SPDX-License-Identifier: AGPL-3.0-or-later

//! The site owner's decisions on the grant items of a plugin or theme
//! (ADR 0032), kept in its folder's `grants.txt`: each item approved or
//! refused, when, and by whom. An item of the manifest with no decision is
//! pending, and pending is withheld as refused is. Read strictly: a file
//! that does not read counts as every item refused. Written whole, under
//! the install lock.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Read};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use crate::installed::{self, APPROVED, Installed};
use crate::manifest::{self, Kind, Manifest};
use crate::{Grants, Limits, faults, items, signature, upgrades};

/// The file's name in the extension's folder; a package cannot hold one.
pub const FILE: &str = "grants.txt";

/// The first line, which names the format.
const HEADER: &str = "hyscribe-grants 1";

/// The start of the item that approves a page's template, kept with the
/// page that was approved (`page <item> <id>` in the file).
pub const PAGES: &str = "templates.pages:";

/// The most of the file read, in bytes.
pub const MAX_BYTES: u64 = 64 << 10;

/// Why a save is refused when the manifest changed since the form showed it.
pub const STALE: &str = "an update came in since these permissions were shown: look at them again";

/// An owner's decision on one item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Approved: the item is granted.
    Approve,
    /// Refused: the item is withheld.
    Refuse,
}

impl Decision {
    fn word(self) -> &'static str {
        match self {
            Decision::Approve => "approve",
            Decision::Refuse => "refuse",
        }
    }
}

/// One decision, with when it was made (Unix seconds) and the deciding
/// user's ID, `0` for the command line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decided {
    /// Approved or refused.
    pub decision: Decision,
    /// When.
    pub at: u64,
    /// By whom.
    pub user: u64,
}

/// What `grants.txt` holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decisions {
    /// The manifest the decisions were last made against: the plugin's id,
    /// its version, the SHA-256 of its manifest file and the plugin file it
    /// stands in for, which a delete checks `active_plugins` for.
    pub package: (String, String, String, String),
    /// Each item decided.
    pub items: BTreeMap<String, Decided>,
    /// The page each approved [`PAGES`] item was approved for, `0` for none:
    /// an option that holds another page since takes nothing.
    pub pages: BTreeMap<String, u64>,
    /// The hooks an update added ([`items::added_hook`]) that wait for a
    /// decision (`pending <item>`): the approval of [`items::HOOKS`] is older
    /// than they are. Of every other item, having no line says it is pending.
    pub undecided: BTreeSet<String>,
}

/// Where an item of the installed manifest stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Approved: granted.
    Approved,
    /// Refused: withheld.
    Refused,
    /// Not decided yet: withheld until it is.
    Pending,
}

/// Lowercase hexadecimal of 64 digits.
fn sha256_hex(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl Decisions {
    /// Reads the file as [`Decisions::text`] writes it; `None` for anything
    /// else: an unknown record, an item that does not parse, two lines for
    /// one item, a missing header or package line, or more than
    /// [`MAX_BYTES`].
    pub fn parse(bytes: &[u8]) -> Option<Decisions> {
        (bytes.len() as u64 <= MAX_BYTES).then_some(())?;
        let text = std::str::from_utf8(bytes).ok()?.strip_suffix('\n')?;
        let mut lines = text.split('\n');
        (lines.next() == Some(HEADER)).then_some(())?;
        let package = lines.next()?.strip_prefix("package ")?;
        let (id, version, sha256, file) = match package.split(' ').collect::<Vec<_>>()[..] {
            [id, version, sha256, file] => (id, version, sha256, Some(file)),
            // A theme stands in for no plugin file.
            [id, version, sha256] => (id, version, sha256, None),
            _ => return None,
        };
        let named = manifest::slug(id) && manifest::version(version) && sha256_hex(sha256);
        (named && file.is_none_or(|file| manifest::replaced_folder(file).is_some()))
            .then_some(())?;
        let mut items = BTreeMap::new();
        let mut pages = BTreeMap::new();
        let mut undecided = BTreeSet::new();
        for line in lines {
            let fields = line.split(' ').collect::<Vec<_>>();
            if let ["pending", item] = fields[..] {
                (items::added_hook(item) && items::named(item)).then_some(())?;
                undecided.insert(item.to_owned()).then_some(())?;
                continue;
            }
            if let ["page", item, page] = fields[..] {
                (item.starts_with(PAGES) && items::named(item)).then_some(())?;
                let page = faults::seconds(page)?;
                pages
                    .insert(item.to_owned(), page)
                    .is_none()
                    .then_some(())?;
                continue;
            }
            let [decision, item, at, user] = fields[..] else {
                return None;
            };
            let decision = match decision {
                "approve" => Decision::Approve,
                "refuse" => Decision::Refuse,
                _ => return None,
            };
            items::named(item).then_some(())?;
            let (at, user) = (faults::seconds(at)?, faults::seconds(user)?);
            let decided = Decided { decision, at, user };
            items
                .insert(item.to_owned(), decided)
                .is_none()
                .then_some(())?;
        }
        let approved = |item: &String| {
            items
                .get(item)
                .is_some_and(|decided| decided.decision == Decision::Approve)
        };
        pages.keys().all(approved).then_some(())?;
        let open = |item: &String| !items.contains_key(item);
        undecided.iter().all(open).then_some(())?;
        let package = (id.to_owned(), version.to_owned(), sha256.to_owned());
        let package = (
            package.0,
            package.1,
            package.2,
            file.unwrap_or_default().to_owned(),
        );
        Some(Decisions {
            package,
            items,
            pages,
            undecided,
        })
    }

    /// The file as it is written.
    pub fn text(&self) -> String {
        let (id, version, sha256, file) = &self.package;
        let mut text = format!("{HEADER}\npackage {id} {version} {sha256}");
        if !file.is_empty() {
            let _ = write!(text, " {file}");
        }
        text.push('\n');
        for (item, decided) in &self.items {
            let word = decided.decision.word();
            let _ = writeln!(text, "{word} {item} {} {}", decided.at, decided.user);
        }
        for (item, page) in &self.pages {
            let _ = writeln!(text, "page {item} {page}");
        }
        for item in &self.undecided {
            let _ = writeln!(text, "pending {item}");
        }
        text
    }

    /// The items approved.
    pub fn approved(&self) -> BTreeSet<String> {
        let approved = self.items.iter();
        let approved = approved.filter(|(_, decided)| decided.decision == Decision::Approve);
        approved.map(|(item, _)| item.clone()).collect()
    }

    /// Each hook an update added, decided or not.
    fn added(&self) -> BTreeSet<String> {
        let decided = self.items.keys().filter(|item| items::added_hook(item));
        decided.chain(&self.undecided).cloned().collect()
    }

    /// Writes the file in `folder`, and removes the whole approval of an
    /// earlier version, which it replaces. One larger than is read again is
    /// refused, as it would count as every item refused.
    fn write(&self, folder: &Path) -> std::io::Result<()> {
        let text = self.text();
        if text.len() as u64 > MAX_BYTES {
            return Err(std::io::Error::other(format!(
                "{FILE} would be larger than {MAX_BYTES} bytes"
            )));
        }
        installed::replace(&folder.join(FILE), text.as_bytes())?;
        installed::gone(fs::remove_file(folder.join(APPROVED)))
    }
}

/// Whether `path` is a link, or not there at all.
fn link(path: &Path) -> bool {
    fs::symlink_metadata(path).map_or(true, |meta| meta.file_type().is_symlink())
}

/// The bytes of the plain file `path`, at most one past [`MAX_BYTES`]: a
/// link is not followed, and anything but a plain file is refused.
fn read_plain(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use rustix::fs::OFlags;
        // A pipe in its place would block the read; a link fails to open.
        options.custom_flags(
            OFlags::NOFOLLOW
                .union(OFlags::NONBLOCK)
                .bits()
                .cast_signed(),
        );
    }
    // A file that is not there says so, as opening it does on Unix.
    #[cfg(not(unix))]
    if fs::symlink_metadata(path)?.file_type().is_symlink() {
        return Err(ErrorKind::InvalidInput.into());
    }
    let file = options.open(path)?;
    let plain = file.metadata().is_ok_and(|meta| meta.is_file());
    plain.then_some(()).ok_or(ErrorKind::InvalidInput)?;
    let mut bytes = Vec::new();
    let read = file.take(MAX_BYTES + 1).read_to_end(&mut bytes);
    read.map(|_| bytes)
}

/// The decisions in `folder`: none when there is no file; an error saying
/// why for one that does not read, which counts as every item refused.
/// Neither the folder nor the file is followed if it is a link.
pub fn read(folder: &Path) -> Result<Option<Decisions>, String> {
    let path = folder.join(FILE);
    let unread = || format!("{} does not read", path.display());
    if link(folder) {
        return Err(unread());
    }
    match read_plain(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(_) => Err(unread()),
        Ok(bytes) => Decisions::parse(&bytes).map(Some).ok_or_else(unread),
    }
}

/// The decisions on `installed`: its file, or its whole approval read as
/// decisions made at `at` ([`copied`]); none when it was never approved.
fn decided(installed: &Installed, at: u64) -> Result<Option<Decisions>, String> {
    let read = read(&installed.folder)?;
    Ok(read.or_else(|| copied(&installed.folder, &installed.manifest, at)))
}

/// The items approved of `installed`'s manifest: none at all when it was
/// never approved.
pub fn approved(installed: &Installed) -> Result<Option<BTreeSet<String>>, String> {
    let decisions = decided(installed, 0)?;
    Ok(decisions.map(|decisions| {
        let mut approved = decisions.approved();
        let allows = items::allowing(&installed.manifest);
        approved.retain(|item| allows(item));
        approved
    }))
}

/// The page an option holds: its ID when the stored value is exactly that
/// page's ID written in decimal, `0` for anything else (no value, a sign,
/// spaces, leading zeros, a fraction, text), which no page has.
pub fn page_of(value: Option<&[u8]>) -> u64 {
    let page = value.and_then(|value| std::str::from_utf8(value).ok());
    let page = page.and_then(|value| value.parse::<u64>().ok());
    page.filter(|page| page.to_string().as_bytes() == value.unwrap_or_default())
        .unwrap_or(0)
}

/// The page each approved `[templates] pages` option was approved for,
/// by the option's name: `0` for an approval that named none. Empty when
/// there are no decisions or they do not read.
pub fn bound(installed: &Installed) -> BTreeMap<String, u64> {
    let decisions = read(&installed.folder).ok().flatten();
    let pages = decisions
        .map(|decisions| decisions.pages)
        .unwrap_or_default();
    pages
        .into_iter()
        .map(|(item, page)| (item.replacen(PAGES, "", 1), page))
        .collect()
}

/// What `installed` runs by: its manifest without the hooks an update added
/// that are not approved, and the items approved; none when it was never
/// approved. Decisions that do not read count as every item refused.
pub(crate) fn runs(installed: &Installed) -> Option<(Manifest, BTreeSet<String>)> {
    let manifest = &installed.manifest;
    let Ok(decisions) = decided(installed, 0) else {
        return Some((manifest.clone(), BTreeSet::new()));
    };
    let decisions = decisions?;
    let mut approved = decisions.approved();
    let withheld = &decisions.added() - &approved;
    let allows = items::allowing(manifest);
    approved.retain(|item| allows(item));
    Some((items::without(manifest, &withheld), approved))
}

/// What `installed` runs with: the grants and limits of its approved
/// items, none when it was never approved, and an error naming a mandatory
/// item that is not approved. An extension of an SDK before 0.10 keeps its
/// scripts and markup on hs-admin screens as it had them, `[admin] scripts`
/// being no item of its manifest.
pub fn effective(installed: &Installed) -> Result<Option<(Grants, Limits)>, String> {
    let granted = runs(installed)
        .map(|(manifest, approved)| items::granted(&manifest, &approved))
        .transpose()?;
    let earlier = !manifest::since(&installed.manifest.sdk, manifest::SDK_10);
    Ok(granted.map(|(mut grants, limits)| {
        grants.page_ids = bound(installed);
        grants.admin_scripts = grants.admin_scripts || earlier;
        (grants, limits)
    }))
}

/// Each item of `installed`'s manifest, and each hook an update added to it,
/// with where it stands, and why its decisions do not read if they do not,
/// when every item counts as refused.
pub fn states(installed: &Installed) -> (BTreeMap<String, State>, Option<String>) {
    let manifest = &installed.manifest;
    let mut all = items::of(manifest);
    let decisions = match decided(installed, 0) {
        Err(why) => {
            let refused = all.into_iter().map(|item| (item, State::Refused));
            return (refused.collect(), Some(why));
        }
        Ok(decisions) => decisions,
    };
    let added = decisions.as_ref().map(Decisions::added).unwrap_or_default();
    let allows = items::allowing(manifest);
    all.extend(added.into_iter().filter(|item| allows(item)));
    let state = |item: String| {
        let decided = decisions.as_ref().and_then(|made| made.items.get(&item));
        let state = match decided.map(|decided| decided.decision) {
            Some(Decision::Approve) => State::Approved,
            Some(Decision::Refuse) => State::Refused,
            None => State::Pending,
        };
        (item, state)
    };
    (all.into_iter().map(state).collect(), None)
}

/// The hosts the site's owner named for `installed`, which asks to have
/// them named (`[http] dynamic` and `redirect_dynamic`), each with its
/// decision: the items [`items::owner_host`] knows that its manifest does
/// not list.
pub fn named_hosts(installed: &Installed) -> BTreeMap<String, Decided> {
    let manifest = &installed.manifest;
    let Ok(Some(decisions)) = read(&installed.folder) else {
        return BTreeMap::new();
    };
    let hosts = decisions.items.into_iter();
    let hosts = hosts.filter(|(item, _)| items::owner_host(manifest, item).is_some());
    let own = items::of(manifest);
    hosts.filter(|(item, _)| !own.contains(item)).collect()
}

/// What a decision asks to record.
#[derive(Clone, Copy, Debug)]
pub struct Asked<'a> {
    /// The items to approve.
    pub approve: &'a BTreeSet<String>,
    /// The items to refuse.
    pub refuse: &'a BTreeSet<String>,
    /// The SHA-256 of the manifest the decider was shown, if a form showed one.
    pub seen: Option<&'a str>,
    /// The deciding user's ID, `0` for the command line.
    pub user: u64,
    /// When, in Unix seconds.
    pub at: u64,
}

/// The time now, in Unix seconds, as decisions are dated.
pub fn now() -> u64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    since.map_or(0, |since| since.as_secs())
}

/// Records decisions on the plugin `id` in `plugins`: each item asked must
/// be one its manifest asks for, none both approved and refused, and no
/// mandatory one refused. Items not named keep their decisions, those the
/// manifest no longer has are dropped, and `approved.ext.toml` goes once
/// the file is written. Held under the install lock, so no install swaps
/// the plugin in between. It answers the decisions written.
pub fn decide(plugins: &Path, id: &str, asked: Asked<'_>) -> Result<Decisions, String> {
    decide_pages((plugins, Kind::Plugin), id, asked, &BTreeMap::new())
}

/// [`decide`] for the plugin or theme `id` in `folder`, with the page each
/// approved [`PAGES`] item is approved for, by the item's name: the page its
/// option holds as the decider was shown it. An approved item with none is approved for no page, which takes no
/// template until it is approved again with one. Approved items not named
/// in `asked` keep the page they were approved for.
pub fn decide_pages(
    (folder, kind): (&Path, Kind),
    id: &str,
    asked: Asked<'_>,
    pages: &BTreeMap<String, u64>,
) -> Result<Decisions, String> {
    let _lock =
        installed::lock(folder).map_err(|e| format!("cannot lock {}: {e}", folder.display()))?;
    let installed = installed::read(folder, id, kind)
        .filter(|_| !link(&folder.join(id)))
        .ok_or_else(|| format!("{id} is not an installed {}", kind.word()))?;
    record(&installed, asked, pages)
}

/// [`decide`] of `installed`, as it stands under the lock.
fn record(
    installed: &Installed,
    asked: Asked<'_>,
    pages: &BTreeMap<String, u64>,
) -> Result<Decisions, String> {
    let id = &installed.manifest.id;
    if asked.seen.is_some_and(|seen| seen != installed.sha256) {
        return Err(STALE.into());
    }
    let manifest = &installed.manifest;
    // One that does not read is decided anew.
    let made = decided(installed, asked.at).unwrap_or_default();
    let added = made.as_ref().map(Decisions::added).unwrap_or_default();
    let allows = items::allowing(manifest);
    let asks = |item: &&String| allows(item) && (!items::added_hook(item) || added.contains(*item));
    let mut named = asked.approve.iter().chain(asked.refuse);
    if let Some(item) = named.find(|item| !asks(item)) {
        return Err(format!("{item} is not a permission {id} asks for"));
    }
    if let Some(item) = asked.approve.intersection(asked.refuse).next() {
        return Err(format!("{item} cannot be both approved and refused"));
    }
    let mandatory = items::mandatory(&installed.manifest);
    if let Some(item) = asked.refuse.intersection(&mandatory).next() {
        return Err(format!(
            "{item} is required by {id}: it does not run without it, so it cannot be refused"
        ));
    }
    let (mut decided, mut kept_pages, mut undecided) = made
        .map(|made| (made.items, made.pages, made.undecided))
        .unwrap_or_default();
    decided.retain(|item, _| allows(item));
    undecided.retain(|item| allows(item));
    let (user, at) = (asked.user, asked.at);
    for (items, decision) in [
        (asked.approve, Decision::Approve),
        (asked.refuse, Decision::Refuse),
    ] {
        for item in items {
            decided.insert(item.clone(), Decided { decision, at, user });
            undecided.remove(item);
        }
    }
    for item in asked.approve.iter().filter(|item| item.starts_with(PAGES)) {
        let page = pages.get(item).copied().unwrap_or(0);
        kept_pages.insert(item.clone(), page);
    }
    // Only an approved item keeps a page, and each approved one has one.
    kept_pages.retain(|item, _| {
        decided
            .get(item)
            .is_some_and(|decided| decided.decision == Decision::Approve)
    });
    let approved_pages = decided
        .iter()
        .filter(|(item, decided)| item.starts_with(PAGES) && decided.decision == Decision::Approve);
    for (item, _) in approved_pages {
        kept_pages.entry(item.clone()).or_insert(0);
    }
    let manifest = &installed.manifest;
    let decisions = Decisions {
        package: (
            manifest.id.clone(),
            manifest.version.clone(),
            installed.sha256.clone(),
            manifest.replaces.clone().unwrap_or_default(),
        ),
        items: decided,
        pages: kept_pages,
        undecided,
    };
    let folder = &installed.folder;
    // A decision may be what a failed `upgrade` waits for.
    let written = decisions.write(folder);
    let written = written.and_then(|()| upgrades::clear(folder));
    written.map_err(|e| format!("cannot write {}: {e}", folder.join(FILE).display()))?;
    Ok(decisions)
}

/// The items whose decisions an update from `old` to `new` drops, so
/// they wait for approval again: `limits` when the limits change, and each
/// item `new` makes mandatory that `old` did not, which the owner approved
/// as one they could later refuse, and the `rest.own_nonce` items when the
/// nonce's action, which their approval names, changes. With no `old`
/// manifest, all of those.
pub fn renewed(old: Option<&Manifest>, new: &Manifest) -> BTreeSet<String> {
    let mut renewed = match old {
        Some(old) => &new.requires - &old.requires,
        None => new.requires.clone(),
    };
    if old.is_none_or(|old| old.limits != new.limits) {
        renewed.insert(items::LIMITS.to_owned());
    }
    if old.is_none_or(|old| old.grants.nonce_action != new.grants.nonce_action) {
        let namespaces = new.grants.own_nonce.iter();
        renewed.extend(namespaces.map(|namespace| format!("rest.own_nonce:{namespace}")));
    }
    renewed
}

/// The hooks and shortcodes an update from `old` to `new` adds, each as the
/// item the owner is asked to decide, when `approved` held the items they
/// had approved: none where [`items::HOOKS`] is not approved or is
/// [`renewed`], as deciding it covers them, nor a hook approved already
/// while it was sensitive.
pub fn added_hooks(
    approved: &BTreeSet<String>,
    old: Option<&Manifest>,
    new: &Manifest,
) -> BTreeSet<String> {
    if !approved.contains(items::HOOKS) || renewed(old, new).contains(items::HOOKS) {
        return BTreeSet::new();
    }
    let had = old.map(|old| items::hooks(&old.grants)).unwrap_or_default();
    let mut added = &items::hooks(&new.grants) - &had;
    added.retain(|item| {
        let sensitive = items::hook_of(item).map(|hook| format!("hooks.sensitive:{hook}"));
        sensitive.is_none_or(|sensitive| !approved.contains(&sensitive))
    });
    added
}

/// What an update keeps of the decisions carried into `staging`, its new
/// folder before the swap: those of [`renewed`] items and of items `new`
/// lacks are dropped, so an item a later version asks for again waits for
/// approval, and the [`added_hooks`] wait where the hooks were approved. A
/// whole approval is written as decisions here, as a later update could no
/// longer tell what this one dropped or added.
pub(crate) fn carry(staging: &Path, old: Option<&Manifest>, new: &Manifest) -> std::io::Result<()> {
    let (mut decisions, copied) = match read(staging) {
        Ok(Some(decisions)) => (decisions, false),
        Ok(None) => match old.and_then(|old| copied(staging, old, now())) {
            Some(decisions) => (decisions, true),
            None => return Ok(()),
        },
        Err(_) => return Ok(()),
    };
    let before = decisions.clone();
    let renewed = renewed(old, new);
    // A host the old manifest listed is not one the owner named.
    let lacked = &old.map(items::of).unwrap_or_default() - &items::of(new);
    let allows = items::allowing(new);
    decisions
        .items
        .retain(|item, _| !renewed.contains(item) && !lacked.contains(item) && allows(item));
    decisions
        .pages
        .retain(|item, _| decisions.items.contains_key(item));
    decisions.undecided.retain(|item| allows(item));
    let added = added_hooks(&before.approved(), old, new);
    decisions.undecided.extend(added);
    if !copied && decisions == before {
        return Ok(());
    }
    decisions.write(staging)
}

/// The decisions `approved.ext.toml` in `folder`, the whole approval of a
/// theme's activation or of an earlier version, stands for while `manifest`
/// is installed, made at `at` under the copy's own package: every item of
/// the copy but the [`renewed`] ones, as if the copy were the old version,
/// and but the hooks made sensitive since, which it showed as plain.
fn copied(folder: &Path, manifest: &Manifest, at: u64) -> Option<Decisions> {
    let bytes = installed::read_at_most(&folder.join(APPROVED), manifest::MAX_BYTES).ok()?;
    let copy = Manifest::parse(&bytes).ok()?;
    let mut items = &items::of(&copy) - &renewed(Some(&copy), manifest);
    for hook in &copy.made_sensitive {
        items.remove(&format!("hooks.sensitive:{hook}"));
    }
    let allows = items::allowing(manifest);
    items.retain(|item| allows(item));
    // A plugin ran with the hooks of its installed version, so they count
    // as decided; a theme did not run until all of them were approved.
    let undecided = match manifest.kind {
        Kind::Theme => added_hooks(&items, Some(&copy), manifest),
        Kind::Plugin => BTreeSet::new(),
    };
    let decided = Decided {
        decision: Decision::Approve,
        at,
        user: 0,
    };
    let pages = items.iter().filter(|item| item.starts_with(PAGES));
    Some(Decisions {
        package: (
            copy.id,
            copy.version,
            signature::sha256(&bytes),
            copy.replaces.unwrap_or_default(),
        ),
        pages: pages.map(|item| (item.clone(), 0)).collect(),
        items: items.into_iter().map(|item| (item, decided)).collect(),
        undecided,
    })
}

/// The items `installed` would run with once `new` replaced its manifest:
/// its approved items less the [`renewed`] ones. What an update checks a
/// new version's mandatory items against.
pub fn kept_through(installed: &Installed, new: &Manifest) -> BTreeSet<String> {
    let approved = approved(installed).ok().flatten().unwrap_or_default();
    &approved - &renewed(Some(&installed.manifest), new)
}

#[cfg(test)]
pub(crate) mod tests;
