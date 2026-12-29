// SPDX-License-Identifier: AGPL-3.0-or-later

//! The embedded themes' and `wp-includes` files, with the
//! `Last-Modified` they have in the pinned release, an `ETag` from their
//! SHA-256, and conditional requests answered as Apache answers them; and
//! the files of an installed theme's or an active plugin's package, from
//! its `public/`.
//! HyScribe's own files under `/hs-admin/` (ADR 0008) have an `ETag` only.

use std::collections::BTreeMap;
use std::future::Future;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::{Duration, Instant, UNIX_EPOCH};

use axum::body::Bytes;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use hyscribe_assets::{hyscribe_file, release_file, wp_admin, wp_includes};
use hyscribe_db::DbError;
use hyscribe_phpser::urldecode;
use hyscribe_render::date::days_from_civil;
use hyscribe_render::theme::theme_file;

use crate::uploads::stays;
use crate::{Site, home_path, now, under_folder};

const THEMES: &str = "wp-content/themes/";
const PLUGINS: &str = "wp-content/plugins/";

/// How long the site's folder, as the database gave it last, answers where
/// the static files are, before the next request asks again.
pub(crate) const FOLDER_TTL: Duration = Duration::from_secs(5);

/// What a request for a static file needs of the site: the folder it is
/// installed in, read from the database at most every [`FOLDER_TTL`], so
/// the file is sent without the work of loading the page's site.
pub(crate) struct Statics {
    site: Arc<Site>,
    folder: Mutex<(Arc<str>, Instant)>,
    asking: AtomicBool,
    ttl: Duration,
}

/// Ends a refresh of the folder, even one dropped half way.
struct Asking<'a>(&'a AtomicBool);

impl Drop for Asking<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Statics {
    /// Static files for `site`, whose own address gives the folder until
    /// `ttl` has passed.
    pub(crate) fn new(site: Arc<Site>, ttl: Duration) -> Arc<Statics> {
        let folder = Arc::from(home_path(&site.option("siteurl")));
        Arc::new(Statics {
            site,
            folder: Mutex::new((folder, Instant::now())),
            asking: AtomicBool::new(false),
            ttl,
        })
    }

    /// The site's folder; the request that finds it stale asks the
    /// database again while the others go on with the old one. A database
    /// that does not answer leaves it as it was.
    async fn folder(&self) -> Arc<str> {
        self.folder_from(|| self.site.reloaded()).await
    }

    /// [`Self::folder`] with the way the site is read again given, so a
    /// test can hold the read open.
    async fn folder_from<F, R>(&self, reload: F) -> Arc<str>
    where
        F: FnOnce() -> R,
        R: Future<Output = Result<Site, DbError>>,
    {
        let read = || self.folder.lock().unwrap_or_else(PoisonError::into_inner);
        let stale = read().1.elapsed() >= self.ttl;
        if stale && !self.asking.swap(true, Ordering::AcqRel) {
            let _asking = Asking(&self.asking);
            let fresh = reload().await;
            let folder = fresh.map(|fresh| Arc::from(home_path(&fresh.option("siteurl"))));
            let mut kept = read();
            if let Ok(folder) = folder {
                kept.0 = folder;
            }
            kept.1 = Instant::now();
        }
        Arc::clone(&read().0)
    }

    /// The file a request asks for, if it is a GET or HEAD for one: an
    /// upload, an embedded file, an installed theme's or an active
    /// plugin's, as the page's route would send it.
    async fn answer(&self, method: &Method, path: &str, headers: &HeaderMap) -> Option<Response> {
        let candidate = ["/wp-includes/", "/wp-content/", "/hs-admin/"]
            .iter()
            .any(|tree| path.contains(tree));
        let bodiless = !headers.contains_key(header::CONTENT_LENGTH)
            && !headers.contains_key(header::TRANSFER_ENCODING);
        if !(method == Method::GET || method == Method::HEAD) || !candidate || !bodiless {
            return None;
        }
        let folder = self.folder().await;
        // The screens' `.php` names are redirected by the page's route.
        let inner = under_folder(&folder, path).filter(|inner| !inner.ends_with(".php"))?;
        let now = now() as u64;
        if let Some(upload) =
            crate::uploads::serve::serve(&self.site, inner, headers, (now, method == Method::HEAD))
                .await
        {
            return Some(upload);
        }
        let file = static_file(inner, headers, now)
            .or_else(|| installed_theme_file(&self.site, inner, headers, now));
        if file.is_some() || !inner.trim_start_matches('/').starts_with(PLUGINS) {
            return file;
        }
        // Asked anew: the site here is the one the service started with.
        let active = self.site.db.option("active_plugins").await.ok().flatten();
        installed_plugin_file(&self.site, active.as_deref(), inner, headers, now)
    }
}

/// Sends a static file before anything loads the site, and anything else
/// on to `next`.
pub(crate) async fn fast(
    State(statics): State<Arc<Statics>>,
    request: Request,
    next: Next,
) -> Response {
    let (method, uri, headers) = (request.method(), request.uri(), request.headers());
    match statics.answer(method, uri.path(), headers).await {
        Some(response) => response,
        None => next.run(request).await,
    }
}

/// The types the web server sends files with, by extension, as for the
/// embedded themes' files; a file of another kind gets none.
const TYPES: [(&str, &str); 16] = [
    ("css", "text/css"),
    ("eot", "application/vnd.ms-fontobject"),
    ("gif", "image/gif"),
    ("html", "text/html"),
    ("jpg", "image/jpeg"),
    ("js", "text/javascript"),
    ("json", "application/json"),
    ("md", "text/markdown"),
    ("mp4", "video/mp4"),
    ("png", "image/png"),
    ("svg", "image/svg+xml"),
    ("ttf", "font/ttf"),
    ("txt", "text/plain"),
    ("webp", "image/webp"),
    ("woff", "font/woff"),
    ("woff2", "font/woff2"),
];

/// `/wp-content/themes/<slug>/<file>` of a theme installed as a package,
/// from its `public/`.
pub(crate) fn installed_theme_file(
    site: &Site,
    path: &str,
    headers: &HeaderMap,
    now: u64,
) -> Option<Response> {
    let themes = site.extensions.as_ref()?.themes();
    let path = path
        .strip_prefix('/')
        .unwrap_or(path)
        .strip_prefix(THEMES)?;
    let (slug, file) = path.split_once('/')?;
    if !stays(slug) {
        return None;
    }
    package_file(&themes.join(slug), file, headers, now)
}

/// `/wp-content/plugins/<id>/<file>` of a plugin installed as a package,
/// from its `public/`, while it is approved and `active`, the stored
/// `active_plugins`, names the file it replaces. A renamed plugin is served
/// under its own id, and a disabled one still, as the web server sends a
/// plugin's files whatever its state.
pub(crate) fn installed_plugin_file(
    site: &Site,
    active: Option<&[u8]>,
    path: &str,
    headers: &HeaderMap,
    now: u64,
) -> Option<Response> {
    let plugins = site.extensions.as_ref()?.plugins();
    let path = path
        .strip_prefix('/')
        .unwrap_or(path)
        .strip_prefix(PLUGINS)?;
    let (id, file) = path.split_once('/')?;
    let listed = hyscribe_admin::plugins::option_array(active).unwrap_or_default();
    let installed = hyscribe_ext::installed::list(plugins)
        .into_iter()
        .find(|installed| installed.manifest.id == id && installed.approved)?;
    // A plugin's manifest always names the file it replaces.
    let replaces = installed.manifest.replaces.unwrap_or_default();
    if !crate::extensions::files(&listed).contains(&replaces) {
        return None;
    }
    package_file(&installed.folder, file, headers, now)
}

/// `file` of the `public/` of an installed `package`, as the web server
/// sends static files, with `Last-Modified` and an `ETag` from its size and
/// time. A path that is not a plain file inside `public/` (`..`, a hidden
/// name, a link leading out) and PHP source are not found.
fn package_file(package: &Path, file: &str, headers: &HeaderMap, now: u64) -> Option<Response> {
    // Apache decodes the path, a `+` staying a `+`.
    let decoded = String::from_utf8(urldecode(file.replace('+', "%2B").as_bytes())).ok()?;
    let name = decoded.rsplit('/').next().unwrap_or_default();
    let extension = name
        .rsplit_once('.')
        .map_or("", |(_, e)| e)
        .to_ascii_lowercase();
    let php = extension.starts_with("php") || extension == "phtml" || extension == "phar";
    if php || !decoded.split('/').all(stays) {
        return None;
    }
    let public = package.join("public").canonicalize().ok()?;
    let file = public.join(&decoded).canonicalize().ok()?;
    let meta = std::fs::metadata(&file)
        .ok()
        .filter(|_| file.starts_with(&public))?;
    let bytes = std::fs::read(&file).ok().filter(|_| meta.is_file())?;
    let since = meta.modified().ok();
    let since = since.and_then(|at| at.duration_since(UNIX_EPOCH).ok());
    let modified = since.unwrap_or_default().as_secs();
    let etag = format!("\"{:x}-{:x}\"", meta.len(), modified);
    let kind = TYPES.iter().find(|(known, _)| *known == extension);
    let kind = kind.map_or("", |(_, kind)| kind);
    Some(conditional(
        headers,
        (kind, bytes),
        (Some(modified), etag),
        now,
    ))
}

/// What an embedded file is sent with, made once: its headers as values
/// ready to copy, since the file never changes while the binary runs.
struct Prepared {
    content_type: &'static str,
    bytes: &'static [u8],
    modified: Option<u64>,
    etag: String,
    headers: [(header::HeaderName, Option<HeaderValue>); 3],
}

impl Prepared {
    fn new(
        content_type: &'static str,
        bytes: &'static [u8],
        (modified, etag): (Option<u64>, String),
    ) -> Prepared {
        let kind = HeaderValue::from_static(content_type);
        let last_modified = modified
            .map(|modified| httpdate::fmt_http_date(UNIX_EPOCH + Duration::from_secs(modified)))
            .and_then(|date| HeaderValue::try_from(date).ok());
        let tag = HeaderValue::try_from(etag.as_str()).ok();
        Prepared {
            content_type,
            bytes,
            modified,
            headers: [
                (
                    header::CONTENT_TYPE,
                    Some(kind).filter(|kind| !kind.is_empty()),
                ),
                (header::LAST_MODIFIED, last_modified),
                (header::ETAG, tag),
            ],
            etag,
        }
    }

    /// The file, answering `headers`' preconditions at `now`. A request
    /// with none gets the headers as they were made.
    fn respond(&self, headers: &HeaderMap, now: u64) -> Response {
        if PRECONDITIONS.iter().any(|name| headers.contains_key(name)) {
            let (kind, bytes) = (self.content_type, self.bytes);
            return conditional(
                headers,
                (kind, bytes),
                (self.modified, self.etag.clone()),
                now,
            );
        }
        let mut response = Response::new(axum::body::Body::from(Bytes::from_static(self.bytes)));
        let set = response.headers_mut();
        for (name, value) in &self.headers {
            if let Some(value) = value {
                set.insert(name.clone(), value.clone());
            }
        }
        response
    }
}

/// The request headers [`precondition`] reads.
const PRECONDITIONS: [header::HeaderName; 4] = [
    header::IF_MATCH,
    header::IF_UNMODIFIED_SINCE,
    header::IF_NONE_MATCH,
    header::IF_MODIFIED_SINCE,
];

/// The embedded files made so far, by path. Only paths of files in the
/// binary get an entry, so it holds no more than they are.
static PREPARED: RwLock<BTreeMap<String, &'static Prepared>> = RwLock::new(BTreeMap::new());

/// The embedded file at `path` (without its leading slash): HyScribe's own
/// under `hs-admin/`, which have an `ETag` only, or the release's with the
/// modification time it has there.
fn prepared(path: &str) -> Option<&'static Prepared> {
    let kept = || PREPARED.read().unwrap_or_else(PoisonError::into_inner);
    if let Some(known) = kept().get(path) {
        return Some(known);
    }
    let made =
        if let Some((kind, bytes, sha)) = path.strip_prefix("hs-admin/").and_then(hyscribe_file) {
            Prepared::new(kind, bytes, (None, format!("\"{sha}\"")))
        } else {
            let (kind, bytes) = path
                .strip_prefix(THEMES)
                .and_then(|theme| theme.split_once('/'))
                .and_then(|(slug, file)| theme_file(slug, file))
                .or_else(|| wp_includes(path.strip_prefix("wp-includes/")?))
                .or_else(|| wp_admin(path.strip_prefix("hs-admin/")?))?;
            // Every served file is in the release (`theme_files_match_php`),
            // the admin's under `wp-admin`.
            let release = match path.strip_prefix("hs-admin/") {
                Some(admin) => format!("wp-admin/{admin}"),
                None => path.to_string(),
            };
            let (modified, sha) = release_file(&release).unwrap_or_default();
            Prepared::new(kind, bytes, (Some(modified), format!("\"{sha}\"")))
        };
    let made: &'static Prepared = Box::leak(Box::new(made));
    PREPARED
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(path.to_string(), made);
    Some(made)
}

/// The embedded file at `path`, answering `headers`' preconditions at Unix
/// time `now`.
pub(crate) fn static_file(path: &str, headers: &HeaderMap, now: u64) -> Option<Response> {
    let path = path.strip_prefix('/').unwrap_or(path);
    Some(prepared(path)?.respond(headers, now))
}

/// A file of `content_type` (none if empty) last modified at Unix time
/// `modified`, if known, with the entity tag `etag`, answering `headers`'
/// preconditions at `now`.
pub(crate) fn conditional(
    headers: &HeaderMap,
    (content_type, bytes): (&str, impl IntoResponse),
    (modified, etag): (Option<u64>, String),
    now: u64,
) -> Response {
    let status = precondition(headers, &etag, modified, now);
    let mut response = match status {
        StatusCode::OK => bytes.into_response(),
        status => status.into_response(),
    };
    let set = response.headers_mut();
    let content_type = HeaderValue::try_from(content_type).ok();
    match content_type.filter(|kind| !kind.is_empty() && status != StatusCode::NOT_MODIFIED) {
        Some(kind) => set.insert(header::CONTENT_TYPE, kind),
        None => set.remove(header::CONTENT_TYPE),
    };
    let last_modified = modified
        .map(|modified| httpdate::fmt_http_date(UNIX_EPOCH + Duration::from_secs(modified)));
    let values = [
        (header::LAST_MODIFIED, last_modified),
        (header::ETAG, Some(etag)),
    ];
    for (name, value) in values.into_iter().flat_map(|(name, value)| {
        value
            .and_then(|value| HeaderValue::try_from(value).ok())
            .map(|value| (name, value))
    }) {
        set.insert(name, value);
    }
    response
}

/// Apache's `ap_meets_conditions()` for a GET or HEAD, as RFC 9110 orders
/// it: 412 when `If-Match` fails, or without one `If-Unmodified-Since`; 304
/// when `If-None-Match` matches, or without one `If-Modified-Since` (a past
/// date) does; else 200.
/// Without a modification time, the dates are not compared.
fn precondition(headers: &HeaderMap, etag: &str, modified: Option<u64>, now: u64) -> StatusCode {
    let value = |name| headers.get(name).and_then(|v| v.to_str().ok());
    let date = |name| value(name).filter(|_| modified.is_some());
    let modified = modified.unwrap_or_default() as i64;
    let listed = |list: &str, weak: bool| {
        list.split(',')
            .map(str::trim)
            .any(|tag| tag == "*" || tag == etag || weak && tag.strip_prefix("W/") == Some(etag))
    };
    let failed = match value(header::IF_MATCH) {
        Some(list) => !listed(list, false),
        None => date(header::IF_UNMODIFIED_SINCE)
            .and_then(http_date)
            .is_some_and(|since| since < modified),
    };
    if failed {
        return StatusCode::PRECONDITION_FAILED;
    }
    let unchanged = match value(header::IF_NONE_MATCH) {
        Some(list) => listed(list, true),
        // A date Apache cannot read counts as one before the file's.
        None => date(header::IF_MODIFIED_SINCE)
            .and_then(http_date)
            .is_some_and(|since| since >= modified && since <= now as i64),
    };
    if unchanged {
        StatusCode::NOT_MODIFIED
    } else {
        StatusCode::OK
    }
}

/// `apr_date_parse_http()`: the Unix time of an RFC 1123, RFC 850 or
/// asctime date, its first word (the weekday) skipped and anything after
/// the time ignored; `None` for anything else or a time before 1970.
pub fn http_date(text: &str) -> Option<i64> {
    const MONTHS: [&[u8]; 12] = [
        b"Jan", b"Feb", b"Mar", b"Apr", b"May", b"Jun", b"Jul", b"Aug", b"Sep", b"Oct", b"Nov",
        b"Dec",
    ];
    let (_, rest) = text.trim_start().split_once(' ')?;
    let bytes = rest.as_bytes();
    let fits = |mask: &[u8]| {
        let padded = bytes.iter().chain(std::iter::repeat(&0));
        mask.iter().zip(padded).all(|(m, b)| match m {
            b'@' => b.is_ascii_uppercase(),
            b'$' => b.is_ascii_lowercase(),
            b'#' => b.is_ascii_digit(),
            b'~' => *b == b' ' || b.is_ascii_digit(),
            literal => b == literal,
        })
    };
    // Spaces read as 0, for asctime's padded day.
    let number = |at: usize, len: usize| {
        let digits = bytes.iter().skip(at).take(len);
        digits.fold(0, |n, b| n * 10 + i64::from(b.saturating_sub(b'0')))
    };
    // The year, the day, and where the month and time start.
    let (year, day, month, time) = if fits(b"## @$$ #### ##:##:## ") {
        (number(7, 4), number(0, 2), 3, 12)
    } else if fits(b"##-@$$-## ##:##:## ") {
        let year = number(7, 2);
        (
            if year < 70 { 2000 } else { 1900 } + year,
            number(0, 2),
            3,
            10,
        )
    } else if fits(b"@$$ ~# ##:##:## ####") {
        (number(16, 4), number(4, 2), 0, 7)
    } else if fits(b"# @$$ #### ##:##:## ") {
        (number(6, 4), number(0, 1), 2, 11)
    } else {
        return None;
    };
    let name = || bytes.iter().skip(month).take(3);
    let month = MONTHS.iter().position(|m| m.iter().eq(name()))? as i64 + 1;
    let (hour, minute, second) = (number(time, 2), number(time + 3, 2), number(time + 6, 2));
    let years = year - 1900;
    // February 29 only in leap years, by APR's own test.
    let leap = years & 3 == 0 && (years % 100 != 0 || years % 400 == 100);
    let last = match month {
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 31,
    };
    let valid = years >= 0 && (1..=last).contains(&day) && hour < 24 && minute < 60 && second < 62;
    let unix = days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second;
    (valid && unix >= 0).then_some(unix)
}

#[cfg(test)]
mod tests;
