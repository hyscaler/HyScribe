// SPDX-License-Identifier: AGPL-3.0-or-later

//! The edits over the scratch database, in an action and in a request.
//! What PHP writes for them is checked by the write oracle's
//! `admin-plugins-activate-images`.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use hyscribe_db::Writer;
use hyscribe_model::image_steps::Step;
use hyscribe_render::date::{Zone, format_unix};
use hyscribe_storage::memory::Memory;
use hyscribe_write::options::update_metadata;
use hyscribe_write::posts::{wp_insert_attachment, wp_insert_post};
use tokio::runtime::Handle;
use tokio::sync::mpsc;

use super::super::tests::{asked, posting, reader, saves, scratch, text};
use super::super::{Sent, Shown, Through, Viewer};
use super::*;
use crate::extensions::Theme;

fn corpus(name: &str) -> Vec<u8> {
    let path = "../hyscribe-image/tests/corpus";
    std::fs::read(format!("{}/{path}/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// An uploads folder with `rgb.png` as `a.png` and `own/a.png`.
fn uploads(dir: &Path) -> Arc<Uploads> {
    std::fs::create_dir(dir.join("own")).unwrap();
    for file in ["a.png", "own/a.png"] {
        std::fs::write(dir.join(file), corpus("rgb.png")).unwrap();
    }
    let limits = hyscribe_config::ImageLimits::default();
    Arc::new(Uploads::new(dir.into(), 1 << 20, limits))
}

/// An edit of `source` that turns it.
fn turn(source: ImageSource, target: ImageTarget) -> ImageEdit {
    ImageEdit {
        source,
        steps: vec![Step::Rotate(90.0)],
        target,
        time: Duration::from_secs(600),
    }
}

fn file(name: &str) -> ImageTarget {
    ImageTarget::File(name.into())
}

fn attachment(title: Option<Vec<u8>>, name: Option<&str>) -> ImageTarget {
    let title = title.map(|title| (Key::String(b"post_title".to_vec()), Value::String(title)));
    ImageTarget::Attachment {
        fields: Value::Array(title.into_iter().collect()),
        name: name.map(String::from),
    }
}

fn own() -> ImageSource {
    ImageSource::File("own/a.png".into())
}

fn error<T>(code: &str) -> Result<T, Unedited> {
    Err(Unedited::Error(code.into()))
}

/// Attachments of `a.png`: one attached to nothing, one to a published
/// post, one to a draft, one to a post that is gone, a private one, one
/// with no file and one of a file that is gone, by their IDs.
async fn attachments(writer: &Writer) -> [u64; 7] {
    let mut write = writer.begin().await.unwrap();
    let ctx = posting().context(&mut write, false).await.unwrap();
    let draft = PostArgs {
        title: b"Draft".to_vec(),
        status: "draft".into(),
        post_type: "post".into(),
        ..PostArgs::default()
    };
    let draft = wp_insert_post(&mut write, &ctx, draft).await.unwrap();
    let mut ids = [0; 7];
    let of = [
        (0, "inherit"),
        (1, "inherit"),
        (draft, "inherit"),
        (999_999, "inherit"),
        (0, "private"),
        (0, "inherit"),
        (0, "inherit"),
    ];
    for (id, (parent, status)) in ids.iter_mut().zip(of) {
        let args = PostArgs {
            parent,
            status: status.into(),
            ..PostArgs::default()
        };
        *id = wp_insert_attachment(&mut write, &ctx, args, "a.png")
            .await
            .unwrap();
    }
    let any = Value::String(Vec::new());
    let key = "_wp_attached_file";
    for (id, file) in [(ids[5], Value::Null), (ids[6], text("gone.png"))] {
        update_metadata(&mut write, Meta::Post, id, key, &file, &any)
            .await
            .unwrap();
    }
    write.commit().await.unwrap();
    ids
}

/// In an action, an attachment a visitor sees is edited and another only by
/// a user who may edit it; what is no attachment, or has no file, is not.
#[tokio::test(flavor = "multi_thread")]
async fn an_action_edits_the_attachments_its_user_sees() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    let edits = async |user: u64| {
        let posting = Posting {
            user,
            uploads: Some(uploads.clone()),
            ..posting()
        };
        let (writer, live) = scratch(Theme::new(true), Some(posting)).await;
        let ids = attachments(&writer).await;
        let mut answers = Vec::new();
        for (at, id) in ids.into_iter().chain([1, 888_888]).enumerate() {
            let target = file(&format!("own/{user}-{at}.png"));
            let edit = turn(ImageSource::Attachment(id), target);
            let answer = asked(&live, move |live| live.edited_image(&edit)).await;
            answers.push(match answer {
                Ok(_) => "saved".to_string(),
                Err(Unedited::Hidden(why)) => why.replace(&id.to_string(), "N"),
                Err(why) => format!("{why:?}").replace(&id.to_string(), "N"),
            });
        }
        answers
    };
    let none = r#"Invalid("N is no attachment")"#;
    let gone = r#"Error("error_loading_image")"#;
    let hidden = "the user does not see attachment N";
    assert_eq!(
        edits(1).await,
        [
            "saved", "saved", "saved", "saved", "saved", gone, gone, none, none
        ]
    );
    assert_eq!(
        edits(0).await,
        [
            "saved", "saved", hidden, "saved", hidden, gone, gone, none, none
        ]
    );
}

/// `save()`'s array of a file of the extension's own, never over a file
/// there or as another type, PHP's error for a step that fails and a
/// failure past the time.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_is_saved_as_php_answers() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let placing = Posting {
        uploads: Some(uploads(dir.path())),
        ..posting()
    };
    let (_, live) = scratch(Theme::new(true), Some(placing)).await;
    let edit = async |edit: ImageEdit| {
        asked(&live, move |live| {
            hyscribe_ext::Site::edit_image(live, &edit)
        })
        .await
    };
    let saved = edit(turn(own(), file("own/b.png"))).await.unwrap();
    let written = std::fs::read(dir.path().join("own/b.png")).unwrap();
    let size = hyscribe_image::header::getimagesize(&written).unwrap();
    let path = dir.path().join("own/b.png");
    let expected = [
        ("path", text(path.to_str().unwrap())),
        ("file", text("b.png")),
        ("width", Value::Int(size.width.into())),
        ("height", Value::Int(size.height.into())),
        ("mime-type", text("image/png")),
        ("filesize", Value::Int(written.len() as i64)),
    ];
    let expected = expected.map(|(key, value)| (Key::String(key.into()), value));
    assert_eq!(saved, Value::Array(expected.into()));
    let invalid = |why: &str| Err(Unedited::Invalid(why.into()));
    assert_eq!(
        edit(turn(own(), file("own/b.png"))).await,
        invalid("there is a file own/b.png")
    );
    assert_eq!(std::fs::read(path).unwrap(), written);
    let type_of = "is not a name of the picture's own type";
    for name in ["own/c.jpg", "own/c.php"] {
        let answer = edit(turn(own(), file(name))).await;
        assert_eq!(answer, invalid(&format!("{name} {type_of}")));
    }
    let folder = turn(own(), attachment(None, Some("own/c.png")));
    assert_eq!(edit(folder).await, invalid(&format!("own/c.png {type_of}")));
    // Nor is one saved after a source that names another type.
    std::fs::write(dir.path().join("own/x.php"), corpus("rgb.png")).unwrap();
    let source = ImageSource::File("own/x.php".into());
    let answer = edit(turn(source, attachment(None, None))).await;
    assert_eq!(answer, invalid(&format!("own/x.php {type_of}")));
    // A file stands where its folder would be.
    let answer = edit(turn(own(), file("a.png/c.png"))).await;
    assert!(matches!(answer, Err(Unedited::Failed(_))), "{answer:?}");
    let wide = Step::Resize {
        width: 9_000,
        height: 9_000,
        crop: Value::Bool(false),
    };
    let wide = ImageEdit {
        steps: vec![wide],
        ..turn(own(), file("own/d.png"))
    };
    assert_eq!(edit(wide).await, error("error_getting_dimensions"));
    let late = ImageEdit {
        time: Duration::ZERO,
        ..turn(own(), file("own/d.png"))
    };
    let why = "the edit takes too many pixels or too long";
    assert_eq!(edit(late).await, Err(Unedited::Failed(why.into())));
    assert!(!dir.path().join("own/d.png").exists());
}

/// A live site of a request of the scratch database, its uploads `uploads`
/// and its user `user`.
async fn requested(
    user: u64,
    uploads: Option<Arc<Uploads>>,
    options: &str,
) -> (Arc<Writer>, Arc<Live>, Arc<crate::Site>) {
    let (writer, _) = scratch(Theme::new(false), None).await;
    let site = crate::tests::classic::site_on(&saves(), options).await;
    let site = Arc::into_inner(site).unwrap();
    let site = Arc::new(crate::Site { uploads, ..site });
    let theme = Theme::new(false);
    theme.read_from(&site);
    let viewer = Viewer::showing(Shown::default());
    viewer.log_in(user, false);
    let through = Through::Own(
        Some(writer.clone()),
        reader().await,
        None,
        Handle::current(),
    );
    let live = Live(
        through,
        None,
        Arc::new(theme),
        Arc::default(),
        Arc::new(viewer),
        None,
        None,
        Arc::default(),
        None,
        Arc::default(),
        None,
        None,
    );
    (writer, Arc::new(live), site)
}

/// In a request, a user who uploads files saves an attachment in the folder
/// of the month, named after the picture with its size; a visitor edits
/// nothing. A write that fails leaves no file behind.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_s_user_who_uploads_saves_attachments() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    let (_, live, _site) = requested(0, Some(uploads.clone()), "").await;
    let edit = turn(own(), attachment(None, None));
    let answer = asked(&live, move |live| live.edited_image(&edit)).await;
    let why = "the user may not upload files";
    assert_eq!(answer, Err(Unedited::Hidden(why.into())));
    let (writer, live, _site) = requested(1, Some(uploads.clone()), "").await;
    let edit = turn(own(), attachment(Some(b"It\\'s".to_vec()), None));
    let saved = asked(&live, move |live| live.edited_image(&edit))
        .await
        .unwrap();
    let id = saved.to_int().unsigned_abs();
    let mut write = writer.begin().await.unwrap();
    let post = write.post(id).await.unwrap().unwrap();
    let file = write
        .meta_value(Meta::Post, id, "_wp_attached_file")
        .await
        .unwrap();
    let meta = write
        .meta_value(Meta::Post, id, "_wp_attachment_metadata")
        .await
        .unwrap();
    drop(write);
    let file = String::from_utf8(file.unwrap()).unwrap();
    let size =
        hyscribe_image::header::getimagesize(&std::fs::read(dir.path().join(&file)).unwrap())
            .map(|size| (size.width, size.height))
            .unwrap();
    let month = format_unix("Y/m", crate::now(), Zone::Utc);
    // A name like a size's own is numbered, as PHP numbers it.
    assert_eq!(file, format!("{month}/a-{}x{}-1.png", size.0, size.1));
    assert_eq!((&post.title[..], post.author), (&b"It's"[..], 1));
    assert_eq!(
        post.guid,
        format!("http://127.0.0.1:8081/wp-content/uploads/{file}").into_bytes()
    );
    assert!(
        String::from_utf8(meta.unwrap())
            .unwrap()
            .contains("thumbnail")
    );
    let folder = dir.path().join(&month);
    let count = || std::fs::read_dir(&folder).unwrap().count();
    let before = count();
    let edit = turn(own(), attachment(Some(vec![0xff]), Some("b.png")));
    let answer = asked(&live, move |live| live.edited_image(&edit)).await;
    assert!(matches!(answer, Err(Unedited::Failed(_))), "{answer:?}");
    assert_eq!(count(), before);
    let (_, live, _site) = requested(1, Some(uploads), "upload_path=%2Fsrv").await;
    let edit = turn(own(), attachment(None, None));
    let answer = asked(&live, move |live| live.edited_image(&edit)).await;
    let why = "only the default uploads folder is served";
    assert_eq!(answer, Err(Unedited::Failed(why.into())));
}

/// Where there is no uploads folder, no request's site or no writer,
/// nothing is edited.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_needs_a_site_with_uploads() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let failed = |why: &str| Err(Unedited::Failed(why.into()));
    let edit = || turn(own(), file("own/b.png"));
    let (_, live) = scratch(Theme::new(true), Some(posting())).await;
    let answer = asked(&live, move |live| live.edited_image(&edit())).await;
    assert_eq!(answer, failed("the site has no uploads folder"));
    let (_, live) = scratch(Theme::new(true), None).await;
    let answer = asked(&live, move |live| live.edited_image(&edit())).await;
    assert_eq!(answer, failed(super::super::UNSERVED));
    let dir = tempfile::tempdir().unwrap();
    let (_, live, _site) = requested(1, Some(uploads(dir.path())), "").await;
    let mut shadow = Arc::into_inner(live).unwrap();
    shadow.0 = Through::Own(None, reader().await, None, Handle::current());
    let shadow = Arc::new(shadow);
    let answer = asked(&shadow, move |live| live.edited_image(&edit())).await;
    assert_eq!(answer, failed(super::super::READ_ONLY));
}

/// Each statement of an edit that fails fails the call.
#[tokio::test(flavor = "multi_thread")]
async fn a_statement_that_fails_fails_the_edit() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    let (writer, _) = scratch(Theme::new(true), None).await;
    // Attached to a published post, whose status is read for no user.
    let id = attachments(&writer).await[1];
    let mut budget = 0;
    let saved = loop {
        let placing = Posting {
            user: 0,
            uploads: Some(uploads.clone()),
            ..posting()
        };
        let (sender, mut jobs) = mpsc::channel(1);
        let live = Live(
            Through::Action(sender, Arc::default()),
            None,
            Arc::new(Theme::new(true)),
            Arc::default(),
            Arc::default(),
            None,
            Some(placing),
            Arc::default(),
            None,
            Arc::default(),
            None,
            None,
        );
        let mut write = writer.begin().await.unwrap();
        write.fail_after(budget);
        let source = ImageSource::Attachment(id);
        let edit = turn(source, attachment(None, Some("made.png")));
        let edited = tokio::task::spawn_blocking(move || live.edited_image(&edit));
        while let Some(Sent::Job(job)) = jobs.recv().await {
            job(&mut write).await;
        }
        match edited.await.unwrap() {
            Err(Unedited::Failed(why)) if why.contains("budget is spent") => budget += 1,
            answer => break answer,
        }
    };
    assert!(saved.is_ok_and(|id| id.to_int() > 0));
    assert!(budget > 20, "{budget}");
}

/// A picture of a bucket is edited in the bucket; where making the sizes
/// stops, the call fails with the attachment and its file there, as PHP
/// leaves them.
#[tokio::test(flavor = "multi_thread")]
async fn a_bucket_s_attachments_are_edited_in_it() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let store = Arc::new(Memory::new());
    let uploads = crate::uploads::tests::in_bucket(&store, None);
    let uploads = uploads.with_hooks(Arc::new(crate::uploads::attach::tests::Stopping));
    let uploads = Arc::new(uploads);
    let (writer, live, _site) = requested(1, Some(uploads.clone()), "").await;
    let ids = attachments(&writer).await;
    let mut write = writer.begin().await.unwrap();
    let picture = hyscribe_image::edit::Edited {
        bytes: corpus("big.jpg"),
        mime: "image/jpeg",
    };
    let option = |_: &str| Vec::new();
    let at = ("2026-12-22 08:00:00", "big.jpg");
    let big = uploads.write_picture(&option, at, picture).unwrap();
    let any = Value::String(Vec::new());
    let key = "_wp_attached_file";
    update_metadata(&mut write, Meta::Post, ids[0], key, &text(&big.file), &any)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let edit = ImageEdit {
        steps: Vec::new(),
        ..turn(
            ImageSource::Attachment(ids[0]),
            attachment(None, Some("copy.jpg")),
        )
    };
    let answer = asked(&live, move |live| live.edited_image(&edit)).await;
    let why = r#"Failed("no metadata was made")"#;
    assert_eq!(answer, Err(Unedited::Failed(why.into())));
    let kept = store.objects();
    assert!(
        kept.keys().any(|key| key.ends_with("/copy.jpg")),
        "{:?}",
        kept.keys()
    );
}
