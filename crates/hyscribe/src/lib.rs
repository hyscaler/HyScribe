// SPDX-License-Identifier: AGPL-3.0-or-later

//! The `hyscribe` command line. `main.rs` only gathers the process
//! arguments, environment and folder and calls [`run`], so every command is
//! testable in process.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::OsString;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::{Parser, Subcommand};
use hyscribe_auth::sessions::Sessions;
use hyscribe_config::{Config, ConfigError, Mode};
pub use hyscribe_ext::THREAD_STACK;
use hyscribe_ext::installed::Vouch;
use hyscribe_ext::manifest::Kind;
use hyscribe_service::{Paths, Spawn, Status};

/// Source code location, offered to every user as AGPL section 13 requires.
pub const SOURCE_URL: &str = "https://github.com/hyscaler/HyScribe";

/// How long `service start` waits for the server to listen.
pub const START_TIMEOUT: Duration = Duration::from_secs(30);
/// How long `service stop` waits after SIGTERM before SIGKILL.
pub const STOP_GRACE: Duration = Duration::from_secs(15);
/// Exit code of `service status` when nothing runs, as in LSB init scripts.
pub const EXIT_NOT_RUNNING: u8 = 3;

#[derive(Debug, Parser)]
#[command(name = "hyscribe", about = "Rust drop-in replacement for WordPress")]
struct Cli {
    /// With no command, `start`.
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Print the version, license and source location.
    Version,
    /// Run the server in the foreground.
    Start,
    /// Write .env in the terminal: read an existing site's wp-config.php,
    /// check the database and choose the mode and the network.
    Setup,
    /// Run the server as a background service.
    Service {
        #[command(subcommand)]
        command: ServiceCommand,
    },
    /// Inspect configuration.
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
    /// Plugins: HyScribe extensions packaged as `.hyx` files.
    Plugin {
        #[command(subcommand)]
        command: PluginCommand,
    },
    /// WP-Cron, for `DISABLE_WP_CRON` sites whose system cron runs it.
    Cron {
        #[command(subcommand)]
        command: CronCommand,
    },
    /// Create a new site in an empty database from `.env` and the
    /// environment, with no browser: the site's title, the first
    /// administrator and the address, as the setup wizard installs one.
    /// Meant as a platform's deploy command, run before traffic.
    Install {
        /// Do nothing, and exit 0, when the database already holds a
        /// WordPress install.
        #[arg(long)]
        if_missing: bool,
    },
    /// Upgrade the database from WordPress 7.0 or 7.1's version to 7.2's, as
    /// hs-admin's Database Update Required screen does. Afterwards PHP
    /// WordPress must be 7.2 or later to serve the site.
    Upgrade,
    /// The object cache of database reads (ADR 0026).
    Cache {
        #[command(subcommand)]
        command: CacheCommand,
    },
    /// Where uploads are kept (ADR 0029).
    Storage {
        #[command(subcommand)]
        command: StorageCommand,
    },
    /// Replace an address in the core tables, as `wp search-replace` does,
    /// for a site that moves to a new domain or to https: the content, meta,
    /// options, widgets, menus and links, serialized values included. It
    /// lists what it would change unless given `--apply`, and makes no
    /// backup: dump the database first.
    SearchReplace {
        /// The address, or text, to find.
        old: String,
        /// What replaces it.
        new: String,
        /// Write the changes; without it nothing is written.
        #[arg(long)]
        apply: bool,
        /// Only these tables, with or without the prefix, comma separated:
        /// core ones, or a plugin's, which is searched only when named here.
        #[arg(long, value_delimiter = ',')]
        tables: Vec<String>,
        /// Leave these columns alone, comma separated.
        #[arg(long, value_delimiter = ',')]
        skip_columns: Vec<String>,
        /// Also replace in the posts' `guid`, which WordPress says never to
        /// change.
        #[arg(long)]
        include_guid: bool,
    },
    /// Themes installed from `.hyx` packages: install and delete. The
    /// themes built into the binary take no part in these.
    Theme {
        #[command(subcommand)]
        command: ThemeCommand,
    },
}

#[derive(Debug, Subcommand)]
enum PluginCommand {
    /// Install a `.hyx` package into plugins/<slug>/, replacing an older
    /// one; activate it from the Plugins screen. A local file's signature,
    /// `<file>.minisig`, must verify against the registry's key list kept
    /// in registry/ or a key in `EXTENSION_TRUSTED_KEYS`; a name is installed
    /// from the hosted registry at `EXTENSION_REGISTRY`.
    Install {
        /// A package's path (ending in .hyx or holding a /), or a plugin's
        /// name in the hosted registry, <name>[@<version>].
        target: String,
        /// A local file: install it without a signature this site trusts.
        #[arg(long)]
        unsigned: bool,
        #[command(flatten)]
        allow: AllowArgs,
        /// From the registry: replace a plugin installed from a local file.
        #[arg(long)]
        replace_local: bool,
    },
    /// Update plugins installed from the hosted registry, or list the
    /// updates it offers.
    #[command(group(clap::ArgGroup::new("which").required(true).args(["ids", "check", "all"])))]
    Update {
        /// The plugins' ids.
        ids: Vec<String>,
        /// List the updates and revocations, install nothing.
        #[arg(long)]
        check: bool,
        /// Every plugin installed from the registry.
        #[arg(long)]
        all: bool,
        #[command(flatten)]
        allow: AllowArgs,
    },
    /// List an installed plugin's permissions, each approved, refused or
    /// pending and whether it requires it, or decide them (ADR 0032). Each
    /// hook an update added is a permission of its own.
    Grants {
        /// The plugin's id, its folder's name in plugins/.
        id: String,
        #[command(flatten)]
        asked: Granting,
    },
    /// Delete an installed plugin's folder and kept packages; an active
    /// one is refused (deactivate it from the Plugins screen first). Its
    /// uninstall runs first, which may drop its own database tables.
    Delete {
        /// The plugin's id, its folder's name in plugins/.
        id: String,
        /// Keep its data: do not run its uninstall.
        #[arg(long)]
        keep_data: bool,
    },
}

#[derive(Debug, Subcommand)]
enum ThemeCommand {
    /// Install a `.hyx` theme package into themes/<id>/, replacing an older
    /// one; activate it from the Themes screen. Its signature,
    /// `<file>.minisig`, must verify against the registry's key list kept
    /// in registry/ or a key in `EXTENSION_TRUSTED_KEYS`. A theme is never
    /// fetched from the hosted registry, and installing one never activates
    /// it.
    Install {
        /// A package's path (ending in .hyx or holding a /).
        target: String,
        /// Install it without a signature this site trusts.
        #[arg(long)]
        unsigned: bool,
    },
    /// List an installed theme's permissions, each approved, refused or
    /// pending and whether it requires it, or decide them, as `hyscribe
    /// plugin grants` does a plugin's (ADR 0032).
    Grants {
        /// The theme's id, its folder's name in themes/.
        id: String,
        #[command(flatten)]
        asked: Granting,
    },
    /// Delete an installed theme package's folder and kept packages; the
    /// active theme and its parent are refused (switch to another theme on
    /// the Themes screen first). Nothing of the database is written.
    Delete {
        /// The theme's id, its folder's name in themes/.
        id: String,
    },
}

/// What installing from the registry may do beyond the default.
#[derive(Debug, clap::Args)]
struct AllowArgs {
    /// From the registry: install a version older than the installed one.
    #[arg(long)]
    downgrade: bool,
    /// From the registry: install a version that requires permissions not
    /// approved; it runs again once they are. Nothing is approved by it: any
    /// other new permission or hook waits, and never stops an update.
    #[arg(long)]
    allow_new_grants: bool,
}

impl AllowArgs {
    fn allow(&self, replace_local: bool) -> hyscribe_registry::install::Allow {
        hyscribe_registry::install::Allow {
            downgrade: self.downgrade,
            new_grants: self.allow_new_grants,
            replace_local,
        }
    }
}

/// Which plugins `update` works on; clap allows one of the three.
fn which(check: bool, all: bool, ids: &[String]) -> hyscribe_registry::install::Update<'_> {
    use hyscribe_registry::install::Update;
    if check {
        Update::Check
    } else if all {
        Update::All
    } else {
        Update::Ids(ids)
    }
}

#[derive(Debug, Subcommand)]
enum CronCommand {
    /// Run the due events of the hooks HyScribe runs once, as
    /// wp-cron.php does, then exit.
    Run,
}

#[derive(Debug, Subcommand)]
enum CacheCommand {
    /// Empty the running service's object cache, after the database was
    /// changed without HyScribe (WP-CLI, SQL): it does so on its next read.
    Flush,
}

#[derive(Debug, Subcommand)]
enum StorageCommand {
    /// Try the credentials and the bucket: put, read, list and delete a
    /// probe object, and ask the public URL for it. Prints no secret.
    Check,
    /// Put the files of the uploads folder the bucket lacks, or holds at
    /// another size, so a run that stopped goes on where it did.
    Push {
        /// Say what would be put and change nothing.
        #[arg(long)]
        dry_run: bool,
        /// Read each file back from the bucket and delete the local file
        /// once the bytes match.
        #[arg(long)]
        delete_local: bool,
        /// Files worked on at once.
        #[arg(long, default_value_t = 4)]
        jobs: usize,
    },
    /// Write the files of the bucket the uploads folder lacks.
    Pull {
        /// Say what would be written and change nothing.
        #[arg(long)]
        dry_run: bool,
        /// Files worked on at once.
        #[arg(long, default_value_t = 4)]
        jobs: usize,
    },
    /// Read both sides and report the files in one only, or at another
    /// size, or with other bytes; exits 1 on any difference.
    Verify {
        /// Files worked on at once.
        #[arg(long, default_value_t = 4)]
        jobs: usize,
    },
}

#[derive(Debug, Subcommand)]
enum ConfigCommand {
    /// Load .env and the environment, and report problems without starting.
    Check {
        /// Folder holding .env. Defaults to the installation's folder.
        #[arg(long)]
        dir: Option<PathBuf>,
    },
}

#[derive(Debug, Subcommand)]
enum ServiceCommand {
    /// Start the server in the background.
    Start,
    /// Stop the server: SIGTERM, then SIGKILL after a grace period.
    Stop,
    /// Stop, then start.
    Restart,
    /// Show whether the server runs and its last log line. Exits with 3
    /// when it does not run.
    Status,
    /// Print the last log lines.
    Log {
        /// How many lines.
        #[arg(short = 'n', long, default_value_t = 20)]
        lines: usize,
        /// Keep printing new lines until the server stops.
        #[arg(short, long)]
        follow: bool,
    },
}

/// Standard input's terminal: its file descriptor.
#[cfg(unix)]
pub type Tty<'a> = std::os::fd::BorrowedFd<'a>;
/// Standard input's console: its handle.
#[cfg(windows)]
pub type Tty<'a> = std::os::windows::io::BorrowedHandle<'a>;

/// What the process needs from the outside world.
pub struct Context<'a> {
    /// Command line arguments, including the program name.
    pub args: Vec<OsString>,
    /// Environment variables that are valid UTF-8.
    pub env: HashMap<String, String>,
    /// The folder holding the binary, the installation's unless
    /// `HYSCRIBE_HOME` names another.
    pub home: PathBuf,
    /// The effective user id.
    pub euid: u32,
    /// The program `service start` runs in the background, and its
    /// arguments: this binary and `start`.
    pub server: (PathBuf, Vec<OsString>),
    /// Standard input, which answers the setup wizard.
    pub input: &'a mut dyn BufRead,
    /// Standard input's terminal, if it is one: the wizard turns its echo
    /// off for passwords.
    pub terminal: Option<Tty<'a>>,
    /// Whether standard output is a terminal, which may be shown the setup
    /// secret.
    pub screen: bool,
    /// Standard output.
    pub out: &'a mut dyn Write,
    /// Standard error.
    pub err: &'a mut dyn Write,
}

/// Runs one command and returns the process exit code.
pub fn run(ctx: Context<'_>) -> u8 {
    let Context {
        args,
        env,
        home,
        euid,
        server,
        input,
        terminal,
        screen,
        out,
        err: err_out,
    } = ctx;
    let cli = match Cli::try_parse_from(&args) {
        Ok(cli) => cli,
        Err(err) => {
            let stream = if err.use_stderr() { err_out } else { out };
            // Nothing useful can be done if the terminal is gone.
            let _ = write!(stream, "{}", err.render());
            return u8::try_from(err.exit_code()).unwrap_or(2);
        }
    };
    let home = match installation(&env, home) {
        Ok(home) => home,
        Err(message) => {
            let _ = writeln!(err_out, "error: {message}");
            return 1;
        }
    };
    let site = Site {
        paths: Paths::new(&home),
        env: &env,
        euid,
        server: &server,
        screen,
    };
    let mut term = setup::Terminal {
        input,
        out: &mut *out,
        tty: terminal,
    };
    let result = match cli.command.unwrap_or(Command::Start) {
        Command::Version => Ok(Reply::text(version())),
        Command::Config {
            command: ConfigCommand::Check { dir },
        } => config_check(dir.as_ref().unwrap_or(&home), &env).map(Reply::text),
        Command::Start => serve(&site, &mut term),
        // The `.env` it writes would be root's, which no server may run as.
        Command::Setup => {
            refuse_root(euid).and_then(|()| setup::command(&home, &mut term).map(Reply::text))
        }
        Command::Service { command } => service(command, &site, &mut term),
        Command::Plugin {
            command:
                PluginCommand::Install {
                    target,
                    unsigned,
                    allow,
                    replace_local,
                },
        } => refuse_root(euid).and_then(|()| {
            let before = hyscribe_ext::installed::granted_tables(&home.join("plugins"));
            let installed = if registry::is_file(&target) {
                install_plugin(&home, &env, Path::new(&target), unsigned).map(Reply::text)
            } else {
                let asked = registry::Asked::Install(&target);
                registry::command(&home, &env, &outbound(), asked, allow.allow(replace_local))
            };
            settle_accounts(&home, &env, &before);
            installed
        }),
        Command::Plugin {
            command:
                PluginCommand::Update {
                    ids,
                    check,
                    all,
                    allow,
                },
        } => refuse_root(euid).and_then(|()| {
            let before = hyscribe_ext::installed::granted_tables(&home.join("plugins"));
            let asked = registry::Asked::Update(which(check, all, &ids));
            let updated = registry::command(&home, &env, &outbound(), asked, allow.allow(false));
            settle_accounts(&home, &env, &before);
            updated
        }),
        Command::Plugin {
            command: PluginCommand::Grants { id, asked },
        } => refuse_root(euid).and_then(|()| {
            let before = hyscribe_ext::installed::granted_tables(&home.join("plugins"));
            let decided = grants((&home.join("plugins"), Kind::Plugin), &id, &asked);
            settle_accounts(&home, &env, &before);
            decided.map(Reply::text)
        }),
        Command::Plugin {
            command: PluginCommand::Delete { id, keep_data },
        } => refuse_root(euid)
            .and_then(|()| delete_plugin(&home, &env, &id, keep_data))
            .map(Reply::text),
        Command::Theme {
            command: ThemeCommand::Install { target, unsigned },
        } => refuse_root(euid)
            .and_then(|()| install_theme(&home, &env, Path::new(&target), unsigned))
            .map(Reply::text),
        Command::Theme {
            command: ThemeCommand::Grants { id, asked },
        } => refuse_root(euid)
            .and_then(|()| grants((&home.join("themes"), Kind::Theme), &id, &asked))
            .map(Reply::text),
        Command::Theme {
            command: ThemeCommand::Delete { id },
        } => refuse_root(euid)
            .and_then(|()| delete_theme(&home, &env, &id))
            .map(Reply::text),
        Command::SearchReplace {
            old,
            new,
            apply,
            tables,
            skip_columns,
            include_guid,
        } => refuse_root(euid)
            .and_then(|()| configured(&home, &env))
            .and_then(|config| {
                let args = search_replace::Args {
                    old,
                    new,
                    apply,
                    tables,
                    skip_columns,
                    include_guid,
                };
                search_replace::run(&config, &args)
            })
            .map(Reply::text),
        Command::Cron {
            command: CronCommand::Run,
        } => refuse_root(euid)
            .and_then(|()| configured(&home, &env))
            .and_then(|config| cron::run(&config, &home, &mut *term.out))
            .map(Reply::text),
        Command::Install { if_missing } => refuse_root(euid)
            .and_then(|()| install_site::run(&home, &env, if_missing, setup::now()))
            .map(Reply::text),
        Command::Upgrade => refuse_root(euid)
            .and_then(|()| configured(&home, &env))
            .and_then(|config| upgrade::run(&config))
            .map(Reply::text),
        Command::Storage { command } => refuse_root(euid)
            .and_then(|()| configured(&home, &env))
            .and_then(|config| {
                let dir = uploads_dir(&config, &home);
                storage::run(&config, &dir, &command, signed::now())
            }),
        Command::Cache {
            command: CacheCommand::Flush,
        } => refuse_root(euid)
            .and_then(|()| configured(&home, &env))
            .map(|config| {
                hyscribe_db::cache::flush(&config.database);
                Reply::text("The service's object cache is emptied on its next read.\n".into())
            }),
    };
    let written = result.and_then(|reply| {
        out.write_all(reply.text.as_bytes())
            .map(|()| reply.code)
            .map_err(|err| err.to_string())
    });
    match written {
        Ok(code) => code,
        Err(message) => {
            let _ = writeln!(err_out, "error: {message}");
            1
        }
    }
}

/// The installation's folder: `HYSCRIBE_HOME` when it is set, as the
/// container image sets it, else the binary's own (ADR 0005).
fn installation(env: &HashMap<String, String>, binary: PathBuf) -> Result<PathBuf, String> {
    let Some(dir) = env.get("HYSCRIBE_HOME").filter(|dir| !dir.is_empty()) else {
        return Ok(binary);
    };
    let found = Path::new(dir)
        .is_absolute()
        .then(|| std::fs::canonicalize(dir));
    match found {
        Some(Ok(path)) if path.is_dir() => Ok(path),
        _ => Err(format!(
            "HYSCRIBE_HOME is {dir}: it must be the absolute path of an existing folder"
        )),
    }
}

/// Who signed a package, their key and the signature itself.
type Voucher = (
    hyscribe_ext::origin::Signer,
    hyscribe_ext::signature::PublicKey,
    Vec<u8>,
);

/// The bytes of a local `.hyx` package (no larger than a package may be)
/// and what vouches for it (ADR 0024): its signature beside it, verified
/// against the keys this site trusts, or nothing, which only the
/// operator's `--unsigned` lets through, with the words that tell an
/// operator which of the two it is. One code for a plugin and a theme.
fn read_vouched(
    home: &Path,
    env: &HashMap<String, String>,
    file: &Path,
    unsigned: bool,
) -> Result<(Vec<u8>, Option<Voucher>, String), String> {
    let read = hyscribe_ext::installed::read_at_most(file, hyscribe_ext::hyx::MAX_TOTAL);
    let bytes = read.map_err(|err| format!("cannot read {}: {err}", file.display()))?;
    let mut path = file.as_os_str().to_owned();
    path.push(".minisig");
    match signed::vouched(home, env, &bytes, Path::new(&path), signed::now()) {
        Ok((signer, key, signature)) => {
            let how = signed::told(signer, &key);
            Ok((bytes, Some((signer, key, signature)), how))
        }
        Err(why) if unsigned => Ok((bytes, None, format!("unsigned ({why})"))),
        Err(why) => Err(format!(
            "{why}; a package without a signature this site trusts installs only with --unsigned"
        )),
    }
}

/// What vouches for a package read by [`read_vouched`].
fn vouch_of(signer: &Option<Voucher>) -> Vouch<'_> {
    match signer {
        Some((signer, key, signature)) => Vouch::Signed(*signer, key, signature),
        None => Vouch::Unsigned,
    }
}

/// `hyscribe plugin install <file>`: the package read (no larger than a
/// package may be), vouched for by its signature beside it or the
/// operator's `--unsigned` (ADR 0024), checked, its component loaded once,
/// then unpacked into `plugins/` and kept in `packages/` (MVP 11.3).
fn install_plugin(
    home: &Path,
    env: &HashMap<String, String>,
    file: &Path,
    unsigned: bool,
) -> Result<String, String> {
    let (bytes, signer, how) = read_vouched(home, env, file, unsigned)?;
    let folders = (home.join("plugins"), home.join("packages"));
    let before = hyscribe_ext::installed::list(&folders.0);
    let manifest =
        hyscribe_ext::installed::install((&folders.0, &folders.1), &bytes, vouch_of(&signer))?;
    let asked = hyscribe_ext::items::of(&manifest);
    let waiting = waiting((&folders.0, Kind::Plugin), &manifest);
    let before = before
        .into_iter()
        .find(|found| found.manifest.id == manifest.id);
    let newer = before.map(|found| found.manifest.version);
    let newer = newer.filter(|version| numbers(version) > numbers(&manifest.version));
    let warning = newer.map_or(String::new(), |version| {
        format!(
            "Warning: {} is older than {version}, which it replaced.\n",
            manifest.version
        )
    });
    Ok(format!(
        "{warning}Installed {} {} into plugins/{}/, standing in for {}, {how}.\nIt asks for:\n{}{waiting}Decide its permissions with `hyscribe plugin grants {}` or on its Permissions screen, and activate it from the Plugins screen.\n",
        manifest.name,
        manifest.version,
        manifest.id,
        manifest.replaces.as_deref().unwrap_or_default(),
        hyscribe_registry::install::item_lines(&manifest, &asked),
        manifest.id,
    ))
}

/// The permissions the installed `manifest` has not had decided, a line each,
/// where others were: what an update leaves undecided.
fn waiting((folder, kind): (&Path, Kind), manifest: &hyscribe_ext::Manifest) -> String {
    use hyscribe_ext::decisions::{self, State};
    let found = hyscribe_ext::installed::read(folder, &manifest.id, kind);
    let found = found.filter(|found| !matches!(decisions::effective(found), Ok(None)));
    let states = found.map(|found| decisions::states(&found).0);
    let states = states.unwrap_or_default().into_iter();
    let pending = states.filter(|(_, state)| *state == State::Pending);
    let pending: BTreeSet<String> = pending.map(|(item, _)| item).collect();
    if pending.is_empty() {
        return String::new();
    }
    format!(
        "Of these {} permission(s) are not decided yet, and withheld until they are:\n{}",
        pending.len(),
        hyscribe_registry::install::item_lines(manifest, &pending)
    )
}

/// The dotted numbers a version starts with, without trailing zeros, so
/// that two versions compare by them; a suffix such as `-rc1` is not compared.
fn numbers(version: &str) -> Vec<u64> {
    let end = version.find(|c: char| !c.is_ascii_digit() && c != '.');
    let release = version.split_at(end.unwrap_or(version.len())).0;
    let parts = release.split('.').map(|part| part.parse().unwrap_or(0));
    let mut numbers: Vec<u64> = parts.collect();
    while numbers.last() == Some(&0) {
        numbers.pop();
    }
    numbers
}

/// What `hyscribe plugin grants` and `hyscribe theme grants` ask to decide.
#[derive(Debug, Default, clap::Args)]
struct Granting {
    /// Approve these permissions; `<list>:*` names every one of a list.
    #[arg(long, num_args = 1..)]
    approve: Vec<String>,
    /// Refuse these permissions; one it requires cannot be refused.
    #[arg(long, num_args = 1..)]
    refuse: Vec<String>,
    /// Approve every pending permission not named by --refuse.
    #[arg(long, conflicts_with = "refuse_optional")]
    approve_all: bool,
    /// Refuse every pending permission it does not require and that
    /// --approve does not name, and approve those it requires.
    #[arg(long)]
    refuse_optional: bool,
}

/// `names`, each `<list>:*` taken as every item of `all` in that list.
fn expanded(names: &[String], all: &BTreeSet<String>) -> BTreeSet<String> {
    let mut items = BTreeSet::new();
    for name in names {
        match name.strip_suffix(":*") {
            Some(list) => items.extend(
                all.iter()
                    .filter(|item| item.split_once(':').is_some_and(|(key, _)| key == list))
                    .cloned(),
            ),
            None => {
                items.insert(name.clone());
            }
        }
    }
    items
}

/// `hyscribe plugin grants <id>` and `hyscribe theme grants <id>`.
fn grants(at: (&Path, Kind), id: &str, asked: &Granting) -> Result<String, String> {
    let found = hyscribe_ext::installed::read(at.0, id, at.1);
    let found = found.ok_or_else(|| format!("{id} is not an installed {}", at.1.word()))?;
    granted(at, &found, asked)
}

/// The items of `found`, read from `folder`, decided as asked by the
/// operator (user 0), then each listed with where it stands. Decided only
/// while the manifest is the one listed: nothing when another came in since.
fn granted(
    (folder, kind): (&Path, Kind),
    found: &hyscribe_ext::installed::Installed,
    asked: &Granting,
) -> Result<String, String> {
    use hyscribe_ext::decisions::{self, State};
    let id = &found.manifest.id;
    let mandatory = hyscribe_ext::items::mandatory(&found.manifest);
    let (states, _) = decisions::states(found);
    let all = states.keys().cloned().collect();
    let pending: BTreeSet<String> = states
        .iter()
        .filter(|(_, state)| **state == State::Pending)
        .map(|(item, _)| item.clone())
        .collect();
    // `templates.pages:<option>=<page ID>` approves the option for that
    // page: the operator names it, as the Permissions screen shows it.
    let mut pages = BTreeMap::new();
    let mut named = Vec::new();
    for name in &asked.approve {
        match name.split_once('=') {
            Some((item, page)) if item.starts_with(decisions::PAGES) => {
                let id = decisions::page_of(Some(page.as_bytes()));
                if id == 0 {
                    return Err(format!("{page} is not a page ID"));
                }
                pages.insert(item.to_owned(), id);
                named.push(item.to_owned());
            }
            _ => named.push(name.clone()),
        }
    }
    let mut approve = expanded(&named, &all);
    let mut refuse = expanded(&asked.refuse, &all);
    let open = &(&pending - &approve) - &refuse;
    if asked.approve_all {
        approve.extend(open.iter().cloned());
    }
    if asked.refuse_optional {
        approve.extend(open.intersection(&mandatory).cloned());
        refuse.extend(open.difference(&mandatory).cloned());
    }
    let mut text = String::new();
    if !approve.is_empty() || !refuse.is_empty() {
        let deciding = decisions::Asked {
            approve: &approve,
            refuse: &refuse,
            seen: Some(&found.sha256),
            user: 0,
            at: decisions::now(),
        };
        decisions::decide_pages((folder, kind), id, deciding, &pages)?;
        text.push_str(&format!(
            "Decided {} permission(s) of {id}; a running site uses them from its next request, and its database tables from its next start or activation.\n",
            approve.len() + refuse.len()
        ));
    }
    // Its folder read anew: the decisions just written.
    let (states, unread) = decisions::states(found);
    if let Some(why) = unread {
        text.push_str(&format!("{why}: every permission counts as refused.\n"));
        let hooks = states.contains_key(hyscribe_ext::items::HOOKS);
        text.extend(hooks.then_some("Approving hooks approves every hook and shortcode of this version, those refused or left undecided before among them.\n"));
    }
    let bound = decisions::bound(found);
    for (item, state) in &states {
        let page = item
            .strip_prefix(decisions::PAGES)
            .and_then(|option| bound.get(option));
        let state = match (state, page) {
            (State::Approved, Some(page)) => format!("approved for page {page}"),
            (State::Approved, None) => "approved".to_string(),
            (State::Refused, _) => "refused".to_string(),
            (State::Pending, _) => "pending".to_string(),
        };
        let (heading, words) =
            hyscribe_ext::items::described(&found.manifest, item).unwrap_or_default();
        let required = if mandatory.contains(item) {
            ", required"
        } else {
            ""
        };
        text.push_str(&format!(
            "{state:<8} {item}{required}: {heading}, {words}\n"
        ));
        for warning in hyscribe_ext::items::warnings(item) {
            text.push_str(&format!("         Warning: {warning}\n"));
        }
    }
    // The hosts the operator named, which the manifest does not list.
    for (item, decided) in decisions::named_hosts(found) {
        let state = match decided.decision {
            decisions::Decision::Approve => "approved",
            decisions::Decision::Refuse => "refused",
        };
        text.push_str(&format!(
            "{state:<8} {item}: {}, {}\n",
            hyscribe_ext::items::owner_heading(&item),
            hyscribe_ext::items::owner_host(&found.manifest, &item).unwrap_or_default()
        ));
    }
    // An earlier SDK's scripts on admin screens, which it never asks for.
    if let Some(note) = hyscribe_ext::items::admin_scripts_note(&found.manifest) {
        text.push_str(&format!(
            "Allowed without asking, as its SDK is older: {note}\n"
        ));
    }
    match hyscribe_ext::decisions::effective(found) {
        Err(why) => text.push_str(&format!("It does not run: {why}.\n")),
        Ok(None) => text.push_str("It does not run until its permissions are decided.\n"),
        Ok(Some(_)) => {}
    }
    Ok(text)
}

/// `hyscribe theme install <file>`: the same read and the same signature
/// rule as [`install_plugin`] (ADR 0024), for a theme package: it goes
/// into `themes/<id>/` and its kept package into `packages/themes/`, and
/// it never takes the id of a theme built into the binary. A theme is
/// never fetched from the hosted registry, and installing one never
/// activates it: the Themes screen does.
fn install_theme(
    home: &Path,
    env: &HashMap<String, String>,
    file: &Path,
    unsigned: bool,
) -> Result<String, String> {
    let (bytes, signer, how) = read_vouched(home, env, file, unsigned)?;
    let folders = (home.join("themes"), home.join("packages"));
    let built_in: Vec<&str> = hyscribe_render::theme::slugs().collect();
    let manifest = hyscribe_ext::installed::install_theme(
        (&folders.0, &folders.1),
        &bytes,
        vouch_of(&signer),
        &built_in,
    )?;
    let mut text = format!(
        "Installed theme {} {} into themes/{}/, {how}.\nIt asks for:\n",
        manifest.id, manifest.version, manifest.id
    );
    for line in hyscribe_registry::install::asks(&manifest) {
        text.push_str(&format!("  {line}\n"));
    }
    let waiting = waiting((&folders.0, Kind::Theme), &manifest);
    text.push_str(&match waiting.is_empty() {
        true => "Activate it from the Themes screen, which approves what it asks for.\n".into(),
        false => format!(
            "{waiting}Decide them with `hyscribe theme grants {}` or on its Permissions screen.\n",
            manifest.id
        ),
    });
    Ok(text)
}

/// `hyscribe plugin delete <id>`: `plugins/<id>/` and the plugin's kept
/// packages removed unless `active_plugins` names one of its files. PHP's
/// `delete_plugins()` writes only for the PHP plugin's own files (its
/// `uninstall_plugins` entry and update transient), which stay as the
/// extension is not them. An extension of SDK 0.7 or later runs its
/// `uninstall` first, where `uninstall.php` runs in PHP, unless `keep_data`;
/// one that fails stops the deletion (ADR 0025).
fn delete_plugin(
    home: &Path,
    env: &HashMap<String, String>,
    id: &str,
    keep_data: bool,
) -> Result<String, String> {
    let folders = (home.join("plugins"), home.join("packages"));
    // No activation comes between the look at `active_plugins`, the
    // uninstall and the removal.
    let _held = hyscribe_ext::installed::lock_activation(&folders.0)?;
    let installed = hyscribe_ext::installed::list(&folders.0);
    let installed = installed.into_iter().find(|found| found.manifest.id == id);
    let schema = |found: &&hyscribe_ext::installed::Installed| {
        hyscribe_ext::manifest::since(&found.manifest.sdk, hyscribe_ext::manifest::DATABASE)
    };
    let active = || configured(home, env).and_then(|config| active_plugins(&config));
    if let Some(found) = installed.as_ref().filter(schema) {
        let config = configured(home, env)?;
        let named = active_plugins(&config)?;
        if hyscribe_ext::installed::names_plugin(&folders.0, id, &named) {
            return Err(format!(
                "{id} is active: deactivate it from the Plugins screen first; nothing was changed"
            ));
        }
        if !keep_data {
            uninstall(&config, home, found, &named)?;
        }
        drop_account(&config, id)?;
    }
    let had = folders.0.join(id).symlink_metadata().is_ok();
    let deleted = hyscribe_ext::installed::delete((&folders.0, &folders.1), id, &active)?;
    Ok(deletion("plugins", id, had, deleted.len()))
}

/// `hyscribe theme delete <id>`: `themes/<id>/` and the theme's kept
/// packages under `packages/themes/` removed, unless the options
/// `stylesheet` and `template` name it as the active theme or its parent.
/// A theme has no uninstall and neither command writes the database.
fn delete_theme(home: &Path, env: &HashMap<String, String>, id: &str) -> Result<String, String> {
    let folders = (home.join("themes"), home.join("packages"));
    let active = || configured(home, env).and_then(|config| active_theme(&config));
    let had = folders.0.join(id).symlink_metadata().is_ok();
    let deleted = hyscribe_ext::installed::delete_theme((&folders.0, &folders.1), id, &active)?;
    Ok(deletion("themes", id, had, deleted.len()))
}

/// What a delete answers: the folder `<kind>/<id>/` only where it was there,
/// else the leftovers of an interrupted install and the kept packages.
fn deletion(kind: &str, id: &str, had_folder: bool, packages: usize) -> String {
    match had_folder {
        true => format!("Deleted {kind}/{id}/ and {packages} kept package(s).\n"),
        false => format!("There was no {kind}/{id}/; removed {packages} kept package(s).\n"),
    }
}

/// A runtime whose threads have the stack extensions' calls need.
fn runtime() -> std::io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_stack_size(THREAD_STACK)
        .build()
}

/// The extension's `uninstall` export, in an action as the main user, with
/// the `active` plugin files.
fn uninstall(
    config: &hyscribe_config::Config,
    home: &Path,
    found: &hyscribe_ext::installed::Installed,
    active: &[String],
) -> Result<(), String> {
    let id = &found.manifest.id;
    let keep = format!("; run it again with --keep-data to delete {id} without its uninstall");
    let runtime = runtime().map_err(failed("cannot start the runtime".into()));
    let ran = runtime.and_then(|runtime| {
        runtime.block_on(async {
            match hyscribe_db::Writer::open(&config.database, config.mode).await {
                Ok(Some(writer)) => {
                    let extensions = extensions(config, home);
                    let constants = config.constants;
                    hyscribe_http::uninstall(&writer, &extensions, found, active, constants).await
                }
                Ok(None) => Err("shadow mode writes nothing".into()),
                Err(err) => Err(err.to_string()),
            }
        })
    });
    ran.map_err(|why| format!("cannot run {id}'s uninstall: {why}{keep}"))
}

/// Drops the database accounts of the installed plugins with a `[database]`
/// grant that do not run, or whose tables changed since `before`, as an
/// update or a decision leaves them (ADR 0025): their next activation or a
/// start makes them again for the tables approved. Best effort: a start
/// drops them too.
fn settle_accounts(
    home: &Path,
    env: &HashMap<String, String>,
    before: &BTreeMap<String, Option<hyscribe_ext::Tables>>,
) {
    let after = hyscribe_ext::installed::granted_tables(&home.join("plugins"));
    let ids = hyscribe_ext::installed::stale_accounts(before, after);
    if let (false, Ok(config)) = (ids.is_empty(), configured(home, env)) {
        for id in ids {
            let _ = drop_account(&config, &id);
        }
    }
}

/// Drops the extension `id`'s database account where the main account may
/// (ADR 0025); one that cannot be dropped stays unused, as its password went
/// with the service that made it.
fn drop_account(config: &hyscribe_config::Config, id: &str) -> Result<(), String> {
    // Accounts an earlier `auto` made go with their extension, whatever the setting now.
    let mut config = config.clone();
    if config.extension_users == hyscribe_config::ExtensionUsers::Off {
        config.extension_users = hyscribe_config::ExtensionUsers::Auto;
    }
    let config = &config;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(failed("cannot start the runtime".into()));
    runtime.and_then(|runtime| {
        runtime.block_on(async {
            let sink = &mut std::io::sink();
            let writer = open_writer(&config.database, config.mode, sink).await?;
            if let Some(accounts) = extension_accounts(config, writer.as_ref(), sink).await? {
                let _ = accounts.remove(id).await;
            }
            Ok(())
        })
    })
}

/// The files `active_plugins` names, read from the database.
fn active_plugins(config: &hyscribe_config::Config) -> Result<Vec<String>, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(failed("cannot start the runtime".into()));
    let read = |runtime: tokio::runtime::Runtime| {
        let stored = runtime.block_on(async {
            let db = hyscribe_db::Db::connect(&config.database).await?;
            db.option("active_plugins").await
        });
        stored.map_err(|err| format!("cannot read active_plugins: {err}"))
    };
    let stored = runtime.and_then(read)?;
    let Some(stored) = stored else {
        return Ok(Vec::new());
    };
    match hyscribe_phpser::maybe_unserialize(&stored) {
        hyscribe_phpser::Maybe::Value(hyscribe_phpser::Value::Array(listed)) => Ok(listed
            .iter()
            .filter_map(|(_, entry)| match entry {
                hyscribe_phpser::Value::String(file) => Some(String::from_utf8_lossy(file).into()),
                _ => None,
            })
            .collect()),
        _ => Err("active_plugins is not a list, so no plugin can be told inactive".into()),
    }
}

/// The options `stylesheet` and `template`: the active theme and its
/// parent, read from the database; an unset option is empty, which no slug
/// can be.
fn active_theme(config: &hyscribe_config::Config) -> Result<(String, String), String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(failed("cannot start the runtime".into()));
    let read = |runtime: tokio::runtime::Runtime| {
        let both = runtime.block_on(async {
            let db = hyscribe_db::Db::connect(&config.database).await?;
            let (stylesheet, template) =
                (db.option("stylesheet").await, db.option("template").await);
            stylesheet.and_then(|stylesheet| template.map(|template| (stylesheet, template)))
        });
        both.map_err(|err| format!("cannot read stylesheet and template: {err}"))
    };
    let stored = runtime.and_then(read)?;
    let name = |stored: Option<Vec<u8>>| {
        stored.map_or(String::new(), |stored| {
            String::from_utf8_lossy(&stored).into_owned()
        })
    };
    Ok((name(stored.0), name(stored.1)))
}

/// The configuration of a set up site.
fn configured(
    home: &Path,
    env: &HashMap<String, String>,
) -> Result<hyscribe_config::Config, String> {
    let config = hyscribe_config::load(home, env)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| "no configuration: run ./hyscribe setup".to_string())?;
    object_cache(&config, home, false);
    Ok(config)
}

/// Sets the object cache of `config`, with the installation's stamp file,
/// which every process that writes replaces (ADR 0026); a command that
/// does not serve reads too little to keep answers.
fn object_cache(config: &Config, home: &Path, serving: bool) {
    let stamp = home.join("cache").join("object-cache.stamp");
    let mut settings =
        hyscribe_db::cache::Settings::new(config.object_cache, config.mode, Some(stamp));
    settings.track_commits |= config.page_cache.on;
    settings.on &= serving;
    hyscribe_db::cache::configure(settings);
}

/// The parts of the context the server commands use.
struct Site<'a> {
    paths: Paths,
    env: &'a HashMap<String, String>,
    euid: u32,
    server: &'a (PathBuf, Vec<OsString>),
    screen: bool,
}

/// Text for standard output and the exit code.
struct Reply {
    text: String,
    code: u8,
}

impl Reply {
    fn text(text: String) -> Reply {
        Reply { text, code: 0 }
    }
}

fn version() -> String {
    format!(
        "hyscribe {}\nLicense: AGPL-3.0-or-later\nSource: {SOURCE_URL}\n",
        env!("CARGO_PKG_VERSION")
    )
}

fn config_check(dir: &Path, env: &HashMap<String, String>) -> Result<String, String> {
    let config = hyscribe_config::load(dir, env).map_err(|err| err.to_string())?;
    Ok(match config {
        None => format!(
            "No configuration in {}: HyScribe will start in setup mode.\n",
            dir.display()
        ),
        Some(config) => describe(&config),
    })
}

/// The server refuses root: a compromise would own the whole machine.
fn refuse_root(euid: u32) -> Result<(), String> {
    if euid == 0 {
        Err("refusing to run as root; run HyScribe as an unprivileged user".to_string())
    } else {
        Ok(())
    }
}

/// Loads the configuration a server needs before it can run, `None` for
/// none yet. Asked at a terminal, the terminal wizard may write it first;
/// otherwise the server starts in setup mode.
fn server_config(
    site: &Site<'_>,
    term: &mut setup::Terminal<'_>,
) -> Result<Option<Config>, String> {
    refuse_root(site.euid)?;
    let home = site.paths.home();
    let config = hyscribe_config::load(home, site.env).map_err(|err| err.to_string())?;
    if config.is_some() || !term.interactive() || !term.in_terminal()? {
        return Ok(config);
    }
    // No `.env` to keep, so the wizard writes one.
    let written = setup::run(home, term)?;
    let written = written.map(|path| format!("Wrote {} (mode 600)\n", path.display()));
    term.say(&written.unwrap_or_default())
        .and_then(|()| hyscribe_config::load(home, site.env).map_err(|err| err.to_string()))
}

/// The installation the admin describes: `binary`, and what `.env` sets.
/// The peers `X-Forwarded-For` is believed from, none when not behind a
/// proxy.
fn trusted_proxies(config: &Config) -> Option<Vec<hyscribe_config::proxies::Cidr>> {
    if config.server.behind_proxy {
        Some(config.trusted_proxies.clone())
    } else {
        None
    }
}

/// The start log's warning where `TRUSTED_PROXIES=private` is in effect
/// (ADR 0031), naming a `BIND_HOST` outside its ranges.
fn private_proxies_warning(config: &Config) -> Option<String> {
    if !(config.server.behind_proxy && config.trusted_private) {
        return None;
    }
    let bind = config.server.bind_host;
    let public = if bind.is_unspecified() || hyscribe_config::proxies::is_private(bind) {
        String::new()
    } else {
        format!(" BIND_HOST {bind} is not a loopback or private address.")
    };
    Some(format!(
        "warning: TRUSTED_PROXIES=private believes X-Forwarded-For from every loopback and \
         private peer: the HTTP port must be reachable only through the platform's proxy.{public}"
    ))
}

/// What installing plugins from hs-admin reads with
/// `EXTENSION_BROWSER_INSTALL=on`, the plugins of the installation `home`.
fn browser_install(
    config: &Config,
    home: &Path,
) -> Result<Option<hyscribe_http::BrowserInstall>, String> {
    if !config.constants.browser_install {
        return Ok(None);
    }
    Ok(Some(hyscribe_http::BrowserInstall {
        home: home.to_path_buf(),
        trusted: hyscribe_registry::local::trusted(&config.extension_trusted_keys)?,
        registry: config.extension_registry.clone(),
    }))
}

fn install(config: &Config, binary: &Path) -> hyscribe_http::Install {
    hyscribe_http::Install {
        binary: binary.display().to_string(),
        upload_max_size: config.upload_max_size,
        database_user: config.database.user.clone(),
        database_name: config.database.name.clone(),
        charset: config.database.charset.clone(),
    }
}

/// `hyscribe start`: serves the site until SIGTERM or SIGINT, after setup
/// mode when there is no configuration yet.
fn serve(site: &Site<'_>, term: &mut setup::Terminal<'_>) -> Result<Reply, String> {
    let config = server_config(site, term)?;
    let out = &mut *term.out;
    let (mut shutdown, lock) =
        hyscribe_service::claim(&site.paths).map_err(|err| err.to_string())?;
    // A secret a killed server left behind; setup mode makes a new one.
    let secret_file = site.paths.setup_secret_file();
    let _ = std::fs::remove_file(&secret_file);
    let setup_start = setup::web::Start {
        secret_file: (!site.screen).then_some(secret_file.as_path()),
        listening: &|| lock.listening(),
    };
    // The blocking signal wait runs on its own thread and wakes the server.
    let (stop, stopped) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let _ = stop.send(shutdown.wait());
    });
    let signal = std::sync::Arc::new(std::sync::atomic::AtomicI32::new(0));
    let seen = signal.clone();
    let sessions_dir = site.paths.home().join("sessions");
    let site_paths = &site.paths;
    let runtime = runtime().map_err(failed("cannot start the runtime".into()));
    let home = site.paths.home();
    runtime.and_then(|runtime| {
        runtime.block_on(async {
            let mut stopped = stopped;
            let mut handover = None;
            let config = match config {
                Some(config) => config,
                None => match setup_mode(
                    home,
                    site.env,
                    out,
                    &mut stopped,
                    SETUP_TIMEOUT,
                    &setup_start,
                )
                .await?
                {
                    Ended::Written(handed) => {
                        // An `.env` gone again since is no configuration.
                        handover = Some(handed);
                        hyscribe_config::load(home, site.env)
                            .and_then(|config| config.ok_or(ConfigError::Missing("DB_NAME")))
                            .map_err(|err| err.to_string())?
                    }
                    Ended::Stopped(number) => {
                        seen.store(number, std::sync::atomic::Ordering::SeqCst);
                        return Ok(());
                    }
                },
            };
            object_cache(&config, home, true);
            // Both are read from the configuration, so one error covers them.
            let (browser, uploads) = browser_install(&config, home).and_then(|browser| {
                let uploads = storage::uploads(&config, uploads_dir(&config, home));
                uploads.map(|uploads| (browser, uploads))
            })?;
            // Reads stop at the request's time limit, on a connection for
            // each request answered at once.
            let time_limit = std::time::Duration::from_secs(u64::from(config.request_time_limit));
            let cpus = std::thread::available_parallelism().map_or(1, usize::from);
            let connections = hyscribe_http::read_connections(cpus);
            let db = hyscribe_db::Db::connect_timed(&config.database, time_limit, connections)
                .await
                .map_err(|err| format!("cannot connect to the database: {err}"))?;
            let writer = open_writer(&config.database, config.mode, out).await?;
            let accounts = extension_accounts(&config, writer.as_ref(), out).await?;
            left_accounts(&config, writer.as_ref(), home, out).await;
            let site =
                hyscribe_http::Site::load(db, config.home_url.clone(), config.site_url.clone())
                    .await
                    .map_err(|err| format!("cannot read the site options: {err}"))?
                    .with_salts(config.salts.clone())
                    .with_public_users(config.rest_public_users)
                    .with_author_archives(config.author_archives)
                    .with_user_switching(config.user_switching)
                    .with_constants(config.constants)
                    .with_proxy(trusted_proxies(&config))
                    .with_time_limit(time_limit)
                    .with_login_limits(config.login_limits)
                    .with_uploads(uploads)
                    .with_install(install(&config, &site.server.0))
                    .with_runtime(extensions(&config, home))
                    .with_registry(&home.join("registry"), signed::roots())
                    .with_browser_install(browser)
                    .with_writer(writer);
            let (site, unmade) = site.with_accounts(accounts).await;
            let _ = write!(out, "{unmade}");
            let fetch = config.http_outbound.then(outbound);
            let fetching = outbound_line(fetch.as_ref());
            let site = site
                .with_fetch(fetch)
                .with_feed_hosts(&config.rss_allowed_hosts)
                .with_embed_hosts(config.embed_allowed.providers, &config.embed_allowed.hosts);
            let hooks = std::sync::Arc::new(hyscribe_mail::ExtHooks);
            let (site, mailing) = site.with_mail(&config.mail, hooks);
            let site = site
                .with_page_cache_in(&home.join("cache"), config.page_cache)
                .map_err(failed("cannot open the page cache in cache/pages".into()))?;
            // Cached pages hold the address uploads were fetched from.
            let marker = home.join("cache").join("uploads-address");
            storage::purge_if_moved(&config, &marker, site.page_cache().as_deref());
            // Logging in needs primary mode.
            let site = match config.mode {
                Mode::Primary => site.with_sessions(Sessions::new(sessions_dir)),
                Mode::Shadow => site,
            };
            let site = std::sync::Arc::new(site);
            let address = std::net::SocketAddr::new(config.server.bind_host, config.server.port);
            let listener = listen::take_over(handover, address)
                .map_err(failed(format!("cannot listen on {address}")))?;
            // Log lines are best effort: a lost log must not stop the server.
            let _ = writeln!(
                out,
                "hyscribe {} running (pid {}) in {} mode, listening on http://{address}",
                env!("CARGO_PKG_VERSION"),
                std::process::id(),
                mode_name(config.mode),
            );
            let _ = writeln!(out, "{fetching}");
            let _ = writeln!(out, "uploads {}", storage::summary(&config));
            let _ = writeln!(out, "{mailing}");
            let (mut lines, cron) = cron::service(&config, site_paths.home(), &site);
            let (line, check) = updates::service(&config, site_paths.home(), outbound);
            lines.extend(line);
            lines.extend(private_proxies_warning(&config));
            // Only primary mode signs login cookies.
            if config.mode == Mode::Primary {
                lines.extend(hyscribe_http::missing_salts_warning(&site.missing_salts()));
            }
            for line in lines {
                let _ = writeln!(out, "{line}");
            }
            let _ = out.flush();
            // After the log lines, so `service start` returns with them logged.
            lock.listening();
            let stops = [(); 2].map(|()| std::sync::Arc::new(tokio::sync::Notify::new()));
            let stopping = stops.clone();
            let server = hyscribe_http::serve(listener, site.clone(), async move {
                // The sender only goes away after sending.
                let number = stopped.await.unwrap_or(0);
                seen.store(number, std::sync::atomic::Ordering::SeqCst);
                stopping.iter().for_each(|stop| stop.notify_one());
            });
            let log = std::sync::Mutex::new(&mut *out);
            let cron = async {
                if let (Some(cron), Some(writer)) = (cron, site.writer()) {
                    let every = (cron::EVERY, &*stops[0]);
                    cron::task(&writer, &cron, every, &mut Shared(&log)).await;
                }
            };
            let every = (updates::EVERY, &*stops[1]);
            let mut checks = Shared(&log);
            let check = updates::task(check.as_ref(), every, &mut checks);
            tokio::join!(server, cron, check);
            Ok(())
        })
    })?;
    // The last line is written before the lock is released, so whoever sees
    // the server stopped also sees the whole log.
    let _ = writeln!(
        out,
        "stopped on signal {}",
        signal.load(std::sync::atomic::Ordering::SeqCst)
    );
    let _ = out.flush();
    drop(lock);
    Ok(Reply::text(String::new()))
}

/// The writer of `mode`, none in shadow mode (ADR 0010), with a log line
/// for each write it refuses: tables that cannot roll back, a `db_version` it does not write to.
async fn open_writer<W: Write + ?Sized>(
    database: &hyscribe_config::Database,
    mode: Mode,
    out: &mut W,
) -> Result<Option<hyscribe_db::Writer>, String> {
    let writer = hyscribe_db::Writer::open(database, mode)
        .await
        .map_err(|err| format!("cannot open the writer: {err}"))?;
    if let Some(writer) = &writer {
        for refusal in writer.refusals().await {
            let _ = writeln!(out, "writes refused: {refusal}");
        }
    }
    Ok(writer)
}

/// The extensions' database accounts `DB_EXTENSION_USERS` asks for (ADR
/// 0025), made by the main account's `writer`: none when it is off, in
/// shadow mode, or where the main account may not make them, which `auto`
/// logs to `out` and `on` refuses.
async fn extension_accounts<W: Write + ?Sized>(
    config: &hyscribe_config::Config,
    writer: Option<&hyscribe_db::Writer>,
    out: &mut W,
) -> Result<Option<hyscribe_db::Accounts>, String> {
    use hyscribe_config::ExtensionUsers;
    let database = &config.database;
    let (found, why) = match (config.extension_users, writer) {
        (ExtensionUsers::Off, _) => return Ok(None),
        (_, Some(writer)) => match writer.accounts(database).await {
            Some(accounts) => {
                let probe = hyscribe_auth::generate_password(64, false);
                match accounts.logging_in(probe).await {
                    Ok(accounts) => (Some(accounts), String::new()),
                    Err(why) => (None, why),
                }
            }
            None => (
                None,
                format!(
                    "{} may not create users and grant SELECT, INSERT, UPDATE and DELETE on {}",
                    database.user, database.name
                ),
            ),
        },
        (_, None) => (None, "shadow mode makes none".to_string()),
    };
    match (found, config.extension_users) {
        (Some(accounts), _) => {
            let _ = writeln!(out, "extension database accounts: on");
            Ok(Some(accounts))
        }
        (None, ExtensionUsers::On) => Err(format!("DB_EXTENSION_USERS is on, but {why}")),
        (None, _) => {
            let _ = writeln!(
                out,
                "extension database accounts: off, as {why}; the checker alone guards extensions' statements"
            );
            Ok(None)
        }
    }
}

/// With `DB_EXTENSION_USERS` off, one line naming the accounts an earlier
/// `auto` left on the server, which the host neither uses nor drops, and how
/// to drop them.
async fn left_accounts<W: Write + ?Sized>(
    config: &hyscribe_config::Config,
    writer: Option<&hyscribe_db::Writer>,
    home: &Path,
    out: &mut W,
) {
    let Some(writer) = writer else { return };
    if config.extension_users != hyscribe_config::ExtensionUsers::Off {
        return;
    }
    let ids: Vec<String> = hyscribe_ext::installed::list(&home.join("plugins"))
        .into_iter()
        .map(|found| found.manifest.id)
        .collect();
    let how = "drop each with DROP USER, or `hyscribe plugin delete <id>` for its extension";
    match writer.left_accounts(&config.database, &ids).await {
        Ok(found) if !found.is_empty() => {
            let _ = writeln!(
                out,
                "extension database accounts: off, {} made earlier remain ({}); {how}",
                found.len(),
                found.join(", ")
            );
        }
        Ok(_) => {}
        Err(maybe) => {
            let _ = writeln!(
                out,
                "extension database accounts: off, {maybe} installed extension(s) may have accounts made earlier, which {} cannot list; {how}",
                config.database.user
            );
        }
    }
}

/// One log written by the service's tasks, a call at a time, so their
/// lines never mix.
struct Shared<'a, W: Write>(&'a std::sync::Mutex<W>);

impl<W: Write> Write for Shared<'_, W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut out = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        out.write(buf)
    }

    fn write_fmt(&mut self, args: std::fmt::Arguments<'_>) -> std::io::Result<()> {
        let mut out = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        out.write_fmt(args)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let mut out = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        out.flush()
    }
}

/// Formats an I/O failure with what was being done.
/// The outbound client (ADR 0019) over the host's certificate store.
fn outbound() -> hyscribe_fetch::Client {
    let net = std::sync::Arc::new(hyscribe_fetch::System);
    hyscribe_fetch::Client::new(hyscribe_fetch::host_roots(), net, std::sync::Arc::new(()))
}

/// What the start log says of outbound fetches: a host without a
/// certificate store fetches nothing over HTTPS.
fn outbound_line(client: Option<&hyscribe_fetch::Client>) -> &'static str {
    match client {
        None => "outbound fetches off",
        Some(client) if client.has_roots() => "outbound fetches on",
        Some(_) => "outbound fetches on over HTTP only: no certificate store was found",
    }
}

/// The server's environment: the caller's without mimalloc's `MIMALLOC_*`
/// options, which mimalloc reads in any case (ADR 0028).
fn server_env(env: &HashMap<String, String>) -> Vec<(String, String)> {
    env.iter()
        .filter(|(k, _)| !k.to_ascii_uppercase().starts_with("MIMALLOC_"))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

fn failed(context: String) -> impl FnOnce(std::io::Error) -> String {
    move |err| format!("{context}: {err}")
}

fn service(
    command: ServiceCommand,
    site: &Site<'_>,
    term: &mut setup::Terminal<'_>,
) -> Result<Reply, String> {
    let paths = &site.paths;
    let error = |err: hyscribe_service::Error| err.to_string();
    let start = |term: &mut setup::Terminal<'_>| -> Result<String, String> {
        let setup = server_config(site, term)?.is_none();
        let spawn = Spawn {
            program: site.server.0.clone(),
            args: site.server.1.clone(),
            env: server_env(site.env),
        };
        let started = hyscribe_service::start(paths, &spawn, START_TIMEOUT).map_err(error)?;
        let mut text = format!("{started}\nlogs: {}\n", paths.log_file().display());
        // Without a configuration the server is in setup mode, its secret
        // in a file that only a terminal is shown.
        if setup {
            let file = paths.setup_secret_file();
            match std::fs::read_to_string(&file) {
                Ok(open) if site.screen => text.push_str(&format!("Setup mode: {open}")),
                _ => text.push_str(&format!(
                    "Setup mode: the address to open and the one-time setup secret are in {} \
                     until setup mode ends\n",
                    file.display()
                )),
            }
        }
        Ok(text)
    };
    let stop = || {
        hyscribe_service::stop(paths, STOP_GRACE)
            .map(|stopped| format!("{stopped}\n"))
            .map_err(error)
    };
    match command {
        ServiceCommand::Start => start(term).map(Reply::text),
        ServiceCommand::Stop => stop().map(Reply::text),
        ServiceCommand::Restart => {
            refuse_root(site.euid)?;
            let stopped = stop()?;
            Ok(Reply::text(stopped + &start(term)?))
        }
        ServiceCommand::Status => {
            let status = hyscribe_service::status(paths).map_err(error)?;
            let last = hyscribe_service::tail(&paths.log_file(), 1).map_err(error)?;
            let mut text = format!("{status}\n");
            for line in last {
                text.push_str(&format!("last log line: {line}\n"));
            }
            let code = if status == Status::Stopped {
                EXIT_NOT_RUNNING
            } else {
                0
            };
            Ok(Reply { text, code })
        }
        ServiceCommand::Log {
            lines,
            follow: true,
        } => {
            hyscribe_service::follow(paths, lines, term.out, hyscribe_service::POLL)
                .map_err(error)?;
            Ok(Reply::text(String::new()))
        }
        ServiceCommand::Log { lines, .. } => {
            let mut text = String::new();
            for line in hyscribe_service::tail(&paths.log_file(), lines).map_err(error)? {
                text.push_str(&line);
                text.push('\n');
            }
            Ok(Reply::text(text))
        }
    }
}

/// The extensions installed in the installation's `plugins/` and `themes/`,
/// with the constants the configuration gives them.
fn extensions(config: &Config, home: &Path) -> hyscribe_ext::Runtime {
    let runtime = hyscribe_ext::Runtime::new(&home.join("plugins"), &home.join("themes"));
    runtime.with_constants(config.extension_constants.clone())
}

/// The uploads folder: `UPLOADS_DIR`, an existing site's, else `uploads/`
/// in the installation's folder.
fn uploads_dir(config: &Config, home: &Path) -> std::path::PathBuf {
    config
        .uploads_dir
        .clone()
        .unwrap_or_else(|| home.join("uploads"))
}

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Shadow => "shadow (read only)",
        Mode::Primary => "primary",
    }
}

/// A summary that is safe to show: no passwords, keys or salts.
fn describe(config: &Config) -> String {
    let db = &config.database;
    let mode = mode_name(config.mode);
    let password = if db.password.expose().is_empty() {
        "not set"
    } else {
        "set"
    };
    format!(
        "Configuration OK\n\
         Database: {user}@{address}/{name} (password {password}, prefix {prefix}, charset {charset})\n\
         Listen: {bind}:{http_port}{proxy}\n\
         Mode: {mode}\n\
         Uploads: {uploads}\n\
         Keys and salts: {salts} of 8 set\n{warning}",
        user = db.user,
        address = db.address(),
        name = db.name,
        prefix = db.prefix.as_str(),
        charset = db.charset,
        bind = config.server.bind_host,
        http_port = config.server.port,
        proxy = if config.server.behind_proxy {
            " behind a proxy"
        } else {
            ""
        },
        uploads = match config.storage {
            hyscribe_config::storage::Storage::Local => config
                .uploads_dir
                .as_ref()
                .map_or("hyscribe/uploads".into(), |p| p.display().to_string()),
            _ => storage::summary(config),
        },
        salts = config.salts.len(),
        warning = private_proxies_warning(config).map_or(String::new(), |w| w + "\n"),
    )
}

mod cron;
mod install_site;
mod listen;
mod registry;
mod search_replace;
mod setup;
mod signed;
mod storage;
mod updates;
mod upgrade;

use setup::web::{Ended, SETUP_TIMEOUT, setup_mode};

/// Parsers of request input that only the fuzz targets in `fuzz/` call
/// from outside.
#[doc(hidden)]
pub mod fuzzing {
    pub use crate::setup::web::read_form;
}

#[cfg(test)]
#[cfg(unix)]
mod tests;
