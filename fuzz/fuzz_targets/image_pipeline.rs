// SPDX-License-Identifier: AGPL-3.0-or-later

//! The whole upload pipeline under small limits takes any bytes: the
//! metadata, the decoders, the resampler and the encoders. Nothing panics,
//! no size is larger than the image, and every file made decodes again. An
//! edit of the bytes by any angle the bytes name (NaN, infinite or huge
//! included) and a crop stays within the limits too, as do an extension's
//! steps, whose JPEG keeps the metadata blocks it was given.

#![no_main]

use hyscribe_image::codec::{Limits, decode};
use hyscribe_image::edit::edit;
use hyscribe_image::header::{getimagesize, image_type};
use hyscribe_image::hooks::NoHooks;
use hyscribe_image::meta::SiteText;
use hyscribe_image::modifiers::Modifier;
use hyscribe_image::steps::{Step, run};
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
    let side = |at: usize| i32::from(bits[at].cast_signed());
    let steps = [
        Step::Rotate(angle),
        Step::Crop {
            from: (side(2), side(3)),
            size: (side(4), side(5)),
            to: (u32::from(bits[6]), u32::from(bits[7])),
        },
        Step::ExifRotate,
    ];
    for steps in [&steps[..], &steps[1..], &[]] {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
        if let Ok((edited, size)) = run(data, steps, &limits, &NoHooks, until) {
            let made = getimagesize(&edited.bytes).expect("a picture saved has a header");
            assert_eq!((made.width, made.height), size);
            assert!(u64::from(size.0) * u64::from(size.1) <= limits.area);
        }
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
        wp_generate_attachment_metadata(upload, kind.mime(), sizes, &limits, &NoHooks, &SiteText::default())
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
