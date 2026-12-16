// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

/// A `width` by `height` image of `channels` whose samples count up.
fn counting(width: u32, height: u32, channels: usize) -> Pixels {
    let data = (0..width as usize * height as usize * channels)
        .map(|i| (i % 251) as u8)
        .collect();
    Pixels {
        width,
        height,
        channels,
        data,
    }
}

fn grey(width: u32, height: u32, data: &[u8]) -> Pixels {
    Pixels {
        width,
        height,
        channels: 1,
        data: data.to_vec(),
    }
}

#[test]
fn turns_and_mirrors_pixels() {
    // 1 2 3
    // 4 5 6
    let image = grey(3, 2, &[1, 2, 3, 4, 5, 6]);
    assert_eq!(image.rotate(1), grey(2, 3, &[4, 1, 5, 2, 6, 3]));
    assert_eq!(image.rotate(2), grey(3, 2, &[6, 5, 4, 3, 2, 1]));
    assert_eq!(image.rotate(3), grey(2, 3, &[3, 6, 2, 5, 1, 4]));
    assert_eq!(image.rotate(4), image);
    assert_eq!(image.flip(), grey(3, 2, &[4, 5, 6, 1, 2, 3]));
    assert_eq!(image.flop(), grey(3, 2, &[3, 2, 1, 6, 5, 4]));
    let rgb = counting(3, 2, 3);
    assert_eq!(rgb.rotate(1).rotate(3), rgb);
    assert_eq!(rgb.flip().flip(), rgb);
}

#[test]
fn crops_within_the_image() {
    let image = grey(3, 3, &[1, 2, 3, 4, 5, 6, 7, 8, 9]);
    assert_eq!(image.crop(1, 1, 2, 2), grey(2, 2, &[5, 6, 8, 9]));
    assert_eq!(image.crop(2, 0, 5, 1), grey(1, 1, &[3]));
    assert_eq!(image.crop(4, 4, 1, 1), grey(0, 0, &[]));
}

#[test]
fn crops_exact_rectangles_only() {
    let image = grey(3, 3, &[1, 2, 3, 4, 5, 6, 7, 8, 9]);
    assert_eq!(image.crop_exact(1, 1, 2, 2), Ok(grey(2, 2, &[5, 6, 8, 9])));
    assert_eq!(image.crop_exact(0, 0, 3, 3), Ok(image.clone()));
    // Past an edge, or without pixels, is refused where crop() clamps.
    assert_eq!(image.crop_exact(2, 0, 5, 1), Err(Error::OutOfBounds));
    assert_eq!(image.crop_exact(4, 4, 1, 1), Err(Error::OutOfBounds));
    assert_eq!(image.crop_exact(0, 0, 0, 2), Err(Error::OutOfBounds));
    assert_eq!(image.crop_exact(0, 0, 2, 0), Err(Error::OutOfBounds));
    // A rectangle ending on the last pixel is still wholly within.
    assert_eq!(image.crop_exact(1, 1, 2, 2), Ok(grey(2, 2, &[5, 6, 8, 9])));
}

#[test]
fn turns_only_quarter_angles() {
    let image = grey(3, 2, &[1, 2, 3, 4, 5, 6]);
    // A positive angle turns clockwise, as the route's does.
    assert_eq!(image.rotate_cw(0.0), Ok(image.clone()));
    assert_eq!(image.rotate_cw(360.0), Ok(image.clone()));
    assert_eq!(image.rotate_cw(-360.0), Ok(image.clone()));
    assert_eq!(image.rotate_cw(90.0), Ok(image.rotate(1)));
    assert_eq!(image.rotate_cw(450.0), Ok(image.rotate(1)));
    assert_eq!(image.rotate_cw(180.0), Ok(image.rotate(2)));
    assert_eq!(image.rotate_cw(270.0), Ok(image.rotate(3)));
    assert_eq!(image.rotate_cw(-90.0), Ok(image.rotate(3)));
    // Any other angle, or no angle at all, is refused.
    for angle in [
        45.0,
        90.5,
        -45.0,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        assert_eq!(image.rotate_cw(angle), Err(Error::OutOfBounds), "{angle}");
    }
}

#[test]
fn samples_the_pixel_under_each_centre() {
    let image = grey(4, 1, &[10, 20, 30, 40]);
    assert_eq!(image.sample(2, 1), grey(2, 1, &[20, 40]));
    assert_eq!(
        image.sample(8, 2),
        grey(
            8,
            2,
            &[
                10, 10, 20, 20, 30, 30, 40, 40, 10, 10, 20, 20, 30, 30, 40, 40
            ]
        )
    );
}

#[test]
fn resizes_with_a_triangle_filter() {
    // A flat image stays flat; a ramp halves to the tent's means.
    let flat = grey(10, 6, &[77; 60]);
    assert_eq!(flat.resize(4, 3), grey(4, 3, &[77; 12]));
    let ramp = grey(4, 1, &[0, 100, 200, 250]);
    assert_eq!(ramp.resize(2, 1), grey(2, 1, &[71, 207]));
    // Growing interpolates between neighbours.
    assert_eq!(
        grey(2, 1, &[0, 200]).resize(4, 1),
        grey(4, 1, &[0, 50, 150, 200])
    );
    // Heavy reductions take the vertical pass first, with the same result
    // for a separable picture.
    let wide = counting(40, 40, 1);
    let small = wide.resize(4, 4);
    assert_eq!((small.width, small.height, small.data.len()), (4, 4, 16));
    let tall = wide.resize(39, 39);
    assert_eq!((tall.width, tall.height), (39, 39));
}

#[test]
fn weighs_colour_by_alpha() {
    // A transparent red pixel beside an opaque blue one: the colour comes
    // from the blue alone.
    let image = Pixels {
        width: 2,
        height: 1,
        channels: 4,
        data: vec![255, 0, 0, 0, 0, 0, 255, 255],
    };
    assert_eq!(image.resize(1, 1).data, vec![0, 0, 255, 128]);
    let clear = Pixels {
        width: 2,
        height: 1,
        channels: 2,
        data: vec![9, 0, 9, 0],
    };
    assert_eq!(clear.resize(1, 1).data, vec![0, 0]);
    assert!(clear.has_alpha());
    assert!(!counting(1, 1, 3).has_alpha());
}

#[test]
fn filters_down_first_from_a_quarter_of_the_area() {
    let image = grey(200, 200, &[0; 40_000]);
    assert!(!image.horizontal_first(53, 200));
    assert!(image.horizontal_first(54, 200));
}
