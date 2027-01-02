// SPDX-License-Identifier: AGPL-3.0-or-later

//! A server for tests that answers what it is told to, and records the
//! requests it gets.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hyscribe_fetch::{Boxed, Net};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};

/// Every name resolves to one address, which is dialled as it is.
pub(crate) struct Fixed(pub SocketAddr);

impl Net for Fixed {
    fn resolve<'a>(&'a self, _: &'a str, _: u16) -> Boxed<'a, Vec<SocketAddr>> {
        Box::pin(std::future::ready(Ok(vec![self.0])))
    }

    fn dial(&self, address: SocketAddr) -> Boxed<'_, tokio::net::TcpStream> {
        Box::pin(tokio::net::TcpStream::connect(address))
    }
}

/// What the server does with a connection.
#[derive(Clone)]
pub(crate) enum Reply {
    /// Writes these bytes and closes.
    Bytes(Vec<u8>),
    /// Reads the request and says nothing for a while.
    Silence(Duration),
    /// Closes at once.
    Close,
}

impl Reply {
    /// A complete answer with `status`, `headers` and `body`.
    pub(crate) fn answer(status: u16, headers: &[(&str, &str)], body: &[u8]) -> Reply {
        let mut bytes =
            format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\n", body.len()).into_bytes();
        for (name, value) in headers {
            bytes.extend_from_slice(format!("{name}: {value}\r\n").as_bytes());
        }
        bytes.extend_from_slice(b"\r\n");
        bytes.extend_from_slice(body);
        Reply::Bytes(bytes)
    }
}

/// A running test server.
pub(crate) struct Server {
    /// Where it listens.
    pub address: SocketAddr,
    /// The requests it got, whole.
    pub requests: Arc<Mutex<Vec<Vec<u8>>>>,
}

impl Server {
    /// The requests as text.
    pub(crate) fn seen(&self) -> Vec<String> {
        let requests = self.requests.lock().unwrap();
        requests
            .iter()
            .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
            .collect()
    }
}

/// The certificates of `pages.test` and the CA that signed them, as the
/// outbound client's tests use them.
pub(crate) fn tls_config() -> (Arc<rustls::ServerConfig>, rustls::RootCertStore) {
    let leaf = include_bytes!("../../hyscribe-fetch/tests/tls/leaf.pem");
    let key = include_bytes!("../../hyscribe-fetch/tests/tls/leaf-key.pem");
    let ca = include_bytes!("../../hyscribe-fetch/tests/tls/ca.pem");
    let chain = CertificateDer::pem_slice_iter(leaf)
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    let key = PrivateKeyDer::from_pem_slice(key).unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .unwrap();
    let mut roots = rustls::RootCertStore::empty();
    roots
        .add(CertificateDer::from_pem_slice(ca).unwrap())
        .unwrap();
    (Arc::new(config), roots)
}

/// The request at the head of `stream`: its head and body.
fn read_request(stream: &mut impl Read) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut buffer = [0; 4096];
    let mut done = false;
    while !done {
        let read = stream.read(&mut buffer).unwrap_or(0);
        bytes.extend_from_slice(&buffer[..read]);
        let text = String::from_utf8_lossy(&bytes).to_ascii_lowercase();
        let length = text
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))
            .and_then(|value| value.trim().parse::<usize>().ok())
            .unwrap_or(0);
        let whole = text
            .find("\r\n\r\n")
            .is_some_and(|end| bytes.len() >= end + 4 + length);
        done = whole || read == 0;
    }
    bytes
}

/// A server answering its connections with `replies` in turn, the last one
/// again and again, over TLS when `tls` holds a configuration.
pub(crate) fn serve(replies: Vec<Reply>, tls: Option<Arc<rustls::ServerConfig>>) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&requests);
    std::thread::spawn(move || {
        let mut served = 0;
        while let Ok((stream, _)) = listener.accept() {
            let reply = replies.get(served).or(replies.last()).cloned();
            served += 1;
            let (tls, kept) = (tls.clone(), Arc::clone(&kept));
            std::thread::spawn(move || handle(stream, tls, reply, &kept));
        }
    });
    Server { address, requests }
}

/// A server answering each request with the bytes `answer` returns, recording
/// every request.
pub(crate) fn serve_with(answer: impl Fn(&[u8]) -> Vec<u8> + Send + Sync + 'static) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&requests);
    let answer = Arc::new(answer);
    std::thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            let (kept, answer) = (Arc::clone(&kept), Arc::clone(&answer));
            std::thread::spawn(move || {
                let request = read_request(&mut stream);
                if request.is_empty() {
                    return;
                }
                kept.lock().unwrap().push(request.clone());
                let reply = answer(&request);
                let _ = stream.write_all(&reply);
                let _ = stream.flush();
            });
        }
    });
    Server { address, requests }
}

fn handle(
    stream: TcpStream,
    tls: Option<Arc<rustls::ServerConfig>>,
    reply: Option<Reply>,
    requests: &Mutex<Vec<Vec<u8>>>,
) {
    match tls {
        Some(config) => {
            let served = rustls::ServerConnection::new(config).map(|connection| {
                let mut stream = rustls::StreamOwned::new(connection, stream);
                respond(&mut stream, reply, requests);
            });
            drop(served);
        }
        None => {
            let mut stream = stream;
            respond(&mut stream, reply, requests);
        }
    }
}

fn respond(stream: &mut (impl Read + Write), reply: Option<Reply>, requests: &Mutex<Vec<Vec<u8>>>) {
    if matches!(reply, Some(Reply::Close)) {
        return;
    }
    let request = read_request(stream);
    if request.is_empty() {
        return;
    }
    requests.lock().unwrap().push(request);
    if let Some(Reply::Bytes(bytes)) = &reply {
        let _ = stream.write_all(bytes);
        let _ = stream.flush();
    }
    if let Some(Reply::Silence(time)) = reply {
        std::thread::sleep(time);
    }
}
