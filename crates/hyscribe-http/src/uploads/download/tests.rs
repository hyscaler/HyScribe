// SPDX-License-Identifier: AGPL-3.0-or-later

#[cfg(unix)]
use std::os::unix::fs::symlink;

use hyscribe_config::ImageLimits;

use super::*;
use crate::Uploads;

/// The fixture's site with the uploads in `dir`.
async fn serving(dir: &std::path::Path) -> Site {
    let site = Arc::into_inner(crate::tests::oracle_site().await).unwrap();
    site.with_uploads(Uploads::new(dir.into(), 1 << 20, ImageLimits::default()))
}

fn served<'a>(path: &'a str, filename: &'a str) -> Served<'a> {
    Served {
        path,
        filename,
        kind: None,
        inline: false,
    }
}

async fn body(response: Response) -> Vec<u8> {
    let body = axum::body::to_bytes(response.into_body(), usize::MAX);
    body.await.unwrap().to_vec()
}

fn header<'a>(response: &'a Response, name: &str) -> Option<&'a str> {
    response.headers().get(name).map(|v| v.to_str().unwrap())
}

/// `get_download_range()` over a file of 1000 bytes.
#[test]
fn a_range_is_read_as_the_download_handler_reads_it() {
    for (range, asked) in [
        (None, Asked::Whole),
        (Some("bytes=0-99"), Asked::Part(0, 100)),
        (Some("bytes=10-"), Asked::Part(10, 990)),
        (Some("bytes=999-"), Asked::Part(999, 1)),
        (Some("bytes=990-5000"), Asked::Part(990, 10)),
        (Some("bytes=0-0"), Asked::Part(0, 1)),
        (Some("bytes=-100"), Asked::Part(900, 100)),
        (Some("bytes=-1"), Asked::Part(999, 1)),
        (Some("bytes=-5000"), Asked::Part(0, 1000)),
        (Some("bytes=-99999999999999999999"), Asked::Part(0, 1000)),
        (Some("items=5-6"), Asked::Part(5, 2)),
        (Some(" bytes= 5 - 6 "), Asked::Part(5, 2)),
        (Some("bytes=5-10-20"), Asked::Part(5, 6)),
        (Some("bytes=x-y"), Asked::Part(0, 1000)),
        (Some("bytes=+5-+6"), Asked::Part(0, 1000)),
        (Some("bytes=-y-"), Asked::Invalid),
        (Some("bytes=5-y"), Asked::Part(5, 995)),
        (Some("bytes="), Asked::Part(0, 1000)),
        (Some("bytes"), Asked::Part(0, 1000)),
        (Some(""), Asked::Part(0, 1000)),
        (Some("bytes=-"), Asked::Invalid),
        (Some("bytes=5-4"), Asked::Invalid),
        (Some("bytes=1000-"), Asked::Invalid),
        (Some("bytes=1000-2000"), Asked::Invalid),
        (Some("bytes=99999999999999999999-"), Asked::Invalid),
        (Some("bytes=-0"), Asked::Invalid),
        (Some("bytes=0-1,4-5"), Asked::Invalid),
        (Some("bytes=,"), Asked::Invalid),
    ] {
        assert_eq!(parse(range, 1000), asked, "{range:?}");
    }
    for range in [None, Some("bytes=0-"), Some("bytes=5-9"), Some("x,y")] {
        assert_eq!(parse(range, 0), Asked::Whole, "{range:?}");
    }
    assert_eq!(parse(Some("bytes=0-"), 1), Asked::Part(0, 1));
}

/// The fuzz entry reads a size and a header and holds what it gives to the file.
#[test]
fn the_fuzz_entry_reads_a_size_and_a_header() {
    fuzz(b"");
    fuzz(b"\x00\x00\x00\x00\x00\x00\x03\xe8bytes=0-99");
    fuzz(b"\x00\x00\x00\x00\x00\x00\x03\xe8\xff\xfe");
    fuzz(b"\xff\xff\xff\xff\xff\xff\xff\xffbytes=-5");
}

/// A download's headers as `download_headers()` sends them, and the part of
/// the file asked for.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_is_sent_as_the_download_handler_sends_it() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("dl")).unwrap();
    std::fs::write(dir.path().join("dl/a.pdf"), b"0123456789abcdefghij").unwrap();
    std::fs::write(dir.path().join("dl/a.unknown"), b"x").unwrap();
    std::fs::write(dir.path().join("dl/empty.txt"), b"").unwrap();
    let site = serving(dir.path()).await;
    let pdf = served("dl/a.pdf", "a.pdf");
    let whole = download(&site, &pdf, None);
    assert_eq!(whole.status(), StatusCode::OK);
    let disposition = "attachment; filename=\"a.pdf\";";
    for (name, value) in [
        ("x-robots-tag", "noindex, nofollow"),
        ("content-description", "File Transfer"),
        ("content-transfer-encoding", "binary"),
        ("content-type", "application/pdf"),
        ("content-disposition", disposition),
        ("content-length", "20"),
        ("expires", "Wed, 11 Jan 1984 05:00:00 GMT"),
        (
            "cache-control",
            "no-cache, must-revalidate, max-age=0, no-store, private",
        ),
    ] {
        assert_eq!(header(&whole, name), Some(value), "{name}");
    }
    for absent in ["accept-ranges", "content-range", "last-modified", "etag"] {
        assert_eq!(header(&whole, absent), None, "{absent}");
    }
    assert_eq!(body(whole).await, b"0123456789abcdefghij");
    for (range, first, last, bytes) in [
        ("bytes=5-9", 5, 9, &b"56789"[..]),
        ("bytes=-5", 15, 19, b"fghij"),
        ("bytes=18-", 18, 19, b"ij"),
        ("bytes=0-1000", 0, 19, b"0123456789abcdefghij"),
    ] {
        let part = download(&site, &pdf, Some(range));
        assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT, "{range}");
        assert_eq!(header(&part, "accept-ranges"), Some("0-20"), "{range}");
        let at = format!("bytes {first}-{last}/20");
        assert_eq!(header(&part, "content-range"), Some(at.as_str()));
        let length = bytes.len().to_string();
        assert_eq!(header(&part, "content-length"), Some(length.as_str()));
        assert_eq!(header(&part, "content-type"), Some("application/pdf"));
        assert_eq!(body(part).await, bytes, "{range}");
    }
    for range in [
        "bytes=20-",
        "bytes=9-5",
        "bytes=-0",
        "bytes=0-1,4-5",
        "bytes=-",
    ] {
        let refused = download(&site, &pdf, Some(range));
        assert_eq!(
            refused.status(),
            StatusCode::RANGE_NOT_SATISFIABLE,
            "{range}"
        );
        assert_eq!(header(&refused, "content-range"), Some("bytes 0-19/20"));
        assert_eq!(header(&refused, "content-length"), Some("0"));
        assert_eq!(header(&refused, "accept-ranges"), None);
        assert_eq!(header(&refused, "content-disposition"), Some(disposition));
        assert!(body(refused).await.is_empty(), "{range}");
    }
    let empty = download(
        &site,
        &served("dl/empty.txt", "empty.txt"),
        Some("bytes=0-"),
    );
    assert_eq!(empty.status(), StatusCode::OK);
    assert_eq!(header(&empty, "content-length"), Some("0"));
    let plain = Some("text/plain;charset=UTF-8");
    assert_eq!(header(&empty, "content-type"), plain);
    assert!(body(empty).await.is_empty());
    let unknown = download(&site, &served("dl/a.unknown", "a.unknown"), None);
    let forced = header(&unknown, "content-type");
    assert_eq!(forced, Some("application/force-download"));
}

/// The disposition and the type follow the extension's request, except that
/// what a browser shows as a page is only ever downloaded, and a quote or a
/// backslash in a name cannot end it early.
#[tokio::test(flavor = "multi_thread")]
async fn the_disposition_and_the_type_follow_the_request() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("dl")).unwrap();
    std::fs::write(dir.path().join("dl/a.pdf"), b"%PDF").unwrap();
    let site = serving(dir.path()).await;
    let ask = |kind, inline, name| {
        let served = Served {
            kind,
            inline,
            ..served("dl/a.pdf", name)
        };
        download(&site, &served, None)
    };
    let shown = |response: &Response| header(response, "content-disposition").map(str::to_owned);
    let inline = ask(None, true, "a.pdf");
    assert_eq!(shown(&inline).unwrap(), "inline; filename=\"a.pdf\";");
    let typed = ask(Some("application/x-ext"), false, "a.pdf");
    assert_eq!(header(&typed, "content-type"), Some("application/x-ext"));
    assert_eq!(shown(&typed).unwrap(), "attachment; filename=\"a.pdf\";");
    for page in [
        "text/html",
        "TEXT/HTML; charset=utf-8",
        "application/xhtml+xml",
        "image/svg+xml",
        "text/xml",
        "application/xml",
    ] {
        let forced = ask(Some(page), true, "a.pdf");
        assert_eq!(
            shown(&forced).unwrap(),
            "attachment; filename=\"a.pdf\";",
            "{page}"
        );
        let shown = if page.contains("charset") || !page.starts_with("text/") {
            page.to_string()
        } else {
            format!("{page};charset=UTF-8")
        };
        assert_eq!(header(&forced, "content-type"), Some(shown.as_str()));
    }
    for kept in ["text/plain", "image/png", "application/x-html"] {
        let response = ask(Some(kept), true, "a.pdf");
        assert_eq!(
            shown(&response).unwrap(),
            "inline; filename=\"a.pdf\";",
            "{kept}"
        );
    }
    let named = ask(None, false, "a\"b\\c d.pdf");
    assert_eq!(
        shown(&named).unwrap(),
        "attachment; filename=\"a_b_c d.pdf\";"
    );
    let utf8 = ask(None, false, "caf\u{e9}.pdf");
    let value = utf8.headers()["content-disposition"].as_bytes();
    assert_eq!(value, "attachment; filename=\"caf\u{e9}.pdf\";".as_bytes());
}

/// A file that is not a plain one in the uploads folder is not found, the
/// way `download_error()` ends a download, and nothing outside is read.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_is_not_there_is_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("dl/sub")).unwrap();
    std::fs::create_dir_all(dir.path().join("wp-personal-data-exports")).unwrap();
    std::fs::write(dir.path().join("wp-personal-data-exports/a.pdf"), b"mine").unwrap();
    std::fs::write(outside.path().join("secret.txt"), b"secret").unwrap();
    symlink(
        outside.path().join("secret.txt"),
        dir.path().join("dl/link.txt"),
    )
    .unwrap();
    symlink(outside.path(), dir.path().join("dl/out")).unwrap();
    let site = serving(dir.path()).await;
    for path in [
        "dl/gone.pdf",
        "dl/sub",
        "dl/link.txt",
        "dl/out/secret.txt",
        "dl/../dl/sub",
        "dl/.hidden",
        "wp-personal-data-exports/a.pdf",
        "",
    ] {
        let response = download(&site, &served(path, "a.pdf"), None);
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
        let kind = header(&response, "content-type");
        assert_eq!(kind, Some("text/html; charset=UTF-8"), "{path}");
        let page = String::from_utf8(body(response).await).unwrap();
        assert!(page.contains("File not found"), "{path}");
        assert!(!page.contains("secret") && !page.contains("mine"), "{path}");
    }
    let bare = Arc::into_inner(crate::tests::oracle_site().await).unwrap();
    let response = download(&bare, &served("dl/a.pdf", "a.pdf"), None);
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

/// Uploads kept in a bucket are never sent this way, the files extensions
/// keep on this machine are.
#[tokio::test(flavor = "multi_thread")]
async fn a_bucket_sends_nothing() {
    let values: std::collections::HashMap<String, String> = [
        ("STORAGE", "s3"),
        ("STORAGE_BUCKET", "test-bucket"),
        ("STORAGE_REGION", "us-east-1"),
        ("STORAGE_ACCESS_KEY_ID", "id"),
        ("STORAGE_SECRET_ACCESS_KEY", "secret"),
        ("STORAGE_PREFIX", "site/uploads"),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_string(), value.to_string()))
    .collect();
    let hyscribe_config::storage::Storage::S3(config) =
        hyscribe_config::storage::storage(&values).unwrap()
    else {
        unreachable!()
    };
    let site = Arc::into_inner(crate::tests::oracle_site().await).unwrap();
    let store = Arc::new(hyscribe_storage::memory::Memory::new());
    let objects = store as Arc<dyn hyscribe_storage::Objects>;
    let uploads = Uploads::bucket(objects.clone(), &config, 1 << 20, ImageLimits::default());
    let site = site.with_uploads(uploads);
    let response = download(&site, &served("dl/a.pdf", "a.pdf"), None);
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    // With the folder the exports are kept in, an extension's own files lie
    // there, and are sent from it, never the exports.
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("dl")).unwrap();
    std::fs::create_dir_all(dir.path().join("wp-personal-data-exports")).unwrap();
    std::fs::write(dir.path().join("dl/a.pdf"), b"kept").unwrap();
    std::fs::write(dir.path().join("wp-personal-data-exports/a.pdf"), b"mine").unwrap();
    let uploads = Uploads::bucket(objects, &config, 1 << 20, ImageLimits::default());
    let site = Arc::into_inner(crate::tests::oracle_site().await).unwrap();
    let site = site.with_uploads(uploads.with_exports_in(dir.path().to_path_buf()));
    let response = download(&site, &served("dl/a.pdf", "a.pdf"), None);
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body(response).await, b"kept");
    let private = download(
        &site,
        &served("wp-personal-data-exports/a.pdf", "a.pdf"),
        None,
    );
    assert_eq!(private.status(), StatusCode::NOT_FOUND);
}

/// A file of more than the 8 MiB an answer's body takes is streamed in
/// chunks, and a range over a chunk's end is the file's own bytes.
#[tokio::test(flavor = "multi_thread")]
async fn a_large_file_is_streamed_whole_and_in_parts() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("dl")).unwrap();
    let size = (9usize << 20) + 17;
    let bytes: Vec<u8> = (0..size).map(|n| (n * 31 % 251) as u8).collect();
    std::fs::write(dir.path().join("dl/big.bin"), &bytes).unwrap();
    let site = serving(dir.path()).await;
    let big = served("dl/big.bin", "big.bin");
    let whole = download(&site, &big, None);
    let forced = header(&whole, "content-type");
    assert_eq!(forced, Some("application/force-download"));
    assert_eq!(
        header(&whole, "content-length"),
        Some(size.to_string().as_str())
    );
    assert!(body(whole).await == bytes);
    let edge = (4usize << 20) - 5;
    let range = format!("bytes={edge}-{}", edge + 9);
    let part = download(&site, &big, Some(&range));
    assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(body(part).await, bytes[edge..edge + 10]);
    let last = download(&site, &big, Some("bytes=-3"));
    assert_eq!(body(last).await, bytes[size - 3..]);
    let all = download(&site, &big, Some("bytes=0-"));
    assert_eq!(all.status(), StatusCode::PARTIAL_CONTENT);
    let at = format!("bytes 0-{}/{size}", size - 1);
    assert_eq!(header(&all, "content-range"), Some(at.as_str()));
    assert!(body(all).await == bytes);
}
