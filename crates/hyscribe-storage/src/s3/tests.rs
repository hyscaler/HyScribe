// SPDX-License-Identifier: AGPL-3.0-or-later

use std::collections::HashMap;
use std::time::Duration;

use hyscribe_fetch::RootCertStore;

use super::*;
use crate::http::Limits;
use crate::sigv4::{Canonical, Secret, authorization};
use crate::testing::{Fixed, Reply, Server, serve, serve_with};
use crate::{Prefix, xml};

const SECRET: &str = "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY";
const NOW: i64 = 1_369_353_600;

fn credentials() -> Credentials {
    Credentials {
        access_key: "AKIAIOSFODNN7EXAMPLE".into(),
        secret: Secret::new(SECRET.into()),
        token: None,
    }
}

fn key(relative: &str) -> Key {
    Key::new(&Prefix::new("uploads").unwrap(), relative).unwrap()
}

/// A bucket on `server`, addressed as `path_style` says, signing at `NOW`.
fn bucket(server: &Server, path_style: bool) -> S3 {
    let (bucket, region) = ("my-bucket", "us-east-1");
    let endpoint = endpoint(
        Some("http://127.0.0.1:9000"),
        (bucket, region),
        path_style,
        true,
    );
    let endpoint = endpoint.unwrap();
    let net = Arc::new(Fixed(server.address));
    let transport = Transport::new(endpoint, RootCertStore::empty(), net, Limits::default());
    let names = (bucket.to_string(), region.to_string());
    S3::new(transport, names, path_style, Arc::new(credentials())).at(|| NOW)
}

/// A request as the server saw it: its first line, headers (lower case
/// names) and body.
struct Seen {
    line: String,
    headers: HashMap<String, String>,
    body: String,
}

fn seen(server: &Server, at: usize) -> Seen {
    let text = server.seen().remove(at);
    let (head, body) = text.split_once("\r\n\r\n").unwrap();
    let mut lines = head.lines();
    let line = lines.next().unwrap().to_string();
    let headers = lines
        .filter_map(|line| line.split_once(": "))
        .map(|(name, value)| (name.to_ascii_lowercase(), value.to_string()))
        .collect();
    Seen {
        line,
        headers,
        body: body.to_string(),
    }
}

/// What a store does with a request: signs what it received again and
/// compares.
fn verified(request: &Seen) -> bool {
    let (method, rest) = request.line.split_once(' ').unwrap();
    let target = rest.strip_suffix(" HTTP/1.1").unwrap();
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let pairs: Vec<(String, String)> = query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap();
            (percent(name), percent(value))
        })
        .collect();
    let pairs: Vec<(&str, &str)> = pairs
        .iter()
        .map(|(n, v)| (n.as_str(), v.as_str()))
        .collect();
    let given = &request.headers["authorization"];
    let signed = given
        .split("SignedHeaders=")
        .nth(1)
        .and_then(|rest| rest.split(',').next())
        .unwrap();
    let headers: Vec<(&str, &str)> = signed
        .split(';')
        .map(|name| (name, request.headers[name].as_str()))
        .collect();
    let canonical = Canonical {
        method,
        path,
        query: &pairs,
        headers: &headers,
        payload_hash: &request.headers["x-amz-content-sha256"],
    };
    let scope = Scope {
        region: "us-east-1",
        service: "s3",
    };
    let secret = Secret::new(SECRET.into());
    let again = authorization(("AKIAIOSFODNN7EXAMPLE", &secret), scope, &canonical, NOW);
    again == *given
        && request.headers["x-amz-content-sha256"] == sha256_hex(request.body.as_bytes())
}

fn percent(text: &str) -> String {
    xml::percent_decode(text).unwrap()
}

#[test]
fn a_put_is_signed_over_what_it_sends() {
    let server = serve(vec![Reply::answer(200, &[], b"")], None);
    let store = bucket(&server, true);
    let options = PutOptions {
        content_type: "image/jpeg".into(),
        cache_control: Some("public, max-age=31536000, immutable".into()),
        acl: Some("public-read".into()),
    };
    let done = store.put(
        &key("2026/12/a b$c.jpg"),
        b"JPEG",
        &options,
        Condition::Absent,
    );
    assert_eq!(done, Ok(Stored::Done));
    let request = seen(&server, 0);
    assert_eq!(
        request.line,
        "PUT /my-bucket/uploads/2026/12/a%20b%24c.jpg HTTP/1.1"
    );
    assert_eq!(request.headers["host"], "127.0.0.1:9000");
    assert_eq!(request.headers["content-type"], "image/jpeg");
    assert_eq!(request.headers["if-none-match"], "*");
    assert_eq!(request.headers["x-amz-acl"], "public-read");
    assert_eq!(
        request.headers["cache-control"],
        "public, max-age=31536000, immutable"
    );
    assert_eq!(request.headers["x-amz-date"], "20130524T000000Z");
    assert_eq!(request.body, "JPEG");
    assert!(request.headers["authorization"].starts_with(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request, SignedHeaders=cache-control;content-type;host;if-none-match;x-amz-acl;x-amz-content-sha256;x-amz-date, "
    ));
    assert!(verified(&request));

    // A replacing put without the optional headers.
    let plain = PutOptions {
        content_type: "text/plain".into(),
        ..PutOptions::default()
    };
    store
        .put(&key("a.txt"), b"", &plain, Condition::Replace)
        .unwrap();
    let request = seen(&server, 1);
    assert!(!request.headers.contains_key("if-none-match"));
    assert!(
        !request.headers.contains_key("x-amz-acl")
            && !request.headers.contains_key("cache-control")
    );
    assert!(verified(&request));
}

#[test]
fn virtual_hosted_addressing_leaves_the_bucket_to_the_host() {
    let server = serve(vec![Reply::answer(204, &[], b"")], None);
    let store = bucket(&server, false);
    assert_eq!(store.transport.endpoint().host, "my-bucket.127.0.0.1");
    assert!(format!("{store:?}").contains("my-bucket"));
    store.delete(&key("a.jpg")).unwrap();
    let request = seen(&server, 0);
    assert_eq!(request.line, "DELETE /uploads/a.jpg HTTP/1.1");
    assert_eq!(request.headers["host"], "my-bucket.127.0.0.1:9000");
    assert!(verified(&request));
}

#[test]
fn the_endpoint_defaults_to_aws() {
    let named = |url, path_style| endpoint(url, ("my-bucket", "eu-west-2"), path_style, false);
    let host = |url, path_style| named(url, path_style).unwrap().host;
    assert_eq!(host(None, false), "my-bucket.s3.eu-west-2.amazonaws.com");
    assert_eq!(host(None, true), "s3.eu-west-2.amazonaws.com");
    assert_eq!(
        host(Some("https://abc.r2.cloudflarestorage.com"), true),
        "abc.r2.cloudflarestorage.com"
    );
    assert_eq!(
        named(Some("http://minio:9000"), true),
        Err(EndpointError::Plain)
    );
    assert!(named(None, false).unwrap().tls);
}

#[test]
fn bucket_names_are_s3s() {
    for good in ["abc", "my-bucket", "a.b.c", "0a9", &"a".repeat(63)] {
        assert!(valid_bucket(good), "{good}");
    }
    for bad in [
        "",
        "ab",
        "My-Bucket",
        "-abc",
        "abc-",
        ".abc",
        "abc.",
        "a_c",
        "a/c",
        "a c",
        &"a".repeat(64),
    ] {
        assert!(!valid_bucket(bad), "{bad}");
    }
}

#[test]
fn a_put_says_whether_the_key_was_taken() {
    let error = br#"<Error><Code>AccessDenied</Code><Message>no</Message></Error>"#;
    let server = serve(
        vec![
            Reply::answer(412, &[], b""),
            Reply::answer(403, &[], error),
            Reply::answer(500, &[], b"oops"),
        ],
        None,
    );
    let store = bucket(&server, true);
    let options = PutOptions::default();
    let put = || store.put(&key("a.jpg"), b"x", &options, Condition::Absent);
    assert_eq!(put(), Ok(Stored::Taken));
    assert_eq!(put(), Err(Error::Status(403, "AccessDenied".into())));
    assert_eq!(put(), Err(Error::Status(500, String::new())));
}

#[test]
fn an_object_is_read_whole_or_by_range() {
    let server = serve(
        vec![
            Reply::answer(
                200,
                &[
                    ("ETag", "\"abc\""),
                    ("Last-Modified", "Fri, 24 May 2013 00:00:00 GMT"),
                ],
                b"0123456789",
            ),
            Reply::answer(206, &[("Content-Range", "bytes 2-4/10")], b"234"),
            Reply::answer(404, &[], b"<Error><Code>NoSuchKey</Code></Error>"),
            Reply::answer(403, &[], b"<Error><Code>AccessDenied</Code></Error>"),
            Reply::answer(200, &[], b"0123456789"),
            Reply::Bytes(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\nabc".to_vec()),
        ],
        None,
    );
    let store = bucket(&server, true);
    let whole = store.get(&key("a.jpg"), None, 100).unwrap().unwrap();
    assert_eq!(whole.bytes, b"0123456789");
    assert_eq!(
        whole.meta,
        Meta {
            size: 10,
            etag: Some("\"abc\"".into()),
            modified: Some(1_369_353_600)
        }
    );
    assert!(!seen(&server, 0).headers.contains_key("range"));
    let part = store
        .get(&key("a.jpg"), Some((2, 4)), 100)
        .unwrap()
        .unwrap();
    assert_eq!(part.bytes, b"234");
    assert_eq!(part.meta.size, 10);
    let ranged = seen(&server, 1);
    assert_eq!(ranged.headers["range"], "bytes=2-4");
    assert!(verified(&ranged));
    assert_eq!(store.get(&key("a.jpg"), None, 100), Ok(None));
    assert_eq!(
        store.get(&key("a.jpg"), None, 100),
        Err(Error::Status(403, "AccessDenied".into()))
    );
    assert_eq!(
        store.get(&key("a.jpg"), None, 5),
        Err(Error::Transport(crate::http::Error::TooLarge))
    );
    let unsized_ = store.get(&key("a.jpg"), None, 100).unwrap().unwrap();
    assert_eq!((unsized_.bytes, unsized_.meta.size), (b"abc".to_vec(), 3));
}

#[test]
fn an_object_is_described_by_its_head() {
    let server = serve(
        vec![
            Reply::answer(200, &[("ETag", "\"e\"")], b""),
            Reply::answer(404, &[], b""),
            Reply::answer(500, &[], b""),
            Reply::Bytes(b"HTTP/1.1 200 OK\r\n\r\n".to_vec()),
        ],
        None,
    );
    let store = bucket(&server, true);
    // The answer to a HEAD names a length with no body; the fake server's
    // `Content-Length` stands for the object's.
    let found = store.head(&key("a.jpg"));
    assert_eq!(
        found
            .as_ref()
            .map(|meta| meta.as_ref().map(|m| m.etag.clone())),
        Ok(Some(Some("\"e\"".into())))
    );
    assert_eq!(store.head(&key("a.jpg")), Ok(None));
    assert_eq!(
        store.head(&key("a.jpg")),
        Err(Error::Status(500, String::new()))
    );
    assert_eq!(store.head(&key("a.jpg")), Err(Error::Malformed));
    let request = seen(&server, 0);
    assert!(request.line.starts_with("HEAD /my-bucket/uploads/a.jpg"));
    assert!(verified(&request));
}

fn page(keys: &[(&str, u64)], next: Option<&str>) -> Reply {
    let objects: String = keys
        .iter()
        .map(|(key, size)| format!("<Contents><Key>{key}</Key><Size>{size}</Size></Contents>"))
        .collect();
    let more = match next {
        Some(token) => format!(
            "<IsTruncated>true</IsTruncated><NextContinuationToken>{token}</NextContinuationToken>"
        ),
        None => "<IsTruncated>false</IsTruncated>".to_string(),
    };
    let body = format!("<ListBucketResult>{objects}{more}</ListBucketResult>");
    Reply::answer(200, &[], body.as_bytes())
}

#[test]
fn a_listing_follows_its_pages() {
    let server = serve(
        vec![
            page(&[("uploads/2026/a%20b.jpg", 1)], Some("tok+en/=")),
            page(&[("uploads/2026/c.jpg", 2)], None),
        ],
        None,
    );
    let store = bucket(&server, true);
    let found = store.list("uploads/2026/", 10).unwrap();
    let keys: Vec<(&str, u64)> = found.iter().map(|e| (e.key.as_str(), e.size)).collect();
    assert_eq!(
        keys,
        [("uploads/2026/a b.jpg", 1), ("uploads/2026/c.jpg", 2)]
    );
    let first = seen(&server, 0);
    assert_eq!(
        first.line,
        "GET /my-bucket?encoding-type=url&list-type=2&prefix=uploads%2F2026%2F HTTP/1.1"
    );
    let second = seen(&server, 1);
    assert!(
        second.line.contains("continuation-token=tok%2Ben%2F%3D"),
        "{}",
        second.line
    );
    assert!(verified(&first) && verified(&second));
}

#[test]
fn a_listing_is_bounded_and_checked() {
    let server = serve(vec![page(&[("a", 1), ("b", 1)], None)], None);
    assert_eq!(bucket(&server, true).list("p/", 1), Err(Error::TooMany));
    let truncated = br#"<ListBucketResult><IsTruncated>true</IsTruncated></ListBucketResult>"#;
    let server = serve(vec![Reply::answer(200, &[], truncated)], None);
    assert_eq!(bucket(&server, true).list("p/", 10), Err(Error::Malformed));
    let server = serve(vec![Reply::answer(200, &[], b"<ListBucketResult>")], None);
    assert_eq!(bucket(&server, true).list("p/", 10), Err(Error::Malformed));
    let server = serve(
        vec![Reply::answer(
            404,
            &[],
            b"<Error><Code>NoSuchBucket</Code></Error>",
        )],
        None,
    );
    assert_eq!(
        bucket(&server, true).list("p/", 10),
        Err(Error::Status(404, "NoSuchBucket".into()))
    );
    // A store that never stops saying there is more.
    let server = serve(vec![page(&[], Some("again"))], None);
    assert_eq!(bucket(&server, true).list("p/", 10), Err(Error::TooMany));
    assert_eq!(server.seen().len(), MAX_PAGES);
}

#[test]
fn a_delete_of_nothing_is_done() {
    let server = serve(
        vec![
            Reply::answer(204, &[], b""),
            Reply::answer(404, &[], b""),
            Reply::answer(200, &[], b""),
            Reply::answer(403, &[], b"<Error><Code>AccessDenied</Code></Error>"),
        ],
        None,
    );
    let store = bucket(&server, true);
    for _ in 0..3 {
        assert_eq!(store.delete(&key("a.jpg")), Ok(()));
    }
    assert_eq!(
        store.delete(&key("a.jpg")),
        Err(Error::Status(403, "AccessDenied".into()))
    );
}

#[test]
fn a_missing_bucket_is_no_missing_object() {
    let gone = br#"<Error><Code>NoSuchBucket</Code></Error>"#;
    let server = serve(vec![Reply::answer(404, &[], gone)], None);
    let store = bucket(&server, true);
    let gone = || Error::Status(404, "NoSuchBucket".into());
    assert_eq!(store.get(&key("a.jpg"), None, 10), Err(gone()));
    // A HEAD answer has no body to name the bucket.
    assert_eq!(store.head(&key("a.jpg")), Ok(None));
    assert_eq!(store.delete(&key("a.jpg")), Err(gone()));
}

#[test]
fn a_session_token_is_sent_and_signed() {
    let server = serve(vec![Reply::answer(204, &[], b"")], None);
    let mut store = bucket(&server, true);
    store.credentials = Arc::new(Credentials {
        token: Some(Secret::new("session".into())),
        ..credentials()
    });
    store.delete(&key("a.jpg")).unwrap();
    let request = seen(&server, 0);
    assert_eq!(request.headers["x-amz-security-token"], "session");
    assert!(request.headers["authorization"].contains("x-amz-security-token"));
}

#[test]
fn credentials_that_cannot_be_had_stop_the_call() {
    struct Gone;
    impl Provider for Gone {
        fn credentials(&self) -> Result<Credentials, Error> {
            Err(Error::Credentials)
        }
    }
    let server = serve(vec![Reply::answer(204, &[], b"")], None);
    let mut store = bucket(&server, true);
    store.credentials = Arc::new(Gone);
    assert_eq!(store.delete(&key("a.jpg")), Err(Error::Credentials));
    assert!(server.seen().is_empty());
}

#[test]
fn a_store_that_does_not_answer_is_a_transport_error() {
    let server = serve(vec![Reply::Silence(Duration::from_secs(5))], None);
    let (bucket_name, region) = ("my-bucket", "us-east-1");
    let endpoint = endpoint(
        Some("http://127.0.0.1:9000"),
        (bucket_name, region),
        true,
        true,
    )
    .unwrap();
    let limits = Limits {
        connect: Duration::from_secs(5),
        total: Duration::from_millis(200),
    };
    let net = Arc::new(Fixed(server.address));
    let transport = Transport::new(endpoint, RootCertStore::empty(), net, limits);
    let names = (bucket_name.to_string(), region.to_string());
    // The clock of a store is the system's.
    let store = S3::new(transport, names, true, Arc::new(credentials()));
    assert_eq!(
        store.delete(&key("a.jpg")),
        Err(Error::Transport(crate::http::Error::Timeout))
    );
}

#[test]
fn every_call_to_a_store_that_hangs_up_is_a_transport_error() {
    let server = serve(vec![Reply::Close], None);
    let store = bucket(&server, false);
    let k = key("a");
    let down = |result: Result<(), Error>| assert!(matches!(result, Err(Error::Transport(_))));
    down(store.create_bucket());
    down(
        store
            .put(&k, b"x", &PutOptions::default(), Condition::Replace)
            .map(|_| ()),
    );
    down(store.get(&k, None, 10).map(|_| ()));
    down(store.head(&k).map(|_| ()));
    down(store.list("uploads/", 10).map(|_| ()));
    down(store.delete(&k));
}

#[test]
fn a_virtual_hosted_bucket_is_made_at_the_root() {
    let server = serve(vec![Reply::answer(200, &[], b"")], None);
    assert_eq!(bucket(&server, false).create_bucket(), Ok(()));
    assert!(seen(&server, 0).line.starts_with("PUT / "));
}

#[test]
fn what_fits_the_limits_exactly_is_read() {
    let server = serve(
        vec![
            Reply::answer(200, &[], b"abc"),
            page(&[("a", 1), ("b", 1)], None),
        ],
        None,
    );
    let store = bucket(&server, true);
    assert!(store.get(&key("a.jpg"), None, 3).unwrap().is_some());
    assert_eq!(store.list("p/", 2).unwrap().len(), 2);
}

fn parse_request(request: &[u8]) -> (String, String, Vec<u8>) {
    let text = String::from_utf8_lossy(request);
    let (head, body) = text.split_once("\r\n\r\n").unwrap();
    let first = head.lines().next().unwrap();
    let mut parts = first.split(' ');
    let method = parts.next().unwrap().to_string();
    let path = parts.next().unwrap().to_string();
    (method, path, body.as_bytes().to_vec())
}

#[test]
fn without_conditional_put_uses_head_and_leaves_out_the_header() {
    let server = serve(vec![Reply::answer(200, &[], b"")], None);
    let store = bucket(&server, true).with_conditional_put(true);
    let options = PutOptions {
        content_type: "image/jpeg".into(),
        ..PutOptions::default()
    };
    let k = key("yes.jpg");
    let done = store.put(&k, b"YES", &options, Condition::Absent);
    assert_eq!(done, Ok(Stored::Done));
    let req = seen(&server, 0);
    assert_eq!(req.headers["if-none-match"], "*");
    assert!(verified(&req));

    let server = serve(
        vec![
            Reply::answer(404, &[], b""),
            Reply::answer(200, &[], b""),
            Reply::answer(200, &[], b""),
        ],
        None,
    );
    let store = bucket(&server, true).with_conditional_put(false);
    let k = key("no.jpg");
    let done = store.put(&k, b"NO", &options, Condition::Absent);
    assert_eq!(done, Ok(Stored::Done));
    let head = seen(&server, 0);
    assert_eq!(head.line, "HEAD /my-bucket/uploads/no.jpg HTTP/1.1");
    assert!(verified(&head));
    let put = seen(&server, 1);
    assert_eq!(put.line, "PUT /my-bucket/uploads/no.jpg HTTP/1.1");
    assert!(!put.headers.contains_key("if-none-match"));
    assert_eq!(put.body, "NO");
    assert!(verified(&put));

    // A replacing put sends no HEAD and no condition header.
    let done = store.put(&k, b"NEW", &options, Condition::Replace);
    assert_eq!(done, Ok(Stored::Done));
    assert_eq!(server.seen().len(), 3);
    let replace = seen(&server, 2);
    assert_eq!(replace.line, "PUT /my-bucket/uploads/no.jpg HTTP/1.1");
    assert!(!replace.headers.contains_key("if-none-match"));
    assert!(verified(&replace));
    assert!(store.locks.held().is_empty());
}

#[test]
fn without_conditional_put_refuses_an_existing_object_and_head_errors() {
    let options = PutOptions::default();
    let k = key("a.jpg");

    let server = serve(vec![Reply::answer(200, &[], b"")], None);
    let store = bucket(&server, true).with_conditional_put(false);
    let res = store.put(&k, b"x", &options, Condition::Absent);
    assert_eq!(res, Ok(Stored::Taken));
    assert_eq!(server.seen().len(), 1);
    assert!(seen(&server, 0).line.starts_with("HEAD "));
    assert!(store.locks.held().is_empty());

    for status in [403_u16, 500_u16] {
        let server = serve(vec![Reply::answer(status, &[], b"")], None);
        let store = bucket(&server, true).with_conditional_put(false);
        let res = store.put(&k, b"x", &options, Condition::Absent);
        assert_eq!(res, Err(Error::Status(status, String::new())));
        assert_eq!(server.seen().len(), 1);
        assert!(seen(&server, 0).line.starts_with("HEAD "));
        assert!(store.locks.held().is_empty());
    }
}

#[test]
fn without_conditional_put_frees_the_lock_after_an_error_or_panic() {
    let options = PutOptions::default();
    let k = key("a.jpg");
    let server = serve(
        vec![
            Reply::answer(404, &[], b""),
            Reply::answer(500, &[], b""),
            Reply::answer(404, &[], b""),
            Reply::answer(200, &[], b""),
        ],
        None,
    );
    let store = bucket(&server, true).with_conditional_put(false);
    let err = store.put(&k, b"x", &options, Condition::Absent);
    assert_eq!(err, Err(Error::Status(500, String::new())));
    assert!(store.locks.held().is_empty());
    let ok = store.put(&k, b"x", &options, Condition::Absent);
    assert_eq!(ok, Ok(Stored::Done));
    assert!(store.locks.held().is_empty());

    struct Panics;
    impl Provider for Panics {
        fn credentials(&self) -> Result<Credentials, Error> {
            panic!("boom");
        }
    }
    let server = serve(
        vec![Reply::answer(404, &[], b""), Reply::answer(200, &[], b"")],
        None,
    );
    let mut store = bucket(&server, true).with_conditional_put(false);
    store.credentials = Arc::new(Panics);
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = store.put(&k, b"x", &options, Condition::Absent);
    }));
    assert!(caught.is_err());
    assert!(store.locks.held().is_empty());
    store.credentials = Arc::new(credentials());
    let ok = store.put(&k, b"x", &options, Condition::Absent);
    assert_eq!(ok, Ok(Stored::Done));
    assert!(store.locks.held().is_empty());
}

#[test]
fn two_threads_putting_one_key_without_conditional_put_keep_the_first() {
    let objects: Arc<Mutex<HashMap<String, Vec<u8>>>> = Arc::new(Mutex::new(HashMap::new()));
    let stored = Arc::clone(&objects);
    let (put_started, wait_put) = std::sync::mpsc::channel();
    let put_started = Mutex::new(Some(put_started));
    let server = serve_with(move |raw| {
        let (method, path, body) = parse_request(raw);
        match method.as_str() {
            "HEAD" => match stored.lock().unwrap().get(&path) {
                Some(bytes) => {
                    let len = bytes.len();
                    let res = format!("HTTP/1.1 200 OK\r\nContent-Length: {len}\r\n\r\n");
                    res.into_bytes()
                }
                None => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_vec(),
            },
            "PUT" => {
                if let Some(tx) = put_started.lock().unwrap().take() {
                    let _ = tx.send(());
                    // Let the second thread reach the key lock while the first
                    // put is still in flight on the server.
                    std::thread::sleep(Duration::from_millis(80));
                }
                stored.lock().unwrap().insert(path, body);
                b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".to_vec()
            }
            _ => b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\n\r\n".to_vec(),
        }
    });
    let store = Arc::new(bucket(&server, true).with_conditional_put(false));
    let options = PutOptions::default();
    let s1 = Arc::clone(&store);
    let o1 = options.clone();
    let first = std::thread::spawn(move || {
        let k = key("same.jpg");
        s1.put(&k, b"first", &o1, Condition::Absent)
    });
    wait_put.recv_timeout(Duration::from_secs(5)).unwrap();
    let k = key("same.jpg");
    let second = store.put(&k, b"second", &options, Condition::Absent);
    let first = first.join().unwrap();
    assert_eq!(first, Ok(Stored::Done));
    assert_eq!(second, Ok(Stored::Taken));
    let kept = objects.lock().unwrap();
    let bytes = kept.get("/my-bucket/uploads/same.jpg").map(Vec::as_slice);
    assert_eq!(bytes, Some(&b"first"[..]));
    let methods: Vec<String> = server
        .seen()
        .iter()
        .map(|req| req.split_once(' ').unwrap().0.to_string())
        .collect();
    assert_eq!(methods, ["HEAD", "PUT", "HEAD"]);
    assert!(store.locks.held().is_empty());
}

#[test]
fn different_keys_do_not_wait_for_each_other_without_conditional_put() {
    let (a_in_put, wait_a) = std::sync::mpsc::channel();
    let (release_a, wait_release) = std::sync::mpsc::channel();
    let a_in_put = Mutex::new(Some(a_in_put));
    let wait_release = Mutex::new(wait_release);
    let server = serve_with(move |raw| {
        let (method, path, _) = parse_request(raw);
        match method.as_str() {
            "HEAD" => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_vec(),
            "PUT" => {
                if path.ends_with("/a.jpg") {
                    if let Some(tx) = a_in_put.lock().unwrap().take() {
                        let _ = tx.send(());
                    }
                    let waited = wait_release
                        .lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(5));
                    if waited.is_err() {
                        return b"HTTP/1.1 500 X\r\nContent-Length: 0\r\n\r\n".to_vec();
                    }
                }
                b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".to_vec()
            }
            _ => b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\n\r\n".to_vec(),
        }
    });
    let store = Arc::new(bucket(&server, true).with_conditional_put(false));
    let options = PutOptions::default();
    let s1 = Arc::clone(&store);
    let o1 = options.clone();
    let first = std::thread::spawn(move || {
        let k = key("a.jpg");
        s1.put(&k, b"one", &o1, Condition::Absent)
    });
    wait_a.recv_timeout(Duration::from_secs(5)).unwrap();
    let k = key("b.jpg");
    let second = store.put(&k, b"two", &options, Condition::Absent);
    assert_eq!(second, Ok(Stored::Done));
    let _ = release_a.send(());
    assert_eq!(first.join().unwrap(), Ok(Stored::Done));
    assert!(store.locks.held().is_empty());
}
