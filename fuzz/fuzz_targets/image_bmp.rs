// SPDX-License-Identifier: AGPL-3.0-or-later

//! The BMP decoder under small limits takes any bytes: it never panics, never
//! returns more pixels than the limits allow, and what it reads encodes to a
//! file that reads back the same.

#![no_main]

use hyscribe_image::codec::{Limits, decode, encode};
use hyscribe_image::header::ImageType;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let limits = Limits {
        bytes: 1 << 20,
        width: 512,
        height: 512,
        area: 65_536,
        memory: 4 << 20,
    };
    let Ok(decoded) = decode(data, ImageType::Bmp, &limits) else {
        return;
    };
    let pixels = &decoded.pixels;
    assert!(u64::from(pixels.width) * u64::from(pixels.height) <= limits.area);
    assert_eq!(
        pixels.data.len(),
        pixels.width as usize * pixels.height as usize * pixels.channels
    );
    if let Ok(bytes) = encode(pixels, "image/bmp", 90, &decoded.kept) {
        let back = decode(&bytes, ImageType::Bmp, &limits).expect("a BMP written reads back");
        assert_eq!(&back.pixels, pixels);
    }
});
