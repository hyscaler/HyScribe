// SPDX-License-Identifier: AGPL-3.0-or-later

//! The object cache's shared state (ADR 0026): one per site in the
//! process, keyed by the database's address, name and table prefix, which
//! every [`crate::Db`] and [`crate::Writer`] of the site share. Each core
//! table has a generation that a committed write bumps, and the layers that
//! keep their own copies of the site's data hear of each change.

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError, RwLock, RwLockReadGuard, Weak};
use std::time::{Duration, Instant, SystemTime};

use hashlink::LinkedHashMap;
use hyscribe_config::{Database, Mode, ObjectCache};

use crate::record::Record;
use crate::{Bind, Sql};

/// A WordPress core table, by its name without the prefix.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Table {
    /// `posts`.
    Posts,
    /// `postmeta`.
    Postmeta,
    /// `comments`.
    Comments,
    /// `commentmeta`.
    Commentmeta,
    /// `terms`.
    Terms,
    /// `term_taxonomy`.
    TermTaxonomy,
    /// `term_relationships`.
    TermRelationships,
    /// `termmeta`.
    Termmeta,
    /// `users`.
    Users,
    /// `usermeta`.
    Usermeta,
    /// `options`.
    Options,
    /// `links`.
    Links,
}

impl Table {
    /// Every core table, in the order of its bit in [`Tables`].
    pub const ALL: [Table; 12] = [
        Table::Posts,
        Table::Postmeta,
        Table::Comments,
        Table::Commentmeta,
        Table::Terms,
        Table::TermTaxonomy,
        Table::TermRelationships,
        Table::Termmeta,
        Table::Users,
        Table::Usermeta,
        Table::Options,
        Table::Links,
    ];

    /// The table's name without the prefix.
    pub fn name(self) -> &'static str {
        match self {
            Table::Posts => "posts",
            Table::Postmeta => "postmeta",
            Table::Comments => "comments",
            Table::Commentmeta => "commentmeta",
            Table::Terms => "terms",
            Table::TermTaxonomy => "term_taxonomy",
            Table::TermRelationships => "term_relationships",
            Table::Termmeta => "termmeta",
            Table::Users => "users",
            Table::Usermeta => "usermeta",
            Table::Options => "options",
            Table::Links => "links",
        }
    }

    /// The core table named `name`, without the prefix.
    pub fn named(name: &str) -> Option<Table> {
        Table::ALL.into_iter().find(|table| table.name() == name)
    }

    fn bit(self) -> u16 {
        1 << self as u16
    }
}

/// A set of core tables.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tables(u16);

impl Tables {
    /// Every core table.
    pub const ALL: Tables = Tables((1 << Table::ALL.len()) - 1);

    /// No table.
    pub const NONE: Tables = Tables(0);

    /// The set of `tables`.
    pub(crate) fn of(tables: &[Table]) -> Tables {
        tables
            .iter()
            .fold(Tables::NONE, |set, table| set.with(*table))
    }

    /// The set with `table` added.
    pub fn with(self, table: Table) -> Tables {
        Tables(self.0 | table.bit())
    }

    /// Whether `table` is in the set.
    pub fn contains(self, table: Table) -> bool {
        self.0 & table.bit() != 0
    }

    /// The set as one bit a table.
    pub(crate) fn bits(self) -> u16 {
        self.0
    }

    /// Whether the set has no table.
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The tables of the set, in [`Table::ALL`]'s order.
    pub fn tables(self) -> impl Iterator<Item = Table> {
        Table::ALL.into_iter().filter(move |t| self.contains(*t))
    }
}

/// What one committed action, or a flush, changed on a site.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// Every table written.
    pub tables: Tables,
    /// The tables written by a statement that names no single option or
    /// meta key, such as a row deleted by its ID: any row may have changed.
    /// A user's password reset key set alone is not among them, as no page
    /// shows it.
    pub unnamed: Tables,
    /// The options written by name, each once, in the order first written.
    pub options: Vec<String>,
    /// The meta keys written by name, with their meta table, each once.
    pub meta_keys: Vec<(Table, String)>,
    /// Whether an extension's SQL or a `TRUNCATE` ran, or the change came
    /// from outside the action (a flush, another process), so that what it
    /// wrote is not known.
    pub loud: bool,
}

impl Changes {
    /// A change of every table that names nothing: a flush.
    pub fn everything() -> Changes {
        Changes {
            tables: Tables::ALL,
            unnamed: Tables::ALL,
            loud: true,
            ..Changes::default()
        }
    }

    /// Notes a write to `table` that names no option or meta key.
    pub(crate) fn unnamed(&mut self, table: Table) {
        self.tables = self.tables.with(table);
        self.unnamed = self.unnamed.with(table);
    }

    /// Notes a write to `table` of what no page shows: a user's password
    /// reset key alone.
    pub(crate) fn unseen(&mut self, table: Table) {
        self.tables = self.tables.with(table);
    }

    /// Notes a write of the option `name`.
    pub(crate) fn option(&mut self, name: &str) {
        self.tables = self.tables.with(Table::Options);
        if !self.options.iter().any(|known| known == name) {
            self.options.push(name.to_string());
        }
    }

    /// Notes a write of the meta key `key` in `table`.
    pub(crate) fn meta_key(&mut self, table: Table, key: &str) {
        self.tables = self.tables.with(table);
        if !self.meta_keys.iter().any(|(t, k)| *t == table && k == key) {
            self.meta_keys.push((table, key.to_string()));
        }
    }

    /// Notes a statement whose writes are not known, on every table.
    pub(crate) fn loud(&mut self) {
        let everything = Changes::everything();
        self.tables = everything.tables;
        self.unnamed = everything.unnamed;
        self.loud = true;
    }
}

/// What hears of a site's changes, after each commit and flush.
pub type Listener = Box<Heard>;

/// What a listener runs with each change.
pub type Heard = dyn Fn(&Changes) + Send + Sync;

/// How the object cache runs in this process (ADR 0026).
#[derive(Clone, Debug)]
pub struct Settings {
    /// Whether reads are cached at all.
    pub on: bool,
    /// Whether the installation caches rows or pages, even when this
    /// process is a command that keeps neither.
    pub track_commits: bool,
    /// The most the cache holds, in bytes.
    pub bytes: usize,
    /// How long an entry is answered.
    pub ttl: Duration,
    /// The file every HyScribe process of the installation replaces after
    /// each commit, and each lookup checks.
    pub stamp: Option<PathBuf>,
    /// The time, which tests set.
    pub clock: fn() -> Instant,
    /// The wall clock, which the marks of the stamp file are dated by and
    /// tests set.
    pub wall: fn() -> SystemTime,
}

impl Settings {
    /// The settings of `.env`'s keys in `mode`, with the stamp file.
    pub fn new(config: ObjectCache, mode: Mode, stamp: Option<PathBuf>) -> Settings {
        let mib = usize::try_from(config.size_mib).unwrap_or(usize::MAX);
        Settings {
            on: config.on_in(mode),
            track_commits: config.on_in(mode),
            bytes: mib.saturating_mul(1 << 20),
            ttl: Duration::from_secs(config.ttl_seconds.into()),
            stamp,
            clock: Instant::now,
            wall: SystemTime::now,
        }
    }

    /// The settings of the process's environment, for a process that never
    /// called [`configure`]: off unless `OBJECT_CACHE` asks for it.
    pub fn environment() -> Settings {
        let keys = std::env::vars().filter(|(key, _)| key.starts_with("OBJECT_CACHE"));
        let config = hyscribe_config::object_cache(&keys.collect());
        let off = ObjectCache {
            on: Some(false),
            size_mib: 1,
            ttl_seconds: 1,
        };
        Settings::new(config.unwrap_or(off), Mode::Shadow, None)
    }
}

/// The settings [`configure`] set, which new sites take.
static SETTINGS: Mutex<Option<Settings>> = Mutex::new(None);

/// The settings [`configure`] set, else the environment's.
fn process() -> Settings {
    lock(&SETTINGS)
        .clone()
        .unwrap_or_else(Settings::environment)
}

/// Sets how the object cache runs, for the sites made before (the setup
/// wizard's) as for those to come.
pub fn configure(settings: Settings) {
    *lock(&SETTINGS) = Some(settings.clone());
    for site in lock(&SITES).values() {
        site.reset(settings.clone());
    }
}

/// What the object cache holds and has answered for a site.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Whether reads are cached.
    pub on: bool,
    /// The most it holds, in bytes.
    pub size: usize,
    /// How long an entry is answered.
    pub ttl: Duration,
    /// The statements it holds the answers of.
    pub entries: usize,
    /// What they take, in bytes.
    pub bytes: usize,
    /// Reads answered from it.
    pub hits: u64,
    /// Reads that went to the database and may be kept.
    pub misses: u64,
    /// Reads never kept: secrets, the clock, other tables, too large.
    pub refused: u64,
    /// Entries dropped to stay within the size.
    pub evicted: u64,
}

/// A statement and its bound values: what an entry answers.
#[derive(Debug, PartialEq, Eq, Hash)]
pub(crate) struct Key {
    text: String,
    binds: Vec<Bind>,
}

/// The memory an entry and a bound value take beside their bytes.
const ENTRY: usize = 128;
const BOUND: usize = 32;

impl Key {
    pub(crate) fn new(text: &str, binds: &[Bind]) -> Key {
        Key {
            text: text.to_string(),
            binds: binds.to_vec(),
        }
    }

    pub(crate) fn weight(&self) -> usize {
        let bound = self.binds.iter().map(|bind| {
            BOUND
                + match bind {
                    Bind::Text(text) => text.len(),
                    Bind::Bytes(bytes) => bytes.len(),
                    Bind::Int(_) | Bind::Maybe(_) | Bind::Signed(_) | Bind::Float(_) => 0,
                }
        });
        self.text.len() + bound.sum::<usize>()
    }
}

/// SQL whose answer changes with the clock, by chance, by connection or by
/// server state, or that reads tables other than the site's.
const VOLATILE: [&str; 17] = [
    "NOW(",
    "CURRENT_",
    "CURDATE",
    "CURTIME",
    "LOCALTIME",
    "UTC_",
    "SYSDATE",
    "UNIX_TIMESTAMP",
    "RAND(",
    "UUID",
    "CONNECTION_ID",
    "LAST_INSERT_ID",
    "DATABASE(",
    "USER(",
    "@@",
    "INFORMATION_SCHEMA",
    "MYSQL.",
];

/// Columns and meta keys that hold secrets or a user's role, never cached,
/// as stems: the server compares names and keys without case and trailing
/// spaces. A role changed outside HyScribe must count at once.
const SECRETS: [&str; 7] = [
    "user_pass",
    "activation",
    "session",
    "application_password",
    "capabilities",
    "user_level",
    "user_roles",
];

/// Whether `text` names a secret, in any case.
pub(crate) fn named(text: &[u8]) -> bool {
    let lower = text.to_ascii_lowercase();
    SECRETS
        .iter()
        .any(|s| lower.windows(s.len()).any(|w| w == s.as_bytes()))
}

/// Whether `sql` or a value bound to it may name a secret, or a `LIKE` may
/// reach one among the user meta.
fn secret(sql: &str, binds: &[Bind]) -> bool {
    let bound = binds.iter().any(|bind| match bind {
        Bind::Text(text) => named(text.as_bytes()),
        Bind::Bytes(bytes) => named(bytes),
        Bind::Int(_) | Bind::Maybe(_) | Bind::Signed(_) | Bind::Float(_) => false,
    });
    let upper = sql.to_ascii_uppercase();
    named(sql.as_bytes()) || bound || (upper.contains("USERMETA") && upper.contains("LIKE"))
}

/// The text of `sql` outside its quoted literals.
fn unquoted(sql: &str) -> String {
    let mut quoted = false;
    let mut escaped = false;
    let mut kept = String::with_capacity(sql.len());
    for c in sql.chars() {
        match (quoted, escaped, c) {
            (true, false, '\\') => escaped = true,
            (_, true, _) => escaped = false,
            (_, false, '\'') => quoted = !quoted,
            (false, false, c) => kept.push(c),
            (true, false, _) => {}
        }
    }
    kept
}

/// The core tables `sql` reads, if its answer may be cached: it names at
/// least one table and only core tables, and nothing volatile or secret. An
/// extension's part, which alone holds backticks, names its tables whole.
pub(crate) fn readable(sql: &str, binds: &[Bind]) -> Option<Tables> {
    let upper = sql.to_ascii_uppercase();
    if secret(sql, binds) || VOLATILE.iter().any(|v| upper.contains(v)) {
        return None;
    }
    let plain = unquoted(sql);
    if plain.contains('`') {
        return None;
    }
    let mut tables = Tables::NONE;
    for (_, rest) in plain
        .match_indices("{prefix}")
        .map(|(at, _)| plain.split_at(at + 8))
    {
        let end = rest.find(|c: char| !(c.is_ascii_lowercase() || c == '_'));
        let name = rest.get(..end.unwrap_or(rest.len())).unwrap_or_default();
        tables = tables.with(Table::named(name)?);
    }
    (!tables.is_empty()).then_some(tables)
}

/// Whether an answer holds a secret: a column named as one, or a row whose
/// meta key or option name is one, whatever the statement looked like.
pub(crate) fn holds_secret(records: &[Record]) -> bool {
    records.iter().any(secret_row)
}

/// Whether `record` holds a secret, as [`holds_secret`] judges it.
pub(crate) fn secret_row(record: &Record) -> bool {
    record.cells().any(|(name, value)| {
        let key = ["meta_key", "option_name"].contains(&name.to_ascii_lowercase().as_str());
        named(name.as_bytes()) || (key && value.is_some_and(named))
    })
}

/// The autoloaded options by name, as `wp_load_alloptions()` keeps them.
pub type Options = HashMap<String, Vec<u8>>;

/// An answer and the options decoded from it.
type Decoded = (Weak<[Record]>, Arc<Options>);

/// When a statement began: its tables' generations and the time, which its
/// answer is kept under, so it ages from before it was read.
pub(crate) struct Before {
    generation: u64,
    born: Instant,
}

/// A cached answer.
struct Entry {
    records: Arc<[Record]>,
    /// The sum of its tables' generations before its statement ran.
    generation: u64,
    born: Instant,
    weight: usize,
}

/// The entries, least recently used first, and what they weigh.
#[derive(Default)]
struct Store {
    entries: LinkedHashMap<Key, Entry>,
    bytes: usize,
}

impl Store {
    fn remove(&mut self, key: &Key) {
        let removed = self.entries.remove(key);
        self.bytes -= removed.map_or(0, |entry| entry.weight);
    }

    /// Drops the least recently used entries until they fit `size`: how
    /// many it dropped.
    fn evict(&mut self, size: usize) -> u64 {
        let mut evicted = 0;
        while self.bytes > size
            && let Some((_, entry)) = self.entries.pop_front()
        {
            self.bytes -= entry.weight;
            evicted += 1;
        }
        evicted
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }
}

/// What tells one version of the stamp file from another.
type Stamp = Option<(Option<SystemTime>, u64, u64)>;

/// A missing stamp is idle. An unreadable one may be marked.
type Observed = Result<Stamp, std::io::ErrorKind>;

fn stamp_of(path: &Path) -> Observed {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.kind()),
    };
    #[cfg(unix)]
    let inode = std::os::unix::fs::MetadataExt::ino(&metadata);
    #[cfg(not(unix))]
    let inode = 0;
    Ok(Some((metadata.modified().ok(), metadata.len(), inode)))
}

/// `cache/`, the stamp file's folder, made mode 0700 whatever the umask.
fn stamp_folder(path: &Path) -> std::io::Result<()> {
    let mut folder = fs::DirBuilder::new();
    folder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
    path.parent().map_or(Ok(()), |dir| folder.create(dir))
}

/// Options to write a file in it, made mode 0600 whatever the umask.
fn stamp_options() -> fs::OpenOptions {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

/// `O_NOFOLLOW`: opening a link fails, so a link planted at a lock's path
/// neither makes a file at its target nor locks one already there.
#[cfg(unix)]
fn no_follow() -> i32 {
    rustix::fs::OFlags::NOFOLLOW.bits().cast_signed()
}

/// The lock beside the stamp file that writers hold while they check and
/// replace it; none if it cannot be taken, as on a read only folder. It is
/// opened as it is, never removed and made new: a process holding the old
/// file's lock would no longer keep out one locking the new file.
fn writers_turn(path: &Path) -> Option<fs::File> {
    let dir = stamp_folder(path);
    let lock = path.with_extension("lock");
    let mut options = stamp_options();
    options.truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, no_follow());
    let opened = dir.and_then(|()| options.open(lock));
    let file = opened.ok()?;
    file.lock().ok().map(|()| file)
}

/// One entry per core table, in table order: a little-endian count of the
/// commits marked and not answered, then the time in milliseconds since the
/// epoch their hold ends. The idle stamp is empty.
type Pending = [[u8; 12]; Table::ALL.len()];

/// How long a mark holds its table, in milliseconds.
const HOLD: u64 = crate::write::UNANSWERED.as_millis() as u64;

enum Mark {
    Sending,
    Answered,
    Keep,
    /// Forgets the counts: no commit is outstanding any more.
    Clear,
}

fn count_of(entry: &[u8; 12]) -> u32 {
    u32::from_le_bytes([entry[0], entry[1], entry[2], entry[3]])
}

fn end_of(entry: &[u8; 12]) -> u64 {
    let mut end = [0; 8];
    end.copy_from_slice(&entry[4..]);
    u64::from_le_bytes(end)
}

fn entry(count: u32, end: u64) -> [u8; 12] {
    let mut entry = [0; 12];
    entry[..4].copy_from_slice(&count.to_le_bytes());
    entry[4..].copy_from_slice(&end.to_le_bytes());
    entry
}

/// `time` in milliseconds since the epoch.
fn millis(time: SystemTime) -> u64 {
    let since = time.duration_since(SystemTime::UNIX_EPOCH);
    since.map_or(0, |since| {
        u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
    })
}

/// The counts of the stamp: none when it cannot be read or is of a length
/// that is neither empty nor [`Pending`]'s.
fn pending(path: &Path, stamp: Stamp) -> Option<Pending> {
    let mut counts = Pending::default();
    match stamp {
        Some((_, 0, _)) | None => {}
        Some((_, len, _)) if len != size_of::<Pending>() as u64 => return None,
        Some(_) => {
            let mut options = fs::OpenOptions::new();
            options.read(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, no_follow());
            options
                .open(path)
                .and_then(|mut file| file.read_exact(counts.as_flattened_mut()))
                .ok()?;
        }
    }
    Some(counts)
}

/// When each table's hold ends, in milliseconds, none for a table not held
/// (see [`observe`]).
type Until = [u64; Table::ALL.len()];

/// The stamp of `path` and what it holds at `now`: a table is held while
/// its count is over 0 and its end is ahead, and never for longer than
/// [`HOLD`] from now, whatever the clock was when it was marked. On a race
/// with replacement, a read error or a stamp of an unknown length, every
/// table is held for [`HOLD`]; a stamp of the right length that could not
/// be read is not taken as seen, so the next look reads it again.
fn observe(path: &Path, now: u64) -> (Observed, Until) {
    let stamp = stamp_of(path);
    let counts = stamp.ok().and_then(|stamp| pending(path, stamp));
    let unread = stamp
        .ok()
        .flatten()
        .is_some_and(|(_, len, _)| len == size_of::<Pending>() as u64);
    let seen = if counts.is_none() && unread {
        Err(std::io::ErrorKind::Other)
    } else {
        stamp
    };
    let until = counts.map_or([now + HOLD; Table::ALL.len()], |counts| {
        until_of(&counts, now)
    });
    (seen, until)
}

fn until_of(counts: &Pending, now: u64) -> Until {
    counts.map(|held| match count_of(&held) > 0 && end_of(&held) > now {
        true => end_of(&held).min(now + HOLD),
        false => 0,
    })
}

fn initial(path: Option<&Path>, now: u64) -> (Observed, Until) {
    path.map_or((Ok(None), Until::default()), |path| observe(path, now))
}

/// Replaces the stamp file, written beside it and renamed: the version it
/// wrote, which the rename keeps.
fn write_stamp(path: &Path, last: &Stamp, counts: &Pending) -> Stamp {
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let dir = stamp_folder(path);
    // Dated past the last version to the nanosecond, as the file system's
    // own clock may not move between two writes.
    let after = last.and_then(|(modified, _, _)| modified);
    let after = after.map(|time| time + Duration::from_nanos(1));
    let modified = after.map_or(SystemTime::now(), |after| after.max(SystemTime::now()));
    // Made new: whatever an earlier process of the same id left, a link in
    // particular, is removed, never written through. If it cannot go,
    // making it fails.
    let _ = fs::remove_file(&temp);
    let made = dir.and_then(|()| stamp_options().create_new(true).open(&temp));
    let written = made.and_then(|mut file| {
        let wrote = match *counts == Pending::default() {
            true => Ok(()),
            false => file.write_all(counts.as_flattened()),
        };
        wrote.and_then(|()| file.set_modified(modified))
    });
    let version = written.ok().and_then(|()| stamp_of(&temp).ok().flatten());
    version.filter(|_| fs::rename(&temp, path).is_ok())
}

/// The writes extensions made to one site's tables in this process: by the
/// extension's slug, and the table changes (`dbDelta()`, `DROP`,
/// `TRUNCATE`) of any of them, which count for every extension.
#[derive(Debug, Default)]
pub struct Written {
    by: Mutex<HashMap<String, u64>>,
    changes: AtomicU64,
}

impl Written {
    /// Counts a write of the extension `slug`.
    pub fn write(&self, slug: &str) {
        *lock(&self.by).entry(slug.to_owned()).or_default() += 1;
    }

    /// Counts a table change.
    pub fn change(&self) {
        self.changes.fetch_add(1, Ordering::SeqCst);
    }

    /// The writes of `slug` and the table changes so far.
    pub fn of(&self, slug: &str) -> u64 {
        let own = lock(&self.by).get(slug).copied().unwrap_or_default();
        own + self.changes.load(Ordering::SeqCst)
    }
}

/// The cache state of one site.
pub(crate) struct Site {
    /// What the extensions wrote, whether the cache is on or not.
    pub(crate) written: Arc<Written>,
    settings: RwLock<Settings>,
    /// Each table's generation, by its place in [`Table::ALL`].
    generations: [AtomicU64; Table::ALL.len()],
    /// Shared, so each is called outside the lock and may itself flush.
    listeners: Mutex<Vec<Arc<Heard>>>,
    store: Mutex<Store>,
    /// The version of the stamp file last seen or written here.
    stamp: Mutex<Observed>,
    /// Until when each table is held by commits with no answer in the
    /// shared stamp, in milliseconds, 0 for none.
    until: [AtomicU64; Table::ALL.len()],
    /// How many times another process's stamp was seen, whether the cache is
    /// on or not.
    outside: AtomicU64,
    /// The commits whose end was not seen, any of which may still land:
    /// while one is, no answer is kept.
    unsettled: AtomicUsize,
    /// The autoloaded options decoded from an answer the store holds, gone
    /// with it.
    alloptions: Mutex<Option<Decoded>>,
    /// The comment types the active extensions keep private.
    private: RwLock<Vec<String>>,
    hits: AtomicU64,
    misses: AtomicU64,
    refused: AtomicU64,
    evicted: AtomicU64,
}

impl std::fmt::Debug for Site {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Site")
            .field("generations", &self.generations)
            .finish_non_exhaustive()
    }
}

/// The sites of the process, by [`key`].
static SITES: LazyLock<Mutex<HashMap<String, Arc<Site>>>> = LazyLock::new(Mutex::default);

/// What tells one site from another: the server, the database and the prefix.
fn key(config: &Database) -> String {
    format!(
        "{}\n{}\n{}",
        config.address(),
        config.name,
        config.prefix.as_str()
    )
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Site {
    pub(crate) fn new(settings: Settings) -> Site {
        let (stamp, until) = initial(settings.stamp.as_deref(), millis((settings.wall)()));
        Site {
            written: Arc::default(),
            settings: RwLock::new(settings),
            generations: Default::default(),
            listeners: Mutex::default(),
            store: Mutex::default(),
            stamp: Mutex::new(stamp),
            until: until.map(AtomicU64::new),
            outside: AtomicU64::new(0),
            hits: AtomicU64::new(0),
            misses: AtomicU64::new(0),
            refused: AtomicU64::new(0),
            evicted: AtomicU64::new(0),
            unsettled: AtomicUsize::new(0),
            alloptions: Mutex::new(None),
            private: RwLock::default(),
        }
    }

    /// Keeps `types` out of the lists and counts that leave out notes and
    /// reactions, and out of the comment queries: each a name of lower case
    /// letters, digits and `_` of at most 20 bytes, which a quoted SQL
    /// string holds as it is; any other is dropped.
    pub(crate) fn set_private(&self, types: &[String]) {
        let named = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_';
        let fit = |kind: &&String| (1..=20).contains(&kind.len()) && kind.bytes().all(named);
        let kept: Vec<String> = types.iter().filter(fit).cloned().collect();
        *self.private.write().unwrap_or_else(PoisonError::into_inner) = kept;
    }

    /// The types [`Site::set_private`] kept.
    pub(crate) fn private(&self) -> Vec<String> {
        self.private
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Expand `{hidden}` (notes, reactions and private types) and `{private}`
    /// (extensions alone) from the names checked by [`Site::set_private`].
    /// `{private}` of none is a name no type can have.
    pub(crate) fn expand(&self, sql: &mut Sql) {
        if !sql.text.contains("{hidden}") && !sql.text.contains("{private}") {
            return;
        }
        let held = self.private();
        let quoted: Vec<String> = held.iter().map(|kind| format!("'{kind}'")).collect();
        let private = if quoted.is_empty() {
            "'-'".to_owned()
        } else {
            quoted.join(", ")
        };
        let hidden = quoted
            .iter()
            .fold("'note', 'reaction'".to_owned(), |all, kind| {
                format!("{all}, {kind}")
            });
        sql.text = sql
            .text
            .replace("{hidden}", &hidden)
            .replace("{private}", &private);
    }

    /// The state of `config`'s site, made on first use with the settings
    /// [`configure`] set, else the environment's.
    pub(crate) fn of(config: &Database) -> Arc<Site> {
        let mut sites = lock(&SITES);
        let site = sites
            .entry(key(config))
            .or_insert_with(|| Arc::new(Site::new(process())));
        Arc::clone(site)
    }

    /// The state a statement of `tables` starts from.
    pub(crate) fn before(&self, tables: Tables) -> Before {
        Before {
            generation: self.generation(tables),
            born: (self.settings().clock)(),
        }
    }

    /// The sum of the generations of `tables`, which only grows, so an
    /// unchanged sum means none of them changed.
    pub(crate) fn generation(&self, tables: Tables) -> u64 {
        self.counters(tables)
            .map(|counter| counter.load(Ordering::SeqCst))
            .fold(0, u64::wrapping_add)
    }

    /// The generation counters of `tables`.
    fn counters(&self, tables: Tables) -> impl Iterator<Item = &AtomicU64> {
        let counters = Table::ALL.into_iter().zip(&self.generations);
        counters.filter_map(move |(table, counter)| tables.contains(table).then_some(counter))
    }

    /// Publishes the mark before the first poll of COMMIT. A command
    /// that keeps no answers itself still marks for the service.
    pub(crate) fn sending(&self, changes: &Changes) -> Result<Option<PathBuf>, crate::DbError> {
        let settings = self.settings();
        if !settings.track_commits {
            return Ok(None);
        }
        let path = settings.stamp.clone();
        drop(settings);
        if let Some(path) = &path {
            self.publish(path, changes, Mark::Sending).ok_or_else(|| {
                crate::DbError("cannot mark the commit in the object cache stamp".into())
            })?;
        }
        Ok(path)
    }

    /// Writers take turns, so neither an intervening write nor another
    /// commit's outstanding counts can be overwritten unseen.
    fn publish(&self, path: &Path, changes: &Changes, mark: Mark) -> Option<()> {
        let mut seen = lock(&self.stamp);
        let (turn, last) =
            writers_turn(path).and_then(|turn| stamp_of(path).ok().map(|last| (turn, last)))?;
        let now = millis((self.settings().wall)());
        // A stamp that cannot be told is replaced by one that holds every
        // table for a while, so the site heals by itself.
        let healed = [entry(1, now + HOLD); Table::ALL.len()];
        let mut counts = match (pending(path, last), &mark) {
            (Some(counts), _) => counts,
            (None, Mark::Clear) => Pending::default(),
            (None, _) => healed,
        };
        for (table, held) in Table::ALL.into_iter().zip(&mut counts) {
            if changes.tables.contains(table) {
                let n = count_of(held);
                *held = match mark {
                    // A hold that has run out starts again at 1.
                    Mark::Sending => match end_of(held) > now {
                        true => entry(n.saturating_add(1), now + HOLD),
                        false => entry(1, now + HOLD),
                    },
                    // Zero when the stamp was deleted meanwhile: the new
                    // stamp still tells the other processes.
                    Mark::Answered => match n.saturating_sub(1) {
                        0 => entry(0, 0),
                        n => entry(n, end_of(held)),
                    },
                    Mark::Keep => *held,
                    Mark::Clear => entry(0, 0),
                };
            }
        }
        let other = Ok(last) != *seen;
        let version = write_stamp(path, &last, &counts)?;
        // A second reader may see this version before the listeners have
        // purged their entries. Keep it out of both caches until they have.
        self.hold();
        *seen = Ok(Some(version));
        self.hold_until(until_of(&counts, now));
        drop(turn);
        drop(seen);
        if other {
            self.outside.fetch_add(1, Ordering::SeqCst);
            self.forget(&Changes::everything());
        } else if !matches!(mark, Mark::Sending) {
            self.forget(changes);
        }
        self.settle();
        Some(())
    }

    /// Only a server answer can retire the mark. A failed replacement
    /// leaves the old mark in place, just as a lost connection does.
    pub(crate) fn answered(&self, changes: &Changes, path: &Path) {
        if self.publish(path, changes, Mark::Answered).is_none() {
            self.forget(&Changes::everything());
        }
    }

    /// A flush or an announcement alone settles no commit.
    pub(crate) fn changed(&self, changes: &Changes) {
        let path = self.settings().stamp.clone();
        match path {
            Some(path) => {
                if self.publish(&path, changes, Mark::Keep).is_none() {
                    self.forget(&Changes::everything());
                }
            }
            None => self.forget(changes),
        }
    }

    /// Forgets everything here and in the other processes, and clears the
    /// marks of commits that never got an answer.
    pub(crate) fn flushed(&self) {
        let path = self.settings().stamp.clone();
        match path {
            Some(path)
                if self
                    .publish(&path, &Changes::everything(), Mark::Clear)
                    .is_some() => {}
            _ => self.forget(&Changes::everything()),
        }
    }

    /// Records a commit whose end was not seen, as when its caller stopped
    /// waiting: it may land after its announcement, so no answer is kept
    /// until [`Site::settle`].
    pub(crate) fn hold(&self) {
        self.unsettled.fetch_add(1, Ordering::SeqCst);
    }

    /// Ends what [`Site::hold`] began, once the commit can no longer land
    /// and has been announced again.
    pub(crate) fn settle(&self) {
        self.unsettled.fetch_sub(1, Ordering::SeqCst);
    }

    /// Whether a commit whose end was not seen may still land.
    pub(crate) fn unsettled(&self) -> bool {
        self.waiting(Tables::ALL)
    }

    pub(crate) fn waiting(&self, tables: Tables) -> bool {
        let now = millis((self.settings().wall)());
        let mut held = self.until.iter().zip(Table::ALL);
        let held =
            held.any(|(until, table)| tables.contains(table) && until.load(Ordering::SeqCst) > now);
        self.unsettled.load(Ordering::SeqCst) > 0 || held
    }

    fn hold_until(&self, until: Until) {
        for (slot, until) in self.until.iter().zip(until) {
            slot.store(until, Ordering::SeqCst);
        }
    }

    /// Moves the generations of what `changes` changed, drops every entry
    /// when it is everything, and tells the listeners.
    fn forget(&self, changes: &Changes) {
        for counter in self.counters(changes.tables) {
            counter.fetch_add(1, Ordering::SeqCst);
        }
        if changes.tables == Tables::ALL {
            lock(&self.store).clear();
            *lock(&self.alloptions) = None;
        }
        let listeners = lock(&self.listeners).clone();
        for listener in listeners {
            listener(changes);
        }
    }

    fn settings(&self) -> RwLockReadGuard<'_, Settings> {
        self.settings.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs with `settings`, `None` for the process's, holding nothing kept
    /// before.
    pub(crate) fn configure(&self, settings: Option<Settings>) {
        self.reset(settings.unwrap_or_else(process));
    }

    /// Runs with `settings` from now on, holding nothing kept before.
    fn reset(&self, settings: Settings) {
        let (stamp, until) = initial(settings.stamp.as_deref(), millis((settings.wall)()));
        *lock(&self.stamp) = stamp;
        self.hold_until(until);
        *self
            .settings
            .write()
            .unwrap_or_else(PoisonError::into_inner) = settings;
        self.forget(&Changes::everything());
    }

    pub(crate) fn listen(&self, listener: Listener) {
        lock(&self.listeners).push(Arc::from(listener));
    }

    /// Forgets everything when another process replaced the stamp file
    /// since this one last saw or wrote it.
    pub(crate) fn refresh(&self) {
        let Some(path) = self.settings().stamp.clone() else {
            return;
        };
        let now = millis((self.settings().wall)());
        let mut seen = lock(&self.stamp);
        let (stamp, until) = observe(&path, now);
        if *seen != stamp {
            self.hold();
            *seen = stamp;
            self.hold_until(until);
            drop(seen);
            self.outside.fetch_add(1, Ordering::SeqCst);
            self.forget(&Changes::everything());
            self.settle();
            return;
        }
        drop(seen);
        // A hold that ran out leaves what was cached before its commit,
        // which may have landed: forgotten here, once.
        let mut ran_out = false;
        for slot in &self.until {
            let end = slot.load(Ordering::SeqCst);
            ran_out |= end != 0
                && end <= now
                && slot
                    .compare_exchange(end, 0, Ordering::SeqCst, Ordering::SeqCst)
                    .is_ok();
        }
        if ran_out {
            self.outside.fetch_add(1, Ordering::SeqCst);
            self.forget(&Changes::everything());
        }
    }

    /// How many times the stamp file showed a write of another process, its
    /// look made first. The stamp is written and read whether the cache is
    /// on or off, so this counts either way.
    pub(crate) fn outside(&self) -> u64 {
        self.refresh();
        self.outside.load(Ordering::SeqCst)
    }

    /// The tables `sql` reads when its answer may be cached here.
    pub(crate) fn cacheable(&self, sql: &str, binds: &[Bind]) -> Option<Tables> {
        if !self.settings().on {
            return None;
        }
        let tables = readable(sql, binds);
        if tables.is_none() {
            self.refused.fetch_add(1, Ordering::Relaxed);
        }
        tables
    }

    /// The answer kept for `key`, if it is still the database's.
    pub(crate) fn lookup(&self, key: &Key, tables: Tables) -> Option<Arc<[Record]>> {
        self.refresh();
        if self.waiting(tables) {
            self.misses.fetch_add(1, Ordering::Relaxed);
            return None;
        }
        let (clock, ttl) = {
            let settings = self.settings();
            (settings.clock, settings.ttl)
        };
        let now = clock();
        let current = self.generation(tables);
        let mut store = lock(&self.store);
        let entry = store.entries.to_back(key);
        let fresh = entry.map(|entry| {
            let young = now.saturating_duration_since(entry.born) <= ttl;
            (entry.generation == current && young).then(|| Arc::clone(&entry.records))
        });
        let answer = match fresh {
            Some(None) => {
                store.remove(key);
                self.release_alloptions();
                None
            }
            Some(found) => found,
            None => None,
        };
        let counter = match answer {
            Some(_) => &self.hits,
            None => &self.misses,
        };
        counter.fetch_add(1, Ordering::Relaxed);
        answer
    }

    /// Keeps `records` for `key`, unless its tables changed since the
    /// statement ran (`generation`) or it is too large.
    pub(crate) fn store(&self, key: Key, tables: Tables, before: Before, records: Arc<[Record]>) {
        let Before { generation, born } = before;
        let size = self.settings().bytes;
        let weight = ENTRY + key.weight() + Record::weight(&records);
        if weight > size / 16 || holds_secret(&records) || self.waiting(tables) {
            self.refused.fetch_add(1, Ordering::Relaxed);
            return;
        }
        let mut store = lock(&self.store);
        if generation != self.generation(tables) {
            return;
        }
        store.remove(&key);
        let entry = Entry {
            records,
            generation,
            born,
            weight,
        };
        store.entries.insert(key, entry);
        store.bytes += weight;
        let evicted = store.evict(size);
        drop(store);
        self.evicted.fetch_add(evicted, Ordering::Relaxed);
        self.release_alloptions();
    }

    /// The options `decode` makes of `records`, decoded again only when
    /// `records` is not the answer they were last decoded from. They are
    /// kept only while the store holds that answer, so the weighing and
    /// the clearing of the store apply to them too.
    pub(crate) fn alloptions<E>(
        &self,
        records: Arc<[Record]>,
        decode: impl FnOnce(&[Record]) -> Result<Options, E>,
    ) -> Result<Arc<Options>, E> {
        let same = |(from, _): &&Decoded| {
            from.upgrade()
                .is_some_and(|from| Arc::ptr_eq(&from, &records))
        };
        let found = lock(&self.alloptions)
            .as_ref()
            .filter(same)
            .map(|(_, options)| Arc::clone(options));
        if let Some(options) = found {
            return Ok(options);
        }
        decode(&records).map(|options| {
            let options = Arc::new(options);
            // The store's own reference is the second one.
            if Arc::strong_count(&records) > 1 {
                *lock(&self.alloptions) = Some((Arc::downgrade(&records), Arc::clone(&options)));
            }
            options
        })
    }

    /// Drops the decoded options once the store no longer holds their answer.
    fn release_alloptions(&self) {
        let mut kept = lock(&self.alloptions);
        if kept
            .as_ref()
            .is_some_and(|(from, _)| from.strong_count() == 0)
        {
            *kept = None;
        }
    }

    pub(crate) fn stats(&self) -> Stats {
        let settings = self.settings();
        let store = lock(&self.store);
        Stats {
            on: settings.on,
            size: settings.bytes,
            ttl: settings.ttl,
            entries: store.entries.len(),
            bytes: store.bytes,
            hits: self.hits.load(Ordering::Relaxed),
            misses: self.misses.load(Ordering::Relaxed),
            refused: self.refused.load(Ordering::Relaxed),
            evicted: self.evicted.load(Ordering::Relaxed),
        }
    }
}

/// Forgets everything cached of `config`'s site, for a change made
/// without HyScribe's writer: the listeners and the other HyScribe
/// processes hear of every table.
pub fn flush(config: &Database) {
    Site::of(config).flushed();
}

#[cfg(test)]
pub(crate) mod tests;

#[cfg(test)]
pub(crate) mod checks;
