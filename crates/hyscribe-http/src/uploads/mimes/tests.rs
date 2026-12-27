// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::{Key, Value};
use hyscribe_testkit::hooks::recorded;

use super::*;
use crate::uploads::tests::corpus;

const JPG: &str = "jpg|jpeg|jpe";

fn pairs(pairs: &[(&str, &str)]) -> Value {
    let text = |value: &str| Value::String(value.as_bytes().to_vec());
    Value::Array(
        pairs
            .iter()
            .map(|(key, mime)| (Key::String(key.as_bytes().to_vec()), text(mime)))
            .collect(),
    )
}

fn table_with(answer: Value) -> Mimes {
    recorded(&[("upload_mimes", answer)], || allowed(false))
        .0
        .unwrap()
}

/// With no extension on the hook, or one that answers the table as it was,
/// the table is WordPress's, `htm|html` and `js` only with `unfiltered_html`.
#[test]
fn an_unfiltered_table_is_wordpress_s() {
    let plain = allowed_mimes(false);
    assert_eq!(allowed(false).unwrap(), plain);
    assert_eq!(table_with(pairs(&plain)), plain);
    assert!(
        !allowed(false)
            .unwrap()
            .iter()
            .any(|(pattern, _)| *pattern == "js")
    );
    assert!(
        allowed(true)
            .unwrap()
            .iter()
            .any(|(pattern, _)| *pattern == "js")
    );
    let (table, fired) = recorded(&[], || allowed(false));
    assert_eq!(table.unwrap(), plain);
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].0, "upload_mimes");
    assert_eq!(fired[0].2, [Value::Null]);
}

/// An extension may take types out, in the order it answers them, and put
/// back the types of the list; nothing else is let in.
#[test]
fn types_are_taken_out_and_only_listed_ones_added() {
    let plain = allowed_mimes(false);
    let png = plain.iter().find(|(pattern, _)| *pattern == "png").unwrap();
    let only = table_with(pairs(&[("png", png.1)]));
    assert_eq!(only, [*png]);
    let epub = ("epub", "application/epub+zip");
    let with_epub = table_with(pairs(&[("png", png.1), epub]));
    assert_eq!(with_epub, [*png, epub]);
    // Not on the list, a vector picture, markup, a script and a changed type.
    let outside = [
        ("svg", "image/svg+xml"),
        ("svgz", "image/svg+xml"),
        ("html", "text/html"),
        ("php", "application/x-httpd-php"),
        ("png", "text/html"),
        (JPG, "image/svg+xml"),
        ("epub", "text/html"),
    ];
    assert_eq!(table_with(pairs(&outside)), Mimes::new());
    // A pair twice is one; an entry that is no text or has a number for a
    // key is ignored; an answer that is no array changes nothing.
    let twice = table_with(pairs(&[("png", png.1), ("png", png.1)]));
    assert_eq!(twice, [*png]);
    let odd = Value::Array(vec![
        (Key::Int(0), Value::String(b"image/png".to_vec())),
        (Key::String(b"png".to_vec()), Value::Int(1)),
        (
            Key::String(b"\xff".to_vec()),
            Value::String(b"image/png".to_vec()),
        ),
        (
            Key::String(b"png".to_vec()),
            Value::String(b"\xff".to_vec()),
        ),
    ]);
    assert_eq!(table_with(odd), Mimes::new());
    assert_eq!(table_with(Value::Bool(false)), plain);
}

/// An upload of a type the filter took out is refused as PHP refuses it,
/// and a type it did not touch stands.
#[test]
fn a_type_taken_out_is_not_allowed() {
    let bytes = corpus("small.jpg");
    let png = allowed_mimes(false)
        .into_iter()
        .find(|(pattern, _)| *pattern == "png")
        .unwrap();
    let (kept, _) = recorded(&[], || checked(&bytes, "a.jpg", false).unwrap());
    assert_eq!(kept.ext_type, Some(("jpg".into(), "image/jpeg")));
    let answers = [("upload_mimes", pairs(&[("png", png.1)]))];
    let (out, _) = recorded(&answers, || checked(&bytes, "a.jpg", false).unwrap());
    assert_eq!(out.ext_type, None);
    // Nothing attached at all.
    assert_eq!(
        checked(&bytes, "a.jpg", false).unwrap().ext_type,
        Some(("jpg".into(), "image/jpeg"))
    );
    assert_eq!(checked(&bytes, "a.html", false).unwrap().ext_type, None);
}

fn filtered(answer: Value) -> Checked {
    let bytes = corpus("small.jpg");
    let answers = [("wp_check_filetype_and_ext", answer)];
    recorded(&answers, || checked(&bytes, "a.jpg", false).unwrap()).0
}

fn result(ext: Value, kind: Value, proper: Value) -> Value {
    let field = |name: &str, value| (Key::String(name.as_bytes().to_vec()), value);
    Value::Array(vec![
        field("ext", ext),
        field("type", kind),
        field("proper_filename", proper),
    ])
}

/// The `wp_check_filetype_and_ext` filter is given what PHP gives it and may
/// refuse the file, never change what the check found or let a refused file
/// through.
#[test]
fn the_check_filter_may_only_refuse() {
    let text = |value: &str| Value::String(value.as_bytes().to_vec());
    let bytes = corpus("small.jpg");
    let (same, fired) = recorded(&[], || checked(&bytes, "a.jpg", false).unwrap());
    assert_eq!(same.ext_type, Some(("jpg".into(), "image/jpeg")));
    let fired: Vec<_> = fired
        .iter()
        .filter(|(hook, ..)| hook == "wp_check_filetype_and_ext")
        .collect();
    assert_eq!(fired.len(), 1);
    assert_eq!(
        fired[0].1,
        result(text("jpg"), text("image/jpeg"), Value::Bool(false))
    );
    assert_eq!(fired[0].2[0], text(""));
    assert_eq!(fired[0].2[1], text("a.jpg"));
    assert_eq!(fired[0].2[3], Value::Bool(false));
    assert!(fired[0].2[2].as_array().unwrap().len() > 50);
    let same = result(text("jpg"), text("image/jpeg"), Value::Bool(false));
    assert_eq!(filtered(same).ext_type, Some(("jpg".into(), "image/jpeg")));
    // Changed to something else: what the check found stands.
    for changed in [
        result(text("svg"), text("image/svg+xml"), Value::Bool(false)),
        result(text("jpg"), text("text/html"), text("x.html")),
    ] {
        let out = filtered(changed);
        assert_eq!(out.ext_type, Some(("jpg".into(), "image/jpeg")));
        assert_eq!(out.proper_filename, None);
    }
    // Refused: false, nothing, an empty text, an empty array.
    for refusing in [
        result(Value::Bool(false), Value::Bool(false), Value::Bool(false)),
        result(text("jpg"), Value::Bool(false), Value::Bool(false)),
        result(Value::Null, text("image/jpeg"), Value::Bool(false)),
        result(text(""), text("image/jpeg"), Value::Bool(false)),
        result(text("jpg"), text(""), Value::Bool(false)),
        Value::Array(Vec::new()),
        Value::Array(vec![(
            Key::String(b"proper_filename".to_vec()),
            Value::String(b"a.jpg".to_vec()),
        )]),
    ] {
        let out = filtered(refusing.clone());
        assert_eq!(out.ext_type, None, "{refusing:?}");
        assert_eq!(out.proper_filename, None);
    }
    // An answer that is no array is taken as no answer.
    let kept = filtered(Value::Bool(false));
    assert_eq!(kept.ext_type, Some(("jpg".into(), "image/jpeg")));
    // A name PHP refuses is not given to the filter, which cannot let it in.
    let answers = [(
        "wp_check_filetype_and_ext",
        result(text("html"), text("text/html"), Value::Bool(false)),
    )];
    let (out, fired) = recorded(&answers, || checked(&bytes, "a.html", false).unwrap());
    assert_eq!(out.ext_type, None);
    assert!(
        fired
            .iter()
            .all(|(hook, ..)| hook != "wp_check_filetype_and_ext")
    );
}

/// A file renamed by the header check is given to the filter under its
/// proper name, and refusing it drops the new name too.
#[test]
fn a_renamed_file_is_refused_whole() {
    let text = |value: &str| Value::String(value.as_bytes().to_vec());
    let bytes = corpus("small.jpg");
    let (out, fired) = recorded(&[], || checked(&bytes, "a.png", false).unwrap());
    assert_eq!(out.proper_filename.as_deref(), Some("a.jpg"));
    let given = fired
        .iter()
        .find(|(hook, ..)| hook == "wp_check_filetype_and_ext")
        .unwrap();
    assert_eq!(
        given.1,
        result(text("jpg"), text("image/jpeg"), text("a.jpg"))
    );
    let answers = [(
        "wp_check_filetype_and_ext",
        result(Value::Bool(false), Value::Bool(false), text("a.jpg")),
    )];
    let (out, _) = recorded(&answers, || checked(&bytes, "a.png", false).unwrap());
    assert_eq!(out.ext_type, None);
    assert_eq!(out.proper_filename, None);
}

/// What `hex` spells; `-` is what PHP gave as false.
fn unhex(hex: &str) -> Option<Vec<u8>> {
    (hex != "-").then(|| hyscribe_testkit::unhex(hex))
}

/// The answers of the hooks for a state of the golden file.
fn answers_of(state: &str) -> Vec<(&'static str, Value)> {
    let plain = allowed_mimes(false);
    let mut table: Vec<(&str, &str)> = plain.clone();
    match state {
        "no-jpg" => {
            table.retain(|(pattern, _)| *pattern != JPG);
            vec![("upload_mimes", pairs(&table))]
        }
        "add-epub" => {
            table.push(("epub", "application/epub+zip"));
            vec![("upload_mimes", pairs(&table))]
        }
        "add-svg" => {
            table.push(("svg", "image/svg+xml"));
            vec![("upload_mimes", pairs(&table))]
        }
        "change-type" => {
            for pair in &mut table {
                if pair.0 == JPG {
                    pair.1 = "text/html";
                }
            }
            vec![("upload_mimes", pairs(&table))]
        }
        "refuse" => vec![(
            "wp_check_filetype_and_ext",
            result(Value::Bool(false), Value::Bool(false), Value::Bool(false)),
        )],
        "confirm-svg" => vec![(
            "wp_check_filetype_and_ext",
            result(
                Value::String(b"svg".to_vec()),
                Value::String(b"image/svg+xml".to_vec()),
                Value::Bool(false),
            ),
        )],
        _ => Vec::new(),
    }
}

type Found = (Option<(String, String)>, Option<String>);

/// Every state of `upload_mimes` and `wp_check_filetype_and_ext` that PHP
/// recorded (`reference/upload-mimes/golden.sh`) answers the same here, but
/// where the filter widens what the host can check: a vector picture, a
/// type the file's bytes cannot be checked against or a changed type is not
/// let in, and a filter that confirms a type cannot let a refused file in.
#[test]
fn php_s_table_is_narrowed_never_widened() {
    let golden = include_str!("../../../tests/golden/upload-mimes.tsv");
    let rows: Vec<Vec<&str>> = golden
        .lines()
        .map(|line| line.split('\t').collect())
        .collect();
    assert_eq!(rows.len(), 64);
    let read = |row: &[&str]| -> (String, Vec<u8>, Found) {
        let text = |hex| String::from_utf8(unhex(hex).unwrap()).unwrap();
        let found = |hex| unhex(hex).map(|bytes| String::from_utf8(bytes).unwrap());
        let ext_type = found(row[3]).zip(found(row[4]));
        (
            text(row[1]),
            unhex(row[2]).unwrap(),
            (ext_type, found(row[5])),
        )
    };
    let mut default: std::collections::BTreeMap<String, Found> = Default::default();
    for row in rows.iter().filter(|row| row[0] == "default") {
        let (name, _, found) = read(row);
        default.insert(name, found);
    }
    assert_eq!(default.len(), 8);
    let (mut same, mut narrowed) = (0, 0);
    for row in &rows {
        let (name, bytes, php) = read(row);
        let answers = answers_of(row[0]);
        let (ours, _) = recorded(&answers, || checked(&bytes, &name, false).unwrap());
        let ours: Found = (
            ours.ext_type.map(|(ext, mime)| (ext, mime.to_string())),
            ours.proper_filename,
        );
        // What the host leaves out of what PHP let through.
        let left_out = match (row[0], name.as_str()) {
            ("add-svg", "a.svg") => Some((None, None)),
            ("change-type", "a.png") => Some((None, Some("a.jpg".to_string()))),
            ("confirm-svg", _) => Some(default[&name].clone()),
            _ => None,
        };
        match left_out {
            Some(expected) => {
                assert_eq!(ours, expected, "{} {name}", row[0]);
                assert_ne!(ours, php, "{} {name}", row[0]);
                narrowed += 1;
            }
            None => {
                assert_eq!(ours, php, "{} {name}", row[0]);
                same += 1;
            }
        }
    }
    assert_eq!((same, narrowed), (54, 10));
}

/// A table or a file a filter did not run to its end on refuses the upload.
#[test]
fn a_type_that_was_not_checked_is_refused() {
    let unrun = |hook: &str| hyscribe_testkit::hooks::unrun(&[hook], None);
    let table = hyscribe_model::hooks::scoped(&unrun("upload_mimes"), || allowed(false));
    assert_eq!(table, Err(Unrun));
    let picture = corpus("small.jpg");
    for hook in ["upload_mimes", "wp_check_filetype_and_ext"] {
        let found =
            hyscribe_model::hooks::scoped(&unrun(hook), || checked(&picture, "small.jpg", false));
        assert!(
            matches!(found, Err(Refused::Message(ref said)) if said == NOT_CHECKED),
            "{hook}"
        );
    }
    let found = hyscribe_model::hooks::scoped(&unrun("another_hook"), || {
        checked(&picture, "small.jpg", false)
    });
    assert!(found.is_ok_and(|found| found.ext_type.is_some()));
}
