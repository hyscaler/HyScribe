// SPDX-License-Identifier: AGPL-3.0-or-later

//! The classic image editor's saves of `reference/writes/actions-image-editor.php`
//! (the editor's save and scale, and `crop-image`) over a real image in an
//! uploads folder: what the request answers and the files it leaves, as PHP
//! does (`tests/golden/image-editor-answers.tsv`; the rows are compared in
//! `saves/image_editor/tests.rs`).

use std::path::Path;
use std::sync::Arc;

use hyscribe_phpser::{Key, Value, json_decode, json_encode};

use super::tests::{as_role, loaded, sent, site, site_within, site_without_uploads};
use crate::admin::tests::SAVES;

const ANSWERS: &str = include_str!("../../../tests/golden/image-editor-answers.tsv");

/// The state an attachment 9301 is in before a case.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Seed {
    /// Never edited.
    Plain,
    /// Edited once: a flip, its files and its backups.
    Edited,
    /// With the backups of a file edited before, which holds another name.
    Backup,
    /// A site icon already.
    Icon,
    /// Metadata with no `sizes`.
    NoSizes,
    /// Metadata whose `sizes` is no list.
    BadSizes,
    /// Sizes with no thumbnail.
    NoThumbnail,
    /// A thumbnail with no file name.
    BlankThumbnail,
    /// Backups that name the files the attachment has now.
    SameBackup,
}

/// A case of the oracle: its request and the state it starts from.
pub(crate) struct Case {
    pub(crate) name: &'static str,
    pub(crate) action: &'static str,
    pub(crate) body: String,
    pub(crate) seed: Seed,
    pub(crate) separately: bool,
}

fn text(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

fn array(entries: &[(&str, Value)]) -> Value {
    let entries = entries
        .iter()
        .map(|(name, value)| (Key::String(name.as_bytes().to_vec()), value.clone()));
    Value::Array(entries.collect())
}

/// `text` percent-encoded for a form.
fn encoded(text: &str) -> String {
    let plain = |byte: &u8| byte.is_ascii_alphanumeric() || b"-_.".contains(byte);
    let encode = |byte: u8| match plain(&byte) {
        true => char::from(byte).to_string(),
        false => format!("%{byte:02X}"),
    };
    text.bytes().map(encode).collect()
}

/// The month folder of the uploads where the attachment is, as `%ym%`
/// masks it in the goldens.
pub(crate) fn month() -> String {
    use hyscribe_render::date::{Zone, format_unix};
    format_unix("Y/m", crate::now(), Zone::Utc)
}

/// A size of the image, as `_wp_attachment_metadata` keeps it.
fn size(file: &str, width: i64, height: i64) -> Value {
    array(&[
        ("file", text(file)),
        ("width", Value::Int(width)),
        ("height", Value::Int(height)),
        ("mime-type", text("image/jpeg")),
        ("filesize", Value::Int(1000)),
    ])
}

/// `wp_read_image_metadata()` of the corpus's `photo.jpg`, the `image_meta`
/// of an attachment made of it.
fn photo_meta() -> Value {
    let keywords = ["one", "two", "three"].map(text);
    let keywords = keywords.into_iter().enumerate();
    let keywords = keywords.map(|(n, word)| (Key::Int(n as i64), word));
    array(&[
        ("aperture", text("2.8")),
        ("credit", text("The credit")),
        ("camera", text("Camera Model")),
        ("caption", text("The caption")),
        ("created_timestamp", text("1714979289")),
        ("copyright", text("IPTC copyright")),
        ("focal_length", text("50")),
        ("iso", text("200")),
        ("shutter_speed", text("0.004")),
        ("title", text("The headline")),
        ("orientation", text("1")),
        ("keywords", Value::Array(keywords.collect())),
        ("alt", text("")),
    ])
}

/// The attachment the oracle makes: the post, its file and its metadata,
/// the backups and context a seed holds, as SQL in the order the oracle
/// writes them.
pub(crate) fn seed_sql(seed: Seed) -> String {
    let month = month();
    let (name, medium) = match seed {
        Seed::Edited => ("photo-e1700000000000", "300x225"),
        _ => ("photo", "300x200"),
    };
    let file = format!("{month}/{name}.jpg");
    let (width, height) = (640, 480);
    let thumb = size(&format!("{name}-150x150.jpg"), 150, 150);
    let middle_height = medium
        .split_once('x')
        .map_or(0, |(_, height)| height.parse().unwrap());
    let middle = size(&format!("{name}-{medium}.jpg"), 300, middle_height);
    let sizes = match seed {
        Seed::NoSizes => None,
        Seed::BadSizes => Some(text("none")),
        Seed::NoThumbnail => Some(array(&[("medium", middle)])),
        Seed::BlankThumbnail => Some(array(&[("thumbnail", size("", 150, 150))])),
        _ => Some(array(&[("thumbnail", thumb), ("medium", middle)])),
    };
    let mut entries = vec![
        ("width", Value::Int(width)),
        ("height", Value::Int(height)),
        ("file", text(&file)),
        ("filesize", Value::Int(1000)),
    ];
    entries.extend(sizes.map(|sizes| ("sizes", sizes)));
    entries.push(("image_meta", photo_meta()));
    let meta = array(&entries);
    let quoted = |value: &Value| {
        let bytes = hyscribe_phpser::encode(value);
        String::from_utf8(bytes).unwrap().replace('\'', "''")
    };
    let meta_row = |key: &str, value: String| {
        format!(
            "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES (9301, '{key}', '{value}');"
        )
    };
    let mut sql = vec![
        format!(
            "INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, \
             post_title, post_excerpt, post_status, comment_status, ping_status, post_password, \
             post_name, to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, \
             post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES \
             (9301, 1, NOW(), UTC_TIMESTAMP(), '', 'Oracle photo', '', 'inherit', 'open', 'closed', '', \
             'oracle-photo', '', '', NOW(), UTC_TIMESTAMP(), '', 0, \
             'http://127.0.0.1:8081/wp-content/uploads/{file}', 0, 'attachment', 'image/jpeg', 0);"
        ),
        meta_row("_wp_attached_file", file),
        meta_row("_wp_attachment_metadata", quoted(&meta)),
    ];
    let backup = match seed {
        Seed::Edited | Seed::SameBackup => Some(array(&[
            (
                "full-orig",
                array(&[
                    ("width", Value::Int(640)),
                    ("height", Value::Int(480)),
                    ("filesize", Value::Int(1000)),
                    ("file", text("photo.jpg")),
                ]),
            ),
            ("thumbnail-orig", size("photo-150x150.jpg", 150, 150)),
            ("medium-orig", size("photo-300x200.jpg", 300, 200)),
        ])),
        Seed::Backup => Some(array(&[
            (
                "full-orig",
                array(&[
                    ("width", Value::Int(50)),
                    ("height", Value::Int(40)),
                    ("filesize", Value::Int(100)),
                    ("file", text("photo-first.jpg")),
                ]),
            ),
            ("thumbnail-orig", size("photo-first-150x150.jpg", 150, 150)),
        ])),
        _ => None,
    };
    if let Some(backup) = backup {
        sql.push(meta_row("_wp_attachment_backup_sizes", quoted(&backup)));
    }
    if matches!(seed, Seed::Icon) {
        sql.push(meta_row("_wp_attachment_context", "site-icon".into()));
    }
    sql.join("\n")
}

/// The files of the attachment 9301 in the uploads folder `uploads`.
pub(crate) fn seed_files(seed: Seed, uploads: &Path) {
    let corpus = |name: &str| {
        let path = format!(
            "{}/../hyscribe-image/tests/corpus/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read(path).unwrap()
    };
    let folder = uploads.join(month());
    std::fs::create_dir_all(&folder).unwrap();
    let mut files = vec![
        ("photo.jpg", "photo.jpg"),
        ("photo-150x150.jpg", "small.jpg"),
        ("photo-300x200.jpg", "small.jpg"),
    ];
    if matches!(seed, Seed::Edited) {
        files.extend([
            ("photo-e1700000000000.jpg", "photo.jpg"),
            ("photo-e1700000000000-150x150.jpg", "small.jpg"),
            ("photo-e1700000000000-300x225.jpg", "small.jpg"),
        ]);
    }
    for (name, from) in files {
        std::fs::write(folder.join(name), corpus(from)).unwrap();
    }
}

/// The oracle's cases, in the order it lists them.
pub(crate) fn cases() -> Vec<Case> {
    let turn = encoded("[{\"r\":-90}]");
    let save = |name, history: &str, more: &str, seed, separately| Case {
        name,
        action: "image-editor",
        body: format!("postid=9301&do=save&history={history}{more}"),
        seed,
        separately,
    };
    let scale = |name, width: &str, height: &str| Case {
        name,
        action: "image-editor",
        body: format!("postid=9301&do=scale&fwidth={width}&fheight={height}"),
        seed: Seed::Plain,
        separately: false,
    };
    let crop = |name, context: &str, rect: [&str; 6], seed| {
        let names = ["x1", "y1", "width", "height", "dst_width", "dst_height"];
        let details: Vec<String> = names
            .iter()
            .zip(rect)
            .map(|(name, value)| format!("cropDetails[{name}]={value}"))
            .collect();
        Case {
            name,
            action: "crop-image",
            body: format!("id=9301&context={context}&{}", details.join("&")),
            seed,
            separately: false,
        }
    };
    let all = "&target=all";
    let square = ["10", "20", "200", "200", "100", "100"];
    vec![
        save("image-editor-save", &turn, all, Seed::Plain, false),
        save(
            "image-editor-save-full",
            &encoded("[{\"c\":{\"x\":10,\"y\":10,\"w\":100,\"h\":80,\"r\":2}}]"),
            "&target=full&context=edit-attachment",
            Seed::Plain,
            false,
        ),
        save(
            "image-editor-save-nothumb",
            &encoded("[{\"f\":2},{\"r\":90}]"),
            "&target=nothumb",
            Seed::Plain,
            false,
        ),
        save("image-editor-save-no-target", &turn, "", Seed::Plain, false),
        save("image-editor-save-twice", &turn, all, Seed::Edited, false),
        save(
            "image-editor-save-kept-backup",
            &turn,
            all,
            Seed::Backup,
            false,
        ),
        save(
            "image-editor-save-empty-history",
            "%5B%5D",
            all,
            Seed::Plain,
            false,
        ),
        Case {
            name: "image-editor-save-nothing",
            action: "image-editor",
            body: format!("postid=9301&do=save{all}"),
            seed: Seed::Plain,
            separately: false,
        },
        save(
            "image-editor-save-thumbnail-only",
            &encoded("[{\"c\":{\"x\":0,\"y\":0,\"w\":320,\"h\":240,\"r\":1}}]"),
            "&target=thumbnail",
            Seed::Plain,
            true,
        ),
        save(
            "image-editor-save-nothumb-separate",
            &turn,
            "&target=nothumb",
            Seed::Plain,
            true,
        ),
        scale("image-editor-scale", "320", "240"),
        scale("image-editor-scale-larger", "99999", "240"),
        scale("image-editor-scale-ratio", "320", "10"),
        scale("image-editor-scale-none", "0", "0"),
        crop("crop-image", "custom_logo", square, Seed::Plain),
        crop(
            "crop-image-header",
            "header",
            ["0", "0", "300", "100", "0", "0"],
            Seed::Plain,
        ),
        crop(
            "crop-image-beside",
            "custom_logo",
            ["9999", "0", "200", "200", "100", "100"],
            Seed::Plain,
        ),
        crop("crop-image-site-icon", "site_icon", square, Seed::Plain),
        crop(
            "crop-image-site-icon-again",
            "site_icon",
            square,
            Seed::Icon,
        ),
    ]
}

/// The answer and files PHP recorded for the case `name`.
fn recorded(name: &str) -> (String, Vec<String>) {
    let line = ANSWERS
        .lines()
        .find(|line| line.split('\t').next() == Some(name))
        .unwrap();
    let mut parts = line.splitn(3, '\t').skip(1);
    let (answer, files) = (parts.next().unwrap(), parts.next().unwrap());
    let files = json_decode(files.as_bytes()).unwrap();
    let files = files.as_array().unwrap().iter();
    let files = files.map(|(_, file)| String::from_utf8(file.to_php_string()).unwrap());
    (answer.to_string(), files.collect())
}

/// `text` with the folder of the month as `%ym%` and the suffix of a file
/// an edit made as `-e%suffix%`.
fn masked(text: &str) -> String {
    let text = text.replace(&month(), "%ym%");
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find("-e") {
        let (head, tail) = rest.split_at(at + 2);
        let digits = tail.bytes().take_while(u8::is_ascii_digit).count();
        out.push_str(head);
        // Thirteen digits are a suffix; any other run stays.
        let suffix = usize::from(digits == 13);
        out.push_str(["", "%suffix%"][suffix]);
        rest = tail.get(13 * suffix..).unwrap_or_default();
    }
    out.push_str(rest);
    out
}

/// The entries of `data` the oracle shows: a panel as `%html%`, an
/// attachment by the keys it lists, its sizes by name.
fn shown_data(data: &Value) -> Value {
    let listed = [
        "context", "type", "subtype", "mime", "width", "height", "filename", "url", "title",
        "sizes",
    ];
    let attachment = data.get_str("filename").is_some();
    let entries = data.as_array().unwrap().iter().filter_map(|(key, value)| {
        let name = String::from_utf8(key.to_php_string()).unwrap();
        let value = match name.as_str() {
            "html" => text("%html%"),
            "sizes" => {
                let names = value.as_array().unwrap().iter().enumerate();
                let names = names
                    .map(|(n, (key, _))| (Key::Int(n as i64), Value::String(key.to_php_string())));
                Value::Array(names.collect())
            }
            _ => value.clone(),
        };
        (!attachment || listed.contains(&name.as_str())).then(|| (key.clone(), value))
    });
    Value::Array(entries.collect())
}

/// What the oracle shows of an answer.
fn shown(answer: &str) -> String {
    let value = json_decode(answer.as_bytes()).unwrap();
    let data = value.get_str("data").unwrap();
    let kept = array(&[
        ("success", value.get_str("success").unwrap().clone()),
        ("data", shown_data(data)),
    ]);
    let json = String::from_utf8(json_encode(&kept).unwrap()).unwrap();
    masked(&json.replace("\\/", "/"))
}

/// Every file under `dir`, relative to it, sorted.
pub(crate) fn listing(dir: &Path) -> Vec<String> {
    let mut all = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(folder) = stack.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            match path.is_dir() {
                true => stack.push(path),
                false => {
                    let name = path
                        .strip_prefix(dir)
                        .unwrap()
                        .to_str()
                        .unwrap()
                        .to_string();
                    all.push(name);
                }
            }
        }
    }
    all.sort();
    all
}

/// The files the oracle's case leaves, as the answers golden lists them.
async fn answered(case: &Case) -> (u16, String, Vec<String>) {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let db = loaded().await;
    as_role(&db, "administrator").await;
    hyscribe_testkit::writes::run_sql(&db, seed_sql(case.seed))
        .await
        .unwrap();
    let uploads = dir.path().join("uploads");
    seed_files(case.seed, &uploads);
    let before = listing(&uploads);
    let (site, cookies) = site(&db, dir.path(), false).await;
    let key = if case.action == "crop-image" {
        "nonce"
    } else {
        "_ajax_nonce"
    };
    let body = format!(
        "action={}&{}&{key}=%nonce:image_editor-9301%",
        case.action, case.body
    );
    let response = match case.separately {
        true => within_separately(sent(&site, &cookies, &body)).await,
        false => sent(&site, &cookies, &body).await,
    };
    let status = response.status().as_u16();
    let answer = crate::admin::tests::page_of(response).await;
    let after = listing(&uploads);
    let made = after.into_iter().filter(|file| !before.contains(file));
    (status, answer, made.map(|file| masked(&file)).collect())
}

/// `future` while a filter turns the editor's thumbnail settings on.
pub(crate) async fn within_separately<T>(future: impl Future<Output = T>) -> T {
    let on = [("image_edit_thumbnails_separately", Value::Bool(true))];
    let dispatch: Arc<dyn hyscribe_model::hooks::Dispatch> =
        hyscribe_testkit::hooks::Recorder::new(&on, &[]);
    hyscribe_model::hooks::within(Some(dispatch), future).await
}

/// Each save, scale and crop answers and leaves the files PHP's does.
#[tokio::test(flavor = "multi_thread")]
async fn the_editor_s_saves_answer_and_leave_the_files_php_does() {
    for case in cases() {
        let (status, ours, files) = answered(&case).await;
        let (php, kept) = recorded(case.name);
        assert_eq!(status, 200, "{}", case.name);
        assert_eq!(shown(&ours), php, "{}", case.name);
        assert_eq!(files, kept, "{}", case.name);
    }
}

/// A site over attachment 9301 as `seed` leaves it, its files in `dir`.
async fn seeded(seed: Seed, dir: &Path) -> (hyscribe_config::Database, Arc<crate::Site>, String) {
    let db = loaded().await;
    as_role(&db, "administrator").await;
    let sql = seed_sql(seed);
    hyscribe_testkit::writes::run_sql(&db, sql).await.unwrap();
    seed_files(seed, &dir.join("uploads"));
    let (site, cookies) = site(&db, dir, false).await;
    (db, site, cookies)
}

const SAVE: &str = "action=image-editor&postid=9301&do=save&target=all&history=%5B%7B%22r%22%3A-90%7D%5D&_ajax_nonce=%nonce:image_editor-9301%";

/// The files an edit leaves are the attachment's: deleting it takes them
/// and the original, and nothing else.
#[tokio::test(flavor = "multi_thread")]
async fn deleting_an_edited_attachment_takes_the_files_of_its_edit() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (_, site, cookies) = seeded(Seed::Plain, dir.path()).await;
    let uploads = dir.path().join("uploads");
    std::fs::write(uploads.join(month()).join("other.jpg"), b"x").unwrap();
    let saved = sent(&site, &cookies, SAVE).await;
    assert_eq!(saved.status().as_u16(), 200);
    assert_eq!(listing(&uploads).len(), 7);
    let delete = "action=delete-post&id=9301&_wpnonce=%nonce:delete-post_9301%";
    let deleted = sent(&site, &cookies, delete).await;
    assert_eq!(crate::admin::tests::page_of(deleted).await, "1");
    assert_eq!(listing(&uploads), [format!("{}/other.jpg", month())]);
}

/// A file outside the uploads, or reached through a link, is not edited,
/// and an edit that cannot be read leaves nothing behind.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_outside_the_uploads_is_not_edited() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (db, site, cookies) = seeded(Seed::Plain, dir.path()).await;
    let secret = dir.path().join("secret.jpg");
    std::fs::copy(
        dir.path().join("uploads").join(month()).join("photo.jpg"),
        &secret,
    )
    .unwrap();
    #[cfg(unix)]
    {
        let link = dir.path().join("uploads").join(month()).join("link.jpg");
        std::os::unix::fs::symlink(&secret, &link).unwrap();
    }
    let before = listing(dir.path());
    for file in [
        "../../secret.jpg".to_string(),
        format!("{}/../../../secret.jpg", month()),
        format!("{}/link.jpg", month()),
        "/etc/passwd".to_string(),
    ] {
        let sql = format!(
            "UPDATE wp_postmeta SET meta_value = '{file}' WHERE post_id = 9301 AND meta_key = '_wp_attached_file'"
        );
        hyscribe_testkit::writes::run_sql(&db, sql).await.unwrap();
        for body in [
            SAVE.to_string(),
            cases()
                .iter()
                .find(|case| case.name == "crop-image")
                .unwrap()
                .body
                .clone(),
        ] {
            let body = match body.starts_with("id=") {
                true => format!("action=crop-image&{body}&nonce=%nonce:image_editor-9301%"),
                false => body,
            };
            let answer = sent(&site, &cookies, &body).await;
            assert_eq!(answer.status().as_u16(), 501, "{file}");
        }
        assert_eq!(listing(dir.path()), before, "{file}");
    }
}

/// A history over the bound is not made.
#[tokio::test(flavor = "multi_thread")]
async fn a_history_over_the_bound_is_not_ported() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (_, site, cookies) = seeded(Seed::Plain, dir.path()).await;
    let before = listing(dir.path());
    let pair = "%7B%22r%22%3A90%7D%2C%7B%22f%22%3A1%7D";
    let long = format!("[{}]", vec![pair; 40].join("%2C"))
        .replace("[", "%5B")
        .replace("]", "%5D");
    let body = SAVE.replace("%5B%7B%22r%22%3A-90%7D%5D", &long);
    assert_eq!(sent(&site, &cookies, &body).await.status().as_u16(), 501);
    assert_eq!(listing(dir.path()), before);
}

/// Where a request is made: the attachment's state, SQL run over it, what
/// is wrong with its file, and the site's own setup.
struct Scene {
    seed: Seed,
    sql: &'static str,
    /// What the attachment's file holds instead of the photo.
    file: Option<Vec<u8>>,
    separately: bool,
    uploads: bool,
    /// The largest image file loaded, where it is held to less.
    bytes: Option<u64>,
    /// Whether the attachment's file is in the uploads folder itself.
    at_root: bool,
    /// Whether the file is kept again where a name with a drive letter finds it.
    drive: bool,
}

impl Scene {
    fn with(mut self, sql: &'static str) -> Scene {
        self.sql = sql;
        self
    }

    fn of(seed: Seed) -> Scene {
        Scene {
            seed,
            sql: "",
            file: None,
            separately: false,
            uploads: true,
            bytes: None,
            at_root: false,
            drive: false,
        }
    }

    /// What `body` answers here: the status and the page, and the files
    /// the request left.
    async fn asked(&self, body: &str) -> (u16, String, bool) {
        let _saves = SAVES.lock().await;
        let dir = tempfile::tempdir().unwrap();
        let db = loaded().await;
        as_role(&db, "administrator").await;
        hyscribe_testkit::writes::run_sql(&db, seed_sql(self.seed))
            .await
            .unwrap();
        if !self.sql.is_empty() {
            let sql = self.sql.to_string();
            hyscribe_testkit::writes::run_sql(&db, sql).await.unwrap();
        }
        let uploads = dir.path().join("uploads");
        seed_files(self.seed, &uploads);
        if let Some(bytes) = &self.file {
            std::fs::write(uploads.join(month()).join("photo.jpg"), bytes).unwrap();
        }
        if self.drive {
            let kept = uploads.join(month()).join("photo.jpg");
            let (year, rest) = month()
                .split_once('/')
                .map(|(y, m)| (y.to_string(), m.to_string()))
                .unwrap();
            let there = uploads.join(format!("C:\\{year}")).join(rest);
            std::fs::create_dir_all(&there).unwrap();
            std::fs::copy(kept, there.join("photo.jpg")).unwrap();
        }
        let before = listing(&uploads);
        let limits = hyscribe_config::ImageLimits {
            bytes: self.bytes.unwrap_or(64 << 20),
            ..hyscribe_config::ImageLimits::default()
        };
        let (site, cookies) = match self.uploads {
            true => site_within(&db, dir.path(), false, limits).await,
            false => site_without_uploads(&db, dir.path()).await,
        };
        let response = match self.separately {
            true => within_separately(sent(&site, &cookies, body)).await,
            false => sent(&site, &cookies, body).await,
        };
        let status = response.status().as_u16();
        let page = crate::admin::tests::page_of(response).await;
        (status, page, listing(&uploads) == before)
    }
}

const NONCE: &str = "_ajax_nonce=%nonce:image_editor-9301%";

/// A crop of the custom logo with the details `details`.
fn cropping(details: &str) -> String {
    format!(
        "action=crop-image&id=9301&context=custom_logo&{details}&nonce=%nonce:image_editor-9301%"
    )
}

const SQUARE: &str = "cropDetails[x1]=10&cropDetails[y1]=20&cropDetails[width]=200&cropDetails[height]=200&cropDetails[dst_width]=100&cropDetails[dst_height]=100";

/// What PHP does and this does not, or does differently, is refused with a
/// 501 before anything is written.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_not_ported_is_refused_and_writes_nothing() {
    let save = format!(
        "action=image-editor&postid=9301&do=save&target=all&history=%5B%7B%22r%22%3A90%7D%5D&{NONCE}"
    );
    let scale = format!(
        "action=image-editor&postid=9301&do=scale&fwidth=320&fheight=240&target=thumbnail&{NONCE}"
    );
    let list =
        format!("action=image-editor&postid=9301&do=save&target=all&history%5B%5D=1&{NONCE}");
    let mut bare = Scene::of(Seed::Plain);
    bare.uploads = false;
    let mut apart = Scene::of(Seed::Plain);
    apart.separately = true;
    let mut serialised = Scene::of(Seed::Plain);
    serialised.sql = "UPDATE wp_postmeta SET meta_value = 'a:0:{}' WHERE post_id = 9301 AND meta_key = '_wp_attached_file'";
    // The same file of the uploads, named as no file of the uploads is.
    let outside = |sql: &'static str, drive: bool| {
        let mut scene = Scene::of(Seed::Plain).with(sql);
        scene.drive = drive;
        scene
    };
    let (empty, absolute, drive) = (
        outside(
            "UPDATE wp_postmeta SET meta_value = '' WHERE post_id = 9301 AND meta_key = '_wp_attached_file'",
            false,
        ),
        outside(
            "UPDATE wp_postmeta SET meta_value = CONCAT('/', meta_value) WHERE post_id = 9301 AND meta_key = '_wp_attached_file'",
            false,
        ),
        outside(
            "UPDATE wp_postmeta SET meta_value = CONCAT('C:\\\\', meta_value) WHERE post_id = 9301 AND meta_key = '_wp_attached_file'",
            true,
        ),
    );
    let beside = cropping(
        "cropDetails[x1]=9999&cropDetails[y1]=0&cropDetails[width]=200&cropDetails[height]=200&cropDetails[dst_width]=0&cropDetails[dst_height]=0",
    );
    for (scene, body, why) in [
        (&bare, &save, "a save with no uploads"),
        (&bare, &cropping(SQUARE), "a crop with no uploads"),
        (&Scene::of(Seed::Plain), &list, "a history that is a list"),
        (&apart, &scale, "a scale of the thumbnail alone"),
        (&Scene::of(Seed::BadSizes), &save, "sizes that are no list"),
        (&serialised, &save, "a file that is no text"),
        (&empty, &save, "a file that is empty"),
        (&absolute, &save, "a file by an absolute path"),
        (&drive, &save, "a file on a drive"),
        (
            &Scene::of(Seed::Plain),
            &cropping("cropDetails=x"),
            "details that are no list",
        ),
        (
            &Scene::of(Seed::Plain),
            &cropping("cropDetails[x1]=1"),
            "details with sides missing",
        ),
        (
            &Scene::of(Seed::Plain),
            &beside,
            "a selection beside the image with no size asked for",
        ),
    ] {
        let (status, _, untouched) = scene.asked(body).await;
        assert_eq!(status, 501, "{why}");
        assert!(untouched, "{why}");
    }
}

/// Saves the oracle does not record, over rows that are not the usual ones,
/// answer as the rows say.
#[tokio::test(flavor = "multi_thread")]
async fn saves_over_unusual_rows_are_made() {
    let save = |target: &str| {
        format!(
            "action=image-editor&postid=9301&do=save&target={target}&history=%5B%7B%22r%22%3A90%7D%5D&{NONCE}"
        )
    };
    // Metadata with no sizes gets them, and backups of the files it has.
    for seed in [Seed::NoSizes, Seed::SameBackup] {
        let (status, page, _) = Scene::of(seed).asked(&save("all")).await;
        assert_eq!(status, 200, "{seed:?}");
        assert!(page.contains("\"msg\":\"Image saved\""), "{page}");
    }
    // A target is read as its letters, digits, underscores and hyphens.
    let (status, page, _) = Scene::of(Seed::Plain).asked(&save("al_l-%21")).await;
    assert_eq!(status, 200);
    assert!(page.contains("Image saved"), "{page}");
    // A thumbnail the metadata does not have is the picture at a width and height.
    let mut tiny = Scene::of(Seed::NoThumbnail);
    tiny.separately = true;
    let crop = encoded("[{\"c\":{\"x\":0,\"y\":0,\"w\":100,\"h\":80,\"r\":1}}]");
    let body =
        format!("action=image-editor&postid=9301&do=save&target=thumbnail&history={crop}&{NONCE}");
    let (status, page, _) = tiny.asked(&body).await;
    assert_eq!(status, 200);
    assert!(page.contains(".jpg?w=128&h=128"), "{page}");
    // An image over the byte limit cannot be loaded, so it is not saved.
    let mut big = Scene::of(Seed::Plain);
    big.bytes = Some(1000);
    let (status, page, _) = big.asked(&save("all")).await;
    assert_eq!(status, 200);
    assert!(page.contains("Unable to create new image."), "{page}");
    // A file that is no image is not loaded: a crop says so, and a save is not ported.
    let mut text = Scene::of(Seed::Plain);
    text.file = Some(b"not an image".to_vec());
    assert_eq!(text.asked(&save("all")).await.0, 501);
    let (status, page, _) = text.asked(&cropping(SQUARE)).await;
    assert_eq!(status, 200);
    assert_eq!(
        page,
        r#"{"success":false,"data":{"message":"Image could not be processed."}}"#
    );
    // A file in the uploads folder itself is cropped beside it.
    let mut root = Scene::of(Seed::Plain);
    root.at_root = true;
    let (status, page, _) = root.asked(&cropping(SQUARE)).await;
    assert_eq!(status, 200);
    assert!(page.contains(r#""filename":"cropped-photo.jpg""#), "{page}");
    // A parent with no title names the crop after its file.
    let mut untitled = Scene::of(Seed::Plain);
    untitled.sql = "UPDATE wp_posts SET post_title = '' WHERE ID = 9301";
    let (status, page, _) = untitled.asked(&cropping(SQUARE)).await;
    assert_eq!(status, 200);
    assert!(page.contains(r#""title":"cropped-photo.jpg""#), "{page}");
}

/// The editor's thumbnail settings need the thumbnail the metadata names.
#[tokio::test(flavor = "multi_thread")]
async fn the_thumbnail_settings_need_a_thumbnail_to_show() {
    let panel = format!("action=image-editor&postid=9301&{NONCE}");
    let no_file = "DELETE FROM wp_postmeta WHERE post_id = 9301 AND meta_key = '_wp_attached_file';\nUPDATE wp_posts SET guid = '' WHERE ID = 9301;";
    for (seed, sql, shown) in [
        (Seed::Plain, "", true),
        (Seed::NoSizes, "", false),
        (Seed::BadSizes, "", false),
        (Seed::NoThumbnail, "", false),
        (Seed::BlankThumbnail, "", true),
        (Seed::Plain, no_file, false),
    ] {
        let mut scene = Scene::of(seed).with(sql);
        scene.separately = true;
        let (status, page, _) = scene.asked(&panel).await;
        assert_eq!(status, 200, "{seed:?}");
        assert_eq!(
            page.contains("Thumbnail Settings"),
            shown,
            "{seed:?} {page}"
        );
    }
}
