// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

#[test]
fn boundaries_are_read_from_the_content_type() {
    let cases: [(&[u8], Option<&[u8]>); 9] = [
        (b"multipart/form-data; boundary=abc", Some(b"abc")),
        (b"Multipart/Form-Data;boundary=\"a b;c\"", Some(b"a b;c")),
        (
            b"multipart/form-data; charset=x; BOUNDARY = xyz ; q=1",
            Some(b"xyz"),
        ),
        (b"multipart/form-data", None),
        (b"multipart/form-data; boundary=", None),
        (b"multipart/form-data; boundary", None),
        (b"multipart/mixed; boundary=abc", None),
        (b"text/plain; boundary=abc", None),
        (b"multipart/form-data; x=\"unclosed", None),
    ];
    for (content_type, boundary_found) in cases {
        assert_eq!(boundary(content_type), boundary_found, "{content_type:?}");
    }
    let long = [&b"multipart/form-data; boundary="[..], &[b'x'; 71]].concat();
    assert_eq!(boundary(&long), None);
    assert_eq!(boundary(&long[..long.len() - 1]), Some(&[b'x'; 70][..]));
}

/// A part with `headers` and `body`.
fn part(headers: &str, body: &[u8]) -> Vec<u8> {
    [b"--B\r\n", headers.as_bytes(), b"\r\n\r\n", body, b"\r\n"].concat()
}

/// The file of the field `field`, if one was sent.
fn find<'a>(form: &'a Form<'_>, field: &str) -> Option<&'a File<'a>> {
    form.files
        .iter()
        .find(|file| file.field == field.as_bytes())
}

#[test]
fn forms_give_fields_and_files() {
    let body = [
        &b"preamble\r\n"[..],
        &part("Content-Disposition: form-data; name=\"action\"", b"upload-attachment"),
        &part(
            "content-disposition: form-data; name=\"async-upload\"; filename=\"C:\\\\dir\\\\a b.jpg\"; size=3\r\nContent-Type: image/jpeg\r\nX-Other: 1\r\nNo colon",
            b"\xff\xd8bytes\r\n--C",
        ),
        &part(
            "Content-Disposition: form-data; name=post_data[context]",
            b"x&y=z",
        ),
        &part(
            "Content-Disposition: form-data; filename=\"dir/n.png\"; name=\"file\"",
            b"",
        ),
        b"--B--\r\nepilogue",
    ]
    .concat();
    let form = read(&body, b"B").unwrap();
    assert_eq!(
        form.fields,
        [
            (&b"action"[..], &b"upload-attachment"[..]),
            (&b"post_data[context]"[..], &b"x&y=z"[..]),
        ]
    );
    let file = find(&form, "async-upload").unwrap();
    assert_eq!(file.name, b"a b.jpg");
    assert_eq!(file.kind, b"image/jpeg");
    assert_eq!(file.bytes, b"\xff\xd8bytes\r\n--C");
    let other = find(&form, "file").unwrap();
    assert_eq!(
        (other.name, other.kind, other.bytes),
        (&b"n.png"[..], &b""[..], &b""[..])
    );
    assert!(find(&form, "missing").is_none());
    let post = form.post();
    assert_eq!(
        post.get_str("action"),
        Some(&Value::String(b"upload-attachment".to_vec()))
    );
    assert_eq!(
        post.get_path(&["post_data", "context"]),
        Some(&Value::String(b"x&y=z".to_vec()))
    );
}

/// A NUL ends a part's header line, as it ends PHP's C string: the file
/// name stops there, unquoted, and so does a type.
#[test]
fn a_nul_ends_a_header_line() {
    let body = [
        &part(
            "Content-Disposition: form-data; name=\"file\"; filename=\"a\0b.jpg\"\r\nContent-Type: image/jpeg\0x",
            b"bytes",
        ),
        &b"--B--\r\n"[..],
    ]
    .concat();
    let form = read(&body, b"B").unwrap();
    let file = find(&form, "file").unwrap();
    assert_eq!((file.name, file.kind), (&b"a"[..], &b"image/jpeg"[..]));
    assert_eq!(file.bytes, b"bytes");
}

#[test]
fn files_past_the_limit_are_dropped() {
    let mut body = Vec::new();
    for n in 0..22 {
        let headers = format!("Content-Disposition: form-data; name=\"f{n}\"; filename=\"{n}\"");
        body.extend(part(&headers, b"x"));
    }
    body.extend_from_slice(b"--B--");
    let form = read(&body, b"B").unwrap();
    assert_eq!(form.files.len(), 20);
    assert_eq!(&form.files[19].field[..], b"f19");
}

#[test]
fn bodies_it_cannot_read_are_none() {
    let named = "Content-Disposition: form-data; name=\"a\"";
    let cases: [&[u8]; 5] = [
        b"no boundary at all",
        b"--Bjunk",
        b"--B\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\nno end",
        b"--B\r\nno blank line\r\n--B--",
        &[&part(named, b"x")[..], b"--B"].concat(),
    ];
    for body in cases {
        let with_end = [body, b"--B--"].concat();
        let body = if body.ends_with(b"\r\n") {
            &with_end[..]
        } else {
            body
        };
        assert_eq!(
            read(body, b"B"),
            None,
            "{:?}",
            String::from_utf8_lossy(body)
        );
    }
    assert_eq!(read(b"--B--", b"B"), Some(Form::default()));
}

#[test]
fn disposition_filenames_are_php_s() {
    let cases: [(&[u8], Option<&[u8]>); 10] = [
        (b"attachment; filename=photo.jpg", Some(b"photo.jpg")),
        (b" attachment; filename=\"a b.jpg\" ", Some(b"a b.jpg")),
        (b"attachment;filename = x.png ; size=3", Some(b"x.png")),
        (
            b"attachment; filename=a.jpg; filename=b.jpg",
            Some(b"b.jpg"),
        ),
        (b"attachment; filename=\"q.jpg", Some(b"\"q.jpg")),
        (b"attachment; filename=\"\"", None),
        (b"attachment; filename=0", None),
        (b"attachment; filename=\"0\"", None),
        (b"filename=a.jpg", None),
        (b"attachment; name=a.jpg; nothing", None),
    ];
    for (value, filename) in cases {
        assert_eq!(
            disposition_filename(value).as_deref(),
            filename,
            "{value:?}"
        );
    }
}

/// A body of `reference/multipart/cases.list` as `printf '%b'` reads it,
/// `%big%`, `%long%` and `%many%` standing for what `golden.sh` sends.
fn listed(body: &[u8]) -> Vec<u8> {
    let text = String::from_utf8(body.to_vec()).unwrap();
    let field = |n: usize| {
        format!("--B\\r\\nContent-Disposition: form-data; name=\"n{n}\"\\r\\n\\r\\n{n}\\r\\n")
    };
    let text = text
        .replace("%big%", &"x".repeat(2_097_153))
        .replace("%long%", &"x".repeat(6000))
        .replace("%many%", &(1..=1015).map(field).collect::<String>());
    let mut out = Vec::new();
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        out.push(match b {
            b'\\' => match bytes.next().unwrap() {
                b'r' => b'\r',
                b'n' => b'\n',
                other => other,
            },
            b => b,
        });
    }
    out
}

/// A `tmp_name` as `echo.php` shows it: `TMP:` and the file's bytes.
fn shown(value: &mut Value, arrived: &[&[u8]]) {
    match value {
        Value::Array(entries) => entries.iter_mut().for_each(|(_, v)| shown(v, arrived)),
        Value::String(tmp) if !tmp.is_empty() => {
            let n = (1..=arrived.len())
                .find(|&n| *tmp == tmp_name(n).into_bytes())
                .unwrap();
            *tmp = [&b"TMP:"[..], arrived[n - 1]].concat();
        }
        _ => {}
    }
}

/// The forms of `reference/multipart/golden.sh` as PHP's RFC 1867 reader
/// makes them, with the oracle's `upload_max_filesize` of 2M.
#[test]
fn forms_are_php_s() {
    let golden = include_str!("../../tests/golden/multipart.tsv");
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    for line in golden.lines() {
        let [name, body, answer] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let body = listed(&hyscribe_testkit::unhex(body));
        let form = read(&body, b"B").unwrap();
        let (mut files, arrived) = form.files(2 << 20);
        if let Value::Array(entries) = &mut files {
            for (_, file) in entries.iter_mut() {
                if let Value::Array(attrs) = file {
                    let tmp = attrs.iter_mut().find(|(k, _)| *k == key("tmp_name"));
                    shown(&mut tmp.unwrap().1, &arrived);
                }
            }
        }
        let made = Value::Array(vec![
            (key("post"), form.post()),
            (key("files"), files),
            (key("input"), Value::String(Vec::new())),
        ]);
        let made = String::from_utf8(hyscribe_phpser::json_encode(&made).unwrap()).unwrap();
        let php = String::from_utf8(hyscribe_testkit::unhex(answer)).unwrap();
        assert_eq!(made, php, "{name}");
    }
}

/// Files sent with no file name do not count towards the limit, and once
/// a file is dropped every later one is.
#[test]
fn files_are_counted_as_php_counts_them() {
    let file = |name: &str, sent: &str| {
        let disposition =
            format!("Content-Disposition: form-data; name=\"{name}\"; filename=\"{sent}\"");
        part(&disposition, b"x")
    };
    let mut body = file("unnamed", "");
    for n in 0..21 {
        body.extend(file(&format!("f{n}"), "f"));
    }
    body.extend(file("late", ""));
    body.extend_from_slice(b"--B--");
    let form = read(&body, b"B").unwrap();
    let fields: Vec<&[u8]> = form.files.iter().map(|f| &f.field[..]).collect();
    assert_eq!(fields.len(), 21);
    assert_eq!((fields[0], fields[20]), (&b"unnamed"[..], &b"f19"[..]));
    // A file of exactly the limit arrives, as PHP's `upload_max_filesize` lets it.
    assert_eq!(form.files(1).1.len(), 20);
    assert_eq!(form.files(0).1.len(), 0);
    let names = [
        ("a[b][c]", true),
        ("a[]", true),
        ("a][", false),
        ("a[b]c", false),
        ("a[[b]]", false),
        ("a[b", false),
    ];
    for (field, kept) in names {
        assert_eq!(balanced(field.as_bytes()), kept, "{field}");
    }
}

#[test]
fn a_part_without_a_disposition_is_skipped_but_a_nameless_one_ends_the_form() {
    let named = |name: &str| format!("Content-Disposition: form-data; name=\"{name}\"");
    let mut body = part(&named("a"), b"1");
    body.extend(part("X-Other: 1", b"skipped"));
    body.extend(part(&named("b"), b"2"));
    body.extend(part("Content-Disposition: form-data", b"ends"));
    body.extend(part(&named("c"), b"3"));
    body.extend_from_slice(b"--B--");
    let form = read(&body, b"B").unwrap();
    let names: Vec<&[u8]> = form.fields.iter().map(|(name, _)| &name[..]).collect();
    assert_eq!(names, [b"a", b"b"]);
    // However many there are, they leave the count of parts as it was.
    let skipped = part("X-Other: 1", b"").repeat(MAX_PARTS);
    let body = [&skipped[..], &part(&named("z"), b"1"), b"--B--"].concat();
    assert_eq!(read(&body, b"B").unwrap().fields.len(), 1);
}

/// The comment form's reader is bounded as [`read`] is: fields past
/// `max_input_vars` are left out, what follows `max_multipart_body_parts`
/// parts is not read, and fields past `post_max_size` make no form.
#[test]
fn the_comment_form_is_bounded_as_any_form() {
    let field = |name: String, value: &[u8]| {
        let head = format!("--B\nContent-Disposition: form-data; name=\"{name}\"\n\n");
        [head.as_bytes(), value, b"\n"].concat()
    };
    let file = b"--B\nContent-Disposition: form-data; name=\"f\"; filename=\"x\"\n\n\n".to_vec();
    let fields = |n: usize| {
        (0..n)
            .map(|n| field(format!("f{n}"), b"1"))
            .collect::<Vec<_>>()
    };
    let read = |parts: Vec<Vec<u8>>| {
        let body = [&parts.concat()[..], b"--B--"].concat();
        comment_form(&body, b"B").map(|post| post.as_array().unwrap().len())
    };
    assert_eq!(read(fields(MAX_INPUT_VARS + 1)), Some(MAX_INPUT_VARS));
    let files = |n: usize| file.repeat(n);
    assert_eq!(
        read(vec![files(MAX_PARTS - 1), fields(1).concat()]),
        Some(1)
    );
    assert_eq!(read(vec![files(MAX_PARTS), fields(1).concat()]), Some(0));
    let long = |len: usize| vec![field("n".into(), &vec![b' '; len])];
    assert_eq!(read(long(MAX_FORM - 1)), Some(1));
    assert_eq!(read(long(MAX_FORM)), None);
}

/// The form of `body` as it was read before its pairs were registered as
/// they are: percent-encoded, joined and given to `parse_str()`.
fn encoded(form: &Form<'_>) -> Value {
    use hyscribe_phpser::{parse_str, rawurlencode};
    let pairs = form.fields.iter();
    let pairs = pairs.map(|(name, value)| [rawurlencode(name), rawurlencode(value)].join(&b'='));
    parse_str(&pairs.collect::<Vec<_>>().join(&b'&'))
}

#[test]
fn fields_are_what_parse_str_makes_of_them() {
    let names = [
        "a", "a", " b.c", "l[]", "l[]", "l[k][]", "l[7]", "l[]", "a[x]", "q[", "[z]", "", "m[ ]",
        "m[a.b]c", "e=f&g", "%41", "+",
    ];
    let mut body = Vec::new();
    for (n, name) in names.iter().enumerate() {
        let headers = format!("Content-Disposition: form-data; name=\"{name}\"");
        body.extend(part(&headers, format!("{n}&=%41+\0").as_bytes()));
    }
    let deep = format!(
        "Content-Disposition: form-data; name=\"d{}\"",
        "[]".repeat(65)
    );
    body.extend(part(&deep, b"x"));
    body.extend_from_slice(b"--B--");
    let form = read(&body, b"B").unwrap();
    assert_eq!(form.fields.len(), names.len() + 1);
    assert_eq!(form.post(), encoded(&form));
}

/// Fields and names are copied, so they are held to PHP's default
/// `post_max_size`; a file's bytes are not, and stay slices of the body.
#[test]
fn fields_and_names_are_bounded() {
    let name = |len: usize| {
        format!(
            "Content-Disposition: form-data; name=\"{}\"",
            "n".repeat(len)
        )
    };
    let sent = |parts: &[Vec<u8>]| [&parts.concat()[..], b"--B--"].concat();
    let whole = |body: &[u8]| read(body, b"B").is_some();
    assert!(whole(&sent(&[part(&name(1), &vec![b' '; MAX_FORM - 1])])));
    assert!(!whole(&sent(&[part(&name(1), &vec![b' '; MAX_FORM])])));
    assert!(!whole(&sent(&[part(&name(MAX_FORM), b"1")])));
    let half = part(&name(1), &vec![b' '; MAX_FORM / 2]);
    assert!(!whole(&sent(&[half.clone(), half])));
    // A file's field name, its file name twice, and its type.
    let file = |spare: usize| {
        let quarter = "f".repeat(MAX_FORM / 4);
        let kind = "k".repeat(MAX_FORM / 4 - spare);
        let headers = format!(
            "Content-Disposition: form-data; name=\"{quarter}\"; filename=\"{quarter}\"\r\nContent-Type: {kind}"
        );
        sent(&[part(&headers, &vec![b' '; MAX_FORM + 1])])
    };
    assert!(whole(&file(0)));
    let over = part("Content-Disposition: form-data; name=\"x\"", b"");
    assert!(whole(&[&over[..], &file(1)].concat()));
    assert!(!whole(&[&over[..], &file(0)].concat()));
}

/// Past `max_input_vars` fields the rest are left out and the files still
/// read, up to `max_multipart_body_parts`, past which nothing is.
#[test]
fn parts_are_counted_as_php_counts_them() {
    let field = part("Content-Disposition: form-data; name=\"a[]\"", b"1");
    let file = part(
        "Content-Disposition: form-data; name=\"f[]\"; filename=\"\"",
        b"",
    );
    let body = |fields: usize, files: usize| {
        [&field.repeat(fields)[..], &file.repeat(files), b"--B--"].concat()
    };
    let count = |body: &[u8]| {
        let form = read(body, b"B").unwrap();
        (form.fields.len(), form.files.len())
    };
    assert_eq!(count(&body(1000, 3)), (1000, 3));
    assert_eq!(count(&body(1010, 30)), (1000, 10));
    // `$_FILES` holds every file, however many entries that makes.
    let sent = body(0, 400);
    let (files, _) = read(&sent, b"B").unwrap().files(0);
    let names = files.get_path(&["f", "name"]).unwrap();
    assert_eq!(names.as_array().unwrap().len(), 400);
}
