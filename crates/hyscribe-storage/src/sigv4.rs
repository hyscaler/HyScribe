// SPDX-License-Identifier: AGPL-3.0-or-later

//! AWS Signature Version 4 for the `Authorization` header, written over
//! `ring`'s HMAC and SHA-256 and tested with the published vectors.

use ring::{digest, hmac};

use crate::util::{amz_date, encode, hex};

/// A secret that never prints.
#[derive(Clone)]
pub struct Secret(String);

impl Secret {
    /// Holds `secret`.
    pub fn new(secret: String) -> Secret {
        Secret(secret)
    }

    /// The secret itself, for signing and nothing else.
    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[redacted]")
    }
}

/// The keys requests are signed with.
#[derive(Clone, Debug)]
pub struct Credentials {
    /// The access key id, which is not secret.
    pub access_key: String,
    /// The secret access key.
    pub secret: Secret,
    /// A session token, for temporary credentials.
    pub token: Option<Secret>,
}

/// The region and service a signature is for.
#[derive(Clone, Copy, Debug)]
pub struct Scope<'a> {
    /// `us-east-1`, `auto` for R2.
    pub region: &'a str,
    /// `s3`.
    pub service: &'a str,
}

/// A request as it is signed.
#[derive(Clone, Copy, Debug)]
pub struct Canonical<'a> {
    /// `GET`, `PUT`...
    pub method: &'a str,
    /// The path as sent, already percent encoded.
    pub path: &'a str,
    /// The query's names and values, not encoded.
    pub query: &'a [(&'a str, &'a str)],
    /// Every header that is signed, the host and the `x-amz-` ones among
    /// them, in any case and order.
    pub headers: &'a [(&'a str, &'a str)],
    /// The SHA-256 of the body, in hex.
    pub payload_hash: &'a str,
}

/// The SHA-256 of `bytes` in hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(digest::digest(&digest::SHA256, bytes).as_ref())
}

fn hmac_sha256(key: &[u8], message: &[u8]) -> hmac::Tag {
    hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), message)
}

/// A header's value with the runs of spaces folded and the ends trimmed.
fn folded(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The signed header names, `;` between them, and the canonical request.
fn canonical_request(request: &Canonical<'_>) -> (String, String) {
    let mut headers: Vec<(String, String)> = request
        .headers
        .iter()
        .map(|(name, value)| (name.to_ascii_lowercase(), folded(value)))
        .collect();
    headers.sort();
    let mut query: Vec<(String, String)> = request
        .query
        .iter()
        .map(|(name, value)| (encode(name, false), encode(value, false)))
        .collect();
    query.sort();
    let query: Vec<String> = query
        .into_iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    let names: Vec<&str> = headers.iter().map(|(name, _)| name.as_str()).collect();
    let signed = names.join(";");
    let lines: String = headers
        .iter()
        .map(|(name, value)| format!("{name}:{value}\n"))
        .collect();
    let canonical = format!(
        "{}\n{}\n{}\n{}\n{}\n{}",
        request.method,
        request.path,
        query.join("&"),
        lines,
        signed,
        request.payload_hash
    );
    (signed, canonical)
}

/// The `Authorization` header of `request` signed by `access_key` and
/// `secret` at `unix` seconds for `scope`.
pub fn authorization(
    (access_key, secret): (&str, &Secret),
    scope: Scope<'_>,
    request: &Canonical<'_>,
    unix: i64,
) -> String {
    let date = amz_date(unix);
    let day = date.get(..8).unwrap_or_default();
    let credential = format!("{day}/{}/{}/aws4_request", scope.region, scope.service);
    let (signed, canonical) = canonical_request(request);
    let to_sign = format!(
        "AWS4-HMAC-SHA256\n{date}\n{credential}\n{}",
        sha256_hex(canonical.as_bytes())
    );
    let seed = format!("AWS4{}", secret.expose());
    let key = hmac_sha256(seed.as_bytes(), day.as_bytes());
    let key = hmac_sha256(key.as_ref(), scope.region.as_bytes());
    let key = hmac_sha256(key.as_ref(), scope.service.as_bytes());
    let key = hmac_sha256(key.as_ref(), b"aws4_request");
    let signature = hex(hmac_sha256(key.as_ref(), to_sign.as_bytes()).as_ref());
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key}/{credential}, SignedHeaders={signed}, Signature={signature}"
    )
}

/// The headers an S3 request is sent with, signed: `x-amz-date`,
/// `x-amz-content-sha256`, the security token when there is one, and the
/// `Authorization` over them and over `headers`, the host among them.
pub fn s3_headers(
    credentials: &Credentials,
    scope: Scope<'_>,
    request: &Canonical<'_>,
    unix: i64,
) -> Vec<(String, String)> {
    let date = amz_date(unix);
    let mut added = vec![
        ("x-amz-date".to_string(), date),
        (
            "x-amz-content-sha256".to_string(),
            request.payload_hash.to_string(),
        ),
    ];
    if let Some(token) = &credentials.token {
        added.push((
            "x-amz-security-token".to_string(),
            token.expose().to_string(),
        ));
    }
    let all: Vec<(&str, &str)> = request
        .headers
        .iter()
        .copied()
        .chain(
            added
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str())),
        )
        .collect();
    let signed = Canonical {
        headers: &all,
        ..*request
    };
    let secret = &credentials.secret;
    let authorization = authorization((&credentials.access_key, secret), scope, &signed, unix);
    added.push(("authorization".to_string(), authorization));
    added
}

#[cfg(test)]
mod tests;
