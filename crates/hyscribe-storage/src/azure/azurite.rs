// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Azure client against Azurite, the emulator `reference/default-install/db.sh up`
//! starts with `HYSCRIBE_MINIO=on`: it verifies every Shared Key signature,
//! so these tests need no Azure account. They skip without it.

use std::sync::atomic::{AtomicU32, Ordering};

use super::*;
use crate::Prefix;
use crate::minio::{AZURE_ACCOUNT, container, with_azurite};

fn key(relative: &str) -> Key {
    Key::new(&Prefix::new("uploads").unwrap(), relative).unwrap()
}

/// A new container, named for this test run.
fn fresh() -> Azure {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let name = format!(
        "hs-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    container(&name)
}

#[test]
fn blobs_round_trip_through_a_real_store() {
    with_azurite(|| {
        let store = fresh();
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
fn a_big_blob_an_empty_one_and_a_listing_by_prefix() {
    with_azurite(|| {
        let store = fresh();
        let options = PutOptions::default();
        let big: Vec<u8> = (0..(8 << 20)).map(|n| (n % 251) as u8).collect();
        store
            .put(&key("big.bin"), &big, &options, Condition::Replace)
            .unwrap();
        let back = store.get(&key("big.bin"), None, 9 << 20).unwrap().unwrap();
        assert!(back.bytes == big);
        store
            .put(&key("empty"), b"", &options, Condition::Replace)
            .unwrap();
        assert_eq!(store.head(&key("empty")).unwrap().unwrap().size, 0);
        for n in 0..12 {
            let name = format!("2026/12/n{n:02}.txt");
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
        assert_eq!(december.len(), 12);
        assert!(december.iter().all(|entry| entry.size == 1));
        let all = store.list("uploads/", 5000).unwrap();
        assert_eq!(all.len(), 16);
        assert!(
            all.iter()
                .any(|entry| entry.key == "uploads/2026/12 sp/é.txt")
        );
        assert_eq!(store.list("uploads/", 5), Err(Error::TooMany));
        assert_eq!(
            store.list("uploads/nothing/", 10),
            Ok(Vec::<xml::Entry>::new())
        );
    });
}

#[test]
fn a_wrong_key_or_a_missing_container_is_refused_by_name() {
    with_azurite(|| {
        let store = fresh();
        let wrong = Auth::Key {
            account: AZURE_ACCOUNT.into(),
            key: Secret::new(base64(b"not the account key")),
        };
        let other = Azure {
            auth: wrong,
            ..container(&store.container)
        };
        assert_eq!(
            other.head(&key("a.jpg")),
            Err(Error::Status(403, "AuthorizationFailure".into()))
        );
        let nowhere = Azure {
            container: "hs-test-never-made".into(),
            ..container("hs-test-x")
        };
        assert_eq!(
            nowhere.get(&key("a.jpg"), None, 10),
            Err(Error::Status(404, "ContainerNotFound".into()))
        );
        assert_eq!(
            store.create_container(),
            Err(Error::Status(409, "ContainerAlreadyExists".into()))
        );
    });
}
