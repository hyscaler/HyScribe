// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::Prefix;

fn key(relative: &str) -> Key {
    Key::new(&Prefix::new("uploads").unwrap(), relative).unwrap()
}

#[test]
fn objects_are_put_read_listed_and_deleted() {
    let store = Memory::new();
    let options = PutOptions {
        content_type: "text/plain".into(),
        ..PutOptions::default()
    };
    let put =
        |name: &str, bytes: &[u8], condition| store.put(&key(name), bytes, &options, condition);
    assert_eq!(
        put("a.txt", b"0123456789", Condition::Absent),
        Ok(Stored::Done)
    );
    assert_eq!(put("a.txt", b"other", Condition::Absent), Ok(Stored::Taken));
    assert_eq!(put("b/c.txt", b"xyz", Condition::Replace), Ok(Stored::Done));
    assert_eq!(
        put("a.txt", b"0123456789", Condition::Replace),
        Ok(Stored::Done)
    );
    assert_eq!(store.objects()["uploads/a.txt"].options, options);

    let whole = store.get(&key("a.txt"), None, 100).unwrap().unwrap();
    assert_eq!((whole.bytes.len(), whole.meta.size), (10, 10));
    let part = store
        .get(&key("a.txt"), Some((2, 4)), 100)
        .unwrap()
        .unwrap();
    assert_eq!((part.bytes.as_slice(), part.meta.size), (&b"234"[..], 10));
    let tail = store
        .get(&key("a.txt"), Some((8, 99)), 100)
        .unwrap()
        .unwrap();
    assert_eq!(tail.bytes, b"89");
    let past = store
        .get(&key("a.txt"), Some((20, 30)), 100)
        .unwrap()
        .unwrap();
    assert!(past.bytes.is_empty());
    assert_eq!(
        store.get(&key("a.txt"), None, 5),
        Err(Error::Transport(crate::http::Error::TooLarge))
    );
    assert_eq!(store.get(&key("none"), None, 5), Ok(None));
    assert_eq!(store.head(&key("a.txt")).unwrap().unwrap().size, 10);
    assert_eq!(store.head(&key("none")), Ok(None));

    let listed = store.list("uploads/", 10).unwrap();
    let keys: Vec<&str> = listed.iter().map(|entry| entry.key.as_str()).collect();
    assert_eq!(keys, ["uploads/a.txt", "uploads/b/c.txt"]);
    assert_eq!(store.list("uploads/b/", 10).unwrap().len(), 1);
    assert_eq!(store.list("uploads/", 1), Err(Error::TooMany));
    assert_eq!(store.list("other/", 1), Ok(vec![]));

    store.delete(&key("a.txt")).unwrap();
    store.delete(&key("a.txt")).unwrap();
    assert_eq!(store.head(&key("a.txt")), Ok(None));
    store.insert("uploads/d.txt", b"d");
    assert!(store.objects().contains_key("uploads/d.txt"));
}

#[test]
fn a_call_can_be_made_to_fail_and_is_recorded() {
    let store = Memory::new();
    store.fail_when(|call, key| call == Call::Put && key.ends_with("bad.jpg"));
    let options = PutOptions::default();
    let put = |name: &str| store.put(&key(name), b"x", &options, Condition::Absent);
    assert_eq!(put("ok.jpg"), Ok(Stored::Done));
    assert_eq!(
        put("bad.jpg"),
        Err(Error::Transport(crate::http::Error::Timeout))
    );
    assert!(!store.objects().contains_key("uploads/bad.jpg"));
    store.recover();
    assert_eq!(put("bad.jpg"), Ok(Stored::Done));
    assert_eq!(
        store.calls(),
        [
            (Call::Put, "uploads/ok.jpg".to_string()),
            (Call::Put, "uploads/bad.jpg".to_string()),
            (Call::Put, "uploads/bad.jpg".to_string()),
        ]
    );
}

/// Poisons `lock` by panicking in a thread that holds it.
fn poison<T: Send>(lock: &std::sync::Mutex<T>) {
    std::thread::scope(|scope| {
        let _ = scope
            .spawn(|| {
                let _held = lock.lock();
                std::panic::resume_unwind(Box::new("poisoned"));
            })
            .join();
    });
}

#[test]
fn a_store_whose_locks_broke_fails_every_call_and_reads_as_empty() {
    let store = Memory::new();
    store.insert("a/b", b"x");
    poison(&store.objects);
    poison(&store.calls);
    poison(&store.fault);
    let k = key("b");
    let put = PutOptions::default();
    assert!(matches!(
        store.put(&k, b"x", &put, Condition::Replace),
        Err(Error::Malformed)
    ));
    assert!(matches!(store.get(&k, None, 10), Err(Error::Malformed)));
    assert!(matches!(store.head(&k), Err(Error::Malformed)));
    assert!(matches!(store.list("a", 10), Err(Error::Malformed)));
    assert!(matches!(store.delete(&k), Err(Error::Malformed)));
    store.insert("c", b"y");
    store.fail_when(|_, _| true);
    store.recover();
    assert!(store.objects().is_empty());
    assert!(store.calls().is_empty());
}

#[test]
fn what_fits_the_limits_exactly_is_read() {
    let store = Memory::new();
    let options = PutOptions::default();
    store
        .put(&key("a.txt"), b"0123456789", &options, Condition::Absent)
        .unwrap();
    store
        .put(&key("b.txt"), b"x", &options, Condition::Absent)
        .unwrap();
    assert!(store.get(&key("a.txt"), None, 10).unwrap().is_some());
    assert_eq!(store.list("uploads/", 2).unwrap().len(), 2);
}

#[test]
fn a_poisoned_fault_lock_is_left_alone() {
    let store = Memory::new();
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _held = store.fault.lock().unwrap();
        panic!("poison the lock");
    }));
    store.fail_when(|_, _| true);
    store.recover();
}
