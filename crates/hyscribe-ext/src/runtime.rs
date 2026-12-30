// SPDX-License-Identifier: AGPL-3.0-or-later

//! The embedder's extensions (MVP 11.3): the host, made when an extension
//! first needs it, each installed extension loaded once per installed
//! version with the grants its approval holds (a plugin's approved items,
//! ADR 0032), and the set `active_plugins`
//! names with the active theme's component last (ADR 0023), kept until one
//! of them changes.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use crate::extension::{FailedStart, Prepared};
use crate::faults::{Counted, Kind};
use crate::host::InitRead;
use crate::hyx::{COMPONENT, MAX_ENTRY};
use crate::installed::{self, APPROVED, Installed, UPGRADED};
use crate::{
    Extension, Extensions, Fault, Grants, Host, Limits, Package, Report, Request, Site, Tables,
    decisions, items, manifest, origin, upgrades,
};

/// The files an extension loads from; a change to any is a new version, so
/// a decision on a plugin's items takes effect at the next request.
const FILES: [&str; 5] = [
    manifest::FILE,
    APPROVED,
    decisions::FILE,
    COMPONENT,
    origin::FILE,
];

/// Those, `upgraded.txt` and the record of a failed upgrade: a change to any
/// is looked at for an upgrade.
const STAMPED: [&str; 7] = [
    manifest::FILE,
    APPROVED,
    decisions::FILE,
    COMPONENT,
    origin::FILE,
    UPGRADED,
    upgrades::FILE,
];

/// What an extension whose mandatory item is withheld is reported with, after
/// the item and why.
const DECIDE: &str = "approve it on its Permissions screen in hs-admin";

/// Each of [`FILES`] as it stands: device, inode, size and modification
/// time, none for a missing one.
type Version = Vec<Option<(u64, u64, u64, i64, i64)>>;

/// What loading an extension gave: none when it is not installed or needs
/// approving, which is no fault.
type Loaded = Option<Result<Arc<Extension>, Fault>>;

/// The active theme, as the `stylesheet` and `template` options name it.
#[derive(Clone, Copy, Debug)]
pub struct Active<'a> {
    /// `stylesheet`: the theme whose component runs, a child's own.
    pub stylesheet: &'a str,
    /// `template`: its parent, or itself.
    pub template: &'a str,
    /// Whether it is built in, so that not being installed is no fault.
    pub built_in: bool,
}

/// Looks an active extension up: none when it is not installed, a fault when
/// what it needs beside it is refused.
type Find<'a> = dyn Fn() -> Result<Option<Installed>, Fault> + 'a;

/// What is said of a theme the default one stands in for.
struct Missing {
    /// When it is not installed, unless it is built in.
    gone: Option<&'static str>,
    /// When it is not approved.
    unapproved: &'static str,
}

/// How long an extension whose `init` stalled is left out before `init`
/// is tried again: doubled at each stall after the first, to the longest.
const WAIT: Duration = Duration::from_secs(1);
const LONGEST: Duration = Duration::from_secs(30);

/// What is kept of an installed version.
enum Kept {
    /// Loaded, with its compiled package where its `init` read options,
    /// which loads it again once one of them changes.
    Loaded(Loaded, Option<Box<Prepared>>),
    /// Compiled, its `init` failed: loaded again if a read `init` made
    /// changes, while its remembered deciding hooks count as unrun.
    Failed {
        prepared: Box<Prepared>,
        reads: Vec<InitRead>,
        failed: Option<Arc<FailedStart>>,
    },
    /// Compiled, its `init` stalled: tried again from `from` on the host's
    /// wall clock, after a wait of `wait`, while its remembered deciding
    /// hooks count as unrun. In memory only.
    Stalled {
        prepared: Box<Prepared>,
        from: Duration,
        wait: Duration,
        failed: Option<Arc<FailedStart>>,
    },
}

/// One active extension for a request: running, failed at `init` with
/// remembered deciding hooks, or absent (disabled, unapproved, not installed).
enum ActiveEntry {
    Running(Arc<Extension>),
    Failed(Arc<FailedStart>),
    Absent,
}

#[derive(Default)]
struct Cache {
    /// Each extension by its plugin file, a theme by `stylesheet:template`:
    /// the version loaded and what it gave.
    loaded: BTreeMap<String, (Version, Kept)>,
    /// Each extension's remembered deciding hooks for its installed version:
    /// set on its first good start of that version and never shrunk while
    /// that version stands, so a visitor's request cannot narrow it; a new
    /// version (update, activation, permissions change) starts anew.
    remembered: BTreeMap<String, (Version, BTreeSet<String>)>,
    /// The last set made.
    set: Option<Arc<Extensions>>,
}

/// The extensions installed in a plugins folder and a themes folder, as
/// requests run them.
pub struct Runtime {
    plugins: PathBuf,
    themes: PathBuf,
    host: OnceLock<Result<Host, Fault>>,
    cache: Mutex<Cache>,
    /// Each plugin file's files as they stood when it needed no upgrade, or
    /// when the last one failed, with that failure.
    upgraded: Mutex<BTreeMap<String, (Version, Option<upgrades::Failed>)>>,
    /// The plugins folder as it stood, and each plugin file one installed
    /// plugin alone claims with its id, read again when the folder changes
    /// (an install or a deletion renames a folder in it).
    claims: Mutex<(Version, BTreeMap<String, String>)>,
    /// The constants configured for extensions.
    constants: Arc<BTreeMap<String, String>>,
    /// Each plugin file's private comment types, as its manifest stood.
    private: Mutex<BTreeMap<String, (Version, Vec<String>)>>,
}

impl std::fmt::Debug for Runtime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Runtime")
            .field("plugins", &self.plugins)
            .field("themes", &self.themes)
            .finish_non_exhaustive()
    }
}

#[cfg(unix)]
fn stats(folder: &Path, names: &[&str]) -> Version {
    use std::os::unix::fs::MetadataExt;
    let stat = |name: &&str| std::fs::metadata(folder.join(name)).ok();
    let each = names.iter().map(stat);
    each.map(|m| m.map(|m| (m.dev(), m.ino(), m.size(), m.mtime(), m.mtime_nsec())))
        .collect()
}

/// Windows has no stable call for a file's id: its creation time, size
/// and last write time stand in for the device, inode, size and time.
#[cfg(windows)]
fn stats(folder: &Path, names: &[&str]) -> Version {
    use std::os::windows::fs::MetadataExt;
    let stat = |name: &&str| std::fs::metadata(folder.join(name)).ok();
    let written = |m: &std::fs::Metadata| i64::try_from(m.last_write_time()).unwrap_or(i64::MAX);
    let each = names.iter().map(stat);
    each.map(|m| m.map(|m| (0, m.creation_time(), m.file_size(), written(&m), 0)))
        .collect()
}

fn version(folder: &Path) -> Version {
    stats(folder, &FILES)
}

/// An active extension whose `upgrade` export (SDK 0.7) has not run for
/// its version, and the version that ran before, empty for none.
#[derive(Debug, PartialEq, Eq)]
pub struct Upgrade {
    /// The plugin file it stands in for.
    pub file: String,
    /// The extension as installed.
    pub installed: Installed,
    /// What `upgraded.txt` named.
    pub previous: String,
}

/// Whether `extension` stands as loaded on `site`: disabled, so left as it
/// is, or, where its `init` read options, transients or its own tables,
/// changed in none of them.
fn fresh(extension: &Extension, site: &Arc<dyn Site>) -> bool {
    extension.disabled() || reads_fresh(&extension.init_reads, site)
}

/// Whether every read in `reads` still answers on `site` as it did in `init`.
fn reads_fresh(reads: &[InitRead], site: &Arc<dyn Site>) -> bool {
    reads.iter().all(|read| unchanged(read, site))
}

/// Whether `hook` is a deciding hook whose unrun callback refuses what it
/// decides (docs/EXTENSIONS.md, "A check that did not run", plus the REST
/// collection, item and comment filters and `user_has_cap`). Sign in
/// (`authenticate`, `wp_authenticate_user`, `wp_login_failed`, `login_errors`)
/// and `map_meta_cap` are left out on purpose so nobody is locked out.
fn deciding(hook: &str) -> bool {
    const EXACT: &[&str] = &[
        "user_registration_email",
        "register_post",
        "registration_errors",
        "lostpassword_user_data",
        "lostpassword_post",
        "lostpassword_errors",
        "pre_comment_on_post",
        "preprocess_comment",
        "pre_comment_approved",
        "comments_open",
        "pings_open",
        "comments_clauses",
        "comment_feed_where",
        "upload_mimes",
        "wp_check_filetype_and_ext",
        "wp_handle_upload_prefilter",
        "wp_handle_sideload_prefilter",
        "wp_handle_upload",
        "rest_authentication_errors",
        "rest_endpoints",
        "rest_pre_dispatch",
        "rest_request_before_callbacks",
        "rest_dispatch_request",
        "rest_preprocess_comment",
        "post_password_required",
        "pre_update_option",
        "user_has_cap",
        "get_usernumposts",
    ];
    const PREFIXES: &[&str] = &[
        "rest_pre_insert_",
        "rest_prepare_",
        "pre_update_option_",
        "sanitize_option_",
        "customize_sanitize_",
        "customize_validate_",
    ];
    EXACT.contains(&hook)
        || PREFIXES.iter().any(|prefix| {
            hook.strip_prefix(prefix)
                .is_some_and(|rest| !rest.is_empty())
        })
        || hook
            .strip_prefix("rest_")
            .and_then(|rest| rest.strip_suffix("_query"))
            .is_some_and(|rest| !rest.is_empty())
}

/// The deciding hooks `extension` attached in `init`, omitting
/// `rest_prepare_user` where the extension lacks `[users] profiles` (as
/// `told` skips it).
fn deciding_hooks(extension: &Extension) -> BTreeSet<String> {
    let profiles = extension.grants.users(false).is_ok();
    extension
        .hooks()
        .iter()
        .map(|hook| &hook.hook)
        .filter(|hook| deciding(hook) && (hook.as_str() != "rest_prepare_user" || profiles))
        .cloned()
        .collect()
}

/// Records `hooks` for `key` at version `now`: the first good start of that
/// version sets the set, and later ones of the same version only widen it so
/// a visitor's request cannot leave fewer hooks remembered.
fn remember(
    map: &mut BTreeMap<String, (Version, BTreeSet<String>)>,
    key: &str,
    now: &Version,
    hooks: BTreeSet<String>,
) {
    match map.get_mut(key) {
        Some((_, prev)) => prev.extend(hooks),
        None => {
            map.insert(key.to_string(), (now.clone(), hooks));
        }
    }
}

/// The deciding hooks to refuse when `init` fails: those remembered from the
/// last good start of this version, or, before it ever started well, the
/// deciding sensitive hooks its manifest was granted; none when empty.
fn failed_start(
    remembered: Option<&BTreeSet<String>>,
    grants: &Arc<Grants>,
) -> Option<Arc<FailedStart>> {
    let hooks = match remembered {
        Some(hooks) => hooks.clone(),
        None => grants
            .sensitive
            .iter()
            .filter(|hook| deciding(hook))
            .cloned()
            .collect(),
    };
    (!hooks.is_empty()).then(|| {
        Arc::new(FailedStart {
            grants: grants.clone(),
            hooks,
        })
    })
}

/// Turns a remembered failed-start record into an [`ActiveEntry`].
fn failed_entry(failed: &Option<Arc<FailedStart>>) -> ActiveEntry {
    failed
        .clone()
        .map_or(ActiveEntry::Absent, ActiveEntry::Failed)
}

/// Counts a fault in `init` (trap, timeout or memory), as callbacks count
/// theirs: toward disabling when the requester may manage plugins, otherwise
/// in `visitor-faults.txt` at most once a minute so the Plugins screen shows
/// it without letting visitors turn the plugin off. Answers whether the fault
/// itself is logged and whether it disabled the extension.
fn record_start_fault(
    prepared: &mut Prepared,
    site: &Arc<dyn Site>,
    id: &str,
    kind: Option<Kind>,
    reports: &mut Vec<Report>,
) -> (bool, bool) {
    let Some(kind) = kind else {
        return (true, false);
    };
    let counted = Counted {
        at: site.now(),
        kind,
        hook: "init".into(),
    };
    let (told, disabled, unrecorded) = if site.user_can("activate_plugins", &[]) {
        let (disabled, unrecorded) = prepared.count(counted);
        (true, disabled, unrecorded)
    } else {
        let (told, unrecorded) = prepared.count_visitor(counted);
        (told, false, unrecorded)
    };
    if let Some(unrecorded) = unrecorded {
        reports.push(loading(id, unrecorded));
    }
    (told, disabled)
}

/// Whether `site` answers `read` as it did in `init`.
fn unchanged(read: &InitRead, site: &Arc<dyn Site>) -> bool {
    match read {
        InitRead::Option(name, value) => site.get_option(name).as_ref() == Ok(value),
        InitRead::Transient(name, shared, value) => {
            site.peek_transient(name, *shared).as_ref() == Ok(value)
        }
        InitRead::Address(call, value) => site.context(call, &|_| false).as_ref() == Ok(value),
        InitRead::Writes(slug, count) => site.writes(slug) == *count,
    }
}

/// The hooks the cron fires to the active extensions: those their grants
/// name as actions (ADR 0017).
#[derive(Debug, Default)]
pub struct CronHooks(Vec<Grants>);

impl CronHooks {
    /// Whether an active extension answers the events of `hook`.
    pub fn answers(&self, hook: &str) -> bool {
        self.0.iter().any(|grants| grants.cron(hook).is_ok())
    }

    /// The recurrences the active extensions add to `wp_get_schedules()`
    /// (SDK 0.9), as the cron runner reads them, from the approved
    /// manifests without running a callback. A name two extensions both
    /// declare is left out for both, so neither can change the other's
    /// reschedules.
    pub fn schedules(&self) -> Vec<(String, i64)> {
        let all: Vec<_> = self.0.iter().flat_map(Grants::recurrences).collect();
        let once = |name: &String| all.iter().filter(|(other, _)| other == name).count() == 1;
        all.iter().filter(|(name, _)| once(name)).cloned().collect()
    }
}

/// Why an active theme installed without its approval is served with the
/// default theme in its place.
const UNAPPROVED: &str = "not approved: the site is served with Twenty Twenty-Five until the theme is activated on hs-admin's Themes screen";

/// Why an active theme that is not installed, its folder gone or its
/// parent with it, is served with the default theme in its place.
const GONE: &str = "not installed: the site is served with Twenty Twenty-Five";

/// Why an active theme whose fault record disables it (ADR 0022) is served
/// with the default theme in its place: activating it on hs-admin's Themes
/// screen forgets its faults and approves it again, which enables it.
const DISABLED: &str = "disabled after three faults within ten minutes: the site is served with Twenty Twenty-Five until the theme is activated on hs-admin's Themes screen, which enables it again";

/// A report of what loading the extension `id` met.
fn loading(id: &str, fault: Fault) -> Report {
    Report {
        extension: id.to_string(),
        hook: "load".into(),
        callback: None,
        fault,
    }
}

impl Runtime {
    /// The extensions installed in `plugins` and `themes`; nothing is read
    /// until a request names one.
    pub fn new(plugins: &Path, themes: &Path) -> Runtime {
        Runtime {
            plugins: plugins.to_path_buf(),
            themes: themes.to_path_buf(),
            host: OnceLock::new(),
            cache: Mutex::default(),
            upgraded: Mutex::default(),
            claims: Mutex::default(),
            constants: Arc::default(),
            private: Mutex::default(),
        }
    }

    /// The runtime with the constants configured for extensions, each read
    /// by an extension whose manifest names it.
    pub fn with_constants(self, constants: BTreeMap<String, String>) -> Runtime {
        let constants = Arc::new(constants);
        Runtime { constants, ..self }
    }

    /// The plugins folder, `hyscribe/plugins/`.
    pub fn plugins(&self) -> &Path {
        &self.plugins
    }

    /// The themes folder, `hyscribe/themes/`.
    pub fn themes(&self) -> &Path {
        &self.themes
    }

    /// The package of `installed` compiled, with the grants and limits
    /// `granted` gives it, its manifest's own grants declared beside them,
    /// its component read no larger than a package's entry, and the host it
    /// is of, made at the first load.
    fn prepare(
        &self,
        installed: &Installed,
        (grants, limits): (Grants, Limits),
    ) -> Result<(Prepared, &Host), Fault> {
        let manifest = &installed.manifest;
        let path = installed.folder.join(COMPONENT);
        let wasm = installed::read_at_most(&path, MAX_ENTRY);
        let wasm = wasm.map_err(|e| Fault::Refused(format!("{}: {e}", path.display())))?;
        let made = || {
            Host::new().map(|mut host| {
                host.constants = self.constants.clone();
                host
            })
        };
        let host = self.host.get_or_init(made).as_ref();
        host.map_err(Clone::clone).and_then(|host| {
            let package = Package {
                kind: manifest.kind,
                sdk: &manifest.sdk,
                slug: &manifest.id,
                wasm: &wasm,
                grants,
                limits,
                folder: &installed.folder,
            };
            let declared = manifest.grants.clone();
            let prepared = host.prepare_declared(package, declared);
            prepared.map(|mut prepared| {
                prepared.name = manifest.name.clone();
                (prepared, host)
            })
        })
    }

    /// The extension `key` names (a plugin file, or a theme's stylesheet
    /// and template with a `:`), reported as `id`, whose files stand at
    /// `now` and which `find` finds, as approved, loaded anew when its
    /// files changed, or an option its `init` read on `site` did, which are
    /// all a request reads while they do not. The second value is a fault
    /// met anew. `served` is given for a theme, which the default one stands
    /// in for: what to say of one not installed and of one not approved; a
    /// theme disabled after its faults (ADR 0022) leaves the set too. A stalled `init` alone runs again, the compiled package kept,
    /// after a wait that doubles: no load for a busy machine.
    fn active(
        &self,
        cache: &mut Cache,
        (key, id): (&str, &str),
        (now, site): (Option<Version>, &Arc<dyn Site>),
        (find, served): (&Find<'_>, Option<Missing>),
    ) -> (ActiveEntry, Vec<Report>) {
        let cached = cache.loaded.get(key);
        match cached.filter(|(seen, _)| now.as_ref() == Some(seen)) {
            // A theme disabled since, or an option its `init` read changed.
            Some((_, Kept::Loaded(Some(Ok(loaded)), _)))
                if served.is_some() && loaded.disabled() || !fresh(loaded, site) => {}
            Some((_, Kept::Loaded(loaded, _))) => {
                let entry = loaded
                    .clone()
                    .and_then(Result::ok)
                    .map_or(ActiveEntry::Absent, ActiveEntry::Running);
                return (entry, Vec::new());
            }
            Some((_, Kept::Failed { reads, failed, .. })) if reads_fresh(reads, site) => {
                return (failed_entry(failed), Vec::new());
            }
            Some((
                _,
                Kept::Stalled {
                    prepared,
                    from,
                    failed,
                    ..
                },
            )) if prepared.wall() < *from => {
                return (failed_entry(failed), Vec::new());
            }
            _ => {}
        }
        // A new version starts what is remembered anew.
        if cache
            .remembered
            .get(key)
            .is_some_and(|(seen, _)| now.as_ref() != Some(seen))
        {
            cache.remembered.remove(key);
        }
        let (prepared, wait) = match cache.loaded.remove(key) {
            Some((seen, Kept::Stalled { prepared, wait, .. })) if now.as_ref() == Some(&seen) => {
                (Some(Ok(prepared)), LONGEST.min(wait * 2))
            }
            Some((seen, Kept::Failed { prepared, .. })) if now.as_ref() == Some(&seen) => {
                (Some(Ok(prepared)), WAIT)
            }
            // Disabled after its faults: out of the set, its reason
            // reported once, the site served without it (ADR 0022).
            Some((seen, Kept::Loaded(Some(Ok(loaded)), _)))
                if served.is_some() && loaded.disabled() && now.as_ref() == Some(&seen) =>
            {
                (Some(Err(Fault::Disabled)), WAIT)
            }
            // An option its `init` read changed: its record goes on.
            Some((seen, Kept::Loaded(Some(Ok(loaded)), Some(mut prepared))))
                if now.as_ref() == Some(&seen) =>
            {
                prepared.record = loaded.record();
                prepared.visitors = loaded.visitors();
                (Some(Ok(prepared)), WAIT)
            }
            _ => {
                let prepared = match find() {
                    Err(fault) => Some(Err(fault)),
                    Ok(None) => served
                        .as_ref()
                        .and_then(|why| why.gone)
                        .map(|why| Err(Fault::Refused(why.into()))),
                    Ok(Some(found)) => match decisions::effective(&found) {
                        Ok(Some(granted)) => Some(
                            self.prepare(&found, granted)
                                .map(|(prepared, _)| Box::new(prepared)),
                        ),
                        Ok(None) => served
                            .as_ref()
                            .map(|why| Err(Fault::Refused(why.unapproved.into()))),
                        Err(why) => Some(Err(Fault::Refused(format!("{why}; {DECIDE}")))),
                    },
                };
                (prepared, WAIT)
            }
        };
        let mut reports = Vec::new();
        let (entry, kept) = match prepared {
            None => (ActiveEntry::Absent, Kept::Loaded(None, None)),
            Some(Err(fault)) => {
                reports.push(loading(id, fault.clone()));
                (ActiveEntry::Absent, Kept::Loaded(Some(Err(fault)), None))
            }
            Some(Ok(mut prepared)) => match prepared.start_with(Some(site)) {
                Ok(started) => {
                    let again = (!started.init_reads.is_empty()).then_some(prepared);
                    let started = Arc::new(started);
                    let kept = Kept::Loaded(Some(Ok(started.clone())), again);
                    (ActiveEntry::Running(started), kept)
                }
                Err(failed_run) => {
                    let kept_hooks = cache.remembered.get(key).map(|(_, hooks)| hooks);
                    let remembered = failed_start(kept_hooks, prepared.grants());
                    let entry = failed_entry(&remembered);
                    let kept = match failed_run.fault {
                        Fault::Stalled => {
                            reports.push(loading(id, Fault::Stalled));
                            Kept::Stalled {
                                from: prepared.wall() + wait,
                                prepared,
                                wait,
                                failed: remembered,
                            }
                        }
                        fault => {
                            let (told, disabled) = record_start_fault(
                                &mut prepared,
                                site,
                                id,
                                failed_run.kind,
                                &mut reports,
                            );
                            if told {
                                reports.push(loading(id, fault));
                            }
                            if disabled {
                                Kept::Loaded(Some(Err(Fault::Disabled)), None)
                            } else {
                                Kept::Failed {
                                    prepared,
                                    reads: failed_run.reads,
                                    failed: remembered,
                                }
                            }
                        }
                    };
                    (entry, kept)
                }
            },
        };
        if let Some(now) = now {
            if let ActiveEntry::Running(started) = &entry {
                remember(&mut cache.remembered, key, &now, deciding_hooks(started));
            }
            cache.loaded.insert(key.to_string(), (now, kept));
        }
        (entry, reports)
    }

    /// The id of the plugin claiming `file`, whatever its folder, and the
    /// plugins folder's stamp; none when none claims it.
    fn claimed(&self, file: &str) -> (Option<String>, Version) {
        let now = stats(&self.plugins, &["."]);
        let mut claims = self.claims.lock().unwrap_or_else(PoisonError::into_inner);
        if claims.0 != now {
            *claims = (now.clone(), installed::claims(&self.plugins));
        }
        (claims.1.get(file).cloned(), now)
    }

    /// The plugin standing in for `file`: its folder's files are its
    /// version, or the plugins folder's while none claims it.
    fn plugin(
        &self,
        cache: &mut Cache,
        file: &str,
        site: &Arc<dyn Site>,
    ) -> (ActiveEntry, Vec<Report>) {
        let (id, unclaimed) = self.claimed(file);
        let now = id
            .as_ref()
            .map_or(unclaimed, |id| version(&self.plugins.join(id)));
        let find = || Ok(installed::find(&self.plugins, file));
        let named = (file, id.as_deref().unwrap_or(file));
        self.active(cache, named, (Some(now), site), (&find, None))
    }

    /// The active theme's component, with its parent installed beside it
    /// when it is a child.
    fn theme(
        &self,
        cache: &mut Cache,
        theme: Active<'_>,
        site: &Arc<dyn Site>,
    ) -> (ActiveEntry, Vec<Report>) {
        let (stylesheet, template) = (theme.stylesheet, theme.template);
        let now = manifest::slug(stylesheet).then(|| {
            let mut now = version(&self.themes.join(stylesheet));
            let parent = manifest::slug(template).then(|| version(&self.themes.join(template)));
            now.extend(parent.into_iter().flatten());
            now
        });
        let find = || {
            let revoked = installed::parent_revoked(&self.themes, stylesheet, template);
            revoked.map_or_else(
                || Ok(installed::theme(&self.themes, stylesheet, template)),
                |why| {
                    Err(Fault::Revoked(format!(
                        "its parent theme {template}: {why}"
                    )))
                },
            )
        };
        let key = format!("{stylesheet}:{template}");
        // Only a theme with a name can be said to be gone or unapproved;
        // an unnamable stylesheet is answered without a word, as before.
        let served = now.is_some().then_some(Missing {
            gone: (!theme.built_in).then_some(GONE),
            unapproved: UNAPPROVED,
        });
        let (theme, mut reports) =
            self.active(cache, (&key, stylesheet), (now, site), (&find, served));
        // A theme its fault record disables is named with why, and with
        // how it is enabled again.
        for report in &mut reports {
            if matches!(report.fault, Fault::Disabled) {
                *report = loading(stylesheet, Fault::Refused(DISABLED.into()));
            }
        }
        (theme, reports)
    }

    /// The extensions active in a request, the plugin files `files` names
    /// (as `active_plugins` lists them) in their order, then the theme,
    /// each installed, approved and loading on `site`; with what failed to
    /// load since it last changed, for the log.
    fn set(
        &self,
        files: &[String],
        theme: Option<Active<'_>>,
        site: &Arc<dyn Site>,
    ) -> (Arc<Extensions>, Vec<Report>) {
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        let mut reports = Vec::new();
        let mut list = Vec::new();
        let mut failed = Vec::new();
        let plugins = files.iter().map(|file| self.plugin(&mut cache, file, site));
        let all: Vec<_> = plugins.collect();
        let theme = theme.map(|theme| self.theme(&mut cache, theme, site));
        for (entry, entry_reports) in all.into_iter().chain(theme) {
            match entry {
                ActiveEntry::Running(extension) => list.push(extension),
                ActiveEntry::Failed(start) => failed.push(start),
                ActiveEntry::Absent => {}
            }
            reports.extend(entry_reports);
        }
        let same = cache.set.as_ref().filter(|set| {
            let live = set
                .list
                .iter()
                .map(Arc::as_ptr)
                .eq(list.iter().map(Arc::as_ptr));
            let gone = set
                .failed
                .iter()
                .map(Arc::as_ptr)
                .eq(failed.iter().map(Arc::as_ptr));
            live && gone
        });
        let set = match same {
            Some(set) => set.clone(),
            None => {
                let mut set = Extensions::new(list);
                set.failed = failed;
                let set = Arc::new(set);
                cache.set = Some(set.clone());
                set
            }
        };
        (set, reports)
    }

    /// A request on `site` over the extensions active for `files` and the
    /// active `theme`; none when there are none.
    pub fn request(
        &self,
        files: &[String],
        theme: Option<Active<'_>>,
        site: Arc<dyn Site>,
    ) -> (Option<Request>, Vec<Report>) {
        let (set, reports) = self.set(files, theme, &site);
        // An extension in the set, or whose `init` failed, made the host.
        let host = self.host.get().and_then(|host| host.as_ref().ok());
        let host = host.filter(|_| !set.list.is_empty() || !set.failed.is_empty());
        (host.map(|host| Request::new(host, &set, site)), reports)
    }

    /// The request activating `installed`: the extensions active for
    /// `files` and, last, `installed`'s, loaded with the grants its approved
    /// items give; refused while it needs approving or a mandatory item is
    /// withheld.
    pub fn activating(
        &self,
        files: &[String],
        installed: &Installed,
        site: Arc<dyn Site>,
    ) -> Result<Request, Fault> {
        let granted = match decisions::effective(installed) {
            Ok(Some(granted)) => granted,
            Ok(None) => return Err(Fault::Refused("its permissions are not decided".into())),
            Err(why) => return Err(Fault::Refused(format!("{why}; {DECIDE}"))),
        };
        let (set, _) = self.set(files, None, &site);
        let request = self.with(
            (set.list.clone(), set.failed.clone()),
            Vec::new(),
            installed,
            granted,
            site,
        )?;
        // Activation starts what is remembered for this plugin anew.
        let file = installed.manifest.replaces.as_deref().unwrap_or_default();
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        cache.remembered.remove(file);
        cache.loaded.remove(file);
        Ok(request)
    }

    /// The request running the `uninstall` export of `installed`, which is
    /// inactive, alone, with the grants its approved items give, whatever
    /// its mandatory ones: the tables and roles its manifest declares it
    /// may drop and remove all the same (ADR 0032). The plugins active for
    /// `files` keep the indexes they declare too.
    pub fn uninstalling(
        &self,
        files: &[String],
        installed: &Installed,
        site: Arc<dyn Site>,
    ) -> Result<Request, Fault> {
        let manifest = &installed.manifest;
        let runs = decisions::runs(installed);
        let (kept, approved) = runs.unwrap_or_else(|| (manifest.clone(), BTreeSet::new()));
        let grants = items::effective(&kept, &approved);
        let others = installed::list(&self.plugins).into_iter();
        let active = |file: &String| files.contains(file);
        let others = others.filter(|other| other.manifest.replaces.as_ref().is_some_and(active));
        let others = others.map(|other| other.manifest.grants.database);
        let granted = (grants, manifest.limits);
        self.with(
            (Vec::new(), Vec::new()),
            others.collect(),
            installed,
            granted,
            site,
        )
    }

    /// A request over `list` and, last, `installed` loaded anew with
    /// `granted`, beside the tables of `others` and any failed starts.
    fn with(
        &self,
        (mut list, failed): (Vec<Arc<Extension>>, Vec<Arc<FailedStart>>),
        others: Vec<Tables>,
        installed: &Installed,
        granted: (Grants, Limits),
        site: Arc<dyn Site>,
    ) -> Result<Request, Fault> {
        let (prepared, host) = self.prepare(installed, granted)?;
        list.push(Arc::new(prepared.start(Some(&site))?));
        let mut set = Extensions::new(list);
        set.failed = failed;
        set.others = others;
        let set = Arc::new(set);
        Ok(Request::new(host, &set, site))
    }

    /// The comment types the plugins of `files` keep private (`[comments]
    /// private_types`), sorted and each once. They are a restriction, not a
    /// permission: they are left out of WordPress's comment answers for as
    /// long as the plugin is active, whether or not its items are approved.
    pub fn private_comment_types(&self, files: &[String]) -> Vec<String> {
        let mut seen = self.private.lock().unwrap_or_else(PoisonError::into_inner);
        let mut types = BTreeSet::new();
        for file in files {
            let Some(id) = self.claimed(file).0 else {
                continue;
            };
            let now = stats(&self.plugins.join(id), &[manifest::FILE]);
            let kept = match seen.get(file) {
                Some((was, kept)) if *was == now => kept.clone(),
                _ => {
                    let found = installed::find(&self.plugins, file);
                    let kept = found.map(|found| found.manifest.private_types);
                    let kept: Vec<String> = kept.unwrap_or_default().into_iter().collect();
                    seen.insert(file.clone(), (now, kept.clone()));
                    kept
                }
            };
            types.extend(kept);
        }
        types.into_iter().collect()
    }

    /// The cron hooks of the approved extensions of `files`, as their
    /// approved items grant them.
    pub fn cron_hooks(&self, files: &[String]) -> CronHooks {
        let found = files
            .iter()
            .filter_map(|file| installed::find(&self.plugins, file));
        let granted = found.filter_map(|found| decisions::effective(&found).ok().flatten());
        CronHooks(granted.map(|(grants, _)| grants).collect())
    }

    /// The approved extensions of `files` (SDK 0.7 or later) whose
    /// `upgraded.txt` names another version or none; one that does not read
    /// is reported, and one whose last attempt failed waits (`now` in Unix
    /// seconds). Unchanged files that needed nothing are not read again.
    pub fn upgrades(&self, files: &[String], now: u64) -> (Vec<Upgrade>, Vec<Report>) {
        let mut done = self.upgraded.lock().unwrap_or_else(PoisonError::into_inner);
        let (mut pending, mut reports) = (Vec::new(), Vec::new());
        for file in files {
            let Some(id) = self.claimed(file).0 else {
                continue;
            };
            let stamp = stats(&self.plugins.join(id), &STAMPED);
            let waits = |failed: &Option<upgrades::Failed>| {
                failed.as_ref().is_none_or(|failed| failed.waits(now))
            };
            if done
                .get(file)
                .is_some_and(|(seen, failed)| *seen == stamp && waits(failed))
            {
                continue;
            }
            let found = installed::find(&self.plugins, file).filter(|found| {
                found.approved && manifest::since(&found.manifest.sdk, manifest::DATABASE)
            });
            let previous = found.map(|found| (installed::upgraded(&found.folder), found));
            match previous {
                Some((Ok(previous), installed))
                    if previous.as_ref() != Some(&installed.manifest.version) =>
                {
                    let failed = &installed.failed_upgrade;
                    if failed.as_ref().is_some_and(|failed| failed.waits(now)) {
                        done.insert(file.clone(), (stamp, failed.clone()));
                        continue;
                    }
                    let previous = previous.unwrap_or_default();
                    let file = file.clone();
                    pending.push(Upgrade {
                        file,
                        installed,
                        previous,
                    });
                    continue;
                }
                Some((Err(why), installed)) => {
                    let id = &installed.manifest.id;
                    reports.push(loading(id, Fault::Refused(why)));
                }
                _ => {}
            }
            done.insert(file.clone(), (stamp, None));
        }
        (pending, reports)
    }

    /// Keeps why `upgrade` failed at `now`, for the Plugins screen, and makes
    /// the next attempt wait, in memory alone where the record cannot be
    /// written.
    pub fn upgrade_failed(&self, upgrade: &Upgrade, why: &str, now: u64) -> std::io::Result<()> {
        let Installed {
            manifest,
            folder,
            failed_upgrade,
            ..
        } = &upgrade.installed;
        let before = failed_upgrade.as_ref();
        let failed = upgrades::Failed::after(before, &manifest.version, why, now);
        let written = upgrades::write(folder, &failed);
        let mut done = self.upgraded.lock().unwrap_or_else(PoisonError::into_inner);
        done.insert(
            upgrade.file.clone(),
            (stats(folder, &STAMPED), Some(failed)),
        );
        written
    }
}

#[cfg(test)]
mod tests;
