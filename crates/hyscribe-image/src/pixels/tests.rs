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
    assert!(!horizontal_first((image.width, image.height), (53, 200)));
    assert!(horizontal_first((image.width, image.height), (54, 200)));
}

#[test]
fn plans_turns_as_rotate_image_does() {
    // A quarter turn to within the shears' epsilon is whole quarters.
    for (degrees, quarters) in [
        (0.0, 0),
        (360.0, 0),
        (360.0 + 1e-11, 0),
        (90.0, 1),
        (450.0, 1),
        (450.0 - 1e-11, 1),
        (180.0, 2),
        (270.0, 3),
        (-90.0, 3),
        (630.0, 3),
        (1e300, 0),
    ] {
        assert_eq!(
            plan_turn(degrees),
            Ok(Turn::Quarters(quarters)),
            "{degrees}"
        );
    }
    for degrees in [360.0 + 1e-9, 361.0, 405.0, 330.0, -45.0, 90.00001, 1e18] {
        assert_eq!(plan_turn(degrees), Ok(Turn::Free), "{degrees}");
    }
    // The shears decide, each under EPSILON: an angle of 1e-12 radians is
    // none (the shear of x, half of it, alone would take 1.5e-12), and one
    // 0.02% under 1e-12 stays none whether or not 360 degrees were added to
    // it on the way, which costs the last bits.
    assert_eq!(plan_turn(4.0107e-11), Ok(Turn::Quarters(0)));
    assert_eq!(plan_turn(5.728e-11), Ok(Turn::Quarters(0)));
    assert_eq!(plan_turn(8.594e-11), Ok(Turn::Free));
    for degrees in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(plan_turn(degrees), Err(Error::Rotate), "{degrees}");
    }
}

#[test]
fn makes_the_canvases_imagick_makes() {
    // `turn-sizes.tsv`: Imagick's sizes of 1872 turns, quarters and shears.
    let golden = include_str!("../../tests/golden/turn-sizes.tsv");
    for line in golden.lines() {
        let [angle, width, height, to_width, to_height] = line.split('\t').collect::<Vec<_>>()[..]
        else {
            panic!("{line}");
        };
        let (angle, width, height): (f64, u32, u32) = (
            angle.parse().unwrap(),
            width.parse().unwrap(),
            height.parse().unwrap(),
        );
        let degrees = 360.0 + angle;
        let size = match plan_turn(degrees).unwrap() {
            Turn::Quarters(quarters) if quarters % 2 == 1 => (height, width),
            Turn::Quarters(_) => (width, height),
            Turn::Free => turned_size((width, height), degrees).unwrap(),
        };
        assert_eq!(
            format!("{}\t{}", size.0, size.1),
            format!("{to_width}\t{to_height}"),
            "{line}"
        );
    }
    // No canvas past what a size holds.
    assert_eq!(turned_size((u32::MAX, u32::MAX), 405.0), None);
    assert_eq!(turned_size((3, 3), f64::NAN), None);
    // The largest canvas is a size, a pixel more is not: 360 degrees adds two.
    assert_eq!(turned_size((u32::MAX - 2, 1), 360.0), Some((u32::MAX, 3)));
    assert_eq!(turned_size((u32::MAX - 1, 1), 360.0), None);
    assert_eq!(turned_size((1, u32::MAX - 1), 360.0), None);
}

#[test]
fn turns_freely_onto_a_transparent_canvas() {
    // A flat opaque image: its colour inside, none outside, alpha added.
    let flat = Pixels {
        width: 20,
        height: 12,
        channels: 3,
        data: [10, 20, 30].repeat(240),
    };
    let degrees = 390.0;
    let size = turned_size((20, 12), degrees).unwrap();
    let turned = flat.turn(degrees, size);
    assert_eq!(
        (turned.width, turned.height, turned.channels),
        (size.0, size.1, 4)
    );
    let at = |x: u32, y: u32| {
        let from = (y as usize * turned.width as usize + x as usize) * 4;
        turned.data[from..from + 4].to_vec()
    };
    assert_eq!(at(size.0 / 2, size.1 / 2), [10, 20, 30, 255]);
    assert_eq!(at(0, 0), [0, 0, 0, 0]);
    assert_eq!(at(size.0 - 1, size.1 - 1), [0, 0, 0, 0]);
    // Its edge is mixed with the nothing past it, the colour not darkened.
    let edge = turned
        .data
        .chunks(4)
        .filter(|p| p[3] > 0 && p[3] < 255)
        .collect::<Vec<_>>();
    assert!(!edge.is_empty());
    assert!(edge.iter().all(|p| p[..3] == [10, 20, 30]));
    // The turn moves clockwise: the top left corner stays the highest point, left of the middle.
    let corner = |x: u32, y: u32| at(x, y)[3];
    let top = (0..size.1)
        .find(|&y| (0..size.0).any(|x| corner(x, y) > 128))
        .unwrap();
    let top_x = (0..size.0).find(|&x| corner(x, top) > 128).unwrap();
    assert!(top_x < size.0 / 2);
}

#[test]
fn keeps_alpha_and_gives_grey_one() {
    // Half transparent stays half transparent, its colour unmixed.
    let veiled = Pixels {
        width: 16,
        height: 16,
        channels: 4,
        data: [200, 100, 50, 128].repeat(256),
    };
    let size = turned_size((16, 16), 400.0).unwrap();
    let turned = veiled.turn(400.0, size);
    let middle = (size.1 as usize / 2 * size.0 as usize + size.0 as usize / 2) * 4;
    assert_eq!(turned.data[middle..middle + 4], [200, 100, 50, 128]);
    // Grey gains an alpha channel, grey and alpha keep theirs.
    let grey = Pixels {
        width: 16,
        height: 16,
        channels: 1,
        data: vec![77; 256],
    };
    let turned = grey.turn(400.0, size);
    assert_eq!(turned.channels, 2);
    let middle = (size.1 as usize / 2 * size.0 as usize + size.0 as usize / 2) * 2;
    assert_eq!(turned.data[middle..middle + 2], [77, 255]);
    let both = Pixels {
        channels: 2,
        data: [77, 128].repeat(256),
        ..grey
    };
    assert_eq!(both.turn(400.0, size).channels, 2);
    assert_eq!(both.turn(400.0, size).data[middle..middle + 2], [77, 128]);
}
