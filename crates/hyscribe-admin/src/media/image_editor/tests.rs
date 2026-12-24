// SPDX-License-Identifier: AGPL-3.0-or-later

//! The panel `wp_image_editor()` prints, over the oracle's own source
//! (`reference/media-ajax/image-editor-golden.php`).

use hyscribe_phpser::{Key, Value, json_decode};

use super::{Note, Panel, Thumbnail, fill, image_editor};

const GOLDEN: &str = include_str!("../../../tests/golden/image-editor.tsv");

fn text(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

fn entries(pairs: &[(&str, Value)]) -> Value {
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    Value::Array(
        pairs
            .iter()
            .map(|(name, value)| (key(name), value.clone()))
            .collect(),
    )
}

fn meta(width: i64, height: i64, file: Option<&str>) -> Value {
    let mut pairs = vec![("width", Value::Int(width)), ("height", Value::Int(height))];
    pairs.extend(file.map(|file| ("file", text(file))));
    entries(&pairs)
}

fn backup(file: &str) -> Value {
    entries(&[("full-orig", entries(&[("file", text(file))]))])
}

fn golden(name: &str) -> String {
    let line = GOLDEN
        .lines()
        .find(|line| line.starts_with(&format!("{name}\t")));
    let json = line.unwrap().split_once('\t').unwrap().1;
    let html = json_decode(json.as_bytes()).unwrap();
    String::from_utf8(html.to_php_string()).unwrap()
}

/// `ours` is `php`, or the place where they part.
fn same(ours: &str, php: String) {
    let at = ours
        .bytes()
        .zip(php.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    let window = |text: &str| {
        text.get(at.saturating_sub(60)..(at + 80).min(text.len()))
            .map(str::to_string)
    };
    assert!(
        ours == php,
        "differ at {at}: {:?} and {:?}",
        window(ours),
        window(&php)
    );
}

fn panel<'a>(meta: &'a Value, backup_sizes: &'a Value) -> Panel<'a> {
    Panel {
        id: 801,
        nonce: "abc123def4",
        ajax: "/wp-admin/admin-ajax.php",
        meta,
        backup_sizes,
        rotate: true,
        note: None,
        rand: 4242,
        thumbnail: None,
    }
}

/// The five states of the golden print as PHP prints them.
#[test]
fn the_panel_prints_as_php_does() {
    let none = text("");
    let (plain, small, tall) = (
        meta(1200, 600, Some("2026/03/sunset.jpg")),
        meta(40, 30, Some("2026/03/sunset-e1.jpg")),
        meta(1000, 1200, Some("a.jpg")),
    );
    same(
        &image_editor(&panel(&plain, &none)).unwrap(),
        golden("plain"),
    );
    let kept = backup("sunset.jpg");
    let mut restorable = panel(&small, &kept);
    restorable.note = Some(Note::Msg("Image restored successfully."));
    same(&image_editor(&restorable).unwrap(), golden("restorable"));
    let mut unrotatable = panel(&tall, &none);
    unrotatable.rotate = false;
    unrotatable.note = Some(Note::Error("Cannot save image metadata."));
    same(&image_editor(&unrotatable).unwrap(), golden("unrotatable"));
    let square = meta(600, 599, Some("2026/03/sunset.jpg"));
    same(
        &image_editor(&panel(&square, &backup("sunset.jpg"))).unwrap(),
        golden("restored"),
    );
    let fileless = meta(2560, 1280, None);
    same(
        &image_editor(&panel(&fileless, &backup("sunset.jpg"))).unwrap(),
        golden("backupless"),
    );
}

/// The thumbnail settings print as PHP prints them.
#[test]
fn the_thumbnail_settings_print_as_php_does() {
    let none = text("");
    let meta = entries(&[
        ("width", Value::Int(1200)),
        ("height", Value::Int(600)),
        ("file", text("2026/03/sunset.jpg")),
    ]);
    let mut shown = panel(&meta, &none);
    shown.thumbnail = Some(Thumbnail {
        url: "http://wp.test/wp-content/uploads/2026/03/sunset-150x75.jpg",
        size: (160, 107),
    });
    same(&image_editor(&shown).unwrap(), golden("thumbnails"));
}

/// Without a width and a height there is no panel, and a null is no size.
#[test]
fn a_panel_needs_a_size() {
    let none = text("");
    for meta in [
        entries(&[("width", Value::Int(5))]),
        entries(&[("height", Value::Int(5))]),
        entries(&[("width", Value::Null), ("height", Value::Int(5))]),
        entries(&[("width", Value::Int(5)), ("height", Value::Null)]),
        Value::Array(Vec::new()),
    ] {
        assert_eq!(image_editor(&panel(&meta, &none)), None);
    }
}

/// A backup whose original is no array, or the file the image shows, offers no restore.
#[test]
fn a_restore_needs_another_original() {
    let size = meta(10, 10, Some("a/b.png"));
    let restore = |backup: &Value| {
        image_editor(&panel(&size, backup))
            .unwrap()
            .contains("imgedit-restore")
    };
    assert!(restore(&backup("c.png")));
    assert!(!restore(&backup("b.png")));
    assert!(!restore(&entries(&[("full-orig", text("c.png"))])));
    assert!(!restore(&entries(&[(
        "full-orig",
        entries(&[("width", Value::Int(1))])
    )])));
}

/// A value holding another placeholder's name is printed as it is.
#[test]
fn values_are_not_filled_again() {
    let values = [("A", "@B@"), ("B", "b")];
    assert_eq!(fill("@A@ @B@ @C@ @ x@A", &values), "@B@ b @C@ @ x@A");
    let tricky = entries(&[("width", text("@ID@")), ("height", Value::Int(5))]);
    let html = image_editor(&panel(&tricky, &backup("c"))).unwrap();
    assert!(html.contains("value=\"@ID@\""));
}
