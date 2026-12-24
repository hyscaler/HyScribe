// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::codec::{Kept, decode, encode};
use crate::header::getimagesize;
use crate::hooks::NoHooks;
use crate::pixels::Pixels;
use crate::tests::corpus;
use hyscribe_phpser::json_decode;

fn pixels(bytes: &[u8]) -> Pixels {
    let kind = crate::header::image_type(bytes).unwrap();
    decode(bytes, kind, &Limits::default()).unwrap().pixels
}

fn history(json: &str) -> Vec<Change> {
    changes(&json_decode(json.as_bytes()).unwrap()).unwrap()
}

fn applied(json: &str) -> Pixels {
    let mut editor = Editor::load(&corpus("rgb.png"), "", &Limits::default(), &NoHooks).unwrap();
    apply(&mut editor, &history(json)).unwrap();
    editor.image
}

fn previewed(bytes: &[u8], json: &str) -> Result<Edited, Stopped> {
    preview(bytes, &history(json), &Limits::default(), &NoHooks)
}

/// The editor's JSON as `image_edit_apply_changes()` expands it.
#[test]
fn the_history_is_read_as_the_editor_writes_it() {
    let parsed = history(
        r#"[{"r":-90},{"f":2},{"c":{"x":1,"y":2.5,"w":30,"h":40}},{"c":{"x":0,"y":0,"w":1,"h":1,"r":2.0}},{"r":90.0},{"a":1},{"f":1,"r":4}]"#,
    );
    let crop = |r| Change::Crop {
        x: 0.0,
        y: 0.0,
        w: 1.0,
        h: 1.0,
        r,
    };
    assert_eq!(parsed[0], Change::Rotate(-90));
    assert_eq!(parsed[1], Change::Flip(2));
    let first = Change::Crop {
        x: 1.0,
        y: 2.5,
        w: 30.0,
        h: 40.0,
        r: None,
    };
    assert_eq!(parsed[2], first);
    assert_eq!(parsed[3], crop(Some(2.0)));
    assert_eq!(
        parsed[4..],
        [Change::Rotate(90), Change::None, Change::Rotate(4)]
    );
    // No list of changes, an empty one or JSON null, leaves the image as it is.
    for json in ["{}", "[]", "null", "5", "\"x\""] {
        assert_eq!(history(json), []);
    }
    // What PHP would do and this does not.
    let unported = |json: &str| changes(&json_decode(json.as_bytes()).unwrap());
    for json in [
        "[5]",
        r#"[{"r":"90"}]"#,
        r#"[{"r":1.5}]"#,
        r#"[{"r":1e300}]"#,
        r#"[{"f":"1"}]"#,
        r#"[{"c":5}]"#,
        r#"[{"c":{"x":1,"y":2,"w":3}}]"#,
        r#"[{"c":{"x":1,"w":3,"h":4}}]"#,
        r#"[{"c":{"x":1,"y":2,"h":4}}]"#,
        r#"[{"c":{"x":"1","y":2,"w":3,"h":4}}]"#,
        r#"[{"c":{"x":1,"y":2,"w":3,"h":4,"r":"2"}}]"#,
    ] {
        assert_eq!(unported(json), Err(Stopped::Unported), "{json}");
    }
}

/// Turns and flips of a row combine as PHP combines them, and apply in order.
#[test]
fn turns_and_flips_apply_as_the_editor_does() {
    let original = pixels(&corpus("rgb.png"));
    // The editor's positive angle turns counter-clockwise.
    assert_eq!(applied(r#"[{"r":90}]"#), original.rotate(3));
    assert_eq!(applied(r#"[{"r":-90}]"#), original.rotate(1));
    assert_eq!(applied(r#"[{"r":90},{"r":90}]"#), original.rotate(2));
    assert_eq!(applied(r#"[{"r":450}]"#), original.rotate(3));
    assert_eq!(applied(r#"[{"r":90},{"r":-90}]"#), original);
    assert_eq!(applied(r#"[{"r":0}]"#), original);
    assert_eq!(applied(r#"[{"r":360}]"#), original);
    // 1 turns the image upside down, 2 left to right; both together, or one twice, cancel.
    assert_eq!(applied(r#"[{"f":1}]"#), original.flip());
    assert_eq!(applied(r#"[{"f":2}]"#), original.flop());
    assert_eq!(applied(r#"[{"f":3}]"#), original.flip().flop());
    assert_eq!(applied(r#"[{"f":1},{"f":1}]"#), original);
    assert_eq!(applied(r#"[{"f":1},{"f":2}]"#), original.flip().flop());
    assert_eq!(applied(r#"[{"f":0}]"#), original);
    // Another kind in between keeps them apart.
    let apart = original.rotate(3).flip().rotate(3);
    assert_eq!(applied(r#"[{"r":90},{"f":1},{"r":90}]"#), apart);
    assert_eq!(applied(r#"[{"a":1},{"a":2}]"#), original);
    // A turn that is no quarter is not ported.
    let mut editor = Editor::load(&corpus("rgb.png"), "", &Limits::default(), &NoHooks).unwrap();
    assert_eq!(
        apply(&mut editor, &history(r#"[{"r":45}]"#)),
        Err(Stopped::Unported)
    );
    let sum = [Change::Rotate(i64::MAX), Change::Rotate(1)];
    assert_eq!(apply(&mut editor, &sum), Err(Stopped::Unported));
    // A side that no longer fits a pixel count is not ported, whichever side it is.
    for area in [
        r#"{"x":1,"y":1e12,"w":2,"h":2}"#,
        r#"{"x":1,"y":1,"w":2,"h":1e12}"#,
    ] {
        let json = format!(r#"[{{"c":{area}}}]"#);
        assert_eq!(apply(&mut editor, &history(&json)), Err(Stopped::Unported));
    }
}

/// A selection is of the preview unless it says its ratio.
#[test]
fn a_selection_is_scaled_to_the_image() {
    let original = pixels(&corpus("rgb.png"));
    // Up to 600 pixels the preview is the image itself.
    let area = r#"{"x":10,"y":20.9,"w":100,"h":50}"#;
    assert_eq!(
        applied(&format!(r#"[{{"c":{area}}}]"#)),
        original.crop(10, 20, 100, 50)
    );
    let ratio = r#"[{"c":{"x":10,"y":20,"w":100,"h":50,"r":2}}]"#;
    assert_eq!(applied(ratio), original.crop(20, 40, 200, 100));
    let null = r#"[{"c":{"x":10,"y":20,"w":100,"h":50,"r":null}}]"#;
    assert_eq!(applied(null), original.crop(10, 20, 100, 50));
    // After a turn it is the turned image's size.
    let turned = original.rotate(3);
    let after = r#"[{"r":90},{"c":{"x":0,"y":0,"w":30,"h":40}}]"#;
    assert_eq!(applied(after), turned.crop(0, 0, 30, 40));
    // Over 600 pixels the preview is smaller, and a selection is scaled up to the file.
    let big = corpus("big.png");
    let mut editor = Editor::load(&big, "", &Limits::default(), &NoHooks).unwrap();
    let select = Change::Crop {
        x: 10.0,
        y: 0.0,
        w: 100.0,
        h: 20.0,
        r: None,
    };
    apply(&mut editor, &[select]).unwrap();
    // 2600 pixels wide shown at 600: 10 * 4.33 is 43, 100 * 4.33 is 433, 20 * 4.33 is 86.
    assert_eq!(editor.size(), (433, 86));
    // What would not crop is not ported.
    let mut editor = Editor::load(&corpus("rgb.png"), "", &Limits::default(), &NoHooks).unwrap();
    for (x, w, h, r) in [
        (-5.0, 10.0, 10.0, None),
        (0.0, 0.0, 10.0, None),
        (0.0, 10.0, 0.0, None),
        (0.0, 1e12, 5.0, None),
        (0.0, 10.0, 10.0, Some(-1.0)),
    ] {
        let select = Change::Crop { x, y: 0.0, w, h, r };
        assert_eq!(
            apply(&mut editor, &[select]),
            Err(Stopped::Unported),
            "{x} {w} {h}"
        );
    }
}

/// The preview is the edited image, at most 600 pixels, in its own type.
#[test]
fn the_preview_fits_600_pixels() {
    let png = corpus("rgb.png");
    let small = previewed(&png, "[]").unwrap();
    assert_eq!(small.mime, "image/png");
    assert_eq!(pixels(&small.bytes), pixels(&png));
    let turned = previewed(&png, r#"[{"r":90}]"#).unwrap();
    assert_eq!(
        getimagesize(&turned.bytes).map(|i| (i.width, i.height)),
        Some((300, 400))
    );
    let wide = previewed(&corpus("big.png"), "[]").unwrap();
    assert_eq!(
        getimagesize(&wide.bytes).map(|i| (i.width, i.height)),
        Some((600, 60))
    );
    let tall = previewed(&corpus("big.png"), r#"[{"r":90}]"#).unwrap();
    assert_eq!(
        getimagesize(&tall.bytes).map(|i| (i.width, i.height)),
        Some((60, 600))
    );
    let jpeg = previewed(&corpus("big.jpg"), "[]").unwrap();
    assert_eq!(jpeg.mime, "image/jpeg");
    // Rounded as `wp_constrain_dimensions()` rounds.
    let odd = Pixels {
        width: 1000,
        height: 777,
        channels: 3,
        data: vec![9; 1000 * 777 * 3],
    };
    let file = encode(&odd, "image/png", 82, &Kept::default()).unwrap();
    let odd = previewed(&file, "[]").unwrap();
    assert_eq!(
        getimagesize(&odd.bytes).map(|i| (i.width, i.height)),
        Some((600, 466))
    );
}

/// What cannot be previewed: no image, one over a limit, one a pixel off
/// the size it would shrink to, and a history not ported.
#[test]
fn the_preview_stops_as_php_does() {
    let png = corpus("rgb.png");
    assert_eq!(previewed(b"no image", "[]"), Err(Stopped::Unported));
    let small = Limits {
        bytes: 10,
        ..Limits::default()
    };
    assert_eq!(preview(&png, &[], &small, &NoHooks), Err(Stopped::Load));
    assert_eq!(previewed(&png, r#"[{"r":45}]"#), Err(Stopped::Unported));
    // 601 wide would be 600: a pixel less, which is no size to resize to.
    let near = Pixels {
        width: 601,
        height: 100,
        channels: 3,
        data: vec![9; 601 * 100 * 3],
    };
    let file = encode(&near, "image/png", 82, &Kept::default()).unwrap();
    assert_eq!(previewed(&file, "[]"), Err(Stopped::Save));
}

/// `wp_constrain_dimensions()` of a box that is not whole.
#[test]
fn a_box_of_floats_constrains_as_php_does() {
    assert_eq!(constrained((1000, 777), (600.0, 466.2)), (600, 466));
    assert_eq!(constrained((100, 100), (0.0, 0.0)), (100, 100));
    // Only one side over its limit.
    assert_eq!(constrained((200, 50), (100.0, 100.0)), (100, 25));
    // A larger ratio that fits within rounding is kept over the smaller one.
    assert_eq!(constrained((3463, 215), (600.0, 37.0)), (600, 37));
    assert_eq!(constrained((50, 200), (100.0, 100.0)), (25, 100));
    // A side one short of its limit after rounding is raised to it.
    assert_eq!(constrained((465, 700), (177.0, 177.0)), (118, 177));
    assert_eq!(constrained((700, 465), (177.0, 177.0)), (177, 118));
    // The larger ratio would overflow the box.
    assert_eq!(constrained((300, 100), (100.0, 100.0)), (100, 33));
    assert_eq!(constrained((1, 1000), (5.0, 5.0)), (1, 5));
}

/// The numbers a history may hold: a float is whole only below 9e15.
#[test]
fn numbers_are_whole_below_the_limit() {
    let float = |text: &str| json_decode(text.as_bytes()).unwrap();
    assert_eq!(
        whole(&float("8000000000000000.0")),
        Some(8_000_000_000_000_000)
    );
    assert_eq!(whole(&float("9000000000000000.0")), None);
    assert_eq!(whole(&float("1.5")), None);
}

/// A turn or a flip after one of its kind is merged into it.
#[test]
fn turns_and_flips_of_a_kind_are_merged() {
    use Change::{Flip, None as Nothing, Rotate};
    assert_eq!(
        combined(&[Rotate(90), Rotate(90), Rotate(-270)]),
        Ok(vec![Rotate(-90)])
    );
    assert_eq!(combined(&[Flip(1), Flip(3)]), Ok(vec![Flip(2)]));
    assert_eq!(
        combined(&[Rotate(90), Flip(1), Rotate(90), Nothing, Flip(1), Flip(2)]),
        Ok(vec![Rotate(90), Flip(1), Rotate(90), Nothing, Flip(3)])
    );
    assert_eq!(
        combined(&[Rotate(i64::MAX), Rotate(1)]),
        Err(Stopped::Unported)
    );
}

/// `(int)` of a float that fits a size.
#[test]
fn a_float_fits_a_size_between_its_limits() {
    assert_eq!(truncated(-1.0), None);
    assert_eq!(truncated(-0.5), Some(0));
    assert_eq!(truncated(7.9), Some(7));
    assert_eq!(truncated(f64::from(u32::MAX) - 1.0), Some(u32::MAX - 1));
    assert_eq!(truncated(f64::from(u32::MAX)), None);
}

/// The size a preview is asked to resize to.
#[test]
fn a_preview_is_asked_for_600_pixels_at_most() {
    let near = |(w, h): (f64, f64), (want_w, want_h): (f64, f64)| {
        assert!(
            (w - want_w).abs() < 1e-9 && (h - want_h).abs() < 1e-9,
            "{w} {h}"
        );
    };
    near(scaled(2600, 260), (600.0, 60.0));
    near(scaled(260, 2600), (60.0, 600.0));
    near(scaled(1000, 777), (600.0, 466.2));
    near(scaled(600, 600), (600.0, 600.0));
    near(scaled(100, 50), (100.0, 50.0));
    near(scaled(10_000, 1), (600.0, 1.0));
    assert_eq!(preview_ratio(600, 10), 1.0);
}

/// A side one pixel short of its limit after rounding is raised to it.
#[test]
fn a_side_a_pixel_short_is_raised() {
    assert_eq!(constrained((1000, 100), (490.0, 50.0)), (490, 50));
    assert_eq!(constrained((100, 1000), (50.0, 490.0)), (50, 490));
}

/// A side exactly at its limit did not overflow, so the other side's shrink
/// that leaves it one short is not raised.
#[test]
fn a_side_at_its_limit_is_not_raised() {
    assert_eq!(constrained((100, 10_000), (100.0, 9900.0)), (99, 9900));
    assert_eq!(constrained((10_000, 100), (9900.0, 100.0)), (9900, 99));
}

/// The `history` parameter is read as PHP reads it, within bounds: a list
/// of changes, none for text that is no JSON list, and a refusal for a
/// history too long or with too many passes over the image.
#[test]
fn the_history_parameter_is_read_within_bounds() {
    assert_eq!(parse(b"[{\"r\":90}]"), Ok(vec![Change::Rotate(90)]));
    assert_eq!(parse(b" \n[]"), Ok(Vec::new()));
    // Not JSON, or JSON that is no list (an object is no array in PHP).
    assert_eq!(parse(b"nonsense"), Ok(Vec::new()));
    assert_eq!(parse(b"{\"0\":{\"r\":90}}"), Ok(Vec::new()));
    assert_eq!(parse(b"7"), Ok(Vec::new()));
    assert_eq!(parse(b""), Ok(Vec::new()));
    // What the changes do not read stays unported.
    assert_eq!(parse(b"[1]"), Err(Stopped::Unported));
    // Turns that follow one another are one pass: any number of them fit,
    // while alternating ones are each a pass.
    let turns = format!("[{}]", vec!["{\"r\":90}"; 5000].join(","));
    assert_eq!(parse(turns.as_bytes()).map(|c| c.len()), Ok(5000));
    let each = |n: usize| {
        let pair = "{\"r\":90},{\"f\":1}";
        format!("[{}]", vec![pair; n].join(","))
    };
    assert_eq!(parse(each(16).as_bytes()).map(|c| c.len()), Ok(32));
    assert_eq!(parse(each(17).as_bytes()), Err(Stopped::Budget));
    // Over the length.
    let long = format!("[{}]", " ".repeat(MAX_HISTORY));
    assert_eq!(parse(long.as_bytes()), Err(Stopped::Budget));
    let edge = format!("[{}]", " ".repeat(MAX_HISTORY - 2));
    assert_eq!(parse(edge.as_bytes()), Ok(Vec::new()));
}
