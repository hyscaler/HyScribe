// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use hyscribe_fetch::RootCertStore;

use super::*;
use crate::testing::{Fixed, Reply, Server, serve};

const NOW: i64 = 1_797_233_400;
/// 2026-12-14T13:00:00Z.
const END: i64 = NOW + 19_800;

const ROLE: &[u8] = br#"{"Code":"Success","LastUpdated":"2026-12-14T07:00:00Z","Type":"AWS-HMAC","AccessKeyId":"ASIAEXAMPLE","SecretAccessKey":"the-secret","Token":"the-token","Expiration":"2026-12-14T13:00:00Z"}"#;
const IDENTITY: &[u8] = br#"{"access_token":"eyJ0.token","refresh_token":"","expires_in":"86399","expires_on":"1797319800","resource":"https://storage.azure.com/","token_type":"Bearer"}"#;

fn to(server: &Server, url: &str) -> Transport {
    let endpoint = endpoint(url).unwrap();
    let net = Arc::new(Fixed(server.address));
    Transport::new(endpoint, RootCertStore::empty(), net, limits())
}

fn requests(server: &Server) -> Vec<(String, Vec<String>)> {
    server
        .seen()
        .iter()
        .map(|text| {
            let head = text.split("\r\n\r\n").next().unwrap();
            let mut lines = head.lines().map(str::to_ascii_lowercase);
            (lines.next().unwrap(), lines.collect())
        })
        .collect()
}

fn clock() -> (Arc<AtomicI64>, impl Fn() -> i64 + Send + Sync + 'static) {
    let time = Arc::new(AtomicI64::new(NOW));
    let read = Arc::clone(&time);
    (time, move || read.load(Ordering::SeqCst))
}

#[test]
fn an_aws_answer_gives_the_keys_and_the_end() {
    let (keys, end) = aws_credentials(ROLE).unwrap();
    assert_eq!((keys.access_key.as_str(), end), ("ASIAEXAMPLE", END));
    assert_eq!(keys.secret.expose(), "the-secret");
    assert_eq!(keys.token.as_ref().map(Secret::expose), Some("the-token"));
    // A role without a session token has none.
    let plain = br#"{"AccessKeyId":"A","SecretAccessKey":"S","Expiration":"2026-12-14T13:00:00Z"}"#;
    assert!(aws_credentials(plain).unwrap().0.token.is_none());
    for bad in [
        &b""[..],
        b"[]",
        b"\"text\"",
        b"{",
        br#"{"SecretAccessKey":"S","Expiration":"2026-12-14T13:00:00Z"}"#,
        br#"{"AccessKeyId":"","SecretAccessKey":"S","Expiration":"2026-12-14T13:00:00Z"}"#,
        br#"{"AccessKeyId":"A","Expiration":"2026-12-14T13:00:00Z"}"#,
        br#"{"AccessKeyId":"A","SecretAccessKey":"S"}"#,
        br#"{"AccessKeyId":"A","SecretAccessKey":"S","Expiration":"tomorrow"}"#,
        br#"{"AccessKeyId":7,"SecretAccessKey":"S","Expiration":"2026-12-14T13:00:00Z"}"#,
        b"{\"AccessKeyId\":\"\xff\",\"SecretAccessKey\":\"S\",\"Expiration\":\"2026-12-14T13:00:00Z\"}",
    ] {
        assert_eq!(aws_credentials(bad).err(), Some(Error::Malformed), "{bad:?}");
    }
}

#[test]
fn an_azure_answer_gives_the_token_and_the_end() {
    let (token, end) = azure_token(IDENTITY).unwrap();
    assert_eq!((token.expose(), end), ("eyJ0.token", 1_797_319_800));
    for bad in [
        &b""[..],
        b"{}",
        br#"{"access_token":"","expires_on":"1"}"#,
        br#"{"access_token":"t"}"#,
        br#"{"access_token":"t","expires_on":"soon"}"#,
        br#"{"access_token":"t","expires_on":1}"#,
    ] {
        assert_eq!(azure_token(bad).err(), Some(Error::Malformed), "{bad:?}");
    }
    assert!(!format!("{:?}", azure_token(IDENTITY).unwrap()).contains("eyJ0"));
}

#[test]
fn the_metadata_service_is_asked_for_a_session_token_then_the_role_then_its_keys() {
    let server = serve(
        vec![
            Reply::answer(200, &[], b"session-token"),
            Reply::answer(200, &[], b"the-role\nother"),
            Reply::answer(200, &[], ROLE),
            Reply::answer(200, &[], b"session-token"),
            Reply::answer(200, &[], b"the-role\nother"),
            Reply::answer(200, &[], ROLE),
        ],
        None,
    );
    let (time, read) = clock();
    let aws = Aws::new(to(&server, METADATA), AwsSource::Metadata).at(read);
    let keys = aws.credentials().unwrap();
    assert_eq!(keys.access_key, "ASIAEXAMPLE");
    let asked = requests(&server);
    assert_eq!(asked[0].0, "put /latest/api/token http/1.1");
    assert!(
        asked[0]
            .1
            .contains(&"x-aws-ec2-metadata-token-ttl-seconds: 21600".to_string())
    );
    assert!(asked[0].1.contains(&"host: 169.254.169.254".to_string()));
    assert_eq!(
        asked[1].0,
        "get /latest/meta-data/iam/security-credentials/ http/1.1"
    );
    assert_eq!(
        asked[2].0,
        "get /latest/meta-data/iam/security-credentials/the-role http/1.1"
    );
    for later in &asked[1..] {
        assert!(
            later
                .1
                .contains(&"x-aws-ec2-metadata-token: session-token".to_string())
        );
    }
    // Kept while it lasts, then asked again shortly before it ends.
    assert!(aws.credentials().is_ok());
    assert_eq!(requests(&server).len(), 3);
    time.store(END - MARGIN - 1, Ordering::SeqCst);
    assert!(aws.credentials().is_ok());
    assert_eq!(requests(&server).len(), 3);
    time.store(END - MARGIN, Ordering::SeqCst);
    assert!(aws.credentials().is_ok());
    assert_eq!(requests(&server).len(), 6);
}

#[test]
fn the_container_endpoint_is_asked_at_its_path() {
    let server = serve(vec![Reply::answer(200, &[], ROLE)], None);
    let source = AwsSource::Container("/v2/credentials/abc".into());
    let aws = Aws::new(to(&server, CONTAINER), source);
    assert_eq!(aws.credentials().unwrap().access_key, "ASIAEXAMPLE");
    let asked = requests(&server);
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].0, "get /v2/credentials/abc http/1.1");
    assert!(asked[0].1.contains(&"host: 169.254.170.2".to_string()));
    // Anything but a path is no endpoint to ask.
    let wrong = Aws::new(
        to(&server, CONTAINER),
        AwsSource::Container("http://evil/".into()),
    );
    assert_eq!(wrong.credentials().err(), Some(Error::Credentials));
    assert_eq!(requests(&server).len(), 1);
}

#[test]
fn a_platform_that_refuses_or_answers_oddly_is_an_error_and_nothing_is_kept() {
    let session = Reply::answer(200, &[], b"session-token");
    let named = Reply::answer(200, &[], b"the-role");
    for (replies, want) in [
        (
            vec![Reply::answer(403, &[], b"")],
            Error::Status(403, String::new()),
        ),
        (vec![Reply::answer(200, &[], b"")], Error::Malformed),
        (
            vec![Reply::answer(200, &[], b"has space")],
            Error::Malformed,
        ),
        (vec![Reply::answer(200, &[], b"\xff\xfe")], Error::Malformed),
        (
            vec![
                Reply::answer(200, &[], b""),
                named.clone(),
                Reply::answer(200, &[], ROLE),
            ],
            Error::Malformed,
        ),
        (
            vec![
                Reply::answer(200, &[], b"has space"),
                named.clone(),
                Reply::answer(200, &[], ROLE),
            ],
            Error::Malformed,
        ),
        (
            vec![session.clone(), Reply::answer(404, &[], b"")],
            Error::Status(404, String::new()),
        ),
        (
            vec![session.clone(), Reply::answer(200, &[], b"../other")],
            Error::Malformed,
        ),
        (
            vec![session.clone(), Reply::answer(200, &[], b"")],
            Error::Malformed,
        ),
        (
            vec![session.clone(), Reply::answer(200, &[], &[b'a'; 65])],
            Error::Malformed,
        ),
        (
            vec![
                session.clone(),
                named.clone(),
                Reply::answer(200, &[], b"{}"),
            ],
            Error::Malformed,
        ),
        (
            vec![session, named, Reply::answer(500, &[], b"")],
            Error::Status(500, String::new()),
        ),
    ] {
        let server = serve(replies, None);
        let aws = Aws::new(to(&server, METADATA), AwsSource::Metadata);
        assert_eq!(aws.credentials().err(), Some(want));
    }
    // A platform that is not there.
    let gone = serve(vec![Reply::Close], None);
    let aws = Aws::new(to(&gone, METADATA), AwsSource::Metadata);
    assert!(matches!(aws.credentials(), Err(Error::Transport(_))));
}

#[test]
fn a_failed_fetch_is_asked_again_and_a_good_one_replaces_it() {
    let server = serve(
        vec![Reply::answer(500, &[], b""), Reply::answer(200, &[], ROLE)],
        None,
    );
    let source = AwsSource::Container("/c".into());
    // The role runs to 13:00 on 2026-12-14, whatever the clock of the machine says.
    let aws = Aws::new(to(&server, CONTAINER), source).at(|| NOW);
    assert!(aws.credentials().is_err());
    assert!(aws.credentials().is_ok());
    assert!(aws.credentials().is_ok());
    assert_eq!(requests(&server).len(), 2);
}

#[test]
fn a_poisoned_cache_is_still_read() {
    let cache: Arc<Cache<u8>> = Arc::new(Cache::new());
    let held = Arc::clone(&cache);
    let broken = std::thread::spawn(move || {
        let _guard = held.held.lock().unwrap();
        std::hint::black_box(None::<u8>).unwrap();
    });
    assert!(broken.join().is_err());
    assert_eq!(cache.get(0, || Ok((7, 1_000))), Ok(7));
    assert_eq!(cache.get(0, || Err(Error::Malformed)), Ok(7));
}

#[test]
fn a_managed_identity_is_asked_for_a_token_for_the_storage_service() {
    let server = serve(vec![Reply::answer(200, &[], IDENTITY)], None);
    let (time, read) = clock();
    let identity = Identity::new(to(&server, METADATA)).at(read);
    assert_eq!(identity.token().unwrap().expose(), "eyJ0.token");
    let asked = requests(&server);
    assert_eq!(
        asked[0].0,
        "get /metadata/identity/oauth2/token?api-version=2018-02-01&resource=https%3a%2f%2fstorage.azure.com%2f http/1.1"
    );
    assert!(asked[0].1.contains(&"metadata: true".to_string()));
    assert!(identity.token().is_ok());
    assert_eq!(requests(&server).len(), 1);
    time.store(1_797_319_800 - MARGIN, Ordering::SeqCst);
    assert!(identity.token().is_ok());
    assert_eq!(requests(&server).len(), 2);
    assert!(format!("{identity:?}").contains("Identity"));
}

#[test]
fn a_managed_identity_that_is_refused_is_an_error() {
    let server = serve(
        vec![Reply::answer(400, &[], b"{\"error\":\"invalid_request\"}")],
        None,
    );
    let identity = Identity::new(to(&server, METADATA));
    assert_eq!(
        identity.token().err(),
        Some(Error::Status(400, String::new()))
    );
    let odd = serve(vec![Reply::answer(200, &[], b"nope")], None);
    let identity = Identity::new(to(&odd, METADATA));
    assert_eq!(identity.token().err(), Some(Error::Malformed));
}

#[test]
fn the_metadata_address_is_accepted_but_no_public_one_over_plain_http() {
    assert_eq!(endpoint(METADATA), Ok(metadata_endpoint()));
    assert_eq!(endpoint(CONTAINER), Ok(container_endpoint()));
    assert!(endpoint("http://example.com").is_err());
    assert_eq!(limits().total, Duration::from_secs(5));
    assert!(now() > 1_700_000_000);
}

#[test]
fn a_role_name_is_what_aws_gives() {
    for good in ["the-role", "a", "R+=,.@_-9", &"r".repeat(64)] {
        assert!(role(good), "{good}");
    }
    for bad in ["", "has space", "../other", "a/b", &"r".repeat(65)] {
        assert!(!role(bad), "{bad}");
    }
}
