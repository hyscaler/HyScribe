// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

const EXAMPLE_SECRET: &str = "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY";
const EMPTY: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

fn signature(header: &str) -> &str {
    header.rsplit("Signature=").next().unwrap_or_default()
}

/// The first example of the S3 documentation: `GET /test.txt` of a range,
/// on 2013-05-24.
#[test]
fn s3_get_object_with_a_range() {
    let request = Canonical {
        method: "GET",
        path: "/test.txt",
        query: &[],
        headers: &[
            ("Host", "examplebucket.s3.amazonaws.com"),
            ("Range", "bytes=0-9"),
            ("x-amz-content-sha256", EMPTY),
            ("x-amz-date", "20130524T000000Z"),
        ],
        payload_hash: EMPTY,
    };
    let secret = Secret::new(EXAMPLE_SECRET.into());
    let scope = Scope {
        region: "us-east-1",
        service: "s3",
    };
    let header = authorization(
        ("AKIAIOSFODNN7EXAMPLE", &secret),
        scope,
        &request,
        1_369_353_600,
    );
    assert_eq!(
        header,
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request, \
         SignedHeaders=host;range;x-amz-content-sha256;x-amz-date, \
         Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
    );
}

/// The `PUT` example: a path with a `$`, a body and a storage class.
#[test]
fn s3_put_object_with_a_body_and_extra_headers() {
    let hash = sha256_hex(b"Welcome to Amazon S3.");
    assert_eq!(
        hash,
        "44ce7dd67c959e0d3524ffac1771dfbba87d2b6b4b4e99e42034a8b803f8b072"
    );
    let path = format!("/{}", encode("test$file.text", true));
    let request = Canonical {
        method: "PUT",
        path: &path,
        query: &[],
        headers: &[
            ("date", "Fri, 24 May 2013 00:00:00 GMT"),
            ("host", "examplebucket.s3.amazonaws.com"),
            ("x-amz-content-sha256", &hash),
            ("x-amz-date", "20130524T000000Z"),
            ("x-amz-storage-class", "REDUCED_REDUNDANCY"),
        ],
        payload_hash: &hash,
    };
    let secret = Secret::new(EXAMPLE_SECRET.into());
    let scope = Scope {
        region: "us-east-1",
        service: "s3",
    };
    let header = authorization(
        ("AKIAIOSFODNN7EXAMPLE", &secret),
        scope,
        &request,
        1_369_353_600,
    );
    assert_eq!(
        signature(&header),
        "98ad721746da40c64f1a55b78f14c238d841ea1380cd77a1b5971af0ece108bd"
    );
}

/// The bucket lifecycle example: a query parameter with no value.
#[test]
fn s3_get_with_a_valueless_query_parameter() {
    let request = Canonical {
        method: "GET",
        path: "/",
        query: &[("lifecycle", "")],
        headers: &[
            ("host", "examplebucket.s3.amazonaws.com"),
            ("x-amz-content-sha256", EMPTY),
            ("x-amz-date", "20130524T000000Z"),
        ],
        payload_hash: EMPTY,
    };
    let secret = Secret::new(EXAMPLE_SECRET.into());
    let scope = Scope {
        region: "us-east-1",
        service: "s3",
    };
    let header = authorization(
        ("AKIAIOSFODNN7EXAMPLE", &secret),
        scope,
        &request,
        1_369_353_600,
    );
    assert_eq!(
        signature(&header),
        "fea454ca298b7da1c68078a5d1bdbfbbe0d65c699e0f91ac7a200a0136783543"
    );
}

/// The list example: two query parameters, given out of order.
#[test]
fn s3_list_objects_sorts_its_query() {
    let request = Canonical {
        method: "GET",
        path: "/",
        query: &[("prefix", "J"), ("max-keys", "2")],
        headers: &[
            ("host", "examplebucket.s3.amazonaws.com"),
            ("x-amz-content-sha256", EMPTY),
            ("x-amz-date", "20130524T000000Z"),
        ],
        payload_hash: EMPTY,
    };
    let secret = Secret::new(EXAMPLE_SECRET.into());
    let scope = Scope {
        region: "us-east-1",
        service: "s3",
    };
    let header = authorization(
        ("AKIAIOSFODNN7EXAMPLE", &secret),
        scope,
        &request,
        1_369_353_600,
    );
    assert_eq!(
        signature(&header),
        "34b48302e7b5fa45bde8084f4b7868a86f0a534bc59db6670ed5711ef69dc6f7"
    );
}

/// The suite's `get-vanilla`, for a service that is not S3.
#[test]
fn the_suite_get_vanilla() {
    let request = Canonical {
        method: "GET",
        path: "/",
        query: &[],
        headers: &[
            ("Host", "example.amazonaws.com"),
            ("X-Amz-Date", "20150830T123600Z"),
        ],
        payload_hash: EMPTY,
    };
    let secret = Secret::new("wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY".into());
    let scope = Scope {
        region: "us-east-1",
        service: "service",
    };
    let header = authorization(("AKIDEXAMPLE", &secret), scope, &request, 1_440_938_160);
    assert_eq!(
        header,
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20150830/us-east-1/service/aws4_request, \
         SignedHeaders=host;x-amz-date, \
         Signature=5fa00fa31553b73ebf1942676e86291e8372ff2a2260956d9b8aae1d763fbf31"
    );
}

/// Spaces in a value are folded, as the suite's `get-header-value-multiline`
/// and `get-header-value-trim` expect.
#[test]
fn header_values_are_trimmed_and_folded() {
    assert_eq!(folded("  a   b \t c  "), "a b c");
    let secret = Secret::new("k".into());
    let scope = Scope {
        region: "r",
        service: "s",
    };
    let sign = |value: &str| {
        let request = Canonical {
            method: "GET",
            path: "/",
            query: &[],
            headers: &[("host", "h"), ("my-header", value)],
            payload_hash: EMPTY,
        };
        authorization(("a", &secret), scope, &request, 0)
    };
    assert_eq!(sign("  x   y "), sign("x y"));
    assert_ne!(sign("x y"), sign("x  z"));
}

#[test]
fn an_s3_request_carries_its_own_signed_headers() {
    let credentials = Credentials {
        access_key: "AKIAIOSFODNN7EXAMPLE".into(),
        secret: Secret::new(EXAMPLE_SECRET.into()),
        token: None,
    };
    let scope = Scope {
        region: "us-east-1",
        service: "s3",
    };
    let request = Canonical {
        method: "GET",
        path: "/test.txt",
        query: &[],
        headers: &[
            ("host", "examplebucket.s3.amazonaws.com"),
            ("range", "bytes=0-9"),
        ],
        payload_hash: EMPTY,
    };
    let headers = s3_headers(&credentials, scope, &request, 1_369_353_600);
    let names: Vec<&str> = headers.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        ["x-amz-date", "x-amz-content-sha256", "authorization"]
    );
    let value = |name: &str| {
        headers
            .iter()
            .find(|(found, _)| found == name)
            .map(|(_, value)| value.as_str())
    };
    assert_eq!(value("x-amz-date"), Some("20130524T000000Z"));
    assert!(
        value("authorization").unwrap().ends_with(
            "Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
        )
    );

    // A session token is sent and signed.
    let temporary = Credentials {
        token: Some(Secret::new("token".into())),
        ..credentials
    };
    let headers = s3_headers(&temporary, scope, &request, 1_369_353_600);
    let value = |name: &str| {
        headers
            .iter()
            .find(|(found, _)| found == name)
            .map(|(_, value)| value.as_str())
    };
    assert_eq!(value("x-amz-security-token"), Some("token"));
    assert!(
        value("authorization").unwrap().contains(
            "SignedHeaders=host;range;x-amz-content-sha256;x-amz-date;x-amz-security-token"
        )
    );
}

#[test]
fn secrets_never_print() {
    let credentials = Credentials {
        access_key: "AKIA".into(),
        secret: Secret::new("hunter2".into()),
        token: Some(Secret::new("tok3n".into())),
    };
    let shown = format!("{credentials:?}");
    assert!(!shown.contains("hunter2") && !shown.contains("tok3n"));
    assert!(shown.contains("AKIA") && shown.contains("[redacted]"));
}
