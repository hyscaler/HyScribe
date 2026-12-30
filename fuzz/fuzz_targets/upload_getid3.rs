// SPDX-License-Identifier: AGPL-3.0-or-later

//! The audio and video metadata readers take any bytes: raw and prefixed
//! with each container header (FLAC, Ogg, Matroska/WebM, WAVE, and
//! non-`ftyp` QuickTime), they never panic or read outside the input, a
//! file they read has the size of the input, and a cover picture is one of
//! the four types the image reader takes.

#![no_main]

use hyscribe_image::getid3::{wp_read_audio_metadata, wp_read_video_metadata};
use hyscribe_phpser::{Key, Value, lookup};
use libfuzzer_sys::fuzz_target;

fn check_image(meta: &[(Key, Value)]) {
    if let Some(Value::Array(image)) = lookup(meta, "image") {
        let mime = lookup(image, "mime").map(Value::to_php_string);
        let known = [
            b"image/gif".to_vec(),
            b"image/jpeg".to_vec(),
            b"image/png".to_vec(),
            b"image/webp".to_vec(),
        ];
        assert!(mime.is_some_and(|mime| known.contains(&mime)));
    }
}

fn check(file: &[u8]) {
    if let Ok(meta) = wp_read_audio_metadata(file, b"example.test") {
        assert_eq!(
            lookup(&meta, "filesize"),
            Some(&Value::Int(file.len() as i64))
        );
        check_image(&meta);
    }
    if let Ok(meta) = wp_read_video_metadata(file) {
        assert_eq!(
            lookup(&meta, "filesize"),
            Some(&Value::Int(file.len() as i64))
        );
        check_image(&meta);
    }
}

fuzz_target!(|data: &[u8]| {
    check(data);
    for prefix in [
        &b"fLaC"[..],
        b"OggS",
        b"\x1a\x45\xdf\xa3",
        b"\x02\0\0\x10mdat",
    ] {
        check(&[prefix, data].concat());
    }
    let riff_size = u32::try_from(data.len().saturating_add(4)).unwrap_or(u32::MAX);
    check(&[b"RIFF", &riff_size.to_le_bytes()[..], b"WAVE", data].concat());
    let qt_size = u32::try_from(data.len().saturating_add(8)).unwrap_or(u32::MAX);
    check(&[&qt_size.to_be_bytes()[..], b"moov", data].concat());
});
