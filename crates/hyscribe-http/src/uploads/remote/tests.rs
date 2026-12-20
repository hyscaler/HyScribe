// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_storage::memory::{Call, Memory};

use super::*;

fn remote(store: &Arc<Memory>, public: Option<&str>) -> Remote {
    let put = (
        "public, max-age=31536000, immutable".to_string(),
        Some("public-read".to_string()),
    );
    let named = ("bucket", Prefix::new("site/uploads").unwrap());
    Remote::new(
        Arc::clone(store) as Arc<dyn Objects>,
        named,
        put,
        public.map(String::from),
    )
}

fn held(store: &Memory) -> Vec<String> {
    store.objects().keys().cloned().collect()
}

#[test]
fn names_are_the_files_directly_in_a_folder() {
    let store = Arc::new(Memory::new());
    for key in [
        "site/uploads/2026/12/a.jpg",
        "site/uploads/2026/12/a-150x150.jpg",
        "site/uploads/2026/12/deeper/b.jpg",
        "site/uploads/2026/11/c.jpg",
        "site/uploads/top.txt",
        "site/other/2026/12/d.jpg",
    ] {
        store.insert(key, b"x");
    }
    let uploads = remote(&store, None);
    assert_eq!(
        uploads.names("/2026/12"),
        Ok(vec!["a-150x150.jpg".to_string(), "a.jpg".to_string()])
    );
    assert_eq!(uploads.names("2026/11"), Ok(vec!["c.jpg".to_string()]));
    assert_eq!(uploads.names(""), Ok(vec!["top.txt".to_string()]));
    assert_eq!(uploads.names("/../x"), Err(Fault::Folder));
    store.fail_when(|call, _| call == Call::List);
    assert_eq!(uploads.names("/2026/12"), Err(Fault::File));
}

#[test]
fn a_file_is_put_with_its_type_cache_control_and_acl() {
    let store = Arc::new(Memory::new());
    let uploads = remote(&store, None);
    assert_eq!(uploads.put("/2026/12", "photo.jpg", b"JPEG", false), Ok(()));
    assert_eq!(uploads.put("", "doc.pdf", b"%PDF", false), Ok(()));
    assert_eq!(
        uploads.put("/2026/12", "blob.unknownext", b"?", false),
        Ok(())
    );
    assert_eq!(
        held(&store),
        [
            "site/uploads/2026/12/blob.unknownext",
            "site/uploads/2026/12/photo.jpg",
            "site/uploads/doc.pdf",
        ]
    );
    let objects = store.objects();
    let photo = &objects["site/uploads/2026/12/photo.jpg"];
    assert_eq!(photo.bytes, b"JPEG");
    assert_eq!(photo.options.content_type, "image/jpeg");
    assert_eq!(
        photo.options.cache_control.as_deref(),
        Some("public, max-age=31536000, immutable")
    );
    assert_eq!(photo.options.acl.as_deref(), Some("public-read"));
    assert_eq!(
        objects["site/uploads/2026/12/blob.unknownext"]
            .options
            .content_type,
        "application/octet-stream"
    );
}

#[test]
fn a_name_taken_is_not_overwritten_unless_asked() {
    let store = Arc::new(Memory::new());
    let uploads = remote(&store, None);
    assert_eq!(uploads.put("/2026/12", "a.jpg", b"one", false), Ok(()));
    assert_eq!(
        uploads.put("/2026/12", "a.jpg", b"two", false),
        Err(Fault::Taken)
    );
    assert_eq!(store.objects()["site/uploads/2026/12/a.jpg"].bytes, b"one");
    assert_eq!(uploads.put("/2026/12", "a.jpg", b"two", true), Ok(()));
    assert_eq!(store.objects()["site/uploads/2026/12/a.jpg"].bytes, b"two");
}

#[test]
fn nothing_is_put_under_a_name_that_is_not_one() {
    let store = Arc::new(Memory::new());
    let uploads = remote(&store, None);
    assert_eq!(
        uploads.put("/2026/../x", "a.jpg", b"x", false),
        Err(Fault::Folder)
    );
    for name in ["", ".hidden.jpg", "a/b.jpg", "a\\b.jpg", "..", "a\0b.jpg"] {
        assert_eq!(
            uploads.put("/2026/12", name, b"x", false),
            Err(Fault::File),
            "{name:?}"
        );
    }
    store.fail_when(|call, _| call == Call::Put);
    assert_eq!(
        uploads.put("/2026/12", "a.jpg", b"x", false),
        Err(Fault::File)
    );
    assert!(held(&store).is_empty());
}

#[test]
fn sizes_come_from_the_bucket() {
    let store = Arc::new(Memory::new());
    store.insert("site/uploads/2026/12/a.jpg", b"12345");
    let uploads = remote(&store, None);
    assert_eq!(uploads.size(b"2026/12/a.jpg"), Some(Some(5)));
    assert_eq!(uploads.size(b"2026/12/none.jpg"), Some(None));
    assert_eq!(uploads.size(b"../a.jpg"), None);
    assert_eq!(uploads.size(&[0xff, 0xfe]), None);
    store.fail_when(|call, _| call == Call::Head);
    assert_eq!(uploads.size(b"2026/12/a.jpg"), Some(None));
}

#[test]
fn deletes_stay_in_the_folder_of_the_file() {
    let store = Arc::new(Memory::new());
    for key in ["a.jpg", "a-150x150.jpg", "b.jpg", "../x"] {
        store.insert(&format!("site/uploads/2026/12/{key}"), b"x");
    }
    store.insert("site/uploads/2026/11/c.jpg", b"x");
    store.insert("site/uploads/top.jpg", b"x");
    let uploads = remote(&store, None);
    let pair = |file: &str, folder: &str| (file.as_bytes().to_vec(), folder.as_bytes().to_vec());
    uploads.delete(&[
        pair("2026/12/a.jpg", "2026/12"),
        pair("2026/12/a-150x150.jpg", "2026/12/"),
        // Outside its folder, the folder itself, a path that is not one, bytes that are not text.
        pair("2026/11/c.jpg", "2026/12"),
        pair("2026/12", "2026/12"),
        pair("2026/12/", "2026/12"),
        pair("2026/12/../top.jpg", "2026/12"),
        (vec![0xff], b"2026".to_vec()),
        (b"2026/12/b.jpg".to_vec(), vec![0xff]),
    ]);
    assert_eq!(
        held(&store),
        [
            "site/uploads/2026/11/c.jpg",
            "site/uploads/2026/12/../x",
            "site/uploads/2026/12/b.jpg",
            "site/uploads/top.jpg",
        ]
    );
    // A failed delete is logged and the rest go on.
    store.fail_when(|call, key| call == Call::Delete && key.ends_with("b.jpg"));
    uploads.delete(&[pair("2026/12/b.jpg", "2026/12")]);
    assert!(held(&store).contains(&"site/uploads/2026/12/b.jpg".to_string()));
}

#[test]
fn a_file_put_is_taken_back_by_name() {
    let store = Arc::new(Memory::new());
    store.insert("site/uploads/2026/12/a.jpg", b"x");
    let uploads = remote(&store, None);
    uploads.remove("2026/12/a.jpg");
    assert!(held(&store).is_empty());
    uploads.remove("../a.jpg");
    store.insert("site/uploads/2026/12/a.jpg", b"x");
    store.fail_when(|call, _| call == Call::Delete);
    uploads.remove("2026/12/a.jpg");
    assert_eq!(held(&store).len(), 1);
}

#[test]
fn the_head_of_a_file_is_read_with_a_range() {
    let store = Arc::new(Memory::new());
    store.insert("site/uploads/a.bin", b"0123456789");
    let uploads = remote(&store, None);
    assert_eq!(uploads.read("a.bin", 4), Some(b"0123".to_vec()));
    assert_eq!(uploads.read("a.bin", 100), Some(b"0123456789".to_vec()));
    assert_eq!(uploads.read("a.bin", 0), None);
    assert_eq!(uploads.read("none.bin", 4), None);
    assert_eq!(uploads.read("../a.bin", 4), None);
    store.fail_when(|call, _| call == Call::Get);
    assert_eq!(uploads.read("a.bin", 4), None);
}

#[test]
fn a_range_is_exact_or_nothing() {
    let store = Arc::new(Memory::new());
    store.insert("site/uploads/a.bin", b"0123456789");
    let uploads = remote(&store, None);
    assert_eq!(uploads.range("a.bin", (2, 5)), Some(b"2345".to_vec()));
    assert_eq!(uploads.range("a.bin", (9, 9)), Some(b"9".to_vec()));
    assert_eq!(uploads.range("a.bin", (8, 20)), None);
    assert_eq!(uploads.range("a.bin", (5, 2)), None);
    assert_eq!(uploads.range("none.bin", (0, 1)), None);
    assert_eq!(uploads.range("../a.bin", (0, 1)), None);
    store.fail_when(|call, _| call == Call::Get);
    assert_eq!(uploads.range("a.bin", (0, 1)), None);
}

#[test]
fn a_description_is_read_or_missing() {
    let store = Arc::new(Memory::new());
    store.insert("site/uploads/a.bin", b"0123456789");
    let uploads = remote(&store, None);
    let found = uploads.stat("a.bin").unwrap();
    assert_eq!(found.map(|meta| meta.size), Some(10));
    assert_eq!(uploads.stat("none.bin"), Ok(None));
    assert_eq!(uploads.stat("../a.bin"), Ok(None));
    store.fail_when(|call, _| call == Call::Head);
    assert!(uploads.stat("a.bin").is_err());
}

#[test]
fn a_refused_description_counts_as_missing() {
    let status = |status| Err(Error::Status(status, String::new()));
    assert_eq!(refused_is_missing(status(403)), Ok(None));
    assert_eq!(refused_is_missing(status(500)), status(500));
}

#[test]
fn the_public_address_sits_over_the_prefix() {
    let store = Arc::new(Memory::new());
    assert_eq!(remote(&store, None).public(), None);
    let uploads = remote(&store, Some("https://cdn.example.com/media"));
    assert_eq!(
        uploads.public().as_deref(),
        Some("https://cdn.example.com/media/site/uploads")
    );
    assert_eq!(uploads.basedir(), b"s3://bucket/site/uploads");
}

#[test]
fn only_what_is_below_the_folder_is_deleted() {
    let store = Arc::new(Memory::new());
    store.insert("site/uploads/2026/12x/a.jpg", b"x");
    store.insert("site/uploads/2026/12/a.jpg", b"x");
    let uploads = remote(&store, None);
    let pair = |file: &str, folder: &str| (file.as_bytes().to_vec(), folder.as_bytes().to_vec());
    uploads.delete(&[
        pair("2026/12x/a.jpg", "2026/12"),
        pair("2026/12/", "2026/12"),
    ]);
    assert!(store.calls().iter().all(|(call, _)| *call != Call::Delete));
    uploads.delete(&[pair("2026/12/a.jpg", "2026/12")]);
    assert_eq!(held(&store), ["site/uploads/2026/12x/a.jpg"]);
}

/// The original comes with the uploads folder itself as its folder, and so do
/// the sizes of a site without month folders, whose `dirname()` is `.`.
#[test]
fn files_of_the_uploads_folder_itself_are_deleted() {
    let store = Arc::new(Memory::new());
    for key in [
        "2026/12/a.jpg",
        "b.jpg",
        "b-150x150.jpg",
        "b-e1.jpg",
        "kept.jpg",
    ] {
        store.insert(&format!("site/uploads/{key}"), b"x");
    }
    let uploads = remote(&store, None);
    let pair = |file: &str, folder: &str| (file.as_bytes().to_vec(), folder.as_bytes().to_vec());
    uploads.delete(&[
        pair("", ""),
        pair(".", "."),
        pair("../kept.jpg", ""),
        pair("./../kept.jpg", "."),
        pair("kept.jpg", "/"),
    ]);
    assert!(store.calls().iter().all(|(call, _)| *call != Call::Delete));
    uploads.delete(&[
        pair("2026/12/a.jpg", ""),
        pair("b-150x150.jpg", "."),
        pair("./b-e1.jpg", "."),
        pair("b.jpg", ""),
    ]);
    assert_eq!(held(&store), ["site/uploads/kept.jpg"]);
}

#[test]
fn a_missing_name_is_remembered_within_its_bound_and_time() {
    let now = Instant::now();
    let mut misses = Misses::default();
    misses.add("a.jpg", now, 0);
    assert!(misses.has("a.jpg", now));
    assert!(!misses.has("b.jpg", now));
    assert!(!misses.has("a.jpg", now + MISS_TTL));
    // A miss read before an upload is not kept after it.
    misses.put("c.jpg");
    misses.add("c.jpg", now, 0);
    assert!(!misses.has("c.jpg", now));
    // The map stays at its bound: stale names go first, then new names are not kept.
    // Stale names are dropped only when the map is full.
    let mut few = Misses::default();
    few.add("old.jpg", now, 0);
    few.add("new.jpg", now + MISS_TTL, 0);
    assert_eq!(few.names.len(), 2);
    let mut full = Misses::default();
    for n in 0..MISSES + 100 {
        full.add(&format!("{n}.jpg"), now, 0);
    }
    assert_eq!(full.names.len(), MISSES);
    full.add("0.jpg", now, 0);
    assert_eq!(full.names.len(), MISSES);
    full.add("late.jpg", now + MISS_TTL, 0);
    assert_eq!(full.names.len(), 1);
}

#[test]
fn the_second_stat_of_a_missing_name_is_not_sent_and_an_upload_clears_it() {
    let store = Arc::new(Memory::new());
    let uploads = remote(&store, None);
    let heads = || {
        store
            .calls()
            .iter()
            .filter(|(call, _)| *call == Call::Head)
            .count()
    };
    assert!(matches!(uploads.stat("x.jpg"), Ok(None)));
    assert!(uploads.known_missing("x.jpg"));
    assert_eq!(heads(), 1);
    // A failed description is not a miss.
    store.fail_when(|call, _| call == Call::Head);
    assert!(uploads.stat("y.jpg").is_err());
    assert!(!uploads.known_missing("y.jpg"));
    store.recover();
    assert_eq!(uploads.put("", "x.jpg", b"JPEG", false), Ok(()));
    assert!(!uploads.known_missing("x.jpg"));
    assert!(matches!(uploads.stat("x.jpg"), Ok(Some(_))));
}
