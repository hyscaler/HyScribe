// SPDX-License-Identifier: AGPL-3.0-or-later

//! The whole upload pipeline under small limits takes any bytes: the
//! metadata, the decoders, the resampler and the encoders. Nothing panics,
//! no size is larger than the image, and every file made decodes again. An
//! edit of the bytes by any angle the bytes name (NaN, infinite or huge
//! included) and a crop stays within the limits too.

#![no_main]

use hyscribe_image::codec::{Limits, decode};
use hyscribe_image::edit::edit;
use hyscribe_image::header::{getimagesize, image_type};
use hyscribe_image::hooks::NoHooks;
use hyscribe_image::modifiers::Modifier;
use hyscribe_image::subsizes::{Crop, SubSize, Upload, wp_generate_attachment_metadata};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let limits = Limits {
        bytes: 1 << 20,
        width: 512,
        height: 512,
        area: 65_536,
        memory: 4 << 20,
    };
    let Some(kind) = image_type(data) else {
        return;
    };
    let mut bits = [0u8; 8];
    for (to, from) in bits.iter_mut().zip(data.iter().rev()) {
        *to = *from;
    }
    let angle = f64::from_bits(u64::from_le_bytes(bits));
    let crop = Modifier::Crop {
        left: f64::from(bits[0]) / 2.0,
        top: 0.0,
        width: 60.0,
        height: f64::from(bits[1]) / 2.0,
    };
    if let Ok(edited) = edit(data, &[Modifier::Rotate { angle }, crop], &limits, &NoHooks) {
        let size = getimagesize(&edited.bytes).expect("an edited image has a header");
        assert!(u64::from(size.width) * u64::from(size.height) <= limits.area);
    }
    let sizes = vec![
        SubSize {
            name: "thumbnail".into(),
            width: 16,
            height: 16,
            crop: Crop::centre(),
        },
        SubSize {
            name: "medium".into(),
            width: 40,
            height: 0,
            crop: Crop::No,
        },
    ];
    let upload = Upload {
        bytes: data,
        file: "2026/11/fuzz.bin",
        attachment: 1,
    };
    let Ok(made) =
        wp_generate_attachment_metadata(upload, kind.mime(), sizes, &limits, &NoHooks, b"")
    else {
        return;
    };
    for file in &made.files {
        assert!(u64::from(file.width) * u64::from(file.height) <= limits.area);
        let made =
            image_type(&file.bytes).map(|kind| decode(&file.bytes, kind, &Limits::default()));
        assert!(matches!(made, Some(Ok(_))), "{}", file.path);
    }
});
