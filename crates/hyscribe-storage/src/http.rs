// SPDX-License-Identifier: AGPL-3.0-or-later

//! The storage client's HTTP: one configured endpoint, over TLS (plain
//! HTTP only for an address of the operator's own network), a connection
//! for each request, no redirect followed, every answer read within a size
//! and a time limit. It is not the outbound client of ADR 0019 and does not
//! depend on `HTTP_OUTBOUND`: no user input names the host.

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper_util::rt::TokioIo;
use hyscribe_fetch::{Net, RootCertStore, is_public};
use rustls::ClientConfig;
use rustls::pki_types::ServerName;
use tokio::runtime::Runtime;
use tokio_rustls::TlsConnector;

/// Where a store is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    /// The host name, or an IP address without its brackets.
    pub host: String,
    /// The port.
    pub port: u16,
    /// Whether the connection is TLS.
    pub tls: bool,
}

/// Why an endpoint is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndpointError {
    /// Not `https://host[:port]` or `http://host[:port]`, nothing after the
    /// host: no user, path, query or fragment.
    Syntax,
    /// Plain HTTP to a host that is neither `localhost` nor an address of a
    /// private network, or without the operator's consent.
    Plain,
}

impl Endpoint {
    /// The endpoint at `url`. A plain `http://` one is accepted only when
    /// `allow_plain` and its host is `localhost` or an address that is
    /// loopback, private or link-local, never a name.
    pub fn parse(url: &str, allow_plain: bool) -> Result<Endpoint, EndpointError> {
        let (tls, rest) = match url.strip_prefix("https://") {
            Some(rest) => (true, rest),
            None => (
                false,
                url.strip_prefix("http://").ok_or(EndpointError::Syntax)?,
            ),
        };
        let rest = rest.strip_suffix('/').unwrap_or(rest);
        let (host, port) = match rest.strip_prefix('[') {
            Some(inner) => {
                let (host, after) = inner.split_once(']').ok_or(EndpointError::Syntax)?;
                match after {
                    "" => (host, None),
                    _ => (
                        host,
                        Some(after.strip_prefix(':').ok_or(EndpointError::Syntax)?),
                    ),
                }
            }
            None => match rest.split_once(':') {
                Some((host, port)) => (host, Some(port)),
                None => (rest, None),
            },
        };
        let port = match port {
            Some(port) => port.parse().ok().filter(|port| *port != 0),
            None => Some(if tls { 443 } else { 80 }),
        };
        let name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':');
        if host.is_empty() || !host.chars().all(name) || host.starts_with(['.', '-']) {
            return Err(EndpointError::Syntax);
        }
        let port = port.ok_or(EndpointError::Syntax)?;
        if !tls {
            let private = match host.parse::<IpAddr>() {
                Ok(ip) => !is_public(ip),
                Err(_) => host.eq_ignore_ascii_case("localhost"),
            };
            if !(allow_plain && private) {
                return Err(EndpointError::Plain);
            }
        }
        Ok(Endpoint {
            host: host.to_string(),
            port,
            tls,
        })
    }

    /// The `Host` header's value: the port only when it is not the scheme's.
    pub fn authority(&self) -> String {
        let host = match self.host.contains(':') {
            true => format!("[{}]", self.host),
            false => self.host.clone(),
        };
        match (self.tls, self.port) {
            (true, 443) | (false, 80) => host,
            (_, port) => format!("{host}:{port}"),
        }
    }
}

/// What a request is held to.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Connecting, TLS included.
    pub connect: Duration,
    /// The whole exchange.
    pub total: Duration,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            connect: Duration::from_secs(10),
            total: Duration::from_secs(120),
        }
    }
}

/// A request to the endpoint.
#[derive(Clone)]
pub struct Request {
    /// `GET`, `PUT`, `HEAD`, `DELETE`.
    pub method: &'static str,
    /// The path and query as sent.
    pub target: String,
    /// The headers, the `Host` one included.
    pub headers: Vec<(String, String)>,
    /// The body.
    pub body: Vec<u8>,
    /// The most bytes of answer body read.
    pub max_body: usize,
}

/// Whether a header or query name carries a credential or a signature.
fn secret_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [
        "authorization",
        "token",
        "signature",
        "sig",
        "cookie",
        "key",
        "secret",
    ]
    .iter()
    .any(|word| name == *word || name.contains(word))
}

/// What a log may hold of a request: no credential, signature or body.
impl std::fmt::Debug for Request {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (path, query) = self.target.split_once('?').unwrap_or((&self.target, ""));
        let query: Vec<String> = query
            .split('&')
            .filter(|pair| !pair.is_empty())
            .map(|pair| match pair.split_once('=') {
                Some((name, _)) if secret_name(name) => format!("{name}=[redacted]"),
                _ => pair.to_string(),
            })
            .collect();
        let headers: Vec<(&str, &str)> = self
            .headers
            .iter()
            .map(|(name, value)| match secret_name(name) {
                true => (name.as_str(), "[redacted]"),
                false => (name.as_str(), value.as_str()),
            })
            .collect();
        f.debug_struct("Request")
            .field("method", &self.method)
            .field("path", &path)
            .field("query", &query)
            .field("headers", &headers)
            .field("body", &format_args!("{} bytes", self.body.len()))
            .field("max_body", &self.max_body)
            .finish()
    }
}

/// An answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    /// The status code.
    pub status: u16,
    /// The headers, names in lower case.
    pub headers: Vec<(String, String)>,
    /// The body, at most the request's `max_body`.
    pub body: Vec<u8>,
}

impl Response {
    /// The value of header `name`, given in lower case.
    pub fn header(&self, name: &str) -> Option<&str> {
        let found = self.headers.iter().find(|(header, _)| header == name);
        found.map(|(_, value)| value.as_str())
    }
}

/// Why an exchange failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The endpoint did not answer a connection.
    Connect,
    /// TLS failed: no certificate store, a name or certificate refused.
    Tls,
    /// A time limit passed.
    Timeout,
    /// The answer was not HTTP, or the connection broke.
    Protocol,
    /// The answer's body is over the limit.
    TooLarge,
    /// The transport's worker is gone.
    Closed,
}

/// The connections to one endpoint, made on a runtime of the client's own so
/// that calls from threads of any runtime wait for them as for a file.
pub struct Transport {
    runtime: Option<Runtime>,
    tls: Option<Arc<ClientConfig>>,
    net: Arc<dyn Net>,
    endpoint: Endpoint,
    limits: Limits,
}

impl std::fmt::Debug for Transport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Transport")
            .field("endpoint", &self.endpoint)
            .finish_non_exhaustive()
    }
}

impl Transport {
    /// A transport to `endpoint`, trusting `roots`, connecting through `net`.
    pub fn new(
        endpoint: Endpoint,
        roots: RootCertStore,
        net: Arc<dyn Net>,
        limits: Limits,
    ) -> Transport {
        let tls = (!roots.is_empty()).then(|| {
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .map(|config| Arc::new(config.with_root_certificates(roots).with_no_client_auth()))
        });
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("hyscribe-storage")
            .enable_all()
            .build();
        Transport {
            runtime: runtime.ok(),
            tls: tls.and_then(Result::ok),
            net,
            endpoint,
            limits,
        }
    }

    /// The endpoint.
    pub fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }

    /// `request` sent and its answer read, the caller waiting.
    pub fn send(&self, request: Request) -> Result<Response, Error> {
        let (done, wait) = std::sync::mpsc::channel();
        let exchange = exchange(
            Arc::clone(&self.net),
            self.tls.clone(),
            self.endpoint.clone(),
            self.limits,
            request,
        );
        let total = self.limits.total;
        let spawned = self.runtime.as_ref().map(|runtime| {
            runtime.spawn(async move {
                let answer = tokio::time::timeout(total, exchange).await;
                let _ = done.send(answer.unwrap_or(Err(Error::Timeout)));
            })
        });
        spawned.map_or(Err(Error::Closed), |_| {
            wait.recv().unwrap_or(Err(Error::Closed))
        })
    }
}

impl Drop for Transport {
    fn drop(&mut self) {
        // A runtime dropped where a runtime runs would panic.
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

/// The exchange of `request` with `endpoint`.
async fn exchange(
    net: Arc<dyn Net>,
    tls: Option<Arc<ClientConfig>>,
    endpoint: Endpoint,
    limits: Limits,
    request: Request,
) -> Result<Response, Error> {
    let connect = connect(&*net, tls, &endpoint);
    let stream = tokio::time::timeout(limits.connect, connect)
        .await
        .unwrap_or(Err(Error::Timeout))?;
    send(stream, request).await
}

/// A byte stream both ways.
trait Stream: hyper::rt::Read + hyper::rt::Write + Unpin + Send + 'static {}

impl<T: hyper::rt::Read + hyper::rt::Write + Unpin + Send + 'static> Stream for T {}

/// A connection to `endpoint`, TLS when it is one.
async fn connect(
    net: &dyn Net,
    tls: Option<Arc<ClientConfig>>,
    endpoint: &Endpoint,
) -> Result<Box<dyn Stream>, Error> {
    let addresses = net
        .resolve(&endpoint.host, endpoint.port)
        .await
        .map_err(|_| Error::Connect)?;
    let mut stream = Err(Error::Connect);
    for address in addresses {
        stream = net.dial(address).await.map_err(|_| Error::Connect);
        if stream.is_ok() {
            break;
        }
    }
    let stream = stream?;
    if !endpoint.tls {
        return Ok(Box::new(TokioIo::new(stream)));
    }
    let tls = tls.ok_or(Error::Tls)?;
    let name = ServerName::try_from(endpoint.host.clone()).map_err(|_| Error::Tls)?;
    let stream = TlsConnector::from(tls)
        .connect(name, stream)
        .await
        .map_err(|_| Error::Tls)?;
    Ok(Box::new(TokioIo::new(stream)))
}

/// `request` on `stream`, its answer read within the limit.
async fn send(stream: Box<dyn Stream>, request: Request) -> Result<Response, Error> {
    let mut builder = hyper::Request::builder()
        .method(request.method)
        .uri(request.target.as_str())
        .header("User-Agent", "HyScribe")
        .header("Accept-Encoding", "identity")
        .header("Connection", "close");
    for (name, value) in &request.headers {
        builder = builder.header(name.as_str(), value.as_str());
    }
    let body = Full::new(Bytes::from(request.body));
    let message = builder.body(body).map_err(|_| Error::Protocol)?;
    // The handshake only builds the pair and cannot fail; a failure would be
    // the same as a broken connection.
    let mut sent = None;
    let shaken = hyper::client::conn::http1::handshake(stream).await.ok();
    for ((mut sender, connection), message) in shaken.into_iter().zip(Some(message)) {
        // The connection ends once the sender and the body are dropped.
        tokio::spawn(connection);
        sent = sender.send_request(message).await.ok();
    }
    let response = sent.ok_or(Error::Protocol)?;
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .map(|(name, value)| {
            let value = String::from_utf8_lossy(value.as_bytes()).into_owned();
            (name.as_str().to_string(), value)
        })
        .collect();
    let mut body = response.into_body();
    let mut bytes = Vec::new();
    while let Some(frame) = body.frame().await {
        let frame = frame.map_err(|_| Error::Protocol)?;
        for data in frame.data_ref().into_iter() {
            if bytes.len() + data.len() > request.max_body {
                return Err(Error::TooLarge);
            }
            bytes.extend_from_slice(data);
        }
    }
    Ok(Response {
        status,
        headers,
        body: bytes,
    })
}

#[cfg(test)]
mod tests;
