// SPDX-License-Identifier: AGPL-3.0-or-later

//! The classic editor's files: the new file and sizes of a save, and the
//! cropped file, on a folder and in a bucket, and what they refuse.

use std::sync::Arc;

use hyscribe_config::ImageLimits;
use hyscribe_image::history::Change;

use super::*;

fn corpus(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/../hyscribe-image/tests/corpus/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(path).unwrap()
}

fn option(name: &str) -> Vec<u8> {
    match name {
        "siteurl" | "home" => b"http://wp.test".to_vec(),
        _ => Vec::new(),
    }
}

fn thumbnail() -> SubSize {
    SubSize {
        name: "thumbnail".into(),
        width: 150,
        height: 150,
        crop: Crop::centre(),
    }
}

fn save(edit: Edit) -> Save {
    Save {
        edit,
        meta_ok: true,
        suffix: 1_700_000_000_123,
        sizes: vec![thumbnail()],
    }
}

fn turn() -> Edit {
    Edit::History(vec![Change::Rotate(90)])
}

fn folder() -> (tempfile::TempDir, Uploads) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("2026/12")).unwrap();
    std::fs::write(dir.path().join("2026/12/photo.jpg"), corpus("photo.jpg")).unwrap();
    let uploads = Uploads::new(dir.path().into(), 8 << 20, ImageLimits::default());
    (dir, uploads)
}

fn names(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir.join("2026/12"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// A save writes the new file and the sizes named after it, numbered past a
/// file already there, and refuses what PHP refuses.
#[test]
fn a_save_writes_its_files_beside_the_original() {
    let (dir, uploads) = folder();
    let done = uploads
        .saved_edit("2026/12/photo.jpg", save(turn()))
        .unwrap();
    assert_eq!(done.full.path, "2026/12/photo-e1700000000123.jpg");
    assert_eq!(
        names(dir.path()),
        [
            "photo-e1700000000123-150x150.jpg",
            "photo-e1700000000123.jpg",
            "photo.jpg"
        ]
    );
    // The next save, with the same suffix, is numbered past the file there.
    let again = uploads
        .saved_edit("2026/12/photo.jpg", save(turn()))
        .unwrap();
    assert_eq!(again.full.path, "2026/12/photo-e1700000000124.jpg");
    // A file the written one replaces is deleted as PHP deletes it.
    uploads.delete_written(&again.full.path);
    assert!(!dir.path().join(&again.full.path).exists());
    // A file the folder lacks is PHP's to fetch by its URL; a scale past
    // the original and a save with nothing to do are PHP's messages.
    let gone = uploads.saved_edit("2026/12/gone.jpg", save(turn()));
    assert_eq!(gone.unwrap_err(), Failure::Stopped(Stopped::Unported));
    let larger = Edit::Scale {
        width: 9999,
        height: 1,
    };
    let refused = uploads.saved_edit("2026/12/photo.jpg", save(larger));
    assert_eq!(refused.unwrap_err(), Failure::Message(classic::LARGER));
    let nothing = uploads.saved_edit("2026/12/photo.jpg", save(Edit::Nothing));
    assert_eq!(nothing.unwrap_err(), Failure::Message(classic::NOTHING));
}

/// The files of the bucket are all the edit reads and writes.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_and_a_crop_in_a_bucket_stay_in_the_bucket() {
    let store = Arc::new(hyscribe_storage::memory::Memory::new());
    store.insert("site/uploads/2026/12/photo.jpg", &corpus("photo.jpg"));
    let uploads = crate::uploads::tests::in_bucket(&store, None);
    let done = uploads
        .saved_edit("2026/12/photo.jpg", save(turn()))
        .unwrap();
    let objects = store.objects();
    assert!(objects.contains_key("site/uploads/2026/12/photo-e1700000000123.jpg"));
    assert!(objects.contains_key("site/uploads/2026/12/photo-e1700000000123-150x150.jpg"));
    assert_eq!(done.sizes.len(), 1);
    let rect = [10, 20, 200, 200, 100, 100];
    let cropped = uploads.cropped(&option, "2026/12/photo.jpg", rect);
    let cropped = cropped.unwrap().unwrap();
    assert_eq!(cropped.file, "2026/12/cropped-photo.jpg");
    assert!(
        store
            .objects()
            .contains_key("site/uploads/2026/12/cropped-photo.jpg")
    );
    assert_eq!(
        cropped.url,
        b"http://wp.test/wp-content/uploads/2026/12/cropped-photo.jpg"
    );
}

/// A crop is numbered past the files there, and stops where PHP's cropper
/// would not give the image Imagick reads, or where it is not ported.
#[test]
fn a_crop_is_written_beside_the_original_or_refused() {
    let (dir, uploads) = folder();
    let rect = [0, 0, 100, 100, 0, 0];
    let first = uploads.cropped(&option, "2026/12/photo.jpg", rect);
    assert_eq!(first.unwrap().unwrap().file, "2026/12/cropped-photo.jpg");
    let second = uploads.cropped(&option, "2026/12/photo.jpg", rect);
    assert_eq!(second.unwrap().unwrap().file, "2026/12/cropped-photo-1.jpg");
    assert_eq!(
        names(dir.path()),
        ["cropped-photo-1.jpg", "cropped-photo.jpg", "photo.jpg"]
    );
    // A file in the uploads folder itself, on a site with no month folders,
    // is cropped beside it.
    std::fs::write(dir.path().join("top.jpg"), corpus("photo.jpg")).unwrap();
    let top = uploads.cropped(&option, "top.jpg", rect).unwrap().unwrap();
    assert_eq!(top.file, "cropped-top.jpg");
    assert!(dir.path().join("cropped-top.jpg").is_file());
    // A selection with no area and a missing file are not ported.
    for (file, rect) in [
        ("2026/12/photo.jpg", [0, 0, 0, 5, 0, 0]),
        ("2026/12/photo.jpg", [0, 0, 5, 0, 0, 0]),
        ("2026/12/gone.jpg", [0, 0, 5, 5, 0, 0]),
    ] {
        let refused = uploads.cropped(&option, file, rect);
        assert_eq!(refused.unwrap_err(), Stopped::Unported, "{file}");
    }
    // A file that is no image is no crop.
    std::fs::write(dir.path().join("2026/12/text.jpg"), b"not an image").unwrap();
    let none = uploads.cropped(&option, "2026/12/text.jpg", [0, 0, 5, 5, 0, 0]);
    assert!(none.unwrap().is_none());
}

/// The size a crop is scaled to is the request's own, so one over the image
/// limits is refused before it is made; a selection beside the image is a blank canvas of it.
#[test]
fn a_crop_s_size_is_held_to_the_image_limits() {
    let (dir, mut uploads) = folder();
    let file = "2026/12/photo.jpg";
    let bytes = corpus("photo.jpg");
    let size = hyscribe_image::header::getimagesize(&bytes).unwrap();
    let (width, height) = (size.width, size.height);
    for rect in [
        [0, 0, 10, 10, 60_000, 60_000],
        [0, 0, 10, 10, u32::MAX, 1],
        [0, 0, 10, u32::MAX, 1, 0],
        [0, 0, u32::MAX, 10, 0, 1],
    ] {
        let refused = uploads.cropped(&option, file, rect).unwrap();
        assert!(refused.is_none(), "{rect:?}");
    }
    // A selection beside the image is cropped blank only to a size asked for.
    for rect in [
        [width, 0, 5, 5, 0, 0],
        [0, height, 5, 5, 0, 5],
        [0, height, 5, 5, 5, 0],
    ] {
        let beside = uploads.cropped(&option, file, rect);
        assert_eq!(beside.unwrap_err(), Stopped::Unported, "{rect:?}");
    }
    let huge = uploads.cropped(&option, file, [width, 0, 5, 5, 60_000, 60_000]);
    assert!(huge.unwrap().is_none());
    assert_eq!(names(dir.path()), ["photo.jpg"]);
    let blank = uploads
        .cropped(&option, file, [width, 0, 5, 5, 4, 3])
        .unwrap()
        .unwrap();
    let size = hyscribe_image::header::getimagesize(&blank.bytes).unwrap();
    assert_eq!((size.width, size.height), (4, 3));
    // Not for an image that is a palette or neither JPEG nor PNG.
    for name in ["indexed.png", "still.gif"] {
        std::fs::write(dir.path().join("2026/12").join(name), corpus(name)).unwrap();
        let file = format!("2026/12/{name}");
        let refused = uploads.cropped(&option, &file, [9999, 0, 5, 5, 4, 3]);
        assert_eq!(refused.unwrap_err(), Stopped::Unported, "{name}");
    }
    std::fs::write(dir.path().join("2026/12/rgba.png"), corpus("rgba.png")).unwrap();
    let clear = uploads.cropped(&option, "2026/12/rgba.png", [9999, 0, 5, 5, 4, 3]);
    let clear = clear.unwrap().unwrap();
    assert_eq!(clear.mime, "image/png");
    let size = hyscribe_image::header::getimagesize(&clear.bytes).unwrap();
    assert_eq!((size.width, size.height), (4, 3));
    // The last pixel is of the image, and a size within the limits is made.
    for (rect, made) in [
        ([width - 1, height - 1, 5, 5, 0, 0], (1, 1)),
        ([0, 0, 10, 10, 20, 30], (20, 30)),
        ([0, 0, 10, 12, 20, 0], (20, 12)),
        ([0, 0, 10, 12, 0, 30], (10, 30)),
    ] {
        let cropped = uploads.cropped(&option, file, rect).unwrap().unwrap();
        let size = hyscribe_image::header::getimagesize(&cropped.bytes).unwrap();
        assert_eq!((size.width, size.height), made, "{rect:?}");
    }
    // Small at both ends, too large between the two passes that scale it.
    let memory = uploads.limits.memory;
    let pixels = u64::from(width) * u64::from(height);
    uploads.limits.memory = pixels * 45;
    let strip = [0, 0, 1, height, width * 5, 1];
    assert!(uploads.cropped(&option, file, strip).unwrap().is_none());
    let short = [0, 0, 1, 1, width * 5, 1];
    assert!(uploads.cropped(&option, file, short).unwrap().is_some());
    // A selection past an edge leaves the part inside the image alone.
    for past in [
        [0, height - 1, 1, height, width * 5, 1],
        [width - 1, 0, width * 2, 1, 1, width / 2],
    ] {
        let made = uploads.cropped(&option, file, past).unwrap();
        assert!(made.is_some(), "{past:?}");
    }
    uploads.limits.memory = memory;
    uploads.limits.width = 19;
    let over = uploads.cropped(&option, file, [0, 0, 10, 10, 20, 10]);
    assert!(over.unwrap().is_none());
}

/// A site icon gets the sizes `WP_Site_Icon` adds, after the registered ones.
#[test]
fn the_site_icon_adds_its_sizes() {
    let sizes = with_site_icon_sizes(vec![thumbnail()]);
    let names: Vec<&str> = sizes.iter().map(|size| size.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "thumbnail",
            "site_icon-270",
            "site_icon-192",
            "site_icon-180",
            "site_icon-64",
            "site_icon-32"
        ]
    );
    assert!(sizes[1..].iter().all(|size| size.width == 0));
}

/// A link inside the uploads is not followed to a file outside them.
#[cfg(unix)]
#[test]
fn a_link_out_of_the_uploads_is_not_followed() {
    let (dir, uploads) = folder();
    let outside = dir.path().join("secret.jpg");
    std::fs::write(&outside, corpus("photo.jpg")).unwrap();
    std::os::unix::fs::symlink(&outside, dir.path().join("2026/12/link.jpg")).unwrap();
    let saved = uploads.saved_edit("2026/12/link.jpg", save(turn()));
    assert_eq!(saved.unwrap_err(), Failure::Stopped(Stopped::Unported));
    let cropped = uploads.cropped(&option, "2026/12/link.jpg", [0, 0, 5, 5, 0, 0]);
    assert_eq!(cropped.unwrap_err(), Stopped::Unported);
    for escape in ["../secret.jpg", "2026/../../secret.jpg"] {
        let saved = uploads.saved_edit(escape, save(turn()));
        assert!(saved.is_err(), "{escape}");
    }
    assert_eq!(names(dir.path()), ["link.jpg", "photo.jpg"]);
}

/// A folder that cannot be written to saves nothing.
#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_written_saves_nothing() {
    use std::os::unix::fs::PermissionsExt as _;
    let (dir, uploads) = folder();
    let month = dir.path().join("2026/12");
    std::fs::set_permissions(&month, std::fs::Permissions::from_mode(0o555)).unwrap();
    let saved = uploads.saved_edit("2026/12/photo.jpg", save(turn()));
    let unwritable = std::fs::write(month.join("probe"), b"x").is_err();
    std::fs::set_permissions(&month, std::fs::Permissions::from_mode(0o755)).unwrap();
    // A superuser writes anyway, and the save then succeeds.
    match unwritable {
        true => assert_eq!(saved.unwrap_err(), Failure::Message(classic::UNSAVED)),
        false => assert!(saved.is_ok()),
    }
}
