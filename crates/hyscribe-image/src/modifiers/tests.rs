// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

fn resolve(modifiers: &[Modifier], size: (u32, u32)) -> Result<Vec<Operation>, Error> {
    super::resolve(modifiers, size, &Limits::default())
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
fn turns_clockwise_as_the_route_means() {
    // The route's `0 - $angle` into the counter-clockwise editor turns
    // a positive angle clockwise.
    let size = (100, 50);
    assert_eq!(resolve(&[], size), Ok(vec![]));
    for (angle, quarters) in [
        (90.0, 1),
        (180.0, 2),
        (270.0, 3),
        (-90.0, 3),
        (450.0, 1),
        (-180.0, 2),
    ] {
        assert_eq!(
            resolve(&[Modifier::Rotate { angle }], size),
            Ok(vec![Operation::Rotate { quarters }]),
            "{angle}"
        );
    }
    // An angle of none is no operation, as `0 !== $rotate` leaves it.
    assert_eq!(
        resolve(&[Modifier::Rotate { angle: 0.0 }], size),
        Ok(vec![])
    );
    assert_eq!(
        resolve(&[Modifier::Rotate { angle: 360.0 }], size),
        Ok(vec![])
    );
    // Any other angle is Imagick's `360 - $angle`, onto the canvas PHP made
    // of 640 by 480 at 45 degrees (`media-edit.jsonl`: 794 by 794).
    assert_eq!(
        resolve(&[Modifier::Rotate { angle: 45.0 }], (640, 480)),
        Ok(vec![Operation::Turn {
            degrees: 405.0,
            size: (794, 794)
        }])
    );
    // Each turn reads the size the one before left, and a crop the canvas.
    assert_eq!(
        resolve(
            &[
                Modifier::Rotate { angle: 45.0 },
                Modifier::Rotate { angle: 45.0 },
                crop(0.0, 0.0, 50.0, 50.0)
            ],
            (640, 480)
        ),
        Ok(vec![
            Operation::Turn {
                degrees: 405.0,
                size: (794, 794)
            },
            Operation::Turn {
                degrees: 405.0,
                size: (1124, 1124)
            },
            Operation::Crop {
                x: 0,
                y: 0,
                width: 562,
                height: 562
            }
        ])
    );
    // No finite angle can be turned, and a canvas over a limit is not made.
    for angle in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(
            resolve(&[Modifier::Rotate { angle }], size),
            Err(Error::Rotate),
            "{angle}"
        );
    }
    let narrow = Limits {
        width: 700,
        ..Limits::default()
    };
    let turn = [Modifier::Rotate { angle: 45.0 }];
    assert_eq!(
        super::resolve(&turn, (640, 480), &narrow),
        Err(Error::Rotate)
    );
    let few = Limits {
        memory: 640 * 480 * 4 + 794 * 794 * 36 - 1,
        ..Limits::default()
    };
    assert_eq!(super::resolve(&turn, (640, 480), &few), Err(Error::Rotate));
    let fits = Limits {
        memory: 640 * 480 * 4 + 794 * 794 * 36,
        ..Limits::default()
    };
    assert!(super::resolve(&turn, (640, 480), &fits).is_ok());
    // A canvas no size holds is no canvas.
    assert_eq!(
        super::resolve(&turn, (u32::MAX, u32::MAX), &Limits::default()),
        Err(Error::Rotate)
    );
    // A turn so small that its shears are none turns nothing; so is one
    // that is a quarter turn to within them.
    for angle in [1e-11, 360.0 + 1e-11] {
        assert_eq!(resolve(&[Modifier::Rotate { angle }], size), Ok(vec![]));
    }
    assert_eq!(
        resolve(
            &[Modifier::Rotate {
                angle: 90.0 + 1e-11
            }],
            size
        ),
        Ok(vec![Operation::Rotate { quarters: 1 }])
    );
}

#[test]
fn rounds_crop_percentages_as_php_does() {
    // PHP's round(), away from zero: half a pixel is a whole one.
    assert_eq!(
        resolve(&[crop(12.5, 12.5, 25.0, 25.0)], (4, 8)),
        Ok(vec![Operation::Crop {
            x: 1,
            y: 1,
            width: 1,
            height: 2,
        }])
    );
    // The halves of odd sides go up too.
    assert_eq!(
        resolve(&[crop(10.0, 50.0, 50.0, 25.0)], (101, 51)),
        Ok(vec![Operation::Crop {
            x: 10,
            y: 26,
            width: 51,
            height: 13,
        }])
    );
    // A crop of the whole width and half the height is still a crop.
    assert_eq!(
        resolve(&[crop(0.0, 0.0, 100.0, 50.0)], (100, 50)),
        Ok(vec![Operation::Crop {
            x: 0,
            y: 0,
            width: 100,
            height: 25,
        }])
    );
}

#[test]
fn skips_the_crop_that_changes_nothing() {
    // The image's own size is no crop, whatever the offsets say, as
    // edit_media_item() compares only the two sides.
    assert_eq!(
        resolve(&[crop(25.0, 25.0, 100.0, 100.0)], (100, 50)),
        Ok(vec![])
    );
    // Even where the offsets would lie outside the image.
    assert_eq!(
        resolve(&[crop(-25.0, 0.0, 100.0, 100.0)], (100, 50)),
        Ok(vec![])
    );
}

#[test]
fn trims_crops_past_the_edge() {
    let size = (100, 50);
    // The editor keeps only what remains of a crop past the right edge
    // and past the bottom one, as PHP answered "crop past the edge".
    assert_eq!(
        resolve(&[crop(25.0, 0.0, 100.0, 50.0)], size),
        Ok(vec![Operation::Crop {
            x: 25,
            y: 0,
            width: 75,
            height: 25,
        }])
    );
    assert_eq!(
        resolve(&[crop(0.0, 50.0, 100.0, 60.0)], size),
        Ok(vec![Operation::Crop {
            x: 0,
            y: 25,
            width: 100,
            height: 25,
        }])
    );
    // The goldens' picture, 640 by 480, cropped 80% in and 50% on, kept
    // as 128 by 96: the trim leaves exactly what reaches the edge.
    assert_eq!(
        resolve(&[crop(80.0, 80.0, 50.0, 50.0)], (640, 480)),
        Ok(vec![Operation::Crop {
            x: 512,
            y: 384,
            width: 128,
            height: 96,
        }])
    );
    // A crop of no size keeps what lies from its start ("crop to
    // nothing" of the goldens, 10% in on the same picture).
    assert_eq!(
        resolve(&[crop(10.0, 10.0, 0.0, 0.0)], (640, 480)),
        Ok(vec![Operation::Crop {
            x: 64,
            y: 48,
            width: 576,
            height: 432,
        }])
    );
}

/// What PHP answered for a crop that starts before the first pixel or ends
/// before it (`reference/media-edit/golden.php`, over 640 by 480): the
/// part inside is kept, none of it is a canvas of one pixel.
#[test]
fn cuts_crops_before_the_first_pixel() {
    let size = (640, 480);
    let cropped = |left, top, width, height| resolve(&[crop(left, top, width, height)], size);
    let kept = |x, y, width, height| {
        Ok(vec![Operation::Crop {
            x,
            y,
            width,
            height,
        }])
    };
    assert_eq!(cropped(-10.0, 0.0, 50.0, 50.0), kept(0, 0, 256, 240));
    assert_eq!(cropped(0.0, -10.0, 50.0, 50.0), kept(0, 0, 320, 192));
    assert_eq!(cropped(-10.0, -10.0, 0.0, 0.0), kept(0, 0, 576, 432));
    assert_eq!(cropped(-10.0, -10.0, 100.0, 100.0), Ok(vec![]));
    assert_eq!(cropped(-150.0, 0.0, 200.0, 100.0), kept(0, 0, 320, 480));
    // A span past the end is cut; one pixel in is one pixel.
    assert_eq!(cropped(90.0, 0.0, 20.0, 100.0), kept(576, 0, 64, 480));
    assert_eq!(cropped(-50.0, 0.0, 50.2, 100.0), kept(0, 0, 1, 480));
    assert_eq!(cropped(99.9, 0.0, 10.0, 100.0), kept(639, 0, 1, 480));
    // What ends at the first pixel, or before it, leaves one blank pixel.
    for (left, top, width, height) in [
        (-50.0, 0.0, 50.0, 100.0),
        (-50.0, 0.0, 10.0, 100.0),
        (0.0, -50.0, 100.0, 50.0),
        (-50.0, -50.0, 10.0, 10.0),
        (-50.0, 0.0, 10.0, 0.0),
        (-50.0, 100.0, 10.0, 10.0),
        (100.0, -50.0, 10.0, 10.0),
    ] {
        let blank = cropped(left, top, width, height);
        assert_eq!(blank, Ok(vec![Operation::Blank]), "{left} {top}");
    }
    // The size the blank pixel leaves is the next crop's.
    let after = resolve(
        &[crop(-50.0, 0.0, 10.0, 100.0), crop(0.0, 0.0, 50.0, 50.0)],
        size,
    );
    assert_eq!(after, Ok(vec![Operation::Blank]));
    // A start at the end of the side is a failure, wherever the other is.
    assert_eq!(cropped(100.0, 0.0, 20.0, 100.0), Err(Error::OutOfBounds));
    assert_eq!(cropped(0.0, 100.0, 50.0, 20.0), Err(Error::OutOfBounds));
    // A span below none fails whatever the other side does.
    assert_eq!(cropped(-10.0, 0.0, -10.0, 100.0), Err(Error::OutOfBounds));
    assert_eq!(cropped(-50.0, 0.0, 10.0, -10.0), Err(Error::OutOfBounds));
    // Negative infinity is no number either.
    let low = f64::NEG_INFINITY;
    assert_eq!(cropped(low, 0.0, 50.0, 50.0), Err(Error::OutOfBounds));
    // A side of 1e18 pixels is no number to cast, one below it is.
    assert_eq!(cropped(0.0, 0.0, 1.5625e17, 100.0), Err(Error::OutOfBounds));
    assert!(cropped(0.0, 0.0, 1.4e17, 100.0).is_ok());
    // The negative before the cut: a half pixel before the start is a pixel.
    assert_eq!(
        resolve(&[crop(-0.5, 0.0, 50.0, 50.0)], (100, 50)).map(|ops| ops.len()),
        Ok(1)
    );
}

#[test]
fn refuses_crops_outside_the_image() {
    let size = (100, 50);
    // A start past the last pixel, and a width below none.
    assert_eq!(
        resolve(&[crop(100.0, 0.0, 50.0, 50.0)], size),
        Err(Error::OutOfBounds)
    );
    assert_eq!(
        resolve(&[crop(0.0, 0.0, -10.0, 50.0)], size),
        Err(Error::OutOfBounds)
    );
    // Percentages PHP could never cast to an int.
    assert_eq!(
        resolve(&[crop(f64::NAN, 0.0, 50.0, 50.0)], size),
        Err(Error::OutOfBounds)
    );
    assert_eq!(
        resolve(&[crop(0.0, 0.0, f64::INFINITY, 50.0)], size),
        Err(Error::OutOfBounds)
    );
    // A side no image of any size has.
    let huge = 4_611_686_018_427_387_904.0;
    assert_eq!(
        resolve(&[crop(huge, 0.0, huge, 50.0)], (100, 100)),
        Err(Error::OutOfBounds)
    );
}

#[test]
fn keeps_the_size_each_operation_leaves() {
    // A crop's percentages are of the size the edits before it left,
    // the turns of 90 and 270 having swapped its sides.
    assert_eq!(
        resolve(
            &[
                Modifier::Rotate { angle: 90.0 },
                crop(0.0, 0.0, 50.0, 50.0),
                Modifier::Rotate { angle: 180.0 },
                crop(50.0, 0.0, 50.0, 50.0),
            ],
            (100, 200),
        ),
        Ok(vec![
            Operation::Rotate { quarters: 1 },
            Operation::Crop {
                x: 0,
                y: 0,
                width: 100,
                height: 50,
            },
            Operation::Rotate { quarters: 2 },
            Operation::Crop {
                x: 50,
                y: 0,
                width: 50,
                height: 25,
            },
        ])
    );
}

#[test]
fn flips_keep_their_place_among_the_other_modifiers() {
    let flip = |horizontal, vertical| Modifier::Flip {
        horizontal,
        vertical,
    };
    // A flip changes no side, so the crop after a turn still reads the turned size.
    assert_eq!(
        resolve(
            &[
                flip(true, false),
                Modifier::Rotate { angle: 90.0 },
                flip(false, true),
                crop(0.0, 0.0, 50.0, 50.0),
            ],
            (100, 200),
        ),
        Ok(vec![
            Operation::Flip {
                horizontal: true,
                vertical: false,
            },
            Operation::Rotate { quarters: 1 },
            Operation::Flip {
                horizontal: false,
                vertical: true,
            },
            Operation::Crop {
                x: 0,
                y: 0,
                width: 100,
                height: 50,
            },
        ])
    );
}

#[test]
fn a_crop_with_a_side_that_is_no_number_is_refused() {
    // Each of the four sides is cast on its own.
    let big = 1e30;
    for modifier in [
        crop(f64::NAN, 0.0, 50.0, 50.0),
        crop(0.0, big, 50.0, 50.0),
        crop(0.0, 0.0, big, 50.0),
        crop(0.0, 0.0, 50.0, f64::INFINITY),
    ] {
        assert_eq!(
            resolve(&[modifier], (100, 50)),
            Err(Error::OutOfBounds),
            "{modifier:?}"
        );
    }
}

/// What one request may ask of the image pool: a count of operations and
/// the pixels they work in all, refused before any is run.
#[test]
fn the_work_of_one_edit_is_bounded() {
    let flip = Modifier::Flip {
        horizontal: true,
        vertical: false,
    };
    // Many turns of an angle that grows nothing, or many flips.
    let small = (100, 50);
    assert!(resolve(&[flip; 32], small).is_ok());
    assert!(resolve(&[flip; 33], small).is_err());
    let turn = Modifier::Rotate { angle: 0.5 };
    assert!(resolve(&[turn; 33], small).is_err());
    assert!(resolve(&vec![turn; 40_000], small).is_err());
    // The pixels worked count in all: 16 passes over an image at the area
    // limit, and no more.
    let large = (16_000, 16_000);
    assert!(resolve(&[flip; 16], large).is_ok());
    assert!(resolve(&[flip; 17], large).is_err());
    // An operation that changes nothing costs nothing.
    let none = [Modifier::Rotate { angle: 0.0 }; 32];
    assert!(resolve(&none, large).is_ok());
    // Crops count the pixels they make, not the image's.
    let half = crop(0.0, 0.0, 50.0, 50.0);
    let crops = [flip, flip, half].repeat(10);
    assert!(resolve(&crops, large).is_ok());
}
