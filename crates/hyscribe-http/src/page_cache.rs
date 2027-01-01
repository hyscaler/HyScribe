// SPDX-License-Identifier: AGPL-3.0-or-later

//! The page cache on disk (ADR 0027): visitors' pages kept in
//! `cache/pages/` and served again before any database work.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Uri, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt as _;
use hyscribe_db::cache::{Changes, Table};
use hyscribe_ext::installed::private_dir;
use hyscribe_render::site::Agent;
use sha2::{Digest, Sha256};

/// The mark of a response its route lets the cache keep.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Cacheable;

/// The mark of an answer [`shared`] found [`keepable`] and told a shared
/// cache to keep, whose `Cache-Control` is HyScribe's own.
#[derive(Clone, Copy, Debug)]
struct Told;

/// The mark of a response to a search, which the cache keeps only in its own
/// small share and only once its key was asked for twice within a minute.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Search;

/// The query vars that only select content; a request with any other
/// argument is never cached, a lone `s` apart ([`Search`]).
const QUERY_VARS: [&str; 26] = [
    "p",
    "page_id",
    "cat",
    "tag",
    "paged",
    "page",
    "cpage",
    "m",
    "year",
    "monthnum",
    "day",
    "w",
    "name",
    "pagename",
    "category_name",
    "author",
    "author_name",
    "attachment",
    "attachment_id",
    "post_type",
    "taxonomy",
    "term",
    "feed",
    "embed",
    "sitemap",
    "sitemap-subtype",
];

/// The cookie name prefixes of logins (HyScribe's own and WordPress's), post
/// passwords, settings and comment authors.
const COOKIES: [&[u8]; 5] = [b"hyscribe", b"wordpress", b"wp-", b"wp_", b"comment_author"];

/// Request headers a response is conditional on or that name a user.
const CONDITIONAL: [HeaderName; 7] = [
    header::IF_MODIFIED_SINCE,
    header::IF_NONE_MATCH,
    header::IF_MATCH,
    header::IF_UNMODIFIED_SINCE,
    header::IF_RANGE,
    header::RANGE,
    header::AUTHORIZATION,
];

/// The query vars whose values are numbers; any other way of writing one
/// (a leading zero, a sign, more digits than a date) is never cached.
const NUMBERS: [&str; 13] = [
    "p",
    "page_id",
    "cat",
    "paged",
    "page",
    "cpage",
    "m",
    "year",
    "monthnum",
    "day",
    "w",
    "author",
    "attachment_id",
];

/// The least an entry weighs: a file takes a block, however small.
const MIN_WEIGHT: u64 = 4096;

/// The most entries kept, so files never run out the disk's inodes.
const MAX_ENTRIES: usize = 65_536;

/// The largest entry, its body and compressed copy together.
const MAX_ENTRY: usize = 8 << 20;

/// The keys noted as not kept, at most.
const MAX_PASSED: usize = 65_536;

/// The share of the cache's size, and of its entries, that searches may
/// take, as a divisor: a twentieth, 5 percent.
const SEARCH_SHARE: u64 = 20;

/// The longest search a key may carry, in bytes as the request writes it.
const MAX_SEARCH: usize = 200;

/// How long a search's first ask is remembered, in seconds: a second ask
/// within it is kept.
const SEARCH_WINDOW: u64 = 60;

/// The searches remembered between their first and second ask, at most.
const MAX_SEEN: usize = 4096;

/// New entries a second, so no request pattern writes without bound.
const FILLS_PER_SECOND: u32 = 100;

/// How long a miss waits for another request filling its key.
const FILL_WAIT: Duration = Duration::from_secs(10);

/// How long after a purge for a change it is made again, for a commit
/// still under way when its change was announced.
const REPURGE_AFTER: Duration = Duration::from_secs(2);

/// The options no page shows: transients and the cron schedule.
const QUIET_OPTIONS: [&str; 3] = ["_transient_", "_site_transient_", "cron"];

/// The meta keys no page shows: the edit lock and a user's own screen
/// settings and sessions, by their ends (the user meta's carry the prefix).
const QUIET_META: [(Table, &str); 6] = [
    (Table::Postmeta, "_edit_lock"),
    (Table::Usermeta, "user-settings"),
    (Table::Usermeta, "user-settings-time"),
    (Table::Usermeta, "persisted_preferences"),
    (Table::Usermeta, "dashboard_quick_press_last_post_id"),
    (Table::Usermeta, "session_tokens"),
];

/// Whether `changes` wrote only what no page shows.
fn quiet(changes: &Changes) -> bool {
    let option = |name: &String| match QUIET_OPTIONS.iter().find(|q| name.starts_with(*q)) {
        Some(&"cron") => name == "cron",
        found => found.is_some(),
    };
    let meta = |(table, key): &(Table, String)| {
        QUIET_META
            .iter()
            .any(|(t, end)| t == table && key.ends_with(end))
    };
    !changes.loud
        && changes.unnamed.is_empty()
        && changes.options.iter().all(option)
        && changes.meta_keys.iter().all(meta)
}

/// The format of an entry's file.
const MAGIC: &[u8; 6] = b"HSPC1\n";

/// An entry's key: the SHA-256 of what the response varies on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key([u8; 32]);

impl Key {
    /// The entry's file below the cache folder: a folder of the hash's first
    /// two hex digits, then the rest.
    pub fn relative_path(&self) -> PathBuf {
        let hex = self.hex();
        let (folder, file) = hex.split_at(2);
        Path::new(folder).join(file)
    }

    /// The hash in hex.
    fn hex(&self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// The key of a request the cache may answer, or none: the site's `home`,
/// the path and the raw query, for a `GET` or `HEAD` with no cookie of
/// WordPress's, no conditional header and only content selecting query vars.
pub fn key(home: &str, method: &Method, uri: &Uri, headers: &HeaderMap) -> Option<Key> {
    if !admitted(method, uri, headers) || crate::canonical::alternate_host(home, headers) {
        return None;
    }
    let query = uri.query();
    let mut hash = Sha256::new();
    for part in [MAGIC.as_slice(), home.as_bytes(), uri.path().as_bytes()] {
        hash.update((part.len() as u64).to_be_bytes());
        hash.update(part);
    }
    match query {
        Some(query) => {
            hash.update([1]);
            hash.update(query.as_bytes());
        }
        None => hash.update([0]),
    }
    Some(Key(hash.finalize().into()))
}

/// Whether a shared cache may answer the request: a `GET` or `HEAD` with
/// no cookie of WordPress's, no conditional header, not from Internet
/// Explorer nor for JSON and each of its query
/// vars once, one that only selects content, or a short search alone.
fn admitted(method: &Method, uri: &Uri, headers: &HeaderMap) -> bool {
    if method != Method::GET && method != Method::HEAD {
        return false;
    }
    if CONDITIONAL.iter().any(|name| headers.contains_key(name)) || identified(headers) {
        return false;
    }
    // A page may differ for these (`Request::agent`).
    if crate::front::agent(headers) != Agent::default() {
        return false;
    }
    if let Some(search) = uri.query().and_then(|q| q.strip_prefix("s=")) {
        return search.len() <= MAX_SEARCH && !search.contains('&');
    }
    let mut seen = Vec::new();
    for arg in uri.query().into_iter().flat_map(|q| q.split('&')) {
        let (var, value) = arg.split_once('=').unwrap_or((arg, ""));
        let number = !NUMBERS.contains(&var) || canonical(value);
        if !QUERY_VARS.contains(&var) || seen.contains(&var) || !number {
            return false;
        }
        seen.push(var);
    }
    true
}

/// Whether a shared cache may keep `response`: one its route marked, a 200
/// that sets no cookie, varies on no header but the encoding and does not
/// say itself how caches keep it, as an extension's may; [`Told`] says
/// HyScribe did.
fn keepable(response: &Response) -> bool {
    let headers = response.headers();
    let told = response.extensions().get::<Told>().is_some();
    response.extensions().get::<Cacheable>().is_some()
        && response.status() == StatusCode::OK
        && !headers.contains_key(header::SET_COOKIE)
        && (told
            || !crate::sending::CACHING
                .iter()
                .any(|name| headers.contains_key(name)))
        && headers.get_all(header::VARY).iter().all(encoding)
}

/// [`key`] of a request given as bytes, as the fuzz target sends it: none
/// when the method, target or a header is not one HTTP allows.
pub fn key_of(method: &[u8], target: &[u8], headers: &[(&[u8], &[u8])]) -> Option<Key> {
    let method = Method::from_bytes(method).ok()?;
    let uri = Uri::try_from(target).ok()?;
    let mut map = HeaderMap::new();
    for (name, value) in headers {
        let name = HeaderName::from_bytes(name).ok()?;
        map.append(name, HeaderValue::from_bytes(value).ok()?);
    }
    key("http://site.test", &method, &uri, &map)
}

/// Whether the request carries a cookie of a login, a post password, the
/// settings or a comment author, its name read as rendering reads it
/// (`login::cookies`), or any cookie whose name is written encoded.
pub(crate) fn identified(headers: &HeaderMap) -> bool {
    let values = || headers.get_all(header::COOKIE).iter();
    let pairs = values().flat_map(|v| v.as_bytes().split(|&b| b == b';'));
    let mut names = pairs.map(|pair| pair.split(|&b| b == b'=').next().unwrap_or_default());
    let encoded = names.any(|name| name.contains(&b'%') || name.contains(&b'+'));
    let jar = crate::login::cookies(values().map(HeaderValue::as_bytes));
    encoded
        || jar
            .iter()
            .any(|(name, _)| COOKIES.iter().any(|p| name.starts_with(p)))
}

/// A number as WordPress writes one in its links: digits without a leading
/// zero, at most 14 of them.
fn canonical(value: &str) -> bool {
    let digits = value.bytes().all(|b| b.is_ascii_digit());
    digits && !value.is_empty() && value.len() <= 14 && !value.starts_with('0')
}

/// Whether `Accept-Encoding` takes gzip: named, or `*` when gzip is not,
/// with a quality above zero.
fn accepts_gzip(headers: &HeaderMap) -> bool {
    let values = headers.get_all(header::ACCEPT_ENCODING).iter();
    let codings: Vec<(String, bool)> = values
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(|coding| {
            let mut parts = coding.split(';');
            let name = parts.next().unwrap_or_default().trim().to_ascii_lowercase();
            let weight = parts.find_map(|p| p.trim().strip_prefix("q=").map(str::to_owned));
            let wanted = weight.is_none_or(|q| q.trim().parse::<f32>().is_ok_and(|q| q > 0.0));
            (name, wanted)
        })
        .collect();
    let find = |name: &str| codings.iter().find(|(n, _)| n == name).map(|(_, w)| *w);
    find("gzip").or_else(|| find("*")).unwrap_or(false)
}

/// A stored response: when it was made, its status and headers, its body
/// and the body's gzip copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    created: u64,
    status: StatusCode,
    headers: Vec<(HeaderName, HeaderValue)>,
    body: Vec<u8>,
    gzip: Vec<u8>,
}

impl Entry {
    /// The entry of a response made at `created`, with `body`; its length
    /// is left to the server, which sets it for the copy it sends.
    fn new(created: u64, response: &axum::http::response::Parts, body: Vec<u8>) -> Entry {
        let headers = response.headers.iter();
        let headers = headers.filter(|(name, _)| *name != header::CONTENT_LENGTH);
        Entry {
            created,
            status: response.status,
            headers: headers.map(|(n, v)| (n.clone(), v.clone())).collect(),
            gzip: gzip(&body, 6),
            body,
        }
    }

    /// The entry as its file holds it.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend(self.created.to_be_bytes());
        out.extend(self.status.as_u16().to_be_bytes());
        out.extend((self.headers.len() as u32).to_be_bytes());
        for (name, value) in &self.headers {
            put(&mut out, name.as_str().as_bytes());
            put(&mut out, value.as_bytes());
        }
        put(&mut out, &self.body);
        put(&mut out, &self.gzip);
        out
    }

    /// An entry read back from its file, none unless whole and valid.
    pub fn decode(bytes: &[u8]) -> Option<Entry> {
        let mut rest = bytes.strip_prefix(MAGIC.as_slice())?;
        let created = int(&mut rest, 8)?;
        let status = u16::try_from(int(&mut rest, 2)?).unwrap_or_default();
        let status = StatusCode::from_u16(status).ok()?;
        let count = int(&mut rest, 4)?;
        let mut headers = Vec::new();
        for _ in 0..count {
            let name = HeaderName::from_bytes(get(&mut rest)?).ok()?;
            let value = HeaderValue::from_bytes(get(&mut rest)?).ok()?;
            headers.push((name, value));
        }
        let body = get(&mut rest)?.to_vec();
        let gzip = get(&mut rest)?.to_vec();
        rest.is_empty().then_some(Entry {
            created,
            status,
            headers,
            body,
            gzip,
        })
    }

    /// The response the entry answers, its gzip copy when the client takes it.
    fn response(&self, gzip: bool) -> Response {
        let mut response = Response::new(Body::from(match gzip {
            true => self.gzip.clone(),
            false => self.body.clone(),
        }));
        *response.status_mut() = self.status;
        let headers = response.headers_mut();
        for (name, value) in &self.headers {
            headers.append(name, value.clone());
        }
        vary_by_encoding(headers);
        if gzip {
            headers.insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
        }
        response
    }
}

/// `bytes` with their length before them.
fn put(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend((bytes.len() as u32).to_be_bytes());
    out.extend(bytes);
}

/// The next `n` bytes of `rest`.
fn take<'a>(rest: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (head, tail) = rest.split_at_checked(n)?;
    *rest = tail;
    Some(head)
}

/// The next `n` bytes of `rest`, at most 8, as a big endian number.
fn int(rest: &mut &[u8], n: usize) -> Option<u64> {
    let bytes = take(rest, n)?;
    Some(
        bytes
            .iter()
            .fold(0, |number, &b| number * 256 + u64::from(b)),
    )
}

/// The next length prefixed bytes of `rest`.
fn get<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
    let length = int(rest, 4)?;
    take(rest, usize::try_from(length).unwrap_or(usize::MAX))
}

/// `data` as a gzip member (RFC 1952), compressed at `level`.
pub(crate) fn gzip(data: &[u8], level: u8) -> Vec<u8> {
    let mut out = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 0xff];
    out.extend(miniz_oxide::deflate::compress_to_vec(data, level));
    out.extend(crc32fast::hash(data).to_le_bytes());
    out.extend((data.len() as u32).to_le_bytes());
    out
}

/// The seconds since the epoch.
fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_secs())
}

/// An entry the index knows: its size, when it was made and last used.
#[derive(Clone, Copy, Debug)]
struct Indexed {
    size: u64,
    created: u64,
    used: u64,
    /// A search's entry, counted in the searches' share.
    search: bool,
}

/// What the cache holds in memory.
#[derive(Debug, Default)]
struct Index {
    /// Raised by each purge; a fill begun under an older one stores nothing.
    generation: u64,
    entries: HashMap<Key, Indexed>,
    total: u64,
    /// The bytes and the number of the entries that are searches'.
    searches: (u64, usize),
    /// The searches asked once within [`SEARCH_WINDOW`], by key and the
    /// second they were asked in; bounded by [`MAX_SEEN`].
    seen: HashMap<Key, u64>,
    /// The last use, counted up.
    clock: u64,
    /// The keys being filled, each waited on through its channel.
    filling: HashMap<Key, tokio::sync::watch::Receiver<()>>,
    /// The keys whose last answer could not be kept, until when they are
    /// rendered without waiting on one another.
    passed: HashMap<Key, u64>,
    /// The second and the entries filled in it.
    fills: (u64, u32),
    /// When a change's purge is made again.
    repurge: Option<Instant>,
}

impl Index {
    /// Takes `key` out of the index and the totals; its file is left.
    fn unindex(&mut self, key: &Key) {
        if let Some(gone) = self.entries.remove(key) {
            self.total = self.total.saturating_sub(gone.size);
            if gone.search {
                self.searches.0 -= gone.size;
                self.searches.1 -= 1;
            }
        }
    }
}

/// The page cache of a site (ADR 0027).
#[derive(Debug)]
pub struct PageCache {
    /// `cache/pages/`.
    root: PathBuf,
    /// The site's database, whose stamp tells of other processes' writes.
    db: Option<hyscribe_db::Db>,
    home: String,
    ttl: u64,
    max_size: u64,
    /// Tests: every entry stored is served as read back from its file.
    check: bool,
    index: Mutex<Index>,
}

impl PageCache {
    /// The cache in `cache/pages/` for the site at `home`, emptied: what
    /// changed while the service was down is never served.
    pub fn open(cache: &Path, home: &str, ttl: u32, max_size: u64) -> std::io::Result<PageCache> {
        let root = cache.join("pages");
        match std::fs::remove_dir_all(&root) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => return Err(err),
            _ => {}
        }
        private_dir(&root).and_then(|()| private_dir(cache))?;
        Ok(PageCache {
            root,
            db: None,
            home: home.to_owned(),
            ttl: u64::from(ttl),
            max_size,
            check: false,
            index: Mutex::default(),
        })
    }

    /// In check mode, that a stored entry reads back from its file as it was.
    #[cfg(test)]
    fn read_back(&self, stored: bool, key: Key, entry: &Entry) {
        if self.check && stored {
            let path = self.root.join(key.relative_path());
            let read = std::fs::read(path).ok().and_then(|b| Entry::decode(&b));
            assert_eq!(read.as_ref(), Some(entry), "the stored entry reads back");
        }
    }

    /// The cache in check mode, for tests.
    #[cfg(test)]
    pub(crate) fn checking(self) -> PageCache {
        PageCache {
            check: true,
            ..self
        }
    }

    /// Makes a change's second purge at once, for tests that then count what
    /// is kept: on a busy machine it would come due between two of their
    /// requests.
    #[cfg(test)]
    pub(crate) fn settle(&self) {
        let mut index = self.lock();
        index.repurge = None;
        self.purge_locked(&mut index);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Index> {
        self.index.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The entries and the bytes they take.
    pub fn held(&self) -> (usize, u64) {
        let index = self.lock();
        (index.entries.len(), index.total)
    }

    /// The limits and what the cache holds, as Site Health shows them.
    pub fn health(&self) -> hyscribe_admin::site_health::PageCache {
        let (pages, bytes) = self.held();
        hyscribe_admin::site_health::PageCache {
            ttl: self.ttl,
            max_size: self.max_size,
            pages,
            bytes,
        }
    }

    /// Empties the cache: a new generation, the index cleared and the
    /// files moved aside, then removed in the background.
    pub fn purge(&self) {
        let mut index = self.lock();
        self.purge_locked(&mut index);
    }

    fn purge_locked(&self, index: &mut Index) {
        index.generation += 1;
        index.entries.clear();
        index.passed.clear();
        index.seen.clear();
        index.total = 0;
        index.searches = (0, 0);
        let aside = self.root.with_extension(format!(
            "purged.{}.{}",
            std::process::id(),
            index.generation
        ));
        if std::fs::rename(&self.root, &aside).is_ok() {
            std::thread::spawn(move || std::fs::remove_dir_all(aside));
        }
    }

    /// Purges for what a committed action wrote, unless no page shows it,
    /// and again a moment later (ADR 0027).
    pub fn changed(&self, changes: &Changes) {
        if !quiet(changes) {
            let mut index = self.lock();
            self.purge_locked(&mut index);
            index.repurge = Some(Instant::now() + REPURGE_AFTER);
        }
    }

    /// The cache told of the commits of `db`'s site, those of other
    /// processes through its stamp.
    pub(crate) fn hearing(self, db: hyscribe_db::Db) -> PageCache {
        PageCache {
            db: Some(db),
            ..self
        }
    }

    /// Asks the database whether another process wrote since (one look at
    /// the stamp file), which then purges through [`PageCache::changed`], so
    /// no hit is older than the last change any process announced.
    fn refresh(&self) {
        if let Some(db) = &self.db {
            db.refresh();
        }
    }

    /// Purges when a change's second purge is due.
    fn follow(&self, index: &mut Index) {
        if index.repurge.is_some_and(|at| at <= Instant::now()) {
            index.repurge = None;
            self.purge_locked(index);
        }
    }

    /// Whether a commit whose end was not seen may still land.
    fn unsettled(&self) -> bool {
        self.db.as_ref().is_some_and(hyscribe_db::Db::unsettled)
    }

    /// The stored entry of `key`, if it is still fresh.
    async fn lookup(&self, key: Key) -> Option<Entry> {
        self.refresh();
        if self.unsettled() {
            return None;
        }
        let path = {
            let mut index = self.lock();
            self.follow(&mut index);
            let fresh = index.entries.get(&key)?.created + self.ttl > now();
            if !fresh {
                self.forget(&mut index, key);
                return None;
            }
            self.root.join(key.relative_path())
        };
        let read = tokio::task::spawn_blocking(move || std::fs::read(path)).await;
        let entry = read
            .ok()
            .and_then(Result::ok)
            .and_then(|b| Entry::decode(&b));
        let mut index = self.lock();
        match entry {
            Some(entry) => {
                index.clock += 1;
                let clock = index.clock;
                let used = index.entries.entry(key);
                used.and_modify(|indexed| indexed.used = clock);
                Some(entry)
            }
            None => {
                self.forget(&mut index, key);
                None
            }
        }
    }

    /// Drops `key` from the index and removes its file.
    fn forget(&self, index: &mut Index, key: Key) {
        index.unindex(&key);
        let _ = std::fs::remove_file(self.root.join(key.relative_path()));
    }

    /// Starts filling `key`, or the channel of the fill already running, or
    /// nothing for a key whose answer was not kept within the time to live.
    fn begin(self: &Arc<Self>, key: Key) -> Begun {
        let mut index = self.lock();
        if index.passed.get(&key).is_some_and(|until| *until > now()) {
            return Begun::Pass;
        }
        if let Some(running) = index.filling.get(&key) {
            return Begun::Wait(running.clone());
        }
        let (done, waiting) = tokio::sync::watch::channel(());
        index.filling.insert(key, waiting);
        Begun::Fill(Filling {
            cache: Arc::clone(self),
            key,
            generation: index.generation,
            _done: done,
        })
    }

    /// Notes that `key`'s answer could not be kept, unless a purge came
    /// since the fill began; the notes are dropped when there are too many.
    fn pass(&self, key: Key, generation: u64) {
        let mut index = self.lock();
        if index.generation != generation {
            return;
        }
        if index.passed.len() >= MAX_PASSED {
            index.passed.clear();
        }
        index.passed.insert(key, now() + self.ttl);
    }

    /// Whether a search was asked for before, within [`SEARCH_WINDOW`]: it
    /// is then kept. A first ask is only remembered, unless a purge came
    /// since the fill began; the table is emptied of the old asks, and of
    /// all of them when still full, so it never grows past [`MAX_SEEN`].
    fn asked(&self, key: Key, generation: u64) -> bool {
        let mut index = self.lock();
        let second = now();
        let before = index.seen.remove(&key);
        if before.is_some_and(|first| first + SEARCH_WINDOW > second) {
            return true;
        }
        if index.generation == generation {
            if index.seen.len() >= MAX_SEEN {
                index
                    .seen
                    .retain(|_, first| *first + SEARCH_WINDOW > second);
            }
            if index.seen.len() >= MAX_SEEN {
                index.seen.clear();
            }
            index.seen.insert(key, second);
        }
        false
    }

    /// Stores `entry` under `key`, unless a purge came since the fill began,
    /// the second's fills are spent or a commit whose end was not seen may
    /// still land: written to a temporary file, then renamed into place.
    /// Whether it was stored.
    fn store(&self, key: Key, generation: u64, entry: &Entry, search: bool) -> bool {
        // Checked before anything is written: no file for an entry refused.
        self.refresh();
        if self.unsettled() {
            return false;
        }
        let bytes = entry.encode();
        let tmp = self.root.join("tmp");
        // One fill per key at a time, so the key names its temporary file.
        let name = tmp.join(key.hex());
        // Made new, so nothing left in its place, a link in particular, is
        // written through.
        let written = private_dir(&tmp).and_then(|()| {
            let _ = std::fs::remove_file(&name);
            let mut options = std::fs::OpenOptions::new();
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            let file = options.write(true).create_new(true).open(&name);
            file.and_then(|mut file| std::io::Write::write_all(&mut file, &bytes))
        });
        self.refresh();
        let mut index = self.lock();
        self.follow(&mut index);
        let second = now();
        if index.fills.0 != second {
            index.fills = (second, 0);
        }
        let allowed = self.check || index.fills.1 < FILLS_PER_SECOND;
        let path = self.root.join(key.relative_path());
        let placed = written.is_ok()
            && allowed
            && !self.unsettled()
            && index.generation == generation
            && path.parent().is_some_and(|dir| private_dir(dir).is_ok())
            && std::fs::rename(&name, &path).is_ok();
        if !placed {
            let _ = std::fs::remove_file(&name);
            return false;
        }
        index.fills.1 += 1;
        index.clock += 1;
        let size = (bytes.len() as u64).max(MIN_WEIGHT);
        let indexed = Indexed {
            size,
            created: entry.created,
            used: index.clock,
            search,
        };
        index.unindex(&key);
        index.entries.insert(key, indexed);
        index.total += size;
        if search {
            index.searches.0 += size;
            index.searches.1 += 1;
        }
        self.evict(&mut index, search);
        true
    }

    /// Removes the least recently used entries of the group just stored to
    /// (pages or searches) past its limits, down to nine tenths of them:
    /// searches may take a [`SEARCH_SHARE`] of `PAGE_CACHE_MAX_SIZE` and of
    /// [`MAX_ENTRIES`], pages the rest.
    fn evict(&self, index: &mut Index, search: bool) {
        let share = |whole: u64| whole / SEARCH_SHARE;
        let (bytes, count) = match search {
            true => (share(self.max_size), share(MAX_ENTRIES as u64) as usize),
            false => (
                self.max_size - share(self.max_size),
                MAX_ENTRIES - share(MAX_ENTRIES as u64) as usize,
            ),
        };
        let held = |index: &Index| match search {
            true => index.searches,
            false => (
                index.total - index.searches.0,
                index.entries.len() - index.searches.1,
            ),
        };
        let (held_bytes, held_count) = held(index);
        if held_bytes <= bytes && held_count <= count {
            return;
        }
        let group = index.entries.iter().filter(|(_, e)| e.search == search);
        let mut by_use: Vec<(u64, Key)> = group.map(|(k, e)| (e.used, *k)).collect();
        by_use.sort_unstable_by_key(|(used, _)| *used);
        for (_, key) in by_use {
            let (held_bytes, held_count) = held(index);
            if held_bytes <= bytes / 10 * 9 && held_count <= count / 10 * 9 {
                break;
            }
            self.forget(index, key);
        }
    }
}

/// What a miss does: fill its key, wait for the fill under way, or render
/// for itself.
enum Begun {
    Fill(Filling),
    Wait(tokio::sync::watch::Receiver<()>),
    Pass,
}

/// A fill under way: dropped, it lets the requests waiting on its key go on.
struct Filling {
    cache: Arc<PageCache>,
    key: Key,
    generation: u64,
    _done: tokio::sync::watch::Sender<()>,
}

impl Drop for Filling {
    fn drop(&mut self) {
        self.cache.lock().filling.remove(&self.key);
    }
}

/// The page cache in front of the site's routes: a fresh entry answers at
/// once; a miss renders, and a cacheable answer is stored and served as
/// its entry, so a hit is the same response.
pub(crate) async fn serve(
    State(cache): State<Arc<PageCache>>,
    request: Request,
    next: Next,
) -> Response {
    let Some(key) = key(
        &cache.home,
        request.method(),
        request.uri(),
        request.headers(),
    ) else {
        return next.run(request).await;
    };
    let gzip = accepts_gzip(request.headers());
    let looked = match cache.check {
        true => None,
        false => cache.lookup(key).await,
    };
    if let Some(entry) = looked {
        return entry.response(gzip);
    }
    if request.method() == Method::HEAD {
        return next.run(request).await;
    }
    if cache.unsettled() {
        return next.run(request).await;
    }
    let filling = match cache.begin(key) {
        Begun::Fill(filling) => filling,
        Begun::Pass => return next.run(request).await,
        Begun::Wait(mut running) => {
            let _ = tokio::time::timeout(FILL_WAIT, running.changed()).await;
            return match cache.lookup(key).await {
                Some(entry) => entry.response(gzip),
                None => next.run(request).await,
            };
        }
    };
    let response = next.run(request).await;
    if !keepable(&response) {
        cache.pass(key, filling.generation);
        return response;
    }
    // A search is kept when this is its second ask, never on its first.
    let search = response.extensions().get::<Search>().is_some();
    let asked = !search || cache.asked(key, filling.generation);
    let (parts, body) = response.into_parts();
    let body = match read_up_to(body, MAX_ENTRY).await {
        Ok(Ok(body)) => body,
        Ok(Err(whole)) => {
            // Too large to keep: sent as it comes, never a hit.
            cache.pass(key, filling.generation);
            return Response::from_parts(parts, whole);
        }
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    if !asked {
        return unstored(parts, body);
    }
    let entry = Entry::new(now(), &parts, body);
    let fits = entry.body.len() + entry.gzip.len() <= MAX_ENTRY;
    if !fits {
        cache.pass(key, filling.generation);
    }
    let stored = fits && {
        let (cache, entry) = (Arc::clone(&cache), entry.clone());
        let generation = filling.generation;
        let store = move || cache.store(key, generation, &entry, search);
        tokio::task::spawn_blocking(store).await.unwrap_or(false)
    };
    drop(filling);
    #[cfg(test)]
    cache.read_back(stored, key, &entry);
    match stored {
        true => entry.response(gzip),
        false if fits => unstored(parts, entry.body),
        false => Response::from_parts(parts, Body::from(entry.body)),
    }
}

/// A page rendered and not kept, varying as its hits will.
fn unstored(parts: axum::http::response::Parts, body: Vec<u8>) -> Response {
    let mut response = Response::from_parts(parts, Body::from(body));
    vary_by_encoding(response.headers_mut());
    response
}

/// Keep the other Vary names and list Accept-Encoding once.
fn vary_by_encoding(headers: &mut HeaderMap) {
    if !headers.contains_key(header::VARY) {
        headers.insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
        return;
    }
    let names = headers.get_all(header::VARY);
    let names = names
        .iter()
        .flat_map(|value| value.as_bytes().split(|byte| *byte == b','))
        .map(<[u8]>::trim_ascii)
        .filter(|name| !name.is_empty() && !name.eq_ignore_ascii_case(b"Accept-Encoding"))
        .chain(std::iter::once(b"Accept-Encoding".as_slice()))
        .collect::<Vec<_>>()
        .join(b", ".as_slice());
    // Pieces of header values joined by commas are a header value.
    let vary = HeaderValue::from_bytes(&names).into_iter();
    vary.for_each(|vary| {
        headers.insert(header::VARY, vary);
    });
}

/// `body` read whole when it is at most `limit` bytes, else a body that
/// sends what was read and then the rest.
async fn read_up_to(body: Body, limit: usize) -> Result<Result<Vec<u8>, Body>, axum::Error> {
    let mut rest = body.into_data_stream();
    let mut read = Vec::new();
    while let Some(chunk) = rest.next().await {
        read.extend_from_slice(&chunk?);
        if read.len() > limit {
            let head = futures_util::stream::once(std::future::ready(Ok(Bytes::from(read))));
            return Ok(Err(Body::from_stream(head.chain(rest))));
        }
    }
    Ok(Ok(read))
}

/// The headers that tell a shared cache in front to keep an answer for
/// `ttl` seconds; `max-age=0` makes a browser ask again, so one that logs
/// in later never shows its visitor's copy.
pub(crate) fn shared_headers(ttl: u32) -> Option<(HeaderValue, HeaderValue)> {
    let control = HeaderValue::try_from(format!("public, max-age=0, s-maxage={ttl}"));
    let cdn = HeaderValue::try_from(format!("max-age={ttl}"));
    control.ok().zip(cdn.ok())
}

/// With `CDN_CACHE_TTL`, the answers the page cache would keep sent with
/// [`shared_headers`], whether this cache is on or not; every other answer
/// as it was. Inside the page cache, so its hits carry the same headers.
pub(crate) async fn shared(
    State((control, cdn)): State<(HeaderValue, HeaderValue)>,
    request: Request,
    next: Next,
) -> Response {
    let admitted = admitted(request.method(), request.uri(), request.headers());
    let mut response = next.run(request).await;
    // A search is never told to a CDN, which would keep any word asked.
    let search = response.extensions().get::<Search>().is_some();
    if admitted && !search && keepable(&response) {
        let headers = response.headers_mut();
        headers.insert(header::CACHE_CONTROL, control);
        headers.insert(CDN_CACHE_CONTROL, cdn);
        response.extensions_mut().insert(Told);
    }
    response
}

/// RFC 9213's header, which only CDNs read.
const CDN_CACHE_CONTROL: HeaderName = HeaderName::from_static("cdn-cache-control");

/// A `Vary` on the encoding alone, which the cache keeps both copies of.
fn encoding(value: &HeaderValue) -> bool {
    value.as_bytes().eq_ignore_ascii_case(b"accept-encoding")
}

#[cfg(test)]
pub(crate) mod tests;
