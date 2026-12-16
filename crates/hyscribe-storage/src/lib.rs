// SPDX-License-Identifier: AGPL-3.0-or-later

//! Object storage for uploads (ADR 0029): Signature Version 4 signing, the
//! S3 API's requests and the XML of its answers, over a small HTTP client
//! that talks to one configured endpoint and nothing else. No cloud SDK.

#![warn(missing_docs)]

pub mod azure;
pub mod check;
pub mod http;
pub mod instance;
pub mod key;
#[cfg(any(test, feature = "testing"))]
pub mod memory;
#[cfg(any(test, feature = "testing"))]
#[allow(clippy::panic)]
pub mod minio;
pub mod public;
pub mod s3;
pub mod sigv4;
pub mod xml;

mod util;

#[cfg(test)]
mod testing;

#[cfg(test)]
mod tests;

pub use key::{Key, Prefix};
pub use sigv4::{Credentials, Secret};

/// An object's description.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meta {
    /// Its size in bytes.
    pub size: u64,
    /// Its `ETag`, quotes included.
    pub etag: Option<String>,
    /// Its last change, in seconds since the epoch.
    pub modified: Option<u64>,
}

/// An object, or a range of one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Object {
    /// The object's description, its whole size included.
    pub meta: Meta,
    /// The bytes read.
    pub bytes: Vec<u8>,
}

/// What a put may do when the key is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Condition {
    /// Replace the object.
    Replace,
    /// Store only if there is no object, as `If-None-Match: *` asks.
    Absent,
}

/// What a put did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stored {
    /// The object is stored.
    Done,
    /// The key was taken, and the object is as it was.
    Taken,
}

/// How an object is stored.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PutOptions {
    /// `Content-Type`.
    pub content_type: String,
    /// `Cache-Control`, none to leave it out.
    pub cache_control: Option<String>,
    /// A canned ACL such as `public-read`, none for the bucket's default.
    pub acl: Option<String>,
}

/// Why a store call failed. Nothing here holds a secret or a header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The exchange failed.
    Transport(http::Error),
    /// The store answered with a status it gives for a failure, and its
    /// machine readable code (`AccessDenied`, empty for none).
    Status(u16, String),
    /// The answer was not what the API gives.
    Malformed,
    /// There are no credentials to sign with.
    Credentials,
    /// A listing has more objects than it is read for.
    TooMany,
}

impl Error {
    /// A failed status with the store's `code`, kept only when it looks like
    /// one (letters, digits and dots, short), as it is printed to operators.
    pub fn status(status: u16, code: &str) -> Self {
        let plain = code.len() <= 64 && code.chars().all(|c| c.is_ascii_alphanumeric() || c == '.');
        Error::Status(status, if plain { code.into() } else { String::new() })
    }
}

/// The calls the uploads make of an object store, the same for each backend.
pub trait Objects: Send + Sync {
    /// Stores `bytes` at `key`.
    fn put(
        &self,
        key: &Key,
        bytes: &[u8],
        options: &PutOptions,
        condition: Condition,
    ) -> Result<Stored, Error>;

    /// The object at `key`, or its bytes from `range.0` to `range.1` both
    /// included; `None` when there is none; at most `max` bytes.
    fn get(
        &self,
        key: &Key,
        range: Option<(u64, u64)>,
        max: usize,
    ) -> Result<Option<Object>, Error>;

    /// The description of the object at `key`, `None` when there is none.
    fn head(&self, key: &Key) -> Result<Option<Meta>, Error>;

    /// The objects whose keys start with `prefix`, at most `max` of them.
    fn list(&self, prefix: &str, max: usize) -> Result<Vec<xml::Entry>, Error>;

    /// Deletes the object at `key`; none there is no failure.
    fn delete(&self, key: &Key) -> Result<(), Error>;
}

/// Entry points for the fuzz targets.
pub mod fuzzing {
    /// Reads `data` as every shape the client reads: events, a listing and
    /// an error body. The events of a document that is read are balanced.
    pub fn xml(data: &[u8]) {
        if let Ok(events) = crate::xml::parse(data) {
            let mut open = 0_i64;
            for event in &events {
                match event {
                    crate::xml::Event::Start(_) => open += 1,
                    crate::xml::Event::End(_) => open -= 1,
                    crate::xml::Event::Text(_) => {}
                }
                assert!(open >= 0);
            }
            assert_eq!(open, 0);
        }
        let _ = crate::xml::listing(data);
        let _ = crate::xml::azure_listing(data);
        let _ = crate::xml::failure(data);
        let _ = crate::xml::percent_decode(&String::from_utf8_lossy(data));
    }

    /// Reads `data` as the answer of a metadata service, as a base64 or a
    /// credential date. Base64 of any bytes reads back as them.
    pub fn credentials(data: &[u8]) {
        let _ = crate::instance::aws_credentials(data);
        let _ = crate::instance::azure_token(data);
        let text = String::from_utf8_lossy(data);
        let _ = crate::util::unbase64(&text);
        let _ = crate::util::iso_unix(&text);
        let coded = crate::util::base64(data);
        assert_eq!(crate::util::unbase64(&coded).as_deref(), Some(data));
    }
}
