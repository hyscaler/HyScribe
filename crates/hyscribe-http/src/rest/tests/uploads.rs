// SPDX-License-Identifier: AGPL-3.0-or-later

//! The upload routes' golden, `uploads.tsv` of
//! `reference/upload-routes/golden.sh`: each case of its `cases.list` sent
//! over HTTP as a visitor and each role to `wordpress_saves` with a writer
//! and an uploads folder of PHP's 2 MB limit, the answer, its headers, the
//! files written and the new attachments' rows matched to PHP's, nothing
//! written outside the folder, the database and the folder put back after
//! a case that writes. What is not ported (see [`UNPORTED`]) answers 501
//! once the checks before it pass.

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use hyscribe_render::date::{Zone, format_unix};
use hyscribe_testkit::unhex;
use sqlx::Connection as _;

use super::writes::{fresh, now_masked, planned, saves_site, uploading};
use super::*;
#[cfg(unix)]
use crate::Uploads;

/// The identities of the golden: who, login and user ID.
const WHO: [(&str, &str, u64); 6] = [
    ("visitor", "", 0),
    ("administrator", "admin", 1),
    ("editor", "editor", 701),
    ("author", "author", 702),
    ("contributor", "contributor", 703),
    ("subscriber", "subscriber", 704),
];

/// The cases that answer 501 once the checks before them pass: audio and
/// video getID3 reads in ways not ported, bytes libmagic gives no type, and
/// a Word file named as a ZIP, where libmagic may give either.
const UNPORTED: [&str; 4] = [
    "random.bin:random.mp3",
    "sample.docx:sample.zip",
    "clip.avi",
    "clip.flv",
];

/// The files `golden.sh` makes, by name.
fn made(name: &str) -> Option<Vec<u8>> {
    Some(match name {
        "evil.php" => b"<?php echo \"ran\";\n".to_vec(),
        "page.html" => b"<html><body><script>alert(1)</script></body></html>\n".to_vec(),
        "doctype.html" => {
            b"<!DOCTYPE html>\n<html lang=\"en\"><head><title>t</title></head><body><p>hi</p></body></html>\n"
                .to_vec()
        }
        "lead.html" => b"\n  <HTML><BODY>Upper</BODY></HTML>\n".to_vec(),
        "app.js" => b"console.log( 1 );\n".to_vec(),
        "node.js" => b"#!/usr/bin/env node\nconsole.log( 1 );\n".to_vec(),
        "notes.txt" => b"Plain notes.\n".to_vec(),
        "fake.jpg" => b"Not a picture at all.\n".to_vec(),
        "empty.jpg" => Vec::new(),
        "over.jpg" => vec![0; 2_101_248],
        "ftyp-size4.jpg" => b"\0\0\0\x04ftyp\0\0\0\0".to_vec(),
        "avif-short-box.jpg" => b"\0\0\0\x0Cftypavif\0\0\0\x04free".to_vec(),
        _ => return None,
    })
}

/// A file of the corpus, or one `golden.sh` makes.
pub(super) fn source(name: &str) -> Vec<u8> {
    let corpus = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../hyscribe-image/tests/corpus/"
    );
    made(name).unwrap_or_else(|| std::fs::read(format!("{corpus}{name}")).unwrap())
}

/// The type curl gives a form's file by its name.
pub(super) fn curl_type(name: &str) -> &'static str {
    let ext = name
        .rsplit_once('.')
        .map_or("", |(_, ext)| ext)
        .to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "txt" => "text/plain",
        "html" | "htm" => "text/html",
        _ => "application/octet-stream",
    }
}

/// A multipart form of `fields` with the file `name` of `kind` as `part`.
pub(super) fn multipart(
    (part, kind): (&str, &str),
    name: &[u8],
    bytes: &[u8],
    fields: &[(String, String)],
) -> Vec<u8> {
    let disposition =
        format!("--BOUNDARY\r\nContent-Disposition: form-data; name=\"{part}\"; filename=\"");
    let mut body = [disposition.as_bytes(), name].concat();
    body.extend_from_slice(format!("\"\r\nContent-Type: {kind}\r\n\r\n").as_bytes());
    body.extend_from_slice(bytes);
    for (key, value) in fields {
        let field = format!(
            "\r\n--BOUNDARY\r\nContent-Disposition: form-data; name=\"{key}\"\r\n\r\n{value}"
        );
        body.extend_from_slice(field.as_bytes());
    }
    body.extend_from_slice(b"\r\n--BOUNDARY--\r\n");
    body
}

/// The cookies of `login`, user `id`, logged in at `/hs-login`; their REST
/// and `media-form` nonces; and the nonces a response may carry: those two
/// and the next tick's, which a response embeds once that tick begins
/// while the ones sent still verify.
pub(super) async fn logged_in(site: &Arc<Site>, login: &str, user: u64) -> Login {
    let request = axum::http::Request::builder()
        .method("POST")
        .uri("/hs-login")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    let form = format!("log={login}&pwd=reference-only-password");
    let response = send(site, request, &form).await;
    let cookies: Vec<String> = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|cookie| {
            cookie
                .to_str()
                .unwrap()
                .split(';')
                .next()
                .unwrap()
                .to_string()
        })
        .collect();
    let logged_in = cookies
        .iter()
        .find(|c| c.starts_with("hyscribe_logged_in_"))
        .unwrap();
    let value = urldecode(logged_in.split_once('=').unwrap().1.as_bytes());
    let token = parse_auth_cookie(&value).unwrap().token.to_vec();
    let (site, handle) = (Arc::clone(site), Handle::current());
    let (nonces, masks) = tokio::task::spawn_blocking(move || {
        let pair = |at: i64| {
            let mut reads = LoginReads::new(&site, handle.clone(), at);
            reads.act_as(user, token.clone());
            (reads.nonce("wp_rest"), reads.nonce("media-form"))
        };
        let (current, next) = (pair(now()), pair(now() + 43_200));
        let mut masks = vec![current.0.clone(), current.1.clone(), next.0, next.1];
        masks.dedup();
        (current, masks)
    })
    .await
    .unwrap();
    (cookies.join("; "), nonces, masks)
}

/// `body` with what follows each `key`, as long as `span` reads it, as
/// `with`.
fn after(body: &str, key: &str, span: impl Fn(&str) -> usize, with: &str) -> String {
    let mut out = String::new();
    let mut rest = body;
    while let Some(at) = rest.find(key) {
        let (head, tail) = rest.split_at(at + key.len());
        out.push_str(head);
        let len = span(tail);
        if len > 0 {
            out.push_str(with);
        }
        rest = tail.get(len..).unwrap();
    }
    out + rest
}

/// The length of `n` hexadecimal digits at the start of `text`, else 0.
fn hex(text: &str, n: usize) -> usize {
    let found = text
        .get(..n)
        .is_some_and(|h| h.bytes().all(|b| b.is_ascii_hexdigit()));
    if found { n } else { 0 }
}

/// `body` masked as `reference/upload-routes/mask.php` masks PHP's, each of
/// `nonces` as `%nonce%`.
fn masked(body: &str, (start, end): (i64, i64), nonces: &[String]) -> String {
    let mut body = body.to_string();
    for nonce in nonces.iter().filter(|nonce| !nonce.is_empty()) {
        body = body.replace(nonce.as_str(), "%nonce%");
    }
    for action in ["update", "delete", "edit"] {
        let key = format!("\"{action}\":\"");
        body = after(&body, &key, |tail| hex(tail, 10), "%nonce%");
    }
    for id in ["dismiss-", "error-description-"] {
        body = after(&body, id, |tail| hex(tail, 13), "%uniqid%");
    }
    let mut body = now_masked(&body, (start, end));
    for ms in start * 1000..=end * 1000 + 999 {
        body = body.replace(&ms.to_string(), "%nowms%");
    }
    let body = body.replace(&format_unix("F j, Y", start, Zone::Utc), "%today%");
    let (year, month) = (
        format_unix("Y", start, Zone::Utc),
        format_unix("m", start, Zone::Utc),
    );
    let month = |slash: &str| format!("{year}{slash}{month}{slash}");
    let body = body
        .replace(&month("\\/"), "%ym%\\/")
        .replace(&month("/"), "%ym%/");
    let digits = |tail: &str| tail.bytes().take_while(u8::is_ascii_digit).count();
    let body = after(&body, "\"filesize\":", digits, "%filesize%");
    let body = after(&body, "\"filesizeInBytes\":", digits, "%filesize%");
    let quoted = |tail: &str| tail.find('"').unwrap_or_default();
    after(&body, "\"filesizeHumanReadable\":\"", quoted, "%filesize%")
}

/// PHP's answer under hs-admin's paths.
fn hs_paths(php: &str) -> String {
    let php = php
        .replace("\\/wp-admin\\/post.php?", "\\/hs-admin\\/post?")
        .replace("\\/wp-admin\\/profile.php", "\\/hs-admin\\/profile")
        .replace("\\/wp-admin\\/user-edit.php?", "\\/hs-admin\\/user-edit?")
        .replace("/wp-admin/upload.php", "/hs-admin/upload")
        .replace("/wp-admin/post.php?", "/hs-admin/post?")
        .replace(
            "%2Fwp-admin%2Fasync-upload.php",
            "%2Fhs-admin%2Fasync-upload",
        )
        .replace("%2Fwp-admin%2Fmedia-new.php", "%2Fhs-admin%2Fmedia-new");
    match php.starts_with("<!DOCTYPE") {
        true => hyscribe_testkit::hs_admin_page(&php),
        false => php.replace("/wp-login.php", "/hs-login"),
    }
}

/// The files under `dir`, by their path within it, sorted.
fn files(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let relative = path.strip_prefix(dir).unwrap();
                found.push(relative.to_string_lossy().into_owned());
            }
        }
    }
    found.sort();
    found
}

/// `wordpress_saves` as the golden was recorded over: [`fresh`], and
/// `reference/upload-routes/state.sql`.
pub(super) async fn reset() {
    fresh().await;
    run(include_str!(
        "../../../../../reference/upload-routes/state.sql"
    ))
    .await;
}

/// A logged in user's cookies, nonces, and the nonces a response may carry.
pub(super) type Login = (String, (String, String), Vec<String>);

/// The request a line of `cases.list` makes, by `login` or a visitor.
fn request(line: &str, login: Option<&Login>) -> axum::http::Request<Body> {
    let case: Vec<&str> = line.split('\t').collect();
    let (method, target, flags) = (case[0], case[1], case[2]);
    let (src, sent) = case[3].split_once(':').unwrap_or((case[3], case[3]));
    let flag = |name: &str| flags.split(',').any(|f| f == name);
    let name = match flag("crafted") {
        true => urldecode(sent.as_bytes()),
        false => sent.as_bytes().to_vec(),
    };
    let mut fields: Vec<(String, String)> = match case[4] {
        "-" => Vec::new(),
        given => given
            .split('&')
            .map(|pair| {
                let (key, value) = pair.split_once('=').unwrap();
                let value = urldecode(value.as_bytes());
                (key.to_string(), String::from_utf8(value).unwrap())
            })
            .collect(),
    };
    if flag("wrongnonce") {
        fields.push(("_wpnonce".into(), "0123456789".into()));
    } else if let Some((_, (_, form), _)) = login.filter(|_| flag("nonce")) {
        fields.push(("_wpnonce".into(), form.clone()));
    }
    let target = target
        .replace("/wp-admin/async-upload.php", "/hs-admin/async-upload")
        .replace("/wp-admin/media-new.php", "/hs-admin/media-new");
    let mut request = axum::http::Request::builder()
        .method(method)
        .header(header::HOST, "127.0.0.1:8081");
    if let Some((cookies, (rest, _), _)) = login {
        request = request.header(header::COOKIE, cookies);
        if target.contains("rest_route") {
            request = request.header("x-wp-nonce", rest);
        }
    }
    let bytes = if src == "-" { Vec::new() } else { source(src) };
    let (uri, body) = if flag("raw") {
        let query: Vec<String> = fields
            .iter()
            .map(|(key, value)| {
                let value = hyscribe_phpser::urlencode(value.as_bytes());
                format!("{key}={}", String::from_utf8(value).unwrap())
            })
            .collect();
        let kind = flags.split(',').find_map(|f| f.strip_prefix("type="));
        if let Some(kind) = kind.filter(|_| !flag("notype")) {
            request = request.header(header::CONTENT_TYPE, kind);
        }
        if flag("baddisposition") {
            request = request.header(header::CONTENT_DISPOSITION, "attachment");
        } else if !flag("nodisposition") {
            let disposition = [&b"attachment; filename="[..], &name].concat();
            let disposition = axum::http::HeaderValue::from_bytes(&disposition).unwrap();
            request = request.header(header::CONTENT_DISPOSITION, disposition);
        }
        if flag("md5") {
            request = request.header("content-md5", "0");
        }
        let uri = match query.is_empty() {
            true => target.clone(),
            false => format!("{target}&{}", query.join("&")),
        };
        (uri, bytes)
    } else {
        let part = flags.split(',').find_map(|f| f.strip_prefix("part="));
        let part = part.unwrap_or(if flag("restfile") {
            "file"
        } else {
            "async-upload"
        });
        let kind = flags.split(',').find_map(|f| f.strip_prefix("kind="));
        let kind = kind.unwrap_or_else(|| curl_type(sent));
        let form = "multipart/form-data; boundary=BOUNDARY";
        if src == "-" {
            // Fields only, as the golden sends them: no file part.
            let pairs: Vec<String> = fields
                .iter()
                .map(|(key, value)| {
                    let value = hyscribe_phpser::urlencode(value.as_bytes());
                    format!("{key}={}", String::from_utf8(value).unwrap())
                })
                .collect();
            request = request.header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
            return request
                .uri(target)
                .body(Body::from(pairs.join("&")))
                .unwrap();
        }
        request = request.header(header::CONTENT_TYPE, form);
        (
            target.clone(),
            multipart((part, kind), &name, &bytes, &fields),
        )
    };
    request.uri(uri).body(Body::from(body)).unwrap()
}

/// The lines of a cases list.
fn cases_of(list: &'static str) -> Vec<&'static str> {
    list.lines().filter(|line| !line.starts_with('#')).collect()
}

/// The cases of `cases.list`.
fn cases() -> Vec<&'static str> {
    cases_of(include_str!(
        "../../../../../reference/upload-routes/cases.list"
    ))
}

/// The users of the golden logged in, by who they are.
pub(super) async fn logins(site: &Arc<Site>) -> Vec<(&'static str, Login)> {
    let mut logins = Vec::new();
    for (who, login, id) in WHO.iter().skip(1) {
        logins.push((*who, logged_in(site, login, *id).await));
    }
    logins
}

/// Empties the uploads folder.
pub(super) fn emptied(uploads: &Path) {
    for entry in std::fs::read_dir(uploads).unwrap() {
        std::fs::remove_dir_all(entry.unwrap().path()).unwrap();
    }
}

/// The attachments a case added: title, GUID and `_wp_attached_file`, a
/// tab between them and a line each, as the golden keeps them.
async fn added(month: &str, fields: bool) -> Vec<u8> {
    let more = match fields {
        true => {
            ", p.post_status, p.post_name, p.post_author, p.post_parent, p.comment_status, \
             p.ping_status, EXISTS(SELECT 1 FROM wp_postmeta WHERE post_id = p.ID \
             AND meta_key = '_wp_attachment_metadata'), \
             IFNULL((SELECT GROUP_CONCAT(meta_key, '=', meta_value ORDER BY meta_id SEPARATOR ' ') \
             FROM wp_postmeta WHERE post_id = p.ID \
             AND meta_key NOT IN ('_wp_attached_file', '_wp_attachment_metadata')), '')"
        }
        false => "",
    };
    let sql = format!(
        "SELECT CONCAT_WS(CHAR(9), p.post_title, p.guid, IFNULL(m.meta_value, ''){more}) \
        FROM wp_posts p LEFT JOIN wp_postmeta m ON m.post_id = p.ID AND m.meta_key = '_wp_attached_file' \
        WHERE p.ID > 900 AND p.post_type = 'attachment' ORDER BY p.ID"
    );
    let db = super::writes::saves();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let rows = sqlx::query_scalar::<_, Vec<u8>>(sqlx::AssertSqlSafe(sql))
        .fetch_all(&mut conn)
        .await;
    let rows = rows.unwrap().join(&b'\n');
    hyscribe_render::template::replace(&rows, month.as_bytes(), b"%ym%/")
}

#[tokio::test(flavor = "multi_thread")]
async fn upload_routes_match_php() {
    let golden = include_str!("../../../tests/golden/uploads.tsv");
    let counts = routes_match_php(golden, cases(), (true, Over::Plain)).await;
    assert_eq!(counts, (6 * 195 - 18, 18));
}

/// `uploads-unfiltered.tsv`: the same routes where PHP ran with
/// `DISALLOW_UNFILTERED_HTML` false, so the administrator and the editor
/// may upload HTML.
#[tokio::test(flavor = "multi_thread")]
async fn upload_routes_match_php_with_unfiltered_html_allowed() {
    let golden = include_str!("../../../tests/golden/uploads-unfiltered.tsv");
    let list = include_str!("../../../../../reference/upload-routes/cases-unfiltered.list");
    let cases = cases_of(list);
    let total = 6 * cases.len();
    assert_eq!(
        routes_match_php(golden, cases, (false, Over::Plain)).await,
        (total, 0)
    );
}

/// `uploads-fields.tsv`: uploads with the other fields `create_item()` takes,
/// with the test extension's meta registered for attachments.
#[tokio::test(flavor = "multi_thread")]
async fn uploads_take_the_other_fields_as_php_does() {
    let golden = include_str!("../../../tests/golden/uploads-fields.tsv");
    let list = include_str!("../../../../../reference/upload-routes/cases-fields.list");
    let cases = cases_of(list);
    let total = 6 * cases.len();
    let counts = routes_match_php(golden, cases, (true, Over::Fields)).await;
    assert_eq!(counts, (total, 0));
}

/// `uploads-unwritten.tsv`: an image whose medium size and `-scaled` copy
/// cannot be written is kept without them, on every way it is uploaded.
#[tokio::test(flavor = "multi_thread")]
async fn an_image_is_kept_without_the_sizes_that_fail_as_php_keeps_it() {
    let golden = include_str!("../../../tests/golden/uploads-unwritten.tsv");
    let list = include_str!("../../../../../reference/upload-routes/cases-unwritten.list");
    let cases = cases_of(list);
    let total = 6 * cases.len();
    let counts = routes_match_php(golden, cases, (true, Over::Unwritten)).await;
    assert_eq!(counts, (total, 0));
}

/// What a golden was recorded over, beside `state.sql`.
#[derive(Clone, Copy, PartialEq)]
enum Over {
    /// Nothing more.
    Plain,
    /// `state-fields.sql`, with the test extension running.
    Fields,
    /// `unwritten-sizes.php`.
    Unwritten,
}

/// Does as `unwritten-sizes.php` in the uploads folder it names.
struct Unwritten(std::path::PathBuf);

impl hyscribe_image::hooks::Hooks for Unwritten {}

impl crate::uploads::UploadHooks for Unwritten {
    fn add_attachment(&self, _: u64) {
        for file in files(&self.0) {
            let (stem, extension) = file.rsplit_once('.').unwrap();
            for suffix in ["-300x225", "-300x30", "-scaled"] {
                let taken = self.0.join(format!("{stem}{suffix}.{extension}"));
                std::fs::create_dir(taken).unwrap();
            }
        }
    }
}

/// Sends each case of `golden` as its identity, `(matched, unported)`,
/// `over` what it was recorded over.
async fn routes_match_php(
    golden: &str,
    cases: Vec<&'static str>,
    (disallow_unfiltered_html, over): (bool, Over),
) -> (usize, usize) {
    let fields = over == Over::Fields;
    let _saves = crate::admin::tests::SAVES.lock().await;
    let plugins = fields.then(crate::admin::saves::plugins::tests::approved);
    let reset = async || {
        reset().await;
        if fields {
            run(include_str!(
                "../../../../../reference/upload-routes/state-fields.sql"
            ))
            .await;
        }
    };
    reset().await;
    // The uploads folder two levels down, so a file written above it shows.
    let (sessions, above) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let uploads = above.path().join("content/uploads");
    std::fs::create_dir_all(&uploads).unwrap();
    // One runtime for every case: each site made anew would compile the
    // extensions again.
    let runtime = plugins
        .as_ref()
        .map(|plugins| Arc::new(hyscribe_ext::Runtime::new(plugins.path(), plugins.path())));
    let configured = |site: Arc<Site>| {
        let mut site = Arc::into_inner(site).unwrap();
        if over == Over::Unwritten {
            let limits = hyscribe_config::ImageLimits::default();
            let kept = crate::Uploads::new(uploads.clone(), 2 << 20, limits);
            site = site.with_uploads(kept.with_hooks(Arc::new(Unwritten(uploads.clone()))));
        }
        site.constants.disallow_unfiltered_html = disallow_unfiltered_html;
        Arc::new(match &runtime {
            Some(runtime) => site.with_shared_runtime(Arc::clone(runtime)),
            None => site,
        })
    };
    let mut site = configured(uploading(sessions.path(), &uploads).await);
    let logins = logins(&site).await;
    let (mut matched, mut unported) = (0, 0);
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let (who, n) = (f[0], f[1].parse::<usize>().unwrap());
        let case = cases[n - 1];
        let login = logins
            .iter()
            .find(|(name, _)| *name == who)
            .map(|(_, login)| login);
        let visitor = (
            String::new(),
            (String::new(), "%nonce%".to_string()),
            Vec::new(),
        );
        let nonces = &login.unwrap_or(&visitor).2;
        let start = now();
        let app = match fields {
            // The extensions run on the requests of the site served live.
            true => crate::live(Arc::clone(&site)),
            false => router(Arc::clone(&site)),
        };
        let response = app.oneshot(request(case, login)).await.unwrap();
        let end = now();
        let what = format!("{who} case {n}: {case}");
        let status = response.status();
        let written = files(&uploads);
        let inside: Vec<String> = written
            .iter()
            .map(|f| format!("content/uploads/{f}"))
            .collect();
        assert_eq!(files(above.path()), inside, "{who} case {n}: {case}");
        let sent = case.split('\t').nth(3).unwrap();
        let past_checks = matches!(who, "administrator" | "editor" | "author");
        if status == StatusCode::NOT_IMPLEMENTED && past_checks && f[2] != "501" {
            assert!(UNPORTED.contains(&sent), "{what}");
            assert_eq!(status, StatusCode::NOT_IMPLEMENTED, "{what}");
            assert!(written.is_empty(), "{what}");
            unported += 1;
            continue;
        }
        let month = format_unix("Y/m/", start, Zone::Utc);
        assert_eq!(status.as_u16().to_string(), f[2], "{what}");
        let mut php_headers: Vec<String> = String::from_utf8(unhex(f[3]))
            .unwrap()
            .lines()
            .map(hs_paths)
            .collect();
        php_headers.sort();
        let kept = |name: &str| {
            [
                "content-type",
                "location",
                "x-wp-upload-attachment-id",
                "x-redirect-by",
                "x-robots-tag",
                "cache-control",
                "expires",
            ]
            .contains(&name)
        };
        let mut ours: Vec<String> = response
            .headers()
            .iter()
            .filter(|(name, _)| kept(name.as_str()))
            .map(|(name, value)| format!("{name}: {}", value.to_str().unwrap()))
            .collect();
        ours.sort();
        assert_eq!(ours, php_headers, "{what}");
        let ours = masked(&body(response).await, (start, end), nonces);
        // PHP's failure message names the folder of the month the golden was
        // recorded in (December 2026), without the slash `%ym%` needs.
        let mut php = hs_paths(&String::from_utf8(unhex(f[4])).unwrap());
        for slash in ["\\/", "/"] {
            let folder = |ym: &str| format!("uploads{slash}{}.", ym.replace('/', slash));
            php = php.replace(&folder("2026/12"), &folder(month.trim_end_matches('/')));
        }
        let page = php.starts_with("<!DOCTYPE");
        let settled = |text: String| match page {
            true => hyscribe_testkit::settled_page(&text),
            false => text,
        };
        assert_eq!(settled(ours), settled(php), "{what}");
        let written: Vec<String> = written.iter().map(|f| f.replace(&month, "%ym%/")).collect();
        let php_files: Vec<&str> = f[5].split(' ').filter(|f| !f.is_empty()).collect();
        assert_eq!(written, php_files, "{what}");
        assert_eq!(added(&month, fields).await, unhex(f[6]), "{what}");
        matched += 1;
        let writes = status.is_success() || status.is_redirection();
        if writes && sent != "-" || !php_files.is_empty() {
            reset().await;
            emptied(&uploads);
            site = configured(uploading(sessions.path(), &uploads).await);
        }
    }
    (matched, unported)
}

/// An upload's plan is written by `rest::uploads`, never by `act()`.
#[tokio::test(flavor = "multi_thread")]
async fn upload_plans_are_never_acted() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    fresh().await;
    let dir = tempfile::tempdir().unwrap();
    let site = saves_site(dir.path()).await;
    let mut upload = planned(&site, "POST", "/?rest_route=/wp/v2/media", "{}").await;
    let ctx = crate::rest::writes::context(&site, &upload.plan, now());
    let writer = site.writer.as_ref().unwrap();
    let outbox = crate::mail::Outbox::new(std::sync::Arc::clone(&site.mailer));
    let outcome = crate::rest::writes::act(
        writer.begin().await,
        &upload.plan,
        (&ctx, &[], &[]),
        &outbox,
    )
    .await;
    assert!(matches!(outcome, Err(hyscribe_write::Error::Unported(_))));
    // Nor is an edit's, whose file is written first.
    let edit = hyscribe_rest::Edit {
        id: 1,
        modifiers: Vec::new(),
        title: None,
        caption: None,
        description: None,
        alt_text: None,
        post: None,
        file: String::new(),
        original: Default::default(),
        alt: Vec::new(),
        meta: hyscribe_phpser::Value::Null,
        root: 0,
    };
    upload.plan.write = hyscribe_rest::Write::Edit(Box::new(edit));
    let outcome = crate::rest::writes::act(
        writer.begin().await,
        &upload.plan,
        (&ctx, &[], &[]),
        &outbox,
    )
    .await;
    assert!(matches!(outcome, Err(hyscribe_write::Error::Unported(_))));
}

/// A GET has no `$_POST`: a form or an upload sent with it is not read, so
/// an invalid `per_page` in its body changes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn uploads_and_forms_are_read_from_posts_only() {
    let site = crate::tests::oracle_site().await;
    let multipart = multipart(
        ("file", "image/jpeg"),
        b"a.jpg",
        b"x",
        &[("per_page".into(), "0".into())],
    );
    for (route, kind, body) in [
        ("media", "multipart/form-data; boundary=BOUNDARY", multipart),
        (
            "posts",
            "application/x-www-form-urlencoded",
            b"per_page=0".to_vec(),
        ),
    ] {
        let request = axum::http::Request::builder()
            .uri(format!("/?rest_route=/wp/v2/{route}"))
            .header(header::CONTENT_TYPE, kind)
            .body(Body::from(body))
            .unwrap();
        let response = router(Arc::clone(&site)).oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{route}");
    }
}

/// Hooks that lock `0`, the folder of the month, once an attachment is
/// inserted, so its sizes cannot be written.
#[cfg(unix)]
pub(super) struct Locks(pub(super) std::path::PathBuf);

#[cfg(unix)]
impl hyscribe_image::hooks::Hooks for Locks {}

#[cfg(unix)]
impl crate::uploads::UploadHooks for Locks {
    fn add_attachment(&self, _id: u64) {
        std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o500)).unwrap();
    }
}

/// `sql` run on `wordpress_saves`.
pub(super) async fn run(sql: &str) {
    let db = super::writes::saves();
    let ran = hyscribe_testkit::writes::run_sql(&db, sql.to_string());
    ran.await.unwrap();
}

/// The status and body `site` answers the case `line` by `login`.
#[cfg(unix)]
async fn sent_case(site: &Arc<Site>, line: &str, login: &Login) -> (StatusCode, String) {
    let response = router(Arc::clone(site))
        .oneshot(request(line, Some(login)))
        .await
        .unwrap();
    (response.status(), body(response).await)
}

/// What the golden cannot show: the arguments not ported answer 501 and
/// write nothing; without a writer or an uploads folder an upload is
/// refused; a write that fails answers the error page and leaves no upload
/// without its attachment; sizes that fail are left out; and the author's
/// name is their nickname where their display name is empty.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn uploads_stop_short() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    reset().await;
    let (sessions, uploads) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let site = uploading(sessions.path(), uploads.path()).await;
    let logins = logins(&site).await;
    let admin = &logins[0].1;
    let async_upload = "POST\t/wp-admin/async-upload.php";
    let media_new = "POST\t/wp-admin/media-new.php";
    let rest = "POST\t/?rest_route=/wp/v2/media";
    for line in [
        format!(
            "{async_upload}\tform,nonce\tsmall.jpg\taction=upload-attachment&post_data[context]=x"
        ),
        format!("{async_upload}\tform,nonce\tsmall.jpg\tpost_id=0"),
        format!("{async_upload}\tform,nonce,part=other\tsmall.jpg\tshort=1"),
        format!("{media_new}\tform\tsmall.jpg\t-"),
        format!("{media_new}\tform,nonce,part=other\tsmall.jpg\thtml-upload=Upload"),
        format!("{rest}\traw,type=image/jpeg,md5\tsmall.jpg\t-"),
        format!("{rest}\trestfile,part=other\tsmall.jpg\t-"),
        format!("{rest}\trestfile,kind=image/x-unknown\tsmall.jpg\t-"),
        format!("{rest}\traw,type=video/avi\tclip.avi\t-"),
        format!("{async_upload}\tform,nonce\tclip.avi\tshort=1"),
        format!("{media_new}\tform,nonce\tclip.avi\thtml-upload=Upload"),
        // A sideload, and what a client turns off, are not done or fetched.
        format!(
            "{rest}\traw,type=image/jpeg,nodisposition\tsmall.jpg\turl=http://example.test/a.png"
        ),
        format!("{rest}\tform\t-\turl=http://example.test/a.png"),
    ] {
        let (status, _) = sent_case(&site, &line, admin).await;
        assert_eq!(status, StatusCode::NOT_IMPLEMENTED, "{line}");
        assert!(files(uploads.path()).is_empty(), "{line}");
    }
    // A url with a file is PHP's 400, whichever way the file comes.
    for flags in ["raw,type=image/jpeg", "restfile"] {
        let line = format!("{rest}\t{flags}\tsmall.jpg\turl=http://example.test/a.png");
        let (status, refused) = sent_case(&site, &line, admin).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{flags}");
        assert!(refused.contains("rest_invalid_param"), "{refused}");
        assert!(refused.contains("cannot be combined"), "{refused}");
        assert!(files(uploads.path()).is_empty(), "{flags}");
    }
    // No file under `async-upload`: the checks first, then the upload test.
    let nameless =
        format!("{async_upload}\tform,nonce,part=other\tsmall.jpg\taction=upload-attachment");
    let (status, json) = sent_case(&site, &nameless, admin).await;
    assert_eq!(status, StatusCode::OK);
    let failed = r#"{"success":false,"data":{"message":"Specified file failed upload test.","filename":""}}"#;
    assert_eq!(json, failed);
    let (status, json) = sent_case(&site, &nameless, &logins[4].1).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        json.contains("not allowed to upload files.\",\"filename\":\"\""),
        "{json}"
    );
    let attach = nameless.replace(
        "action=upload-attachment",
        "action=upload-attachment&post_id=99999",
    );
    let (_, json) = sent_case(&site, &attach, admin).await;
    assert!(
        json.contains("attach files to this post.\",\"filename\":\"\""),
        "{json}"
    );
    // A GET is the screen, not an upload.
    let screen = axum::http::Request::builder()
        .uri("/hs-admin/media-new")
        .header(header::HOST, "127.0.0.1:8081")
        .header(header::COOKIE, &admin.0)
        .body(Body::empty())
        .unwrap();
    let response = router(Arc::clone(&site)).oneshot(screen).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let disposition = format!("{rest}\traw,type=image/jpeg,baddisposition\tsmall.jpg\t-");
    let (status, refused) = sent_case(&site, &disposition, admin).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        refused.contains("rest_upload_invalid_disposition"),
        "{refused}"
    );
    // A tall image's sizes are portraits.
    let tall = format!("{async_upload}\tform,nonce\ttall.jpg\taction=upload-attachment");
    let (status, json) = sent_case(&site, &tall, admin).await;
    assert_eq!(status, StatusCode::OK);
    assert!(json.contains("\"orientation\":\"portrait\""), "{json}");
    // No attachment named, `fetch` asks for nothing: the short answer.
    let unnamed = format!("{async_upload}\tform,nonce\tsmall.jpg\tshort=1&attachment_id=0&fetch=3");
    assert_eq!(sent_case(&site, &unnamed, admin).await.0, StatusCode::OK);
    // The block editor sends both off, and the upload still makes its sizes.
    let editor = format!(
        "{rest}\traw,type=image/jpeg\tphoto.jpg\tgenerate_sub_sizes=false&convert_format=false"
    );
    let (status, json) = sent_case(&site, &editor, admin).await;
    assert_eq!(status, StatusCode::CREATED, "{json}");
    assert!(json.contains("\"thumbnail\":{"), "{json}");
    emptied(uploads.path());
    reset().await;
    let small = format!("{async_upload}\tform,nonce\tsmall.jpg\taction=upload-attachment");
    let photo = format!("{async_upload}\tform,nonce\tphoto.jpg\taction=upload-attachment");
    let raw = format!("{rest}\traw,type=image/jpeg\tphoto.jpg\t-");
    // Without an uploads folder, or a writer (shadow mode).
    let bare = Arc::into_inner(saves_site(sessions.path()).await).unwrap();
    let bare = Arc::new(bare);
    assert_eq!(
        sent_case(&bare, &small, admin).await.0,
        StatusCode::NOT_IMPLEMENTED
    );
    assert_eq!(
        sent_case(&bare, &raw, admin).await.0,
        StatusCode::NOT_IMPLEMENTED
    );
    let shadow = super::site(false, sessions.path()).await;
    assert_eq!(
        sent_case(&shadow, &small, admin).await.0,
        StatusCode::NOT_IMPLEMENTED
    );
    let (status, refused) = sent_case(&shadow, &raw, admin).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(refused.contains("\"code\":\"wp_die\""), "{refused}");
    // A scaled image's missing sizes read its original from the uploads: a
    // site without an uploads folder cannot.
    let scaled = format!("{rest}\traw,type=image/jpeg\tbig.jpg\t-");
    let (status, json) = sent_case(&site, &scaled, admin).await;
    assert_eq!(status, StatusCode::CREATED, "{json}");
    let id = json.split_once("\"id\":").unwrap().1;
    let id = id.split(',').next().unwrap();
    let field = |site: &Arc<Site>, name: &str| {
        let request = axum::http::Request::builder()
            .uri(format!(
                "/?rest_route=/wp/v2/media/{id}&context=edit&_fields={name}"
            ))
            .header(header::HOST, "127.0.0.1:8081")
            .header(header::COOKIE, &admin.0)
            .header("x-wp-nonce", &admin.1.0)
            .body(Body::empty())
            .unwrap();
        router(Arc::clone(site)).oneshot(request)
    };
    let missing = "missing_image_sizes";
    assert_eq!(
        field(&site, missing).await.unwrap().status(),
        StatusCode::OK
    );
    let without = field(&bare, missing).await.unwrap();
    assert_eq!(without.status(), StatusCode::NOT_IMPLEMENTED);
    // `image_output_format` passes the full path under the uploads directory
    // when uploads are configured, and the relative path otherwise.
    let recorder = hyscribe_testkit::hooks::Recorder::new(&[], &[]);
    let dispatch: Arc<dyn hyscribe_model::hooks::Dispatch> = recorder.clone();
    let answer = hyscribe_model::hooks::within(Some(dispatch), field(&site, "image_output_format"))
        .await
        .unwrap();
    assert_eq!(answer.status(), StatusCode::OK);
    let seen = recorder
        .fired()
        .into_iter()
        .find(|(hook, _, _)| hook == "image_editor_output_format")
        .unwrap();
    let expected_prefix = format!("{}/", uploads.path().display());
    let passed = String::from_utf8(seen.2[0].to_php_string()).unwrap();
    assert!(passed.starts_with(&expected_prefix), "{passed}");
    let bare_recorder = hyscribe_testkit::hooks::Recorder::new(&[], &[]);
    let dispatch: Arc<dyn hyscribe_model::hooks::Dispatch> = bare_recorder.clone();
    let answer = hyscribe_model::hooks::within(Some(dispatch), field(&bare, "image_output_format"))
        .await
        .unwrap();
    assert_eq!(answer.status(), StatusCode::OK);
    let seen = bare_recorder
        .fired()
        .into_iter()
        .find(|(hook, _, _)| hook == "image_editor_output_format")
        .unwrap();
    let passed = String::from_utf8(seen.2[0].to_php_string()).unwrap();
    assert!(!passed.starts_with('/'), "{passed}");
    // A size its metadata lacks is the original's, null once that is gone.
    run(
        "UPDATE wp_postmeta SET meta_value = REPLACE(meta_value, '\"filesize\"', '\"filesizx\"') \
         WHERE meta_key = '_wp_attachment_metadata'",
    )
    .await;
    let stored = files(uploads.path());
    let original = stored.iter().find(|file| file.ends_with("/big.jpg"));
    let original = uploads.path().join(original.unwrap());
    let size = std::fs::metadata(&original).unwrap().len().to_string();
    for size in [size.as_str(), "null"] {
        let answer = field(&site, "filesize").await.unwrap();
        assert_eq!(answer.status(), StatusCode::OK);
        let json = axum::body::to_bytes(answer.into_body(), usize::MAX).await;
        assert_eq!(json.unwrap(), format!("{{\"filesize\":{size}}}"));
        std::fs::remove_file(&original).unwrap_or_default();
    }
    // Without uploads there is no file to read: no size, and no failure.
    let without = field(&bare, "filesize").await.unwrap();
    assert_eq!(without.status(), StatusCode::OK);
    let json = axum::body::to_bytes(without.into_body(), usize::MAX).await;
    assert_eq!(json.unwrap(), "{\"filesize\":null}");
    emptied(uploads.path());
    reset().await;
    // An insert, then the metadata, that the database refuses.
    let refuse = |table: &str, what: &str| {
        format!(
            "CREATE TRIGGER hyscribe_refuse BEFORE INSERT ON {table} FOR EACH ROW \
             IF {what} THEN SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'refused'; END IF"
        )
    };
    run(&refuse("wp_posts", "NEW.post_type = 'attachment'")).await;
    for line in [&small, &raw] {
        let (status, page) = sent_case(&site, line, admin).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{line}");
        assert!(
            page.contains("Error establishing a database connection"),
            "{line}"
        );
        assert!(files(uploads.path()).is_empty(), "{line}");
    }
    run("DROP TRIGGER hyscribe_refuse").await;
    run(&refuse(
        "wp_postmeta",
        "NEW.meta_key = '_wp_attachment_metadata'",
    ))
    .await;
    // The attachment is there by then, so it is the answer, as in PHP.
    for (line, kept) in [(&small, StatusCode::OK), (&raw, StatusCode::CREATED)] {
        let (status, page) = sent_case(&site, line, admin).await;
        assert_eq!(status, kept, "{line} {page}");
        assert!(!files(uploads.path()).is_empty(), "{line}");
        emptied(uploads.path());
    }
    run("DROP TRIGGER hyscribe_refuse").await;
    // Sizes that cannot be written: `add_attachment` locks the folder.
    let folder = uploads.path().join(format_unix("Y/m", now(), Zone::Utc));
    let locking = Uploads::new(uploads.path().into(), 2 << 20, Default::default())
        .with_hooks(Arc::new(Locks(folder.clone())));
    let locked = Arc::into_inner(saves_site(sessions.path()).await).unwrap();
    let locked = Arc::new(locked.with_uploads(locking));
    for (line, kept) in [(&photo, StatusCode::OK), (&raw, StatusCode::CREATED)] {
        let (status, _) = sent_case(&locked, line, admin).await;
        assert_eq!(status, kept, "{line}");
        assert_eq!(files(uploads.path()).len(), 1, "{line}");
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700)).unwrap();
        emptied(uploads.path());
    }
    // An upload to a private post links as the user may read it.
    run("UPDATE wp_posts SET post_status = 'private' WHERE ID = 1").await;
    let private =
        format!("{async_upload}\tform,nonce\tsmall.jpg\taction=upload-attachment&post_id=1");
    let (status, json) = sent_case(&site, &private, admin).await;
    assert_eq!(status, StatusCode::OK);
    assert!(json.contains("\"uploadedTo\":1"), "{json}");
    emptied(uploads.path());
    // A parent edited in the site editor.
    run("UPDATE wp_posts SET post_type = 'wp_template' WHERE ID = 1").await;
    let (status, json) = sent_case(&site, &private, admin).await;
    assert_eq!(status, StatusCode::OK);
    assert!(json.contains("site-editor?p="), "{json}");
    run("UPDATE wp_posts SET post_type = 'post' WHERE ID = 1").await;
    emptied(uploads.path());
    // The author's nickname, without a display name.
    run("UPDATE wp_users SET display_name = '' WHERE ID = 1").await;
    let site = uploading(sessions.path(), uploads.path()).await;
    let (status, json) = sent_case(&site, &small, admin).await;
    assert_eq!(status, StatusCode::OK);
    assert!(json.contains("\"authorName\":\"admin\""), "{json}");
    emptied(uploads.path());
    reset().await;
}

/// The old uploader's forms (`fetch` of 1, 2 or anything but 3) are not
/// ported: they answer 501 once the checks before them pass, and an ID
/// that is no attachment still gets PHP's refusal first.
#[tokio::test(flavor = "multi_thread")]
async fn the_old_uploaders_forms_answer_501() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    reset().await;
    let (sessions, above) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let uploads = above.path().join("content/uploads");
    std::fs::create_dir_all(&uploads).unwrap();
    let site = uploading(sessions.path(), &uploads).await;
    let logins = logins(&site).await;
    let login = logins.iter().find(|(who, _)| *who == "administrator");
    let login = login.map(|(_, login)| login);
    for (fields, status) in [
        ("attachment_id=801&fetch=1", StatusCode::NOT_IMPLEMENTED),
        ("attachment_id=801&fetch=2", StatusCode::NOT_IMPLEMENTED),
        ("attachment_id=801&fetch=x", StatusCode::NOT_IMPLEMENTED),
        ("attachment_id=1&fetch=2", StatusCode::INTERNAL_SERVER_ERROR),
    ] {
        let line = format!("POST\t/wp-admin/async-upload.php\tform\t-\t{fields}");
        let response = router(Arc::clone(&site))
            .oneshot(request(&line, login))
            .await
            .unwrap();
        assert_eq!(response.status(), status, "{fields}");
    }
}

/// Boxes smaller than their own headers, sent as a JPEG's bytes, answer as
/// PHP does (the golden's cases): a box of 4 bytes first is not an image, a
/// later one leaves an AVIF file the upload renames and keeps.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn boxes_smaller_than_their_headers_answer_as_php() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    reset().await;
    let (sessions, uploads) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let site = uploading(sessions.path(), uploads.path()).await;
    let logins = logins(&site).await;
    let admin = &logins[0].1;
    let rest = "POST\t/?rest_route=/wp/v2/media";
    let send = |name: &str| format!("{rest}\traw,type=image/jpeg\t{name}\t-");
    let (status, body) = sent_case(&site, &send("ftyp-size4.jpg"), admin).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    assert!(body.contains("rest_upload_sideload_error"), "{body}");
    assert!(files(uploads.path()).is_empty());
    let (status, body) = sent_case(&site, &send("avif-short-box.jpg"), admin).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert!(body.contains("avif-short-box.avif"), "{body}");
    emptied(uploads.path());
    reset().await;
}
