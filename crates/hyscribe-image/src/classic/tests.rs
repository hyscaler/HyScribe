// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::codec::{Kept, Limits, encode};
use crate::hooks::NoHooks;
use crate::pixels::Pixels;
use crate::subsizes::Crop;
use crate::tests::corpus;

fn job<'a>(bytes: &'a [u8], edit: Edit, taken: &'a HashSet<String>) -> Job<'a> {
    Job {
        bytes,
        file: "2026/12/rgb.png",
        edit,
        meta_ok: true,
        taken,
        suffix: 1_766_000_000_123,
        sizes: &[],
    }
}

fn run(job: &Job<'_>) -> Result<Done, Failure> {
    save(job, &Limits::default(), &NoHooks)
}

fn names(list: &[&str]) -> HashSet<String> {
    list.iter().map(|name| (*name).to_string()).collect()
}

/// A new file's name drops the `-e<digits>` of an earlier edit and goes up
/// past the files there.
#[test]
fn the_new_file_is_named_after_the_original_without_an_earlier_edit() {
    let none = names(&[]);
    assert_eq!(
        named("2026/12/a.jpg", &none, 5),
        ("2026/12/a-e5.jpg".into(), 5)
    );
    assert_eq!(named("a-e12.jpg", &none, 5), ("a-e5.jpg".into(), 5));
    assert_eq!(named("a-e.jpg", &none, 5), ("a-e-e5.jpg".into(), 5));
    assert_eq!(named("a-e1x.jpg", &none, 5), ("a-e1x-e5.jpg".into(), 5));
    assert_eq!(named("a", &none, 5), ("a-e5.".into(), 5));
    let taken = names(&["a-e5.jpg", "a-e6.jpg"]);
    assert_eq!(named("a-e5.jpg", &taken, 5), ("a-e7.jpg".into(), 7));
}

/// The scale answers PHP's errors before it makes anything.
#[test]
fn a_scale_past_the_original_or_off_its_ratio_is_refused() {
    let bytes = corpus("rgb.png");
    let none = names(&[]);
    let scale = |width, height| run(&job(&bytes, Edit::Scale { width, height }, &none));
    assert_eq!(scale(401, 300), Err(Failure::Message(LARGER)));
    assert_eq!(scale(400, 301), Err(Failure::Message(LARGER)));
    assert_eq!(scale(200, 200), Err(Failure::Message(SCALE_FAILED)));
    // The original's own size is no larger, and a ratio a little off passes.
    assert!(scale(400, 300).unwrap().scaled);
    assert!(scale(200, 153).unwrap().scaled);
    let done = scale(200, 150).unwrap();
    assert!(done.scaled);
    assert_eq!((done.full.width, done.full.height), (200, 150));
    assert_eq!(done.full.path, "2026/12/rgb-e1766000000123.png");
    // A side that is none scales nothing, and the copy is saved.
    for (width, height) in [(0, 150), (200, 0), (-5, -5)] {
        let done = scale(width, height).unwrap();
        assert!(!done.scaled);
        assert_eq!((done.full.width, done.full.height), (400, 300));
    }
}

/// A save with no history, no rows or no image fails as PHP does.
#[test]
fn nothing_to_save_no_metadata_and_no_image_are_errors() {
    let bytes = corpus("rgb.png");
    let none = names(&[]);
    let nothing = run(&job(&bytes, Edit::Nothing, &none));
    assert_eq!(nothing, Err(Failure::Message(NOTHING)));
    let mut no_rows = job(&bytes, Edit::History(Vec::new()), &none);
    no_rows.meta_ok = false;
    assert_eq!(run(&no_rows), Err(Failure::Message(NO_DATA)));
    let empty = job(&bytes, Edit::History(Vec::new()), &none);
    let done = run(&empty).unwrap();
    assert!(!done.scaled);
    assert_eq!((done.full.width, done.full.height), (400, 300));
    // A history PHP's editor would make differently is not made here.
    let crop = Change::Crop {
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 10.0,
        r: Some(1.0),
    };
    let flat = job(&bytes, Edit::History(vec![crop]), &none);
    assert_eq!(run(&flat), Err(Failure::Stopped(Stopped::Unported)));
    let text = job(b"not an image", Edit::History(Vec::new()), &none);
    assert_eq!(run(&text), Err(Failure::Stopped(Stopped::Unported)));
    let small = Limits {
        width: 100,
        ..Limits::default()
    };
    let big = job(&bytes, Edit::History(Vec::new()), &none);
    assert_eq!(save(&big, &small, &NoHooks), Err(Failure::Message(UNABLE)));
}

/// The changes are made, and the sizes are named after the new file.
#[test]
fn the_sizes_are_named_after_the_file_saved() {
    let bytes = corpus("rgb.png");
    let none = names(&[]);
    // The second is the picture's own size, of which none is made.
    let sizes = [("thumbnail", 150, 150), ("own", 300, 400)].map(|(name, width, height)| SubSize {
        name: name.into(),
        width,
        height,
        crop: Crop::centre(),
    });
    let mut turned = job(&bytes, Edit::History(vec![Change::Rotate(90)]), &none);
    turned.sizes = &sizes;
    let done = run(&turned).unwrap();
    assert_eq!((done.full.width, done.full.height), (300, 400));
    assert_eq!(done.suffix, 1_766_000_000_123);
    let [(name, thumb)] = &done.sizes[..] else {
        panic!("one size");
    };
    assert_eq!(name, "thumbnail");
    assert_eq!(thumb.path, "2026/12/rgb-e1766000000123-150x150.png");
    assert_eq!(thumb.file, "rgb-e1766000000123-150x150.png");
}

/// An animated WebP whose canvas is wider than a WebP's own frame may be:
/// one pixel of `width` by 1.
fn wide_webp(width: u32) -> Vec<u8> {
    let chunk = |name: &[u8], body: &[u8]| {
        let pad = vec![0; body.len() % 2];
        let len = (body.len() as u32).to_le_bytes();
        [name, &len[..], body, &pad].concat()
    };
    let pixel = Pixels {
        width: 1,
        height: 1,
        channels: 3,
        data: vec![9, 8, 7],
    };
    let still = encode(&pixel, "image/webp", 82, &Kept::default()).unwrap();
    let canvas = (width - 1).to_le_bytes();
    let head = chunk(b"VP8X", &[&[2, 0, 0, 0], &canvas[..3], &[0; 3]].concat());
    // The frame's place, size, duration and flags, all of a pixel at 0,0.
    let frame = chunk(b"ANMF", &[&[0; 16][..], &still[12..]].concat());
    let chunks = [b"WEBP", &head[..], &chunk(b"ANIM", &[0; 6]), &frame].concat();
    chunk(b"RIFF", &chunks)
}

/// A picture its format cannot be written in is PHP's error, not a file.
#[test]
fn a_picture_that_cannot_be_written_is_not_saved() {
    let none = names(&[]);
    let edit = || Edit::History(vec![Change::Flip(1)]);
    let mut job = job(&[], edit(), &none);
    job.file = "2026/12/wide.webp";
    let held = wide_webp(16_384);
    job.bytes = &held;
    assert!(run(&job).is_ok());
    let wide = wide_webp(16_385);
    job.bytes = &wide;
    assert_eq!(run(&job), Err(Failure::Message(UNSAVED)));
}
