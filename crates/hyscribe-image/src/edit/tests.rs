// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::codec::decode;
use crate::header::ImageType;
use crate::hooks::NoHooks;
use crate::pixels::Pixels;
use crate::tests::corpus;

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
fn stops_where_php_is_not_matched_or_fails() {
    let jpeg = corpus("small.jpg");
    // Not a quarter turn, even after a crop that would fail first.
    let odd = Modifier::Rotate { angle: 45.0 };
    assert_eq!(run(&jpeg, &[odd]), Err(Stopped::Unported));
    let past = crop(200.0, 0.0, 50.0, 50.0);
    assert_eq!(run(&jpeg, &[past, odd]), Err(Stopped::Unported));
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
    // A crop that starts outside the image fails.
    assert_eq!(run(&jpeg, &[past]), Err(Stopped::Crop));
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
