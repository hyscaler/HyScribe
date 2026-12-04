// SPDX-License-Identifier: AGPL-3.0-or-later

//! The page cache on disk (ADR 0027): visitors' pages kept in
//! `cache/pages/` and served again before any database work.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Uri, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use hyscribe_db::cache::{Changes, Table};
use sha2::{Digest, Sha256};

/// The mark of a response its route lets the cache keep.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Cacheable;

/// The query vars that only select content; a request with any other
/// argument is never cached.
const QUERY_VARS: [&str; 27] = [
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
    "sitemap-stylesheet",
];

/// The cookie name prefixes of WordPress's logins, post passwords, settings
/// and comment authors.
const COOKIES: [&[u8]; 4] = [b"wordpress", b"wp-", b"wp_", b"comment_author"];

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

/// The largest entry, its body and compressed copy together.
const MAX_ENTRY: usize = 8 << 20;

/// The keys noted as not kept, at most.
const MAX_PASSED: usize = 65_536;

/// New entries a second, so no request pattern writes without bound.
const FILLS_PER_SECOND: u32 = 100;

/// How long a miss waits for another request filling its key.
const FILL_WAIT: Duration = Duration::from_secs(10);

/// How often another process's purge marker is looked at.
const MARKER_EVERY: Duration = Duration::from_secs(1);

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
        let hex: String = self.0.iter().map(|b| format!("{b:02x}")).collect();
        let (folder, file) = hex.split_at(2);
        Path::new(folder).join(file)
    }
}

/// The key of a request the cache may answer, or none: the site's `home`,
/// the path and the raw query, for a `GET` or `HEAD` with no cookie of
/// WordPress's, no conditional header and only content selecting query vars.
pub fn key(home: &str, method: &Method, uri: &Uri, headers: &HeaderMap) -> Option<Key> {
    if method != Method::GET && method != Method::HEAD {
        return None;
    }
    if CONDITIONAL.iter().any(|name| headers.contains_key(name)) {
        return None;
    }
    let cookies = headers.get_all(header::COOKIE).iter();
    let named = cookies.flat_map(|value| value.as_bytes().split(|&b| b == b';'));
    let mut names = named.map(|pair| {
        let name = pair.split(|&b| b == b'=').next().unwrap_or_default();
        name.trim_ascii()
    });
    if names.any(|name| COOKIES.iter().any(|p| name.starts_with(p))) {
        return None;
    }
    let query = uri.query();
    let args = query.into_iter().flat_map(|q| q.split('&'));
    let mut vars = args.map(|arg| arg.split('=').next().unwrap_or_default());
    if !vars.all(|var| QUERY_VARS.contains(&var)) {
        return None;
    }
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
    /// The entry of a response made at `created`, with `body`.
    fn new(created: u64, response: &axum::http::response::Parts, body: Vec<u8>) -> Entry {
        let headers = response.headers.iter();
        Entry {
            created,
            status: response.status,
            headers: headers.map(|(n, v)| (n.clone(), v.clone())).collect(),
            gzip: gzip(&body),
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
        let created = u64::from_be_bytes(take(&mut rest, 8)?.try_into().ok()?);
        let status = u16::from_be_bytes(take(&mut rest, 2)?.try_into().ok()?);
        let status = StatusCode::from_u16(status).ok()?;
        let count = u32::from_be_bytes(take(&mut rest, 4)?.try_into().ok()?);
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
        let mut response = Response::new(axum::body::Body::from(match gzip {
            true => self.gzip.clone(),
            false => self.body.clone(),
        }));
        *response.status_mut() = self.status;
        let headers = response.headers_mut();
        for (name, value) in &self.headers {
            if !(gzip && name == header::CONTENT_LENGTH) {
                headers.append(name, value.clone());
            }
        }
        if gzip {
            headers.insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
            headers.append(header::VARY, HeaderValue::from_static("Accept-Encoding"));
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

/// The next length prefixed bytes of `rest`.
fn get<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
    let length = u32::from_be_bytes(take(rest, 4)?.try_into().ok()?);
    take(rest, usize::try_from(length).ok()?)
}

/// `data` as a gzip member (RFC 1952), compressed at level 6.
fn gzip(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 0xff];
    out.extend(miniz_oxide::deflate::compress_to_vec(data, 6));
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
}

/// What the cache holds in memory.
#[derive(Debug, Default)]
struct Index {
    /// Raised by each purge; a fill begun under an older one stores nothing.
    generation: u64,
    entries: HashMap<Key, Indexed>,
    total: u64,
    /// The last use, counted up.
    clock: u64,
    /// The keys being filled, each waited on through its channel.
    filling: HashMap<Key, tokio::sync::watch::Receiver<()>>,
    /// The keys whose last answer could not be kept, until when they are
    /// rendered without waiting on one another.
    passed: HashMap<Key, u64>,
    /// The second and the entries filled in it.
    fills: (u64, u32),
    /// The purge marker as last read, and when.
    marker: (Option<Vec<u8>>, Option<Instant>),
    /// When a change's purge is made again.
    repurge: Option<Instant>,
}

/// The page cache of a site (ADR 0027).
#[derive(Debug)]
pub struct PageCache {
    /// `cache/pages/`.
    root: PathBuf,
    /// `cache/pages.purge`, which another process writes to purge.
    marker: PathBuf,
    home: String,
    ttl: u64,
    max_size: u64,
    /// Tests: every entry stored is served as read back from its file.
    check: bool,
    index: Mutex<Index>,
}

/// The purge marker beside `cache`'s pages.
fn marker_path(cache: &Path) -> PathBuf {
    cache.join("pages.purge")
}

/// Purges the page cache of the installation whose cache folder is
/// `cache`, from another process: a new marker, written then renamed, and
/// the pages removed. The service sees the marker within a second.
pub fn purge_from_outside(cache: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(cache)?;
    let marker = marker_path(cache);
    let fresh = marker.with_extension(format!("purge.{}", std::process::id()));
    let token = format!("{:?} {}\n", SystemTime::now(), std::process::id());
    std::fs::write(&fresh, token)?;
    std::fs::rename(&fresh, &marker)?;
    match std::fs::remove_dir_all(cache.join("pages")) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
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
        std::fs::create_dir_all(&root)?;
        let marker = marker_path(cache);
        let index = Index {
            marker: (std::fs::read(&marker).ok(), Some(Instant::now())),
            ..Index::default()
        };
        Ok(PageCache {
            root,
            marker,
            home: home.to_owned(),
            ttl: u64::from(ttl),
            max_size,
            check: false,
            index: Mutex::new(index),
        })
    }

    /// The cache in check mode, for tests.
    #[cfg(test)]
    pub(crate) fn checking(self) -> PageCache {
        PageCache {
            check: true,
            ..self
        }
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
        index.total = 0;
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

    /// Purges when another process wrote a new marker since it was last
    /// read, at most once every [`MARKER_EVERY`], and when a change's
    /// second purge is due.
    fn follow_marker(&self, index: &mut Index) {
        if index.repurge.is_some_and(|at| at <= Instant::now()) {
            index.repurge = None;
            self.purge_locked(index);
        }
        if index.marker.1.is_some_and(|at| at.elapsed() < MARKER_EVERY) && !self.check {
            return;
        }
        let now = std::fs::read(&self.marker).ok();
        if now != index.marker.0 {
            self.purge_locked(index);
        }
        index.marker = (now, Some(Instant::now()));
    }

    /// The stored entry of `key`, if it is still fresh.
    async fn lookup(&self, key: Key) -> Option<Entry> {
        let path = {
            let mut index = self.lock();
            self.follow_marker(&mut index);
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
                if let Some(indexed) = index.entries.get_mut(&key) {
                    indexed.used = clock;
                }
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
        if let Some(gone) = index.entries.remove(&key) {
            index.total = index.total.saturating_sub(gone.size);
            let _ = std::fs::remove_file(self.root.join(key.relative_path()));
        }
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

    /// Stores `entry` under `key`, unless a purge came since the fill began
    /// or the second's fills are spent: written to a temporary file, then
    /// renamed into place. Whether it was stored.
    fn store(&self, key: Key, generation: u64, entry: &Entry) -> bool {
        let bytes = entry.encode();
        let tmp = self.root.join("tmp");
        let name = tmp.join(format!("{:032x}", tmp_name(key, generation)));
        let written = std::fs::create_dir_all(&tmp).and_then(|()| std::fs::write(&name, &bytes));
        let mut index = self.lock();
        self.follow_marker(&mut index);
        let second = now();
        if index.fills.0 != second {
            index.fills = (second, 0);
        }
        let allowed = self.check || index.fills.1 < FILLS_PER_SECOND;
        let path = self.root.join(key.relative_path());
        let placed = written.is_ok()
            && allowed
            && index.generation == generation
            && path
                .parent()
                .is_some_and(|dir| std::fs::create_dir_all(dir).is_ok())
            && std::fs::rename(&name, &path).is_ok();
        if !placed {
            let _ = std::fs::remove_file(&name);
            return false;
        }
        index.fills.1 += 1;
        index.clock += 1;
        let size = bytes.len() as u64;
        let indexed = Indexed {
            size,
            created: entry.created,
            used: index.clock,
        };
        if let Some(old) = index.entries.insert(key, indexed) {
            index.total = index.total.saturating_sub(old.size);
        }
        index.total += size;
        self.evict(&mut index);
        true
    }

    /// Removes the least recently used entries past `PAGE_CACHE_MAX_SIZE`,
    /// down to nine tenths of it.
    fn evict(&self, index: &mut Index) {
        if index.total <= self.max_size {
            return;
        }
        let mut by_use: Vec<(u64, Key)> = index.entries.iter().map(|(k, e)| (e.used, *k)).collect();
        by_use.sort_unstable_by_key(|(used, _)| *used);
        let target = self.max_size / 10 * 9;
        for (_, key) in by_use {
            if index.total <= target {
                break;
            }
            self.forget(index, key);
        }
    }
}

/// A name for a fill's temporary file no other fill shares.
fn tmp_name(key: Key, generation: u64) -> u128 {
    let mut hash = Sha256::new();
    hash.update(key.0);
    hash.update(generation.to_be_bytes());
    hash.update(format!(
        "{:?} {:?}",
        Instant::now(),
        std::thread::current().id()
    ));
    let digest: [u8; 32] = hash.finalize().into();
    digest
        .iter()
        .take(16)
        .fold(0u128, |n, b| n << 8 | u128::from(*b))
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
    let cacheable = response.extensions().get::<Cacheable>().is_some()
        && response.status() == StatusCode::OK
        && !response.headers().contains_key(header::SET_COOKIE)
        && !response
            .headers()
            .get_all(header::CACHE_CONTROL)
            .iter()
            .any(private);
    if !cacheable {
        cache.pass(key, filling.generation);
        return response;
    }
    let (parts, body) = response.into_parts();
    let body = match axum::body::to_bytes(body, usize::MAX).await {
        Ok(body) => body.to_vec(),
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    let entry = Entry::new(now(), &parts, body);
    let fits = entry.body.len() + entry.gzip.len() <= MAX_ENTRY;
    if !fits {
        cache.pass(key, filling.generation);
    }
    let stored = fits && {
        let (cache, entry) = (Arc::clone(&cache), entry.clone());
        let generation = filling.generation;
        let store = move || cache.store(key, generation, &entry);
        tokio::task::spawn_blocking(store).await.unwrap_or(false)
    };
    drop(filling);
    #[cfg(test)]
    if stored && cache.check {
        let path = cache.root.join(key.relative_path());
        let read = std::fs::read(path).ok().and_then(|b| Entry::decode(&b));
        assert_eq!(read.as_ref(), Some(&entry), "the stored entry reads back");
    }
    match stored {
        true => entry.response(gzip),
        false => Response::from_parts(parts, axum::body::Body::from(entry.body)),
    }
}

/// A `Cache-Control` that keeps the response out of shared caches.
fn private(value: &HeaderValue) -> bool {
    let value = value.to_str().unwrap_or("private").to_ascii_lowercase();
    ["private", "no-store", "no-cache"]
        .iter()
        .any(|word| value.contains(word))
}

#[cfg(test)]
pub(crate) mod tests;
