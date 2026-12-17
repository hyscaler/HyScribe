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

#[test]
fn refuses_crops_outside_the_image() {
    let size = (100, 50);
    // A start before the first pixel, PHP's round() of a negative half.
    assert_eq!(
        resolve(&[crop(-0.5, 0.0, 50.0, 50.0)], size),
        Err(Error::OutOfBounds)
    );
    // A start past the last pixel, and a width of no pixels that is not
    // a side but a refusal of the whole.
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
