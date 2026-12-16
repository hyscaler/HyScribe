// SPDX-License-Identifier: AGPL-3.0-or-later

use crate::Error;

#[test]
fn the_fuzz_entry_point_reads_every_shape() {
    for data in [
        &b"<a><b>t</b></a>"[..],
        b"<ListBucketResult><Contents><Key>a</Key><Size>1</Size></Contents></ListBucketResult>",
        b"<Error><Code>X</Code></Error>",
        b"<a>",
        b"<!DOCTYPE a>",
        b"",
        b"\xff",
    ] {
        crate::fuzzing::xml(data);
    }
}

#[test]
fn the_credentials_entry_point_reads_every_shape() {
    for data in [
        &br#"{"AccessKeyId":"A","SecretAccessKey":"S","Expiration":"2026-12-14T13:00:00Z"}"#[..],
        br#"{"access_token":"t","expires_on":"1"}"#,
        b"Zm9vYg==",
        b"2026-12-14T07:30:00Z",
        b"",
        b"\xff\x00",
    ] {
        crate::fuzzing::credentials(data);
    }
}

#[test]
fn a_status_code_that_is_not_plain_is_dropped() {
    assert_eq!(
        Error::status(403, "AccessDenied"),
        Error::Status(403, "AccessDenied".into())
    );
    assert_eq!(
        Error::status(403, "a.b9"),
        Error::Status(403, "a.b9".into())
    );
    for odd in ["\u{1b}[31mred", "has space", "ü", &"a".repeat(65)] {
        assert_eq!(Error::status(500, odd), Error::Status(500, String::new()));
    }
}
