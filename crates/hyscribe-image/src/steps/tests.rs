// SPDX-License-Identifier: AGPL-3.0-or-later

use std::time::Duration;

use hyscribe_phpser::{Key, Value, encode};
use hyscribe_testkit::unhex;

use super::*;
use crate::codec::decode;
use crate::header::getimagesize;
use crate::hooks::NoHooks;
use crate::meta::{SiteText, wp_read_image_metadata};
use crate::pixels::Pixels;
use crate::tests::{corpus, similarity};

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(600)
}

fn made(bytes: &[u8], steps: &[Step]) -> Result<(Edited, (u32, u32)), Stop> {
    run(bytes, steps, &Limits::default(), &NoHooks, soon())
}

fn pixels(bytes: &[u8]) -> Pixels {
    let kind = image_type(bytes).unwrap();
    decode(bytes, kind, &Limits::default()).unwrap().pixels
}

/// The steps as `reference/image-editor/cases.list` writes them.
fn steps(text: &str) -> Vec<Step> {
    let word = |text: &str| Value::String(text.as_bytes().to_vec());
    let step = |step: &str| {
        let (name, rest) = step.split_once(' ').unwrap_or((step, ""));
        let words: Vec<&str> = rest.split(' ').collect();
        let int = |at: usize| words[at].parse::<i32>().unwrap();
        let side = |at| int(at).unsigned_abs();
        match name {
            "resize" => Step::Resize {
                width: side(0),
                height: side(1),
                crop: match words[2].split_once(',') {
                    Some((x, y)) => {
                        Value::Array(vec![(Key::Int(0), word(x)), (Key::Int(1), word(y))])
                    }
                    None => Value::Bool(int(2) == 1),
                },
            },
            "crop" => Step::Crop {
                from: (int(0), int(1)),
                size: (int(2), int(3)),
                to: (side(4), side(5)),
            },
            "rotate" => Step::Rotate(int(0).into()),
            "flip" => Step::Flip(int(0) == 1, int(1) == 1),
            "quality" => Step::Quality(int(0)),
            _ => Step::ExifRotate,
        }
    };
    text.split(';').map(step).collect()
}

/// Each case of `reference/image-editor/cases.list` as PHP's editor makes
/// it: the size, the type and a JPEG's metadata, or the error's code, and
/// the pixels of those kept within ADR 0015's bounds.
#[test]
fn the_editor_s_calls_are_made_as_php_makes_them() {
    let golden = include_str!("../../tests/golden/editor/editor.tsv");
    let cases = include_str!("../../../../reference/image-editor/cases.list");
    let cases = cases.lines().filter(|line| !line.starts_with('#'));
    assert_eq!(golden.lines().count(), cases.clone().count());
    let (mut ours, mut php, mut alike) = (Vec::new(), Vec::new(), Vec::new());
    for (case, line) in cases.zip(golden.lines()) {
        let asked: Vec<&str> = case.split('\t').collect();
        let recorded: Vec<&str> = line.split('\t').collect();
        assert_eq!(asked[..2], recorded[..2]);
        let made = made(&corpus(recorded[0]), &steps(recorded[1]));
        let answer =
            |made: &str, meta: &[u8]| format!("{case}: {made} {}", String::from_utf8_lossy(meta));
        php.push(match recorded.get(3) {
            Some(meta) => answer(recorded[2], &unhex(meta)),
            None => answer(&format!("Error({:?})", recorded[2]), b""),
        });
        let (edited, size) = match made {
            Ok(made) => made,
            Err(stop) => {
                ours.push(answer(&format!("{stop:?}"), b""));
                continue;
            }
        };
        let read = getimagesize(&edited.bytes).unwrap();
        assert_eq!((read.width, read.height), size, "{case}");
        let meta = wp_read_image_metadata(&edited.bytes, &read, &SiteText::default()).unwrap();
        let meta = encode(&Value::Array(meta));
        // Recorded for a JPEG only.
        let meta = if edited.mime == "image/jpeg" {
            &meta[..]
        } else {
            b""
        };
        ours.push(answer(
            &format!("{} {} {}", size.0, size.1, edited.mime),
            meta,
        ));
        if let Some(kept) = asked.get(2) {
            let path = format!("{}/tests/golden/editor/{kept}", env!("CARGO_MANIFEST_DIR"));
            let php = pixels(&std::fs::read(path).unwrap());
            alike.push((*kept, similarity(&pixels(&edited.bytes), &php)));
        }
    }
    assert_eq!(ours, php);
    assert_eq!(alike.len(), 14);
    let close = |(_, (psnr, ssim)): &(&str, (f64, f64))| *psnr >= 35.0 && *ssim >= 0.97;
    assert!(alike.iter().all(close), "{alike:?}");
}

/// A picture no codec here reads has no editor, one over a limit does not
/// load, and a canvas over one is PHP's error for its step.
#[test]
fn what_is_over_a_limit_is_an_error() {
    let png = corpus("rgb.png");
    let turned = [Step::Rotate(90.0)];
    let error = |code| Err(Stop::Error(code));
    assert_eq!(
        made(&corpus("photo.bmp"), &turned),
        error("image_no_editor")
    );
    let within = |steps: &[Step], limits: Limits| run(&png, steps, &limits, &NoHooks, soon());
    let bytes = Limits {
        bytes: 10,
        ..Limits::default()
    };
    assert_eq!(within(&turned, bytes), error("invalid_image"));
    let (_, (width, height)) = made(&png, &[]).unwrap();
    let wide = Limits {
        width,
        ..Limits::default()
    };
    let up = |to| Step::Crop {
        from: (0, 0),
        size: (10, 10),
        to,
    };
    assert_eq!(
        within(&[up((width + 1, 1))], wide),
        error("image_resize_error")
    );
    assert!(within(&[up((width, 1))], wide).is_ok());
    assert!(height < width);
    assert_eq!(
        within(&[Step::Rotate(45.0)], wide),
        error("image_rotate_error")
    );
    assert_eq!(
        within(&[Step::Rotate(f64::NAN)], wide),
        error("image_rotate_error")
    );
    let long = Step::Crop {
        from: (0, 0),
        size: (0, 0),
        to: (0, 1),
    };
    // A side too short to keep the proportion of is no picture.
    let flat = [
        up((1, 0)),
        Step::Crop {
            from: (0, 0),
            size: (1, 10),
            to: (0, 0),
        },
        long,
    ];
    assert_eq!(
        within(&flat, Limits::default()),
        error("image_resize_error")
    );
    let low = [
        Step::Crop {
            from: (0, 0),
            size: (10, 1),
            to: (0, 0),
        },
        Step::Crop {
            from: (0, 0),
            size: (0, 0),
            to: (1, 0),
        },
    ];
    assert_eq!(within(&low, Limits::default()), error("image_resize_error"));
    let thin = Step::Crop {
        from: (0, 0),
        size: (-1, -1),
        to: (1, 0),
    };
    assert_eq!(
        within(&[thin], Limits::default()),
        error("image_crop_error")
    );
}

/// The picture between the two passes of a resize is held to the limits too,
/// before it is made: a crop as tall as the image scaled to a wide strip is
/// many times larger there than at either end.
#[test]
fn a_crop_scaled_to_another_shape_is_held_to_the_limits_between_its_passes() {
    let png = corpus("rgb.png");
    let limits = Limits {
        memory: 6 << 20,
        ..Limits::default()
    };
    let scaled = |size, to| {
        let crop = Step::Crop {
            from: (0, 0),
            size,
            to,
        };
        run(&png, &[crop], &limits, &NoHooks, soon()).map(|(_, size)| size)
    };
    let refused = Err(Stop::Error("image_resize_error"));
    // Across first: 4000 by 300.
    assert_eq!(scaled((1, 300), (4000, 1)), refused);
    // Down first: 400 by 4000.
    assert_eq!(scaled((400, 300), (1, 4000)), refused);
    // The same sizes made of a cut that stays small between.
    assert_eq!(scaled((1, 1), (4000, 1)), Ok((4000, 1)));
    assert_eq!(scaled((400, 1), (1, 4000)), Ok((1, 4000)));
}

/// The pixels every step makes count, what it is made from or what it
/// makes, whichever is more, and no step begins past the time.
#[test]
fn a_call_s_work_is_bounded() {
    let png = corpus("rgb.png");
    let (_, (width, height)) = made(&png, &[]).unwrap();
    let area = u64::from(width) * u64::from(height);
    let limits = Limits {
        area,
        ..Limits::default()
    };
    let flips = |n| vec![Step::Flip(true, false); n];
    let within = |steps: &[Step]| run(&png, steps, &limits, &NoHooks, soon()).map(|_| ());
    assert_eq!(within(&flips(16)), Ok(()));
    assert_eq!(within(&flips(17)), Err(Stop::Bounds));
    // A small part made the whole's size again counts as the whole.
    let small = Step::Crop {
        from: (0, 0),
        size: (10, 10),
        to: (0, 0),
    };
    let whole = Step::Crop {
        from: (0, 0),
        size: (10, 10),
        to: (width, height),
    };
    let mut steps = flips(14);
    steps.extend([small.clone(), whole.clone()]);
    assert_eq!(within(&steps), Ok(()));
    steps.insert(0, Step::Flip(true, false));
    assert_eq!(within(&steps), Err(Stop::Bounds));
    // What a step makes counts where it is more than it is made from.
    let mut steps = flips(13);
    steps.extend([small.clone(), whole.clone(), small, whole]);
    assert_eq!(within(&steps), Err(Stop::Bounds));
    let (_, turned) = made(&png, &[Step::Rotate(45.0)]).unwrap();
    let canvas = Limits {
        area: u64::from(turned.0) * u64::from(turned.1),
        ..Limits::default()
    };
    let upright = Step::Crop {
        from: (0, 0),
        size: (width.cast_signed(), height.cast_signed()),
        to: (0, 0),
    };
    let turn = [Step::Rotate(45.0), upright];
    let mut turns: Vec<Step> = std::iter::repeat_n(turn, 8).flatten().collect();
    let within = |steps: &[Step]| run(&png, steps, &canvas, &NoHooks, soon()).map(|_| ());
    assert_eq!(within(&turns), Ok(()));
    turns.push(Step::Rotate(45.0));
    assert_eq!(within(&turns), Err(Stop::Bounds));
    // The memory limit bounds it where the area does not.
    let memory = Limits {
        memory: area * (WORKING + 8),
        ..Limits::default()
    };
    let within = |steps: &[Step]| run(&png, steps, &memory, &NoHooks, soon()).map(|_| ());
    assert_eq!(within(&flips(17)), Ok(()));
    assert_eq!(within(&flips(20)), Err(Stop::Bounds));
    let past = |steps: &[Step], until| run(&png, steps, &limits, &NoHooks, until).map(|_| ());
    assert_eq!(past(&[], Instant::now()), Err(Stop::Bounds));
    // The time runs out while the picture is read.
    let big = corpus("big.png");
    let until = Instant::now() + Duration::from_millis(5);
    let late = run(&big, &flips(1), &Limits::default(), &NoHooks, until);
    assert_eq!(late.map(|_| ()), Err(Stop::Bounds));
}

/// A result its format cannot hold is not saved.
#[test]
fn what_a_format_cannot_hold_is_not_saved() {
    let limits = Limits {
        width: 100_000,
        ..Limits::default()
    };
    let wide = Step::Crop {
        from: (0, 0),
        size: (1, 1),
        to: (70_000, 1),
    };
    let made = run(&corpus("small.jpg"), &[wide], &limits, &NoHooks, soon());
    assert_eq!(made, Err(Stop::Error("image_save_error")));
}
