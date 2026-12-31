// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::{json_decode, json_encode};
use hyscribe_testkit::unhex;
use sha2::{Digest, Sha256};

use super::*;
use crate::fixture::{Fake, ThemeTestData, attachment, meta, site};

/// The icon of the file's type, by extension, then by MIME type.
#[test]
fn files_have_their_type_s_icon() {
    assert_eq!(icon_name(b"2026/a.MP3", ""), "audio");
    assert_eq!(icon_name(b"2026/a.pdf", "application/pdf"), "document");
    assert_eq!(icon_name(b"2026/notes", "text/plain"), "text");
    assert_eq!(icon_name(b"2026/mp3", ""), "default");
    assert_eq!(icon_name(b"2026/a.jpg", "image/jpeg"), "default");
}

/// Every case of `reference/attachment-image/golden.sh`, by hash: the
/// fixture's content is not ours to commit.
#[test]
fn matches_php() {
    let site = ThemeTestData {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let golden = include_str!("../../tests/golden/attachment-image.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let id: u64 = fields[0].parse().unwrap();
        let attrs = json_decode(&unhex(fields[2])).unwrap();
        let attrs: Vec<(String, Vec<u8>)> = attrs
            .as_array()
            .unwrap()
            .iter()
            .map(|(k, v)| {
                (
                    String::from_utf8(k.to_php_string()).unwrap(),
                    v.to_php_string(),
                )
            })
            .collect();
        let attrs: Vec<(&str, Vec<u8>)> =
            attrs.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
        let ours = wp_get_attachment_image(
            &site,
            &Loading::default(),
            id,
            fields[1],
            &attrs,
            &ImageOptions::default(),
        );
        let hash: String = Sha256::digest(&ours)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if hash != fields[3] {
            // Only names and hashes: the fixture's content must not reach logs; `RAW=1`
            // on the golden script shows PHP's HTML locally.
            failures.push(format!("{id} {} {}: ours {hash}", fields[1], fields[2]));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(10)].join("\n")
    );
    assert_eq!(golden.lines().count(), 1053);
}

#[test]
fn upload_urls_follow_the_options() {
    let base = |options| String::from_utf8(upload_baseurl(&site_options(&site(options)))).unwrap();
    assert_eq!(base(vec![]), "http://s.test/wp-content/uploads");
    assert_eq!(base(vec![("upload_path", "media")]), "http://s.test/media");
    assert_eq!(
        base(vec![("upload_path", "/srv/up")]),
        "http://s.test/wp-content/uploads"
    );
    assert_eq!(
        base(vec![("upload_url_path", "http://cdn.test/u")]),
        "http://cdn.test/u"
    );
}

#[test]
fn attachment_urls() {
    let mut site = site(vec![]);
    site.posts = vec![
        attachment(5, "image/jpeg", "http://g.test/x.jpg"),
        attachment(6, "image/jpeg", ""),
    ];
    site.posts.extend([
        attachment(7, "image/jpeg", ""),
        attachment(8, "image/jpeg", ""),
    ]);
    site.meta = vec![
        (
            7,
            "_wp_attached_file",
            b"/var/www/wp-content/uploads/2020/01/a.jpg".to_vec(),
        ),
        (
            8,
            "_wp_attached_file",
            b"/x/wp-content/uploads/a.jpg".to_vec(),
        ),
    ];
    let url = |id| attachment_url(&site, id).map(|u| String::from_utf8(u).unwrap());
    assert_eq!(url(5).as_deref(), Some("http://g.test/x.jpg"));
    assert_eq!(url(6), None);
    assert_eq!(
        url(7).as_deref(),
        Some("http://s.test/wp-content/uploads/2020/01/a.jpg")
    );
    assert_eq!(
        url(8).as_deref(),
        Some("http://s.test/wp-content/uploads/a.jpg")
    );
    assert_eq!(relative_path(b"a.jpg"), b"");
    assert_eq!(replace(b"x/a.jpg/a.jpg", b"a.jpg", b"b"), b"x/b/b");
    assert_eq!(find(b"", 0, b""), Some(0));
    assert_eq!(image_downsize(&site, 6, "full"), None);
}

#[test]
fn downsizes_files_that_are_not_images() {
    let mut site = site(vec![
        ("thumbnail_size_w", "150"),
        ("thumbnail_size_h", "150"),
        ("medium_size_w", "300"),
        ("medium_size_h", "300"),
    ]);
    site.posts = vec![
        hyscribe_model::Post {
            id: 9,
            post_type: "post".into(),
            ..Default::default()
        },
        attachment(10, "application/pdf", ""),
        attachment(11, "application/pdf", ""),
        attachment(12, "import", ""),
        attachment(13, "import", ""),
        attachment(14, "image/jpeg", ""),
    ];
    let full = r#"{"sizes":{"full":{"file":"doc-pdf.jpg","width":100,"height":200},"thumbnail":{"file":"doc-pdf-150x150.jpg","width":150,"height":150}}}"#;
    site.meta = vec![
        (10, "_wp_attached_file", b"2020/doc.pdf".to_vec()),
        (10, "_wp_attachment_metadata", meta(full)),
        (11, "_wp_attached_file", b"2020/doc.pdf".to_vec()),
        (12, "_wp_attached_file", b"2020/p.png".to_vec()),
        (
            12,
            "_wp_attachment_metadata",
            meta(r#"{"width":10,"height":20,"file":"2020/p.png","sizes":{}}"#),
        ),
        (13, "_wp_attached_file", b"2020/p.txt".to_vec()),
        (14, "_wp_attached_file", b"a.jpg".to_vec()),
        (14, "_wp_attachment_metadata", b"not serialized".to_vec()),
    ];
    let down = |id, size| {
        image_downsize(&site, id, size).map(|(u, w, h)| (String::from_utf8(u).unwrap(), w, h))
    };
    let uploads = "http://s.test/wp-content/uploads";
    assert_eq!(down(9, "full"), None);
    assert_eq!(
        down(10, "full"),
        Some((format!("{uploads}/2020/doc-pdf.jpg"), 100, 200))
    );
    assert_eq!(
        down(10, "thumbnail"),
        Some((format!("{uploads}/2020/doc-pdf-150x150.jpg"), 150, 150))
    );
    assert_eq!(down(11, "full"), None);
    assert_eq!(
        down(12, "medium"),
        Some((format!("{uploads}/2020/p.png"), 10, 20))
    );
    assert_eq!(down(13, "full"), None);
    let html = wp_get_attachment_image(
        &site,
        &Loading::default(),
        14,
        "full",
        &[],
        &ImageOptions::default(),
    );
    assert_eq!(
        String::from_utf8(html).unwrap(),
        format!(
            "<img src=\"{uploads}/a.jpg\" class=\"attachment-full size-full\" alt=\"\" decoding=\"async\" loading=\"lazy\" />"
        )
    );
}

#[test]
fn constrains_dimensions() {
    assert_eq!(
        constrain_for_editor(&site(vec![]), (1000, 1000), Size::Named("thumbnail"), false),
        (96, 96)
    );
    let unlimited = site(vec![("medium_size_w", "0"), ("medium_size_h", "0")]);
    assert_eq!(
        constrain_for_editor(&unlimited, (500, 400), Size::Named("medium"), false),
        (500, 400)
    );
    // One pixel short of the limit rounds up to it.
    assert_eq!(constrain_dimensions(600, 401, 300, 200), (300, 200));
    assert_eq!(constrain_dimensions(401, 600, 200, 300), (200, 300));
    // A side already at its limit is not rounded up.
    assert_eq!(constrain_dimensions(1000, 1000, 1000, 999), (999, 999));
    // The larger ratio when it fits both sides, by rounding.
    assert_eq!(constrain_dimensions(10, 1000, 4, 420), (4, 420));
    assert_eq!(constrain_dimensions(1000, 10, 420, 4), (420, 4));
    // A side one short of a limit it was not scaled to stays.
    assert_eq!(constrain_dimensions(100, 299, 300, 300), (100, 299));
    assert_eq!(constrain_dimensions(299, 100, 300, 300), (299, 100));
}

#[test]
fn srcsets() {
    let made = |size, src: &str, json: &str| {
        srcset(
            size,
            src.as_bytes(),
            &json_decode(json.as_bytes()).unwrap(),
            b"http://s.test/u/",
            0,
        )
    };
    let sized = r#"{"file":"a.jpg","width":1000,"height":500,"sizes":{"bad":"x","m":{"file":"a-300x150.jpg","width":300,"height":150},"m2":{"file":"a-300x150b.jpg","width":300,"height":150},"big":{"file":"a-4000x2000.jpg","width":4000,"height":2000}}}"#;
    assert_eq!(made((0, 0), "http://s.test/u/a.jpg", sized), None);
    // Same widths replace each other; the source comes first.
    assert_eq!(
        made((1000, 500), "http://s.test/u/a.jpg", sized).as_deref(),
        Some("http://s.test/u/a.jpg 1000w, http://s.test/u/a-300x150b.jpg 300w")
    );
    let edited = r#"{"file":"2020/a-e1234567890123.jpg","width":1000,"height":500,"sizes":{"m":{"file":"a-300x150.jpg","width":300,"height":150},"e":{"file":"a-e1234567890123-300x150.jpg","width":300,"height":150},"z":{"file":"-e1234567890123-z.jpg","width":300,"height":150}}}"#;
    assert_eq!(
        made(
            (1000, 500),
            "http://s.test/u/2020/a-e1234567890123.jpg",
            edited
        )
        .as_deref(),
        Some(
            "http://s.test/u/2020/a-e1234567890123.jpg 1000w, http://s.test/u/2020/a-e1234567890123-300x150.jpg 300w"
        )
    );
    let gif = r#"{"file":"g.gif","width":200,"height":200,"sizes":{"thumbnail":{"file":"g-150x150.gif","width":150,"height":150,"mime-type":"image/gif"},"medium":{"file":"g-100x100.gif","width":100,"height":100,"mime-type":"image/gif"}}}"#;
    assert_eq!(made((200, 200), "http://s.test/u/g.gif", gif), None);
    assert_eq!(
        made((150, 150), "http://s.test/u/g-150x150.gif", gif).as_deref(),
        Some("http://s.test/u/g-150x150.gif 150w, http://s.test/u/g-100x100.gif 100w")
    );
    let square = r#"{"file":"q.jpg","width":2,"height":2,"sizes":{"t":{"file":"q-1x1.jpg","width":1,"height":1}}}"#;
    assert_eq!(
        made((1, 1), "http://s.test/u/q-1x1.jpg", square).as_deref(),
        Some("http://s.test/u/q-1x1.jpg 1w, http://s.test/u/q.jpg 2w")
    );
    let four = r#"{"file":"q.jp","width":2,"height":2,"sizes":{"t":{"file":"q-1x1.jp","width":1,"height":1}}}"#;
    assert_eq!(
        made((1, 1), "http://s.test/u/q-1x1.jp", four).as_deref(),
        Some("http://s.test/u/q-1x1.jp 1w, http://s.test/u/q.jp 2w")
    );
    // Only the first file the source contains is the source.
    let later = r#"{"file":"a.jpg","width":1000,"height":500,"sizes":{"m":{"file":"a-300x150.jpg","width":300,"height":150},"big":{"file":"x150.jpg","width":600,"height":300},"wide":{"file":"a-2048.jpg","width":2048,"height":1024}}}"#;
    assert_eq!(
        made((300, 150), "http://s.test/u/a-300x150.jpg", later).as_deref(),
        Some(
            "http://s.test/u/a-300x150.jpg 300w, http://s.test/u/x150.jpg 600w, http://s.test/u/a-2048.jpg 2048w, http://s.test/u/a.jpg 1000w"
        )
    );
    // Thirteen digits without `-e` do not mark an edited image.
    let digits = r#"{"file":"a-x1234567890123.jpg","width":1000,"height":500,"sizes":{"m":{"file":"a-300x150.jpg","width":300,"height":150}}}"#;
    assert_eq!(
        made((1000, 500), "http://s.test/u/a-x1234567890123.jpg", digits).as_deref(),
        Some("http://s.test/u/a-x1234567890123.jpg 1000w, http://s.test/u/a-300x150.jpg 300w")
    );
    assert_eq!(
        made((10, 10), "a", r#"{"file":"a","sizes":{"m":{}}}"#),
        None
    );
    assert_eq!(
        made((10, 10), "a", r#"{"file":"abcd.jpg","sizes":{}}"#),
        None
    );
}

#[test]
fn given_attributes() {
    let mut site = site(vec![("medium_size_w", "300"), ("medium_size_h", "300")]);
    site.posts = vec![attachment(20, "image/jpeg", "")];
    let stored = r#"{"file":"2020/a.jpg","width":1000,"height":500,"sizes":{"medium":{"file":"a-300x150.jpg","width":300,"height":150,"mime-type":"image/jpeg"}}}"#;
    site.meta = vec![
        (20, "_wp_attached_file", b"2020/a.jpg".to_vec()),
        (20, "_wp_attachment_metadata", meta(stored)),
        (20, "_wp_attachment_image_alt", b" <b>Alt</b> ".to_vec()),
    ];
    let image = |attr: &[(&str, Vec<u8>)]| {
        String::from_utf8(wp_get_attachment_image(
            &site,
            &Loading::default(),
            20,
            "medium",
            attr,
            &ImageOptions::default(),
        ))
        .unwrap()
    };
    let u = "http://s.test/wp-content/uploads/2020";
    let srcset = format!("{u}/a-300x150.jpg 300w, {u}/a.jpg 1000w");
    assert_eq!(
        image(&[("sizes", b"AUTO, 50vw".to_vec())]),
        format!(
            "<img width=\"300\" height=\"150\" src=\"{u}/a-300x150.jpg\" class=\"attachment-medium size-medium\" alt=\"Alt\" sizes=\"AUTO, 50vw\" decoding=\"async\" loading=\"lazy\" srcset=\"{srcset}\" />"
        )
    );
}

/// The attachment 20 of `a_numeric_side_given_stays`, whose medium size is
/// `300x150` and whose original is `1000x500`.
fn medium_site() -> Fake {
    let mut site = site(vec![("medium_size_w", "300"), ("medium_size_h", "300")]);
    site.posts = vec![attachment(20, "image/jpeg", "")];
    let stored = r#"{"file":"2020/a.jpg","width":1000,"height":500,"sizes":{"medium":{"file":"a-300x150.jpg","width":300,"height":150,"mime-type":"image/jpeg"}}}"#;
    site.meta = vec![
        (20, "_wp_attached_file", b"2020/a.jpg".to_vec()),
        (20, "_wp_attachment_metadata", meta(stored)),
    ];
    site
}

/// The image of attachment 20 at `medium` with the filters answering
/// `answers`, and the hooks fired.
fn filtered_image(
    site: &Fake,
    answers: &[(&str, Value)],
    options: &ImageOptions<'_>,
) -> (String, Vec<hyscribe_testkit::hooks::Fired>) {
    let (html, fired) = hyscribe_testkit::hooks::recorded(answers, || {
        let loading = Loading::default();
        attachment_image(site, &loading, 20, Size::Named("medium"), &[], options)
    });
    (String::from_utf8(html).unwrap(), fired)
}

fn text_value(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

/// The image of `reference/front-gaps/images.php` under each of its filter
/// callbacks, as PHP prints it: `wp_get_attachment_image()` at `medium`.
#[test]
fn the_image_filters_answer_as_php_does_on_the_front_end() {
    let site = medium_site();
    let golden = include_str!("../../tests/golden/attachment-filters.tsv");
    let mut seen = 0;
    for line in golden.lines() {
        let [context, hook, case, php] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        if context != "front" {
            continue;
        }
        let answers = match hook {
            "-" => vec![],
            _ => vec![(
                hook,
                hyscribe_testkit::hooks::image_filter_answer(hook, case),
            )],
        };
        let (html, _) = filtered_image(&site, &answers, &ImageOptions::default());
        let php = String::from_utf8(hyscribe_testkit::unhex(php)).unwrap();
        assert_eq!(html, php, "{hook} {case}");
        seen += 1;
    }
    assert_eq!(seen, 19);
}

/// The media list's `wp_get_attachment_image_src`: the filter is given the
/// image, the ID, the box and whether it is an icon, and what it answers
/// is the image, `false` for none.
#[test]
fn the_list_s_image_src_goes_through_its_filter() {
    let found = || Some((b"http://s.test/a.jpg".to_vec(), 60, 30, true));
    let none = filtered_image_src(7, (60, 60), false, found());
    assert_eq!(none, Some((b"http://s.test/a.jpg".to_vec(), 60, 30)));
    let hook = "wp_get_attachment_image_src";
    let change = hyscribe_testkit::hooks::image_filter_answer(hook, "change");
    let (got, fired) = hyscribe_testkit::hooks::recorded(&[(hook, change)], || {
        filtered_image_src(7, (60, 50), true, found())
    });
    assert_eq!(got, Some((b"http://o.test/x.jpg".to_vec(), 50, 40)));
    let image = Value::Array(vec![
        (Key::Int(0), text_value("http://s.test/a.jpg")),
        (Key::Int(1), Value::Int(60)),
        (Key::Int(2), Value::Int(30)),
        (Key::Int(3), Value::Bool(true)),
    ]);
    let sides = Value::Array(vec![
        (Key::Int(0), Value::Int(60)),
        (Key::Int(1), Value::Int(50)),
    ]);
    assert_eq!(fired[0].1, image);
    assert_eq!(fired[0].2, [Value::Int(7), sides, Value::Bool(true)]);
    let (got, _) = hyscribe_testkit::hooks::recorded(&[(hook, Value::Bool(false))], || {
        filtered_image_src(7, (60, 60), false, found())
    });
    assert_eq!(got, None);
    assert_eq!(filtered_image_src(7, (60, 60), false, None), None);
}

/// `wp_get_attachment_image_src` is given the image, the ID, the size and
/// `false`; an answer that is no array with a string URL is `false`, and
/// the sides are `(int)` of what it holds.
#[test]
fn the_image_src_filter_changes_what_the_image_is() {
    let site = medium_site();
    let hook = "wp_get_attachment_image_src";
    let options = ImageOptions::default();
    let (html, fired) = filtered_image(&site, &[], &options);
    let found = fired.iter().find(|f| f.0 == hook).unwrap();
    let u = "http://s.test/wp-content/uploads/2020";
    let image = Value::Array(vec![
        (Key::Int(0), text_value(&format!("{u}/a-300x150.jpg"))),
        (Key::Int(1), Value::Int(300)),
        (Key::Int(2), Value::Int(150)),
        (Key::Int(3), Value::Bool(true)),
    ]);
    assert_eq!(found.1, image);
    assert_eq!(
        found.2,
        [Value::Int(20), text_value("medium"), Value::Bool(false)]
    );
    assert!(html.starts_with(&format!(
        "<img width=\"300\" height=\"150\" src=\"{u}/a-300x150.jpg\""
    )));
    let given = |parts: Vec<(i64, Value)>| {
        let parts = parts.into_iter().map(|(at, value)| (Key::Int(at), value));
        (hook, Value::Array(parts.collect()))
    };
    let other = given(vec![
        (0, text_value("http://o.test/x.jpg")),
        (1, text_value("50.9")),
        (2, Value::Null),
    ]);
    let (html, _) = filtered_image(&site, &[other], &options);
    assert!(
        html.starts_with("<img width=\"50\" src=\"http://o.test/x.jpg\""),
        "{html}"
    );
    // The size of the answer is also the size the `srcset` is made for.
    assert!(!html.contains("srcset"), "{html}");
    for wrong in [
        Value::Bool(false),
        Value::Int(1),
        text_value("http://o.test/x.jpg"),
        Value::Array(vec![]),
        Value::Array(vec![(Key::Int(0), Value::Int(5))]),
        Value::Array(vec![(Key::Int(1), Value::Int(5))]),
        Value::Array(vec![(Key::Int(0), Value::Null)]),
    ] {
        let (html, _) = filtered_image(&site, &[(hook, wrong)], &options);
        assert_eq!(html, "");
    }
    // One too long to be held is not taken.
    let long = given(vec![(0, Value::String(vec![b'x'; MAX_FILTERED + 1]))]);
    let (html, _) = filtered_image(&site, &[long], &options);
    assert!(html.contains("a-300x150.jpg"), "{html:.200}");
    // The site logo's callback at 10 resizes what the filters before it left,
    // and the one beyond the bound too.
    let resize = |width: i64, height: i64| (width / 2, height / 2);
    let options = ImageOptions {
        resize: Some(&resize),
        ..ImageOptions::default()
    };
    let bigger = given(vec![
        (0, text_value("http://o.test/x.jpg")),
        (1, Value::Int(400)),
        (2, Value::Int(200)),
    ]);
    let (html, _) = filtered_image(&site, &[bigger], &options);
    assert!(
        html.starts_with("<img width=\"200\" height=\"100\" src=\"http://o.test/x.jpg\""),
        "{html}"
    );
    let long = given(vec![(0, Value::String(vec![b'x'; MAX_FILTERED + 1]))]);
    let (html, _) = filtered_image(&site, &[long], &options);
    assert!(
        html.starts_with("<img width=\"150\" height=\"75\" src="),
        "{html:.200}"
    );
    let flat = given(vec![
        (0, text_value("http://o.test/x.jpg")),
        (1, Value::Int(0)),
    ]);
    let (html, _) = filtered_image(&site, &[flat], &options);
    assert!(
        html.starts_with("<img src=\"http://o.test/x.jpg\""),
        "{html}"
    );
}

/// The filters of the `srcset`: the meta before it, the widest source it
/// lists, and the sources before they are printed.
#[test]
fn the_srcset_filters_change_what_it_lists() {
    let site = medium_site();
    let options = ImageOptions::default();
    let u = "http://s.test/wp-content/uploads/2020";
    let plain = format!("{u}/a-300x150.jpg 300w, {u}/a.jpg 1000w");
    let srcset_of = |answers: &[(&str, Value)]| {
        let (html, fired) = filtered_image(&site, answers, &options);
        let found = html
            .split(" srcset=\"")
            .nth(1)
            .map(|rest| rest.split('"').next().unwrap().to_string());
        (found, fired)
    };
    let (found, fired) = srcset_of(&[]);
    assert_eq!(found.as_deref(), Some(plain.as_str()));
    let args = |hook: &str| fired.iter().find(|f| f.0 == hook).unwrap().clone();
    let size = Value::Array(vec![
        (Key::Int(0), Value::Int(300)),
        (Key::Int(1), Value::Int(150)),
    ]);
    let src = text_value(&format!("{u}/a-300x150.jpg"));
    let meta = args("wp_calculate_image_srcset_meta");
    assert_eq!(meta.2, [size.clone(), src.clone(), Value::Int(20)]);
    assert_eq!(args("max_srcset_image_width").1, Value::Int(2048));
    assert_eq!(
        args("max_srcset_image_width").2,
        std::slice::from_ref(&size)
    );
    let sources = args("wp_calculate_image_srcset");
    assert_eq!(sources.2[..2], [size, src]);
    assert_eq!(sources.2[2], meta.1);
    assert_eq!(sources.2[3], Value::Int(20));
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let first = sources.1.as_array().unwrap()[0].clone();
    assert_eq!(first.0, Key::Int(300));
    assert_eq!(first.1.get_str("descriptor"), Some(&text_value("w")));
    assert_eq!(first.1.get_str("value"), Some(&Value::Int(300)));
    // The meta an extension answers is the one the sources are made from.
    let cut = Value::Array(vec![(key("file"), text_value("2020/a.jpg"))]);
    let (found, _) = srcset_of(&[("wp_calculate_image_srcset_meta", cut)]);
    assert_eq!(found, None);
    let (found, _) = srcset_of(&[("wp_calculate_image_srcset_meta", Value::Bool(false))]);
    assert_eq!(found, None);
    let long = Value::Array(vec![(key("file"), Value::String(vec![b'x'; MAX_FILTERED]))]);
    let (found, _) = srcset_of(&[("wp_calculate_image_srcset_meta", long)]);
    assert_eq!(found.as_deref(), Some(plain.as_str()));
    // The widest source: a number, or none for what is empty or no number.
    let wide = |limit: Value| srcset_of(&[("max_srcset_image_width", limit)]).0;
    assert_eq!(wide(Value::Int(999)), None);
    assert_eq!(
        wide(Value::Float(hyscribe_phpser::Float::from_f64(1000.5))).as_deref(),
        Some(plain.as_str())
    );
    assert_eq!(wide(text_value("999.5")), None);
    for none in [
        Value::Int(0),
        Value::Bool(false),
        Value::Null,
        text_value(""),
        text_value("wide"),
        Value::Array(vec![(Key::Int(0), Value::Int(1))]),
        Value::Bool(true),
    ] {
        assert_eq!(wide(none).as_deref(), Some(plain.as_str()));
    }
    // The sources an extension answers are printed as they come.
    let source = |url: &str, descriptor: &str, value: Value| {
        Value::Array(vec![
            (key("url"), text_value(url)),
            (key("descriptor"), text_value(descriptor)),
            (key("value"), value),
        ])
    };
    let listed = Value::Array(vec![
        (
            Key::Int(1),
            source("http://o.test/a b.jpg", "x", Value::Int(2)),
        ),
        (
            Key::Int(2),
            Value::Array(vec![(key("url"), text_value("http://o.test/c.jpg"))]),
        ),
    ]);
    let (found, _) = srcset_of(&[("wp_calculate_image_srcset", listed)]);
    assert_eq!(
        found.as_deref(),
        Some("http://o.test/a%20b.jpg 2x, http://o.test/c.jpg")
    );
    let one = Value::Array(vec![(
        Key::Int(1),
        source("http://o.test/a.jpg", "w", Value::Int(2)),
    )]);
    assert_eq!(srcset_of(&[("wp_calculate_image_srcset", one)]).0, None);
    assert_eq!(
        srcset_of(&[("wp_calculate_image_srcset", Value::Bool(false))]).0,
        None
    );
    // An entry that is no source is skipped, and none are left without a
    // `srcset`.
    let word = Value::Array(vec![
        (Key::Int(1), text_value("x")),
        (
            Key::Int(2),
            source("http://o.test/a.jpg", "w", Value::Int(2)),
        ),
        (Key::Int(3), text_value("y")),
        (
            Key::Int(4),
            source("http://o.test/b.jpg", "w", Value::Int(3)),
        ),
    ]);
    let (found, _) = srcset_of(&[("wp_calculate_image_srcset", word)]);
    assert_eq!(
        found.as_deref(),
        Some("http://o.test/a.jpg 2w, http://o.test/b.jpg 3w")
    );
    let words = Value::Array(vec![
        (Key::Int(1), text_value("x")),
        (Key::Int(2), text_value("y")),
    ]);
    assert_eq!(srcset_of(&[("wp_calculate_image_srcset", words)]).0, None);
    // Past 256 sources the first 256 are kept.
    let many: Vec<_> = (0..257)
        .map(|at| {
            (
                Key::Int(at),
                source("http://o.test/a.jpg", "w", Value::Int(at)),
            )
        })
        .collect();
    let (found, _) = srcset_of(&[("wp_calculate_image_srcset", Value::Array(many))]);
    let found = found.unwrap();
    assert_eq!(found.matches("http://o.test/a.jpg").count(), 256);
    assert!(found.ends_with("http://o.test/a.jpg 255w"), "{found}");
    let fat = Value::Array(vec![
        (
            Key::Int(1),
            source(&"u".repeat(MAX_FILTERED), "w", Value::Int(1)),
        ),
        (
            Key::Int(2),
            source("http://o.test/a.jpg", "w", Value::Int(2)),
        ),
    ]);
    assert_eq!(
        srcset_of(&[("wp_calculate_image_srcset", fat)])
            .0
            .as_deref(),
        Some(plain.as_str())
    );
}

/// A width that is no plain number is handed to `wp_calculate_image_srcset`
/// as the text it is, and counts as the number it starts with.
#[test]
fn a_stored_width_that_is_text_is_given_as_text() {
    let mut site = medium_site();
    let stored = r#"{"file":"2020/a.jpg","width":1000,"height":500,"sizes":{"medium":{"file":"a-300x150.jpg","width":"300px","height":150,"mime-type":"image/jpeg"}}}"#;
    site.meta[1] = (20, "_wp_attachment_metadata", meta(stored));
    let options = ImageOptions::default();
    let answers = [("wp_calculate_image_srcset", Value::Bool(false))];
    let (_, fired) = filtered_image(&site, &answers, &options);
    let sources = &fired
        .iter()
        .find(|f| f.0 == "wp_calculate_image_srcset")
        .unwrap()
        .1;
    let first = &sources.as_array().unwrap()[0];
    assert_eq!(first.0, Key::Int(300));
    assert_eq!(first.1.get_str("value"), Some(&text_value("300px")));
}

/// `sizes` is what `wp_calculate_image_sizes` answers, kept where any is
/// given, the `auto` that a lazy image gets unless
/// `wp_img_tag_add_auto_sizes` says no.
#[test]
fn the_sizes_filters_change_the_attribute() {
    let site = medium_site();
    let options = ImageOptions::default();
    let sizes_of = |answers: &[(&str, Value)]| {
        let (html, fired) = filtered_image(&site, answers, &options);
        let found = html
            .split(" sizes=\"")
            .nth(1)
            .map(|rest| rest.split('"').next().unwrap().to_string());
        (found, html.contains(" srcset="), fired)
    };
    let (found, srcset, fired) = sizes_of(&[]);
    assert_eq!(
        (found.as_deref(), srcset),
        (Some("auto, (max-width: 300px) 100vw, 300px"), true)
    );
    let asked = fired
        .iter()
        .find(|f| f.0 == "wp_calculate_image_sizes")
        .unwrap();
    assert_eq!(asked.1, text_value("(max-width: 300px) 100vw, 300px"));
    assert_eq!(asked.2[0].get(&Key::Int(0)), Some(&Value::Int(300)));
    assert_eq!(asked.2[3], Value::Int(20));
    let answer = |value| sizes_of(&[("wp_calculate_image_sizes", value)]);
    assert_eq!(answer(text_value("50vw")).0.as_deref(), Some("auto, 50vw"));
    assert_eq!(
        answer(text_value("AUTO, 50vw")).0.as_deref(),
        Some("AUTO, 50vw")
    );
    assert_eq!(answer(Value::Int(5)).0.as_deref(), Some("auto, 5"));
    assert_eq!(
        answer(Value::Array(vec![(Key::Int(0), Value::Int(1))]))
            .0
            .as_deref(),
        Some("auto, Array")
    );
    for none in [
        Value::Bool(false),
        text_value(""),
        text_value("0"),
        Value::Null,
    ] {
        let (found, srcset, _) = answer(none);
        assert_eq!((found, srcset), (None, false));
    }
    let long = text_value(&"s".repeat(MAX_FILTERED));
    assert_eq!(
        answer(long).0.as_deref(),
        Some("auto, (max-width: 300px) 100vw, 300px")
    );
    let off = ("wp_img_tag_add_auto_sizes", Value::Bool(false));
    let (found, ..) = sizes_of(&[off]);
    assert_eq!(found.as_deref(), Some("(max-width: 300px) 100vw, 300px"));
    // A `sizes` given is kept, and with it the `srcset`, whatever the filter says.
    let given = [("sizes", b"10vw".to_vec())];
    let (html, _) = hyscribe_testkit::hooks::recorded(
        &[("wp_calculate_image_sizes", Value::Bool(false))],
        || {
            let loading = Loading::default();
            attachment_image(&site, &loading, 20, Size::Named("medium"), &given, &options)
        },
    );
    let html = String::from_utf8(html).unwrap();
    assert!(
        html.contains(" sizes=\"auto, 10vw\"") && html.contains(" srcset="),
        "{html}"
    );
    // The `sizes` of a width of 0 is `false`.
    let meta = Value::Array(vec![]);
    assert_eq!(calculate_sizes((0, 5), b"", &meta, 0), Value::Bool(false));
}

/// A numeric `width` or `height` given stays and prints `absint()` of it, a
/// zero printing nothing; one that is not numeric is the image's own.
#[test]
fn a_numeric_side_given_stays() {
    let mut site = site(vec![("medium_size_w", "300"), ("medium_size_h", "300")]);
    site.posts = vec![attachment(20, "image/jpeg", "")];
    let stored = r#"{"file":"2020/a.jpg","width":1000,"height":500,"sizes":{"medium":{"file":"a-300x150.jpg","width":300,"height":150,"mime-type":"image/jpeg"}}}"#;
    site.meta = vec![
        (20, "_wp_attached_file", b"2020/a.jpg".to_vec()),
        (20, "_wp_attachment_metadata", meta(stored)),
    ];
    let image = |attr: &[(&str, Vec<u8>)]| {
        let html = attachment_image_tag(&site, 20, Size::Named("medium"), attr, true);
        let html = String::from_utf8(html).unwrap();
        html.split(" src=").next().unwrap().to_string()
    };
    let side = |name: &'static str, value: &str| (name, value.as_bytes().to_vec());
    assert_eq!(
        image(&[side("width", "120")]),
        "<img width=\"120\" height=\"150\""
    );
    assert_eq!(
        image(&[side("height", "-40.5")]),
        "<img width=\"300\" height=\"40\""
    );
    assert_eq!(
        image(&[side("width", "0"), side("height", "1e2")]),
        "<img height=\"100\""
    );
    assert_eq!(
        image(&[side("width", "wide"), side("height", "")]),
        "<img width=\"300\" height=\"150\""
    );
    // The filter is given a side as it was given, and the image's as an integer.
    let (_, fired) = hyscribe_testkit::hooks::recorded(&[], || {
        attachment_image_tag(
            &site,
            20,
            Size::Named("medium"),
            &[side("width", "120")],
            true,
        )
    });
    let named = fired
        .iter()
        .find(|(hook, ..)| hook == "wp_get_attachment_image_attributes");
    let attr = &named.unwrap().1;
    assert_eq!(attr.get_str("width"), Some(&Value::String(b"120".to_vec())));
    assert_eq!(attr.get_str("height"), Some(&Value::Int(150)));
    let (_, fired) = hyscribe_testkit::hooks::recorded(&[], || {
        let given = [side("height", "-40.5")];
        attachment_image_tag(&site, 20, Size::Named("medium"), &given, true)
    });
    let named = fired
        .iter()
        .find(|(hook, ..)| hook == "wp_get_attachment_image_attributes");
    let attr = &named.unwrap().1;
    assert_eq!(
        attr.get_str("height"),
        Some(&Value::String(b"-40.5".to_vec()))
    );
    assert_eq!(attr.get_str("width"), Some(&Value::Int(300)));
    // The `srcset` of an attachment by its ID is that of its size.
    let u = "http://s.test/wp-content/uploads/2020";
    let wanted = format!("{u}/a-300x150.jpg 300w, {u}/a.jpg 1000w");
    assert_eq!(srcset_of(&site, 20, Size::Named("medium")), Some(wanted));
    assert_eq!(srcset_of(&site, 21, Size::Named("medium")), None);
}

/// The filter runs before a post thumbnail's class with the sides as
/// integers; an answer holding an array, or that is no array, is not taken.
#[test]
fn image_attributes_are_filtered() {
    let mut site = site(vec![]);
    site.posts = vec![attachment(20, "image/jpeg", "")];
    site.meta = vec![(20, "_wp_attached_file", b"a.jpg".to_vec())];
    let options = ImageOptions {
        post_thumbnail: true,
        ..ImageOptions::default()
    };
    let image = |answers: &[(&str, Value)], size: Size<'_>| {
        hyscribe_testkit::hooks::recorded(answers, || {
            let html = attachment_image(&site, &Loading::default(), 20, size, &[], &options);
            String::from_utf8(html).unwrap()
        })
    };
    let size = Size::from_sides(&Value::Int(40), &Value::Int(30));
    let (html, fired) = image(&[], size);
    let src = "http://s.test/wp-content/uploads/a.jpg";
    let plain = format!(
        "<img width=\"1\" height=\"1\" src=\"{src}\" class=\"attachment-40x30 size-40x30 wp-post-image\" alt=\"\" decoding=\"async\" loading=\"lazy\" />"
    );
    assert_eq!(html, plain);
    let pre = fired
        .iter()
        .find(|call| call.0 == "pre_wp_get_loading_optimization_attributes")
        .unwrap();
    assert_eq!(pre.2[2], Value::String(b"the_post_thumbnail".to_vec()));
    assert_eq!(pre.2[1].get_str("height"), Some(&Value::Int(1)));
    assert_eq!(
        pre.2[1].get_str("src"),
        Some(&Value::String(src.as_bytes().to_vec()))
    );
    let own = fired
        .iter()
        .find(|f| f.0 == "wp_get_attachment_image_attributes");
    let (_, attr, args) = own.unwrap();
    assert_eq!(attr.get_str("width"), Some(&Value::Int(1)));
    let Value::Object { properties, .. } = &args[0] else {
        panic!("{args:?}");
    };
    assert_eq!(properties[0], (Key::String(b"ID".to_vec()), Value::Int(20)));
    let sides = Value::Array(vec![
        (Key::Int(0), Value::Int(40)),
        (Key::Int(1), Value::Int(30)),
    ]);
    assert_eq!(args[1], sides);
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let answered = Value::Array(vec![
        (key("width"), Value::String(b"-7".to_vec())),
        (key("height"), Value::String(b"9".to_vec())),
        (key("data-x"), Value::Int(5)),
    ]);
    let (html, _) = image(
        &[("wp_get_attachment_image_attributes", answered)],
        Size::Named("full"),
    );
    assert_eq!(
        html,
        "<img width=\"7\" height=\"9\" data-x=\"5\" class=\" wp-post-image\" />"
    );
    let answered = Value::Array(vec![
        (key("width"), Value::String(b"x".to_vec())),
        (key("height"), Value::String(b"tall".to_vec())),
    ]);
    let (html, _) = image(&[("wp_get_attachment_image_attributes", answered)], size);
    assert_eq!(
        html,
        "<img width=\"1\" height=\"1\" class=\" wp-post-image\" />"
    );
    for wrong in [
        Value::Int(1),
        Value::Array(vec![(key("data-x"), Value::Array(Vec::new()))]),
    ] {
        let (html, _) = image(&[("wp_get_attachment_image_attributes", wrong)], size);
        assert_eq!(html, plain);
    }
}

/// The site logo's size filter leaves an image with a side of 0 alone, as
/// a stored size with no height and no size limits gives.
#[test]
fn resize_needs_both_sides() {
    let mut site = site(vec![]);
    site.posts = vec![attachment(30, "image/jpeg", "")];
    let stored = r#"{"file":"b.jpg","sizes":{"medium":{"file":"b-w.jpg","width":80}}}"#;
    site.meta = vec![
        (30, "_wp_attached_file", b"b.jpg".to_vec()),
        (30, "_wp_attachment_metadata", meta(stored)),
    ];
    assert_eq!(
        image_downsize(&site, 30, "medium").map(|(_, w, h)| (w, h)),
        Some((80, 0))
    );
    let resize = |_, _| (7, 7);
    let options = ImageOptions {
        resize: Some(&resize),
        ..ImageOptions::default()
    };
    let html = wp_get_attachment_image(&site, &Loading::default(), 30, "medium", &[], &options);
    assert!(
        String::from_utf8(html)
            .unwrap()
            .starts_with("<img width=\"80\" src=")
    );
}

#[test]
fn stored_sizes_over_their_limits_shrink() {
    let mut site = site(vec![("medium_size_w", "300"), ("medium_size_h", "300")]);
    site.posts = vec![attachment(30, "image/jpeg", "")];
    let stored = r#"{"file":"b.jpg","width":100,"height":100,"sizes":{"medium":{"file":"b-m.jpg","width":400,"height":200},"1536x1536":{"file":"b-l.jpg","width":2000,"height":1000},"2048x2048":{"file":"b-x.jpg","width":3000,"height":1500},"odd":{"file":"b-o.jpg","height":50}}}"#;
    site.meta = vec![
        (30, "_wp_attached_file", b"b.jpg".to_vec()),
        (30, "_wp_attachment_metadata", meta(stored)),
    ];
    let size = |name| image_downsize(&site, 30, name).map(|(_, w, h)| (w, h));
    assert_eq!(size("medium"), Some((300, 150)));
    assert_eq!(size("1536x1536"), Some((1536, 768)));
    assert_eq!(size("2048x2048"), Some((2048, 1024)));
    // A size without a width keeps its height, not the original's; no
    // side shrinks below 1.
    assert_eq!(size("odd"), Some((1, 50)));
}

/// Negative stored sizes print as their `absint()`; `"0"` options and files
/// are PHP's empty.
#[test]
fn falsy_and_negative_values() {
    let mut site = site(vec![
        ("medium_size_w", "0"),
        ("medium_size_h", "0"),
        ("upload_url_path", "0"),
    ]);
    site.posts = vec![
        attachment(50, "image/jpeg", "http://g.test/n.jpg"),
        attachment(51, "image/jpeg", "http://g.test/zero.jpg"),
    ];
    site.meta = vec![
        (50, "_wp_attached_file", b"n.jpg".to_vec()),
        (
            50,
            "_wp_attachment_metadata",
            meta(r#"{"file":"n.jpg","width":-5,"height":-7}"#),
        ),
        (51, "_wp_attached_file", b"0".to_vec()),
    ];
    let html = String::from_utf8(wp_get_attachment_image(
        &site,
        &Loading::default(),
        50,
        "medium",
        &[],
        &ImageOptions::default(),
    ))
    .unwrap();
    assert!(
        html.starts_with(
            r#"<img width="5" height="7" src="http://s.test/wp-content/uploads/n.jpg""#
        ),
        "{html}"
    );
    assert_eq!(
        attachment_url(&site, 51).as_deref(),
        Some(&b"http://g.test/zero.jpg"[..])
    );
}

#[test]
fn php_paths() {
    // `dirname()` keeps a root and squeezes doubled slashes.
    assert_eq!(relative_path(b"/a.jpg"), b"/");
    assert_eq!(relative_path(b"2020//a.jpg"), b"2020");
    // An imported file is an image by a lower case extension after a dot.
    assert!(image_extension(b"a.png"));
    assert!(!image_extension(b"a.PNG"));
    assert!(!image_extension(b"png"));
    // A video is one by its type, or an imported file by a video extension.
    assert!(is_video(b"a.bin", "video/mp4"));
    assert!(!is_video(b"", "video/mp4"));
    assert!(is_video(b"a.webm", "import"));
    assert!(!is_video(b"a.WEBM", "import"));
    assert!(!is_video(b"a.png", "import"));
    assert!(!is_video(b"a.mp4", "image/png"));
    let base = |options| String::from_utf8(upload_baseurl(&site_options(&site(options)))).unwrap();
    let mut slashed = vec![("upload_path", " files ")];
    slashed.push(("siteurl", "http://t.test/"));
    // The fixture site's own siteurl comes later, so this one is found first.
    assert_eq!(base(slashed), "http://t.test/files");
}

/// A named size constrains an image as the editor shows it, by the size's
/// options, core's fixed sizes, or not at all for a size it does not know.
#[test]
fn sizes_are_constrained_for_the_editor() {
    let site = site(vec![("medium_size_w", "300"), ("medium_size_h", "300")]);
    let constrained = |size| constrain_for_editor(&site, (2000, 1000), Size::Named(size), false);
    assert_eq!(constrained("medium"), (300, 150));
    assert_eq!(constrained("thumbnail"), (128, 64));
    assert_eq!(constrained("1536x1536"), (1536, 768));
    assert_eq!(constrained("full"), (2000, 1000));
}

/// A theme's `$content_width` narrows the `medium_large` and `large` sizes
/// to the smaller of it and the option, and leaves `medium` and a content
/// width of 0 alone.
#[test]
fn the_content_width_narrows_the_larger_sizes() {
    let mut site = site(vec![
        ("medium_size_w", "300"),
        ("medium_size_h", "300"),
        ("medium_large_size_w", "768"),
        ("medium_large_size_h", "0"),
        ("large_size_w", "1024"),
        ("large_size_h", "1024"),
    ]);
    let constrained =
        |site: &Fake, size| constrain_for_editor(site, (3000, 2000), Size::Named(size), false);
    assert_eq!(constrained(&site, "large"), (1024, 683));
    site.content_width = 200;
    assert_eq!(constrained(&site, "medium"), (300, 200));
    assert_eq!(constrained(&site, "medium_large"), (200, 133));
    assert_eq!(constrained(&site, "large"), (200, 133));
    site.content_width = 2000;
    assert_eq!(constrained(&site, "large"), (1024, 683));
    site.content_width = 1024;
    assert_eq!(constrained(&site, "large"), (1024, 683));
    site.content_width = 1025;
    assert_eq!(constrained(&site, "large"), (1024, 683));
}

/// A size a theme or an extension added is narrowed to the content width in
/// the `edit` context only, and by no more than its own width.
#[test]
fn the_content_width_narrows_an_added_size_for_the_editor_only() {
    use hyscribe_model::image_sizes::AddedSize;
    let mut site = site(vec![]);
    site.sizes = vec![AddedSize {
        name: "wide".into(),
        width: 1200,
        height: 0,
        crop: Value::Bool(false),
    }];
    let both = |site: &Fake| {
        (
            constrain_for_editor(site, (3000, 2000), Size::Named("wide"), false),
            image_constrain_size_for_edit(site, (3000, 2000), "wide"),
        )
    };
    assert_eq!(both(&site), ((1200, 800), (1200, 800)));
    site.content_width = 600;
    assert_eq!(both(&site), ((1200, 800), (600, 400)));
    site.content_width = 1200;
    assert_eq!(both(&site), ((1200, 800), (1200, 800)));
    site.content_width = 2000;
    assert_eq!(both(&site), ((1200, 800), (1200, 800)));
}

/// A size a theme or an extension added constrains an image by its own
/// width and height, and a name core registers keeps core's.
#[test]
fn added_sizes_are_constrained_for_the_editor() {
    use hyscribe_model::image_sizes::AddedSize;
    let added = |name: &str, width, height| AddedSize {
        name: name.into(),
        width,
        height,
        crop: Value::Bool(true),
    };
    let mut site = site(vec![("medium_size_w", "300"), ("medium_size_h", "300")]);
    site.sizes = vec![
        added("wide", 1200, 0),
        added("post-thumbnail", 800, 600),
        added("medium", 5, 5),
        added("1536x1536", 1000, 1000),
    ];
    let constrained = |size| constrain_for_editor(&site, (3000, 2000), Size::Named(size), false);
    assert_eq!(constrained("wide"), (1200, 800));
    assert_eq!(constrained("post-thumbnail"), (800, 533));
    assert_eq!(constrained("medium"), (300, 200));
    // Registered again, core's two added names take the added size
    // (`reference/image-sizes/golden.sh`, case `bigger`).
    assert_eq!(constrained("1536x1536"), (1000, 667));
    assert_eq!(constrained("2048x2048"), (2048, 1365));
    assert_eq!(constrained("unknown"), (3000, 2000));
    // An image uploaded before the size was registered has no such size
    // stored: its full file answers at the size's dimensions.
    site.posts = vec![attachment(20, "image/jpeg", "")];
    let stored = r#"{"file":"2020/a.jpg","width":3000,"height":2000,"sizes":{}}"#;
    site.meta = vec![
        (20, "_wp_attached_file", b"2020/a.jpg".to_vec()),
        (20, "_wp_attachment_metadata", meta(stored)),
    ];
    let (url, width, height, stored) = image_src(&site, 20, Size::Named("wide")).unwrap();
    assert!(url.ends_with(b"2020/a.jpg"));
    assert_eq!((width, height, stored), (1200, 800, false));
}

/// An extension's image tag is the image tag of the loop's defaults, with
/// the attributes it gives.
#[test]
fn an_extension_s_image_tag_is_the_default_tag() {
    let mut site = site(vec![("medium_size_w", "300"), ("medium_size_h", "300")]);
    site.posts = vec![attachment(20, "image/jpeg", "")];
    let stored = r#"{"file":"2020/a.jpg","width":1000,"height":500,"sizes":{"medium":{"file":"a-300x150.jpg","width":300,"height":150,"mime-type":"image/jpeg"}}}"#;
    site.meta = vec![
        (20, "_wp_attached_file", b"2020/a.jpg".to_vec()),
        (20, "_wp_attachment_metadata", meta(stored)),
    ];
    let attr = [("class", b"mine".to_vec())];
    let tag = attachment_image_tag(&site, 20, Size::Named("medium"), &attr, false);
    let html = String::from_utf8(tag.clone()).unwrap();
    assert!(
        html.starts_with("<img width=\"300\" height=\"150\" src="),
        "{html}"
    );
    assert!(html.contains("class=\"mine\""), "{html}");
    let same = wp_get_attachment_image(
        &site,
        &Loading::default(),
        20,
        "medium",
        &attr,
        &ImageOptions::default(),
    );
    assert_eq!(tag, same);
    // Inside `the_content` it has no `loading` or `decoding`: the filter's
    // pass over the content counts the image and adds them.
    let inside = attachment_image_tag(&site, 20, Size::Named("medium"), &attr, true);
    let inside = String::from_utf8(inside).unwrap();
    assert!(html.contains("loading=\"lazy\""), "{html}");
    assert!(html.contains("decoding=\"async\""), "{html}");
    assert!(
        !inside.contains("loading=") && !inside.contains("decoding="),
        "{inside}"
    );
}

/// `get_attachment_link()` goes through the `attachment_link` filter of the
/// extensions, handed the link and the attachment's ID, and only then.
#[test]
fn the_attachment_link_filter_is_handed_the_link_and_the_id() {
    use crate::recorder::Recorder;
    use hyscribe_model::hooks::scoped;
    let site = crate::fixture::DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let post = Post {
        id: 9,
        post_type: "attachment".into(),
        status: "inherit".into(),
        ..Post::default()
    };
    let link = attachment_link(&site, &post, false, &|_| false);
    assert_eq!(link, b"http://127.0.0.1:8081/?attachment_id=9");
    let (other, calls) = Recorder::answering(&["the_title"], "!");
    assert_eq!(
        scoped(&other, || attachment_link(&site, &post, false, &|_| false)),
        link
    );
    assert!(calls.lock().unwrap().is_empty());
    let (extension, calls) = Recorder::answering(&["attachment_link"], "#ext");
    let filtered = scoped(&extension, || {
        attachment_link(&site, &post, true, &|_| false)
    });
    assert_eq!(filtered, b"http://127.0.0.1:8081/?attachment_id=9#ext");
    let calls = calls.lock().unwrap();
    let (hook, args) = &calls[0];
    assert_eq!(hook, "attachment_link");
    assert_eq!(args, &[Value::String(link), Value::Int(9)]);
}

/// An attachment whose parent is the static front page links under that
/// page's own slug (`_get_page_link()` ignores `page_on_front`), and stays
/// plain when that page is in the trash so its slug is never exposed.
#[test]
fn an_attachment_on_the_front_page_links_under_its_slug() {
    let mut site = site(vec![
        ("show_on_front", "page"),
        ("page_on_front", "2"),
        ("permalink_structure", "/%postname%/"),
    ]);
    let page = Post {
        id: 2,
        post_type: "page".into(),
        status: "publish".into(),
        name: b"front".to_vec(),
        ..Post::default()
    };
    let photo = Post {
        id: 20,
        post_type: "attachment".into(),
        status: "inherit".into(),
        parent: 2,
        name: b"photo".to_vec(),
        ..Post::default()
    };
    site.posts = vec![page, photo.clone()];
    assert_eq!(
        attachment_link(&site, &photo, false, &|_| false),
        b"/front/photo/"
    );
    site.posts[0].status = "trash".into();
    assert_eq!(
        attachment_link(&site, &photo, false, &|_| false),
        b"/?attachment_id=20"
    );
    // A trashed parent gives its status from before the trash.
    site.meta = vec![(2, "_wp_trash_meta_status", b"private".to_vec())];
    assert_eq!(post_status(&site, &photo), "private");
    assert_eq!(
        attachment_link(&site, &photo, false, &|_| false),
        b"/?attachment_id=20"
    );
    assert_eq!(
        attachment_link(&site, &photo, false, &|id| id == 20),
        b"/?attachment_id=20"
    );
    site.meta = vec![(2, "_wp_trash_meta_status", b"draft".to_vec())];
    assert_eq!(
        attachment_link(&site, &photo, false, &|_| true),
        b"/?attachment_id=20"
    );
}

/// `wp_get_attachment_metadata` is handed the stored array and the ID, and
/// what it answers is read: not an array is none, a `sizes` that is not an
/// array is empty. No filter, or an empty stored value, leaves it as stored.
#[test]
fn the_metadata_filter_changes_what_is_read() {
    let mut site = site(vec![]);
    site.meta = vec![
        (
            10,
            "_wp_attachment_metadata",
            meta(r#"{"width":1,"sizes":{"a":{}}}"#),
        ),
        (11, "_wp_attachment_metadata", meta(r#"[]"#)),
    ];
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let stored = metadata(&site, 10).unwrap();
    assert_eq!(stored.get(&key("width")), Some(&Value::Int(1)));
    let wide = Value::Array(vec![
        (key("width"), Value::Int(9)),
        (key("sizes"), Value::Int(3)),
    ]);
    let (changed, fired) =
        hyscribe_testkit::hooks::recorded(&[("wp_get_attachment_metadata", wide)], || {
            (metadata(&site, 10), metadata(&site, 11))
        });
    let (changed, empty) = changed;
    let changed = changed.unwrap();
    assert_eq!(changed.get(&key("width")), Some(&Value::Int(9)));
    assert_eq!(changed.get(&key("sizes")), Some(&Value::Array(Vec::new())));
    assert!(empty.is_some());
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].2, vec![Value::Int(10)]);
    let (none, _) = hyscribe_testkit::hooks::recorded(
        &[("wp_get_attachment_metadata", Value::Bool(false))],
        || metadata(&site, 10),
    );
    assert_eq!(none, None);
}

/// The template's own content pass reads the metadata of each image of an
/// attachment that has no size and none that has no `srcset`, as
/// `wp_filter_content_tags()` does; an image with both, an iframe and an
/// image of no attachment read none.
#[test]
fn the_template_pass_reads_the_metadata_it_would_add_from() {
    let mut site = site(vec![]);
    site.meta = vec![(
        10,
        "_wp_attachment_metadata",
        meta(r#"{"width":1,"height":1}"#),
    )];
    let html = [
        // Neither a size nor a `srcset`: two reads.
        &br#"<img class="wp-image-10" src="a.png">"#[..],
        // A width alone is a size: the `srcset` only.
        br#"<img width="3" class="wp-image-10" src="a.png">"#,
        // A height alone is one as well.
        br#"<img height="3" class="wp-image-10" src="a.png">"#,
        // Both: none.
        br#"<img width="3" height="3" srcset="b" class="wp-image-10" src="a.png">"#,
        // Not an image, and an image of no attachment.
        br#"<iframe class="wp-image-10" src="a"></iframe>"#,
        br#"<img src="a.png">"#,
    ]
    .concat();
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let stored = Value::Array(vec![(key("width"), Value::Int(1))]);
    let (_, fired) =
        hyscribe_testkit::hooks::recorded(&[("wp_get_attachment_metadata", stored)], || {
            crate::content_tags::template_tags(&site, &Loading::default(), html);
        });
    use crate::media::{LAZY, POST, PRE};
    let meta = "wp_get_attachment_metadata";
    let auto = "wp_img_tag_add_auto_sizes";
    let image = "wp_content_img_tag";
    let names: Vec<_> = fired.iter().map(|call| call.0.as_str()).collect();
    assert_eq!(
        names,
        [
            LAZY, meta, meta, PRE, POST, auto, image, meta, PRE, POST, auto, image, meta, PRE,
            POST, auto, image, PRE, POST, LAZY, auto, image, PRE, POST, PRE, POST, auto, image,
        ]
    );
    assert_eq!(fired[0].2[1], Value::String(b"template".to_vec()));
    let ids: Vec<_> = fired
        .iter()
        .filter(|call| call.0 == "wp_get_attachment_metadata")
        .map(|call| call.2.clone())
        .collect();
    assert_eq!(ids, vec![vec![Value::Int(10)]; 4]);
}

#[test]
fn attachment_optimization_merges_only_loading_attributes_in_answer_order() {
    let mut site = site(vec![]);
    site.posts = vec![attachment(20, "image/jpeg", "")];
    site.meta = vec![(20, "_wp_attached_file", b"a.jpg".to_vec())];
    let image = || attachment_image_tag(&site, 20, Size::Named("full"), &[], true);
    let hook = "wp_get_loading_optimization_attributes";
    let answer = json_decode(
        br#"{"loading":"a\"b","decoding":"auto","onload":"event","fetchpriority":false}"#,
    )
    .unwrap();
    let (html, fired) = hyscribe_testkit::hooks::recorded(&[(hook, answer)], image);
    let shown = String::from_utf8(html).unwrap();
    assert!(
        shown.ends_with(r#"loading="a&quot;b" decoding="auto" />"#),
        "{shown}"
    );
    let (_, value, args) = fired.iter().find(|call| call.0 == hook).unwrap();
    assert_eq!(*value, Value::Array(vec![]));
    assert_eq!(args[2], Value::String(b"wp_get_attachment_image".to_vec()));
    let answer = json_decode(br#"{"decoding":"other","loading":false}"#).unwrap();
    assert_eq!(
        hyscribe_testkit::hooks::recorded(&[(hook, answer)], image).0,
        image()
    );
}

#[test]
fn forced_omissions_are_false_in_the_original_image_attributes() {
    let mut site = site(vec![]);
    site.posts = vec![attachment(20, "image/jpeg", "")];
    site.meta = vec![(20, "_wp_attached_file", b"logo.jpg".to_vec())];
    for key in ["loading", "fetchpriority"] {
        let (extension, calls) = crate::recorder::Recorder::answering(&[crate::media::POST], "");
        hyscribe_model::hooks::scoped(&extension, || {
            attachment_image_tag(&site, 20, Size::Named("full"), &[(key, vec![])], false)
        });
        let calls = calls.lock().unwrap();
        assert_eq!(calls[0].1[2].get_str(key), Some(&Value::Bool(false)));
    }
}

#[test]
fn lazy_loading_can_be_disabled_for_attachments() {
    let mut site = site(vec![]);
    site.posts = vec![attachment(20, "image/jpeg", "")];
    site.meta = vec![(20, "_wp_attached_file", b"a.jpg".to_vec())];
    let (html, fired) =
        hyscribe_testkit::hooks::recorded(&[(crate::media::LAZY, Value::Bool(false))], || {
            attachment_image_tag(&site, 20, Size::Named("full"), &[], false)
        });
    let lazy = fired
        .iter()
        .find(|call| call.0 == crate::media::LAZY)
        .unwrap();
    assert_eq!(
        lazy.2,
        [
            Value::String(b"img".to_vec()),
            Value::String(b"wp_get_attachment_image".to_vec())
        ]
    );
    assert!(html.ends_with(br#"alt="" decoding="async" />"#));
}

/// The media list's attributes go through `wp_get_attachment_image_attributes`
/// with the post and the box, its own sides kept as integers.
#[test]
fn the_list_s_attributes_go_through_their_filter() {
    let post = attachment(20, "image/jpeg", "");
    let attrs = vec![
        ("src".to_string(), b"http://s.test/a.jpg".to_vec()),
        ("alt".to_string(), b"A".to_vec()),
    ];
    let hook = "wp_get_attachment_image_attributes";
    let (plain, _) = hyscribe_testkit::hooks::recorded(&[], || {
        filtered_attributes(&post, (60, 60), &attrs, (60, 30))
    });
    assert_eq!(plain, (60, 30, attrs.clone()));
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let answered = Value::Array(vec![
        (key("width"), Value::Int(-7)),
        (key("data-x"), Value::Int(5)),
    ]);
    let (got, fired) = hyscribe_testkit::hooks::recorded(&[(hook, answered)], || {
        filtered_attributes(&post, (60, 50), &attrs, (60, 30))
    });
    assert_eq!(got, (7, 30, vec![("data-x".to_string(), b"5".to_vec())]));
    let sides = Value::Array(vec![
        (Key::Int(0), Value::Int(60)),
        (Key::Int(1), Value::Int(50)),
    ]);
    assert_eq!(fired[0].2[1], sides);
    assert_eq!(
        fired[0].1.get_str("alt"),
        Some(&Value::String(b"A".to_vec()))
    );
}

/// An added size is narrowed to the content width on an admin screen, where
/// `image_constrain_size_for_editor()` is in the `edit` context.
#[test]
fn an_admin_screen_constrains_images_in_the_edit_context() {
    use hyscribe_model::image_sizes::AddedSize;
    let mut site = site(vec![]);
    site.sizes = vec![AddedSize {
        name: "wide".into(),
        width: 1200,
        height: 0,
        crop: Value::Bool(false),
    }];
    site.content_width = 600;
    site.posts = vec![attachment(20, "image/jpeg", "")];
    let stored = r#"{"file":"2020/a.jpg","width":3000,"height":2000,"sizes":{}}"#;
    site.meta = vec![
        (20, "_wp_attached_file", b"2020/a.jpg".to_vec()),
        (20, "_wp_attachment_metadata", meta(stored)),
    ];
    let shown = |site: &Fake| {
        let (_, width, height, _) = image_src(site, 20, Size::Named("wide")).unwrap();
        (width, height)
    };
    assert_eq!(shown(&site), (1200, 800));
    site.admin = true;
    assert_eq!(shown(&site), (600, 400));
}

fn pair(width: i64, height: i64) -> Value {
    Value::Array(vec![
        (Key::Int(0), Value::Int(width)),
        (Key::Int(1), Value::Int(height)),
    ])
}

/// `editor_max_image_size` is handed the maximum, the size asked for and the
/// context, and its answer is the maximum used.
#[test]
fn an_extension_changes_the_editor_s_maximum() {
    let site = site(vec![("medium_size_w", "300"), ("medium_size_h", "300")]);
    let (constrained, fired) =
        hyscribe_testkit::hooks::recorded(&[("editor_max_image_size", pair(100, 100))], || {
            [
                constrain_for_editor(&site, (2000, 1000), Size::Named("medium"), false),
                constrain_for_editor(
                    &site,
                    (2000, 1000),
                    Size::Dimensions {
                        width: 500,
                        height: 500,
                        original_ratio: false,
                    },
                    true,
                ),
            ]
        });
    assert_eq!(constrained, [(100, 50), (100, 50)]);
    let fired: Vec<_> = fired
        .into_iter()
        .filter(|(hook, _, _)| hook == "editor_max_image_size")
        .collect();
    let seen = |at: usize| {
        let (hook, max, args) = &fired[at];
        let encoded = |value: &Value| String::from_utf8(json_encode(value).unwrap()).unwrap();
        (
            hook.clone(),
            encoded(max),
            args.iter().map(encoded).collect::<Vec<_>>(),
        )
    };
    assert_eq!(
        seen(0),
        (
            "editor_max_image_size".to_owned(),
            "[300,300]".to_owned(),
            vec!["\"medium\"".to_owned(), "\"display\"".to_owned()]
        )
    );
    assert_eq!(
        seen(1),
        (
            "editor_max_image_size".to_owned(),
            "[500,500]".to_owned(),
            vec!["[500,500]".to_owned(), "\"edit\"".to_owned()]
        )
    );
}

/// `wp_constrain_dimensions` is handed the result and the four numbers, and
/// not asked when there is no maximum.
#[test]
fn an_extension_changes_the_constrained_dimensions() {
    let (changed, fired) =
        hyscribe_testkit::hooks::recorded(&[("wp_constrain_dimensions", pair(7, 9))], || {
            [
                constrain_dimensions(1000, 500, 100, 100),
                constrain_dimensions(1000, 500, 0, 0),
            ]
        });
    assert_eq!(changed, [(7, 9), (1000, 500)]);
    assert_eq!(fired.len(), 1);
    let (hook, result, args) = &fired[0];
    assert_eq!(hook, "wp_constrain_dimensions");
    assert_eq!(result, &pair(100, 50));
    assert_eq!(args, &[1000, 500, 100, 100].map(Value::Int));
}

/// `max_srcset_image_width` moves the width past which a size is left out of
/// a `srcset`, 0 for no limit.
#[test]
fn an_extension_changes_the_srcset_width_limit() {
    let sizes = r#"{"file":"a.jpg","width":3000,"height":1500,"sizes":{"s":{"file":"a-600x300.jpg","width":600,"height":300},"t":{"file":"a-900x450.jpg","width":900,"height":450},"m":{"file":"a-1500x750.jpg","width":1500,"height":750},"l":{"file":"a-2500x1250.jpg","width":2500,"height":1250}}}"#;
    let made = || {
        srcset(
            (600, 300),
            b"http://s.test/u/a-600x300.jpg",
            &json_decode(sizes.as_bytes()).unwrap(),
            b"http://s.test/u/",
            0,
        )
        .unwrap()
    };
    let default = made();
    assert!(
        default.contains("1500w") && !default.contains("2500w"),
        "{default}"
    );
    let (narrow, fired) =
        hyscribe_testkit::hooks::recorded(&[("max_srcset_image_width", Value::Int(1000))], made);
    assert!(
        narrow.contains("900w") && !narrow.contains("1500w"),
        "{narrow}"
    );
    let asked = fired
        .iter()
        .find(|(hook, _, _)| hook == "max_srcset_image_width")
        .unwrap();
    assert_eq!(asked.1, Value::Int(2048));
    assert_eq!(asked.2, [pair(600, 300)]);
    let (open, _) =
        hyscribe_testkit::hooks::recorded(&[("max_srcset_image_width", Value::Int(0))], made);
    assert!(open.contains("2500w") && open.contains("3000w"), "{open}");
}

/// `image_get_intermediate_size` is handed the stored size with its path and
/// URL, and what it answers is the size used; a falsy answer is none.
#[test]
fn an_extension_changes_the_intermediate_size() {
    let mut site = site(vec![("medium_size_w", "300"), ("medium_size_h", "300")]);
    site.posts = vec![attachment(20, "image/jpeg", "")];
    let stored = r#"{"file":"2020/a.jpg","width":1000,"height":500,"sizes":{"medium":{"file":"a-300x150.jpg","width":300,"height":150,"mime-type":"image/jpeg"}}}"#;
    site.meta = vec![
        (20, "_wp_attached_file", b"2020/a.jpg".to_vec()),
        (20, "_wp_attachment_metadata", meta(stored)),
    ];
    let shown = |site: &Fake| {
        let (url, width, height, stored) = image_src(site, 20, Size::Named("medium")).unwrap();
        (String::from_utf8(url).unwrap(), width, height, stored)
    };
    let own = |entries: &str| json_decode(entries.as_bytes()).unwrap();
    let (replaced, fired) = hyscribe_testkit::hooks::recorded(
        &[(
            "image_get_intermediate_size",
            own(r#"{"file":"b-9x9.jpg","width":9,"height":8}"#),
        )],
        || shown(&site),
    );
    assert_eq!(
        replaced,
        (
            "http://s.test/wp-content/uploads/2020/b-9x9.jpg".to_owned(),
            9,
            8,
            true
        )
    );
    let (_, given, args) = fired
        .iter()
        .find(|(hook, _, _)| hook == "image_get_intermediate_size")
        .unwrap();
    assert_eq!(
        given.get_str("path"),
        Some(&Value::String(b"2020/a-300x150.jpg".to_vec()))
    );
    assert_eq!(
        given.get_str("url"),
        Some(&Value::String(
            b"http://s.test/wp-content/uploads/2020/a-300x150.jpg".to_vec()
        ))
    );
    assert_eq!(args, &[Value::Int(20), Value::String(b"medium".to_vec())]);
    let (none, _) = hyscribe_testkit::hooks::recorded(
        &[("image_get_intermediate_size", Value::Bool(false))],
        || shown(&site),
    );
    assert_eq!(
        none,
        (
            "http://s.test/wp-content/uploads/2020/a.jpg".to_owned(),
            300,
            150,
            false
        )
    );
    // The same for a size given by its width and height.
    let boxed = |site: &Fake| {
        let size = Size::Dimensions {
            width: 300,
            height: 150,
            original_ratio: false,
        };
        image_src(site, 20, size).unwrap().3
    };
    assert!(boxed(&site));
    let (none, _) = hyscribe_testkit::hooks::recorded(
        &[("image_get_intermediate_size", Value::Bool(false))],
        || boxed(&site),
    );
    assert!(!none);
}

/// Metadata without the attached file's name gives the filter a stored size
/// without the path and URL it would be joined to.
#[test]
fn the_intermediate_size_has_no_path_without_the_attached_file() {
    let mut site = site(vec![("medium_size_w", "300"), ("medium_size_h", "300")]);
    site.posts = vec![attachment(20, "image/jpeg", "")];
    let stored = r#"{"width":1000,"height":500,"sizes":{"medium":{"file":"a-300x150.jpg","width":300,"height":150,"mime-type":"image/jpeg"}}}"#;
    site.meta = vec![
        (20, "_wp_attached_file", b"2020/a.jpg".to_vec()),
        (20, "_wp_attachment_metadata", meta(stored)),
    ];
    let own = json_decode(br#"{"file":"b-9x9.jpg","width":9,"height":8}"#).unwrap();
    let (shown, fired) =
        hyscribe_testkit::hooks::recorded(&[("image_get_intermediate_size", own)], || {
            image_src(&site, 20, Size::Named("medium")).unwrap()
        });
    assert_eq!((shown.1, shown.2, shown.3), (9, 8, true));
    let (_, given, _) = fired
        .iter()
        .find(|(hook, _, _)| hook == "image_get_intermediate_size")
        .unwrap();
    assert_eq!(given.get_str("path"), None);
    assert_eq!(given.get_str("url"), None);
    assert_eq!(
        given.get_str("file"),
        Some(&Value::String(b"a-300x150.jpg".to_vec()))
    );
}

/// A numeric `width` or `height` the caller gives is printed in place of
/// the image's; one that is not a number is not.
#[test]
fn a_numeric_width_and_height_of_the_caller_win() {
    let mut site = site(vec![("medium_size_w", "300"), ("medium_size_h", "300")]);
    site.posts = vec![attachment(20, "image/jpeg", "")];
    let stored = r#"{"file":"2020/a.jpg","width":1000,"height":500,"sizes":{"medium":{"file":"a-300x150.jpg","width":300,"height":150,"mime-type":"image/jpeg"}}}"#;
    site.meta = vec![
        (20, "_wp_attached_file", b"2020/a.jpg".to_vec()),
        (20, "_wp_attachment_metadata", meta(stored)),
    ];
    let tag = |attr: &[(&str, Vec<u8>)]| {
        let tag = attachment_image_tag(&site, 20, Size::Named("medium"), attr, false);
        String::from_utf8(tag).unwrap()
    };
    let given = [("width", b"50".to_vec()), ("height", b" 25".to_vec())];
    let html = tag(&given);
    assert!(
        html.starts_with("<img width=\"50\" height=\"25\" src="),
        "{html}"
    );
    assert_eq!(html.matches("width=").count(), 1, "{html}");
    // One side given, and one that is no number.
    let mixed = [("width", b"wide".to_vec()), ("height", b"25".to_vec())];
    let html = tag(&mixed);
    assert!(
        html.starts_with("<img width=\"300\" height=\"25\" src="),
        "{html}"
    );
    // The `srcset` is still made for the image's own size.
    assert!(html.contains("srcset="), "{html}");
}

/// `image_downsize()` falls back to the old `thumb` of the metadata for the
/// size `thumbnail`, by its file name within the attached file's folder.
#[test]
fn falls_back_to_the_old_thumb() {
    let mut site = site(vec![
        ("thumbnail_size_w", "150"),
        ("thumbnail_size_h", "150"),
    ]);
    site.posts = (21..=27)
        .map(|id| attachment(id, "image/jpeg", ""))
        .collect();
    let old = |thumb: &str| {
        let stored = format!(
            r#"{{"file":"2020/a.jpg","width":1000,"height":500,"thumb":{thumb},"sizes":{{}}}}"#
        );
        meta(&stored)
    };
    let uploads = "http://s.test/wp-content/uploads";
    site.files = vec![
        ("2020/old.jpg", (120, 60)),
        ("2020/0", (10, 10)),
        ("/var/www/wp-content/uploads/2020/old.jpg", (120, 60)),
    ];
    // A file that is no image, with no attached file: only its full size.
    let guid = format!("{uploads}/2020/a.jpg");
    site.posts.push(attachment(28, "application/pdf", &guid));
    let stored = r#"{"thumb":"old.jpg","sizes":{"full":{"file":"a.jpg","width":10,"height":8}}}"#;
    site.meta
        .push((28, "_wp_attachment_metadata", meta(stored)));
    let mut kept = |id, attached: &[u8], stored: Vec<u8>| {
        site.meta.push((id, "_wp_attached_file", attached.to_vec()));
        site.meta.push((id, "_wp_attachment_metadata", stored));
    };
    kept(21, b"2020/a.jpg", old(r#""old.jpg""#));
    // A path in the name is cut to its file name.
    kept(22, b"2020/a.jpg", old(r#""elsewhere/old.jpg""#));
    // A missing file, and names that are empty, not text or not a file.
    kept(23, b"2020/a.jpg", old(r#""missing.jpg""#));
    kept(24, b"2020/a.jpg", old(r#""0""#));
    kept(25, b"2020/a.jpg", old(r#"["old.jpg"]"#));
    kept(26, b"2020/a.jpg", old(r#""dir/""#));
    // An attached file outside the uploads is not read.
    kept(
        27,
        b"/var/www/wp-content/uploads/2020/a.jpg",
        old(r#""old.jpg""#),
    );
    let src = |id, size| image_src(&site, id, Size::Named(size));
    let url = format!("{uploads}/2020/old.jpg").into_bytes();
    assert_eq!(src(21, "thumbnail"), Some((url.clone(), 120, 60, true)));
    assert_eq!(src(22, "thumbnail"), Some((url, 120, 60, true)));
    // Another size does not use it.
    let own = (
        format!("{uploads}/2020/a.jpg").into_bytes(),
        1000,
        500,
        false,
    );
    assert_eq!(src(21, "medium"), Some(own.clone()));
    // Without the file, the original comes within the thumbnail's bounds.
    let bound = (own.0.clone(), 150, 75, false);
    for id in 23..=26 {
        assert_eq!(src(id, "thumbnail"), Some(bound.clone()), "{id}");
    }
    assert_eq!(src(27, "thumbnail").map(|found| found.3), Some(false));
    assert_eq!(
        src(28, "thumbnail"),
        Some((guid.into_bytes(), 10, 8, false))
    );
}

#[test]
fn a_site_that_reads_no_uploads_has_no_image_size() {
    let site = crate::fixture::DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    assert_eq!(site.upload_image_size(b"2020/a.jpg"), None);
}
