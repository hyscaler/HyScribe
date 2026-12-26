// SPDX-License-Identifier: AGPL-3.0-or-later

#[cfg(unix)]
use std::os::unix::fs::symlink;
#[cfg(windows)]
use std::os::windows::fs::symlink_dir as symlink;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use hyscribe_config::ImageLimits;
use tower::ServiceExt;

use super::*;
use crate::Uploads;

/// The fixture's site serving the uploads in `dir`.
async fn serving(dir: &std::path::Path) -> Arc<Site> {
    let site = Arc::into_inner(crate::tests::oracle_site().await).unwrap();
    let uploads = Uploads::new(dir.into(), 1 << 20, ImageLimits::default());
    Arc::new(site.with_uploads(uploads))
}

async fn get(site: &Arc<Site>, path: &str, etag: Option<&str>) -> axum::response::Response {
    let mut request = Request::builder().uri(path);
    if let Some(etag) = etag {
        request = request.header(header::IF_NONE_MATCH, etag);
    }
    let request = request.body(Body::empty()).unwrap();
    crate::router(Arc::clone(site))
        .oneshot(request)
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn uploads_are_served_never_run() {
    let _turn = TURNS.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("2026/11")).unwrap();
    for (name, bytes) in [
        ("2026/11/a b+c.jpg", &b"JPEG"[..]),
        ("2026/11/page.html", b"<script>x()</script>"),
        ("2026/11/old.htm", b"<script>x()</script>"),
        ("2026/11/app.js", b"x();"),
        ("2026/11/style.CSS", b"a{}"),
        ("2026/11/data.json", b"{}"),
        ("2026/11/app.js.map", b"{}"),
        ("2026/11/notes.txt", b"notes"),
        ("2026/11/doc.pdf", b"%PDF-"),
        ("2026/11/archive.zip", b"PK"),
        ("2026/11/song.mp3", b"ID3"),
        ("2026/11/clip.mp4", b"ftyp"),
        ("2026/11/sheet.csv", b"a,b"),
        ("2026/11/letter.docx", b"PK"),
        ("2026/11/captions.vtt", b"WEBVTT"),
        ("2026/11/run.php", b"<?php"),
        ("2026/11/image.svg", b"<svg/>"),
        ("2026/11/.hidden.jpg", b"secret"),
    ] {
        std::fs::write(dir.path().join(name), bytes).unwrap();
    }
    std::fs::write(outside.path().join("secret.jpg"), b"secret").unwrap();
    symlink(outside.path(), dir.path().join("out")).unwrap();
    let site = serving(dir.path()).await;
    let shown = get(&site, "/wp-content/uploads/2026/11/a%20b+c.jpg", None).await;
    assert_eq!(shown.status(), StatusCode::OK);
    let headers = shown.headers().clone();
    assert_eq!(headers[header::CONTENT_TYPE], "image/jpeg");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert!(!headers.contains_key(header::CONTENT_DISPOSITION));
    let bytes = axum::body::to_bytes(shown.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(&bytes[..], b"JPEG");
    let etag = headers[header::ETAG].to_str().unwrap();
    let again = get(&site, "/wp-content/uploads/2026/11/a%20b+c.jpg", Some(etag)).await;
    assert_eq!(again.status(), StatusCode::NOT_MODIFIED);
    assert!(!again.headers().contains_key(header::CONTENT_TYPE));
    let text = get(&site, "/wp-content/uploads/2026/11/notes.txt", None).await;
    assert_eq!(text.headers()[header::CONTENT_TYPE], "text/plain");
    let pdf = get(&site, "/wp-content/uploads/2026/11/doc.pdf", None).await;
    assert_eq!(pdf.headers()[header::CONTENT_TYPE], "application/pdf");
    assert!(!pdf.headers().contains_key(header::CONTENT_DISPOSITION));
    // Audio and video are shown with their type.
    for (shown, kind) in [("song.mp3", "audio/mpeg"), ("clip.mp4", "video/mp4")] {
        let path = format!("/wp-content/uploads/2026/11/{shown}");
        let response = get(&site, &path, None).await;
        assert_eq!(response.headers()[header::CONTENT_TYPE], kind, "{shown}");
        assert!(!response.headers().contains_key(header::CONTENT_DISPOSITION));
    }
    // HTML and scripts an unfiltered uploader stored are never shown as
    // such, and never sniffed into something that runs.
    for download in [
        "page.html",
        "old.htm",
        "run.php",
        "image.svg",
        "archive.zip",
        "letter.docx",
        "captions.vtt",
    ] {
        let path = format!("/wp-content/uploads/2026/11/{download}");
        let response = get(&site, &path, None).await;
        assert_eq!(response.status(), StatusCode::OK, "{download}");
        let headers = response.headers();
        assert_eq!(headers[header::CONTENT_TYPE], "application/octet-stream");
        assert_eq!(headers[header::CONTENT_DISPOSITION], "attachment");
        assert_eq!(headers["x-content-type-options"], "nosniff", "{download}");
    }
    // The style sheets, scripts and data an extension writes are shown with
    // their own type, never sniffed into another.
    for (shown, kind) in [
        ("app.js", "text/javascript"),
        ("sheet.csv", "text/csv"),
        ("style.CSS", "text/css"),
        ("data.json", "application/json"),
        ("app.js.map", "application/json"),
    ] {
        let path = format!("/wp-content/uploads/2026/11/{shown}");
        let response = get(&site, &path, None).await;
        assert_eq!(response.status(), StatusCode::OK, "{shown}");
        let headers = response.headers();
        assert_eq!(headers[header::CONTENT_TYPE], kind, "{shown}");
        assert!(
            !headers.contains_key(header::CONTENT_DISPOSITION),
            "{shown}"
        );
        assert_eq!(headers["x-content-type-options"], "nosniff", "{shown}");
    }
    for missing in [
        "/wp-content/uploads/2026/11/.hidden.jpg",
        "/wp-content/uploads/2026/11/../11/notes.txt",
        "/wp-content/uploads/2026/11/%2e%2e/11/notes.txt",
        "/wp-content/uploads/2026//11/notes.txt",
        "/wp-content/uploads/2026/11/a%5Cb.jpg",
        "/wp-content/uploads/2026/11/%FF.jpg",
        "/wp-content/uploads/2026/11",
        "/wp-content/uploads/2026/11/gone.jpg",
        "/wp-content/uploads/out/secret.jpg",
    ] {
        assert_eq!(
            get(&site, missing, None).await.status(),
            StatusCode::NOT_FOUND,
            "{missing}"
        );
    }
    // Only a GET or a HEAD is given the file.
    for method in ["POST", "PUT"] {
        let request = Request::builder()
            .method(method)
            .uri("/wp-content/uploads/2026/11/a%20b+c.jpg")
            .body(Body::empty())
            .unwrap();
        let response = crate::router(Arc::clone(&site))
            .oneshot(request)
            .await
            .unwrap();
        assert!(!response.headers().contains_key(header::ETAG), "{method}");
    }
    // Other paths are not the uploads'.
    let other = get(&site, "/wp-content/other.txt", None).await;
    assert_eq!(other.status(), StatusCode::NOT_FOUND);
    // An uploads folder not made yet has nothing to serve.
    let missing = serving(&dir.path().join("missing")).await;
    let path = "/wp-content/uploads/2026/11/notes.txt";
    assert_eq!(
        get(&missing, path, None).await.status(),
        StatusCode::NOT_FOUND
    );
    // Without an uploads folder, nothing is served from one.
    let bare = crate::tests::oracle_site().await;
    let path = "/wp-content/uploads/2026/11/notes.txt";
    assert_eq!(get(&bare, path, None).await.status(), StatusCode::NOT_FOUND);
}

use crate::uploads::store::Store;
use hyscribe_storage::memory::{Call, Memory};

/// The tests that serve uploads or a bucket share the reading permits, so they
/// take turns.
pub(crate) static TURNS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// A site serving a bucket of `store`, its files public at `public`.
async fn bucketed(store: &Arc<Memory>, public: Option<&str>) -> Arc<Site> {
    bucketed_with(store, public, (None, None)).await
}

/// [`bucketed`] with the personal data exports kept in `exports`.
async fn bucketed_with(
    store: &Arc<Memory>,
    public: Option<&str>,
    (exports, raw): (Option<&std::path::Path>, Option<&str>),
) -> Arc<Site> {
    let mut values: std::collections::HashMap<String, String> = [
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
    if let Some(public) = public {
        values.insert("STORAGE_PUBLIC_URL".into(), public.into());
    }
    let hyscribe_config::storage::Storage::S3(mut config) =
        hyscribe_config::storage::storage(&values).unwrap()
    else {
        unreachable!()
    };
    // An address as the configuration would not give it.
    config.public_url = raw.map(str::to_string).or(config.public_url);
    let site = Arc::into_inner(crate::tests::oracle_site().await).unwrap();
    let objects = Arc::clone(store) as Arc<dyn hyscribe_storage::Objects>;
    let uploads = Uploads::bucket(objects, &config, 1 << 20, ImageLimits::default());
    let uploads = match exports {
        Some(dir) => uploads.with_exports_in(dir.to_path_buf()),
        None => uploads,
    };
    Arc::new(site.with_uploads(uploads))
}

async fn ask(site: &Arc<Site>, path: &str, headers: &[(&str, &str)]) -> axum::response::Response {
    let mut request = Request::builder().uri(path);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let request = request.body(Body::empty()).unwrap();
    crate::router(Arc::clone(site))
        .oneshot(request)
        .await
        .unwrap()
}

async fn text(response: axum::response::Response) -> Vec<u8> {
    axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap()
        .to_vec()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bucket_with_a_public_url_moves_every_upload_there() {
    let _turn = TURNS.lock().await;
    let store = Arc::new(Memory::new());
    let site = bucketed(&store, Some("https://cdn.example.com/media")).await;
    let moved = ask(&site, "/wp-content/uploads/2026/11/a%20b+c.jpg", &[]).await;
    assert_eq!(moved.status(), StatusCode::MOVED_PERMANENTLY);
    assert_eq!(
        moved.headers()[header::LOCATION],
        "https://cdn.example.com/media/site/uploads/2026/11/a%20b%2Bc.jpg"
    );
    // The object is not asked for: the public URL decides.
    assert!(store.calls().is_empty());
    for missing in [
        "/wp-content/uploads/2026/11/.hidden.jpg",
        "/wp-content/uploads/2026//x.jpg",
    ] {
        assert_eq!(
            ask(&site, missing, &[]).await.status(),
            StatusCode::NOT_FOUND,
            "{missing}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bucket_is_streamed_with_ranges_and_conditions() {
    let _turn = TURNS.lock().await;
    let store = Arc::new(Memory::new());
    store.insert("site/uploads/2026/11/ten.mp3", b"0123456789");
    store.insert("site/uploads/2026/11/page.html", b"<b>");
    store.insert("site/uploads/2026/11/empty.txt", b"");
    let site = bucketed(&store, None).await;
    let path = "/wp-content/uploads/2026/11/ten.mp3";
    let whole = ask(&site, path, &[]).await;
    assert_eq!(whole.status(), StatusCode::OK);
    let headers = whole.headers().clone();
    assert_eq!(headers[header::CONTENT_TYPE], "audio/mpeg");
    assert_eq!(headers[header::CONTENT_LENGTH], "10");
    assert_eq!(headers[header::ACCEPT_RANGES], "bytes");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert!(!headers.contains_key(header::CONTENT_DISPOSITION));
    let etag = headers[header::ETAG].to_str().unwrap().to_string();
    assert_eq!(text(whole).await, b"0123456789");
    let part = ask(&site, path, &[("range", "bytes=2-5")]).await;
    assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(part.headers()[header::CONTENT_RANGE], "bytes 2-5/10");
    assert_eq!(part.headers()[header::CONTENT_LENGTH], "4");
    assert_eq!(text(part).await, b"2345");
    let last = ask(&site, path, &[("range", "bytes=-3")]).await;
    assert_eq!(text(last).await, b"789");
    let past = ask(&site, path, &[("range", "bytes=10-")]).await;
    assert_eq!(past.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(past.headers()[header::CONTENT_RANGE], "bytes */10");
    // `If-Range` gives the part for this object's tag, the whole for another.
    let same = ask(&site, path, &[("range", "bytes=0-1"), ("if-range", &etag)]).await;
    assert_eq!(same.status(), StatusCode::PARTIAL_CONTENT);
    let other = ask(
        &site,
        path,
        &[("range", "bytes=0-1"), ("if-range", "\"other\"")],
    )
    .await;
    assert_eq!(other.status(), StatusCode::OK);
    assert_eq!(text(other).await, b"0123456789");
    // Conditions are answered before anything is read.
    let calls = store.calls().len();
    let again = ask(&site, path, &[("if-none-match", &etag)]).await;
    assert_eq!(again.status(), StatusCode::NOT_MODIFIED);
    assert!(!again.headers().contains_key(header::CONTENT_TYPE));
    assert_eq!(store.calls().len(), calls + 1);
    let failed = ask(&site, path, &[("if-match", "\"other\"")]).await;
    assert_eq!(failed.status(), StatusCode::PRECONDITION_FAILED);
    // What a browser must not run is sent as a download.
    let page = ask(&site, "/wp-content/uploads/2026/11/page.html", &[]).await;
    assert_eq!(page.headers()[header::CONTENT_DISPOSITION], "attachment");
    assert_eq!(text(page).await, b"<b>");
    // An empty object has no bytes to range.
    let empty = ask(&site, "/wp-content/uploads/2026/11/empty.txt", &[]).await;
    assert_eq!(empty.status(), StatusCode::OK);
    assert_eq!(empty.headers()[header::CONTENT_LENGTH], "0");
    assert!(text(empty).await.is_empty());
    let none = ask(
        &site,
        "/wp-content/uploads/2026/11/empty.txt",
        &[("range", "bytes=0-")],
    )
    .await;
    assert_eq!(none.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    let gone = ask(&site, "/wp-content/uploads/2026/11/gone.jpg", &[]).await;
    assert_eq!(gone.status(), StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_large_object_is_read_in_chunks() {
    let _turn = TURNS.lock().await;
    let store = Arc::new(Memory::new());
    let big: Vec<u8> = (0..(CHUNK * 2 + 1000)).map(|n| (n % 251) as u8).collect();
    store.insert("site/uploads/big.mp4", &big);
    let site = bucketed(&store, None).await;
    let whole = ask(&site, "/wp-content/uploads/big.mp4", &[]).await;
    assert_eq!(
        whole.headers()[header::CONTENT_LENGTH],
        big.len().to_string().as_str()
    );
    assert!(text(whole).await == big);
    let gets = store
        .calls()
        .iter()
        .filter(|(call, _)| *call == Call::Get)
        .count();
    assert_eq!(gets, 3);
    // A part that crosses a chunk is joined.
    let from = CHUNK - 3;
    let range = format!("bytes={from}-{}", CHUNK + 2);
    let part = ask(&site, "/wp-content/uploads/big.mp4", &[("range", &range)]).await;
    assert_eq!(text(part).await, big[from as usize..=(CHUNK + 2) as usize]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bucket_that_fails_says_to_come_back_or_stops_the_body() {
    let _turn = TURNS.lock().await;
    let store = Arc::new(Memory::new());
    store.insert("site/uploads/a.mp3", b"0123456789");
    let site = bucketed(&store, None).await;
    store.fail_when(|call, _| call == Call::Head);
    let down = ask(&site, "/wp-content/uploads/a.mp3", &[]).await;
    assert_eq!(down.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(down.headers()[header::RETRY_AFTER], "30");
    store.recover();
    store.fail_when(|call, _| call == Call::Get);
    let cut = ask(&site, "/wp-content/uploads/a.mp3", &[]).await;
    assert_eq!(cut.status(), StatusCode::OK);
    assert!(
        axum::body::to_bytes(cut.into_body(), usize::MAX)
            .await
            .is_err()
    );
}

/// Every place is free again: other tests that read from a bucket may hold one for a moment.
/// Every reading permit, waited for while another test holds one.
async fn all_places() -> tokio::sync::SemaphorePermit<'static> {
    let all = READS.acquire_many(READERS as u32);
    tokio::time::timeout(std::time::Duration::from_secs(30), all)
        .await
        .unwrap()
        .unwrap()
}

async fn settled() {
    for _ in 0..500 {
        if READS.available_permits() == READERS {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(READS.available_permits(), READERS);
}

#[tokio::test(flavor = "multi_thread")]
async fn too_many_readers_are_told_to_come_back() {
    let _turn = TURNS.lock().await;
    let store = Arc::new(Memory::new());
    store.insert("site/uploads/a.mp3", b"0123456789");
    let site = bucketed(&store, None).await;
    let held = all_places().await;
    let busy = ask(&site, "/wp-content/uploads/a.mp3", &[]).await;
    assert_eq!(busy.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(busy.headers()[header::RETRY_AFTER], "1");
    drop(held);
    assert_eq!(
        ask(&site, "/wp-content/uploads/a.mp3", &[]).await.status(),
        StatusCode::OK
    );
    // A body nobody reads holds no place: idle clients cannot starve others.
    let mut idle = Vec::new();
    for _ in 0..READERS + 4 {
        idle.push(ask(&site, "/wp-content/uploads/a.mp3", &[]).await);
    }
    assert!(idle.iter().all(|r| r.status() == StatusCode::OK));
    settled().await;
    let more = ask(&site, "/wp-content/uploads/a.mp3", &[]).await;
    assert_eq!(more.status(), StatusCode::OK);
    // Their chunks are still read, one at a time, when they are taken.
    for response in idle {
        let body = axum::body::to_bytes(response.into_body(), usize::MAX).await;
        assert_eq!(body.unwrap(), "0123456789");
    }
    settled().await;
    // No turn comes while every place is taken, and a body then ends in an error.
    let slow = ask(&site, "/wp-content/uploads/a.mp3", &[]).await;
    let held = all_places().await;
    assert!(
        axum::body::to_bytes(slow.into_body(), usize::MAX)
            .await
            .is_err()
    );
    drop(held);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_that_stops_reading_is_cut_off() {
    let _turn = TURNS.lock().await;
    let store = Arc::new(Memory::new());
    store.insert("site/uploads/a.mp3", b"0123456789");
    let site = bucketed(&store, None).await;
    let Place::Bucket(remote) = site.uploads.as_ref().unwrap().place() else {
        unreachable!()
    };
    let stalled = std::time::Instant::now().checked_sub(IDLE + std::time::Duration::from_secs(1));
    let source = Source::Bucket(Arc::clone(remote), "a.mp3".into());
    let mut stream = Streamed::new(source, 0, 10);
    stream.taken = stalled.unwrap();
    let body = axum::body::to_bytes(Body::new(stream), usize::MAX).await;
    assert!(body.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn personal_data_exports_are_served_from_this_machine_in_both_modes() {
    let _turn = TURNS.lock().await;
    let store = Arc::new(Memory::new());
    store.insert(
        "site/uploads/wp-personal-data-exports/x.zip",
        b"from the bucket",
    );
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("wp-personal-data-exports");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("x.zip"), b"local").unwrap();
    let path = "/wp-content/uploads/wp-personal-data-exports/x.zip";
    for public in [None, Some("https://cdn.example.com/up")] {
        let site = bucketed_with(&store, public, (Some(dir.path()), None)).await;
        let got = ask(&site, path, &[]).await;
        assert_eq!(got.status(), StatusCode::OK, "{public:?}");
        assert!(got.headers().get(header::LOCATION).is_none());
        assert_eq!(text(got).await, b"local");
        // A name that is not there is not looked for in the bucket.
        let none = ask(&site, &path.replace("x.zip", "y.zip"), &[]).await;
        assert_eq!(none.status(), StatusCode::NOT_FOUND);
        // No folder of its own: nothing is sent to the bucket's public URL.
        let site = bucketed_with(&store, public, (None, None)).await;
        let none = ask(&site, path, &[]).await;
        assert_eq!(none.status(), StatusCode::NOT_FOUND);
        assert!(none.headers().get(header::LOCATION).is_none());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_public_address_that_is_no_header_is_not_a_redirect() {
    let _turn = TURNS.lock().await;
    let store = Arc::new(Memory::new());
    let site = bucketed_with(&store, None, (None, Some("https://cdn.example.com/\u{7f}"))).await;
    let got = ask(&site, "/wp-content/uploads/a.jpg", &[]).await;
    assert_eq!(got.status(), StatusCode::NOT_FOUND);
}

/// A file swapped for a link to a file outside the uploads after the
/// request's checks is not served: the file is opened without following it.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_file_swapped_for_a_link_is_not_served() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("hot.png"), b"hot").unwrap();
    std::fs::write(outside.path().join("secret.png"), b"secret").unwrap();
    let site = serving(dir.path()).await;
    let (hot, secret) = (
        dir.path().join("hot.png"),
        outside.path().join("secret.png"),
    );
    let swap = move |_: &std::path::Path| {
        std::fs::remove_file(&hot).unwrap();
        symlink(&secret, &hot).unwrap();
    };
    crate::uploads::tests::on_opening(Some(Box::new(swap)));
    let got = get(&site, "/wp-content/uploads/hot.png", None).await;
    crate::uploads::tests::on_opening(None);
    assert_eq!(got.status(), StatusCode::NOT_FOUND);
}

/// `path` asked of the site as `method`, with `headers`.
async fn ask_as(
    site: &Arc<Site>,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
) -> axum::response::Response {
    let mut request = Request::builder().method(method).uri(path);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let request = request.body(Body::empty()).unwrap();
    crate::router(Arc::clone(site))
        .oneshot(request)
        .await
        .unwrap()
}

/// A HEAD is answered from the file's size and time: its headers as a GET's,
/// and no body, so nothing is read.
#[tokio::test(flavor = "multi_thread")]
async fn a_head_gets_the_headers_and_no_body() {
    let _turn = TURNS.lock().await;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.jpg"), b"0123456789").unwrap();
    let site = serving(dir.path()).await;
    let url = "/wp-content/uploads/a.jpg";
    let got = ask_as(&site, "GET", url, &[]).await;
    let head = ask_as(&site, "HEAD", url, &[]).await;
    assert_eq!(head.status(), StatusCode::OK);
    for name in [header::CONTENT_LENGTH, header::CONTENT_TYPE, header::ETAG] {
        assert_eq!(head.headers()[&name], got.headers()[&name], "{name}");
    }
    assert_eq!(head.headers()[header::CONTENT_LENGTH], "10");
    assert_eq!(head.headers()[header::ACCEPT_RANGES], "bytes");
    assert!(text(head).await.is_empty());
    assert_eq!(text(got).await, b"0123456789");
    // Asked directly, the body is empty and not just unread.
    let headers = HeaderMap::new();
    let direct = serve(&site, url, &headers, (0, true)).await.unwrap();
    assert!(hyper::body::Body::is_end_stream(direct.body()));
    assert_eq!(direct.headers()[header::CONTENT_LENGTH], "10");
}

/// A range of a file in the uploads is sent as a bucket's is.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_is_sent_in_ranges() {
    let _turn = TURNS.lock().await;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("ten.mp3"), b"0123456789").unwrap();
    std::fs::write(dir.path().join("none.mp3"), b"").unwrap();
    let site = serving(dir.path()).await;
    let url = "/wp-content/uploads/ten.mp3";
    let etag = ask(&site, url, &[]).await.headers()[header::ETAG].clone();
    let part = ask(&site, url, &[("range", "bytes=2-4")]).await;
    assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(part.headers()[header::CONTENT_RANGE], "bytes 2-4/10");
    assert_eq!(part.headers()[header::CONTENT_LENGTH], "3");
    assert_eq!(text(part).await, b"234");
    let last = ask(&site, url, &[("range", "bytes=-3")]).await;
    assert_eq!(text(last).await, b"789");
    let open = ask(&site, url, &[("range", "bytes=8-")]).await;
    assert_eq!(text(open).await, b"89");
    let past = ask(&site, url, &[("range", "bytes=10-")]).await;
    assert_eq!(past.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(past.headers()[header::CONTENT_RANGE], "bytes */10");
    // `If-Range` with another tag gives the whole file, with this one the part.
    let other = [("range", "bytes=2-4"), ("if-range", "\"x\"")];
    assert_eq!(text(ask(&site, url, &other).await).await, b"0123456789");
    let tag = etag.to_str().unwrap();
    let same = [("range", "bytes=2-4"), ("if-range", tag)];
    assert_eq!(text(ask(&site, url, &same).await).await, b"234");
    // A file with nothing in it has no body to send.
    let empty = ask(&site, "/wp-content/uploads/none.mp3", &[]).await;
    assert_eq!(empty.headers()[header::CONTENT_LENGTH], "0");
    assert!(text(empty).await.is_empty());
    // A matching tag is still a 304.
    let again = ask(&site, url, &[("if-none-match", tag)]).await;
    assert_eq!(again.status(), StatusCode::NOT_MODIFIED);
}

/// A large file is read in chunks as the client takes them, never whole.
#[tokio::test(flavor = "multi_thread")]
async fn a_large_file_is_streamed_in_chunks() {
    let _turn = TURNS.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let file = std::fs::File::create(dir.path().join("big.mp4")).unwrap();
    file.set_len(CHUNK * 2 + 10).unwrap();
    drop(file);
    let site = serving(dir.path()).await;
    let whole = ask(&site, "/wp-content/uploads/big.mp4", &[]).await;
    assert_eq!(
        hyper::body::Body::size_hint(whole.body()).exact(),
        Some(CHUNK * 2 + 10)
    );
    let mut body = whole.into_body();
    let mut sizes = Vec::new();
    while let Some(frame) =
        std::future::poll_fn(|cx| hyper::body::Body::poll_frame(Pin::new(&mut body), cx)).await
    {
        sizes.push(frame.unwrap().into_data().unwrap().len() as u64);
    }
    assert_eq!(sizes, [CHUNK, CHUNK, 10]);
}

/// A local file is sent with its own bytes, whole and by a range that
/// starts in its second chunk and crosses into its third.
#[tokio::test(flavor = "multi_thread")]
async fn a_local_file_past_its_first_chunk_is_sent_with_its_bytes() {
    let _turn = TURNS.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let size = usize::try_from(CHUNK).unwrap() * 2 + 10;
    let data: Vec<u8> = (0..size).map(|at| (at % 251) as u8).collect();
    std::fs::write(dir.path().join("big.mp4"), &data).unwrap();
    let site = serving(dir.path()).await;
    let url = "/wp-content/uploads/big.mp4";
    let whole = ask(&site, url, &[]).await;
    assert!(text(whole).await == data);
    let from = size / 2;
    let range = format!("bytes={from}-{}", size - 3);
    let part = ask(&site, url, &[("range", &range)]).await;
    assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT);
    assert!(text(part).await == data[from..size - 2]);
}

/// A file cut short after it was opened ends the body in an error.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_cut_short_ends_its_body_in_an_error() {
    let _turn = TURNS.lock().await;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.mp3"), b"0123456789").unwrap();
    let site = serving(dir.path()).await;
    let got = ask(&site, "/wp-content/uploads/a.mp3", &[]).await;
    std::fs::write(dir.path().join("a.mp3"), b"01").unwrap();
    assert!(
        axum::body::to_bytes(got.into_body(), usize::MAX)
            .await
            .is_err()
    );
}

/// A client that stops reading a file is cut off, as one reading a bucket.
#[tokio::test(flavor = "multi_thread")]
async fn a_client_that_stops_reading_a_file_is_cut_off() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.mp3"), b"0123456789").unwrap();
    let file = std::fs::File::open(dir.path().join("a.mp3")).unwrap();
    let stalled = std::time::Instant::now().checked_sub(IDLE + std::time::Duration::from_secs(1));
    let mut stream = Streamed::new(Source::File(Arc::new(file)), 0, 10);
    stream.taken = stalled.unwrap();
    let body = axum::body::to_bytes(Body::new(stream), usize::MAX).await;
    assert!(body.is_err());
}

/// A FIFO in the uploads is not found, and not waited on.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_fifo_is_not_served() {
    let dir = tempfile::tempdir().unwrap();
    let made = std::process::Command::new("mkfifo")
        .arg(dir.path().join("pipe.txt"))
        .status();
    assert!(made.unwrap().success());
    let site = serving(dir.path()).await;
    let secs = std::time::Duration::from_secs(5);
    let headers = HeaderMap::new();
    let asked = serve(&site, "/wp-content/uploads/pipe.txt", &headers, (0, false));
    let served = tokio::time::timeout(secs, asked).await;
    assert!(served.unwrap().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_range_of_one_byte_is_streamed() {
    let _turn = TURNS.lock().await;
    let store = Arc::new(Memory::new());
    store.insert("site/uploads/2026/11/ten.mp3", b"0123456789");
    let site = bucketed(&store, None).await;
    let one = ask(
        &site,
        "/wp-content/uploads/2026/11/ten.mp3",
        &[("range", "bytes=3-3")],
    )
    .await;
    assert_eq!(one.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(text(one).await, b"3");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bucket_body_comes_in_chunks_of_the_chunk_size_and_knows_its_length() {
    let _turn = TURNS.lock().await;
    let store = Arc::new(Memory::new());
    let big: Vec<u8> = (0..(CHUNK * 2 + 10)).map(|n| (n % 251) as u8).collect();
    store.insert("site/uploads/big.mp4", &big);
    let site = bucketed(&store, None).await;
    let whole = ask(&site, "/wp-content/uploads/big.mp4", &[]).await;
    assert_eq!(
        hyper::body::Body::size_hint(whole.body()).exact(),
        Some(big.len() as u64)
    );
    let mut body = whole.into_body();
    let mut sizes = Vec::new();
    while let Some(frame) =
        std::future::poll_fn(|cx| hyper::body::Body::poll_frame(Pin::new(&mut body), cx)).await
    {
        sizes.push(frame.unwrap().into_data().unwrap().len() as u64);
    }
    assert_eq!(sizes, [CHUNK, CHUNK, 10]);
}

/// A file in a folder kept from the web with `deny from all`, at any depth
/// below it, is forbidden; `Options -Indexes` keeps nothing from the web.
#[tokio::test(flavor = "multi_thread")]
async fn a_denied_folder_is_forbidden() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("private/deep")).unwrap();
    std::fs::create_dir_all(dir.path().join("listed")).unwrap();
    std::fs::write(dir.path().join("private/.htaccess"), b" Deny From All\n").unwrap();
    std::fs::write(dir.path().join("listed/.htaccess"), b"Options -Indexes").unwrap();
    for name in [
        "private/a.png",
        "private/deep/b.png",
        "listed/c.png",
        "d.png",
    ] {
        std::fs::write(dir.path().join(name), b"PNG").unwrap();
    }
    let site = serving(dir.path()).await;
    let status = async |path: &str| get(&site, path, None).await.status();
    let forbidden = StatusCode::FORBIDDEN;
    assert_eq!(status("/wp-content/uploads/private/a.png").await, forbidden);
    assert_eq!(
        status("/wp-content/uploads/private/deep/b.png").await,
        forbidden
    );
    assert_eq!(
        status("/wp-content/uploads/listed/c.png").await,
        StatusCode::OK
    );
    assert_eq!(status("/wp-content/uploads/d.png").await, StatusCode::OK);
    // Apache checks access before it looks for the file.
    let missing = status("/wp-content/uploads/private/none.png").await;
    assert_eq!(missing, forbidden);
    let nowhere = status("/wp-content/uploads/nowhere/none.png").await;
    assert_eq!(nowhere, StatusCode::NOT_FOUND);
}

/// The body of a denied file is never sent, whatever the method or range.
#[tokio::test(flavor = "multi_thread")]
async fn a_denied_file_is_never_sent() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("private")).unwrap();
    std::fs::write(dir.path().join("private/.htaccess"), b"deny from all\n").unwrap();
    std::fs::write(dir.path().join("private/key.png"), b"SECRETBYTES").unwrap();
    let site = serving(dir.path()).await;
    for method in ["GET", "HEAD"] {
        for range in [None, Some("bytes=0-3"), Some("bytes=5-")] {
            let mut request = Request::builder()
                .method(method)
                .uri("/wp-content/uploads/private/key.png");
            if let Some(range) = range {
                request = request.header(header::RANGE, range);
            }
            let request = request.body(Body::empty()).unwrap();
            let response = crate::router(Arc::clone(&site))
                .oneshot(request)
                .await
                .unwrap();
            assert_eq!(
                response.status(),
                StatusCode::FORBIDDEN,
                "{method} {range:?}"
            );
            assert!(response.headers().get(header::CONTENT_RANGE).is_none());
            let body = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            assert!(!String::from_utf8_lossy(&body).contains("SECRET"));
        }
    }
}

/// The uploads folder's own `.htaccess` counts, a deny of everything beside
/// other directives counts, and a deny of some files, as security plugins
/// write for scripts, keeps no image from being served.
#[tokio::test(flavor = "multi_thread")]
async fn the_uploads_own_htaccess_is_read_as_apache_reads_it() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("2026/12")).unwrap();
    std::fs::write(dir.path().join("2026/12/a.png"), b"PNG").unwrap();
    let site = serving(dir.path()).await;
    let status = async |path: &str| get(&site, path, None).await.status();
    let image = "/wp-content/uploads/2026/12/a.png";
    let only_scripts = "<Files *.php>\ndeny from all\n</Files>\n";
    std::fs::write(dir.path().join(".htaccess"), only_scripts).unwrap();
    assert_eq!(status(image).await, StatusCode::OK);
    for denying in [
        "Order deny,allow\nDeny from all\n",
        "# no\nRequire all denied\n",
        "<IfModule mod_authz_core.c>\nRequire all denied\n</IfModule>\n",
    ] {
        std::fs::write(dir.path().join(".htaccess"), denying).unwrap();
        assert_eq!(status(image).await, StatusCode::FORBIDDEN, "{denying}");
    }
    // One too long to read whole is not served.
    let long = "# x\n".repeat(30_000);
    std::fs::write(dir.path().join(".htaccess"), long).unwrap();
    assert_eq!(status(image).await, StatusCode::FORBIDDEN);
}

/// The walk ends at the first folder that is not there, and a deny above a
/// folder that is not there still forbids it.
#[test]
fn the_walk_for_a_denied_folder_ends_at_the_first_missing_one() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("a/b")).unwrap();
    std::fs::write(dir.path().join("a/b/.htaccess"), "Require all denied").unwrap();
    assert!(!denied(dir.path(), "a/x.png"));
    assert!(!denied(dir.path(), "none/b/c/d/e/f/g/x.png"));
    assert!(denied(dir.path(), "a/b/x.png"));
    assert!(denied(dir.path(), "a/b/none/deeper/x.png"));
    // A name that is a file is no folder.
    std::fs::write(dir.path().join("a/file"), b"x").unwrap();
    assert!(!denied(dir.path(), "a/file/b/x.png"));
}

fn heads(store: &Memory) -> usize {
    let calls = store.calls();
    calls.iter().filter(|(call, _)| *call == Call::Head).count()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_name_reaches_the_bucket_once_and_an_upload_is_served_after() {
    let _turn = TURNS.lock().await;
    let store = Arc::new(Memory::new());
    let site = bucketed(&store, None).await;
    let path = "/wp-content/uploads/new.mp3";
    for _ in 0..3 {
        assert_eq!(ask(&site, path, &[]).await.status(), StatusCode::NOT_FOUND);
    }
    assert_eq!(heads(&store), 1);
    let Place::Bucket(remote) = site.uploads.as_ref().unwrap().place() else {
        unreachable!()
    };
    assert!(Store::put(&**remote, "", "new.mp3", b"0123", false).is_ok());
    let found = ask(&site, path, &[]).await;
    assert_eq!(found.status(), StatusCode::OK);
    assert_eq!(text(found).await, b"0123");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slow_bucket_is_answered_within_the_serve_time() {
    let _turn = TURNS.lock().await;
    let store = Arc::new(Memory::new());
    store.insert("site/uploads/a.mp3", b"0123456789");
    let site = bucketed(&store, None).await;
    store.fail_when(|call, _| {
        if call == Call::Head {
            std::thread::sleep(STAT_TIME * 3);
        }
        false
    });
    let started = std::time::Instant::now();
    let slow = ask(&site, "/wp-content/uploads/a.mp3", &[]).await;
    assert!(started.elapsed() < STAT_TIME * 2);
    assert_eq!(slow.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(slow.headers()[header::RETRY_AFTER], "30");
    store.recover();
    settled().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_body_dropped_after_a_chunk_reads_no_more() {
    let _turn = TURNS.lock().await;
    let store = Arc::new(Memory::new());
    let big = vec![7u8; (CHUNK * 3) as usize];
    store.insert("site/uploads/big.mp4", &big);
    let site = bucketed(&store, None).await;
    let whole = ask(&site, "/wp-content/uploads/big.mp4", &[]).await;
    let mut body = whole.into_body();
    let first =
        std::future::poll_fn(|cx| hyper::body::Body::poll_frame(Pin::new(&mut body), cx)).await;
    assert!(first.is_some());
    let gets = || {
        let calls = store.calls();
        calls.iter().filter(|(call, _)| *call == Call::Get).count()
    };
    assert_eq!(gets(), 1);
    // The second chunk waits for a turn, and the client leaves meanwhile.
    let held = all_places().await;
    let mut cx = Context::from_waker(std::task::Waker::noop());
    assert!(hyper::body::Body::poll_frame(Pin::new(&mut body), &mut cx).is_pending());
    drop(body);
    // Its task may be on its way to the turn, so it ends before one is free.
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    drop(held);
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(gets(), 1);
    settled().await;
}

/// A name with no extension is not a type an extension writes for the web.
#[test]
fn a_name_without_an_extension_is_a_download() {
    assert_eq!(super::written("README"), None);
    assert_eq!(super::written("site.CSS"), Some("text/css"));
}
