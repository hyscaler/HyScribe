// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::uploads::tests::in_bucket;

fn corpus(name: &str) -> Vec<u8> {
    crate::uploads::tests::corpus(name).to_vec()
}

fn folder(dir: &std::path::Path) -> Uploads {
    let limits = hyscribe_config::ImageLimits {
        bytes: 64,
        ..hyscribe_config::ImageLimits::default()
    };
    Uploads::new(dir.into(), 1 << 20, limits)
}

/// A name takes the picture's own type, whatever its folder is called.
#[test]
fn a_picture_keeps_its_type() {
    let png = corpus("rgb.png");
    assert!(names_type_of("a.png", &png));
    assert!(names_type_of("x.jpg/a.PNG", &png));
    assert!(names_type_of("a.jpeg", &corpus("small.jpg")));
    for name in ["a.jpg", "a", "a.php", "a.png/b.gif"] {
        assert!(!names_type_of(name, &png), "{name}");
    }
    assert!(!names_type_of("a.txt", b"no picture"));
    assert!(!names_type_of("a", b"no picture"));
}

/// A picture is read as visitors are served it: not a hidden name, a path
/// leading out, a data export, a link or a folder; one in a folder kept from
/// the web only as the extension's own; and a byte past the limit is read.
#[test]
fn a_picture_is_one_a_visitor_is_served() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("uploads");
    for folder in ["kept", "2026/12", super::super::EXPORTS] {
        std::fs::create_dir_all(base.join(folder)).unwrap();
    }
    std::fs::write(base.join("kept/.htaccess"), "deny from all").unwrap();
    std::fs::write(dir.path().join("out.png"), "out").unwrap();
    let export = format!("{}/x.png", super::super::EXPORTS);
    for file in ["kept/a.png", "2026/12/a.png", "2026/12/.a.png", &export] {
        std::fs::write(base.join(file), "picture").unwrap();
    }
    let uploads = folder(&base);
    let picture = Some(b"picture".to_vec());
    assert_eq!(uploads.picture("2026/12/a.png", false), picture);
    assert_eq!(uploads.picture("kept/a.png", false), None);
    assert_eq!(uploads.picture("kept/a.png", true), picture);
    for file in [
        "2026/12/.a.png",
        "../out.png",
        "2026//12/a.png",
        "/2026/12/a.png",
        "2026/12",
        "2026/12/gone.png",
        "gone/a.png",
        "",
        &export,
    ] {
        assert_eq!(uploads.picture(file, true), None, "{file}");
    }
    assert!(!base.join("gone").exists());
    std::fs::write(base.join("long.png"), [b'x'; 100]).unwrap();
    let read = uploads.picture("long.png", false).unwrap();
    assert_eq!(read.len(), 65);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.path().join("out.png"), base.join("link.png")).unwrap();
        assert_eq!(uploads.picture("link.png", true), None);
    }
}

/// A bucket's picture is read from it, never as a file of the extension's
/// own, which are the installation's folder's.
#[test]
fn a_bucket_s_picture_is_read_from_it() {
    let store = Arc::new(hyscribe_storage::memory::Memory::new());
    let uploads = in_bucket(&store, None);
    uploads
        .store
        .put("/2026/12", "a.png", b"picture", false)
        .unwrap();
    assert_eq!(
        uploads.picture("2026/12/a.png", false),
        Some(b"picture".to_vec())
    );
    assert_eq!(uploads.picture("2026/12/a.png", true), None);
}

/// Steps run on the pool, within the time they have.
#[test]
fn steps_run_on_the_pool() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = Uploads::new(
        dir.path().into(),
        1 << 20,
        hyscribe_config::ImageLimits::default(),
    );
    let png = corpus("rgb.png");
    let soon = Instant::now() + Duration::from_secs(600);
    let (edited, size) = uploads
        .stepped(png.clone(), vec![Step::Rotate(90.0)], soon)
        .unwrap();
    let read = getimagesize(&edited.bytes).unwrap();
    assert_eq!((read.width, read.height), size);
    let late = uploads.stepped(png, Vec::new(), Instant::now());
    assert_eq!(late, Err(Stop::Bounds));
}

/// A picture is written in the default uploads folder alone, and one whose
/// metadata is read in ways not ported is not written.
#[test]
fn a_picture_is_written_where_uploads_are() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = folder(dir.path());
    let edited = |bytes: Vec<u8>, mime| Edited { bytes, mime };
    let option = |path: &'static str| {
        move |name: &str| match name {
            "upload_path" => path.as_bytes().to_vec(),
            "siteurl" => b"http://x.test".to_vec(),
            "uploads_use_yearmonth_folders" => b"1".to_vec(),
            _ => Vec::new(),
        }
    };
    let at = ("2026-12-22 08:00:00", "a.png");
    let png = || edited(corpus("rgb.png"), "image/png");
    let elsewhere = uploads.write_picture(&option("/srv/files"), at, png());
    let why = "only the default uploads folder is served".to_string();
    assert_eq!(elsewhere.unwrap_err(), why);
    let mut xmp = corpus("small.jpg");
    xmp.extend(b"<x:xmpmeta><Iptc4xmpCore:AltTextAccessibility/></x:xmpmeta>");
    let unread = uploads.write_picture(&option(""), at, edited(xmp, "image/jpeg"));
    let why = "the picture's metadata is not served by this host yet";
    assert_eq!(unread.unwrap_err(), why);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    let written = uploads.write_picture(&option(""), at, png()).unwrap();
    assert_eq!(written.file, "2026/12/a.png");
    assert_eq!(
        written.url,
        b"http://x.test/wp-content/uploads/2026/12/a.png"
    );
    assert_eq!(
        (written.mime.as_str(), &written.name[..]),
        ("image/png", &b"a.png"[..])
    );
    assert_eq!(
        std::fs::read(dir.path().join(&written.file)).unwrap(),
        written.bytes
    );
    // A file in the place of the folder.
    std::fs::write(dir.path().join("2025"), "").unwrap();
    let late = uploads.write_picture(&option(""), ("2025-01-01 00:00:00", "a.png"), png());
    assert_eq!(late.unwrap_err(), "a.png was not written");
}
