// SPDX-License-Identifier: AGPL-3.0-or-later

//! The edit's file and rows where the golden of the route cannot show them:
//! the names, the metadata, each stop of the file's edit and each statement
//! of the two actions that fails.

use hyscribe_config::{Constants, ImageLimits, Mode};
use hyscribe_db::Connection;
use hyscribe_model::Post;
use hyscribe_rest::Modifier;
use hyscribe_testkit::fixture_database;

use super::*;
use crate::now;
use crate::uploads::attach::upload_time;

const WHO: Who = Who {
    unfiltered_html: false,
    unfiltered_upload: false,
};

fn corpus(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/../hyscribe-image/tests/corpus/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(path).unwrap()
}

fn text(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

fn key(name: &str) -> Key {
    Key::String(name.as_bytes().to_vec())
}

fn array(entries: &[(&str, Value)]) -> Value {
    let entries = entries
        .iter()
        .map(|(name, value)| (key(name), value.clone()));
    Value::Array(entries.collect())
}

/// An edit of attachment 7, whose file is `2026/11/photo.jpg`.
fn edit() -> Edit {
    let image_meta = array(&[
        ("camera", text("Kept")),
        ("credit", text("Old credit")),
        ("title", text("")),
        ("orientation", text("6")),
        ("keywords", Value::Array(Vec::new())),
        ("copyright", text("Original")),
    ]);
    Edit {
        id: 7,
        modifiers: vec![Modifier::Rotate { angle: 90.0 }],
        title: None,
        caption: None,
        description: None,
        alt_text: None,
        post: None,
        file: "2026/11/photo.jpg".into(),
        original: Post {
            id: 7,
            title: b"Old title".to_vec(),
            excerpt: b"Old caption".to_vec(),
            content: b"Old text".to_vec(),
            ..Post::default()
        },
        alt: b"Old alt".to_vec(),
        meta: array(&[
            ("file", text("2026/11/photo.jpg")),
            ("image_meta", image_meta),
        ]),
        root: 0,
    }
}

/// The context of the oracle's user 1 writing now.
fn context() -> Context {
    Context {
        user: 1,
        can_publish: true,
        home: b"http://127.0.0.1:8081".to_vec(),
        upload_host: b"127.0.0.1:8081".to_vec(),
        unfiltered_html: false,
        is_admin: false,
        constants: Constants::default(),
        now: now(),
    }
}

/// A new uploads folder holding the corpus image `name` as `2026/11/photo.jpg`.
fn kept(name: &str) -> (tempfile::TempDir, Uploads) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("2026/11")).unwrap();
    std::fs::write(dir.path().join("2026/11/photo.jpg"), corpus(name)).unwrap();
    let uploads = Uploads::new(dir.path().into(), 64 << 20, ImageLimits::default());
    (dir, uploads)
}

#[test]
fn the_edited_file_is_named_as_php_names_it() {
    for (file, name) in [
        ("2026/11/photo.jpg", "photo-edited.jpg"),
        ("photo.jpg", "photo-edited.jpg"),
        ("2026/11/photo-edited.jpg", "photo-edited.jpg"),
        ("2026/11/photo-edited-3.jpg", "photo-edited.jpg"),
        ("2026/11/photo-edited-x.jpg", "photo-edited-x-edited.jpg"),
        ("2026/11/photo-edited-.jpg", "photo-edited--edited.jpg"),
        (
            "2026/11/photo-edited-1-2.jpg",
            "photo-edited-1-2-edited.jpg",
        ),
        ("2026/11/photo-3.jpg", "photo-3-edited.jpg"),
        ("2026/11/my.photo.png", "my.photo-edited.png"),
        ("2026/11/photo", "photo-edited."),
    ] {
        assert_eq!(edited_name(file), name, "{file}");
    }
}

#[test]
fn the_edited_metadata_keeps_what_the_new_image_lacks() {
    let image_meta = array(&[
        ("camera", text("")),
        ("credit", text("New credit")),
        ("title", text("")),
        ("orientation", text("1")),
    ]);
    let new = array(&[
        ("width", Value::Int(10)),
        ("image_meta", image_meta),
        ("parent_image", text("stale")),
    ]);
    let meta = edited_meta(&new, &edit());
    let image_meta = array(&[
        ("camera", text("Kept")),
        ("credit", text("New credit")),
        ("title", text("")),
        ("orientation", Value::Int(1)),
        ("copyright", text("Original")),
    ]);
    // The original's orientation of 6 fills none, as the new image has one
    // that is not empty; empty values of the original are not copied, and
    // the parent image replaces any in place.
    let parent = array(&[
        ("attachment_id", text("7")),
        ("file", text("2026/11/photo.jpg")),
    ]);
    let expected = array(&[
        ("width", Value::Int(10)),
        ("image_meta", image_meta),
        ("parent_image", parent.clone()),
    ]);
    assert_eq!(meta, expected);
    // An image with no orientation of its own takes none from the original
    // that it would reset: it gains the original's and has it reset.
    let bare = array(&[("image_meta", array(&[("orientation", text("0"))]))]);
    let meta = edited_meta(&bare, &edit());
    let fields = meta.get_str("image_meta").unwrap();
    assert_eq!(fields.get_str("orientation"), Some(&Value::Int(1)));
    assert_eq!(fields.get_str("camera"), Some(&text("Kept")));
    assert_eq!(meta.get_str("parent_image"), Some(&parent));
    // No `image_meta` on either side leaves it out; metadata that is no array is none.
    let plain = array(&[("width", Value::Int(10))]);
    let meta = edited_meta(
        &plain,
        &Edit {
            meta: Value::Null,
            ..edit()
        },
    );
    assert_eq!(meta.get_str("image_meta"), None);
    assert_eq!(meta.get_str("parent_image"), Some(&parent));
    assert_eq!(edited_meta(&Value::Null, &edit()).get_str("width"), None);
}

#[test]
fn each_stop_of_the_edit_is_php_s_error() {
    let error = |stopped| refused_by(stopped);
    assert_eq!(error(Stopped::Unported), Refused::Unported);
    assert_eq!(
        error(Stopped::Load),
        Refused::Error(
            "rest_unknown_image_file_type",
            "Unable to edit this image.",
            500
        )
    );
    assert_eq!(
        error(Stopped::Rotate),
        Refused::Error(
            "rest_image_rotation_failed",
            "Unable to rotate this image.",
            500
        )
    );
    assert_eq!(
        error(Stopped::Crop),
        Refused::Error("rest_image_crop_failed", "Unable to crop this image.", 500)
    );
    assert_eq!(
        error(Stopped::Budget),
        Refused::Error("rest_invalid_param", "Invalid parameter(s): modifiers", 400)
    );
    assert_eq!(
        error(Stopped::Save),
        Refused::Error("image_save_error", "Image Editor Save Failed", 500)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_edit_writes_its_file_and_takes_its_fields() {
    let site = crate::tests::oracle_site().await;
    let time = upload_time(&site, None, now());
    let (dir, uploads) = kept("photo.jpg");
    let month = month_of(&time);
    let prepared = uploads.edited(&site, &edit(), (&time, WHO)).unwrap();
    // Written beside the month's other files, under the edited name, and
    // numbered past an earlier one.
    assert_eq!(prepared.handled.file, format!("{month}/photo-edited.jpg"));
    assert!(dir.path().join(&prepared.handled.file).is_file());
    assert_eq!(prepared.handled.mime, "image/jpeg");
    let again = uploads.edited(&site, &edit(), (&time, WHO)).unwrap();
    assert_eq!(again.handled.file, format!("{month}/photo-edited-1.jpg"));
    // The original's title, caption, description and alt text, and no parent.
    let args = &prepared.args;
    assert_eq!(
        (
            &args.title[..],
            &args.excerpt[..],
            &args.content[..],
            args.parent
        ),
        (&b"Old title"[..], &b"Old caption"[..], &b"Old text"[..], 0)
    );
    assert_eq!(
        (&prepared.alt[..], prepared.alt_text),
        (&b"Old alt"[..], None)
    );
    // The request's own, and an alt text that is empty to PHP gives none.
    let own = Edit {
        title: Some(b"T".to_vec()),
        caption: Some(Vec::new()),
        description: Some(b"D".to_vec()),
        alt_text: Some(b" <b>A</b> ".to_vec()),
        post: Some(9),
        ..edit()
    };
    let prepared = uploads.edited(&site, &own, (&time, WHO)).unwrap();
    let args = &prepared.args;
    assert_eq!(
        (
            &args.title[..],
            &args.excerpt[..],
            &args.content[..],
            args.parent
        ),
        (&b"T"[..], &b""[..], &b"D"[..], 9)
    );
    assert_eq!(prepared.alt, b"A");
    // A negative `post` clamps to 0 as `wp_posts.post_parent` is unsigned,
    // never its absolute value.
    let negative = Edit {
        post: Some(-5),
        ..edit()
    };
    let prepared = uploads.edited(&site, &negative, (&time, WHO)).unwrap();
    assert_eq!(prepared.args.parent, 0);
    for alt in [&b"0"[..], b"", b" "] {
        let empty = Edit {
            alt_text: Some(alt.to_vec()),
            ..edit()
        };
        let prepared = uploads.edited(&site, &empty, (&time, WHO)).unwrap();
        assert!(prepared.alt.is_empty(), "{alt:?}");
    }
    // The image an edit stops at leaves no file.
    let before = listing(dir.path());
    let turn = |angle| Edit {
        modifiers: vec![Modifier::Rotate { angle }],
        ..edit()
    };
    let crop = Modifier::Crop {
        left: 100.0,
        top: 0.0,
        width: 50.0,
        height: 50.0,
    };
    let past = Edit {
        modifiers: vec![crop],
        ..edit()
    };
    let gone = Edit {
        file: "2026/11/gone.jpg".into(),
        ..edit()
    };
    let stops = [
        (turn(f64::INFINITY), refused_by(Stopped::Rotate)),
        (gone, Refused::Unported),
        (past, refused_by(Stopped::Crop)),
    ];
    for (edit, refused) in stops {
        let got = uploads.edited(&site, &edit, (&time, WHO)).unwrap_err();
        assert_eq!(got, refused);
    }
    assert_eq!(listing(dir.path()), before);
    // An image over the byte limit is not loaded.
    let limits = ImageLimits {
        bytes: 100,
        ..ImageLimits::default()
    };
    let small = Uploads::new(dir.path().into(), 64 << 20, limits);
    let got = small.edited(&site, &edit(), (&time, WHO)).unwrap_err();
    assert_eq!(got, refused_by(Stopped::Load));
    // An image of as many bytes as the limit is loaded, one more is not.
    let size = std::fs::metadata(dir.path().join("2026/11/photo.jpg"))
        .unwrap()
        .len();
    let held = |bytes| {
        let limits = ImageLimits {
            bytes,
            ..ImageLimits::default()
        };
        Uploads::new(dir.path().into(), 64 << 20, limits)
    };
    assert!(held(size).edited(&site, &edit(), (&time, WHO)).is_ok());
    let got = held(size - 1).edited(&site, &edit(), (&time, WHO));
    assert_eq!(got.unwrap_err(), refused_by(Stopped::Load));
}

/// A folder that cannot take the file is `image_save_error`.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_that_cannot_be_written_is_php_s_save_error() {
    use std::os::unix::fs::PermissionsExt as _;
    let site = crate::tests::oracle_site().await;
    let time = upload_time(&site, None, now());
    let (dir, uploads) = kept("photo.jpg");
    let folder = dir.path().join(month_of(&time));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o555)).unwrap();
    let got = uploads.edited(&site, &edit(), (&time, WHO));
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(got.unwrap_err(), refused_by(Stopped::Save));
}

/// Hooks that add to the metadata of an edited image and record who asked.
struct Hooked(std::sync::Mutex<Vec<(u64, u64)>>);

impl hyscribe_image::hooks::Hooks for Hooked {
    fn wp_edited_image_metadata(&self, meta: Value, attachment: u64, original: u64) -> Value {
        self.0.lock().unwrap().push((attachment, original));
        let Value::Array(mut entries) = meta else {
            return meta;
        };
        entries.push((key("hooked"), Value::Bool(true)));
        Value::Array(entries)
    }
}

impl crate::uploads::UploadHooks for Hooked {}

/// The attachment's meta keys and the edit root and metadata it holds.
async fn rows(outer: &mut Connection, id: u64) -> Vec<(String, Vec<u8>)> {
    let sql = "SELECT meta_key, meta_value FROM wp_postmeta WHERE post_id = ? ORDER BY meta_id";
    sqlx::query_as(sql)
        .bind(id)
        .fetch_all(&mut *outer)
        .await
        .unwrap()
}

/// The edit's two actions write the rows PHP writes in its order, the edit
/// root the attachment's own or its chain's, and each stops whole at any
/// statement that fails, the file left where the insert does, as PHP leaves it.
#[tokio::test(flavor = "multi_thread")]
async fn the_edit_s_actions_write_its_rows_and_stop_whole() {
    let _alone = hyscribe_testkit::writes::turn().await;
    use sqlx::Connection as _;
    let site = crate::tests::oracle_site().await;
    let writer = hyscribe_db::Writer::open(&fixture_database(), Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let db = fixture_database();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let time = upload_time(&site, None, now());
    let (ctx, hooks) = (context(), std::sync::Arc::new(Hooked(Default::default())));
    for (root, expected) in [(0, "7"), (5, "5")] {
        let (dir, uploads) = kept("photo.jpg");
        let uploads = uploads.with_hooks(hooks.clone());
        let edit = Edit { root, ..edit() };
        let prepared = uploads.edited(&site, &edit, (&time, WHO)).unwrap();
        let mut conn = Connection::connect_with(&options).await.unwrap();
        let mut outer = conn.begin().await.unwrap();
        let actions = Actions::On(&writer, &mut outer, None);
        let id = uploads
            .complete_edit(&site, actions, &ctx, (&prepared, &edit))
            .await
            .unwrap();
        let rows = rows(&mut outer, id).await;
        let keys: Vec<&str> = rows.iter().map(|(key, _)| key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "_wp_attached_file",
                "_wp_attachment_image_alt",
                "_wp_attachment_metadata",
                "_wp_attachment_edit_root_id"
            ]
        );
        assert_eq!(rows[3].1, expected.as_bytes());
        let meta = unserialize_text(&rows[2].1);
        assert!(
            meta.contains("hooked") && meta.contains("parent_image"),
            "{meta}"
        );
        assert_eq!(hooks.0.lock().unwrap().last(), Some(&(id, 7)));
        drop(dir);
    }
    for action in 0..2 {
        for statements in 0.. {
            let (dir, uploads) = kept("photo.jpg");
            let prepared = uploads.edited(&site, &edit(), (&time, WHO)).unwrap();
            let mut conn = Connection::connect_with(&options).await.unwrap();
            let mut outer = conn.begin().await.unwrap();
            let actions = Actions::On(&writer, &mut outer, Some((action, statements)));
            let done = uploads
                .complete_edit(&site, actions, &ctx, (&prepared, &edit()))
                .await;
            let Err(refused) = done else {
                break;
            };
            assert!(matches!(refused, Refused::Failed(_)), "{refused:?}");
            // PHP's edit returns the insert's error and leaves its file.
            let left = dir.path().join(&prepared.handled.file).exists();
            assert!(left, "{action} {statements}");
        }
    }
    // An insert refused for invalid UTF-8 leaves the `-edited` file too.
    {
        let (dir, uploads) = kept("photo.jpg");
        let bad = Edit {
            title: Some(b"bad\xff".to_vec()),
            ..edit()
        };
        let prepared = uploads.edited(&site, &bad, (&time, WHO)).unwrap();
        let mut conn = Connection::connect_with(&options).await.unwrap();
        let mut outer = conn.begin().await.unwrap();
        let actions = Actions::On(&writer, &mut outer, None);
        let done = uploads
            .complete_edit(&site, actions, &ctx, (&prepared, &bad))
            .await;
        assert!(matches!(done, Err(Refused::Invalid(_))), "{done:?}");
        assert!(dir.path().join(&prepared.handled.file).exists());
    }
    // Where the folder locks, the attachment is kept without its sizes.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let (dir, uploads) = kept("photo.jpg");
        let folder = dir.path().join(month_of(&time));
        let uploads = uploads.with_hooks(Arc::new(Locks(folder.clone())));
        let prepared = uploads.edited(&site, &edit(), (&time, WHO)).unwrap();
        let mut conn = Connection::connect_with(&options).await.unwrap();
        let mut outer = conn.begin().await.unwrap();
        let actions = Actions::On(&writer, &mut outer, None);
        let done = uploads
            .complete_edit(&site, actions, &ctx, (&prepared, &edit()))
            .await;
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
        let rows = rows(&mut outer, done.unwrap()).await;
        let meta = unserialize_text(&rows[2].1);
        assert!(meta.contains("s:5:\"sizes\";a:0:{}"), "{meta}");
    }
    // An edited image without even its first metadata stops the edit.
    {
        let (_dir, uploads) = kept("photo.jpg");
        let mut prepared = uploads.edited(&site, &edit(), (&time, WHO)).unwrap();
        prepared.handled.bytes = crate::uploads::tests::with_xmp();
        let mut conn = Connection::connect_with(&options).await.unwrap();
        let mut outer = conn.begin().await.unwrap();
        let actions = Actions::On(&writer, &mut outer, None);
        let done = uploads
            .complete_edit(&site, actions, &ctx, (&prepared, &edit()))
            .await;
        let none = Refused::Failed("no metadata was made".into());
        assert_eq!(done, Err(none));
    }
    // A site whose sizes cannot be written stops with that reason.
    let (dir, uploads) = kept("photo.jpg");
    let prepared = uploads.edited(&site, &edit(), (&time, WHO)).unwrap();
    let mut conn = Connection::connect_with(&options).await.unwrap();
    let mut outer = conn.begin().await.unwrap();
    sqlx::query("UPDATE wp_options SET option_value = '1' WHERE option_name = 'db_version'")
        .execute(&mut *outer)
        .await
        .unwrap();
    let actions = Actions::On(&writer, &mut outer, None);
    let done = uploads
        .complete_edit(&site, actions, &ctx, (&prepared, &edit()))
        .await;
    assert!(done.is_err());
    // The edit's last action is refused on that database too.
    let generated = uploads.generate(&site, &prepared.handled, 1).unwrap();
    let refused = writer.begin_on(&mut outer).await;
    assert!(saved(refused, 1, &generated, 7).await.is_err());
    drop(dir);
}

/// Hooks that lock `0`, the folder of the month, once an attachment is
/// inserted, so that its sizes cannot be written.
#[cfg(unix)]
struct Locks(std::path::PathBuf);

#[cfg(unix)]
impl hyscribe_image::hooks::Hooks for Locks {}

#[cfg(unix)]
impl crate::uploads::UploadHooks for Locks {
    fn add_attachment(&self, _id: u64) {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o500)).unwrap();
    }
}

/// What the metadata row says, as text.
fn unserialize_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Every file under `dir`, sorted.
fn listing(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            match path.is_dir() {
                true => folders.push(path),
                false => found.push(path),
            }
        }
    }
    found.sort();
    found
}

/// The folder of the month `time` is in.
fn month_of(time: &str) -> String {
    time.get(..7).unwrap().replace('-', "/")
}

/// An image kept in a bucket is read from it and its edit put beside it:
/// the store behind the uploads is all the edit reads and writes through.
#[tokio::test(flavor = "multi_thread")]
async fn an_image_in_a_bucket_is_edited_in_the_bucket() {
    let store = Arc::new(hyscribe_storage::memory::Memory::new());
    store.insert("site/uploads/2026/11/photo.jpg", &corpus("small.jpg"));
    let uploads = crate::uploads::tests::in_bucket(&store, None);
    let site = crate::tests::oracle_site().await;
    let time = upload_time(&site, None, now());
    let turned = Edit {
        modifiers: vec![Modifier::Rotate { angle: 45.0 }],
        ..edit()
    };
    let prepared = uploads.edited(&site, &turned, (&time, WHO)).unwrap();
    let key = format!("site/uploads/{}", prepared.handled.file);
    let objects = store.objects();
    let made = &objects[&key];
    let size = hyscribe_image::header::getimagesize(&made.bytes).unwrap();
    // The turn of 120 by 90 pixels PHP made 150 by 150.
    assert_eq!((size.width, size.height), (150, 150));
    assert!(prepared.handled.file.ends_with("-edited.jpg"));
    // An image the bucket lacks is PHP's to fetch by its URL.
    let gone = Edit {
        file: "2026/11/gone.jpg".into(),
        ..turned
    };
    let refused = uploads.edited(&site, &gone, (&time, WHO)).unwrap_err();
    assert_eq!(refused, Refused::Unported);
}
