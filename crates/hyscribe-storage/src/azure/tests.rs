// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::Arc;

use hyscribe_fetch::RootCertStore;

use super::*;
use crate::Prefix;
use crate::http::Limits;
use crate::testing::{Fixed, Reply, Server, serve};

const KEY: &str = "YXp1cmUgdGVzdCBrZXkgMDEyMzQ1Njc4OWFiY2RlZg==";
const NOW: i64 = 1_797_233_400;
const DATE: &str = "Mon, 14 Dec 2026 07:30:00 GMT";

fn key(relative: &str) -> Key {
    Key::new(&Prefix::new("uploads").unwrap(), relative).unwrap()
}

fn auth() -> Auth {
    Auth::Key {
        account: "myaccount".into(),
        key: Secret::new(KEY.into()),
    }
}

fn container(server: &Server, auth: Auth, account_in_path: bool) -> Azure {
    let endpoint = endpoint(Some("http://127.0.0.1:10000"), "myaccount", true).unwrap();
    let net = Arc::new(Fixed(server.address));
    let transport = Transport::new(endpoint, RootCertStore::empty(), net, Limits::default());
    Azure::new(transport, "c".into(), auth, account_in_path).at(|| NOW)
}

/// A request as the server saw it.
fn seen(server: &Server, at: usize) -> (String, std::collections::HashMap<String, String>, String) {
    let text = server.seen().remove(at);
    let (head, body) = text.split_once("\r\n\r\n").unwrap();
    let mut lines = head.lines();
    let line = lines.next().unwrap().to_string();
    let headers = lines
        .filter_map(|line| line.split_once(": "))
        .map(|(name, value)| (name.to_ascii_lowercase(), value.to_string()))
        .collect();
    (line, headers, body.to_string())
}

#[test]
fn the_string_to_sign_is_the_documented_one() {
    // The example of the Shared Key documentation: Get Container Metadata.
    let canonical = Canonical {
        method: "GET",
        length: None,
        content_type: "",
        if_none_match: "",
        ms_headers: &[
            ("x-ms-version", "2015-02-21"),
            ("x-ms-date", "Fri, 26 Jun 2015 23:39:12 GMT"),
        ],
        account: "myaccount",
        path: "/mycontainer",
        query: &[
            ("timeout", "20"),
            ("restype", "container"),
            ("comp", "metadata"),
        ],
    };
    assert_eq!(
        string_to_sign(&canonical),
        "GET\n\n\n\n\n\n\n\n\n\n\n\nx-ms-date:Fri, 26 Jun 2015 23:39:12 GMT\nx-ms-version:2015-02-21\n\
         /myaccount/mycontainer\ncomp:metadata\nrestype:container\ntimeout:20"
    );
    let key = Secret::new(KEY.into());
    assert_eq!(
        shared_key("myaccount", &key, &canonical).as_deref(),
        Some("SharedKey myaccount:vCWKHgsbZNqupUNuWcRlAZgiB6mhedq533f0NYX9oTA=")
    );
    assert_eq!(
        shared_key("myaccount", &Secret::new("not base64".into()), &canonical),
        None
    );
}

#[test]
fn a_put_with_a_body_a_type_and_a_condition_is_signed_over_them() {
    let canonical = Canonical {
        method: "PUT",
        length: Some(5),
        content_type: "text/plain",
        if_none_match: "*",
        ms_headers: &[
            ("x-ms-blob-type", "BlockBlob"),
            ("x-ms-date", DATE),
            ("x-ms-version", VERSION),
        ],
        account: "myaccount",
        path: "/c/uploads/a%20b.txt",
        query: &[],
    };
    let signed = shared_key("myaccount", &Secret::new(KEY.into()), &canonical);
    assert_eq!(
        signed.as_deref(),
        Some("SharedKey myaccount:hl42FYCjzc7gFga4Y6XH2CP6kJo+iQoiWTfYnTXkLDY=")
    );
    // Values of a name given twice are one line.
    let twice = Canonical {
        query: &[("a", "1"), ("a", "2"), ("B", "3")],
        ..canonical
    };
    assert!(string_to_sign(&twice).ends_with("\na:1,2\nb:3"));
}

#[test]
fn names_of_accounts_and_containers_are_checked() {
    for name in ["abc", "my-container", "a1b2c3", &"a".repeat(63)] {
        assert!(valid_container(name), "{name}");
    }
    for name in [
        "ab",
        "-abc",
        "abc-",
        "a--b",
        "ABC",
        "a_b",
        "a.b",
        &"a".repeat(64),
    ] {
        assert!(!valid_container(name), "{name}");
    }
    assert!(valid_account("myaccount1") && valid_account(&"a".repeat(24)));
    for name in ["ab", "My", "my-account", "a.b", &"a".repeat(25)] {
        assert!(!valid_account(name), "{name}");
    }
    assert!(
        valid_key(KEY)
            && !valid_key("")
            && !valid_key("not base64!")
            && !valid_key(&"AAAA".repeat(600))
    );
    assert!(endpoint(None, "myaccount", false).is_ok());
    assert!(endpoint(Some("http://10.0.0.1"), "myaccount", false).is_err());
}

#[test]
fn a_put_sends_what_the_signature_covers() {
    let server = serve(
        vec![Reply::answer(201, &[], b""), Reply::answer(201, &[], b"")],
        None,
    );
    let store = container(&server, auth(), false);
    let options = PutOptions {
        content_type: "text/plain".into(),
        cache_control: Some("public, max-age=60".into()),
        acl: Some("public-read".into()),
    };
    let put = store.put(&key("a b.txt"), b"hello", &options, Condition::Absent);
    assert_eq!(put, Ok(Stored::Done));
    let (line, headers, body) = seen(&server, 0);
    assert_eq!(line, "PUT /c/uploads/a%20b.txt HTTP/1.1");
    assert_eq!(body, "hello");
    assert_eq!(headers["x-ms-date"], DATE);
    assert_eq!(headers["x-ms-version"], VERSION);
    assert_eq!(headers["x-ms-blob-type"], "BlockBlob");
    assert_eq!(headers["x-ms-blob-cache-control"], "public, max-age=60");
    assert_eq!(headers["if-none-match"], "*");
    assert_eq!(headers["content-type"], "text/plain");
    assert!(!headers.contains_key("x-amz-acl") && !headers.contains_key("x-ms-blob-acl"));
    // The server signs what it received and gets the same signature.
    let canonical = Canonical {
        method: "PUT",
        length: Some(5),
        content_type: "text/plain",
        if_none_match: "*",
        ms_headers: &[
            ("x-ms-blob-cache-control", "public, max-age=60"),
            ("x-ms-blob-type", "BlockBlob"),
            ("x-ms-date", DATE),
            ("x-ms-version", VERSION),
        ],
        account: "myaccount",
        path: "/c/uploads/a%20b.txt",
        query: &[],
    };
    let again = shared_key("myaccount", &Secret::new(KEY.into()), &canonical);
    assert_eq!(again.as_deref(), Some(headers["authorization"].as_str()));
    let replace = store.put(&key("a.txt"), b"", &options, Condition::Replace);
    assert_eq!(replace, Ok(Stored::Done));
    let second = seen(&server, 1).1;
    assert!(!second.contains_key("if-none-match"));
    // A Put Blob with no body still says so.
    assert_eq!(second.get("content-length").map(String::as_str), Some("0"));
}

#[test]
fn a_name_taken_is_told_and_other_failures_are_named() {
    let server = serve(
        vec![
            Reply::answer(409, &[("x-ms-error-code", "BlobAlreadyExists")], b""),
            Reply::answer(412, &[], b""),
            Reply::answer(409, &[("x-ms-error-code", "ContainerBeingDeleted")], b""),
            Reply::answer(
                403,
                &[],
                b"<Error><Code>AuthenticationFailed</Code></Error>",
            ),
        ],
        None,
    );
    let store = container(&server, auth(), false);
    let put = |store: &Azure| store.put(&key("a"), b"x", &PutOptions::default(), Condition::Absent);
    assert_eq!(put(&store), Ok(Stored::Taken));
    assert_eq!(put(&store), Ok(Stored::Taken));
    assert_eq!(
        put(&store),
        Err(Error::Status(409, "ContainerBeingDeleted".into()))
    );
    assert_eq!(
        put(&store),
        Err(Error::Status(403, "AuthenticationFailed".into()))
    );
}

#[test]
fn a_range_is_asked_with_x_ms_range_and_read_with_its_description() {
    let reply = Reply::answer(
        206,
        &[
            ("content-range", "bytes 2-4/10"),
            ("etag", "\"0x1\""),
            ("last-modified", "Mon, 14 Dec 2026 07:00:00 GMT"),
        ],
        b"234",
    );
    let server = serve(
        vec![
            reply,
            Reply::answer(404, &[("x-ms-error-code", "BlobNotFound")], b""),
        ],
        None,
    );
    let store = container(&server, auth(), false);
    let got = store.get(&key("a"), Some((2, 4)), 10).unwrap().unwrap();
    assert_eq!(got.bytes, b"234");
    assert_eq!(got.meta.size, 10);
    assert_eq!(got.meta.etag.as_deref(), Some("\"0x1\""));
    assert_eq!(got.meta.modified, Some(NOW as u64 - 1800));
    let (line, headers, _) = seen(&server, 0);
    assert_eq!(line, "GET /c/uploads/a HTTP/1.1");
    assert_eq!(headers["x-ms-range"], "bytes=2-4");
    assert!(!headers.contains_key("range"));
    assert_eq!(store.get(&key("a"), None, 10), Ok(None));
}

#[test]
fn a_whole_get_a_big_body_and_a_missing_container() {
    let server = serve(
        vec![
            Reply::answer(200, &[], b"whole"),
            Reply::answer(200, &[], b"too long a body"),
            Reply::answer(404, &[("x-ms-error-code", "ContainerNotFound")], b""),
        ],
        None,
    );
    let store = container(&server, auth(), false);
    let got = store.get(&key("a"), None, 100).unwrap().unwrap();
    assert_eq!((got.bytes, got.meta.size), (b"whole".to_vec(), 5));
    assert_eq!(
        store.get(&key("a"), None, 4),
        Err(Error::Transport(crate::http::Error::TooLarge))
    );
    assert_eq!(
        store.get(&key("a"), None, 4),
        Err(Error::Status(404, "ContainerNotFound".into()))
    );
}

#[test]
fn head_and_delete() {
    let server = serve(
        vec![
            Reply::answer(404, &[("x-ms-error-code", "BlobNotFound")], b""),
            Reply::answer(500, &[], b""),
            Reply::Bytes(b"HTTP/1.1 200 OK\r\n\r\n".to_vec()),
            Reply::answer(202, &[], b""),
            Reply::answer(404, &[], b"<Error><Code>BlobNotFound</Code></Error>"),
            Reply::answer(403, &[], b""),
        ],
        None,
    );
    let store = container(&server, auth(), false);
    assert_eq!(store.head(&key("a")), Ok(None));
    assert_eq!(
        store.head(&key("a")),
        Err(Error::Status(500, String::new()))
    );
    // No length to give a description from.
    assert_eq!(store.head(&key("a")), Err(Error::Malformed));
    assert_eq!(store.delete(&key("a")), Ok(()));
    assert_eq!(store.delete(&key("a")), Ok(()));
    assert_eq!(
        store.delete(&key("a")),
        Err(Error::Status(403, String::new()))
    );
    assert_eq!(seen(&server, 0).0, "HEAD /c/uploads/a HTTP/1.1");
    assert_eq!(seen(&server, 3).0, "DELETE /c/uploads/a HTTP/1.1");
}

#[test]
fn a_listing_follows_the_markers() {
    let first = br#"<EnumerationResults><Blobs>
        <Blob><Name>uploads/a.jpg</Name><Properties><Content-Length>1</Content-Length></Properties></Blob>
        </Blobs><NextMarker>m 1</NextMarker></EnumerationResults>"#;
    let last = br#"<EnumerationResults><Blobs>
        <Blob><Name>uploads/b.jpg</Name><Properties><Content-Length>2</Content-Length></Properties></Blob>
        </Blobs><NextMarker/></EnumerationResults>"#;
    let server = serve(
        vec![
            Reply::answer(200, &[], first),
            Reply::answer(200, &[], last),
        ],
        None,
    );
    let store = container(&server, auth(), false);
    let found = store.list("uploads/2026/", 10).unwrap();
    assert_eq!(found.len(), 2);
    assert_eq!(found[1].size, 2);
    assert_eq!(
        seen(&server, 0).0,
        "GET /c?comp=list&maxresults=5000&prefix=uploads%2F2026%2F&restype=container HTTP/1.1"
    );
    assert_eq!(
        seen(&server, 1).0,
        "GET /c?comp=list&marker=m%201&maxresults=5000&prefix=uploads%2F2026%2F&restype=container HTTP/1.1"
    );
}

#[test]
fn a_listing_is_bounded_and_checked() {
    let page = |name: &str, next: &str| {
        format!(
            "<EnumerationResults><Blobs><Blob><Name>{name}</Name><Properties><Content-Length>1</Content-Length></Properties></Blob></Blobs>{next}</EnumerationResults>"
        )
    };
    let more = page("a", "<NextMarker>m</NextMarker>");
    let server = serve(
        vec![
            Reply::answer(200, &[], page("a", "").as_bytes()),
            Reply::answer(200, &[], page("a", "").as_bytes()),
            Reply::answer(200, &[], b"<EnumerationResults"),
            Reply::answer(500, &[], b""),
        ],
        None,
    );
    let store = container(&server, auth(), false);
    assert_eq!(store.list("p", 1).map(|found| found.len()), Ok(1));
    assert_eq!(store.list("p", 0), Err(Error::TooMany));
    assert_eq!(store.list("p", 5), Err(Error::Malformed));
    assert_eq!(store.list("p", 5), Err(Error::Status(500, String::new())));
    // A store that never stops giving a marker is stopped.
    let endless = serve(
        (0..MAX_PAGES)
            .map(|_| Reply::answer(200, &[], more.as_bytes()))
            .collect(),
        None,
    );
    let store = container(&endless, auth(), false);
    assert_eq!(store.list("p", usize::MAX), Err(Error::TooMany));
}

#[test]
fn the_emulators_addressing_has_the_account_in_the_path() {
    let server = serve(vec![Reply::answer(201, &[], b"")], None);
    let store = container(&server, auth(), true);
    assert_eq!(
        store.put(&key("a"), b"x", &PutOptions::default(), Condition::Absent),
        Ok(Stored::Done)
    );
    let (line, headers, _) = seen(&server, 0);
    assert_eq!(line, "PUT /myaccount/c/uploads/a HTTP/1.1");
    let canonical = Canonical {
        method: "PUT",
        length: Some(1),
        content_type: "",
        if_none_match: "*",
        ms_headers: &[
            ("x-ms-blob-type", "BlockBlob"),
            ("x-ms-date", DATE),
            ("x-ms-version", VERSION),
        ],
        account: "myaccount",
        path: "/myaccount/c/uploads/a",
        query: &[],
    };
    let again = shared_key("myaccount", &Secret::new(KEY.into()), &canonical);
    assert_eq!(again.as_deref(), Some(headers["authorization"].as_str()));
}

#[test]
fn a_shared_access_signature_is_sent_as_the_query_and_nothing_is_signed() {
    let server = serve(
        vec![Reply::answer(200, &[], b"{}"), Reply::answer(200, &[], b"")],
        None,
    );
    let sas = Auth::Sas {
        account: "myaccount".into(),
        token: Secret::new("?sv=2023-11-03&sp=rw&sig=a%2Bb%3D".into()),
    };
    let store = container(&server, sas, false);
    let got = store.get(&key("a"), None, 10).unwrap().unwrap();
    assert_eq!(got.bytes, b"{}");
    let (line, headers, _) = seen(&server, 0);
    assert_eq!(
        line,
        "GET /c/uploads/a?sig=a%2Bb%3D&sp=rw&sv=2023-11-03 HTTP/1.1"
    );
    assert!(!headers.contains_key("authorization"));
    assert_eq!(headers["x-ms-version"], VERSION);
    let bad = Auth::Sas {
        account: "myaccount".into(),
        token: Secret::new("sv=%zz".into()),
    };
    let store = container(&server, bad, false);
    assert_eq!(store.head(&key("a")), Err(Error::Credentials));
    // A key that is not base64 cannot sign.
    let broken = Auth::Key {
        account: "myaccount".into(),
        key: Secret::new("!".into()),
    };
    assert_eq!(
        container(&server, broken, false).head(&key("a")),
        Err(Error::Credentials)
    );
}

#[test]
fn a_container_is_made_or_refused() {
    let server = serve(
        vec![
            Reply::answer(201, &[], b""),
            Reply::answer(409, &[("x-ms-error-code", "ContainerAlreadyExists")], b""),
        ],
        None,
    );
    let store = container(&server, auth(), false);
    assert_eq!(store.create_container(), Ok(()));
    assert_eq!(
        store.create_container(),
        Err(Error::Status(409, "ContainerAlreadyExists".into()))
    );
    assert_eq!(seen(&server, 0).0, "PUT /c?restype=container HTTP/1.1");
    assert!(
        format!("{store:?}").contains("myaccount") || format!("{store:?}").contains("container")
    );
    assert!(!format!("{store:?}").contains(KEY));
}

#[derive(Debug)]
struct Fixed1(Option<&'static str>);

impl Tokens for Fixed1 {
    fn token(&self) -> Result<Secret, Error> {
        self.0
            .map(|token| Secret::new(token.into()))
            .ok_or(Error::Credentials)
    }
}

#[test]
fn a_managed_identity_sends_its_token_and_signs_nothing() {
    let server = serve(vec![Reply::answer(200, &[], b"{}")], None);
    let bearer = Auth::Bearer {
        account: "myaccount".into(),
        tokens: Arc::new(Fixed1(Some("eyJ0.token"))),
    };
    let store = container(&server, bearer, false);
    assert!(store.get(&key("a"), None, 10).unwrap().is_some());
    let (line, headers, _) = seen(&server, 0);
    assert_eq!(line, "GET /c/uploads/a HTTP/1.1");
    assert_eq!(headers["authorization"], "Bearer eyJ0.token");
    assert_eq!(headers["x-ms-version"], VERSION);
    // A token that cannot be had stops the request before it is sent.
    let none = Auth::Bearer {
        account: "myaccount".into(),
        tokens: Arc::new(Fixed1(None)),
    };
    assert_eq!(
        container(&server, none, false).head(&key("a")),
        Err(Error::Credentials)
    );
    assert_eq!(server.seen().len(), 1);
}

#[test]
fn the_emulators_path_names_the_account_whatever_signs() {
    let server = serve(vec![Reply::answer(200, &[], b"{}")], None);
    let sas = Auth::Sas {
        account: "myaccount".into(),
        token: Secret::new("sv=1".into()),
    };
    assert!(
        container(&server, sas, true)
            .get(&key("a"), None, 10)
            .is_ok()
    );
    let bearer = Auth::Bearer {
        account: "myaccount".into(),
        tokens: Arc::new(Fixed1(Some("t"))),
    };
    assert!(
        container(&server, bearer, true)
            .get(&key("a"), None, 10)
            .is_ok()
    );
    let seen = server.seen();
    assert!(
        seen[0].starts_with("GET /myaccount/c/uploads/a?sv=1 "),
        "{seen:?}"
    );
    assert!(
        seen[1].starts_with("GET /myaccount/c/uploads/a "),
        "{seen:?}"
    );
    let bad = Auth::Sas {
        account: "myaccount".into(),
        token: Secret::new("%zz=1".into()),
    };
    assert_eq!(
        container(&server, bad, false).head(&key("a")),
        Err(Error::Credentials)
    );
}

#[test]
fn every_call_to_a_store_that_hangs_up_is_a_transport_error() {
    let server = serve(vec![Reply::Close], None);
    let store = container(&server, auth(), false);
    let k = key("a");
    let down = |result: Result<(), Error>| assert!(matches!(result, Err(Error::Transport(_))));
    down(store.create_container());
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
fn what_fits_the_limits_exactly_is_read_from_azure() {
    let blob = |i: usize| {
        format!(
            "<Blob><Name>b{i}</Name><Properties><Content-Length>1</Content-Length></Properties></Blob>"
        )
    };
    let big: String = (0..1500).map(blob).collect();
    let big = format!("<EnumerationResults><Blobs>{big}</Blobs></EnumerationResults>");
    assert!(big.len() > (64 << 10));
    let server = serve(
        vec![
            Reply::answer(200, &[], b"abc"),
            Reply::answer(200, &[], big.as_bytes()),
        ],
        None,
    );
    let store = container(&server, auth(), false);
    assert!(store.get(&key("a.jpg"), None, 3).unwrap().is_some());
    assert_eq!(store.list("b", 2000).map(|found| found.len()), Ok(1500));
}
