// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::{Key, Maybe, maybe_unserialize};

use super::*;
use crate::tests::Role;

/// Metadata as `wp_generate_attachment_metadata()` stores it.
fn meta(serialized: &str) -> Value {
    match maybe_unserialize(serialized.as_bytes()) {
        Maybe::Value(value) => value,
        _ => unreachable!("{serialized}"),
    }
}

/// A size entry of `width` by `height` in `file`.
fn size(name: &str, file: &str, width: u32, height: u32) -> String {
    format!(
        "s:{}:\"{name}\";a:3:{{s:4:\"file\";s:{}:\"{file}\";s:5:\"width\";i:{width};s:6:\"height\";i:{height};}}",
        name.len(),
        file.len()
    )
}

fn sizes(entries: &[String]) -> Value {
    meta(&format!(
        "a:4:{{s:4:\"file\";s:10:\"2026/a.jpg\";s:5:\"width\";i:600;s:6:\"height\";i:600;s:5:\"sizes\";a:{}:{{{}}}}}",
        entries.len(),
        entries.concat()
    ))
}

/// The box's own size wins at once; else the smallest of its ratio that
/// covers it; else the thumbnail when it is wide enough.
#[test]
fn the_box_picks_a_size() {
    let exact = sizes(&[
        size("tiny", "a-60x60.jpg", 60, 60),
        size("big", "a-90x90.jpg", 90, 90),
    ]);
    assert_eq!(
        intermediate(&exact, LIST_BOX),
        Some((b"a-60x60.jpg".to_vec(), 60, 60))
    );
    let square = sizes(&[
        size("big", "a-300x300.jpg", 300, 300),
        size("small", "a-90x90.jpg", 90, 90),
    ]);
    assert_eq!(
        intermediate(&square, LIST_BOX),
        Some((b"a-90x90.jpg".to_vec(), 60, 60))
    );
    let wide = sizes(&[size("thumbnail", "a-150x100.jpg", 150, 100)]);
    assert_eq!(
        intermediate(&wide, LIST_BOX),
        Some((b"a-150x100.jpg".to_vec(), 60, 40))
    );
    // A size the box's width or height fits, but not its ratio, is no match.
    let tall = sizes(&[
        size("tall", "a-60x90.jpg", 60, 90),
        size("mid", "a-75x75.jpg", 75, 75),
    ]);
    assert_eq!(
        intermediate(&tall, LIST_BOX),
        Some((b"a-75x75.jpg".to_vec(), 60, 60))
    );
    let wide = sizes(&[
        size("wide", "a-90x60.jpg", 90, 60),
        size("mid", "a-75x75.jpg", 75, 75),
    ]);
    assert_eq!(
        intermediate(&wide, LIST_BOX),
        Some((b"a-75x75.jpg".to_vec(), 60, 60))
    );
    let low = sizes(&[
        size("low", "a-70x50.jpg", 70, 50),
        size("mid", "a-75x75.jpg", 75, 75),
    ]);
    assert_eq!(
        intermediate(&low, LIST_BOX),
        Some((b"a-75x75.jpg".to_vec(), 60, 60))
    );
    // The smaller wins in either order; of two alike, the later.
    let rising = sizes(&[
        size("mid", "a-75x75.jpg", 75, 75),
        size("big", "a-90x90.jpg", 90, 90),
    ]);
    assert_eq!(
        intermediate(&rising, LIST_BOX),
        Some((b"a-75x75.jpg".to_vec(), 60, 60))
    );
    let twins = sizes(&[size("one", "u.jpg", 75, 75), size("two", "v.jpg", 75, 75)]);
    assert_eq!(
        intermediate(&twins, LIST_BOX),
        Some((b"v.jpg".to_vec(), 60, 60))
    );
    let narrow = sizes(&[size("thumbnail", "a-50x50.jpg", 50, 50)]);
    assert_eq!(intermediate(&narrow, LIST_BOX), None);
    assert_eq!(intermediate(&meta("a:0:{}"), LIST_BOX), None);
}

/// A file that is not an image shows its preview's full size, and nothing
/// without one; an image without sizes its own.
#[test]
fn files_downsize_to_their_preview() {
    let url = b"http://x.test/2026/doc.pdf".to_vec();
    let preview = sizes(&[size("full", "doc-pdf.jpg", 1088, 1408)]);
    assert_eq!(
        downsize(url.clone(), &preview, false, LIST_BOX),
        Some((b"http://x.test/2026/doc-pdf.jpg".to_vec(), 46, 60))
    );
    assert_eq!(
        downsize(url.clone(), &meta("a:0:{}"), false, LIST_BOX),
        None
    );
    // A preview without a width keeps its own size, not the file's.
    let flat = meta(&format!(
        "a:3:{{s:5:\"width\";i:120;s:6:\"height\";i:30;s:5:\"sizes\";a:1:{{{}}}}}",
        size("full", "doc-pdf.jpg", 0, 50)
    ));
    let pdf = b"http://x.test/2026/doc.pdf".to_vec();
    assert_eq!(
        downsize(pdf, &flat, false, LIST_BOX).map(|(_, w, h)| (w, h)),
        Some((1, 50))
    );
    let plain = meta("a:2:{s:5:\"width\";i:120;s:6:\"height\";i:30;}");
    assert_eq!(
        downsize(url, &plain, true, LIST_BOX).map(|(_, w, h)| (w, h)),
        Some((60, 15))
    );
}

/// An attachment whose ID is 7.
fn post_seven() -> Post {
    let mut post = Role("n1images:administrator").post(830).unwrap();
    post.id = 7;
    post
}

/// A square image with square sizes lists them in a `srcset`.
#[test]
fn square_sizes_make_a_srcset() {
    let square = sizes(&[
        size("thumbnail", "a-150x150.jpg", 150, 150),
        size("medium", "a-300x300.jpg", 300, 300),
    ]);
    let base = b"http://x.test/wp-content/uploads";
    let src = [base.as_slice(), b"/2026/a-150x150.jpg"].concat();
    let html = img(
        (&post_seven(), &src, (60, 60)),
        (60, 60),
        &square,
        base,
        ("60x60", b""),
    );
    assert!(html.contains(" srcset=\"http://x.test/wp-content/uploads/2026/a-150x150.jpg 150w, http://x.test/wp-content/uploads/2026/a-300x300.jpg 300w, http://x.test/wp-content/uploads/2026/a.jpg 600w\" sizes=\"auto, (max-width: 60px) 100vw, 60px\" />"), "{html}");
}

/// The `sizes` of a box is what `wp_calculate_image_sizes` answers, led by
/// `auto` unless `wp_img_tag_add_auto_sizes` is false, and a false one
/// leaves the image without a `srcset`.
#[test]
fn the_box_sizes_follow_their_filters() {
    let square = sizes(&[
        size("thumbnail", "a-150x150.jpg", 150, 150),
        size("medium", "a-300x300.jpg", 300, 300),
    ]);
    let base = b"http://x.test/wp-content/uploads";
    let src = [base.as_slice(), b"/2026/a-150x150.jpg"].concat();
    let boxed = |answers: &[(&str, Value)]| {
        hyscribe_testkit::hooks::recorded(answers, || {
            img(
                (&post_seven(), &src, (60, 60)),
                (60, 60),
                &square,
                base,
                ("60x60", b""),
            )
        })
    };
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let (html, fired) = boxed(&[("wp_calculate_image_sizes", text("50vw"))]);
    assert!(html.contains(" sizes=\"auto, 50vw\" />"), "{html}");
    let sizes_args = fired
        .iter()
        .find(|f| f.0 == "wp_calculate_image_sizes")
        .unwrap();
    assert_eq!(sizes_args.2[0].get(&Key::Int(0)), Some(&Value::Int(60)));
    assert_eq!(sizes_args.2[3], Value::Int(7));
    let (html, _) = boxed(&[("wp_calculate_image_sizes", text("AUTO, 50vw"))]);
    assert!(html.contains(" sizes=\"AUTO, 50vw\" />"), "{html}");
    let (html, _) = boxed(&[("wp_img_tag_add_auto_sizes", Value::Bool(false))]);
    assert!(
        html.contains(" sizes=\"(max-width: 60px) 100vw, 60px\" />"),
        "{html}"
    );
    let (html, _) = boxed(&[("wp_calculate_image_sizes", Value::Bool(false))]);
    assert!(!html.contains("srcset"), "{html}");
    let (html, _) = boxed(&[("wp_calculate_image_srcset", text("none"))]);
    assert!(!html.contains("srcset"), "{html}");
}

/// The media list's thumbnail of the image of `reference/front-gaps/images.php`
/// under each of its filter callbacks, as PHP prints it.
#[test]
fn the_image_filters_answer_as_php_does_in_the_list() {
    let golden = include_str!("../../../../hyscribe-render/tests/golden/attachment-filters.tsv");
    let mut seen = 0;
    for line in golden.lines() {
        let [context, hook, case, php] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        if context != "list" {
            continue;
        }
        let answers = match hook {
            "-" => vec![],
            _ => vec![(
                hook,
                hyscribe_testkit::hooks::image_filter_answer(hook, case),
            )],
        };
        let (html, _) = hyscribe_testkit::hooks::recorded(&answers, || {
            thumbnail(&Role("n1images:administrator"), 830)
        });
        let php = String::from_utf8(hyscribe_testkit::unhex(php)).unwrap();
        let php = php.replace("http://s.test", crate::tests::SITE);
        assert_eq!(html, php, "{hook} {case}");
        seen += 1;
    }
    assert_eq!(seen, 19);
}

/// `wp_get_attachment_image_src` is told whether the image is a stored size
/// (the full file is not).
#[test]
fn the_src_filter_is_told_whether_a_size_stands_in() {
    let site = Role("n1images:administrator");
    let post = site.post(830).unwrap();
    let told = |size: (i64, i64)| {
        let (_, fired) =
            hyscribe_testkit::hooks::recorded(&[], || attachment_image(&site, &post, size));
        let found = fired.iter().find(|f| f.0 == "wp_get_attachment_image_src");
        found.unwrap().1.get(&Key::Int(3)).cloned()
    };
    assert_eq!(told((60, 60)), Some(Value::Bool(false)));
    assert_eq!(told((300, 150)), Some(Value::Bool(true)));
}

/// `wp_get_attachment_image_attributes` is given the attributes, the post
/// and the box, and what it answers is printed; an answer holding an array
/// leaves them as they were.
#[test]
fn the_attributes_filter_shapes_the_list_image() {
    let site = Role("n1images:administrator");
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let hook = "wp_get_attachment_image_attributes";
    let answered = Value::Array(vec![
        (key("src"), Value::String(b"http://o.test/x.jpg".to_vec())),
        (key("data-x"), Value::Int(5)),
    ]);
    let (html, fired) =
        hyscribe_testkit::hooks::recorded(&[(hook, answered)], || thumbnail(&site, 830));
    assert!(
        html.starts_with(
            "<img width=\"60\" height=\"30\" src=\"http://o.test/x.jpg\" data-x=\"5\" />"
        ),
        "{html}"
    );
    let (_, attr, args) = fired.iter().find(|f| f.0 == hook).unwrap();
    assert_eq!(
        attr.get_str("loading"),
        Some(&Value::String(b"lazy".to_vec()))
    );
    assert_eq!(args.len(), 2);
    assert_eq!(
        args[1],
        Value::Array(vec![
            (Key::Int(0), Value::Int(60)),
            (Key::Int(1), Value::Int(60))
        ])
    );
    let bad = Value::Array(vec![(key("data-x"), Value::Array(Vec::new()))]);
    let (plain, _) = hyscribe_testkit::hooks::recorded(&[(hook, bad)], || thumbnail(&site, 830));
    assert_eq!(plain, thumbnail(&site, 830));
    // A side answered as 0 is left out.
    let flat = Value::Array(vec![
        (key("src"), Value::String(b"http://o.test/x.jpg".to_vec())),
        (key("width"), Value::Int(0)),
        (key("height"), Value::Int(0)),
    ]);
    let (html, _) = hyscribe_testkit::hooks::recorded(&[(hook, flat)], || thumbnail(&site, 830));
    assert!(
        html.starts_with("<img src=\"http://o.test/x.jpg\" />"),
        "{html}"
    );
}

/// The address and the icon of attachments without a file.
#[test]
fn files_show_their_type_s_icon() {
    // An attachment without a file is at its GUID.
    let site = Role("m4ttd:administrator");
    let bare = Post {
        id: 999_999,
        post_type: "attachment".into(),
        guid: b"http://x.test/a.pdf".to_vec(),
        ..Post::default()
    };
    assert_eq!(attachment_url(&site, &bare), Some(bare.guid.clone()));
    // A post that is not an attachment has the default icon.
    let html = thumbnail(&Role("m4ttd:administrator"), 999_999);
    assert!(
        html.contains("/wp-includes/images/media/default.svg"),
        "{html}"
    );
}

/// Every page of `reference/site-icon/golden.sh`: the login screen's head
/// and the Tools screen's head and admin bar with a site icon.
#[test]
fn site_icons_are_php_s() {
    let golden = include_str!("../../../tests/golden/site-icon.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let php = String::from_utf8(hyscribe_testkit::unhex(f[3])).unwrap();
        let ours = if f[2] == "-" {
            let query = Value::Array(Vec::new());
            let request = crate::login::Request {
                query: &query,
                form: None,
                test_cookie: false,
                logged_in_cookie: false,
                session: crate::login::Session::None,
                reset_cookie: None,
                current_login: b"",
                lang_cookie: b"",
                read_only: false,
            };
            let oracle = crate::tests::Oracle {
                icon: Some(Box::leak(format!("{}:-", f[0]).into_boxed_str())),
                ..crate::tests::Oracle::default()
            };
            match crate::login::login(&oracle, &request) {
                crate::login::Login::Page(page) => String::from_utf8(page).unwrap(),
                crate::login::Login::LoggedIn { .. } | crate::login::Login::Interim { .. } => {
                    String::new()
                }
            }
        } else {
            let role: &'static str = Box::leak(format!("{}:{}", f[0], f[2]).into_boxed_str());
            let canonical = format!("{}/hs-admin/tools", crate::tests::SITE);
            let request =
                crate::tests::request(&canonical, "/hs-admin/tools", &crate::tests::BROWSER);
            let php = hyscribe_testkit::hs_admin_page(&php);
            let ours = crate::tools::tools(&Role(role), &request).unwrap();
            if ours != php {
                failures.push(format!(
                    "{line:.40}{}",
                    crate::tests::first_difference(&php, &ours)
                ));
            }
            continue;
        };
        if ours != php {
            failures.push(format!(
                "{line:.40}{}",
                crate::tests::first_difference(&php, &ours)
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), 7);
}

/// From 512 the icon is the full image, not a stored size that fits, as
/// `get_site_icon_url()` asks for `full` there.
#[test]
fn a_large_site_icon_is_the_full_image() {
    let site = Role("h9iconbig:administrator");
    let url = |size| String::from_utf8(site_icon_url(&site, size).unwrap()).unwrap();
    assert!(url(512).ends_with("/2026/11/big.png"));
    assert!(url(511).ends_with("/2026/11/big-512x512.png"));
}

/// A `site_icon` option naming a post that is not an attachment gives no icon.
#[test]
fn a_site_icon_that_is_not_an_attachment_is_none() {
    assert_eq!(site_icon_url(&Role("h9iconpage:administrator"), 32), None);
}
