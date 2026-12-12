// SPDX-License-Identifier: AGPL-3.0-or-later

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

use axum::http::{HeaderMap, HeaderValue, Uri, header};
use hyscribe_config::ImageLimits;

use super::*;

/// The uploads of a test into `dir`.
fn uploads(dir: &Path) -> Uploads {
    Uploads::new(dir.into(), 1 << 20, ImageLimits::default())
}

fn corpus(name: &str) -> Bytes {
    let path = format!(
        "{}/../hyscribe-image/tests/corpus/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(path).unwrap().into()
}

#[test]
fn only_the_upload_routes_take_uploads() {
    for (uri, takes) in [
        ("/hs-admin/async-upload", true),
        ("/hs-admin/media-new?post_id=1", true),
        ("/?rest_route=/wp/v2/media", true),
        ("/index.php?rest_route=%2Fwp%2Fv2%2Fmedia&x=1", true),
        ("/wp-json/wp/v2/media", true),
        ("/index.php/wp-json/wp/v2/media", true),
        ("/hs-admin/upload", false),
        ("/?rest_route=/wp/v2/media/5", false),
        ("/?rest_route[]=/wp/v2/media", false),
        ("/wp-json/wp/v2/media/5", false),
        ("/wp-comments-post.php", false),
    ] {
        assert_eq!(takes_upload(&uri.parse::<Uri>().unwrap()), takes, "{uri}");
    }
}

#[test]
fn forms_give_post_and_files() {
    let body = Bytes::from_static(
        b"--B\r\nContent-Disposition: form-data; name=\"async-upload\"; filename=\"a.jpg\"\r\nContent-Type: image/jpeg\r\n\r\nJPEG\r\n\
          --B\r\nContent-Disposition: form-data; name=\"big\"; filename=\"b.jpg\"\r\n\r\n0123456789\r\n\
          --B\r\nContent-Disposition: form-data; name=\"none\"; filename=\"\"\r\n\r\n\r\n\
          --B\r\nContent-Disposition: form-data; name=\"post_id\"\r\n\r\n1\r\n--B--",
    );
    let mut headers = HeaderMap::new();
    assert!(form(&headers, &body, 8).is_none());
    let kind = HeaderValue::from_static("multipart/form-data; boundary=B");
    headers.insert(header::CONTENT_TYPE, kind);
    let (post, files) = form(&headers, &body, 8).unwrap();
    assert_eq!(post.get_str("post_id"), Some(&Value::String(b"1".to_vec())));
    let [(field, sent), (_, big), (_, none)] = &files[..] else {
        panic!("{files:?}");
    };
    assert_eq!(
        (&field[..], &sent.name[..]),
        (&b"async-upload"[..], &b"a.jpg"[..])
    );
    assert_eq!(
        (&sent.kind[..], &sent.bytes[..]),
        (&b"image/jpeg"[..], &b"JPEG"[..])
    );
    assert_eq!(sent.error, None);
    assert_eq!(big.error.as_deref(), Some(TOO_LARGE));
    assert!(big.bytes.is_empty());
    assert_eq!(none.error.as_deref(), Some(NO_FILE));
    let broken = HeaderValue::from_static("multipart/form-data; boundary=C");
    headers.insert(header::CONTENT_TYPE, broken);
    assert!(form(&headers, &body, 8).is_none());
}

#[test]
fn files_are_placed_whole_and_only_in_their_folder() {
    let dir = tempfile::tempdir().unwrap();
    for bad in ["", ".hidden", "..", "a/b", "a\\b", "a\0b"] {
        assert!(!stays(bad), "{bad:?}");
        let refused = place(dir.path(), bad, b"x", false).unwrap_err();
        assert_eq!(refused.kind(), std::io::ErrorKind::InvalidInput);
    }
    place(dir.path(), "a.jpg", b"one", false).unwrap();
    let taken = place(dir.path(), "a.jpg", b"two", false).unwrap_err();
    assert_eq!(taken.kind(), std::io::ErrorKind::AlreadyExists);
    place(dir.path(), "a.jpg", b"three", true).unwrap();
    assert_eq!(std::fs::read(dir.path().join("a.jpg")).unwrap(), b"three");
    // No temporary file is left behind.
    assert_eq!(names(dir.path()).unwrap(), ["a.jpg"]);
    assert!(names(&dir.path().join("missing")).is_err());
}

#[test]
fn image_sizes_come_from_the_files_in_the_uploads() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    std::fs::write(dir.path().join("big.jpg"), corpus("big.jpg")).unwrap();
    std::fs::write(dir.path().join("notes.txt"), b"Plain notes.").unwrap();
    std::fs::create_dir(dir.path().join("folder.jpg")).unwrap();
    assert_eq!(uploads.image_size("big.jpg"), Some((2600, 260)));
    // Missing, not an image, and unreadable files give no size.
    for file in ["missing.jpg", "notes.txt", "folder.jpg"] {
        assert_eq!(uploads.image_size(file), None, "{file}");
    }
}

#[cfg(unix)]
#[test]
fn folders_stay_inside_the_uploads() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("uploads");
    assert!(folder(&base, "/2026/11").is_some_and(|f| f.ends_with("2026/11")));
    assert!(folder(&base, "").is_some());
    let outside = dir.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, base.join("2025")).unwrap();
    assert!(folder(&base, "/2025/01").is_none());
    std::fs::write(base.join("file"), b"").unwrap();
    assert!(folder(&base, "/file/01").is_none());
    assert!(folder(&dir.path().join("missing\0"), "").is_none());
}

/// As `wp_mkdir_p()` and `_wp_handle_upload()` set them, whatever the
/// umask: new folders take the mode of the folder above them, files their
/// folder's without execute bits.
#[cfg(unix)]
#[test]
fn folders_and_files_take_their_parent_s_mode() {
    hyscribe_testkit::clear_umask();
    let dir = tempfile::tempdir().unwrap();
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o7777;
    let set = |path: &Path, mode| {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    set(dir.path(), 0o2750);
    let base = dir.path().join("uploads");
    let made = folder(&base, "/2026/11").unwrap();
    for path in [&base, &base.join("2026"), &made] {
        assert_eq!(mode(path), 0o2750, "{path:?}");
    }
    place(&made, "a.txt", b"a", false).unwrap();
    assert_eq!(mode(&made.join("a.txt")), 0o640);
    set(&made, 0o755);
    place(&made, "a.txt", b"b", true).unwrap();
    assert_eq!(mode(&made.join("a.txt")), 0o644);
    // A folder already there keeps its own mode.
    set(&base, 0o700);
    assert!(folder(&base, "/2026/12").is_some());
    assert_eq!((mode(&base), mode(&base.join("2026/12"))), (0o700, 0o2750));
}

/// New folders are made with the mode of the folder above them, so they
/// are never wider than it before they are set to it, even with no umask;
/// nothing is made when that mode cannot be read, and what cannot be made
/// or set fails.
#[cfg(unix)]
#[test]
fn folders_are_made_no_wider_than_their_parent() {
    hyscribe_testkit::clear_umask();
    let dir = tempfile::tempdir().unwrap();
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o7777;
    let parent = dir.path().join("uploads");
    std::fs::create_dir(&parent).unwrap();
    std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o750)).unwrap();
    let year = parent.join("2026");
    let month = year.join("11");
    // Made, not yet set: the mode is the one they were made with.
    assert_eq!(make(&month, &[&month, &year]).unwrap(), Some(0o750));
    assert_eq!((mode(&year), mode(&month)), (0o750, 0o750));
    assert_eq!(make(&month, &[]).unwrap(), None);
    assert_eq!(mode_of(&year), Some(0o750));
    let missing = dir.path().join("missing");
    assert_eq!(mode_of(&missing), None);
    // A folder above whose mode cannot be read: nothing is made.
    let relative = Path::new("hyscribe-uploads-test-relative");
    assert!(make(relative, &[relative, Path::new("")]).is_err());
    assert!(folder(relative, "/2026/11").is_none());
    assert!(!relative.exists());
    std::fs::write(parent.join("file"), "").unwrap();
    let blocked = parent.join("file/d");
    assert!(make(&blocked, &[&blocked, &parent.join("file")]).is_err());
    assert!(set_modes(&[missing.as_path()], Some(0o700)).is_err());
    assert!(set_modes(&[missing.as_path()], None).is_ok());
}

/// A site over the fixture with `options` changed.
async fn site_with(options: &[(&str, &[u8])]) -> Site {
    let site = crate::tests::oracle_site().await;
    let mut site = Arc::into_inner(site).unwrap();
    for (name, value) in options {
        site.urls.retain(|(url, _)| url != name);
        Arc::make_mut(&mut site.options).insert((*name).into(), value.to_vec());
    }
    site
}

const WHO: Who = Who {
    unfiltered_html: false,
    unfiltered_upload: false,
};

fn sent(name: &str, bytes: Bytes) -> Sent {
    Sent::new(name.as_bytes().to_vec(), Vec::new(), bytes, 1 << 20)
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn uploads_are_refused_as_php_refuses_them() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    let site = site_with(&[]).await;
    let time = ("2026-11-17 00:00:00", WHO);
    let refused = |sent, who| {
        uploads
            .handle(&site, sent, (time.0, who), false)
            .unwrap_err()
    };
    let message = |text: &str| Refused::Message(text.into());
    assert_eq!(refused(sent("a.jpg", Bytes::new()), WHO), message(EMPTY));
    let over = Sent::new(b"a.jpg".to_vec(), Vec::new(), corpus("small.jpg"), 4);
    assert_eq!(refused(over, WHO), message(TOO_LARGE));
    assert_eq!(
        refused(sent("a.php", corpus("small.jpg")), WHO),
        message(NOT_ALLOWED)
    );
    let unfiltered = Who {
        unfiltered_upload: true,
        ..WHO
    };
    assert_eq!(
        refused(sent("a.php", corpus("small.jpg")), unfiltered),
        Refused::Unported
    );
    // A type PHP checks with `fileinfo`: a JPEG named as text is refused as
    // PHP refuses it, bytes libmagic gives no type are not decided.
    assert_eq!(
        refused(sent("a.txt", corpus("small.jpg")), WHO),
        message(NOT_ALLOWED)
    );
    assert_eq!(
        refused(sent("a.mp3", corpus("random.bin")), WHO),
        Refused::Unported
    );
    for (name, value) in [
        ("upload_path", &b"/elsewhere"[..]),
        ("upload_url_path", b"https://cdn.example.test/u"),
    ] {
        let site = site_with(&[(name, value)]).await;
        let handled = uploads.handle(&site, sent("a.jpg", corpus("small.jpg")), time, false);
        assert_eq!(handled.unwrap_err(), Refused::Unported, "{name}");
    }
    // The folder of the month is a file, then not writable.
    std::fs::create_dir_all(dir.path().join("2026")).unwrap();
    std::fs::write(dir.path().join("2026/11"), b"").unwrap();
    let mkdir = "Unable to create directory wp-content/uploads/2026/11. Is its parent directory writable by the server?";
    assert_eq!(
        refused(sent("a.jpg", corpus("small.jpg")), WHO),
        message(mkdir)
    );
    std::fs::remove_file(dir.path().join("2026/11")).unwrap();
    std::fs::create_dir(dir.path().join("2026/11")).unwrap();
    let locked = std::fs::Permissions::from_mode(0o500);
    std::fs::set_permissions(dir.path().join("2026/11"), locked).unwrap();
    let moved = "The uploaded file could not be moved to wp-content/uploads/2026/11.";
    assert_eq!(
        refused(sent("a.jpg", corpus("small.jpg")), WHO),
        message(moved)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn uploads_are_written_by_month_with_unique_names() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    let site = site_with(&[]).await;
    let time = ("2026-11-17 00:00:00", WHO);
    let handled = uploads.handle(&site, sent("a b.jpeg", corpus("small.jpg")), time, true);
    let handled = handled.unwrap();
    assert_eq!(handled.file, "2026/11/a-b.jpeg");
    assert_eq!(
        handled.url,
        b"http://127.0.0.1:8081/wp-content/uploads/2026/11/a-b.jpeg"
    );
    assert_eq!(
        (handled.mime.as_str(), &handled.name[..]),
        ("image/jpeg", &b"a b.jpeg"[..])
    );
    // A PNG named as a JPEG takes its type's extension.
    let again = uploads.handle(&site, sent("a b.jpeg", corpus("rgba.png")), time, false);
    let again = again.unwrap();
    assert_eq!(
        (again.file.as_str(), again.mime.as_str()),
        ("2026/11/a-b.png", "image/png")
    );
    let third = uploads.handle(&site, sent("a b.jpeg", corpus("small.jpg")), time, false);
    assert_eq!(third.unwrap().file, "2026/11/a-b-1.jpeg");
    uploads.discard(&handled);
    assert!(!dir.path().join("2026/11/a-b.jpeg").exists());
    // Without folders by month, in the uploads folder itself.
    let flat = site_with(&[("uploads_use_yearmonth_folders", b"")]).await;
    let handled = uploads.handle(&flat, sent("c.jpg", corpus("small.jpg")), time, false);
    assert_eq!(handled.unwrap().file, "c.jpg");
    // The hooks attached by default change nothing.
    uploads.added(1);
    // `wp_handle_upload` sees the file written, and cannot move it.
    let moves = Arc::new(Moves::default());
    let hooked = self::uploads(dir.path()).with_hooks(Arc::clone(&moves) as _);
    let handled = hooked.handle(&flat, sent("d.jpg", corpus("small.jpg")), time, false);
    assert_eq!(handled.unwrap().file, "d.jpg");
    assert_eq!(*moves.0.lock().unwrap(), "d.jpg");
}

/// Hooks whose `wp_handle_upload` keeps the file it is given and moves it.
#[derive(Default)]
struct Moves(std::sync::Mutex<String>);

impl hyscribe_image::hooks::Hooks for Moves {}

impl UploadHooks for Moves {
    fn wp_handle_upload(&self, upload: Handled, _context: &str) -> Handled {
        upload.file.clone_into(&mut self.0.lock().unwrap());
        let file = "../moved.jpg".into();
        Handled { file, ..upload }
    }
}

/// An image with XMP PHP would read in a way not ported.
fn with_xmp() -> Bytes {
    let mut bytes = corpus("small.jpg").to_vec();
    bytes.extend(b"<x:xmpmeta><Iptc4xmpCore:AltTextAccessibility/></x:xmpmeta>");
    bytes.into()
}

/// What stops an upload once it is written: metadata not ported deletes it
/// again and gives none, and a write refused is not ported or failed.
#[tokio::test(flavor = "multi_thread")]
async fn metadata_not_ported_stops_an_upload() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    assert!(format!("{uploads:?}").contains("Uploads"));
    let site = site_with(&[]).await;
    let time = ("2026-11-17 00:00:00", WHO);
    let prepared = uploads.media_handle_upload(&site, sent("x.jpg", with_xmp()), 0, time);
    assert_eq!(prepared.unwrap_err(), Refused::Unported);
    assert!(!dir.path().join("2026/11/x.jpg").exists());
    let handled = uploads.handle(&site, sent("x.jpg", with_xmp()), time, false);
    assert!(uploads.generate(&site, &handled.unwrap(), 5).is_err());
    for err in [
        hyscribe_write::Error::Refused("x"),
        hyscribe_write::Error::Unported("x"),
    ] {
        assert_eq!(Refused::from(err), Refused::Unported);
    }
    // A row wpdb refuses keeps PHP's message, and is no other failure.
    let invalid = hyscribe_write::Error::InvalidText("refused".into());
    assert_eq!(Refused::from(invalid), Refused::Invalid("refused".into()));
    let random = hyscribe_write::Error::Random(std::io::ErrorKind::Other.into());
    assert!(matches!(Refused::from(random), Refused::Failed(_)));
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn sizes_are_made_on_the_pool_and_written_beside_the_upload() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    let site = site_with(&[]).await;
    let time = ("2026-11-17 00:00:00", WHO);
    let handled = uploads.handle(&site, sent("photo.jpg", corpus("photo.jpg")), time, false);
    let handled = handled.unwrap();
    let generated = uploads.generate(&site, &handled, 5).unwrap();
    assert_eq!(generated.files.len(), 2);
    for size in ["photo-150x150.jpg", "photo-300x225.jpg"] {
        assert!(dir.path().join("2026/11").join(size).is_file(), "{size}");
    }
    // A size that cannot be written stops the upload.
    let locked = std::fs::Permissions::from_mode(0o500);
    std::fs::set_permissions(dir.path().join("2026/11"), locked).unwrap();
    assert!(uploads.generate(&site, &handled, 5).is_err());
}

/// The superglobals hold a POST's form only, as PHP's `$_POST` does, no
/// client address when there is none, and the site's own host and `HTTPS`.
#[tokio::test(flavor = "multi_thread")]
async fn superglobals_hold_a_post_s_form_only() {
    use hyscribe_phpser::Value;
    let site = site_with(&[]).await;
    let mut headers = HeaderMap::new();
    let form = HeaderValue::from_static("application/x-www-form-urlencoded");
    headers.insert(header::CONTENT_TYPE, form);
    let body = axum::body::Bytes::from_static(b"a=1");
    let read =
        |post| crate::extensions::superglobals(&site, (&headers, &body, None), ("/x?b=2", post)).0;
    assert_eq!(read(false).post, Value::Array(Vec::new()));
    let posted = read(true);
    assert_eq!(
        posted.post.get_str("a"),
        Some(&Value::String(b"1".to_vec()))
    );
    // The site's own address is the home URL's, whatever `Host` says.
    let named = |name: &str, value: &str| (name.to_string(), value.as_bytes().to_vec());
    let own = [
        named("REQUEST_URI", "/x?b=2"),
        named("SERVER_NAME", "127.0.0.1"),
        named("HTTP_HOST", "127.0.0.1:8081"),
    ];
    assert_eq!(posted.server, own);
    assert_eq!(posted.get.get_str("b"), Some(&Value::String(b"2".to_vec())));
    headers.insert(header::HOST, HeaderValue::from_static("evil.test"));
    let mut secure = site_with(&[("siteurl", b"HTTPS://example.com/wp")]).await;
    secure.home = "https://example.com/blog".into();
    let server = crate::extensions::superglobals(&secure, (&headers, &body, None), ("/", true)).0;
    let own = [
        named("REQUEST_URI", "/"),
        named("SERVER_NAME", "example.com"),
        named("HTTP_HOST", "example.com"),
        named("HTTPS", "on"),
    ];
    assert_eq!(server.server, own);
}

/// A body is refused with 413 once past its limit: an upload's
/// `UPLOAD_MAX_SIZE` and its form's allowance, as any multipart form's,
/// any other's 2 MB.
#[tokio::test(flavor = "multi_thread")]
async fn bodies_are_refused_past_their_limits() {
    use tower::ServiceExt;
    let dir = tempfile::tempdir().unwrap();
    let uploads = Uploads::new(dir.path().into(), 3 << 20, ImageLimits::default());
    let site = Arc::new(site_with(&[]).await.with_uploads(uploads));
    let sent = |uri: &str, len: usize, kind: &str| {
        let site = Arc::clone(&site);
        let request = axum::http::Request::builder()
            .method("POST")
            .uri(uri)
            .header(axum::http::header::CONTENT_TYPE, kind)
            .body(axum::body::Body::from(vec![b'x'; len]))
            .unwrap();
        async move {
            let response = crate::router(site).oneshot(request).await.unwrap();
            response.status()
        }
    };
    let status = |uri: &str, len: usize| sent(uri, len, "application/octet-stream");
    let large = axum::http::StatusCode::PAYLOAD_TOO_LARGE;
    let multipart = "multipart/form-data; boundary=B";
    assert_ne!(sent("/", 4 << 20, multipart).await, large);
    assert_eq!(sent("/", (4 << 20) + 1, multipart).await, large);
    assert_eq!(status("/hs-admin/async-upload", (4 << 20) + 1).await, large);
    assert_ne!(status("/hs-admin/async-upload", 4 << 20).await, large);
    assert_eq!(status("/", (2 << 20) + 1).await, large);
    assert_ne!(status("/", 2 << 20).await, large);
}

/// Served, an upload's body and any multipart body may pass 4 MiB, up to
/// `UPLOAD_MAX_SIZE` and its form's allowance.
#[tokio::test(flavor = "multi_thread")]
async fn served_bodies_take_their_route_s_limit() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let dir = tempfile::tempdir().unwrap();
    let uploads = Uploads::new(dir.path().into(), 8 << 20, ImageLimits::default());
    let site = Arc::new(site_with(&[]).await.with_uploads(uploads));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = crate::router(site);
    tokio::spawn(crate::serve_connections(
        listener,
        app,
        4,
        std::future::pending(),
    ));
    for (path, kind) in [
        ("/hs-admin/async-upload", "application/octet-stream"),
        ("/", "multipart/form-data; boundary=B"),
    ] {
        let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
        let len = 9 << 20;
        let head = format!(
            "POST {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: {kind}\r\nContent-Length: {len}\r\n\r\n"
        );
        stream.write_all(head.as_bytes()).await.unwrap();
        stream.write_all(&vec![b'x'; len]).await.unwrap();
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).await.unwrap();
        assert!(answer.starts_with(b"HTTP/1.1 "), "{path}");
        assert!(!answer.starts_with(b"HTTP/1.1 413"), "{path}");
    }
}

/// An upload waits its turn among those read at once for at most the
/// request's time limit, then answers 503.
#[tokio::test]
async fn an_upload_waits_for_its_turn_within_the_time_limit() {
    use tower::ServiceExt;
    let full = Arc::new(tokio::sync::Semaphore::new(0));
    let state = (1 << 20, full, std::time::Duration::from_millis(10));
    let app = axum::Router::new().fallback(|| async { "served" }).layer(
        axum::middleware::from_fn_with_state(state, crate::body_limit),
    );
    let request = axum::http::Request::post("/hs-admin/async-upload")
        .body(axum::body::Body::from("x"))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(
        response.status(),
        axum::http::StatusCode::SERVICE_UNAVAILABLE
    );
}

/// An attachment's files are read and deleted only inside the uploads
/// folder, each below its own folder, as `wp_delete_file_from_directory()`
/// resolves them; a link is deleted, not what it points to.
#[cfg(unix)]
#[test]
fn files_stay_inside_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    std::fs::create_dir_all(dir.path().join("2026/05")).unwrap();
    for name in ["2026/05/a.png", "2026/05/b.png", "c.png"] {
        std::fs::write(dir.path().join(name), b"abc").unwrap();
    }
    std::fs::write(outside.path().join("d.png"), b"d").unwrap();
    let link = dir.path().join("2026/05/d.png");
    std::os::unix::fs::symlink(outside.path().join("d.png"), &link).unwrap();
    assert_eq!(uploads.file_size(b"2026/05/a.png"), Some(Some(3)));
    assert_eq!(uploads.file_size(b"2026/05/none.png"), Some(None));
    assert_eq!(uploads.file_size(b"/etc/passwd"), None);
    assert_eq!(uploads.file_size(b"2026/../../x"), None);
    let pair = |file: &str, folder: &str| (file.as_bytes().to_vec(), folder.as_bytes().to_vec());
    uploads.delete(&[
        pair("2026/05/a.png", "2026/05"),
        pair("c.png", "2026/05"),
        pair("2026/05", "2026/05"),
        pair("2026/05/d.png", "2026/05"),
        pair("2026/05/none.png", "2026/05"),
        pair("../b.png", ""),
        pair("2026/05/b.png", "/"),
    ]);
    let exists = |name: &str| dir.path().join(name).exists();
    assert!(!exists("2026/05/a.png") && exists("2026/05/b.png") && exists("c.png"));
    assert!(exists("2026/05") && link.symlink_metadata().is_ok());
    assert!(outside.path().join("d.png").exists());
}

#[test]
fn add_attachment_reaches_the_extensions() {
    let ((), fired) = hyscribe_testkit::hooks::recorded(&[], || NoHooks.add_attachment(5));
    let expected = (
        "add_attachment".to_string(),
        Value::Null,
        vec![Value::Int(5)],
    );
    assert_eq!(fired, [expected]);
}

/// Device names, streams and names Windows trims are files elsewhere, as
/// PHP keeps them.
#[cfg(unix)]
#[test]
fn every_name_windows_would_misread_is_a_file_on_unix() {
    for name in ["CON", "nul.jpg", "COM1.png", "a:b.jpg", "a.jpg.", "a.jpg "] {
        assert!(stays(name), "{name:?}");
    }
    let uploads = uploads(Path::new("u"));
    assert_eq!(
        uploads.path(b"2026/11/CON.jpg"),
        Some(Path::new("u/2026/11/CON.jpg").to_path_buf())
    );
}

/// Names Windows would read as devices or streams, or trim, never reach
/// its file system.
#[cfg(windows)]
#[test]
fn windows_names_stay_files() {
    for name in [
        "CON", "con.jpg", "Nul", "COM1.png", "lpt9", "AUX .txt", "a:b.jpg", "a.jpg.", "a.jpg ",
    ] {
        assert!(!stays(name), "{name:?}");
    }
    for name in [
        "CONSOLE.jpg",
        "COM10.png",
        "icon.png",
        "a.b.jpg",
        "null.jpg",
    ] {
        assert!(stays(name), "{name:?}");
    }
    let uploads = uploads(Path::new("u"));
    assert_eq!(uploads.path(b"2026/11/CON.jpg"), None);
    assert_eq!(uploads.path(b"2026/11/a:b.jpg"), None);
    assert_eq!(uploads.path(b"2026/11/\xff.jpg"), None);
    assert_eq!(uploads.path(b"C:/a.jpg"), None);
    assert_eq!(uploads.path(b"2026/../a.jpg"), None);
    assert_eq!(
        uploads.path(b"2026/11/a.jpg"),
        Some(Path::new("u/2026/11/a.jpg").to_path_buf())
    );
}
