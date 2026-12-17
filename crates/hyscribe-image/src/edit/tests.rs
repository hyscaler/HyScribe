// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::codec::decode;
use crate::header::ImageType;
use crate::hooks::NoHooks;
use crate::pixels::Pixels;
use crate::tests::{corpus, similarity};

fn pixels(bytes: &[u8]) -> Pixels {
    let kind = crate::header::image_type(bytes).unwrap();
    decode(bytes, kind, &Limits::default()).unwrap().pixels
}

fn run(bytes: &[u8], modifiers: &[Modifier]) -> Result<Edited, Stopped> {
    edit(bytes, modifiers, &Limits::default(), &NoHooks, b"")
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
    let past = crop(200.0, 0.0, 50.0, 50.0);
    // No codec here for a BMP, and none for what is no image.
    let turn = [Modifier::Rotate { angle: 90.0 }];
    assert_eq!(run(&corpus("photo.bmp"), &turn), Err(Stopped::Unported));
    assert_eq!(run(b"no image", &turn), Err(Stopped::Unported));
    // An image over a limit is not loaded.
    let small = Limits {
        bytes: 10,
        ..Limits::default()
    };
    let loaded = edit(&jpeg, &turn, &small, &NoHooks, b"");
    assert_eq!(loaded, Err(Stopped::Load));
    // Metadata PHP reads in ways not ported.
    let mut xmp = jpeg.clone();
    xmp.extend(b"<x:xmpmeta><Iptc4xmpCore:AltTextAccessibility/></x:xmpmeta>");
    assert_eq!(run(&xmp, &turn), Err(Stopped::Unported));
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
        edit(&jpeg, &turned, &narrow, &NoHooks, b""),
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

#[test]
fn the_orientation_is_the_number_the_metadata_holds() {
    use hyscribe_phpser::{Key, Value};
    let held = |name: &[u8], value: Value| vec![(Key::String(name.to_vec()), value)];
    let text = |text: &[u8]| Value::String(text.to_vec());
    assert_eq!(orientation(&held(b"orientation", text(b"6"))), Some(6));
    assert_eq!(orientation(&held(b"orientation", text(b"top"))), None);
    assert_eq!(orientation(&held(b"orientation", Value::Int(6))), None);
    assert_eq!(orientation(&held(b"title", text(b"6"))), None);
}
