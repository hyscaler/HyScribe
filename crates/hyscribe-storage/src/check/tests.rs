// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::memory::{Call, Memory};

fn prefix() -> Prefix {
    Prefix::new("uploads").unwrap()
}

#[test]
fn a_working_store_passes_every_step() {
    let store = Memory::new();
    let report = run(&store, &prefix(), 7, true, None);
    assert!(report.passed());
    assert_eq!(
        report.text(),
        "write: ok (23 bytes)\nconditional write: ok (an existing object is not overwritten)\nhead: ok (size matches)\nread: ok (a range of the object)\n\
         list: ok (the probe is listed)\ndelete: ok (removed)\ndeleted: ok (the probe is gone)\n"
    );
    assert!(store.objects().is_empty());
}

#[test]
fn the_public_url_is_asked_for_the_probe() {
    let store = Memory::new();
    let served = |path: &str| {
        assert_eq!(path, "uploads/hyscribe-storage-check-7.txt");
        Ok(PROBE.to_vec())
    };
    let report = run(&store, &prefix(), 7, true, Some(&served));
    assert!(report.passed());
    assert!(report.text().contains("public URL: ok (serves the probe)"));
    let wrong = |_: &str| Ok(b"<html>".to_vec());
    let report = run(&store, &prefix(), 7, true, Some(&wrong));
    assert!(
        report
            .text()
            .contains("public URL: failed (does not serve the probe)")
    );
    let down = |_: &str| Err(Error::Transport(crate::http::Error::Connect));
    assert!(
        run(&store, &prefix(), 7, true, Some(&down))
            .text()
            .contains("public URL: failed (could not connect)")
    );
    assert!(store.objects().is_empty());
}

#[test]
fn a_failed_write_stops_the_check() {
    let store = Memory::new();
    store.fail_when(|call, _| call == Call::Put);
    let report = run(&store, &prefix(), 7, true, None);
    assert!(!report.passed());
    assert_eq!(report.text(), "write: failed (timed out)\n");
    store.recover();
    store.insert("uploads/hyscribe-storage-check-7.txt", b"x");
    let taken = run(&store, &prefix(), 7, true, None);
    assert_eq!(taken.text(), "write: failed (the probe's name was taken)\n");
}

#[test]
fn each_later_step_names_its_failure() {
    for (failing, step) in [
        (Call::Head, "head: failed"),
        (Call::Get, "read: failed"),
        (Call::List, "list: failed"),
        (Call::Delete, "delete: failed"),
    ] {
        let store = Memory::new();
        store.fail_when(move |call, _| call == failing);
        let report = run(&store, &prefix(), 7, true, None);
        assert!(!report.passed());
        assert!(report.text().contains(step), "{}", report.text());
    }
}

#[test]
fn a_store_that_loses_or_changes_the_probe_is_caught() {
    // A put that stores nothing: the head finds no object.
    struct Forgetful(Memory, u8);
    impl Objects for Forgetful {
        fn put(
            &self,
            key: &Key,
            bytes: &[u8],
            options: &PutOptions,
            condition: Condition,
        ) -> Result<Stored, Error> {
            match self.1 {
                0 => Ok(Stored::Done),
                1 => self.0.put(key, b"short", options, condition),
                _ => self.0.put(key, bytes, options, condition),
            }
        }

        fn get(
            &self,
            key: &Key,
            range: Option<(u64, u64)>,
            max: usize,
        ) -> Result<Option<crate::Object>, Error> {
            match self.1 {
                1 => self.0.get(key, range, max).map(|found| {
                    found.map(|mut object| {
                        object.bytes = b"other".to_vec();
                        object
                    })
                }),
                _ => self.0.get(key, range, max),
            }
        }

        fn head(&self, key: &Key) -> Result<Option<crate::Meta>, Error> {
            self.0.head(key)
        }

        fn list(&self, prefix: &str, max: usize) -> Result<Vec<crate::xml::Entry>, Error> {
            match self.1 {
                3 => Ok(vec![]),
                _ => self.0.list(prefix, max),
            }
        }

        fn delete(&self, key: &Key) -> Result<(), Error> {
            match self.1 {
                4 => Ok(()),
                _ => self.0.delete(key),
            }
        }
    }
    let text = |mode| {
        let store = Forgetful(Memory::new(), mode);
        run(&store, &prefix(), 7, true, None).text()
    };
    assert!(text(0).contains("head: failed (the object is not there)"));
    assert!(text(0).contains("read: failed (the object is not there)"));
    assert!(text(1).contains("head: failed (the size differs)"));
    assert!(text(1).contains("read: failed (the bytes differ)"));
    assert!(text(3).contains("list: failed (the probe is not listed)"));
    assert!(text(4).contains("deleted: failed (the probe is still there)"));
}

#[test]
fn failures_are_told_without_secrets() {
    assert_eq!(
        why(&Error::Status(403, "AccessDenied".into())),
        "status 403, AccessDenied"
    );
    assert_eq!(why(&Error::Status(500, String::new())), "status 500");
    assert_eq!(
        why(&Error::Malformed),
        "the answer was not what the API gives"
    );
    assert_eq!(why(&Error::Credentials), "no credentials");
    assert_eq!(why(&Error::TooMany), "too many objects");
    use crate::http::Error as Http;
    for (error, said) in [
        (Http::Connect, "could not connect"),
        (Http::Tls, "the TLS handshake failed"),
        (Http::Timeout, "timed out"),
        (Http::Protocol, "the connection broke"),
        (Http::TooLarge, "the answer was too large"),
        (Http::Closed, "the client is closed"),
    ] {
        assert_eq!(why(&Error::Transport(error)), said);
    }
}

/// A store that takes `If-None-Match` as no condition at all.
struct Careless(Memory);

impl Objects for Careless {
    fn put(
        &self,
        key: &Key,
        bytes: &[u8],
        options: &PutOptions,
        _: Condition,
    ) -> Result<Stored, Error> {
        self.0.put(key, bytes, options, Condition::Replace)
    }

    fn get(
        &self,
        key: &Key,
        range: Option<(u64, u64)>,
        max: usize,
    ) -> Result<Option<crate::Object>, Error> {
        self.0.get(key, range, max)
    }

    fn head(&self, key: &Key) -> Result<Option<crate::Meta>, Error> {
        self.0.head(key)
    }

    fn list(&self, prefix: &str, max: usize) -> Result<Vec<crate::xml::Entry>, Error> {
        self.0.list(prefix, max)
    }

    fn delete(&self, key: &Key) -> Result<(), Error> {
        self.0.delete(key)
    }
}

#[test]
fn a_store_that_ignores_the_condition_fails_the_check() {
    let store = Careless(Memory::new());
    let report = run(&store, &prefix(), 7, true, None);
    assert!(!report.passed());
    assert!(
        report
            .text()
            .contains("conditional write: failed (the store overwrote")
    );
    assert!(report.text().contains("If-None-Match"));
    // The probe is still taken away.
    assert!(store.0.objects().is_empty());

    let plain = run(&store, &prefix(), 7, false, None);
    assert!(!plain.passed());
    assert!(
        plain
            .text()
            .contains("conditional write: failed (an existing object was overwritten)")
    );
    assert!(!plain.text().contains("If-None-Match"));
    assert!(store.0.objects().is_empty());
}

#[test]
fn what_a_store_supplies_is_written_out_before_it_is_printed() {
    assert_eq!(shown("plain"), "plain");
    assert_eq!(shown("a\u{1b}[31mb\nc"), "a\\u{1b}[31mb\\nc");
    assert_eq!(
        why(&Error::Status(403, "x\u{7}y".into())),
        "status 403, x\\u{7}y"
    );
}

/// A store that keeps the type each object was put with.
struct Typed(Memory, std::sync::Mutex<Vec<String>>);

impl Objects for Typed {
    fn put(
        &self,
        key: &Key,
        bytes: &[u8],
        options: &PutOptions,
        condition: Condition,
    ) -> Result<Stored, Error> {
        self.1.lock().unwrap().push(options.content_type.clone());
        self.0.put(key, bytes, options, condition)
    }

    fn get(
        &self,
        key: &Key,
        range: Option<(u64, u64)>,
        max: usize,
    ) -> Result<Option<crate::Object>, Error> {
        self.0.get(key, range, max)
    }

    fn head(&self, key: &Key) -> Result<Option<crate::Meta>, Error> {
        self.0.head(key)
    }

    fn list(&self, prefix: &str, max: usize) -> Result<Vec<crate::xml::Entry>, Error> {
        self.0.list(prefix, max)
    }

    fn delete(&self, key: &Key) -> Result<(), Error> {
        self.0.delete(key)
    }
}

#[test]
fn the_probe_is_put_as_plain_text() {
    let store = Typed(Memory::new(), std::sync::Mutex::new(Vec::new()));
    assert!(run(&store, &prefix(), 7, true, None).passed());
    let types = store.1.lock().unwrap();
    assert!(!types.is_empty() && types.iter().all(|kind| kind == "text/plain"));
}

/// A store whose first put always answers with a fixed status error.
struct FailingPut(u16, &'static str);

impl Objects for FailingPut {
    fn put(&self, _: &Key, _: &[u8], _: &PutOptions, _: Condition) -> Result<Stored, Error> {
        Err(Error::Status(self.0, self.1.into()))
    }

    fn get(
        &self,
        _: &Key,
        _: Option<(u64, u64)>,
        _: usize,
    ) -> Result<Option<crate::Object>, Error> {
        Ok(None)
    }

    fn head(&self, _: &Key) -> Result<Option<crate::Meta>, Error> {
        Ok(None)
    }

    fn list(&self, _: &str, _: usize) -> Result<Vec<crate::xml::Entry>, Error> {
        Ok(Vec::new())
    }

    fn delete(&self, _: &Key) -> Result<(), Error> {
        Ok(())
    }
}

#[test]
fn a_501_write_points_to_storage_conditional_put_and_no_states_the_limit() {
    let not_impl = FailingPut(501, "NotImplemented");
    let hinted = run(&not_impl, &prefix(), 7, true, None);
    assert!(!hinted.passed());
    let text = hinted.text();
    assert!(text.contains("status 501, NotImplemented; "), "{text}");
    assert!(text.contains("conditional writes"), "{text}");
    assert!(text.contains("STORAGE_CONDITIONAL_PUT=no"), "{text}");
    assert!(text.contains("docs/operators/storage.md"), "{text}");

    let unhinted = run(&not_impl, &prefix(), 7, false, None);
    assert!(!unhinted.passed());
    let text = unhinted.text();
    assert_eq!(text, "write: failed (status 501, NotImplemented)\n");

    let denied = FailingPut(403, "AccessDenied");
    let text = run(&denied, &prefix(), 7, true, None).text();
    assert_eq!(text, "write: failed (status 403, AccessDenied)\n");

    let store = Memory::new();
    let plain = run(&store, &prefix(), 7, false, None);
    assert!(plain.passed());
    let expected = "conditional write: ok (HyScribe itself looks whether the name is free; \
        only one instance, and no storage push beside it, may write to the bucket)\n";
    assert!(plain.text().contains(expected), "{}", plain.text());
    assert!(store.objects().is_empty());
}
