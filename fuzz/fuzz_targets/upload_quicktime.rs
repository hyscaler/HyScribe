// SPDX-License-Identifier: AGPL-3.0-or-later

//! The QuickTime and MP4 reader takes any atoms: given an `ftyp` atom first,
//! so that every input reaches it, it never panics or reads outside the
//! bytes, and what it reads has the file's size and type and a cover picture
//! of the three types the image reader takes. The same holds of the input
//! as a compressed movie's stream, raw and as zlib compresses it, so that
//! both the inflater and the atoms it gives are reached.

#![no_main]

use hyscribe_image::getid3::{wp_read_audio_metadata, wp_read_video_metadata};
use hyscribe_phpser::{Value, lookup};
use libfuzzer_sys::fuzz_target;
use miniz_oxide::deflate::compress_to_vec_zlib;

/// An atom of `name` holding `body`.
fn atom(name: &[u8], body: &[u8]) -> Vec<u8> {
    let size = u32::try_from(8 + body.len()).unwrap_or(u32::MAX);
    [&size.to_be_bytes()[..], name, body].concat()
}

/// A movie whose `moov` holds the compressed movie `stream`, padded past
/// the size below which no file is read.
fn compressed(stream: &[u8]) -> Vec<u8> {
    let cmvd = atom(b"cmvd", &[&[0; 4][..], stream].concat());
    [
        atom(b"moov", &atom(b"cmov", &cmvd)),
        atom(b"free", &[0; 512]),
    ]
    .concat()
}

fuzz_target!(|data: &[u8]| {
    for body in [
        data.to_vec(),
        compressed(data),
        compressed(&compress_to_vec_zlib(data, 6)),
    ] {
        check(&[b"\0\0\0\x0cftypisom", &body[..]].concat());
    }
});

/// Whatever either reading of `file` gives has its size, a type and a
/// picture of a known type.
fn check(file: &[u8]) {
    let known = [
        b"image/gif".to_vec(),
        b"image/jpeg".to_vec(),
        b"image/png".to_vec(),
    ];
    for meta in [
        wp_read_video_metadata(file),
        wp_read_audio_metadata(file, b""),
    ]
    .into_iter()
    .flatten()
    {
        let size = lookup(&meta, "filesize");
        assert_eq!(size, Some(&Value::Int(file.len() as i64)));
        let mime = lookup(&meta, "mime_type").map(Value::to_php_string);
        assert!(
            mime.is_some_and(|mime| mime.starts_with(b"video/") || mime.starts_with(b"audio/"))
        );
        if let Some(Value::Array(image)) = lookup(&meta, "image") {
            let mime = lookup(image, "mime").map(Value::to_php_string);
            assert!(mime.is_some_and(|mime| known.contains(&mime)));
        }
    }
}
