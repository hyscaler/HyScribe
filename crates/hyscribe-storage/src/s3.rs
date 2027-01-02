// SPDX-License-Identifier: AGPL-3.0-or-later

//! The S3 API: Amazon S3 and the services that speak it (Cloudflare R2,
//! Backblaze B2, DigitalOcean Spaces, Wasabi, MinIO, Ceph, Google Cloud
//! Storage's interoperability API), path-style or virtual-hosted, every
//! request signed with Signature Version 4.

use std::collections::HashSet;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::UNIX_EPOCH;

use crate::http::{Endpoint, EndpointError, Request, Response, Transport};
use crate::sigv4::{Canonical, Credentials, Scope, s3_headers, sha256_hex};
use crate::util::encode;
use crate::{Condition, Error, Key, Meta, Object, Objects, PutOptions, Stored, xml};

/// The most bytes of an error body read.
const ERROR_BODY: usize = 64 << 10;

/// The most bytes of a listing page read.
const PAGE_BODY: usize = 8 << 20;

/// The most pages of a listing read.
const MAX_PAGES: usize = 1000;

/// Where requests get their credentials: fixed keys, or a role's.
pub trait Provider: Send + Sync {
    /// The credentials to sign a request with now.
    fn credentials(&self) -> Result<Credentials, Error>;
}

impl Provider for Credentials {
    fn credentials(&self) -> Result<Credentials, Error> {
        Ok(self.clone())
    }
}

/// The time requests are signed at, in seconds since the epoch.
type Clock = Box<dyn Fn() -> i64 + Send + Sync>;

/// Keys with a `Condition::Absent` put under way while
/// `STORAGE_CONDITIONAL_PUT=no`. Only active puts stay in the set, freed on drop.
#[derive(Default)]
struct KeyLocks {
    held: Mutex<HashSet<String>>,
    freed: Condvar,
}

/// Removes its key from [`KeyLocks`] when dropped, on return, error or panic.
struct KeyGuard<'a> {
    locks: &'a KeyLocks,
    key: String,
}

impl KeyLocks {
    fn held(&self) -> MutexGuard<'_, HashSet<String>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits until no other put holds `key`, then holds it until the guard drops.
    fn lock(&self, key: &str) -> KeyGuard<'_> {
        let mut held = self.held();
        while held.contains(key) {
            let woken = self.freed.wait(held);
            held = woken.unwrap_or_else(PoisonError::into_inner);
        }
        held.insert(key.to_string());
        KeyGuard {
            locks: self,
            key: key.to_string(),
        }
    }
}

impl Drop for KeyGuard<'_> {
    fn drop(&mut self) {
        self.locks.held().remove(&self.key);
        self.locks.freed.notify_all();
    }
}

/// A bucket.
pub struct S3 {
    transport: Transport,
    bucket: String,
    region: String,
    path_style: bool,
    conditional_put: bool,
    locks: KeyLocks,
    credentials: Arc<dyn Provider>,
    clock: Clock,
}

impl std::fmt::Debug for S3 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("S3")
            .field("bucket", &self.bucket)
            .field("endpoint", self.transport.endpoint())
            .finish_non_exhaustive()
    }
}

/// Whether `bucket` is a name S3 gives: 3 to 63 characters, lower case
/// letters, digits, dots and hyphens, starting and ending with a letter or
/// digit. Services of other makers keep to it.
pub fn valid_bucket(bucket: &str) -> bool {
    let edge = |c: Option<char>| c.is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    (3..=63).contains(&bucket.len())
        && bucket
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-'))
        && edge(bucket.chars().next())
        && edge(bucket.chars().next_back())
}

/// The endpoint requests go to: `url` when it is given, else AWS's for
/// `region`; with virtual-hosted addressing (not `path_style`) the bucket's
/// name leads the host.
pub fn endpoint(
    url: Option<&str>,
    (bucket, region): (&str, &str),
    path_style: bool,
    allow_plain: bool,
) -> Result<Endpoint, EndpointError> {
    let default = format!("https://s3.{region}.amazonaws.com");
    let mut endpoint = Endpoint::parse(url.unwrap_or(&default), allow_plain)?;
    if !path_style {
        endpoint.host = format!("{bucket}.{}", endpoint.host);
    }
    Ok(endpoint)
}

impl S3 {
    /// The bucket `bucket` of `region`, reached through `transport`, whose
    /// endpoint `endpoint()` made for the same addressing.
    pub fn new(
        transport: Transport,
        (bucket, region): (String, String),
        path_style: bool,
        credentials: Arc<dyn Provider>,
    ) -> S3 {
        let clock = Box::new(|| {
            let since = std::time::SystemTime::now().duration_since(UNIX_EPOCH);
            since.map_or(0, |since| {
                i64::try_from(since.as_secs()).unwrap_or_default()
            })
        });
        S3 {
            transport,
            bucket,
            region,
            path_style,
            conditional_put: true,
            locks: KeyLocks::default(),
            credentials,
            clock,
        }
    }

    /// Sets whether `Condition::Absent` sends `If-None-Match: *` (the default)
    /// or checks with `HEAD` under an in-process per-key lock instead.
    #[must_use]
    pub fn with_conditional_put(mut self, conditional: bool) -> S3 {
        self.conditional_put = conditional;
        self
    }

    /// The bucket signed with the time `clock` gives.
    #[cfg(test)]
    fn at(self, clock: impl Fn() -> i64 + Send + Sync + 'static) -> S3 {
        S3 {
            clock: Box::new(clock),
            ..self
        }
    }

    /// Makes the bucket, for the tests that need one.
    #[cfg(any(test, feature = "testing"))]
    pub fn create_bucket(&self) -> Result<(), Error> {
        let response = self.call("PUT", (None, &[]), &[], &[], ERROR_BODY)?;
        match response.status {
            200 => Ok(()),
            _ => Err(failed(&response)),
        }
    }

    /// The path of `key`, or of the bucket.
    fn path(&self, key: Option<&str>) -> String {
        let bucket = match self.path_style {
            true => format!("/{}", encode(&self.bucket, false)),
            false => String::new(),
        };
        match key {
            Some(key) => format!("{bucket}/{}", encode(key, true)),
            None if self.path_style => bucket,
            None => "/".to_string(),
        }
    }

    /// One signed request and its answer.
    fn call(
        &self,
        method: &'static str,
        target: (Option<&str>, &[(&str, &str)]),
        extra: &[(&str, &str)],
        body: &[u8],
        max_body: usize,
    ) -> Result<Response, Error> {
        let (key, query) = target;
        let path = self.path(key);
        let authority = self.transport.endpoint().authority();
        let mut headers: Vec<(&str, &str)> = vec![("host", authority.as_str())];
        headers.extend_from_slice(extra);
        let hash = sha256_hex(body);
        let scope = Scope {
            region: &self.region,
            service: "s3",
        };
        let credentials = self.credentials.credentials()?;
        let canonical = Canonical {
            method,
            path: &path,
            query,
            headers: &headers,
            payload_hash: &hash,
        };
        let signed = s3_headers(&credentials, scope, &canonical, (self.clock)());
        let mut sent: Vec<(String, String)> = headers
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        sent.extend(signed);
        let mut sorted: Vec<(String, String)> = query
            .iter()
            .map(|(name, value)| (encode(name, false), encode(value, false)))
            .collect();
        sorted.sort();
        let target = match sorted.is_empty() {
            true => path,
            false => {
                let pairs: Vec<String> = sorted
                    .into_iter()
                    .map(|(name, value)| format!("{name}={value}"))
                    .collect();
                format!("{path}?{}", pairs.join("&"))
            }
        };
        let request = Request {
            method,
            target,
            headers: sent,
            body: body.to_vec(),
            // An error body is read whole whatever the object's limit is.
            max_body: max_body.max(ERROR_BODY),
        };
        self.transport.send(request).map_err(Error::Transport)
    }
}

/// Whether an answer says the object is not there: a 404 that does not
/// name the bucket as the missing one.
fn missing(response: &Response) -> bool {
    response.status == 404 && xml::failure(&response.body).code != "NoSuchBucket"
}

/// The failure an answer's status and body describe.
fn failed(response: &Response) -> Error {
    Error::status(response.status, &xml::failure(&response.body).code)
}

/// The description of the object an answer describes.
fn meta(response: &Response, length: Option<u64>) -> Option<Meta> {
    let total = response
        .header("content-range")
        .and_then(|range| range.rsplit('/').next())
        .and_then(|total| total.parse().ok());
    let length = response
        .header("content-length")
        .and_then(|length| length.parse().ok())
        .or(length);
    let modified = response
        .header("last-modified")
        .and_then(|date| httpdate::parse_http_date(date).ok())
        .and_then(|date| date.duration_since(UNIX_EPOCH).ok())
        .map(|since| since.as_secs());
    Some(Meta {
        size: total.or(length)?,
        etag: response.header("etag").map(str::to_string),
        modified,
    })
}

impl Objects for S3 {
    fn put(
        &self,
        key: &Key,
        bytes: &[u8],
        options: &PutOptions,
        condition: Condition,
    ) -> Result<Stored, Error> {
        let _guard = if condition == Condition::Absent && !self.conditional_put {
            let guard = self.locks.lock(key.as_str());
            if self.head(key)?.is_some() {
                return Ok(Stored::Taken);
            }
            Some(guard)
        } else {
            None
        };
        let conditional = condition == Condition::Absent && self.conditional_put;
        let mut extra: Vec<(&str, &str)> = vec![("content-type", &options.content_type)];
        let optional = [
            ("cache-control", options.cache_control.as_deref()),
            ("x-amz-acl", options.acl.as_deref()),
            ("if-none-match", conditional.then_some("*")),
        ];
        extra.extend(
            optional
                .into_iter()
                .filter_map(|(name, value)| value.map(|value| (name, value))),
        );
        let response = self.call("PUT", (Some(key.as_str()), &[]), &extra, bytes, ERROR_BODY)?;
        match response.status {
            200 => Ok(Stored::Done),
            412 => Ok(Stored::Taken),
            _ => Err(failed(&response)),
        }
    }

    fn get(
        &self,
        key: &Key,
        range: Option<(u64, u64)>,
        max: usize,
    ) -> Result<Option<Object>, Error> {
        let range = range.map(|(first, last)| format!("bytes={first}-{last}"));
        let extra: Vec<(&str, &str)> = range
            .iter()
            .map(|range| ("range", range.as_str()))
            .collect();
        let response = self.call("GET", (Some(key.as_str()), &[]), &extra, &[], max)?;
        match response.status {
            200 | 206 if response.body.len() > max => {
                Err(Error::Transport(crate::http::Error::TooLarge))
            }
            200 | 206 => {
                let size = response.body.len() as u64;
                // A body of known length always has a size.
                let meta = meta(&response, Some(size)).unwrap_or(Meta {
                    size,
                    etag: None,
                    modified: None,
                });
                Ok(Some(Object {
                    meta,
                    bytes: response.body,
                }))
            }
            _ if missing(&response) => Ok(None),
            _ => Err(failed(&response)),
        }
    }

    fn head(&self, key: &Key) -> Result<Option<Meta>, Error> {
        let response = self.call("HEAD", (Some(key.as_str()), &[]), &[], &[], 0)?;
        match response.status {
            200 => Ok(Some(meta(&response, None).ok_or(Error::Malformed)?)),
            _ if missing(&response) => Ok(None),
            _ => Err(failed(&response)),
        }
    }

    fn list(&self, prefix: &str, max: usize) -> Result<Vec<xml::Entry>, Error> {
        let mut found = Vec::new();
        let mut token: Option<String> = None;
        for _ in 0..MAX_PAGES {
            let mut query = vec![
                ("list-type", "2"),
                ("encoding-type", "url"),
                ("prefix", prefix),
            ];
            if let Some(token) = &token {
                query.push(("continuation-token", token));
            }
            let response = self.call("GET", (None, &query), &[], &[], PAGE_BODY)?;
            if response.status != 200 {
                return Err(failed(&response));
            }
            let page = xml::listing(&response.body).map_err(|_| Error::Malformed)?;
            found.extend(page.objects);
            if found.len() > max {
                return Err(Error::TooMany);
            }
            match (page.truncated, page.next) {
                (true, Some(next)) => token = Some(next),
                (true, None) => return Err(Error::Malformed),
                (false, _) => return Ok(found),
            }
        }
        Err(Error::TooMany)
    }

    fn delete(&self, key: &Key) -> Result<(), Error> {
        let response = self.call("DELETE", (Some(key.as_str()), &[]), &[], &[], ERROR_BODY)?;
        match response.status {
            200 | 204 => Ok(()),
            _ if missing(&response) => Ok(()),
            _ => Err(failed(&response)),
        }
    }
}

#[cfg(test)]
mod minio;
#[cfg(test)]
mod tests;
