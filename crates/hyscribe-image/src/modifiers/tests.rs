// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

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
    assert_eq!(resolve(&[Modifier::Rotate { angle: 0.0 }], size), Ok(vec![]));
    assert_eq!(
        resolve(&[Modifier::Rotate { angle: 360.0 }], size),
        Ok(vec![])
    );
    // Only quarter turns are turned.
    assert_eq!(
        resolve(&[Modifier::Rotate { angle: 45.0 }], size),
        Err(Error::OutOfBounds)
    );
    assert_eq!(
        resolve(&[Modifier::Rotate { angle: 90.5 }], size),
        Err(Error::OutOfBounds)
    );
    assert_eq!(
        resolve(&[Modifier::Rotate { angle: f64::NAN }], size),
        Err(Error::OutOfBounds)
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
fn refuses_crops_outside_the_image() {
    let size = (100, 50);
    // Past the right edge, even when the width is the image's own and
    // only the height is cut, and past the bottom one.
    assert_eq!(
        resolve(&[crop(25.0, 0.0, 100.0, 50.0)], size),
        Err(Error::OutOfBounds)
    );
    assert_eq!(
        resolve(&[crop(0.0, 50.0, 100.0, 60.0)], size),
        Err(Error::OutOfBounds)
    );
    // A start before the first pixel, PHP's round() of a negative half.
    assert_eq!(
        resolve(&[crop(-0.5, 0.0, 50.0, 50.0)], size),
        Err(Error::OutOfBounds)
    );
    // A side of no pixels is not a crop.
    assert_eq!(
        resolve(&[crop(0.0, 0.0, 0.0, 50.0)], size),
        Err(Error::OutOfBounds)
    );
    assert_eq!(
        resolve(&[crop(0.0, 0.0, 50.0, 0.0)], size),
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
