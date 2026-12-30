// SPDX-License-Identifier: AGPL-3.0-or-later

//! The metadata reader takes any bytes as the EXIF block of a JPEG, in
//! either byte order and with directories that point at each other: it
//! gives a result for every one and never panics.

#![no_main]

use hyscribe_image::header::getimagesize;
use hyscribe_image::meta::{SiteText, wp_read_image_metadata};
use libfuzzer_sys::fuzz_target;

/// A JPEG of 8 by 8 pixels with `exif` as its first segment and plain
/// bytes after its end, where an entry's offset may point.
fn jpeg(exif: &[u8], plain: &[u8]) -> Vec<u8> {
    let mut body = b"Exif\0\0".to_vec();
    body.extend(exif.iter().take(65_000));
    let mut out = vec![0xFF, 0xD8, 0xFF, 0xE1];
    out.extend(((body.len() + 2) as u16).to_be_bytes());
    out.extend(body);
    out.extend(b"\xFF\xC0\x00\x0B\x08\x00\x08\x00\x08\x01\x01\x11\x00\xFF\xDA\x00\x02\xFF\xD9");
    out.extend(plain);
    out
}

fuzz_target!(|data: &[u8]| {
    let (head, plain) = data.split_at(data.len() / 2);
    let mut files = vec![jpeg(data, plain), jpeg(head, plain)];
    let mut tiff = b"MM\0*\0\0\0\x08".to_vec();
    tiff.extend(head);
    files.push(jpeg(&tiff, plain));
    tiff[..2].copy_from_slice(b"II");
    tiff[2..4].copy_from_slice(&[0x2A, 0]);
    tiff[4..8].copy_from_slice(&[8, 0, 0, 0]);
    files.push(jpeg(&tiff, plain));
    for file in files {
        if let Some(size) = getimagesize(&file) {
            let _ = wp_read_image_metadata(&file, &size, &SiteText::default());
        }
    }
});
