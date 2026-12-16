// SPDX-License-Identifier: AGPL-3.0-or-later

//! Azure Blob Storage: a container's blobs, every request signed with the
//! account's Shared Key, or sent with a shared access signature the
//! operator made.

use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use ring::hmac;

use crate::http::{Endpoint, EndpointError, Request, Response, Transport};
use crate::sigv4::Secret;
use crate::util::{base64, encode, unbase64};
use crate::{Condition, Error, Key, Meta, Object, Objects, PutOptions, Stored, xml};

/// The service version every request names.
const VERSION: &str = "2023-11-03";

/// The most bytes of an error body read.
const ERROR_BODY: usize = 64 << 10;

/// The most bytes of a listing page read.
const PAGE_BODY: usize = 8 << 20;

/// The most pages of a listing read.
const MAX_PAGES: usize = 1000;

/// How requests are authorised.
#[derive(Clone, Debug)]
pub enum Auth {
    /// The account's name and key (base64, as the portal shows it).
    Key {
        /// The storage account.
        account: String,
        /// Its key.
        key: Secret,
    },
    /// A shared access signature: the query string a request carries, with
    /// the account it is for.
    Sas {
        /// The storage account.
        account: String,
        /// The token, `sv=...&sig=...`.
        token: Secret,
    },
    /// The managed identity of the host: each request carries an access
    /// token the platform gives.
    Bearer {
        /// The storage account.
        account: String,
        /// Where the tokens come from.
        tokens: Arc<dyn Tokens>,
    },
}

/// Where a managed identity's access tokens come from.
pub trait Tokens: Send + Sync + std::fmt::Debug {
    /// An access token for the storage service, valid now.
    fn token(&self) -> Result<Secret, Error>;
}

/// The time requests are dated at, in seconds since the epoch.
type Clock = Box<dyn Fn() -> i64 + Send + Sync>;

/// A container.
pub struct Azure {
    transport: Transport,
    container: String,
    auth: Auth,
    account_in_path: bool,
    clock: Clock,
}

impl std::fmt::Debug for Azure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Azure")
            .field("container", &self.container)
            .field("endpoint", self.transport.endpoint())
            .finish_non_exhaustive()
    }
}

/// Whether `container` is a name Azure gives: 3 to 63 lower case letters,
/// digits and hyphens, starting and ending with a letter or digit, no two
/// hyphens in a row.
pub fn valid_container(container: &str) -> bool {
    let edge = |c: Option<char>| c.is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    (3..=63).contains(&container.len())
        && container
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !container.contains("--")
        && edge(container.chars().next())
        && edge(container.chars().next_back())
}

/// Whether `account` is a name Azure gives: 3 to 24 lower case letters and
/// digits.
pub fn valid_account(account: &str) -> bool {
    (3..=24).contains(&account.len())
        && account
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

/// Whether `key` is an account key as the portal shows it: base64 of some
/// bytes.
pub fn valid_key(key: &str) -> bool {
    key.len() <= 2048 && unbase64(key).is_some_and(|bytes| !bytes.is_empty())
}

/// The endpoint requests go to: `url` when it is given, else the account's
/// own address.
pub fn endpoint(
    url: Option<&str>,
    account: &str,
    allow_plain: bool,
) -> Result<Endpoint, EndpointError> {
    let default = format!("https://{account}.blob.core.windows.net");
    Endpoint::parse(url.unwrap_or(&default), allow_plain)
}

/// What a request is signed over: the parts of Azure's string to sign.
#[derive(Clone, Copy, Debug)]
pub struct Canonical<'a> {
    /// `GET`, `PUT`...
    pub method: &'a str,
    /// The body's length, none for an empty body.
    pub length: Option<u64>,
    /// `Content-Type`, empty for none.
    pub content_type: &'a str,
    /// `If-None-Match`, empty for none.
    pub if_none_match: &'a str,
    /// The `x-ms-` headers, names in lower case.
    pub ms_headers: &'a [(&'a str, &'a str)],
    /// The account's name.
    pub account: &'a str,
    /// The path as sent, already percent encoded.
    pub path: &'a str,
    /// The query's names and values, not encoded.
    pub query: &'a [(&'a str, &'a str)],
}

/// The string a Shared Key signature covers (version 2009-09-19 and later).
pub fn string_to_sign(request: &Canonical<'_>) -> String {
    let mut headers: Vec<(&str, &str)> = request.ms_headers.to_vec();
    headers.sort_unstable();
    let headers: String = headers
        .iter()
        .map(|(name, value)| format!("{name}:{}\n", value.trim()))
        .collect();
    let mut query: Vec<(String, &str)> = request
        .query
        .iter()
        .map(|(name, value)| (name.to_ascii_lowercase(), *value))
        .collect();
    query.sort_unstable();
    let mut resource = format!("/{}{}", request.account, request.path);
    let mut last = String::new();
    for (name, value) in query {
        // A name given twice is one line, its values joined by commas.
        let line = match name == last {
            true => format!(",{value}"),
            false => format!("\n{name}:{value}"),
        };
        resource.push_str(&line);
        last = name;
    }
    let length = request.length.map(|length| length.to_string());
    format!(
        "{}\n\n\n{}\n\n{}\n\n\n\n{}\n\n\n{headers}{resource}",
        request.method,
        length.unwrap_or_default(),
        request.content_type,
        request.if_none_match,
    )
}

/// The `Authorization` header of a request: `SharedKey account:signature`.
pub fn shared_key(account: &str, key: &Secret, request: &Canonical<'_>) -> Option<String> {
    let bytes = unbase64(key.expose())?;
    let signed = hmac::sign(
        &hmac::Key::new(hmac::HMAC_SHA256, &bytes),
        string_to_sign(request).as_bytes(),
    );
    Some(format!("SharedKey {account}:{}", base64(signed.as_ref())))
}

impl Azure {
    /// The container `container`, reached through `transport`, whose
    /// endpoint `endpoint()` made; the account's name is in the path where
    /// `account_in_path` (the emulator's addressing).
    pub fn new(
        transport: Transport,
        container: String,
        auth: Auth,
        account_in_path: bool,
    ) -> Azure {
        let clock = Box::new(|| {
            let since = std::time::SystemTime::now().duration_since(UNIX_EPOCH);
            since.map_or(0, |since| {
                i64::try_from(since.as_secs()).unwrap_or_default()
            })
        });
        Azure {
            transport,
            container,
            auth,
            account_in_path,
            clock,
        }
    }

    /// The container dated with the time `clock` gives.
    #[cfg(test)]
    fn at(self, clock: impl Fn() -> i64 + Send + Sync + 'static) -> Azure {
        Azure {
            clock: Box::new(clock),
            ..self
        }
    }

    /// Makes the container, for the tests that need one.
    #[cfg(any(test, feature = "testing"))]
    pub fn create_container(&self) -> Result<(), Error> {
        let query = [("restype", "container")];
        let response = self.call("PUT", (None, &query), &[], &[], ERROR_BODY)?;
        match response.status {
            201 => Ok(()),
            _ => Err(failed(&response)),
        }
    }

    fn account(&self) -> &str {
        match &self.auth {
            Auth::Key { account, .. }
            | Auth::Sas { account, .. }
            | Auth::Bearer { account, .. } => account,
        }
    }

    /// The path of `key`, or of the container.
    fn path(&self, key: Option<&str>) -> String {
        let account = match self.account_in_path {
            true => format!("/{}", self.account()),
            false => String::new(),
        };
        let container = encode(&self.container, false);
        match key {
            Some(key) => format!("{account}/{container}/{}", encode(key, true)),
            None => format!("{account}/{container}"),
        }
    }

    /// One authorised request and its answer.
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
        let date = httpdate::fmt_http_date(
            UNIX_EPOCH + Duration::from_secs((self.clock)().max(0).unsigned_abs()),
        );
        let authority = self.transport.endpoint().authority();
        let mut ms: Vec<(&str, &str)> = vec![("x-ms-date", &date), ("x-ms-version", VERSION)];
        let mut plain: Vec<(&str, &str)> = Vec::new();
        for (name, value) in extra {
            match name.starts_with("x-ms-") {
                true => ms.push((name, value)),
                false => plain.push((name, value)),
            }
        }
        let find = |name: &str| {
            plain
                .iter()
                .find(|(header, _)| *header == name)
                .map_or("", |(_, value)| *value)
        };
        let mut pairs: Vec<(String, String)> = query
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        let mut authorization = None;
        match &self.auth {
            Auth::Key { account, key } => {
                let canonical = Canonical {
                    method,
                    length: (!body.is_empty()).then_some(body.len() as u64),
                    content_type: find("content-type"),
                    if_none_match: find("if-none-match"),
                    ms_headers: &ms,
                    account,
                    path: &path,
                    query,
                };
                authorization =
                    Some(shared_key(account, key, &canonical).ok_or(Error::Credentials)?);
            }
            Auth::Bearer { tokens, .. } => {
                let token = tokens.token()?;
                authorization = Some(format!("Bearer {}", token.expose()));
            }
            Auth::Sas { token, .. } => {
                for pair in token.expose().trim_start_matches('?').split('&') {
                    let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
                    let decoded = |text: &str| xml::percent_decode(&text.replace('+', "%2B"));
                    pairs.push((
                        decoded(name).ok_or(Error::Credentials)?,
                        decoded(value).ok_or(Error::Credentials)?,
                    ));
                }
            }
        }
        let mut sent: Vec<(String, String)> = vec![("host".into(), authority)];
        sent.extend(
            ms.iter()
                .map(|(name, value)| (name.to_string(), value.to_string())),
        );
        sent.extend(
            plain
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string())),
        );
        // Put Blob wants a length even for no body, which hyper leaves out.
        if method == "PUT" && body.is_empty() {
            sent.push(("content-length".into(), "0".into()));
        }
        sent.extend(authorization.map(|value| ("authorization".to_string(), value)));
        let mut sorted: Vec<(String, String)> = pairs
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
            max_body: max_body.max(ERROR_BODY),
        };
        self.transport.send(request).map_err(Error::Transport)
    }
}

/// The code of the failure an answer describes: Azure names it in a header
/// even where the body is empty.
fn code(response: &Response) -> String {
    match response.header("x-ms-error-code") {
        Some(code) => code.to_string(),
        None => xml::failure(&response.body).code,
    }
}

/// Whether an answer says the blob is not there, not the container.
fn missing(response: &Response) -> bool {
    response.status == 404 && code(response) != "ContainerNotFound"
}

/// The failure an answer's status and body describe.
fn failed(response: &Response) -> Error {
    Error::status(response.status, &code(response))
}

/// The description of the blob an answer describes.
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

impl Objects for Azure {
    fn put(
        &self,
        key: &Key,
        bytes: &[u8],
        options: &PutOptions,
        condition: Condition,
    ) -> Result<Stored, Error> {
        let mut extra: Vec<(&str, &str)> = vec![
            ("x-ms-blob-type", "BlockBlob"),
            ("content-type", &options.content_type),
        ];
        let optional = [
            ("x-ms-blob-cache-control", options.cache_control.as_deref()),
            (
                "if-none-match",
                (condition == Condition::Absent).then_some("*"),
            ),
        ];
        extra.extend(
            optional
                .into_iter()
                .filter_map(|(name, value)| value.map(|value| (name, value))),
        );
        let response = self.call("PUT", (Some(key.as_str()), &[]), &extra, bytes, ERROR_BODY)?;
        match (response.status, code(&response).as_str()) {
            (201, _) => Ok(Stored::Done),
            (409, "BlobAlreadyExists") | (412, _) => Ok(Stored::Taken),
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
            .map(|range| ("x-ms-range", range.as_str()))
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
        let mut marker: Option<String> = None;
        for _ in 0..MAX_PAGES {
            let mut query = vec![
                ("restype", "container"),
                ("comp", "list"),
                ("prefix", prefix),
                ("maxresults", "5000"),
            ];
            if let Some(marker) = &marker {
                query.push(("marker", marker));
            }
            let response = self.call("GET", (None, &query), &[], &[], PAGE_BODY)?;
            if response.status != 200 {
                return Err(failed(&response));
            }
            let page = xml::azure_listing(&response.body).map_err(|_| Error::Malformed)?;
            found.extend(page.objects);
            if found.len() > max {
                return Err(Error::TooMany);
            }
            match page.next {
                Some(next) => marker = Some(next),
                None => return Ok(found),
            }
        }
        Err(Error::TooMany)
    }

    fn delete(&self, key: &Key) -> Result<(), Error> {
        let response = self.call("DELETE", (Some(key.as_str()), &[]), &[], &[], ERROR_BODY)?;
        match response.status {
            202 => Ok(()),
            _ if missing(&response) => Ok(()),
            _ => Err(failed(&response)),
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod azurite;
