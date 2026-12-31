// SPDX-License-Identifier: AGPL-3.0-or-later

//! The files of a request the test extension keeps in the uploads folder
//! (the SDK's `uploads::handle_upload` and `media_handle_upload`) against
//! PHP's `wp_handle_upload()` and `media_handle_upload()`
//! (`reference/upload-api/golden.sh`), and every refusal: a permission the
//! manifest or the user lacks, a name no upload of the request has, the
//! bounds of a request, the media library's own checks.

use std::sync::Arc;

use axum::http::{Request, header};
use hyscribe_config::{Database, Mode};
use tower::ServiceExt;

use super::*;
use crate::Site;
use crate::admin::tests::{SAVES, page_of, session_nonce};

/// The install with the test extension, built from `manifest`, active, and
/// user 1's cookies.
async fn active(
    dir: &Path,
    manifest: &str,
) -> (Arc<Site>, String, tempfile::TempDir, Database, Writer) {
    let config = Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    hyscribe_db::cache::flush(&config);
    let writer = Writer::open(&config, Mode::Primary).await.unwrap();
    let (site, cookies, plugins) =
        served_with(hyscribe_testkit::saves::name(), writer, dir, manifest).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let writer = Writer::open(&config, Mode::Primary).await.unwrap().unwrap();
    (site, cookies, plugins, config, writer)
}

/// `ext_hooks` set to `state`.
async fn hooks(writer: &Writer, state: &str) {
    let mut write = writer.begin().await.unwrap();
    let state = Value::String(state.as_bytes().to_vec());
    update_option(&mut write, "ext_hooks", &state, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
}

/// A form of boundary `B` with each of `parts`: a field, a file name, a
/// type and the bytes.
fn form(parts: &[(&str, &str, &str, &[u8])]) -> Vec<u8> {
    let mut body = Vec::new();
    for (field, name, kind, bytes) in parts {
        let head = format!(
            "--B\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{name}\"\r\nContent-Type: {kind}\r\n\r\n"
        );
        body.extend_from_slice(head.as_bytes());
        body.extend_from_slice(bytes);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(b"--B--\r\n");
    body
}

/// The multipart type of [`form`].
const KIND: &str = "multipart/form-data; boundary=B";

/// `body` posted to the front end of post 1 with `cookies`: the page's
/// body tag, which the extension adds the files it kept to.
async fn post(site: &Arc<Site>, cookies: &str, (kind, body): (&str, Vec<u8>)) -> String {
    let mut request = Request::builder()
        .method("POST")
        .uri("/?p=1")
        .header(header::HOST, "127.0.0.1:8081")
        .header(header::CONTENT_TYPE, kind)
        .header(header::USER_AGENT, "HyScribe-Test/1.0")
        .header(header::REFERER, "http://127.0.0.1:8081/?p=1")
        .extension(crate::Peer(std::net::Ipv4Addr::LOCALHOST.into()));
    if !cookies.is_empty() {
        request = request.header(header::COOKIE, cookies);
    }
    let request = request.body(axum::body::Body::from(body)).unwrap();
    let response = crate::live(Arc::clone(site)).oneshot(request).await;
    body_tag(&page_of(response.unwrap()).await)
}

/// What `reference/upload-api/golden.sh` recorded: each request's state,
/// content type, body and PHP's body tag.
fn php_keeps() -> Vec<[String; 4]> {
    let golden = include_str!("../../../../../tests/golden/extension-keeps.tsv");
    let unhex = |hex: &str| String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap();
    let rows = golden
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>());
    let rows = rows.map(|row| {
        let [state, kind, body, tag] = row[..] else {
            panic!("{row:?}")
        };
        [state.into(), unhex(kind), body.into(), unhex(tag)]
    });
    rows.collect()
}

/// The files below `dir`, as paths within it, sorted.
fn files_below(dir: &Path) -> Vec<String> {
    fn walk(root: &Path, dir: &Path, found: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(root, &path, found);
            } else {
                let relative = path.strip_prefix(root).unwrap();
                found.push(relative.to_string_lossy().into_owned());
            }
        }
    }
    let mut found = Vec::new();
    walk(dir, dir, &mut found);
    found.sort();
    found
}

/// The manifest without `[uploads] handle`, or with `names` in it.
fn handling(names: &str) -> String {
    let all = "handle = [\"users\", \"visitors\"]";
    assert!(MANIFEST.contains(all));
    MANIFEST.replace(all, names)
}

/// A visitor's files are kept as PHP keeps them: the same arrays, URLs,
/// types, names numbered past those taken, attachments, metadata and
/// errors, and no file the media library refuses is left in the folder.
#[tokio::test(flavor = "multi_thread")]
async fn files_of_a_request_are_kept_as_php_keeps_them() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _, _plugins, _, writer) = active(dir.path(), MANIFEST).await;
    let mut posted = 0;
    for [state, kind, body, tag] in php_keeps() {
        hooks(&writer, &state).await;
        let body = hyscribe_testkit::unhex(&body);
        assert_eq!(post(&site, "", (&kind, body)).await, tag, "{state}");
        posted += 1;
    }
    assert_eq!(posted, 7);
    let files = files_below(&dir.path().join("uploads"));
    let named = |name: &str| files.iter().any(|file| file.ends_with(name));
    for name in [
        "/notes.txt",
        "/notes-1.txt",
        "/notes-2.txt",
        "/other.txt",
        "/tiny.png",
        "ext_uploads/notes.txt",
    ] {
        assert!(named(name), "{name}: {files:?}");
    }
    // What the media library refuses is never kept.
    for name in ["shell.php", "empty.txt", "fake.png"] {
        assert!(!files.iter().any(|file| file.contains(name)), "{files:?}");
    }
}

/// A visitor's file is kept only where the manifest names visitors; users
/// who may upload are the other permission, and no `handle` keeps nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_visitor_s_files_need_a_permission_of_their_own() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let notes = form(&[("file-1", "notes.txt", "text/plain", b"Plain notes.")]);
    let (site, cookies, _plugins, _, writer) =
        active(dir.path(), &handling("handle = [\"users\"]")).await;
    hooks(&writer, "keep").await;
    // A visitor is refused, and nothing is written.
    let tag = post(&site, "", (KIND, notes.clone())).await;
    assert!(tag.contains("may not upload files"), "{tag}");
    assert!(files_below(&dir.path().join("uploads")).is_empty());
    // The administrator may upload files, so the users' permission serves.
    let tag = post(&site, &cookies, (KIND, notes.clone())).await;
    assert!(tag.contains("notes.txt"), "{tag}");
    assert!(!tag.contains("Denied"), "{tag}");
    // An attachment's parent is one the user may edit: not a visitor's,
    // the administrator's.
    hooks(&writer, "keep-parent").await;
    let tag = post(&site, "", (KIND, notes.clone())).await;
    assert!(tag.contains("may not upload files"), "{tag}");
    let tag = post(&site, &cookies, (KIND, notes.clone())).await;
    assert!(tag.contains("media %base%/"), "{tag}");
    drop((site, writer, _plugins));

    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins, _, writer) =
        active(dir.path(), &handling("handle = [\"visitors\"]")).await;
    hooks(&writer, "keep-parent").await;
    // Visitors may upload, but none edits a post.
    let tag = post(&site, "", (KIND, notes.clone())).await;
    assert!(tag.contains("is not one the user may edit"), "{tag}");
    let tag = post(&site, &cookies, (KIND, notes.clone())).await;
    assert!(tag.contains("media %base%/"), "{tag}");
    drop((site, writer, _plugins));

    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins, _, writer) = active(dir.path(), &handling("handle = []")).await;
    hooks(&writer, "keep").await;
    for cookies in ["", cookies.as_str()] {
        let tag = post(&site, cookies, (KIND, notes.clone())).await;
        assert!(tag.contains("files of a request are not kept"), "{tag}");
    }
    hooks(&writer, "keep-media").await;
    let tag = post(&site, "", (KIND, notes)).await;
    assert!(tag.contains("files of a request are not kept"), "{tag}");
    assert!(files_below(&dir.path().join("uploads")).is_empty());
}

/// A name no upload of the request has is PHP's `Specified file failed
/// upload test.`, a file over `UPLOAD_MAX_SIZE` has no name to keep, and a
/// request keeps at most ten files.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_keeps_only_its_own_files_within_bounds() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _, _plugins, _, writer) = active(dir.path(), MANIFEST).await;
    let notes: &[u8] = b"Plain notes.";
    hooks(&writer, "keep-forged").await;
    let form_of = form(&[("file-1", "notes.txt", "text/plain", notes)]);
    let tag = post(&site, "", (KIND, form_of)).await;
    let failed = "error Specified file failed upload test.";
    assert_eq!(tag.matches(failed).count(), 2, "{tag}");
    assert!(files_below(&dir.path().join("uploads")).is_empty());
    // Over the limit of 2 MiB the file arrives with an error and no name.
    hooks(&writer, "keep").await;
    let big = vec![b'a'; (2 << 20) + 1];
    let form_of = form(&[("file-1", "big.txt", "text/plain", &big)]);
    let tag = post(&site, "", (KIND, form_of)).await;
    assert!(tag.contains("ext-kept-\""), "{tag}");
    // Ten files are kept, and the eleventh is refused, in the media
    // library's too.
    let names: Vec<String> = (1..=11).map(|n| format!("f{n}.txt")).collect();
    let fields: Vec<String> = (1..=11).map(|n| format!("file-{n}")).collect();
    let parts: Vec<(&str, &str, &str, &[u8])> = fields
        .iter()
        .zip(&names)
        .map(|(field, name)| (field.as_str(), name.as_str(), "text/plain", notes))
        .collect();
    let tag = post(&site, "", (KIND, form(&parts))).await;
    assert_eq!(tag.matches("text/plain").count(), 10, "{tag}");
    assert_eq!(
        tag.matches("a request keeps at most 10 files and 16 MiB of them")
            .count(),
        1,
        "{tag}"
    );
    let files = files_below(&dir.path().join("uploads"));
    assert_eq!(files.len(), 10, "{files:?}");
}

/// A request keeps at most 16 MiB of files where the limit of a file is
/// less than 8, counted as they are asked for, and a refused file leaves
/// nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_keeps_at_most_so_many_bytes() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _, _plugins, _, writer) = active(dir.path(), MANIFEST).await;
    hooks(&writer, "keep-repeat").await;
    // Nine keeps of a file at its limit: eight reach 16 MiB, the ninth is over.
    // Text of more than 1 MiB is not recognised, a PDF of any size is.
    let mut big = b"%PDF-1.4\n".to_vec();
    big.resize(2 << 20, b'a');
    let body = form(&[("file-1", "big.pdf", "application/pdf", &big)]);
    let tag = post(&site, "", (KIND, body)).await;
    assert_eq!(tag.matches("application/pdf").count(), 8, "{tag}");
    assert_eq!(
        tag.matches("a request keeps at most 10 files and 16 MiB of them")
            .count(),
        1,
        "{tag}"
    );
    assert_eq!(files_below(&dir.path().join("uploads")).len(), 8);
}

/// A request that keeps exactly the most bytes allowed keeps them all: eight
/// files of the 2 MiB a file may be make 16 MiB, and the ninth is refused.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_keeps_exactly_the_most_bytes() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _, _plugins, _, writer) = active(dir.path(), MANIFEST).await;
    hooks(&writer, "keep-repeat").await;
    let mut whole = b"%PDF-1.4\n".to_vec();
    whole.resize(2 << 20, b'a');
    let body = form(&[("file-1", "whole.pdf", "application/pdf", &whole)]);
    let tag = post(&site, "", (KIND, body)).await;
    assert_eq!(tag.matches("application/pdf").count(), 8, "{tag}");
    assert_eq!(
        tag.matches("a request keeps at most 10 files and 16 MiB of them")
            .count(),
        1,
        "{tag}"
    );
    assert_eq!(files_below(&dir.path().join("uploads")).len(), 8);
}

/// A visitor keeps no type that runs or needs `unfiltered_html` or
/// `unfiltered_upload`: the media library's own refusal.
#[tokio::test(flavor = "multi_thread")]
async fn a_visitor_keeps_no_html_script_or_svg() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _, _plugins, _, writer) = active(dir.path(), MANIFEST).await;
    let files: [(&str, &str, &[u8]); 4] = [
        ("page.html", "text/html", b"<p>a</p>"),
        ("page.htm", "text/html", b"<p>a</p>"),
        ("run.js", "application/javascript", b"alert(1)"),
        (
            "pic.svg",
            "image/svg+xml",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
        ),
    ];
    for state in ["keep", "keep-media"] {
        hooks(&writer, state).await;
        for (name, kind, bytes) in files {
            let body = form(&[("file-1", name, kind, bytes)]);
            let tag = post(&site, "", (KIND, body)).await;
            assert!(tag.contains("error "), "{state} {name}: {tag}");
            assert!(!tag.contains(name), "{state} {name}: {tag}");
        }
    }
    assert!(files_below(&dir.path().join("uploads")).is_empty());
}

/// A route that takes no upload sees the type a form with a file was sent as.
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_s_route_sees_the_type_of_a_form_with_a_file() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _, _plugins, _, _) = active(dir.path(), MANIFEST).await;
    let request = Request::builder()
        .method("POST")
        .uri("/?rest_route=/ext-batch/v1/plain")
        .header(header::HOST, "127.0.0.1:8081")
        .header(header::CONTENT_TYPE, KIND)
        .extension(crate::Peer(std::net::Ipv4Addr::LOCALHOST.into()));
    let body = form(&[("a", "a.txt", "text/plain", b"x")]);
    let request = request.body(axum::body::Body::from(body)).unwrap();
    let response = crate::live(site).oneshot(request).await.unwrap();
    let answer = page_of(response).await;
    assert!(answer.contains(r"multipart\/form-data"), "{answer}");
}
