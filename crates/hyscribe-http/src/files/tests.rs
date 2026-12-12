// SPDX-License-Identifier: AGPL-3.0-or-later

#[cfg(unix)]
use std::os::unix::fs::symlink;
#[cfg(windows)]
use std::os::windows::fs::symlink_dir as symlink;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use tower::ServiceExt;

use super::{
    FOLDER_TTL, PREPARED, Prepared, Statics, conditional, http_date, installed_theme_file,
    prepared, static_file,
};
use crate::Site;

/// The forms and checks of APR's `apr_date_parse_http()`.
#[test]
fn reads_dates_as_apache_does() {
    for (text, unix) in [
        ("Sun, 06 Nov 1994 08:49:37 GMT", Some(784_111_777)),
        ("  Sun, 6 Nov 1994 08:49:37 GMT", Some(784_111_777)),
        ("Sunday, 06-Nov-94 08:49:37 GMT", Some(784_111_777)),
        ("Sun Nov  6 08:49:37 1994", Some(784_111_777)),
        ("Sun Nov 06 08:49:37 1994", Some(784_111_777)),
        ("x 01-Jan-26 00:00:00 GMT", Some(1_767_225_600)),
        ("x 01-Jan-70 00:00:00 GMT", Some(0)),
        ("x 29 Feb 2024 00:00:00 x", Some(1_709_164_800)),
        ("x 29 Feb 2000 00:00:00 x", Some(951_782_400)),
        ("x 30 Apr 2026 00:00:00 x", Some(1_777_507_200)),
        ("x 01 Jan 1970 00:00:00 x", Some(0)),
        ("x 31 Dec 2025 23:59:61 x", Some(1_767_225_601)),
        ("x 29 Feb 2100 00:00:00 x", None),
        ("x 29 Feb 2026 00:00:00 x", None),
        ("x 31 Apr 2026 00:00:00 x", None),
        ("x 00 Jan 2026 00:00:00 x", None),
        ("x 32 Jan 2026 00:00:00 x", None),
        ("x 01 Foo 2026 00:00:00 x", None),
        ("x 01 Jan 1899 00:00:00 x", None),
        ("x 31 Dec 1969 23:59:59 x", None),
        ("x 01 Jan 2026 24:00:00 x", None),
        ("x 01 Jan 2026 00:60:00 x", None),
        ("x 01 Jan 2026 00:00:62 x", None),
        ("x 01 Jan 2026 00:00:00", None),
        ("nospace", None),
        ("", None),
    ] {
        assert_eq!(http_date(text), unix, "{text}");
    }
}

/// HyScribe's own files under `/hs-admin/` (ADR 0008): an `ETag` from their
/// SHA-256 and no `Last-Modified`, so only the tag answers a revalidation.
#[test]
fn serves_hyscribe_files() {
    let now = 1_800_000_000;
    let get = |pairs: &[(header::HeaderName, &str)]| {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.insert(name, value.parse().unwrap());
        }
        static_file("/hs-admin/images/hyscribe-mark.svg", &headers, now).unwrap()
    };
    let (_, _, sha) = hyscribe_assets::hyscribe_file("images/hyscribe-mark.svg").unwrap();
    let etag = format!("\"{sha}\"");
    let plain = get(&[]);
    assert_eq!(plain.status(), StatusCode::OK);
    assert_eq!(plain.headers()[header::CONTENT_TYPE], "image/svg+xml");
    assert_eq!(plain.headers()[header::ETAG], etag.as_str());
    assert!(plain.headers().get(header::LAST_MODIFIED).is_none());
    let tagged = get(&[(header::IF_NONE_MATCH, &etag)]);
    assert_eq!(tagged.status(), StatusCode::NOT_MODIFIED);
    let date = "Sat, 01 Jan 2028 00:00:00 GMT";
    for name in [header::IF_MODIFIED_SINCE, header::IF_UNMODIFIED_SINCE] {
        assert_eq!(get(&[(name, date)]).status(), StatusCode::OK);
    }
    // A release file keeps its date.
    let core = static_file(
        "hs-admin/css/colors/coffee/colors.min.css",
        &HeaderMap::new(),
        now,
    );
    assert!(core.unwrap().headers().get(header::LAST_MODIFIED).is_some());
}

/// An installed theme's files are served from its package's `public/`,
/// with their type and caching headers; nothing outside it, no hidden
/// file and no PHP source.
#[tokio::test(flavor = "multi_thread")]
async fn installed_themes_serve_their_public_files() {
    let (plugins, themes) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let outside = tempfile::tempdir().unwrap();
    let public = themes.path().join("classic/public");
    std::fs::create_dir_all(public.join("assets/js")).unwrap();
    std::fs::create_dir_all(themes.path().join("bare")).unwrap();
    for (name, bytes) in [
        ("style.css", &b"body{}"[..]),
        ("assets/js/a b+c.js", b"x()"),
        ("FONT.WOFF2", b"wOF2"),
        ("LICENSE", b"GPL"),
        ("index.php", b"<?php echo 1;"),
        ("old.phtml", b"<?php"),
        (".env", b"secret"),
    ] {
        std::fs::write(public.join(name), bytes).unwrap();
    }
    std::fs::write(themes.path().join("classic/extension.wasm"), b"\0asm").unwrap();
    std::fs::write(outside.path().join("secret.css"), b"secret").unwrap();
    symlink(outside.path(), public.join("out")).unwrap();
    let site = Arc::into_inner(crate::tests::oracle_site().await).unwrap();
    let site = Arc::new(site.with_extensions(plugins.path(), themes.path()));
    let get = |path: &str, etag: Option<&str>| {
        let mut request = Request::builder().uri(path);
        if let Some(etag) = etag {
            request = request.header(header::IF_NONE_MATCH, etag);
        }
        let request = request.body(Body::empty()).unwrap();
        crate::router(Arc::clone(&site)).oneshot(request)
    };
    let style = get("/wp-content/themes/classic/style.css", None)
        .await
        .unwrap();
    assert_eq!(style.status(), StatusCode::OK);
    let headers = style.headers().clone();
    assert_eq!(headers[header::CONTENT_TYPE], "text/css");
    assert!(headers.contains_key(header::LAST_MODIFIED));
    assert_eq!(&body(style).await[..], b"body{}");
    let etag = headers[header::ETAG].to_str().unwrap();
    assert!(etag.starts_with("\"6-"), "{etag}");
    let again = get("/wp-content/themes/classic/style.css", Some(etag)).await;
    assert_eq!(again.unwrap().status(), StatusCode::NOT_MODIFIED);
    for (path, kind, bytes) in [
        ("assets/js/a%20b+c.js", Some("text/javascript"), &b"x()"[..]),
        ("FONT.WOFF2", Some("font/woff2"), b"wOF2"),
        ("LICENSE", None, b"GPL"),
    ] {
        let response = get(&format!("/wp-content/themes/classic/{path}"), None)
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        let given = response.headers().get(header::CONTENT_TYPE).cloned();
        assert_eq!(given.as_ref().map(|k| k.to_str().unwrap()), kind, "{path}");
        assert_eq!(&body(response).await[..], bytes, "{path}");
    }
    for refused in [
        "classic/index.php",
        "classic/old.phtml",
        "classic/.env",
        "classic/out/secret.css",
        "classic/assets/..%2F..%2Fextension.wasm",
        "classic/extension.wasm",
        "classic/assets",
        "classic/missing.css",
        "classic/%FF.css",
        "bare/style.css",
        "..%2Fclassic/style.css",
        "classic",
    ] {
        let response = get(&format!("/wp-content/themes/{refused}"), None)
            .await
            .unwrap();
        let served = body(response).await;
        for secret in [&b"<?php"[..], b"secret", b"\0asm"] {
            let leaked = served.windows(secret.len()).any(|w| w == secret);
            assert!(!leaked, "{refused}");
        }
    }
    let plain = crate::tests::oracle_site().await;
    let path = "/wp-content/themes/classic/style.css";
    assert!(installed_theme_file(&plain, path, &HeaderMap::new(), 0).is_none());
}

async fn body(response: axum::response::Response) -> axum::body::Bytes {
    axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap()
}

const JQUERY: &str = "/wp-includes/js/jquery/jquery.min.js";

/// The fixture's site whose own address is under `/blog`, though the
/// database's is not.
async fn blog() -> Arc<Site> {
    let mut site = Arc::into_inner(crate::tests::site_at(None, None).await).unwrap();
    let address = b"http://example.test/blog".to_vec();
    Arc::make_mut(&mut site.options).insert("siteurl".into(), address);
    Arc::new(site)
}

async fn answer(
    statics: &Statics,
    method: &Method,
    path: &str,
) -> Option<axum::response::Response> {
    statics.answer(method, path, &HeaderMap::new()).await
}

fn kept(statics: &Statics) -> (String, std::time::Instant) {
    let kept = statics.folder.lock().unwrap();
    (kept.0.to_string(), kept.1)
}

/// A file is found below the folder the site's address names, and only
/// there, for a GET or a HEAD.
#[tokio::test(flavor = "multi_thread")]
async fn static_files_are_sent_below_the_sites_folder() {
    let statics = Statics::new(blog().await, FOLDER_TTL);
    assert_eq!(kept(&statics).0, "/blog");
    let inside = format!("/blog{JQUERY}");
    for method in [Method::GET, Method::HEAD] {
        let found = answer(&statics, &method, &inside).await.unwrap();
        assert_eq!(found.status(), StatusCode::OK, "{method}");
    }
    for tree in [
        "/blog/wp-content/themes/twentytwentyfive/style.css",
        "/blog/hs-admin/images/hyscribe-mark.svg",
    ] {
        let found = answer(&statics, &Method::GET, tree).await.unwrap();
        assert_eq!(found.status(), StatusCode::OK, "{tree}");
    }
    assert!(answer(&statics, &Method::GET, JQUERY).await.is_none());
    assert!(
        answer(&statics, &Method::GET, "/blog/hello/")
            .await
            .is_none()
    );
    assert!(answer(&statics, &Method::GET, "/hello/").await.is_none());
    assert!(answer(&statics, &Method::POST, &inside).await.is_none());
    assert!(answer(&statics, &Method::PUT, &inside).await.is_none());
    // A request with a body goes the long way, as does one for a screen's
    // `.php` name, which the page's route redirects.
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_LENGTH, "1".parse().unwrap());
    assert!(
        statics
            .answer(&Method::GET, &inside, &headers)
            .await
            .is_none()
    );
    let mut headers = HeaderMap::new();
    headers.insert(header::TRANSFER_ENCODING, "chunked".parse().unwrap());
    assert!(
        statics
            .answer(&Method::GET, &inside, &headers)
            .await
            .is_none()
    );
    let screen = "/blog/hs-admin/images/hyscribe-mark.svg.php";
    assert!(answer(&statics, &Method::GET, screen).await.is_none());
    // The folder is kept until its time is up.
    assert_eq!(kept(&statics).0, "/blog");
}

/// A request that finds the folder stale reads the site again, once; one
/// that comes while it does, or after the database failed, goes on with
/// the folder it had.
#[tokio::test(flavor = "multi_thread")]
async fn the_folder_is_read_again_when_it_is_stale() {
    let statics = Statics::new(blog().await, Duration::ZERO);
    let (_, before) = kept(&statics);
    assert_eq!(&*statics.folder().await, "");
    let (folder, after) = kept(&statics);
    assert_eq!(folder, "");
    assert!(after > before);
    assert!(!statics.asking.load(std::sync::atomic::Ordering::Acquire));
    let found = answer(&statics, &Method::GET, JQUERY).await;
    assert_eq!(found.unwrap().status(), StatusCode::OK);
    // Another request is asking: this one does not.
    let busy = Statics::new(blog().await, Duration::ZERO);
    busy.asking
        .store(true, std::sync::atomic::Ordering::Release);
    let (_, before) = kept(&busy);
    assert_eq!(&*busy.folder().await, "/blog");
    assert_eq!(kept(&busy).1, before);
    assert!(busy.asking.load(std::sync::atomic::Ordering::Acquire));
    // The database does not answer: the folder stays, and the next try waits.
    let mut config = crate::tests::fixture_config();
    config.prefix = hyscribe_config::Prefix::new("missing_").unwrap();
    let db = crate::Db::connect(&config).await.unwrap();
    let mut site = Arc::into_inner(blog().await).unwrap();
    site.db = db;
    let lost = Statics::new(Arc::new(site), Duration::ZERO);
    let (_, before) = kept(&lost);
    assert_eq!(&*lost.folder().await, "/blog");
    let (folder, after) = kept(&lost);
    assert_eq!(folder, "/blog");
    assert!(after > before);
    assert!(!lost.asking.load(std::sync::atomic::Ordering::Acquire));
}

/// A refresh dropped half way (a client that left) does not stop the next.
#[tokio::test(flavor = "multi_thread")]
async fn a_dropped_refresh_lets_the_next_one_run() {
    let statics = Statics::new(blog().await, Duration::ZERO);
    // A read that never answers: the first poll sets the flag and waits.
    let held = std::sync::atomic::AtomicBool::new(false);
    let refresh = statics.folder_from(|| {
        let flag = statics.asking.load(std::sync::atomic::Ordering::Acquire);
        held.store(flag, std::sync::atomic::Ordering::Release);
        std::future::pending()
    });
    let polled = tokio::time::timeout(Duration::from_millis(50), refresh).await;
    assert!(polled.is_err());
    assert!(held.load(std::sync::atomic::Ordering::Acquire));
    assert!(!statics.asking.load(std::sync::atomic::Ordering::Acquire));
    assert_eq!(&*statics.folder().await, "");
}

/// A file with a body to read is sent by the page's route, as it was.
#[tokio::test(flavor = "multi_thread")]
async fn a_static_request_with_a_body_is_still_answered() {
    let site = crate::tests::oracle_site().await;
    let plain = Request::builder().uri(JQUERY);
    let plain = plain.body(Body::empty()).unwrap();
    let plain = crate::router(Arc::clone(&site))
        .oneshot(plain)
        .await
        .unwrap();
    let with = Request::builder()
        .uri(JQUERY)
        .header(header::CONTENT_LENGTH, "1");
    let with = with.body(Body::from("x")).unwrap();
    let with = crate::router(site).oneshot(with).await.unwrap();
    assert_eq!(with.status(), StatusCode::OK);
    assert_eq!(with.headers(), plain.headers());
    assert_eq!(body(with).await, body(plain).await);
}

/// An upload's `.php` name is the page's route's to answer, which sends it
/// as a download.
#[tokio::test(flavor = "multi_thread")]
async fn an_upload_named_php_goes_the_long_way() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("run.php"), b"<?php").unwrap();
    let uploads = crate::Uploads::new(dir.path().into(), 1 << 20, Default::default());
    let site = Arc::into_inner(crate::tests::oracle_site().await).unwrap();
    let statics = Statics::new(Arc::new(site.with_uploads(uploads)), FOLDER_TTL);
    let path = "/wp-content/uploads/run.php";
    assert!(answer(&statics, &Method::GET, path).await.is_none());
}

/// An upload is read from the disk for each request: a file replaced or
/// deleted is never sent as it was.
#[tokio::test(flavor = "multi_thread")]
async fn uploads_are_never_sent_from_an_old_copy() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = crate::Uploads::new(dir.path().into(), 1 << 20, Default::default());
    let site = Arc::into_inner(crate::tests::oracle_site().await).unwrap();
    let site = Arc::new(site.with_uploads(uploads));
    let file = dir.path().join("a.txt");
    let path = "/wp-content/uploads/a.txt";
    let get = || {
        let request = Request::builder().uri(path).body(Body::empty()).unwrap();
        crate::router(Arc::clone(&site)).oneshot(request)
    };
    assert_eq!(get().await.unwrap().status(), StatusCode::NOT_FOUND);
    std::fs::write(&file, b"first").unwrap();
    let first = get().await.unwrap();
    let tag = first.headers()[header::ETAG].clone();
    assert_eq!(&body(first).await[..], b"first");
    std::fs::write(&file, b"second one").unwrap();
    let second = get().await.unwrap();
    assert_ne!(second.headers()[header::ETAG], tag);
    assert_eq!(&body(second).await[..], b"second one");
    std::fs::remove_file(&file).unwrap();
    assert_eq!(get().await.unwrap().status(), StatusCode::NOT_FOUND);
}

/// An embedded file's headers are made once, and a request with no
/// preconditions gets what the general route would send.
#[test]
fn embedded_files_are_prepared_once() {
    let first = prepared("wp-includes/js/jquery/jquery.min.js").unwrap();
    let again = prepared("wp-includes/js/jquery/jquery.min.js").unwrap();
    assert!(std::ptr::eq(first, again));
    assert!(prepared("wp-includes/js/nope.js").is_none());
    assert!(
        !PREPARED
            .read()
            .unwrap()
            .contains_key("wp-includes/js/nope.js")
    );
    let general = |file: &Prepared| {
        let (kind, bytes) = (file.content_type, file.bytes);
        let tag = file.etag.clone();
        conditional(&HeaderMap::new(), (kind, bytes), (file.modified, tag), 0)
    };
    for path in [
        "wp-includes/js/jquery/jquery.min.js",
        "hs-admin/images/hyscribe-mark.svg",
        "hs-admin/css/colors/coffee/colors.min.css",
    ] {
        let file = prepared(path).unwrap();
        let sent = file.respond(&HeaderMap::new(), 0);
        let expected = general(file);
        assert_eq!(sent.status(), StatusCode::OK, "{path}");
        let names = |response: &axum::response::Response| {
            response
                .headers()
                .iter()
                .map(|(n, v)| (n.clone(), v.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&sent), names(&expected), "{path}");
    }
    // A file of no known type has none sent.
    let bare = Prepared::new("", b"x", (None, "\"t\"".into()));
    let sent = bare.respond(&HeaderMap::new(), 0);
    assert!(!sent.headers().contains_key(header::CONTENT_TYPE));
    assert!(!sent.headers().contains_key(header::LAST_MODIFIED));
    assert_eq!(sent.headers()[header::ETAG], "\"t\"");
    let general = general(&bare);
    assert_eq!(sent.headers().len(), general.headers().len());
}
