// SPDX-License-Identifier: AGPL-3.0-or-later

//! `/wp-content/uploads/...` from the uploads folder, as Apache serves a
//! site's uploads: the file's bytes, never run, with `Last-Modified` and an
//! `ETag` from its size and time, and conditional requests answered. Uploads
//! kept in a bucket are sent to the public URL, or streamed from the bucket
//! in ranges of the object, never held whole (ADR 0029), and a file of the
//! folder is streamed from its open descriptor the same way, with `Range`
//! honoured and a HEAD answered without reading. A path that is not a plain
//! file inside the folder (`..`, a hidden name, a link leading out) is not
//! found. Images, audio, video, PDFs, plain
//! text and the style sheets, scripts and data an extension writes
//! (`.css`, `.js`, `.json`, `.map`, `.csv`) are shown in the browser with
//! their type; any other file, HTML and SVG among them, is sent as a
//! download, so nothing uploaded runs as the site's own page. A file in a folder whose `.htaccess` denies
//! everything, as WooCommerce keeps its downloads and logs, is forbidden, as
//! Apache forbids it (see `htaccess`).

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse as _, Response};
use hyper::body::{Frame, SizeHint};
use hyscribe_image::upload::wp_check_filetype;
use hyscribe_phpser::urldecode;

use super::Place;
use super::range::{Range, parse};
use super::remote::Remote;
use super::store::Local;
use crate::Site;

/// The URL path the uploads folder is served at.
const PREFIX: &str = "/wp-content/uploads/";

/// The type of a file of the types an extension writes for the web
/// (`own`, ADR 0034): style sheets, scripts and data, shown with their own
/// type where a browser takes them from a page. Markup, a vector picture and
/// anything else stay downloads, and nosniff keeps any of these from being
/// read as another type.
fn written(name: &str) -> Option<&'static str> {
    let (_, kind) = name.rsplit_once('.')?;
    let kind = match kind.to_ascii_lowercase().as_str() {
        "css" => "text/css",
        "js" => "text/javascript",
        "json" | "map" => "application/json",
        "csv" => "text/csv",
        _ => return None,
    };
    Some(kind)
}

/// The type a file is shown with, `None` for one only downloaded.
fn shown(name: &str) -> Option<&'static str> {
    if let Some(kind) = written(name) {
        return Some(kind);
    }
    let (_, kind) = wp_check_filetype(name, false)?;
    let shown = ["image/", "audio/", "video/"]
        .iter()
        .any(|group| kind.starts_with(group))
        && kind != "image/svg+xml";
    (shown || kind == "application/pdf" || kind == "text/plain").then_some(kind)
}

/// Whether a folder on the way to `path` below `dir`, the uploads folder
/// itself included, has an `.htaccess` that denies every request. The walk
/// ends at the first folder that is not there: nothing below it is.
pub(super) fn denied(dir: &std::path::Path, path: &str) -> bool {
    let mut folder = dir.to_path_buf();
    if super::htaccess::denies(&folder) {
        return true;
    }
    let mut steps = path.split('/');
    steps.next_back();
    for step in steps {
        folder.push(step);
        if !folder.is_dir() {
            return false;
        }
        if super::htaccess::denies(&folder) {
            return true;
        }
    }
    false
}

/// How many reads from a bucket or a file run at once. A permit is held
/// only while one read is in flight (the stat, or one chunk), never while a client
/// takes its time, so slow clients cannot starve the others.
const READERS: usize = 32;

/// How long a read waits for its turn before the request is told to come back.
const WAIT: std::time::Duration = std::time::Duration::from_secs(1);

/// The longest one read from the bucket or a file is waited for.
const READ_TIME: std::time::Duration = std::time::Duration::from_secs(30);

/// The longest a client may leave the body before it asks for the next chunk.
const IDLE: std::time::Duration = std::time::Duration::from_secs(60);

/// The bytes read for one chunk of a body.
const CHUNK: u64 = 4 << 20;

/// The longest the stat of an object takes to answer once it has its turn.
#[cfg(not(test))]
const STAT_TIME: std::time::Duration = std::time::Duration::from_secs(5);
#[cfg(test)]
const STAT_TIME: std::time::Duration = std::time::Duration::from_millis(300);

static READS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(READERS);

/// The header value of `text`, which holds only digits and letters.
pub(super) fn ascii(text: String) -> HeaderValue {
    HeaderValue::try_from(text).unwrap_or(HeaderValue::from_static(""))
}

/// A turn at a read, waited for briefly.
async fn turn() -> Option<tokio::sync::SemaphorePermit<'static>> {
    tokio::time::timeout(WAIT, READS.acquire()).await.ok()?.ok()
}

/// The upload at the URL path `path`, answering `headers`' preconditions
/// at `now`, with no body for a HEAD; `None` for a path outside the uploads
/// or a file not there.
pub(crate) async fn serve(
    site: &Site,
    path: &str,
    headers: &HeaderMap,
    (now, head): (u64, bool),
) -> Option<Response> {
    let uploads = site.uploads.as_ref()?;
    let relative = path.strip_prefix(PREFIX)?;
    // Apache decodes the path, a `+` staying a `+`.
    let decoded = urldecode(relative.replace('+', "%2B").as_bytes());
    let decoded = String::from_utf8(decoded).ok()?;
    if !decoded.split('/').all(super::stays) {
        return None;
    }
    match uploads.place() {
        Place::Folder(local) => folder(local, &decoded, headers, (now, head)),
        // Personal data exports are served from this machine, never from the bucket.
        Place::Bucket(_) if super::private(&decoded) => {
            folder(uploads.exports.as_deref()?, &decoded, headers, (now, head))
        }
        Place::Bucket(remote) => bucket(remote, &decoded, headers, now).await,
    }
}

/// `Content-Disposition: attachment` for a file the browser must not show.
fn download(response: &mut Response, kind: Option<&str>) {
    if kind.is_none() {
        let download = HeaderValue::from_static("attachment");
        response
            .headers_mut()
            .insert(header::CONTENT_DISPOSITION, download);
    }
}

/// `decoded` from the uploads folder, streamed from the file opened.
fn folder(
    local: &Local,
    decoded: &str,
    headers: &HeaderMap,
    (now, head): (u64, bool),
) -> Option<Response> {
    // Apache checks access before it looks for the file, so a file that is
    // not there is forbidden too, and no file is opened for a denied one.
    if denied(local.dir(), decoded) {
        return Some(StatusCode::FORBIDDEN.into_response());
    }
    let opened = local.open(decoded)?;
    let (size, modified) = (opened.size, opened.modified);
    let etag = format!("\"{size:x}-{modified:x}\"");
    let name = decoded.rsplit('/').next().unwrap_or_default();
    let kind = shown(name);
    let kind_header = kind.unwrap_or("application/octet-stream");
    let mut response = crate::files::conditional(
        headers,
        (kind_header, ""),
        (Some(modified), etag.clone()),
        now,
    );
    download(&mut response, kind);
    let part = partial(&mut response, headers, &etag, size);
    if let Some((first, length)) = part.filter(|(_, length)| *length > 0 && !head) {
        let source = Source::File(Arc::new(opened.file));
        *response.body_mut() = Body::new(Streamed::new(source, first, length));
    }
    Some(response)
}

/// `response`, a 200, made the part of an object of `size` bytes that
/// `headers` ask for, with the `Range` and `If-Range` rules; the first byte
/// and the length of what is to be sent, `None` when the response is final:
/// not a 200, or a range the object cannot give.
fn partial(
    response: &mut Response,
    headers: &HeaderMap,
    etag: &str,
    size: u64,
) -> Option<(u64, u64)> {
    let accept = HeaderValue::from_static("bytes");
    response.headers_mut().insert(header::ACCEPT_RANGES, accept);
    if response.status() != StatusCode::OK {
        return None;
    }
    // `If-Range` asks for the part only when it names this object's tag.
    let value = |name| headers.get(name).and_then(|value| value.to_str().ok());
    let whole = value(header::IF_RANGE).is_some_and(|tag| tag != etag);
    let asked = value(header::RANGE).filter(|_| !whole);
    let (first, last) = match parse(asked, size) {
        Range::Whole => (0, size.saturating_sub(1)),
        Range::Part(first, last) => {
            *response.status_mut() = StatusCode::PARTIAL_CONTENT;
            let part = format!("bytes {first}-{last}/{size}");
            response
                .headers_mut()
                .insert(header::CONTENT_RANGE, ascii(part));
            (first, last)
        }
        Range::Unsatisfiable => {
            *response.status_mut() = StatusCode::RANGE_NOT_SATISFIABLE;
            let all = ascii(format!("bytes */{size}"));
            response.headers_mut().insert(header::CONTENT_RANGE, all);
            return None;
        }
    };
    let length = if size == 0 { 0 } else { last - first + 1 };
    response
        .headers_mut()
        .insert(header::CONTENT_LENGTH, HeaderValue::from(length));
    Some((first, length))
}

/// The answer while the bucket cannot be read, to ask again in `seconds`.
fn come_back(seconds: &'static str) -> Response {
    let after = [(header::RETRY_AFTER, HeaderValue::from_static(seconds))];
    (StatusCode::SERVICE_UNAVAILABLE, after).into_response()
}

/// `decoded` from the bucket: moved to the public URL when there is one,
/// else streamed.
async fn bucket(
    remote: &Arc<Remote>,
    decoded: &str,
    headers: &HeaderMap,
    now: u64,
) -> Option<Response> {
    if let Some(public) = remote.public() {
        let encoded = hyscribe_phpser::rawurlencode(decoded.as_bytes());
        let encoded = String::from_utf8_lossy(&encoded).replace("%2F", "/");
        let location = HeaderValue::try_from(format!("{public}/{encoded}")).ok()?;
        let moved = (
            StatusCode::MOVED_PERMANENTLY,
            [(header::LOCATION, location)],
        );
        return Some(moved.into_response());
    }
    if remote.known_missing(decoded) {
        return None;
    }
    let started = tokio::time::Instant::now();
    let Some(permit) = turn().await else {
        return Some(come_back("1"));
    };
    let (reader, file) = (Arc::clone(remote), decoded.to_string());
    // The permit stays with the read until the bucket answers, so a slow
    // bucket cannot be given more reads than there are permits.
    let stat = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        reader.stat(&file)
    });
    let left = STAT_TIME.saturating_sub(started.elapsed());
    let meta = tokio::time::timeout(left, stat).await;
    // Not a 404: a CDN may keep one, and a crawler drops the picture.
    let Ok(Ok(Ok(meta))) = meta else {
        return Some(come_back("30"));
    };
    let meta = meta?;
    let etag = meta.etag.clone().unwrap_or_else(|| {
        format!(
            "\"{:x}-{:x}\"",
            meta.size,
            meta.modified.unwrap_or_default()
        )
    });
    let name = decoded.rsplit('/').next().unwrap_or_default();
    let kind = shown(name);
    let kind_header = kind.unwrap_or("application/octet-stream");
    let mut response = crate::files::conditional(
        headers,
        (kind_header, ""),
        (meta.modified, etag.clone()),
        now,
    );
    download(&mut response, kind);
    let part = partial(&mut response, headers, &etag, meta.size);
    if let Some((first, length)) = part.filter(|(_, length)| *length > 0) {
        let source = Source::Bucket(Arc::clone(remote), decoded.to_string());
        *response.body_mut() = Body::new(Streamed::new(source, first, length));
    }
    Some(response)
}

/// Where the bytes of a body are read from.
#[derive(Clone)]
pub(super) enum Source {
    /// An object of the bucket, by its path.
    Bucket(Arc<Remote>, String),
    /// A file of the uploads folder, as it was opened.
    File(Arc<std::fs::File>),
}

impl Source {
    /// The bytes `first` to `last`, both included; `None` when they cannot
    /// be read, as when a file is cut short after it was opened.
    fn read(&self, first: u64, last: u64) -> Option<Vec<u8>> {
        match self {
            Source::Bucket(remote, file) => remote.range(file, (first, last)),
            Source::File(file) => read_file(file, first, last),
        }
    }
}

/// The bytes `first` to `last` of `file`, `None` if it ends before `last`
/// or cannot be read. A chunk is at most `CHUNK` bytes.
fn read_file(mut file: &std::fs::File, first: u64, last: u64) -> Option<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut bytes = vec![0; usize::try_from(last - first + 1).unwrap_or_default()];
    file.seek(SeekFrom::Start(first))
        .and_then(|_| file.read_exact(&mut bytes))
        .ok()?;
    Some(bytes)
}

/// One chunk's in-flight read: held by the body itself, so dropping the
/// body drops the read in place rather than racing an aborted task.
type Pending = Pin<Box<dyn std::future::Future<Output = Option<Vec<u8>>> + Send>>;

/// A range of an object or file sent in chunks, each read as the client
/// takes the one before, so what is held is one chunk, not the file.
pub(super) struct Streamed {
    source: Source,
    next: u64,
    last: u64,
    left: u64,
    pending: Option<Pending>,
    /// When the client last took a chunk.
    taken: std::time::Instant,
}

impl Streamed {
    /// The `length` bytes from `first` of `source`, `length` above zero.
    pub(super) fn new(source: Source, first: u64, length: u64) -> Streamed {
        Streamed {
            source,
            next: first,
            last: first + length - 1,
            left: length,
            pending: None,
            taken: std::time::Instant::now(),
        }
    }
}

impl hyper::body::Body for Streamed {
    type Data = Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, std::io::Error>>> {
        let this = self.get_mut();
        let mut pending: Pending = match this.pending.take() {
            Some(pending) => pending,
            None => {
                if this.next > this.last {
                    return Poll::Ready(None);
                }
                if this.taken.elapsed() > IDLE {
                    return Poll::Ready(Some(Err(std::io::Error::other(
                        "the client stopped reading",
                    ))));
                }
                let first = this.next;
                let end = first.saturating_add(CHUNK - 1).min(this.last);
                this.next = end + 1;
                let source = this.source.clone();
                Box::pin(async move {
                    let _turn = turn().await?;
                    let read = tokio::task::spawn_blocking(move || source.read(first, end));
                    // A read that took too long or broke is no bytes.
                    tokio::time::timeout(READ_TIME, read)
                        .await
                        .ok()
                        .and_then(Result::ok)
                        .flatten()
                })
            }
        };
        let Poll::Ready(read) = std::future::Future::poll(pending.as_mut(), cx) else {
            this.pending = Some(pending);
            return Poll::Pending;
        };
        Poll::Ready(Some(match read {
            Some(bytes) => {
                this.left = this.left.saturating_sub(bytes.len() as u64);
                this.taken = std::time::Instant::now();
                Ok(Frame::data(Bytes::from(bytes)))
            }
            None => Err(std::io::Error::other("an upload could not be read")),
        }))
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(self.left)
    }
}

#[cfg(test)]
pub(crate) mod tests;
