// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::codec::decode;
use crate::header::{ImageType, getimagesize};
use crate::hooks::NoHooks;
use crate::pixels::Pixels;
use crate::tests::{corpus, similarity};

fn pixels(bytes: &[u8]) -> Pixels {
    let kind = crate::header::image_type(bytes).unwrap();
    decode(bytes, kind, &Limits::default()).unwrap().pixels
}

fn run(bytes: &[u8], modifiers: &[Modifier]) -> Result<Edited, Stopped> {
    edit(bytes, modifiers, &Limits::default(), &NoHooks)
}

fn crop(left: f64, top: f64, width: f64, height: f64) -> Modifier {
    Modifier::Crop {
        left,
        top,
        width,
        height,
    }
}

#[test]
fn turns_flips_and_crops_in_order() {
    let png = corpus("rgb.png");
    let original = pixels(&png);
    let turn = |angle| Modifier::Rotate { angle };
    let flip = |horizontal, vertical| Modifier::Flip {
        horizontal,
        vertical,
    };
    let edited = |modifiers: &[Modifier]| {
        let done = run(&png, modifiers).unwrap();
        assert_eq!(done.mime, "image/png");
        pixels(&done.bytes)
    };
    // A positive angle turns clockwise; a whole turn or none changes nothing.
    assert_eq!(edited(&[turn(90.0)]), original.rotate(1));
    assert_eq!(edited(&[turn(-90.0)]), original.rotate(3));
    assert_eq!(edited(&[turn(360.0), turn(0.0)]), original);
    // The route's `vertical` turns the image upside down, `horizontal` left to right.
    assert_eq!(edited(&[flip(false, true)]), original.flip());
    assert_eq!(edited(&[flip(true, false)]), original.flop());
    assert_eq!(edited(&[flip(true, true)]), original.flip().flop());
    assert_eq!(edited(&[flip(false, false)]), original);
    // A crop reads the size the turn before it left.
    let turned = original.rotate(1);
    assert_eq!(
        edited(&[turn(90.0), crop(25.0, 0.0, 50.0, 100.0)]),
        turned.crop(75, 0, 150, 400)
    );
    // The crop of the whole image changes nothing.
    assert_eq!(edited(&[crop(0.0, 0.0, 100.0, 100.0)]), original);
}

#[test]
fn applies_the_exif_orientation_first() {
    let half = [crop(0.0, 0.0, 50.0, 100.0)];
    let edited = run(&corpus("orient-6.jpg"), &half).unwrap();
    assert_eq!(edited.mime, "image/jpeg");
    // The crop is of the upright image, 200 by 320.
    let after = getimagesize(&edited.bytes).unwrap();
    assert_eq!(after.kind, ImageType::Jpeg);
    assert_eq!((after.width, after.height), (100, 320));
    let edited = run(&corpus("orient-1.jpg"), &half).unwrap();
    let after = getimagesize(&edited.bytes).unwrap();
    assert_eq!((after.width, after.height), (160, 200));
}

#[test]
fn a_grey_image_turned_stays_grey_in_a_jpeg() {
    // Grey gains an alpha channel in the turn and the JPEG holds none.
    let turned = [Modifier::Rotate { angle: 30.0 }];
    let edited = run(&corpus("gray.jpg"), &turned).unwrap();
    assert_eq!(edited.mime, "image/jpeg");
    assert_eq!(pixels(&edited.bytes).channels, 1);
    // A palette PNG turned is no palette PNG: its edges are blended.
    let edited = run(&corpus("indexed.png"), &turned).unwrap();
    assert_eq!(pixels(&edited.bytes).channels, 4);
    let size = getimagesize(&edited.bytes).unwrap();
    assert_eq!((size.width, size.height), (498, 462));
}

#[test]
fn stops_where_php_is_not_matched_or_fails() {
    let jpeg = corpus("small.jpg");
    let past = crop(100.0, 0.0, 50.0, 50.0);
    // A BMP is not edited, and what is no image has no editor.
    let turn = [Modifier::Rotate { angle: 90.0 }];
    assert_eq!(run(&corpus("photo.bmp"), &turn), Err(Stopped::Unported));
    assert_eq!(run(b"no image", &turn), Err(Stopped::Unported));
    // An image over a limit is not loaded.
    let small = Limits {
        bytes: 10,
        ..Limits::default()
    };
    let loaded = edit(&jpeg, &turn, &small, &NoHooks);
    assert_eq!(loaded, Err(Stopped::Load));
    // Metadata PHP reads in ways not ported is not read by an edit.
    let mut xmp = jpeg.clone();
    xmp.extend(b"<x:xmpmeta><Iptc4xmpCore:AltTextAccessibility/></x:xmpmeta>");
    assert!(run(&xmp, &turn).is_ok());
    // More modifiers than one edit may hold.
    let flip = Modifier::Flip {
        horizontal: true,
        vertical: false,
    };
    assert_eq!(run(&jpeg, &[flip; 33]), Err(Stopped::Budget));
    // A crop that starts outside the image fails, one that follows a turn
    // that fails does not get there.
    assert_eq!(run(&jpeg, &[past]), Err(Stopped::Crop));
    let nowhere = Modifier::Rotate {
        angle: f64::INFINITY,
    };
    assert_eq!(run(&jpeg, &[nowhere, past]), Err(Stopped::Rotate));
    assert_eq!(run(&jpeg, &[past, nowhere]), Err(Stopped::Crop));
    // A canvas over a limit is not made, whatever is in the way of the memory.
    let narrow = Limits {
        width: 149,
        ..Limits::default()
    };
    let turned = [Modifier::Rotate { angle: 45.0 }];
    assert_eq!(
        edit(&jpeg, &turned, &narrow, &NoHooks),
        Err(Stopped::Rotate)
    );
    // What the format cannot hold is not saved.
    let mut editor = Editor::load(&jpeg, "", &Limits::default(), &NoHooks).unwrap();
    editor.image = Pixels {
        width: 70_000,
        height: 1,
        channels: 3,
        data: vec![0; 210_000],
    };
    assert_eq!(saved(&editor), Err(Stopped::Save));
}

/// The modifiers of a line of `turned.tsv`: `turn:<angle>` and
/// `crop:<left>,<top>,<width>,<height>`, joined by `;`.
fn modifiers(ops: &str) -> Vec<Modifier> {
    ops.split(';')
        .map(|op| match op.split_once(':').unwrap() {
            ("turn", angle) => Modifier::Rotate {
                angle: angle.parse().unwrap(),
            },
            ("crop", sides) => {
                let n: Vec<f64> = sides.split(',').map(|n| n.parse().unwrap()).collect();
                crop(n[0], n[1], n[2], n[3])
            }
            _ => panic!("{op}"),
        })
        .collect()
}

#[test]
fn turns_by_any_angle_as_imagick_does() {
    let rows = include_str!("../../tests/golden/turned/turned.tsv");
    let mut compared = 0;
    for line in rows.lines() {
        let [file, source, ops] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let ours = run(&corpus(source), &modifiers(ops)).unwrap();
        let theirs = std::fs::read(format!(
            "{}/tests/golden/turned/{file}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        assert_eq!(
            getimagesize(&ours.bytes).unwrap().kind,
            getimagesize(&theirs).unwrap().kind
        );
        let (ours, theirs) = (pixels(&ours.bytes), pixels(&theirs));
        assert_eq!(
            (ours.width, ours.height, ours.channels),
            (theirs.width, theirs.height, theirs.channels),
            "{file}"
        );
        // Imagick's elliptical filter and its encoders are not ours: the
        // pixels are close, as the sizes' are (ADR 0015's bounds).
        let (psnr, ssim) = similarity(&ours, &theirs);
        assert!(
            psnr >= 35.0 && ssim >= 0.97,
            "{file}: PSNR {psnr:.2} dB, SSIM {ssim:.4}"
        );
        compared += 1;
    }
    assert_eq!(compared, 13);
}

/// `jpeg` with an EXIF segment of the primary tags `tags` (number, type, 4
/// bytes of value) after its start.
fn with_exif(jpeg: &[u8], tags: &[(u16, u16, [u8; 4])]) -> Vec<u8> {
    let mut tiff = b"II*\0\x08\0\0\0".to_vec();
    tiff.extend((tags.len() as u16).to_le_bytes());
    for (tag, kind, value) in tags {
        tiff.extend(tag.to_le_bytes());
        tiff.extend(kind.to_le_bytes());
        tiff.extend(1u32.to_le_bytes());
        tiff.extend(value);
    }
    tiff.extend([0; 4]);
    let length = u16::try_from(2 + 6 + tiff.len()).unwrap();
    let mut segment = vec![0xFF, 0xE1];
    segment.extend(length.to_be_bytes());
    segment.extend(b"Exif\0\0");
    segment.extend(tiff);
    [&jpeg[..2], &segment, &jpeg[2..]].concat()
}

/// PHP's `maybe_exif_rotate()` reads the orientation alone: a tag the
/// metadata reader does not port, as Windows writes in `XPComment`, does
/// not stop the edit or its rotation.
#[test]
fn an_xp_tag_beside_the_orientation_does_not_stop_the_edit() {
    let half = [crop(0.0, 0.0, 50.0, 100.0)];
    let size = |jpeg: &[u8]| {
        let edited = run(jpeg, &half).unwrap();
        let after = getimagesize(&edited.bytes).unwrap();
        (after.width, after.height)
    };
    let plain = corpus("small.jpg");
    let (sideways, xp) = ([6, 0, 0, 0], [b'h', 0, b'i', 0]);
    let oriented = with_exif(&plain, &[(0x0112, 3, sideways)]);
    // The upright 90 by 120 image, its width halved.
    assert_eq!(size(&oriented), (45, 120));
    let windows = with_exif(&plain, &[(0x0112, 3, sideways), (0x9C9C, 1, xp)]);
    assert_eq!(size(&windows), (45, 120));
    // A tag in front of the orientation, an orientation of none, and one
    // that is no number of its own: none rotates.
    let before = with_exif(&plain, &[(0x010E, 2, *b"ab\0\0"), (0x0112, 3, sideways)]);
    assert_eq!(size(&before), (45, 120));
    let only_xp = with_exif(&plain, &[(0x9C9C, 1, xp)]);
    assert_eq!(size(&only_xp), (60, 90));
    let none = with_exif(&plain, &[(0x0112, 3, [0, 0, 0, 0])]);
    assert_eq!(size(&none), (60, 90));
    let text = with_exif(&plain, &[(0x0112, 2, *b"6\0\0\0")]);
    assert_eq!(size(&text), (60, 90));
    // An EXIF block that cannot be read is no orientation.
    let broken = [
        &plain[..2],
        &[0xFF, 0xE1, 0, 12][..],
        b"Exif\0\0JUNK",
        &plain[2..],
    ]
    .concat();
    assert_eq!(size(&broken), (60, 90));
}

/// A crop that ends before the first pixel leaves one pixel of transparent
/// white, which a JPEG, having no alpha, holds as white.
#[test]
fn a_crop_before_the_first_pixel_leaves_a_blank_pixel() {
    let before = [crop(-50.0, 0.0, 10.0, 100.0)];
    let png = run(&corpus("rgba.png"), &before).unwrap();
    let blank = pixels(&png.bytes);
    assert_eq!((blank.width, blank.height, blank.channels), (1, 1, 4));
    assert_eq!(blank.data, [255, 255, 255, 0]);
    let jpeg = run(&corpus("small.jpg"), &before).unwrap();
    let blank = pixels(&jpeg.bytes);
    assert_eq!((blank.width, blank.height), (1, 1));
    assert!(
        blank.data.iter().all(|&sample| sample >= 254),
        "{:?}",
        blank.data
    );
    // An indexed image is a palette no longer.
    let indexed = run(&corpus("indexed.png"), &before).unwrap();
    assert_eq!(pixels(&indexed.bytes).data, [255, 255, 255, 0]);
}
