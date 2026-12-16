// SPDX-License-Identifier: AGPL-3.0-or-later

//! The credentials of the host's own role (ADR 0029): AWS's instance
//! metadata service (IMDSv2) and its container credentials endpoint, and
//! Azure's managed identity.
//!
//! This is the one place the service asks a link-local address, and it does
//! so with a transport of its own to the fixed address of the platform, never
//! through the fetch path a request of a visitor or an editor can steer.

use std::sync::Mutex;
use std::time::Duration;

use hyscribe_phpser::{Key, Value, json_decode};

use crate::Error;
use crate::azure::Tokens;
use crate::http::{Endpoint, Limits, Request, Response, Transport};
use crate::s3::Provider;
use crate::sigv4::{Credentials, Secret};
use crate::util::iso_unix;

/// The metadata service of AWS and Azure, the same link-local address.
pub const METADATA: &str = "http://169.254.169.254";

/// The address of the container credentials of ECS.
pub const CONTAINER: &str = "http://169.254.170.2";

/// How long before a credential ends a new one is fetched.
const MARGIN: i64 = 300;

/// The most bytes read of any answer.
const MAX_BODY: usize = 64 << 10;

/// How long the service waits for the platform: it answers at once or not
/// at all.
pub fn limits() -> Limits {
    Limits {
        connect: Duration::from_secs(2),
        total: Duration::from_secs(5),
    }
}

/// The time credentials are judged at, in seconds since the epoch.
type Clock = Box<dyn Fn() -> i64 + Send + Sync>;

fn now() -> i64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    since.map_or(0, |since| {
        i64::try_from(since.as_secs()).unwrap_or_default()
    })
}

/// A string member of a JSON object.
fn member(members: &[(Key, Value)], name: &str) -> Option<String> {
    members.iter().find_map(|(key, value)| match (key, value) {
        (Key::String(key), Value::String(text)) if key == name.as_bytes() => {
            String::from_utf8(text.clone()).ok()
        }
        _ => None,
    })
}

fn object(body: &[u8]) -> Result<Vec<(Key, Value)>, Error> {
    match json_decode(body) {
        Some(Value::Array(members)) => Ok(members),
        _ => Err(Error::Malformed),
    }
}

/// The keys and the end of the credentials an AWS metadata answer gives
/// (`AccessKeyId`, `SecretAccessKey`, `Token`, `Expiration`).
pub fn aws_credentials(body: &[u8]) -> Result<(Credentials, i64), Error> {
    let members = object(body)?;
    let text = |name: &str| member(&members, name).filter(|text| !text.is_empty());
    let end = text("Expiration").and_then(|end| iso_unix(&end));
    match (text("AccessKeyId"), text("SecretAccessKey"), end) {
        (Some(access_key), Some(secret), Some(end)) => Ok((
            Credentials {
                access_key,
                secret: Secret::new(secret),
                token: text("Token").map(Secret::new),
            },
            end,
        )),
        _ => Err(Error::Malformed),
    }
}

/// The token and the end of it a managed identity answer gives
/// (`access_token` and `expires_on`, seconds since the epoch).
pub fn azure_token(body: &[u8]) -> Result<(Secret, i64), Error> {
    let members = object(body)?;
    let token = member(&members, "access_token").filter(|token| !token.is_empty());
    let end = member(&members, "expires_on").and_then(|end| end.parse::<i64>().ok());
    match (token, end) {
        (Some(token), Some(end)) => Ok((Secret::new(token), end)),
        _ => Err(Error::Malformed),
    }
}

/// Whether `name` is a role name AWS gives: letters, digits and `+=,.@_-`.
fn role(name: &str) -> bool {
    let allowed = |c: char| c.is_ascii_alphanumeric() || "+=,.@_-".contains(c);
    !name.is_empty() && name.len() <= 64 && name.chars().all(allowed)
}

/// Fetches once and keeps the answer until shortly before it ends.
struct Cache<T> {
    held: Mutex<Option<(T, i64)>>,
}

impl<T: Clone> Cache<T> {
    fn new() -> Cache<T> {
        Cache {
            held: Mutex::new(None),
        }
    }

    /// The kept value while it lasts at `now`, else what `fetch` gives, kept.
    fn get(&self, now: i64, fetch: impl FnOnce() -> Result<(T, i64), Error>) -> Result<T, Error> {
        let mut held = self
            .held
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match held.as_ref() {
            Some((value, end)) if *end - MARGIN > now => Ok(value.clone()),
            _ => {
                let (value, end) = fetch()?;
                *held = Some((value.clone(), end));
                Ok(value)
            }
        }
    }
}

fn get(transport: &Transport, target: &str, headers: &[(&str, &str)]) -> Result<Response, Error> {
    let mut sent = vec![("host".to_string(), transport.endpoint().authority())];
    sent.extend(headers.iter().map(|(n, v)| (n.to_string(), v.to_string())));
    let request = Request {
        method: "GET",
        target: target.into(),
        headers: sent,
        body: Vec::new(),
        max_body: MAX_BODY,
    };
    answered(transport.send(request))
}

fn answered(response: Result<Response, crate::http::Error>) -> Result<Response, Error> {
    let response = response.map_err(Error::Transport)?;
    match response.status {
        200 => Ok(response),
        status => Err(Error::Status(status, String::new())),
    }
}

/// Where AWS gives a role's credentials.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AwsSource {
    /// The instance metadata service, version 2.
    Metadata,
    /// The container credentials endpoint, at this path
    /// (`AWS_CONTAINER_CREDENTIALS_RELATIVE_URI`).
    Container(String),
}

/// The credentials of an AWS role, fetched when they are about to end.
pub struct Aws {
    transport: Transport,
    source: AwsSource,
    clock: Clock,
    cache: Cache<Credentials>,
}

impl Aws {
    /// A provider asking `transport`, the metadata service or the container
    /// endpoint it reaches.
    pub fn new(transport: Transport, source: AwsSource) -> Aws {
        Aws {
            transport,
            source,
            clock: Box::new(now),
            cache: Cache::new(),
        }
    }

    #[cfg(test)]
    fn at(self, clock: impl Fn() -> i64 + Send + Sync + 'static) -> Aws {
        Aws {
            clock: Box::new(clock),
            ..self
        }
    }

    fn fetch(&self) -> Result<(Credentials, i64), Error> {
        let path = match &self.source {
            AwsSource::Container(path) if path.starts_with('/') => path.clone(),
            AwsSource::Container(_) => return Err(Error::Credentials),
            AwsSource::Metadata => {
                let token = self.session_token()?;
                let header = [("x-aws-ec2-metadata-token", token.as_str())];
                let base = "/latest/meta-data/iam/security-credentials/";
                let named = get(&self.transport, base, &header)?;
                let name = String::from_utf8_lossy(&named.body);
                let name = name.lines().next().unwrap_or_default().trim().to_string();
                if !role(&name) {
                    return Err(Error::Malformed);
                }
                let target = format!("{base}{name}");
                let answer = get(&self.transport, &target, &header)?;
                return aws_credentials(&answer.body);
            }
        };
        aws_credentials(&get(&self.transport, &path, &[])?.body)
    }

    /// IMDSv2's session token, which the metadata calls must carry.
    fn session_token(&self) -> Result<String, Error> {
        let authority = self.transport.endpoint().authority();
        let request = Request {
            method: "PUT",
            target: "/latest/api/token".into(),
            headers: vec![
                ("host".into(), authority),
                (
                    "x-aws-ec2-metadata-token-ttl-seconds".into(),
                    "21600".into(),
                ),
                ("content-length".into(), "0".into()),
            ],
            body: Vec::new(),
            max_body: MAX_BODY,
        };
        let answer = answered(self.transport.send(request))?;
        let token = String::from_utf8(answer.body).map_err(|_| Error::Malformed)?;
        let graphic = token.bytes().all(|byte| byte.is_ascii_graphic());
        match token.is_empty() || !graphic {
            true => Err(Error::Malformed),
            false => Ok(token),
        }
    }
}

impl Provider for Aws {
    fn credentials(&self) -> Result<Credentials, Error> {
        self.cache.get((self.clock)(), || self.fetch())
    }
}

/// The access token of an Azure managed identity, fetched when it is about to
/// end.
pub struct Identity {
    transport: Transport,
    clock: Clock,
    cache: Cache<Secret>,
}

impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Identity").finish_non_exhaustive()
    }
}

impl Identity {
    /// A provider asking `transport`, the metadata service.
    pub fn new(transport: Transport) -> Identity {
        Identity {
            transport,
            clock: Box::new(now),
            cache: Cache::new(),
        }
    }

    #[cfg(test)]
    fn at(self, clock: impl Fn() -> i64 + Send + Sync + 'static) -> Identity {
        Identity {
            clock: Box::new(clock),
            ..self
        }
    }
}

impl Tokens for Identity {
    fn token(&self) -> Result<Secret, Error> {
        let target = "/metadata/identity/oauth2/token?api-version=2018-02-01\
                      &resource=https%3A%2F%2Fstorage.azure.com%2F";
        self.cache.get((self.clock)(), || {
            azure_token(&get(&self.transport, target, &[("metadata", "true")])?.body)
        })
    }
}

/// The endpoint of the metadata service or the container credentials: the
/// fixed address `url` of the platform, plain HTTP on a link-local address.
pub fn endpoint(url: &str) -> Result<Endpoint, crate::http::EndpointError> {
    Endpoint::parse(url, true)
}

/// The instance metadata service's endpoint.
pub fn metadata_endpoint() -> Endpoint {
    Endpoint {
        host: "169.254.169.254".into(),
        port: 80,
        tls: false,
    }
}

/// The container credentials endpoint's.
pub fn container_endpoint() -> Endpoint {
    Endpoint {
        host: "169.254.170.2".into(),
        port: 80,
        tls: false,
    }
}

#[cfg(test)]
mod tests;
