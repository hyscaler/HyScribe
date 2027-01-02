// SPDX-License-Identifier: AGPL-3.0-or-later

//! The S3 client against a real store: the MinIO container that
//! `reference/default-install/db.sh up` starts verifies every signature, so
//! these tests need no cloud account. They fail, not skip, without it.

use std::sync::atomic::{AtomicU32, Ordering};

use super::*;
use crate::http::Limits;
use crate::sigv4::Secret;
use crate::{Prefix, xml};

use crate::minio::{ACCESS_KEY, SECRET_KEY, endpoint_url, with_minio};

fn credentials(secret: &str) -> Credentials {
    Credentials {
        access_key: ACCESS_KEY.into(),
        secret: Secret::new(secret.into()),
        token: None,
    }
}

fn client(bucket: &str, secret: &str, path_style: bool) -> S3 {
    let url = endpoint_url();
    let (bucket, region) = (bucket.to_string(), "us-east-1".to_string());
    let endpoint = endpoint(Some(&url), (&bucket, &region), path_style, true).unwrap();
    let net = Arc::new(hyscribe_fetch::System);
    let roots = hyscribe_fetch::RootCertStore::empty();
    let transport = Transport::new(endpoint, roots, net, Limits::default());
    S3::new(
        transport,
        (bucket, region),
        path_style,
        Arc::new(credentials(secret)),
    )
}

/// A new bucket, named for this test run.
fn bucket() -> S3 {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let name = format!(
        "hs-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let store = client(&name, SECRET_KEY, true);
    store.create_bucket().unwrap();
    assert_eq!(
        store.create_bucket(),
        Err(Error::Status(409, "BucketAlreadyOwnedByYou".into()))
    );
    store
}

fn key(relative: &str) -> Key {
    Key::new(&Prefix::new("uploads").unwrap(), relative).unwrap()
}

#[test]
fn objects_round_trip_through_a_real_store() {
    with_minio(|| {
        let store = bucket();
        let options = PutOptions {
            content_type: "image/jpeg".into(),
            cache_control: Some("public, max-age=31536000, immutable".into()),
            acl: None,
        };
        let name = key("2026/12/a b+c é$&=.jpg");
        assert_eq!(store.get(&name, None, 100), Ok(None));
        assert_eq!(store.head(&name), Ok(None));
        assert_eq!(
            store.put(&name, b"0123456789", &options, Condition::Absent),
            Ok(Stored::Done)
        );
        assert_eq!(
            store.put(&name, b"other", &options, Condition::Absent),
            Ok(Stored::Taken)
        );
        let whole = store.get(&name, None, 100).unwrap().unwrap();
        assert_eq!(whole.bytes, b"0123456789");
        assert_eq!(whole.meta.size, 10);
        assert!(whole.meta.etag.is_some() && whole.meta.modified.is_some());
        let part = store.get(&name, Some((2, 4)), 100).unwrap().unwrap();
        assert_eq!((part.bytes.as_slice(), part.meta.size), (&b"234"[..], 10));
        assert_eq!(store.head(&name).unwrap().unwrap().size, 10);
        assert_eq!(
            store.put(&name, b"replaced", &options, Condition::Replace),
            Ok(Stored::Done)
        );
        assert_eq!(
            store.get(&name, None, 100).unwrap().unwrap().bytes,
            b"replaced"
        );
        let seen = store
            .call("HEAD", (Some(name.as_str()), &[]), &[], &[], 0)
            .unwrap();
        assert_eq!(seen.header("content-type"), Some("image/jpeg"));
        assert_eq!(
            seen.header("cache-control"),
            Some("public, max-age=31536000, immutable")
        );
        store.delete(&name).unwrap();
        store.delete(&name).unwrap();
        assert_eq!(store.head(&name), Ok(None));
    });
}

#[test]
fn a_big_object_and_an_empty_one() {
    with_minio(|| {
        let store = bucket();
        let options = PutOptions::default();
        let big: Vec<u8> = (0..(8 << 20)).map(|n| (n % 251) as u8).collect();
        store
            .put(&key("big.bin"), &big, &options, Condition::Replace)
            .unwrap();
        let back = store.get(&key("big.bin"), None, 9 << 20).unwrap().unwrap();
        assert!(back.bytes == big);
        assert_eq!(
            store.get(&key("big.bin"), None, 1 << 20),
            Err(Error::Transport(crate::http::Error::TooLarge))
        );
        store
            .put(&key("empty"), b"", &options, Condition::Replace)
            .unwrap();
        assert_eq!(store.head(&key("empty")).unwrap().unwrap().size, 0);
    });
}

#[test]
fn a_listing_by_prefix_follows_every_page() {
    with_minio(|| {
        let store = bucket();
        let options = PutOptions::default();
        for n in 0..1005 {
            let name = format!("2026/12/n{n:04}.txt");
            store
                .put(&key(&name), b"x", &options, Condition::Replace)
                .unwrap();
        }
        store
            .put(
                &key("2027/01/other.txt"),
                b"yy",
                &options,
                Condition::Replace,
            )
            .unwrap();
        store
            .put(&key("2026/12 sp/é.txt"), b"y", &options, Condition::Replace)
            .unwrap();
        let december = store.list("uploads/2026/12/", 5000).unwrap();
        assert_eq!(december.len(), 1005);
        assert_eq!(
            december.first().map(|e| e.key.as_str()),
            Some("uploads/2026/12/n0000.txt")
        );
        assert!(december.iter().all(|entry| entry.size == 1));
        let all = store.list("uploads/", 5000).unwrap();
        assert_eq!(all.len(), 1007);
        assert!(
            all.iter()
                .any(|entry| entry.key == "uploads/2026/12 sp/é.txt")
        );
        assert_eq!(store.list("uploads/", 100), Err(Error::TooMany));
        assert_eq!(
            store.list("uploads/nothing/", 10),
            Ok(Vec::<xml::Entry>::new())
        );
    });
}

#[test]
fn a_wrong_secret_or_a_missing_bucket_is_refused_by_name() {
    with_minio(|| {
        let store = bucket();
        let name = client(&store.bucket, "not-the-secret", true);
        assert_eq!(
            name.head(&key("a.jpg")),
            Err(Error::Status(403, String::new())),
            "a HEAD has no body to name the error"
        );
        assert_eq!(
            name.get(&key("a.jpg"), None, 10),
            Err(Error::Status(403, "SignatureDoesNotMatch".into()))
        );
        let missing = client("hs-test-no-such-bucket", SECRET_KEY, true);
        assert_eq!(
            missing.get(&key("a.jpg"), None, 10),
            Err(Error::Status(404, "NoSuchBucket".into()))
        );
        let options = PutOptions::default();
        assert_eq!(
            missing.put(&key("a.jpg"), b"x", &options, Condition::Replace),
            Err(Error::Status(404, "NoSuchBucket".into()))
        );
    });
}

#[test]
fn objects_round_trip_without_conditional_put() {
    with_minio(|| {
        let store = bucket().with_conditional_put(false);
        let options = PutOptions {
            content_type: "image/jpeg".into(),
            cache_control: Some("public, max-age=31536000, immutable".into()),
            acl: None,
        };
        let name = key("2027/01/plain.jpg");
        assert_eq!(
            store.put(&name, b"0123456789", &options, Condition::Absent),
            Ok(Stored::Done)
        );
        assert_eq!(
            store.put(&name, b"other", &options, Condition::Absent),
            Ok(Stored::Taken)
        );
        let whole = store.get(&name, None, 100).unwrap().unwrap();
        assert_eq!(whole.bytes, b"0123456789");
        store.delete(&name).unwrap();
        assert_eq!(store.head(&name), Ok(None));
    });
}
