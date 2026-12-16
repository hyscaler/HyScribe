// SPDX-License-Identifier: AGPL-3.0-or-later

use std::net::SocketAddr;

use super::*;
use crate::testing::{Fixed, Reply, serve, tls_config};

fn endpoint(tls: bool) -> Endpoint {
    Endpoint {
        host: "pages.test".into(),
        port: 9000,
        tls,
    }
}

fn get(path: &str, max_body: usize) -> Request {
    Request {
        method: "GET",
        target: path.into(),
        headers: vec![("host".into(), "pages.test:9000".into())],
        body: Vec::new(),
        max_body,
    }
}

fn plain(address: SocketAddr, limits: Limits) -> Transport {
    let net = Arc::new(Fixed(address));
    Transport::new(endpoint(false), RootCertStore::empty(), net, limits)
}

#[test]
fn endpoints_are_parsed_strictly() {
    let ok = |url, allow| Endpoint::parse(url, allow);
    let host = |host: &str, port, tls| Endpoint {
        host: host.into(),
        port,
        tls,
    };
    assert_eq!(
        ok("https://s3.example.com", false),
        Ok(host("s3.example.com", 443, true))
    );
    assert_eq!(
        ok("https://s3.example.com/", false),
        Ok(host("s3.example.com", 443, true))
    );
    assert_eq!(
        ok("https://s3.example.com:8443", false),
        Ok(host("s3.example.com", 8443, true))
    );
    assert_eq!(
        ok("https://[2001:db8::1]:9000", false),
        Ok(host("2001:db8::1", 9000, true))
    );
    assert_eq!(
        ok("http://127.0.0.1:9000", true),
        Ok(host("127.0.0.1", 9000, false))
    );
    assert_eq!(
        ok("http://localhost", true),
        Ok(host("localhost", 80, false))
    );
    assert_eq!(
        ok("http://LocalHost:81", true),
        Ok(host("LocalHost", 81, false))
    );
    assert_eq!(
        ok("http://10.1.2.3:9000", true),
        Ok(host("10.1.2.3", 9000, false))
    );
    assert_eq!(ok("http://[::1]:9000", true), Ok(host("::1", 9000, false)));
    for plain in [
        "http://127.0.0.1:9000",
        "http://minio:9000",
        "http://8.8.8.8",
        "http://s3.example.com",
    ] {
        assert_eq!(ok(plain, false), Err(EndpointError::Plain), "{plain}");
    }
    for plain in [
        "http://minio:9000",
        "http://8.8.8.8",
        "http://s3.example.com",
    ] {
        assert_eq!(ok(plain, true), Err(EndpointError::Plain), "{plain}");
    }
    for bad in [
        "",
        "ftp://x",
        "s3.example.com",
        "https://",
        "https://:443",
        "https://a b",
        "https://user@host",
        "https://host/path",
        "https://host?q=1",
        "https://host:0",
        "https://host:99999",
        "https://host:",
        "https://[::1",
        "https://[::1]x",
        "https://a:b:c",
        "https://.host",
        "https://-host",
    ] {
        assert_eq!(ok(bad, true), Err(EndpointError::Syntax), "{bad}");
    }
}

#[test]
fn the_host_header_leaves_out_a_default_port() {
    let at = |host: &str, port, tls| Endpoint {
        host: host.into(),
        port,
        tls,
    };
    assert_eq!(at("a.test", 443, true).authority(), "a.test");
    assert_eq!(at("a.test", 80, false).authority(), "a.test");
    assert_eq!(at("a.test", 80, true).authority(), "a.test:80");
    assert_eq!(at("a.test", 443, false).authority(), "a.test:443");
    assert_eq!(at("::1", 9000, false).authority(), "[::1]:9000");
    assert_eq!(at("::1", 443, true).authority(), "[::1]");
}

#[test]
fn a_request_is_sent_and_its_answer_read() {
    let server = serve(
        vec![Reply::answer(200, &[("ETag", "\"abc\"")], b"hello")],
        None,
    );
    let transport = plain(server.address, Limits::default());
    assert_eq!(transport.endpoint(), &endpoint(false));
    assert!(format!("{transport:?}").contains("pages.test"));
    let mut request = get("/bucket/key?x=1", 100);
    request.method = "PUT";
    request.body = b"payload".to_vec();
    request.headers.push(("x-test".into(), "1".into()));
    let response = transport.send(request).unwrap();
    assert_eq!(response.status, 200);
    assert_eq!(response.body, b"hello");
    assert_eq!(response.header("etag"), Some("\"abc\""));
    assert_eq!(response.header("missing"), None);
    let seen = server.seen();
    assert!(
        seen[0].starts_with("PUT /bucket/key?x=1 HTTP/1.1\r\n"),
        "{}",
        seen[0]
    );
    assert!(seen[0].contains("x-test: 1\r\n") && seen[0].contains("user-agent: HyScribe\r\n"));
    assert!(seen[0].contains("accept-encoding: identity") && seen[0].ends_with("payload"));
}

#[test]
fn a_redirect_is_an_answer_never_followed() {
    let server = serve(
        vec![Reply::answer(
            307,
            &[("Location", "http://169.254.169.254/")],
            b"",
        )],
        None,
    );
    let response = plain(server.address, Limits::default())
        .send(get("/", 10))
        .unwrap();
    assert_eq!(response.status, 307);
    assert_eq!(server.seen().len(), 1);
}

#[test]
fn an_answer_over_the_limit_is_refused() {
    let server = serve(vec![Reply::answer(200, &[], &[b'x'; 11])], None);
    let transport = plain(server.address, Limits::default());
    assert_eq!(transport.send(get("/", 10)), Err(Error::TooLarge));
    assert_eq!(transport.send(get("/", 11)).unwrap().body.len(), 11);
}

#[test]
fn a_broken_exchange_is_an_error() {
    let garbage = serve(vec![Reply::Bytes(b"not http\r\n\r\n".to_vec())], None);
    let transport = plain(garbage.address, Limits::default());
    assert_eq!(transport.send(get("/", 10)), Err(Error::Protocol));
    let closed = serve(vec![Reply::Close], None);
    let transport = plain(closed.address, Limits::default());
    assert_eq!(transport.send(get("/", 10)), Err(Error::Protocol));
    // A body cut short, and a header that is not one.
    let cut = serve(
        vec![Reply::Bytes(
            b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nabc".to_vec(),
        )],
        None,
    );
    let transport = plain(cut.address, Limits::default());
    assert_eq!(transport.send(get("/", 10)), Err(Error::Protocol));
    let mut bad = get("/", 10);
    bad.headers.push(("bad name".into(), "x".into()));
    assert_eq!(transport.send(bad), Err(Error::Protocol));
}

#[test]
fn a_silent_store_times_out() {
    let server = serve(vec![Reply::Silence(Duration::from_secs(5))], None);
    let limits = Limits {
        connect: Duration::from_secs(5),
        total: Duration::from_millis(300),
    };
    let transport = plain(server.address, limits);
    assert_eq!(transport.send(get("/", 10)), Err(Error::Timeout));
}

/// A net that cannot resolve, one that resolves to nothing, and a refused
/// address.
#[test]
fn a_store_that_cannot_be_reached_is_an_error() {
    struct Nowhere(u8);
    impl Net for Nowhere {
        fn resolve<'a>(&'a self, _: &'a str, _: u16) -> hyscribe_fetch::Boxed<'a, Vec<SocketAddr>> {
            let answer = match self.0 {
                0 => Err(std::io::ErrorKind::NotFound.into()),
                1 => Ok(vec![]),
                _ => Ok(vec!["127.0.0.1:1".parse().unwrap()]),
            };
            Box::pin(std::future::ready(answer))
        }

        fn dial(&self, address: SocketAddr) -> hyscribe_fetch::Boxed<'_, tokio::net::TcpStream> {
            Box::pin(tokio::net::TcpStream::connect(address))
        }
    }
    for kind in 0..3 {
        let net = Arc::new(Nowhere(kind));
        let transport = Transport::new(
            endpoint(false),
            RootCertStore::empty(),
            net,
            Limits::default(),
        );
        assert_eq!(transport.send(get("/", 10)), Err(Error::Connect), "{kind}");
    }
}

#[test]
fn a_connect_that_hangs_times_out() {
    // A listener that never accepts, its backlog filled.
    struct Hang;
    impl Net for Hang {
        fn resolve<'a>(&'a self, _: &'a str, _: u16) -> hyscribe_fetch::Boxed<'a, Vec<SocketAddr>> {
            Box::pin(std::future::ready(Ok(vec!["127.0.0.1:9".parse().unwrap()])))
        }

        fn dial(&self, _: SocketAddr) -> hyscribe_fetch::Boxed<'_, tokio::net::TcpStream> {
            Box::pin(std::future::pending())
        }
    }
    let limits = Limits {
        connect: Duration::from_millis(200),
        total: Duration::from_secs(5),
    };
    let transport = Transport::new(
        endpoint(false),
        RootCertStore::empty(),
        Arc::new(Hang),
        limits,
    );
    assert_eq!(transport.send(get("/", 10)), Err(Error::Timeout));
}

#[test]
fn tls_verifies_the_name_and_the_chain() {
    let (config, roots) = tls_config();
    let server = serve(vec![Reply::answer(200, &[], b"secure")], Some(config));
    let net = Arc::new(Fixed(server.address));
    let trusting = Transport::new(
        endpoint(true),
        roots,
        Arc::clone(&net) as _,
        Limits::default(),
    );
    let response = trusting.send(get("/", 10)).unwrap();
    assert_eq!(
        (response.status, response.body.as_slice()),
        (200, &b"secure"[..])
    );
    // The certificate names pages.test only, and an address names nothing.
    let other = Endpoint {
        host: "other.test".into(),
        ..endpoint(true)
    };
    let (_, roots) = tls_config();
    let wrong = Transport::new(other, roots, Arc::clone(&net) as _, Limits::default());
    assert_eq!(wrong.send(get("/", 10)), Err(Error::Tls));
    let address = Endpoint {
        host: "127.0.0.1".into(),
        ..endpoint(true)
    };
    let (_, roots) = tls_config();
    let by_address = Transport::new(address, roots, Arc::clone(&net) as _, Limits::default());
    assert_eq!(by_address.send(get("/", 10)), Err(Error::Tls));
    // No certificates to trust, and a name that is none.
    let none = Transport::new(
        endpoint(true),
        RootCertStore::empty(),
        Arc::clone(&net) as _,
        Limits::default(),
    );
    assert_eq!(none.send(get("/", 10)), Err(Error::Tls));
    let (_, roots) = tls_config();
    let nameless = Endpoint {
        host: "not a name".into(),
        ..endpoint(true)
    };
    let invalid = Transport::new(nameless, roots, net as _, Limits::default());
    assert_eq!(invalid.send(get("/", 10)), Err(Error::Tls));
}

#[test]
fn a_transport_without_its_runtime_is_closed() {
    let mut transport = plain("127.0.0.1:9".parse().unwrap(), Limits::default());
    transport.runtime.take().unwrap().shutdown_background();
    assert_eq!(transport.send(get("/", 10)), Err(Error::Closed));
}

/// Dropped inside a runtime, a transport does not panic.
#[tokio::test]
async fn a_transport_drops_where_a_runtime_runs() {
    drop(plain("127.0.0.1:9".parse().unwrap(), Limits::default()));
}

#[test]
fn a_request_in_a_log_holds_no_credential_or_body() {
    let request = Request {
        method: "PUT",
        target: "/c/blob?sv=2022&sig=SECRETSIG&X-Amz-Signature=abc&prefix=a%2Fb".into(),
        headers: vec![
            ("Host".into(), "example.com".into()),
            (
                "Authorization".into(),
                "AWS4-HMAC-SHA256 Credential=AKIA/...".into(),
            ),
            ("x-amz-security-token".into(), "SESSIONTOKEN".into()),
            ("x-amz-date".into(), "20261214T000000Z".into()),
        ],
        body: b"private bytes".to_vec(),
        max_body: 10,
    };
    let shown = format!("{request:?}");
    for secret in ["SECRETSIG", "abc", "AKIA", "SESSIONTOKEN", "private bytes"] {
        assert!(!shown.contains(secret), "{shown}");
    }
    assert!(shown.contains("sv=2022"), "{shown}");
    assert!(shown.contains("prefix=a%2Fb"), "{shown}");
    assert!(shown.contains("x-amz-date"), "{shown}");
    assert!(shown.contains("13 bytes"), "{shown}");
    let bare = Request {
        target: "/c".into(),
        ..request
    };
    assert!(format!("{bare:?}").contains("\"/c\""));
}

#[test]
fn a_bracketed_address_may_leave_out_its_port() {
    assert_eq!(
        Endpoint::parse("https://[2001:db8::1]", false),
        Ok(Endpoint {
            host: "2001:db8::1".into(),
            port: 443,
            tls: true
        })
    );
    assert_eq!(
        Endpoint::parse("https://[2001:db8::1]x", false),
        Err(EndpointError::Syntax)
    );
}
