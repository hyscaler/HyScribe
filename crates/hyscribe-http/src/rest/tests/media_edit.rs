// SPDX-License-Identifier: AGPL-3.0-or-later

//! The edit route against PHP's answers, `media-edit.jsonl` of
//! `reference/media-edit/golden.php`: each request of its 103 lines asked
//! over HTTP as the administrator or a visitor to `wordpress_saves` with a
//! writer and an uploads folder, the originals uploaded first. The status,
//! the answer, the new attachment's row and meta rows and the files its
//! metadata names (their sizes and types) are matched to PHP's with what
//! depends on the run masked on both sides: ids, dates, the host, file
//! sizes, and the numbers PHP's unique names add after earlier uploads.

use std::collections::HashMap;
use std::path::Path;

use hyscribe_phpser::{Value, json_decode, json_encode, unserialize};
use sqlx::Row as _;

use super::uploads::{Login, emptied, logins, multipart, reset, run, source};
use super::writes::{saves_conn, saves_site_in};
use super::*;

/// The host PHP's answers were recorded under.
const PHP_HOST: &str = "http://127.0.0.1:33211";

/// The host of the test's site.
const OUR_HOST: &str = "http://127.0.0.1:8081";

/// The keys whose values are attachment IDs.
const IDS: [&str; 3] = ["id", "ID", "attachment_id"];

/// One side's host and the labels it gives the attachments' IDs, the same
/// for the same attachment on both sides.
struct Side {
    host: &'static str,
    labels: HashMap<String, String>,
}

impl Side {
    fn label(&self, id: &str) -> String {
        self.labels.get(id).cloned().unwrap_or("%id%".into())
    }
}

/// `text` with the dates, the month's folder and the numbers after names
/// that earlier uploads of the same name give masked.
fn scrub(text: &str) -> String {
    let bytes = text.as_bytes();
    let digits = |from: usize, count: usize| {
        bytes
            .get(from..from + count)
            .is_some_and(|part| part.iter().all(u8::is_ascii_digit))
    };
    let at = |from: usize, byte: u8| bytes.get(from) == Some(&byte);
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        let date = digits(i, 4)
            && at(i + 4, b'-')
            && digits(i + 5, 2)
            && at(i + 7, b'-')
            && digits(i + 8, 2)
            && (at(i + 10, b'T') || at(i + 10, b' '))
            && digits(i + 11, 2)
            && at(i + 13, b':')
            && digits(i + 14, 2)
            && at(i + 16, b':')
            && digits(i + 17, 2);
        if date {
            out.extend(b"%date%");
            i += 19;
            continue;
        }
        if digits(i, 4) && at(i + 4, b'/') && digits(i + 5, 2) && at(i + 7, b'/') {
            out.extend(b"%ym%/");
            i += 8;
            continue;
        }
        if byte == b'-' {
            let run = bytes[i + 1..]
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .count();
            let after = bytes.get(i + 1 + run).copied();
            if run > 0 && matches!(after, None | Some(b'-' | b'.' | b'/')) {
                i += 1 + run;
                continue;
            }
        }
        out.push(byte);
        i += 1;
    }
    String::from_utf8(out).unwrap()
}

/// `value` with what depends on the run masked, `key` its key.
fn mask(value: &Value, key: &str, side: &Side) -> Value {
    let text = |text: String| Value::String(text.into_bytes());
    match value {
        Value::Array(entries) => Value::Array(
            entries
                .iter()
                .map(|(k, v)| {
                    let name = String::from_utf8_lossy(&k.to_php_string()).into_owned();
                    (k.clone(), mask(v, &name, side))
                })
                .collect(),
        ),
        Value::Int(_) if key == "filesize" => text("%size%".into()),
        Value::Int(id) if IDS.contains(&key) => text(side.label(&id.to_string())),
        Value::String(id) if IDS.contains(&key) => text(side.label(&String::from_utf8_lossy(id))),
        Value::String(bytes) => {
            let shown = String::from_utf8_lossy(bytes).replace(side.host, "%host%");
            text(scrub(&shown))
        }
        other => other.clone(),
    }
}

/// `value` with its entries in the order of their keys, as MySQL's JSON gives them.
fn sorted(value: Value) -> Value {
    let Value::Array(mut entries) = value else {
        return value;
    };
    entries.sort_by_key(|(key, _)| key.to_php_string());
    Value::Array(entries)
}

fn field<'a>(value: &'a Value, name: &str) -> &'a Value {
    value.get_str(name).unwrap_or(&Value::Null)
}

fn text_of(value: &Value) -> String {
    String::from_utf8_lossy(&value.to_php_string()).into_owned()
}

fn int_of(value: &Value) -> u64 {
    u64::try_from(value.to_int()).unwrap()
}

/// The meta rows of a new attachment as one masked array: its key and, for
/// the metadata, what it unserializes to.
fn meta_rows(rows: &[(String, Vec<u8>)], side: &Side) -> Value {
    let rows = rows.iter().map(|(key, value)| {
        let shown = match key.as_str() {
            "_wp_attachment_metadata" => unserialize(value).unwrap(),
            _ => Value::String(value.clone()),
        };
        let shown = match key.as_str() {
            "_wp_attachment_edit_root_id" => {
                Value::String(side.label(&String::from_utf8_lossy(value)).into_bytes())
            }
            _ => mask(&shown, key, side),
        };
        Value::Array(vec![
            (
                hyscribe_phpser::Key::Int(0),
                Value::String(key.clone().into_bytes()),
            ),
            (hyscribe_phpser::Key::Int(1), shown),
        ])
    });
    Value::Array(
        rows.enumerate()
            .map(|(i, row)| (hyscribe_phpser::Key::Int(i as i64), row))
            .collect(),
    )
}

/// The names the metadata of an answer names, with their folder: the file
/// and each size.
fn named(answer: &Value) -> Vec<String> {
    let details = field(answer, "media_details");
    let file = text_of(field(details, "file"));
    let (dir, base) = file.rsplit_once('/').unwrap_or(("", &file));
    let mut names = vec![base.to_string()];
    let sizes = field(details, "sizes").as_array().unwrap_or_default();
    for (name, size) in sizes {
        if name.to_php_string() != b"full" {
            names.push(text_of(field(size, "file")));
        }
    }
    let join = |name: &String| match dir.is_empty() {
        true => name.clone(),
        false => format!("{dir}/{name}"),
    };
    names.iter().map(join).collect()
}

/// The size and type of the image `bytes`.
fn shape(bytes: &[u8]) -> Value {
    let size = hyscribe_image::header::getimagesize(bytes).unwrap();
    let int = |number: u32| Value::Int(i64::from(number));
    let kind = Value::String(size.kind.mime().as_bytes().to_vec());
    Value::Array(vec![
        (hyscribe_phpser::Key::Int(0), int(size.width)),
        (hyscribe_phpser::Key::Int(1), int(size.height)),
        (hyscribe_phpser::Key::Int(2), kind),
    ])
}

/// The files named by `names` as a masked map of their name to their shape.
fn shapes(names: &[String], shape_of: impl Fn(&str) -> Value) -> Value {
    let mut map: Vec<(hyscribe_phpser::Key, Value)> = names
        .iter()
        .map(|name| {
            let base = name.rsplit('/').next().unwrap_or(name);
            (
                hyscribe_phpser::Key::String(scrub(base).into_bytes()),
                shape_of(name),
            )
        })
        .collect();
    map.sort_by_key(|(key, _)| key.to_php_string());
    Value::Array(map)
}

/// The site over `wordpress_saves` under pretty permalinks as PHP answered,
/// writing to `uploads`.
async fn site_in(sessions: &Path, uploads: &Path) -> Arc<Site> {
    let mut site = Arc::into_inner(saves_site_in(sessions, true).await).unwrap();
    // PHP's run had no `DISALLOW_UNFILTERED_HTML`.
    site.constants.disallow_unfiltered_html = false;
    let limits = hyscribe_config::ImageLimits::default();
    // Large image turns and subsizes can take past the 30s default here.
    let site = site
        .with_time_limit(std::time::Duration::from_secs(300))
        .with_uploads(crate::Uploads::new(uploads.into(), 2 << 20, limits));
    Arc::new(site)
}

/// A request of `login`, or a visitor, to `target`.
fn request(
    target: &str,
    login: Option<&Login>,
    (kind, body): (&str, Vec<u8>),
) -> axum::http::Request<Body> {
    let mut request = axum::http::Request::builder()
        .method("POST")
        .uri(format!("/?rest_route={target}"))
        .header(header::HOST, "127.0.0.1:8081")
        .header(header::CONTENT_TYPE, kind);
    if let Some((cookies, (nonce, _), _)) = login {
        request = request
            .header(header::COOKIE, cookies)
            .header("x-wp-nonce", nonce);
    }
    request.body(Body::from(body)).unwrap()
}

/// The type a form sends the file `name` with.
fn kind_of(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or_default() {
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        _ => super::uploads::curl_type(name),
    }
}

/// What PHP's first edit of the attachment `original` shows of it: its
/// title, caption, description and alt text, set again after an upload, as
/// the sideload that made it gave them.
fn seeded(lines: &[Value], original: &str) -> Option<[Vec<u8>; 4]> {
    let first = lines.iter().find(|line| {
        let request = field(line, "request");
        let own = ["title", "caption", "description", "alt_text"];
        text_of(field(line, "original")) == original
            && int_of(field(line, "status")) == 201
            && own.iter().all(|name| request.get_str(name).is_none())
    })?;
    let post = field(first, "post");
    let bytes = |name: &str| field(post, name).to_php_string();
    let rows = field(first, "meta").as_array().unwrap_or_default();
    let alt = rows.iter().find_map(|(_, row)| {
        let key = field(row, "0");
        let found = key.to_php_string() == b"_wp_attachment_image_alt";
        found.then(|| field(row, "1").to_php_string())
    });
    Some([
        bytes("post_title"),
        bytes("post_excerpt"),
        bytes("post_content"),
        alt.unwrap_or_default(),
    ])
}

/// The attachment `id`'s row and meta rows, masked as `side` says.
async fn stored(id: u64, side: &Side) -> (Value, Value) {
    let columns = [
        "ID",
        "post_author",
        "post_date",
        "post_date_gmt",
        "post_content",
        "post_title",
        "post_excerpt",
        "post_status",
        "comment_status",
        "ping_status",
        "post_password",
        "post_name",
        "to_ping",
        "pinged",
        "post_modified",
        "post_modified_gmt",
        "post_content_filtered",
        "post_parent",
        "guid",
        "menu_order",
        "post_type",
        "post_mime_type",
        "comment_count",
    ];
    let pairs: Vec<String> = columns
        .iter()
        .map(|column| format!("'{column}', CAST({column} AS CHAR)"))
        .collect();
    let sql = format!(
        "SELECT CAST(JSON_OBJECT({}) AS CHAR) FROM wp_posts WHERE ID = ?",
        pairs.join(", ")
    );
    let mut conn = saves_conn().await;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_one(&mut conn)
        .await
        .unwrap();
    let json: Vec<u8> = row.try_get(0).unwrap();
    let post = sorted(json_decode(&json).unwrap());
    let rows = sqlx::query_as::<_, (String, Vec<u8>)>(
        "SELECT meta_key, meta_value FROM wp_postmeta WHERE post_id = ? ORDER BY meta_id",
    )
    .bind(id)
    .fetch_all(&mut conn)
    .await
    .unwrap();
    (mask(&post, "", side), meta_rows(&rows, side))
}

/// The seeded fields written over an upload's own, and its alt text set.
async fn seed(id: u64, [title, caption, content, alt]: &[Vec<u8>; 4]) {
    let mut conn = saves_conn().await;
    let update =
        "UPDATE wp_posts SET post_title = ?, post_excerpt = ?, post_content = ? WHERE ID = ?";
    let update = sqlx::query(update)
        .bind(title)
        .bind(caption)
        .bind(content)
        .bind(id);
    update.execute(&mut conn).await.unwrap();
    let delete =
        "DELETE FROM wp_postmeta WHERE post_id = ? AND meta_key = '_wp_attachment_image_alt'";
    sqlx::query(delete)
        .bind(id)
        .execute(&mut conn)
        .await
        .unwrap();
    if !alt.is_empty() {
        let insert = "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES (?, '_wp_attachment_image_alt', ?)";
        sqlx::query(insert)
            .bind(id)
            .bind(alt)
            .execute(&mut conn)
            .await
            .unwrap();
    }
    // Written past the site, whose rows are held for every site of this process.
    hyscribe_db::cache::flush(&super::writes::saves());
}

#[tokio::test(flavor = "multi_thread")]
async fn media_edit_matches_php() {
    // Alone: its image edits answer within a request's time limit, which a loaded run overtakes.
    let _saves = crate::admin::tests::SAVES.alone().await;
    reset().await;
    run("UPDATE wp_options SET option_value = '/%postname%/' WHERE option_name = 'permalink_structure'").await;
    let (sessions, uploads) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut site = site_in(sessions.path(), uploads.path()).await;
    let logins = logins(&site).await;
    let admin = &logins[0].1;
    let golden = include_str!("../../../tests/golden/media-edit.jsonl");
    let lines: Vec<Value> = golden
        .lines()
        .map(|l| json_decode(l.as_bytes()).unwrap())
        .collect();
    assert_eq!(lines.len(), 136);
    // PHP's IDs of the attachments, with ours, and the URL of each of ours.
    let (mut php, mut ours) = (
        Side {
            host: PHP_HOST,
            labels: HashMap::new(),
        },
        Side {
            host: OUR_HOST,
            labels: HashMap::new(),
        },
    );
    let mut known: HashMap<String, (u64, String)> = HashMap::new();
    let mut matched = 0;
    for line in &lines {
        let (case, name) = (text_of(field(line, "case")), text_of(field(line, "file")));
        let what = format!("{name}, {case}");
        let original = text_of(field(line, "original"));
        let passes = matches!(case.as_str(), "no such attachment" | "a post");
        if !passes && !known.contains_key(&original) {
            let form = multipart(
                ("file", kind_of(&name)),
                name.as_bytes(),
                &source(&name),
                &[],
            );
            let upload = request(
                "/wp/v2/media",
                Some(admin),
                ("multipart/form-data; boundary=BOUNDARY", form),
            );
            let response = router(Arc::clone(&site)).oneshot(upload).await.unwrap();
            let status = response.status();
            let answer = json_decode(body(response).await.as_bytes()).unwrap();
            assert_eq!(status, StatusCode::CREATED, "{what}: {answer:?}");
            let id = int_of(field(&answer, "id"));
            if let Some(fields) = seeded(&lines, &original) {
                seed(id, &fields).await;
                // The site reads the rows again.
                site = site_in(sessions.path(), uploads.path()).await;
            }
            let url = text_of(field(&answer, "source_url"));
            known.insert(original.clone(), (id, url));
            let label = format!("%a{}%", known.len());
            php.labels.insert(original.clone(), label.clone());
            ours.labels.insert(id.to_string(), label);
        }
        let target = known
            .get(&original)
            .map_or(original.parse().unwrap(), |(id, _)| *id);
        let prefix = format!("{PHP_HOST}/wp-content/uploads/");
        let url = known.get(&original).map(|(_, url)| url.clone());
        let sent = match field(line, "request") {
            // A body PHP was sent as it stands, its `SRC` the file's address.
            Value::String(raw) => {
                let quoted = json_encode(&Value::String(url.unwrap().into_bytes())).unwrap();
                let quoted = String::from_utf8(quoted).unwrap();
                let raw = String::from_utf8_lossy(raw).replace("SRC", &quoted);
                Value::String(raw.into_bytes())
            }
            request => Value::Array(
                request
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|(key, value)| match text_of(value).starts_with(&prefix) {
                        // PHP's address of the file is our file's.
                        true if key.to_php_string() == b"src" => (
                            key.clone(),
                            Value::String(url.clone().unwrap().into_bytes()),
                        ),
                        _ => (key.clone(), value.clone()),
                    })
                    .collect(),
            ),
        };
        let visitor = case == "visitor";
        let edit = request(
            &format!("/wp/v2/media/{target}/edit"),
            (!visitor).then_some(admin),
            (
                "application/json",
                match &sent {
                    Value::String(raw) => raw.clone(),
                    _ => json_encode(&sent).unwrap(),
                },
            ),
        );
        let response = router(Arc::clone(&site)).oneshot(edit).await.unwrap();
        let status = response.status().as_u16();
        let location = response
            .headers()
            .get(header::LOCATION)
            .map(|v| v.to_str().unwrap().to_string());
        let header_id = response
            .headers()
            .get("x-wp-upload-attachment-id")
            .map(|v| v.to_str().unwrap().to_string());
        let text = body(response).await;
        let expected = int_of(field(line, "status"));
        assert_eq!(u64::from(status), expected, "{what}: {text}");
        let mut answer = json_decode(text.as_bytes()).unwrap();
        let php_answer = field(line, "answer").clone();
        // The golden keeps the answer's data, not its links.
        if let Value::Array(entries) = &mut answer {
            entries.retain(|(key, _)| key.to_php_string() != b"_links");
        }
        if expected >= 400 {
            let (ours_masked, php_masked) = (mask(&answer, "", &ours), mask(&php_answer, "", &php));
            assert_eq!(ours_masked, php_masked, "{what}");
            matched += 1;
            continue;
        }
        assert!(
            answer.get_str("id").is_some_and(|id| id.to_int() != 0),
            "{what}: {text}"
        );
        let (php_id, our_id) = (
            int_of(field(&php_answer, "id")),
            int_of(field(&answer, "id")),
        );
        let label = format!("%a{}%", known.len() + 1);
        php.labels.insert(php_id.to_string(), label.clone());
        ours.labels.insert(our_id.to_string(), label);
        known.insert(
            php_id.to_string(),
            (our_id, text_of(field(&answer, "source_url"))),
        );
        assert_eq!(header_id, Some(our_id.to_string()), "{what}");
        let id_of = |url: &str| url.rsplit('/').next().unwrap().to_string();
        let php_location = text_of(field(field(line, "headers"), "Location"));
        let place = |url: &str, side: &Side| {
            let base = url.rsplit_once('/').unwrap().0;
            format!(
                "{}/{}",
                base.replace(side.host, "%host%"),
                side.label(&id_of(url))
            )
        };
        assert_eq!(
            place(&location.unwrap(), &ours),
            place(&php_location, &php),
            "{what}"
        );
        assert_eq!(
            mask(&answer, "", &ours),
            mask(&php_answer, "", &php),
            "{what}"
        );
        let (post, meta) = stored(our_id, &ours).await;
        let php_post = sorted(field(line, "post").clone());
        assert_eq!(post, mask(&php_post, "", &php), "{what}");
        let php_rows: Vec<(String, Vec<u8>)> = field(line, "meta")
            .as_array()
            .unwrap()
            .iter()
            .map(|(_, row)| (text_of(field(row, "0")), field(row, "1").to_php_string()))
            .collect();
        assert_eq!(meta, meta_rows(&php_rows, &php), "{what}");
        let read = |name: &str| shape(&std::fs::read(uploads.path().join(name)).unwrap());
        let ours_files = shapes(&named(&answer), read);
        let php_files = field(line, "files");
        let php_shape = |name: &str| {
            let base = name.rsplit('/').next().unwrap();
            field(php_files, base).clone()
        };
        assert_eq!(ours_files, shapes(&named(&php_answer), php_shape), "{what}");
        matched += 1;
    }
    assert_eq!(matched, 136);
    emptied(uploads.path());
    reset().await;
}

/// An edit of an image the site holds is refused where it cannot write it:
/// without an uploads folder it is not ported, without a writer (shadow
/// mode) it is not allowed, and sizes that cannot be written answer the error
/// page.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_needs_a_writer_and_an_uploads_folder() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    reset().await;
    let (sessions, uploads) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let site = site_in(sessions.path(), uploads.path()).await;
    let logins = logins(&site).await;
    let admin = &logins[0].1;
    let form = multipart(
        ("file", "image/jpeg"),
        b"photo.jpg",
        &source("photo.jpg"),
        &[],
    );
    let upload = request(
        "/wp/v2/media",
        Some(admin),
        ("multipart/form-data; boundary=BOUNDARY", form),
    );
    let response = router(Arc::clone(&site)).oneshot(upload).await.unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let made = json_decode(body(response).await.as_bytes()).unwrap();
    let (id, url) = (
        int_of(field(&made, "id")),
        text_of(field(&made, "source_url")),
    );
    let sent = format!(r#"{{"src":"{url}","rotation":90}}"#).into_bytes();
    let edit = |site: Arc<Site>| {
        let path = format!("/wp/v2/media/{id}/edit");
        let edit = request(&path, Some(admin), ("application/json", sent.clone()));
        async move { router(site).oneshot(edit).await.unwrap().status() }
    };
    let bare = Arc::into_inner(saves_site_in(sessions.path(), true).await).unwrap();
    assert_eq!(edit(Arc::new(bare)).await, StatusCode::NOT_IMPLEMENTED);
    let mut shadow = Arc::into_inner(site_in(sessions.path(), uploads.path()).await).unwrap();
    shadow.writer = None;
    let shadow = Arc::new(shadow);
    assert_eq!(edit(shadow).await, StatusCode::FORBIDDEN);
    // An attachment the database refuses to insert is the text it refused,
    // not an edit left unported.
    run(
        "CREATE TRIGGER hyscribe_refuse BEFORE INSERT ON wp_posts FOR EACH ROW \
         IF NEW.post_type = 'attachment' THEN SIGNAL SQLSTATE '45000' \
         SET MESSAGE_TEXT = 'refused'; END IF",
    )
    .await;
    let status = edit(Arc::clone(&site)).await;
    run("DROP TRIGGER hyscribe_refuse").await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    // A file the uploads do not hold is read by its URL by PHP: not ported.
    let held = std::fs::read_dir(uploads.path().join(hyscribe_render::date::format_unix(
        "Y/m",
        now(),
        hyscribe_render::date::Zone::Utc,
    )))
    .unwrap()
    .map(|entry| entry.unwrap().path())
    .collect::<Vec<_>>();
    for file in &held {
        std::fs::rename(file, file.with_extension("kept")).unwrap();
    }
    assert_eq!(edit(Arc::clone(&site)).await, StatusCode::NOT_IMPLEMENTED);
    for file in &held {
        std::fs::rename(file.with_extension("kept"), file).unwrap();
    }
    // Sizes that cannot be written, the folder locked once the attachment
    // is in, answer the error page.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = uploads.path().join(hyscribe_render::date::format_unix(
            "Y/m",
            now(),
            hyscribe_render::date::Zone::Utc,
        ));
        let locking = crate::Uploads::new(
            uploads.path().into(),
            2 << 20,
            hyscribe_config::ImageLimits::default(),
        )
        .with_hooks(Arc::new(super::uploads::Locks(folder.clone())));
        let locked = Arc::into_inner(site_in(sessions.path(), uploads.path()).await).unwrap();
        let status = edit(Arc::new(locked.with_uploads(locking))).await;
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    }
    emptied(uploads.path());
    reset().await;
}

/// What a write stops for: the text `wpdb` refused is the answer's, a
/// write not ported is 501, and a failing database the error page.
#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_write_is_the_text_it_refused() {
    use crate::rest::uploads::stopped;
    use crate::uploads::Refused;
    let _saves = crate::admin::tests::SAVES.lock().await;
    reset().await;
    let (sessions, uploads) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let site = site_in(sessions.path(), uploads.path()).await;
    let refused = stopped(&site, Refused::Invalid("last".into()), "x");
    assert!(matches!(
        refused,
        Ok(Ok(hyscribe_rest::Outcome::InvalidText(text))) if text == "last"
    ));
    let unported = stopped(&site, Refused::Unported, "x");
    assert!(matches!(unported, Ok(Err(_))));
    let failed = stopped(&site, Refused::Failed("down".into()), "x");
    assert!(failed.is_err_and(|page| page.status() == StatusCode::INTERNAL_SERVER_ERROR));
}
